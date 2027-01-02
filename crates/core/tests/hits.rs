//! Counterexample regression suite for hit settlement, PoE2 two-phase conversion,
//! non-recursive gain-as-extra, zero-floored penetration, and honest support gating.

pub mod common;
use ConditionKey::{BannerPlanted, ShieldWallSlammed, WhileSurrounded};
use MetricId::*;
use ScenarioVar::{Rage, TailwindStacks};
use SlotKind::{Shield, WeaponMain, WeaponOff};
use common::{
    activate, add_passives, add_stat, approx, assert_complete, assert_pack, assert_pack_values,
    assert_reason, assert_rejected, assert_rejected_stat, assert_same_unsupported, assert_values,
    checked, complete_metrics, equip_armour, eval_build, eval_pack, item_pkt, jewellery, level_20,
    link_buff, link_main_support, load_pack, local_roll, main_hand, pack_eval, passive_build,
    passive_pkt, physical, set_var, skill, spell, with_condition, with_support,
};
use pobr_core::{
    AggMode, ArmourOverride, BaseItemRecord, BuildSpec, ConditionKey, DamageType, EvalReport,
    FlagId, GamePack, MetricId, ModKey, ScenarioVar, SlotKind, SpellSpec, TagMask, TargetSel,
    WeaponSpec,
};

const PHYS_LEECH: &str = "base_life_leech_from_physical_attack_damage_permyriad";
const SKILL_PHYS_TO_FIRE: &str = "active_skill_base_physical_damage_%_to_convert_to_fire";
const SKILL_PHYS_TO_COLD: &str = "active_skill_base_physical_damage_%_to_convert_to_cold";
const SURROUNDED_OFFSET: &str = "required_enemies_to_be_considered_surrounded_offset";
const POISON_CHANCE: &str = "base_chance_to_poison_on_hit_%";
const MANA_BEFORE_LIFE: &str = "base_damage_removed_from_mana_before_life_%";
const HEFT: &str = "support_heft_maximum_physical_damage_+%_final";
const RALLY: &str = "rally_allies_in_presence_gain_%_of_main_hand_weapon_damage";
const FORK: &str = "projectiles_fork";
const EXTRA_FORK: &str = "chance_to_fork_extra_projectile_%";
const FORK_DAMAGE: &str = "support_fork_forked_projectile_damage_+%_final";
const BASIC_SHIELD: &str = "Metadata/Items/Armours/Shields/FourShieldStr1";
const BASIC_SPEAR: &str = "Metadata/Items/Weapons/OneHandWeapons/OneHandSpears/FourSpear1";
const BASIC_WAND: &str = "Metadata/Items/Weapons/OneHandWeapons/Wands/FourWand1";
const BASIC_STAFF: &str = "Metadata/Items/Weapons/TwoHandWeapons/Staves/FourStaff1";
const BASIC_QUARTERSTAFF: &str = "Metadata/Items/Weapons/TwoHandWeapons/Staves/FourQuarterstaff1";

fn weapon(slot: SlotKind, min: f64, max: f64) -> WeaponSpec {
    WeaponSpec {
        slot,
        base_phys_max: max,
        ..main_hand(min, 1., 0.)
    }
}

fn physical_with(damage: f64, id: &str, stats: &[(&str, f64)]) -> BuildSpec {
    BuildSpec {
        packets: vec![passive_pkt(id, stats)],
        ..physical(damage)
    }
}

fn fire_spell() -> BuildSpec {
    BuildSpec {
        spell_base: Some(spell(&[DamageType::Fire], 100.)),
        ..Default::default()
    }
}

fn spell_range(element: DamageType, min: f64, max: f64) -> SpellSpec {
    let damage = |value| {
        let mut roll = [0.0; 5];
        roll[element.idx()] = value;
        Some(roll)
    };
    SpellSpec {
        base_min: damage(min),
        base_max: damage(max),
        base_cast_rate: 1.0,
        ..Default::default()
    }
}

fn weapon_without_implicits(id: &str) -> BuildSpec {
    BuildSpec {
        equipped_bases: vec![(WeaponMain, id.into())],
        skip_base_implicits: true,
        ..Default::default()
    }
}

fn level_20_part(id: &str, index: u8) -> BuildSpec {
    BuildSpec {
        skill_set_index: index,
        ..skill(id, 20)
    }
}

fn first_crossbow(pack: &GamePack) -> Option<&BaseItemRecord> {
    pack.base_items
        .iter()
        .find(|b| b.weapon.is_some_and(|w| w.reload_time_ms > 0))
}

fn shield_wall(id: &str) -> BuildSpec {
    BuildSpec {
        equipped_bases: vec![(WeaponOff, id.into())],
        skip_base_implicits: true,
        ..skill("ShieldWallPlayer", 20)
    }
}

fn armour_override(slot: SlotKind, id: &str, armour: f64, block: f64) -> ArmourOverride {
    ArmourOverride(slot, id.into(), [armour, 0., 0., block], 0., 0.)
}

#[track_caller]
fn complete_pair(id: MetricId, before: EvalReport, after: EvalReport) -> (f64, f64) {
    let before = complete_metrics(before);
    let after = complete_metrics(after);
    (before[&id], after[&id])
}

#[track_caller]
fn assert_unsupported_stats(r: &EvalReport, expected: &[&str]) {
    assert!(!r.complete);
    assert_eq!(
        r.coverage_gate
            .unsupported
            .iter()
            .map(|u| u.stat_id.as_str())
            .collect::<Vec<_>>(),
        expected
    );
}

#[track_caller]
fn assert_hit(build: BuildSpec, expected: f64) {
    assert_values(build, [(MainHandAvgHit, expected)]);
}

#[track_caller]
fn pack_metric(build: BuildSpec, id: MetricId) -> f64 {
    pack_eval(build, &[id]).metrics[&id]
}

#[track_caller]
fn assert_pack_hit(build: BuildSpec, expected: f64) -> EvalReport {
    assert_pack(build, [(MainHandAvgHit, expected)])
}

#[test]
fn weapon_damage_conditions_distinguish_empty_range_from_not_surrounded() {
    use ScenarioVar::NearbyEnemies;
    let mut b = weapon_without_implicits(BASIC_SPEAR);
    b.allocated_passives.push(9227);
    let run = |b: &BuildSpec, kind: &str| {
        let mut b = b.clone();
        b.active_skill_types.push(kind.into());
        pack_eval(b, &[MainHandAvgHit])
    };
    let hit = |b: &BuildSpec, kind| checked(run(b, kind)).metrics[&MainHandAvgHit];
    let missing = run(&b, "Projectile");
    assert_reason(&missing, "missing_scenario_input:nearby_enemies");
    approx(missing.metrics[&MainHandAvgHit], 7.);
    let forced = with_condition(&b, WhileSurrounded, true);
    approx(hit(&forced, "Projectile"), 7.);
    for n in [-1., 0.5, 5.5] {
        set_var(&mut b, NearbyEnemies, n);
        for kind in ["Projectile", "Melee"] {
            let r = run(&b, kind);
            assert_reason(&r, "invalid_event_input");
            approx(r.metrics[&MainHandAvgHit], 7.);
        }
    }
    for (count, melee, projectile) in [(0., 1., 1.4), (1., 1., 1.), (4., 1., 1.), (5., 1.75, 1.)] {
        set_var(&mut b, NearbyEnemies, count);
        for (kind, factor) in [("Melee", melee), ("Projectile", projectile)] {
            approx(hit(&b, kind), 7. * factor);
        }
    }
    set_var(&mut b, NearbyEnemies, 1.);
    add_stat(&mut b, "helmet", SURROUNDED_OFFSET, -4.);
    approx(hit(&b, "Melee"), 7. * 1.75);
    b.equipped_bases[0].1 = "Metadata/Items/Weapons/OneHandWeapons/Daggers/FourDagger1".into();
    add_stat(
        &mut b,
        "dagger",
        "damage_+%_with_daggers_against_full_life_enemies",
        25.,
    );
    approx(hit(&b, "Melee"), 5.5);
    add_stat(
        &mut b,
        "channel",
        "attack_damage_+%_with_channelling_skills",
        10.,
    );
    approx(hit(&b, "Channel"), 5.5 * 1.1);
    activate(&mut b, ConditionKey::EnemyFullLife);
    approx(hit(&b, "Melee"), 5.5 * 1.25);
    b.equipped_bases.push((WeaponOff, BASIC_SPEAR.into()));
    let expected = [(MainHandAvgHit, 5.5 * 1.25), (OffHandAvgHit, 7. * 1.75)];
    assert_pack(b, expected);
}

#[test]
fn weapon_qualifiers_separate_attacks_from_spells_while_wielding() {
    let mut b = BuildSpec::default();
    common::equip_bow(&mut b);
    let bow_mods = [
        ("bow_damage_+%", 20.),
        ("weapon_elemental_damage_+%", 50.),
        ("fire_bow_damage_+%", 50.),
        ("spell_bow_damage_+%", 30.),
    ];
    add_passives(&mut b, "bow", &bow_mods);
    assert_pack_hit(b.clone(), 7.5 * 1.2);
    let id = "local_mana_leech_from_physical_damage_permyriad";
    b.packets
        .push(item_pkt("quiver", SlotKind::Quiver, &[(id, 1000., true)]));
    let attack = pack_eval(b.clone(), &[]);
    approx(attack.skill_use["unresisted_mana_leech"], 0.9);
    b.spell_base = fire_spell().spell_base;
    let spell = assert_pack_hit(b.clone(), 130.);
    assert!(!spell.skill_use.contains_key("unresisted_mana_leech"));
    b.equipped_bases.clear();
    assert_rejected_stat(&pack_eval(b, &[]), "unexecuted_mod_key", id);
    let mut b = weapon_without_implicits(BASIC_SPEAR);
    // +12% damage with a wand equipped, +15% spell damage with a martial weapon equipped.
    b.allocated_passives = vec![63, 5766];
    b.equipped_bases.push((WeaponOff, BASIC_WAND.into()));
    assert_pack_hit(b.clone(), 7. * 1.12);
    b.spell_base = fire_spell().spell_base;
    assert_pack_hit(b.clone(), 127.);
    add_stat(&mut b, "dual", "spell_damage_+%_while_dual_wielding", 20.);
    assert_pack_hit(b.clone(), 127.); // A wand is not a second martial weapon.
    b.equipped_bases[1].1 = BASIC_SPEAR.into();
    assert_pack_hit(b.clone(), 135.);
    b.equipped_bases = vec![
        (WeaponMain, BASIC_WAND.into()),
        (WeaponOff, BASIC_SHIELD.into()),
    ];
    assert_pack_hit(b, 112.);
    for id in [
        "lightning_arrow_damage_+%",
        "lightning_strike_damage_+%_final_per_power_charge",
        "fire_trap_damage_+%",
        "lightning_spear_spear_damage_+%_final",
        "physical_and_cold_damage_+%",
        "fire_cold_damage_+%_while_dual_wielding",
        "spell_attack_speed_+%",
        "attack_spell_damage_+%",
        "one_handed_two_handed_damage_+%",
        "damage_+%_with_bows_with_swords",
        "melee_damage_+%_with_unknown_while_surrounded",
        "melee_damage_+%_with_spears_skills",
        "damage_+%_with_weapons_skills",
        "projectile_damage_+%_with_claw_or_dagger",
        "damage_+%_with_daggers_against_unverified_enemies",
        "damage_+%_with_unknown_handed_melee_weapons",
        "melee_range_+_with_bow",
        "damage_+%_while_wielding_unknown",
        "damage_+%_while_wielding_bow_if_totem_summoned",
        "spell_damage_+%_while_es_full_while_wielding_wand",
        "spell_damage_+%_while_unverified_while_dual_wielding",
        "minion_damage_+%_while_wielding_wand",
        "totem_damage_+%_while_wielding_wand",
        "non_skill_cold_damage_%_to_convert_to_cold",
        "non_skill_cold_damage_%_to_convert_to_chaos_with_unknown_skills",
        "non_skill_cold_damage_%_to_convert_to_chaos_vs_unknown_enemies",
    ] {
        let r = eval_build(passive_build("named", &[(id, 50.)]), &[MainHandAvgHit]);
        assert_rejected_stat(&r, "unmapped_stat_id", id);
    }
}

#[test]
fn iron_keystones_replace_life_once_and_transfer_only_additive_spell_damage() {
    let rolls = [
        ("base_strength", 53.),
        ("keystone_iron_grip", 1.),
        ("keystone_iron_will", 1.),
        ("damage_+%", 20.),
        ("spell_damage_+%", 40.),
        ("spell_damage_+%", -10.),
        ("wand_mod_all_spell_damage_+%_final", 50.),
        ("minimum_added_fire_damage_to_attacks_per_25_strength", 5.),
        ("maximum_added_fire_damage_to_attacks_per_25_strength", 10.),
        ("gain_accuracy_rating_equal_to_strength", 1.),
        ("critical_hit_damage_bonus_+1%_per_X_accuracy_rating", 25.),
    ];
    let mut b = physical_with(100., "stats", &rolls);
    b.base_life = 1000.;
    b.level = 1;
    assert_values(
        b.clone(),
        [
            (MaxLife, 1000.),
            (MainHandAvgHit, 115. * 1.2),
            (CritMult, 2.02),
        ],
    );
    b.active_skill_types.push("Projectile".into());
    assert_hit(b.clone(), 115. * 1.46);
    let transfer = "additive_spell_damage_modifiers_apply_to_attack_damage";
    add_stat(&mut b, "transfer", transfer, 1.);
    assert_hit(b.clone(), 115. * 2.02);
    b.active_skill_types.clear();
    assert_hit(b, 115. * 1.76);
    let mut spell = fire_spell();
    add_passives(&mut spell, "stats", &rolls);
    add_stat(&mut spell, "transfer", transfer, 1.);
    assert_hit(spell, 100. * 1.76 * 1.5);
    for id in ["keystone_iron_grip", "keystone_iron_will"] {
        let mut single = physical_with(100., "one", &[("base_strength", 53.), (id, 1.)]);
        single.base_life = 1000.;
        assert_values(single, [(MaxLife, 1000.), (MainHandAvgHit, 100.)]);
    }
}

#[test]
fn weapon_class_and_hand_do_not_imply_a_melee_hit() {
    let crossbow = "Metadata/Items/Weapons/TwoHandWeapons/Crossbows/FourCrossbow1";
    let rapier = "one_handed_melee_critical_strike_multiplier_+";
    // Both Rapier and Crossbow Critical Damage increase the bonus. Greatsword adds to its base.
    for (base, rapier_only, hit, bonus, area) in [
        (BASIC_WAND, 2., 0., 2., 100.),
        (BASIC_SPEAR, 2.3, 7. * 1.10, 2.45, 100.),
        (BASIC_QUARTERSTAFF, 2., 9.5 * 1.10, 1. + 1.30 * 1.15, 106.),
        (crossbow, 2., 8.5, 2.30, 100.),
    ] {
        let mut b = weapon_without_implicits(base);
        b.active_skill_types.push("Projectile".into());
        add_stat(&mut b, "weapon", rapier, 30.);
        approx(pack_metric(b.clone(), CritMult), rapier_only);
        b.weapons.clear(); // Use only the equipped base, including a wand with no attack.
        b.allocated_passives = vec![12751, 29997, 11410, 31763, 10048, 630];
        assert_pack(b.clone(), [(MainHandAvgHit, hit), (CritMult, bonus)]);
        b.spell_base = fire_spell().spell_base;
        approx(pack_metric(b, AreaOfEffect), area);
    }
    let mut mixed = weapon_without_implicits(BASIC_STAFF);
    mixed.equipped_bases.push((WeaponOff, BASIC_SPEAR.into()));
    mixed.allocated_passives.push(11410);
    approx(pack_metric(mixed, AreaOfEffect), 100.);
}

#[test]
fn wielding_checks_equipment_even_when_the_skill_uses_no_weapon() {
    let increases = [
        ("global_armour_evasion_energy_shield_+%", 50.),
        ("base_critical_strike_multiplier_+", 20.),
    ];
    let b = BuildSpec {
        base_armour: 300.,
        base_evasion: 200.,
        base_es: 100.,
        weapons: vec![],
        skip_base_implicits: true,
        allocated_passives: vec![34316, 326, 17676],
        ..passive_build("global", &increases)
    };
    let quarterstaff = Some(BASIC_QUARTERSTAFF);
    let metrics = [Armour, Evasion, MaxEs, CritMult, AreaOfEffect];
    for (base, spell, expected) in [
        (None, true, [450., 300., 150., 2.2, 100.]),
        (Some(BASIC_STAFF), true, [450., 300., 150., 2.62, 100.]),
        (quarterstaff, true, [540., 360., 180., 2.2, 100.]),
        (quarterstaff, false, [540., 360., 180., 2.2, 108.]),
    ] {
        let mut b = b.clone();
        if let Some(base) = base {
            b.equipped_bases.push((WeaponMain, base.into()));
        }
        b.spell_base = if spell { fire_spell().spell_base } else { None };
        b.attack_base = (!spell).then(|| vec![main_hand(10., 1., 0.)]);
        let m = complete_metrics(pack_eval(b, &metrics));
        for (metric, value) in metrics.into_iter().zip(expected) {
            approx(m[&metric], value);
        }
    }
}

#[test]
fn alternating_attacks_use_each_weapons_speed_regardless_of_import_order() {
    let mut b = BuildSpec {
        weapons: vec![],
        equipped_bases: vec![
            (
                WeaponMain,
                "Metadata/Items/Weapons/TwoHandWeapons/TwoHandSwords/FourTwoHandSwordUnique1"
                    .into(),
            ),
            (
                WeaponOff,
                "Metadata/Items/Weapons/OneHandWeapons/OneHandSwords/FourOneHandSword10Endgame"
                    .into(),
            ),
        ],
        allocated_passives: vec![32349, 10602, 24871],
        ..skill("MeleeSwordSwordPlayer", 20)
    };
    // Both swings use the skill's 130% rate. Only the shortsword gets 8% + 3%.
    let cycle = 1.30 / (0.800 + 0.667 / 1.11);
    let expected = [
        (MainHandAps, cycle),
        (OffHandAps, cycle),
        (HitDps, (83. + 54.5) * 3.12 * cycle),
    ];
    for _ in 0..2 {
        assert_pack(b.clone(), expected);
        b.equipped_bases.reverse();
    }
}

#[test]
fn shared_tree_positions_use_the_selected_class_effect() {
    let hit = |class: &str, nodes: &[u32]| {
        let b = BuildSpec {
            class_name: class.into(),
            allocated_passives: nodes.to_vec(),
            ..skill("LightningBoltPlayer", 20)
        };
        pack_metric(b, MainHandAvgHit)
    };
    let base = hit("Witch", &[]);
    assert!(base > 0.);
    approx(hit("Witch", &[51184]), base * 1.16);
    approx(hit("Sorceress", &[51184]), base * 1.20);
}

#[test]
fn skill_then_global_conversion_uses_phase_inputs_and_never_loops() {
    // Global conversion sees the output of skill conversion. Two global conversions
    // see the same input so neither can convert the other's output.
    const COLD_TO_FIRE: &str = "non_skill_base_cold_damage_%_to_convert_to_fire";
    for (id, first, next, expected) in [
        (
            "conv",
            (SKILL_PHYS_TO_FIRE, 40.),
            "non_skill_base_physical_damage_%_to_convert_to_fire",
            170.,
        ),
        ("chain", (SKILL_PHYS_TO_COLD, 50.), COLD_TO_FIRE, 125.),
        (
            "no_chain",
            ("non_skill_base_physical_damage_%_to_convert_to_cold", 50.),
            COLD_TO_FIRE,
            100.,
        ),
    ] {
        let stats = [first, (next, 50.), ("fire_damage_+%", 100.)];
        assert_hit(physical_with(100., id, &stats), expected);
    }

    // A fully converted fire spell scales with cold damage.
    let reverse = BuildSpec {
        packets: vec![passive_pkt(
            "rev",
            &[
                ("active_skill_fire_damage_%_to_convert_to_cold", 100.0),
                ("fire_damage_+%", 100.0),
                ("cold_damage_+%", 50.0),
            ],
        )],
        ..fire_spell()
    };
    assert_hit(reverse, 150.0);

    // Converting over 100% leaves no physical damage for global conversion.
    let conversion = [
        (SKILL_PHYS_TO_FIRE, 100.0),
        (SKILL_PHYS_TO_COLD, 50.0),
        ("base_physical_damage_%_to_convert_to_lightning", 100.0),
        ("lightning_damage_+%", 500.0),
    ];
    let over = physical_with(100.0, "over", &conversion);
    assert_hit(over, 100.0);

    // Start with 100 per type. Move half the physical pool to fire before global conversion.
    for (transfer, hit) in [
        ("elemental_damage_%_to_convert_to_chaos", 50. + 450. * 2.),
        (
            "elemental_damage_%_to_gain_as_chaos",
            50. + 350. * 4. + 450. * 2.,
        ),
        (
            "non_chaos_damage_%_to_gain_as_chaos",
            50. + 350. * 4. + 500. * 2.,
        ),
    ] {
        let elemental = [
            (SKILL_PHYS_TO_FIRE, 50.),
            (&format!("non_skill_base_{transfer}"), 100.),
            ("elemental_damage_+%", 300.),
            ("chaos_damage_+%", 100.),
        ];
        let b = BuildSpec {
            spell_base: Some(spell(&DamageType::ALL, 100.)),
            ..passive_build("elemental", &elemental)
        };
        assert_hit(b, hit);
    }
}

#[test]
fn conditional_hit_modifiers_follow_the_target_and_striking_hand() {
    let stun_mods = [
        ("damage_with_hits_is_lucky_vs_heavy_stunned_enemies", 1.),
        ("titan_damage_+%_final_against_heavy_stunned_enemies", 25.),
    ];
    let mut b = BuildSpec {
        weapons: vec![weapon(WeaponMain, 100., 400.)],
        ..passive_build("stun", &stun_mods)
    };
    activate(&mut b, ConditionKey::EnemyStunned);
    assert_hit(b.clone(), 250.);
    activate(&mut b, ConditionKey::EnemyHeavyStunned);
    assert_hit(b, 300. * 1.25);

    let mut dual = physical_with(100., "ice", &[(SKILL_PHYS_TO_COLD, 100.)]);
    dual.weapons.push(weapon(WeaponOff, 100., 100.));
    dual.packets.push(local_roll(
        "frost",
        WeaponOff,
        "local_cold_penetration_%_vs_frozen_enemies",
        50.,
    ));
    dual.scenario.enemy_resists[DamageType::Cold.idx()] = 60.;
    assert_values(dual.clone(), [(MainHandAvgHit, 40.), (OffHandAvgHit, 40.)]);
    activate(&mut dual, ConditionKey::EnemyFrozen);
    assert_values(dual, [(MainHandAvgHit, 40.), (OffHandAvgHit, 90.)]);

    // local_elemental_penetration_% is SelfItem-scoped: off-hand only, never main-hand, spells, or non-weapons.
    let mut elem = physical_with(100., "fire", &[(SKILL_PHYS_TO_FIRE, 100.)]);
    elem.weapons.push(weapon(WeaponOff, 100., 100.));
    elem.packets.push(local_roll(
        "off_elem_pen",
        WeaponOff,
        "local_elemental_penetration_%",
        25.,
    ));
    elem.scenario.enemy_resists[DamageType::Fire.idx()] = 50.;
    assert_values(elem.clone(), [(MainHandAvgHit, 50.), (OffHandAvgHit, 75.)]);

    let mut cast = BuildSpec {
        weapons: vec![main_hand(100., 1., 0.)],
        spell_base: Some(spell(&[DamageType::Fire], 100.)),
        packets: vec![local_roll(
            "mh_elem_pen",
            WeaponMain,
            "local_elemental_penetration_%",
            25.,
        )],
        ..Default::default()
    };
    cast.scenario.enemy_resists[DamageType::Fire.idx()] = 50.;
    assert_values(cast, [(MainHandAvgHit, 50.)]);

    let non_weapon = BuildSpec {
        weapons: vec![main_hand(100., 1., 0.)],
        packets: vec![local_roll(
            "ring_elem_pen",
            SlotKind::Jewellery,
            "local_elemental_penetration_%",
            25.,
        )],
        ..Default::default()
    };
    assert_rejected_stat(
        &eval_build(non_weapon, &[MainHandAvgHit]),
        "unexecuted_mod_key",
        "local_elemental_penetration_%",
    );
}

#[test]
fn observed_life_respects_reservation_and_the_inclusive_low_life_boundary() {
    let life_conditions = [
        ("attack_damage_+%_when_on_full_life", 40.),
        ("attack_damage_+%_when_on_low_life", 60.),
    ];
    let mut b = physical_with(100., "life", &life_conditions);
    assert_hit(b.clone(), 100.);
    for life in [1000., 1001.] {
        b.base_life = life;
        for (missing, hit) in [(0., 140.), (64.99, 100.), (65., 160.), (65.01, 160.)] {
            set_var(&mut b, ScenarioVar::MissingLifePct, missing);
            assert_hit(b.clone(), hit);
        }
    }
    b.base_life = 1000.;
    b.life_reservations.push(50.);
    for (missing, hit) in [(0., 100.), (29.99, 100.), (30., 160.)] {
        set_var(&mut b, ScenarioVar::MissingLifePct, missing);
        assert_hit(b.clone(), hit);
    }
}

#[test]
fn low_life_rerolls_deflection_only_for_average_mitigation() {
    let deflection = [
        ("base_deflection_rating_%_of_evasion_rating", 100.),
        ("deflect_chance_is_lucky_while_on_low_life", 1.),
    ];
    let mut b = BuildSpec {
        base_evasion: 4000.,
        ..passive_build("deflect", &deflection)
    };
    b.scenario.enemy_hit_damage = Some([500.; 5]);
    let metrics = [Ehp, FireMaxHit];
    let run = |b| complete_metrics(eval_build(b, &metrics));
    // 0.5.0 caps the first roll at 95%. Luck rerolls a failed deflection.
    for (accuracy, chance) in [(1000., 18. / 37.), (960., 0.5), (0., 0.95)] {
        b.scenario.enemy_accuracy = Some(accuracy);
        let full = run(b.clone());
        let low = run(with_condition(&b, ConditionKey::OnLowLife, true));
        let lucky = chance * (2. - chance);
        approx(
            low[&Ehp],
            full[&Ehp] * (1. - 0.4 * chance) / (1. - 0.4 * lucky),
        );
        approx(low[&FireMaxHit], full[&FireMaxHit]);
    }
    let stats = [
        ("base_deflection_rating_%_of_armour", 20.),
        ("deflection_rating_+%", 50.),
        ("base_damage_%_deflected_vs_crit", 15.),
        ("base_damage_%_deflected_vs_elemental_damage", 10.),
    ];
    add_passives(&mut b, "mixed", &stats);
    b.base_armour = 10_000.;
    b.scenario.enemy_accuracy = Some(2160.);
    b.scenario.enemy_hit_damage = Some([0., 500., 0., 0., 0.]);
    let normal = checked(eval_build(b.clone(), &metrics));
    let deflect = &normal.self_effects["deflection"];
    approx(deflect["deflection_rating"], 9000.); // (4000 + 2000) * 1.5
    approx(deflect["deflect_chance_pct"], 50.);
    set_var(&mut b, ScenarioVar::IncomingCritBonus, 0.);
    let critical = run(b.clone());
    approx(critical[&Ehp], normal.metrics[&Ehp] * 0.75 / 0.675);
    approx(critical[&FireMaxHit], normal.metrics[&FireMaxHit]);
    let armour = "x%_of_armour_applies_to_elemental_damage_per_5%_chance_to_deflect_each_hit";
    add_stat(&mut b, "steps", armour, 5.);
    for (accuracy, applied) in [(2160., 5000.), (2161., 4500.)] {
        b.scenario.enemy_accuracy = Some(accuracy);
        let hit = run(b.clone())[&FireMaxHit];
        approx(hit * hit / (hit + applied / 10.), 1000.);
    }
}

#[test]
fn armour_break_uses_each_hands_mitigated_hit_and_critical_roll() {
    let stats = [
        (SKILL_PHYS_TO_FIRE, 50.),
        ("armour_break_damage_%_dealt_as_armour_break", 10.),
        ("armour_break_fire_damage_%_dealt_as_armour_break", 20.),
        (
            "armour_break_amount_+%_vs_enemies_affected_by_ailments",
            30.,
        ),
        ("armour_break_+%_on_critical_strikes", 50.),
        ("armour_break_taken_+%", -25.),
    ];
    let mut b = physical_with(200., "break", &stats);
    b.weapons[0].base_crit_pct = 50.;
    b.weapons.push(weapon(WeaponOff, 200., 200.));
    let flat = "local_apply_X_armour_break_on_hit";
    b.packets.push(local_roll("local", WeaponOff, flat, 10.));
    b.scenario.enemy_resists[1] = 50.;
    b.scenario.apply_crit_average = true;
    activate(&mut b, ConditionKey::EnemyBleeding);
    let run = |b| checked(eval_build(b, &[ArmourBreakAmount, MainHandAvgHit]));
    let r = run(b.clone());
    // 100 Physical + 50 Fire breaks 15 + 10 Armour before multipliers.
    approx(r.metrics[&ArmourBreakAmount], 130.);
    approx(r.self_effects["armour_break"]["effect_mult"], 75.);
    approx(r.skill_use["critical_armour_break_mult"], 180.);
    approx(
        r.skill_use["armour_break_on_hit"],
        (25. * 1.3 + 50. * 1.8) / 2.,
    );
    approx(r.skill_use["off_hand_armour_break_on_hit"], 35. * 1.3);
    add_stat(&mut b, "block", "cannot_break_armour", 1.);
    let blocked = run(b);
    approx(blocked.metrics[&ArmourBreakAmount], 0.);
    approx(blocked.metrics[&MainHandAvgHit], 225.);
    for key in ["armour_break_on_hit", "off_hand_armour_break_on_hit"] {
        assert!(!blocked.skill_use.contains_key(key));
    }
}

#[test]
fn repeats_count_full_applications_but_mitigate_their_own_damage() {
    let mut b = physical(100.);
    b.skill_level = Some(("MeleeBowPlayer".into(), 1));
    b.active_buffs.push(level_20("BarragePlayer"));
    b.scenario.enemy_armour = Some(1000.);
    add_stat(
        &mut b,
        "decay",
        "base_decay_inflicted_on_hit_with_non_herald_attacks",
        10.,
    );
    add_stat(&mut b, "poison", "base_chance_to_poison_on_hit_%", 100.);
    let run = |b| {
        let session = pobr_core::Session::open_with_pack(b, load_pack()).unwrap();
        checked(session.eval_with_sources(&[MainHandAvgHit, HitDps, PoisonDps]))
    };
    let r = run(b.clone());
    let hand = &r.hit_breakdown[0];
    approx(
        hand.first_hit_stages.as_ref().unwrap().pre_crit_roll[0],
        100.,
    );
    approx(hand.sequence_damage, 50. + 2. * 50. / 3.);
    approx(r.metrics[&MainHandAvgHit], 50.);
    approx(r.metrics[&HitDps], 50. + 2. * 50. / 3.);
    approx(r.buff_stats["BarragePlayer"]["interval_seconds"], 6.1);
    let comparison = r.barrage_comparison.as_ref().unwrap();
    approx(comparison.without_barrage.damage_per_use, 50.);
    approx(comparison.with_barrage.first_hit, 50.);
    approx(comparison.with_barrage.damage_per_use, hand.sequence_damage);
    approx(r.skill_use["decay_per_second"], 30.);
    approx(r.metrics[&PoisonDps], 20.);
    add_stat(&mut b, "stacks", common::EXTRA_POISON_STACKS, 15.);
    let uncapped = run(b);
    approx(uncapped.skill_use["poison_active_stacks"], 12.);
    approx(uncapped.metrics[&PoisonDps], 4. * (20. + 2. * 10.));

    // Generic chance reaches a proxy, personal chance and area do not.
    for (id, count, damage, area) in [
        ("VolcanicFissurePlayer", 1.65, 60., Some(130.)),
        ("ShockwaveTotemQuakePlayer", 0.25, 100., None),
    ] {
        let mut slam = with_support(skill(id, 20), "SupportTremorsPlayer");
        let aftershocks = [
            ("slam_aftershock_chance_%", 25.),
            ("your_slam_aftershock_chance_%", 50.),
            ("your_aftershock_area_of_effect_+%", 30.),
        ];
        add_passives(&mut slam, "slams", &aftershocks);
        let metrics = [MainHandAvgHit, CombinedAps, HitDps, AreaOfEffect];
        let r = pack_eval(slam, &metrics);
        let single = r.metrics[&MainHandAvgHit] * r.metrics[&CombinedAps];
        approx(r.metrics[&HitDps], single * (1. + count * damage / 100.));
        approx(r.metrics[&AreaOfEffect], 100.);
        approx(r.skill_use["expected_repeats"], count);
        approx(r.skill_use["repeat_damage_mult"], damage);
        assert_eq!(r.skill_use.get("aftershock_area_mult"), area.as_ref());
        if area.is_none() {
            assert_rejected_stat(&r, "inapplicable_support", "SupportTremorsPlayer");
        }
    }
}

#[test]
fn leech_uses_damage_taken_per_hand_and_separates_rate_from_amount() {
    let leech = [
        (PHYS_LEECH, 1000.),
        (
            "base_mana_leech_from_physical_attack_damage_permyriad",
            500.,
        ),
        ("base_life_leech_amount_+%", 20.),
        ("base_life_leech_rate_+%", 100.),
        ("life_leech_can_overcap_life", 1.),
        ("base_life_leech_does_not_stop_at_full_life", 1.),
        ("leech_%_blood_loss_of_target_on_kill", 20.),
        ("life_leech_also_recovers_based_on_fire_damage", 1.),
        ("mana_leech_from_elemental_instead", 1.),
        (SKILL_PHYS_TO_FIRE, 50.),
    ];
    let mut b = physical_with(1000., "leech", &leech);
    b.scenario.enemy_level = Some(82);
    b.scenario.enemy_armour = Some(0.);
    b.scenario.enemy_resists[1] = 50.;
    b.weapons.push(weapon(WeaponOff, 1000., 1000.));
    b.packets.push(local_roll(
        "off",
        WeaponOff,
        "local_life_leech_from_physical_damage_permyriad",
        1000.,
    ));
    let r = assert_pack(b.clone(), [(LifeLeechAmount, 120.)]);
    for (key, value) in [
        ("life_leech", 750. * 0.12 * 0.0684),
        ("off_hand_life_leech", 750. * 0.24 * 0.0684),
        ("mana_leech", 250. * 0.05 * 0.0684),
        ("life_leech_seconds", 0.5),
        ("retained_life_leech", 750. * 0.12 * 0.0684),
        ("leech_overflow", 750. * 0.12 * 0.0684),
        ("life_per_100_blood_loss_on_kill", 24.),
    ] {
        approx(r.skill_use[key], value);
    }
    add_stat(&mut b, "block", "base_cannot_leech_mana", 1.);
    approx(pack_eval(b, &[]).skill_use["mana_leech"], 0.);
}

#[test]
fn leech_caps_each_crit_outcome_and_never_uses_attack_modifiers_for_spells() {
    let spell_leech = [
        ("base_life_leech_from_all_spell_damage_permyriad", 2000.),
        (PHYS_LEECH, 3000.),
        ("base_life_leech_amount_+%", 50.),
        ("convert_all_life_leech_to_energy_shield_leech", 1.),
    ];
    let mut b = physical_with(100., "spell", &spell_leech);
    b.spell_base = Some(SpellSpec {
        base_phys: 30000.,
        base_crit_pct: 50.,
        ..Default::default()
    });
    b.scenario.apply_crit_average = true;
    let r = assert_values(b.clone(), [(MainHandAvgHit, 45000.)]);
    approx(r.skill_use["unresisted_es_leech"], 35000. * 0.2);
    assert!(!r.skill_use.contains_key("unresisted_life_leech"));
    add_stat(&mut b, "force", INEVITABLE, -50.);
    // The second roll has half bonus, later successes remain critical at zero bonus.
    for (average, hit, capped) in [(true, 48750., 37500.), (false, 30000., 30000.)] {
        b.scenario.apply_crit_average = average;
        let expected = [(MainHandAvgHit, hit), (CritChance, 1.), (CritMult, 1.625)];
        let r = assert_values(b.clone(), expected);
        approx(r.skill_use["unresisted_es_leech"], capped * 0.2);
    }

    // LeechToEs preserves elemental-as-life-leech contributions (src = Life, pool = ES).
    let fire_es = [
        (PHYS_LEECH, 1000.),
        (SKILL_PHYS_TO_FIRE, 100.),
        ("life_leech_also_recovers_based_on_fire_damage", 1.),
        ("convert_all_life_leech_to_energy_shield_leech", 1.),
    ];
    let r_es = assert_values(
        physical_with(1000., "fire_es", &fire_es),
        [(MainHandAvgHit, 1000.)],
    );
    approx(r_es.skill_use["unresisted_es_leech"], 100.);
    assert!(!r_es.skill_use.contains_key("unresisted_life_leech"));
}

#[test]
fn enemy_phys_dr_combines_additively_with_armour_and_respects_ignore_phys_dr() {
    let mut b = physical(100.);
    b.scenario.enemy_resists[0] = 50.;
    b.scenario.enemy_armour = Some(1000.); // 50% armour PDR vs 100 hit
    // 50% base PDR + 50% armour PDR = 100%, clamped additively to 90% -> 10 damage.
    assert_values(b.clone(), [(MainHandAvgHit, 10.)]);

    // Crushed (-15% PDR) reduces 50% + 50% = 100% -> 85% before the 90% cap -> 15 damage.
    let mut crushed = b.clone();
    activate(&mut crushed, ConditionKey::EnemyCrushed);
    assert_values(crushed, [(MainHandAvgHit, 15.)]);

    // IgnorePhysDrChance = 100% ignores total physical DR including enemy_resists[0] (-> 100 damage).
    add_stat(
        &mut b,
        "ignore_pdr",
        "hits_ignore_enemy_monster_physical_damage_reduction_%_chance",
        100.,
    );
    assert_values(b, [(MainHandAvgHit, 100.)]);
}

const INEVITABLE: &str =
    "oracle_hits_eventually_crit_with_critical_strike_multiplier_+%_final_per_failed_roll";

#[test]
fn critical_rolls_pass_through_armour_before_averaging() {
    let oracle = [
        (INEVITABLE, -50.),
        ("marked_enemy_critical_hit_damage_taken_+%", 20.),
    ];
    let mut b = physical_with(100., "oracle", &oracle);
    b.scenario.apply_crit_average = true;
    b.scenario.enemy_armour = Some(1000.);
    activate(&mut b, ConditionKey::EnemyMarked);
    let armour = |d: f64| d * d / (d + 100.);
    let normal = armour(100.);
    let crit = armour(200.) * 1.2;
    let forced = 0.5 * crit + 0.25 * (armour(150.) + normal) * 1.2;
    for (pct, chance, hit) in [(0., 0., normal), (100., 1., crit), (50., 1., forced)] {
        b.weapons[0].base_crit_pct = pct;
        assert_values(b.clone(), [(MainHandAvgHit, hit), (CritChance, chance)]);
    }
    b.minion = Some(pobr_core::MinionSpec {
        base_damage: 100.,
        base_aps: 1.,
        base_crit_pct: 50.,
        damage_type: Some(DamageType::Physical),
        ..Default::default()
    });
    add_stat(
        &mut b,
        "fixed",
        "critical_strike_chance_cannot_be_rerolled",
        1.,
    );
    let expected = 0.5 * (crit + normal);
    let expected = [
        (MainHandAvgHit, expected),
        (CritChance, 0.5),
        (MinionDps, expected),
    ];
    assert_values(b, expected);
}

#[test]
fn combo_damage_uses_only_the_selected_skills_expenditure() {
    let mut b = physical(100.);
    b.skill_level = Some(level_20("EarthshatterPlayer"));
    b.allocated_passives.push(25362); // 20% attack damage, plus 8% per Combo spent (up to 40%).
    let run = |b| pack_eval(b, &[MainHandAvgHit, AreaOfEffect]);
    let variable = "SupportCulminationPlayer";
    assert_reason(
        &run(with_support(b.clone(), variable)),
        "missing_scenario_input:combo",
    );
    set_var(&mut b, ScenarioVar::Combo, 4.);
    approx(run(b.clone()).metrics[&MainHandAvgHit], 140. * 1.2);
    let area = run(with_support(b.clone(), "SupportVruunsInevitability"));
    approx(area.metrics[&AreaOfEffect], 124.);
    for (link, available, spent, more) in [
        (variable, 0., 0., 1.),
        (variable, 4., 4., 1.12),
        (variable, 15., 10., 1.30),
        ("SupportComboFinisherPlayer", 9., 6., 1.40),
    ] {
        set_var(&mut b, ScenarioVar::Combo, available);
        let r = run(with_support(b.clone(), link));
        approx(r.skill_use["combo_consumed"], spent);
        let inc = 20. + f64::min(spent * 8., 40.);
        approx(r.metrics[&MainHandAvgHit], 140. * (1. + inc / 100.) * more);
    }
    b.skill_level = Some(level_20("TempestBellPlayer"));
    b.skill_set_index = 1;
    b.scenario.vars.clear();
    let r = run(with_support(b, variable));
    assert_rejected_stat(&r, "inapplicable_support", variable);
    approx(r.skill_use["combo_consumed"], 4.);
    approx(r.metrics[&MainHandAvgHit], 408. * 1.52);
}

#[test]
fn combo_parts_inherit_conversion_but_only_ordinary_strikes_gain_speed() {
    let mut b = physical_with(100., "cold", &[("cold_damage_+%", 100.)]);
    b.skill_level = Some(level_20("IceStrikePlayer"));
    let repeat = "SupportCrescendoPlayerTwo";
    let boost = "SupportCrescendoPlayerThree";
    for (index, link, speed, hit, echoes) in [
        (0, repeat, 1.75, 187., None),
        (1, repeat, 0.7, 405., None),
        (0, boost, 1.4, 187., None),
        (1, boost, 0.7, 405., Some(2.)),
    ] {
        b.skill_set_index = index;
        let expected = [(MainHandAps, speed), (MainHandAvgHit, hit * 1.8)];
        let r = assert_pack(with_support(b.clone(), link), expected);
        approx(
            r.skill_use["consecutive_final_strikes"],
            1. + f64::from(link == repeat),
        );
        assert_eq!(r.skill_use.get("ancestral_echoes").copied(), echoes);
    }
    b.skill_level = Some(level_20("TempestFlurryPlayer"));
    b.skill_set_index = 1;
    let r = pack_eval(b, &[MainHandAvgHit, MainHandAps]);
    approx(r.metrics[&MainHandAvgHit], 140.);
    approx(r.metrics[&MainHandAps], 1.4 * 0.65);
}

#[test]
fn form_gains_follow_the_actor_and_do_not_imply_a_recent_change() {
    use ConditionKey::*;
    let stats = [
        ("base_fire_damage_resistance_%", 80.),
        ("maximum_fire_damage_resistance_+%_while_shapeshifted", 2.),
        (
            "non_skill_base_all_damage_%_to_gain_as_cold_while_shapeshifted",
            20.,
        ),
        (
            "attack_damage_+%_if_youve_shapeshifted_to_animal_recently",
            40.,
        ),
        ("damage_+%_while_shapeshifted", 10.),
    ];
    let mut b = physical_with(100., "form", &stats);
    let check = |b: &BuildSpec, hit, res| {
        common::assert_values_eps(b.clone(), [(MainHandAvgHit, hit, 1e-8), (FireRes, res, 0.)])
    };
    check(&b, 100., 75.);
    activate(&mut b, Shapeshifted);
    check(&b, 132., 77.);
    activate(&mut b, ChangedToAnimalRecently);
    check(&b, 180., 77.);

    let convert = "non_skill_physical_damage_%_to_convert_to_fire_with_bear_skills";
    let mut animal = physical_with(100., "bear", &[(convert, 50.), ("fire_damage_+%", 100.)]);
    for (form, hit) in [("Wolf", 100.), ("Bear", 150.)] {
        animal.active_skill_types = vec!["Shapeshift".into(), form.into()];
        assert_hit(animal.clone(), hit);
    }
    // A new combination of source, destination, delivery and condition uses the same stages.
    let gain = "non_skill_cold_damage_%_to_gain_as_chaos_with_strike_skills_vs_frozen_enemies";
    let strike_mods = [
        (gain, 25.),
        ("non_skill_base_physical_damage_%_to_convert_to_cold", 80.),
    ];
    let mut b = physical_with(100., "strike", &strike_mods);
    assert_hit(b.clone(), 100.);
    activate(&mut b, EnemyFrozen);
    assert_hit(b.clone(), 100.);
    b.active_skill_types.push("Strike".into());
    assert_hit(b, 120.);
}

#[test]
fn avatar_of_fire_converts_all_hit_types_once_before_prohibiting_non_fire_damage() {
    let mut b = BuildSpec {
        spell_base: Some(spell(&DamageType::ALL, 100.)),
        ..Default::default()
    };
    add_stat(&mut b, "avatar", "keystone_avatar_of_fire", 1.);
    add_stat(&mut b, "chaos", "chaos_damage_+%", 200.);
    add_stat(&mut b, "fire", "fire_damage_+%", 50.);
    b.scenario.enemy_resists[DamageType::Fire.idx()] = 25.;
    let r = checked(
        pobr_core::Session::open(b)
            .unwrap()
            .eval_with_sources(&[MainHandAvgHit]),
    );
    // The existing 100 Fire stays Fire. The other four pools each contribute 75.
    let t = r.hit_breakdown[0].first_hit_stages.as_ref().unwrap();
    assert_eq!(t.min.entry, [100.; 5]);
    assert_eq!(t.min.after_all_gains, [25., 400., 25., 25., 25.]);
    assert_eq!(t.min.after_scaling, [0., 600., 0., 0., 0.]);
    assert_eq!(r.hit_breakdown[0].before_mitigation, [0., 600., 0., 0., 0.]);
    approx(r.metrics[&MainHandAvgHit], 450.);

    let stats = [
        ("keystone_avatar_of_fire", 1.),
        (SKILL_PHYS_TO_FIRE, 40.),
        ("non_skill_base_all_damage_%_to_gain_as_chaos", 50.),
    ];
    // Only the remaining 60 Physical is converted. Global extra Chaos cannot convert again.
    assert_hit(physical_with(100., "fire", &stats), 85.);
    let competing = [
        ("keystone_avatar_of_fire", 1.),
        ("non_skill_base_physical_damage_%_to_convert_to_cold", 50.),
    ];
    assert_hit(physical_with(100., "split", &competing), 60.);
}

#[test]
fn first_hit_trace_includes_late_flat_damage_without_changing_evaluation() {
    let mut b = physical_with(
        100.,
        "cost",
        &[("attack_added_physical_damage_%_of_life_cost", 50.)],
    );
    set_var(&mut b, ScenarioVar::SkillLifeCost, 40.);
    b.weapons[0].base_phys_max = 200.;
    b.weapons[0].base_crit_pct = 100.;
    b.scenario.apply_crit_average = true;
    let s = pobr_core::Session::open(b).unwrap();
    let metrics = [MainHandAvgHit, CombinedDps, Ehp];
    let plain = s.eval(&metrics);
    let rich = s.eval_with_sources(&metrics);
    assert_eq!(rich.metrics, plain.metrics);
    assert_eq!(rich.coverage_gate, plain.coverage_gate);
    assert_eq!(rich.unavailable_metrics, plain.unavailable_metrics);
    assert_eq!(rich.complete, plain.complete);
    assert_eq!(s.eval_patched(&[], &metrics), plain);
    let batch = s.eval_batch(&[vec![]], &metrics).unwrap();
    assert_eq!(batch.values, metrics.map(|k| plain.metrics[&k]));
    assert_eq!(batch.unavailable_indices, [2]);
    assert_eq!(batch.complete, [plain.complete]);
    let hand = &rich.hit_breakdown[0];
    let t = hand.first_hit_stages.as_ref().unwrap();
    assert_eq!([t.min.entry[0], t.max.entry[0]], [100., 200.]);
    assert_eq!([t.min.after_flat[0], t.max.after_flat[0]], [120., 220.]);
    approx(t.pre_crit_roll[0], 170.);
    approx(hand.before_mitigation[0], 340.);

    let mut json = serde_json::to_value(hand).unwrap();
    assert_eq!(
        serde_json::from_value::<pobr_core::HitBreakdown>(json.clone()).unwrap(),
        *hand
    );
    json.as_object_mut().unwrap().remove("first_hit_stages");
    let old: pobr_core::HitBreakdown = serde_json::from_value(json.clone()).unwrap();
    assert!(old.first_hit_stages.is_none());
    assert_eq!(serde_json::to_value(old).unwrap(), json);
}

#[test]
fn non_finite_first_hit_stages_are_omitted_even_when_damage_is_blocked() {
    // The gain overflows before the damage prohibition leaves a finite physical hit.
    let stats = [
        ("base_deal_no_chaos_damage", 1.),
        ("non_skill_base_all_damage_%_to_gain_as_chaos", f64::MAX),
    ];
    let session = pobr_core::Session::open(physical_with(1000., "blocked", &stats)).unwrap();
    let r = checked(session.eval_with_sources(&[MainHandAvgHit]));
    assert_eq!(r.metrics[&MainHandAvgHit], 1000.);
    assert_eq!(
        r.coverage_gate,
        session.eval(&[MainHandAvgHit]).coverage_gate
    );
    assert!(r.hit_breakdown[0].first_hit_stages.is_none());
}

#[test]
fn inherent_gains_read_the_original_hit_and_undergo_global_conversion_once() {
    // 20 Physical + 80 converted Cold + 10 gained Cold. Global conversion
    // redirects both Cold amounts, and the 50% global gain reads only the base.
    let stats = [
        (SKILL_PHYS_TO_COLD, 80.),
        ("active_skill_base_physical_damage_%_to_gain_as_cold", 10.),
        ("non_skill_base_cold_damage_%_to_convert_to_lightning", 100.),
        ("non_skill_base_all_damage_%_to_gain_as_fire", 50.),
        ("lightning_damage_+%", 100.),
        ("cold_damage_+%", 100.),
    ];
    let session = pobr_core::Session::open(physical_with(100., "gain", &stats)).unwrap();
    let report = session.eval_with_sources(&[MainHandAvgHit]);
    assert_complete(&report);
    let t = report.hit_breakdown[0].first_hit_stages.as_ref().unwrap();
    assert_eq!(t.min, t.max);
    assert_eq!(t.min.after_flat, [100., 0., 0., 0., 0.]);
    assert_eq!(t.min.after_skill_conversion, [20., 0., 80., 0., 0.]);
    assert_eq!(t.min.after_global_conversion, [20., 0., 0., 80., 0.]);
    assert_eq!(t.min.inherent_gains, [0., 0., 0., 10., 0.]);
    assert_eq!(t.min.global_gains, [0., 50., 0., 0., 0.]);
    assert_eq!(t.min.after_all_gains, [20., 50., 0., 90., 0.]);
    assert_eq!(t.min.after_scaling, [20., 50., 0., 180., 0.]);
    let damage = report.hit_breakdown[0].before_mitigation;
    for (actual, expected) in damage.into_iter().zip([20., 50., 0., 180., 0.]) {
        approx(actual, expected);
    }

    let mut wolf = physical(100.);
    wolf.skill_level = Some(level_20("LunarAssaultPlayer"));
    let base = pack_metric(wolf.clone(), MainHandAvgHit);
    assert!(base > 0.);
    // The locked skill set grants 1000 per mille of a percentage point per quality.
    for quality in [10, 20] {
        wolf.skill_quality = quality;
        approx(
            pack_metric(wolf.clone(), MainHandAvgHit),
            base * (1. + f64::from(quality) / 100.),
        );
    }
}

fn first_hit_min(b: BuildSpec) -> pobr_core::HitStageBound {
    let session = pobr_core::Session::open_with_pack(b, load_pack()).unwrap();
    let report = checked(session.eval_with_sources(&[MainHandAvgHit]));
    let [hand] = report.hit_breakdown.as_slice() else {
        panic!("expected one player hit")
    };
    hand.first_hit_stages.as_ref().unwrap().min.clone()
}

#[test]
fn embitter_redirects_inherent_and_global_gains_at_their_own_stages() {
    // Converting all Cold to Lightning distinguishes a redirected skill gain
    // from a global gain. Neither gain may feed the other's base.
    for (skill, global) in [(0., 0.), (10., 0.), (0., 50.), (10., 50.)] {
        let mut b = physical(100.);
        b.skill_level = Some(level_20("IceShotPlayer"));
        add_stat(
            &mut b,
            "convert",
            "non_skill_base_cold_damage_%_to_convert_to_lightning",
            100.,
        );
        if skill > 0. {
            add_stat(
                &mut b,
                "skill",
                "active_skill_base_physical_damage_%_to_gain_as_fire",
                skill,
            );
        }
        if global > 0. {
            add_stat(
                &mut b,
                "global",
                "non_skill_base_all_damage_%_to_gain_as_fire",
                global,
            );
        }
        let plain = first_hit_min(b.clone());
        let cold = first_hit_min(with_support(b, "SupportEmbitterPlayer"));
        assert_eq!(cold.after_flat, [100., 0., 0., 0., 0.]);
        assert_eq!(cold.after_skill_conversion, plain.after_skill_conversion);
        assert_eq!(cold.after_global_conversion, plain.after_global_conversion);
        assert_eq!(plain.inherent_gains, [0., skill, 0., 0., 0.]);
        assert_eq!(plain.global_gains, [0., global, 0., 0., 0.]);
        assert_eq!(cold.inherent_gains, [0., 0., 0., skill, 0.]);
        assert_eq!(cold.global_gains, [0., 0., global, 0., 0.]);
        let mut expected = plain.after_global_conversion;
        expected[DamageType::Lightning.idx()] += skill;
        expected[DamageType::Cold.idx()] += global;
        assert_eq!(cold.after_all_gains, expected);
    }
}

#[test]
fn embitter_redirects_only_the_extra_damage_from_active_buffs() {
    use DamageType::{Chaos, Cold, Lightning};
    use ScenarioVar::{PurpleFlames, SecondsSinceInsideManaTempest};
    // Two 10% flames on 100 physical, or 78% of Spark's minimum 11 lightning.
    for (skill_id, buff, var, active, inactive, element, extra) in [
        (
            "IceShotPlayer",
            "IntoTheBreachPlayer",
            PurpleFlames,
            2.,
            0.,
            Chaos,
            20.,
        ),
        (
            "SparkPlayer",
            "ManaTempestPlayer",
            SecondsSinceInsideManaTempest,
            0.,
            4.,
            Lightning,
            8.58,
        ),
    ] {
        let mut b = physical(100.);
        b.skill_level = Some(level_20(skill_id));
        b.active_buffs.push(level_20(buff));
        set_var(&mut b, var, active);
        let plain = first_hit_min(b.clone());
        approx(plain.global_gains[element.idx()], extra);
        let mut linked = with_support(b, "SupportEmbitterPlayer");
        let cold = first_hit_min(linked.clone());
        assert_eq!(cold.after_global_conversion, plain.after_global_conversion);
        approx(cold.global_gains[Cold.idx()], extra);
        approx(cold.global_gains[element.idx()], 0.);
        set_var(&mut linked, var, inactive);
        assert_eq!(first_hit_min(linked).global_gains, [0.; 5]);
    }
}

#[test]
fn gain_as_extra_has_no_double_application_or_recursion() {
    // Global gain uses the post-conversion pool once and cannot gain from other gains.
    for (id, first, second, expected) in [
        (
            "nd",
            (
                "active_skill_base_physical_damage_%_to_convert_to_lightning",
                100.,
            ),
            ("non_skill_base_all_damage_%_to_gain_as_fire", 10.),
            110.,
        ),
        (
            "npcg",
            (SKILL_PHYS_TO_FIRE, 100.),
            ("non_skill_base_physical_damage_%_to_gain_as_cold", 25.),
            100.,
        ),
        (
            "nr",
            ("non_skill_base_physical_damage_%_to_gain_as_fire", 20.),
            ("non_skill_base_all_damage_%_to_gain_as_cold", 50.),
            170.,
        ),
    ] {
        assert_hit(physical_with(100., id, &[first, second]), expected);
    }
}

#[test]
fn enemy_gains_use_the_original_hit_before_player_mitigation() {
    let enemy_mods = [
        (
            "enemies_in_presence_non_skill_base_all_damage_%_to_gain_as_chaos",
            10.,
        ),
        ("enemies_in_presence_physical_damage_%_to_gain_as_fire", 25.),
        ("base_fire_damage_resistance_%", 60.),
        ("base_chaos_damage_resistance_%", 50.),
    ];
    let mut b = physical_with(100., "nearby", &enemy_mods);
    b.scenario.enemy_hit_damage = Some([500., 500., 0., 0., 0.]);
    for (distance, phys, fire, mixed) in [(40., 1.15, 0.45, 0.8), (41., 1., 0.4, 0.7)] {
        b.scenario.enemy_distance = Some(distance);
        let expected = [
            (MainHandAvgHit, 100.),
            (PhysMaxHit, 1000. / phys),
            (FireMaxHit, 1000. / fire),
            (Ehp, 1000. / mixed),
        ];
        assert_values(b.clone(), expected);
    }
}

#[test]
fn penetration_floors_at_zero_and_skips_non_positive_resist() {
    for (enemy_res, pen, expected) in [
        (50.0, 20.0, 70.0),
        (50.0, 80.0, 100.0),
        (0.0, 30.0, 100.0),
        (-25.0, 30.0, 125.0),
        (120.0, 20.0, 30.0),
    ] {
        let mut build = passive_build("pen", &[("base_reduce_enemy_lightning_resistance_%", pen)]);
        build.spell_base = Some(spell(&[DamageType::Lightning], 100.));
        build.scenario.enemy_resists[DamageType::Lightning.idx()] = enemy_res;
        assert_hit(build, expected);
    }
}

#[test]
fn local_weapon_flat_ordering_and_no_physical_flag() {
    let check = |local: &[_], hit, bonus, shared, received| {
        let mut build = BuildSpec {
            packets: vec![
                item_pkt("mh", WeaponMain, local),
                jewellery(
                    "ring",
                    &[
                        ("attack_minimum_added_physical_damage", 10.0),
                        ("attack_maximum_added_physical_damage", 10.0),
                    ],
                ),
                passive_pkt("rally", &[(RALLY, 10.0)]),
            ],
            ..physical(100.0)
        };
        assert_values(
            build.clone(),
            [(MainHandAvgHit, hit), (AllyInPresenceBonusDamage, bonus)],
        );
        // Share every local type. Neither ring damage nor the second weapon is shared.
        let share = "aura_grant_%_base_main_hand_attack_damage_to_nearby_allies";
        build.packets.pop();
        add_stat(&mut build, "share", share, 25.);
        build.weapons.push(weapon(WeaponOff, 200., 200.));
        build.scenario.enemy_resists[1] = 50.;
        for (near, spell, gain) in [
            (false, false, 0.),
            (true, false, received),
            (true, true, 0.),
        ] {
            build.minion = Some(pobr_core::MinionSpec {
                damage_type: Some(DamageType::Physical),
                base_damage: 100.,
                is_spell: spell,
                ..Default::default()
            });
            let b = with_condition(&build, ConditionKey::HasAllyInPresence, near);
            let expected = [
                (AllyInPresenceBonusDamage, shared),
                (MinionAvgHit, 100. + gain),
            ];
            assert_values(b, expected);
        }
    };

    // Base 100 + local flat 20 = 120; * 1.5 local inc = 180; + global flat 10 = 190.
    // Rally snapshot reads settled local weapon phys (180), excluding global flat (10).
    let mut local = vec![
        ("local_minimum_added_physical_damage", 20.0, true),
        ("local_maximum_added_physical_damage", 20.0, true),
        ("local_physical_damage_+%", 50.0, true),
    ];
    check(&local, 190.0, 18.0, 45., 45.);
    local.push((
        "local_weapon_implicit_hidden_%_base_damage_is_cold",
        25.,
        true,
    ));
    check(&local, 177.5, 14.25, 41.875, 41.875);
    local.pop();

    // local_weapon_no_physical_damage zeroes base phys AND local added phys,
    // while preserving local fire flat and global attack phys flat.
    local.insert(0, ("local_weapon_no_physical_damage", 1.0, true));
    local.extend([
        ("local_minimum_added_fire_damage", 30.0, true),
        ("local_maximum_added_fire_damage", 30.0, true),
    ]);
    check(&local, 40.0, 0.0, 7.5, 3.75);
    let pack = load_pack();
    for (name, expected) in [
        ("Fanatic Bow", 60. * 1.2 + 46.),
        ("Bolting Quarterstaff", 58. * 1.2 + 50.5),
        ("Hexed Blade", 31. * 1.2 + 10.),
        ("Runeforged Crescent Quarterstaff", 117.),
    ] {
        let id = &pack.base_items.iter().find(|b| b.name == name).unwrap().id;
        let mut b = weapon_without_implicits(id);
        b.weapon_quality[0] = 20.;
        for imported in [true, false] {
            b.skip_base_implicits = imported;
            assert_pack_hit(b.clone(), expected);
        }
    }
}

#[test]
fn close_combat_distance_ramp_and_heft_scales_only_max_physical() {
    // CloseCombat ramps linearly from +30% more at <=10 units down to 0% at >=35 units;
    // when enemy_distance is unset, the DistanceRamp tag evaluates to 0 (no bonus).
    let close_combat = "support_close_combat_attack_damage_+%_final_from_distance";
    let mut cc = physical_with(100.0, "sup", &[(close_combat, 30.0)]);
    for (distance, expected) in [
        (None, 100.0),
        (Some(10.0), 130.0),
        (Some(22.5), 115.0),
        (Some(35.0), 100.0),
    ] {
        cc.scenario.enemy_distance = distance;
        assert_hit(cc.clone(), expected);
    }

    // Heft scales ONLY maximum physical damage, leaving minimum unchanged:
    // [50, 150] with +30% more max phys -> [50, 195] -> avg = 122.5 (NOT 130.0!).
    let heft = BuildSpec {
        weapons: vec![weapon(WeaponMain, 50.0, 150.0)],
        ..passive_build("sup", &[(HEFT, 30.0)])
    };
    assert_hit(heft, 122.5);
}

#[test]
fn full_break_bonuses_require_an_owned_and_complete_break() {
    use ConditionKey::{EnemyArmourBroken, EnemyArmourBrokenByYou};
    let mut b = physical_with(
        100.,
        "break",
        &[
            ("maim_enemy_on_full_armour_break", 1.),
            ("broken_armour_enemies_cannot_regenerate_life", 1.),
            ("enemies_you_fully_armour_break_count_as_on_full_life", 1.),
            ("opening_blows_crush_targets", 1.),
            ("enemies_in_presence_life_regeneration_+%", 20.),
            ("accuracy_rating", 100.),
        ],
    );
    b.level = 1;
    b.scenario.enemy_armour = Some(1000.);
    b.scenario.enemy_evasion = Some(500.);
    activate(&mut b, EnemyArmourBroken);
    let party = assert_values(b.clone(), [(MainHandAvgHit, 125. * 0.5)]);
    approx(party.skill_use["enemy_life_regen_mult"], 120.);
    assert!(!party.skill_use.contains_key("crush_on_hit_pct"));
    assert!(party.relevant_conditions.contains(&EnemyArmourBrokenByYou));

    activate(&mut b, EnemyArmourBrokenByYou);
    set_var(&mut b, ScenarioVar::EnemyArmourRemoved, 500.);
    let partial = checked(eval_build(b.clone(), &[MainHandAvgHit]));
    assert!(!partial.skill_use.contains_key("maim_movement_slow_pct"));
    approx(partial.skill_use["enemy_life_regen_mult"], 120.);

    set_var(&mut b, ScenarioVar::EnemyArmourRemoved, 1000.);
    // Maim reduces 500 Evasion to 425, raising hit chance from 50% to 55%.
    let own = assert_values(b, [(MainHandAvgHit, 125. * 0.55)]);
    approx(own.skill_use["enemy_life_regen_mult"], 0.);
    approx(own.skill_use["maim_movement_slow_pct"], 30.);
    approx(own.skill_use["crush_on_hit_pct"], 100.);
}

#[test]
fn pin_effects_distinguish_the_source_and_preserve_existing_incoming_hits() {
    use ConditionKey::{EnemyPinned, EnemyPinnedByYou};
    let mut b = physical_with(
        100.,
        "pin",
        &[
            ("pin_stops_enemies", 1.),
            (
                "hits_ignore_enemy_monster_physical_damage_reduction_against_pinned_enemies",
                1.,
            ),
            ("pinned_enemies_have_impale_magnitude_on_self_+%", 50.),
            ("inflict_impale_X_times_on_hit", 1.),
        ],
    );
    b.base_life = 1000.;
    b.scenario.enemy_armour = Some(1000.);
    let idle = assert_values(b.clone(), [(MainHandAvgHit, 50.)]);
    assert!(!idle.skill_use.contains_key("enemy_cannot_act"));
    let party = assert_values(
        with_condition(&b, EnemyPinned, true),
        [(MainHandAvgHit, 100.), (PhysMaxHit, 1000.)],
    );
    approx(party.skill_use["enemy_cannot_act"], 1.);
    approx(party.skill_use["impale_damage_per_stack"], 30.);
    activate(&mut b, EnemyPinnedByYou);
    let own = assert_values(b, [(MainHandAvgHit, 100.)]);
    approx(own.skill_use["impale_damage_per_stack"], 45.);
}

#[test]
fn broken_armour_separates_damage_taken_from_armour_removed() {
    use ConditionKey::{EnemyArmourBroken, EnemyArmourSundered};
    use ScenarioVar::EnemyArmourRemoved;
    let mut fire = fire_spell();
    fire.packets.push(common::skill_pkt(
        "active",
        "LeapSlamPlayer",
        &[("active_skill_damage_+%_final_vs_fully_broken_armour", 20.)],
    ));
    assert_hit(fire.clone(), 100.);
    activate(&mut fire, EnemyArmourBroken);
    assert_hit(fire, 120.);

    let mut b = physical(100.);
    b.scenario.enemy_armour = Some(1500.);
    assert_hit(b.clone(), 40.);
    activate(&mut b, EnemyArmourBroken);
    for (removed, damage) in [(500., 50.), (1500., 125.), (2500., 125.), (0., 125.)] {
        set_var(&mut b, EnemyArmourRemoved, removed);
        assert_hit(b.clone(), damage);
    }
    // At -1000 Armour, a 100 physical hit gains 50% before the separate 25% debuff.
    let mut overbreak = b.clone();
    add_stat(&mut overbreak, "break", "warbringer_overbreak_armour", 1.);
    for (removed, damage) in [(0., 125.), (500., 50.), (2500., 187.5), (5000., 200.)] {
        set_var(&mut overbreak, EnemyArmourRemoved, removed);
        assert_hit(overbreak.clone(), damage);
    }
    activate(&mut overbreak, EnemyArmourSundered);
    assert_hit(overbreak, 240.);
    b.scenario.conditions = [EnemyArmourSundered].into();
    assert_hit(b.clone(), 150.);
    let effect = "broken_armour_and_sundered_armour_debuff_effect_+%";
    add_stat(&mut b, "break", effect, 20.);
    assert_hit(b.clone(), 160.);
    let mut spell = fire_spell();
    spell.scenario = b.scenario;
    assert_hit(spell.clone(), 100.);
    let fire = "fully_broken_armour_and_sundered_armour_you_inflict_also_applies_to_fire_damage";
    add_stat(&mut spell, "applies", fire, 1.);
    assert_hit(spell, 150.);
}

#[test]
fn secondary_hits_add_native_adjustments_except_ignored_stats() {
    // Each second hit converts all physical damage (80 + 20).
    // Only the selected set contributes hit quality, even when both declare it.
    for (skill, base, chill) in [
        ("IceShotPlayer", 344., 130.), // Shards ignore the arrow's extra Chill.
        ("FangsOfFrostPlayer", 449., 414.), // Each set contributes 157% more.
    ] {
        let mut b = physical_with(100., "cold", &[("cold_damage_+%", 100.)]);
        b.skill_level = Some(level_20(skill));
        b.skill_quality = 20;
        b.skill_set_index = 1;
        let r = pack_eval(b, &[MainHandAvgHit]);
        approx(r.metrics[&MainHandAvgHit], base * 2.);
        approx(r.skill_use["chill_effect_mult"], chill);
    }
    // Both hands strike on the parent and on its spike, with the same speed penalty.
    let mut b = skill("EarthshatterPlayer", 20);
    b.weapons = [WeaponMain, WeaponOff]
        .map(|slot| weapon(slot, 100., 100.))
        .into();
    for (index, hit) in [(0, 140.), (1, 507.)] {
        b.skill_set_index = index;
        let r = pack_eval(b.clone(), &[HitDps]);
        approx(r.metrics[&HitDps], 2. * hit * 0.7 / 1.1);
    }
    // Action quality applies once. The middle part has its own speed multiplier.
    for (id, rates) in [
        ("ToxicGrenadePlayer", [1. / (76. * 0.033); 3]),
        ("HaemorrhagePlayer", [2.25, 2.25 * 0.75, 2.25]),
    ] {
        for (index, rate) in rates.into_iter().enumerate() {
            let mut b = level_20_part(id, index as u8);
            b.skill_quality = 20;
            approx(pack_metric(b, CombinedAps), rate);
        }
    }
    // The explosion inherits the spell range. The secondary projectiles replace it.
    for (id, index, hit, radius) in [
        ("FireballPlayer", 1, 332.5, 17.),
        ("VolcanoPlayer", 1, 124., 12. - 6. + 2.),
        ("VolcanoPlayer", 2, 124., 12. - 4. + 2.),
    ] {
        let mut b = level_20_part(id, index);
        b.skill_quality = 20;
        let r = pack_eval(b, &[MainHandAvgHit]);
        approx(r.metrics[&MainHandAvgHit], hit);
        approx(
            r.active_skill_stats["active_skill_base_area_of_effect_radius"].0,
            radius,
        );
    }
}

#[test]
fn damage_scope_follows_the_selected_part_without_changing_the_action() {
    let bonuses = [
        ("melee_damage_+%", 10.),
        ("area_damage_+%", 20.),
        ("projectile_damage_+%", 40.),
        ("warcry_damage_+%", 80.),
        ("warcry_speed_+%", 50.),
    ];
    let metrics = [MainHandAvgHit, CombinedAps, AreaOfEffect, ProjectileCount];
    for (id, level, part, hit, multiplier) in [
        ("ChargedSlashPlayer", 20, 0, 203., 1.3),
        ("ChargedSlashPlayer", 20, 2, 187., 1.4),
        ("FallingThunderPlayer", 1, 1, 140., 1.4),
        ("FireballPlayer", 20, 0, 332.5, 1.4),
        ("FireballPlayer", 20, 1, 332.5, 1.6),
        ("FireballPlayer", 20, 2, 332.5, 1.4),
        ("WolfShredPlayer", 20, 2, 187., 1.3),
        ("EvisceratePlayer", 20, 0, 278.25, 1.1),
        ("OrbOfStormsPlayer", 20, 0, 137., 1.),
        ("LightningSpearPlayer", 20, 1, 234., 1.4),
        ("ShockchainArrowPlayer", 20, 1, 507., 1.6),
        ("LightningConduitPlayer", 20, 0, 265.5, 1.2),
        ("RainOfArrowsPlayer", 20, 0, 181., 1.6),
        ("FortifyingCryShockwavePlayer", 20, 0, 229.5, 2.1),
    ] {
        let mut b = physical(100.);
        b.skill_level = Some((id.into(), level));
        b.skill_set_index = part;
        b.equipped_bases.push((Shield, BASIC_SHIELD.into()));
        set_var(&mut b, ScenarioVar::FrenzyCharges, 1.);
        let base = pack_eval(b.clone(), &metrics);
        add_passives(&mut b, "delivery", &bonuses);
        let boosted = pack_eval(b, &metrics);
        approx(base.metrics[&MainHandAvgHit], hit);
        approx(boosted.metrics[&MainHandAvgHit], hit * multiplier);
        for key in [CombinedAps, AreaOfEffect, ProjectileCount] {
            approx(boosted.metrics[&key], base.metrics[&key]);
        }
    }
}

#[test]
fn shield_attacks_use_their_own_damage_type_and_defence_steps() {
    let run = |b| pack_eval(b, &[MainHandAvgHit, CritChance]);
    let cone = (106.5 + 20. * 7.) * 2.54;
    let spray = (129. + 30. * 6.) * 6.94 * 0.5;
    for (skill_id, part, armour, evasion, expected) in [
        ("ShieldThrowPlayer", 0, 314., 151., (24.5 + 31. * 4.) * 1.25),
        ("ParryPlayer", 0, 0., 150., 30. * 3.5 * 1.71),
        ("ShieldChargePlayer", 1, 300., 150., cone),
        // Separate armour and evasion stats each lose their own remainder.
        ("MagmaSprayPlayer", 0, 314., 164., spray),
    ] {
        let mut b = level_20_part(skill_id, part);
        b.scenario.enemy_resists[DamageType::Fire.idx()] = 50.;
        let missing = run(b.clone());
        approx(missing.metrics[&MainHandAvgHit], 0.);
        assert_reason(&missing, "missing_shield");
        let shield = if armour == 0. {
            "Metadata/Items/Armours/Shields/FourShieldDex1"
        } else {
            "Metadata/Items/Armours/Shields/FourShieldStrDex1"
        };
        equip_armour(&mut b, WeaponOff, shield, [armour, evasion, 0., 25.]);
        let r = run(b);
        approx(r.metrics[&MainHandAvgHit], expected);
        approx(r.metrics[&CritChance], 0.05);
        assert!(
            !r.coverage_gate
                .unsupported
                .iter()
                .any(|e| e.stat_id.starts_with("off_hand_"))
        );
    }
    // ShieldSkill alone does not determine the source of the base range.
    let parry = run(skill("ArcaneParryExplosionPlayer", 20));
    approx(parry.metrics[&MainHandAvgHit], 117.5 * 3.98);
    let no_base = run(skill("TriggeredBloodNovaPlayer", 20));
    approx(no_base.metrics[&MainHandAvgHit], 0.);
    assert_reason(&no_base, "missing_intrinsic_attack_base");
}

#[test]
fn intrinsic_attack_bases_belong_to_the_use_and_each_part_has_its_own_multiplier() {
    for (id, index, base, scale, crit) in [
        ("AcidicConcoctionPlayer", 0, 320., 2.81, 0.05),
        ("AcidicConcoctionPlayer", 2, 320., 7.35, 0.05),
        ("ExplosiveConcoctionPlayer", 1, 576., 3.27, 0.05),
        ("ShatteringConcoctionPlayer", 0, 416., 2.81, 0.12),
    ] {
        let mut b = level_20_part(id, index);
        for weapons in [vec![], vec![main_hand(2000., 3., 25.)]] {
            b.weapons = weapons;
            let r = pobr_core::Session::open_with_pack(b.clone(), load_pack())
                .unwrap()
                .eval_with_sources(&[MainHandAvgHit, MainHandAps, CritChance]);
            let t = r.hit_breakdown[0].first_hit_stages.as_ref().unwrap();
            assert_eq!(t.min.entry, [0.; 5]);
            assert_eq!(t.max.entry, [0.; 5]);
            approx(
                (t.min.after_flat.iter().sum::<f64>() + t.max.after_flat.iter().sum::<f64>()) / 2.,
                base,
            );
            approx(r.metrics[&MainHandAvgHit], base * scale);
            approx(r.metrics[&MainHandAps], 0.85 * 1000. / 714.);
            approx(r.metrics[&CritChance], crit);
        }
    }
}

#[test]
fn m2_monster_level_armour_reduces_physical_dps() {
    let at_level = |level, armour, evasion| {
        let mut b = BuildSpec::default();
        b.scenario.enemy_level = Some(level);
        b.scenario.enemy_armour = armour;
        b.scenario.enemy_evasion = evasion;
        pack_eval(b, &[CombinedDps, MainHandAvgHit])
    };
    let r1 = at_level(1, None, None);
    let r80 = at_level(80, None, None);
    let bare = at_level(80, Some(0.0), Some(0.0));
    approx(complete_metrics(bare)[&MainHandAvgHit], 150.0);
    assert!(at_level(80, None, Some(0.0)).metrics[&MainHandAvgHit] < 150.0);

    let (dps1, dps80) = complete_pair(CombinedDps, r1, r80);
    assert!(
        dps80 < dps1,
        "level 80 monster armour must mitigate physical DPS: lvl80={dps80} >= lvl1={dps1}"
    );
}

#[test]
fn m2_skill_level_hit_and_aps_delta_multipliers() {
    let pack = load_pack();
    let weapon_base = pack
        .base_items
        .iter()
        .find(|b| {
            b.weapon
                .is_some_and(|w| w.damage_max > 20 && w.speed_ms > 0)
        })
        .expect("real weapon base");

    // CrushingFearPlayer L1: BaseMultiplier = 1000 (+10% => 1.10x), AttackSpeedMultiplier = -25 (=> 0.75x),
    // and implicit `kill_enemy_on_hit_if_under_10%_life` (Culling Strike vs normal enemy => /0.65).
    let cases = [
        (MainHandAvgHit, 1.10, "1.10x hit"),
        (CombinedDps, 0.825 / 0.65, "culled 1.10*0.75/0.65 DPS"),
        (CombinedAps, 0.75, "0.75x APS"),
    ];
    let metrics = cases.map(|(metric, ..)| metric);
    let mut build = BuildSpec {
        equipped_bases: vec![(WeaponMain, weapon_base.id.clone())],
        ..Default::default()
    };
    let rep_base = eval_pack(&pack, build.clone(), &metrics);
    build.skill_level = Some(("CrushingFearPlayer".into(), 1));
    let rep = eval_pack(&pack, build, &metrics);

    for (metric, expected, label) in cases {
        let ratio = rep.metrics[&metric] / rep_base.metrics[&metric];
        assert!(
            (ratio - expected).abs() < 1e-6,
            "expected {label} ratio, got {ratio}"
        );
    }
}

#[test]
fn m2_armour_does_not_mitigate_gain_as_extra_elemental() {
    // Default weapon avg phys hit = 150.0. 12% gain as extra fire = 18.0 fire.
    // Enemy armour = 1500 => 50% PDR on 150 raw phys => 75.0 phys + 18.0 fire = 93.0 avg hit.
    // Default APS = 1.5 => 93.0 * 1.5 = 139.5 DPS.
    let mut build = passive_build(
        "extra_fire",
        &[("non_skill_base_physical_damage_%_to_gain_as_fire", 12.0)],
    );
    build.scenario.enemy_armour = Some(1500.0);
    let dps = complete_metrics(eval_build(build, &[CombinedDps]))[&CombinedDps];
    assert!(
        (dps - 139.5).abs() < 1e-6,
        "expected 139.5 DPS (93.0 hit * 1.5 APS), got {dps}"
    );
}

#[test]
fn m2_unknown_packless_and_invalid_inputs_fail_closed() {
    let pack = load_pack();
    let mut build = BuildSpec {
        allocated_passives: vec![999_999_999],
        equipped_bases: vec![(WeaponMain, "Metadata/Items/DoesNotExist".into())],
        ..skill("NonExistentSkill", 1)
    };
    build.scenario.enemy_level = Some(999);

    // With pack: all 4 unknown refs fail closed.
    let rep = eval_pack(&pack, build.clone(), &[CombinedDps]);
    assert!(!rep.complete);
    assert_eq!(rep.coverage_gate.unsupported.len(), 4);

    // Without pack: unresolved pack refs must also fail closed (missing_game_pack).
    assert_reason(&eval_build(build, &[CombinedDps]), "missing_game_pack");

    // Negative / NaN multipliers fail closed.
    let bad = BuildSpec {
        skill_base_multiplier: Some(-1.0),
        skill_attack_speed_multiplier: Some(f64::NAN),
        ..Default::default()
    };
    assert!(!eval_build(bad, &[CombinedDps]).complete);
}

#[test]
fn lucky_damage_hit_chance_culling_strike_and_per_stat_tags() {
    // Defy II: Lucky attack damage while surrounded -> [100, 400] => (100 + 2*400)/3 = 300.0 (not 250.0).
    let mut lucky = BuildSpec {
        weapons: vec![weapon(WeaponMain, 100.0, 400.0)],
        ..passive_build("defy", &[("attack_damage_is_lucky_if_surrounded", 1.0)])
    };
    assert_hit(lucky.clone(), 250.0);
    activate(&mut lucky, WhileSurrounded);
    assert_hit(lucky.clone(), 300.0);
    let extremes = "local_physical_damage_roll_always_min_or_max";
    lucky
        .packets
        .push(local_roll("ends", WeaponMain, extremes, 1.));
    lucky.weapons.push(weapon(WeaponOff, 100., 400.));
    lucky.scenario.enemy_armour = Some(1000.);
    // Both hands are Lucky. Only the main hand rolls the two endpoints before armour.
    let expected = [
        (MainHandAvgHit, 0.25 * 50. + 0.75 * 320.),
        (OffHandAvgHit, 225.),
    ];
    let session = pobr_core::Session::open(lucky.clone()).unwrap();
    let r = session.eval_with_sources(&[MainHandAvgHit, OffHandAvgHit]);
    for (hand, roll) in r.hit_breakdown.iter().zip([325., 300.]) {
        let t = hand.first_hit_stages.as_ref().unwrap();
        approx(t.min.after_scaling[0], 100.);
        approx(t.max.after_scaling[0], 400.);
        approx(t.pre_crit_roll[0], roll);
    }
    assert_values(lucky, expected);

    // PoE2 hit chance: base accuracy at level 90 (no class) = -6 + 6*90 = 534.
    // Adding +466 flat accuracy => 1000 vs enemy_evasion = 1000 => raw = 1250 / 1300 = 96.15% -> 96%.
    // Effective crit = 10% * 0.96 = 9.6%; avg_hit = 100 * 0.96 = 96.0.
    let mut acc = physical_with(100.0, "acc", &[("accuracy_rating", 466.0)]);
    acc.level = 90;
    acc.weapons[0].base_crit_pct = 10.0;
    acc.scenario.enemy_evasion = Some(1000.0);
    assert_values(acc.clone(), [(MainHandAvgHit, 96.0), (CritChance, 0.096)]);
    for (distance, expected) in [(20., 96.), (55., 81.), (90., 31.), (120., 31.)] {
        acc.scenario.enemy_distance = Some(distance);
        assert_hit(acc.clone(), expected);
    }
    let per = "critical_hit_damage_bonus_+1%_per_X_accuracy_rating";
    let range = [("accuracy_range_penalty_+%", -50.), (per, 333.)];
    add_passives(&mut acc, "range", &range);
    assert_values(acc.clone(), [(MainHandAvgHit, 81.), (CritMult, 2.03)]);
    add_stat(&mut acc, "global", "base_critical_strike_multiplier_+", 50.);
    acc.packets.push(item_pkt(
        "local",
        WeaponMain,
        &[("local_critical_strike_multiplier_+", 20., true)],
    ));
    assert_values(acc.clone(), [(CritMult, 1. + 1.2 * 1.53)]);
    let mut exited = acc.clone();
    add_stat(
        &mut exited,
        "exit",
        "critical_hit_damage_+%_against_enemies_exited_your_presence_recently",
        35.,
    );
    for (age, mult) in [(3.999, 1.88), (4., 1.53)] {
        set_var(&mut exited, ScenarioVar::SecondsSinceEnemyLeftPresence, age);
        assert_values(exited.clone(), [(CritMult, 1. + 1.2 * mult)]);
    }
    let local = "local_weapon_accuracy_is_unaffected_by_distance";
    acc.packets
        .push(item_pkt("main", WeaponMain, &[(local, 1., true)]));
    assert_hit(acc, 96.);

    use ConditionKey::{EnemyRare, EnemyRareOrUnique, EnemyUnique};
    let threshold = "base_culling_strike_threshold_+%";
    let vs_rare = "culling_strike_threshold_+%_vs_rare_or_unique_monsters";
    for (rarity, bonuses, skips) in [
        (Some(EnemyRareOrUnique), &[][..], 0.05),
        (None, &[], 0.35),
        (Some(EnemyUnique), &[(threshold, 25.)], 0.0625),
        (
            Some(EnemyUnique),
            &[(threshold, 25.), (vs_rare, 40.)],
            0.0825,
        ),
    ] {
        let mut b = physical_with(95., "cull", &[("kill_enemy_on_hit_if_under_10%_life", 1.)]);
        if !bonuses.is_empty() {
            add_passives(&mut b, "hunter", bonuses);
        }
        b.scenario.conditions.extend(rarity);
        assert_values(b, [(CombinedDps, 95. / (1. - skips))]);
    }
    let buff = "support_culling_strike_threshold_+%_on_cull_for_seconds_from_code";
    for (age, skips) in [(19.99, 0.12), (20., 0.10)] {
        let mut b = physical_with(
            90.,
            "link",
            &[("culling_strike_vs_rare_or_unique_enemy", 1.), (buff, 20.)],
        );
        activate(&mut b, EnemyRare);
        set_var(&mut b, ScenarioVar::SecondsSinceSupportedCull, age);
        assert_values(b, [(CombinedDps, 90. / (1. - skips))]);
    }

    let mut dual = physical(100.);
    dual.weapons[0].base_crit_pct = 10.;
    dual.weapons.push(WeaponSpec {
        slot: WeaponOff,
        ..main_hand(100., 1., 30.)
    });
    dual.scenario.apply_crit_average = true;
    add_stat(
        &mut dual,
        "crit",
        "support_critical_damage_critical_strike_chance_+%_final",
        -20.,
    );
    let expected = [
        (CritChance, 0.16),
        (MainHandAvgHit, 108.),
        (OffHandAvgHit, 124.),
        (CombinedDps, 116.),
    ];
    assert_values(dual, expected);

    // Shield armour PerStat scaling (`attack_damage_+%_per_75_armour_or_evasion_on_shield`):
    // 300 shield armour => 4 steps * 10% = +40% inc attack damage => 100 -> 140.
    // A displayed shield value is also sufficient in a packless snapshot.
    let shield = "Metadata/Items/Armours/Shields/ShieldStr1";
    let shield_scale = BuildSpec {
        item_armour_overrides: vec![armour_override(Shield, shield, 300.0, 25.0)],
        ..physical_with(
            100.0,
            "sh",
            &[("attack_damage_+%_per_75_armour_or_evasion_on_shield", 10.0)],
        )
    };
    assert_hit(shield_scale, 140.0);
}

#[test]
fn glory_tracks_each_skill_without_boosting_auras_from_obsolete_valour() {
    let (war, dread) = ("WarBannerPlayer", "DreadBannerPlayer");
    let mut b = BuildSpec {
        active_buffs: [war, dread].map(level_20).into(),
        allocated_passives: vec![10371, 43791],
        ..passive_build("gen", &[("glory_generation_+%_for_banners", 20.)])
    };
    link_buff(&mut b, war, "SupportGloryOnKillPlayer");
    link_buff(&mut b, war, "SupportDaressosPassionPlayer");
    activate(&mut b, BannerPlanted);
    set_var(&mut b, ScenarioVar::BannerValour, 50.);
    let r = pack_eval(b.clone(), &[MainHandAvgHit, GloryGenMult]);
    approx(r.metrics[&MainHandAvgHit], 150. * 1.25);
    approx(r.metrics[&GloryGenMult], 120.);
    for (id, cost) in [(war, 50.), (dread, 100.)] {
        let v = &r.buff_stats[id];
        approx(v["required_glory"], cost);
        approx(v["maximum_glory"], 2. * cost);
        approx(v["glory_on_expiry"], 0.15 * cost);
        approx(v["glory_per_second"], 6.);
        approx(v["glory_per_attack_hit_power_pct"], 120.);
    }
    approx(r.buff_stats[war]["glory_per_kill"], 1.2);
    assert!(!r.buff_stats[dread].contains_key("glory_per_kill"));
    activate(&mut b, ConditionKey::EnemyUnique);
    b.skill_level = Some(level_20("HammerOfTheGodsPlayer"));
    let r = pack_eval(b, &[]);
    approx(r.skill_use["required_glory"], 20.);
    approx(r.skill_use["glory_per_heavy_stun_power_pct"], 100.);
    approx(r.buff_stats[war]["glory_per_attack_hit_power_pct"], 60.);
}

#[test]
fn scaling_supports_read_the_socketed_level_after_gem_bonuses() {
    use ConditionKey::{EnemyUnique, HasIceBite, StunnedEnemyRecently};
    use ScenarioVar::{
        SecondsSinceCombustionKill, SecondsSinceSupportedElectrocute as Electrocute,
        SecondsSinceSupportedFreeze as Freeze, SecondsSinceSupportedShock as Shock,
    };
    let mut b = physical_with(100., "level", &[("all_skill_gem_level_+", 1.)]);
    assert_reason(
        &pack_eval(b.clone(), &[MainHandAvgHit]),
        "missing_skill_target",
    );
    let herald = "HeraldOfAshPlayer";
    b.active_buffs.push((herald.into(), 19));
    link_buff(&mut b, herald, "SupportCombustionPlayer");
    for (time, hit) in [(0., 134.), (8., 100.)] {
        set_var(&mut b, SecondsSinceCombustionKill, time);
        assert_pack_hit(b.clone(), hit);
    }
    let mut staff = physical(100.);
    staff.skill_level = Some(("MeleeQuarterstaffPlayer".into(), 23));
    let shock = "SupportInnervatePlayer";
    let ice = "SupportIceBitePlayer";
    let unique = Some(EnemyUnique);
    let active = Some(HasIceBite);
    for (gem, times, condition, hit) in [
        (shock, vec![], None, 361.),
        (shock, vec![(Shock, 0.)], None, 451.25),
        (shock, vec![(Shock, 5.), (Electrocute, 4.99)], None, 451.25),
        (shock, vec![(Shock, 1.), (Electrocute, 1.)], None, 451.25),
        (shock, vec![(Shock, 5.)], None, 361.),
        (ice, vec![(Freeze, 0.)], None, 451.25),
        (ice, vec![(Freeze, 6.)], None, 361.),
        (ice, vec![(Freeze, 6.)], unique, 451.25),
        (ice, vec![(Freeze, 9.)], unique, 361.),
        (ice, vec![], active, 451.25),
        (ice, vec![(Freeze, 6.)], active, 361.),
    ] {
        let mut b = with_support(staff.clone(), gem);
        b.scenario.vars.extend(times);
        b.scenario.conditions.extend(condition);
        assert_pack_hit(b, hit);
    }
    let mut shield = with_support(skill("ShieldChargePlayer", 20), "SupportVanguardPlayerTwo");
    activate(&mut shield, StunnedEnemyRecently);
    approx(pack_metric(shield, GuardPool), 66.);
}

#[test]
fn secondary_exposure_needs_a_matching_event_on_its_own_hit() {
    let ice = "HeraldOfIcePlayer";
    let mut b = fire_spell();
    b.scenario.enemy_resists[1] = 50.;
    b.active_buffs.push(level_20(ice));
    set_var(&mut b, ScenarioVar::SecondsSinceSupportedIgnite, 0.);
    set_var(&mut b, ScenarioVar::SecondsSinceSupportedFreeze, 0.);
    let run = |b| pack_eval(b, &[MainHandAvgHit]);
    link_buff(&mut b, ice, "SupportPotentExposurePlayer");
    let mut armed = b.clone();
    common::equip_bow(&mut armed);
    assert_rejected_stat(&run(armed), "unmodeled_buff_support", "exposure_effect_+%");
    for link in ["SupportAddedFireDamagePlayer", "SupportFireExposurePlayer"] {
        link_buff(&mut b, ice, link);
    }
    approx(run(b.clone()).metrics[&MainHandAvgHit], 50.);
    common::equip_bow(&mut b);
    assert_pack_hit(b.clone(), 89.);
    link_buff(&mut b, ice, "SupportColdExposurePlayer");
    let r = run(b.clone());
    assert_reason(&r, "unmodeled_buff_support");
    assert!(!r.buff_stats[ice].contains_key("exposure_on_freeze_seconds"));
    assert!(
        !r.relevant_vars
            .contains(&ScenarioVar::SecondsSinceSupportedFreeze)
    );
    approx(r.metrics[&MainHandAvgHit], 89.);
    link_buff(&mut b, ice, "SupportElementalFocusPlayer");
    let r_focus = run(b);
    approx(r_focus.metrics[&MainHandAvgHit], 50.);
    assert!(
        !r_focus
            .relevant_vars
            .contains(&ScenarioVar::SecondsSinceSupportedIgnite)
    );
}

#[test]
fn strongest_active_exposure_applies_to_the_enemy_once() {
    let banner = "WarBannerReservationPlayer";
    let herald = "HeraldOfAshPlayer";
    let mut b = BuildSpec {
        base_armour: 10_999.,
        minion: Some(pobr_core::MinionSpec {
            base_damage: 100.,
            base_aps: 1.,
            base_crit_pct: 0.,
            damage_type: Some(DamageType::Cold),
            ..Default::default()
        }),
        active_buffs: [banner, herald].map(level_20).into(),
        ..fire_spell()
    };
    link_buff(&mut b, banner, "SupportRefractionPlayerThree");
    link_buff(&mut b, herald, "SupportFireExposurePlayer");
    link_buff(&mut b, herald, "SupportPotentExposurePlayer");
    b.scenario.enemy_resists[1..3].fill(50.);
    b.scenario.enemy_ailment_threshold = Some(1.);
    activate(&mut b, BannerPlanted);
    let run = |b| pack_eval(b, &[MainHandAvgHit, MinionDps, IgniteDps]);
    let first = run(b.clone());
    approx(first.metrics[&MainHandAvgHit], 50.);
    let burn = "ignite_dps_per_100_overkill";
    approx(first.buff_stats[herald][burn], 49. * 0.2 * 0.5);
    b.active_buff_qualities.push(level_20(herald));
    link_buff(&mut b, herald, "SupportDeadlyIgnitesPlayerThree");
    link_buff(&mut b, herald, "SupportIgnitePlayerThree");
    activate(&mut b, ConditionKey::EnemyInBanner);
    for (t, hit) in [(7.99, 89.), (8., 70.)] {
        set_var(&mut b, ScenarioVar::SecondsSinceSupportedIgnite, t);
        let r = checked(run(b.clone()));
        approx(r.metrics[&MainHandAvgHit], hit);
        approx(r.metrics[&MinionDps], hit);
        approx(r.metrics[&IgniteDps], hit * 0.2);
        approx(r.buff_stats["WarBannerPlayer"]["banner_exposure_pct"], 20.);
        let ash = &r.buff_stats[herald];
        approx(ash["overkill_threshold_pct"], 20.);
        approx(ash["supported_elemental_hit_mult"], 60.);
        approx(ash[burn], 54. * 0.2 * 2.5 * 1.3 * hit / 100.);
        approx(ash["ignite_duration_seconds"], 5. / 1.3);
    }
    let mut armoured = b.clone();
    add_stat(&mut b, "nearby", "enemies_in_presence_have_exposure", 1.);
    for (distance, expected) in [(40., 80.), (41., 70.)] {
        b.scenario.enemy_distance = Some(distance);
        approx(run(b.clone()).metrics[&MainHandAvgHit], expected);
    }
    armoured.base_armour = 30_000.;
    approx(run(armoured.clone()).metrics[&MainHandAvgHit], 100.);
    use ConditionKey::{EnemyMagic, EnemyRare, EnemyUnique};
    for (rarity, hit) in [(EnemyMagic, 92.5), (EnemyRare, 85.), (EnemyUnique, 75.)] {
        let enemy = with_condition(&armoured, rarity, true);
        approx(run(enemy).metrics[&MainHandAvgHit], hit);
    }
}

#[test]
fn pinnacle_uses_the_limit_after_equipment_and_pool_conditions_settle() {
    use ScenarioVar::{PowerCharges, SecondsSincePinnacleOfPower};
    let power = "PinnacleOfPowerPlayer";
    let mut b = skill("ArcPlayer", 20);
    b.active_buffs.push(level_20(power));
    set_var(&mut b, SecondsSincePinnacleOfPower, 0.);
    b.use_max_charges[0] = true;
    add_passives(
        &mut b,
        "limits",
        &[
            ("body_armour_grants_max_power_charges", 1.),
            ("max_power_charges_while_on_low_life", 2.),
        ],
    );
    let run = |b| pack_eval(b, &[MaxPowerCharges, MainHandAvgHit]);
    for expected in [3., 4., 6.] {
        if expected == 4. {
            b.item_armour_overrides.push(armour_override(
                SlotKind::Armour,
                "/BodyArmours/test",
                0.,
                0.,
            ));
        }
        if expected == 6. {
            set_var(&mut b, ScenarioVar::MissingLifePct, 80.);
        }
        let r = checked(run(b.clone()));
        approx(r.metrics[&MaxPowerCharges], expected);
        approx(r.buff_stats[power]["more_elemental_pct"], 15. * expected);
        assert_eq!(
            r.scenario_sources[&PowerCharges],
            pobr_core::ScenarioSource::Derived
        );
    }
    b.use_max_charges[0] = false;
    set_var(&mut b, PowerCharges, 3.);
    assert_reason(&run(b), "requires_max_power_charges");
}

#[test]
fn spell_buffs_use_paid_cost_whole_stages_and_charge_windows() {
    use ScenarioVar::{
        PowerCharges, RestorationStages, SecondsSinceInsideManaTempest as Storm,
        SecondsSincePinnacleOfPower as Power, SigilStages,
    };
    let (storm, power) = ("ManaTempestPlayer", "PinnacleOfPowerPlayer");
    let metrics = [MainHandAvgHit, IgniteDps, Armour, Evasion, MaxEs, LifeRegen];
    let run = |b| pack_eval(b, &metrics);
    let mut b = skill("ArcPlayer", 20);
    b.scenario.enemy_ailment_threshold = Some(1.);
    b.active_buffs = [storm, power, "SigilOfPowerPlayer", "SacredGroundPlayer"]
        .map(level_20)
        .into();
    b.active_buff_qualities.push(level_20(storm));
    link_buff(&mut b, power, "SupportHeightenedChargesPlayer");
    b.base_armour = 100.;
    b.base_evasion = 100.;
    b.base_es = 100.;
    let base = checked(run(b.clone()));
    approx(base.metrics[&MainHandAvgHit], 308.);
    assert_eq!(
        base.scenario_sources[&Storm],
        pobr_core::ScenarioSource::Assumed
    );
    approx(base.metrics[&IgniteDps], 0.);
    b.scenario.vars.extend([
        (PowerCharges, 3.),
        (RestorationStages, 2.),
        (SigilStages, 1.),
    ]);
    for (t, gain, more) in [
        (0., 1.78, 1.5625),
        (3.99, 1.78, 1.5625),
        (4., 1., 1.5625),
        (12., 1., 1.),
    ] {
        b.scenario.vars.extend([(Storm, t), (Power, t)]);
        let r = checked(run(b.clone()));
        approx(r.metrics[&MainHandAvgHit], 308. * 1.14 * gain * more);
        assert_eq!(r.metrics[&IgniteDps] > 0., t < 12.);
        approx(
            r.buff_stats[storm]["added_drain_per_use"],
            if t == 0. { 24.3 } else { 0. },
        );
        for id in [Armour, Evasion, MaxEs] {
            approx(r.metrics[&id], base.metrics[&id] * 1.28);
        }
        approx(
            r.metrics[&LifeRegen],
            base.metrics[&LifeRegen] + 2600. / 60.,
        );
    }
    set_var(&mut b, Power, 0.);
    let mut blocked = b.clone();
    link_buff(&mut blocked, power, "SupportChargeInhibitionPlayer");
    assert_reason(&run(blocked), "requires_max_power_charges");
    let r = run(with_support(b.clone(), "SupportChargeInhibitionPlayer"));
    approx(r.buff_stats[power]["more_elemental_pct"], 56.25);
    b.scenario
        .vars
        .extend([(PowerCharges, 2.), (SigilStages, 5.)]);
    let r = run(b);
    assert_reason(&r, "invalid_event_input");
    assert_reason(&r, "requires_max_power_charges");
    approx(r.metrics[&MainHandAvgHit], 308.);
    approx(r.metrics[&IgniteDps], 0.);
    for (id, gain) in [("LightningBoltPlayer", 0.), ("IceShotPlayer", 78.)] {
        let mut b = skill(id, 20);
        set_var(&mut b, Storm, 0.);
        assert_reason(&run(b.clone()), "missing_buff_source");
        b.active_buffs.push(level_20(storm));
        approx(run(b.clone()).buff_stats[storm]["tempest_gain_pct"], 0.);
        add_stat(&mut b, "attacks", "mana_tempest_affects_attacks", 1.);
        approx(run(b).buff_stats[storm]["tempest_gain_pct"], gain);
    }
}

#[test]
fn secondary_frost_bomb_keeps_its_own_detonation_time_and_hit() {
    let bomb = "FrostBombPlayer";
    let mut b = fire_spell();
    b.scenario.enemy_level = Some(1);
    b.active_buffs.push(level_20(bomb));
    set_var(&mut b, ScenarioVar::FrostBombPulses, 0.);
    let base = checked(pack_eval(b.clone(), &[MainHandAvgHit]));
    let row = &base.buff_stats[bomb];
    approx(row["detonation_time_seconds"], 4.);
    approx(row["spell_action_distance_inc_pct"], 400.);
    approx(row["infinite_infusion_pickup_range"], 1.);
    assert!(row["main_hand_avg_hit"] > 0.);
    for (support, time, damage) in [
        ("SupportShortFusePlayer", 2.4, 1.),
        ("SupportShortFusePlayerTwo", 0.8, 0.7),
        ("SupportLongFusePlayerTwo", 6.8, 1.35),
    ] {
        let mut linked = b.clone();
        link_buff(&mut linked, bomb, support);
        let actual = checked(pack_eval(linked, &[MainHandAvgHit]));
        let projected = &actual.buff_stats[bomb];
        approx(projected["detonation_time_seconds"], time);
        approx(
            projected["main_hand_avg_hit"],
            row["main_hand_avg_hit"] * damage,
        );
        approx(
            actual.metrics[&MainHandAvgHit],
            base.metrics[&MainHandAvgHit],
        );
        assert_eq!(
            actual.skill_use["pulse_exposure_pct"],
            base.skill_use["pulse_exposure_pct"]
        );
        assert!(!actual.skill_use.contains_key("detonation_time_seconds"));
        let main = checked(pack_eval(
            with_support(skill(bomb, 20), support),
            &[MainHandAvgHit],
        ));
        approx(main.skill_use["detonation_time_seconds"], time);
        approx(
            main.metrics[&MainHandAvgHit],
            pack_metric(skill(bomb, 20), MainHandAvgHit) * damage,
        );
    }
}

#[test]
fn secondary_attack_speed_and_chill_slow_belong_to_their_own_actions() {
    let arrow = "ElectrocutingArrowPlayer";
    let bomb = "FrostBombPlayer";
    let mut b = fire_spell();
    common::equip_bow(&mut b);
    b.active_buffs.extend([level_20(arrow), level_20(bomb)]);
    set_var(&mut b, ScenarioVar::SecondsSinceRodAttached, 0.);
    let base = checked(pack_eval(b.clone(), &[MainHandAvgHit, CombinedDps]));
    link_buff(&mut b, arrow, "SupportRapidAttacksPlayer");
    link_buff(&mut b, bomb, "SupportSlowPotencyPlayer");
    let r = checked(pack_eval(b, &[MainHandAvgHit, CombinedDps]));
    assert_eq!(r.metrics, base.metrics);
    approx(base.buff_stats[arrow]["attack_speed_mult"], 100.);
    approx(base.buff_stats[bomb]["chill_slow_mult"], 100.);
    approx(r.buff_stats[arrow]["attack_speed_mult"], 115.);
    approx(r.buff_stats[bomb]["chill_slow_mult"], 115.);
    for (skill, key) in [
        (bomb, "chill_magnitude_hit"),
        (bomb, "main_hand_avg_hit"),
        (arrow, "main_hand_avg_hit"),
    ] {
        assert!(base.buff_stats[skill][key] > 0.);
        approx(r.buff_stats[skill][key], base.buff_stats[skill][key]);
    }
    assert!(!r.buff_stats[bomb].contains_key("attack_speed_mult"));
    assert!(!r.skill_use.contains_key("chill_slow_mult"));
}

#[test]
fn observed_jolts_affect_lightning_taken_once_even_after_electrocution() {
    let arrow = "ElectrocutingArrowPlayer";
    let sup = "SupportProlongedElectrocutionPlayer";
    let mut b = BuildSpec {
        spell_base: Some(spell(&[DamageType::Lightning, DamageType::Fire], 100.)),
        ..Default::default()
    };
    common::equip_bow(&mut b);
    add_stat(
        &mut b,
        "electrocute",
        "base_lightning_damage_can_electrocute",
        1.,
    );
    b.active_buffs.push(level_20(arrow));
    set_var(&mut b, ScenarioVar::SecondsSinceRodAttached, 30.);
    set_var(&mut b, ScenarioVar::SecondsSinceSupportedElectrocute, 4.);
    let base = checked(pack_eval(b.clone(), &[MainHandAvgHit]));
    link_buff(&mut b, arrow, sup);
    let inspect = |b| pack_eval(b, &[MainHandAvgHit]);
    for stacks in [None, Some(-1.), Some(1.5), Some(7.)] {
        let mut missing = b.clone();
        if let Some(v) = stacks {
            set_var(&mut missing, ScenarioVar::JoltStacks, v);
        }
        let r = inspect(missing);
        assert_reason(&r, "missing_scenario_input:jolt_stacks");
        assert!(r.relevant_vars.contains(&ScenarioVar::JoltStacks));
        assert_eq!(r.metrics, base.metrics);
    }
    for n in [0., 1., 6.] {
        set_var(&mut b, ScenarioVar::JoltStacks, n);
        let r = checked(inspect(b.clone()));
        approx(
            r.metrics[&MainHandAvgHit],
            base.metrics[&MainHandAvgHit] + n * 5.,
        );
        approx(
            r.buff_stats[arrow]["electrocute_duration_seconds"],
            base.buff_stats[arrow]["electrocute_duration_seconds"] * 1.25,
        );
    }
    let mut main = skill("ArcPlayer", 20);
    set_var(&mut main, ScenarioVar::JoltStacks, 6.);
    add_stat(
        &mut main,
        "electrocute",
        "base_lightning_damage_can_electrocute",
        1.,
    );
    let hit = |b| checked(inspect(b)).metrics[&MainHandAvgHit];
    let expected = hit(main.clone()) * 1.3;
    link_main_support(&mut main, sup);
    approx(hit(main.clone()), expected);
    common::equip_bow(&mut main);
    main.active_buffs.push(level_20(arrow));
    link_buff(&mut main, arrow, sup);
    set_var(&mut main, ScenarioVar::SecondsSinceRodAttached, 30.);
    let duplicated = inspect(main);
    assert_reason(&duplicated, "duplicate_global_support");
    approx(duplicated.metrics[&MainHandAvgHit], expected);
}

#[test]
fn secondary_debuffs_require_an_eligible_target_and_their_own_event() {
    use ScenarioVar::{FrostBombPulses as Pulses, SecondsSinceRodAttached as Rod};
    let (bomb, arrow) = ("FrostBombPlayer", "ElectrocutingArrowPlayer");
    let mut b = fire_spell();
    b.scenario.enemy_level = Some(72);
    b.scenario.enemy_resists[1] = 50.;
    b.scenario.enemy_exposures[1] = -30.;
    b.active_buffs.push((bomb.into(), 14));
    b.active_buff_qualities.push(level_20(bomb));
    link_buff(&mut b, bomb, "SupportPotentExposurePlayer");
    let inspect = |build| {
        pobr_core::Session::open_with_pack(build, load_pack())
            .unwrap()
            .eval_with_sources(&[MainHandAvgHit])
    };
    let original = inspect(b.clone());
    let key = "buff_support:FrostBombPlayer:SupportPotentExposurePlayer";
    assert_eq!(
        original.source_routes["active_buff:FrostBombPlayer:14"],
        [
            pobr_core::SourceRoute::NeedsInput { var: Pulses },
            pobr_core::SourceRoute::BuffGem {
                target: bomb.into(),
                level: 14,
                quality: 20
            }
        ]
    );
    assert!(!original.skill_use.contains_key("pulse_exposure_pct"));
    assert_eq!(
        original.source_routes[key],
        [pobr_core::SourceRoute::BuffLink {
            target: bomb.into()
        }]
    );
    let hit = |b| pack_metric(b, MainHandAvgHit);
    let mut unobserved = b.clone();
    add_stat(&mut unobserved, "limit", "orb_skill_limit_+", 1.);
    link_buff(&mut unobserved, bomb, "SupportIncreaseLimitPlayer");
    add_stat(&mut unobserved, "timer", "skill_detonation_time_+%", 25.);
    let r = checked(pack_eval(unobserved.clone(), &[MainHandAvgHit]));
    approx(r.metrics[&MainHandAvgHit], 80.);
    approx(r.buff_stats[bomb]["skill_limit"], 3.);
    approx(r.buff_stats[bomb]["detonation_time_seconds"], 5.);
    approx(r.buff_stats[bomb]["spell_action_distance_inc_pct"], 400.);
    approx(r.buff_stats[bomb]["infinite_infusion_pickup_range"], 1.);
    assert!(!r.skill_use.contains_key("detonation_time_seconds"));
    assert!(r.relevant_vars.contains(&Pulses));
    let base_hit = r.buff_stats[bomb]["main_hand_avg_hit"];
    assert!(base_hit > 0.);
    for (support, time, damage) in [
        ("SupportShortFusePlayerTwo", 1., 0.7),
        ("SupportLongFusePlayer", 7., 1.3),
    ] {
        let mut linked = unobserved.clone();
        link_buff(&mut linked, bomb, support);
        let r = checked(pack_eval(linked, &[MainHandAvgHit]));
        approx(r.buff_stats[bomb]["main_hand_avg_hit"], base_hit * damage);
        approx(r.buff_stats[bomb]["detonation_time_seconds"], time);
        approx(r.metrics[&MainHandAvgHit], 80.);
    }
    for (n, expected) in [(0., 89.), (1., 91.6)] {
        set_var(&mut b, Pulses, n);
        approx(hit(b.clone()), expected);
    }
    set_var(&mut b, Pulses, 20.);
    let before = pack_eval(b.clone(), &[MainHandAvgHit]);
    let inspected = inspect(b.clone());
    assert_eq!(
        inspected.source_routes[key],
        [pobr_core::SourceRoute::BuffLink {
            target: bomb.into()
        }]
    );
    assert_eq!(inspected.coverage_gate, before.coverage_gate);
    assert_eq!(inspected.metrics, before.metrics);
    assert!(before.source_routes.is_empty());
    assert!(
        serde_json::to_value(&before)
            .unwrap()
            .get("source_routes")
            .is_none()
    );
    approx(before.metrics[&MainHandAvgHit], 128.);
    let mut extra = b.clone();
    link_buff(&mut extra, bomb, "SupportIncreaseLimitPlayer");
    let r = pack_eval(extra, &[MainHandAvgHit]);
    assert_same_unsupported(&r, &before);
    approx(before.buff_stats[bomb]["skill_limit"], 1.);
    approx(r.buff_stats[bomb]["skill_limit"], 2.);
    approx(r.metrics[&MainHandAvgHit], 128.);
    activate(&mut b, ConditionKey::EnemyUnique);
    approx(hit(b.clone()), 89.);
    b.scenario.enemy_level = Some(73);
    let r = pack_eval(b, &[MainHandAvgHit]);
    assert_reason(&r, "enemy_above_level_limit");
    approx(r.metrics[&MainHandAvgHit], 65.);

    let mut main = with_support(skill(bomb, 20), "SupportPotentExposurePlayer");
    main.scenario.enemy_level = Some(82);
    main.scenario.enemy_resists[2] = 50.;
    set_var(&mut main, Pulses, 0.);
    // The same group can remain in the document after switching main skills.
    main.active_buffs.push(level_20(bomb));
    link_buff(&mut main, bomb, "SupportPotentExposurePlayer");
    approx(hit(main), 298. * 0.89);

    let mut b = fire_spell();
    b.active_buffs.push(level_20(arrow));
    b.active_buff_qualities.push(level_20(arrow));
    approx(hit(b.clone()), 100.);
    for (age, expected) in [(25., 100.), (24.99, 130.), (0., 130.)] {
        set_var(&mut b, Rod, age);
        approx(hit(b.clone()), expected);
    }
    let attached = pack_eval(b.clone(), &[]);
    for flag in ["cannot_chain", "cannot_pierce"] {
        approx(attached.buff_stats[arrow][flag], 1.);
    }
    b.minion = Some(pobr_core::MinionSpec {
        base_damage: 100.,
        base_aps: 1.,
        base_crit_pct: 0.,
        ..Default::default()
    });
    let r = pack_eval(b.clone(), &[MinionDps]);
    approx(r.metrics[&MinionDps], 130.);
    approx(r.skill_use["electrocute_buildup_hit"], 30.);
    activate(&mut b, ConditionKey::EnemyElectrocuted);
    approx(hit(b.clone()), 100.);
    b.active_buffs.clear();
    assert_reason(&pack_eval(b, &[MainHandAvgHit]), "missing_debuff_source");
}

#[test]
fn barrage_comparison_keeps_independent_empowerment_and_recovery() {
    let barrage = "BarragePlayer";
    let metrics = [MainHandAvgHit, CombinedDps, CombinedAps];
    let run = |build| {
        let session = pobr_core::Session::open_with_pack(build, load_pack()).unwrap();
        let plain = session.eval(&metrics);
        assert!(plain.barrage_comparison.is_none());
        let report = session.eval_with_sources(&metrics);
        assert_eq!(report.metrics, plain.metrics);
        assert_eq!(report.complete, plain.complete);
        report
    };
    let mut shot = physical_with(100., "bonus", &[("empowered_attack_damage_+%", 100.)]);
    shot.skill_level = Some(level_20("IceShotPlayer"));
    let ordinary = checked(run(shot.clone()));
    assert!(ordinary.barrage_comparison.is_none());
    shot.active_buffs.push(level_20(barrage));
    let selected = checked(run(shot.clone()));
    let pair = selected.barrage_comparison.unwrap();
    assert_eq!(pair.buff_id, barrage);
    assert!(!pair.without_barrage.empowered);
    assert!(pair.with_barrage.empowered);
    approx(
        pair.without_barrage.first_hit,
        ordinary.metrics[&MainHandAvgHit],
    );
    approx(pair.without_barrage.damage_per_use, 344.);
    approx(pair.with_barrage.first_hit, 688.);
    approx(pair.with_barrage.expected_repeats, 2.);
    approx(pair.with_barrage.damage_per_use, 1376.);
    approx(pair.with_barrage.uses_per_second, 0.9);
    let cooldown = 2. + 4.1 / 0.9;
    approx(pair.cooldown_seconds.unwrap(), cooldown);
    approx(pair.recharge_per_second, 1. / (199. * 0.033));
    approx(pair.stored_uses, 1.);
    approx(selected.skill_use["mana_cost"], 40.);
    approx(selected.buff_stats[barrage]["mana_cost"], 51.);

    for (support, recovery, capacity, mana) in [
        ("SupportCooldownRecoveryPlayerTwo", 1.4, 1., 66.),
        ("SupportUhtredsConstellation", 0.5, 3., 76.),
    ] {
        let mut linked = shot.clone();
        link_buff(&mut linked, barrage, support);
        let r = checked(run(linked));
        let p = r.barrage_comparison.unwrap();
        assert_eq!(p.without_barrage, pair.without_barrage);
        assert_eq!(p.with_barrage, pair.with_barrage);
        approx(p.stored_uses, capacity);
        approx(p.cooldown_seconds.unwrap(), cooldown / recovery);
        approx(
            p.recharge_per_second,
            1. / ((cooldown / recovery / 0.033).ceil() * 0.033),
        );
        approx(r.buff_stats[barrage]["mana_cost"], mana);
        approx(r.skill_use["mana_cost"], 40.);
    }
    let mut cast = shot.clone();
    link_buff(&mut cast, barrage, "SupportRapidCastingPlayerTwo");
    let r = checked(run(cast));
    approx(r.buff_stats[barrage]["cast_time_seconds"], 0.7 / 1.2);
    assert_eq!(r.barrage_comparison.unwrap(), pair);

    for manual in [true, false] {
        let mut active = shot.clone();
        if manual {
            activate(&mut active, ConditionKey::EmpoweredAttack);
        } else {
            add_stat(&mut active, "all", "all_attacks_count_as_exerted", 1.);
        }
        let p = checked(run(active)).barrage_comparison.unwrap();
        assert!(p.without_barrage.empowered);
        approx(p.without_barrage.damage_per_use, 688.);
        assert_eq!(p.with_barrage, pair.with_barrage);
    }
    let mut locked = shot.clone();
    locked.base_es = 500.;
    locked.allocated_passives.push(28431);
    link_buff(&mut locked, barrage, "SupportBloodMagicPlayer");
    let r = run(locked.clone());
    approx(r.buff_stats[barrage]["life_cost"], 51.);
    assert!(r.barrage_comparison.is_none());
    set_var(&mut locked, ScenarioVar::MissingEnergyShieldPct, 100.);
    assert!(run(locked).barrage_comparison.is_some());

    let mut stalled = shot.clone();
    add_stat(&mut stalled, "timer", "base_cooldown_speed_+%", -100.);
    let p = checked(run(stalled)).barrage_comparison.unwrap();
    assert_eq!(p.cooldown_seconds, None);
    approx(p.recharge_per_second, 0.);
    approx(p.stored_uses, 1.);
    let mut triggered = shot.clone();
    triggered.fixed_trigger_rate = Some(2.);
    assert!(run(triggered).barrage_comparison.is_none());

    shot.scenario.projectile = Some(pobr_core::ProjectilePath {
        chained: 1,
        ..Default::default()
    });
    let invalid = run(shot);
    assert_reason(&invalid, "impossible_projectile_path");
    assert!(invalid.barrage_comparison.is_none());
    let mut spark = skill("SparkPlayer", 20);
    spark.active_buffs.push(level_20(barrage));
    assert!(run(spark).barrage_comparison.is_none());
}

#[test]
fn granted_cooldowns_and_stored_uses_stay_on_their_skill() {
    let curse = "ElementalWeaknessPlayer";
    let barrage = "BarragePlayer";
    let expanse = "SupportExpansePlayer";
    let mut b = BuildSpec {
        linked_supports: vec![expanse.into()],
        active_buffs: [curse, barrage].map(level_20).into(),
        ..skill("LightningBoltPlayer", 20)
    };
    link_buff(&mut b, curse, expanse);
    link_buff(&mut b, barrage, "SupportUhtredsConstellation");
    let run = |b, rate, uses| {
        let r = pack_eval(b, &[CombinedAps, CooldownUses]);
        approx(r.metrics[&CombinedAps], rate);
        approx(r.metrics[&CooldownUses], uses);
        r
    };
    let r = run(b.clone(), 1. / (243. * 0.033), 1.);
    approx(r.buff_stats[curse]["interval_seconds"], 8.);
    let stats = &r.buff_stats[barrage];
    approx(stats["cooldown_uses"], 3.);
    approx(stats["interval_seconds"], 4.);
    let b = with_support(b, "SupportSecondWindPlayerTwo");
    let r = run(b, 1. / (405. * 0.033), 2.);
    assert!(!r.skill_use.contains_key("life_on_cooldown"));

    let mut shot = physical(100.);
    shot.skill_level = Some(level_20("IceShotPlayer"));
    shot.active_buffs.push(level_20(curse));
    link_buff(&mut shot, curse, "SupportHayoxisBindingPlayer");
    let mut shot = with_support(shot, "SupportBreachlordsAmalgam");
    let r = run(shot.clone(), 1. / 6.006, 3.);
    approx(r.buff_stats[curse]["interval_seconds"], 2.);
    let revolt = "SupportZarokhsRevoltPlayer";
    let refutation = "RefutationPlayer";
    shot.active_buffs.push((refutation.into(), 1));
    link_buff(&mut shot, refutation, revolt);
    link_buff(&mut shot, curse, revolt);
    let r = pack_eval(shot, &[CombinedAps]);
    approx(r.buff_stats[curse]["interval_seconds"], 10.);
    approx(r.buff_stats[refutation]["interval_seconds"], 11.9);
    let metrics = [CombinedAps, HitDps, MainHandAvgHit, AreaOfEffect];
    for (support, casts, echoes, area) in [
        (Some("SupportZarokhsRefrainPlayer"), 1. / 5.016, 3., 140.),
        (Some("SupportSpellEchoPlayer"), 0.7 / 2.4, 1., 140.),
        (None, 1. / 2.4, 0.1, 100.),
    ] {
        let mut b = skill("CometPlayer", 20);
        b.skill_quality = 20;
        b.linked_supports.extend(support.map(String::from));
        let r = pack_eval(b, &metrics);
        let speed = casts * (1. + echoes);
        approx(r.metrics[&CombinedAps], casts);
        approx(r.metrics[&HitDps], r.metrics[&MainHandAvgHit] * speed);
        approx(r.metrics[&AreaOfEffect], 100.);
        approx(r.skill_use["hit_rate"], speed);
        approx(r.skill_use["echo_chance_pct"], 10.);
        approx(r.skill_use["echo_area_mult"], area);
        approx(r.skill_use["spell_echoes"], echoes);
    }
    let wind = "SupportSecondWindPlayerThree";
    let mut b = skill("LightningBoltPlayer", 20);
    b.linked_supports = vec![expanse.into(), wind.into()];
    for id in ["DemonFormPlayer", "ConvalescencePlayer"] {
        b.active_buffs.push(level_20(id));
        link_buff(&mut b, id, wind);
    }
    let r = checked(pack_eval(b, &[MaxLife]));
    let recovery = |seconds: f64| r.metrics[&MaxLife] * seconds / (0.6 * 100.);
    approx(r.skill_use["life_on_cooldown"], recovery(8.));
    for (id, seconds) in [("DemonFormPlayer", 15.), ("ConvalescenceActivePlayer", 30.)] {
        approx(r.buff_stats[id]["life_on_cooldown"], recovery(seconds));
    }
    let blessing = "TimeOfNeedPlayer";
    let mut b = skill(blessing, 20);
    let (frenzy, banner) = ("CombatFrenzyPlayer", "CulturalBannerMarakethPlayer");
    b.active_buffs = [frenzy, banner].map(level_20).into();
    add_stat(&mut b, "timer", "base_cooldown_speed_+%", 50.);
    add_stat(&mut b, "regen", "life_regeneration_rate_+%", 100.);
    let r = assert_pack(b.clone(), [(LifeRegen, 0.)]);
    approx(r.buff_stats[blessing]["interval_seconds"], 8.1 / 1.5);
    approx(r.buff_stats[blessing]["life_per_repeat"], 628.);
    approx(r.buff_stats[banner]["interval_seconds"], 2.1 / 1.5);
    approx(r.buff_stats[banner]["secondary_interval_seconds"], 1. / 1.5);
    approx(r.buff_stats[frenzy]["interval_seconds"], 6.1);
    assert!(!r.buff_stats[frenzy].contains_key("cooldown_recovery_mult"));

    let pact = "CovenantOfGhorrPlayer";
    b.active_buffs.push(level_20(pact));
    b.active_buff_qualities.push(level_20(pact));
    link_buff(&mut b, pact, wind);
    let r = pack_eval(b, &[MaxLife]);
    let seconds = 15. / (1.5 * 0.6);
    approx(r.buff_stats[pact]["area_mult"], 120.);
    approx(r.buff_stats[pact]["interval_seconds"], 2. / (1.5 * 0.6));
    approx(r.buff_stats[pact]["cooldown_seconds"], seconds);
    approx(
        r.buff_stats[pact]["life_on_cooldown"],
        r.metrics[&MaxLife] * seconds / 100.,
    );
    assert!(!r.buff_stats[blessing].contains_key("life_on_cooldown"));
}

#[test]
fn action_penalties_scale_equipped_speed_without_changing_normal_movement() {
    let curse = "ElementalWeaknessPlayer";
    let banner = "WarBannerPlayer";
    let mobility = "SupportMobilityPlayer";
    let mut b = BuildSpec {
        equipped_bases: vec![
            (
                SlotKind::Armour,
                "Metadata/Items/Armours/BodyArmours/FourBodyInt1".into(),
            ),
            (
                Shield,
                "Metadata/Items/Armours/Shields/FourShieldStrDex1".into(),
            ),
        ],
        packets: vec![passive_pkt(
            "speed",
            &[
                ("base_movement_velocity_+%", 20.),
                ("movement_speed_penalty_+%_while_performing_spells", -10.),
            ],
        )],
        ..skill("LightningBoltPlayer", 20)
    };
    for id in [curse, banner] {
        b.active_buffs.push(level_20(id));
        link_buff(&mut b, id, mobility);
    }
    activate(&mut b, BannerPlanted);
    let r = pack_eval(b.clone(), &[MovementSpeed]);
    let run = 95.5 * 1.2;
    let key = "opening_movement_speed_pct";
    approx(r.metrics[&MovementSpeed], run);
    approx(r.skill_use[key], run * (1. - 0.7 * 0.9));
    approx(r.buff_stats[curse][key], run * (1. - 0.7 * 0.9 * 0.75));
    approx(r.buff_stats[banner][key], run);
    add_stat(&mut b, "ignore", "ignore_armour_movement_penalties", 1.);
    approx(pack_metric(b, MovementSpeed), 120.);
}

#[test]
fn overgrowth_changes_only_the_selected_plant_and_scales_expiry_inversely() {
    let run = |b| pack_eval(b, &[MainHandAvgHit, AreaOfEffect, SkillDurationSec]);
    for id in ["VineArrowPlayer", "ThrashingVinesPlayer", "EntanglePlayer"] {
        let b = skill(id, 20);
        let before = run(b.clone());
        let after = run(with_condition(&b, ConditionKey::PlantOvergrown, true));
        assert_same_unsupported(&after, &before);
        assert!(
            after
                .relevant_conditions
                .contains(&ConditionKey::PlantOvergrown)
        );
        if id == "EntanglePlayer" {
            approx(before.metrics[&SkillDurationSec], 8.);
            approx(after.metrics[&SkillDurationSec], 8. / 0.75);
        } else {
            for metric in [MainHandAvgHit, AreaOfEffect] {
                assert!(before.metrics[&metric] > 0., "{id} {metric:?}");
                approx(after.metrics[&metric], 1.5 * before.metrics[&metric]);
            }
        }
    }
    let mut invalid = fire_spell();
    invalid.active_skill_types.push("Plant".into());
    add_stat(
        &mut invalid,
        "invalid",
        "entangle_duration_speed_+%_when_wet",
        -100.,
    );
    assert_reason(
        &eval_build(invalid, &[SkillDurationSec]),
        "invalid_effect_cycle",
    );
}

#[test]
fn wildsurge_scales_storm_and_plant_spells_once_and_costs_stay_local() {
    let run = |b| pack_eval(b, &[MainHandAvgHit, SkillDuration]);
    for (id, damage, duration, cost) in [
        ("ThrashingVinesPlayer", 1.8, 30., 76.),
        ("FirestormPlayer", 1.5, 25., 74.),
        ("ArcPlayer", 1., 100., 81.),
    ] {
        let mut b = skill(id, 20);
        let before = run(b.clone());
        add_passives(
            &mut b,
            "passives",
            &[
                ("plant_skill_damage_+%", 20.),
                ("plant_skill_effect_duration_+%", 20.),
                ("keystone_wildsurge_incantation", 1.),
            ],
        );
        let after = run(b);
        assert_same_unsupported(&after, &before);
        approx(
            after.metrics[&MainHandAvgHit],
            before.metrics[&MainHandAvgHit] * damage,
        );
        approx(after.metrics[&SkillDuration], duration);
        approx(after.skill_use["mana_cost"], cost);
    }
    let mut b = skill("ArcPlayer", 20);
    let bomb = "FrostBombPlayer";
    b.active_buffs.push(level_20(bomb));
    let before = checked(run(b.clone()));
    add_stat(
        &mut b,
        "passive",
        "spell_damage_+%_with_spells_that_cost_life",
        20.,
    );
    let free = checked(run(b.clone()));
    assert_eq!(free.metrics, before.metrics);
    set_var(&mut b, ScenarioVar::SkillLifeCost, 10.);
    let paid = checked(run(b));
    approx(
        paid.metrics[&MainHandAvgHit],
        before.metrics[&MainHandAvgHit] * 1.2,
    );
    approx(
        paid.buff_stats[bomb]["main_hand_avg_hit"],
        before.buff_stats[bomb]["main_hand_avg_hit"],
    );
}

#[test]
fn cost_conversion_precedes_resource_efficiency_and_never_taxes_other_groups() {
    let curse = "ElementalWeaknessPlayer";
    let efficiency = "SupportEfficiencyPlayerTwo";
    let mut b = BuildSpec {
        linked_supports: vec![efficiency.into(), "SupportAtaluiBloodlettingPlayer".into()],
        active_buffs: vec![level_20(curse)],
        packets: vec![passive_pkt(
            "eff",
            &[
                ("base_life_cost_efficiency_+%", 25.),
                ("base_mana_cost_efficiency_+%", 75.),
            ],
        )],
        ..skill("CometPlayer", 20)
    };
    link_buff(&mut b, curse, efficiency);
    let run = |b| pack_eval(b, &[MainHandAvgHit, ManaCostEfficiency]);
    let r = run(b.clone());
    approx(r.metrics[&ManaCostEfficiency], 175.);
    approx(r.skill_use["life_cost"], 83.);
    approx(r.skill_use["mana_cost"], 0.);
    approx(r.buff_stats[curse]["mana_cost"], 61.);
    let mut battery = b.clone();
    battery.allocated_passives.push(57513);
    let doubled = run(battery);
    approx(doubled.skill_use["life_cost"], 83.);
    approx(doubled.skill_use["mana_cost"], 0.);
    approx(doubled.buff_stats[curse]["mana_cost"], 122.);
    set_var(&mut b, ScenarioVar::SkillLifeCost, 0.);
    let free = run(b);
    approx(free.skill_use["life_cost"], 0.);
    // Elemental Weakness boosts Comet's cold hit, not the extra physical damage.
    approx(free.metrics[&MainHandAvgHit], 984. * 1.59);
    approx(
        r.metrics[&MainHandAvgHit] - free.metrics[&MainHandAvgHit],
        984. * 0.08,
    );

    // Runic Extraction reads 173 mana once, even when Lifetap converts all of it.
    let comet = with_support(skill("CometPlayer", 20), "SupportRunicExtractionPlayer");
    let before = run(comet.clone());
    approx(before.skill_use["ward_cost"], 35.);
    let mut partial = comet.clone();
    add_stat(
        &mut partial,
        "split",
        "base_skill_cost_life_instead_of_mana_%",
        25.,
    );
    add_stat(&mut partial, "eff", "base_mana_cost_efficiency_+%", 20.);
    let full = with_support(comet, "SupportBloodMagicPlayer");
    for (b, mana, life) in [(partial, 108., 43.), (full, 0., 173.)] {
        let r = run(b);
        assert_same_unsupported(&r, &before);
        approx(r.skill_use["mana_cost"], mana);
        approx(r.skill_use["life_cost"], life);
        approx(r.skill_use["ward_cost"], 35.);
    }
}

#[test]
fn upfront_and_ongoing_costs_share_only_their_own_resource_modifiers() {
    let curse = "CurseOfRepulsionPlayer";
    let run = |id, battery| {
        let speed_and_cost = [
            ("base_cast_speed_+%", 20.),
            ("base_ward_cost_efficiency_+%", 100.),
        ];
        let mut b = passive_build("speed", &speed_and_cost);
        b.base_life = 1000.;
        b.active_buffs.push(level_20(curse));
        b.skill_level = Some(level_20(id));
        if battery {
            add_stat(&mut b, "battery", "keystone_eldritch_battery", 1.);
        }
        pack_eval(b, &[MaxLife])
    };
    for (battery, scale) in [(false, 1.), (true, 2.)] {
        let v = run("VolcanoPlayer", battery);
        approx(v.skill_use["mana_cost"], 73. * scale);
        approx(
            v.skill_use["mana_cost_per_second"],
            3680. * scale * 1.2 / 60.,
        );
        approx(v.buff_stats[curse]["ward_cost"], 16.);
        approx(run("BitterDeadPlayer", battery).skill_use["ward_cost"], 30.);
        approx(
            run("ExsanguinatePlayer", battery).skill_use["life_cost"],
            50.,
        );
    }
    let rampage = run("BearRampagePlayer", false);
    approx(rampage.skill_use["rage_cost_per_second"], 4.);
    approx(rampage.skill_use["rage_cost_delay_seconds"], 2.5);
}

#[test]
fn linked_speed_and_damage_scale_independently_after_support_eligibility() {
    let run = |b| pack_eval(b, &[CombinedAps, MainHandAvgHit]);
    let compare = |skill_id, support, speed, hit| {
        let b = skill(skill_id, 20);
        let base = run(b.clone());
        let linked = run(with_support(b, support));
        for (metric, ratio) in [(CombinedAps, speed), (MainHandAvgHit, hit)] {
            assert!(base.metrics[&metric] > 0.);
            approx(linked.metrics[&metric], base.metrics[&metric] * ratio);
        }
        linked
    };
    let slam = "SupportSlamAftershocksPlayer";
    let rampage = compare("BearRampagePlayer", slam, 0.85, 1.);
    for id in [
        "number_of_dual_cascade_aftershocks",
        "aftershock_damage_+%_final_from_support_dual_cascade_aftershocks",
        "aftershock_area_of_effect_+%_final_from_support_dual_cascade_aftershocks",
    ] {
        common::assert_no_unsupported_stat(&rampage, id);
    }
    approx(rampage.skill_use["expected_repeats"], 1.);
    approx(rampage.skill_use["repeat_damage_mult"], 65.);
    approx(rampage.skill_use["aftershock_area_mult"], 70.);
    let fissure = compare("SunderPlayer", slam, 1., 1.);
    assert_rejected_stat(&fissure, "inapplicable_support", slam);
    let rain = compare("RainOfArrowsPlayer", "SupportTitanicArrowsPlayer", 0.7, 1.);
    approx(rain.skill_use["projectile_speed_mult"], 40.);
    compare("EntanglePlayer", "SupportUpheavalPlayer", 0.8, 0.8);
    compare("LightningArrowPlayer", "SupportFusilladePlayer", 0.8, 1.);
    compare(
        "GalvanicRoundsPlayer",
        "SupportStreamlinedRoundsPlayer",
        1.5,
        0.5,
    );
    let mobile = compare("IceShotPlayer", "SupportHitAndRunPlayer", 1.4, 1.);
    assert_rejected_stat(
        &mobile,
        "complex_mechanic",
        "skill_unusable_until_moved_X_distance",
    );
}

#[test]
fn linked_damage_counts_whole_seconds_until_the_source_cap_or_reset() {
    use {ConditionKey as C, ScenarioVar::*};
    let attack = BuildSpec {
        active_skill_types: ["Attack", "Hit", "Channel"].map(String::from).into(),
        ..physical(100.)
    };
    for (support, clock, rate, cap) in [
        ("SupportBurgeonPlayer", ChannellingSeconds, 10., 40.),
        ("SupportBurgeonPlayerTwo", ChannellingSeconds, 20., 40.),
        ("SupportStoicismPlayer", StoicismSeconds, 4., 20.),
        ("SupportStoicismPlayerTwo", StoicismSeconds, 5., 20.),
    ] {
        let mut b = with_support(attack.clone(), support);
        assert_pack_hit(b.clone(), 100.);
        for (elapsed, bonus) in [
            (0.9, 0.),
            (1.9, rate),
            (cap / rate - 0.1, cap - rate),
            (cap / rate, cap),
            (30., cap),
        ] {
            set_var(&mut b, clock, elapsed);
            assert_pack_hit(b.clone(), 100. + bonus);
        }
        // A recent reset still permits building up again. Rolling now resets immediately.
        set_var(&mut b, clock, 1.);
        add_stat(
            &mut b,
            "travel",
            "damage_+%_if_used_travel_skill_recently",
            10.,
        );
        for (recent, scale) in [
            (C::DodgeRolledRecently, 1.),
            (C::UsedTravelSkillRecently, 1.1),
        ] {
            let state = with_condition(&b, recent, true);
            assert_pack_hit(state, (100. + rate) * scale);
        }
        activate(&mut b, C::DodgeRolling);
        let hit = if clock == StoicismSeconds {
            100.
        } else {
            100. + rate
        };
        assert_pack_hit(b, hit);
    }
}

#[test]
fn channel_hit_rates_distinguish_release_spells_and_sustained_attacks() {
    let metrics = [MainHandAvgHit, CombinedAps, HitDps];
    let storm = pack_eval(skill("BonestormPlayer", 20), &metrics);
    approx(storm.metrics[&CombinedAps], 8.);
    approx(storm.skill_use["hit_rate"], 1. / 0.3);
    approx(storm.metrics[&HitDps], storm.metrics[&MainHandAvgHit] / 0.3);

    approx(storm.skill_use["channel_projectile_limit"], 20.);
    let mut held = skill("BonestormPlayer", 20);
    set_var(&mut held, ScenarioVar::ChannellingSeconds, 1.);
    let held = pack_eval(held, &metrics);
    approx(held.metrics[&CombinedAps], 8.);
    approx(held.metrics[&HitDps], held.metrics[&MainHandAvgHit]);

    let mut charge = skill("ShieldChargePlayer", 20);
    charge.equipped_bases.push((WeaponOff, BASIC_SHIELD.into()));
    let charge_out = pack_eval(charge, &metrics);
    assert!(charge_out.metrics[&CombinedAps] > 1. / 1.3);
    approx(charge_out.skill_use["hit_rate"], 1. / 1.3);
    approx(
        charge_out.metrics[&HitDps],
        charge_out.metrics[&MainHandAvgHit] / 1.3,
    );

    let staged = pack_eval(skill("CrushingEarthPlayer", 20), &metrics);
    assert!(!staged.skill_use.contains_key("hit_rate"));

    let mut breath = physical(100.);
    breath.skill_level = Some(("WyvernFlameBreathPlayer".into(), 20));
    let active = pack_eval(breath, &metrics);
    assert!(active.metrics[&CombinedAps] <= 1. / 6.);
    approx(active.skill_use["hit_rate"], 8.);
    assert!(active.metrics[&MainHandAvgHit] > 0.);
    approx(
        active.metrics[&HitDps],
        active.metrics[&MainHandAvgHit] * 8.,
    );
}

#[test]
fn crushing_earth_applies_stages_before_armour_and_redirects_projectile_count() {
    let run = |b| {
        pack_eval(
            b,
            &[MainHandAvgHit, StunBuildup, AreaOfEffect, ProjectileCount],
        )
    };
    let mut b = skill("CrushingEarthPlayer", 20);
    let unknown = run(b.clone());
    assert_reason(&unknown, "missing_scenario_input:channel_stages");
    approx(unknown.skill_use["channel_stage_limit"], 4.);
    approx(unknown.skill_use["auto_release_delay_seconds"], 0.337);
    let base = (391. + 586.) / 2.;
    approx(unknown.metrics[&MainHandAvgHit], base);
    set_var(&mut b, ScenarioVar::ChannelStages, 1.5);
    let fractional = run(b.clone());
    assert_reason(&fractional, "missing_scenario_input:channel_stages");
    approx(fractional.metrics[&MainHandAvgHit], base);
    b.scenario.enemy_armour = Some(5000.);
    add_stat(
        &mut b,
        "projectiles",
        "number_of_additional_projectiles",
        2.,
    );
    for (input, stages) in [(0., 0.), (2., 2.), (9., 6.)] {
        set_var(&mut b, ScenarioVar::ChannelStages, input);
        let r = run(b.clone());
        approx(r.skill_use["channel_stage_limit"], 6.);
        approx(r.skill_use["channel_stages"], stages);
        approx(r.metrics[&ProjectileCount], 1.);
        let hit = base * (1. + 0.8 * stages);
        approx(r.metrics[&MainHandAvgHit], hit * hit / (hit + 500.));
        approx(r.metrics[&AreaOfEffect], 100. + 15. * stages);
        approx(r.metrics[&StunBuildup], 100. + 20. * stages);
    }
    let chance = "chance_to_fire_1_additional_projectile_%_with_rollover";
    add_stat(&mut b, "random", chance, 50.);
    let random = run(b);
    assert_rejected_stat(&random, "unexecuted_mod_key", chance);
    approx(random.skill_use["channel_stage_limit"], 6.);
}

#[test]
fn flame_breath_spends_one_available_power_charge_for_the_running_channel() {
    let mut breath = physical(100.);
    breath.skill_level = Some(level_20("WyvernFlameBreathPlayer"));
    let eval = |b| pack_eval(b, &[MainHandAvgHit, HitDps]);
    let base = eval(breath.clone());
    assert!(base.relevant_vars.contains(&ScenarioVar::PowerCharges));
    assert!(!base.skill_use.contains_key("empowered_gain_pct"));
    for charges in [1., 3.] {
        set_var(&mut breath, ScenarioVar::PowerCharges, charges);
        let r = eval(breath.clone());
        approx(r.skill_use["expected_charges_left"], charges - 1.);
        approx(r.skill_use["empowered_gain_pct"], 50.);
        approx(
            r.skill_use["rage_cost_per_second"],
            base.skill_use["rage_cost_per_second"] * 0.5,
        );
        approx(
            r.skill_use["rage_cost_delay_seconds"],
            base.skill_use["rage_cost_delay_seconds"],
        );
        approx(r.metrics[&HitDps], base.metrics[&HitDps] * 1.5);
    }
    let mut redirected = breath.clone();
    add_passives(
        &mut redirected,
        "convert",
        &[
            ("non_skill_base_lightning_damage_%_to_convert_to_cold", 100.),
            ("cold_damage_+%", 100.),
        ],
    );
    approx(
        eval(redirected).metrics[&HitDps],
        base.metrics[&HitDps] * 2.,
    );
    add_stat(
        &mut breath,
        "no_charges",
        "cannot_consume_power_frenzy_endurance_charges",
        1.,
    );
    let blocked = eval(breath);
    assert!(!blocked.skill_use.contains_key("empowered_gain_pct"));
    approx(
        blocked.skill_use["rage_cost_per_second"],
        base.skill_use["rage_cost_per_second"],
    );
    approx(blocked.metrics[&HitDps], base.metrics[&HitDps]);
}

#[test]
fn periodic_hits_count_one_instance_even_when_the_skill_repeats() {
    let metrics = [MainHandAvgHit, CombinedAps, HitDps];
    // Barrage repeats multiply per-use attacks, never a periodic instance's pulse rate.
    let mut twister = physical(100.);
    twister.skill_level = Some(level_20("TwisterPlayer"));
    twister.active_buffs.push(level_20("BarragePlayer"));
    let tw = pobr_core::Session::open_with_pack(twister, load_pack())
        .unwrap()
        .eval_with_sources(&metrics);
    assert!(tw.barrage_comparison.is_none());
    approx(tw.skill_use["expected_repeats"], 2.);
    approx(tw.skill_use["hit_rate"], 1.);
    approx(tw.metrics[&HitDps], tw.metrics[&MainHandAvgHit]);

    let mut ice_shot = physical(100.);
    ice_shot.skill_level = Some(level_20("IceShotPlayer"));
    ice_shot.active_buffs.push(level_20("BarragePlayer"));
    let is = pack_eval(ice_shot, &metrics);
    approx(is.skill_use["expected_repeats"], 2.);
    let repeat_scale = is.skill_use["repeat_damage_mult"] / 100.;
    approx(
        is.metrics[&HitDps],
        is.metrics[&MainHandAvgHit] * (1. + 2. * repeat_scale) * is.metrics[&CombinedAps],
    );
}

#[test]
fn periodic_hit_intervals_preserve_usage_rate_and_avoid_repeat_overlap() {
    let metrics = [MainHandAvgHit, OffHandAvgHit, CombinedAps, HitDps];

    // Sand disks pulse at 1000/150 Hz and strike simultaneously when dual wielding.
    for (id, part) in [("SandblastPlayer", 1), ("BladePlungePlayer", 4)] {
        let mut b = level_20_part(id, part);
        b.weapons = vec![
            main_hand(100., 1.2, 5.),
            WeaponSpec {
                slot: WeaponOff,
                base_phys_min: 80.,
                base_phys_max: 80.,
                base_aps: 1.2,
                base_crit_pct: 5.,
                ..Default::default()
            },
        ];
        b.equipped_bases = vec![
            (WeaponMain, ENDGAME_SWORD.into()),
            (WeaponOff, ENDGAME_SWORD.into()),
        ];
        b.skip_base_implicits = true;
        let out = pack_eval(b, &metrics);
        let rate = 1000. / 150.;
        assert!(out.metrics[&CombinedAps] < rate);
        approx(out.skill_use["hit_rate"], rate);
        approx(
            out.metrics[&HitDps],
            (out.metrics[&MainHandAvgHit] + out.metrics[&OffHandAvgHit]) * rate,
        );
        for stat in [
            "sand_disk_hit_frequency_ms",
            "sand_disks_use_both_hands_while_dual_wielding",
        ] {
            common::assert_no_unsupported_stat(&out, stat);
        }
    }

    // Triggered periodic skills require an explicit trigger rate and then pulse at their interval.
    let screams = skill("EternalScreamsPlayer", 20);
    let unknown = pack_eval(screams.clone(), &metrics);
    approx(unknown.skill_use["active_hit_rate"], 2.);
    assert!(!unknown.skill_use.contains_key("hit_rate"));
    assert!(unknown.unavailable_metrics.contains_key(&HitDps));
    approx(unknown.metrics[&HitDps], 0.);
    common::assert_no_unsupported_stat(&unknown, "active_skill_damage_tick_interval_ms");
    assert_reason(&unknown, "missing_scenario_input:trigger_rate");
    let mut stopped = screams.clone();
    set_var(&mut stopped, ScenarioVar::TriggerRate, 0.);
    let idle = pack_eval(stopped, &metrics);
    approx(idle.skill_use["hit_rate"], 0.);
    approx(idle.metrics[&HitDps], 0.);
    assert!(!idle.unavailable_metrics.contains_key(&HitDps));

    let mut active_screams = screams;
    set_var(&mut active_screams, ScenarioVar::TriggerRate, 1.);
    let active = pack_eval(active_screams, &metrics);
    approx(active.skill_use["hit_rate"], 2.);
    approx(
        active.metrics[&HitDps],
        active.metrics[&MainHandAvgHit] * 2.,
    );

    // Barrage repeats multiply per-use attacks, never a periodic instance's pulse rate.
    let mut twister = physical(100.);
    twister.skill_level = Some(level_20("TwisterPlayer"));
    twister.active_buffs.push(level_20("BarragePlayer"));
    let tw = pack_eval(twister, &metrics);
    approx(tw.skill_use["expected_repeats"], 2.);
    approx(tw.skill_use["hit_rate"], 1.);
    approx(tw.metrics[&HitDps], tw.metrics[&MainHandAvgHit]);

    let mut ice_shot = physical(100.);
    ice_shot.skill_level = Some(level_20("IceShotPlayer"));
    ice_shot.active_buffs.push(level_20("BarragePlayer"));
    let is = pack_eval(ice_shot, &metrics);
    approx(is.skill_use["expected_repeats"], 2.);
    let repeat_scale = is.skill_use["repeat_damage_mult"] / 100.;
    approx(
        is.metrics[&HitDps],
        is.metrics[&MainHandAvgHit] * (1. + 2. * repeat_scale) * is.metrics[&CombinedAps],
    );
}

#[test]
fn fire_spell_base_crit_applies_only_to_fire_spells() {
    let add_fire_crit = |id: &str| {
        let mut b = skill(id, 20);
        b.packets.push(item_pkt(
            "fire-crit",
            WeaponOff,
            &[(
                "fire_spell_additional_critical_strike_chance_permyriad",
                700.,
                false,
            )],
        ));
        b
    };
    let fire_base = pack_eval(skill("EmberFusilladePlayer", 20), &[CritChance]);
    let fire_boost = pack_eval(add_fire_crit("EmberFusilladePlayer"), &[CritChance]);
    approx(
        fire_boost.metrics[&CritChance],
        fire_base.metrics[&CritChance] + 0.07,
    );

    let lightning_base = pack_eval(skill("LightningBoltPlayer", 20), &[CritChance]);
    let lightning_boost = pack_eval(add_fire_crit("LightningBoltPlayer"), &[CritChance]);
    approx(
        lightning_boost.metrics[&CritChance],
        lightning_base.metrics[&CritChance],
    );
}

#[test]
fn strength_keystones_replace_inherent_life_and_scale_only_eligible_damage() {
    let grip = "keystone_iron_grip";
    let will = "keystone_iron_will";
    let transfer = "additive_spell_damage_modifiers_apply_to_attack_damage";
    let mut melee = physical(100.);
    add_stat(&mut melee, "attribute", "base_strength", 101.);
    let mut projectile = melee.clone();
    projectile.active_skill_types = vec!["Attack".into(), "Projectile".into(), "Hit".into()];
    let mut caster = melee.clone();
    caster.weapons.clear();
    caster.spell_base = Some(spell(&[DamageType::Physical], 100.));
    assert_pack(melee.clone(), [(MaxLife, 1202.), (MainHandAvgHit, 100.)]);
    for (mut b, passives, hit) in [
        (melee.clone(), vec![grip, will], 100.),
        (projectile.clone(), vec![grip], 150.),
        (projectile.clone(), vec![will], 100.),
        (caster.clone(), vec![grip], 100.),
        (caster, vec![will], 150.),
        (melee, vec![will, transfer], 150.),
        (
            projectile,
            vec![grip, will, transfer, "keystone_giants_blood"],
            200.,
        ),
    ] {
        for id in passives {
            add_stat(&mut b, id, id, 1.);
        }
        assert_pack(
            b,
            [(MaxLife, 1000.), (Strength, 101.), (MainHandAvgHit, hit)],
        );
    }
}

#[test]
fn spell_damage_transfer_keeps_other_increases_and_more_modifiers_separate() {
    let grant = "additive_spell_damage_modifiers_apply_to_attack_damage";
    let mods = [
        (grant, 1.),
        ("spell_damage_+%", 70.),
        ("spell_damage_+%", -10.),
        ("damage_+%", 20.),
        ("wand_mod_all_spell_damage_+%_final", 50.),
    ];
    assert_hit(physical_with(100., "weapon", &mods), 180.);
    let mut spell = skill("LightningBoltPlayer", 20);
    let base = pack_eval(spell.clone(), &[MainHandAvgHit]);
    add_passives(&mut spell, "weapon", &mods);
    approx(
        pack_eval(spell, &[MainHandAvgHit]).metrics[&MainHandAvgHit],
        base.metrics[&MainHandAvgHit] * 1.8 * 1.5,
    );
}

#[test]
fn channelling_grants_defence_before_the_first_damage_increment() {
    let mut b = physical(100.);
    for support in ["SupportSteadfastPlayerTwo", "SupportBurgeonPlayerTwo"] {
        link_main_support(&mut b, support);
    }
    let run = |state: BuildSpec| {
        let metrics = [MainHandAvgHit, StunThreshold, AilmentThreshold];
        let m = complete_metrics(pack_eval(state, &metrics));
        metrics.map(|k| m[&k])
    };
    assert_eq!(run(b.clone()), [100., 1000., 500.]);
    b.active_skill_types.push("Channel".into());
    assert_eq!(run(b.clone()), [100., 1500., 1000.]);
    set_var(&mut b, ScenarioVar::ChannellingSeconds, 1.);
    assert_eq!(run(b), [120., 1500., 1000.]);
}

#[test]
fn linked_damage_needs_its_own_cap_or_enabled_marker() {
    use ScenarioVar::*;
    for (rate, parameter, clock, value, hit) in [
        (
            "support_chanelling_damage_+%_final_per_second_channelling",
            "support_channelling_damage_cap",
            ChannellingSeconds,
            17.,
            117.,
        ),
        (
            "support_no_fear_damage_+%_final_per_second_up_to_30%",
            "skill_using_no_fear",
            StoicismSeconds,
            1.,
            120.,
        ),
    ] {
        let mut b = physical(100.);
        b.active_skill_types.push("Channel".into());
        set_var(&mut b, clock, 5.);
        let mut split = b.clone();
        add_stat(&mut split, "rate", rate, 10.);
        add_stat(&mut split, "param", parameter, value);
        let r = eval_build(split, &[MainHandAvgHit]);
        assert_unsupported_stats(&r, &[rate, parameter]);
        approx(r.metrics[&MainHandAvgHit], 100.);
        for (param, expected) in [(value, hit), (0., 100.)] {
            let mut state = b.clone();
            add_passives(&mut state, "pair", &[(parameter, param), (rate, 10.)]);
            assert_hit(state, expected);
        }
        if clock == StoicismSeconds {
            add_passives(&mut b, "bad", &[(rate, 10.), (parameter, 2.)]);
            let r = eval_build(b, &[MainHandAvgHit]);
            assert_unsupported_stats(&r, &[rate, parameter]);
            approx(r.metrics[&MainHandAvgHit], 100.);
        }
    }
}

#[test]
fn charged_shots_share_one_cycle_and_refund_only_mana_paid() {
    let mut shot = physical(100.);
    shot.skill_level = Some(level_20("IceShotPlayer"));
    let hit = pack_metric(shot.clone(), MainHandAvgHit);
    for (support, gain, cost, refund) in [
        ("SupportChargedShotsPlayer", 0.3, 44., 44.),
        ("SupportChargedShotsPlayerTwo", 0.6, 48., 0.),
    ] {
        let mut b = with_support(shot.clone(), support);
        let mut converted = b.clone();
        set_var(&mut converted, ScenarioVar::ShotNumber, 3.);
        add_passives(
            &mut converted,
            "convert",
            &[
                ("non_skill_base_lightning_damage_%_to_convert_to_fire", 100.),
                ("fire_damage_+%", 100.),
            ],
        );
        // The support adds Lightning after global conversion.
        assert_pack_hit(converted, hit * (1. + gain));
        for (n, frequency) in [(0., 1. / 3.), (2., 0.), (3., 1.), (6., 1.)] {
            set_var(&mut b, ScenarioVar::ShotNumber, n);
            let r = assert_pack_hit(b.clone(), hit * (1. + gain * frequency));
            approx(r.skill_use["mana_cost"], cost);
            approx(
                *r.skill_use.get("mana_recovered_on_use").unwrap_or(&0.),
                refund * frequency,
            );
        }
        add_stat(&mut b, "blood", "keystone_blood_magic", 1.);
        let r = assert_pack_hit(b, hit * (1. + gain));
        approx(r.skill_use["mana_cost"], 0.);
        approx(*r.skill_use.get("mana_recovered_on_use").unwrap_or(&0.), 0.);
    }
    let period = "support_charged_shots_applies_every_X_shots";
    let gain = "support_charged_shots_%_damage_to_gain_as_lightning";
    let cycle = |n| physical_with(100., "cycle", &[(period, n), (gain, 60.)]);
    assert_hit(cycle(4.), 115.);
    let mut split = physical_with(100., "a", &[(period, 3.)]);
    add_stat(&mut split, "b", gain, 60.);
    let mut invalid = cycle(3.);
    set_var(&mut invalid, ScenarioVar::ShotNumber, 1.5);
    for b in [split, cycle(0.), invalid] {
        let r = eval_build(b, &[MainHandAvgHit]);
        approx(r.metrics[&MainHandAvgHit], 100.);
        assert_unsupported_stats(&r, &[period, gain]);
    }
}

#[test]
fn mana_events_respect_their_own_windows_and_keep_nominal_costs() {
    use ScenarioVar::*;
    let siphon = "SiphonElementsPlayer";
    let mut b = BuildSpec {
        base_mana: 1000.,
        active_buffs: vec![level_20(siphon)],
        packets: vec![passive_pkt(
            "surge",
            &[
                (
                    "gain_arcane_surge_for_8_seconds_after_spending_100%_of_maximum_mana",
                    100.,
                ),
                ("arcane_surge_effect_on_self_+%_per_10%_missing_mana", 20.),
            ],
        )],
        ..skill("CometPlayer", 20)
    };
    link_buff(&mut b, siphon, "SupportAtmosphericManaPlayer");
    set_var(&mut b, MissingManaPct, 99.);
    let run = |b| pack_eval(b, &[ManaRegen]);
    for (time, regen, needed) in [(0., 62.4, 0.), (4., 62.4, 173.), (8., 40., 173.)] {
        b.scenario.vars.extend([
            (SecondsSinceSpendingMaxMana, time),
            (SecondsSinceReachingLowMana, time),
        ]);
        let r = run(b.clone());
        approx(r.metrics[&ManaRegen], regen);
        approx(r.skill_use["mana_cost"], 173.);
        approx(r.skill_use["mana_required_to_start"], needed);
    }
    let threshold = SecondsSinceSupportedManaThreshold;
    set_var(&mut b, threshold, 7.99);
    let mut buff = b.clone();
    let storm = "ManaTempestPlayer";
    buff.active_buffs.push(level_20(storm));
    link_buff(&mut buff, storm, "SupportArcaneSurgePlayer");
    link_main_support(&mut b, "SupportArcaneSurgePlayer");
    for r in [run(b.clone()), run(buff)] {
        approx(r.metrics[&ManaRegen], 62.4);
        approx(r.skill_use["linked_surge_mana_threshold"], 400.);
    }
    add_stat(&mut b, "flask", "gain_arcane_surge_on_mana_flask_use", 1.);
    activate(&mut b, ConditionKey::UsedManaFlaskRecently);
    approx(run(b.clone()).metrics[&ManaRegen], 62.4);
    set_var(&mut b, threshold, 8.);
    approx(run(b.clone()).metrics[&ManaRegen], 62.4);
    set_var(&mut b, SecondsSinceManaFlaskUse, 8.);
    approx(run(b).metrics[&ManaRegen], 40.);
}

#[test]
fn infusion_pickup_does_not_consume_or_change_skill_duration() {
    let infusions = [
        ("infusion_duration_+%", 20.),
        ("additional_maximum_infusion_stacks", 1.),
        ("maximum_cold_infusion_stacks", 2.),
        ("chance_to_not_consume_infusion_%", 25.),
        ("additional_combo_gain_chance_%", 10.),
        (
            "lightning_damage_+%_if_lightning_infusion_collected_last_8_seconds",
            10.,
        ),
    ];
    let mut b = passive_build("infusions", &infusions);
    let expected = [
        (SkillDuration, 100.),
        (InfusionDurationSec, 24.),
        (ExtraComboChance, 10.),
        (MaxColdInfusions, 6.),
        (MaxFireInfusions, 4.),
    ];
    assert_values(b.clone(), expected);
    b.skill_level = Some(level_20("ArcPlayer"));
    let run = |b: &BuildSpec| pack_eval(b.clone(), &[MainHandAvgHit, ProjectileChains]);
    let hit = run(&b).metrics[&MainHandAvgHit];
    activate(
        &mut b,
        ConditionKey::InfusionCollected(DamageType::Lightning),
    );
    let picked = run(&b);
    approx(picked.metrics[&ProjectileChains], 9.);
    approx(picked.metrics[&MainHandAvgHit], hit * 1.1);
    activate(&mut b, ConditionKey::LightningInfused);
    set_var(&mut b, ScenarioVar::SecondsSinceLightningInfusion, 8.);
    let infused = run(&b);
    approx(infused.metrics[&MainHandAvgHit], hit * 2.);
    approx(infused.metrics[&ProjectileChains], 15.);
    approx(infused.skill_use["expected_infusions_removed"], 0.75);
    let inhibited = run(&with_support(b.clone(), "SupportLightningInhibitionPlayer"));
    approx(inhibited.metrics[&ProjectileChains], 9.);
    assert!(
        !inhibited
            .skill_use
            .contains_key("expected_infusions_removed")
    );
    assert_reason(&inhibited, "complex_mechanic"); // A pickup does not prove a held infusion.

    b.skill_level = Some(level_20("CometPlayer"));
    let base = checked(run(&b));
    approx(base.metrics[&MainHandAvgHit], 984.);
    assert!(!base.skill_use.contains_key("expected_infusions_removed"));
    let fire = "SupportFireInhibitionPlayer";
    let cold = "SupportColdInhibitionPlayer";
    for (id, index, hit, blocked, allowed) in [
        ("CometPlayer", 1, 1968., fire, cold),
        ("SparkPlayer", 1, 387.5, cold, fire),
        ("FirestormPlayer", 1, 142.5, cold, fire),
        (
            "FirestormPlayer",
            2,
            190.,
            "SupportLightningInhibitionPlayer",
            cold,
        ),
    ] {
        b.skill_level = Some(level_20(id));
        b.skill_set_index = index;
        let r = run(&with_support(b.clone(), allowed));
        approx(r.metrics[&MainHandAvgHit], hit);
        approx(r.skill_use["expected_infusions_removed"], 0.75);
        for link in [blocked, "SupportInfusionInhibitionPlayer"] {
            let metrics = [CombinedDps, ProjectileCount];
            let r = pobr_core::Session::open_with_pack(with_support(b.clone(), link), load_pack())
                .unwrap()
                .eval_with_sources(&metrics);
            assert!(r.hit_breakdown.is_empty());
            assert_rejected_stat(&r, "inhibited_infusion", "skill_set_index");
            approx(r.metrics[&CombinedDps], 0.);
            approx(r.metrics[&ProjectileCount], 0.);
            assert!(!r.skill_use.contains_key("expected_infusions_removed"));
        }
    }
}

#[test]
fn explosions_consume_only_the_target_resource_and_never_repeat_the_weapon() {
    use ScenarioVar::{ConsumedDecay, EnemyBloodLoss};
    let (blood, decay) = ("HeraldOfBloodPlayer", "HeraldOfChayulaPlayer");
    let weapon_mods = [
        ("physical_damage_+%", 100.),
        (
            "%_of_physical_hit_damage_you_deal_causes_additional_blood_loss",
            10.,
        ),
    ];
    let mut b = physical_with(100., "weapon", &weapon_mods);
    b.active_buffs = [blood, decay].map(level_20).into();
    b.active_buff_qualities.push(level_20(blood));
    link_buff(&mut b, blood, "SupportLifeLeechPlayerThree");
    let run = |b| pack_eval(b, &[CombinedDps, MainHandAvgHit]);
    let missing = run(b.clone());
    for name in ["enemy_blood_loss", "consumed_decay"] {
        assert_reason(&missing, &format!("missing_scenario_input:{name}"));
    }
    b.scenario
        .vars
        .extend([(EnemyBloodLoss, 1000.), (ConsumedDecay, 123.)]);
    let r = checked(run(b.clone()));
    approx(r.metrics[&CombinedDps], 200.);
    approx(r.skill_use["blood_loss_on_hit"], 20.);
    let burst = 133.5 * 2. + 190.;
    approx(r.buff_stats[blood]["main_hand_avg_hit"], burst);
    approx(
        r.buff_stats[blood]["unresisted_retained_life_leech"],
        burst * 0.16,
    );
    approx(r.buff_stats[decay]["main_hand_avg_hit"], 123.);
    let mut scaled = b.clone();
    link_buff(&mut scaled, decay, "SupportBuffedHeraldPlayer");
    let linked = checked(run(scaled));
    approx(r.skill_use["decay_per_hit"], 108.);
    approx(linked.skill_use["decay_per_hit"], 140.);
    approx(linked.buff_stats[decay]["main_hand_avg_hit"], 123.);
    b.skill_level = Some(level_20("UniqueAtziriHeraldPlayer"));
    let selected = run(b);
    approx(selected.metrics[&CombinedDps], 0.);
    approx(
        selected.buff_stats["UniqueAtziriHeraldPlayer"]["main_hand_avg_hit"],
        250.,
    );
}

#[test]
fn shield_bash_reports_block_windows_and_keeps_stun_thresholds_distinct() {
    let mut b = BuildSpec {
        equipped_bases: vec![(Shield, BASIC_SHIELD.into())],
        item_armour_overrides: vec![armour_override(Shield, BASIC_SHIELD, 1000., 25.)],
        base_evasion: 4000.,
        ..skill("ShieldBlockPlayer", 20)
    };
    b.scenario.enemy_accuracy = Some(1000.);
    let metrics = [
        MainHandAvgHit,
        MainHandAps,
        OffHandAps,
        CombinedAps,
        StunThreshold,
        MeleeRange,
        StunBuildup,
    ];
    let run = |b| pack_eval(b, &metrics);
    let base = run(b.clone());
    let row = &base.skill_use;
    for (name, value) in [
        ("minimum_channel_seconds", 0.25),
        ("channel_release_seconds", 0.035),
        ("turn_seconds", 0.1),
        ("shield_bash_window_seconds", 1.),
        ("shield_bash_light_stun_pct", 100.),
        ("heavy_stun_decay_delay_after_release", 2.),
        (
            "raised_light_stun_threshold",
            1.5 * base.metrics[&StunThreshold],
        ),
        ("raised_heavy_stun_avoidance_pct", 47.5),
    ] {
        approx(row[name], value);
    }
    approx(base.metrics[&MeleeRange], 14.);
    approx(base.metrics[&StunBuildup], 700.);
    assert!(base.metrics[&CombinedAps] > 0.);
    approx(base.metrics[&MainHandAps], base.metrics[&CombinedAps]);
    approx(base.metrics[&OffHandAps], 0.);
    assert!(!row.contains_key("shield_bash_window_remaining_seconds"));
    activate(&mut b, ConditionKey::BlockedRecently);
    assert_eq!(run(b.clone()).metrics, base.metrics);
    link_main_support(&mut b, "SupportHeavyStunEndurancePlayerOne");
    let charge = "endurance_charges_per_power_on_heavy_stun";
    let granted = run(b.clone());
    assert_same_unsupported(&granted, &base);
    approx(granted.skill_use[charge], 0.1);
    add_stat(&mut b, "no_stun", "cannot_stun", 1.);
    let blocked = run(b);
    approx(blocked.skill_use["shield_bash_light_stun_pct"], 0.);
    assert!(!blocked.skill_use.contains_key(charge));
}

#[test]
fn lightning_arrow_and_knockback_report_only_their_own_ranges() {
    let mut b = with_support(skill("LightningArrowPlayer", 20), "SupportKnockbackPlayer");
    common::equip_bow(&mut b);
    let metrics = [MainHandAvgHit, KnockbackChance, KnockbackDistanceMult];
    let run = |b| pack_eval(b, &metrics);
    let first = run(b.clone());
    approx(first.skill_use["lightning_rod_burst_delay_seconds"], 0.1);
    approx(first.skill_use["lightning_arrow_extra_target_limit"], 4.);
    approx(first.skill_use["knockback_distance_limit_m"], 3.);
    approx(first.metrics[&KnockbackChance], 1.);
    approx(first.metrics[&KnockbackDistanceMult], 140.);
    assert!(
        !first
            .skill_use
            .contains_key("lightning_arrow_extra_targets")
    );
    for (nearby, arcs) in [(0., 0.), (2., 2.), (10., 4.)] {
        set_var(&mut b, ScenarioVar::NearbySecondaryEnemies, nearby);
        let r = run(b.clone());
        approx(r.skill_use["lightning_arrow_extra_targets"], arcs);
        approx(r.metrics[&MainHandAvgHit], first.metrics[&MainHandAvgHit]);
    }
    let time = run(skill("TimeFreezePlayer", 20));
    approx(time.skill_use["time_freeze_resistance_seconds"], 30.);
    assert!(!time.skill_use.contains_key("knockback_distance_limit_m"));
}

#[test]
fn active_limits_follow_the_cast_and_never_repeat_the_selected_hit() {
    let run = |b| pack_eval(b, &[MainHandAvgHit]);
    for (skill, index, quality, count, hits) in [
        ("EarthshatterPlayer", 1, 0, 9., None),
        ("EarthquakePlayer", 1, 20, 6., None),
        ("TempestBellPlayer", 1, 0, 3., Some(14.)),
        ("HollowFocusPlayer", 1, 0, 3., Some(1.)),
        ("MoltenForgeAnvilPlayer", 1, 20, 1., Some(8.)),
        ("TornadoShotPlayer", 0, 0, 1., Some(8.)),
    ] {
        let mut b = physical(100.);
        b.skill_level = Some(level_20(skill));
        b.skill_set_index = index;
        b.skill_quality = quality;
        add_stat(&mut b, "bell", "bell_hit_limit", 4.);
        let base = run(b.clone());
        approx(base.skill_use["skill_limit"], count);
        assert_eq!(base.skill_use.get("object_hit_limit").copied(), hits);
        let linked = run(with_support(b, "SupportIncreaseLimitPlayer"));
        approx(linked.skill_use["skill_limit"], count + 1.);
        approx(
            linked.metrics[&MainHandAvgHit],
            base.metrics[&MainHandAvgHit],
        );
    }
}

#[test]
fn inactive_global_rolls_follow_the_selected_skill_without_hiding_invalid_inputs() {
    let mut b = skill("ArcPlayer", 20);
    let id = "shade_duration_+%";
    add_passives(
        &mut b,
        "passive",
        &[
            (id, 25.),
            ("pin_duration_+%", 20.),
            ("orb_skill_limit_+", 1.),
        ],
    );
    let session = pobr_core::Session::open_with_pack(b.clone(), load_pack()).unwrap();
    let r = checked(session.eval(&[MaxLife]));
    let gate = &r.coverage_gate;
    assert_eq!(gate.issue_count(), 0);
    assert_eq!(gate.inactive.len(), 3, "{gate:?}");
    assert!(gate.inactive.contains(&pobr_core::UnsupportedEntry::new(
        "passive",
        id,
        25.,
        "no_active_shade"
    )));
    let select = |name| {
        serde_json::from_value(serde_json::json!({
            "op": "set_skill_group", "skill_level": [name, 20], "skill_quality": 0,
            "skill_set_index": 0, "linked_supports": [], "linked_support_levels": [], "has_squire": false
        }))
        .unwrap()
    };
    let batch = session
        .eval_batch(
            &[
                vec![],
                vec![select("FrostBombPlayer")],
                vec![select("UnknownPlayer")],
            ],
            &[MaxLife],
        )
        .unwrap();
    assert_eq!(batch.inactive_counts, [3, 2, 0]);
    assert_eq!(batch.complete, [true, true, false]);
    assert_eq!(&batch.added_unsupported_counts[..2], &[0, 0]);
    assert!(batch.added_unsupported_counts[2] >= 3);
    b.import_unsupported.push(gate.inactive[0].clone());
    let forged = pack_eval(b, &[]);
    assert!(!forged.complete);
    assert_eq!(forged.coverage_gate.added_since(gate), 1);
}

#[test]
fn limits_follow_skill_types_across_active_and_linked_groups() {
    let mut b = skill("FirestormPlayer", 20);
    b.active_buffs.push(level_20("FrostBombPlayer"));
    set_var(&mut b, ScenarioVar::FrostBombPulses, 0.);
    let stats = [
        ("orb_skill_limit_+", 1.),
        ("elemental_skill_limit_+", 2.),
        ("storm_skill_limit_+", 3.),
        ("cold_skill_limit_+", 4.),
        ("unknown_skill_limit_+", 50.),
        ("fire_storm_damage_+%", 20.),
    ];
    add_passives(&mut b, "limits", &stats);
    let r = pack_eval(b.clone(), &[]);
    approx(r.skill_use["skill_limit"], 6.);
    approx(r.buff_stats["FrostBombPlayer"]["skill_limit"], 8.);
    assert_rejected_stat(&r, "unmapped_stat_id", "unknown_skill_limit_+");
    assert_rejected_stat(&r, "unmapped_stat_id", "fire_storm_damage_+%");
    b.skill_level = Some(level_20("OrbOfStormsPlayer"));
    let r = pack_eval(b.clone(), &[]);
    approx(r.skill_use["skill_limit"], 4.);
    approx(r.skill_use["bolts_before_expiry"], 6.);
    b.skill_level = Some(level_20("WardboundMinionsPlayer"));
    let r = pack_eval(b, &[]);
    approx(r.skill_use["wardbound_limit"], 24.);
    approx(r.buff_stats["FrostBombPlayer"]["skill_limit"], 8.);
}

#[test]
fn instance_limits_belong_to_the_linked_skill_not_its_stages_or_other_groups() {
    let skills = [
        "SigilOfPowerPlayer",
        "SacredGroundPlayer",
        "CulturalBannerVaalPlayer",
    ];
    let mut b = skill("ProfaneRitualPlayer", 20);
    b.active_buffs = skills.map(level_20).into();
    for owner in skills {
        let mut linked = b.clone();
        link_buff(&mut linked, owner, "SupportIncreaseLimitPlayerTwo");
        let r = checked(pack_eval(linked, &[]));
        approx(r.skill_use["ritual_limit"], 5.);
        for id in skills {
            approx(
                r.buff_stats[id]["skill_limit"],
                if id == owner { 2. } else { 1. },
            );
        }
        approx(r.buff_stats[skills[0]]["max_stacks"], 4.);
    }
    // Marks are limited per type and target, not by the number of active areas.
    let mark = "VoltaicMarkPlayer";
    b.active_buffs.push(level_20(mark));
    link_buff(&mut b, mark, "SupportIncreaseLimitPlayerTwo");
    let r = pack_eval(b, &[]);
    assert_rejected_stat(&r, "unmodeled_buff_support", "base_limit_+");
    assert!(!r.buff_stats[mark].contains_key("skill_limit"));
}

#[test]
fn living_bomb_limit_and_detonation_threshold_do_not_multiply_one_explosion() {
    let mut b = skill("LivingBombPlayer", 20);
    let run = |b| pack_eval(b, &[MainHandAvgHit, SkillDurationSec]);
    let base = run(b.clone());
    approx(base.skill_use["living_bomb_limit"], 1.);
    approx(base.skill_use["bomb_threshold_pct"], 200.);
    assert!(!base.skill_use.contains_key("bomb_damage_required"));
    b.scenario.enemy_ailment_threshold = Some(1500.);
    link_main_support(&mut b, "SupportIncreaseLimitPlayer");
    let r = checked(run(b));
    approx(r.skill_use["living_bomb_limit"], 2.);
    approx(r.skill_use["bomb_damage_required"], 3000.);
    approx(r.skill_use["infinite_infusion_pickup_range"], 1.);
    approx(r.metrics[&MainHandAvgHit], base.metrics[&MainHandAvgHit]);
    approx(r.metrics[&SkillDurationSec], 7.5);
}

#[test]
fn corpse_consumption_uses_the_primary_limit_and_preserves_charge_events() {
    let run = |b| pack_eval(b, &[MainHandAvgHit, CombinedDps, SkillDurationSec]);
    let mut ritual = skill("ProfaneRitualPlayer", 20);
    ritual.skill_quality = 20;
    ritual.linked_supports = vec![
        "SupportCorpseConservationPlayer".into(),
        "SupportChargeProfusionPlayerTwo".into(),
        "SupportIncreaseLimitPlayer".into(),
    ];
    let r = checked(run(ritual));
    approx(r.skill_use["ritual_limit"], 6.);
    approx(r.skill_use["corpse_retention_pct"], 35.);
    approx(r.skill_use["expected_corpses_destroyed_at_limit"], 0.65);
    approx(r.skill_use["power_charges_per_ritual"], 1.3);
    approx(r.skill_use["random_charges_per_ritual"], 0.15);
    approx(r.metrics[&SkillDurationSec], 1.);
    approx(r.metrics[&CombinedDps], 39130. / 60.);

    let mut b = skill("BitterDeadPlayer", 20);
    b.linked_supports = vec![
        "SupportGorgePlayer".into(),
        "SupportCorpseConservationPlayer".into(),
    ];
    b.equipped_bases = ["FourFlaskLife9", "FourFlaskMana9"]
        .map(|id| (SlotKind::Flask, format!("Metadata/Items/Flasks/{id}")))
        .into();
    let corpse_mods = [
        ("base_chance_to_not_consume_corpse_%", 25.),
        ("life_flask_charges_gained_+%", 20.),
        ("damage_+%_if_you_have_consumed_a_corpse_recently", 15.),
    ];
    add_passives(&mut b, "corpse", &corpse_mods);
    for (set, quality, n) in [(0, 0, 7.), (1, 0, 7.), (1, 20, 8.), (2, 20, 8.)] {
        b.skill_set_index = set;
        b.skill_quality = quality;
        let r = checked(run(b.clone()));
        approx(r.skill_use["max_corpses_per_use"], n);
        approx(r.skill_use["corpse_retention_pct"], 50.);
        approx(r.skill_use["expected_corpses_destroyed_at_limit"], n * 0.5);
        approx(r.flasks[0].on_use["charges_per_corpse"], 12.);
        approx(r.flasks[1].on_use["charges_per_corpse"], 10.);
    }
    b.skill_set_index = 1; // Only the explosion hits. The core itself Chills.
    let hit = run(b.clone()).metrics[&MainHandAvgHit];
    assert!(hit > 0.);
    for (age, mult) in [(3.99, 1.15), (4., 1.)] {
        set_var(&mut b, ScenarioVar::SecondsSinceCorpseConsumed, age);
        approx(run(b.clone()).metrics[&MainHandAvgHit], hit * mult);
    }
    let unrelated = physical_with(
        100.,
        "bad",
        &[("base_chance_to_not_consume_corpse_%", 100.)],
    );
    assert_reason(&run(unrelated), "unexecuted_mod_key");
}

#[test]
fn persistent_fields_do_not_turn_ailment_magnitudes_into_hits() {
    for (skill, index, hit, complex) in [
        ("BitterDeadPlayer", 1, 398.5, false),
        ("SolarOrbPlayer", 1, 0., true),
        ("BallLightningPlayer", 1, 713., false),
        ("BallLightningPlayer", 2, 0., true),
        ("MountedChargePlayer", 2, 0., false),
        ("TearThroughRealityPlayer", 1, 0., true),
        ("ExplosiveSpearPlayer", 2, 817., true),
        ("FlamewalkerPlayer", 0, 0., true),
        ("RadiancePlayer", 0, 0., true),
        ("PlagueBearerNovaPlayer", 0, 0., true),
        ("ExplosiveShotPlayer", 2, 0., true),
        (
            "TriggeredInfernalEmpowermentExplosionPlayer",
            0,
            122.,
            false,
        ),
    ] {
        let mut b = physical(100.);
        b.skill_level = Some(level_20(skill));
        b.skill_set_index = index;
        let r = pack_eval(b, &[MainHandAvgHit]);
        approx(r.metrics[&MainHandAvgHit], hit);
        if complex {
            assert_reason(&r, "complex_mechanic");
        }
        if hit == 0. {
            assert!(!r.complete);
        }
    }
    let r = assert_pack_hit(level_20_part("BitterDeadPlayer", 2), 0.);
    approx(r.skill_use["chill_magnitude_hit"], (2404. + 3606.) / 2.);
    assert!(!r.skill_use.contains_key("freeze_buildup_hit"));

    let mut invalid = skill("CometPlayer", 20);
    invalid.trigger_group = Some(pobr_core::TriggerGroup {
        owner: level_20("Unknown"),
        quality: 0,
        others: vec![],
    });
    let r = pack_eval(invalid, &[MainHandAvgHit]);
    assert_reason(&r, "invalid_trigger_group");
    assert!(!r.skill_use.contains_key("chill_magnitude_hit"));
}

#[test]
fn thorns_combine_ranges_and_mitigate_each_critical_outcome_outside_skill_dps() {
    let mut b = physical(100.);
    b.scenario.apply_crit_average = true;
    b.scenario.enemy_armour = Some(1250.);
    b.scenario.enemy_resists[3] = 40.;
    let keys = [ThornsDamage, CombinedDps];
    let baseline = checked(eval_build(b.clone(), &keys)).metrics[&CombinedDps];
    let rolls = [
        ("thorns_minimum_base_physical_damage", 60.),
        ("thorns_maximum_base_physical_damage", 140.),
        ("thorns_maximum_base_lightning_damage", 30.),
        ("thorns_minimum_base_lightning_damage", 10.),
        ("thorns_damage_+%", 25.),
        ("base_thorns_critical_strike_chance", 1000.),
        ("base_thorns_critical_strike_multiplier_+", 50.),
        ("thorns_damage_has_%_chance_to_ignore_armour", 50.),
        ("base_life_leech_from_all_thorns_damage_permyriad", 1000.),
        ("melee_attack_deal_thorns_damage_chance_%_on_hit", 30.),
    ];
    add_passives(&mut b, "spikes", &rolls);
    let normal = 125. * (1. - 0.5 / 2.) + 15.;
    let crit = 312.5 * (1. - 0.5 / 3.5) + 37.5;
    let expected = 0.9 * normal + 0.1 * crit;
    let r = assert_values(
        b.clone(),
        [(ThornsDamage, expected), (CombinedDps, baseline)],
    );
    approx(r.skill_use["thorns_crit_chance"], 0.1);
    approx(r.skill_use["thorns_on_hit_pct"], 30.);
    approx(r.skill_use["unresisted_thorns_life_leech"], expected * 0.1);
    b.spell_base = Some(spell(&[DamageType::Cold], 50.));
    add_stat(&mut b, "spell", "spell_damage_+%", 100.);
    let r = assert_values(b, [(ThornsDamage, expected), (CombinedDps, 100.)]);
    assert!(!r.skill_use.contains_key("thorns_on_hit_pct"));
    // A partial range and reflected damage cannot supply an independent Thorns hit.
    let reflect = "physical_damage_to_return_to_melee_attacker";
    let partial = passive_build("partial", &[rolls[0], (reflect, 150.)]);
    let r = eval_build(partial, &[ThornsDamage]);
    assert_unsupported_stats(&r, &[rolls[0].0, reflect]);
    approx(r.metrics[&ThornsDamage], 0.);
}

#[test]
fn scavenged_plating_scales_both_endpoints_by_capped_stacks() {
    let plating = "ScavengedPlatingPlayer";
    let mut b = physical(100.);
    b.active_buffs.push(level_20(plating));
    link_buff(&mut b, plating, "SupportThornskinPlayerTwo");
    for (stacks, effective) in [(0., 0.), (3.9, 3.), (20., 10.)] {
        set_var(&mut b, ScenarioVar::ScavengedPlatingStacks, stacks);
        let thorns = (43. + 64.) / 2. * effective * 1.7;
        let expected = [(ThornsDamage, thorns), (CombinedDps, 100.)];
        assert_pack(b.clone(), expected);
    }
}

#[test]
fn secondary_hits_use_their_own_range_and_require_a_rate_only_for_events() {
    let run = |b| pack_eval(b, &[MainHandAvgHit, CritChance, HitDps]);
    let ice = "MidnightStarPlayer";
    let scopes = [
        ("attack_damage_+%", 500.),
        ("spell_damage_+%", 300.),
        ("area_damage_+%", 20.),
        ("warcry_damage_+%", 30.),
    ];
    let mut b = physical_with(999., "scope", &scopes);
    set_var(&mut b, Rage, 30.);
    b.scenario.enemy_evasion = Some(1e6);
    b.scenario.enemy_resists[1..3].copy_from_slice(&[50., 25.]);
    for (id, hit, crit) in [
        ("SeismicCryPlayer", 279. * 1.5, 0.),
        ("WolfArcticHowlPlayer", 232.5 * 1.5 * 0.75, 0.1),
        (
            "BlackPowderBlitzPlayer",
            744. * 1.2 * (0.4 + 0.6 * 0.5),
            0.15,
        ),
    ] {
        b.skill_level = Some(level_20(id));
        let r = run(b.clone());
        approx(r.metrics[&MainHandAvgHit], hit);
        approx(r.metrics[&CritChance], crit);
    }
    b.skill_level = Some(level_20(ice));
    let frozen = run(b.clone());
    let hit = 58.5 * 1.2 * 0.75;
    approx(frozen.metrics[&MainHandAvgHit], hit);
    approx(frozen.metrics[&CritChance], 0.11);
    assert_reason(&frozen, "missing_scenario_input:trigger_rate");
    approx(frozen.metrics[&HitDps], 0.);
    set_var(&mut b, ScenarioVar::TriggerRate, 2.);
    approx(run(b.clone()).metrics[&HitDps], 2. * hit);
    b.skill_level = None;
    b.active_buffs.push(level_20(ice));
    approx(run(b).buff_stats[ice]["main_hand_avg_hit"], hit);

    let echo = "SupportEchoingCryPlayer";
    let mut cry = with_support(skill("SeismicCryPlayer", 20), echo);
    cry.weapons.clear();
    approx(run(cry).metrics[&MainHandAvgHit], 279. * 0.6);
    let r = checked(run(with_support(skill("InfernalCryPlayer", 20), echo)));
    approx(r.buff_stats["InfernalCryPlayer"]["warcry_echoes"], 2.);
    approx(r.buff_stats["InfernalCryPlayer"]["area_mult"], 50.);
}

#[test]
fn native_damage_over_time_uses_only_declared_scaling_and_never_borrows_a_hit() {
    let modifiers = [
        ("attack_damage_+%", 100.),
        ("spell_damage_+%", 50.),
        ("projectile_damage_+%", 25.),
        ("base_reduce_enemy_cold_resistance_%", 20.),
    ];
    for (id, index, channel, per_minute, scale) in [
        ("BitterDeadPlayer", 3, "cold", 13282., 1.5 * 0.75),
        ("TriggeredCreepingChillPlayer", 0, "cold", 28174., 0.75),
        ("BladePlungePlayer", 3, "physical", 32214., 1.),
        ("WorldcutterPlayer", 1, "physical", 10612., 1.),
        ("TornadoShotPlayer", 1, "physical", 12522., 1.25),
        ("BlazingVortexPlayer", 1, "fire", 12522., 1.25),
        ("FlameWallPlayer", 0, "fire", 3575., 1.),
        ("EssenceDrainPlayer", 1, "chaos", 27288., 1.5),
        ("TriggeredWastingHexPlayer", 0, "chaos", 5000. + 17217., 1.),
    ] {
        let mut b = physical_with(100., "scopes", &modifiers);
        b.skill_level = Some(level_20(id));
        b.skill_set_index = index;
        b.scenario.enemy_resists[DamageType::Cold.idx()] = 25.;
        let r = pack_eval(b, &[MainHandAvgHit, CombinedDps]);
        approx(r.metrics[&MainHandAvgHit], 0.);
        approx(r.metrics[&CombinedDps], per_minute / 60. * scale);
        approx(
            r.skill_use[&format!("{channel}_dot_dps")],
            per_minute / 60. * scale,
        );
    }
}

#[test]
fn decay_is_a_resource_not_a_damaging_ailment() {
    let metrics = [CombinedDps, HitDps, SkillDurationSec, IgniteMult];
    let run = |b| pack_eval(b, &metrics);
    let mut b = skill("ProfaneRitualPlayer", 20);
    add_stat(&mut b, "decay", "decay_inflicted_+%", 50.);
    let r = run(b.clone());
    approx(r.metrics[&CombinedDps], 39130. / 60.);
    approx(r.metrics[&IgniteMult], 1.);
    approx(r.skill_use["decay_per_second"], 19565. / 60. * 1.5);
    link_main_support(&mut b, "SupportDecayPlayer");
    let r = run(b);
    approx(r.metrics[&CombinedDps], 39130. / 60. * 0.75);
    approx(r.skill_use["decay_per_second"], 19565. / 60. * 3.);
    let r = run(skill("EssenceDrainPlayer", 20));
    approx(r.metrics[&CombinedDps], r.metrics[&HitDps] + 27288. / 60.);
    approx(r.skill_use["decay_per_second"], 13644. / 60.);
    approx(r.metrics[&SkillDurationSec], 4.);
    let mut b = physical(100.);
    b.active_buffs.push(level_20("HeraldOfChayulaPlayer"));
    let r = run(b);
    approx(r.skill_use["decay_per_hit"], 108.);
    approx(r.skill_use["decay_per_second"], 108.);
    for coverage in [0., 0.5, 1., 2.] {
        let mut consumer = skill("SoulExtractionPlayer", 20);
        set_var(
            &mut consumer,
            ScenarioVar::ExternalDecayPerSecond,
            coverage * 160087. / 60.,
        );
        let r = run(consumer);
        approx(
            r.metrics[&CombinedDps],
            (9096. + 90958. * coverage.min(1.)) / 60.,
        );
    }
    approx(r.metrics[&CombinedDps], 100.);
}

#[test]
fn current_mana_and_high_mana_scale_their_own_spell_effects() {
    let mut b = BuildSpec {
        base_mana: 1000.,
        active_buffs: vec![level_20("PyromanticPactPlayer")],
        ..skill("CometPlayer", 20)
    };
    let run = |b| pack_eval(b, &[MainHandAvgHit]);
    for low in [false, true] {
        let mut unknown = b.clone();
        if low {
            activate(&mut unknown, ConditionKey::OnLowMana);
        }
        let r = run(unknown);
        assert_reason(&r, "missing_scenario_input:missing_mana_pct");
        assert_eq!(
            r.scenario_sources[&ScenarioVar::MissingManaPct],
            pobr_core::ScenarioSource::Missing
        );
        approx(r.metrics[&MainHandAvgHit], 984.);
        approx(r.skill_use["mana_cost"], 234.);
    }
    for (missing, cost, damage) in [
        (0., 295., 1.8),
        (35., 295., 1.48),
        (35.01, 234., 1.24),
        (36., 234., 1.24),
        (61., 234., 1.12),
        (80., 234., 1.08),
        (80.01, 234., 1.04),
        (90., 234., 1.04),
        (100., 234., 1.),
    ] {
        set_var(&mut b, ScenarioVar::MissingManaPct, missing);
        let r = run(b.clone());
        approx(r.skill_use["mana_cost"], cost);
        approx(r.skill_use["current_mana"], 10. * (100. - missing));
        approx(r.skill_use["pact_fire_gain_pct"], (damage - 1.) * 100.);
        assert_eq!(
            r.scenario_sources[&ScenarioVar::CurrentMana],
            pobr_core::ScenarioSource::Derived
        );
        approx(r.metrics[&MainHandAvgHit], 984. * damage);
        assert_eq!(
            r.scenario_sources[&ScenarioVar::MissingManaPct],
            pobr_core::ScenarioSource::Explicit
        );
    }
    b.skill_level = Some(level_20("IceShotPlayer"));
    b.active_buffs.push(level_20("ArchmagePlayer"));
    let mut no_input = b.clone();
    no_input.scenario.vars.clear();
    assert_no_missing_mana(&run(no_input));
    let before = run(b.clone());
    assert!(!before.skill_use.contains_key("pact_fire_gain_pct"));
    assert_no_missing_mana(&before);
    add_stat(&mut b, "quiver", "archmage_affects_attacks", 1.);
    let r = run(b);
    approx(before.skill_use["mana_cost"], 40.);
    approx(r.skill_use["mana_cost"], 101.);
    approx(
        r.metrics[&MainHandAvgHit],
        before.metrics[&MainHandAvgHit] * 1.4,
    );
}

fn assert_no_missing_mana(report: &EvalReport) {
    assert!(
        !report
            .coverage_gate
            .unsupported
            .iter()
            .any(|u| u.reason == "missing_scenario_input:missing_mana_pct")
    );
}

#[test]
fn pact_uses_observed_points_after_pool_settlement_and_keeps_archmage_independent() {
    use ScenarioVar::{CurrentMana, MissingManaPct};
    use pobr_core::{BuildPatch, ScenarioSource, Session};
    let mut b = BuildSpec {
        base_mana: 900.,
        active_buffs: vec![level_20("PyromanticPactPlayer"), level_20("ArchmagePlayer")],
        ..skill("CometPlayer", 20)
    };
    add_stat(&mut b, "pool", "base_maximum_mana", 100.);
    let eval = |b| pack_eval(b, &[MainHandAvgHit, MaxMana]);
    let mut high = b.clone();
    activate(&mut high, ConditionKey::HighMana);
    let unknown = eval(high.clone());
    assert_reason(&unknown, "missing_scenario_input:missing_mana_pct");
    approx(unknown.metrics[&MainHandAvgHit], 984. * 1.4);
    approx(unknown.skill_use["mana_cost"], 356.);
    assert!(!unknown.skill_use.contains_key("current_mana"));
    assert!(!unknown.skill_use.contains_key("pact_fire_gain_pct"));
    set_var(&mut high, CurrentMana, 350.);
    let low = checked(eval(high));
    assert_eq!(
        low.condition_sources[&ConditionKey::HighMana],
        ScenarioSource::Derived
    );
    assert!(!low.derived_conditions.contains(&ConditionKey::HighMana));
    assert!(low.derived_conditions.contains(&ConditionKey::OnLowMana));
    approx(low.skill_use["pact_fire_gain_pct"], 12.);
    approx(low.skill_use["mana_cost"], 295.);
    for (points, pct, high) in [
        (0., 0., false),
        (199., 4., false),
        (200., 8., false),
        (649., 24., false),
        (650., 48., true),
        (1000., 80., true),
        (1500., 120., true),
    ] {
        set_var(&mut b, CurrentMana, points);
        let r = checked(eval(b.clone()));
        assert_eq!(r.scenario_sources[&CurrentMana], ScenarioSource::Explicit);
        assert_eq!(r.scenario_sources[&MissingManaPct], ScenarioSource::Derived);
        approx(r.metrics[&MaxMana], 1000.);
        approx(r.metrics[&MainHandAvgHit], 984. * (1.4 + pct / 100.));
        assert_eq!(r.derived_conditions.contains(&ConditionKey::HighMana), high);
        approx(r.skill_use["mana_cost"], if high { 356. } else { 295. });
        approx(r.skill_use["pact_fire_gain_pct"], pct);
    }

    // Both batch and committed patches replace the other representation, even at zero.
    let mut s = Session::open_with_pack(b.clone(), load_pack()).unwrap();
    let loss = BuildPatch::SetScenarioVar {
        var: MissingManaPct,
        value: 80.,
    };
    let empty = BuildPatch::SetScenarioVar {
        var: CurrentMana,
        value: 0.,
    };
    let batch = s
        .eval_batch(
            &[vec![loss.clone()], vec![loss.clone(), empty.clone()]],
            &[MainHandAvgHit],
        )
        .unwrap();
    approx(batch.values[0], 984. * 1.48);
    approx(batch.values[1], 984. * 1.4);
    assert_eq!(batch.complete, [true, true]);
    s.apply_patch(&loss);
    approx(s.eval(&[]).skill_use["current_mana"], 200.);
    s.apply_patch(&empty);
    approx(s.eval(&[]).skill_use["current_mana"], 0.);

    for (points, missing) in [
        (Some(-1.), None),
        (Some(1501.), None),
        (Some(650.5), None),
        (Some(500.), Some(0.)),
        (None, Some(-1.)),
        (None, Some(101.)),
    ] {
        let mut bad = b.clone();
        bad.scenario.vars.clear();
        if let Some(n) = points {
            set_var(&mut bad, CurrentMana, n);
        }
        if let Some(p) = missing {
            set_var(&mut bad, MissingManaPct, p);
        }
        let r = eval(bad);
        assert_reason(&r, "invalid_event_input");
        approx(r.metrics[&MainHandAvgHit], 984. * 1.4);
        assert!(!r.skill_use.contains_key("pact_fire_gain_pct"));
    }
    b.scenario.vars.clear();
    let mut channel = b.clone();
    channel.skill_level = Some(level_20("BonestormPlayer"));
    let r = eval(channel);
    assert_no_missing_mana(&r);
    assert!(!r.skill_use.contains_key("pact_fire_gain_pct"));
    add_stat(&mut b, "bm", "keystone_blood_magic", 1.);
    let r = eval(b);
    assert_no_missing_mana(&r);
    approx(r.metrics[&MaxMana], 0.);
    approx(r.metrics[&MainHandAvgHit], 984.);
}

#[test]
fn step3_cooldown_reload_res_modifiers_and_survival_defences() {
    // Cooldown rate cap: 1000ms base cooldown with +100% cooldown recovery -> 0.5s -> snapped up
    // to 33ms tick (16 ticks = 0.528s -> ~1.8939/s), below weapon's 4.0 APS.
    let mut cd = physical_with(100.0, "cd", &[("base_cooldown_speed_+%", 100.0)]);
    cd.weapons[0].base_aps = 4.0;
    cd.skill_cooldown_ms = Some(1000.0);
    let expected_cd_rate = 1.0 / ((0.5_f64 / 0.033).ceil() * 0.033);
    assert_values(cd, [(CombinedAps, expected_cd_rate)]);

    // Crossbow reload cycle: 2.0 APS (0.5s shot) + 1000ms reload -> 1.5s cycle -> 0.6667/s.
    let mut xbow = physical(100.0);
    xbow.weapons[0].base_aps = 2.0;
    xbow.skill_reload_time_ms = Some(1000.0);
    assert_values(xbow, [(CombinedAps, 1.0 / 1.5)]);

    // Exposure changes the target's resistance. Inversion is rolled per eligible hit.
    let mut fire = fire_spell();
    fire.scenario.enemy_resists = [0.0, 50.0, 0.0, 0.0, 0.0];
    let mut exposed = fire.clone();
    exposed.scenario.enemy_exposures = [0.0, -20.0, 0.0, 0.0, 0.0];
    add_stat(&mut exposed, "exp", "exposure_effect_+%", 50.0);
    assert_hit(exposed, 80.0);

    for (id, value, condition) in [
        (
            "empowered_skills_treat_enemy_resistances_as_negated_on_elemental_damage_hit_%_chance",
            100.,
            ConditionKey::EmpoweredAttack,
        ),
        (
            "treat_frozen_enemy_monster_resistances_as_inverted",
            1.,
            ConditionKey::EnemyFrozen,
        ),
    ] {
        let mut b = fire.clone();
        add_stat(&mut b, "invert", id, value);
        assert_hit(b.clone(), 50.);
        activate(&mut b, condition);
        assert_hit(b, 150.);
    }
    let chance = "treat_enemy_resistances_as_negated_on_elemental_damage_hit_%_chance";
    add_stat(&mut fire, "weakspot", chance, 15.);
    assert_hit(fire.clone(), 65.);
    add_stat(
        &mut fire,
        "penetration",
        "base_penetrate_elemental_resistances_%",
        20.,
    );
    assert_hit(fire.clone(), 0.85 * 70. + 0.15 * 150.);
    fire.scenario.enemy_resists[1] = -50.;
    assert_hit(fire, 0.85 * 150. + 0.15 * 70.);

    // ArmourAppliesToElem + partial ManaBeforeLife + Deflection strictly raise FireMaxHit / EHP.
    let mut survival = BuildSpec {
        base_life: 1000.0,
        base_mana: 1000.0,
        base_armour: 10_000.0,
        base_evasion: 5_000.0,
        ..Default::default()
    };
    survival.scenario.base_resistance_penalty = 0.0;
    survival.scenario.enemy_accuracy = Some(1000.0);
    survival.scenario.enemy_hit_damage = Some([500.0; 5]);
    let metrics = [FireMaxHit, Ehp];
    let s0 = eval_build(survival.clone(), &metrics);
    let defences = [
        ("base_armour_%_applies_to_fire_damage", 100.0),
        (MANA_BEFORE_LIFE, 50.0),
        ("base_deflection_rating_%_of_evasion_rating", 100.0),
    ];
    add_passives(&mut survival, "def", &defences);
    let s1 = checked(eval_build(survival, &metrics));
    assert!(s1.metrics[&FireMaxHit] > s0.metrics[&FireMaxHit] * 1.5);
    assert!(s1.metrics[&Ehp] > s0.metrics[&Ehp] * 1.5);
}

#[test]
fn ward_only_absorbs_lethal_damage_and_recovery_does_not_inflate_capacity() {
    let ward = [
        ("base_maximum_ward", 200.),
        ("ward_regeneration_rate_+%", 20.),
        ("recover_X_ward_on_block", 40.),
        ("maximum_darkness", 5.),
        ("recover_ward_as_well_as_mana_from_mana_regeneration", 1.),
    ];
    let mut b = passive_build("ward", &ward);
    for (missing, hit, loss) in [(0., 500., 500.), (50., 1050., 999.), (100., 1050., 1050.)] {
        set_var(&mut b, ScenarioVar::MissingWardPct, missing);
        b.scenario.incoming_chaos_hit = hit;
        let expected = [
            (MaxWard, 200.),
            (ChaosLifeTaken, loss),
            (PhysMaxHit, 1200. - 2. * missing),
            (LifeBeforeHit, 1000.),
        ];
        let r = assert_values(b.clone(), expected);
        approx(r.skill_use["ward_per_second"], 24.);
        approx(r.skill_use["ward_on_block"], 40.);
        approx(r.skill_use["max_darkness"], 35.);
    }
    activate(&mut b, ConditionKey::OnLeyline);
    b.spell_base = fire_spell().spell_base;
    let remnants = "MetaRemnantsOfKalguurPlayer";
    b.active_buffs = vec![level_20(remnants), level_20("LeylinesPlayer")];
    for (missing, hit, rate) in [(100., 100., 24.), (50., 129., -5582. / 60.)] {
        set_var(&mut b, ScenarioVar::MissingWardPct, missing);
        let r = assert_pack_hit(b.clone(), hit);
        approx(r.skill_use["ward_per_second"], rate);
        assert_eq!(r.skill_use.contains_key("ward_on_block"), rate > 0.);
        approx(
            r.buff_stats[remnants]["ward_per_remnant"],
            if rate > 0. { 205. } else { 0. },
        );
    }
}

#[test]
fn level_steps_feed_item_defences_before_quality_and_global_increases() {
    let slot = SlotKind::Armour;
    for (suffix, evasion, ward) in [("", 36., 0.), ("Verisium", 24., 12.)] {
        let id = format!("Metadata/Items/Armours/Gloves/FourGlovesDexIntAscendancy{suffix}");
        let tree = [
            ("global_armour_evasion_energy_shield_+%", 50.),
            ("maximum_life_per_10_levels", 7.),
            ("life_per_level", 2.),
        ];
        let mut b = passive_build("tree", &tree);
        b.equipped_bases.push((slot, id.clone()));
        for (level, shown) in [(20, [0.; 4]), (21, [0.; 4]), (21, [0., evasion, 12., 0.])] {
            b.level = level;
            b.item_armour_overrides = vec![ArmourOverride(slot, id.clone(), shown, 0., 20.)];
            let expected = [
                (Evasion, evasion * 1.5),
                (MaxEs, 18.),
                (MaxWard, ward),
                (MaxLife, 1014. + 2. * f64::from(level)),
            ];
            assert_pack(b.clone(), expected);
        }
    }
}

#[test]
fn local_defences_and_printed_totals_feed_the_same_shield() {
    let id = "Metadata/Items/Armours/Shields/FourShieldStr6EndgameVerisium";
    let mut b = shield_wall(id);
    b.packets.push(item_pkt(
        "shield",
        Shield,
        &[
            ("local_base_physical_damage_reduction_rating", 44., true),
            ("local_armour_and_energy_shield_+%", 50., true),
            ("local_additional_block_chance_%", 4., true),
            ("local_block_chance_+%", 20., true),
            ("local_ward", 24., true),
        ],
    ));
    let eval = |b| pack_eval(b, &[Armour, BlockChance, MaxWard, MainHandAvgHit]);
    // (156 + 44) × 1.5 × 1.2 armour, (26 + 4) × 1.2 block, (106 + 24) × 1.2 ward.
    b.item_armour_overrides
        .push(ArmourOverride(WeaponOff, id.into(), [0.; 4], 0., 20.));
    let rolled = eval(b.clone());
    for (k, v) in [(Armour, 360.), (BlockChance, 36.), (MaxWard, 156.)] {
        approx(rolled.metrics[&k], v);
    }
    b.item_armour_overrides = serde_json::from_value(serde_json::json!([[
        "weapon_off",
        id,
        [360., 0., 0., 36.],
        156.
    ]]))
    .unwrap();
    let shown = eval(b.clone());
    assert_eq!(rolled.metrics, shown.metrics);
    assert_eq!(rolled.coverage_gate, shown.coverage_gate);
    let assert_supported = |r: &EvalReport, id: &str| {
        let issues = &r.coverage_gate.unsupported;
        assert!(
            issues.iter().all(|u| u.instance_id.0 != id),
            "{id}: {issues:?}"
        );
    };
    assert_supported(&shown, "shield");
    b.allocated_passives.push(23005);
    approx(eval(b.clone()).metrics[&BlockChance], 35.);
    // Renly's Training replaces a shield's base block and grants nothing on its own.
    let mut unshielded = BuildSpec {
        allocated_passives: vec![23005],
        ..Default::default()
    };
    assert_pack(unshielded.clone(), [(BlockChance, 0.)]);
    unshielded
        .equipped_bases
        .push((WeaponMain, BASIC_WAND.into()));
    assert_pack(unshielded, [(BlockChance, 0.)]);
    b.allocated_passives.clear();

    let mut held = b.clone();
    held.weapon_quality[0] = 20.;
    held.packets.push(item_pkt(
        "mace",
        WeaponMain,
        &[
            ("local_physical_damage_+%", 50., true),
            ("local_life_gain_per_target", 7., true),
        ],
    ));
    add_stat(&mut held, "rally", RALLY, 10.);
    let metrics = [LifeGainOnHit, AllyInPresenceBonusDamage, MainHandAvgHit];
    let r = pack_eval(held, &metrics);
    approx(r.metrics[&LifeGainOnHit], 0.);
    approx(r.metrics[&AllyInPresenceBonusDamage], 27.);
    approx(r.metrics[&MainHandAvgHit], shown.metrics[&MainHandAvgHit]);
    assert_supported(&r, "mace");
    let body = "Metadata/Items/Armours/BodyArmours/FourBodyStr12";
    let share = "local_%_of_item_armour_granted_to_allies_in_presence";
    b.packets
        .push(item_pkt("body", SlotKind::Armour, &[(share, 13., true)]));
    assert_rejected_stat(&eval(b.clone()), "unmapped_stat_id", share);
    equip_armour(&mut b, SlotKind::Armour, body, [1000., 0., 0., 0.]);
    let granted = eval(b);
    approx(granted.metrics[&Armour], 1360.);
    approx(granted.skill_use["ally_armour"], 130.);

    // Weapons grant flat Runic Ward globally (`base_maximum_ward`), never via `local_ward`:
    // Arcane Archery halves Wand bonuses (-50%), while stray `local_ward` on a Wand fails closed.
    let wand = "Metadata/Items/Weapons/OneHandWeapons/Wands/FourWandUnique2VerisiumUnique3";
    let mut wand_build = BuildSpec {
        skip_base_implicits: true,
        equipped_bases: vec![(WeaponOff, wand.into())],
        packets: vec![
            pobr_core::SourcePacket {
                provenance: pobr_core::Provenance {
                    entity_id: wand.into(),
                    ..Default::default()
                },
                ..item_pkt("wand", WeaponOff, &[("base_maximum_ward", 300., false)])
            },
            passive_pkt(
                "archery",
                &[("keystone_arcane_archery", 1.), ("maximum_ward_+%", 10.)],
            ),
        ],
        ..Default::default()
    };
    let wand_res = pack_eval(wand_build.clone(), &[MaxWard]);
    approx(wand_res.metrics[&MaxWard], 165.);
    assert_supported(&wand_res, "wand");

    wand_build.packets[0] = pobr_core::SourcePacket {
        provenance: pobr_core::Provenance {
            entity_id: wand.into(),
            ..Default::default()
        },
        ..item_pkt("wand_local", WeaponOff, &[("local_ward", 300., true)])
    };
    let stray = pack_eval(wand_build, &[MaxWard]);
    approx(stray.metrics[&MaxWard], 0.);
    assert_rejected_stat(&stray, "unexecuted_mod_key", "local_ward");
}

#[test]
fn step3_pack_quality_multi_stat_set_and_rpn_support_compat() {
    let pack = load_pack();
    let hit = |build| eval_pack(&pack, build, &[MainHandAvgHit]);
    let shield_id = &pack
        .base_items
        .iter()
        .find(|b| b.id.contains("/Shields/"))
        .expect("pack has a shield base item")
        .id;
    let with_shield = |id| BuildSpec {
        equipped_bases: vec![(Shield, shield_id.clone())],
        item_armour_overrides: vec![armour_override(Shield, shield_id, 1000.0, 25.0)],
        ..skill(id, 20)
    };
    // Quality adds 40 points to the wall's own 100% more damage when destroyed.
    let sw_base = |quality: u16, slammed: bool| {
        let mut b = with_shield("ShieldWallPlayer");
        b.skill_quality = quality;
        if slammed {
            activate(&mut b, ShieldWallSlammed);
        }
        b
    };
    let wall_hit = |quality, slammed| hit(sw_base(quality, slammed)).metrics[&MainHandAvgHit];
    let base = wall_hit(0, false);
    for (time, own, scale) in [(0.49, false, 0.2), (0.5, false, 1.), (0., true, 2.)] {
        let mut b = sw_base(0, own);
        b.scenario.vars.extend([
            (ScenarioVar::SecondsSinceShieldWallPlaced, time),
            (ScenarioVar::ShieldWallSegmentDamage, 100.),
        ]);
        let r = hit(b);
        approx(r.metrics[&MainHandAvgHit], base * scale);
        approx(
            r.skill_use["segment_life_left"],
            if own { 0. } else { 12614. },
        );
        approx(r.skill_use["max_wall_span_m"], 14.);
        approx(r.skill_use["wall_step_seconds"], 0.04);
    }
    let extra = checked(hit(with_support(
        sw_base(0, false),
        "SupportIncreaseLimitPlayer",
    )));
    approx(extra.skill_use["max_wall_span_m"], 21.);
    approx(extra.metrics[&MainHandAvgHit], base);
    for (stat, value) in [("temporary_minion_limit_+", 1.), ("base_limit_+", 0.5)] {
        let mut b = sw_base(0, false);
        add_stat(&mut b, "invalid", stat, value);
        let r = hit(b);
        assert_rejected_stat(&r, "unexecuted_mod_key", stat);
        approx(r.skill_use["max_wall_span_m"], 14.);
    }
    let wall = with_support(sw_base(0, false), "SupportAhnsCitadelPlayer");
    let line = hit(wall.clone());
    approx(line.skill_use["fissures_per_use"], 1.);
    approx(line.skill_use["max_wall_span_m"], 23.1);
    let split = hit(with_support(wall, "SupportKaomsMadnessPlayer"));
    approx(split.skill_use["fissures_per_use"], 4.);
    approx(split.metrics[&MainHandAvgHit], base * 0.8);
    assert!(base > 0.0);
    approx(wall_hit(20, false), base);
    let slammed = wall_hit(0, true);
    approx(slammed, base * 2.0);
    approx(wall_hit(20, true), base * 2.4);
    let mut separate = sw_base(20, true);
    add_stat(
        &mut separate,
        "other",
        "shield_wall_damage_+%_final_when_slammed",
        40.,
    );
    assert_pack_hit(separate, base * 2.4 * 1.4);

    for (id, index, radius) in [
        ("BallLightningPlayer", 0, 22.),
        ("FirestormPlayer", 0, 12.),
        ("FirestormPlayer", 1, 17.),
        ("FrostBombPlayer", 0, 31.), // 24 base + 7 from gem level.
    ] {
        let mut b = level_20_part(id, index);
        b.skill_quality = 20;
        approx(
            hit(b).active_skill_stats["active_skill_base_area_of_effect_radius"].0,
            radius,
        );
    }
    let mut ice = skill("IceShotPlayer", 20);
    common::equip_bow(&mut ice);
    ice.skill_quality = 20;
    approx(hit(ice).skill_use["chill_effect_mult"], 180.);

    // ShieldBlockPlayer off-hand damage comes from `constant_stats` (`per_5_shield_armour`).
    let block_hit = hit(with_shield("ShieldBlockPlayer")).metrics[&MainHandAvgHit];
    assert!(
        block_hit > 500.0,
        "expected ShieldBlockPlayer constant_stats off-hand damage > 500, got {block_hit}"
    );

    for (id, chance) in [
        ("CometPlayer", 0.13),
        ("BallLightningPlayer", 0.07),
        ("SparkPlayer", 0.11),
    ] {
        let mut b = skill(id, 20);
        b.skill_set_index = 1;
        let crit = |b| pack_metric(b, CritChance);
        approx(crit(b.clone()), chance);
        add_stat(
            &mut b,
            "override",
            "base_spell_critical_strike_chance_override_permyriad",
            400.,
        );
        approx(crit(b), 0.04);
    }
    // Multi-StatSet: GasArrowPlayer set 1 is GasDegen (`display_statset_no_hit_damage` -> 0 hit),
    // while set 2 is GasExplosion (damaging hit > 0).
    let mut gas_arrow = skill("GasArrowPlayer", 20);
    gas_arrow.skill_set_index = 1;
    approx(hit(gas_arrow.clone()).metrics[&MainHandAvgHit], 0.0);
    gas_arrow.skill_set_index = 2;
    assert!(hit(gas_arrow).metrics[&MainHandAvgHit] > 0.0);

    // RPN check: SupportCloseCombatPlayer requires Melee/Attack and must NOT apply to SparkPlayer.
    let mut spark = skill("SparkPlayer", 20);
    spark.scenario.enemy_distance = Some(10.0);
    let rcc = hit(with_support(spark.clone(), "SupportCloseCombatPlayer"));
    let rbase = hit(spark);
    assert_reason(&rcc, "inapplicable_support");
    approx(rcc.metrics[&MainHandAvgHit], rbase.metrics[&MainHandAvgHit]);
}

#[test]
fn conditional_life_payment_uses_the_available_pool_and_whole_rage_steps() {
    let mut b = with_support(skill("SunderPlayer", 20), "SupportMedvedsFelling");
    b.base_life = 1000.;
    add_stat(
        &mut b,
        "reserved",
        "life_reserved_by_stat_only_for_midnight_bargain_and_infernalist_%",
        50.,
    );
    let run = |b| pack_eval(b, &[CombinedAps, RageOnHit]);
    assert_reason(&run(b.clone()), "missing_scenario_input:rage");
    set_var(&mut b, Rage, 30.);
    let unknown = run(b.clone());
    assert_reason(&unknown, "missing_scenario_input:missing_life_pct");
    let speed = unknown.metrics[&CombinedAps];
    assert!(speed > 0.);
    for (rage, missing, upfront, paid, mult, gain) in [
        (4., 0., 0., 0., 1., 6.),
        (5., 0., 0., 10., 1.05, 6.),
        (30., 87., 4., 60., 1.30, 6.),
        (30., 87., 5., 0., 1., 0.),
        (30., 88., 0., 0., 1., 0.),
        (30., 90., 0., 0., 1., 0.),
    ] {
        set_var(&mut b, Rage, rage);
        set_var(&mut b, ScenarioVar::MissingLifePct, missing);
        set_var(&mut b, ScenarioVar::SkillLifeCost, upfront);
        let r = checked(run(b.clone()));
        approx(r.metrics[&CombinedAps], speed * mult);
        approx(r.metrics[&RageOnHit], gain);
        approx(r.skill_use["conditional_life_cost"], paid);
    }
}

#[test]
fn step4_rpn_implicit_or_surrounded_offset_and_chaos_dot() {
    // 1. Surrounded offset: NearbyEnemies=1 normally fails (<5), succeeds with offset=-4 (>=1).
    let mut surr = physical_with(
        100.0,
        "surr",
        &[("attack_damage_+%_while_surrounded", 100.0)],
    );
    set_var(&mut surr, ScenarioVar::NearbyEnemies, 5.5);
    let invalid = eval_build(surr.clone(), &[MainHandAvgHit]);
    assert_reason(&invalid, "invalid_event_input");
    approx(invalid.metrics[&MainHandAvgHit], 100.);
    set_var(&mut surr, ScenarioVar::NearbyEnemies, 1.0);
    assert_hit(surr.clone(), 100.0);

    add_stat(&mut surr, "helm", SURROUNDED_OFFSET, -4.0);
    assert_hit(surr, 200.0);

    // 2. Implicit-OR RPN: SupportRageforgedPlayerTwo (`allowed = ['Hit', 'DamageOverTime']`)
    //    must apply to a Hit skill like SunderPlayer when Rage >= 10.
    let hit = |build| pack_eval(build, &[MainHandAvgHit]);
    let mut sunder = skill("SunderPlayer", 20);
    let metrics = [SkillDurationSec, ArmourBreakAmount];
    let debuff = pack_eval(sunder.clone(), &metrics);
    approx(debuff.metrics[&SkillDurationSec], 15.);
    approx(debuff.metrics[&ArmourBreakAmount], 0.);
    approx(debuff.skill_use["last_wave_length_m"], 1.7);
    approx(debuff.skill_use["max_shockwaves_per_wave"], 7.);
    approx(debuff.skill_use["aftershock_spacing_pct"], 90.);
    approx(debuff.skill_use["aftershock_angle_degrees"], 60.);
    set_var(&mut sunder, Rage, 30.0);
    let rs0 = hit(sunder.clone());
    let mut sunder = with_support(sunder, "SupportRageforgedPlayerTwo");
    let rs1 = hit(sunder.clone());
    approx(rs1.skill_use["expected_rage_left"], 23.);
    set_var(&mut sunder, Rage, 9.);
    let under = hit(sunder.clone());
    approx(under.skill_use["expected_rage_left"], 9.);
    sunder.linked_supports = vec!["SupportMomentumPlayer".into()];
    for (moved, mult) in [(1.99, 1.), (2., 1.4)] {
        set_var(&mut sunder, ScenarioVar::MetresMovedDuringSkill, moved);
        let moved_hit = hit(sunder.clone()).metrics[&MainHandAvgHit];
        approx(moved_hit, under.metrics[&MainHandAvgHit] * mult);
    }
    approx(
        rs1.metrics[&MainHandAvgHit],
        rs0.metrics[&MainHandAvgHit] * 1.35,
    );

    // A zero native multiplier is shared by non-attacks and ordinary 100% attacks.
    // Only the latter may borrow the weapon. Explicit secondary rows and DoT survive.
    for (id, level, hit, dps) in [
        ("EnduringLegacyReservationPlayer", 18, 0., 0.),
        ("HydraPlayer", 8, 0., 0.),
        ("MetaMirageArcherPlayer", 20, 0., 0.),
        ("SummonBloodboundCourtesanPlayer", 20, 0., 0.),
        ("TimeFreezePlayer", 20, 0., 0.),
        ("ExecutePlayer", 20, 100., 100.),
        ("EarthshatterPlayer", 13, 100., 100. / 1.1),
        ("Melee1HSwordPlayer", 1, 100., 100.),
        ("ProfaneRitualPlayer", 19, 0., 33754. / 60.),
        ("HollowFocusPlayer", 20, 237., 237.),
        ("BitterDeadPlayer", 20, 398.5, 398.5 / 0.75),
        ("TriggeredManaFlarePlayer", 1, 0., 0.),
        ("TriggeredFrozenVortexPlayer", 1, 0., 0.),
    ] {
        let mut b = skill(id, level);
        b.weapons = vec![main_hand(100., 1., 0.)];
        let r = pack_eval(b, &[MainHandAvgHit, CombinedDps]);
        approx(r.metrics[&MainHandAvgHit], hit);
        approx(r.metrics[&CombinedDps], dps);
    }
    let missing = hit(skill("SoulforgedArrowsReservationPlayer", 20));
    assert_reason(&missing, "missing_primary_skill_base_multiplier");
    approx(missing.metrics[&MainHandAvgHit], 0.);
}

#[test]
fn granted_attacks_keep_their_own_base_and_shield_steps() {
    let mut b = physical(999.);
    let banner = "CulturalBannerKalguurPlayer";
    let rune = "CulturalBannerKalguurRunePlayer";
    let spray = "MagmaSprayPlayer";
    b.active_buffs = [banner, "MagmaBarrierPlayer", "CurseOfRepulsionPlayer"]
        .map(level_20)
        .into();
    let run = |b| checked(pack_eval(b, &[MainHandAvgHit]));
    let r = run(b.clone());
    let hit = "main_hand_avg_hit";
    approx(r.buff_stats[rune][hit], 117.5 * 1.95);
    approx(
        r.buff_stats["CurseOfRepulsionShockwavePlayer"][hit],
        160. * 2.04,
    );
    assert!(!r.buff_stats[spray].contains_key(hit));
    equip_armour(&mut b, Shield, BASIC_SHIELD, [315., 164., 0., 0.]);
    link_buff(&mut b, banner, "SupportLightningExposurePlayer");
    let r = run(b);
    approx(r.buff_stats[spray][hit], (129. + (21. + 10.) * 6.) * 6.94);
    approx(r.buff_stats[rune][hit], 117.5 * 1.95);
    approx(r.metrics[&MainHandAvgHit], 999.);
}

#[test]
fn periodic_triggers_distinguish_active_pulses_from_missing_and_zero_activation() {
    for (skill_id, ms) in [("EternalScreamsPlayer", 500.), ("GeyserPlayer", 150.)] {
        let mut b = skill(skill_id, 20);
        let run = |b| pack_eval(b, &[HitDps, MainHandAvgHit]);
        let unknown = run(b.clone());
        approx(unknown.skill_use["active_hit_rate"], 1000. / ms);
        assert!(unknown.unavailable_metrics.contains_key(&HitDps));
        assert!(unknown.metrics[&MainHandAvgHit] > 0.);
        set_var(&mut b, ScenarioVar::TriggerRate, 0.);
        let idle = run(b.clone());
        assert!(idle.unavailable_metrics.is_empty());
        approx(idle.metrics[&HitDps], 0.);
        set_var(&mut b, ScenarioVar::TriggerRate, 1.);
        let active = run(b);
        approx(active.skill_use["hit_rate"], 1000. / ms);
    }
}

#[test]
fn triggered_hits_keep_their_own_damage_and_share_an_observed_rate() {
    let metrics = [
        MainHandAvgHit,
        CritChance,
        MainHandAps,
        TotalTriggerRate,
        CombinedDps,
    ];
    for (id, hit, crit) in [
        ("TriggeredThunderousImpactPlayer", 559.5 * 4.87, 0.09),
        ("UniqueEarthboundTriggeredSparkPlayer", 113.5, 0.09),
        ("TriggeredGasCloudPlayer", 779., 0.),
    ] {
        let mut b = skill(id, 20);
        b.weapons = vec![main_hand(100., 3., 0.)];
        for rate in [None, Some(0.), Some(1.), Some(2.)] {
            let mut b = b.clone();
            if let Some(value) = rate {
                set_var(&mut b, ScenarioVar::TriggerRate, value);
            }
            let r = pack_eval(b, &metrics);
            assert_eq!(
                r.coverage_gate
                    .unsupported
                    .iter()
                    .any(|e| e.reason == "missing_scenario_input:trigger_rate"),
                rate.is_none()
            );
            assert_eq!(
                r.trigger_status,
                Some(if rate.is_some() {
                    pobr_core::TriggerStatus::Observed
                } else {
                    pobr_core::TriggerStatus::Missing
                })
            );
            assert_eq!(
                r.unavailable_metrics.contains_key(&CombinedDps),
                rate.is_none()
            );
            assert!(!r.unavailable_metrics.contains_key(&MainHandAvgHit));
            assert_eq!(r.trigger_rates.contains_key(id), rate.is_some());
            assert_eq!(
                r.scenario_sources[&ScenarioVar::TriggerRate],
                if rate.is_some() {
                    pobr_core::ScenarioSource::Explicit
                } else {
                    pobr_core::ScenarioSource::Missing
                }
            );
            let aps = rate.unwrap_or_default();
            for (key, value) in metrics.into_iter().zip([hit, crit, aps, aps, hit * aps]) {
                approx(r.metrics[&key], value);
            }
        }
    }
    let mut scheduled = skill("UniqueEarthboundTriggeredSparkPlayer", 20);
    scheduled.triggers.push(pobr_core::TriggerSpec {
        skill_id: "UniqueEarthboundTriggeredSparkPlayer".into(),
        cooldown_s: 0.1,
        source_trigger_rate: 2.,
    });
    let r = pack_eval(scheduled, &metrics);
    assert_eq!(r.trigger_status, Some(pobr_core::TriggerStatus::Scheduled));
    approx(r.metrics[&CombinedDps], 113.5 * 2.);
    assert_eq!(
        r.scenario_sources[&ScenarioVar::TriggerRate],
        pobr_core::ScenarioSource::Derived
    );
    for (id, hand_rate, scale) in [
        ("FireTrapPlayer", 1., 4.49),
        ("BloodstalkerProjectilePlayer", 2., 10.82 * 0.65),
    ] {
        let mut b = skill(id, 20);
        b.weapons = vec![main_hand(100., 3., 0.), weapon(WeaponOff, 60., 60.)];
        set_var(&mut b, ScenarioVar::TriggerRate, 2.);
        let r = pack_eval(b, &[MainHandAps, OffHandAps, HitDps]);
        for hand in [MainHandAps, OffHandAps] {
            approx(r.metrics[&hand], hand_rate);
        }
        approx(r.metrics[&HitDps], 160. * scale * hand_rate);
    }
}

#[test]
fn codex_audit_regressions() {
    // #4 Elemental gain-as-extra must expand to Fire/Cold/Lightning sources on Cold spell.
    let mut elem_gain = passive_build(
        "eg",
        &[("non_skill_base_elemental_damage_%_to_gain_as_fire", 20.0)],
    );
    elem_gain.spell_base = Some(spell(&[DamageType::Cold], 100.));
    assert_values(elem_gain, [(CombinedDps, 120.0)]);

    // #5 Melee physical support requires PHYS (must NOT scale 100% phys->fire converted hit);
    //    Pinpoint Crit More scales base 100% crit damage bonus (2.0 -> 1.70).
    let support_mods = [
        (SKILL_PHYS_TO_FIRE, 100.0),
        ("support_melee_physical_damage_+%_final", 35.0),
        (
            "support_pinpoint_critical_strike_multiplier_+%_final",
            -30.0,
        ),
    ];
    let melee_conv = physical_with(780.0, "mc", &support_mods);
    assert_values(melee_conv, [(MainHandAvgHit, 780.0), (CritMult, 1.70)]);

    // #7 Forbid-damage flags cover DoT: base_deal_no_chaos_damage blocks poison;
    //    never_ignite blocks explicit base_ignite_dps.
    let prohibitions = [
        (POISON_CHANCE, 100.0),
        ("base_deal_no_chaos_damage", 1.0),
        ("never_ignite", 1.0),
    ];
    let mut no_chaos_psn = physical_with(1000.0, "forbid", &prohibitions);
    no_chaos_psn.base_ignite_dps = 500.0;
    assert_values(no_chaos_psn, [(PoisonDps, 0.0), (IgniteDps, 0.0)]);

    // #8 Poison stack rate respects hit_chance and zero attack speed returns 0.0.
    let mut poison = physical_with(1000.0, "psn", &[(POISON_CHANCE, 100.0)]);
    let mut low_hit = poison.clone();
    low_hit.scenario.enemy_evasion = Some(1_000_000.0); // floors hit_chance to 5%
    // 1.0 APS * 0.05 hit_chance * 1.0 chance * 4.0s = 0.20 stacks -> 40.0 DPS (not 200.0!)
    assert_values(low_hit.clone(), [(PoisonDps, 40.0)]);
    // Raising stack cap from 1 -> 2 when expected stacks = 0.20 must remain smooth (40.0).
    add_stat(&mut low_hit, "cap", common::EXTRA_POISON_STACKS, 1.0);
    let poison_dps = |b| eval_build(b, &[PoisonDps]).metrics[&PoisonDps];
    approx(poison_dps(low_hit), 40.0);
    poison.skill_attack_speed_multiplier = Some(0.0);
    approx(poison_dps(poison), 0.0);

    // #10 Unexecuted combat bindings fail closed.
    let unexec = passive_build("proj", &[("number_of_additional_projectiles", 2.0)]);
    let r = eval_build(unexec, &[ProjectileCount]);
    assert_reason(&r, "unexecuted_mod_key");

    // #14 Partial ManaBeforeLife (50%, 500 mana, 0 ES) splits 100 chaos hit evenly (50 life taken).
    let mut mom = passive_build("mom", &[(MANA_BEFORE_LIFE, 50.0)]);
    mom.base_life = 1000.0;
    mom.base_mana = 500.0;
    mom.base_es = 0.0;
    mom.scenario.incoming_chaos_hit = 100.0;
    assert_values(mom, [(ChaosLifeTaken, 50.0), (ChaosMaxHit, 1500.0)]);

    // #15 CooldownRecovery More (-50%) halves cooldown-capped APS.
    let mut cd_base = physical(100.0);
    cd_base.skill_cooldown_ms = Some(1000.0);
    cd_base.weapons[0].base_aps = 5.0;
    let base = eval_build(cd_base.clone(), &[CombinedAps]);
    add_stat(&mut cd_base, "sw", "base_cooldown_speed_+%_final", -50.0);
    let (normal, slow) = complete_pair(CombinedAps, base, eval_build(cd_base, &[CombinedAps]));
    assert!(slow < normal * 0.55, "cooldown APS: {normal} -> {slow}");

    let pack = load_pack();
    let hit = |build| eval_pack(&pack, build, &[MainHandAvgHit]);
    let dps = |build| eval_pack(&pack, build, &[CombinedDps]);

    // #1 SupportDefyPlayerTwo implicit lucky attack damage when surrounded (780 -> 936)
    //    AND honest CoverageGate for its unmodeled mana-cost implicit.
    let mut defy = BuildSpec {
        weapons: vec![weapon(WeaponMain, 312.0, 1248.0)],
        linked_supports: vec!["SupportDefyPlayerTwo".into()],
        ..Default::default()
    };
    activate(&mut defy, WhileSurrounded);
    let r_defy = hit(defy.clone());
    approx(r_defy.metrics[&MainHandAvgHit], 936.0);
    assert_rejected(&r_defy, |u| {
        u.stat_id == "skills_are_usable_without_mana_cost_while_surrounded"
    });
    defy.scenario.conditions.clear();
    approx(hit(defy).metrics[&MainHandAvgHit], 780.0);

    // #3 Real crossbow WeaponProps.reload_time_ms scales with reload_speed_+% and bolt count.
    let xbow = first_crossbow(&pack).expect("pack must contain crossbows with reload_time_ms > 0");
    let mut xb = weapon_without_implicits(&xbow.id);
    let base = eval_pack(&pack, xb.clone(), &[CombinedAps]);
    add_stat(&mut xb, "rs", "reload_speed_+%", 100.0);
    let (normal, fast) = complete_pair(CombinedAps, base, eval_pack(&pack, xb, &[CombinedAps]));
    assert!(fast > normal * 1.1, "reload APS: {normal} -> {fast}");

    // #6 ReapPlayer lv20 preserves [400, 599] range so 30% Heft yields exact 589.35 (not 574.425).
    let mut reap = skill("ReapPlayer", 20);
    add_stat(&mut reap, "heft", HEFT, 30.0);
    approx(hit(reap).metrics[&MainHandAvgHit], 589.35);

    // #7 ProfaneRitualPlayer linked with SupportBrutalityPlayerThree -> 0 Chaos DoT DPS.
    let ritual = with_support(
        skill("ProfaneRitualPlayer", 19),
        "SupportBrutalityPlayerThree",
    );
    approx(dps(ritual).metrics[&CombinedDps], 0.0);

    // #12 Enfeeble fails closed; Vulnerability reduces enemy_armour and consumes curse limit.
    let mut enf = BuildSpec {
        active_buffs: vec![level_20("EnfeeblePlayer")],
        ..Default::default()
    };
    assert_reason(&dps(enf.clone()), "unmodeled_curse_stat");

    enf.scenario.enemy_hit_damage = Some([500., 0., 0., 0., 0.]);
    let cursed = complete_metrics(eval_pack(&pack, enf, &[Ehp, MaxLife]));
    approx(cursed[&Ehp] * 0.71, cursed[&MaxLife]);

    let mut vuln = physical(1000.0);
    vuln.scenario.enemy_level = Some(82);
    let before = hit(vuln.clone()).metrics[&MainHandAvgHit];
    vuln.active_buffs = ["VulnerabilityPlayer", "FlammabilityPlayer"]
        .map(level_20)
        .into();
    assert!(complete_metrics(hit(vuln))[&MainHandAvgHit] > before);
}

#[test]
fn codex_recheck_regressions() {
    // #2 Poison on critical strike must NOT double-multiply hit_chance.
    //    1000 phys, 1 APS, 100% crit, 5% hit chance, poison_on_critical_strike=1
    //    -> 200 * 1.0 * 0.05 * 4.0 = 40.0 (not 2.0!).
    let mut crit_psn = physical_with(1000.0, "poc", &[("poison_on_critical_strike", 1.0)]);
    crit_psn.weapons[0].base_crit_pct = 100.0;
    crit_psn.scenario.enemy_evasion = Some(1_000_000.0); // floors hit_chance to 5%
    assert_values(crit_psn, [(PoisonDps, 40.0)]);

    // Count each source slot once, even for repeated identical rolls and coupled ranges.
    let hybrid = "ignite_shock_chill_duration_+%";
    let lo = "local_minimum_added_fire_damage";
    let hi = "local_maximum_added_fire_damage";
    let stats = [
        (hybrid, 10.),
        (hybrid, 10.),
        (lo, 5.),
        (hi, 10.),
        ("base_maximum_life", 10.),
    ];
    let r = eval_build(passive_build("tuples", &stats), &[MaxLife]);
    assert_unsupported_stats(&r, &[lo, hi, hybrid, hybrid]);
    assert_eq!(r.coverage_gate.modeled_slots, 1);
    approx(r.metrics[&MaxLife], 1010.);

    let lo = "attack_minimum_added_fire_damage";
    let hi = "attack_maximum_added_fire_damage";
    let ranges = [(hi, 20.), (lo, 10.), (lo, 30.), (hi, 40.), (hi, 50.)];
    let r = eval_build(physical_with(100., "ranges", &ranges), &[MainHandAvgHit]);
    assert_unsupported_stats(&r, &[hi]);
    assert_eq!(r.coverage_gate.modeled_slots, 4);
    approx(r.metrics[&MainHandAvgHit], 150.);

    // #6 Unexecuted AilmentDuration (ignite) and ProjectileSpeed More fail closed.
    for stat in [
        "ignite_duration_+%",
        "support_slower_projectiles_projectile_speed_+%_final",
    ] {
        let r = eval_build(passive_build("unexec", &[(stat, 25.0)]), &[CombinedDps]);
        assert_rejected_stat(&r, "unexecuted_mod_key", stat);
    }

    let pack = load_pack();
    let dps = |build| eval_pack(&pack, build, &[CombinedDps]);
    let aps = |build| eval_pack(&pack, build, &[CombinedAps]);
    let damage_and_speed = |build| eval_pack(&pack, build, &[CombinedDps, CombinedAps]);
    let bolt = "LightningBoltPlayer";

    // #1 Crossbow reload must NOT throttle spells or no-ammo crossbow skills;
    //    Double Barrel (+1 bolt) must increase APS over 1-bolt baseline.
    let xbow_base = pack
        .base_items
        .iter()
        .find(|b| b.id.ends_with("/FourCrossbow1"))
        .or_else(|| first_crossbow(&pack))
        .expect("crossbow base");
    let xbow = weapon_without_implicits(&xbow_base.id);
    let crossbow_skill = |id| BuildSpec {
        skill_level: Some(level_20(id)),
        ..xbow.clone()
    };
    let lb_plain = dps(skill(bolt, 20));
    let lb_xbow = dps(crossbow_skill(bolt));
    assert_complete(&lb_plain);
    assert_complete(&lb_xbow);
    let stats = &lb_plain.active_skill_stats;
    approx(stats["active_skill_base_area_of_effect_radius"].0, 8.0);
    approx(
        stats["movement_speed_+%_final_while_performing_action"].0,
        -70.0,
    );
    let bolt_dps = lb_plain.metrics[&CombinedDps];
    approx(lb_xbow.metrics[&CombinedDps], bolt_dps);

    let mut requiem = crossbow_skill("CrossbowRequiemPlayer");
    let base = damage_and_speed(requiem.clone());
    add_stat(&mut requiem, "rs", "reload_speed_+%", 100.0);
    let faster = damage_and_speed(requiem);
    approx(faster.metrics[&CombinedDps], base.metrics[&CombinedDps]);
    approx(faster.metrics[&CombinedAps], base.metrics[&CombinedAps]);

    let base = aps(xbow.clone());
    let double = aps(with_support(xbow, "SupportDoubleBarrelPlayerThree"));
    let (one, two) = complete_pair(CombinedAps, base, double);
    assert!(
        two > one * 1.2,
        "Double Barrel (+1 bolt) must increase crossbow APS: {two} vs {one}"
    );

    // #4 Unrecognized combat implicits on active skills must fail closed.
    for (skill_id, expected_imp) in [
        (
            "TriggeredElementalDischargePlayer",
            "elemental_discharge_no_physical_chaos_damage",
        ),
        (
            "BloodstalkerProjectilePlayer",
            "hits_ignore_enemy_monster_physical_damage_reduction",
        ),
    ] {
        let r = dps(skill(skill_id, 20));
        assert_rejected(&r, |u| u.stat_id == expected_imp);
    }

    // #5 Support level_stats must be read so SupportChanceToFreezePlayer fails closed cleanly.
    let r_ctf = dps(with_support(skill(bolt, 20), "SupportChanceToFreezePlayer"));
    assert_rejected(&r_ctf, |u| u.stat_id == "base_chance_to_freeze_%");

    // #6 Both bases live under /Staves/, but only a caster staff grants the spell bonus.
    for (base, expected) in [(BASIC_STAFF, 392.), (BASIC_QUARTERSTAFF, bolt_dps)] {
        let r = dps(BuildSpec {
            skill_level: Some(level_20(bolt)),
            allocated_passives: vec![7936],
            ..weapon_without_implicits(base)
        });
        approx(complete_metrics(r)[&CombinedDps], expected);
    }

    let mut gas = skill("GasArrowPlayer", 20);
    gas.allocated_passives.push(1995);
    add_stat(&mut gas, "p25", POISON_CHANCE, 25.0);
    assert_pack_values(&pack, gas, [(PoisonChance, 0.30)]);

    // #8 Curse target level cap: ElementalWeaknessPlayer Lv1 (max level 20) does NOT apply vs enemy_level 82.
    let buffed_bolt = |buff| BuildSpec {
        active_buffs: vec![buff],
        ..skill(bolt, 20)
    };
    let mut cursed = buffed_bolt(("ElementalWeaknessPlayer".into(), 1));
    cursed.scenario.enemy_level = Some(82);
    approx(complete_metrics(dps(cursed))[&CombinedDps], bolt_dps);

    // #10 War Banner Lv20 applies accuracy buff (+50%) as well as +25% More attack dmg;
    let mut wb = physical(1000.0);
    wb.level = 90;
    wb.active_buffs.push(level_20("WarBannerPlayer"));
    wb.scenario.enemy_evasion = Some(2500.0);
    let hit = |build| eval_pack(&pack, build, &[MainHandAvgHit]);
    let base = hit(wb.clone());
    activate(&mut wb, BannerPlanted);
    let (off, on) = complete_pair(MainHandAvgHit, base, hit(wb));
    // Without accuracy buff, +25% More dmg alone would yield exactly 1.25x; accuracy buff lifts it further.
    assert!(
        on > off * 1.35,
        "War Banner accuracy buff must lift AvgHit beyond 1.25x: off={off} on={on}"
    );

    // Defiance Banner scales both defences multiplicatively and movement speed additively.
    let mut db = BuildSpec {
        base_armour: 1000.,
        base_evasion: 2000.,
        active_buffs: vec![level_20("DefianceBannerPlayer")],
        ..passive_build("boots", &[("base_movement_velocity_+%", 20.)])
    };
    let check = |b: &BuildSpec, bonus| {
        let metrics = [Armour, Evasion, MovementSpeed];
        let values = complete_metrics(eval_pack(&pack, b.clone(), &metrics));
        let multiplier = 1. + bonus / 100.;
        approx(values[&Armour], 1000. * multiplier);
        approx(values[&Evasion], 2000. * multiplier);
        approx(values[&MovementSpeed], 120. + bonus);
    };
    check(&db, 0.);
    activate(&mut db, BannerPlanted);
    check(&db, 30.);
    db.active_buffs[0] = level_20("DefianceBannerReservationPlayer");
    add_stat(&mut db, "boost", "defiance_banner_aura_effect_+%", 25.);
    check(&db, 37.);
    let raw = "base_skill_buff_movement_speed_+%_to_apply";
    db.active_buffs.clear();
    add_stat(&mut db, "no_banner", raw, 30.);
    let r = eval_pack(&pack, db, &[MovementSpeed]);
    assert_unsupported_stats(&r, &[raw]);
    approx(r.metrics[&MovementSpeed], 120.);

    // #11 Invalid skill_set_index (255) fails closed; pre-existing empty SourcePacket survives pack resolution.
    for (id, index, reason) in [
        ("GasArrowPlayer", 255, "unknown_skill_set_index"),
        ("TriggeredManaFlarePlayer", 0, "unknown_skill_level"),
    ] {
        let r = dps(level_20_part(id, index));
        assert_reason(&r, reason);
        approx(r.metrics[&CombinedDps], 0.);
    }

    let mut empty = skill(bolt, 20);
    empty.packets.push(passive_pkt("empty_user_pkt", &[]));
    assert_reason(&dps(empty), "empty_packet");

    // TransiencePlayer Lv20 applies +17% CDR & +8% skill speed (350 -> 378 DPS, complete);
    // FulminationPlayer fails closed with unmodeled_buff_stat.
    let transience = "TransiencePlayer";
    let r_trans = damage_and_speed(buffed_bolt(level_20(transience)));
    approx(complete_metrics(r_trans)[&CombinedDps], bolt_dps * 1.08);

    let r_fulm = dps(buffed_bolt(level_20("FulminationPlayer")));
    assert_reason(&r_fulm, "unmodeled_buff_stat");

    // Non-support skill in linked_supports (`MeleeAtAnimationSpeedFire`) must fail closed
    // and NEVER apply its 40% phys->fire conversion to player.
    let non_support = "MeleeAtAnimationSpeedFire";
    let mut nonsup = with_support(physical(1000.0), non_support);
    nonsup.scenario.enemy_resists = [0.0, 75.0, 0.0, 0.0, 0.0];
    let r_nonsup = dps(nonsup);
    approx(r_nonsup.metrics[&CombinedDps], 1000.0);
    assert_rejected_stat(&r_nonsup, "non_support_linked_skill", non_support);

    // TransiencePlayer quality 20 adds +5% CDR (22% vs 17% at Q0).
    let mut trans = physical(100.0);
    trans.skill_cooldown_ms = Some(6000.0);
    trans.active_buffs.push(level_20(transience));
    let base = aps(trans.clone());
    trans.active_buff_qualities.push(level_20(transience));
    let (q0, q20) = complete_pair(CombinedAps, base, aps(trans));
    assert!(
        q20 > q0,
        "Transience Q20 must increase CDR APS over Q0: q0={q0}, q20={q20}"
    );

    // Non-defence local shield stats containing `armour_`
    // (`local_apply_X_armour_break_on_hit`) must NOT inflate shield armour damage.
    let mut wall = shield_wall(BASIC_SHIELD);
    let armour_break = "local_apply_X_armour_break_on_hit";
    let mut modified = wall.clone();
    modified
        .packets
        .push(local_roll("sh_arm_break", WeaponOff, armour_break, 100.0));
    for b in [wall.clone(), modified] {
        approx(dps(b).metrics[&CombinedDps], 317.25);
    }
    activate(&mut wall, ShieldWallSlammed);
    approx(dps(wall).metrics[&CombinedDps], 634.5);

    // Support skill (`SupportAddedChaosDamagePlayer`) masquerading as
    // active `skill_level` must fail closed and NEVER boost DPS.
    let r_sup_active = dps(BuildSpec {
        skill_level: Some(("SupportAddedChaosDamagePlayer".into(), 1)),
        ..physical(1000.0)
    });
    approx(r_sup_active.metrics[&CombinedDps], 1000.0);
    assert_reason(&r_sup_active, "support_as_active_skill");

    // Single off-hand weapon build must report MainHandAvgHit = 0 (not off-hand's 150).
    let off_hand = weapon(WeaponOff, 100.0, 100.0);
    let phys = "local_physical_damage_+%";
    let bleed = "local_chance_to_bleed_on_hit_%";
    let off_only = BuildSpec {
        weapons: vec![off_hand.clone()],
        packets: vec![local_roll("oh_phys", WeaponOff, phys, 50.0)],
        ..Default::default()
    };
    let expected = [
        (MainHandAps, 0.0),
        (MainHandAvgHit, 0.0),
        (OffHandAvgHit, 150.0),
    ];
    assert_values(off_only, expected);

    // Local weapon mods on missing WeaponOff fail closed and NEVER grant bleed/phys;
    // dual-wielding keeps local bleed isolated to the owning weapon hand.
    for stat in [bleed, phys] {
        let ghost = BuildSpec {
            packets: vec![local_roll(
                &format!("ghost_oh:{stat}"),
                WeaponOff,
                stat,
                25.0,
            )],
            ..physical(1000.0)
        };
        let r_ghost = eval_build(ghost, &[CombinedDps, BleedChance]);
        assert!(
            !r_ghost.complete,
            "{stat} on missing WeaponOff must fail closed"
        );
        approx(r_ghost.metrics[&CombinedDps], 1000.0);
        approx(r_ghost.metrics[&BleedChance], 0.0);
        assert_rejected_stat(&r_ghost, "unexecuted_mod_key", stat);
    }

    let mut dual = physical(1000.0);
    dual.dual_wield_mode = pobr_core::DualWieldMode::Simultaneous;
    dual.weapons.push(off_hand);
    dual.packets
        .push(local_roll("oh_bleed", WeaponOff, bleed, 25.0));
    // Only the off hand has local 25% bleed chance: 100 physical * 30% per second * 25%.
    assert_values(dual, [(BleedDps, 7.5), (BleedDuration, 8.)]);
}

const EXCESS_CRIT: &str = "gain_additional_crit_chance_from_%_chance_to_hit_over_100";
const WEAPON_ACC_PHYS: &str = "real_weapon_attack_added_physical_damage_%_of_weapon_item_accuracy";
const AKOYAN_SPEAR: &str = "Metadata/Items/Weapons/OneHandWeapons/OneHandSpears/FourSpear10Endgame";

#[test]
fn excess_hit_chance_adds_base_crit_only_for_attacks() {
    // At 6000 accuracy vs 1200 evasion, 118% hit gives (8 + 18 * 0.25) * 1.5 = 18.75% crit.
    let mut atk = physical_with(
        100.,
        "crit_passives",
        &[
            ("accuracy_rating", 5466.),
            ("critical_strike_chance_+%", 50.),
            (EXCESS_CRIT, 25.),
        ],
    );
    atk.level = 90;
    atk.weapons[0].base_crit_pct = 8.;
    atk.scenario.apply_crit_average = true;
    atk.scenario.enemy_evasion = Some(1200.);
    assert_values(
        atk.clone(),
        [(CritChance, 0.1875), (MainHandAvgHit, 118.75)],
    );

    let mut maimed = atk.clone();
    activate(&mut maimed, ConditionKey::EnemyMaimed);
    assert_values(maimed, [(CritChance, 0.19125)]);

    // Range reduces the excess first and then the chance to hit.
    for (distance, evasion, crit) in [
        (55., Some(1200.), 0.16875),
        (90., Some(1200.), 0.12 * 0.78),
        (0., Some(50.), 0.21375),
        (0., Some(0.), 0.21375),
        (0., None, 0.12),
    ] {
        let mut b = atk.clone();
        b.scenario.enemy_distance = Some(distance);
        b.scenario.enemy_evasion = evasion;
        assert_values(b, [(CritChance, crit)]);
    }
    let mut ranged = atk.clone();
    ranged.scenario.enemy_distance = Some(90.);
    ranged.packets.push(item_pkt(
        "no_pen",
        WeaponMain,
        &[("local_weapon_accuracy_is_unaffected_by_distance", 1., true)],
    ));
    assert_values(ranged, [(CritChance, 0.1875)]);

    // Pinning prevents misses but cannot create extra accuracy.
    activate(&mut atk, ConditionKey::EnemyPinned);
    assert_values(atk.clone(), [(CritChance, 0.1875)]);
    atk.scenario.enemy_evasion = Some(50000.);
    assert_values(atk, [(CritChance, 0.12), (MainHandAvgHit, 112.)]);

    let mut spell = fire_spell();
    spell.level = 90;
    spell.scenario.enemy_evasion = Some(100.);
    spell.spell_base.as_mut().unwrap().base_crit_pct = 10.;
    add_passives(
        &mut spell,
        "spell_amazon",
        &[("accuracy_rating", 6000.), (EXCESS_CRIT, 25.)],
    );
    assert_values(spell, [(CritChance, 0.10)]);

    for (stat, bad_val) in [(EXCESS_CRIT, 0.), (WEAPON_ACC_PHYS, -10.)] {
        let mut bad = physical(100.);
        add_stat(&mut bad, "bad_roll", stat, bad_val);
        assert_rejected_stat(
            &eval_build(bad, &[MainHandAvgHit]),
            "unexecuted_mod_key",
            stat,
        );
    }
}

#[test]
fn penetrate_adds_only_the_attacking_weapons_accuracy_before_conversion() {
    // Each hand adds 25% of its local accuracy, then converts 80% to lightning at 1.5x.
    let mut dw = BuildSpec {
        weapons: vec![
            weapon(WeaponMain, 100., 100.),
            weapon(WeaponOff, 100., 100.),
        ],
        packets: vec![
            item_pkt(
                "mh_acc",
                WeaponMain,
                &[("local_accuracy_rating", 400., true)],
            ),
            item_pkt("oh_acc", WeaponOff, &[("local_accuracy_rating", 80., true)]),
        ],
        ..Default::default()
    };
    add_passives(
        &mut dw,
        "pen_conv",
        &[
            ("accuracy_rating", 1000.),
            ("base_dexterity", 200.),
            (WEAPON_ACC_PHYS, 25.),
            (
                "active_skill_base_physical_damage_%_to_convert_to_lightning",
                80.,
            ),
            ("lightning_damage_+%", 50.),
        ],
    );
    assert_values(dw.clone(), [(MainHandAvgHit, 280.), (OffHandAvgHit, 168.)]);
    dw.scenario.enemy_evasion = Some(15000.);
    let session = pobr_core::Session::open(dw.clone()).unwrap();
    assert!(session.eval(&[MainHandAvgHit]).hit_breakdown.is_empty());
    let report = session.eval_with_sources(&[MainHandAvgHit, OffHandAvgHit]);
    assert_eq!(report.hit_breakdown.len(), 2);
    for (slot, metric, phys, lightning) in [
        (WeaponMain, MainHandAvgHit, 40., 240.),
        (WeaponOff, OffHandAvgHit, 24., 144.),
    ] {
        let hit = report
            .hit_breakdown
            .iter()
            .find(|h| h.slot == slot)
            .unwrap();
        assert!(hit.hit_chance > 0. && hit.hit_chance < 1.);
        let t = hit.first_hit_stages.as_ref().unwrap();
        approx(t.min.after_flat[0], phys * 5.);
        approx(t.min.after_scaling[3], lightning);
        approx(hit.before_mitigation[0], phys);
        approx(hit.before_mitigation[3], lightning);
        approx(hit.after_mitigation.iter().sum(), phys + lightning);
        approx(hit.average_hit, (phys + lightning) * hit.hit_chance);
        approx(hit.sequence_damage, report.metrics[&metric]);
    }
    dw.deals_no_hit_damage = true;
    let non_hit = pobr_core::Session::open(dw).unwrap().eval_with_sources(&[]);
    assert!(non_hit.hit_breakdown.is_empty());

    // Equipping a weapon does not give its accuracy bonus to spells or intrinsic attacks.
    let pack = load_pack();
    for mut non_weapon in [skill("ArcPlayer", 20), skill("AcidicConcoctionPlayer", 20)] {
        non_weapon.equipped_bases = vec![(WeaponMain, AKOYAN_SPEAR.into())];
        non_weapon.skip_base_implicits = true;
        non_weapon.weapons = vec![main_hand(100., 1., 5.)];
        non_weapon.packets.push(item_pkt(
            "spear_acc",
            WeaponMain,
            &[("local_accuracy_rating", 600., true)],
        ));
        let before =
            eval_pack(&pack, non_weapon.clone(), &[MainHandAvgHit]).metrics[&MainHandAvgHit];
        add_stat(&mut non_weapon, "pen", WEAPON_ACC_PHYS, 25.);
        let after = eval_pack(&pack, non_weapon, &[MainHandAvgHit]);
        common::assert_no_unsupported_stat(&after, WEAPON_ACC_PHYS);
        approx(after.metrics[&MainHandAvgHit], before);
    }
}

#[test]
fn amazon_notables_apply_to_lightning_spear() {
    let pack = load_pack();
    let mut spear = skill("LightningSpearPlayer", 21);
    spear.level = 95;
    spear.equipped_bases = vec![(WeaponMain, AKOYAN_SPEAR.into())];
    spear.skip_base_implicits = true;
    spear.packets.push(item_pkt(
        "spear_mods",
        WeaponMain,
        &[
            ("local_accuracy_rating", 698., true),
            ("local_critical_strike_chance_+%", 23., true),
        ],
    ));
    add_passives(
        &mut spear,
        "global_acc_crit",
        &[
            ("accuracy_rating", 4000.),
            ("critical_strike_chance_+%", 65.),
        ],
    );
    spear.scenario.enemy_evasion = Some(1175.);
    let base_spear = eval_pack(&pack, spear.clone(), &[MainHandAvgHit, CritChance]);
    spear.allocated_passives.extend([9294, 41008]);
    let amazon_spear = eval_pack(&pack, spear, &[MainHandAvgHit, CritChance]);
    for stat in [EXCESS_CRIT, WEAPON_ACC_PHYS] {
        common::assert_no_unsupported_stat(&amazon_spear, stat);
    }
    assert!(amazon_spear.metrics[&CritChance] > base_spear.metrics[&CritChance] + 0.06);
    assert!(amazon_spear.metrics[&MainHandAvgHit] > base_spear.metrics[&MainHandAvgHit] * 1.5);
}

#[test]
fn doubled_accuracy_still_checks_evasion_and_does_not_stack() {
    // At level 90, 534 inherent + 466 flat gives 1000 rating before doubling.
    let mut b = physical_with(100., "weapon", &[("accuracy_rating", 466.)]);
    b.weapons[0].base_crit_pct = 50.;
    b.scenario.enemy_evasion = Some(5000.);
    let check = |b: &BuildSpec, hit, crit| {
        assert_values(b.clone(), [(CombinedDps, hit), (CritChance, crit)]);
    };
    check(&b, 50., 0.25);
    let mut item = b.clone();
    add_stat(&mut item, "shield", "accuracy_rating_is_doubled", 1.);
    check(&item, 71., 0.355);
    for mut state in [b, item] {
        add_stat(&mut state, "rt", "resolute_technique", 1.);
        check(&state, 71., 0.);
        state.scenario.enemy_evasion = Some(50_000.);
        check(&state, 15., 0.);
        add_stat(&mut state, "always", "global_always_hit", 1.);
        check(&state, 100., 0.);
    }
}

#[test]
fn wave4_deadly_poison_barrage_point_blank_crit_ignore_and_life_cost() {
    // The pre-mitigation hit supplies damaging ailments once. A separate DoT has no hit.
    let mut poison = physical_with(
        1000.,
        "ailments",
        &[(POISON_CHANCE, 100.), ("bleed_on_hit_with_attacks_%", 100.)],
    );
    poison.skill_can_poison = true;
    poison.base_chaos_dot_dps = 100.;
    set_var(&mut poison, Rage, 20.0);
    let hit_and_ailments = |b| checked(eval_build(b, &[MainHandAvgHit, PoisonDps, BleedDps]));
    let base = hit_and_ailments(poison.clone()).metrics;
    let deadly_poison = [
        ("support_deadly_poison_hit_damage_+%_final", -30.),
        ("support_deadly_poison_poison_effect_+%_final", 100.),
        ("faster_poison_%_per_current_rage", 1.0),
    ];
    add_passives(&mut poison, "deadly_poison", &deadly_poison);
    let deadly = hit_and_ailments(poison.clone()).metrics;
    approx(deadly[&MainHandAvgHit], base[&MainHandAvgHit] * 0.70);
    // Deadly Poison II scales the hit and poison magnitude. Tacati adds 20% faster poison.
    approx(deadly[&PoisonDps], base[&PoisonDps] * 0.70 * 2. * 1.20);

    activate(&mut poison, ConditionKey::EnemyIsolated);
    add_stat(
        &mut poison,
        "siege",
        "support_voranas_siege_hit_damage_+%_final_vs_isolated_enemies",
        25.,
    );
    let siege = hit_and_ailments(poison.clone()).metrics;
    approx(siege[&MainHandAvgHit], deadly[&MainHandAvgHit] * 1.25);
    approx(siege[&PoisonDps], deadly[&PoisonDps] * 1.25);
    approx(siege[&BleedDps], 1000. * 1.2 * 0.7 * 1.25 * 0.3);
    let check = |b, hit, dot| {
        let increased = hit_and_ailments(b);
        for id in [MainHandAvgHit, PoisonDps, BleedDps] {
            approx(increased.metrics[&id], siege[&id] * hit);
        }
        approx(increased.skill_use["chaos_dot_dps"], 100. * dot);
    };
    use ConditionKey::*;
    let mut execute = poison.clone();
    let execution = [
        ("support_executioner_damage_+%_final_while_on_low_life", 30.),
        (
            "support_executioner_damage_vs_enemies_on_low_life_+%_final",
            30.,
        ),
    ];
    add_passives(&mut execute, "execute", &execution);
    for (conditions, hit) in [
        (&[][..], 1.),
        (&[OnLowLife], 1.3),
        (&[EnemyLowLife], 1.3),
        (&[OnLowLife, EnemyLowLife], 1.69),
    ] {
        let mut b = execute.clone();
        b.scenario.conditions.extend(conditions);
        check(b, hit, 1.);
    }
    // Isolate the conditional increase from Shock's own damage taken modifier.
    set_var(&mut poison, ScenarioVar::EnemyShockEffect, 0.);
    for (condition, bonus, dot_mult) in [
        (EnemyUnique, "hit_damage_+%_vs_unique_enemies", 2.),
        (EnemyIgnited, "physical_damage_+%_vs_ignited_enemies", 2.),
        (EnemyPoisoned, "physical_damage_+%_vs_poisoned_enemies", 2.),
        (EnemyBlinded, "damage_+%_vs_blinded_enemies", 2.),
        (EnemyFrozen, "damage_+%_vs_frozen_enemies", 2.),
        (EnemyHindered, "damage_+%_vs_hindered_enemies", 2.),
        (EnemyIgnited, "damage_+%_vs_burning_enemies", 2.),
        (EnemyMarked, "damage_+%_against_enemies_marked_by_you", 2.),
        (EnemyRare, "damage_+%_to_rare_and_unique_enemies", 2.),
        (EnemyShocked, "damage_vs_shocked_enemies_+%", 2.),
        (EnemyLowLife, "damage_vs_enemies_on_low_life_+%", 2.),
        (EnemyFullLife, "damage_+%_vs_enemies_on_full_life", 2.),
        (EnemyPinned, "hit_damage_+%_against_pinned_enemies", 2.),
        (EnemyCloseRange, "melee_damage_+%_at_close_range", 2.),
        (EnemyDazed, "damage_+%_vs_dazed_enemies", 2.5),
        (EnemyImmobilised, "damage_+%_vs_immobilised_enemies", 2.5),
        (EnemyFrozen, "melee_damage_+%_vs_frozen_enemies", 2.),
        (EnemyIgnited, "melee_damage_+%_vs_burning_enemies", 2.),
        (
            EnemyIgnited,
            "melee_physical_damage_+%_vs_ignited_enemies",
            2.,
        ),
        (EnemyRare, "attack_damage_+%_vs_rare_or_unique_enemy", 2.),
    ] {
        let mut b = poison.clone();
        add_passives(&mut b, "increases", &[("damage_+%", 100.), (bonus, 50.)]);
        check(b.clone(), 2., 2.);
        activate(&mut b, condition);
        check(b, 2.5, dot_mult);
    }

    // Vile Wounds applies once for any ailment. The older "status" ID requires an elemental one.
    let mut afflicted = poison.clone();
    let target_mods = [
        ("hit_damage_+%_vs_enemies_affected_by_ailments", 33.),
        ("damage_+%_vs_enemies_affected_by_status_ailments", 12.),
        ("damage_vs_cursed_enemies_per_enemy_curse_+%", 10.),
    ];
    add_passives(&mut afflicted, "target", &target_mods);
    activate(&mut afflicted, EnemyPinned); // Immobilisation alone is not an ailment.
    check(afflicted.clone(), 1., 1.);
    for var in [ScenarioVar::PoisonStacksOnEnemy, ScenarioVar::EnemyBleedAge] {
        let mut b = afflicted.clone();
        set_var(&mut b, var, 2.);
        check(b.clone(), 1.33, 1.);
        activate(&mut b, EnemyFrozen);
        check(b, 1.45, 1.);
    }
    set_var(&mut afflicted, ScenarioVar::EnemyElementalAilments, 2.);
    check(afflicted.clone(), 1.45, 1.);
    set_var(&mut afflicted, ScenarioVar::CursesOnEnemy, 2.);
    check(afflicted, 1.65, 1.);

    let point_blank = "deadeye_projectile_damage_+%_final_max_as_distance_travelled_decreases";
    let far_shot = "deadeye_projectile_damage_+%_final_max_as_distance_travelled_increases";
    poison.active_skill_types = vec!["Projectile".into()];
    let range_mods = [
        (point_blank, 20.),
        (far_shot, 30.),
        ("projectile_damage_+%_vs_enemies_within_2m_distance", 50.),
        ("melee_damage_+%_at_close_range", 40.),
    ];
    add_passives(&mut poison, "distance", &range_mods);
    for (distance, hit) in [(20., 1.5 * 1.2), (21., 1.2), (70., 1.3)] {
        poison.scenario.enemy_distance = Some(distance);
        check(poison.clone(), hit, 1.);
    }

    // 2. Ignoring positive elemental resistance applies only to actual crits.
    let crit_and_ignite = [
        ("attack_minimum_added_cold_damage", 100.0),
        ("attack_maximum_added_cold_damage", 100.0),
        ("attack_crit_chance_override_%", 50.0),
        (
            "critical_strikes_ignore_positive_elemental_resistances",
            1.0,
        ),
    ];
    let mut crit_ign = physical_with(0.0, "crit_ign", &crit_and_ignite);
    crit_ign.weapons[0].base_crit_pct = 5.0;
    crit_ign.scenario.apply_crit_average = true;
    crit_ign.scenario.enemy_resists = [0.0, 50.0, 50.0, 50.0, 0.0];
    crit_ign.scenario.enemy_ailment_threshold = Some(40.);
    add_stat(&mut crit_ign, "shock", "all_damage_can_shock", 1.);
    // 50% non-crit at 50% res (100 * 0.5 = 50) + 50% crit ignoring positive res (100 * 2.0 = 200) -> 125.
    let expected = [
        (MainHandAvgHit, 125.0),
        (CritChance, 0.50),
        (ShockChance, (50. / 40. * 0.25 + 1.) / 2.),
    ];
    let hit = assert_values(crit_ign, expected);
    approx(hit.skill_use["chill_magnitude_hit"], 125.);
    approx(hit.skill_use["freeze_buildup_hit"], 125.);

    // 3. Pack-backed checks: BarragePlayer on Barrageable vs non-Barrageable + Point Blank on projectile +
    //    auto-derived SkillLifeCost feeding SupportAtaluiBloodlettingPlayer.
    let pack = load_pack();
    let barrage = "BarragePlayer";
    let check_barrage = |b, expected| {
        let r = eval_pack(&pack, b, &[CombinedDps, MainHandAvgHit, CombinedAps]);
        let single = r.metrics[&MainHandAvgHit] * r.metrics[&CombinedAps];
        approx(r.metrics[&CombinedDps] / single, expected);
        r
    };
    // IceShotPlayer is Barrageable: Q0 (2 repeats * 0.50) -> 2.00x; Q20 (2 repeats * 0.55) -> 2.10x;
    // Q20 + 3 Frenzy + HeightenedCharges (2 + 3*1.25 = 5.75 repeats * 0.55) -> 4.1625x.
    let mut ice_shot = physical(100.0);
    ice_shot.skill_level = Some(level_20("IceShotPlayer"));
    let mut shot = ice_shot.clone();
    shot.active_buffs.push(level_20(barrage));
    let hit = |build| pack_metric(build, MainHandAvgHit);
    let empowered = |mut b: BuildSpec, dps_ratio| {
        let base = check_barrage(b.clone(), dps_ratio).metrics[&MainHandAvgHit];
        add_stat(&mut b, "bonus", "empowered_attack_damage_+%", 100.);
        hit(b) / base
    };
    approx(empowered(shot.clone(), 2.), 2.);
    shot.active_buff_qualities.push(level_20(barrage));
    check_barrage(shot.clone(), 2.10);
    set_var(&mut shot, ScenarioVar::FrenzyCharges, 3.0);
    link_buff(&mut shot, barrage, "SupportHeightenedChargesPlayer");
    link_buff(&mut shot, barrage, "SupportPerpetualChargePlayer");
    let charged = check_barrage(shot, 4.1625);
    approx(charged.buff_stats[barrage]["expected_charges_left"], 0.75);

    // ShieldWallPlayer is NOT Barrageable -> Barrage must NOT multiply its DPS.
    let mut wall = shield_wall(BASIC_SHIELD);
    wall.active_buffs.push(level_20(barrage));
    approx(empowered(wall, 1.), 1.);

    // Point Blank on IceShotPlayer (Projectile) at 2.0m (20 units) gives full +20% more vs 7.0m (70 units).
    add_stat(&mut ice_shot, "pb", point_blank, 20.0);
    let pb_hit = |distance| {
        let mut b = ice_shot.clone();
        b.scenario.enemy_distance = Some(distance);
        hit(b)
    };
    approx(pb_hit(20.0) / pb_hit(70.0), 1.20);

    // Auto-derived SkillLifeCost feeds SupportAtaluiBloodlettingPlayer when base_mana_cost > 0.
    let atalui_pack = pack
        .find_skill_level("CometPlayer", 0, 20)
        .is_some_and(|l| l.base_mana_cost > 0);
    if atalui_pack {
        let comet = skill("CometPlayer", 20);
        let hit0 = hit(comet.clone());
        let hit1 = hit(with_support(comet, "SupportAtaluiBloodlettingPlayer"));
        assert!(
            hit1 > hit0 * 1.05,
            "Atalui's Bloodletting with auto-derived SkillLifeCost must boost Comet hit: {hit0} -> {hit1}"
        );
    }
}

#[test]
fn wave4_ignite_flammability_beidat_pain_attunement_block_luck_pen_floor_and_partial_lucky() {
    // 1. Sustained PoE2 Ignite (`apply_crit_average: true` + threshold) stacks Flammability over 8s
    //    and picks the strongest Ignite roll & crit chance over 5s duration.
    let mut ignite = BuildSpec {
        spell_base: Some(SpellSpec {
            base_cast_rate: 2.0, // 2 casts/sec -> 16 Flammability hits over 8s, 10 Ignite hits over 5s
            base_crit_pct: 20.0,
            ..spell_range(DamageType::Fire, 100.0, 900.0)
        }),
        ..Default::default()
    };
    ignite.scenario.enemy_ailment_threshold = Some(10_000.0);
    let metrics = [IgniteChance, IgniteDps];
    ignite.scenario.apply_crit_average = false;
    let single = eval_build(ignite.clone(), &metrics);
    ignite.scenario.apply_crit_average = true;
    let sustained = checked(eval_build(ignite, &metrics));
    assert!(sustained.metrics[&IgniteChance] > single.metrics[&IgniteChance] * 5.0);
    assert!(sustained.metrics[&IgniteDps] > single.metrics[&IgniteDps] * 10.0);

    // 2. The qualifying hit must occur on Low Life. The bonus survives recovery.
    let life_and_mana = [
        ("ascendancy_beidats_gaze_mana_+_per_X_maximum_life", 6.0),
        ("ascendancy_beidats_will_spirit_+_per_X_maximum_life", 25.0),
        ("keystone_pain_attunement", 1.0),
    ];
    let mut pa = physical_with(100.0, "beidat_pa", &life_and_mana);
    pa.base_life = 1200.0;
    pa.base_mana = 100.0;
    let expected = [
        (MaxMana, 300.),
        (Spirit, 48.),
        (MainHandAvgHit, 100.),
        (CritDamageReduction, -50.),
    ];
    assert_values(pa.clone(), expected);
    let mut low = with_condition(&pa, ConditionKey::OnLowLife, true);
    assert_hit(low.clone(), 100.);
    activate(&mut low, ConditionKey::BeenHitRecently);
    assert_hit(low, 100.);
    let on_hit = [
        ("unique_gain_onslaught_when_hit_duration_ms", 3000.),
        ("base_self_critical_strike_multiplier_-%", 50.),
        ("intimidate_enemies_for_X_seconds_when_they_hit_you", 4.),
    ];
    add_passives(&mut pa, "hit", &on_hit);
    use ScenarioVar::{
        SecondsSinceEnemyHitOnLowLife as LowHit, SecondsSinceEnemyHitYou, SecondsSinceHitTaken,
    };
    for (event, time, hit, aps) in [
        (SecondsSinceHitTaken, 0., 100., 1.2),
        (SecondsSinceEnemyHitYou, 0., 110., 1.2),
        (LowHit, 0., 120., 1.2),
        (LowHit, 3., 120., 1.),
        (LowHit, 7.99, 120., 1.),
        (LowHit, 8., 100., 1.),
    ] {
        let mut b = pa.clone();
        set_var(&mut b, event, time);
        let expected = [
            (MainHandAvgHit, hit),
            (MainHandAps, aps),
            (CritDamageReduction, 25.),
        ];
        assert_values(b, expected);
    }

    let full_life = [
        ("keystone_chaos_inoculation", 1.0),
        ("attack_damage_+%_when_on_full_life", 50.0),
    ];
    let ci = physical_with(100.0, "ci_full", &full_life);
    assert_hit(ci, 150.0);

    // 3. Chernobog's Pillar + Turtle Charm (75% max block) + Lucky/Unlucky block chance.
    for (luck, block) in [
        (0.0, 60.0),
        (1.0, 84.0),  // 1 - 0.4^2 = 0.84
        (-1.0, 36.0), // 0.6^2 = 0.36
    ] {
        let block_mods = [
            ("maximum_block_chance_override", 75.0),
            ("block_chance_+%", 50.0), // 40 * 1.5 = 60% (above default 50% cap!)
            ("base_block_chance_luck", luck),
            (
                "non_skill_all_damage_%_to_gain_as_fire_+_per_1%_attack_block_chance",
                1.0,
            ),
        ];
        let mut b = physical_with(100.0, "blk", &block_mods);
        b.base_block_chance = 40.0;
        let m = complete_metrics(eval_build(b, &[BlockChance, MainHandAvgHit]));
        approx(m[&BlockChance], block);
        if luck == 0.0 {
            approx(m[&MainHandAvgHit], 160.0); // 100 phys + 60% extra fire
        }
    }

    // 4. Leopold's Applause negative elem penetration floor (-50%) & partial Lucky roll (30%).
    let penetration_and_luck = [
        ("base_reduce_enemy_lightning_resistance_%", 80.0), // clamps at -50% (not 0%, not -70%)
        ("elemental_penetration_can_go_down_to_override", 1.0),
        ("chance_for_extra_damage_roll_with_lightning_damage_%", 30.0),
    ];
    let mut leo = passive_build("leo_lucky", &penetration_and_luck);
    leo.spell_base = Some(spell_range(DamageType::Lightning, 100.0, 700.0));
    leo.scenario.enemy_resists = [0.0, 0.0, 0.0, 10.0, 0.0];
    // expected_roll_prob(100, 700, 0.30) = 400 + 600/6*0.30 = 430; res=-50% => *1.5 = 645.
    assert_hit(leo.clone(), 645.0);
    let extremes = "lightning_damage_roll_always_min_or_max";
    add_stat(&mut leo, "ends", extremes, 1.);
    leo.scenario.enemy_ailment_threshold = Some(150.);
    // The upper roll caps Shock chance. The lower roll has a 25% chance after resistance.
    let upper = 0.5 + 0.30 * 0.25;
    let expected = [
        (MainHandAvgHit, 150. + 900. * upper),
        (ShockChance, 0.25 + 0.75 * upper),
    ];
    assert_values(leo, expected);
}

#[test]
fn wave4_mainline_b_tricolor_stone_skin_tailwind_soulless_indomitable_doryani_and_oasis() {
    // 1. Tri-color jewel Exposure (gated on Ruby + Emerald after a hit), Debilitate
    //    (HasEmeraldSapphire -> -10% damage taken), and Blind (HasRubySapphire -> -20% enemy accuracy).
    let jewel_mods = [
        ("apply_exposure_on_hit_while_ruby_emerald_socketed", 1.0),
        (
            "apply_debilitate_on_hit_while_emerald_sapphire_socketed",
            1.0,
        ),
        ("apply_blind_on_hit_while_ruby_sapphire_socketed", 1.0),
    ];
    let mut tri = passive_build("tri", &jewel_mods);
    tri.base_life = 1000.0;
    tri.base_evasion = 1000.0;
    tri.spell_base = Some(spell_range(DamageType::Fire, 100.0, 100.0));
    tri.scenario.enemy_accuracy = Some(1000.0);
    tri.scenario.enemy_resists = [0.0, 20.0, 20.0, 20.0, 0.0];
    let run = |b| complete_metrics(eval_build(b, &[MainHandAvgHit, PhysMaxHit, EvadeChance]));
    let t0 = run(tri.clone());
    tri.scenario.conditions.extend([
        ConditionKey::HasRubyEmerald,
        ConditionKey::HasEmeraldSapphire,
        ConditionKey::HasRubySapphire,
    ]);
    let clock = ScenarioVar::SecondsSinceHitOnTarget;
    approx(run(tri.clone())[&MainHandAvgHit], 80.);
    use ConditionKey::{EffectiveMode, EnemyMagic, EnemyRare, EnemyUnique};
    for (rarity, damage) in [(EnemyMagic, 105.5), (EnemyRare, 101.), (EnemyUnique, 95.)] {
        let mut enemy = tri.clone();
        activate(&mut enemy, rarity);
        set_var(&mut enemy, clock, 0.);
        approx(run(enemy)[&MainHandAvgHit], damage);
    }
    activate(&mut tri, EffectiveMode);
    for (time, taken) in [(0.99, 0.9), (1., 1.), (3.99, 1.), (4., 1.)] {
        let mut timed = tri.clone();
        set_var(&mut timed, clock, time);
        let r = run(timed);
        approx(r[&MainHandAvgHit], if time < 4. { 110. } else { 80. });
        approx(r[&PhysMaxHit], t0[&PhysMaxHit] / taken);
        assert_eq!(r[&EvadeChance] > t0[&EvadeChance], time < 4.);
    }
    // Custom inputs without a socket inventory can provide the pair explicitly.
    assert_pack(tri.clone(), [(MainHandAvgHit, 110.)]);
    let t1 = run(tri);
    approx(t0[&MainHandAvgHit], 80.0); // 20% fire res
    approx(t1[&MainHandAvgHit], 110.0); // 20% fire resistance minus 30% Exposure
    approx(t1[&PhysMaxHit], t0[&PhysMaxHit] / 0.90);
    assert!(t1[&EvadeChance] > t0[&EvadeChance]);

    // 2. Stone Skin toggle (`HasStoneSkin`) + Tailwind stacks (`TailwindStacks`, capped at 10).
    let stack_mods = [
        (
            "stone_skin_grants_attack_damage_+%_final_you_use_yourself",
            15.0,
        ),
        ("stone_skin_grants_damage_taken_+%_final", -40.0),
        ("gain_tailwind_stack_on_skill_use", 1.0),
    ];
    let mut stone = physical_with(100.0, "ss_tw", &stack_mods);
    stone.base_life = 1000.0;
    stone.base_evasion = 1000.0;
    let metrics = [MainHandAvgHit, CombinedAps, Evasion, PhysMaxHit];
    let run = |b| complete_metrics(eval_build(b, &metrics));
    set_var(&mut stone, TailwindStacks, 0.0);
    let before = run(stone.clone());
    activate(&mut stone, ConditionKey::HasStoneSkin);
    set_var(&mut stone, TailwindStacks, 15.0);
    let after = run(stone); // Tailwind clamps at 10 stacks (+20% atk speed, +100% eva)
    approx(after[&MainHandAvgHit], before[&MainHandAvgHit] * 1.15);
    approx(after[&CombinedAps], before[&CombinedAps] * 1.20);
    approx(after[&Evasion], 2000.0);
    approx(after[&PhysMaxHit], before[&PhysMaxHit] / 0.60);

    // 3. Soulless Form (no inherent mana regen + 6% max life/s as mana regen), Indomitable Will
    //    (adds % max mana instead of max ES to stun threshold), Oasis (no charms + 30% more flask),
    //    and Doryani's Prototype (enemy lightning resist equals player's; player lightning res = 0).
    let keystone_mods = [
        ("no_inherent_mana_regeneration", 1.0),
        ("regenerate_mana_equal_to_x%_of_life_per_minute", 360.0), // 6% of 2000 = 120/s
        (
            "keystone_add_mana_to_thresholds_instead_of_energy_shield",
            1.0,
        ),
        ("add_%_maximum_energy_shield_to_stun_threshold", 50.0), // 50% of 1000 mana = +500
        ("keystone_oasis", 1.0),
        ("enemies_in_presence_lightning_resist_equal_to_yours", 1.0),
        (
            "lightning_resistance_does_not_apply_to_lighting_damage",
            1.0,
        ),
        ("armour_+_per_1_spirit", 10.0),
        ("base_spirit", 50.0),
        (
            "hits_ignore_enemy_monster_physical_damage_reduction_%_chance",
            50.0,
        ),
    ];
    let mut keystones = passive_build("keystones_b", &keystone_mods);
    keystones.base_life = 2000.0;
    keystones.base_mana = 1000.0;
    keystones.base_es = 500.0;
    keystones.spell_base = Some(spell_range(DamageType::Lightning, 100.0, 100.0));
    keystones.scenario.base_resistance_penalty = -60.0;
    keystones.scenario.enemy_resists = [0.0, 0.0, 0.0, 50.0, 0.0];
    let expected = [
        (ManaRegen, 120.0),
        (StunThreshold, 2500.0), // 2000 life + 50% of 1000 mana
        (FlaskRecoveryMult, 130.0),
        (CharmUtilityMult, 0.0),
        (Armour, 500.0),           // 50 spirit * 10
        (LightningRes, -60.0),     // panel stat stays -60% while lightning mitigation uses 0%
        (LightningMaxHit, 2500.0), // 2000 life + 500 ES unscaled by -60% lightning res
        (MainHandAvgHit, 160.0),   // enemy lightning res = -60% => 1.6x
    ];
    assert_values(keystones, expected);
}

#[test]
fn passive_counts_scale_in_whole_steps_and_require_paired_caps() {
    use ScenarioVar as V;
    for (attacks, missing, aps, regen) in [
        (0.0, 0.0, 1.0, 12.0),
        (2.0, 29.0, 1.06, 14.4),
        (9.0, 100.0, 1.12, 24.0),
    ] {
        let steps = [
            ("attack_speed_+%_per_attack_used_recently_up_to_12%", 3.0),
            ("mana_regeneration_rate_+%_per_10%_missing_mana", 10.0),
        ];
        let mut b = physical_with(100.0, "steps", &steps);
        b.scenario.vars.extend([
            (V::AttacksUsedRecently, attacks),
            (V::MissingManaPct, missing),
        ]);
        assert_values(b, [(MainHandAps, aps), (ManaRegen, regen)]);
    }
    let reg = pobr_core::build_default_registry().unwrap();
    for stat in [
        "sword_notable_attack_speed_+%_per_enemy_killed_recently_with_cap",
        "sword_notable_attack_speed_+%_per_enemy_killed_recently_cap",
        "life_recovery_rate_+%_per_5%_missing_life",
        "missing_life_%_gained_as_life_before_hit",
    ] {
        let (effects, gate) = reg.bind_packet(&passive_pkt("partial", &[(stat, 5.0)]));
        assert!(effects.is_empty());
        assert_eq!(gate.unsupported[0].stat_id, stat);
    }
}

#[test]
fn endurance_window_and_conditional_item_rolls_follow_their_own_states() {
    use ConditionKey as C;
    let mut b = physical(100.);
    add_passives(
        &mut b,
        "states",
        &[
            (
                "non_skill_base_all_damage_%_to_gain_as_fire_if_consumed_endurance_charge_in_past_8_seconds",
                15.,
            ),
            (
                "fire_damage_+%_if_consumed_endurance_charge_in_past_8_seconds",
                18.,
            ),
            ("attack_speed_+%_if_have_blocked_recently", 8.),
            ("knight_damage_+%_final_while_surrounded", 15.),
            ("double_evasion_rating_if_you_havent_been_hit_recently", 1.),
            ("master_of_elements_evasion_rating_+%_final", -25.),
            ("base_dexterity", 19.),
            ("X_life_per_4_dexterity", 1.),
        ],
    );
    b.base_evasion = 200.;
    b.base_life = 1000.;
    assert_values(
        b.clone(),
        [
            (MainHandAvgHit, 100.),
            (CombinedAps, 1.),
            (Evasion, 150.),
            (MaxLife, 1004.),
        ],
    );
    for state in [C::WhileSurrounded, C::BlockedRecently, C::NotHitRecently] {
        activate(&mut b, state);
    }
    set_var(
        &mut b,
        ScenarioVar::SecondsSinceEnduranceChargeConsumed,
        7.999,
    );
    assert_values(
        b.clone(),
        [
            (MainHandAvgHit, (100. + 15. * 1.18) * 1.15),
            (CombinedAps, 1.08),
            (Evasion, 300.),
        ],
    );
    set_var(&mut b, ScenarioVar::SecondsSinceEnduranceChargeConsumed, 8.);
    activate(&mut b, C::BeenHitRecently);
    assert_values(b, [(MainHandAvgHit, 115.), (Evasion, 150.)]);
}

#[test]
fn real_passives_distinguish_warcry_counts_and_cap_sword_bonuses() {
    use ScenarioVar as V;
    let pack = load_pack();
    let sword = pack
        .base_items
        .iter()
        .find(|b| b.weapon.is_some() && b.id.contains("Sword"))
        .unwrap();
    let metrics = [
        MainHandAvgHit,
        MainHandAps,
        AreaOfEffect,
        SkillDuration,
        StunThreshold,
    ];
    let eval = |sword_equipped, different, uses, count| {
        let mut b = BuildSpec {
            allocated_passives: vec![9187, 38053, 27290, 59263, 2814, 48925, 1352, 52684],
            ..Default::default()
        };
        b.scenario.vars = [
            (V::DifferentWarcriesUsedRecently, different),
            (V::WarcriesUsedRecently, uses),
            (V::EnemiesKilledRecently, count),
            (V::EnemiesIgnitedLastEightSeconds, count),
            (V::EnemiesFrozenLastEightSeconds, count),
            (V::EnemyHitsTakenRecently, count),
            (V::BlindedEnemiesInPresence, count),
        ]
        .into();
        if sword_equipped {
            b.equipped_bases.push((WeaponMain, sword.id.clone()));
        }
        complete_metrics(eval_pack(&pack, b, &metrics))
    };
    let plain = eval(false, 0.0, 0.0, 0.0);
    approx(plain[&MainHandAvgHit], 150.0);
    let cries = eval(false, 2.0, 3.0, 0.0);
    approx(cries[&MainHandAvgHit], 246.0);
    let no_sword = eval(false, 0.0, 0.0, 2.0);
    approx(no_sword[&MainHandAvgHit], 165.0);
    approx(no_sword[&MainHandAps], plain[&MainHandAps]);
    approx(no_sword[&AreaOfEffect], 108.0);
    let base = eval(true, 0.0, 0.0, 0.0);
    for (count, speed, area, duration, stun) in [
        (2.0, 1.04, 114.0, 116.0, 1.2),
        (15.0, 1.2, 170.0, 140.0, 2.0),
    ] {
        let m = eval(true, 0.0, 0.0, count);
        approx(m[&MainHandAps], base[&MainHandAps] * speed);
        approx(m[&AreaOfEffect], area);
        approx(m[&SkillDuration], duration);
        approx(m[&StunThreshold], base[&StunThreshold] * stun);
    }
}

#[test]
fn warcry_power_budgets_uses_but_does_not_activate_them() {
    use ConditionKey::{
        InfernalCryEmpowered as Fire, UsedWarcryRecently, WhispersEmpowered as Chaos,
    };
    use ScenarioVar::{LinkedTargets, WarcryPower};
    let (cry, whispers) = ("InfernalCryPlayer", "WhispersOfTheDamnedPlayer");
    let run = |b| pack_eval(b, &[MainHandAvgHit, CombinedAps]);
    let mut b = physical(100.);
    activate(&mut b, Fire);
    assert_reason(&run(b.clone()), "missing_warcry_source");
    b.active_buffs = [cry, whispers].map(level_20).into();
    b.active_buff_qualities.push(level_20(cry));
    link_buff(&mut b, cry, "SupportRagingCryPlayer");
    link_buff(&mut b, cry, "SupportTirelessPlayer");
    link_buff(&mut b, cry, "SupportCooldownRecoveryPlayerTwo");
    b.scenario.conditions = [UsedWarcryRecently].into();
    for (n, uses, loss) in [
        (0., 0., 0.),
        (2., 1., 20.),
        (20., 2., 12.5),
        (70., 5., 12.5),
    ] {
        b.scenario
            .vars
            .extend([(WarcryPower, n), (LinkedTargets, n)]);
        let r = checked(run(b.clone()));
        let row = &r.buff_stats[cry];
        approx(row["empowered_attacks"], uses / 0.75);
        approx(row["rage_per_warcry"], 4. * (n / 5.).floor());
        approx(row["cast_time_seconds"], 0.8);
        approx(row["interval_seconds"], 8. / 1.4);
        approx(r.buff_stats[whispers]["linked_loss_pct"], loss);
        approx(r.metrics[&MainHandAvgHit], 100.);
    }
    set_var(&mut b, WarcryPower, 0.);
    b.allocated_passives.extend([28613, 46683]);
    add_stat(&mut b, "free", "warcries_bypass_cooldown", 1.);
    let r = run(b.clone());
    let row = &r.buff_stats[cry];
    approx(row["warcry_power"], 10.);
    approx(row["empowered_attacks"], (1. + 3. * 0.15) / 0.75);
    assert!(!row.contains_key("interval_seconds"));
    b.scenario.conditions.extend([Fire, Chaos]);
    approx(run(b.clone()).metrics[&MainHandAvgHit], 159. + 49.);
    b.skill_tags = pobr_core::TagMask::TRIGGERED;
    let r = run(b);
    assert_reason(&r, "invalid_empowerment");
    approx(r.metrics[&MainHandAvgHit], 149.);
}

#[test]
fn flask_and_charm_utility_cannot_stand_in_for_recovery_amount() {
    // Both builds request every metric. Expectations are for packets and tree passives respectively.
    let cases = [
        (FlaskRecoveryMult, Some(150.0), Some(120.0)),
        (FlaskManaRecoveryMult, Some(115.0), Some(125.0)),
        (CharmUtilityMult, Some(100.0), None),
        (FlaskLifeRecoveryRateMult, Some(100.0), Some(140.0)),
        (FlaskManaRecoveryRateMult, Some(100.0), Some(100.0)),
        (LifeFlaskChargesGainedMult, None, Some(120.0)),
        (ManaFlaskChargesGainedMult, None, Some(115.0)),
        (LifeFlaskChargesUsedMult, None, Some(95.0)),
        (ManaFlaskChargesUsedMult, None, Some(91.0)),
        (FlaskDurationMult, None, Some(110.0)),
        (CharmChargesGainedMult, Some(150.0), None),
        (CharmChargesUsedMult, Some(75.0), None),
        (CharmDurationMult, Some(130.0), None),
    ];
    let metrics = cases.map(|(id, ..)| id);
    let unsupported = [
        "local_charges_used_+%",
        "local_flask_duration_+%_final",
        "local_flask_enemies_ignited_during_flask_effect_damage_taken_+%",
        "local_flask_recovery_speed_+%",
        "flasks_%_chance_to_not_consume_charges",
        "magic_charm_effect_+%",
    ];
    let mut b = passive_build("utility", &unsupported.map(|s| (s, 50.0)));
    let charm_mods = [
        ("charm_charges_gained_+%", 50.0),
        ("charm_charges_used_+%", -25.0),
        ("charm_duration_+%", 30.0),
    ];
    add_passives(&mut b, "charm", &charm_mods);
    let global_amount = [
        ("flask_life_to_recover_+%", 20.0),
        ("unique_body_armour_life_flask_life_recovery_+%_final", 25.0),
        ("flask_mana_to_recover_+%", 15.0),
    ];
    add_passives(&mut b, "amount", &global_amount);
    let r = eval_build(b, &metrics);
    assert_unsupported_stats(&r, &unsupported);
    for (id, packet, _) in cases {
        if let Some(value) = packet {
            approx(r.metrics[&id], value);
        }
    }

    let b = BuildSpec {
        allocated_passives: vec![16, 413, 17706, 16329, 7183, 247, 989, 1973, 17133],
        ..Default::default()
    };
    let r = pack_eval(b, &metrics);
    assert!(!r.complete);
    let rejected = &r.coverage_gate.unsupported;
    assert_eq!(rejected.len(), 1);
    assert_eq!(rejected[0].stat_id, "guard_flask_effect_+%");
    for (id, _, tree) in cases {
        if let Some(value) = tree {
            approx(r.metrics[&id], value);
        }
    }
}

#[test]
fn charge_sequences_use_whole_charges_and_kills_during_this_use() {
    use ScenarioVar::*;
    let eviscerate = "EvisceratePlayer";
    for (id, charges, kills, hits) in [
        ("FlickerStrikePlayer", 2., 0., 5.),
        (eviscerate, 0., 0., 0.),
        (eviscerate, 0.99, 0., 0.),
        (eviscerate, 1., 0., 4.),
        (eviscerate, 2., 1., 14.),
    ] {
        let mut b = skill(id, 20);
        b.skill_quality = 20;
        b.scenario.vars.extend([
            (FrenzyCharges, charges),
            (PowerCharges, charges),
            (NormalKillsDuringSkill, kills),
            (MagicKillsDuringSkill, kills),
            (RareOrUniqueKillsDuringSkill, kills),
        ]);
        let r = pack_eval(b.clone(), &[CombinedDps, CombinedAps]);
        if hits == 0. {
            assert_eq!(r.metrics[&CombinedDps], 0.);
            assert_eq!(r.skill_use["frenzy_charges_needed"], 1.);
            continue;
        }
        b.allocated_passives.push(24753);
        set_var(&mut b, SecondsSinceFrenzyChargeConsumed, 8.);
        add_stat(&mut b, "retain", "charge_skip_consume_chance_%", 100.);
        let boosted = pack_eval(b, &[CombinedAps]);
        approx(boosted.skill_use["expected_charges_left"], charges);
        let speed = if id == eviscerate { 1.12 } else { 1. };
        approx(
            boosted.metrics[&CombinedAps],
            speed * r.metrics[&CombinedAps],
        );
        let usage = &r.skill_use;
        approx(usage["strikes_per_use"], hits);
        approx(usage["seconds_per_use"] * r.metrics[&CombinedAps], hits);
        if id == eviscerate {
            approx(
                usage["average_strike_damage_mult"],
                100. + 2.5 * (hits - 1.),
            );
            approx(usage["zone_radius_m"], 6. * (1. + 0.3 * kills));
            approx(usage["slice_delay_seconds"], 0.05);
        }
    }
    let gain = "non_skill_base_all_damage_%_to_gain_as_lightning_with_skills_that_have_consumed_frenzy_charges";
    for (n, age, more, speed, chains) in [
        (0., 0., 1., 1.12, 0.),
        (0.9, 4., 1., 1.12, 0.),
        (0., 8., 1., 1., 0.),
        (1.9, 8., 2. * 1.6 * 1.15, 1.12, 2.),
    ] {
        let mut b = skill("SpiralVolleyPlayer", 20);
        b.allocated_passives.push(24753);
        add_stat(&mut b, "gain", gain, 15.);
        activate(&mut b, ConditionKey::ConsumedFrenzyChargeRecently);
        b.scenario
            .vars
            .extend([(FrenzyCharges, n), (SecondsSinceFrenzyChargeConsumed, age)]);
        let r = pack_eval(b, &[MainHandAvgHit, CombinedAps, ProjectileChains]);
        approx(r.metrics[&MainHandAvgHit], 309. * more);
        approx(r.metrics[&CombinedAps], 0.9375 * speed);
        approx(r.metrics[&ProjectileChains], chains);
    }
    for (id, hit) in [("SpiralVolleyPlayer", 309.), ("FlickerStrikePlayer", 490.5)] {
        let mut b = with_support(skill(id, 20), "SupportChargeInhibitionPlayer");
        b.scenario
            .vars
            .extend([(FrenzyCharges, 2.), (PowerCharges, 2.)]);
        let r = pack_eval(b, &[MainHandAvgHit, ProjectileChains]);
        approx(r.metrics[&MainHandAvgHit], hit * 1.15);
        approx(r.metrics[&ProjectileChains], 0.);
        if id == "FlickerStrikePlayer" {
            approx(r.skill_use["strikes_per_use"], 1.);
            approx(r.skill_use["expected_charges_left"], 2.);
        }
    }
}

#[test]
fn ancestral_sources_share_one_boost_and_echoes_do_not_multiply_hits() {
    use ScenarioVar::*;
    let run = |b| pack_eval(b, &[MainHandAvgHit, AreaOfEffect]);
    let slam = skill("SunderPlayer", 20);
    let base = run(slam.clone()).metrics[&MainHandAvgHit];
    let mut slam = with_support(slam, "FistOfWarSupportPlayerThree");
    let boosts = [
        ("ancestral_slam_every_other_slam", 1.),
        (
            "next_attack_is_ancestrally_boosted_for_x_seconds_on_heavy_stunning_unique_or_rare_enemy",
            4.,
        ),
    ];
    add_passives(&mut slam, "boost", &boosts);
    for (since, prior, stun, n) in [
        (0., 0., 4., 0.),
        (10., 0., 8., 2.),
        (1., 1., 5., 2.),
        (2., 0., 3., 2.),
        (12., 1., 1., 2.),
    ] {
        slam.scenario.vars.extend([
            (SecondsSinceAncestralBoost, since),
            (PriorSlams, prior),
            (SecondsSinceRareHeavyStun, stun),
        ]);
        let r = run(slam.clone());
        approx(r.metrics[&MainHandAvgHit], base * (1. + 0.3 * n));
        approx(r.metrics[&AreaOfEffect], 100. + 25. * n);
    }
    let mut strike = skill("EngagePlayer", 20);
    let base = run(strike.clone()).metrics[&MainHandAvgHit];
    strike.linked_supports = vec![
        "SupportAncestralCallPlayerTwo".into(),
        "SupportAncestralAdvantagePlayer".into(),
    ];
    for (since, parry, echoes) in [(0., 8., 0.), (3., 10., 2.), (1., 7., 2.)] {
        strike.scenario.vars.extend([
            (SecondsSinceAncestralBoost, since),
            (SecondsSinceParryConsumed, parry),
        ]);
        let r = run(strike.clone());
        approx(r.metrics[&MainHandAvgHit], base);
        approx(*r.skill_use.get("ancestral_echoes").unwrap_or(&0.), echoes);
        approx(r.skill_use["ancestral_interval_seconds"], 3.);
        approx(r.skill_use["parry_boost_cooldown_seconds"], 2.);
    }
}

#[test]
fn empowered_and_boosted_are_independent_of_ambush_and_ready_stance() {
    let conditions = [
        ("ambushing_skill_damage_+%", 20.),
        ("damage_+%_while_life_leeching", 25.),
        ("base_leech_amount_+%_if_used_from_readied", 40.),
        ("boosted_skills_damage_+%", 10.),
        ("empowered_attack_damage_+%", 30.),
        (
            "non_skill_base_all_damage_%_to_gain_as_cold_with_empowered_attacks",
            50.,
        ),
    ];
    let mut b = physical_with(100., "conditions", &conditions);
    for (c, hit, leech) in [
        (ConditionKey::EmpoweredAttack, 195., 100.),
        (ConditionKey::Boosted, 210., 100.),
        (ConditionKey::Ambushing, 120., 100.),
        (ConditionKey::UsedFromReadied, 100., 140.),
        (ConditionKey::WhileManaLeeching, 100., 100.),
        (ConditionKey::WhileLifeLeeching, 125., 100.),
    ] {
        b.scenario.conditions = [c].into();
        assert_values(b.clone(), [(MainHandAvgHit, hit), (LifeLeechAmount, leech)]);
    }
}

#[test]
fn infernal_step_gains_before_striking_and_only_repeats_are_faster() {
    for (before, n) in [(0., 1.), (1., 2.), (3., 3.)] {
        let per_flame = [
            (
                "non_skill_base_all_damage_%_to_gain_as_fire_per_sacrificial_flame",
                12.,
            ),
            (
                "gain_frenzy_charge_every_x_ms_at_maximum_sacrificial_flame",
                1000.,
            ),
        ];
        let mut b = physical_with(100., "sword", &per_flame);
        b.skill_level = Some(level_20("InfernalStepPlayer"));
        b.skill_quality = 20;
        set_var(&mut b, ScenarioVar::SacrificialFlames, before);
        let r = pack_eval(b, &[MainHandAvgHit, CombinedAps]);
        let strikes = 2. + 3. * n;
        approx(r.skill_use["strikes_per_use"], strikes);
        approx(r.skill_use["fire_self_hit"], 400. * n);
        approx(
            r.metrics[&MainHandAvgHit],
            245. * (1. + 0.19 * n) * (1. + 0.12 * n),
        );
        approx(
            r.metrics[&CombinedAps],
            0.49 * strikes / (1. + (strikes - 1.) / 2.13),
        );
        assert_eq!(
            r.skill_use.get("frenzy_charges_per_minute").copied(),
            (n == 3.).then_some(60.)
        );
    }
}

#[test]
fn weapon_local_chance_and_speed_do_not_change_the_other_hand() {
    let mut b = BuildSpec {
        weapons: vec![
            main_hand(100., 2., 5.),
            WeaponSpec {
                slot: WeaponOff,
                ..main_hand(100., 2., 5.)
            },
        ],
        packets: vec![item_pkt(
            "weapon",
            WeaponMain,
            &[
                ("local_critical_strike_chance_+%", 50., true),
                ("local_attack_speed_+%", -20., true),
            ],
        )],
        ..Default::default()
    };
    b.scenario.apply_crit_average = true;
    add_stat(&mut b, "attacks", "attack_speed_+%", 25.);
    // Alternate one main-hand attack at 2/s with one off-hand attack at 2.5/s.
    let cycle = 1. / (1. / 2. + 1. / 2.5);
    assert_values(
        b,
        [
            (MainHandAps, cycle),
            (OffHandAps, cycle),
            (MainHandAvgHit, 107.5),
            (OffHandAvgHit, 105.),
        ],
    );
}

#[test]
fn arrow_speed_transfers_only_additive_speed_and_only_once() {
    let mut bow = physical_with(
        100.,
        "quiver",
        &[
            ("base_arrow_speed_+%", 20.),
            ("base_projectile_speed_+%", 30.),
            ("support_slower_projectiles_projectile_speed_+%_final", -30.),
        ],
    );
    bow.active_skill_types = ["Attack", "Bow", "Projectile"].map(String::from).into();
    assert_hit(bow.clone(), 100.);
    add_stat(
        &mut bow,
        "fletching",
        "arrow_speed_additive_modifiers_also_apply_to_bow_damage",
        1.,
    );
    let r = assert_values(bow.clone(), [(MainHandAvgHit, 150.), (CombinedAps, 1.)]);
    approx(r.skill_use["projectile_speed_mult"], 105.);
    let mut crossbow = bow.clone();
    crossbow.active_skill_types[1] = "CrossbowSkill".into();
    assert_hit(crossbow, 100.);
    add_stat(
        &mut bow,
        "speed",
        "projectile_speed_additive_modifiers_also_apply_to_projectile_damage",
        1.,
    );
    assert_hit(bow, 150.);
}

#[test]
fn extra_projectiles_count_launches_independently_of_hits() {
    let arrows = [
        ("base_number_of_projectiles", 4.),
        ("number_of_additional_arrows", 1.),
        ("number_of_additional_projectiles", 2.),
        (
            "chance_to_fire_1_additional_projectile_%_with_rollover",
            125.,
        ),
        (
            "projectile_attacks_%_chance_to_fire_2_additional_projectiles_while_moving",
            15.,
        ),
        ("base_arrow_speed_+%", 20.),
        ("support_slower_projectiles_projectile_speed_+%_final", -30.),
    ];
    let mut b = physical_with(100., "arrows", &arrows);
    b.active_skill_types = ["Attack", "Bow", "Projectile"].map(String::from).into();
    for count in [8.25, 8.55] {
        let r = assert_values(b.clone(), [(ProjectileCount, count), (CombinedDps, 100.)]);
        approx(r.skill_use["projectile_speed_mult"], 84.);
        activate(&mut b, ConditionKey::WhileMoving);
    }

    let skill_families = [
        ("fragment_skill_damage_+%", 15.),
        ("fragment_skill_area_of_effect_+%", 8.),
        ("fragment_skill_projectile_speed_+%", 40.),
        ("fragment_skill_hit_damage_freeze_multiplier_+%", 25.),
        ("fragment_skills_fire_X_additional_projectiles", 1.),
        ("rain_skills_fire_X_additional_projectiles", 3.),
    ];
    add_passives(&mut b, "skill family", &skill_families);
    for (family, count, hit, area, freeze, speed) in [
        ("Rain", 11.55, 100., 100., 100., 84.),
        ("Fragment", 9.55, 115., 108., 125., 112.),
    ] {
        let mut b = b.clone();
        b.active_skill_types.push(family.into());
        let expected = [
            (ProjectileCount, count),
            (MainHandAvgHit, hit),
            (AreaOfEffect, area),
            (FreezeBuildup, freeze),
        ];
        let r = assert_values(b, expected);
        approx(r.skill_use["projectile_speed_mult"], speed);
    }
}

#[test]
fn arcane_surge_transfers_cast_speed_only_after_a_real_proc() {
    let mut b = fire_spell();
    b.active_skill_types = ["Spell", "Projectile"].map(String::from).into();
    let surge = [
        ("gain_arcane_surge_on_crit_%_chance", 10.),
        (
            "cast_speed_additive_modifiers_also_apply_to_projectile_speed_at_%_value",
            75.,
        ),
        ("arcane_surge_effect_on_self_+%", 100.),
        ("base_cast_speed_+%", 20.),
    ];
    add_passives(&mut b, "surge", &surge);
    activate(&mut b, ConditionKey::CritRecently);
    for (aps, speed) in [(1.2, 115.), (1.5, 137.5)] {
        let r = assert_values(b.clone(), [(CombinedAps, aps)]);
        approx(r.skill_use["surge_on_crit_pct"], 10.);
        approx(r.skill_use["projectile_speed_mult"], speed);
        activate(&mut b, ConditionKey::ArcaneSurge);
    }
    let mut spell = skill("ProfaneRitualPlayer", 19);
    activate(&mut spell, ConditionKey::ArcaneSurge);
    add_stat(&mut spell, "attack", "base_attack_speed_+%", 100.);
    approx(pack_metric(spell, CombinedAps), 1.15);
}

#[test]
fn wildshards_change_launches_but_not_single_target_damage() {
    let mut b = with_support(skill("ArcPlayer", 20), "SupportWildshardsPlayerThree");
    let chains = "non_projectile_chaining_lightning_skill_additional_chains";
    add_stat(&mut b, "lightning", chains, 2.);
    let metrics = [ProjectileCount, MainHandAvgHit, ProjectileChains];
    let run = |b| pack_eval(b, &metrics);
    let base = run(b.clone());
    assert_reason(&base, "missing_scenario_input:wildshards");
    for (n, chance) in [(0., 0.), (2., 0.4), (6., 1.)] {
        set_var(&mut b, ScenarioVar::Wildshards, n);
        let r = run(b.clone());
        approx(r.metrics[&ProjectileCount], 1. + 8. * chance);
        approx(r.metrics[&MainHandAvgHit], base.metrics[&MainHandAvgHit]);
        approx(r.skill_use["lightning_rod_chain_budget"], 9.);
        approx(
            *r.skill_use.get("wildshards_spent").unwrap_or(&0.),
            n * chance,
        );
    }
    b.skill_level = Some(level_20("OrbOfStormsPlayer"));
    b.linked_supports.clear();
    let chains = run(b.clone()).metrics[&ProjectileChains];
    b.packets.clear();
    approx(run(b).metrics[&ProjectileChains], chains - 2.);
}

#[test]
fn projectile_parts_keep_their_own_count_kind_and_collision_rules() {
    let modifiers = [
        ("number_of_additional_arrows", 1.),
        ("number_of_additional_projectiles", 2.),
        ("base_arrow_speed_+%", 30.),
        ("base_projectile_speed_+%", 20.),
        ("base_chance_to_pierce_%", 50.),
        ("projectiles_fork", 1.),
        ("chance_to_fork_extra_projectile_%", 25.),
    ];
    let mut b = physical_with(100., "delivery", &modifiers);
    b.scenario.projectile = Some(Default::default());
    let run = |b| pack_eval(b, &[ProjectileCount, MainHandAvgHit]);
    for (id, index, count, speed, pierce, fork) in [
        ("IceShotPlayer", 0, 4., 150., 50., 50.),
        ("IceShotPlayer", 1, 7., 120., 50., 50.),
        ("ClusterGrenadePlayer", 1, 18., 120., 50., 0.),
        ("LightningSpearPlayer", 0, 3., 120., 0., 0.),
        ("LightningSpearPlayer", 1, 7., 120., 50., 50.),
    ] {
        b.skill_level = Some(level_20(id));
        b.skill_set_index = index;
        let r = run(b.clone());
        approx(r.metrics[&ProjectileCount], count);
        approx(r.skill_use["projectile_speed_mult"], speed);
        for (k, expected) in [("pierce_chance_pct", pierce), ("fork_chance_pct", fork)] {
            approx(*r.skill_use.get(k).unwrap_or(&0.), expected);
        }
        assert_eq!(r.skill_use.contains_key("projectiles_per_fork"), fork > 0.);
        let mut path = b.clone();
        path.scenario.projectile.as_mut().unwrap().forked = true;
        let after = run(path);
        if fork == 0. {
            assert_reason(&after, "impossible_projectile_path");
        } else {
            approx(after.metrics[&MainHandAvgHit], r.metrics[&MainHandAvgHit]);
        }
    }
    b.skill_level = Some(level_20("TornadoShotPlayer"));
    b.skill_set_index = 1;
    let field = run(b);
    approx(field.metrics[&ProjectileCount], 3.);
    approx(field.metrics[&MainHandAvgHit], 0.);
}

#[test]
fn ice_shot_damage_is_conditional_on_one_reachable_impact() {
    use pobr_core::ProjectilePath;
    let mut b = physical_with(
        100.,
        "delivery",
        &[
            ("number_of_additional_arrows", 2.),
            (FORK, 1.),
            (FORK_DAMAGE, -30.),
            ("number_of_chains", 1.),
            ("support_chain_hit_damage_+%_final_after_chaining", -50.),
        ],
    );
    b.skill_level = Some(level_20("IceShotPlayer"));
    let pack = load_pack();
    let run = |path| {
        let mut shot = b.clone();
        shot.scenario.projectile = path;
        eval_pack(&pack, shot, &[MainHandAvgHit, CombinedDps, ProjectileCount])
    };
    let unknown = run(None);
    assert_reason(&unknown, "missing_scenario_input:projectile");
    let impact = |forked, chained| {
        Some(ProjectilePath {
            forked,
            chained,
            ..Default::default()
        })
    };
    let first = checked(run(impact(false, 0)));
    approx(first.metrics[&ProjectileCount], 3.);
    approx(first.metrics[&MainHandAvgHit], 344.);
    for (forked, chained, factor) in [(true, 0, 0.7), (true, 1, 0.35)] {
        let r = checked(run(impact(forked, chained)));
        for metric in [MainHandAvgHit, CombinedDps] {
            approx(r.metrics[&metric], first.metrics[&metric] * factor);
        }
    }
    // Guaranteed fork precedes chaining. One chain cannot pay for two.
    for path in [impact(false, 1), impact(true, 2)] {
        let invalid = run(path);
        assert_reason(&invalid, "impossible_projectile_path");
        assert!(!invalid.complete);
    }
}

#[test]
fn projectile_history_gates_secondary_hits() {
    use pobr_core::ProjectilePath;
    let mut b = physical(100.);
    b.active_skill_types = ["Attack", "Bow", "Projectile"].map(String::from).into();
    let run = |b: &BuildSpec, path| {
        let mut b = b.clone();
        b.scenario.projectile = Some(path);
        eval_build(b, &[CombinedDps, ProjectileChains, StunBuildup, BleedDps])
    };
    let mut volleys = b.clone();
    let projectiles = [
        ("base_chance_to_pierce_%", 150.),
        (FORK, 1.),
        (EXTRA_FORK, 20.),
        ("number_of_chains", 2.),
        (FORK_DAMAGE, -30.),
        ("support_chain_hit_damage_+%_final_after_chaining", -50.),
    ];
    add_passives(&mut volleys, "volley", &projectiles);
    let mut path = ProjectilePath {
        pierced: 1,
        ..Default::default()
    };
    let r = checked(run(&volleys, path));
    approx(r.skill_use["pierce_chance_pct"], 50.);
    approx(r.skill_use["fork_chance_pct"], 50.);
    approx(r.skill_use["projectiles_per_fork"], 2.2);
    approx(r.metrics[&CombinedDps], 100.);
    path.chained = 1;
    assert_reason(&run(&volleys, path), "impossible_projectile_path");
    path.forked = true;
    let r = checked(run(&volleys, path));
    approx(r.skill_use["chain_chance_pct"], 100.);
    approx(r.metrics[&CombinedDps], 35.);
    add_stat(&mut volleys, "bleed", "bleed_on_hit_with_attacks_%", 100.);
    approx(checked(run(&volleys, path)).metrics[&BleedDps], 35. * 0.30);

    let mut spark = skill("SparkPlayer", 20);
    common::equip_bow(&mut spark);
    add_stat(&mut spark, "spell", "spell_damage_+%", 30.);
    let herald = "HeraldOfIcePlayer";
    spark.active_buffs.push(level_20(herald));
    let eval = |b| pack_eval(b, &[MainHandAvgHit]);
    let before = eval(spark.clone());
    link_main_support(&mut spark, "SupportPiercePlayerThree");
    spark.allocated_passives = vec![27999, 45777]; // 5% and 15% increased per pierced enemy.
    assert_reason(&eval(spark.clone()), "missing_scenario_input:projectile");
    for (pierced, scale) in [(0, 1.3), (1, 1.5 * 0.8), (2, 1.7 * 0.6), (6, 0.)] {
        spark.scenario.projectile = Some(ProjectilePath {
            pierced,
            ..Default::default()
        });
        let r = eval(spark.clone());
        assert_same_unsupported(&r, &before);
        approx(r.metrics[&MainHandAvgHit], 113.5 * scale);
        assert_eq!(r.buff_stats[herald], before.buff_stats[herald]);
    }
}

#[test]
fn fork_pierce_and_chance_modifiers_do_not_grant_chains() {
    use pobr_core::ProjectilePath;

    // 1. Path-dependent projectile damage modifiers still fail closed without scenario.projectile.
    let path_dependent = [
        FORK_DAMAGE,
        "support_chain_hit_damage_+%_final_after_chaining",
        "support_pierce_projectile_damage_+%_final_if_pierced_enemy",
        "support_pierce_damage_+%_final_per_pierced_target",
        "projectile_damage_+%_per_pierced_enemy",
    ];
    let mut gated = passive_build("chains", &[("number_of_chains", 2.0)]);
    gated.active_skill_types.push("Projectile".into());
    add_passives(&mut gated, "path_dmg", &path_dependent.map(|s| (s, 25.0)));
    let r = eval_build(gated, &[ProjectileChains, MainHandAvgHit]);
    for id in path_dependent {
        assert_rejected_stat(&r, "missing_scenario_input:projectile", id);
    }
    approx(r.metrics[&ProjectileChains], 2.0);
    approx(r.metrics[&MainHandAvgHit], 150.0);

    // 2. Base collision modifiers model cleanly without scenario.projectile, report baseline
    //    collision fields, and never inflate ProjectileChains or MainHandAvgHit.
    let mut base = passive_build("chains", &[("number_of_chains", 2.0)]);
    base.active_skill_types = ["Attack", "Bow", "Projectile"].map(String::from).into();
    add_passives(
        &mut base,
        "base_collision",
        &[
            (FORK, 1.0),
            ("projectile_chance_to_fork_%", 25.0),
            (EXTRA_FORK, 20.0),
            ("projectile_base_number_of_targets_to_pierce", 1.0),
            ("arrow_base_number_of_targets_to_pierce", 2.0),
            ("base_chance_to_pierce_%", 35.0),
            ("arrows_always_pierce_after_forking", 1.0),
            ("base_additional_chain_chance_%", 25.0),
            (
                "projectile_chance_to_chain_1_extra_time_from_terrain_%",
                40.0,
            ),
        ],
    );
    let r_base = checked(eval_build(
        base.clone(),
        &[ProjectileChains, MainHandAvgHit],
    ));
    approx(r_base.metrics[&ProjectileChains], 2.0);
    approx(r_base.metrics[&MainHandAvgHit], 150.0);
    approx(r_base.skill_use["pierce_targets"], 3.0);
    approx(r_base.skill_use["pierce_chance_pct"], 35.0);
    approx(r_base.skill_use["fork_chance_pct"], 100.0);
    approx(r_base.skill_use["projectiles_per_fork"], 2.2);
    approx(r_base.skill_use["pierce_after_fork"], 1.0);
    approx(r_base.skill_use["chain_chance_pct"], 25.0);
    approx(r_base.skill_use["terrain_chain_chance_pct"], 40.0);
    assert!(!r_base.skill_use.contains_key("always_pierce"));

    let mut local_chain = base.clone();
    local_chain.packets.push(common::local_roll(
        "mh_chain",
        WeaponMain,
        "local_additional_attack_chain_chance_%",
        15.0,
    ));
    let r_local = checked(eval_build(local_chain, &[ProjectileChains, MainHandAvgHit]));
    approx(r_local.metrics[&ProjectileChains], 2.0);
    approx(r_local.metrics[&MainHandAvgHit], 150.0);
    approx(r_local.skill_use["chain_chance_pct"], 40.0);

    // AlwaysPierce supersedes finite pierce counts/chance in baseline reporting.
    let mut always = base.clone();
    add_stat(&mut always, "ap", "always_pierce", 1.0);
    let r_always = checked(eval_build(
        always.clone(),
        &[ProjectileChains, MainHandAvgHit],
    ));
    approx(r_always.metrics[&ProjectileChains], 2.0);
    approx(r_always.metrics[&MainHandAvgHit], 150.0);
    approx(r_always.skill_use["always_pierce"], 1.0);
    assert!(!r_always.skill_use.contains_key("pierce_targets"));
    assert!(!r_always.skill_use.contains_key("pierce_chance_pct"));

    // Restrictions suppress corresponding baseline collision fields.
    let mut restricted = always.clone();
    add_passives(
        &mut restricted,
        "restrict",
        &[
            ("cannot_pierce", 1.0),
            ("projectiles_cannot_fork", 1.0),
            ("base_projectiles_cannot_chain", 1.0),
        ],
    );
    let r_restricted = checked(eval_build(restricted, &[ProjectileChains, MainHandAvgHit]));
    approx(r_restricted.metrics[&ProjectileChains], 0.0);
    for key in [
        "always_pierce",
        "pierce_targets",
        "pierce_chance_pct",
        "fork_chance_pct",
        "projectiles_per_fork",
        "pierce_after_fork",
        "chain_chance_pct",
        "terrain_chain_chance_pct",
    ] {
        assert!(
            !r_restricted.skill_use.contains_key(key),
            "unexpected {key}"
        );
    }

    // Explicit scenario.projectile still validates impossible paths and emits step overrides.
    let mut with_path = always;
    with_path.scenario.projectile = Some(ProjectilePath {
        forked: true,
        ..Default::default()
    });
    let r_impossible = eval_build(with_path, &[ProjectileChains, MainHandAvgHit]);
    assert_reason(&r_impossible, "impossible_projectile_path");
    for key in [
        "always_pierce",
        "pierce_chance_pct",
        "fork_chance_pct",
        "chain_chance_pct",
        "terrain_chain_chance_pct",
    ] {
        assert!(!r_impossible.skill_use.contains_key(key), "stale {key}");
    }

    let mut step = base;
    step.scenario.projectile = Some(ProjectilePath {
        pierced: 3,
        ..Default::default()
    });
    let r_step = checked(eval_build(step, &[ProjectileChains, MainHandAvgHit]));
    approx(r_step.skill_use["pierce_chance_pct"], 35.0);
    approx(r_step.skill_use["fork_chance_pct"], 65.0);
    assert!(!r_step.skill_use.contains_key("chain_chance_pct"));

    // [Surpassing] overflow pierce chance (>100%) stays uncapped in baseline reporting,
    // while an explicit collision step reports the remaining single-step probability.
    let mut overflow = passive_build("surpassing_pierce", &[("base_chance_to_pierce_%", 150.0)]);
    overflow.active_skill_types.push("Projectile".into());
    let r_overflow = checked(eval_build(overflow.clone(), &[MainHandAvgHit]));
    approx(r_overflow.skill_use["pierce_chance_pct"], 150.0);
    overflow.scenario.projectile = Some(ProjectilePath {
        pierced: 1,
        ..Default::default()
    });
    let r_overflow_step = checked(eval_build(overflow, &[MainHandAvgHit]));
    approx(r_overflow_step.skill_use["pierce_chance_pct"], 50.0);

    // Non-projectile skills and invalid flag rolls still reject base collision stats.
    let mut melee = passive_build(
        "melee_proj",
        &[
            (FORK, 1.0),
            ("always_pierce", 1.0),
            (
                "projectile_chance_to_chain_1_extra_time_from_terrain_%",
                40.0,
            ),
        ],
    );
    melee.active_skill_types = vec!["Attack".into(), "Melee".into()];
    let r_melee = eval_build(melee, &[MainHandAvgHit]);
    for id in [
        FORK,
        "always_pierce",
        "projectile_chance_to_chain_1_extra_time_from_terrain_%",
    ] {
        assert_rejected_stat(&r_melee, "unexecuted_mod_key", id);
    }

    let mut bad_flag = passive_build(
        "bad_flag",
        &[
            (FORK, 25.0),
            ("always_pierce", 25.0),
            ("arrow_base_number_of_targets_to_pierce", 1.0),
            ("arrows_always_pierce_after_forking", 1.0),
        ],
    );
    bad_flag.active_skill_types = vec!["Spell".into(), "Projectile".into()];
    let r_bad_flag = eval_build(bad_flag, &[MainHandAvgHit]);
    for id in [
        FORK,
        "always_pierce",
        "arrow_base_number_of_targets_to_pierce",
        "arrows_always_pierce_after_forking",
    ] {
        assert_rejected_stat(&r_bad_flag, "unexecuted_mod_key", id);
    }

    // 3. SupportForkPlayer on SparkPlayer + passive 9151: base Fork/ExtraFork model cleanly,
    //    while path-dependent AfterFork (FORK_DAMAGE) stays gated on missing_scenario_input:projectile.
    let mut spark = with_support(skill("SparkPlayer", 20), "SupportForkPlayer");
    spark.allocated_passives.push(9151);
    let r = pack_eval(spark, &[ProjectileChains]);
    assert!(!r.complete);
    approx(r.metrics[&ProjectileChains], 0.0);
    common::assert_no_unsupported_stat(&r, FORK);
    common::assert_no_unsupported_stat(&r, EXTRA_FORK);
    assert_rejected_stat(&r, "missing_scenario_input:projectile", FORK_DAMAGE);
    approx(r.skill_use["fork_chance_pct"], 100.0);
    assert!(r.skill_use["projectiles_per_fork"] > 2.0);

    // 4. Intrinsic gem always_pierce (Explosive Spear) resolves without scenario.projectile.
    let mut spear = skill("ExplosiveSpearPlayer", 20);
    spear.equipped_bases = vec![(WeaponMain, BASIC_SPEAR.into())];
    let r_spear = pack_eval(spear, &[MainHandAvgHit]);
    common::assert_no_unsupported_stat(&r_spear, "always_pierce");
    approx(r_spear.skill_use["always_pierce"], 1.0);
}

#[test]
fn pattern_tails_keep_skill_tags_modes_and_unknown_qualifiers() {
    let speed_mods = [
        ("projectile_attack_speed_+%", 20.0),
        ("projectile_attack_speed_+%_final", 50.0),
        ("projectile_cast_speed_+%", 100.0),
        ("projectile_critical_hit_damage_+%", 30.0),
        ("forked_projectile_damage_+%_final", 40.0),
        ("projectile_accuracy_rating_+%_final", 10.0),
    ];
    let mut tails = passive_build("tails", &speed_mods);
    tails.active_skill_types.push("Projectile".into());
    let r = eval_build(tails, &[MainHandAps, MainHandAvgHit, CritMult]);
    assert!(!r.complete);
    assert_eq!(r.coverage_gate.unsupported.len(), 2);
    approx(r.metrics[&MainHandAps], 2.7);
    approx(r.metrics[&MainHandAvgHit], 150.0);
    approx(r.metrics[&CritMult], 2.3);
}

#[test]
fn combat_mechanics_are_never_presentation_metadata() {
    let shrine = "local_gain_shrine_buff_on_kill";
    let ids = [
        "melee_splash",
        "you_have_packleader_buff",
        shrine,
        "gain_arcane_surge_on_mana_flask_use",
        "local_socketed_items_effect_+%",
        "lose_all_rage_on_reaching_maximum_rage",
        "remove_bleed_on_life_flask_use",
        "support_last_gasp_duration_ms",
        "local_ring_duplicate_other_ring",
        "damage_+%_per_0_strength",
        "local_hand_wraps_energy_shield_per_2_levels",
        "maximum_life_per_0_levels",
        "maximum_life_per_100_max_life",
        "base_strength_per_10_dexterity",
        "aura_melee_physical_damage_+%_per_10_strength",
        "local_display_unknown_combat_stat",
        "display_hits_X_additional_times_while_dual_wielding",
        "dummy_+_maximum_number_of_blade_pillars_allowed",
        "ascendancy_gemling_charge_generator_buff_display",
        "dodge_roll_avoid_damage",
    ];
    let mut build = passive_build("combat", &ids.map(|id| (id, 1.0)));
    add_stat(&mut build, "range", "melee_range_+", 3.0);
    let report = eval_build(build, &[MeleeRange]);
    assert_eq!(report.coverage_gate.issue_count(), ids.len());
    assert_eq!(report.coverage_gate.excluded.len(), 2);
    assert_eq!(report.coverage_gate.no_combat_slots, 0);
    assert_rejected_stat(&report, "in_game_random_effect", shrine);
    assert_rejected_stat(
        &report,
        "missing_scenario_input:rage",
        "lose_all_rage_on_reaching_maximum_rage",
    );
    approx(report.metrics[&MeleeRange], 3.0);
}

#[test]
fn display_values_never_duplicate_their_native_grants() {
    let mut b = passive_build("visuals", &[("ice_fragment_art_variation", 1.)]);
    // The parent describes the grant. Each allocated notable carries its own flat armour.
    for (node, armour) in [(9988, 0.), (49340, 200.), (60913, 400.)] {
        b.allocated_passives.push(node);
        let r = assert_pack(b.clone(), [(Armour, armour)]);
        assert_eq!(r.coverage_gate.no_combat_slots, 3);
    }
}

#[test]
fn strike_range_is_per_hand_and_splash_uses_area_damage_only_on_other_targets() {
    let sword = "Metadata/Items/Weapons/TwoHandWeapons/TwoHandSwords/FourTwoHandSword1";
    let axe = "Metadata/Items/Weapons/OneHandWeapons/OneHandAxes/FourOneHandAxe1";
    let mut b = BuildSpec {
        equipped_bases: vec![(WeaponMain, sword.into()), (WeaponOff, axe.into())],
        allocated_passives: vec![32349], // Giant's Blood: wield 2H sword in main hand alongside 1H axe
        packets: vec![
            item_pkt("main", WeaponMain, &[("local_+%_weapon_range", 25., true)]),
            item_pkt("off", WeaponOff, &[("local_weapon_range_+", 2., true)]),
            passive_pkt(
                "area",
                &[
                    ("area_damage_+%", 50.),
                    ("base_skill_area_of_effect_+%", 44.),
                    ("melee_range_+_with_axe", 2.),
                ],
            ),
        ],
        ..skill("MeleePlayer", 20)
    };
    let eval = |b| pack_eval(b, &[HitDps, MeleeRange]);
    let base_dps = complete_metrics(eval(b.clone()))[&HitDps];
    b.allocated_passives.push(750);
    set_var(&mut b, ScenarioVar::NearbySecondaryEnemies, 3.);
    let r = checked(eval(b));
    approx(r.metrics[&MeleeRange], 20.);
    approx(r.skill_use["main_strike_range_m"], 2.);
    approx(r.skill_use["off_strike_range_m"], 1.7);
    approx(r.skill_use["splash_radius_m"], 1.8);
    approx(r.metrics[&HitDps], base_dps);
    approx(r.skill_use["splash_secondary_dps"], base_dps * 4.5);
}

#[test]
fn on_hit_rewards_follow_the_action_and_timed_onslaught_does_not_stack() {
    use {ConditionKey as C, ScenarioVar as V};
    let hit_events = [
        ("life_gained_on_attack_hit_if_crit_recently", 7.),
        ("life_gained_on_attack_hit_vs_cursed_enemies", 3.),
        ("mana_gained_on_attack_hit_vs_cursed_enemies", 5.),
        ("gain_onslaught_for_4_seconds_on_minion_death", 1.),
        ("damage_+%_if_enemy_killed_recently", 10.),
        ("unique_gain_onslaught_when_hit_duration_ms", 3000.),
        (
            "boosted_skills_grant_onslaught_on_killing_blow_for_x_ms",
            8000.,
        ),
        ("base_onlsaught_on_hit_%_chance", 20.),
        ("recover_10%_of_maximum_mana_on_skill_use_%", 25.),
    ];
    let mut b = physical_with(100., "events", &hit_events);
    let local = "local_chance_to_gain_onslaught_on_killing_blow_%";
    b.packets
        .push(item_pkt("local", WeaponMain, &[(local, 25., true)]));
    let first = assert_values(b.clone(), [(LifeGainOnHit, 0.), (MainHandAps, 1.)]);
    approx(first.skill_use["onslaught_on_hit_pct"], 20.);
    approx(first.skill_use["onslaught_on_kill_pct"], 25.);
    approx(first.skill_use["expected_mana_on_use"], 7.5);
    b.scenario
        .conditions
        .extend([C::EnemyCursed, C::CritRecently]);
    // A boosted skill now and an unrelated kill do not imply a boosted killing blow.
    let mut unrelated = b.clone();
    unrelated
        .scenario
        .conditions
        .extend([C::Boosted, C::KilledRecently]);
    assert_values(unrelated, [(MainHandAps, 1.)]);
    for (time, boosted, speed, movement, hit) in [
        (0., None, 1.2, 110., 100.),
        (3.5, None, 1.2, 110., 100.),
        (4., None, 1., 100., 100.),
        (0., Some(0.), 1.2, 110., 110.),
        (5., Some(4.), 1.2, 110., 100.),
        (5., Some(7.99), 1.2, 110., 100.),
        (5., Some(8.), 1., 100., 100.),
    ] {
        let mut state = b.clone();
        set_var(&mut state, V::SecondsSinceMinionDeath, time);
        set_var(&mut state, V::SecondsSinceEnemyHitYou, time);
        if let Some(age) = boosted {
            set_var(&mut state, V::SecondsSinceBoostedKill, age);
        }
        let expected = [
            (MainHandAvgHit, hit),
            (MainHandAps, speed),
            (MovementSpeed, movement),
            (LifeGainOnHit, 10.),
        ];
        let r = assert_values(state, expected);
        approx(r.skill_use["mana_gain_on_hit"], 5.);
    }
    b.spell_base = fire_spell().spell_base;
    let r = eval_build(b, &[LifeGainOnHit, MainHandAps, MovementSpeed]);
    approx(r.metrics[&LifeGainOnHit], 0.);
    assert!(!r.skill_use.contains_key("mana_gain_on_hit"));
}

#[test]
fn specific_kills_also_trigger_ordinary_kill_windows() {
    use ScenarioVar::*;
    let kill_events = [
        ("onslaught_buff_duration_on_kill_ms", 6000.),
        ("damage_+%_if_enemy_killed_recently", 10.),
    ];
    let b = physical_with(100., "kills", &kill_events);
    for event in [
        SecondsSinceKill,
        SecondsSinceBoostedKill,
        SecondsSinceCombustionKill,
        SecondsSinceSupportedCull,
    ] {
        for (age, hit, aps) in [(0., 110., 1.2), (4., 100., 1.2), (6., 100., 1.)] {
            let mut state = b.clone();
            set_var(&mut state, event, age);
            assert_values(state, [(MainHandAvgHit, hit), (MainHandAps, aps)]);
        }
    }
}

#[test]
fn blind_on_hit_does_not_grant_stolen_sight_until_a_blinded_enemy_is_nearby() {
    let sight = [
        ("apply_blind_on_hit_while_ruby_sapphire_socketed", 1.),
        (
            "you_have_stolen_sight_while_blind_enemy_in_your_presence",
            1.,
        ),
        ("blind_effect_+%", 20.),
    ];
    let mut b = physical_with(100., "sight", &sight);
    b.weapons[0].base_crit_pct = 5.;
    b.base_evasion = 100.;
    activate(&mut b, ConditionKey::HasRubySapphire);
    for (distance, age, count, crit, evade) in [
        (40., 4., 0., 0.05, 100.),
        (40., 1., 0., 0.068, 124.),
        (41., 1., 0., 0.05, 100.),
        (41., 4., 1., 0.068, 124.),
    ] {
        b.scenario.enemy_distance = Some(distance);
        b.scenario.vars.extend([
            (ScenarioVar::SecondsSinceBlindingTarget, age),
            (ScenarioVar::BlindedEnemiesInPresence, count),
        ]);
        common::assert_values_eps(
            b.clone(),
            [
                (BlindChance, 1., 0.),
                (CritChance, crit, 1e-8),
                (Evasion, evade, 1e-8),
            ],
        );
    }
}

#[test]
fn shocking_this_target_applies_blind_for_its_own_duration() {
    let blind = [
        ("blind_on_shock_inflicted", 1.),
        ("blind_duration_+%", 25.),
        ("mana_regeneration_rate_+%_if_enemy_shocked_recently", 100.),
        ("enemies_you_blind_have_critical_strike_chance_+%", -30.),
    ];
    let mut b = physical_with(100., "blind", &blind);
    let run = |b: &BuildSpec| {
        let r = checked(eval_build(b.clone(), &[BlindChance, ManaRegen]));
        approx(r.skill_use["blind_on_shock_seconds"], 5.);
        approx(r.metrics[&BlindChance], 0.);
        r
    };
    b.scenario.conditions.extend([
        ConditionKey::EnemyShocked,
        ConditionKey::ShockedEnemyRecently,
    ]);
    assert!(!run(&b).skill_use.contains_key("enemy_crit_chance_mult"));
    b.scenario.conditions.clear();
    for (age, active) in [(0., true), (4.99, true), (5., false)] {
        set_var(&mut b, ScenarioVar::SecondsSinceShockingTarget, age);
        let r = run(&b);
        approx(r.metrics[&ManaRegen], if age < 4. { 24. } else { 12. });
        assert_eq!(
            r.skill_use.get("enemy_crit_chance_mult").copied(),
            active.then_some(70.)
        );
    }
}

#[test]
fn apex_applies_slow_potency_and_rarity_once_within_presence() {
    let mut b = passive_build("slow", &[("base_debuff_slow_magnitude_+%", 20.)]);
    b.allocated_passives.push(49049);
    for (distance, rarity, slow) in [
        (40., None, 24.),
        (41., None, 0.),
        (12., Some(ConditionKey::EnemyRare), 16.8),
        (30., Some(ConditionKey::EnemyUnique), 12.),
    ] {
        b.scenario.enemy_distance = Some(distance);
        b.scenario.conditions = rarity.into_iter().collect();
        let r = assert_pack(b.clone(), [(SlowPotency, 120.)]);
        approx(r.skill_use["presence_slow_pct"], slow);
        assert!(!r.skill_use.contains_key("hinder_slow_pct"));
    }
}

#[test]
fn target_debuffs_start_after_the_event_and_use_independent_durations() {
    use {ConditionKey as C, ScenarioVar as V};
    let stats = [
        ("abyssal_wasting_on_hit", 1.),
        ("abyssal_wasting_also_blinds", 1.),
        ("abyssal_wasting_effect_+%", 20.),
        ("enemies_in_presence_life_regeneration_+%", -75.),
        ("blind_duration_+%", 20.),
        ("enemies_intimidated_x_seconds_when_immobilised", 4.),
        (
            "recover_X_mana_on_killing_blows_which_are_critical_hits",
            10.,
        ),
        ("max_rage_+_if_glory_skill_used_in_last_20_seconds", 15.),
    ];
    let daze = [
        ("base_chance_to_daze_%", 30.),
        ("daze_magnitude_+%", 20.),
        ("daze_duration_+%", 25.),
        ("chance_to_crush_on_hit_%", 100.),
    ];
    let mut crush = physical_with(100., "chance", &daze);
    let run = |b| eval_build(b, &[MainHandAvgHit, StunBuildup]);
    let r = checked(run(crush.clone()));
    approx(r.metrics[&MainHandAvgHit], 100.);
    approx(r.metrics[&StunBuildup], 100.);
    approx(r.skill_use["daze_on_hit_pct"], 30.);
    approx(r.skill_use["daze_duration_seconds"], 10.);
    assert!(!r.skill_use.contains_key("archon_duration_seconds"));
    approx(r.skill_use["crush_on_hit_pct"], 100.);
    crush
        .scenario
        .conditions
        .extend([C::EnemyDazed, C::EnemyCrushed]);
    for (armour, damage) in [(0., 115.), (1500., 55.), (19000., 20.)] {
        crush.scenario.enemy_armour = Some(armour);
        let r = run(crush.clone());
        approx(r.metrics[&MainHandAvgHit], damage);
        approx(r.metrics[&StunBuildup], 160.);
    }
    let mut b = physical_with(100., "debuffs", &stats);
    b.level = 81;
    b.scenario.enemy_evasion = Some(1200.);
    let run = |b: &BuildSpec| eval_build(b.clone(), &[MainHandAvgHit, ManaOnKill, MaxRage]);
    let first = checked(run(&b));
    approx(first.metrics[&MainHandAvgHit], 71.);
    approx(first.metrics[&ManaOnKill], 0.);
    approx(first.skill_use["abyssal_wasting_regen_reduction_pct"], 60.);
    activate(&mut b, C::CriticalKill);
    b.scenario.enemy_distance = Some(40.);
    let compare = |b: &BuildSpec, ranged, unpenalised| {
        let r = checked(run(b));
        approx(r.metrics[&MainHandAvgHit], ranged);
        let mut free = b.clone();
        add_stat(
            &mut free,
            "range",
            "deadeye_accuracy_unaffected_by_range",
            1.,
        );
        assert_hit(free, unpenalised);
        r
    };
    for (time, hit, ranged, regen) in [
        (0., 85.8, 75.9, 0.),
        (4., 78., 69., 0.),
        (6., 71., 62., 25.),
    ] {
        for v in [
            V::SecondsSinceHitOnTarget,
            V::SecondsSinceImmobilisingTarget,
            V::SecondsSinceGlorySkill,
        ] {
            set_var(&mut b, v, time);
        }
        let r = compare(&b, ranged, hit);
        approx(r.metrics[&ManaOnKill], 10.);
        approx(r.metrics[&MaxRage], 45.);
        approx(r.skill_use["enemy_life_regen_mult"], regen);
    }
    b.scenario.enemy_distance = Some(41.);
    assert!(!run(&b).skill_use.contains_key("enemy_life_regen_mult"));
    for (t, hit, ranged) in [(4.79, 78., 69.), (4.8, 71., 62.)] {
        set_var(&mut b, V::SecondsSinceBlindingTarget, t);
        compare(&b, ranged, hit);
    }
}

#[test]
fn melee_hit_bonuses_and_charge_effects_use_their_own_windows() {
    use {ConditionKey as C, ScenarioVar as V};
    // The projectile and fork lines say eight seconds despite their "recently" IDs.
    let timed = [
        ("damage_+%_if_consumed_frenzy_charge_in_last_6_seconds", 10.),
        ("armour_+%_if_hit_enemy_with_melee_attack_recently", 25.),
        (
            "projectile_damage_+%_if_youve_dealt_melee_hit_recently",
            30.,
        ),
        (
            "projectiles_fork_chance_%_if_youve_dealt_melee_hit_recently",
            25.,
        ),
    ];
    let mut shot = physical_with(100., "windows", &timed);
    shot.base_armour = 100.;
    shot.active_skill_types.push("Projectile".into());
    shot.scenario.projectile = Some(Default::default());
    shot.scenario.conditions = [C::MeleeHitEnemyRecently, C::ConsumedFrenzyChargeRecently].into();
    for (age, hit, armour, fork) in [
        (None, 140., 125., Some(25.)),
        (Some(4.), 140., 100., Some(25.)),
        (Some(6.), 130., 100., Some(25.)),
        (Some(8.), 100., 100., None),
    ] {
        let mut shot = shot.clone();
        if let Some(t) = age {
            for event in [V::SecondsSinceFrenzyChargeConsumed, V::SecondsSinceMeleeHit] {
                set_var(&mut shot, event, t);
            }
        }
        let r = assert_values(shot, [(MainHandAvgHit, hit), (Armour, armour)]);
        assert_eq!(r.skill_use.get("fork_chance_pct").copied(), fork);
    }
}

#[test]
fn outgoing_critical_hits_and_incoming_hit_clocks_are_independent() {
    use ScenarioVar::{SecondsSinceCrit, SecondsSinceHitTaken};
    let mut b = passive_build(
        "evasion",
        &[
            ("evasion_rating_+%_if_you_have_hit_an_enemy_recently", 60.),
            ("double_evasion_rating_if_you_havent_been_hit_recently", 1.),
        ],
    );
    b.base_evasion = 100.;
    let idle = assert_values(b.clone(), [(Evasion, 100.)]);
    assert!(idle.relevant_vars.contains(&SecondsSinceHitTaken));
    activate(&mut b, ConditionKey::CritRecently);
    let dealt = assert_values(b.clone(), [(Evasion, 160.)]);
    assert!(
        dealt
            .derived_conditions
            .contains(&ConditionKey::HitEnemyRecently)
    );
    for (outgoing, incoming, expected) in [(3.99, 4., 320.), (4., 4., 200.), (4., 3.99, 100.)] {
        set_var(&mut b, SecondsSinceCrit, outgoing);
        set_var(&mut b, SecondsSinceHitTaken, incoming);
        assert_values(b.clone(), [(Evasion, expected)]);
    }
}

#[test]
fn negative_recent_event_conditions_require_explicit_proof_or_expired_clock() {
    use ConditionKey as C;
    use ScenarioVar::{SecondsSinceCrit, SecondsSinceSupportedCrit};

    let base = BuildSpec {
        spell_base: Some(spell(&[DamageType::Fire], 100.)),
        base_evasion: 100.,
        packets: vec![passive_pkt(
            "neg_recent",
            &[
                (
                    "critical_strike_multiplier_+_if_have_not_dealt_critical_strike_recently",
                    40.,
                ),
                ("spell_area_of_effect_+%_if_not_cast_spell_recently", 30.),
                ("evasion_rating_+%_if_not_dodge_rolled_recently", 50.),
            ],
        )],
        ..Default::default()
    };

    // Absent state must not grant any negative recent-event bonus, while surfacing relevant inputs.
    let absent = assert_values(
        base.clone(),
        [(CritMult, 2.0), (AreaOfEffect, 100.), (Evasion, 100.)],
    );
    for cond in [
        C::NotCritRecently,
        C::NotCastSpellRecently,
        C::NotDodgeRolledRecently,
    ] {
        assert!(
            absent.relevant_conditions.contains(&cond),
            "missing {cond:?}"
        );
    }
    assert!(absent.relevant_vars.contains(&SecondsSinceCrit));

    // Compact state matrix: explicit false (Not*), explicit true (positive), conflict (positive wins).
    for (conds, crit, aoe, evasion) in [
        (&[C::NotCritRecently][..], 2.4, 100., 100.),
        (&[C::CritRecently][..], 2.0, 100., 100.),
        (&[C::NotCritRecently, C::CritRecently][..], 2.0, 100., 100.),
        (&[C::NotCastSpellRecently][..], 2.0, 130., 100.),
        (&[C::CastSpellRecently][..], 2.0, 100., 100.),
        (
            &[C::NotCastSpellRecently, C::CastSpellRecently][..],
            2.0,
            100.,
            100.,
        ),
        (&[C::NotDodgeRolledRecently][..], 2.0, 100., 150.),
        (
            &[C::NotDodgeRolledRecently, C::DodgeRolling][..],
            2.0,
            100.,
            150.,
        ),
        (&[C::DodgeRolledRecently][..], 2.0, 100., 100.),
        (
            &[C::NotDodgeRolledRecently, C::DodgeRolledRecently][..],
            2.0,
            100.,
            100.,
        ),
    ] {
        let mut b = base.clone();
        b.scenario.conditions.extend(conds.iter().copied());
        assert_values(
            b,
            [(CritMult, crit), (AreaOfEffect, aoe), (Evasion, evasion)],
        );
    }

    // Timer boundary & conflicts for SecondsSinceCrit / SecondsSinceSupportedCrit.
    for (explicit_neg, vars, expected_crit) in [
        (false, &[(SecondsSinceCrit, 3.99)][..], 2.0),
        (false, &[(SecondsSinceCrit, 4.0)][..], 2.4),
        (false, &[(SecondsSinceCrit, -1.0)][..], 2.0),
        (false, &[(SecondsSinceCrit, f64::NAN)][..], 2.0),
        (false, &[(SecondsSinceCrit, f64::INFINITY)][..], 2.0),
        (true, &[(SecondsSinceCrit, 3.99)][..], 2.0),
        (true, &[(SecondsSinceCrit, 4.0)][..], 2.4),
        (true, &[(SecondsSinceSupportedCrit, 2.0)][..], 2.0),
        (
            false,
            &[(SecondsSinceCrit, 5.0), (SecondsSinceSupportedCrit, 2.0)][..],
            2.0,
        ),
        (false, &[(SecondsSinceSupportedCrit, 5.0)][..], 2.0),
    ] {
        let mut b = with_condition(&base, C::NotCritRecently, explicit_neg);
        for &(var, val) in vars {
            set_var(&mut b, var, val);
        }
        assert_values(b, [(CritMult, expected_crit)]);
    }
}

#[test]
fn explicit_clocks_override_recent_flags_without_merging_distinct_events() {
    use {ConditionKey as C, ScenarioVar as V};
    let bonuses = [
        (SKILL_PHYS_TO_FIRE, 100.),
        ("damage_+%_if_have_crit_in_past_8_seconds", 10.),
        ("damage_+%_if_used_life_flask_in_past_8_seconds", 20.),
        ("attack_speed_+%_if_have_crit_recently", 15.),
        (
            "life_regeneration_rate_per_minute_%_if_used_life_flask_in_past_10_seconds",
            60.,
        ),
        ("elemental_damage_+%_if_enemy_shocked_recently", 40.),
        ("damage_+%_vs_heavy_stunned_enemies", 50.),
        (
            "evasion_rating_+%_if_energy_shield_recharge_started_in_past_2_seconds",
            20.,
        ),
        ("evasion_rating_+%_while_you_have_energy_shield", 10.),
    ];
    let mut b = physical_with(100., "windows", &bonuses);
    b.base_es = 100.;
    b.base_evasion = 100.;
    b.scenario.conditions = [
        C::CritRecently,
        C::UsedLifeFlaskRecently,
        C::EnemyDazed,
        C::EnemyImmobilised,
        C::EnemyIgnited,
    ]
    .into();
    set_var(&mut b, V::EnemyElementalAilments, 1.);
    for (t, hit, aps, regen) in [
        (0., 130., 1.15, 0.01),
        (4., 130., 1., 0.01),
        (8., 100., 1., 0.01),
        (10., 100., 1., 0.),
    ] {
        for v in [V::SecondsSinceCrit, V::SecondsSinceLifeFlaskUse] {
            set_var(&mut b, v, t);
        }
        let metrics = [MainHandAvgHit, MainHandAps, LifeRegen, MaxLife];
        let m = complete_metrics(eval_build(b.clone(), &metrics));
        approx(m[&MainHandAvgHit], hit);
        approx(m[&MainHandAps], aps);
        approx(m[&LifeRegen] / m[&MaxLife], regen);
    }
    activate(&mut b, C::NotHitRecently);
    let mut evasion = |age, missing| {
        set_var(&mut b, V::MissingEnergyShieldPct, missing);
        set_var(&mut b, V::SecondsSinceEsRechargeStart, age);
        eval_build(b.clone(), &[Evasion]).metrics[&Evasion]
    };
    let base = evasion(2., 100.);
    approx(evasion(2., 0.) - base, 10.);
    approx(evasion(1.99, 0.) - base, 30.);
    b.scenario.conditions = [C::EnemyHeavyStunned, C::ShockedEnemyRecently].into();
    approx(
        eval_build(b, &[MainHandAvgHit]).metrics[&MainHandAvgHit],
        190.,
    );
}

#[test]
fn maximum_rage_resets_the_pool_independently_of_the_charge_preview() {
    let rage_mods = [
        ("maximum_rage", -8.),
        ("skill_speed_+%_while_at_maximum_rage", 25.),
        ("stun_threshold_+%_per_rage", 1.),
        ("base_gain_x_rage_on_hit", 4.),
        ("gain_max_rage_on_rage_gain_from_hit_%_chance", 50.),
    ];
    let mut b = physical_with(100., "rage", &rage_mods);
    let grant = "gain_1_random_charge_on_reaching_maximum_rage_no_more_than_once_every_X_ms";
    let drain = "lose_all_rage_on_reaching_maximum_rage";
    b.packets.push(item_pkt(
        "grant",
        SlotKind::Armour,
        &[(grant, 4000., false)],
    ));
    let run = |b: &BuildSpec| {
        let report = checked(eval_build(
            b.clone(),
            &[MainHandAvgHit, MainHandAps, StunThreshold, MaxRage],
        ));
        approx(report.metrics[&MaxRage], 22.);
        approx(report.skill_use["rage_charge_cooldown_seconds"], 4.);
        report
    };
    activate(&mut b, ConditionKey::AtMaxRage);
    let keep = run(&b);
    approx(keep.metrics[&MainHandAvgHit], 122.);
    approx(keep.metrics[&MainHandAps], 1.25);
    b.packets
        .push(item_pkt("loss", SlotKind::Armour, &[(drain, 1., false)]));
    let reset = run(&b);
    approx(reset.metrics[&MainHandAvgHit], 100.);
    approx(reset.skill_use["rage_lost_at_max"], 22.);
    approx(reset.skill_use["random_charges_per_max_rage"], 1.);
    assert!(!reset.skill_use.contains_key("random_charges_from_rage"));
    for (rage, left) in [(0., 0.), (21., 21.), (22., 0.), (31., 0.)] {
        set_var(&mut b, Rage, rage);
        let r = run(&b);
        approx(r.metrics[&MainHandAvgHit], 100. + left);
        approx(r.metrics[&MainHandAps], 1.);
        approx(r.metrics[&StunThreshold], 1000. + 10. * left);
        approx(r.skill_use["random_charges_per_max_rage"], 1.);
        approx(
            r.skill_use["expected_rage_after_hit"],
            if left == 0. { 2. } else { 0. },
        );
    }
    add_stat(&mut b, "recipient", "keystone_conduit", 1.);
    approx(run(&b).skill_use["ally_random_charges_per_max_rage"], 0.);
    activate(&mut b, ConditionKey::HasAllyInPresence);
    approx(run(&b).skill_use["ally_random_charges_per_max_rage"], 1.);
}

#[test]
fn charge_scaling_preserves_the_base_operation_and_precedes_the_expiry_check() {
    use ScenarioVar::{EnduranceCharges, PowerCharges, SecondsSinceHitTaken};
    let per_charge = [
        ("damage_+%_per_power_charge", 5.),
        ("damage_taken_goes_to_mana_%", 7.),
        ("damage_taken_goes_to_mana_%_per_power_charge", 10.),
        (
            "unique_gain_onslaught_when_hit_duration_ms_per_endurance_charge",
            1000.,
        ),
    ];
    let mut b = physical_with(100., "charges", &per_charge);
    b.scenario.incoming_chaos_hit = 100.;
    for (n, age, aps) in [(0., 0., 1.), (1., 1., 1.), (2., 1.99, 1.2), (2., 2., 1.)] {
        b.scenario.vars.extend([
            (PowerCharges, n),
            (EnduranceCharges, n),
            (SecondsSinceHitTaken, age),
        ]);
        let expected = [
            (MainHandAvgHit, 100. + n * 5.),
            (MainHandAps, aps),
            (ManaRecoup, 7.),
            (ChaosLifeTaken, 100. - n * 10.),
        ];
        assert_values(b.clone(), expected);
    }
}

#[test]
fn charge_generation_is_per_minute_and_spatial_modifiers_are_independent() {
    let flask_mods = [
        ("generate_x_charges_for_any_flask_per_minute", 60.0),
        ("generate_x_charges_for_life_flasks_per_minute", 20.0),
        ("generate_x_charges_for_charms_per_minute", 40.0),
        ("life_flask_charges_gained_+%", 25.0),
        ("charm_charges_gained_+%", 50.0),
        ("charm_duration_+%", 40.0),
        ("charm_possesed_by_stag_spirit_for_x_seconds_when_used", 5.0),
        ("presence_area_+%", 40.0),
        ("remnant_pickup_range_+%", 20.0),
        ("dodge_roll_base_travel_distance", 5.0),
        ("gain_x_rage_when_hit", 3.),
        ("base_gain_x_rage_on_hit", 2.),
        ("gain_X_rage_on_ignite_hit", 4.),
        ("ceaseless_rage_base_rage_regeneration_per_minute", 90.),
        ("body_armour_implicit_gain_power_charge_every_x_ms", 10000.),
        ("body_armour_implicit_gain_power_charge_every_x_ms", 5000.),
    ];
    let utility = passive_build("utility", &flask_mods);
    let expected = [
        (RageOnHit, 2.),
        (FlaskChargesPerMin, 60.0),
        (LifeFlaskChargesPerMin, 100.0),
        (ManaFlaskChargesPerMin, 60.0),
        (CharmChargesPerMin, 60.0),
        (CharmSpiritDuration, 7.0),
        (PresenceAreaMult, 140.0),
        (RemnantPickupRangeMult, 120.0),
        (DodgeRollDistanceBonus, 5.0),
    ];
    let r = assert_values(utility, expected);
    for (key, value) in [
        ("rage_when_hit", 3.),
        ("rage_on_ignite", 4.),
        ("rage_per_second", 1.5),
        ("power_charges_per_minute", 18.),
    ] {
        approx(r.skill_use[key], value);
    }
}

#[test]
fn incoming_damage_shifts_each_original_type_once_before_mitigation() {
    let shift = [
        ("physical_damage_taken_%_as_fire", 100.),
        ("base_fire_damage_resistance_%", 75.),
    ];
    let mut b = passive_build("shift", &shift);
    assert_values(b.clone(), [(PhysMaxHit, 4000.)]);
    let overlap = [
        ("all_damage_taken_%_as_fire_damage", 20.),
        ("cold_and_lightning_hit_and_dot_damage_%_taken_as_fire", 20.),
        ("base_fire_hit_damage_taken_%_as_physical", 50.),
    ];
    add_passives(&mut b, "overlap", &overlap);
    // 120% of physical is taken as fire. Only the original fire shifts back.
    b.scenario.enemy_hit_damage = Some([100.; 5]);
    let expected = [
        (PhysMaxHit, 1000. / 0.30),
        (FireMaxHit, 1000. / 0.625),
        (ColdMaxHit, 1000. / 0.70),
        (LightningMaxHit, 1000. / 0.70),
        (ChaosMaxHit, 1000. / 0.85),
        (Ehp, 5000. / 3.175),
    ];
    assert_values(b.clone(), expected);
    let conditional = "physical_damage_taken_%_as_fire_while_affected_by_purity_of_fire";
    add_stat(&mut b, "aura", conditional, 20.);
    let r = eval_build(b, &[PhysMaxHit]);
    assert_rejected(&r, |u| u.stat_id == conditional);
    approx(r.metrics[&PhysMaxHit], 1000. / 0.30);
}

#[test]
fn conditional_shifts_require_the_body_armour_or_raised_shield() {
    let armour_mods = [
        ("base_strength", 100.),
        ("body_armour_grants_x_strength_+%", 20.),
        ("body_armour_grants_x_maximum_life_+%", 15.),
        (
            "body_armour_grants_x_life_regeneration_rate_per_minute_%",
            180.,
        ),
        ("body_armour_grants_x_base_cold_damage_resistance_%", 30.),
        ("body_armour_grants_x_physical_damage_taken_%_as_fire", 20.),
        (
            "physical_hit_and_dot_damage_%_taken_as_lightning_while_active_blocking",
            50.,
        ),
        ("base_fire_damage_resistance_%", 75.),
        ("base_lightning_damage_resistance_%", 50.),
    ];
    let mut b = passive_build("conditional", &armour_mods);
    for (slot, life, regen, res, taken) in [
        ("/Helmets/test", 1200., 0., 0., 1.),
        ("/BodyArmours/test", 1426., 42.78, 30., 0.85),
    ] {
        b.item_armour_overrides = vec![armour_override(SlotKind::Armour, slot, 0., 0.)];
        let expected = [
            (MaxLife, life),
            (LifeRegen, regen),
            (ColdRes, res),
            (PhysMaxHit, life / taken),
        ];
        assert_values(b.clone(), expected);
    }
    activate(&mut b, ConditionKey::RaisingShield);
    assert_values(b, [(PhysMaxHit, 1426. / 0.60)]);
}

#[test]
fn observed_random_gain_applies_one_element_and_respects_avatar_of_fire() {
    let gain = "non_skill_base_all_damage_%_to_gain_as_random_element";
    let mut b = physical_with(100., "random", &[(gain, 30.)]);
    let var = ScenarioVar::RandomGainElement;
    for unknown in [None, Some(0.), Some(1.5), Some(4.)] {
        let mut input = b.clone();
        if let Some(value) = unknown {
            set_var(&mut input, var, value);
        }
        let r = eval_build(input, &[MainHandAvgHit]);
        assert_rejected_stat(&r, "in_game_random_effect", gain);
        assert_eq!(r.scenario_sources[&var], pobr_core::ScenarioSource::Missing);
        approx(r.metrics[&MainHandAvgHit], 100.);
    }
    b.scenario.enemy_resists = [0., 0., 50., 75., 0.];
    for (element, hit, avatar) in [(1., 130., 105.), (2., 115., 75.), (3., 107.5, 75.)] {
        set_var(&mut b, var, element);
        let r = assert_values(b.clone(), [(MainHandAvgHit, hit)]);
        assert_eq!(
            r.scenario_sources[&var],
            pobr_core::ScenarioSource::Explicit
        );
        let mut fire = b.clone();
        add_stat(&mut fire, "avatar", "keystone_avatar_of_fire", 1.);
        assert_hit(fire, avatar);
    }
}

#[test]
fn random_damage_types_never_become_three_simultaneous_damage_types() {
    let gain = "non_skill_base_all_damage_%_to_gain_as_random_element_per_socketed_rune";
    let taken = "physical_damage_from_hits_%_taken_as_random_element";
    let rune_mods = [
        (gain, 30.),
        (taken, 30.),
        ("resist_all_elements_%_per_socketed_rune", 10.),
        (
            "non_skill_base_all_damage_%_to_gain_as_cold_fire_lightning",
            10.,
        ),
    ];
    let mut b = physical_with(100., "runes", &rune_mods);
    for runes in [1., 2.] {
        set_var(&mut b, ScenarioVar::SocketedRunes, runes);
        let r = eval_build(b.clone(), &[MainHandAvgHit, PhysMaxHit, FireRes]);
        for id in [gain, taken] {
            assert_rejected_stat(&r, "in_game_random_effect", id);
        }
        approx(r.metrics[&MainHandAvgHit], 130.);
        approx(r.metrics[&PhysMaxHit], 1000.);
        approx(r.metrics[&FireRes], 10. * runes);
    }
}

#[test]
fn live_outcomes_never_grant_bonuses_or_hide_the_other_rolls() {
    use pobr_core::{Arrow::*, ProjectilePath};
    let belt = "gain_rare_monster_mods_on_kill_ms";
    let quiver = "each_arrow_fired_gains_random_perdandus_prefix";
    let deferred = [
        "supported_skill_triggers_living_lightning_on_dealing_lightning_damage",
        "consume_armour_break_to_trigger_battershout_explosion",
        "evasion_rating_+_per_50_lightning_damage_taken_from_enemy_hits_recently",
        "dummy_display_blueflame_frostflame_trigger",
        "skill_echoes_per_seal_broken",
        "base_maximum_seals_for_skill",
        "support_spell_rapid_fire_repeat_use_damage_+%_final",
    ];
    let mut b = physical(100.);
    b.active_skill_types = ["Attack", "Bow", "Projectile"].map(String::from).into();
    b.scenario.apply_crit_average = true;
    b.weapons[0].base_crit_pct = 20.;
    b.packets = vec![
        jewellery("belt", &[(belt, 1.), ("damage_+%", 25.)]),
        item_pkt("quiver", SlotKind::Quiver, &[(quiver, 1., false)]),
        passive_pkt("events", &deferred.map(|stat| (stat, 1.))),
    ];
    // A monster nearby now gives no elapsed time or number of previous hits.
    set_var(&mut b, ScenarioVar::NearbyRareOrUniqueEnemies, 1.);
    // Existing saves can still contain explicit rolls. They cannot resolve a random effect.
    for arrow in [
        None,
        Some(Diamond),
        Some(Crescendo),
        Some(Blunt),
        Some(Reversing),
        Some(Splinter),
        Some(Covetous),
    ] {
        b.scenario.projectile = arrow.map(|a| ProjectilePath {
            arrow: Some(a),
            ..Default::default()
        });
        let metrics = [CombinedDps, CombinedAps, ProjectileChains, StunBuildup];
        let r = pack_eval(b.clone(), &metrics);
        assert_eq!(r.coverage_gate.modeled_slots, 1);
        assert!(r.coverage_gate.unsupported.is_empty());
        assert_eq!(r.coverage_gate.excluded.len(), deferred.len() + 2);
        for id in [belt, quiver] {
            assert_rejected_stat(&r, "in_game_random_effect", id);
        }
        for id in deferred {
            assert_rejected_stat(&r, "complex_mechanic", id);
        }
        approx(r.metrics[&CombinedDps], 150.);
        approx(r.metrics[&CombinedAps], 1.);
        approx(r.metrics[&ProjectileChains], 0.);
        approx(r.metrics[&StunBuildup], 100.);
        for key in [
            "pierce_chance_pct",
            "split_targets",
            "kill_item_rarity_increase_pct",
            "projectile_returns",
        ] {
            assert!(!r.skill_use.contains_key(key));
        }
        b.scenario.stolen_mods = Some(vec![
            ("PlayerMonsterDamageGainedAsFire1".into(), 59.99),
            ("PlayerMonsterIncreasedSpeed1".into(), 0.),
        ]);
    }
}

#[test]
fn live_grants_and_rewinds_keep_their_source_and_independent_stats() {
    let (source, rewind) = ("CadigansMasterworkPlayer", "TemporalRiftPlayer");
    let mut b = physical(100.);
    b.active_buffs = [source, rewind].map(level_20).into();
    let r = pack_eval(b, &[MainHandAvgHit]);
    approx(r.metrics[&MainHandAvgHit], 100.);
    approx(r.buff_stats[rewind]["interval_seconds"], 5.1);
    assert_eq!(r.coverage_gate.no_combat_slots, 3);
    assert!(r.coverage_gate.unsupported.is_empty());
    let issues = &r.coverage_gate.excluded;
    assert_eq!(issues.len(), 5);
    for (skill, reason, count) in [
        (source, "in_game_random_effect", 3),
        (rewind, "complex_mechanic", 2),
    ] {
        assert_eq!(
            issues
                .iter()
                .filter(|u| u.instance_id.0.contains(skill) && u.reason == reason)
                .count(),
            count
        );
    }

    // `CoverageGate::excluded` keeps `complete == false`, counts newly added excluded items in
    // `added_since` / `eval_batch`, and deserializes legacy JSON without `excluded`.
    let base_sess = pobr_core::Session::open(physical(100.)).unwrap();
    let batch = base_sess
        .eval_batch(
            &[
                vec![pobr_core::BuildPatch::AddPacket {
                    packet: passive_pkt("hh", &[("gain_rare_monster_mods_on_kill_ms", 60000.)]),
                }],
                vec![pobr_core::BuildPatch::AddPacket {
                    packet: passive_pkt(
                        "timeless",
                        &[("local_unique_jewel_alternate_tree_seed", 42.)],
                    ),
                }],
                vec![pobr_core::BuildPatch::AddPacket {
                    packet: passive_pkt("gap", &[("unmapped_custom_stat_xyz", 1.)]),
                }],
            ],
            &[MainHandAvgHit],
        )
        .unwrap();
    assert_eq!(batch.complete, [false, false, false]);
    assert_eq!(batch.unsupported_counts, [0, 0, 1]);
    assert_eq!(batch.excluded_counts, [1, 1, 0]);
    assert_eq!(batch.added_unsupported_counts, [1, 1, 1]);
    let legacy_gate: pobr_core::CoverageGate = serde_json::from_str(
        r#"{"modeled_slots":1,"no_combat_slots":0,"unsupported":[],"ambiguous":[]}"#,
    )
    .unwrap();
    assert!(legacy_gate.excluded.is_empty());
    assert!(legacy_gate.inactive.is_empty());
    assert!(legacy_gate.is_complete());
}

#[test]
fn opening_blows_dual_wield_local_stun_and_impale_follow_each_weapon_and_condition() {
    use ConditionKey::{EnemyFrozen, EnemyFullLife};
    let mut b = BuildSpec {
        weapons: vec![
            main_hand(100., 1., 20.),
            WeaponSpec {
                slot: WeaponOff,
                ..main_hand(100., 1., 20.)
            },
        ],
        ..Default::default()
    };
    b.scenario.apply_crit_average = true;
    add_passives(
        &mut b,
        "opening",
        &[
            ("opening_strike_critical_strike_chance_+%", 50.),
            ("opening_strike_critical_damage_bonus_+", 40.),
            ("opening_blows_crush_targets", 1.),
            ("hit_damage_stun_multiplier_+%", 30.),
        ],
    );
    b.packets.push(local_roll(
        "mh_freeze",
        WeaponMain,
        "local_always_freeze_on_opening_strike",
        1.,
    ));
    b.packets.push(local_roll(
        "mh_stun",
        WeaponMain,
        "local_hit_damage_stun_multiplier_+%",
        50.,
    ));
    b.packets.push(local_roll(
        "oh_stun",
        WeaponOff,
        "local_hit_damage_stun_multiplier_+%",
        20.,
    ));

    // Ineligible when EnemyFullLife is inactive: 20% crit * +100% bonus => 120.0 avg hit;
    // dual-wield local stun buildup settles per hand (180 main, 150 off => 165 mean) with zero unexecuted_mod_key.
    let closed = checked(eval_build(
        b.clone(),
        &[
            MainHandAvgHit,
            OffHandAvgHit,
            CritChance,
            CritMult,
            StunBuildup,
        ],
    ));
    approx(closed.metrics[&CritChance], 0.20);
    approx(closed.metrics[&CritMult], 2.0);
    approx(closed.metrics[&MainHandAvgHit], 120.);
    approx(closed.metrics[&OffHandAvgHit], 120.);
    approx(closed.metrics[&StunBuildup], 165.);
    approx(closed.skill_use["stun_buildup_mult"], 180.);
    approx(closed.skill_use["off_hand_stun_buildup_mult"], 150.);
    assert!(!closed.skill_use.contains_key("crush_on_hit_pct"));
    assert!(!closed.skill_use.contains_key("freeze_on_hit_pct"));

    // Active Opening Blow: 30% crit * +140% bonus => 100 * (1 + 0.30 * 1.40) = 142.0;
    // Crush applies globally while local guaranteed freeze applies only to main hand.
    let open = checked(eval_build(
        with_condition(&b, EnemyFullLife, true),
        &[MainHandAvgHit, CritChance, CritMult, StunBuildup],
    ));
    approx(open.metrics[&CritChance], 0.30);
    approx(open.metrics[&CritMult], 2.40);
    approx(open.metrics[&MainHandAvgHit], 142.);
    approx(open.metrics[&StunBuildup], 165.);
    approx(open.skill_use["crush_on_hit_pct"], 100.);
    approx(open.skill_use["crush_duration_seconds"], 4.);
    approx(open.skill_use["freeze_on_hit_pct"], 100.);
    assert!(!open.skill_use.contains_key("off_hand_freeze_on_hit_pct"));

    // Spell while holding weapons never inherits local weapon stun buildup.
    let mut caster = b.clone();
    caster.spell_base = Some(spell(&[DamageType::Physical], 100.));
    let spell_rep = checked(eval_build(caster, &[StunBuildup]));
    approx(spell_rep.metrics[&StunBuildup], 130.);

    // Local stun modifier on an unequipped off-hand still fails closed.
    let mut missing_oh = b.clone();
    missing_oh.weapons.truncate(1);
    assert_rejected_stat(
        &eval_build(missing_oh, &[StunBuildup]),
        "unexecuted_mod_key",
        "local_hit_damage_stun_multiplier_+%",
    );

    // Crushing Blow requires multi-hit Heavy Stun meter history and stays honestly gated.
    let mut cb = physical(100.);
    add_stat(&mut cb, "cb", "crushing_blow", 1.);
    assert_rejected_stat(
        &eval_build(cb, &[CombinedDps]),
        "complex_mechanic",
        "crushing_blow",
    );

    // Impale: 30% of pre-mitigation eligible hit damage * ImpaleMagnitude; does not inflate CombinedDps.
    let mut imp = BuildSpec {
        weapons: vec![
            main_hand(100., 1., 0.),
            WeaponSpec {
                slot: WeaponOff,
                ..main_hand(100., 1., 0.)
            },
        ],
        ..Default::default()
    };
    imp.scenario.enemy_armour = Some(10_000.);
    add_passives(
        &mut imp,
        "imp",
        &[
            ("inflict_impale_X_times_on_hit", 1.),
            ("impale_magnitude_+%", 20.),
            ("spell_impale_magnitude_+%", 40.),
            ("non_skill_base_physical_damage_%_to_gain_as_cold", 50.),
        ],
    );
    imp.packets.push(local_roll(
        "mh_imp",
        WeaponMain,
        "local_hits_with_this_weapon_inflict_X_impales_against_frozen_enemies",
        2.,
    ));
    let base_imp = checked(eval_build(imp.clone(), &[MainHandAvgHit, CombinedDps]));
    approx(base_imp.skill_use["impale_magnitude_mult"], 120.);
    approx(base_imp.skill_use["impales_on_hit"], 1.);
    approx(base_imp.skill_use["off_hand_impales_on_hit"], 1.);
    // Pre-mitigation phys is 100 (despite 10k enemy armour): 100 * 0.30 * 1.20 = 36.0; spell_impale_magnitude_+% is ineligible.
    approx(base_imp.skill_use["impale_damage_per_stack"], 36.);
    approx(
        base_imp.metrics[&CombinedDps],
        base_imp.metrics[&MainHandAvgHit],
    );

    add_stat(&mut imp, "cold_imp", "base_cold_damage_can_impale", 1.);
    activate(&mut imp, EnemyFrozen);
    let frozen_imp = checked(eval_build(imp, &[CombinedDps]));
    approx(frozen_imp.skill_use["impales_on_hit"], 3.);
    approx(frozen_imp.skill_use["off_hand_impales_on_hit"], 1.);
    // (100 phys + 50 cold) * 0.30 * 1.20 = 54.0.
    approx(frozen_imp.skill_use["impale_damage_per_stack"], 54.);

    let spell_imp = checked(eval_build(
        BuildSpec {
            spell_base: Some(spell(&[DamageType::Physical], 100.)),
            packets: vec![passive_pkt(
                "sp_imp",
                &[
                    ("inflict_impale_X_times_on_hit", 1.),
                    ("impale_magnitude_+%", 20.),
                    ("spell_impale_magnitude_+%", 40.),
                ],
            )],
            ..Default::default()
        },
        &[CombinedDps],
    ));
    approx(spell_imp.skill_use["impale_magnitude_mult"], 160.);
    approx(spell_imp.skill_use["impale_damage_per_stack"], 48.);

    // Trap and Totem hits compute Impale while still excluding player leech and local weapon procs.
    for proxy_type in ["Trap", "Totem"] {
        let mut proxy_imp = physical_with(
            100.,
            "proxy_imp",
            &[
                ("inflict_impale_X_times_on_hit", 2.),
                ("impale_magnitude_+%", 50.),
                (
                    "base_life_leech_from_physical_attack_damage_permyriad",
                    500.,
                ),
            ],
        );
        proxy_imp.active_skill_types = ["Attack", proxy_type].map(String::from).into();
        proxy_imp.packets.push(local_roll(
            "mh_imp_local",
            WeaponMain,
            "local_hits_with_this_weapon_inflict_X_impales_against_frozen_enemies",
            2.,
        ));
        activate(&mut proxy_imp, EnemyFrozen);
        let r_proxy = checked(eval_build(proxy_imp, &[MainHandAvgHit]));
        approx(r_proxy.skill_use["impales_on_hit"], 2.);
        approx(r_proxy.skill_use["impale_damage_per_stack"], 45.);
        assert!(!r_proxy.skill_use.contains_key("unresisted_life_leech"));
    }
    let mut cluster = skill("ClusterTrapPlayer", 20);
    cluster.weapons = vec![main_hand(100., 1., 0.)];
    set_var(&mut cluster, ScenarioVar::TriggerRate, 1.);
    let r_cluster = pack_eval(cluster, &[MainHandAvgHit]);
    approx(r_cluster.skill_use["impales_on_hit"], 3.);
    approx(r_cluster.skill_use["impale_magnitude_mult"], 300.);
    approx(
        r_cluster.skill_use["impale_damage_per_stack"],
        r_cluster.metrics[&MainHandAvgHit] * 0.90,
    );
}

#[test]
fn temporalis_cooldown_floor_druidic_rage_ward_break_and_conditional_offence() {
    use ConditionKey::*;
    use pobr_core::ProjectilePath;

    // Temporalis (`unique_cooldown_modifier_ms`): non-cooldown skill stays uncapped; cooldown skills floor at 100ms base.
    let mut no_cd = physical_with(
        100.,
        "temp",
        &[
            ("unique_cooldown_modifier_ms", -2000.),
            ("support_cooldown_reduction_cooldown_recovery_+%", 25.),
        ],
    );
    let r_nocd = checked(eval_build(no_cd.clone(), &[CombinedAps]));
    approx(r_nocd.metrics[&CombinedAps], 1.);
    assert!(!r_nocd.skill_use.contains_key("interval_seconds"));

    no_cd.skill_cooldown_ms = Some(3000.);
    let r_3s = checked(eval_build(no_cd.clone(), &[CombinedAps]));
    // (3000 - 2000)ms = 1.0s / 1.25 = 0.80s.
    approx(r_3s.skill_use["interval_seconds"], 0.80);

    no_cd.skill_cooldown_ms = Some(1500.);
    let r_floor = checked(eval_build(no_cd.clone(), &[CombinedAps]));
    // ((1500 - 2000).max(0) / 1000 / 1.25).max(min(1.5 / 1.25, 0.10)) = 0.10s (CDR cannot push below 100ms).
    approx(r_floor.skill_use["interval_seconds"], 0.10);

    // Sub-100ms base cooldowns stay below 100ms under negative flat modifiers, and positive flat modifiers add before CDR.
    no_cd.skill_cooldown_ms = Some(50.);
    let r_sub100 = checked(eval_build(no_cd, &[CombinedAps]));
    approx(r_sub100.skill_use["interval_seconds"], 0.04);

    let mut pos_cd = physical_with(
        100.,
        "pos_cd",
        &[
            ("unique_cooldown_modifier_ms", 500.),
            ("support_cooldown_reduction_cooldown_recovery_+%", 25.),
        ],
    );
    pos_cd.skill_cooldown_ms = Some(50.);
    let r_pos = checked(eval_build(pos_cd, &[CombinedAps]));
    approx(r_pos.skill_use["interval_seconds"], 0.44);

    // Primal Hunger (`keystone_druidic_rage`): 100% more MaxRage, 1 Rage/s per 4 Rage spent recently, 0 Rage damage effect.
    let mut rage = physical_with(
        100.,
        "primal",
        &[("maximum_rage", 10.), ("keystone_druidic_rage", 1.)],
    );
    set_var(&mut rage, Rage, 40.);
    set_var(&mut rage, ScenarioVar::RageSpentRecently, 15.);
    let r_rage = checked(eval_build(rage, &[MaxRage, MainHandAvgHit]));
    approx(r_rage.metrics[&MaxRage], 80.);
    approx(r_rage.metrics[&MainHandAvgHit], 100.);
    approx(r_rage.skill_use["rage_per_second"], 3.);

    // Break Armour % of Maximum Ward (uses max_ward even when MissingWardPct > 0; attack-only).
    let mut ward_break = physical_with(
        100.,
        "wb",
        &[
            ("base_maximum_ward", 500.),
            ("break_armour_on_attack_hit_%_of_max_ward", 30.),
        ],
    );
    set_var(&mut ward_break, ScenarioVar::MissingWardPct, 60.);
    let r_wb = checked(eval_build(ward_break.clone(), &[MaxWard]));
    approx(r_wb.metrics[&MaxWard], 500.);
    approx(r_wb.skill_use["armour_break_on_hit"], 150.);
    ward_break.spell_base = Some(spell(&[DamageType::Physical], 100.));
    let r_wb_spell = checked(eval_build(ward_break, &[MaxWard]));
    assert!(!r_wb_spell.skill_use.contains_key("armour_break_on_hit"));

    // Projectiles Pierce enemies with Fully Broken Armour.
    let mut pierce = physical_with(
        100.,
        "pierce_broken",
        &[("projectiles_pierce_enemies_with_fully_broken_armour", 100.)],
    );
    pierce.active_skill_types = ["Attack", "Projectile"].map(String::from).into();
    pierce.scenario.projectile = Some(ProjectilePath::default());
    let r_unbroken = checked(eval_build(pierce.clone(), &[MainHandAvgHit]));
    assert!(!r_unbroken.skill_use.contains_key("pierce_chance_pct"));
    activate(&mut pierce, EnemyArmourBroken);
    let r_broken = checked(eval_build(pierce, &[MainHandAvgHit]));
    approx(r_broken.skill_use["pierce_chance_pct"], 100.);

    // BASIC_QUARTERSTAFF has 10% base crit: 0.90 * 0.20 + 0.10 * 1.00 = 0.28; ineligible on Sword (0.20).
    let mut qstaff = weapon_without_implicits(BASIC_QUARTERSTAFF);
    qstaff.active_skill_types = ["Attack", "Area", "Melee"].map(String::from).into();
    add_passives(
        &mut qstaff,
        "kb",
        &[
            ("area_skill_knockback_chance_%", 20.),
            ("knockback_on_crit_with_quarterstaff", 1.),
        ],
    );
    assert_pack(qstaff.clone(), [(KnockbackChance, 0.28)]);
    qstaff.equipped_bases[0].1 =
        "Metadata/Items/Weapons/OneHandWeapons/OneHandSwords/FourOneHandSword10Endgame".into();
    assert_pack(qstaff, [(KnockbackChance, 0.20)]);

    // Storm, ground, undead, no-flask, spell-AoE, and beast-companion culling conditions.
    let mut storm_ground = BuildSpec {
        spell_base: Some(spell(
            &[DamageType::Fire, DamageType::Cold, DamageType::Lightning],
            100.,
        )),
        packets: vec![passive_pkt(
            "sg",
            &[
                ("enemies_in_your_storms_have_resist_all_elements_%", -20.),
                ("skill_speed_+%_while_in_storm_skills_you_use_yourself", 25.),
                ("enemies_in_chilled_ground_take_+%_fire_damage", 25.),
                ("enemies_in_ignited_ground_take_+%_cold_damage", 25.),
                (
                    "all_lightning_damage_to_enemies_on_shocked_ground_can_electrocute",
                    1.,
                ),
                ("spell_area_of_effect_+%_if_not_cast_spell_recently", 30.),
                ("damage_against_undead_+%", 30.),
            ],
        )],
        ..Default::default()
    };
    let r_sg0 = checked(eval_build(
        storm_ground.clone(),
        &[MainHandAvgHit, CombinedAps, AreaOfEffect],
    ));
    approx(r_sg0.metrics[&MainHandAvgHit], 300.);
    approx(r_sg0.metrics[&CombinedAps], 1.);
    approx(r_sg0.metrics[&AreaOfEffect], 100.);
    assert!(r_sg0.relevant_conditions.contains(&NotCastSpellRecently));
    assert!(!r_sg0.skill_use.contains_key("electrocute_buildup_hit"));

    activate(&mut storm_ground, NotCastSpellRecently);
    approx(
        checked(eval_build(storm_ground.clone(), &[AreaOfEffect])).metrics[&AreaOfEffect],
        130.,
    );

    for c in [
        EnemyInYourStorm,
        InYourStorm,
        EnemyOnChilledGround,
        EnemyOnShockedGround,
        CastSpellRecently,
        EnemyUndead,
    ] {
        activate(&mut storm_ground, c);
    }
    set_var(
        &mut storm_ground,
        ScenarioVar::SecondsSinceIgnitedGroundDropped,
        3.,
    );
    let r_sg1 = checked(eval_build(
        storm_ground,
        &[MainHandAvgHit, CombinedAps, AreaOfEffect],
    ));
    // Each 100 base * 1.30 (undead) = 130; -20% enemy elem res => * 1.20 = 156;
    // Fire & Cold each take +25% => 156 * 1.25 = 195; Lightning = 156 => total 195 + 195 + 156 = 546.
    approx(r_sg1.metrics[&MainHandAvgHit], 546.);
    approx(r_sg1.metrics[&CombinedAps], 1.25);
    approx(r_sg1.metrics[&AreaOfEffect], 100.);
    approx(r_sg1.skill_use["electrocute_buildup_hit"], 156.);
    assert!(r_sg1.derived_conditions.contains(&EnemyOnIgnitedGround));

    let mut cull = physical_with(
        65.,
        "beast_cull",
        &[
            ("attack_damage_+%_when_no_remaining_life_flask_uses", 20.),
            (
                "culling_strike_vs_beasts_while_in_presence_of_beast_companion",
                1.,
            ),
        ],
    );
    assert_values(cull.clone(), [(CombinedDps, 65.)]);
    activate(&mut cull, EnemyBeast);
    assert_values(cull.clone(), [(CombinedDps, 65.)]);
    activate(&mut cull, NoLifeFlaskUses);
    activate(&mut cull, CompanionInPresence);
    // 65 * 1.20 = 78 hit DPS; normal cull threshold 35% => 78 / 0.65 = 120.0.
    assert_values(cull, [(CombinedDps, 120.)]);
}

#[test]
fn detonation_time_long_fuse_retreating_assault_tempestuous_tempo_and_sprinted_aftershocks() {
    use ConditionKey::{MeleeHitRecently, SprintedRecently, Sprinting};

    // Explosive Spear: set 0 is Spear Projectile (no detonation damage bonus from Long Fuse;
    // Retreating Assault scales projectile hit when MeleeHitRecently); set 1 is Area Detonation (1.35x from Long Fuse).
    let mut spear = skill("ExplosiveSpearPlayer", 20);
    spear.equipped_bases = vec![(WeaponMain, BASIC_SPEAR.into())];
    spear.scenario.projectile = Some(Default::default());
    let base_proj = pack_eval(spear.clone(), &[MainHandAvgHit]);
    let mut fused_proj = with_support(
        with_support(spear.clone(), "SupportLongFusePlayerTwo"),
        "SupportRetreatPlayerThree",
    );
    let r_proj0 = pack_eval(fused_proj.clone(), &[MainHandAvgHit]);
    approx(r_proj0.skill_use["detonation_time_seconds"], 2.5 * 1.7);
    approx(
        r_proj0.metrics[&MainHandAvgHit],
        base_proj.metrics[&MainHandAvgHit],
    );
    activate(&mut fused_proj, MeleeHitRecently);
    let r_proj1 = pack_eval(fused_proj, &[MainHandAvgHit]);
    approx(
        r_proj1.metrics[&MainHandAvgHit],
        base_proj.metrics[&MainHandAvgHit] * 1.35,
    );

    let mut explode = spear;
    explode.skill_set_index = 1;
    let base_exp = pack_eval(explode.clone(), &[MainHandAvgHit]);
    let fused_exp = pack_eval(
        with_support(explode, "SupportLongFusePlayerTwo"),
        &[MainHandAvgHit],
    );
    approx(
        fused_exp.metrics[&MainHandAvgHit],
        base_exp.metrics[&MainHandAvgHit] * 1.35,
    );

    // Earthquake: set 0 is the initial Slam hit (must NOT receive 1.35x Long Fuse detonation damage),
    // whereas set 1 (EarthquakeAftershockPlayer) is the delayed eruption and DOES receive 1.35x.
    let mut eq = physical(100.);
    eq.skill_level = Some(level_20("EarthquakePlayer"));
    let base_eq0 = pack_eval(eq.clone(), &[MainHandAvgHit]);
    let fused_eq0 = pack_eval(
        with_support(eq.clone(), "SupportLongFusePlayerTwo"),
        &[MainHandAvgHit],
    );
    approx(fused_eq0.skill_use["detonation_time_seconds"], 4. * 1.7);
    approx(
        fused_eq0.metrics[&MainHandAvgHit],
        base_eq0.metrics[&MainHandAvgHit],
    );
    eq.skill_set_index = 1;
    let base_eq1 = pack_eval(eq.clone(), &[MainHandAvgHit]);
    let fused_eq1 = pack_eval(
        with_support(eq, "SupportLongFusePlayerTwo"),
        &[MainHandAvgHit],
    );
    approx(
        fused_eq1.metrics[&MainHandAvgHit],
        base_eq1.metrics[&MainHandAvgHit] * 1.35,
    );

    // Retreating Assault zeroes Melee damage (-100% more melee damage).
    let mut melee_retreat = physical_with(
        100.,
        "retreat_melee",
        &[("support_retreating_assault_melee_damage_+%_final", -100.)],
    );
    melee_retreat.active_skill_types = ["Attack", "Melee"].map(String::from).into();
    assert_values(melee_retreat, [(MainHandAvgHit, 0.)]);

    // Glaciated (`fragment_skill_area_of_effect_+%_per_second_of_detonation_time`) + Trap Detonation Time.
    let mut frag = BuildSpec {
        active_skill_types: ["Attack", "Fragment", "DetonatesAfterTime"]
            .map(String::from)
            .into(),
        packets: vec![passive_pkt(
            "frag",
            &[
                ("base_skill_detonation_time", 2500.),
                (
                    "fragment_skill_area_of_effect_+%_per_second_of_detonation_time",
                    10.,
                ),
                ("trap_arming_duration_+%", -20.),
            ],
        )],
        ..physical(100.)
    };
    // Trap reducer does not touch non-Trap Fragment: 2.5s -> floor(2.5) * 10% = +20% AoE.
    let r_frag = checked(eval_build(frag.clone(), &[AreaOfEffect]));
    approx(r_frag.skill_use["detonation_time_seconds"], 2.5);
    approx(r_frag.metrics[&AreaOfEffect], 120.);
    add_stat(&mut frag, "lf", "skill_detonation_time_+%", 70.);
    // 2.5 * 1.7 = 4.25s -> floor(4.25) * 10% = +40% AoE.
    let r_frag_lf = checked(eval_build(frag.clone(), &[AreaOfEffect]));
    approx(r_frag_lf.skill_use["detonation_time_seconds"], 4.25);
    approx(r_frag_lf.metrics[&AreaOfEffect], 140.);
    frag.active_skill_types.push("Trap".into());
    // With Trap tag: +70% - 20% = +50% -> 2.5 * 1.5 = 3.75s -> floor(3.75) * 10% = +30% AoE.
    let r_trap = checked(eval_build(frag.clone(), &[AreaOfEffect]));
    approx(r_trap.skill_use["detonation_time_seconds"], 3.75);
    approx(r_trap.metrics[&AreaOfEffect], 130.);
    // Conditional skill_detonation_time_+% sees derived conditions (e.g. Sprinting -> SprintedRecently).
    add_stat(
        &mut frag,
        "sprint_det",
        "skill_detonation_time_+%_if_sprinted_recently",
        30.,
    );
    activate(&mut frag, Sprinting);
    // +70% - 20% + 30% = +80% -> 2.5 * 1.8 = 4.5s -> floor(4.5) * 10% = +40% AoE.
    let r_sprint_det = checked(eval_build(frag, &[AreaOfEffect]));
    approx(r_sprint_det.skill_use["detonation_time_seconds"], 4.5);
    approx(r_sprint_det.metrics[&AreaOfEffect], 140.);

    // Rising Tempest (`SupportTempestuousTempoPlayer`): 12% more elemental damage per elemental type (capped at 3).
    let mut tempo = BuildSpec {
        spell_base: Some(spell(&[DamageType::Physical, DamageType::Cold], 100.)),
        packets: vec![passive_pkt(
            "tempo",
            &[(
                "support_elemental_damage_+%_final_per_different_elemental_skill_used_in_the_past_8_seconds",
                12.,
            )],
        )],
        ..Default::default()
    };
    for (used, expected) in [(0., 200.), (2., 224.), (3., 236.), (5., 236.)] {
        set_var(
            &mut tempo,
            ScenarioVar::ElementalSkillsUsedLastEightSeconds,
            used,
        );
        assert_values(tempo.clone(), [(MainHandAvgHit, expected)]);
    }

    // Thunderous Impact (`slam_aftershocks_+_if_sprinted_recently` & `skill_area_of_effect_+%_final_if_sprinted_recently`).
    let mut impact = skill("TriggeredThunderousImpactPlayer", 20);
    set_var(&mut impact, ScenarioVar::TriggerRate, 2.);
    let r_still = pack_eval(impact.clone(), &[AreaOfEffect, CombinedDps, MainHandAvgHit]);
    for id in [
        "slam_aftershocks_+_if_sprinted_recently",
        "skill_area_of_effect_+%_final_if_sprinted_recently",
    ] {
        common::assert_no_unsupported_stat(&r_still, id);
    }
    approx(r_still.metrics[&AreaOfEffect], 100.);
    assert!(!r_still.skill_use.contains_key("expected_repeats"));
    approx(
        r_still.metrics[&CombinedDps],
        2. * r_still.metrics[&MainHandAvgHit],
    );

    activate(&mut impact, Sprinting);
    let r_sprint = pack_eval(impact, &[AreaOfEffect, CombinedDps, MainHandAvgHit]);
    assert!(r_sprint.derived_conditions.contains(&SprintedRecently));
    // L20 Thunderous Impact grants +70% more AoE (170%) and +2 aftershocks (3x total damage) when SprintedRecently.
    approx(r_sprint.metrics[&AreaOfEffect], 170.);
    approx(r_sprint.skill_use["expected_repeats"], 2.);
    approx(
        r_sprint.metrics[&CombinedDps],
        2. * 3. * r_sprint.metrics[&MainHandAvgHit],
    );
}

#[test]
fn cultural_banners_and_hazard_rearm_verify_host_mechanics() {
    let run = |b| pack_eval(b, &[MainHandAvgHit, MaxLife, MaxMana, MaxEs]);

    // Cultural Banners: Kalguur Rune (Hit + Hazard), Maraketh Whirlwind (native -30% slow),
    // and Karui Stone (weapon slam requiring a martial weapon).
    let (kalguur, rune) = (
        "CulturalBannerKalguurPlayer",
        "CulturalBannerKalguurRunePlayer",
    );
    let (maraketh, wind) = (
        "CulturalBannerMarakethPlayer",
        "CulturalBannerMarakethWhirlwindPlayer",
    );
    let (karui, stone) = (
        "CulturalBannerKaruiPlayer",
        "CulturalBannerKaruiStonePlayer",
    );
    let mut banners = fire_spell();
    banners.active_buffs = [kalguur, maraketh].map(level_20).into();
    activate(&mut banners, BannerPlanted);
    link_buff(&mut banners, kalguur, "SupportShockPlayer");
    link_buff(&mut banners, kalguur, "SupportRearmPlayerTwo");
    link_buff(&mut banners, maraketh, "SupportSlowPotencyPlayer");
    add_stat(&mut banners, "item", "hazard_rearm_surpassing_%_chance", 5.);
    let r = checked(run(banners.clone()));
    approx(r.buff_stats[rune]["shock_chance_mult"], 200.);
    approx(r.buff_stats[rune]["rearm_chance_pct"], 40.);
    approx(r.buff_stats[rune]["expected_rearms"], 0.4);
    approx(r.buff_stats[wind]["slow_magnitude_pct"], 30. * 1.15);

    // Surpassing Rearm chance > 100% (35% + 90% = 125%) is preserved without 100% clamping on both buffs and active skills.
    let mut surpassing = banners.clone();
    add_stat(
        &mut surpassing,
        "item_extra",
        "hazard_rearm_surpassing_%_chance",
        85.,
    );
    let r_surp = checked(run(surpassing));
    approx(r_surp.buff_stats[rune]["rearm_chance_pct"], 125.);
    approx(r_surp.buff_stats[rune]["expected_rearms"], 1.25);

    let mut active_hazard = BuildSpec {
        active_skill_types: ["Spell", "Hazard"].map(str::to_owned).into(),
        packets: vec![common::skill_pkt(
            "rearm",
            "SupportRearmPlayerTwo",
            &[("hazard_rearm_surpassing_%_chance", 35.)],
        )],
        ..fire_spell()
    };
    active_hazard.skill_level = None;
    add_stat(
        &mut active_hazard,
        "item",
        "hazard_rearm_surpassing_%_chance",
        90.,
    );
    let r_active_hazard = checked(run(active_hazard));
    approx(r_active_hazard.skill_use["rearm_chance_pct"], 125.);
    approx(r_active_hazard.skill_use["expected_rearms"], 1.25);
    let unique = checked(run(with_condition(
        &banners,
        ConditionKey::EnemyUnique,
        true,
    )));
    approx(
        unique.buff_stats[wind]["slow_magnitude_pct"],
        30. * 1.15 * 0.5,
    );

    // Ineligible controls: Whirlwind is not a Hazard; Despair does not slow.
    let mut bad_rearm = banners.clone();
    link_buff(&mut bad_rearm, maraketh, "SupportRearmPlayerTwo");
    assert_rejected_stat(
        &run(bad_rearm),
        "unmodeled_buff_support",
        "hazard_rearm_surpassing_%_chance",
    );
    let mut bad_slow = fire_spell();
    bad_slow.active_buffs.push(level_20("DespairPlayer"));
    link_buff(&mut bad_slow, "DespairPlayer", "SupportSlowPotencyPlayer");
    assert_rejected_stat(
        &run(bad_slow),
        "unmodeled_buff_support",
        "base_debuff_slow_magnitude_+%",
    );

    // Karui Stone requires a martial weapon to hit.
    let mut karui_b = fire_spell();
    karui_b.active_buffs.push(level_20(karui));
    activate(&mut karui_b, BannerPlanted);
    set_var(&mut karui_b, ScenarioVar::SecondsSinceSupportedIgnite, 0.);
    for sup in [
        "SupportAddedFireDamagePlayer",
        "SupportFireExposurePlayer",
        "SupportPotentExposurePlayer",
    ] {
        link_buff(&mut karui_b, karui, sup);
    }
    assert_rejected_stat(
        &run(karui_b.clone()),
        "unmodeled_buff_support",
        "exposure_effect_+%",
    );
    common::equip_bow(&mut karui_b);
    let armed_karui = checked(run(karui_b));
    assert!(armed_karui.buff_stats[stone]["main_hand_avg_hit"] > 0.);
}

#[test]
fn herald_of_ash_overkill_ignite_and_spread_verify_host_mechanics() {
    let run = |b| pack_eval(b, &[MainHandAvgHit, MaxLife, MaxMana, MaxEs]);

    // Herald of Ash overkill Ignite: Swift Affliction II + Scouring Flame + Wildfire + Magnified Area II.
    let ash = "HeraldOfAshPlayer";
    let mut ash_b = fire_spell();
    ash_b.active_buffs.push(level_20(ash));
    for sup in [
        "SupportSwiftAfflictionPlayerTwo",
        "SupportScouringFlamePlayer",
        "SupportWildfirePlayer",
        "SupportMagnifiedAreaPlayerTwo",
    ] {
        link_buff(&mut ash_b, ash, sup);
    }
    let r_ash = checked(run(ash_b.clone()));
    let ash_stats = &r_ash.buff_stats[ash];
    approx(
        ash_stats["ignite_dps_per_100_overkill"],
        49. * 0.2 * 1.3 * 1.5,
    );
    approx(ash_stats["ignite_duration_seconds"], 5. * 0.9);
    // Magnified Area II (+45% AoE): floor(15 * sqrt(1.45)) / 10 = 1.8m
    approx(ash_stats["ignite_spread_radius_m"], 1.8);

    // A non-damaging main skill does not disable a separate Herald's burn.
    let mut secondary = skill("IntoTheBreachPlayer", 20);
    add_stat(&mut secondary, "passive", "ignite_duration_+%", 20.);
    let before = checked(run(secondary.clone()));
    assert_eq!(
        before.coverage_gate.inactive[0].stat_id,
        "ignite_duration_+%"
    );
    secondary.active_buffs.push(level_20(ash));
    let after = checked(run(secondary));
    assert!(after.coverage_gate.inactive.is_empty());
    approx(after.buff_stats[ash]["ignite_duration_seconds"], 6.);

    // Combining From the Ashes (ignite_proliferation_radius_15) + Wildfire takes max (1.5m), never summing to 3.0m.
    let mut combined_spread = fire_spell();
    combined_spread.scenario.enemy_ailment_threshold = Some(100.);
    link_main_support(&mut combined_spread, "SupportWildfirePlayer");
    combined_spread.active_buffs.push(level_20(ash));
    link_buff(&mut combined_spread, ash, "SupportWildfirePlayer");
    add_stat(
        &mut combined_spread,
        "amulet",
        "ignite_proliferation_radius_15",
        1.,
    );
    let r_spread = checked(run(combined_spread));
    approx(r_spread.skill_use["ignite_spread_radius_m"], 1.5);
    approx(r_spread.buff_stats[ash]["ignite_spread_radius_m"], 1.5);

    // Ineligible controls on Herald of Ash & non-Igniting Herald of Ice.
    let mut blocked_ash = ash_b;
    link_buff(&mut blocked_ash, ash, "SupportElementalFocusPlayer");
    assert_rejected_stat(
        &run(blocked_ash),
        "unmodeled_buff_support",
        "support_ignite_proliferation_radius",
    );
    let mut acute_ash = fire_spell();
    acute_ash.active_buffs.push(level_20(ash));
    link_buff(&mut acute_ash, ash, "SupportSwiftAfflictionPlayerThree");
    assert_rejected_stat(
        &run(acute_ash),
        "unmodeled_buff_support",
        "support_swift_affliction_non_ailment_damage_over_time_+%_final_if_duration_below_1_second",
    );
    let mut cold_ice = fire_spell();
    common::equip_bow(&mut cold_ice);
    cold_ice.active_buffs.push(level_20("HeraldOfIcePlayer"));
    link_buff(&mut cold_ice, "HeraldOfIcePlayer", "SupportWildfirePlayer");
    assert_rejected_stat(
        &run(cold_ice),
        "unmodeled_buff_support",
        "support_ignite_proliferation_radius",
    );
}

#[test]
fn secondary_hit_culling_strike_and_morrigans_insight_verify_host_mechanics() {
    let run = |b| pack_eval(b, &[MainHandAvgHit, MaxLife, MaxMana, MaxEs]);

    // Secondary Hit Culling Strike II & Morrigan's Insight.
    let thunder = "HeraldOfThunderPlayer";
    let mut cull_b = fire_spell();
    cull_b.active_buffs.push(level_20(thunder));
    link_buff(&mut cull_b, thunder, "SupportCullingStrikePlayerTwo");
    assert_rejected_stat(
        &run(cull_b.clone()),
        "unmodeled_buff_support",
        "culling_strike_vs_rare_or_unique_enemy",
    );
    common::equip_bow(&mut cull_b);
    let normal = checked(run(cull_b.clone()));
    approx(normal.buff_stats[thunder]["cull_threshold_pct"], 0.);
    activate(&mut cull_b, ConditionKey::EnemyRareOrUnique);
    set_var(&mut cull_b, ScenarioVar::SecondsSinceSupportedCull, 5.);
    let unique_cull = checked(run(cull_b.clone()));
    approx(
        unique_cull.buff_stats[thunder]["cull_threshold_pct"],
        5. * 1.2,
    );
    activate(&mut cull_b, ConditionKey::EnemyRare);
    let rare_cull = checked(run(cull_b));
    approx(
        rare_cull.buff_stats[thunder]["cull_threshold_pct"],
        10. * 1.2,
    );

    let ash = "HeraldOfAshPlayer";
    let mut bad_cull = fire_spell();
    bad_cull.active_buffs.push(level_20(ash));
    link_buff(&mut bad_cull, ash, "SupportCullingStrikePlayerTwo");
    assert_rejected_stat(
        &run(bad_cull),
        "unmodeled_buff_support",
        "culling_strike_vs_rare_or_unique_enemy",
    );

    let mut morrigan = fire_spell();
    common::equip_bow(&mut morrigan);
    morrigan.active_buffs.push(level_20("HeraldOfIcePlayer"));
    let base_ice = run(morrigan.clone()).buff_stats["HeraldOfIcePlayer"]["main_hand_avg_hit"];
    link_buff(
        &mut morrigan,
        "HeraldOfIcePlayer",
        "SupportMorrigansInsight",
    );
    activate(&mut morrigan, ConditionKey::EnemyFrozen);
    let r_morr = run(morrigan);
    approx(
        r_morr.buff_stats["HeraldOfIcePlayer"]["main_hand_avg_hit"],
        base_ice * 1.5,
    );
    assert_rejected_stat(
        &r_morr,
        "complex_mechanic",
        "consume_enemy_freeze_to_trigger_morrigan_ward",
    );
}

#[test]
fn manual_pool_loss_on_use_and_dynamic_buff_mana_cost() {
    let run = |b| pack_eval(b, &[MainHandAvgHit, MaxLife, MaxMana, MaxEs]);

    // Manual pool loss on use (Atziri's Impatience) & dynamic spell cost (Sigil of Power + Pyromantic Pact).
    let cry = "WhispersOfTheDamnedPlayer";
    let mut pool_b = BuildSpec {
        base_life: 1000.,
        base_mana: 400.,
        base_es: 200.,
        active_buffs: vec![level_20(cry)],
        ..fire_spell()
    };
    link_buff(&mut pool_b, cry, "SupportAtzirisImpatiencePlayer");
    link_buff(&mut pool_b, cry, "ProlongedDurationSupportPlayerTwo");
    let r_pool = checked(run(pool_b));
    let cry_stats = &r_pool.buff_stats[cry];
    approx(cry_stats["life_lost_on_use"], 250.);
    approx(cry_stats["mana_lost_on_use"], 100.);
    approx(cry_stats["es_lost_on_use"], 50.);
    approx(cry_stats["interval_seconds"], 3.);

    let mut bad_pool = fire_spell();
    bad_pool.active_buffs.push(level_20("GhostDancePlayer"));
    link_buff(
        &mut bad_pool,
        "GhostDancePlayer",
        "SupportAtzirisImpatiencePlayer",
    );
    assert_rejected_stat(
        &run(bad_pool),
        "unmodeled_buff_support",
        "lose_%_of_life_es_and_mana_when_skill_is_used",
    );

    // Main-skill OnUseResourceLoss settles on manual skills and rejects HasReservation skills (even without Persistent).
    let mut main_pool = BuildSpec {
        base_life: 1000.,
        base_mana: 400.,
        base_es: 200.,
        ..fire_spell()
    };
    link_main_support(&mut main_pool, "SupportAtzirisImpatiencePlayer");
    let r_main_pool = checked(run(main_pool));
    approx(r_main_pool.skill_use["life_lost_on_use"], 250.);
    approx(r_main_pool.skill_use["mana_lost_on_use"], 100.);
    approx(r_main_pool.skill_use["es_lost_on_use"], 50.);

    let mut reserved_main = BuildSpec {
        active_skill_types: ["Spell", "HasReservation"].map(str::to_owned).into(),
        packets: vec![common::skill_pkt(
            "impatience",
            "SupportAtzirisImpatiencePlayer",
            &[("lose_%_of_life_es_and_mana_when_skill_is_used", 25.)],
        )],
        ..fire_spell()
    };
    reserved_main.skill_level = None;
    assert_rejected_stat(
        &run(reserved_main),
        "unexecuted_mod_key",
        "lose_%_of_life_es_and_mana_when_skill_is_used",
    );

    let sigil = "SigilOfPowerPlayer";
    let mut sigil_b = BuildSpec {
        base_mana: 1000.,
        active_buffs: vec![level_20(sigil)],
        ..fire_spell()
    };
    link_buff(&mut sigil_b, sigil, "SupportEfficiencyPlayerTwo");
    assert_rejected_stat(
        &run(sigil_b.clone()),
        "unmodeled_buff_support",
        "support_inspiration_cost_+%_final",
    );
    let mut pact = sigil_b.clone();
    pact.active_buff_supports.clear();
    pact.active_buffs.push(level_20("PyromanticPactPlayer"));
    set_var(&mut pact, ScenarioVar::MissingManaPct, 0.);
    approx(checked(run(pact)).buff_stats[sigil]["mana_cost"], 122.);
    sigil_b.active_buffs.push(level_20("PyromanticPactPlayer"));
    set_var(&mut sigil_b, ScenarioVar::MissingManaPct, 0.);
    let r_sigil = checked(run(sigil_b));
    // Level 20 Pyromantic Pact adds 12.2% of 1000 Max Mana = 122 base mana cost; Efficiency II (-40%) -> ceil(73.2) = 74.
    approx(r_sigil.buff_stats[sigil]["mana_cost"], 74.);
}

#[test]
fn action_metadata_cascade_curse_and_complex_buff_mechanics() {
    let run = |b| pack_eval(b, &[MainHandAvgHit, MaxLife, MaxMana, MaxEs]);

    // Action detail metadata & complex buff stats never mask real combat mechanics.
    let mut bear = skill("BearRampagePlayer", 20);
    common::equip_bow(&mut bear);
    let r_bear = checked(run(bear.clone()));
    approx(r_bear.skill_use["rampage_base_speed_mps"], 5.5);
    approx(r_bear.skill_use["shapeshift_channel_offset_seconds"], 0.65);
    approx(r_bear.skill_use["cannot_gain_rage_during_use"], 1.);
    assert!(
        r_bear
            .relevant_conditions
            .contains(&ConditionKey::Shapeshifted)
    );
    let mut shifted_bear = bear;
    activate(&mut shifted_bear, ConditionKey::Shapeshifted);
    let r_shifted = checked(pack_eval(shifted_bear, &[CombinedAps]));
    let r_default = checked(pack_eval(
        {
            let mut b = skill("BearRampagePlayer", 20);
            common::equip_bow(&mut b);
            b
        },
        &[CombinedAps],
    ));
    assert!(r_shifted.metrics[&CombinedAps] > r_default.metrics[&CombinedAps]);

    let r_spark = run(skill("SparkPlayer", 20));
    approx(r_spark.skill_use["rehit_delay_seconds"], 1.);
    approx(r_spark.skill_use["pathing_width_m"], 2.);

    let mut cascade_curse = fire_spell();
    cascade_curse.active_buffs.push(level_20("DespairPlayer"));
    link_buff(
        &mut cascade_curse,
        "DespairPlayer",
        "SupportImpendingDoomTwoPlayer",
    );
    let r_doom = run(cascade_curse.clone());
    approx(
        r_doom.buff_stats["DespairPlayer"]["doom_blast_max_delay_seconds"],
        0.4,
    );
    approx(r_doom.buff_stats["DespairPlayer"]["duration_mult"], 40.);
    assert_rejected_stat(
        &r_doom,
        "complex_mechanic",
        "trigger_doom_blast_when_curse_is_removed",
    );
    link_buff(
        &mut cascade_curse,
        "DespairPlayer",
        "SupportSpellCascadePlayer",
    );
    let r_cascade = run(cascade_curse);
    approx(
        r_cascade.buff_stats["DespairPlayer"]["cascades_per_side"],
        1.,
    );
    approx(
        r_cascade.buff_stats["DespairPlayer"]["cascade_side_area_pct"],
        -20.,
    );
    common::assert_no_unsupported_stat(&r_cascade, "support_spell_cascade_damage_+%_final");
    common::assert_only_reason(&r_cascade, "complex_mechanic", 1);
    assert_rejected_stat(
        &r_cascade,
        "complex_mechanic",
        "trigger_doom_blast_when_curse_is_removed",
    );

    let mut clean_cascade = fire_spell();
    clean_cascade.active_buffs.push(level_20("DespairPlayer"));
    link_buff(
        &mut clean_cascade,
        "DespairPlayer",
        "SupportSpellCascadePlayer",
    );
    let r_clean_cascade = checked(run(clean_cascade));
    approx(
        r_clean_cascade.buff_stats["DespairPlayer"]["cascades_per_side"],
        1.,
    );
    approx(
        r_clean_cascade.buff_stats["DespairPlayer"]["cascade_side_area_pct"],
        -20.,
    );
    approx(
        r_clean_cascade.buff_stats["DespairPlayer"]["area_mult"],
        80.,
    );

    let mut modeled_buffs = fire_spell();
    modeled_buffs.active_buffs = ["AttritionPlayer", "BloodHarvestReservationPlayer"]
        .map(level_20)
        .into();
    let r_modeled = checked(run(modeled_buffs));
    approx(
        r_modeled.buff_stats["AttritionPlayer"]["attrition_max_stacks"],
        59.,
    );
    approx(
        r_modeled.buff_stats["BloodHarvestReservationPlayer"]["blood_tithe_threshold"],
        8000.,
    );
}

#[test]
fn wave2a_named_buffs_and_gladiator_stances() {
    use ConditionKey::{
        BloodthirstyGladiator, EnemyLowLife, EnemyUnique, GladiatorsProwess, RedbladeFerocity,
        SkilledGladiator,
    };
    use MetricId::{
        Armour, BleedDps, CombinedAps, CombinedDps, CritChance, Evasion, MainHandAvgHit,
        WarcryPowerMult,
    };
    use ScenarioVar::{FearIncarnateStacks, WarcryPower};

    // 1. Executioner (`T[668]`) & Fear Incarnate (`T[627]`, cap=20): cull threshold + low-life damage.
    let mut exec = physical_with(
        100.,
        "exec",
        &[
            ("kill_enemy_on_hit_if_under_10%_life", 1.),
            ("has_executioner_buff", 1.),
            ("grant_fear_incarnate_stack_on_culling_enemies", 1.),
        ],
    );
    // Duplicate source must not double-stack Executioner.
    exec.packets
        .push(jewellery("exec_dup", &[("has_executioner_buff", 1.)]));
    activate(&mut exec, EnemyUnique);
    set_var(&mut exec, FearIncarnateStacks, 25.);
    let r_exec = checked(pack_eval(exec.clone(), &[MainHandAvgHit, CombinedDps]));
    // Unique base cull = 5%; +100% (Executioner) + 20 * 10% (clamped Fear Incarnate) = +300% -> 20% cull -> 1 / 0.8 = 1.25x DPS.
    approx(r_exec.skill_use["fear_incarnate_stacks"], 20.);
    approx(r_exec.skill_use["max_fear_incarnate_stacks"], 20.);
    approx(r_exec.skill_use["fear_incarnate_duration_seconds"], 10.);
    approx(r_exec.skill_use["cull_threshold_pct"], 20.);
    approx(r_exec.metrics[&MainHandAvgHit], 100.);
    approx(r_exec.metrics[&CombinedDps], 125.);
    activate(&mut exec, EnemyLowLife);
    let r_exec_ll = checked(pack_eval(exec, &[MainHandAvgHit, CombinedDps]));
    approx(r_exec_ll.metrics[&MainHandAvgHit], 200.);
    approx(r_exec_ll.metrics[&CombinedDps], 250.);

    // GA2 #2: default normal enemy (35% base cull) + Executioner (+100%) + 20 Fear Incarnate (+200%)
    // clamps `cull_threshold_pct` to 100%; CritCullingStrike (<100% crit) stays finite while
    // always-on CullingStrike fails closed with `invalid_cull_threshold`.
    let mut crit_cull = physical_with(
        100.,
        "crit_cull",
        &[
            ("crits_have_culling_strike", 1.),
            ("has_executioner_buff", 1.),
            ("grant_fear_incarnate_stack_on_culling_enemies", 1.),
        ],
    );
    crit_cull.weapons[0].base_crit_pct = 25.;
    crit_cull.scenario.apply_crit_average = true;
    set_var(&mut crit_cull, FearIncarnateStacks, 20.);
    let r_crit_cull = checked(pack_eval(
        crit_cull.clone(),
        &[CritChance, MainHandAvgHit, CombinedDps],
    ));
    approx(r_crit_cull.metrics[&CritChance], 0.25);
    approx(r_crit_cull.skill_use["cull_threshold_pct"], 100.);
    // 25% crit at default 2x crit mult -> 125 hit DPS; steady-state cull mult = 1 / (1 - 0.25) = 4/3.
    approx(r_crit_cull.metrics[&CombinedDps], 125. / 0.75);

    let mut always_cull = physical_with(
        100.,
        "always_cull",
        &[
            ("kill_enemy_on_hit_if_under_10%_life", 1.),
            ("has_executioner_buff", 1.),
            ("grant_fear_incarnate_stack_on_culling_enemies", 1.),
        ],
    );
    set_var(&mut always_cull, FearIncarnateStacks, 20.);
    let r_always_cull = pack_eval(always_cull, &[MainHandAvgHit, CombinedDps]);
    approx(r_always_cull.skill_use["cull_threshold_pct"], 100.);
    assert_reason(&r_always_cull, "invalid_cull_threshold");
    approx(r_always_cull.metrics[&CombinedDps], 100.);

    // 2. Gladiator Stances (`T[676]`, `T[677]`, `T[678]`): individual bonuses + mutual exclusion under Prowess.
    let mut glad = physical(100.);
    glad.packets = vec![
        item_pkt(
            "bleed_wep",
            SlotKind::WeaponMain,
            &[("local_chance_to_bleed_on_hit_%", 100., true)],
        ),
        passive_pkt(
            "stances",
            &[
                (
                    "gain_bloodthirsty_gladiator_for_x_ms_when_enterring_blood_stance",
                    8000.,
                ),
                (
                    "gain_skilled_gladiator_for_x_ms_when_enterring_sand_stance",
                    8000.,
                ),
            ],
        ),
    ];
    glad.base_armour = 1000.;
    glad.base_evasion = 1000.;
    let glad_metrics = [Armour, Evasion, CombinedAps, BleedDps];
    let base_glad = checked(pack_eval(glad.clone(), &glad_metrics));
    let base_bleed = base_glad.metrics[&BleedDps];
    assert!(base_bleed > 0.);
    approx(
        base_glad.skill_use["bloodthirsty_gladiator_duration_seconds"],
        8.,
    );
    approx(
        base_glad.skill_use["skilled_gladiator_duration_seconds"],
        8.,
    );

    // Without Master of the Arena, Blood + Sand overlap independently — even if GladiatorsProwess is checked in scenario.
    let mut both_stances = glad.clone();
    activate(&mut both_stances, BloodthirstyGladiator);
    activate(&mut both_stances, SkilledGladiator);
    let mut ghost_prowess = both_stances.clone();
    activate(&mut ghost_prowess, GladiatorsProwess);
    for candidate in [both_stances.clone(), ghost_prowess] {
        let r = checked(pack_eval(candidate, &glad_metrics));
        approx(r.metrics[&Armour], 1300.);
        approx(r.metrics[&Evasion], 1300.);
        approx(r.metrics[&CombinedAps], 1.10);
        approx(r.metrics[&BleedDps], base_bleed * 1.10);
        assert!(!r.relevant_conditions.contains(&GladiatorsProwess));
    }

    // With Master of the Arena, having both promotes to GladiatorsProwess and suppresses both individual buffs.
    add_stat(
        &mut both_stances,
        "prowess",
        "gain_gladiators_prowess_for_x_ms_when_you_have_both_bloodthirsty_gladiator_and_skilled_gladiator",
        20000.,
    );
    let r_prowess = checked(pack_eval(both_stances, &glad_metrics));
    approx(
        r_prowess.skill_use["gladiators_prowess_duration_seconds"],
        20.,
    );
    approx(r_prowess.metrics[&Armour], 1300.);
    approx(r_prowess.metrics[&Evasion], 1300.);
    approx(r_prowess.metrics[&CombinedAps], 1.15);
    approx(r_prowess.metrics[&BleedDps], base_bleed * 1.15);

    // Direct GladiatorsProwess toggle also suppresses BloodthirstyGladiator.
    let mut direct_prowess = glad;
    add_stat(
        &mut direct_prowess,
        "prowess",
        "gain_gladiators_prowess_for_x_ms_when_you_have_both_bloodthirsty_gladiator_and_skilled_gladiator",
        20000.,
    );
    activate(&mut direct_prowess, BloodthirstyGladiator);
    activate(&mut direct_prowess, GladiatorsProwess);
    let r_direct = checked(pack_eval(direct_prowess, &glad_metrics));
    approx(r_direct.metrics[&Armour], 1300.);
    approx(r_direct.metrics[&CombinedAps], 1.15);

    // 3. Redblade Banner: Monster Power in Presence + Redblade Ferocity (Shield Skills always crit at >= 20 Power).
    let mut redblade = physical(100.);
    redblade.weapons[0].base_crit_pct = 5.;
    redblade.active_skill_types = ["Attack", "Melee", "ShieldSkill"].map(String::from).into();
    redblade.active_buffs = vec![level_20("InfernalCryPlayer")];
    redblade.packets.push(item_pkt(
        "shield",
        SlotKind::Shield,
        &[
            ("enemies_in_presence_have_double_monster_power", 1., false),
            (
                "unique_shield_redblade_banner_warcry_power_threshold",
                20.,
                false,
            ),
            (
                "unique_shield_redblade_banner_ferocity_duration_ms",
                8000.,
                false,
            ),
        ],
    ));
    set_var(&mut redblade, WarcryPower, 10.);
    activate(&mut redblade, RedbladeFerocity);
    let r_rb_in = checked(pack_eval(redblade.clone(), &[CritChance, WarcryPowerMult]));
    approx(r_rb_in.metrics[&WarcryPowerMult], 200.);
    approx(r_rb_in.skill_use["enemy_monster_power_mult"], 200.);
    approx(r_rb_in.buff_stats["InfernalCryPlayer"]["warcry_power"], 20.);
    approx(r_rb_in.metrics[&CritChance], 1.0);
    // Outside Presence (6m > 4m): Monster Power is not doubled (10 < 20), clearing RedbladeFerocity.
    let mut rb_far = redblade.clone();
    rb_far.scenario.enemy_distance = Some(60.);
    let r_rb_far = checked(pack_eval(rb_far, &[CritChance, WarcryPowerMult]));
    approx(r_rb_far.metrics[&WarcryPowerMult], 100.);
    assert!(!r_rb_far.skill_use.contains_key("enemy_monster_power_mult"));
    approx(r_rb_far.metrics[&CritChance], 0.05);
    // Non-Shield attack never gets Redblade Ferocity's guaranteed crit.
    redblade.active_skill_types = ["Attack", "Melee"].map(String::from).into();
    approx(
        checked(pack_eval(redblade, &[CritChance])).metrics[&CritChance],
        0.05,
    );

    // Non-100% monster power roll and multiplicative stacking across sources.
    let mut power_50 = physical_with(
        100.,
        "rb_50",
        &[(
            "unique_redblade_banner_enemies_in_presence_monster_power_+%_final",
            50.,
        )],
    );
    let r_p50 = checked(pack_eval(power_50.clone(), &[WarcryPowerMult]));
    approx(r_p50.skill_use["enemy_monster_power_mult"], 150.);
    approx(r_p50.metrics[&WarcryPowerMult], 150.);
    add_stat(
        &mut power_50,
        "double_power",
        "enemies_in_presence_have_double_monster_power",
        1.,
    );
    let r_p300 = checked(pack_eval(power_50, &[WarcryPowerMult]));
    approx(r_p300.skill_use["enemy_monster_power_mult"], 300.);
    approx(r_p300.metrics[&WarcryPowerMult], 300.);
}

#[test]
fn wave2a_stack_counters_and_puppet_master() {
    use MetricId::{Armour, CombinedAps, Evasion, MainHandAvgHit, MinionAps, MinionAvgHit};
    use ScenarioVar::{
        DaressosDanceStacks, GloryConsumedRecently, PuppetMasterStacks, ValourStacks,
    };

    // 1. Valour (cap=40, 1% more AR/EV per stack), Daresso's Dance (cap=10, 10% EV->Deflect + 2% speed),
    //    and Glory Consumed Attack Damage (shared 60% cap across sources).
    let mut stacks = physical_with(
        100.,
        "stacks",
        &[
            ("gain_X_valour_per_10_glory_consumed", 4.),
            ("gain_x_daressos_dance_when_you_consume_a_frenzy_charge", 1.),
            (
                "lose_x_daressos_dance_stacks_when_you_take_damage_from_a_hit",
                1.,
            ),
            (
                "%_attack_damage_per_glory_consumed_for_6_seconds_up_to_100",
                3.,
            ),
        ],
    );
    add_stat(
        &mut stacks,
        "glory_small",
        "%_attack_damage_per_glory_consumed_for_6_seconds_up_to_100",
        1.,
    );
    stacks.base_armour = 1000.;
    stacks.base_evasion = 2000.;
    set_var(&mut stacks, ValourStacks, 55.);
    set_var(&mut stacks, DaressosDanceStacks, 14.);
    set_var(&mut stacks, GloryConsumedRecently, 25.);
    let r_stacks = checked(pack_eval(
        stacks,
        &[Armour, Evasion, CombinedAps, MainHandAvgHit],
    ));
    approx(r_stacks.skill_use["valour_stacks"], 40.);
    approx(r_stacks.skill_use["max_valour_stacks"], 40.);
    approx(r_stacks.skill_use["daressos_dance_stacks"], 10.);
    approx(r_stacks.skill_use["daressos_dance_lost_on_hit_taken"], 1.);
    approx(r_stacks.metrics[&Armour], 1400.);
    approx(r_stacks.metrics[&Evasion], 2800.);
    approx(
        r_stacks.self_effects["deflection"]["deflection_rating"],
        2800.,
    );
    approx(r_stacks.metrics[&CombinedAps], 1.20);
    approx(r_stacks.metrics[&MainHandAvgHit], 160.);

    // Valour cap modifier without any Valour generation source grants 0 bonus and exposes no ghost state.
    let mut cap_only_valour = physical_with(100., "val_cap", &[("base_maximum_valour", 50.)]);
    cap_only_valour.base_armour = 1000.;
    cap_only_valour.base_evasion = 1000.;
    set_var(&mut cap_only_valour, ValourStacks, 30.);
    let r_val_cap = checked(pack_eval(cap_only_valour, &[Armour, Evasion]));
    approx(r_val_cap.metrics[&Armour], 1000.);
    approx(r_val_cap.metrics[&Evasion], 1000.);
    assert!(!r_val_cap.skill_use.contains_key("valour_stacks"));
    assert!(!r_val_cap.relevant_vars.contains(&ValourStacks));

    // Spell does not receive Glory Consumed Attack Damage.
    let mut glory_spell = fire_spell();
    add_stat(
        &mut glory_spell,
        "glory16",
        "%_attack_damage_per_glory_consumed_for_6_seconds_up_to_100",
        3.,
    );
    set_var(&mut glory_spell, GloryConsumedRecently, 20.);
    approx(
        checked(pack_eval(glory_spell, &[MainHandAvgHit])).metrics[&MainHandAvgHit],
        100.,
    );

    // 2. Puppet Master (`T[669]`, base cap=5 + `max_puppet_master_stacks_+`, scaled by `puppet_master_effect_+%`).
    let command_base = || BuildSpec {
        active_skill_types: ["Spell", "CommandsMinions"].map(String::from).into(),
        spell_base: Some(common::spell(&[DamageType::Physical], 100.)),
        skill_set: Some(pobr_core::SkillSetInput {
            effect_id: "TestCommand".into(),
            set_id: "TestCommand".into(),
            authored_stats: vec![(
                "movement_speed_+%_final_while_performing_action".into(),
                -50.,
            )],
            inherited_stats: vec![],
            ignored_stats: vec![],
        }),
        minion: Some(pobr_core::MinionSpec {
            base_damage: 100.,
            base_aps: 1.,
            commanded: true,
            ..Default::default()
        }),
        ..Default::default()
    };
    let pm_stats = [
        (
            "surpassing_chance_%_to_gain_1_puppeteer_stack_on_using_command_skill",
            135.,
        ),
        ("max_puppet_master_stacks_+", 2.),
        ("puppet_master_effect_+%", 50.),
        ("puppet_master_duration_+%", 20.),
    ];
    let mut pm = command_base();
    add_passives(&mut pm, "pm", &pm_stats);
    set_var(&mut pm, PuppetMasterStacks, 10.);
    let r_pm = checked(pack_eval(
        pm.clone(),
        &[CombinedAps, MinionAvgHit, MinionAps],
    ));
    approx(r_pm.skill_use["puppet_master_stacks"], 7.);
    approx(r_pm.skill_use["max_puppet_master_stacks"], 7.);
    approx(r_pm.skill_use["puppet_master_effect_mult"], 150.);
    approx(r_pm.skill_use["puppet_master_on_command_pct"], 135.);
    approx(r_pm.skill_use["puppet_master_duration_seconds"], 9.6);
    approx(r_pm.metrics[&CombinedAps], 1.49);
    approx(r_pm.metrics[&MinionAvgHit], 205.);
    approx(r_pm.metrics[&MinionAps], 1.28);
    approx(r_pm.skill_use["minion_movement_speed_mult"], 121.);
    approx(r_pm.skill_use["opening_movement_speed_pct"], 64.);
    pm.minion.as_mut().unwrap().commanded = false;
    approx(
        checked(pack_eval(pm, &[MinionAvgHit])).metrics[&MinionAvgHit],
        100.,
    );

    // Without `StackGain`, standalone Puppet Master modifiers grant 0 bonus.
    for (stat, val) in [
        ("puppet_master_effect_+%", 50.),
        ("puppet_master_duration_+%", 20.),
        ("max_puppet_master_stacks_+", 2.),
    ] {
        let mut sourceless = command_base();
        add_stat(&mut sourceless, "pm_no_source", stat, val);
        set_var(&mut sourceless, PuppetMasterStacks, 5.);
        let r = checked(pack_eval(
            sourceless,
            &[CombinedAps, MinionAvgHit, MinionAps],
        ));
        approx(r.metrics[&CombinedAps], 1.0);
        approx(r.metrics[&MinionAvgHit], 100.);
        approx(r.metrics[&MinionAps], 1.0);
        assert!(!r.skill_use.contains_key("puppet_master_stacks"));
        assert!(!r.skill_use.contains_key("puppet_master_duration_seconds"));
        assert!(!r.relevant_vars.contains(&PuppetMasterStacks));
    }

    // `build.minion = None`: Command skill consumes player speed & movement penalty, while non-Command skill leaks nothing.
    let mut cmd_no_minion = command_base();
    cmd_no_minion.minion = None;
    add_passives(&mut cmd_no_minion, "pm", &pm_stats);
    set_var(&mut cmd_no_minion, PuppetMasterStacks, 10.);
    let r_cmd = checked(pack_eval(cmd_no_minion, &[CombinedAps]));
    approx(r_cmd.metrics[&CombinedAps], 1.49);
    approx(r_cmd.skill_use["opening_movement_speed_pct"], 64.);
    approx(r_cmd.skill_use["puppet_master_stacks"], 7.);
    assert!(r_cmd.relevant_vars.contains(&PuppetMasterStacks));

    let mut non_cmd_no_minion = fire_spell();
    add_passives(&mut non_cmd_no_minion, "pm", &pm_stats);
    set_var(&mut non_cmd_no_minion, PuppetMasterStacks, 5.);
    let r_non_cmd = checked(pack_eval(non_cmd_no_minion, &[CombinedAps]));
    approx(r_non_cmd.metrics[&CombinedAps], 1.0);
    assert!(!r_non_cmd.skill_use.contains_key("puppet_master_stacks"));
    assert!(
        !r_non_cmd
            .skill_use
            .contains_key("puppet_master_on_command_pct")
    );
    assert!(!r_non_cmd.relevant_vars.contains(&PuppetMasterStacks));
}

#[test]
fn wave2a_explosions_purify_and_utilities() {
    use ConditionKey::{
        EnemyCursed, EnemyDemon, EnemyIgnited, EnemyOnIgnitedGround, EnemyPinned, EnemyUndead,
        HasAllyInPresence,
    };
    use MetricId::MainHandAvgHit;
    use ScenarioVar::SecondsSinceEnemyUnpinned;

    // 1. Unified On-Kill / Corpse Explosions, Weapon-Local Purify Corpse, Warcry Corpse Explosion & Overkill Splash.
    let mut boom = BuildSpec {
        weapons: vec![main_hand(100., 1., 5.), weapon(WeaponOff, 100., 100.)],
        minion: Some(pobr_core::MinionSpec {
            base_damage: 50.,
            base_aps: 1.,
            ..Default::default()
        }),
        packets: vec![
            item_pkt(
                "mh_sword",
                SlotKind::WeaponMain,
                &[(
                    "local_weapon_purifies_corpse_on_killing_blow_chance_%",
                    100.,
                    true,
                )],
            ),
            item_pkt(
                "oh_sword",
                SlotKind::WeaponOff,
                &[(
                    "local_weapon_purifies_corpse_on_killing_blow_chance_%",
                    50.,
                    true,
                )],
            ),
            passive_pkt(
                "explosions",
                &[
                    ("enemies_explode_on_kill", 1.),
                    (
                        "explode_burning_enemies_for_10%_life_as_fire_on_kill_chance_%",
                        20.,
                    ),
                    (
                        "explode_enemies_for_10%_life_as_physical_on_kill_chance_%",
                        20.,
                    ),
                    (
                        "witchhunter_chance_to_explode_enemies_for_100%_of_life_as_physical",
                        10.,
                    ),
                    (
                        "explode_cursed_enemies_for_25%_life_as_chaos_on_kill_chance_%",
                        33.,
                    ),
                    (
                        "allies_in_presence_have_explode_cursed_enemies_for_25%_life_as_chaos_on_kill_chance_%",
                        33.,
                    ),
                    (
                        "corpses_in_your_area_of_effect_explode_dealing_%_maximum_life_physical_damage_on_warcry",
                        25.,
                    ),
                    ("overkill_damage_%_to_nearby_enemies", 30.),
                ],
            ),
        ],
        ..Default::default()
    };
    // Non-warcry main skill with empty `active_buffs` must NOT leak `warcry_corpse_explode_pct`.
    let r_no_warcry = checked(pack_eval(boom.clone(), &[MainHandAvgHit]));
    assert!(
        !r_no_warcry
            .skill_use
            .contains_key("warcry_corpse_explode_pct")
    );
    // Adding Infernal Cry outputs `warcry_corpse_explode_pct` ONLY in `buff_stats`, not on the attack `skill_use`.
    boom.active_buffs = vec![level_20("InfernalCryPlayer")];
    let r_boom_base = checked(pack_eval(boom.clone(), &[MainHandAvgHit]));
    // Base (not burning, not cursed, not undead/demon): 20% (10% phys) + 10% (100% phys) -> 28% chance, 12% life.
    approx(r_boom_base.skill_use["explode_on_kill_pct"], 28.);
    approx(r_boom_base.skill_use["explode_enemy_life_pct"], 12.);
    approx(r_boom_base.skill_use["purify_on_kill_pct"], 100.);
    approx(r_boom_base.skill_use["off_hand_purify_on_kill_pct"], 50.);
    assert!(
        !r_boom_base
            .skill_use
            .contains_key("purify_explode_life_pct")
    );
    assert!(
        !r_boom_base
            .skill_use
            .contains_key("warcry_corpse_explode_pct")
    );
    approx(
        r_boom_base.buff_stats["InfernalCryPlayer"]["warcry_corpse_explode_pct"],
        25.,
    );
    approx(r_boom_base.skill_use["overkill_splash_pct"], 30.);
    approx(r_boom_base.skill_use["destroy_on_kill"], 1.);

    // Warcry main skill outputs `warcry_corpse_explode_pct` in `skill_use`; `!can_hit()` gates Overkill & DestroyOnKill.
    let mut main_warcry = BuildSpec {
        active_skill_types: vec!["Warcry".into()],
        deals_no_damage: true,
        packets: vec![passive_pkt(
            "warcry_boom",
            &[
                (
                    "corpses_in_your_area_of_effect_explode_dealing_%_maximum_life_physical_damage_on_warcry",
                    25.,
                ),
                ("overkill_damage_%_to_nearby_enemies", 30.),
                ("enemies_explode_on_kill", 1.),
            ],
        )],
        ..Default::default()
    };
    let r_main_warcry = checked(pack_eval(main_warcry.clone(), &[MainHandAvgHit]));
    approx(r_main_warcry.skill_use["warcry_corpse_explode_pct"], 25.);
    assert!(!r_main_warcry.skill_use.contains_key("overkill_splash_pct"));
    assert!(!r_main_warcry.skill_use.contains_key("destroy_on_kill"));
    main_warcry.deals_no_damage = false;
    main_warcry.deals_no_hit_damage = true;
    let r_no_hit = checked(pack_eval(main_warcry, &[MainHandAvgHit]));
    assert!(!r_no_hit.skill_use.contains_key("overkill_splash_pct"));
    assert!(!r_no_hit.skill_use.contains_key("destroy_on_kill"));

    // Activate Burning (via Ignited Ground), Cursed, Ally in Presence, AND both Undead + Demon (must double once -> 20%, not 40%).
    activate(&mut boom, EnemyOnIgnitedGround);
    activate(&mut boom, EnemyCursed);
    activate(&mut boom, HasAllyInPresence);
    activate(&mut boom, EnemyUndead);
    activate(&mut boom, EnemyDemon);
    let r_boom_all = checked(pack_eval(boom.clone(), &[MainHandAvgHit]));
    // Buckets: 20% (10% phys), 20% (100% phys), 20% (10% fire), 33% (25% chaos)
    // Combined chance = 1 - 0.8 * 0.8 * 0.8 * 0.67 = 65.696%; expected life = 2 + 20 + 2 + 8.25 = 32.25%.
    approx(r_boom_all.skill_use["explode_on_kill_pct"], 65.696);
    approx(r_boom_all.skill_use["explode_enemy_life_pct"], 32.25);
    approx(r_boom_all.skill_use["ally_explode_on_kill_pct"], 33.);
    approx(r_boom_all.skill_use["ally_explode_enemy_life_pct"], 8.25);
    approx(r_boom_all.skill_use["minion_explode_on_kill_pct"], 33.);
    approx(r_boom_all.skill_use["minion_explode_enemy_life_pct"], 8.25);
    approx(r_boom_all.skill_use["purify_explode_life_pct"], 10.);
    approx(r_boom_all.skill_use["off_hand_purify_explode_life_pct"], 5.);

    // Dreaming Gloom Shrine (`T[476]`) caps the (Chaos, 25%) bucket at 100%.
    add_stat(
        &mut boom,
        "gloom_shrine",
        "has_unique_chaos_shrine_effect",
        1.,
    );
    activate(&mut boom, EnemyIgnited);
    let r_shrine = checked(pack_eval(boom.clone(), &[MainHandAvgHit]));
    approx(r_shrine.skill_use["explode_on_kill_pct"], 100.);
    approx(r_shrine.skill_use["explode_enemy_life_pct"], 49.);

    // Local weapon purify fail-closed checks: non-weapon ring rejected; spell & unarmed/`attack_base` skills ignore equipped purify sword.
    let mut bad_purify = physical(100.);
    bad_purify.packets.push(jewellery(
        "bad_ring",
        &[(
            "local_weapon_purifies_corpse_on_killing_blow_chance_%",
            100.,
        )],
    ));
    assert_rejected_stat(
        &pack_eval(bad_purify, &[MainHandAvgHit]),
        "unexecuted_mod_key",
        "local_weapon_purifies_corpse_on_killing_blow_chance_%",
    );
    let mut spell_with_sword = boom.clone();
    spell_with_sword.active_skill_types = vec!["Spell".into()];
    spell_with_sword.spell_base = Some(spell(&[DamageType::Fire], 100.));
    let r_spell_purify = checked(pack_eval(spell_with_sword, &[MainHandAvgHit]));
    assert!(!r_spell_purify.skill_use.contains_key("purify_on_kill_pct"));
    assert!(
        !r_spell_purify
            .skill_use
            .contains_key("purify_explode_life_pct")
    );
    let mut unarmed_with_sword = boom;
    unarmed_with_sword.attack_base = Some(vec![main_hand(100., 1., 5.)]);
    let r_unarmed_purify = checked(pack_eval(unarmed_with_sword, &[MainHandAvgHit]));
    assert!(
        !r_unarmed_purify
            .skill_use
            .contains_key("purify_on_kill_pct")
    );
    assert!(
        !r_unarmed_purify
            .skill_use
            .contains_key("purify_explode_life_pct")
    );

    // 2. Sitting Duck (`pin9`), Greater Arcana free upfront spell interval, and `complex_mechanic` exclusions.
    let mut duck = physical_with(
        100.,
        "duck",
        &[
            (
                "enemies_are_maimed_for_x_seconds_after_becoming_unpinned",
                4.,
            ),
            ("attack_damage_+%_vs_maimed_enemies", 40.),
        ],
    );
    let r_duck_idle = checked(pack_eval(duck.clone(), &[MainHandAvgHit]));
    approx(r_duck_idle.skill_use["maim_after_unpin_seconds"], 4.);
    approx(r_duck_idle.metrics[&MainHandAvgHit], 100.);
    set_var(&mut duck, SecondsSinceEnemyUnpinned, 2.);
    approx(
        checked(pack_eval(duck.clone(), &[MainHandAvgHit])).metrics[&MainHandAvgHit],
        140.,
    );
    let mut duck_pinned = duck.clone();
    activate(&mut duck_pinned, EnemyPinned);
    approx(
        checked(pack_eval(duck_pinned, &[MainHandAvgHit])).metrics[&MainHandAvgHit],
        100.,
    );
    set_var(&mut duck, SecondsSinceEnemyUnpinned, 4.);
    approx(
        checked(pack_eval(duck, &[MainHandAvgHit])).metrics[&MainHandAvgHit],
        100.,
    );

    let arcana_stat = "next_spell_you_cast_yourself_ignores_upfront_skill_costs_every_x_ms";
    let mut arcana = fire_spell();
    add_stat(&mut arcana, "arcana", arcana_stat, 7000.);
    let r_arcana = checked(pack_eval(arcana.clone(), &[MainHandAvgHit]));
    approx(
        r_arcana.skill_use["free_upfront_spell_interval_seconds"],
        7.,
    );
    for ineligible_types in [
        &["Spell", "Triggered"][..],
        &["Spell", "UsedByProxy"][..],
        &["Spell", "SummonsTotem"][..],
        &["Spell", "Persistent", "HasReservation"][..],
    ] {
        let mut ineligible = arcana.clone();
        ineligible.active_skill_types = ineligible_types.iter().map(|&s| s.into()).collect();
        assert!(
            !checked(pack_eval(ineligible, &[MainHandAvgHit]))
                .skill_use
                .contains_key("free_upfront_spell_interval_seconds")
        );
    }
    let mut arcana_atk = physical_with(100., "arcana", &[(arcana_stat, 7000.)]);
    arcana_atk.active_skill_types = ["Attack", "Melee"].map(String::from).into();
    assert!(
        !checked(pack_eval(arcana_atk, &[MainHandAvgHit]))
            .skill_use
            .contains_key("free_upfront_spell_interval_seconds")
    );

    let deferred_w2a = [
        "gain_X_killstreak_per_monster_power_on_kill",
        "gain_X_reapers_touch_per_monster_power_of_slain_rare_or_unique_enemies",
        "grant_agility_for_X_units_travelled_on_landing",
        "enemies_in_your_presence_gain_a_stack_of_gruelling_madness_every_second",
        "the_wendigo_manifests_every_x_seconds",
        "the_wendigo_manifests_+%_faster_per_enemy_power_in_your_presence",
        "the_wendigo_manifestation_delay_randomisation_ms",
        "has_unique_fire_shrine_effect",
        "has_unique_cold_shrine_effect",
        "has_unique_lightning_shrine_effect",
    ];
    let mut w2a_complex = physical_with(100., "ok", &[("damage_+%", 25.)]);
    add_passives(&mut w2a_complex, "complex", &deferred_w2a.map(|s| (s, 1.)));
    let r_w2a_complex = pack_eval(w2a_complex, &[MainHandAvgHit]);
    approx(r_w2a_complex.metrics[&MainHandAvgHit], 125.);
    for stat in deferred_w2a {
        assert_rejected_stat(&r_w2a_complex, "complex_mechanic", stat);
    }
}

const ENDGAME_SWORD: &str =
    "Metadata/Items/Weapons/OneHandWeapons/OneHandSwords/FourOneHandSword10Endgame";

fn with_sword(mut b: BuildSpec) -> BuildSpec {
    b.weapons = vec![main_hand(100., 1., 0.)];
    b.equipped_bases = vec![(WeaponMain, ENDGAME_SWORD.into())];
    b.skip_base_implicits = true;
    b
}

#[test]
fn wave2b_sand_disks_and_blade_plunge() {
    let creator = pack_eval(
        with_sword(skill("SandblastPlayer", 20)),
        &[MainHandAvgHit, HitDps],
    );
    approx(creator.metrics[&MainHandAvgHit], 0.);
    approx(creator.metrics[&HitDps], 0.);
    assert!(!creator.skill_use.contains_key("hit_rate"));
    let disk = with_sword(level_20_part("SandblastPlayer", 1));
    let report = pack_eval(disk, &[MainHandAvgHit, HitDps, CombinedAps]);
    approx(report.skill_use["hit_rate"], 1000. / 150.);
    assert!(report.metrics[&MainHandAvgHit] > 0.);
    approx(
        report.metrics[&HitDps],
        report.metrics[&MainHandAvgHit] * 1000. / 150.,
    );
    assert!(report.metrics[&CombinedAps] < report.skill_use["hit_rate"]);
    // CyclonePlayer set 0 (CreatesSandDisk) + set 1 (CycloneSandPlayer).
    let sd0 = with_sword(skill("CyclonePlayer", 20));
    let sd1 = with_sword(level_20_part("CyclonePlayer", 1));
    let r_sd1_base = pack_eval(sd1.clone(), &[MainHandAvgHit, AreaOfEffect]);
    approx(r_sd1_base.metrics[&AreaOfEffect], 100.0);
    approx(r_sd1_base.skill_use["sand_disk_radius_m"], 0.9);
    // Final area has +150% more area -> floor(9 * sqrt(2.5)) / 10 = 1.4m.
    approx(r_sd1_base.skill_use["sand_disk_final_radius_m"], 1.4);
    assert!(!r_sd1_base.skill_use.contains_key("unresisted_life_leech"));

    // BladePlungePlayer set 4 (BladePlungeSandDisksPlayer): base_r = 18, +100% final area.
    let bp4 = with_sword(level_20_part("BladePlungePlayer", 4));
    let r_bp4 = pack_eval(bp4, &[MainHandAvgHit, AreaOfEffect]);
    approx(r_bp4.skill_use["sand_disk_radius_m"], 1.8);
    approx(r_bp4.skill_use["sand_disk_final_radius_m"], 2.5);

    // Negative sand_disk_final_area_of_effect_+%_final shrinks final radius below base radius.
    let mut sd1_shrink = sd1.clone();
    sd1_shrink.packets.push(common::skill_pkt(
        "neg_final_area",
        "CyclonePlayer",
        &[("sand_disk_final_area_of_effect_+%_final", -200.)],
    ));
    let r_sd1_shrink = pack_eval(sd1_shrink, &[MainHandAvgHit]);
    assert!(
        !r_sd1_shrink
            .coverage_gate
            .unsupported
            .iter()
            .any(|u| u.stat_id == "sand_disk_final_area_of_effect_+%_final")
    );
    assert!(
        r_sd1_shrink.skill_use["sand_disk_final_radius_m"]
            < r_sd1_shrink.skill_use["sand_disk_radius_m"]
    );
    approx(r_sd1_shrink.skill_use["sand_disk_final_radius_m"], 0.6);

    let sd_mods = [
        ("sand_disk_area_of_effect_+%", 50.),
        ("sand_disks_are_vampiric", 1.),
        ("sand_disk_damage_+%_final_against_frozen_enemies", 40.),
    ];
    let mut sd1_mod = sd1.clone();
    add_passives(&mut sd1_mod, "sd", &sd_mods);
    let r_sd1_unfrozen = pack_eval(sd1_mod.clone(), &[MainHandAvgHit, AreaOfEffect]);
    assert!(
        r_sd1_unfrozen
            .relevant_conditions
            .contains(&ConditionKey::EnemyFrozen)
    );
    approx(r_sd1_unfrozen.metrics[&AreaOfEffect], 150.0);
    // area_radius truncates sqrt(area) to 0.01 before multiplying:
    // floor(9 * 1.22) / 10 = 1.0m; floor(9 * 1.93) / 10 = 1.7m.
    approx(r_sd1_unfrozen.skill_use["sand_disk_radius_m"], 1.0);
    approx(r_sd1_unfrozen.skill_use["sand_disk_final_radius_m"], 1.7);
    // Vampiric Sand Disks: 30% more Physical damage and 30% Physical Attack Life Leech.
    approx(
        r_sd1_unfrozen.metrics[&MainHandAvgHit],
        r_sd1_base.metrics[&MainHandAvgHit] * 1.30,
    );
    let mut sd1_ref_leech = sd1;
    add_passives(&mut sd1_ref_leech, "ref", &[(PHYS_LEECH, 3000.)]);
    let ref_leech = pack_eval(sd1_ref_leech, &[MainHandAvgHit]).skill_use["unresisted_life_leech"];
    approx(
        r_sd1_unfrozen.skill_use["unresisted_life_leech"],
        ref_leech * 1.30,
    );

    activate(&mut sd1_mod, ConditionKey::EnemyFrozen);
    let r_sd1_frozen = pack_eval(sd1_mod, &[MainHandAvgHit]);
    approx(
        r_sd1_frozen.metrics[&MainHandAvgHit],
        r_sd1_unfrozen.metrics[&MainHandAvgHit] * 1.40,
    );

    // Set 0 (CreatesSandDisk) surfaces Sand Disk summary without altering set 0's own slash hit.
    let r_sd0_base = pack_eval(sd0.clone(), &[MainHandAvgHit]);
    let mut sd0_mod = sd0;
    add_passives(&mut sd0_mod, "sd", &sd_mods);
    activate(&mut sd0_mod, ConditionKey::EnemyFrozen);
    let r_sd0_mod = pack_eval(sd0_mod, &[MainHandAvgHit]);
    approx(
        r_sd0_mod.metrics[&MainHandAvgHit],
        r_sd0_base.metrics[&MainHandAvgHit],
    );
    approx(r_sd0_mod.skill_use["sand_disk_area_mult"], 150.);
    approx(r_sd0_mod.skill_use["sand_disk_vampiric_phys_more_pct"], 30.);
    approx(
        r_sd0_mod.skill_use["sand_disk_vampiric_life_leech_pct"],
        30.,
    );
    approx(r_sd0_mod.skill_use["sand_disk_damage_mult"], 140.);
    assert!(
        r_sd0_mod
            .relevant_conditions
            .contains(&ConditionKey::EnemyFrozen)
    );

    // Ineligible non-Sand-Disk skill is completely unaffected and does not expose EnemyFrozen.
    let mut non_sd = skill("IceShotPlayer", 20);
    common::equip_bow(&mut non_sd);
    let base_ice = pack_eval(non_sd.clone(), &[MainHandAvgHit, AreaOfEffect]);
    add_passives(&mut non_sd, "sd", &sd_mods);
    let mod_ice_unfrozen = pack_eval(non_sd.clone(), &[MainHandAvgHit, AreaOfEffect]);
    assert!(
        !mod_ice_unfrozen
            .relevant_conditions
            .contains(&ConditionKey::EnemyFrozen)
    );
    activate(&mut non_sd, ConditionKey::EnemyFrozen);
    let mod_ice = pack_eval(non_sd, &[MainHandAvgHit, AreaOfEffect]);
    approx(
        mod_ice.metrics[&MainHandAvgHit],
        base_ice.metrics[&MainHandAvgHit],
    );
    approx(
        mod_ice.metrics[&AreaOfEffect],
        base_ice.metrics[&AreaOfEffect],
    );
    assert!(!mod_ice.skill_use.contains_key("unresisted_life_leech"));
    assert!(!mod_ice.skill_use.contains_key("sand_disk_area_mult"));
}

#[test]
fn movement_charge_uses_complete_steps_and_caps_before_granting_chains() {
    let mut shot = skill("IceShotPlayer", 20);
    common::equip_bow(&mut shot);
    let run = |b| pack_eval(b, &[MainHandAvgHit, ProjectileChains]);
    let base = run(shot.clone());
    link_main_support(&mut shot, "SupportVoltPlayer");
    let missing = run(shot.clone());
    let moved = ScenarioVar::MetresMovedSinceLastUse;
    assert!(missing.relevant_vars.contains(&moved));
    assert_reason(
        &missing,
        "missing_scenario_input:metres_moved_since_last_use",
    );
    approx(
        missing.metrics[&MainHandAvgHit],
        base.metrics[&MainHandAvgHit],
    );
    for (metres, mult, chains) in [
        (0., 1., 0.),
        (2.49, 1., 0.),
        (2.5, 1.1, 0.),
        (9.99, 1.3, 0.),
        (10., 1.4, 1.),
        (100., 1.4, 1.),
    ] {
        set_var(&mut shot, moved, metres);
        let hit = run(shot.clone());
        assert_same_unsupported(&hit, &base);
        approx(
            hit.metrics[&MainHandAvgHit],
            base.metrics[&MainHandAvgHit] * mult,
        );
        approx(
            hit.metrics[&ProjectileChains],
            base.metrics[&ProjectileChains] + chains,
        );
    }
}

#[test]
fn wave2b_twister_and_wind_elemental_ground() {
    let mut twister = skill("TwisterPlayer", 20);
    twister.weapons = vec![main_hand(100., 1., 0.)];
    twister.equipped_bases = vec![(WeaponMain, BASIC_SPEAR.into())];
    twister.skip_base_implicits = true;
    let r_tw_base = checked(pack_eval(
        twister.clone(),
        &[MainHandAvgHit, ProjectileCount, MeleeRange],
    ));
    assert!(
        r_tw_base
            .relevant_conditions
            .contains(&ConditionKey::EnemyOnIgnitedGround)
    );
    assert!(
        r_tw_base
            .relevant_vars
            .contains(&ScenarioVar::WhirlwindStages)
    );
    approx(r_tw_base.skill_use["twister_base_speed_mps"], 3.);
    approx(r_tw_base.skill_use["bounce_check_angle_degrees"], 360.);
    approx(
        r_tw_base.skill_use["minimum_projectile_spread_degrees"],
        15.,
    );
    approx(r_tw_base.skill_use["multiple_charges_per_action"], 1.);
    // BASIC_SPEAR base range 15 dm + main_hand_weapon_range_+ 65 dm = 80 dm (8.0 m).
    approx(r_tw_base.metrics[&MeleeRange], 80.);
    approx(r_tw_base.skill_use["main_strike_range_m"], 8.);
    approx(r_tw_base.metrics[&ProjectileCount], 1.);

    // Dual-wielding spears applies main_hand_weapon_range_+ only to WeaponMain, never WeaponOff.
    let mut tw_dw = twister.clone();
    tw_dw.equipped_bases.push((WeaponOff, BASIC_SPEAR.into()));
    let r_tw_dw = checked(pack_eval(tw_dw, &[MeleeRange]));
    approx(r_tw_dw.skill_use["main_strike_range_m"], 8.);
    approx(r_tw_dw.skill_use["off_strike_range_m"], 1.5);

    // Whirlwind stages (0..=3): +1 projectile and +80% more damage per stage, clamped at 3 stages.
    for (stages, expected_proj, expected_mult) in [(0., 1., 1.0), (2., 3., 2.6), (5., 4., 3.4)] {
        let mut tw_stage = twister.clone();
        set_var(&mut tw_stage, ScenarioVar::WhirlwindStages, stages);
        let r_stage = checked(pack_eval(
            tw_stage,
            &[MainHandAvgHit, ProjectileCount, CombinedDps, HitDps],
        ));
        approx(r_stage.metrics[&HitDps], r_stage.metrics[&MainHandAvgHit]);
        approx(r_stage.metrics[&ProjectileCount], expected_proj);
        approx(
            r_stage.metrics[&MainHandAvgHit],
            r_tw_base.metrics[&MainHandAvgHit] * expected_mult,
        );
    }

    let mut quality = twister.clone();
    quality.skill_quality = 20;
    let extra = checked(pack_eval(quality, &[ProjectileCount, MainHandAvgHit]));
    approx(extra.metrics[&ProjectileCount], 1.2);
    approx(
        extra.metrics[&MainHandAvgHit],
        r_tw_base.metrics[&MainHandAvgHit],
    );

    let mut invalid = twister.clone();
    set_var(&mut invalid, ScenarioVar::WhirlwindStages, 1.5);
    let result = pack_eval(invalid, &[MainHandAvgHit]);
    assert_reason(&result, "invalid_event_input");
    approx(
        result.metrics[&MainHandAvgHit],
        r_tw_base.metrics[&MainHandAvgHit],
    );
    let mut tw_ign = twister.clone();
    activate(&mut tw_ign, ConditionKey::EnemyOnIgnitedGround);
    let r_tw_ign = checked(pack_eval(tw_ign, &[MainHandAvgHit]));
    approx(
        r_tw_ign.metrics[&MainHandAvgHit],
        r_tw_base.metrics[&MainHandAvgHit] * 1.50,
    );

    let wind_chances = [
        (
            "wind_skills_count_as_empowered_by_ignited_ground_chance_%",
            40.,
        ),
        (
            "wind_skills_count_as_empowered_by_chilled_ground_chance_%",
            30.,
        ),
        (
            "wind_skills_count_as_empowered_by_shocked_ground_chance_%",
            20.,
        ),
    ];
    let mut tw_wind = twister;
    add_passives(&mut tw_wind, "wind", &wind_chances);
    let r_tw_wind = checked(pack_eval(tw_wind.clone(), &[MainHandAvgHit]));
    // Expected extra elemental gain: 50% * (0.40 + 0.30 + 0.20) = 45%.
    approx(
        r_tw_wind.metrics[&MainHandAvgHit],
        r_tw_base.metrics[&MainHandAvgHit] * 1.45,
    );
    approx(r_tw_wind.skill_use["wind_ignited_ground_boost_pct"], 40.);
    approx(r_tw_wind.skill_use["wind_chilled_ground_boost_pct"], 30.);
    approx(r_tw_wind.skill_use["wind_shocked_ground_boost_pct"], 20.);
    // Active Ignited Ground overrides Fire weight to 1.0 without double-counting: 50% * (1.0 + 0.3 + 0.2) = 75%.
    activate(&mut tw_wind, ConditionKey::EnemyOnIgnitedGround);
    approx(
        checked(pack_eval(tw_wind, &[MainHandAvgHit])).metrics[&MainHandAvgHit],
        r_tw_base.metrics[&MainHandAvgHit] * 1.75,
    );

    // Non-Wind skill gets no wind ground boost.
    let mut non_wind = skill("IceShotPlayer", 20);
    common::equip_bow(&mut non_wind);
    let base_ice = pack_eval(non_wind.clone(), &[MainHandAvgHit]);
    add_passives(&mut non_wind, "wind", &wind_chances);
    let r_nw = pack_eval(non_wind, &[MainHandAvgHit]);
    approx(
        r_nw.metrics[&MainHandAvgHit],
        base_ice.metrics[&MainHandAvgHit],
    );
    assert!(!r_nw.skill_use.contains_key("wind_ignited_ground_boost_pct"));
}

#[test]
fn wave2b_buried_blades_limits_presence_and_galvanising() {
    let mut rain = with_sword(skill("RainOfSteelPlayer", 20));
    let r_rain = pack_eval(rain.clone(), &[MainHandAvgHit]);
    approx(r_rain.skill_use["buried_blade_limit"], 17.);
    rain.allocated_passives.push(32979); // +3 maximum blade pillars
    let r_rain_p = pack_eval(rain, &[MainHandAvgHit]);
    approx(r_rain_p.skill_use["buried_blade_limit"], 20.);

    let mut pillar = with_sword(skill("TriggeredBladePillarPlayer", 20));
    approx(
        pack_eval(pillar.clone(), &[MainHandAvgHit]).skill_use["skill_limit"],
        12.,
    );
    pillar.allocated_passives.push(32979);
    approx(
        pack_eval(pillar, &[MainHandAvgHit]).skill_use["skill_limit"],
        15.,
    );

    // EarthrendPlayer (CreatesBuriedBlades + Limit) accepts Overabundance (`SupportIncreaseLimitPlayer`).
    let er_base = with_sword(skill("EarthrendPlayer", 20));
    let r_er_base = pack_eval(er_base.clone(), &[MainHandAvgHit]);
    approx(r_er_base.skill_use["buried_blade_limit"], 12.);
    let mut er_over = er_base.clone();
    link_main_support(&mut er_over, "SupportIncreaseLimitPlayer");
    let r_er_over = pack_eval(er_over, &[MainHandAvgHit]);
    assert_same_unsupported(&r_er_over, &r_er_base);
    approx(r_er_over.skill_use["buried_blade_limit"], 13.);

    // BladePlungePlayer (CreatesBuriedBlades + Limit) also includes ExtraLimit on buried_blade_limit.
    let bp_base = with_sword(skill("BladePlungePlayer", 20));
    let r_bp_base = pack_eval(bp_base.clone(), &[MainHandAvgHit]);
    let mut bp_over = bp_base;
    link_main_support(&mut bp_over, "SupportIncreaseLimitPlayer");
    let r_bp_over = pack_eval(bp_over, &[MainHandAvgHit]);
    assert_same_unsupported(&r_bp_over, &r_bp_base);
    approx(r_bp_over.skill_use["buried_blade_limit"], 13.);

    // damage_+%_while_blade_pillar_in_presence (passive 2993 = +12%):
    // exposes BladePillarInPresence without leaking Galvanising Blades' NearbyBuriedBlades input.
    let mut pres = er_base;
    pres.allocated_passives.push(2993);
    let r_pres_off = pack_eval(pres.clone(), &[MainHandAvgHit]);
    assert!(
        r_pres_off
            .relevant_conditions
            .contains(&ConditionKey::BladePillarInPresence)
    );
    assert!(
        !r_pres_off
            .relevant_vars
            .contains(&ScenarioVar::NearbyBuriedBlades)
    );
    approx(
        r_pres_off.metrics[&MainHandAvgHit],
        r_er_base.metrics[&MainHandAvgHit],
    );
    let mut pres_cond = pres.clone();
    activate(&mut pres_cond, ConditionKey::BladePillarInPresence);
    approx(
        pack_eval(pres_cond, &[MainHandAvgHit]).metrics[&MainHandAvgHit],
        r_er_base.metrics[&MainHandAvgHit] * 1.12,
    );
    set_var(&mut pres, ScenarioVar::NearbyBuriedBlades, 1.);
    approx(
        pack_eval(pres, &[MainHandAvgHit]).metrics[&MainHandAvgHit],
        r_er_base.metrics[&MainHandAvgHit] * 1.12,
    );

    // Galvanising Blades II (+4% more Melee Weapon damage per NearbyBuriedBlade, max 5 = +20%, radius 2.0m).
    let mut galv = with_sword(skill("EarthrendPlayer", 20));
    link_main_support(&mut galv, "SupportGalvanisingBladesPlayerTwo");
    let r_galv0 = pack_eval(galv.clone(), &[MainHandAvgHit]);
    assert!(
        r_galv0
            .relevant_vars
            .contains(&ScenarioVar::NearbyBuriedBlades)
    );
    approx(r_galv0.skill_use["buried_blade_font_radius_m"], 2.0);
    approx(
        r_galv0.metrics[&MainHandAvgHit],
        r_er_base.metrics[&MainHandAvgHit],
    );
    set_var(&mut galv, ScenarioVar::NearbyBuriedBlades, 3.);
    approx(
        pack_eval(galv.clone(), &[MainHandAvgHit]).metrics[&MainHandAvgHit],
        r_er_base.metrics[&MainHandAvgHit] * 1.12,
    );
    set_var(&mut galv, ScenarioVar::NearbyBuriedBlades, 8.);
    approx(
        pack_eval(galv, &[MainHandAvgHit]).metrics[&MainHandAvgHit],
        r_er_base.metrics[&MainHandAvgHit] * 1.20,
    );

    // Ranged CreatesBuriedBlades skill gets font radius but NOT melee weapon more damage.
    let mut rain_galv = with_sword(skill("RainOfSteelPlayer", 20));
    link_main_support(&mut rain_galv, "SupportGalvanisingBladesPlayerTwo");
    set_var(&mut rain_galv, ScenarioVar::NearbyBuriedBlades, 5.);
    let r_rg = pack_eval(rain_galv, &[MainHandAvgHit]);
    approx(r_rg.skill_use["buried_blade_font_radius_m"], 2.0);
    approx(
        r_rg.metrics[&MainHandAvgHit],
        r_rain.metrics[&MainHandAvgHit],
    );

    // Ineligible non-Buried-Blade melee skill rejects raw Galvanising Blades atomically (no BuffOwner leak).
    let engage_base = with_sword(skill("EngagePlayer", 20));
    let r_eng_base = checked(pack_eval(engage_base.clone(), &[MainHandAvgHit]));
    let mut eng_galv = engage_base;
    eng_galv.packets.push(common::skill_pkt(
        "raw_galv",
        "SupportGalvanisingBladesPlayerTwo",
        &[
            (
                "support_buried_blade_fountain_melee_weapon_damage_+%_final",
                4.,
            ),
            ("buried_blade_damage_font_radius", 20.),
        ],
    ));
    set_var(&mut eng_galv, ScenarioVar::NearbyBuriedBlades, 5.);
    let r_eng_galv = pack_eval(eng_galv, &[MainHandAvgHit]);
    assert_rejected_stat(
        &r_eng_galv,
        "unexecuted_mod_key",
        "buried_blade_damage_font_radius",
    );
    approx(
        r_eng_galv.metrics[&MainHandAvgHit],
        r_eng_base.metrics[&MainHandAvgHit],
    );
}

#[test]
fn wave2b_main_supports_cascade_vampirism_sharpened_blazing_nova() {
    let fb = skill("FrostBombPlayer", 20);
    let r_fb_base = checked(pack_eval(fb.clone(), &[MainHandAvgHit, AreaOfEffect]));
    let mut fb_cas = fb;
    link_main_support(&mut fb_cas, "SupportSpellCascadePlayer");
    let r_fb_cas = checked(pack_eval(fb_cas, &[MainHandAvgHit, AreaOfEffect]));
    approx(r_fb_cas.skill_use["cascades_per_side"], 1.);
    approx(r_fb_cas.skill_use["cascade_side_area_pct"], -20.);
    approx(
        r_fb_cas.metrics[&MainHandAvgHit],
        r_fb_base.metrics[&MainHandAvgHit] * 0.70,
    );
    approx(
        r_fb_cas.metrics[&AreaOfEffect],
        r_fb_base.metrics[&AreaOfEffect] * 0.80,
    );

    // Vampirism (timed 6s) & Sevira's Hunger (unconditional + 10% max life Corrupted Blood on hit).
    let strike = with_sword(skill("EngagePlayer", 20));
    let r_st_base = checked(pack_eval(strike.clone(), &[MainHandAvgHit, MaxLife]));
    let mut strike_ref = strike.clone();
    add_passives(&mut strike_ref, "ref", &[(PHYS_LEECH, 3000.)]);
    let st_ref_leech =
        checked(pack_eval(strike_ref, &[MainHandAvgHit])).skill_use["unresisted_life_leech"];

    let timer = "local_weapon_implicit_strikes_are_vampirically_boosted_once_every_x_ms";
    let mut caster = skill("SparkPlayer", 20);
    caster.equipped_bases.push((
        WeaponMain,
        "Metadata/Items/Weapons/OneHandWeapons/OneHandSwords/FourOneHandSword14Endgame".into(),
    ));
    let cast = pack_eval(caster, &[MainHandAvgHit]);
    assert!(
        !cast
            .coverage_gate
            .unsupported
            .iter()
            .any(|u| u.stat_id == timer)
    );
    assert!(
        !cast
            .relevant_vars
            .contains(&ScenarioVar::SecondsSinceVampiricBoost)
    );
    assert!(
        !cast
            .skill_use
            .contains_key("vampiric_boost_interval_seconds")
    );
    let mut local = strike.clone();
    local
        .packets
        .push(local_roll("sword", WeaponMain, timer, 6000.));
    for (time, multiplier) in [(5.99, 1.), (6., 1.3)] {
        set_var(&mut local, ScenarioVar::SecondsSinceVampiricBoost, time);
        let result = checked(pack_eval(local.clone(), &[MainHandAvgHit]));
        approx(
            result.metrics[&MainHandAvgHit],
            r_st_base.metrics[&MainHandAvgHit] * multiplier,
        );
    }
    local.equipped_bases.push((WeaponOff, ENDGAME_SWORD.into()));
    assert_rejected_stat(
        &pack_eval(local, &[MainHandAvgHit]),
        "unexecuted_mod_key",
        timer,
    );

    let mut st_vamp = strike.clone();
    link_main_support(&mut st_vamp, "SupportVampirismPlayer");
    add_passives(
        &mut st_vamp,
        "boosted_bonus",
        &[("damage_+%_with_empowered_attacks", 20.)],
    );
    let r_vamp_ready = checked(pack_eval(st_vamp.clone(), &[MainHandAvgHit]));
    approx(
        r_vamp_ready.skill_use["vampiric_boost_interval_seconds"],
        6.,
    );
    approx(r_vamp_ready.skill_use["vampiric_boost_active"], 1.);
    assert_eq!(
        r_vamp_ready.scenario_sources[&ScenarioVar::SecondsSinceVampiricBoost],
        pobr_core::ScenarioSource::Assumed
    );
    assert!(
        r_vamp_ready
            .relevant_vars
            .contains(&ScenarioVar::SecondsSinceVampiricBoost)
    );
    // 30% more Phys + 20% increased Empowered Attack damage (derived Boosted -> EmpoweredAttack).
    approx(
        r_vamp_ready.metrics[&MainHandAvgHit],
        r_st_base.metrics[&MainHandAvgHit] * 1.30 * 1.20,
    );
    approx(
        r_vamp_ready.skill_use["unresisted_life_leech"],
        st_ref_leech * 1.30 * 1.20,
    );
    set_var(&mut st_vamp, ScenarioVar::SecondsSinceVampiricBoost, 3.);
    let r_vamp_cd = checked(pack_eval(st_vamp, &[MainHandAvgHit]));
    assert!(!r_vamp_cd.skill_use.contains_key("vampiric_boost_active"));
    approx(
        r_vamp_cd.metrics[&MainHandAvgHit],
        r_st_base.metrics[&MainHandAvgHit],
    );
    assert!(!r_vamp_cd.skill_use.contains_key("unresisted_life_leech"));

    let mut st_sev = strike.clone();
    link_main_support(&mut st_sev, "SupportSevirasHungerPlayer");
    let r_sev = checked(pack_eval(st_sev.clone(), &[MainHandAvgHit, MaxLife]));
    approx(r_sev.skill_use["vampiric_boost_active"], 1.);
    approx(
        r_sev.metrics[&MainHandAvgHit],
        r_st_base.metrics[&MainHandAvgHit] * 1.30,
    );
    approx(
        r_sev.skill_use["unresisted_life_leech"],
        st_ref_leech * 1.30,
    );
    approx(
        r_sev.self_effects["corrupted_blood"]["gained_on_hit"],
        r_sev.metrics[&MaxLife] * 0.10,
    );
    add_passives(
        &mut st_sev,
        "cb_imm",
        &[("cannot_be_inflicted_by_corrupted_blood", 1.)],
    );
    let r_sev_imm = checked(pack_eval(st_sev, &[MainHandAvgHit]));
    approx(
        r_sev_imm.self_effects["corrupted_blood"]["gained_on_hit"],
        0.,
    );

    // Non-hitting poison cloud (`deals_no_hit_damage`) does not trigger self Corrupted Blood on hit.
    let mut cloud = level_20_part("AcidicConcoctionPlayer", 1);
    add_passives(
        &mut cloud,
        "self_cb",
        &[("gain_corrupted_blood_%_maximum_life_on_hit", 10.)],
    );
    let r_cloud = pack_eval(cloud, &[PoisonDps]);
    assert!(
        !r_cloud
            .self_effects
            .get("corrupted_blood")
            .is_some_and(|m| m.contains_key("gained_on_hit"))
    );

    // Vampirism on non-Strike skill fails closed (both gem compatibility and raw support packet).
    let mut bad_vamp = skill("IceShotPlayer", 20);
    common::equip_bow(&mut bad_vamp);
    let mut bad_vamp_gem = bad_vamp.clone();
    link_main_support(&mut bad_vamp_gem, "SupportVampirismPlayer");
    assert_rejected_stat(
        &pack_eval(bad_vamp_gem, &[MainHandAvgHit]),
        "inapplicable_support",
        "SupportVampirismPlayer",
    );
    let mut bad_vamp_raw = bad_vamp.clone();
    bad_vamp_raw.packets.push(common::skill_pkt(
        "raw_vamp",
        "SupportVampirismPlayer",
        &[("support_vampiric_strikes_empower_after_x_ms", 6000.)],
    ));
    assert_rejected_stat(
        &pack_eval(bad_vamp_raw, &[MainHandAvgHit]),
        "unexecuted_mod_key",
        "support_vampiric_strikes_empower_after_x_ms",
    );

    // Sharpened Blades (+10% gain as Phys per stack, max 3 stacks, 8s duration).
    let mut st_sb = strike.clone();
    link_main_support(&mut st_sb, "SupportSharpenedBladesPlayer");
    let r_sb0 = checked(pack_eval(st_sb.clone(), &[MainHandAvgHit]));
    approx(r_sb0.skill_use["sharpened_blades_duration_seconds"], 8.);
    approx(r_sb0.skill_use["sharpened_blades_max_stacks"], 3.);
    approx(
        r_sb0.metrics[&MainHandAvgHit],
        r_st_base.metrics[&MainHandAvgHit],
    );
    set_var(&mut st_sb, ScenarioVar::SharpenedBladesStacks, 2.);
    approx(
        checked(pack_eval(st_sb.clone(), &[MainHandAvgHit])).metrics[&MainHandAvgHit],
        r_st_base.metrics[&MainHandAvgHit] * 1.20,
    );
    set_var(&mut st_sb, ScenarioVar::SharpenedBladesStacks, 5.);
    approx(
        checked(pack_eval(st_sb, &[MainHandAvgHit])).metrics[&MainHandAvgHit],
        r_st_base.metrics[&MainHandAvgHit] * 1.30,
    );

    // Ineligible non-Melee skill rejects raw Sharpened Blades atomically (no BuffOwner gain leak).
    let r_ice_base = checked(pack_eval(bad_vamp.clone(), &[MainHandAvgHit]));
    let mut ice_sb = bad_vamp;
    ice_sb.packets.push(common::skill_pkt(
        "raw_sb",
        "SupportSharpenedBladesPlayer",
        &[
            (
                "sharpened_blades_gain_%_of_damage_as_physical_on_slicing",
                10.,
            ),
            ("sharpened_blades_duration_ms", 8000.),
            ("sharpened_blades_max_stacks", 3.),
        ],
    ));
    set_var(&mut ice_sb, ScenarioVar::SharpenedBladesStacks, 3.);
    let r_ice_sb = pack_eval(ice_sb, &[MainHandAvgHit]);
    assert_rejected_stat(
        &r_ice_sb,
        "unexecuted_mod_key",
        "sharpened_blades_duration_ms",
    );
    approx(
        r_ice_sb.metrics[&MainHandAvgHit],
        r_ice_base.metrics[&MainHandAvgHit],
    );

    // Blazing Critical (+15% Fire gain with Attacks for 5s on supported skill Crit; inactive on global Crit or Spells).
    let mut st_bc = strike;
    link_main_support(&mut st_bc, "SupportBlazingCriticalPlayer");
    let r_bc_idle = checked(pack_eval(st_bc.clone(), &[MainHandAvgHit]));
    approx(
        r_bc_idle.metrics[&MainHandAvgHit],
        r_st_base.metrics[&MainHandAvgHit],
    );
    assert!(
        r_bc_idle
            .relevant_vars
            .contains(&ScenarioVar::SecondsSinceSupportedCrit)
    );
    assert!(
        !r_bc_idle
            .relevant_vars
            .contains(&ScenarioVar::SecondsSinceCrit)
    );
    assert!(
        !r_bc_idle
            .relevant_conditions
            .contains(&ConditionKey::CritRecently)
    );
    let mut st_bc_recent = st_bc.clone();
    activate(&mut st_bc_recent, ConditionKey::CritRecently);
    approx(
        checked(pack_eval(st_bc_recent, &[MainHandAvgHit])).metrics[&MainHandAvgHit],
        r_st_base.metrics[&MainHandAvgHit],
    );
    let mut st_bc_global = st_bc.clone();
    set_var(&mut st_bc_global, ScenarioVar::SecondsSinceCrit, 1.);
    approx(
        checked(pack_eval(st_bc_global, &[MainHandAvgHit])).metrics[&MainHandAvgHit],
        r_st_base.metrics[&MainHandAvgHit],
    );
    for (age, factor) in [(2., 1.15), (4.99, 1.15), (5., 1.), (5.1, 1.)] {
        set_var(&mut st_bc, ScenarioVar::SecondsSinceSupportedCrit, age);
        approx(
            checked(pack_eval(st_bc.clone(), &[MainHandAvgHit])).metrics[&MainHandAvgHit],
            r_st_base.metrics[&MainHandAvgHit] * factor,
        );
    }
    let arc_base =
        checked(pack_eval(skill("ArcPlayer", 20), &[MainHandAvgHit])).metrics[&MainHandAvgHit];
    let mut arc_bc = skill("ArcPlayer", 20);
    arc_bc.packets.push(common::skill_pkt(
        "blazing_crits",
        "SupportBlazingCriticalPlayer",
        &[
            (
                "support_blazing_crits_gain_%_fire_damage_with_attacks_on_critical_hit",
                15.,
            ),
            ("support_blazing_crits_base_duration_ms", 5000.),
        ],
    ));
    set_var(&mut arc_bc, ScenarioVar::SecondsSinceSupportedCrit, 2.);
    approx(
        checked(pack_eval(arc_bc, &[MainHandAvgHit])).metrics[&MainHandAvgHit],
        arc_base,
    );

    // Nova Projectiles (`projectiles_nova`): modeled on Projectile skill, fails closed on non-Projectile.
    let mut nova_ok = skill("IceShotPlayer", 20);
    common::equip_bow(&mut nova_ok);
    link_main_support(&mut nova_ok, "SupportNovaProjectilesPlayer");
    let r_nova = checked(pack_eval(nova_ok, &[MainHandAvgHit]));
    approx(r_nova.skill_use["projectiles_fire_in_nova"], 1.);
    let mut nova_bad = with_sword(skill("EngagePlayer", 20));
    nova_bad.packets.push(common::skill_pkt(
        "raw_nova",
        "SupportNovaProjectilesPlayer",
        &[("projectiles_nova", 1.)],
    ));
    assert_rejected_stat(
        &pack_eval(nova_bad, &[MainHandAvgHit]),
        "unexecuted_mod_key",
        "projectiles_nova",
    );
}

#[test]
fn wave2b_local_corrupted_blood_jagged_ground_and_parry() {
    // 1. local_inflict_%_of_physical_damage_as_corrupted_blood_on_hit strictly on SelfItem.
    let mut cb_wep = physical(200.);
    cb_wep.packets.push(item_pkt(
        "mh_cb",
        WeaponMain,
        &[(
            "local_inflict_%_of_physical_damage_as_corrupted_blood_on_hit",
            50.,
            true,
        )],
    ));
    let r_cb = checked(eval_build(cb_wep, &[MainHandAvgHit]));
    approx(r_cb.skill_use["corrupted_blood_inflicted_on_hit"], 100.);

    // Dual-wield hand isolation: main hand has 50%, off hand has 0%.
    let mut dw_cb = BuildSpec {
        weapons: vec![
            WeaponSpec {
                slot: WeaponMain,
                ..main_hand(200., 1., 0.)
            },
            WeaponSpec {
                slot: WeaponOff,
                ..main_hand(150., 1., 0.)
            },
        ],
        packets: vec![item_pkt(
            "mh_cb",
            WeaponMain,
            &[(
                "local_inflict_%_of_physical_damage_as_corrupted_blood_on_hit",
                50.,
                true,
            )],
        )],
        ..Default::default()
    };
    let r_dw_cb = checked(eval_build(dw_cb.clone(), &[MainHandAvgHit]));
    approx(r_dw_cb.skill_use["corrupted_blood_inflicted_on_hit"], 100.);
    assert!(
        !r_dw_cb
            .skill_use
            .contains_key("off_hand_corrupted_blood_inflicted_on_hit")
    );

    // Must fail closed if placed on a global Player passive packet.
    dw_cb.packets = vec![passive_pkt(
        "bad_global_cb",
        &[(
            "local_inflict_%_of_physical_damage_as_corrupted_blood_on_hit",
            50.,
        )],
    )];
    assert_rejected_stat(
        &eval_build(dw_cb, &[MainHandAvgHit]),
        "unexecuted_mod_key",
        "local_inflict_%_of_physical_damage_as_corrupted_blood_on_hit",
    );

    // 2. Jagged Ground magnitude (`jagged_ground_effect_+%`: base 40% slow).
    let mut jag = physical(100.);
    jag.allocated_passives.push(2201); // +15% Jagged Ground magnitude
    let r_jag = checked(pack_eval(jag.clone(), &[MainHandAvgHit]));
    approx(r_jag.skill_use["jagged_ground_slow_pct"], 46.);
    activate(&mut jag, ConditionKey::EnemyUnique);
    let r_jag_uniq = checked(pack_eval(jag, &[MainHandAvgHit]));
    assert!(r_jag_uniq.skill_use["jagged_ground_slow_pct"] < 46.);

    // 3. Parry damage (`parry_damage_+%`) and EngagePlayer (`base_cannot_apply_parried` + Frenzy on Parry consume).
    let mut parry = skill("ParryPlayer", 20);
    parry.equipped_bases = vec![(Shield, BASIC_SHIELD.into())];
    parry.skip_base_implicits = true;
    let r_parry_base = pack_eval(parry.clone(), &[MainHandAvgHit]);
    parry.allocated_passives.push(17146); // +20% Parry Damage
    let r_parry_mod = pack_eval(parry, &[MainHandAvgHit]);
    approx(
        r_parry_mod.metrics[&MainHandAvgHit],
        r_parry_base.metrics[&MainHandAvgHit] * 1.20,
    );

    let mut arcane_parry = skill("ArcaneParryExplosionPlayer", 20);
    arcane_parry.equipped_bases = vec![(Shield, BASIC_SHIELD.into())];
    arcane_parry.skip_base_implicits = true;
    let r_ap_base = pack_eval(arcane_parry.clone(), &[MainHandAvgHit]);
    arcane_parry.allocated_passives.push(17146);
    approx(
        pack_eval(arcane_parry, &[MainHandAvgHit]).metrics[&MainHandAvgHit],
        r_ap_base.metrics[&MainHandAvgHit] * 1.20,
    );

    // Non-parry attack is unaffected by parry_damage_+%.
    let mut non_parry = skill("IceShotPlayer", 20);
    common::equip_bow(&mut non_parry);
    let base_np = pack_eval(non_parry.clone(), &[MainHandAvgHit]).metrics[&MainHandAvgHit];
    non_parry.allocated_passives.push(17146);
    approx(
        pack_eval(non_parry, &[MainHandAvgHit]).metrics[&MainHandAvgHit],
        base_np,
    );

    let mut engage = with_sword(skill("EngagePlayer", 20));
    let r_eng = checked(pack_eval(engage.clone(), &[MainHandAvgHit]));
    approx(r_eng.skill_use["cannot_apply_parried"], 1.);
    approx(r_eng.skill_use["frenzy_charges_on_parry_consume"], 3.);
    add_passives(&mut engage, "res", &[("keystone_charge_cycle", 1.)]);
    let r_eng_res = checked(pack_eval(engage, &[MainHandAvgHit]));
    approx(r_eng_res.skill_use["power_charges_on_parry_consume"], 3.);
}

#[test]
fn wave2b_charges_bear_stance_dual_wield_ambush_and_flags() {
    // 1. One with the Storm (`9444`): Quarterstaff non-shapeshift skills consuming Power Charges count as +1.
    let mut flicker = skill("FlickerStrikePlayer", 20);
    flicker.weapons = vec![main_hand(100., 1., 0.)];
    flicker.equipped_bases = vec![(WeaponMain, BASIC_QUARTERSTAFF.into())];
    flicker.skip_base_implicits = true;
    set_var(&mut flicker, ScenarioVar::PowerCharges, 2.);
    let r_fl_base = checked(pack_eval(flicker.clone(), &[MainHandAvgHit]));
    // 1 initial + 2 charges * 2 extra flickers = 5 strikes.
    approx(r_fl_base.skill_use["strikes_per_use"], 5.);
    flicker.allocated_passives.push(9444);
    let r_fl_owts = checked(pack_eval(flicker.clone(), &[MainHandAvgHit]));
    // 1 initial + (2 + 1) effective charges * 2 = 7 strikes.
    approx(r_fl_owts.skill_use["effective_power_charges_consumed"], 3.);
    approx(r_fl_owts.skill_use["strikes_per_use"], 7.);

    // 0 Power Charges or CannotConsumeCharges -> no effective consumption emitted.
    let mut fl_zero = flicker.clone();
    set_var(&mut fl_zero, ScenarioVar::PowerCharges, 0.);
    let r_fl_zero = checked(pack_eval(fl_zero, &[MainHandAvgHit]));
    assert!(
        !r_fl_zero
            .skill_use
            .contains_key("effective_power_charges_consumed")
    );
    approx(r_fl_zero.skill_use["strikes_per_use"], 1.);

    let mut fl_blocked = flicker.clone();
    fl_blocked.packets.push(common::skill_pkt(
        "no_consume",
        "FlickerStrikePlayer",
        &[("cannot_consume_power_frenzy_endurance_charges", 1.)],
    ));
    let r_fl_blocked = checked(pack_eval(fl_blocked, &[MainHandAvgHit]));
    assert!(
        !r_fl_blocked
            .skill_use
            .contains_key("effective_power_charges_consumed")
    );

    // Non-Quarterstaff weapon -> no bonus consumption.
    let mut fl_sword = flicker;
    fl_sword.equipped_bases = vec![(WeaponMain, ENDGAME_SWORD.into())];
    let r_fl_sword = checked(pack_eval(fl_sword, &[MainHandAvgHit]));
    assert!(
        !r_fl_sword
            .skill_use
            .contains_key("effective_power_charges_consumed")
    );
    approx(r_fl_sword.skill_use["strikes_per_use"], 5.);

    // Shapeshift skill (`WyvernFlameBreathPlayer`) with Quarterstaff + 9444 must NOT gain extra Power Charge.
    let mut wyvern = skill("WyvernFlameBreathPlayer", 20);
    wyvern.weapons = vec![main_hand(100., 1., 0.)];
    wyvern.equipped_bases = vec![(WeaponMain, BASIC_QUARTERSTAFF.into())];
    wyvern.skip_base_implicits = true;
    wyvern.allocated_passives.push(9444);
    set_var(&mut wyvern, ScenarioVar::PowerCharges, 2.);
    let r_wyvern = pack_eval(wyvern, &[MainHandAvgHit]);
    assert!(
        !r_wyvern
            .skill_use
            .contains_key("effective_power_charges_consumed")
    );

    // 2. BearRampagePlayer: default stance +500ms vs Shapeshifted AND skill_cannot_gain_rage_during_use.
    let mut bear = skill("BearRampagePlayer", 20);
    bear.weapons = vec![main_hand(100., 1., 0.)];
    add_passives(
        &mut bear,
        "bear_mods",
        &[
            ("damage_+%_while_shapeshifted", 50.),
            ("gain_x_rage_on_melee_hit", 5.),
            ("ceaseless_rage_base_rage_regeneration_per_minute", 60.),
            ("gain_x_rage_when_hit", 3.),
        ],
    );
    let r_bear_def = checked(pack_eval(
        bear.clone(),
        &[MainHandAvgHit, CombinedAps, RageOnHit],
    ));
    // All rage sources are blocked during Bear Rampage, while Shapeshifted damage bonus still applies.
    approx(r_bear_def.metrics[&RageOnHit], 0.);
    assert!(!r_bear_def.skill_use.contains_key("rage_gain_on_hit"));
    assert!(!r_bear_def.skill_use.contains_key("rage_per_second"));
    assert!(!r_bear_def.skill_use.contains_key("rage_when_hit"));
    activate(&mut bear, ConditionKey::Shapeshifted);
    let r_bear_sh = checked(pack_eval(bear, &[MainHandAvgHit, CombinedAps]));
    approx(
        r_bear_sh.metrics[&MainHandAvgHit],
        r_bear_def.metrics[&MainHandAvgHit],
    );
    approx(
        1. / r_bear_def.metrics[&CombinedAps] - 1. / r_bear_sh.metrics[&CombinedAps],
        0.5,
    );

    // 3. Dual-wielding while ambushing (`MeleeDaggerDaggerPlayer`):
    // switches from Alternating (1.0x) to Simultaneous (2 * 0.70 = 1.40x HitDps).
    let dagger = "Metadata/Items/Weapons/OneHandWeapons/Daggers/FourDagger1";
    let mut amb = skill("MeleeDaggerDaggerPlayer", 20);
    amb.weapons = vec![
        WeaponSpec {
            slot: WeaponMain,
            ..main_hand(100., 1., 0.)
        },
        WeaponSpec {
            slot: WeaponOff,
            ..main_hand(100., 1., 0.)
        },
    ];
    amb.equipped_bases = vec![(WeaponMain, dagger.into()), (WeaponOff, dagger.into())];
    amb.skip_base_implicits = true;
    let r_amb_off = checked(pack_eval(
        amb.clone(),
        &[MainHandAvgHit, HitDps, CombinedDps],
    ));
    activate(&mut amb, ConditionKey::Ambushing);
    let r_amb_on = checked(pack_eval(amb, &[MainHandAvgHit, HitDps, CombinedDps]));
    approx(
        r_amb_on.metrics[&MainHandAvgHit],
        r_amb_off.metrics[&MainHandAvgHit] * 0.70,
    );
    approx(r_amb_on.metrics[&HitDps], r_amb_off.metrics[&HitDps] * 1.40);
    approx(
        r_amb_on.metrics[&CombinedDps],
        r_amb_off.metrics[&CombinedDps] * 1.40,
    );

    // Single-dagger Ambushing is unaffected (not dual wielding).
    let mut single_dag = skill("MeleeDaggerDaggerPlayer", 20);
    single_dag.weapons = vec![main_hand(100., 1., 0.)];
    single_dag.equipped_bases = vec![(WeaponMain, dagger.into())];
    single_dag.skip_base_implicits = true;
    let r_sd_off = checked(pack_eval(single_dag.clone(), &[MainHandAvgHit, HitDps]));
    activate(&mut single_dag, ConditionKey::Ambushing);
    let r_sd_on = checked(pack_eval(single_dag, &[MainHandAvgHit, HitDps]));
    approx(
        r_sd_on.metrics[&MainHandAvgHit],
        r_sd_off.metrics[&MainHandAvgHit],
    );
    approx(r_sd_on.metrics[&HitDps], r_sd_off.metrics[&HitDps]);

    // 4. Skill flags & honest classifications.
    let mut bell = skill("TempestBellPlayer", 20);
    bell.weapons = vec![main_hand(100., 1., 0.)];
    bell.equipped_bases = vec![(WeaponMain, BASIC_QUARTERSTAFF.into())];
    bell.skip_base_implicits = true;
    let r_bell = pack_eval(bell, &[MainHandAvgHit]);
    approx(r_bell.skill_use["skill_cannot_be_stunned"], 1.);

    let mut inf = with_sword(skill("InfernalStepPlayer", 20));
    let r_inf = pack_eval(inf.clone(), &[MainHandAvgHit]);
    approx(r_inf.skill_use["ignores_proximity_shield"], 1.);

    // Sanguimancy (8415): life_remnants_gain_per_globe=1 is resolved cleanly as skill-grant marker.
    inf.allocated_passives.push(8415);
    let r_sang = pack_eval(inf, &[MainHandAvgHit]);
    assert!(
        !r_sang
            .coverage_gate
            .unsupported
            .iter()
            .any(|u| u.stat_id == "life_remnants_gain_per_globe"),
        "Sanguimancy marker should resolve cleanly: {:?}",
        r_sang.coverage_gate.unsupported
    );

    // Honest classifications: As the Whispers Demand, Gemling Thaumaturgy, Historic Abyss jewels.
    let mut whispers = physical(100.);
    whispers.allocated_passives.push(30233);
    assert_rejected_stat(
        &pack_eval(whispers, &[MainHandAvgHit]),
        "in_game_random_effect",
        "head_hunt_without_a_corpse",
    );

    let mut thaum = physical(100.);
    thaum.allocated_passives.extend([14429, 56666]);
    let r_thaum = pack_eval(thaum, &[MainHandAvgHit]);
    assert_rejected_stat(
        &r_thaum,
        "complex_mechanic",
        "ascendancy_gemling_enable_thaumaturgy_quality_stats",
    );
    assert_rejected_stat(
        &r_thaum,
        "complex_mechanic",
        "ascendancy_gemling_charge_generator_buff_display",
    );

    let mut abyss = physical(100.);
    add_passives(
        &mut abyss,
        "abyss",
        &[
            (
                "local_historic_abyss_jewel_conquered_attribute_passives_grant_strength",
                5.,
            ),
            (
                "local_historic_abyss_jewel_conquered_small_passives_grant_life_regen_rate_+%",
                1.,
            ),
        ],
    );
    let r_abyss = eval_build(abyss, &[MainHandAvgHit]);
    assert_rejected_stat(
        &r_abyss,
        "unmodeled_alternate_tree",
        "local_historic_abyss_jewel_conquered_attribute_passives_grant_strength",
    );
    assert_rejected_stat(
        &r_abyss,
        "unmodeled_alternate_tree",
        "local_historic_abyss_jewel_conquered_small_passives_grant_life_regen_rate_+%",
    );
}

#[test]
fn wave2b_mod_key_is_executed_on_rejects_mismatched_modes_and_targets() {
    use {AggMode as M, ModKey as K, TagMask as T, TargetSel as S};
    assert!(K::Life.is_executed_on(S::Minion, M::Inc, T::OFFERING));
    assert!(!K::Life.is_executed_on(S::Player, M::Inc, T::OFFERING));
    assert!(!K::Damage.is_executed_on(S::Player, M::Inc, T::OFFERING));
    assert!(!K::BuffEffect.is_executed_on(S::Player, M::Base, T::OFFERING));
    assert!(!K::SkillDuration.is_executed_on(S::Player, M::Inc, T::OFFERING | T::STORM));
    // Exact mode/target combinations accepted by live calc/ consumers.
    assert!(K::ParryDamage.is_executed_on(S::Player, M::Inc, T::NONE));
    assert!(K::CascadeSideArea.is_executed_on(S::SupportedSkill, M::Inc, T::SPELL));
    assert!(K::SandDiskDamage.is_executed_on(S::Player, M::More, T::NONE));
    assert!(K::SandDiskArea.is_executed_on(S::Player, M::Inc, T::NONE));
    assert!(K::SandDiskArea.is_executed_on(S::Player, M::More, T::NONE));
    assert!(K::JaggedGroundEffect.is_executed_on(S::Player, M::Inc, T::NONE));
    assert!(K::JaggedGroundEffect.is_executed_on(S::Player, M::More, T::NONE));
    assert!(K::CorruptedBloodOnHitPct.is_executed_on(S::SelfItem, M::Base, T::PHYS));
    assert!(K::CorruptedBloodOnHitPct.is_executed_on(S::SelfItem, M::Base, T::ATTACK));
    assert!(K::CorruptedBloodOnHitPct.is_executed_on(S::Player, M::Base, T::ATTACK));
    assert!(K::AncestralInterval.is_executed_on(S::SelfItem, M::Base, T::STRIKE));
    assert!(K::Flag(FlagId::LuckyDamage).is_executed_on(S::SelfItem, M::Flag, T::ATTACK));
    assert!(K::Flag(FlagId::SimultaneousWhenAmbushing).is_executed_on(
        S::SupportedSkill,
        M::Flag,
        T::NONE
    ));
    // GA2 #5: weapon-local keys/flags accepted on `SelfItem` and Wave 2C keys accepted on `SupportedSkill`.
    for (key, target, mode, req) in [
        (K::LocalWeaponPhysPct, S::SelfItem, M::Inc, T::NONE),
        (
            K::LocalBaseSplit(DamageType::Fire),
            S::SelfItem,
            M::Base,
            T::ATTACK,
        ),
        (K::MeleeRange, S::SelfItem, M::Base, T::NONE),
        (K::MeleeRange, S::SelfItem, M::Inc, T::NONE),
        (K::Buildup, S::SelfItem, M::Inc, T::STUN | T::ATTACK),
        (K::ImpalesOnHit, S::SelfItem, M::Base, T::ATTACK),
        (K::LocalWeaponRallyPct, S::SelfItem, M::Base, T::NONE),
        (K::LocalWeaponPurifyPct, S::SelfItem, M::Base, T::NONE),
        (K::Penetration, S::SelfItem, M::Base, T::ELEM),
        (
            K::OnKillChance,
            S::SelfItem,
            M::Base,
            T::ATTACK | T::ONSLAUGHT,
        ),
        (K::Flag(FlagId::AlwaysHit), S::SelfItem, M::Flag, T::NONE),
        (
            K::Flag(FlagId::MinOrMaxDamage),
            S::SelfItem,
            M::Flag,
            T::FIRE,
        ),
        (K::CursePacifyPct, S::SupportedSkill, M::Base, T::CURSE),
        (K::CursePacifyImmunity, S::SupportedSkill, M::Base, T::CURSE),
        (K::HexTransferTargets, S::SupportedSkill, M::Base, T::CURSE),
        (
            K::CriticalWeaknessOnHit,
            S::SupportedSkill,
            M::Base,
            T::NONE,
        ),
        (K::StormBaseSpeed, S::SupportedSkill, M::Base, T::STORM),
        (K::StormSpeed, S::SupportedSkill, M::More, T::STORM),
        (K::GroundDuration, S::SupportedSkill, M::Inc, T::NONE),
        (
            K::GroundRadiusGrowthPerSec,
            S::SupportedSkill,
            M::Base,
            T::NONE,
        ),
        (
            K::GroundRadiusGrowthMax,
            S::SupportedSkill,
            M::Base,
            T::NONE,
        ),
        (K::CorpseConsumeRadius, S::SupportedSkill, M::Base, T::NONE),
        (K::MaxCorpsesPerUse, S::SupportedSkill, M::Base, T::NONE),
        (
            K::StackLimit(ScenarioVar::SharpenedBladesStacks),
            S::SupportedSkill,
            M::Base,
            T::NONE,
        ),
        (K::PoisonReapplyChance, S::Player, M::Base, T::POISON),
        (
            K::NamedBuffDuration(pobr_core::rules::NamedBuff::OverflowingChalice),
            S::SupportedSkill,
            M::Base,
            T::NONE,
        ),
        (K::ExcessHitToCritPct, S::Player, M::Base, T::ATTACK),
        (
            K::WeaponItemAccuracyToPhysPct,
            S::Player,
            M::Base,
            T::ATTACK | T::WEAPON,
        ),
    ] {
        assert!(
            key.is_executed_on(target, mode, req),
            "expected ({key:?}, {target:?}, {mode:?}, {req:?}) to be accepted"
        );
    }

    // Mismatched AggMode or TargetSel must fail closed.
    for (key, target, mode, req) in [
        (K::ParryDamage, S::Player, M::Base, T::NONE),
        (K::ParryDamage, S::Player, M::More, T::NONE),
        (K::ParryDamage, S::SelfItem, M::Inc, T::NONE),
        (K::MeleeRange, S::SelfItem, M::More, T::NONE),
        (K::Buildup, S::SelfItem, M::Base, T::STUN | T::ATTACK),
        (K::ImpalesOnHit, S::SelfItem, M::Inc, T::ATTACK),
        (K::ExplodeOnKill(25), S::SelfItem, M::Base, T::CHAOS),
        (
            K::StackLimit(ScenarioVar::ValourStacks),
            S::SelfItem,
            M::Base,
            T::NONE,
        ),
        (
            K::StackLimit(ScenarioVar::SharpenedBladesStacks),
            S::SelfItem,
            M::Base,
            T::NONE,
        ),
        (K::CursePacifyPct, S::SelfItem, M::Base, T::CURSE),
        (K::StormBaseSpeed, S::SelfItem, M::Base, T::STORM),
        (K::CriticalWeaknessOnHit, S::SelfItem, M::Base, T::NONE),
        (K::PoisonReapplyChance, S::Player, M::Inc, T::POISON),
        (K::PoisonReapplyChance, S::Player, M::Base, T::NONE),
        (K::PoisonReapplyChance, S::Minion, M::Base, T::POISON),
        (
            K::NamedBuffDuration(pobr_core::rules::NamedBuff::OverflowingChalice),
            S::SelfItem,
            M::Base,
            T::NONE,
        ),
        (
            K::NamedBuffDuration(pobr_core::rules::NamedBuff::OverflowingChalice),
            S::Minion,
            M::Base,
            T::NONE,
        ),
        (
            K::NamedBuffDuration(pobr_core::rules::NamedBuff::RedbladeFerocity),
            S::SupportedSkill,
            M::Base,
            T::NONE,
        ),
        (
            K::Flag(FlagId::GrantExecutioner),
            S::SelfItem,
            M::Flag,
            T::NONE,
        ),
        (K::Flag(FlagId::AlwaysCrit), S::SelfItem, M::Flag, T::NONE),
        (
            K::Flag(FlagId::DestroyOnKill),
            S::SelfItem,
            M::Flag,
            T::NONE,
        ),
        (
            K::Flag(FlagId::VampiricSandDisks),
            S::SelfItem,
            M::Flag,
            T::NONE,
        ),
        (
            K::Flag(FlagId::VampiricBoost),
            S::SelfItem,
            M::Flag,
            T::NONE,
        ),
        (
            K::Flag(FlagId::AutoInvocation),
            S::SelfItem,
            M::Flag,
            T::NONE,
        ),
        (
            K::Flag(FlagId::GroundCannotTrigger),
            S::SelfItem,
            M::Flag,
            T::NONE,
        ),
        (
            K::Flag(FlagId::StormSpawnsAtCaster),
            S::SelfItem,
            M::Flag,
            T::STORM,
        ),
        (K::CascadeSideArea, S::SupportedSkill, M::Base, T::SPELL),
        (K::CascadeSideArea, S::SupportedSkill, M::More, T::SPELL),
        (K::SandDiskDamage, S::Player, M::Base, T::NONE),
        (K::SandDiskDamage, S::Player, M::Inc, T::NONE),
        (K::SandDiskArea, S::Player, M::Base, T::NONE),
        (K::JaggedGroundEffect, S::Player, M::Base, T::NONE),
        (K::FrenzyOnParryConsume, S::SupportedSkill, M::Inc, T::NONE),
        (K::ExtraChargesConsumed, S::Player, M::Inc, T::POWER),
        (
            K::DefaultStanceAttackTime,
            S::SupportedSkill,
            M::More,
            T::BEAR,
        ),
        (K::SandDiskFinalArea, S::SupportedSkill, M::More, T::NONE),
        (
            K::ElementalGroundGainPct,
            S::SupportedSkill,
            M::Inc,
            T::NONE,
        ),
        (K::WindGroundBoostChance, S::Player, M::Inc, T::FIRE),
        (K::BuriedBladeLimit, S::Player, M::Inc, T::NONE),
        (K::BuriedBladeFontRadius, S::SupportedSkill, M::Inc, T::NONE),
        (K::SpellCascadesPerSide, S::SupportedSkill, M::Inc, T::SPELL),
        (
            K::VampiricBoostInterval,
            S::SupportedSkill,
            M::Inc,
            T::STRIKE,
        ),
        (K::SelfCorruptedBloodOnHitPct, S::Player, M::Inc, T::NONE),
        (
            K::SharpenedBladesDuration,
            S::SupportedSkill,
            M::Inc,
            T::NONE,
        ),
        (K::SandDiskFinalArea, S::SelfItem, M::Base, T::NONE),
        (K::CorruptedBloodOnHitPct, S::SelfItem, M::Base, T::NONE),
        (K::CorruptedBloodOnHitPct, S::Player, M::Base, T::NONE),
        (K::CorruptedBloodOnHitPct, S::SelfItem, M::Inc, T::NONE),
        (
            K::CorruptedBloodOnHitPct,
            S::SupportedSkill,
            M::Base,
            T::ATTACK,
        ),
        (K::CorruptedBloodOnHitPct, S::Minion, M::Base, T::ATTACK),
        (K::AncestralInterval, S::SelfItem, M::Base, T::ATTACK),
        (K::AncestralInterval, S::SelfItem, M::Inc, T::STRIKE),
        (K::Flag(FlagId::LuckyDamage), S::SelfItem, M::Flag, T::NONE),
        (
            K::Flag(FlagId::SimultaneousWhenAmbushing),
            S::SelfItem,
            M::Flag,
            T::NONE,
        ),
        (
            K::Flag(FlagId::SimultaneousWhenAmbushing),
            S::SupportedSkill,
            M::Flag,
            T::ATTACK,
        ),
        (K::FlaskChargeOnKillChance, S::Player, M::Base, T::FLASK),
        (
            K::Flag(FlagId::FlaskAlwaysActive),
            S::Player,
            M::Flag,
            T::NONE,
        ),
        (K::ExcessHitToCritPct, S::SelfItem, M::Base, T::ATTACK),
        (K::ExcessHitToCritPct, S::Minion, M::Base, T::ATTACK),
        (K::ExcessHitToCritPct, S::Player, M::Inc, T::ATTACK),
        (K::ExcessHitToCritPct, S::Player, M::Base, T::NONE),
        (
            K::WeaponItemAccuracyToPhysPct,
            S::SelfItem,
            M::Base,
            T::ATTACK | T::WEAPON,
        ),
        (
            K::WeaponItemAccuracyToPhysPct,
            S::Minion,
            M::Base,
            T::ATTACK | T::WEAPON,
        ),
        (
            K::WeaponItemAccuracyToPhysPct,
            S::Player,
            M::Inc,
            T::ATTACK | T::WEAPON,
        ),
        (
            K::WeaponItemAccuracyToPhysPct,
            S::Player,
            M::Base,
            T::ATTACK,
        ),
    ] {
        assert!(
            !key.is_executed_on(target, mode, req),
            "expected ({key:?}, {target:?}, {mode:?}, {req:?}) to be rejected"
        );
    }
}

#[test]
fn wave2c_curse_supports_and_half_expired_curse_effect() {
    use ConditionKey::{CurseHalfExpired, EnemyCursed, EnemyOutsideCursedGround};
    let run = |b| pack_eval(b, &[HitDps, MainHandAvgHit, MaxLife, MaxMana, MaxEs]);

    // 1. Curse supports: Kalisa's Crescendo + Prolonged Duration II + Hex Bloom, infinite/aura guards.
    let ew = "ElementalWeaknessPlayer";
    let mut curse_b = fire_spell();
    curse_b.active_buffs.push(level_20(ew));
    for sup in [
        "SupportKalisasCrescendoPlayer",
        "ProlongedDurationSupportPlayerTwo",
        "SupportHexBloomPlayer",
    ] {
        link_buff(&mut curse_b, ew, sup);
    }
    let r_curse = checked(run(curse_b.clone()));
    let ew_stats = &r_curse.buff_stats[ew];
    approx(ew_stats["pacify_final_pct"], 30.);
    approx(
        ew_stats["pacify_seconds"],
        ew_stats["duration_seconds"] * 0.30,
    );
    approx(ew_stats["pacify_immunity_seconds"], 8.);
    approx(ew_stats["hex_transfer_targets"], 1.);

    let mut infinite_curse = curse_b.clone();
    add_stat(&mut infinite_curse, "inf_curse", "curses_never_expire", 1.);
    let r_infinite_curse = checked(run(infinite_curse));
    approx(r_infinite_curse.buff_stats[ew]["infinite_duration"], 1.);
    approx(r_infinite_curse.buff_stats[ew]["pacify_final_pct"], 30.);
    approx(r_infinite_curse.buff_stats[ew]["pacify_seconds"], 0.);
    approx(
        r_infinite_curse.buff_stats[ew]["pacify_immunity_seconds"],
        0.,
    );

    let mut aura_kalisa = fire_spell();
    aura_kalisa.active_buffs.push(level_20(ew));
    aura_kalisa
        .meta_links
        .insert(ew.into(), ("BlasphemyPlayer".into(), 20));
    link_buff(&mut aura_kalisa, ew, "SupportKalisasCrescendoPlayer");
    assert_rejected_stat(
        &run(aura_kalisa),
        "unmodeled_buff_support",
        "curse_pacify_for_final_%_of_duration",
    );

    // Main-skill curse with `curse_apply_as_aura` (no `"Aura"` in `skill_types`) also rejects pacify.
    let mut azmeri_aura_curse = skill("AzmeriFabricationDespair", 1);
    azmeri_aura_curse
        .linked_supports
        .push("SupportKalisasCrescendoPlayer".into());
    assert_rejected_stat(
        &run(azmeri_aura_curse),
        "unexecuted_mod_key",
        "curse_pacify_for_final_%_of_duration",
    );

    // 2. Half-expired curse effect: requires expiring curse + EnemyCursed + CurseHalfExpired.
    let mut half_exp = fire_spell();
    half_exp.active_buffs.push(level_20(ew));
    add_stat(
        &mut half_exp,
        "curses5",
        "while_curse_is_50%_expired_curse_effect_+%",
        20.,
    );
    let r_before = checked(run(half_exp.clone()));
    assert!(r_before.relevant_conditions.contains(&CurseHalfExpired));
    assert!(r_before.relevant_conditions.contains(&EnemyCursed));
    activate(&mut half_exp, CurseHalfExpired);
    let r_after = checked(run(half_exp.clone()));
    assert!(
        r_after.metrics[&HitDps] > r_before.metrics[&HitDps],
        "half-expired curse effect should increase fire hit DPS via stronger Elemental Weakness"
    );

    // Whispers of Doom (`keystone_hex_master`) grants +1 curse limit with finite duration,
    // so `CurseHalfExpired` still applies; `curses_never_expire` suppresses it to 0 delta.
    let mut whispers_half = half_exp.clone();
    add_stat(&mut whispers_half, "whispers", "keystone_hex_master", 1.);
    approx(
        checked(run(whispers_half)).metrics[&HitDps],
        r_after.metrics[&HitDps],
    );
    let mut infinite_half = half_exp.clone();
    add_stat(&mut infinite_half, "inf", "curses_never_expire", 1.);
    approx(
        checked(run(infinite_half)).metrics[&HitDps],
        r_before.metrics[&HitDps],
    );

    // Outside Cursed Ground with no external EnemyCursed: curse does not apply, so no boost.
    let mut outside = half_exp;
    link_buff(&mut outside, ew, "SupportCursedGroundPlayer");
    activate(&mut outside, EnemyOutsideCursedGround);
    let mut outside_base = outside.clone();
    outside_base.scenario.conditions.remove(&CurseHalfExpired);
    approx(
        checked(run(outside)).metrics[&HitDps],
        checked(run(outside_base)).metrics[&HitDps],
    );

    // Blasphemy aura curse never expires -> 0 delta from CurseHalfExpired even with EnemyCursed.
    let mut blasphemy_half = fire_spell();
    blasphemy_half.active_buffs.push(level_20(ew));
    blasphemy_half
        .meta_links
        .insert(ew.into(), ("BlasphemyPlayer".into(), 20));
    add_stat(
        &mut blasphemy_half,
        "curses5",
        "while_curse_is_50%_expired_curse_effect_+%",
        20.,
    );
    activate(&mut blasphemy_half, EnemyCursed);
    let r_blasphemy_base = checked(run(blasphemy_half.clone()));
    activate(&mut blasphemy_half, CurseHalfExpired);
    let r_blasphemy_half = checked(run(blasphemy_half.clone()));
    approx(
        r_blasphemy_half.metrics[&HitDps],
        r_blasphemy_base.metrics[&HitDps],
    );

    // GA2 #4: inspecting a Blasphemy-sustained curse as `skill_level` must NOT report
    // `curse_effect_bonus_pct` in `skill_use` (while a manual non-aura curse still does).
    let mut blasphemy_inspect = blasphemy_half;
    blasphemy_inspect.skill_level = Some(level_20(ew));
    let r_blasphemy_inspect = run(blasphemy_inspect.clone());
    assert!(
        !r_blasphemy_inspect
            .skill_use
            .contains_key("curse_effect_bonus_pct")
    );
    blasphemy_inspect.meta_links.clear();
    let r_manual_inspect = run(blasphemy_inspect);
    approx(r_manual_inspect.skill_use["curse_effect_bonus_pct"], 20.);
}

#[test]
fn wave2c_warcry_supports_and_pervasive_profanity() {
    let run = |b| pack_eval(b, &[HitDps, MainHandAvgHit, MaxLife, MaxMana, MaxEs]);

    // Warcries: Echoing Cry, Corrupting Cry I, Paquate's Pact, Exposing Cry fail-closed, Pervasive Profanity.
    for cry in ["InfernalCryPlayer", "WhispersOfTheDamnedPlayer"] {
        let mut cry_b = fire_spell();
        cry_b.active_buffs.push(level_20(cry));
        link_buff(&mut cry_b, cry, "SupportEchoingCryPlayer");
        let r_cry = checked(run(cry_b));
        approx(r_cry.buff_stats[cry]["warcry_echoes"], 2.);
        approx(r_cry.buff_stats[cry]["area_mult"], 50.);
    }
    let mut corrupt_cry = fire_spell();
    corrupt_cry.active_buffs.push(level_20("InfernalCryPlayer"));
    link_buff(
        &mut corrupt_cry,
        "InfernalCryPlayer",
        "SupportCorruptingCryPlayer",
    );
    let r_corrupt = run(corrupt_cry);
    approx(r_corrupt.buff_stats["InfernalCryPlayer"]["area_mult"], 70.);
    common::assert_only_reason(&r_corrupt, "complex_mechanic", 1);
    assert_rejected_stat(
        &r_corrupt,
        "complex_mechanic",
        "warcry_triggers_corrupting_cry",
    );

    let mut paquate = fire_spell();
    paquate.active_buffs.push(level_20("InfernalCryPlayer"));
    link_buff(
        &mut paquate,
        "InfernalCryPlayer",
        "SupportCorruptingCryPlayerThree",
    );
    let r_paquate = run(paquate);
    for stat in [
        "warcry_triggers_paquates_pact",
        "support_corrupting_cry_%_life_cost_per_supported_skill_trigger_or_use_recently_up_to_30%",
    ] {
        assert_rejected_stat(&r_paquate, "complex_mechanic", stat);
    }

    let mut exposing_cry = fire_spell();
    exposing_cry
        .active_buffs
        .push(level_20("InfernalCryPlayer"));
    link_buff(
        &mut exposing_cry,
        "InfernalCryPlayer",
        "SupportExposingCryPlayer",
    );
    assert_rejected_stat(
        &run(exposing_cry),
        "unmodeled_buff_support",
        "all_exposure_on_hit_for_duration_ms",
    );

    for (host, report_id) in [
        ("InfernalCryPlayer", "InfernalCryPlayer"),
        ("HeraldOfChayulaPlayer", "HeraldOfChayulaActivePlayer"),
    ] {
        let mut prof = fire_spell();
        prof.active_buffs.push(level_20(host));
        set_var(&mut prof, ScenarioVar::ConsumedDecay, 100.);
        link_buff(&mut prof, host, "SupportProfanityPlayerTwo");
        let r_prof = checked(run(prof));
        approx(r_prof.buff_stats[report_id]["corpse_consume_radius_m"], 5.);
        approx(r_prof.buff_stats[report_id]["corpse_consume_limit"], 10.);
        assert!(
            !r_prof
                .relevant_vars
                .contains(&ScenarioVar::CorpsesConsumedOnUse)
        );
    }
    // On a Chaos damaging skill, Pervasive Profanity executes all 3 stats and scales with CorpsesConsumedOnUse.
    let mut chaos_prof = skill("HexblastPlayer", 20);
    chaos_prof
        .linked_supports
        .push("SupportProfanityPlayerTwo".into());
    let r_ed_0 = run(chaos_prof.clone());
    assert!(
        !r_ed_0
            .coverage_gate
            .unsupported
            .iter()
            .any(|u| u.instance_id.0.contains("SupportProfanityPlayerTwo")),
        "unexpected Pervasive Profanity unsupported entry: {:?}",
        r_ed_0.coverage_gate.unsupported
    );
    approx(r_ed_0.skill_use["corpse_consume_radius_m"], 5.);
    approx(r_ed_0.skill_use["corpse_consume_limit"], 10.);
    assert!(
        r_ed_0
            .relevant_vars
            .contains(&ScenarioVar::CorpsesConsumedOnUse)
    );
    set_var(&mut chaos_prof, ScenarioVar::CorpsesConsumedOnUse, 6.);
    let r_ed_6 = run(chaos_prof.clone());
    approx(
        r_ed_6.metrics[&MainHandAvgHit],
        r_ed_0.metrics[&MainHandAvgHit] * 1.30,
    );
    set_var(&mut chaos_prof, ScenarioVar::CorpsesConsumedOnUse, 15.);
    approx(
        run(chaos_prof).metrics[&MainHandAvgHit],
        r_ed_0.metrics[&MainHandAvgHit] * 1.50,
    );

    // On Profane Ritual (`Action::Ritual`), Pervasive Profanity's corpse consume limit does not
    // collide with or get overwritten by Ritual's own single-corpse `max_corpses_per_use`.
    let mut ritual_prof = skill("ProfaneRitualPlayer", 20);
    ritual_prof
        .linked_supports
        .push("SupportProfanityPlayerTwo".into());
    let r_ritual_prof = checked(run(ritual_prof));
    approx(r_ritual_prof.skill_use["ritual_limit"], 5.);
    approx(r_ritual_prof.skill_use["max_corpses_per_use"], 1.);
    approx(r_ritual_prof.skill_use["corpse_consume_radius_m"], 5.);
    approx(r_ritual_prof.skill_use["corpse_consume_limit"], 10.);
}

#[test]
fn wave2c_herald_ignite_wind_dancer_impale_and_ambush_supports() {
    use ConditionKey::EnemyFullLife;
    let run = |b| pack_eval(b, &[HitDps, MainHandAvgHit, MaxLife, MaxMana, MaxEs]);

    // 1. Herald of Ash + Ignite III applies faster_burn_% and absorbs inert ignite chance on always_ignite,
    //    while pure chance-only / gain-as-extra supports on Herald of Ash remain fail-closed.
    let ash = "HeraldOfAshPlayer";
    let mut ash_ig = fire_spell();
    ash_ig.active_buffs.push(level_20(ash));
    link_buff(&mut ash_ig, ash, "SupportIgnitePlayerThree");
    let r_ash_ig = checked(run(ash_ig));
    approx(
        r_ash_ig.buff_stats[ash]["ignite_dps_per_100_overkill"],
        49. * 0.2 * 1.3,
    );

    // Stripping `faster_burn_%` from `SupportIgnitePlayer` proves `support_ignition_chance_to_ignite_+%_final`
    // without an active `faster_burn_%` bonus strictly fails closed on `HeraldOfAshPlayer`.
    let mut stripped_pack = (*load_pack()).clone();
    for s in &mut stripped_pack.skill_sets {
        if s.effect_id == "SupportIgnitePlayer" {
            s.constant_stats.retain(|(id, _)| id != "faster_burn_%");
        }
    }
    let mut ash_no_faster = fire_spell();
    ash_no_faster.active_buffs.push(level_20(ash));
    link_buff(&mut ash_no_faster, ash, "SupportIgnitePlayer");
    let r_no_faster = eval_pack(
        &std::sync::Arc::new(stripped_pack),
        ash_no_faster,
        &[HitDps],
    );
    assert_rejected_stat(
        &r_no_faster,
        "unmodeled_buff_support",
        "support_ignition_chance_to_ignite_+%_final",
    );

    for (sup, rejected) in [
        (
            "SupportAddedFireDamagePlayer",
            "non_skill_base_all_damage_%_to_gain_as_fire",
        ),
        (
            "SupportAddedChaosDamagePlayer",
            "non_skill_base_all_damage_%_to_gain_as_chaos",
        ),
        (
            "SupportXophsPyrePlayer",
            "non_skill_base_fire_damage_%_to_gain_as_chaos",
        ),
    ] {
        let mut bad_ash = fire_spell();
        bad_ash.active_buffs.push(level_20(ash));
        link_buff(&mut bad_ash, ash, sup);
        assert_rejected_stat(&run(bad_ash), "unmodeled_buff_support", rejected);
    }

    // 2. Wind Dancer (`TriggeredWindDancerPlayer`) + Impale & Find Weakness (Ambush).
    let wd = "WindDancerPlayer";
    let wd_hit = "TriggeredWindDancerPlayer";
    let mut wd_b = fire_spell();
    wd_b.active_buffs.push(level_20(wd));
    set_var(&mut wd_b, ScenarioVar::WindDancerStacks, 3.);
    link_buff(&mut wd_b, wd, "SupportImpalePlayer");
    link_buff(&mut wd_b, wd, "SupportAmbushPlayer");
    assert_rejected_stat(
        &run(wd_b.clone()),
        "unmodeled_buff_support",
        "inflict_impale_X_times_on_hit",
    );
    common::equip_bow(&mut wd_b);
    let r_wd_off = checked(run(wd_b.clone()));
    approx(r_wd_off.buff_stats[wd_hit]["impales_on_hit"], 1.);
    assert!(r_wd_off.buff_stats[wd_hit]["impale_damage_per_stack"] > 0.);
    approx(r_wd_off.buff_stats[wd_hit]["critical_weakness_on_hit"], 0.);
    assert!(r_wd_off.relevant_conditions.contains(&EnemyFullLife));
    activate(&mut wd_b, EnemyFullLife);
    approx(
        checked(run(wd_b)).buff_stats[wd_hit]["critical_weakness_on_hit"],
        5.,
    );

    // Totem and Trap proxy main skills also inflict and report CriticalWeaknessOnHit.
    for proxy_skill in ["ShockwaveTotemQuakePlayer", "FreezingTrapPlayer"] {
        let mut proxy_cw = skill(proxy_skill, 20);
        proxy_cw.weapons = vec![main_hand(100., 1., 0.)];
        proxy_cw.linked_supports.push("SupportAmbushPlayer".into());
        set_var(&mut proxy_cw, ScenarioVar::TriggerRate, 1.);
        activate(&mut proxy_cw, EnemyFullLife);
        let r_proxy_cw = run(proxy_cw);
        assert!(
            !r_proxy_cw
                .coverage_gate
                .unsupported
                .iter()
                .any(|u| u.instance_id.0.contains("SupportAmbushPlayer")),
            "unexpected SupportAmbushPlayer unsupported on {proxy_skill}: {:?}",
            r_proxy_cw.coverage_gate.unsupported
        );
        approx(r_proxy_cw.skill_use["critical_weakness_on_hit"], 5.);
    }

    // Persistent buff hits carrying local `ImpaleMagnitude` report `impale_magnitude_mult`.
    let mut queen_b = fire_spell();
    common::equip_bow(&mut queen_b);
    queen_b
        .active_buffs
        .push(level_20("QueensProcessionReservationPlayer"));
    let r_queen = run(queen_b);
    approx(
        r_queen.buff_stats["QueensProcessionReservationPlayer"]["impale_magnitude_mult"],
        300.,
    );

    // Secondary hit base Poison / Bleed chance (WindDancerPlayer + one-handed sword):
    // Poison I (40%) vs Poison II (60%), Bleed I (50%) vs Bleed III (100%), plus 0% when
    // ineligible damage type or blocked by CannotBuild, and Contributes re-enabling elemental poison.
    let mut wd_sword = with_sword(fire_spell());
    wd_sword.active_buffs.push(level_20(wd));
    set_var(&mut wd_sword, ScenarioVar::WindDancerStacks, 3.);
    for (sup, key, expected) in [
        ("SupportPoisonPlayer", "poison_chance_pct", 40.),
        ("SupportPoisonPlayerTwo", "poison_chance_pct", 60.),
        ("SupportBleedPlayer", "bleed_chance_pct", 50.),
        ("SupportBleedPlayerThree", "bleed_chance_pct", 100.),
    ] {
        let mut b = wd_sword.clone();
        link_buff(&mut b, wd, sup);
        let r = checked(run(b));
        approx(r.buff_stats[wd_hit][key], expected);
    }
    let mut wd_scaled = wd_sword.clone();
    link_buff(&mut wd_scaled, wd, "SupportPoisonPlayer");
    add_stat(
        &mut wd_scaled,
        "1h_ail",
        "one_handed_attack_ailment_chance_+%",
        50.,
    );
    approx(
        checked(run(wd_scaled)).buff_stats[wd_hit]["poison_chance_pct"],
        60.,
    );

    let mut wd_fire_only = wd_sword.clone();
    add_stat(
        &mut wd_fire_only,
        "phys_to_fire",
        "base_physical_damage_%_to_convert_to_fire",
        100.,
    );
    link_buff(&mut wd_fire_only, wd, "SupportPoisonPlayerTwo");
    link_buff(&mut wd_fire_only, wd, "SupportBleedPlayerThree");
    let r_wd_no_phys = checked(run(wd_fire_only.clone()));
    approx(r_wd_no_phys.buff_stats[wd_hit]["poison_chance_pct"], 0.);
    approx(r_wd_no_phys.buff_stats[wd_hit]["bleed_chance_pct"], 0.);
    add_stat(&mut wd_fire_only, "plague", "all_damage_can_poison", 1.);
    let r_wd_plague = checked(run(wd_fire_only));
    approx(r_wd_plague.buff_stats[wd_hit]["poison_chance_pct"], 60.);
    approx(r_wd_plague.buff_stats[wd_hit]["bleed_chance_pct"], 0.);

    let mut wd_swapped = wd_sword.clone();
    link_buff(&mut wd_swapped, wd, "SupportBleedPlayerThree");
    add_stat(
        &mut wd_swapped,
        "poison_from_bleed",
        "base_poison_chance_is_bleed_chance_instead",
        1.,
    );
    let r_wd_swapped = checked(run(wd_swapped));
    approx(r_wd_swapped.buff_stats[wd_hit]["bleed_chance_pct"], 100.);
    approx(r_wd_swapped.buff_stats[wd_hit]["poison_chance_pct"], 100.);

    let mut wd_blocked = wd_sword;
    link_buff(&mut wd_blocked, wd, "SupportBleedPlayerThree");
    link_buff(&mut wd_blocked, wd, "SupportPoisonPlayerTwo");
    add_passives(
        &mut wd_blocked,
        "no_bld_psn",
        &[("cannot_cause_bleeding", 1.), ("cannot_poison", 1.)],
    );
    let r_wd_blocked = checked(run(wd_blocked));
    approx(r_wd_blocked.buff_stats[wd_hit]["bleed_chance_pct"], 0.);
    approx(r_wd_blocked.buff_stats[wd_hit]["poison_chance_pct"], 0.);

    // CometPlayer + WindDancerPlayer + one-handed sword: weapon local bleed chance (25%) and
    // global explicit poison base (40%) report `{name}_chance_pct` even without linked ailment
    // supports, without spuriously emitting ignite/shock chance keys.
    let mut comet_wd_bleed = with_sword(skill("CometPlayer", 20));
    comet_wd_bleed.active_buffs.push(level_20(wd));
    set_var(&mut comet_wd_bleed, ScenarioVar::WindDancerStacks, 3.);
    comet_wd_bleed.packets.push(local_roll(
        "sword_bleed",
        WeaponMain,
        "local_chance_to_bleed_on_hit_%",
        25.,
    ));
    let r_wd_local_bleed = checked(run(comet_wd_bleed.clone()));
    approx(r_wd_local_bleed.buff_stats[wd_hit]["bleed_chance_pct"], 25.);
    for absent in [
        "poison_chance_pct",
        "ignite_chance_pct",
        "shock_chance_pct",
        "ignite_chance_mult",
        "shock_chance_mult",
    ] {
        assert!(
            !r_wd_local_bleed.buff_stats[wd_hit].contains_key(absent),
            "unexpected {absent} in {:?}",
            r_wd_local_bleed.buff_stats[wd_hit]
        );
    }
    link_buff(&mut comet_wd_bleed, wd, "SupportBleedPlayer");
    approx(
        checked(run(comet_wd_bleed)).buff_stats[wd_hit]["bleed_chance_pct"],
        75.,
    );

    let mut comet_wd_poison = with_sword(skill("CometPlayer", 20));
    comet_wd_poison.active_buffs.push(level_20(wd));
    set_var(&mut comet_wd_poison, ScenarioVar::WindDancerStacks, 3.);
    add_stat(&mut comet_wd_poison, "global_psn", POISON_CHANCE, 40.);
    let r_wd_global_psn = checked(run(comet_wd_poison));
    approx(r_wd_global_psn.buff_stats[wd_hit]["poison_chance_pct"], 40.);
    assert!(
        !r_wd_global_psn.buff_stats[wd_hit].contains_key("bleed_chance_pct"),
        "{:?}",
        r_wd_global_psn.buff_stats[wd_hit]
    );
    assert!(!r_wd_global_psn.buff_stats[wd_hit].contains_key("ignite_chance_pct"));
    assert!(!r_wd_global_psn.buff_stats[wd_hit].contains_key("shock_chance_pct"));

    // Secondary hits honor global explicit `base_chance_to_ignite_%` and `base_chance_to_shock_%`
    // (including additive/multiplicative scaling), while omitting both keys when no explicit base exists.
    let mut comet_wd_elem_no_base = with_sword(skill("CometPlayer", 20));
    comet_wd_elem_no_base.active_buffs.push(level_20(wd));
    set_var(
        &mut comet_wd_elem_no_base,
        ScenarioVar::WindDancerStacks,
        3.,
    );
    add_passives(
        &mut comet_wd_elem_no_base,
        "elem_atk",
        &[
            ("attack_minimum_added_fire_damage", 100.),
            ("attack_maximum_added_fire_damage", 100.),
            ("attack_minimum_added_lightning_damage", 100.),
            ("attack_maximum_added_lightning_damage", 100.),
            ("ignite_chance_+%", 50.),
            ("shock_chance_+%", 50.),
        ],
    );
    let r_wd_elem_no_base = checked(run(comet_wd_elem_no_base));
    for absent in [
        "ignite_chance_pct",
        "shock_chance_pct",
        "ignite_chance_mult",
        "shock_chance_mult",
    ] {
        assert!(
            !r_wd_elem_no_base.buff_stats[wd_hit].contains_key(absent),
            "unexpected {absent} in {:?}",
            r_wd_elem_no_base.buff_stats[wd_hit]
        );
    }

    for (base_pct, inc_pct, expected) in [(100., 0., 100.), (40., 50., 60.)] {
        let mut comet_wd_ign = with_sword(skill("CometPlayer", 20));
        comet_wd_ign.active_buffs.push(level_20(wd));
        set_var(&mut comet_wd_ign, ScenarioVar::WindDancerStacks, 3.);
        add_passives(
            &mut comet_wd_ign,
            "fire_ign",
            &[
                ("attack_minimum_added_fire_damage", 100.),
                ("attack_maximum_added_fire_damage", 100.),
                ("base_chance_to_ignite_%", base_pct),
                ("ignite_chance_+%", inc_pct),
            ],
        );
        let r_wd_ign = checked(run(comet_wd_ign));
        assert!(r_wd_ign.buff_stats[wd_hit]["main_hand_avg_hit"] > 100.);
        approx(r_wd_ign.buff_stats[wd_hit]["ignite_chance_pct"], expected);
        assert!(!r_wd_ign.buff_stats[wd_hit].contains_key("shock_chance_pct"));

        let mut comet_wd_shk = with_sword(skill("CometPlayer", 20));
        comet_wd_shk.active_buffs.push(level_20(wd));
        set_var(&mut comet_wd_shk, ScenarioVar::WindDancerStacks, 3.);
        add_passives(
            &mut comet_wd_shk,
            "ltg_shk",
            &[
                ("attack_minimum_added_lightning_damage", 100.),
                ("attack_maximum_added_lightning_damage", 100.),
                ("base_chance_to_shock_%", base_pct),
                ("shock_chance_+%", inc_pct),
            ],
        );
        let r_wd_shk = checked(run(comet_wd_shk));
        assert!(r_wd_shk.buff_stats[wd_hit]["main_hand_avg_hit"] > 100.);
        approx(r_wd_shk.buff_stats[wd_hit]["shock_chance_pct"], expected);
        assert!(!r_wd_shk.buff_stats[wd_hit].contains_key("ignite_chance_pct"));
    }

    // Zero, negative, or 0-stack PerVar explicit bases never emit spurious `{name}_chance_pct`
    // or clobber `{name}_chance_mult` when Ignition (`SupportIgnitePlayer`) / Conduction (`SupportShockPlayer`) is linked.
    for (stat_id, val) in [
        ("base_chance_to_ignite_%", 0.),
        ("base_chance_to_ignite_%", -25.),
        ("base_chance_to_ignite_%_per_rage", 5.),
    ] {
        let mut wd_zero_ign = with_sword(skill("CometPlayer", 20));
        wd_zero_ign.active_buffs.push(level_20(wd));
        set_var(&mut wd_zero_ign, ScenarioVar::WindDancerStacks, 3.);
        set_var(&mut wd_zero_ign, ScenarioVar::Rage, 0.);
        add_passives(
            &mut wd_zero_ign,
            "zero_ign",
            &[
                ("attack_minimum_added_fire_damage", 100.),
                ("attack_maximum_added_fire_damage", 100.),
                (stat_id, val),
            ],
        );
        let r_unlinked = checked(run(wd_zero_ign.clone()));
        assert!(!r_unlinked.buff_stats[wd_hit].contains_key("ignite_chance_pct"));
        assert!(!r_unlinked.buff_stats[wd_hit].contains_key("ignite_chance_mult"));

        link_buff(&mut wd_zero_ign, wd, "SupportIgnitePlayer");
        let r_linked = checked(run(wd_zero_ign));
        assert!(!r_linked.buff_stats[wd_hit].contains_key("ignite_chance_pct"));
        approx(r_linked.buff_stats[wd_hit]["ignite_chance_mult"], 130.);
        approx(r_linked.buff_stats[wd_hit]["ignite_faster_mult"], 120.);
    }
    for val in [0., -25.] {
        let mut wd_zero_shk = with_sword(skill("CometPlayer", 20));
        wd_zero_shk.active_buffs.push(level_20(wd));
        set_var(&mut wd_zero_shk, ScenarioVar::WindDancerStacks, 3.);
        add_passives(
            &mut wd_zero_shk,
            "zero_shk",
            &[
                ("attack_minimum_added_lightning_damage", 100.),
                ("attack_maximum_added_lightning_damage", 100.),
                ("base_chance_to_shock_%", val),
            ],
        );
        let r_unlinked = checked(run(wd_zero_shk.clone()));
        assert!(!r_unlinked.buff_stats[wd_hit].contains_key("shock_chance_pct"));
        assert!(!r_unlinked.buff_stats[wd_hit].contains_key("shock_chance_mult"));

        link_buff(&mut wd_zero_shk, wd, "SupportShockPlayer");
        let r_linked = checked(run(wd_zero_shk));
        assert!(!r_linked.buff_stats[wd_hit].contains_key("shock_chance_pct"));
        approx(r_linked.buff_stats[wd_hit]["shock_chance_mult"], 200.);
    }

    // Unmet conditional `base_chance_to_ignite_%_when_on_low_life` emits no `ignite_chance_pct`
    // (preserving `ignite_chance_mult` when linked), and switches to `ignite_chance_pct` on Low Life.
    let mut wd_cond_ign = with_sword(skill("CometPlayer", 20));
    wd_cond_ign.active_buffs.push(level_20(wd));
    set_var(&mut wd_cond_ign, ScenarioVar::WindDancerStacks, 3.);
    add_passives(
        &mut wd_cond_ign,
        "ll_ign",
        &[
            ("attack_minimum_added_fire_damage", 100.),
            ("attack_maximum_added_fire_damage", 100.),
            ("base_chance_to_ignite_%_when_on_low_life", 50.),
        ],
    );
    let r_not_ll = checked(run(wd_cond_ign.clone()));
    assert!(!r_not_ll.buff_stats[wd_hit].contains_key("ignite_chance_pct"));
    assert!(!r_not_ll.buff_stats[wd_hit].contains_key("ignite_chance_mult"));

    let mut wd_cond_linked = wd_cond_ign.clone();
    link_buff(&mut wd_cond_linked, wd, "SupportIgnitePlayer");
    let r_not_ll_linked = checked(run(wd_cond_linked.clone()));
    assert!(!r_not_ll_linked.buff_stats[wd_hit].contains_key("ignite_chance_pct"));
    approx(
        r_not_ll_linked.buff_stats[wd_hit]["ignite_chance_mult"],
        130.,
    );
    approx(
        r_not_ll_linked.buff_stats[wd_hit]["ignite_faster_mult"],
        120.,
    );

    activate(&mut wd_cond_ign, ConditionKey::OnLowLife);
    let r_on_ll = checked(run(wd_cond_ign));
    approx(r_on_ll.buff_stats[wd_hit]["ignite_chance_pct"], 50.);
    assert!(!r_on_ll.buff_stats[wd_hit].contains_key("ignite_chance_mult"));

    activate(&mut wd_cond_linked, ConditionKey::OnLowLife);
    let r_on_ll_linked = checked(run(wd_cond_linked));
    approx(r_on_ll_linked.buff_stats[wd_hit]["ignite_chance_pct"], 65.);
    approx(
        r_on_ll_linked.buff_stats[wd_hit]["ignite_faster_mult"],
        120.,
    );
    assert!(!r_on_ll_linked.buff_stats[wd_hit].contains_key("ignite_chance_mult"));

    // WindDancerPlayer + 50% weapon local stun buildup + Overwhelming Strike (node 57388):
    // secondary hit `stun_buildup_mult` consumes crit-weighted `ResolvedHit.stun_buildup`
    // (150% at 0% crit, 172.5% at 50% crit, 195% at 100% crit).
    for (crit_pct, expected_stun) in [(0., 150.), (50., 172.5), (100., 195.)] {
        let mut wd_stun = with_sword(skill("CometPlayer", 20));
        wd_stun.allocated_passives = vec![57388];
        wd_stun.active_buffs.push(level_20(wd));
        set_var(&mut wd_stun, ScenarioVar::WindDancerStacks, 3.);
        wd_stun.packets.push(local_roll(
            "sword_stun",
            WeaponMain,
            "local_hit_damage_stun_multiplier_+%",
            50.,
        ));
        add_stat(
            &mut wd_stun,
            "crit_ov",
            "attack_crit_chance_override_%",
            crit_pct,
        );
        let r_wd_stun = checked(run(wd_stun));
        approx(
            r_wd_stun.buff_stats[wd_hit]["stun_buildup_mult"],
            expected_stun,
        );
    }

    // Positive MaxEs projects MissingEnergyShieldPct into relevant_vars across 0/50/100%,
    // whereas 0-ES builds omit it.
    let no_es = eval_build(
        BuildSpec {
            base_life: 1000.,
            ..Default::default()
        },
        &[PhysMaxHit, MaxEs],
    );
    assert!(
        !no_es
            .relevant_vars
            .contains(&ScenarioVar::MissingEnergyShieldPct)
    );
    let mut with_es = BuildSpec {
        base_life: 1000.,
        base_es: 1000.,
        ..Default::default()
    };
    let r_es_unset = checked(eval_build(with_es.clone(), &[PhysMaxHit, MaxEs]));
    assert!(
        r_es_unset
            .relevant_vars
            .contains(&ScenarioVar::MissingEnergyShieldPct)
    );
    approx(r_es_unset.metrics[&PhysMaxHit], 2000.);
    for (missing, max_hit) in [(0., 2000.), (50., 1500.), (100., 1000.)] {
        set_var(&mut with_es, ScenarioVar::MissingEnergyShieldPct, missing);
        let r = checked(eval_build(with_es.clone(), &[PhysMaxHit, MaxEs]));
        assert!(
            r.relevant_vars
                .contains(&ScenarioVar::MissingEnergyShieldPct)
        );
        approx(r.metrics[&PhysMaxHit], max_hit);
    }
}

#[test]
fn wave2c_cooldown_arcane_surge_tempest_and_ground_supports() {
    use ConditionKey::ArcaneSurge;
    let run = |b| pack_eval(b, &[HitDps, MainHandAvgHit, MaxLife, MaxMana, MaxEs]);

    // Cooldown buffs, Morgana's Tempest, Arcane Surge + Prolonged Duration II, and Flamewalker ground supports.
    for (host, report_id) in [
        ("BarragePlayer", "BarragePlayer"),
        ("ConvalescencePlayer", "ConvalescenceActivePlayer"),
    ] {
        let mut constel = fire_spell();
        constel.active_buffs.push(level_20(host));
        link_buff(&mut constel, host, "SupportUhtredsConstellation");
        let r_constel = checked(run(constel));
        approx(r_constel.buff_stats[report_id]["cooldown_uses"], 3.);
        approx(
            r_constel.buff_stats[report_id]["cooldown_recovery_mult"],
            50.,
        );
        assert!(
            !r_constel
                .relevant_vars
                .contains(&ScenarioVar::CooldownSkillsUsedLastEightSeconds)
        );
    }

    let tempest = "ManaTempestPlayer";
    let mut tempest_b = fire_spell();
    tempest_b.active_buffs.push(level_20(tempest));
    link_buff(&mut tempest_b, tempest, "ProlongedDurationSupportPlayerTwo");
    assert_rejected_stat(
        &run(tempest_b.clone()),
        "unmodeled_buff_support",
        "support_more_duration_skill_effect_duration_+%_final",
    );
    link_buff(&mut tempest_b, tempest, "SupportArcaneSurgePlayer");
    set_var(
        &mut tempest_b,
        ScenarioVar::SecondsSinceSupportedManaThreshold,
        10.,
    );
    let r_tempest_surge = checked(run(tempest_b.clone()));
    approx(r_tempest_surge.buff_stats[tempest]["duration_mult"], 135.);
    approx(
        r_tempest_surge.buff_stats[tempest]["arcane_surge_duration_seconds"],
        10.8,
    );
    assert!(r_tempest_surge.derived_conditions.contains(&ArcaneSurge));

    // Global `skill_effect_duration_+%` scales both `arcane_surge_duration_seconds` and the
    // derived `ConditionKey::ArcaneSurge` window identically (8.0 * 1.50 * 1.35 = 16.2s).
    let mut global_surge = tempest_b.clone();
    add_stat(&mut global_surge, "dur", "skill_effect_duration_+%", 50.);
    set_var(
        &mut global_surge,
        ScenarioVar::SecondsSinceSupportedManaThreshold,
        12.,
    );
    let r_global_surge = checked(run(global_surge.clone()));
    approx(
        r_global_surge.buff_stats[tempest]["arcane_surge_duration_seconds"],
        16.2,
    );
    assert!(r_global_surge.derived_conditions.contains(&ArcaneSurge));
    set_var(
        &mut global_surge,
        ScenarioVar::SecondsSinceSupportedManaThreshold,
        16.21,
    );
    assert!(
        !checked(run(global_surge))
            .derived_conditions
            .contains(&ArcaneSurge)
    );

    // Infinite curse duration only makes the curse infinite, never hiding `arcane_surge_duration_seconds`.
    let ew = "ElementalWeaknessPlayer";
    let mut inf_curse_surge = fire_spell();
    inf_curse_surge.active_buffs.push(level_20(ew));
    link_buff(&mut inf_curse_surge, ew, "SupportArcaneSurgePlayer");
    add_stat(&mut inf_curse_surge, "inf", "curses_never_expire", 1.);
    let r_inf_surge = checked(run(inf_curse_surge));
    approx(r_inf_surge.buff_stats[ew]["infinite_duration"], 1.);
    approx(
        r_inf_surge.buff_stats[ew]["arcane_surge_duration_seconds"],
        8.,
    );

    let mut gale = fire_spell();
    gale.active_buffs.push(level_20(tempest));
    link_buff(&mut gale, tempest, "SupportLundarasGalePlayer");
    link_buff(&mut gale, tempest, "SupportCooldownRecoveryPlayerTwo");
    let timed = checked(run(gale));
    approx(
        timed.buff_stats[tempest]["gale_interval_seconds"],
        2.5 / 1.4,
    );
    approx(timed.buff_stats[tempest]["interval_seconds"], 1. / 1.4);
    approx(timed.metrics[&MainHandAvgHit], 100.);

    link_buff(&mut tempest_b, tempest, "SupportMorganasTempestPlayer");
    let r_tempest = checked(run(tempest_b));
    approx(r_tempest.buff_stats[tempest]["storm_travel_speed_mps"], 4.);
    approx(r_tempest.buff_stats[tempest]["storm_spawns_at_caster"], 1.);
    approx(r_tempest.buff_stats[tempest]["storm_targets_location"], 1.);
    approx(r_tempest.buff_stats[tempest]["area_mult"], 100.);

    // Pure damage / unbound supports on non-damaging buffs (`bound_any == false`) remain strictly fail-closed.
    for (sup, rejected) in [
        (
            "SupportChargeInhibitionPlayer",
            "support_charge_inhibitor_damage_+%_final_if_you_have_charge",
        ),
        (
            "SupportElementalArmamentPlayerTwo",
            "support_attack_skills_elemental_damage_+%_final",
        ),
    ] {
        let mut bad_tempest = fire_spell();
        bad_tempest.active_buffs.push(level_20(tempest));
        link_buff(&mut bad_tempest, tempest, sup);
        assert_rejected_stat(&run(bad_tempest), "unmodeled_buff_support", rejected);
    }

    let mut bad_mobility = fire_spell();
    bad_mobility
        .active_buffs
        .push(level_20("TemporalChainsPlayer"));
    bad_mobility.meta_links.insert(
        "TemporalChainsPlayer".into(),
        ("BlasphemyPlayer".into(), 20),
    );
    link_buff(
        &mut bad_mobility,
        "TemporalChainsPlayer",
        "SupportMobilityPlayer",
    );
    assert_rejected_stat(
        &run(bad_mobility),
        "unmodeled_buff_support",
        "support_mobility_movement_speed_penalty_+%_final_while_performing_action",
    );

    let mut selfless = fire_spell();
    selfless.active_buffs.push(level_20("IntoTheBreachPlayer"));
    link_buff(
        &mut selfless,
        "IntoTheBreachPlayer",
        "SupportSelflessRemnantsPlayer",
    );
    let redirected = run(selfless);
    assert_rejected_stat(
        &redirected,
        "complex_mechanic",
        "remnants_affect_allies_in_presence_instead",
    );
    let flames = &redirected.buff_stats["IntoTheBreachPlayer"];
    approx(flames["red_flame_life"], 0.);
    approx(flames["blue_flame_mana"], 0.);

    let mut firestorm = skill("FirestormPlayer", 20);
    firestorm
        .linked_supports
        .push("SupportMorganasTempestPlayer".into());
    let r_fs = run(firestorm);
    assert!(
        !r_fs
            .coverage_gate
            .unsupported
            .iter()
            .any(|u| u.instance_id.0.contains("SupportMorganasTempestPlayer")),
        "unexpected Morgana's Tempest unsupported entry: {:?}",
        r_fs.coverage_gate.unsupported
    );
    approx(r_fs.skill_use["storm_travel_speed_mps"], 4.);
    approx(r_fs.skill_use["skill_limit"], 2.);

    let mut ice = skill("IceShotPlayer", 20);
    common::equip_bow(&mut ice);
    let no_ground = run(ice.clone());
    link_main_support(&mut ice, "SupportChillingIcePlayer");
    let ice_ground = run(ice);
    assert_same_unsupported(&ice_ground, &no_ground);
    approx(
        ice_ground.skill_use["chilled_ground_on_freeze_radius_m"],
        3.,
    );
    approx(ice_ground.skill_use["chilled_ground_on_freeze_seconds"], 8.);

    let fw = "FlamewalkerPlayer";
    let mut fw_b = fire_spell();
    fw_b.active_buffs.push(level_20(fw));
    link_buff(&mut fw_b, fw, "SupportPersistentGroundPlayerTwo");
    link_buff(&mut fw_b, fw, "SupportEncroachingGroundPlayer");
    let r_fw = checked(run(fw_b));
    approx(r_fw.buff_stats[fw]["ground_duration_mult"], 150.);
    approx(r_fw.buff_stats[fw]["ground_cannot_trigger"], 1.);
    approx(r_fw.buff_stats[fw]["ground_radius_growth_per_s_pct"], 10.);
    approx(r_fw.buff_stats[fw]["ground_radius_growth_max_pct"], 50.);
    approx(
        r_fw.buff_stats[fw]["ground_ignite_dps"],
        (1172. + 1758.) * 0.5 * 0.2,
    );
    approx(r_fw.buff_stats[fw]["ignite_duration_seconds"], 5.);
    approx(r_fw.buff_stats[fw]["ignite_spread_radius_m"], 2.);
}

#[test]
fn wave3_attrition_blood_harvest_flamewalker_and_demolisher() {
    use ConditionKey::{BloodHarvest, EnemyRareOrUnique, EnemyShocked};
    use MetricId::{CombinedDps, MainHandAvgHit};
    use ScenarioVar::AttritionSeconds;

    let metrics = [MainHandAvgHit, CombinedDps];
    let run = |b: BuildSpec| pack_eval(b, &metrics);

    // 1. AttritionPlayer (Lv4: max=43, cull=39, per_sec=1; Q20: cull=34).
    let base_hit = checked(run(physical(100.))).metrics[&MainHandAvgHit];
    let mut attr = physical(100.);
    attr.weapons[0].base_crit_pct = 0.;
    attr.active_buffs.push(("AttritionPlayer".into(), 4));
    let r_attr0 = checked(run(attr.clone()));
    assert!(r_attr0.relevant_vars.contains(&AttritionSeconds));
    assert!(r_attr0.relevant_conditions.contains(&EnemyRareOrUnique));
    approx(r_attr0.metrics[&MainHandAvgHit], base_hit);
    approx(
        r_attr0.buff_stats["AttritionPlayer"]["attrition_stacks"],
        0.,
    );
    approx(
        r_attr0.buff_stats["AttritionPlayer"]["attrition_max_stacks"],
        43.,
    );
    approx(
        r_attr0.buff_stats["AttritionPlayer"]["attrition_cull_threshold_stacks"],
        39.,
    );
    approx(
        r_attr0.buff_stats["AttritionPlayer"]["attrition_hit_more_pct"],
        0.,
    );
    approx(
        r_attr0.buff_stats["AttritionPlayer"]["attrition_culling_active"],
        0.,
    );

    // Non-rare enemy: stacks recorded, but More Hit Damage and Culling Strike stay inactive.
    let mut attr_norm = attr.clone();
    set_var(&mut attr_norm, AttritionSeconds, 40.);
    let r_norm = checked(run(attr_norm));
    approx(r_norm.metrics[&MainHandAvgHit], base_hit);
    approx(
        r_norm.buff_stats["AttritionPlayer"]["attrition_stacks"],
        40.,
    );
    approx(
        r_norm.buff_stats["AttritionPlayer"]["attrition_hit_more_pct"],
        0.,
    );
    approx(
        r_norm.buff_stats["AttritionPlayer"]["attrition_culling_active"],
        0.,
    );

    // Rare/Unique enemy below cull threshold (38.9 floors to 38 < 39): +38% more hit, no cull.
    let mut attr_mid = attr.clone();
    activate(&mut attr_mid, EnemyRareOrUnique);
    set_var(&mut attr_mid, AttritionSeconds, 38.9);
    let r_mid = checked(run(attr_mid));
    approx(r_mid.metrics[&MainHandAvgHit], base_hit * 1.38);
    approx(r_mid.metrics[&CombinedDps], base_hit * 1.38);
    approx(r_mid.buff_stats["AttritionPlayer"]["attrition_stacks"], 38.);
    approx(
        r_mid.buff_stats["AttritionPlayer"]["attrition_hit_more_pct"],
        38.,
    );
    approx(
        r_mid.buff_stats["AttritionPlayer"]["attrition_culling_active"],
        0.,
    );

    // Above max (50 clamps to 43 >= 39): +43% more hit AND Unique Culling Strike (10% threshold -> /0.9).
    let mut attr_cap = attr.clone();
    activate(&mut attr_cap, EnemyRareOrUnique);
    set_var(&mut attr_cap, AttritionSeconds, 50.);
    let r_cap = checked(run(attr_cap));
    approx(r_cap.metrics[&MainHandAvgHit], base_hit * 1.43);
    approx(r_cap.buff_stats["AttritionPlayer"]["attrition_stacks"], 43.);
    approx(
        r_cap.buff_stats["AttritionPlayer"]["attrition_hit_more_pct"],
        43.,
    );
    approx(
        r_cap.buff_stats["AttritionPlayer"]["attrition_culling_active"],
        1.,
    );
    let cull_pct = r_cap.skill_use["cull_threshold_pct"];
    assert!(cull_pct > 0.);
    approx(
        r_cap.metrics[&CombinedDps],
        base_hit * 1.43 / (1. - cull_pct / 100.),
    );

    // Quality 20 lowers cull threshold by 5 (39 -> 34): 35 stacks activates culling.
    let mut attr_q20 = attr.clone();
    attr_q20
        .active_buff_qualities
        .push(("AttritionPlayer".into(), 20));
    activate(&mut attr_q20, EnemyRareOrUnique);
    set_var(&mut attr_q20, AttritionSeconds, 35.);
    let r_q20 = checked(run(attr_q20));
    approx(
        r_q20.buff_stats["AttritionPlayer"]["attrition_cull_threshold_stacks"],
        34.,
    );
    approx(
        r_q20.buff_stats["AttritionPlayer"]["attrition_culling_active"],
        1.,
    );

    // Negative and non-finite seconds sanitize to 0 in `snap.vars` (single source of truth for
    // both `ModStore` and `buff_stats`, yielding 0 bonus and no Culling Strike).
    for bad in [-10., f64::INFINITY, f64::NEG_INFINITY, f64::NAN] {
        let mut attr_bad = attr.clone();
        activate(&mut attr_bad, EnemyRareOrUnique);
        set_var(&mut attr_bad, AttritionSeconds, bad);
        let r_bad = checked(run(attr_bad));
        approx(r_bad.metrics[&MainHandAvgHit], base_hit);
        approx(r_bad.metrics[&CombinedDps], base_hit);
        assert!(!r_bad.skill_use.contains_key("cull_threshold_pct"));
        approx(r_bad.buff_stats["AttritionPlayer"]["attrition_stacks"], 0.);
        approx(
            r_bad.buff_stats["AttritionPlayer"]["attrition_hit_more_pct"],
            0.,
        );
        approx(
            r_bad.buff_stats["AttritionPlayer"]["attrition_culling_active"],
            0.,
        );
    }

    // 2. BloodHarvestReservationPlayer (Feasting Blade, Lv19: threshold=8100, base dur=10s; Q20=11s).
    let mut bh = with_sword(skill("EngagePlayer", 20));
    add_passives(
        &mut bh,
        "leech",
        &[
            (
                "base_life_leech_from_physical_attack_damage_permyriad",
                1000.,
            ),
            (
                "base_mana_leech_from_physical_attack_damage_permyriad",
                500.,
            ),
        ],
    );
    bh.active_buffs
        .push(("BloodHarvestReservationPlayer".into(), 19));
    let r_bh_off = checked(run(bh.clone()));
    assert!(r_bh_off.relevant_conditions.contains(&BloodHarvest));
    let bh_row = &r_bh_off.buff_stats["BloodHarvestReservationPlayer"];
    approx(bh_row["blood_tithe_threshold"], 8100.);
    approx(bh_row["blood_harvest_duration_seconds"], 10.);
    approx(bh_row["blood_harvest_active"], 0.);
    assert!(!r_bh_off.skill_use.contains_key("vampiric_boost_active"));
    // Without Blood Harvest: Life Leech is suppressed to 0, while Mana Leech stays active.
    approx(r_bh_off.skill_use["unresisted_life_leech"], 0.);
    assert!(!r_bh_off.skill_use.contains_key("life_leech_seconds"));
    assert!(
        r_bh_off
            .skill_use
            .get("unresisted_mana_leech")
            .copied()
            .unwrap_or_default()
            > 0.
    );

    let mut bh_on = bh.clone();
    activate(&mut bh_on, BloodHarvest);
    bh_on
        .active_buff_qualities
        .push(("BloodHarvestReservationPlayer".into(), 20));
    let r_bh_on = checked(run(bh_on));
    let bh_on_row = &r_bh_on.buff_stats["BloodHarvestReservationPlayer"];
    approx(bh_on_row["blood_harvest_active"], 1.);
    approx(bh_on_row["blood_harvest_duration_seconds"], 11.);
    approx(r_bh_on.skill_use["vampiric_boost_active"], 1.);
    // Vampiric Boost grants +30% more Physical Damage and +30% Physical Attack Life Leech on Strikes.
    approx(
        r_bh_on.metrics[&MainHandAvgHit],
        r_bh_off.metrics[&MainHandAvgHit] * 1.30,
    );
    approx(
        r_bh_on.skill_use["unresisted_life_leech"],
        r_bh_on.metrics[&MainHandAvgHit] * 0.40,
    );

    // Non-Strike skill with Blood Harvest ON does NOT receive Vampiric Boost.
    let mut bh_spell = fire_spell();
    bh_spell
        .active_buffs
        .push(("BloodHarvestReservationPlayer".into(), 19));
    activate(&mut bh_spell, BloodHarvest);
    let r_bh_spell = checked(run(bh_spell));
    assert!(!r_bh_spell.skill_use.contains_key("vampiric_boost_active"));

    // 3. FlamewalkerPlayer Ignited Ground (Lv19: 1011..1517 -> avg 1264, spread radius 20 dm = 2.0m).
    let fw = "FlamewalkerPlayer";
    let mut fw_base = fire_spell();
    fw_base.active_buffs.push((fw.into(), 19));
    let r_fw0 = checked(run(fw_base.clone()));
    approx(r_fw0.buff_stats[fw]["ground_ignite_dps"], 1264. * 0.20);
    approx(r_fw0.buff_stats[fw]["ignite_duration_seconds"], 5.);
    approx(r_fw0.buff_stats[fw]["ignite_spread_radius_m"], 2.);

    // Scales with Fire/Elemental/Area damage (+50%), Ignite Magnitude (+20%), Enemy Fire Res (25% -> 0.75),
    // Shock's +20% Enemy Damage Taken (1.20), and AoE (Q20 = +20% AoE -> 2.1m),
    // but NOT with Spell, Attack, or Hit-only damage modifiers (`damage_vs_shocked_enemies_+%`).
    let mut fw_scaled = fw_base.clone();
    fw_scaled.active_buff_qualities.push((fw.into(), 20));
    fw_scaled.scenario.enemy_resists[1] = 25.;
    activate(&mut fw_scaled, EnemyShocked);
    fw_scaled.packets.push(jewellery(
        "fw-scale",
        &[
            ("fire_damage_+%", 30.),
            ("area_damage_+%", 20.),
            ("ignite_effect_+%", 20.),
            ("spell_damage_+%", 100.),
            ("attack_damage_+%", 100.),
            ("damage_vs_shocked_enemies_+%", 100.),
        ],
    ));
    let r_fw_scaled = checked(run(fw_scaled));
    approx(
        r_fw_scaled.buff_stats[fw]["ground_ignite_dps"],
        1264. * 1.50 * 0.20 * 1.20 * 0.75 * 1.20,
    );
    approx(r_fw_scaled.buff_stats[fw]["ignite_spread_radius_m"], 2.1);

    // DealNoDot zeroes Flamewalker ground ignite and omits spread radius.
    let mut fw_nodot = fw_base.clone();
    fw_nodot
        .packets
        .push(jewellery("nodot", &[("deal_no_damage_over_time", 1.)]));
    let r_fw_nodot = checked(run(fw_nodot));
    approx(r_fw_nodot.buff_stats[fw]["ground_ignite_dps"], 0.);
    assert!(!r_fw_nodot.buff_stats[fw].contains_key("ignite_spread_radius_m"));

    // Dedicated Ignited Ground support scope: positive supports scale ground ignite / spread cleanly.
    let mut fw_ignite = fw_base.clone();
    link_buff(&mut fw_ignite, fw, "SupportIgnitePlayer");
    let r_fw_ignite = checked(run(fw_ignite));
    approx(
        r_fw_ignite.buff_stats[fw]["ground_ignite_dps"],
        1264. * 0.20 * 1.20,
    );
    approx(
        r_fw_ignite.buff_stats[fw]["ignite_duration_seconds"],
        5. / 1.20,
    );
    for forbidden in ["ignite_chance_mult", "cull_threshold_pct", "blind_chance"] {
        assert!(!r_fw_ignite.buff_stats[fw].contains_key(forbidden));
    }

    let mut fw_area = fw_base.clone();
    link_buff(&mut fw_area, fw, "SupportMagnifiedAreaPlayerTwo");
    let r_fw_area = checked(run(fw_area));
    approx(r_fw_area.buff_stats[fw]["ignite_spread_radius_m"], 2.4);

    let mut fw_scour = fw_base.clone();
    link_buff(&mut fw_scour, fw, "SupportScouringFlamePlayer");
    let r_fw_scour = checked(run(fw_scour));
    approx(
        r_fw_scour.buff_stats[fw]["ground_ignite_dps"],
        1264. * 0.20 * 1.50,
    );

    let mut fw_swift = fw_base.clone();
    link_buff(&mut fw_swift, fw, "SupportSwiftAfflictionPlayerTwo");
    let r_fw_swift = checked(run(fw_swift));
    approx(
        r_fw_swift.buff_stats[fw]["ground_ignite_dps"],
        1264. * 0.20 * 1.30,
    );
    approx(
        r_fw_swift.buff_stats[fw]["ignite_duration_seconds"],
        5. * 0.90,
    );

    let mut fw_exposure = fw_base.clone();
    link_buff(&mut fw_exposure, fw, "SupportFireExposurePlayer");
    let r_fw_exposure = checked(run(fw_exposure));
    assert!(
        r_fw_exposure
            .relevant_vars
            .contains(&ScenarioVar::SecondsSinceSupportedIgnite)
    );
    approx(
        r_fw_exposure.buff_stats[fw]["exposure_on_ignite_seconds"],
        8.,
    );

    let mut main_exposure = skill("ArcPlayer", 20);
    main_exposure.scenario.enemy_ailment_threshold = Some(100.);
    link_main_support(&mut main_exposure, "SupportLightningExposurePlayer");
    let r_main_exp = checked(run(main_exposure));
    assert!(
        r_main_exp
            .relevant_vars
            .contains(&ScenarioVar::SecondsSinceSupportedShock)
    );
    approx(r_main_exp.skill_use["exposure_on_shock_seconds"], 8.);

    let mut warcry_exposure = skill("SeismicCryPlayer", 20);
    link_main_support(&mut warcry_exposure, "SupportExposingCryPlayer");
    let r_warcry_exp = run(warcry_exposure);
    assert!(
        !r_warcry_exp
            .coverage_gate
            .unsupported
            .iter()
            .any(|u| u.instance_id.0.contains("SupportExposingCryPlayer"))
    );
    assert!(
        r_warcry_exp
            .relevant_vars
            .contains(&ScenarioVar::SecondsSinceWarcryHit)
    );
    approx(r_warcry_exp.skill_use["exposure_on_warcry_hit_seconds"], 5.);

    // Hit-only supports fail closed as `unmodeled_buff_support` with zero bogus metrics.
    for (sup, expected_stats) in [
        (
            "SupportFirePenetrationPlayer",
            &["base_reduce_enemy_fire_resistance_%"][..],
        ),
        (
            "SupportAddedFireDamagePlayer",
            &[
                "non_skill_base_all_damage_%_to_gain_as_fire",
                "support_cold_and_lightning_damage_+%_final",
            ][..],
        ),
        (
            "SupportBlindPlayer",
            &["blind_on_hit_vs_enemies_on_full_life"][..],
        ),
    ] {
        let mut fw_bad = fw_base.clone();
        link_buff(&mut fw_bad, fw, sup);
        let r_bad = run(fw_bad);
        assert_unsupported_stats(&r_bad, expected_stats);
        for stat in expected_stats {
            assert_rejected_stat(&r_bad, "unmodeled_buff_support", stat);
        }
        approx(r_bad.buff_stats[fw]["ground_ignite_dps"], 1264. * 0.20);
        for forbidden in ["ignite_chance_mult", "cull_threshold_pct", "blind_chance"] {
            assert!(!r_bad.buff_stats[fw].contains_key(forbidden));
        }
    }

    // 4. SupportUruksSmeltingPlayer cross-break stacking stat classifies as `complex_mechanic` (fail-closed).
    let mut demo = physical(100.);
    demo.active_buffs.push(level_20("HeraldOfIcePlayer"));
    link_buff(&mut demo, "HeraldOfIcePlayer", "SupportUruksSmeltingPlayer");
    let r_demo = run(demo);
    assert_rejected_stat(
        &r_demo,
        "complex_mechanic",
        "support_demolisher_physical_damage_taken_+%_on_fully_armour_breaking_up_to_20%",
    );
}

#[test]
fn wave3a1_charged_mark_shocked_ground_innervate_and_lightning_exposure() {
    let run = |b| pack_eval(b, &[MainHandAvgHit]);

    // Eligible: FreezingMark / VoltaicMark + Charged Mark + Innervate + Lightning Exposure (+ Potent Exposure).
    for mark in ["FreezingMarkPlayer", "VoltaicMarkPlayer"] {
        let mut base = BuildSpec {
            spell_base: Some(spell(&[DamageType::Lightning], 100.)),
            active_buffs: vec![level_20(mark)],
            ..Default::default()
        };
        for sup in [
            "SupportChargedMarkPlayer",
            "SupportInnervatePlayer",
            "SupportLightningExposurePlayer",
        ] {
            link_buff(&mut base, mark, sup);
        }

        // t = 4.0s (< 5.0s Innervate AND < 8.0s Exposure): 100 * 1.25 (Innervate) * 1.30 (-30% Exposure) = 162.5.
        let mut t4 = base.clone();
        set_var(&mut t4, ScenarioVar::SecondsSinceSupportedShock, 4.);
        let r_t4 = checked(run(t4));
        approx(r_t4.buff_stats[mark]["exposure_on_shock_seconds"], 8.);
        assert!(r_t4.buff_stats[mark]["shocked_ground_radius_m"] > 0.);
        approx(r_t4.buff_stats[mark]["shocked_ground_seconds"], 6.);
        approx(r_t4.metrics[&MainHandAvgHit], 162.5);

        // t = 5.0s (Innervate expired, Exposure still active until 8.0s): 100 * 1.0 * 1.30 = 130.
        let mut t5 = base.clone();
        set_var(&mut t5, ScenarioVar::SecondsSinceSupportedShock, 5.);
        let r_t5 = checked(run(t5));
        approx(r_t5.metrics[&MainHandAvgHit], 130.);

        // t = 8.0s (both expired): 100.
        let mut t8 = base.clone();
        set_var(&mut t8, ScenarioVar::SecondsSinceSupportedShock, 8.);
        let r_t8 = checked(run(t8));
        approx(r_t8.metrics[&MainHandAvgHit], 100.);

        // Potent Exposure (+30% exposure effect) composes on Charged Mark + Lightning Exposure: -39% res -> 173.75 at t=4s.
        let mut potent = base;
        link_buff(&mut potent, mark, "SupportPotentExposurePlayer");
        set_var(&mut potent, ScenarioVar::SecondsSinceSupportedShock, 4.);
        let r_potent = checked(run(potent));
        approx(r_potent.metrics[&MainHandAvgHit], 100. * 1.25 * 1.39);
    }

    // `VoltaicMarkPlayer + SupportChargedMarkPlayer + SupportLightningExposurePlayer` (without
    // `SupportInnervatePlayer`'s `BuffWindow`) projects `SecondsSinceSupportedShock` via `ExposureDuration`.
    let mut voltaic_exp_only = BuildSpec {
        spell_base: Some(spell(&[DamageType::Lightning], 100.)),
        active_buffs: vec![level_20("VoltaicMarkPlayer")],
        ..Default::default()
    };
    for sup in ["SupportChargedMarkPlayer", "SupportLightningExposurePlayer"] {
        link_buff(&mut voltaic_exp_only, "VoltaicMarkPlayer", sup);
    }
    let r_voltaic_exp = checked(run(voltaic_exp_only));
    assert!(
        r_voltaic_exp
            .relevant_vars
            .contains(&ScenarioVar::SecondsSinceSupportedShock)
    );
    approx(
        r_voltaic_exp.buff_stats["VoltaicMarkPlayer"]["exposure_on_shock_seconds"],
        8.,
    );

    // Fail-closed without SupportChargedMarkPlayer: both Innervate and Lightning Exposure reject.
    for (sup, rejected) in [
        (
            "SupportInnervatePlayer",
            "support_innervate_buff_grant_%_added_lightning_attack_damage",
        ),
        (
            "SupportLightningExposurePlayer",
            "inflict_exposure_for_x_ms_on_shock",
        ),
    ] {
        let mut no_cm = fire_spell();
        no_cm.active_buffs.push(level_20("FreezingMarkPlayer"));
        link_buff(&mut no_cm, "FreezingMarkPlayer", sup);
        assert_rejected_stat(&run(no_cm), "unmodeled_buff_support", rejected);
    }

    // Fail-closed WITH SupportChargedMarkPlayer: Fire Exposure (IGNITE), Ice Bite (FREEZE),
    // and Potent Exposure without Lightning Exposure must all still reject!
    for (sup, rejected) in [
        (
            "SupportFireExposurePlayer",
            "inflict_exposure_for_x_ms_on_ignite",
        ),
        (
            "SupportIceBitePlayer",
            "support_ice_bite_buff_grant_%_added_cold_attack_damage",
        ),
        ("SupportPotentExposurePlayer", "exposure_effect_+%"),
    ] {
        let mut bad_cm = fire_spell();
        bad_cm.active_buffs.push(level_20("FreezingMarkPlayer"));
        link_buff(
            &mut bad_cm,
            "FreezingMarkPlayer",
            "SupportChargedMarkPlayer",
        );
        link_buff(&mut bad_cm, "FreezingMarkPlayer", sup);
        assert_rejected_stat(&run(bad_cm), "unmodeled_buff_support", rejected);
    }

    // Inapplicable Spell+Hit supports (e.g. Zenith II, Scouring Flame) must NOT bind cost/ward
    // stats onto the manual Mark or swallow companion damage via `on_charged`.
    let mut cm_only = fire_spell();
    cm_only.active_buffs.push(level_20("FreezingMarkPlayer"));
    link_buff(
        &mut cm_only,
        "FreezingMarkPlayer",
        "SupportChargedMarkPlayer",
    );
    let r_cm_only = checked(run(cm_only.clone()));

    let mut zenith_cm = cm_only;
    link_buff(
        &mut zenith_cm,
        "FreezingMarkPlayer",
        "SupportZenithPlayerTwo",
    );
    let r_zenith_cm = run(zenith_cm);
    assert_rejected_stat(
        &r_zenith_cm,
        "unmodeled_buff_support",
        "base_mana_cost_efficiency_+%",
    );
    assert_rejected_stat(
        &r_zenith_cm,
        "unmodeled_buff_support",
        "support_spell_damage_+%_final_while_above_90%_maximum_mana",
    );
    assert_eq!(
        r_zenith_cm.buff_stats["FreezingMarkPlayer"],
        r_cm_only.buff_stats["FreezingMarkPlayer"]
    );
}

#[test]
fn wave3a1_wolf_pack_swift_affliction_fails_closed() {
    let run = |b| pack_eval(b, &[MainHandAvgHit]);

    for pack_skill in ["WolfPackPlayer", "HyenaCacklePlayer", "WerewolfPackPlayer"] {
        let mut solo = fire_spell();
        solo.active_buffs.push(level_20(pack_skill));
        link_buff(&mut solo, pack_skill, "SupportSwiftAfflictionPlayer");
        assert_rejected_stat(
            &run(solo),
            "unmodeled_buff_support",
            "support_rapid_decay_damage_over_time_+%_final",
        );

        let mut with_legion = fire_spell();
        with_legion.active_buffs.push(level_20(pack_skill));
        link_buff(&mut with_legion, pack_skill, "SupportInfernalLegionPlayer");
        link_buff(&mut with_legion, pack_skill, "SupportSwiftAfflictionPlayer");
        assert_rejected_stat(
            &run(with_legion),
            "unmodeled_buff_support",
            "support_rapid_decay_damage_over_time_+%_final",
        );
    }

    // Minion-typed single grants (`DominatePlayer` -> `SummonDominatedSpectrePlayer`) and
    // multi-grant skills (`AncestralCryPlayer`, `ApocalypsePlayer`) must not swallow companion
    // damage modifiers as inert after binding AoE/cascade in Pass 1.
    for (buff, sup, rejected) in [
        (
            "DominatePlayer",
            "SupportSpellCascadePlayer",
            "support_spell_cascade_damage_+%_final",
        ),
        (
            "AncestralCryPlayer",
            "SupportConcentratedAreaPlayer",
            "support_area_concentrate_area_damage_+%_final",
        ),
        (
            "ApocalypsePlayer",
            "SupportConcentratedAreaPlayer",
            "support_area_concentrate_area_damage_+%_final",
        ),
    ] {
        let mut b = fire_spell();
        b.active_buffs.push(level_20(buff));
        link_buff(&mut b, buff, sup);
        assert_rejected_stat(&run(b), "unmodeled_buff_support", rejected);
    }
}

#[test]
fn wave3a1_support_granted_hit_and_multi_set_tempest_companion_guards() {
    let run = |b| pack_eval(b, &[MainHandAvgHit]);

    // Secondary Despair + Doedre's Undoing + Concentrated Area must reject the unmodeled
    // +30% area damage that applies to the support-granted `ChaosFrogExplosionPlayer`.
    let mut secondary_doedre = fire_spell();
    secondary_doedre
        .active_buffs
        .push(level_20("DespairPlayer"));
    link_buff(
        &mut secondary_doedre,
        "DespairPlayer",
        "SupportDoedresUndoingPlayer",
    );
    link_buff(
        &mut secondary_doedre,
        "DespairPlayer",
        "SupportConcentratedAreaPlayer",
    );
    assert_rejected_stat(
        &run(secondary_doedre),
        "unmodeled_buff_support",
        "support_area_concentrate_area_damage_+%_final",
    );

    // Control: when `ChaosFrogExplosionPlayer` is selected as the main skill (`skill_parent`
    // pointing to `DespairPlayer`), its main pipeline models Concentrated Area's +30% more area
    // damage while the Despair buff projection absorbs the companion damage stat cleanly.
    let frog_base = BuildSpec {
        skill_parent: Some("DespairPlayer".into()),
        active_buffs: vec![level_20("DespairPlayer")],
        linked_supports: vec!["SupportDoedresUndoingPlayer".into()],
        active_buff_supports: vec![("DespairPlayer".into(), "SupportDoedresUndoingPlayer".into())],
        ..skill("ChaosFrogExplosionPlayer", 20)
    };
    let r_frog_base = checked(run(frog_base.clone()));
    assert!(r_frog_base.metrics[&MainHandAvgHit] > 200.);

    let mut frog_conc = frog_base;
    link_main_support(&mut frog_conc, "SupportConcentratedAreaPlayer");
    link_buff(
        &mut frog_conc,
        "DespairPlayer",
        "SupportConcentratedAreaPlayer",
    );
    let r_frog_conc = checked(run(frog_conc));
    approx(
        r_frog_conc.metrics[&MainHandAvgHit],
        r_frog_base.metrics[&MainHandAvgHit] * 1.3,
    );
    approx(r_frog_conc.buff_stats["DespairPlayer"]["area_mult"], 50.);

    for (owner, explosion) in [
        ("ShadowIllusionPlayer", "ExplodeShadowIllusionPlayer"),
        ("VoidIllusionPlayer", "ExplodeVoidIllusionPlayer"),
    ] {
        let mut illusion = with_sword(fire_spell());
        illusion.active_buffs.push(level_20(owner));
        link_buff(&mut illusion, owner, "SupportAddedColdDamagePlayer");
        let hit = checked(run(illusion.clone()));
        approx(
            hit.buff_stats[explosion]["main_hand_avg_hit"],
            (35. + 74.) * 0.5 * 12.68 * 1.25,
        );
        approx(hit.metrics[&MainHandAvgHit], 100.);
        illusion.weapons.clear();
        illusion.equipped_bases.clear();
        assert_rejected_stat(
            &run(illusion),
            "unmodeled_buff_support",
            "non_skill_base_all_damage_%_to_gain_as_cold",
        );
    }

    // Multi-stat-set `DarkTempestPlayer` has `base_deal_no_damage` on set 0, but damaging
    // secondary stat sets (sets 1 and 2), so Considered Casting's spell damage fails closed.
    let mut dark_tempest = fire_spell();
    dark_tempest
        .active_buffs
        .push(level_20("DarkTempestPlayer"));
    link_buff(
        &mut dark_tempest,
        "DarkTempestPlayer",
        "SupportConsideredCastingPlayer",
    );
    assert_rejected_stat(
        &run(dark_tempest),
        "unmodeled_buff_support",
        "support_slow_cast_spell_damage_+%_final",
    );

    // When a support-granted damaging skill (`TriggeredSoulbreakerPlayer` from Soulbreaker)
    // links through a non-damaging `single_grant` child (`ConvalescenceActivePlayer`), Pass 2's
    // `bonus.granted` branch must also guard `!child_damages` so Profanity's chaos damage
    // multiplier fails closed instead of being swallowed as inert.
    let mut convalescence_soulbreaker = fire_spell();
    convalescence_soulbreaker
        .active_buffs
        .push(level_20("ConvalescencePlayer"));
    link_buff(
        &mut convalescence_soulbreaker,
        "ConvalescencePlayer",
        "SupportSoulbreakerPlayer",
    );
    link_buff(
        &mut convalescence_soulbreaker,
        "ConvalescencePlayer",
        "SupportProfanityPlayer",
    );
    assert_rejected_stat(
        &run(convalescence_soulbreaker),
        "unmodeled_buff_support",
        "support_chaos_damage_+%_final_if_corpse_consumed_on_use",
    );
}

#[test]
fn chronomancer_sands_of_time_and_deja_vu() {
    use pobr_core::ScenarioVar::SecondsSinceSandsOfTime;

    // 1. Sands of Time (Quicksand Hourglass, passive 10731): 20s triangle wave between
    // 60%->1% Skill Speed and 1%->60% Area of Effect.
    let base_arc = checked(pack_eval(
        skill("ArcPlayer", 20),
        &[CombinedAps, HitDps, AreaOfEffect],
    ));
    let mut hourglass = skill("ArcPlayer", 20);
    hourglass.allocated_passives.push(10731);
    let missing = pack_eval(hourglass.clone(), &[CombinedAps]);
    assert_reason(
        &missing,
        "missing_scenario_input:seconds_since_sands_of_time",
    );
    approx(
        missing.metrics[&CombinedAps],
        base_arc.metrics[&CombinedAps],
    );
    for (time, speed_pct, area_pct) in [
        (0., 60., 1.),
        (5., 30.5, 30.5),
        (10., 1., 60.),
        (15., 30.5, 30.5),
        (20., 60., 1.),
    ] {
        let mut b = hourglass.clone();
        set_var(&mut b, SecondsSinceSandsOfTime, time);
        let r = checked(pack_eval(b, &[CombinedAps, HitDps, AreaOfEffect]));
        assert!(r.relevant_vars.contains(&SecondsSinceSandsOfTime));
        approx(r.skill_use["sands_of_time_skill_speed_pct"], speed_pct);
        approx(r.skill_use["sands_of_time_area_of_effect_pct"], area_pct);
        approx(
            r.metrics[&CombinedAps],
            base_arc.metrics[&CombinedAps] * (1. + speed_pct / 100.),
        );
        approx(r.metrics[&AreaOfEffect], 100. + area_pct);
    }

    // Half of the Sands of Time stat pair fails closed instead of granting partial bonuses.
    let mut partial = skill("ArcPlayer", 20);
    add_stat(&mut partial, "half", "chronomancer_grant_cast_speed_+%", 1.);
    assert_rejected_stat(
        &pack_eval(partial, &[CombinedAps]),
        "unmapped_stat_id",
        "chronomancer_grant_cast_speed_+%",
    );

    // 2. Déjà Vu (Now and Again, passive 10987): 20% Echo on Cascadable Spells and 20% Repeat on
    // Repeatable (Unleashable) Spells.
    // ArcPlayer is Repeatable (Unleashable) but NOT Cascadable -> +20% repeat, 0 echo.
    let mut arc_dv = skill("ArcPlayer", 20);
    arc_dv.allocated_passives.push(10987);
    let r_arc = checked(pack_eval(arc_dv, &[CombinedAps, HitDps, MainHandAvgHit]));
    approx(
        r_arc.metrics[&CombinedAps],
        base_arc.metrics[&CombinedAps] / 1.01,
    );
    approx(r_arc.skill_use["spell_repeat_chance_pct"], 20.);
    approx(r_arc.skill_use["expected_spell_repeats"], 0.2);
    assert!(!r_arc.skill_use.contains_key("spell_echoes"));
    approx(
        r_arc.metrics[&HitDps],
        r_arc.metrics[&MainHandAvgHit] * r_arc.metrics[&CombinedAps] * 1.2,
    );

    // CometPlayer is BOTH Cascadable and Repeatable -> additive 1 + 0.2 + 0.2 = 1.4x hits/cast.
    let mut comet_dv = skill("CometPlayer", 20);
    comet_dv.allocated_passives.push(10987);
    let r_comet = checked(pack_eval(comet_dv, &[CombinedAps, HitDps, MainHandAvgHit]));
    approx(r_comet.skill_use["echo_chance_pct"], 20.);
    approx(r_comet.skill_use["spell_echoes"], 0.2);
    approx(r_comet.skill_use["spell_repeat_chance_pct"], 20.);
    approx(r_comet.skill_use["expected_spell_repeats"], 0.2);
    approx(
        r_comet.metrics[&HitDps],
        r_comet.metrics[&MainHandAvgHit] * r_comet.metrics[&CombinedAps] * 1.4,
    );

    // FrostBombPlayer is Cascadable but NOT Repeatable -> 0.2 echo, no repeat.
    let mut bomb_dv = skill("FrostBombPlayer", 20);
    bomb_dv.allocated_passives.push(10987);
    let r_bomb = checked(pack_eval(bomb_dv, &[CombinedAps, HitDps, MainHandAvgHit]));
    approx(r_bomb.skill_use["spell_echoes"], 0.2);
    assert!(!r_bomb.skill_use.contains_key("spell_repeat_chance_pct"));

    // Triggered repeatable spell must not repeat (and Déjà Vu itself remains cleanly modeled).
    let mut trig_dv = skill("UniqueDuskVigilTriggeredBlazingClusterPlayer", 20);
    trig_dv.allocated_passives.push(10987);
    set_var(&mut trig_dv, ScenarioVar::TriggerRate, 2.);
    let r_trig = pack_eval(trig_dv, &[CombinedAps, HitDps]);
    assert!(!r_trig.skill_use.contains_key("spell_repeat_chance_pct"));
    assert!(
        !r_trig
            .coverage_gate
            .unsupported
            .iter()
            .any(|u| u.stat_id.contains("deja_vu"))
    );
}

#[test]
fn mysticism_persistent_buff_scales_spell_damage_and_converts_mana_cost_to_es() {
    use pobr_core::ConditionKey::OnFullEs;
    use pobr_core::ScenarioVar::MissingEnergyShieldPct;

    let breach = "IntoTheBreachPlayer";
    let base_arc = checked(pack_eval(skill("ArcPlayer", 20), &[MainHandAvgHit]));
    let base_mana = base_arc.skill_use["mana_cost"];
    assert!(base_mana > 0.);

    // 1. Into the Breach + Mysticism II (+35% effect -> 20.25% more Spell Damage, 0.25s linger).
    let mut b = skill("ArcPlayer", 20);
    b.base_es = 200.;
    b.active_buffs.push(level_20(breach));
    link_buff(&mut b, breach, "SupportMysticismPlayerTwo");
    activate(&mut b, OnFullEs);
    let r_full = checked(pack_eval(b.clone(), &[MainHandAvgHit]));
    assert!(r_full.relevant_conditions.contains(&OnFullEs));
    approx(
        r_full.metrics[&MainHandAvgHit],
        base_arc.metrics[&MainHandAvgHit] * 1.2025,
    );
    approx(r_full.skill_use["mana_cost"], 0.);
    approx(r_full.skill_use["es_cost"], base_mana);
    approx(
        r_full.buff_stats[breach]["mysticism_more_spell_damage_pct"],
        20.25,
    );
    approx(r_full.buff_stats[breach]["mysticism_linger_seconds"], 0.25);
    approx(r_full.buff_stats[breach]["mysticism_active"], 1.);

    let competing = with_support(b.clone(), "SupportBloodMagicPlayer");
    let overlap = pack_eval(competing, &[MainHandAvgHit]);
    assert_reason(&overlap, "unverified_cost_conversion");
    assert!(!overlap.skill_use.contains_key("es_cost"));
    assert!(!overlap.skill_use.contains_key("life_cost"));

    // 2. Missing ES disables Mysticism (no spell damage bonus, mana cost stays Mana).
    let mut not_full = b.clone();
    set_var(&mut not_full, MissingEnergyShieldPct, 10.);
    for (age, mult) in [(0.249, 1.2025), (0.25, 1.)] {
        set_var(&mut not_full, ScenarioVar::SecondsSinceLeavingFullEs, age);
        let linger = checked(pack_eval(not_full.clone(), &[MainHandAvgHit]));
        approx(
            linger.metrics[&MainHandAvgHit],
            base_arc.metrics[&MainHandAvgHit] * mult,
        );
    }
    let r_not_full = checked(pack_eval(not_full, &[MainHandAvgHit]));
    approx(
        r_not_full.metrics[&MainHandAvgHit],
        base_arc.metrics[&MainHandAvgHit],
    );
    approx(r_not_full.skill_use["mana_cost"], base_mana);
    assert!(!r_not_full.skill_use.contains_key("es_cost"));
    approx(r_not_full.buff_stats[breach]["mysticism_active"], 0.);

    // 3. Zero max ES cannot be on Full ES.
    let mut no_es = b.clone();
    no_es.base_es = 0.;
    let r_no_es = checked(pack_eval(no_es, &[MainHandAvgHit]));
    approx(
        r_no_es.metrics[&MainHandAvgHit],
        base_arc.metrics[&MainHandAvgHit],
    );
    approx(r_no_es.buff_stats[breach]["mysticism_active"], 0.);

    // 4. Overlapping Mysticism I (15%) and Mysticism II (20.25%) across two persistent buffs
    // take the stronger single buff without stacking multiplicatively.
    let mut overlap = b.clone();
    overlap.active_buffs.push(level_20("HeraldOfIcePlayer"));
    link_buff(&mut overlap, "HeraldOfIcePlayer", "SupportMysticismPlayer");
    let r_overlap = checked(pack_eval(overlap, &[MainHandAvgHit]));
    approx(
        r_overlap.metrics[&MainHandAvgHit],
        base_arc.metrics[&MainHandAvgHit] * 1.2025,
    );
    approx(
        r_overlap.buff_stats["HeraldOfIcePlayer"]["mysticism_more_spell_damage_pct"],
        15.,
    );

    // 5. Attacks do not gain Mysticism spell damage or ES cost conversion.
    let mut atk = skill("LightningArrowPlayer", 20);
    common::equip_bow(&mut atk);
    atk.base_es = 200.;
    activate(&mut atk, OnFullEs);
    let base_atk = checked(pack_eval(atk.clone(), &[MainHandAvgHit]));
    assert!(base_atk.skill_use["mana_cost"] > 0.);
    atk.active_buffs.push(level_20(breach));
    link_buff(&mut atk, breach, "SupportMysticismPlayerTwo");
    let r_atk = checked(pack_eval(atk, &[MainHandAvgHit]));
    approx(
        r_atk.metrics[&MainHandAvgHit],
        base_atk.metrics[&MainHandAvgHit],
    );
    approx(
        r_atk.skill_use["mana_cost"],
        base_atk.skill_use["mana_cost"],
    );
    assert!(!r_atk.skill_use.contains_key("es_cost"));

    // 6. Non-persistent-buff host fails closed.
    let mut bad = fire_spell();
    bad.active_buffs.push(level_20("DespairPlayer"));
    link_buff(&mut bad, "DespairPlayer", "SupportMysticismPlayerTwo");
    assert_rejected_stat(
        &pack_eval(bad, &[MainHandAvgHit]),
        "unmodeled_buff_support",
        "you_have_mysticism_while_on_full_energy_shield",
    );
}

#[test]
fn frostflame_astral_projection_and_brittle_armour_buff_supports() {
    use pobr_core::ConditionKey::{Above90PctMana, EnemyArmourBroken, EnemyFrozen};

    // 1. FrostflameReservationPlayer -> TriggeredFrostflamePlayer (zero-cost InbuiltTrigger Spell Hit)
    // + SupportZenithPlayerTwo: +30% more Spell Damage when Above90PctMana, companion mana cost
    // efficiency is inert on the zero-cost inbuilt trigger.
    let ff = "FrostflameReservationPlayer";
    let ff_hit = "TriggeredFrostflamePlayer";
    let mut base_ff = fire_spell();
    base_ff.active_buffs.push(level_20(ff));
    let r_ff_base = pack_eval(base_ff.clone(), &[MainHandAvgHit]);
    assert!(r_ff_base.coverage_gate.unsupported.is_empty());
    assert!(r_ff_base.buff_stats[ff_hit]["main_hand_avg_hit"] > 0.);

    let mut zenith_ff = base_ff.clone();
    link_buff(&mut zenith_ff, ff, "SupportZenithPlayerTwo");
    let r_ff_low = pack_eval(zenith_ff.clone(), &[MainHandAvgHit]);
    assert!(r_ff_low.coverage_gate.unsupported.is_empty());
    approx(
        r_ff_low.buff_stats[ff_hit]["main_hand_avg_hit"],
        r_ff_base.buff_stats[ff_hit]["main_hand_avg_hit"],
    );
    activate(&mut zenith_ff, Above90PctMana);
    let r_ff_high = pack_eval(zenith_ff, &[MainHandAvgHit]);
    assert!(r_ff_high.coverage_gate.unsupported.is_empty());
    approx(
        r_ff_high.buff_stats[ff_hit]["main_hand_avg_hit"],
        r_ff_base.buff_stats[ff_hit]["main_hand_avg_hit"] * 1.3,
    );

    // Neither FrostflameReservationPlayer nor TriggeredFrostflamePlayer has Area or MinionsCanExplode,
    // so SupportConcentratedAreaPlayer strictly fails closed.
    let mut conc_ff = base_ff;
    link_buff(&mut conc_ff, ff, "SupportConcentratedAreaPlayer");
    assert_rejected_stat(
        &pack_eval(conc_ff, &[MainHandAvgHit]),
        "unmodeled_buff_support",
        "support_area_concentrate_area_damage_+%_final",
    );

    // 2. WhispersOfTheDamnedPlayer (Nova) + SupportAstralProjectionPlayer.
    let whispers = "WhispersOfTheDamnedPlayer";
    let mut astral = fire_spell();
    astral.active_buffs.push(level_20(whispers));
    link_buff(&mut astral, whispers, "SupportAstralProjectionPlayer");
    let r_astral = checked(pack_eval(astral, &[MainHandAvgHit]));
    approx(r_astral.buff_stats[whispers]["nova_targets_location"], 1.);

    // Non-Nova host fails closed on Astral Projection.
    let mut bad_astral = fire_spell();
    bad_astral.active_buffs.push(level_20("DespairPlayer"));
    link_buff(
        &mut bad_astral,
        "DespairPlayer",
        "SupportAstralProjectionPlayer",
    );
    assert_rejected_stat(
        &pack_eval(bad_astral, &[MainHandAvgHit]),
        "unmodeled_buff_support",
        "nova_skills_cast_at_target_location",
    );

    // 3. ShadowIllusionPlayer -> ExplodeShadowIllusionPlayer + SupportBrittleArmourPlayer.
    let illusion = "ShadowIllusionPlayer";
    let explode = "ExplodeShadowIllusionPlayer";
    let mut brittle = with_sword(fire_spell());
    brittle.active_buffs.push(level_20(illusion));
    link_buff(&mut brittle, illusion, "SupportBrittleArmourPlayer");
    activate(&mut brittle, EnemyFrozen);
    let generic = checked(pack_eval(brittle.clone(), &[MainHandAvgHit]));
    assert!(!generic.buff_stats[explode].contains_key("armour_break_on_hit"));
    activate(&mut brittle, ConditionKey::EnemyFrozenByBrittleArmour);
    let r_brittle = checked(pack_eval(brittle.clone(), &[MainHandAvgHit]));
    assert!(r_brittle.buff_stats[explode]["armour_break_on_hit"] > 0.);

    // Freezing via the linked explosion also lets an unrelated physical hit break armour.
    let mut other = brittle.clone();
    other.spell_base = Some(spell(&[DamageType::Physical], 100.));
    let physical = checked(pack_eval(other, &[MainHandAvgHit]));
    approx(
        physical.skill_use["armour_break_on_hit"],
        physical.metrics[&MainHandAvgHit],
    );

    // Unequipped Shadow Illusion has no hit -> fails closed.
    brittle.weapons.clear();
    brittle.equipped_bases.clear();
    assert_rejected_stat(
        &pack_eval(brittle, &[MainHandAvgHit]),
        "unmodeled_buff_support",
        "freeze_applies_%_physical_damage_taken_as_armour_break",
    );

    // Main skill with SupportBrittleArmourPlayer: Cold hits benefit from Fully Broken Armour (+25%).
    let mut cold_main = skill("FrostboltPlayer", 20);
    activate(&mut cold_main, EnemyArmourBroken);
    let r_cold_base = checked(pack_eval(cold_main.clone(), &[MainHandAvgHit]));
    link_main_support(&mut cold_main, "SupportBrittleArmourPlayer");
    let generic = checked(pack_eval(cold_main.clone(), &[MainHandAvgHit]));
    approx(
        generic.metrics[&MainHandAvgHit],
        r_cold_base.metrics[&MainHandAvgHit],
    );
    activate(
        &mut cold_main,
        ConditionKey::EnemyArmourBrokenByBrittleArmour,
    );
    let r_cold_brittle = checked(pack_eval(cold_main, &[MainHandAvgHit]));
    approx(
        r_cold_brittle.metrics[&MainHandAvgHit],
        r_cold_base.metrics[&MainHandAvgHit] * 1.25,
    );
}

#[test]
fn slam_hits_respect_pillar_blade_and_jagged_ground_limits() {
    const FORTIFIED_HAMMER: &str =
        "Metadata/Items/Weapons/OneHandWeapons/OneHandMaces/FourOneHandMace8Endgame";
    // 1. Earthshatter quality (`earthshatter_damage_+%_final_per_spike`, +6% more Hit Damage per pillar at 20q)
    //    + Fortified Hammer (`slams_create_jagged_ground_chance_% = 25%`) + Buried Blade trigger cap.
    for set_idx in [0u8, 1u8] {
        let mut es = BuildSpec {
            skill_set_index: set_idx,
            skill_quality: 20,
            equipped_bases: vec![(WeaponMain, FORTIFIED_HAMMER.into())],
            ..skill("EarthshatterPlayer", 20)
        };
        let r0 = checked(pack_eval(es.clone(), &[MainHandAvgHit, CombinedDps]));
        assert!(r0.relevant_vars.contains(&ScenarioVar::EarthenPillars));
        approx(r0.skill_use["skill_limit"], 9.);
        approx(r0.skill_use["jagged_ground_chance_pct"], 25.);
        approx(r0.skill_use["jagged_ground_duration_seconds"], 4.);
        approx(r0.skill_use["jagged_ground_slow_pct"], 40.);

        // 5 active pillars -> 1 + 5 * 0.06 = 1.30x Hit Damage; 12 pillars clamps to Lv20 limit 9 -> 1.54x.
        set_var(&mut es, ScenarioVar::EarthenPillars, 5.);
        let r5 = checked(pack_eval(es.clone(), &[MainHandAvgHit]));
        approx(
            r5.metrics[&MainHandAvgHit],
            r0.metrics[&MainHandAvgHit] * 1.30,
        );

        set_var(&mut es, ScenarioVar::EarthenPillars, 12.);
        let r9 = checked(pack_eval(es.clone(), &[MainHandAvgHit]));
        approx(
            r9.metrics[&MainHandAvgHit],
            r0.metrics[&MainHandAvgHit] * 1.54,
        );

        // Overabundance (`SupportIncreaseLimitPlayer`, +1 limit -> 10 pillars) raises the dynamic pillar cap.
        let mut es_over_0 = with_support(es.clone(), "SupportIncreaseLimitPlayer");
        set_var(&mut es_over_0, ScenarioVar::EarthenPillars, 0.);
        let r_over_0 = checked(pack_eval(es_over_0, &[MainHandAvgHit]));
        approx(r_over_0.skill_use["skill_limit"], 10.);
        let es_over_12 = with_support(es, "SupportIncreaseLimitPlayer");
        let r_over_12 = checked(pack_eval(es_over_12, &[MainHandAvgHit]));
        approx(
            r_over_12.metrics[&MainHandAvgHit],
            r_over_0.metrics[&MainHandAvgHit] * 1.60,
        );
    }

    // Lv1 Earthshatter has spike_slam_max_spikes = 5, clamping EarthenPillars = 9 to 5 (1.30x).
    let mut es_l1 = BuildSpec {
        skill_quality: 20,
        equipped_bases: vec![(WeaponMain, FORTIFIED_HAMMER.into())],
        ..skill("EarthshatterPlayer", 1)
    };
    let r_l1_0 = checked(pack_eval(es_l1.clone(), &[MainHandAvgHit]));
    approx(r_l1_0.skill_use["skill_limit"], 5.);
    set_var(&mut es_l1, ScenarioVar::EarthenPillars, 9.);
    let r_l1_9 = checked(pack_eval(es_l1.clone(), &[MainHandAvgHit]));
    approx(
        r_l1_9.metrics[&MainHandAvgHit],
        r_l1_0.metrics[&MainHandAvgHit] * 1.30,
    );

    // HitDamage MORE scales Hits (1.30x at 5 pillars) without scaling non-hit skill DoT.
    let mut es_dot = es_l1;
    es_dot.base_chaos_dot_dps = 100.;
    set_var(&mut es_dot, ScenarioVar::EarthenPillars, 0.);
    let rd0 = checked(pack_eval(es_dot.clone(), &[MainHandAvgHit]));
    set_var(&mut es_dot, ScenarioVar::EarthenPillars, 5.);
    let rd5 = checked(pack_eval(es_dot, &[MainHandAvgHit]));
    approx(
        rd5.metrics[&MainHandAvgHit],
        rd0.metrics[&MainHandAvgHit] * 1.30,
    );
    approx(rd0.skill_use["chaos_dot_dps"], 100.);
    approx(rd5.skill_use["chaos_dot_dps"], 100.);

    // Jagged ground effect and slow potency scale Slam Jagged Ground slow; non-Slams & CannotCreateJaggedGround omit them.
    let mut es_jag = BuildSpec {
        equipped_bases: vec![(WeaponMain, FORTIFIED_HAMMER.into())],
        ..skill("EarthshatterPlayer", 20)
    };
    add_passives(
        &mut es_jag,
        "jag-scale",
        &[
            ("jagged_ground_effect_+%", 15.),
            ("jagged_ground_duration_+%", 40.),
            ("base_debuff_slow_magnitude_+%", 10.),
        ],
    );
    let r_es_jag = checked(pack_eval(es_jag, &[MainHandAvgHit]));
    approx(r_es_jag.skill_use["jagged_ground_duration_seconds"], 5.6);
    approx(r_es_jag.skill_use["jagged_ground_slow_pct"], 50.6);

    let shield_wall = BuildSpec {
        equipped_bases: vec![
            (WeaponMain, FORTIFIED_HAMMER.into()),
            (Shield, BASIC_SHIELD.into()),
        ],
        ..skill("ShieldWallPlayer", 20)
    };
    let r_sw = checked(pack_eval(shield_wall, &[MainHandAvgHit]));
    assert!(!r_sw.skill_use.contains_key("jagged_ground_chance_pct"));
    assert!(
        !r_sw
            .skill_use
            .contains_key("jagged_ground_duration_seconds")
    );

    let mut quake = BuildSpec {
        equipped_bases: vec![(WeaponMain, FORTIFIED_HAMMER.into())],
        ..skill("ShockwaveTotemQuakePlayer", 20)
    };
    let r_quake = pack_eval(quake.clone(), &[MainHandAvgHit]);
    assert!(!r_quake.skill_use.contains_key("jagged_ground_chance_pct"));

    // 2. Buried Blade trigger cap (`weaponmaster_skills_can_only_trigger_up_to_X_buried_blades`, Blackguard Training 19496).
    let mut es_bb = BuildSpec {
        allocated_passives: vec![19496],
        equipped_bases: vec![(WeaponMain, FORTIFIED_HAMMER.into())],
        ..skill("EarthshatterPlayer", 20)
    };
    let r_es_bb = pack_eval(es_bb.clone(), &[MainHandAvgHit]);
    common::assert_no_unsupported_stat(
        &r_es_bb,
        "weaponmaster_skills_can_only_trigger_up_to_X_buried_blades",
    );
    approx(r_es_bb.skill_use["buried_blade_trigger_limit"], 5.);
    add_stat(
        &mut es_bb,
        "tighter-cap",
        "weaponmaster_skills_can_only_trigger_up_to_X_buried_blades",
        3.,
    );
    approx(
        pack_eval(es_bb, &[MainHandAvgHit]).skill_use["buried_blade_trigger_limit"],
        3.,
    );

    let mut rain_bb = with_sword(skill("RainOfSteelPlayer", 20));
    add_stat(
        &mut rain_bb,
        "bb-cap",
        "weaponmaster_skills_can_only_trigger_up_to_X_buried_blades",
        5.,
    );
    let r_rain_bb = pack_eval(rain_bb, &[MainHandAvgHit]);
    approx(r_rain_bb.skill_use["buried_blade_limit"], 17.);
    approx(r_rain_bb.skill_use["buried_blade_trigger_limit"], 5.);

    // Proxy/totem slam and unrelated spell do not emit buried_blade_trigger_limit.
    add_stat(
        &mut quake,
        "bb-cap",
        "weaponmaster_skills_can_only_trigger_up_to_X_buried_blades",
        5.,
    );
    assert!(
        !pack_eval(quake, &[MainHandAvgHit])
            .skill_use
            .contains_key("buried_blade_trigger_limit")
    );
    let mut arc_bb = skill("ArcPlayer", 20);
    add_stat(
        &mut arc_bb,
        "bb-cap",
        "weaponmaster_skills_can_only_trigger_up_to_X_buried_blades",
        5.,
    );
    let r_arc_bb = checked(pack_eval(arc_bb, &[MainHandAvgHit]));
    assert!(
        !r_arc_bb
            .skill_use
            .contains_key("buried_blade_trigger_limit")
    );
}

#[test]
fn ready_stance_uses_only_equipped_weapon_penalties() {
    const MESSER: &str =
        "Metadata/Items/Weapons/OneHandWeapons/OneHandSwords/FourOneHandSword9Endgame";

    // Local Ready Stance movement penalty (`local_readied_stance_movement_speed_penalty_+%_final` on Messer).
    let mut stance_1h = BuildSpec {
        equipped_bases: vec![(WeaponMain, MESSER.into())],
        ..skill("ReadiedStancePlayer", 1)
    };
    let r_st_1h = checked(pack_eval(stance_1h.clone(), &[MovementSpeed]));
    // Base -50% penalty * (1 - 0.25) = -37.5% -> 62.5% opening movement speed.
    approx(r_st_1h.skill_use["opening_movement_speed_pct"], 62.5);
    assert!(
        !r_st_1h
            .skill_use
            .contains_key("readied_stance_movement_speed_pct")
    );

    // Dual-wielding two Messers multiplies penalty reductions across hands: -50% * 0.75 * 0.75 = -28.125% -> 71.875%.
    stance_1h.equipped_bases.push((WeaponOff, MESSER.into()));
    let r_st_dw = checked(pack_eval(stance_1h, &[MovementSpeed]));
    approx(r_st_dw.skill_use["opening_movement_speed_pct"], 71.875);

    // Non-stance active skill with Messer reports `readied_stance_movement_speed_pct` scaled by movement speed.
    let mut strike_messer = BuildSpec {
        equipped_bases: vec![(WeaponMain, MESSER.into())],
        ..skill("ArcPlayer", 20)
    };
    add_stat(
        &mut strike_messer,
        "boots",
        "base_movement_velocity_+%",
        20.,
    );
    let r_strike_m = checked(pack_eval(strike_messer, &[MovementSpeed]));
    approx(
        r_strike_m.skill_use["readied_stance_movement_speed_pct"],
        120. * 0.625,
    );
}

#[test]
fn ball_lightning_requires_the_selected_fire_infusion() {
    // Ball Lightning infusion (`ball_lightning_infused_acceleration`, `ball_lightning_infused_burning_ground_interval_ms`).
    let mut bl_set0 = skill("BallLightningPlayer", 20);
    bl_set0.allocated_passives.push(9290);
    let unchanged = checked(pack_eval(bl_set0.clone(), &[AreaOfEffect]));
    approx(unchanged.metrics[&AreaOfEffect], 100.);
    let r_bl0 = checked(pack_eval(bl_set0, &[MainHandAvgHit]));
    assert!(
        !r_bl0
            .skill_use
            .contains_key("infused_projectile_acceleration")
    );
    assert!(
        !r_bl0
            .skill_use
            .contains_key("infused_ignited_ground_interval_seconds")
    );

    let bl_set1 = level_20_part("BallLightningPlayer", 1);
    let r_bl1 = checked(pack_eval(bl_set1.clone(), &[MainHandAvgHit]));
    approx(r_bl1.skill_use["infused_projectile_acceleration"], -25.);
    approx(
        r_bl1.skill_use["infused_ignited_ground_interval_seconds"],
        0.35,
    );

    let bl_inhib = with_support(bl_set1, "SupportFireInhibitionPlayer");
    let r_bl_inhib = pack_eval(bl_inhib, &[MainHandAvgHit]);
    assert_rejected_stat(&r_bl_inhib, "inhibited_infusion", "skill_set_index");
    assert!(
        !r_bl_inhib
            .skill_use
            .contains_key("infused_projectile_acceleration")
    );
    assert!(
        !r_bl_inhib
            .skill_use
            .contains_key("infused_ignited_ground_interval_seconds")
    );

    let mut bad_bl_arc = skill("ArcPlayer", 20);
    bad_bl_arc.packets.push(common::skill_pkt(
        "active_skill:bad-bl",
        "ArcPlayer",
        &[("ball_lightning_infused_burning_ground_interval_ms", 350.)],
    ));
    assert_rejected_stat(
        &pack_eval(bad_bl_arc, &[MainHandAvgHit]),
        "unmapped_stat_id",
        "ball_lightning_infused_burning_ground_interval_ms",
    );
}

#[test]
fn weapon_and_slam_stats_reject_invalid_owners_and_values() {
    let mut bad_stance_ring = fire_spell();
    bad_stance_ring.packets.push(jewellery(
        "bad-stance",
        &[("local_readied_stance_movement_speed_penalty_+%_final", -25.)],
    ));
    assert_rejected_stat(
        &eval_build(bad_stance_ring, &[MainHandAvgHit]),
        "unexecuted_mod_key",
        "local_readied_stance_movement_speed_penalty_+%_final",
    );

    let mut bad_stance_squire = physical(100.);
    bad_stance_squire
        .squire_weapons
        .push(main_hand(50., 1., 0.));
    bad_stance_squire
        .packet_targets
        .insert("sq-stance".into(), 2);
    bad_stance_squire.packets.push(local_roll(
        "sq-stance",
        WeaponMain,
        "local_readied_stance_movement_speed_penalty_+%_final",
        -25.,
    ));
    assert_rejected_stat(
        &eval_build(bad_stance_squire, &[MainHandAvgHit]),
        "unexecuted_mod_key",
        "local_readied_stance_movement_speed_penalty_+%_final",
    );

    let mut bad_range_spell = skill("ArcPlayer", 20);
    bad_range_spell.packets.push(common::skill_pkt(
        "active_skill:extra",
        "ArcPlayer",
        &[("main_hand_weapon_range_+", 65.)],
    ));
    assert_rejected_stat(
        &pack_eval(bad_range_spell, &[MainHandAvgHit]),
        "unexecuted_mod_key",
        "main_hand_weapon_range_+",
    );

    let mut bad_earthshatter_mod = fire_spell();
    bad_earthshatter_mod.packets.push(common::skill_pkt(
        "bad-es",
        "FireSpell",
        &[("earthshatter_damage_+%_final_per_spike", 6.)],
    ));
    assert_rejected_stat(
        &eval_build(bad_earthshatter_mod, &[MainHandAvgHit]),
        "unexecuted_mod_key",
        "earthshatter_damage_+%_final_per_spike",
    );

    let mut bad_jagged_zero = physical(100.);
    add_stat(
        &mut bad_jagged_zero,
        "bad-jag",
        "slams_create_jagged_ground_chance_%",
        0.,
    );
    assert_rejected_stat(
        &eval_build(bad_jagged_zero, &[MainHandAvgHit]),
        "unexecuted_mod_key",
        "slams_create_jagged_ground_chance_%",
    );

    let mut bad_bb_frac = physical(100.);
    add_stat(
        &mut bad_bb_frac,
        "bad-bb",
        "weaponmaster_skills_can_only_trigger_up_to_X_buried_blades",
        2.5,
    );
    assert_rejected_stat(
        &eval_build(bad_bb_frac, &[MainHandAvgHit]),
        "unexecuted_mod_key",
        "weaponmaster_skills_can_only_trigger_up_to_X_buried_blades",
    );
}

#[test]
fn innate_knockback_limits_settle_while_unverified_distance_scaling_fails_closed() {
    let metrics = [MainHandAvgHit, KnockbackChance];
    for (id, level, limit_m) in [
        ("IceNovaPlayer", 21, 2.0),
        ("CrushingEarthPlayer", 19, 12.0),
    ] {
        let r = pack_eval(skill(id, level), &metrics);
        common::assert_no_unsupported_stat(&r, "generic_knockback_distance_limit");
        approx(r.skill_use["knockback_distance_limit_m"], limit_m);
        approx(r.metrics[&KnockbackChance], 1.0);
        assert_rejected_stat(
            &r,
            "unmapped_stat_id",
            "generic_knockback_+%_final_at_min_distance",
        );
        assert_rejected_stat(
            &r,
            "unmapped_stat_id",
            "generic_knockback_+%_final_at_max_distance",
        );
    }

    // Ineligible: no innate knockback (WyvernDevour) or non-damaging hit.
    let wyvern = pack_eval(skill("WyvernDevourPlayer", 20), &metrics);
    assert_rejected_stat(
        &wyvern,
        "unexecuted_mod_key",
        "generic_knockback_distance_limit",
    );
    assert!(!wyvern.skill_use.contains_key("knockback_distance_limit_m"));

    let mut no_hit = physical(100.0);
    no_hit.deals_no_damage = true;
    no_hit.packets.push(common::skill_pkt(
        "active_skill:no_hit_kb",
        "NoHitKb",
        &[
            ("global_knockback", 1.0),
            ("generic_knockback_distance_limit", 20.0),
        ],
    ));
    let r_no_hit = eval_build(no_hit, &metrics);
    assert_rejected_stat(
        &r_no_hit,
        "unexecuted_mod_key",
        "generic_knockback_distance_limit",
    );
    assert!(
        !r_no_hit
            .skill_use
            .contains_key("knockback_distance_limit_m")
    );
}

#[test]
fn crossbow_reload_time_is_paid_only_for_consumed_bolts() {
    const INSTANT: &str = "%_chance_for_crossbow_reload_to_be_instant";
    const CONSERVE: &str = "crossbow_attack_%_chance_to_not_consume_ammo";
    const RECENT: &str = "crossbow_attack_%_chance_to_not_consume_ammo_if_reloaded_recently";
    let mut xbow = physical(100.);
    xbow.weapons[0].base_aps = 2.;
    xbow.skill_reload_time_ms = Some(1000.);
    let rate = |b, aps| assert_values(b, [(CombinedAps, aps)]);
    rate(xbow.clone(), 1. / 1.5);
    for (stat, field) in [
        (INSTANT, "instant_reload_chance_pct"),
        (CONSERVE, "ammo_conservation_chance_pct"),
    ] {
        let mut b = xbow.clone();
        add_stat(&mut b, "first", stat, 30.);
        approx(rate(b.clone(), 1. / 1.2).skill_use[field], 30.);
        add_stat(&mut b, "second", stat, 70.);
        approx(rate(b, 2.).skill_use[field], 100.);
    }

    add_stat(&mut xbow, "recent", RECENT, 30.);
    let inactive = rate(xbow.clone(), 1. / 1.5);
    assert!(
        inactive
            .relevant_conditions
            .contains(&ConditionKey::ReloadedRecently)
    );
    assert!(
        !inactive
            .skill_use
            .contains_key("ammo_conservation_chance_pct")
    );
    activate(&mut xbow, ConditionKey::ReloadedRecently);
    approx(
        rate(xbow.clone(), 1. / 1.2).skill_use["ammo_conservation_chance_pct"],
        30.,
    );

    // Two bolts with 50% conservation yield four shots per 0.7s expected reload.
    add_passives(
        &mut xbow,
        "combo",
        &[
            ("base_number_of_crossbow_bolts", 2.),
            (CONSERVE, 20.),
            (INSTANT, 30.),
        ],
    );
    let combined = rate(xbow, 4. / 2.7);
    approx(combined.skill_use["instant_reload_chance_pct"], 30.);
    approx(combined.skill_use["ammo_conservation_chance_pct"], 50.);
}

#[test]
fn crossbow_ammo_and_reload_counts_keep_their_own_windows() {
    let pack = load_pack();
    let xbow_base = first_crossbow(&pack).expect("pack must contain a crossbow");
    let xbow_item = weapon_without_implicits(&xbow_base.id);
    let xbow_skill = |id: &str, lvl| BuildSpec {
        skill_level: Some((id.into(), lvl)),
        ..xbow_item.clone()
    };

    let stat = "crossbow_damage_+%_per_ammo_type_fired_in_past_10_seconds";
    let var = ScenarioVar::CrossbowAmmoTypesFiredLastTenSeconds;
    let mut salvo = xbow_item.clone();
    add_stat(&mut salvo, "salvo", stat, 25.);
    let base = checked(eval_pack(&pack, salvo.clone(), &[MainHandAvgHit]));
    assert!(base.relevant_vars.contains(&var));
    for (count, factor) in [(3.9, 1.75), (-2., 1.)] {
        set_var(&mut salvo, var, count);
        assert_pack_values(
            &pack,
            salvo.clone(),
            [(MainHandAvgHit, base.metrics[&MainHandAvgHit] * factor)],
        );
    }
    let mut non_bow = physical_with(100., "salvo", &[(stat, 25.)]);
    set_var(&mut non_bow, var, 4.);
    assert_hit(non_bow, 100.);

    // Fresh Clip (8s, 1%/bolt) & Rapid Clip (4s, 2%/bolt) on a real crossbow skill.
    for (support, var, count, expected_mult) in [
        (
            "SupportFreshClipPlayerTwo",
            ScenarioVar::CrossbowBoltsReloadedLastFourSeconds,
            10.7,
            1.20,
        ),
        (
            "SupportFreshClipPlayer",
            ScenarioVar::CrossbowBoltsReloadedLastEightSeconds,
            12.0,
            1.12,
        ),
    ] {
        let mut clip = with_support(xbow_skill("GalvanicRoundsPlayer", 20), support);
        let r0 = eval_pack(&pack, clip.clone(), &[MainHandAvgHit]);
        assert!(r0.relevant_vars.contains(&var));
        set_var(&mut clip, var, count);
        let r1 = eval_pack(&pack, clip, &[MainHandAvgHit]);
        approx(
            r1.metrics[&MainHandAvgHit],
            r0.metrics[&MainHandAvgHit] * expected_mult,
        );
    }

    // Loading is non-damaging. Each shot uses the granted attack and pays
    // the weapon reload once per magazine, including ammunition quality.
    let metrics = [MainHandAvgHit, CombinedAps];
    for (ammo, shot, bolts, speed) in [
        ("GalvanicRoundsAmmoPlayer", "GalvanicRoundsPlayer", 23., 0.8),
        ("RapidShotAmmoPlayer", "RapidShotPlayer", 100., 1.),
    ] {
        let mut loaded = xbow_skill(ammo, 20);
        loaded.skill_quality = 20;
        let mut direct = xbow_skill(shot, 20);
        direct.skill_quality = 20;
        let actual = eval_pack(&pack, loaded, &metrics);
        let reference = eval_pack(&pack, direct, &metrics);
        assert!(actual.metrics[&MainHandAvgHit] > 0.);
        approx(
            actual.metrics[&MainHandAvgHit],
            reference.metrics[&MainHandAvgHit],
        );
        approx(
            actual.skill_use["mana_cost"],
            reference.skill_use["mana_cost"],
        );
        let reload = f64::from(xbow_base.weapon.unwrap().reload_time_ms) / 1000.;
        let shot_time = reference.metrics[&CombinedAps].recip() - reload;
        approx(
            actual.metrics[&CombinedAps].recip(),
            shot_time + reload / (bolts * speed),
        );
    }

    // Nonzero stat sets on crossbow ammo select the granted attack's part while
    // keeping ammo reload stats, attack timing, shot cost, and support types.
    for (ammo, shot, set_index, bolts, speed) in [
        (
            "FragmentationRoundsAmmoPlayer",
            "FragmentationRoundsPlayer",
            1u8,
            1.,
            1.,
        ),
        (
            "GalvanicRoundsAmmoPlayer",
            "GalvanicRoundsPlayer",
            1u8,
            23.,
            0.8,
        ),
    ] {
        let mut loaded = xbow_skill(ammo, 20);
        loaded.skill_quality = 20;
        loaded.skill_set_index = set_index;
        let mut direct = xbow_skill(shot, 20);
        direct.skill_quality = 20;
        direct.skill_set_index = set_index;
        let actual = eval_pack(&pack, loaded.clone(), &metrics);
        let reference = eval_pack(&pack, direct, &metrics);
        assert!(actual.metrics[&MainHandAvgHit] > 0.);
        approx(
            actual.metrics[&MainHandAvgHit],
            reference.metrics[&MainHandAvgHit],
        );
        approx(
            actual.skill_use["mana_cost"],
            reference.skill_use["mana_cost"],
        );
        let reload = f64::from(xbow_base.weapon.unwrap().reload_time_ms) / 1000.;
        let shot_time = reference.metrics[&CombinedAps].recip() - reload;
        approx(
            actual.metrics[&CombinedAps].recip(),
            shot_time + reload / (bolts * speed),
        );
        let set0 = eval_pack(&pack, xbow_skill(ammo, 20), &[MainHandAvgHit]);
        if ammo == "FragmentationRoundsAmmoPlayer" {
            assert!(actual.metrics[&MainHandAvgHit] > set0.metrics[&MainHandAvgHit] * 10.);
        }
        let supported = with_support(loaded, "SupportFreshClipPlayerTwo");
        let r_sup = eval_pack(&pack, supported, &[MainHandAvgHit]);
        assert!(
            !r_sup
                .coverage_gate
                .unsupported
                .iter()
                .any(|e| e.reason == "inapplicable_support"),
            "nonzero ammo stat set must keep granted attack support eligibility: {:?}",
            r_sup.coverage_gate.unsupported
        );
    }

    // Invalid stat set indices and invalid levels on crossbow ammo fail closed.
    for (ammo, level, set_index, reason) in [
        (
            "FragmentationRoundsAmmoPlayer",
            20,
            5,
            "unknown_skill_set_index",
        ),
        (
            "ArmourPiercingBoltsAmmoPlayer",
            20,
            1,
            "unknown_skill_set_index",
        ),
        (
            "FragmentationRoundsAmmoPlayer",
            99,
            1,
            "unknown_skill_level",
        ),
    ] {
        let mut bad = xbow_skill(ammo, level);
        bad.skill_set_index = set_index;
        let r = eval_pack(&pack, bad, &[MainHandAvgHit, CombinedDps]);
        assert_reason(&r, reason);
        approx(r.metrics[&MainHandAvgHit], 0.);
        approx(r.metrics[&CombinedDps], 0.);
    }

    // `crossbow_skill_gem_level_+` matches native CrossbowAmmoSkill and CrossbowSkill
    // (including basic crossbow attack and nonzero sets), excluding unrelated skills/selectors.
    for (id, set_index) in [
        ("FragmentationRoundsAmmoPlayer", 0u8),
        ("FragmentationRoundsAmmoPlayer", 1u8),
        ("MeleeCrossbowPlayer", 0u8),
    ] {
        let mut base = xbow_skill(id, 20);
        base.skill_set_index = set_index;
        let mut boosted = base.clone();
        add_stat(&mut boosted, "cb_lv", "crossbow_skill_gem_level_+", 2.);
        let mut lv22 = xbow_skill(id, 22);
        lv22.skill_set_index = set_index;
        let r_base = eval_pack(&pack, base.clone(), &[MainHandAvgHit]);
        let r_boosted = eval_pack(&pack, boosted, &[MainHandAvgHit]);
        let r_lv22 = eval_pack(&pack, lv22, &[MainHandAvgHit]);
        assert!(r_boosted.metrics[&MainHandAvgHit] > r_base.metrics[&MainHandAvgHit]);
        approx(
            r_boosted.metrics[&MainHandAvgHit],
            r_lv22.metrics[&MainHandAvgHit],
        );
        for unrelated_stat in ["bow_skill_gem_level_+", "grenade_skill_gem_level_+"] {
            let mut other = base.clone();
            add_stat(&mut other, "other_lv", unrelated_stat, 2.);
            approx(
                eval_pack(&pack, other, &[MainHandAvgHit]).metrics[&MainHandAvgHit],
                r_base.metrics[&MainHandAvgHit],
            );
        }
    }
    for unrelated_skill in [
        xbow_skill("ExplosiveGrenadePlayer", 20),
        BuildSpec {
            skill_level: Some(level_20("LightningArrowPlayer")),
            weapons: vec![main_hand(100., 1., 0.)],
            ..Default::default()
        },
        skill("ArcPlayer", 20),
    ] {
        let mut boosted = unrelated_skill.clone();
        add_stat(&mut boosted, "cb_lv", "crossbow_skill_gem_level_+", 2.);
        approx(
            eval_pack(&pack, boosted, &[MainHandAvgHit]).metrics[&MainHandAvgHit],
            eval_pack(&pack, unrelated_skill, &[MainHandAvgHit]).metrics[&MainHandAvgHit],
        );
    }

    // GalvanicRoundsAmmoPlayer + Rapid Clip + crossbow passives settle cleanly.
    let mut ammo_build = with_support(
        xbow_skill("GalvanicRoundsAmmoPlayer", 21),
        "SupportFreshClipPlayerTwo",
    );
    ammo_build.allocated_passives.extend([7062, 33887, 53683]);
    let r_ammo = eval_pack(&pack, ammo_build, &[CombinedDps]);
    for stat in [
        "crossbow_attack_%_chance_to_not_consume_ammo_if_reloaded_recently",
        "crossbow_damage_+%_per_ammo_type_fired_in_past_10_seconds",
        "%_chance_for_crossbow_reload_to_be_instant",
        "support_damage_+%_final_per_crossbow_bolt_reloaded_in_past_4_seconds",
    ] {
        common::assert_no_unsupported_stat(&r_ammo, stat);
    }

    // Ineligible: Ammo Conservation support fails closed on spells and grenades; Rapid Clip does not scale spells.
    for ineligible in [
        with_support(skill("ArcPlayer", 20), "SupportAmmoConservationPlayer"),
        with_support(
            xbow_skill("ExplosiveGrenadePlayer", 20),
            "SupportAmmoConservationPlayer",
        ),
    ] {
        assert_rejected_stat(
            &eval_pack(&pack, ineligible, &[CombinedAps]),
            "inapplicable_support",
            "SupportAmmoConservationPlayer",
        );
    }
    for mut bad_src in [
        skill("ArcPlayer", 20),
        xbow_skill("ExplosiveGrenadePlayer", 20),
    ] {
        bad_src.packets.push(common::skill_pkt(
            "active_skill:bad_ammo",
            "BadAmmo",
            &[("crossbow_attack_%_chance_to_not_consume_ammo", 20.0)],
        ));
        assert_rejected_stat(
            &eval_pack(&pack, bad_src, &[CombinedAps]),
            "unexecuted_mod_key",
            "crossbow_attack_%_chance_to_not_consume_ammo",
        );
    }
    let mut spell_clip = with_support(skill("ArcPlayer", 20), "SupportFreshClipPlayerTwo");
    assert_rejected_stat(
        &eval_pack(&pack, spell_clip.clone(), &[MainHandAvgHit]),
        "inapplicable_support",
        "SupportFreshClipPlayerTwo",
    );
    // Direct skill-scoped Rapid Clip stat still requires TagMask::CROSSBOW.
    spell_clip.linked_supports.clear();
    spell_clip.packets.push(common::skill_pkt(
        "active_skill:spell_clip",
        "ArcPlayer",
        &[(
            "support_damage_+%_final_per_crossbow_bolt_reloaded_in_past_4_seconds",
            2.0,
        )],
    ));
    let spell_base = checked(eval_pack(&pack, spell_clip.clone(), &[MainHandAvgHit]));
    set_var(
        &mut spell_clip,
        ScenarioVar::CrossbowBoltsReloadedLastFourSeconds,
        10.0,
    );
    approx(
        checked(eval_pack(&pack, spell_clip, &[MainHandAvgHit])).metrics[&MainHandAvgHit],
        spell_base.metrics[&MainHandAvgHit],
    );
}

#[test]
fn crossbow_bolt_pierce_excludes_grenades_and_keeps_barrage_explicit() {
    let pack = load_pack();
    let base = first_crossbow(&pack).unwrap();
    let xbow_skill = |id: &str, level| BuildSpec {
        skill_level: Some((id.into(), level)),
        ..weapon_without_implicits(&base.id)
    };
    let mut bolt_pierce = xbow_skill("MeleeCrossbowPlayer", 20);
    add_stat(
        &mut bolt_pierce,
        "bolt_p",
        "crossbow_bolt_additional_number_of_targets_to_pierce",
        1.0,
    );
    let r_bolt = eval_pack(&pack, bolt_pierce, &[MainHandAvgHit]);
    common::assert_no_unsupported_stat(
        &r_bolt,
        "crossbow_bolt_additional_number_of_targets_to_pierce",
    );
    approx(r_bolt.skill_use["pierce_targets"], 1.0);

    // Crossbow barrage family routes to excluded `complex_mechanic`; `base_knockback_distance` stays `unmapped_stat_id`.
    for stat in [
        "projectiles_crossbow_barrage",
        "crossbow_barrage_attack_time_ratio_%",
        "crossbow_barrage_recoil_per_shot",
        "crossbow_barrage_total_recoil_buff_count",
        "crossbow_barrage_debuff_duration_ms",
    ] {
        assert_rejected_stat(&r_bolt, "complex_mechanic", stat);
    }
    assert_rejected_stat(&r_bolt, "unmapped_stat_id", "base_knockback_distance");

    for non_bolt in [
        xbow_skill("ExplosiveGrenadePlayer", 20),
        skill("ArcPlayer", 20),
    ] {
        let mut b = non_bolt;
        add_stat(
            &mut b,
            "bolt_p",
            "crossbow_bolt_additional_number_of_targets_to_pierce",
            1.0,
        );
        assert_rejected_stat(
            &eval_pack(&pack, b, &[MainHandAvgHit]),
            "unexecuted_mod_key",
            "crossbow_bolt_additional_number_of_targets_to_pierce",
        );
    }

    // Grenades keep crossbow_barrage_* fail-closed and ignore crossbow reload passives.
    for grenade_id in ["OilGrenadePlayer", "ExplosiveGrenadePlayer"] {
        let mut g = xbow_skill(grenade_id, 20);
        add_stat(
            &mut g,
            "inst",
            "%_chance_for_crossbow_reload_to_be_instant",
            30.0,
        );
        let r_g = eval_pack(&pack, g, &[CombinedAps]);
        common::assert_no_unsupported_stat(&r_g, "%_chance_for_crossbow_reload_to_be_instant");
        assert!(!r_g.skill_use.contains_key("instant_reload_chance_pct"));
        for stat in [
            "projectiles_crossbow_barrage",
            "crossbow_barrage_attack_time_ratio_%",
            "crossbow_barrage_uses_manual_cooldown_each_time",
        ] {
            assert_rejected_stat(&r_g, "complex_mechanic", stat);
        }
    }
}

#[test]
fn local_weapon_ancestral_boost_applies_only_to_actual_strike_and_owning_hand() {
    const AKOYAN_SPEAR: &str =
        "Metadata/Items/Weapons/OneHandWeapons/OneHandSpears/FourSpear10Endgame";
    const TIMER: &str = "local_weapon_implicit_strikes_are_ancestral_boosted_once_every_x_ms";

    // Eligible Spear Strike (`MeleeSpearPlayer`) receives the 6s Ancestral Boost on the owning spear.
    let mut strike = skill("MeleeSpearPlayer", 20);
    strike.equipped_bases = vec![(WeaponMain, AKOYAN_SPEAR.into())];
    let mut strike_no_imp = strike.clone();
    strike_no_imp.skip_base_implicits = true;
    add_passives(
        &mut strike_no_imp,
        "anc_bonus",
        &[("ancestral_boosted_attack_damage_+%", 50.)],
    );
    let base_hit = checked(pack_eval(strike_no_imp, &[MainHandAvgHit])).metrics[&MainHandAvgHit];

    add_passives(
        &mut strike,
        "anc_bonus",
        &[("ancestral_boosted_attack_damage_+%", 50.)],
    );
    let r_ready = checked(pack_eval(strike.clone(), &[MainHandAvgHit]));
    approx(r_ready.skill_use["ancestral_interval_seconds"], 6.);
    approx(r_ready.skill_use["ancestral_effect_mult"], 100.);
    approx(r_ready.skill_use["ancestral_echoes"], 2.);
    approx(r_ready.metrics[&MainHandAvgHit], base_hit * 1.5);
    assert!(
        r_ready
            .relevant_vars
            .contains(&ScenarioVar::SecondsSinceAncestralBoost)
    );

    // Cooldown (< 6s) suppresses Ancestral Boost; exact boundary (6s) and DoubleAncestral apply cleanly.
    for (time, expected_echoes, expected_mult) in [(5.99, None, 1.), (6., Some(2.), 1.5)] {
        let mut timed = strike.clone();
        set_var(&mut timed, ScenarioVar::SecondsSinceAncestralBoost, time);
        let r = checked(pack_eval(timed, &[MainHandAvgHit]));
        approx(r.skill_use["ancestral_interval_seconds"], 6.);
        assert_eq!(
            r.skill_use.get("ancestral_echoes").copied(),
            expected_echoes
        );
        approx(r.metrics[&MainHandAvgHit], base_hit * expected_mult);
    }

    let mut doubled = strike.clone();
    add_passives(
        &mut doubled,
        "dbl",
        &[("double_ancestral_boost_effect", 1.)],
    );
    let r_dbl = checked(pack_eval(doubled, &[MainHandAvgHit]));
    approx(r_dbl.skill_use["ancestral_effect_mult"], 200.);
    approx(r_dbl.skill_use["ancestral_echoes"], 4.);

    // Non-Strike Spear attacks (BDs 89, 97, 113) and CannotSpiritStrike (`BloodHuntPlayer`) do not boost.
    for skill_id in [
        "LightningSpearPlayer",
        "GlacialLancePlayer",
        "TwisterPlayer",
        "BloodHuntPlayer",
    ] {
        let mut non_strike = skill(skill_id, 20);
        non_strike.equipped_bases = vec![(WeaponMain, AKOYAN_SPEAR.into())];
        let r = pack_eval(non_strike.clone(), &[MainHandAvgHit]);
        assert!(
            !r.coverage_gate
                .unsupported
                .iter()
                .any(|u| u.stat_id == TIMER),
            "unexpected unsupported {TIMER} on {skill_id}: {:?}",
            r.coverage_gate.unsupported
        );
        assert!(!r.skill_use.contains_key("ancestral_interval_seconds"));
        assert!(!r.skill_use.contains_key("ancestral_echoes"));
        assert!(!r.skill_use.contains_key("ancestral_effect_mult"));
        assert!(
            !r.relevant_vars
                .contains(&ScenarioVar::SecondsSinceAncestralBoost)
        );
        add_passives(
            &mut non_strike,
            "anc_bonus",
            &[("ancestral_boosted_attack_damage_+%", 50.)],
        );
        let r_with_bonus = pack_eval(non_strike, &[MainHandAvgHit]);
        approx(
            r_with_bonus.metrics[&MainHandAvgHit],
            r.metrics[&MainHandAvgHit],
        );
    }

    // Fail-closed: dual-wielding on a Strike, competing AncestralInterval, non-weapon, Squire, invalid roll.
    let mut dual = strike.clone();
    dual.equipped_bases.push((WeaponOff, ENDGAME_SWORD.into()));
    let mut competing = strike.clone();
    link_main_support(&mut competing, "SupportAncestralCallPlayer");
    strike.skip_base_implicits = true;
    let mut passive = strike.clone();
    add_stat(&mut passive, "bad_anc", TIMER, 6000.);
    strike
        .packets
        .push(local_roll("zero-anc", WeaponMain, TIMER, 0.));
    for invalid in [dual, competing, passive, strike] {
        assert_rejected_stat(
            &pack_eval(invalid, &[MainHandAvgHit]),
            "unexecuted_mod_key",
            TIMER,
        );
    }
    let mut bad_squire = physical(100.);
    bad_squire.squire_weapons.push(main_hand(50., 1., 0.));
    bad_squire.packet_targets.insert("sq-anc".into(), 2);
    bad_squire
        .packets
        .push(local_roll("sq-anc", WeaponMain, TIMER, 6000.));
    assert_rejected_stat(
        &eval_build(bad_squire, &[MainHandAvgHit]),
        "unexecuted_mod_key",
        TIMER,
    );
}

#[test]
fn ambushing_lucky_damage_and_corrupted_blood_scope_to_ambushing_attack_and_owning_hand() {
    const ORNATE_KNIFE: &str = "Metadata/Items/Weapons/OneHandWeapons/Daggers/FourDagger6Endgame";
    const RITUAL_DAGGER: &str = "Metadata/Items/Weapons/OneHandWeapons/Daggers/FourDagger8Endgame";
    const LOCAL_LUCKY: &str = "local_damage_lucky_with_ambushing_skills";
    const GLOBAL_CB: &str = "ambushing_strikes_inflict_corrupted_blood_%_damage_dealt";
    const LOCAL_CB: &str = "local_ambushing_strikes_inflict_corrupted_blood_%_damage_dealt";
    const PHYS_CB: &str = "local_inflict_%_of_physical_damage_as_corrupted_blood_on_hit";

    // Hand-checked Lucky Ambushing damage + global Ambushing Corrupted Blood on owning hand only.
    let dagger_spec = |slot| WeaponSpec {
        slot,
        base_phys_min: 100.,
        base_phys_max: 400.,
        base_aps: 1.,
        base_crit_pct: 0.,
        ..Default::default()
    };
    let chaos_pkt = |id, slot| {
        item_pkt(
            id,
            slot,
            &[
                ("local_minimum_added_chaos_damage", 50., true),
                ("local_maximum_added_chaos_damage", 200., true),
            ],
        )
    };
    let mut dw = BuildSpec {
        weapons: vec![dagger_spec(WeaponMain), dagger_spec(WeaponOff)],
        packets: vec![
            chaos_pkt("mh-chaos", WeaponMain),
            chaos_pkt("oh-chaos", WeaponOff),
            local_roll("mh-lucky", WeaponMain, LOCAL_LUCKY, 1.),
            item_pkt("mh-global-cb", WeaponMain, &[(GLOBAL_CB, 35., false)]),
        ],
        ..Default::default()
    };
    // Absent Ambushing context: normal roll (250 + 125 = 375), no Corrupted Blood inflicted.
    let r_off = checked(eval_build(dw.clone(), &[MainHandAvgHit, OffHandAvgHit]));
    approx(r_off.metrics[&MainHandAvgHit], 375.);
    approx(r_off.metrics[&OffHandAvgHit], 375.);
    assert!(
        !r_off
            .skill_use
            .contains_key("corrupted_blood_inflicted_on_hit")
    );
    assert!(
        !r_off
            .skill_use
            .contains_key("off_hand_corrupted_blood_inflicted_on_hit")
    );
    assert!(r_off.relevant_conditions.contains(&ConditionKey::Ambushing));

    // With Ambushing: MainHand is Lucky ((100+800)/3 + (50+400)/3 = 450); OffHand stays 375.
    // Global 35% Ambushing Corrupted Blood uses total dealt hit damage (Phys + Chaos) per hand.
    activate(&mut dw, ConditionKey::Ambushing);
    let r_on = checked(eval_build(dw, &[MainHandAvgHit, OffHandAvgHit]));
    approx(r_on.metrics[&MainHandAvgHit], 450.);
    approx(r_on.metrics[&OffHandAvgHit], 375.);
    approx(
        r_on.skill_use["corrupted_blood_inflicted_on_hit"],
        450. * 0.35,
    );
    approx(
        r_on.skill_use["off_hand_corrupted_blood_inflicted_on_hit"],
        375. * 0.35,
    );

    // Local Ambushing Corrupted Blood isolates to the owning hand and combines cleanly with Phys-only CB.
    let mut dw_local_cb = BuildSpec {
        weapons: vec![dagger_spec(WeaponMain), dagger_spec(WeaponOff)],
        packets: vec![
            chaos_pkt("mh-chaos", WeaponMain),
            chaos_pkt("oh-chaos", WeaponOff),
            local_roll("mh-local-cb", WeaponMain, LOCAL_CB, 20.),
            local_roll("mh-phys-cb", WeaponMain, PHYS_CB, 50.),
        ],
        ..Default::default()
    };
    let r_no_amb_cb = checked(eval_build(dw_local_cb.clone(), &[MainHandAvgHit]));
    // Only Phys-only 50% of 250 = 125 applies without Ambushing; OffHand gets nothing.
    approx(
        r_no_amb_cb.skill_use["corrupted_blood_inflicted_on_hit"],
        125.,
    );
    assert!(
        !r_no_amb_cb
            .skill_use
            .contains_key("off_hand_corrupted_blood_inflicted_on_hit")
    );
    activate(&mut dw_local_cb, ConditionKey::Ambushing);
    let r_amb_cb = checked(eval_build(dw_local_cb, &[MainHandAvgHit]));
    // MainHand: 50% of 250 Phys (125) + 20% of 375 total (75) = 200; OffHand stays absent.
    approx(r_amb_cb.skill_use["corrupted_blood_inflicted_on_hit"], 200.);
    assert!(
        !r_amb_cb
            .skill_use
            .contains_key("off_hand_corrupted_blood_inflicted_on_hit")
    );

    // Locked pack integration: Ornate Knife + Ritual Dagger on Viper Strike, Malice passive on Sandblast,
    // and DoesNotBreakStealth (`EtherealKnivesPlayer`) stays unable to Ambush.
    let mut viper = skill("ViperStrikePlayer", 20);
    viper.equipped_bases = vec![
        (WeaponMain, ORNATE_KNIFE.into()),
        (WeaponOff, RITUAL_DAGGER.into()),
    ];
    let r_viper_off = pack_eval(viper.clone(), &[MainHandAvgHit, OffHandAvgHit]);
    assert!(
        !r_viper_off
            .coverage_gate
            .unsupported
            .iter()
            .any(|u| u.stat_id == LOCAL_LUCKY || u.stat_id == LOCAL_CB)
    );
    assert!(
        !r_viper_off
            .skill_use
            .contains_key("off_hand_corrupted_blood_inflicted_on_hit")
    );
    activate(&mut viper, ConditionKey::Ambushing);
    let r_viper_on = pack_eval(viper, &[MainHandAvgHit, OffHandAvgHit]);
    assert!(r_viper_on.metrics[&MainHandAvgHit] > r_viper_off.metrics[&MainHandAvgHit]);
    approx(
        r_viper_on.metrics[&OffHandAvgHit],
        r_viper_off.metrics[&OffHandAvgHit],
    );
    assert!(
        !r_viper_on
            .skill_use
            .contains_key("corrupted_blood_inflicted_on_hit")
    );
    assert!(r_viper_on.skill_use["off_hand_corrupted_blood_inflicted_on_hit"] > 0.);

    // The creation action does not hit. Malice belongs to the Sand Disk attack.
    let mut sandblast = level_20_part("SandblastPlayer", 1);
    sandblast.equipped_bases = vec![(WeaponMain, ENDGAME_SWORD.into())];
    sandblast.skip_base_implicits = true;
    sandblast.allocated_passives.push(8478); // Weapon Mastery: Malice (30% Ambushing CB)
    let r_sb_off = pack_eval(sandblast.clone(), &[MainHandAvgHit]);
    assert!(
        !r_sb_off
            .coverage_gate
            .unsupported
            .iter()
            .any(|u| u.stat_id == GLOBAL_CB)
    );
    assert!(
        !r_sb_off
            .skill_use
            .contains_key("corrupted_blood_inflicted_on_hit")
    );
    activate(&mut sandblast, ConditionKey::Ambushing);
    let r_sb_on = pack_eval(sandblast, &[MainHandAvgHit]);
    assert!(r_sb_on.skill_use["corrupted_blood_inflicted_on_hit"] > 0.);

    // Ethereal Knives (`DoesNotBreakStealth`) cannot be Ambushing even when toggled.
    let mut ek = skill("EtherealKnivesPlayer", 20);
    ek.equipped_bases = vec![
        (WeaponMain, ORNATE_KNIFE.into()),
        (WeaponOff, RITUAL_DAGGER.into()),
    ];
    ek.packets
        .push(item_pkt("ek-cb-mh", WeaponMain, &[(GLOBAL_CB, 39., false)]));
    ek.packets
        .push(item_pkt("ek-cb-oh", WeaponOff, &[(GLOBAL_CB, 39., false)]));
    let r_ek_off = pack_eval(ek.clone(), &[MainHandAvgHit, OffHandAvgHit]);
    assert!(
        !r_ek_off
            .coverage_gate
            .unsupported
            .iter()
            .any(|u| matches!(u.stat_id.as_str(), LOCAL_LUCKY | LOCAL_CB | GLOBAL_CB))
    );
    assert!(
        !r_ek_off
            .relevant_conditions
            .contains(&ConditionKey::Ambushing)
    );
    activate(&mut ek, ConditionKey::Ambushing);
    let r_ek_on = pack_eval(ek, &[MainHandAvgHit, OffHandAvgHit]);
    approx(
        r_ek_on.metrics[&MainHandAvgHit],
        r_ek_off.metrics[&MainHandAvgHit],
    );
    approx(
        r_ek_on.metrics[&OffHandAvgHit],
        r_ek_off.metrics[&OffHandAvgHit],
    );
    assert!(
        !r_ek_on
            .skill_use
            .contains_key("corrupted_blood_inflicted_on_hit")
    );
    assert!(
        !r_ek_on
            .skill_use
            .contains_key("off_hand_corrupted_blood_inflicted_on_hit")
    );

    // Spells do not gain Ambushing Attack Corrupted Blood or local Ambushing Lucky Damage.
    let mut sp = fire_spell();
    add_passives(
        &mut sp,
        "sp-cb",
        &[(GLOBAL_CB, 30.), ("ambushing_skill_damage_+%", 20.)],
    );
    let normal = checked(eval_build(sp.clone(), &[MainHandAvgHit]));
    activate(&mut sp, ConditionKey::Ambushing);
    let r_sp = checked(eval_build(sp, &[MainHandAvgHit]));
    approx(
        r_sp.metrics[&MainHandAvgHit],
        normal.metrics[&MainHandAvgHit],
    );
    assert!(!r_sp.relevant_conditions.contains(&ConditionKey::Ambushing));
    assert!(
        !r_sp
            .skill_use
            .contains_key("corrupted_blood_inflicted_on_hit")
    );

    // Fail-closed: local_* on global Player passive or Squire, or non-positive/invalid values.
    for stat in [LOCAL_LUCKY, LOCAL_CB] {
        let mut bad_global = physical(100.);
        add_passives(&mut bad_global, "bad-global", &[(stat, 1.)]);
        assert_rejected_stat(
            &eval_build(bad_global, &[MainHandAvgHit]),
            "unexecuted_mod_key",
            stat,
        );

        let mut bad_squire = physical(100.);
        bad_squire.squire_weapons.push(main_hand(50., 1., 0.));
        bad_squire.packet_targets.insert("sq-amb".into(), 2);
        bad_squire
            .packets
            .push(local_roll("sq-amb", WeaponMain, stat, 1.));
        assert_rejected_stat(
            &eval_build(bad_squire, &[MainHandAvgHit]),
            "unexecuted_mod_key",
            stat,
        );
    }

    let mut bad_zero_cb = physical(100.);
    add_passives(&mut bad_zero_cb, "bad-zero-cb", &[(GLOBAL_CB, 0.)]);
    assert_rejected_stat(
        &eval_build(bad_zero_cb, &[MainHandAvgHit]),
        "unexecuted_mod_key",
        GLOBAL_CB,
    );
}

fn defiler_spell(types: &[&str]) -> BuildSpec {
    BuildSpec {
        base_life: 1000.,
        skip_base_implicits: true,
        active_skill_types: types.iter().map(|s| (*s).into()).collect(),
        spell_base: Some(pobr_core::SpellSpec {
            base_phys: 100.,
            base_cast_rate: 1.,
            base_crit_pct: 10.,
            ..Default::default()
        }),
        ..Default::default()
    }
}

#[test]
fn defiler_stacks_scale_physical_spells_and_mitigate_physical_hits() {
    use ScenarioVar::DefilerStacks;
    let mut non_bone = defiler_spell(&["Spell", "Physical", "Hit"]);
    non_bone.allocated_passives = vec![4810, 33229, 26563];
    let r0 = checked(pack_eval(
        non_bone.clone(),
        &[
            MainHandAvgHit,
            CritChance,
            PhysMaxHit,
            FireMaxHit,
            DotDamageTakenMult,
        ],
    ));
    approx(r0.metrics[&MainHandAvgHit], 100.);
    approx(r0.metrics[&CritChance], 0.10);
    approx(r0.metrics[&PhysMaxHit], 1000.);
    approx(r0.metrics[&FireMaxHit], 1000.);
    approx(r0.metrics[&DotDamageTakenMult], 100.);
    approx(r0.skill_use["defiler_stacks"], 0.);
    approx(r0.skill_use["max_defiler_stacks"], 10.);
    approx(r0.skill_use["defiler_corpse_interval_seconds"], 3.);
    approx(r0.skill_use["defiler_lost_on_physical_hit"], 1.);
    assert!(!r0.skill_use.contains_key("defiler_consumed_on_use"));
    assert!(r0.relevant_vars.contains(&DefilerStacks));
    assert!(
        !r0.derived_conditions
            .contains(&ConditionKey::ConsumedCorpseRecently)
    );

    // Active Defiler on a non-Bone Physical Spell (as in builds 132/134/136/137):
    //    10% more Physical Spell damage (constant across 1..=10 stacks) + -150 flat Physical Hit
    //    damage taken, while Bone Spike (+30% crit / consume 1) stays inactive for non-Bone spells.
    for (raw_stacks, expected_stacks) in [(1., 1.), (5., 5.), (15., 10.)] {
        let mut active = non_bone.clone();
        set_var(&mut active, DefilerStacks, raw_stacks);
        active.scenario.enemy_hit_damage = Some([500., 0., 0., 0., 0.]);
        let r = checked(pack_eval(
            active,
            &[
                MainHandAvgHit,
                CritChance,
                PhysMaxHit,
                FireMaxHit,
                DotDamageTakenMult,
                Ehp,
            ],
        ));
        approx(r.skill_use["defiler_stacks"], expected_stacks);
        approx(r.skill_use["max_defiler_stacks"], 10.);
        approx(r.metrics[&MainHandAvgHit], 110.);
        approx(r.metrics[&CritChance], 0.10);
        approx(r.metrics[&PhysMaxHit], 1150.);
        approx(r.metrics[&FireMaxHit], 1000.);
        approx(r.metrics[&DotDamageTakenMult], 100.);
        // 500 phys hit - 150 flat = 350 taken -> EHP = 1000 / (350 / 500).
        approx(r.metrics[&Ehp], 1000. * 500. / 350.);
        assert!(!r.skill_use.contains_key("defiler_consumed_on_use"));
    }
}

#[test]
fn bone_spells_consume_one_defiler_for_critical_chance() {
    use ScenarioVar::DefilerStacks;
    let mut bone_spell = defiler_spell(&["Bone", "Spell", "Physical", "Hit"]);
    bone_spell.allocated_passives = vec![4810, 33229, 26563];
    let r_bone_0 = checked(pack_eval(bone_spell.clone(), &[MainHandAvgHit, CritChance]));
    approx(r_bone_0.metrics[&MainHandAvgHit], 100.);
    approx(r_bone_0.metrics[&CritChance], 0.10);
    assert!(!r_bone_0.skill_use.contains_key("defiler_consumed_on_use"));

    for (stacks, left) in [(1., 0.), (4., 3.)] {
        let mut active_bone = bone_spell.clone();
        set_var(&mut active_bone, DefilerStacks, stacks);
        let r = checked(pack_eval(active_bone, &[MainHandAvgHit, CritChance]));
        approx(r.metrics[&MainHandAvgHit], 110.);
        approx(r.metrics[&CritChance], 0.13);
        approx(r.skill_use["defiler_consumed_on_use"], 1.);
        approx(r.skill_use["expected_defiler_left"], left);
    }

    // Real pack Bone Spell (`BoneBlastPlayer`) maps native `"Bone"` skill type to `TagMask::BONE`.
    let mut blast = skill("BoneBlastPlayer", 20);
    blast.allocated_passives = vec![4810, 26563];
    let r_blast_0 = checked(pack_eval(blast.clone(), &[MainHandAvgHit, CritChance]));
    set_var(&mut blast, DefilerStacks, 2.);
    let r_blast_2 = checked(pack_eval(blast, &[MainHandAvgHit, CritChance]));
    approx(
        r_blast_2.metrics[&MainHandAvgHit],
        r_blast_0.metrics[&MainHandAvgHit] * 1.10,
    );
    approx(
        r_blast_2.metrics[&CritChance],
        r_blast_0.metrics[&CritChance] * 1.30,
    );
    approx(r_blast_2.skill_use["defiler_consumed_on_use"], 1.);
    approx(r_blast_2.skill_use["expected_defiler_left"], 1.);

    // Ineligible skill types: Fire Spell and Physical Attack get neither 10% more Physical
    //    Spell damage nor Bone Spike crit; non-Spell Bone skill does not trigger Bone Spike.
    let mut fire = fire_spell();
    fire.allocated_passives = vec![4810, 26563];
    set_var(&mut fire, DefilerStacks, 3.);
    let r_fire = checked(pack_eval(fire, &[MainHandAvgHit]));
    approx(r_fire.metrics[&MainHandAvgHit], 100.);

    let mut phys_atk = physical(100.);
    phys_atk.weapons[0].base_crit_pct = 10.;
    phys_atk.active_skill_types = ["Attack", "Bone", "Physical"].map(String::from).into();
    phys_atk.allocated_passives = vec![4810, 26563];
    set_var(&mut phys_atk, DefilerStacks, 3.);
    let r_atk = checked(pack_eval(phys_atk, &[MainHandAvgHit, CritChance]));
    approx(r_atk.metrics[&MainHandAvgHit], 100.);
    approx(r_atk.metrics[&CritChance], 0.10);
    assert!(!r_atk.skill_use.contains_key("defiler_consumed_on_use"));
}

#[test]
fn osteomancy_scales_defiler_magnitude_and_caps_stacks() {
    use ScenarioVar::DefilerStacks;
    let affinity = [
        ("bones_buff_effect_+%", 10.),
        ("bone_skill_damage_+%", 12.),
        ("maximum_bones_buff_+", 2.),
        (
            "chance_%_to_gain_bones_buff_on_hitting_rare_or_unique_with_bone_skill",
            10.,
        ),
    ];
    let mut aff_bone = defiler_spell(&["Bone", "Spell", "Physical", "Hit"]);
    aff_bone.allocated_passives = vec![33229];
    add_passives(&mut aff_bone, "aff15", &affinity);
    set_var(&mut aff_bone, DefilerStacks, 15.);
    let r_aff_norm = checked(pack_eval(aff_bone.clone(), &[MainHandAvgHit, PhysMaxHit]));
    approx(r_aff_norm.skill_use["defiler_stacks"], 12.);
    approx(r_aff_norm.skill_use["max_defiler_stacks"], 12.);
    approx(r_aff_norm.skill_use["defiler_effect_mult"], 110.);
    // 100 * 1.12 (bone skill inc) * 1.11 (trunc(10 * 1.10) = 11% more Phys Spell).
    approx(r_aff_norm.metrics[&MainHandAvgHit], 100. * 1.12 * 1.11);
    approx(r_aff_norm.metrics[&PhysMaxHit], 1150.);
    assert!(
        !r_aff_norm
            .skill_use
            .contains_key("defiler_on_bone_hit_rare_unique_pct")
    );
    assert!(r_aff_norm.relevant_vars.contains(&DefilerStacks));
    assert!(
        r_aff_norm
            .relevant_conditions
            .contains(&ConditionKey::EnemyRareOrUnique)
    );

    activate(&mut aff_bone, ConditionKey::EnemyRareOrUnique);
    let r_aff_rare = checked(pack_eval(aff_bone, &[MainHandAvgHit]));
    approx(
        r_aff_rare.skill_use["defiler_on_bone_hit_rare_unique_pct"],
        10.,
    );

    let mut aff_non_bone = defiler_spell(&["Spell", "Physical", "Hit"]);
    add_passives(&mut aff_non_bone, "aff15", &affinity);
    activate(&mut aff_non_bone, ConditionKey::EnemyRareOrUnique);
    set_var(&mut aff_non_bone, DefilerStacks, 2.);
    let r_aff_nb = checked(pack_eval(aff_non_bone, &[MainHandAvgHit]));
    approx(r_aff_nb.metrics[&MainHandAvgHit], 111.);
    assert!(
        !r_aff_nb
            .skill_use
            .contains_key("defiler_on_bone_hit_rare_unique_pct")
    );
}

#[test]
fn defiler_requires_a_source_and_valid_consumption_flags() {
    use ScenarioVar::DefilerStacks;
    let mut sourceless = defiler_spell(&["Bone", "Spell", "Physical", "Hit"]);
    sourceless.allocated_passives = vec![33229, 26563];
    add_passives(
        &mut sourceless,
        "no_src",
        &[("maximum_bones_buff_+", 2.), ("bones_buff_effect_+%", 50.)],
    );
    set_var(&mut sourceless, DefilerStacks, 5.);
    let r_src = checked(pack_eval(
        sourceless,
        &[MainHandAvgHit, CritChance, PhysMaxHit],
    ));
    approx(r_src.metrics[&MainHandAvgHit], 100.);
    approx(r_src.metrics[&CritChance], 0.10);
    approx(r_src.metrics[&PhysMaxHit], 1000.);
    assert!(!r_src.skill_use.contains_key("defiler_stacks"));
    assert!(!r_src.skill_use.contains_key("defiler_consumed_on_use"));
    assert!(!r_src.relevant_vars.contains(&DefilerStacks));

    // Orphaned Bone Spike stats and invalid flag / interval values fail closed.
    for orphan in [
        "skill_consume_bones_buff_to_gain_critical_strike_chance_+%",
        "skill_has_consumed_bones_buff_for_critical_strike_chance_+%",
    ] {
        let mut b = defiler_spell(&["Bone", "Spell", "Physical"]);
        add_stat(&mut b, "orphan", orphan, 1.);
        assert_rejected_stat(&pack_eval(b, &[CritChance]), "unmapped_stat_id", orphan);
    }
    let mut bad_flag = defiler_spell(&["Bone", "Spell", "Physical"]);
    add_passives(
        &mut bad_flag,
        "bad_flag",
        &[
            (
                "skill_consume_bones_buff_to_gain_critical_strike_chance_+%",
                30.,
            ),
            (
                "skill_has_consumed_bones_buff_for_critical_strike_chance_+%",
                2.,
            ),
        ],
    );
    assert_rejected_stat(
        &pack_eval(bad_flag, &[CritChance]),
        "invalid_skill_flag",
        "skill_consume_bones_buff_to_gain_critical_strike_chance_+%",
    );
    for (bad_val, reason) in [
        (0., "unexecuted_mod_key"),
        (-1., "unexecuted_mod_key"),
        (2., "unexecuted_mod_key"),
        (f64::NAN, "non_finite_value"),
    ] {
        let mut bad_int = defiler_spell(&["Spell", "Physical"]);
        add_stat(
            &mut bad_int,
            "bad_int",
            "consume_nearby_corpse_every_3_seconds_to_gain_bones_buff",
            bad_val,
        );
        assert_rejected_stat(
            &pack_eval(bad_int, &[MainHandAvgHit]),
            reason,
            "consume_nearby_corpse_every_3_seconds_to_gain_bones_buff",
        );
    }

    // The scenario must survive a save and reload.
    let mut sc = pobr_core::ScenarioInput::default();
    sc.vars.insert(DefilerStacks, 4.);
    let json = serde_json::to_string(&sc).unwrap();
    assert!(json.contains("\"defiler_stacks\":4.0"));
    let roundtrip: pobr_core::ScenarioInput = serde_json::from_str(&json).unwrap();
    assert_eq!(roundtrip, sc);
}

#[test]
fn granted_skills_receive_matching_masteries_and_ice_bite() {
    use ConditionKey::EnemyUnique;
    let run = |b| pack_eval(b, &[MainHandAvgHit, MaxLife, MaxMana, MaxEs]);

    // Granted-child Mastery gem-level supports (`FrostflameReservationPlayer`, `ExplosiveTransmutationPlayer`).
    let no_unsup = |r: pobr_core::EvalReport| {
        assert!(
            r.coverage_gate.unsupported.is_empty() && r.coverage_gate.ambiguous.is_empty(),
            "{:?}",
            r.coverage_gate
        );
        r
    };
    let ff = "FrostflameReservationPlayer";
    let ff_hit = "TriggeredFrostflamePlayer";
    let mut ff_b = fire_spell();
    ff_b.active_buffs.push(level_20(ff));
    let r_ff0 = no_unsup(run(ff_b.clone()));
    approx(r_ff0.buff_stats[ff_hit]["main_hand_avg_hit"], 101.5);
    let mut ff_cold = ff_b.clone();
    link_buff(&mut ff_cold, ff, "SupportColdMasteryPlayer");
    let r_ff_cold = no_unsup(run(ff_cold.clone()));
    approx(r_ff_cold.buff_stats[ff_hit]["main_hand_avg_hit"], 117.5);
    let mut ff_fire = ff_b.clone();
    link_buff(&mut ff_fire, ff, "SupportFireMasteryPlayer");
    let r_ff_fire = no_unsup(run(ff_fire));
    approx(r_ff_fire.buff_stats[ff_hit]["main_hand_avg_hit"], 117.5);
    // Cold Mastery and Fire Mastery share the `Mastery` support gem family and cannot stack.
    let mut ff_both = ff_cold;
    link_buff(&mut ff_both, ff, "SupportFireMasteryPlayer");
    assert_reason(&run(ff_both), "duplicate_support_family");
    let mut bad_ff = ff_b.clone();
    link_buff(&mut bad_ff, ff, "SupportLightningMasteryPlayer");
    assert_rejected_stat(
        &run(bad_ff),
        "unmodeled_buff_support",
        "supported_lightning_skill_gem_level_+",
    );

    let et = "ExplosiveTransmutationPlayer";
    let et_hit = "TriggeredExplosiveTransmutationExplosionPlayer";
    let mut et_b = fire_spell();
    et_b.active_buffs.push(level_20(et));
    approx(
        checked(run(et_b.clone())).buff_stats[et_hit]["main_hand_avg_hit"],
        186.0,
    );
    link_buff(&mut et_b, et, "SupportPhysicalMasteryPlayer");
    approx(
        checked(run(et_b)).buff_stats[et_hit]["main_hand_avg_hit"],
        213.5,
    );
    let mut et_main = skill(et, 20);
    link_main_support(&mut et_main, "SupportPhysicalMasteryPlayer");
    approx(
        checked(run(et_main)).buff_stats[et_hit]["main_hand_avg_hit"],
        213.5,
    );

    // Granted-child `BuffOwner` player buff (`FrostflameReservationPlayer` + `SupportIceBitePlayerTwo`).
    let mut ib = physical(100.);
    ib.active_buffs.push(level_20(ff));
    link_buff(&mut ib, ff, "SupportIceBitePlayerTwo");
    approx(no_unsup(run(ib.clone())).metrics[&MainHandAvgHit], 100.);
    set_var(&mut ib, ScenarioVar::SecondsSinceSupportedFreeze, 2.);
    approx(no_unsup(run(ib.clone())).metrics[&MainHandAvgHit], 130.);
    set_var(&mut ib, ScenarioVar::SecondsSinceSupportedFreeze, 7.);
    approx(no_unsup(run(ib.clone())).metrics[&MainHandAvgHit], 100.);
    activate(&mut ib, EnemyUnique);
    approx(no_unsup(run(ib)).metrics[&MainHandAvgHit], 130.);

    // Unarmed Karui Stone cannot hit, so both `SupportIceBitePlayerTwo` and `SupportElementalArmamentPlayerTwo`
    // fail closed until a martial weapon is equipped.
    let karui = "CulturalBannerKaruiPlayer";
    let stone = "CulturalBannerKaruiStonePlayer";
    let mut karui_b = fire_spell();
    karui_b.active_buffs.push(level_20(karui));
    link_buff(&mut karui_b, karui, "SupportIceBitePlayerTwo");
    link_buff(&mut karui_b, karui, "SupportElementalArmamentPlayerTwo");
    assert_rejected_stat(
        &run(karui_b.clone()),
        "unmodeled_buff_support",
        "support_ice_bite_buff_grant_%_added_cold_attack_damage",
    );
    assert_rejected_stat(
        &run(karui_b.clone()),
        "unmodeled_buff_support",
        "support_attack_skills_elemental_damage_+%_final",
    );
    common::equip_bow(&mut karui_b);
    let armed_karui = checked(run(karui_b));
    assert!(armed_karui.buff_stats[stone]["main_hand_avg_hit"] > 0.);
}

#[test]
fn secondary_hit_supports_require_a_compatible_damage_source() {
    use ConditionKey::EnemyIgnited;
    let ff = "FrostflameReservationPlayer";
    let run = |b| pack_eval(b, &[MainHandAvgHit]);
    let wd = "WindDancerPlayer";
    let wd_hit = "TriggeredWindDancerPlayer";
    let mut wd_base = fire_spell();
    common::equip_bow(&mut wd_base);
    wd_base.active_buffs.push(level_20(wd));
    set_var(&mut wd_base, ScenarioVar::WindDancerStacks, 0.);
    let wd_avg = checked(run(wd_base.clone())).buff_stats[wd_hit]["main_hand_avg_hit"];

    let mut wd_imm = wd_base.clone();
    link_buff(&mut wd_imm, wd, "SupportImmolatePlayer");
    let r_imm_off = checked(run(wd_imm.clone()));
    assert!(r_imm_off.relevant_conditions.contains(&EnemyIgnited));
    approx(r_imm_off.buff_stats[wd_hit]["main_hand_avg_hit"], wd_avg);
    activate(&mut wd_imm, EnemyIgnited);
    approx(
        checked(run(wd_imm)).buff_stats[wd_hit]["main_hand_avg_hit"],
        wd_avg * 1.3,
    );

    let mut wd_stun = wd_base.clone();
    link_buff(&mut wd_stun, wd, "SupportStunPlayerThree");
    let r_wd_stun = checked(run(wd_stun));
    approx(
        r_wd_stun.buff_stats[wd_hit]["main_hand_avg_hit"],
        wd_avg * 0.5,
    );
    approx(r_wd_stun.buff_stats[wd_hit]["stun_buildup_mult"], 400.);

    let mut unarmed_wd = fire_spell();
    unarmed_wd.active_buffs.push(level_20(wd));
    link_buff(&mut unarmed_wd, wd, "SupportImmolatePlayer");
    link_buff(&mut unarmed_wd, wd, "SupportStunPlayerThree");
    assert_rejected_stat(
        &run(unarmed_wd.clone()),
        "unmodeled_buff_support",
        "non_skill_base_all_damage_%_to_gain_as_fire_with_attacks_vs_burning_enemies",
    );
    assert_rejected_stat(
        &run(unarmed_wd),
        "unmodeled_buff_support",
        "support_overpower_hit_damage_stun_multiplier_+%_final",
    );

    let mut magma_imm = fire_spell();
    magma_imm.active_buffs.push(level_20("MagmaBarrierPlayer"));
    link_buff(
        &mut magma_imm,
        "MagmaBarrierPlayer",
        "SupportImmolatePlayer",
    );
    assert_rejected_stat(
        &run(magma_imm.clone()),
        "unmodeled_buff_support",
        "non_skill_base_all_damage_%_to_gain_as_fire_with_attacks_vs_burning_enemies",
    );
    common::equip_armour(
        &mut magma_imm,
        SlotKind::Shield,
        "Metadata/Items/Armours/Shields/FourShieldStr1",
        [150., 0., 0., 0.],
    );
    let magma_off =
        checked(run(magma_imm.clone())).buff_stats["MagmaSprayPlayer"]["main_hand_avg_hit"];
    activate(&mut magma_imm, EnemyIgnited);
    approx(
        checked(run(magma_imm)).buff_stats["MagmaSprayPlayer"]["main_hand_avg_hit"],
        magma_off * 1.3,
    );

    let mut spell_imm = fire_spell();
    spell_imm.active_buffs.push(level_20(ff));
    link_buff(&mut spell_imm, ff, "SupportImmolatePlayer");
    assert_rejected_stat(
        &run(spell_imm),
        "unmodeled_buff_support",
        "non_skill_base_all_damage_%_to_gain_as_fire_with_attacks_vs_burning_enemies",
    );
}

#[test]
fn zero_cost_and_duration_modifiers_require_a_matching_primary_effect() {
    use ConditionKey::Above90PctMana;
    let karui = "CulturalBannerKaruiPlayer";
    let run = |b| pack_eval(b, &[MainHandAvgHit, MaxLife, MaxMana, MaxEs]);
    let aa = "ArcticArmourPlayer";
    let mut aa_b = fire_spell();
    aa_b.active_buffs.push(level_20(aa));
    link_buff(&mut aa_b, aa, "SupportZenithPlayerTwo");
    approx(
        checked(run(aa_b.clone())).buff_stats[aa]["main_hand_avg_hit"],
        205.,
    );
    activate(&mut aa_b, Above90PctMana);
    approx(
        checked(run(aa_b)).buff_stats[aa]["main_hand_avg_hit"],
        266.5,
    );

    let mut bad_war = fire_spell();
    bad_war
        .active_buffs
        .push(level_20("WarBannerReservationPlayer"));
    link_buff(
        &mut bad_war,
        "WarBannerReservationPlayer",
        "SupportEfficiencyPlayerTwo",
    );
    assert_rejected_stat(
        &run(bad_war),
        "unmodeled_buff_support",
        "support_inspiration_cost_+%_final",
    );

    let ezo = "CulturalBannerEzomytePlayer";
    let mut ezo_lim = fire_spell();
    ezo_lim.active_buffs.push(level_20(ezo));
    link_buff(&mut ezo_lim, ezo, "SupportIncreaseLimitPlayerTwo");
    approx(checked(run(ezo_lim)).buff_stats[ezo]["skill_limit"], 2.);

    let mut bad_ezo_dur = fire_spell();
    bad_ezo_dur.active_buffs.push(level_20(ezo));
    link_buff(&mut bad_ezo_dur, ezo, "ProlongedDurationSupportPlayerTwo");
    assert_rejected_stat(
        &run(bad_ezo_dur),
        "unmodeled_buff_support",
        "support_more_duration_skill_effect_duration_+%_final",
    );

    let mut karui_lim = fire_spell();
    karui_lim.active_buffs.push(level_20(karui));
    link_buff(&mut karui_lim, karui, "SupportIncreaseLimitPlayerTwo");
    let r_karui_lim = checked(run(karui_lim));
    approx(r_karui_lim.buff_stats[karui]["skill_limit"], 2.);
    approx(r_karui_lim.buff_stats[karui]["duration_mult"], 60.);

    for buff in ["SacredGroundPlayer", "SigilOfPowerPlayer"] {
        let mut rite = fire_spell();
        rite.active_buffs.push(level_20(buff));
        link_buff(&mut rite, buff, "SupportUhtredsRitePlayer");
        approx(
            checked(run(rite.clone())).buff_stats[buff]["overflowing_chalice_duration_seconds"],
            10.,
        );

        let mut bad_eff = fire_spell();
        bad_eff.active_buffs.push(level_20(buff));
        link_buff(&mut bad_eff, buff, "SupportEfficiencyPlayerTwo");
        assert_rejected_stat(
            &run(bad_eff),
            "unmodeled_buff_support",
            "support_inspiration_cost_+%_final",
        );
    }
    let mut sigil_pact = BuildSpec {
        base_mana: 1000.,
        active_buffs: vec![
            level_20("SigilOfPowerPlayer"),
            level_20("PyromanticPactPlayer"),
        ],
        ..fire_spell()
    };
    set_var(&mut sigil_pact, ScenarioVar::MissingManaPct, 0.);
    link_buff(
        &mut sigil_pact,
        "SigilOfPowerPlayer",
        "SupportUhtredsRitePlayer",
    );
    let cost_no_flask =
        checked(run(sigil_pact.clone())).buff_stats["SigilOfPowerPlayer"]["mana_cost"];
    set_var(&mut sigil_pact, ScenarioVar::SecondsSinceManaFlaskUse, 4.);
    let cost_with_flask = checked(run(sigil_pact)).buff_stats["SigilOfPowerPlayer"]["mana_cost"];
    assert!(cost_no_flask > 0. && cost_with_flask < cost_no_flask);

    // Secondary `WolfPouncePlayer` projects only its zero-cost triggered mark; parent-attack cost
    // supports are skipped instead of failing on `WolfPounceMarkPlayer`, while manual marks still pay them.
    let mut wolf = fire_spell();
    wolf.active_buffs.push(level_20("WolfPouncePlayer"));
    link_buff(&mut wolf, "WolfPouncePlayer", "SupportBloodMagicPlayer");
    link_buff(&mut wolf, "WolfPouncePlayer", "SupportEfficiencyPlayerTwo");
    let trace = checked(
        pobr_core::Session::open_with_pack(wolf.clone(), load_pack())
            .unwrap()
            .eval_with_sources(&[]),
    );
    for id in ["SupportBloodMagicPlayer", "SupportEfficiencyPlayerTwo"] {
        assert_eq!(
            trace.source_routes[&format!("buff_support:WolfPouncePlayer:{id}")],
            [pobr_core::SourceRoute::OutsideProjection {
                target: "WolfPounceMarkPlayer".into()
            }]
        );
    }
    let _ = checked(run(wolf));

    let mut manual_mark = fire_spell();
    manual_mark
        .active_buffs
        .push(level_20("FreezingMarkPlayer"));
    link_buff(
        &mut manual_mark,
        "FreezingMarkPlayer",
        "SupportBloodMagicPlayer",
    );
    link_buff(
        &mut manual_mark,
        "FreezingMarkPlayer",
        "SupportEfficiencyPlayerTwo",
    );
    let r_mark = checked(run(manual_mark));
    assert!(r_mark.buff_stats["FreezingMarkPlayer"]["life_cost"] > 0.);
}

#[test]
fn snipers_mark_scales_crit_mult_by_mark_effect_and_requires_active_mark() {
    let mark = "SnipersMarkPlayer";
    let run = |b| pack_eval(b, &[CritMult, MainHandAvgHit]);

    // Missing mark source fails closed when active_mark points at SnipersMarkPlayer.
    let mut missing = common::physical(100.);
    missing.scenario.active_mark = Some(mark.into());
    assert_reason(&run(missing), "missing_mark_source");

    // Level 20 (77%) + 20% quality (+15%) = 92% base critical damage bonus.
    let mut b = common::physical(100.);
    b.weapons[0].base_crit_pct = 50.0;
    b.scenario.apply_crit_average = true;
    b.active_buffs.push(level_20(mark));
    b.active_buff_qualities.push(level_20(mark));

    // Inactive mark reports its buff row without altering combat CritMult.
    let inactive = checked(run(b.clone()));
    approx(inactive.buff_stats[mark]["mark_crit_mult_pct"], 92.0);
    approx(inactive.metrics[&CritMult], 2.0);

    // Active mark adds scaled bonus directly to critical damage multiplier.
    b.scenario.active_mark = Some(mark.into());
    let active = checked(run(b.clone()));
    approx(active.buff_stats[mark]["mark_crit_mult_pct"], 92.0);
    approx(active.metrics[&CritMult], 2.92);
    // 50% crit -> 100 * (1 + 0.5 * 1.92) = 196.
    approx(active.metrics[&MainHandAvgHit], 196.0);

    // Mark effect scales `(val * scale).trunc()`, while player inc crit bonus scales base only.
    add_stat(&mut b, "mark_eff", "mark_effect_+%", 50.0);
    add_stat(&mut b, "player_crit", "critical_strike_multiplier_+", 50.0);
    let scaled = checked(run(b.clone()));
    approx(scaled.buff_stats[mark]["mark_crit_mult_pct"], 138.0);
    // Base bonus = 100 * 1.5 = 150, + mark 138 = 288 -> CritMult = 3.88.
    approx(scaled.metrics[&CritMult], 3.88);

    // Sniper's Mark grants 1/2/3 Frenzy Charges by enemy rarity (Normal/Rare/Unique),
    // reports EnemyRare/EnemyUnique as relevant conditions, and scales with Charge Profusion II.
    link_buff(&mut b, mark, "SupportChargeProfusionPlayerTwo");
    let normal_mark = checked(run(b.clone()));
    approx(
        normal_mark.buff_stats[mark]["frenzy_charges_on_mark_activate"],
        1.3,
    );
    assert!(
        normal_mark
            .relevant_conditions
            .contains(&ConditionKey::EnemyRare)
    );
    assert!(
        normal_mark
            .relevant_conditions
            .contains(&ConditionKey::EnemyUnique)
    );
    assert!(
        normal_mark
            .relevant_conditions
            .contains(&ConditionKey::EnemyRareOrUnique)
    );
    let mut rare_or_unique = b.clone();
    activate(&mut rare_or_unique, ConditionKey::EnemyRareOrUnique);
    approx(
        checked(run(rare_or_unique)).buff_stats[mark]["frenzy_charges_on_mark_activate"],
        3.9,
    );
    let mut rare = b.clone();
    activate(&mut rare, ConditionKey::EnemyRare);
    approx(
        checked(run(rare)).buff_stats[mark]["frenzy_charges_on_mark_activate"],
        2.6,
    );
    let mut unique = b;
    activate(&mut unique, ConditionKey::EnemyUnique);
    approx(
        checked(run(unique)).buff_stats[mark]["frenzy_charges_on_mark_activate"],
        3.9,
    );
}

#[test]
fn track3_buff_support_atziri_radiance_distance_and_wither() {
    let run = |b| pack_eval(b, &[MainHandAvgHit, MaxLife, MaxMana, MaxEs]);

    // 1. Atziri's Allure lets a second curse ignore the default curse limit of 1,
    //    while `curses_reflected_to_self` classifies cleanly as `complex_mechanic`.
    let mut two_curses = fire_spell();
    two_curses.scenario.enemy_resists[1] = 50.;
    two_curses.scenario.enemy_level = Some(80);
    two_curses.active_buffs.push(level_20("DespairPlayer"));
    two_curses
        .active_buffs
        .push(level_20("ElementalWeaknessPlayer"));
    let base_hit = checked(run(two_curses.clone())).metrics[&MainHandAvgHit];
    // Without Atziri's Allure, Despair uses the 1 curse slot so Elemental Weakness does not apply.
    approx(base_hit, 50.);

    link_buff(
        &mut two_curses,
        "ElementalWeaknessPlayer",
        "SupportAtzirisAllurePlayer",
    );
    let r_atziri = run(two_curses);
    assert!(r_atziri.metrics[&MainHandAvgHit] > base_hit);
    assert!(r_atziri.coverage_gate.unsupported.is_empty());
    assert_rejected_stat(&r_atziri, "complex_mechanic", "curses_reflected_to_self");

    // Detached hand-cast curse alongside Blasphemy + SupportAtzirisAllurePlayer settles
    // `curse_ignores_curse_limit` cleanly without `unmapped_stat_id`.
    let mut detached_curse = skill("DespairPlayer", 20);
    detached_curse.skill_detached_from_meta = true;
    detached_curse.active_buffs.push(level_20("DespairPlayer"));
    detached_curse
        .meta_links
        .insert("DespairPlayer".into(), ("BlasphemyPlayer".into(), 20));
    link_main_support(&mut detached_curse, "SupportAtzirisAllurePlayer");
    let r_detached = run(detached_curse);
    assert!(
        !r_detached
            .coverage_gate
            .unsupported
            .iter()
            .any(|u| u.stat_id == "curse_ignores_curse_limit"),
        "unexpected unsupported on detached curse: {:?}",
        r_detached.coverage_gate.unsupported
    );
    assert_rejected_stat(&r_detached, "complex_mechanic", "curses_reflected_to_self");

    // 2. RadiancePlayer settles secondary Fire Ignite and supports Swift Affliction II + Ignite III.
    let rad = "RadiancePlayer";
    let mut b_rad = fire_spell();
    b_rad.active_buffs.push(level_20(rad));
    link_buff(&mut b_rad, rad, "SupportSwiftAfflictionPlayerTwo");
    link_buff(&mut b_rad, rad, "SupportIgnitePlayerThree");
    let r_rad = run(b_rad);
    assert!(r_rad.buff_stats[rad]["ground_ignite_dps"] > 0.);
    assert!(r_rad.buff_stats[rad]["ignite_duration_seconds"] > 0.);
    assert!(
        !r_rad
            .coverage_gate
            .unsupported
            .iter()
            .any(|u| u.reason == "unmodeled_buff_support")
    );

    // 3. DistanceRamp on hit-capable buffs (HeraldOfIce + FarCombat II) emits
    //    missing_scenario_input:enemy_distance when unset, whereas non-hitting buffs stay unmodeled_buff_support.
    let mut ice = with_sword(fire_spell());
    ice.active_buffs.push(level_20("HeraldOfIcePlayer"));
    link_buff(&mut ice, "HeraldOfIcePlayer", "SupportFarCombatPlayerTwo");
    assert_rejected_stat(
        &run(ice.clone()),
        "missing_scenario_input:enemy_distance",
        "support_far_combat_attack_damage_+%_final_from_distance",
    );
    ice.scenario.enemy_distance = Some(70.);
    let _ = checked(run(ice));

    let mut cf = with_sword(fire_spell());
    cf.active_buffs.push(level_20("CombatFrenzyPlayer"));
    link_buff(&mut cf, "CombatFrenzyPlayer", "SupportCloseCombatPlayerTwo");
    assert_rejected_stat(
        &run(cf),
        "unmodeled_buff_support",
        "support_close_combat_attack_damage_+%_final_from_distance",
    );

    // Non-settling Attack+Hit buff skills stay `unmodeled_buff_support` whether enemy_distance is unset or set.
    let mut non_settling = with_sword(fire_spell());
    non_settling
        .active_buffs
        .push(level_20("FreezingWordPlayer"));
    link_buff(
        &mut non_settling,
        "FreezingWordPlayer",
        "SupportFarCombatPlayerTwo",
    );
    assert_rejected_stat(
        &run(non_settling.clone()),
        "unmodeled_buff_support",
        "support_far_combat_attack_damage_+%_final_from_distance",
    );
    non_settling.scenario.enemy_distance = Some(70.);
    assert_rejected_stat(
        &run(non_settling),
        "unmodeled_buff_support",
        "support_far_combat_attack_damage_+%_final_from_distance",
    );

    // 4. SupportWitheringTouchPlayer on secondary hit requires enemy_ailment_threshold,
    //    scales threshold with enemy_threshold_mult (Overwhelming Presence), and respects WitherNeverExpires.
    let mut wd = with_sword(fire_spell());
    wd.active_buffs.push(level_20("WindDancerPlayer"));
    set_var(&mut wd, ScenarioVar::WindDancerStacks, 3.);
    add_passives(
        &mut wd,
        "chaos_add",
        &[
            ("attack_minimum_added_chaos_damage", 100.),
            ("attack_maximum_added_chaos_damage", 100.),
        ],
    );
    link_buff(&mut wd, "WindDancerPlayer", "SupportWitheringTouchPlayer");
    assert_rejected_stat(
        &run(wd.clone()),
        "missing_scenario_input:enemy_ailment_threshold",
        "withered_on_hit_chance_%_for_every_100%_target_ailment_threshold_dealt_as_chaos_damage",
    );
    wd.scenario.enemy_ailment_threshold = Some(1000.);
    let r_wd = checked(run(wd.clone()));
    let base_wither = r_wd.buff_stats["TriggeredWindDancerPlayer"]["expected_wither_per_hit"];
    assert!(base_wither > 0.);
    approx(
        r_wd.buff_stats["TriggeredWindDancerPlayer"]["wither_duration_seconds"],
        4.,
    );

    // Overwhelming Presence lowers enemy ailment threshold -> higher expected wither per hit.
    let mut wd_pres = wd.clone();
    wd_pres
        .active_buffs
        .push(level_20("OverwhelmingPresencePlayer"));
    wd_pres.scenario.enemy_distance = Some(10.);
    let r_wd_pres = checked(run(wd_pres));
    assert!(
        r_wd_pres.buff_stats["TriggeredWindDancerPlayer"]["expected_wither_per_hit"] > base_wither,
        "expected OverwhelmingPresencePlayer to increase buff-hit wither"
    );

    // WitherNeverExpires reports `wither_infinite_duration: 1.0` instead of finite `wither_duration_seconds`.
    let mut wd_inf = wd;
    add_stat(
        &mut wd_inf,
        "wither_inf",
        "enemies_you_ignite_wither_does_not_expire",
        1.,
    );
    activate(&mut wd_inf, ConditionKey::EnemyIgnited);
    let r_wd_inf = checked(run(wd_inf));
    approx(
        r_wd_inf.buff_stats["TriggeredWindDancerPlayer"]["wither_infinite_duration"],
        1.,
    );
    assert!(
        !r_wd_inf.buff_stats["TriggeredWindDancerPlayer"].contains_key("wither_duration_seconds")
    );
}

#[test]
fn track3_buff_stats_scrap_heart_hollow_shard_bloodstalker() {
    let run = |b| pack_eval(b, &[FreezeBuildup, MovementSpeed, MaxLife]);

    // 1. ScrapCollectorPlayer (Lv20: 85% surpassing Scrap Part chance, 4 parts -> 1 Ordnance, +1 max Ordnance -> 4;
    //    duplicate pickup doubles collected parts while preserving physical spawn count).
    let scrap = "ScrapCollectorPlayer";
    let mut b_scrap = fire_spell();
    b_scrap.active_buffs.push(level_20(scrap));
    let r_scrap = checked(run(b_scrap.clone()));
    approx(
        r_scrap.buff_stats[scrap]["scrap_part_remnants_per_detonation"],
        0.85,
    );
    approx(r_scrap.buff_stats[scrap]["scrap_parts_per_ordnance"], 4.0);
    approx(
        r_scrap.buff_stats[scrap]["expected_ordnance_per_detonation"],
        0.85 / 4.0,
    );
    approx(r_scrap.buff_stats[scrap]["max_ordnance"], 4.0);

    add_stat(
        &mut b_scrap,
        "dup_scrap",
        "created_remnants_have_%_chance_to_duplicate_pick_up_results",
        100.,
    );
    let r_scrap_dup = checked(run(b_scrap));
    approx(
        r_scrap_dup.buff_stats[scrap]["scrap_part_remnants_per_detonation"],
        0.85,
    );
    approx(
        r_scrap_dup.buff_stats[scrap]["duplicate_pickup_chance_pct"],
        100.0,
    );
    approx(
        r_scrap_dup.buff_stats[scrap]["expected_ordnance_per_detonation"],
        0.425,
    );

    // 2. HeartOfIcePlayer (Lv20: -20% enemy freeze threshold in presence + aura magnitude scales chill).
    let heart = "HeartOfIcePlayer";
    let mut b_heart = BuildSpec {
        spell_base: Some(spell(&[DamageType::Cold], 100.)),
        active_buffs: vec![level_20(heart)],
        ..Default::default()
    };
    b_heart.scenario.enemy_ailment_threshold = Some(1000.);
    b_heart.scenario.enemy_distance = Some(100.);
    let out_of_presence = checked(run(b_heart.clone()));
    approx(out_of_presence.metrics[&FreezeBuildup], 100.);
    b_heart.scenario.enemy_distance = Some(10.);
    let in_presence = checked(run(b_heart.clone()));
    // Freeze threshold * 0.8 -> effective buildup / 0.8 = 125.0.
    approx(in_presence.metrics[&FreezeBuildup], 125.);
    assert!(in_presence.buff_stats[heart]["main_hand_avg_hit"] > 0.);
    approx(in_presence.buff_stats[heart]["chill_effect_mult"], 100.);
    // Global player chill_effect_+% must NOT stack onto HeartOfIcePlayer (`skill_chill_magnitude_is_aura_magnitude`).
    add_stat(&mut b_heart, "global_chill", "chill_effect_+%", 50.);
    let with_global_chill = checked(run(b_heart.clone()));
    approx(
        with_global_chill.buff_stats[heart]["chill_effect_mult"],
        100.,
    );
    // Aura effect scales both freeze threshold reduction (-20% * 1.5 = -30% -> 100 / 0.7) and chill magnitude (150%).
    add_stat(&mut b_heart, "aura_eff", "aura_effect_+%", 50.);
    let scaled_heart = checked(run(b_heart.clone()));
    approx(scaled_heart.metrics[&FreezeBuildup], 100. / 0.7);
    approx(scaled_heart.buff_stats[heart]["chill_effect_mult"], 150.);
    // Quality 20 grants `active_skill_chill_effect_+%_final = 20` (150% * 1.2 = 180%) cleanly.
    b_heart.active_buff_qualities.push((heart.into(), 20));
    let q20_heart = checked(run(b_heart));
    approx(q20_heart.buff_stats[heart]["chill_effect_mult"], 180.);

    // Selecting HeartOfIcePlayer directly as main skill (alone or alongside active_buffs) projects
    // a single aura owner with no unmapped stats and no doubled freeze threshold reduction.
    let mut heart_main = skill(heart, 20);
    heart_main.scenario.enemy_ailment_threshold = Some(1000.);
    heart_main.scenario.enemy_distance = Some(10.);
    let r_heart_main = checked(run(heart_main.clone()));
    approx(r_heart_main.metrics[&FreezeBuildup], 125.);
    approx(r_heart_main.buff_stats[heart]["chill_effect_mult"], 100.);
    heart_main.active_buffs.push(level_20(heart));
    let r_heart_both = checked(run(heart_main));
    approx(r_heart_both.metrics[&FreezeBuildup], 125.);
    approx(r_heart_both.buff_stats[heart]["chill_effect_mult"], 100.);

    // 3. HollowFocusPlayer (secondary duration 21s, secondary radius 3.0m, bell_hit_limit 1)
    //    and ShardScavengerPlayer (duration 3s, secondary duration 7s).
    let mut b_hs = fire_spell();
    b_hs.active_buffs.push(level_20("HollowFocusPlayer"));
    b_hs.active_buffs.push(level_20("ShardScavengerPlayer"));
    let r_hs = checked(run(b_hs));
    approx(
        r_hs.buff_stats["HollowFocusPlayer"]["secondary_duration_seconds"],
        21.0,
    );
    approx(
        r_hs.buff_stats["HollowFocusPlayer"]["secondary_radius_m"],
        3.0,
    );
    approx(r_hs.buff_stats["HollowFocusPlayer"]["bell_hit_limit"], 1.0);
    approx(
        r_hs.buff_stats["ShardScavengerPlayer"]["secondary_duration_seconds"],
        6.05,
    );

    // 4. BloodstalkerPlayer: unscalable 5.0m radius, stealth MS reported locally without changing
    //    unconditional player MovementSpeed, prey kill 15% max life recovery, cooldown reset flag.
    let base_ms = checked(run(fire_spell())).metrics[&MovementSpeed];
    let mut b_bs = fire_spell();
    b_bs.base_life = 2000.;
    b_bs.active_buffs.push(level_20("BloodstalkerPlayer"));
    let r_bs = checked(run(b_bs));
    approx(r_bs.metrics[&MovementSpeed], base_ms);
    let bs = &r_bs.buff_stats["BloodstalkerPlayer"];
    approx(bs["unscalable_radius_m"], 5.0);
    approx(bs["stealth_movement_speed_pct"], 10.0);
    approx(bs["prey_kill_life_recovery_pct"], 15.0);
    approx(
        bs["prey_kill_life_recovered"],
        r_bs.metrics[&MaxLife] * 0.15,
    );
    approx(bs["reset_cooldown_from_empty_on_kill"], 1.0);
}

#[test]
fn track3_unmapped_combat_rules_details_and_exclusions() {
    let run = |b| {
        pack_eval(
            b,
            &[
                MainHandAvgHit,
                AreaOfEffect,
                FreezeBuildup,
                ProjectileCount,
                MinionDps,
                BlindChance,
            ],
        )
    };

    // 1. Grenade fuse duration & double-explode chance (capped at 100%) on OilGrenadePlayer,
    //    plus oil exposure/slow details and complex_mechanic classification for crossbow barrage.
    let mut oil = skill("OilGrenadePlayer", 20);
    oil.weapons = vec![weapon(WeaponMain, 100., 100.)];
    oil.equipped_bases
        .push((WeaponMain, "Makeshift Crossbow".into()));
    add_stat(&mut oil, "fuse", "grenade_fuse_duration_+%", -25.);
    add_stat(
        &mut oil,
        "double",
        "grenade_skill_%_chance_to_explode_twice",
        50.,
    );
    let r_oil = run(oil.clone());
    approx(r_oil.skill_use["detonation_time_seconds"], 1.6 * 0.75);
    approx(r_oil.skill_use["rearm_chance_pct"], 50.0);
    approx(r_oil.skill_use["expected_rearms"], 0.5);
    approx(r_oil.skill_use["oil_exposure_pct"], 30.0);
    approx(r_oil.skill_use["oil_slow_pct"], -40.0);
    // All crossbow barrage stats route to excluded (complex_mechanic), zero unmapped_stat_id.
    assert!(
        !r_oil
            .coverage_gate
            .unsupported
            .iter()
            .any(|u| u.reason == "unmapped_stat_id"),
        "unexpected unmapped stats on OilGrenadePlayer: {:?}",
        r_oil.coverage_gate.unsupported
    );
    assert_rejected_stat(&r_oil, "complex_mechanic", "projectiles_crossbow_barrage");

    // 2. Zerphi's Legacy (`allowed: [Attack, Warcry]`): +50% AoE and +50% more Damage execute
    //    on an eligible Attack skill while cross-skill life->glory is excluded.
    let mut z_base = with_sword(skill("SunderPlayer", 20));
    let base_sunder = checked(run(z_base.clone()));
    link_main_support(&mut z_base, "SupportZerphisLegacyPlayer");
    let r_z = run(z_base);
    approx(
        r_z.metrics[&MainHandAvgHit],
        base_sunder.metrics[&MainHandAvgHit] * 1.5,
    );
    approx(
        r_z.metrics[&AreaOfEffect],
        base_sunder.metrics[&AreaOfEffect] + 50.,
    );
    assert_rejected_stat(
        &r_z,
        "complex_mechanic",
        "active_skill_generates_%_of_life_spent_as_glory",
    );

    // 3. Ballista damage applies to ballista totems (`TotemsAreBallistae`), Mortar Cannon
    //    (`SupportedByMortarTotem`), and Ballista Totem (`SupportedByBallistaTotem`), not non-ballista skills.
    let base_arc = checked(run(skill("ArcPlayer", 20)));
    let mut bal = common::physical(100.);
    bal.active_skill_types = vec!["Attack".into(), "Totem".into(), "TotemsAreBallistae".into()];
    approx(checked(run(bal.clone())).metrics[&MainHandAvgHit], 100.);
    add_stat(&mut bal, "bal_dmg", "ballista_damage_+%", 100.);
    approx(checked(run(bal)).metrics[&MainHandAvgHit], 200.);

    let mut mortar = skill("ExplosiveGrenadePlayer", 20);
    mortar.weapons = vec![weapon(WeaponMain, 100., 100.)];
    mortar.equipped_bases.push((
        WeaponMain,
        "Metadata/Items/Weapons/TwoHandWeapons/Crossbows/FourCrossbow1".into(),
    ));
    link_main_support(&mut mortar, "SupportMortarCannonPlayer");
    let mortar_base = run(mortar.clone()).metrics[&MainHandAvgHit];
    add_stat(&mut mortar, "bal_dmg", "ballista_damage_+%", 100.);
    approx(run(mortar).metrics[&MainHandAvgHit], mortar_base * 2.0);

    let mut btot = skill("LightningArrowPlayer", 20);
    btot.weapons = vec![weapon(WeaponMain, 100., 100.)];
    btot.equipped_bases.push((
        WeaponMain,
        "Metadata/Items/Weapons/TwoHandWeapons/Bows/FourBow1".into(),
    ));
    link_main_support(&mut btot, "SupportMetaTotemBallistaPlayer");
    let btot_base = run(btot.clone()).metrics[&MainHandAvgHit];
    add_stat(&mut btot, "bal_dmg", "ballista_damage_+%", 100.);
    approx(run(btot).metrics[&MainHandAvgHit], btot_base * 2.0);

    let mut arc_bal = skill("ArcPlayer", 20);
    add_stat(&mut arc_bal, "bal_dmg", "ballista_damage_+%", 100.);
    approx(
        checked(run(arc_bal)).metrics[&MainHandAvgHit],
        base_arc.metrics[&MainHandAvgHit],
    );

    // 4. Dagger & Merging double-projectile chance clamp at 100%, multiply with ExtraProjectiles INC,
    //    apply only to eligible skills, and reject on Action::StagedProjectile.
    let mut frag = skill("FragmentationRoundsPlayer", 20);
    frag.weapons = vec![weapon(WeaponMain, 100., 100.)];
    frag.equipped_bases
        .push((WeaponMain, "Makeshift Crossbow".into()));
    let frag_base = run(frag.clone()).metrics[&ProjectileCount];
    add_stat(
        &mut frag,
        "merge_dbl",
        "merging_skills_%_chance_to_fire_doubled_amount_of_projectiles",
        25.,
    );
    approx(
        run(frag.clone()).metrics[&ProjectileCount],
        frag_base * 1.25,
    );
    add_stat(
        &mut frag,
        "merge_dbl_over",
        "merging_skills_%_chance_to_fire_doubled_amount_of_projectiles",
        125.,
    );
    // Clamped at 100% -> 2.0x (never 2.5x).
    approx(run(frag).metrics[&ProjectileCount], frag_base * 2.0);

    let mut dagger = common::physical(100.);
    dagger.weapons = vec![weapon(WeaponMain, 100., 100.)];
    dagger.equipped_bases.push((
        WeaponMain,
        "Metadata/Items/Weapons/OneHandWeapons/Daggers/FourDagger1".into(),
    ));
    dagger.active_skill_types = vec![
        "Attack".into(),
        "Projectile".into(),
        "ProjectileNumber".into(),
    ];
    add_stat(&mut dagger, "base_proj", "base_number_of_projectiles", 4.);
    add_stat(
        &mut dagger,
        "dagger_dbl",
        "dagger_skills_%_chance_to_fire_doubled_amount_of_projectiles",
        50.,
    );
    approx(checked(run(dagger.clone())).metrics[&ProjectileCount], 6.0);
    // Double-projectile chance multiplies with ExtraProjectiles INC (does not sum additively) and caps at 100%.
    let mut dagger_inc = dagger.clone();
    dagger_inc.skill_tags |= TagMask::BOW | TagMask::RAIN;
    add_stat(
        &mut dagger_inc,
        "rain_inc",
        "bow_rain_skills_number_of_arrows_+%",
        50.,
    );
    // 4 * (1 + 0.5 INC) * (1 + 0.5 double chance) = 9.0 (additive would be 8.0).
    approx(checked(run(dagger_inc)).metrics[&ProjectileCount], 9.0);
    add_stat(
        &mut dagger,
        "dagger_dbl_over",
        "dagger_skills_%_chance_to_fire_doubled_amount_of_projectiles",
        100.,
    );
    approx(checked(run(dagger.clone())).metrics[&ProjectileCount], 8.0);
    // Non-dagger weapon ignores dagger double-projectile chance.
    dagger.equipped_bases[0].1 = BASIC_SPEAR.into();
    approx(checked(run(dagger)).metrics[&ProjectileCount], 4.0);

    // Spell holding a Dagger (`SparkPlayer` + `FourDagger1`) MUST ignore dagger double-projectile chance.
    let mut spark_dagger = skill("SparkPlayer", 20);
    spark_dagger.weapons = vec![weapon(WeaponMain, 100., 100.)];
    spark_dagger.equipped_bases.push((
        WeaponMain,
        "Metadata/Items/Weapons/OneHandWeapons/Daggers/FourDagger1".into(),
    ));
    let spark_base_proj = checked(run(spark_dagger.clone())).metrics[&ProjectileCount];
    add_stat(
        &mut spark_dagger,
        "dagger_dbl_spark",
        "dagger_skills_%_chance_to_fire_doubled_amount_of_projectiles",
        50.,
    );
    approx(
        checked(run(spark_dagger)).metrics[&ProjectileCount],
        spark_base_proj,
    );

    let mut staged = skill("CrushingEarthPlayer", 20);
    set_var(&mut staged, ScenarioVar::ChannelStages, 2.);
    staged.skill_tags |= TagMask::MERGING;
    add_stat(
        &mut staged,
        "merge_dbl_staged",
        "merging_skills_%_chance_to_fire_doubled_amount_of_projectiles",
        50.,
    );
    assert_rejected_stat(
        &run(staged),
        "unexecuted_mod_key",
        "merging_skills_%_chance_to_fire_doubled_amount_of_projectiles",
    );

    // 5. Empowered attack freeze buildup + Warcry blind + Companion Onslaught while shapeshifted.
    let mut emp = common::physical(100.);
    add_stat(
        &mut emp,
        "emp_frz",
        "hit_damage_freeze_multiplier_+%_with_empowered_attacks",
        40.,
    );
    approx(checked(run(emp.clone())).metrics[&FreezeBuildup], 100.);
    activate(&mut emp, ConditionKey::EmpoweredAttack);
    approx(checked(run(emp)).metrics[&FreezeBuildup], 140.);

    let mut cry = fire_spell();
    cry.active_skill_types = vec!["Warcry".into(), "Spell".into(), "Hit".into()];
    add_stat(&mut cry, "wc_blind", "warcries_inflict_blind", 1.);
    let r_cry = checked(run(cry));
    approx(r_cry.metrics[&BlindChance], 1.0);

    // Non-hitting projected Warcry (`InfernalCryPlayer`) also inflicts Blind via `warcries_inflict_blind`
    // (both as main skill and as projected buff), while hit-only blind does not fire without a hit.
    let mut infernal = skill("InfernalCryPlayer", 20);
    add_stat(
        &mut infernal,
        "hit_blind",
        "blind_on_hit_vs_enemies_on_full_life",
        1.,
    );
    activate(&mut infernal, ConditionKey::EnemyFullLife);
    approx(checked(run(infernal.clone())).metrics[&BlindChance], 0.0);
    add_stat(&mut infernal, "wc_blind", "warcries_inflict_blind", 1.);
    let r_inf = checked(run(infernal));
    approx(r_inf.metrics[&BlindChance], 1.0);
    approx(r_inf.buff_stats["InfernalCryPlayer"]["blind_chance"], 1.0);

    let mut buff_cry = fire_spell();
    buff_cry.active_buffs.push(level_20("InfernalCryPlayer"));
    add_stat(&mut buff_cry, "wc_blind", "warcries_inflict_blind", 1.);
    let r_buff_cry = checked(run(buff_cry));
    approx(r_buff_cry.metrics[&BlindChance], 0.0);
    approx(
        r_buff_cry.buff_stats["InfernalCryPlayer"]["blind_chance"],
        1.0,
    );

    let mut comp = BuildSpec {
        minion: Some(pobr_core::MinionSpec {
            base_damage: 100.,
            base_aps: 1.,
            base_crit_pct: 0.,
            skill_types: vec!["Attack".into(), "Companion".into()],
            ..Default::default()
        }),
        ..fire_spell()
    };
    add_stat(
        &mut comp,
        "comp_ons",
        "companions_in_presence_have_onslaught_while_you_are_shapeshifted",
        1.,
    );
    approx(checked(run(comp.clone())).metrics[&MinionDps], 100.);
    activate(&mut comp, ConditionKey::CompanionInPresence);
    approx(checked(run(comp.clone())).metrics[&MinionDps], 100.);
    activate(&mut comp, ConditionKey::Shapeshifted);
    approx(checked(run(comp)).metrics[&MinionDps], 120.);
}

#[test]
fn thunderstorm_drenched_scales_freeze_and_shock_and_enforces_enemy_level_limit() {
    use ScenarioVar::SecondsSinceDrenched as Drenched;
    let storm = "ThunderstormPlayer";
    let run = |b| pack_eval(b, &[FreezeBuildup, ShockChance]);

    // Drenched clock without a Thunderstorm source fails closed.
    let mut missing_src = BuildSpec {
        spell_base: Some(spell(&[DamageType::Cold, DamageType::Lightning], 100.)),
        ..Default::default()
    };
    missing_src.scenario.enemy_ailment_threshold = Some(1000.0);
    set_var(&mut missing_src, Drenched, 0.0);
    assert_reason(&run(missing_src.clone()), "missing_debuff_source");

    // Level 14 Thunderstorm has `cannot_apply_to_targets_above_level = 72`.
    let mut lv14 = missing_src.clone();
    lv14.active_buffs.push((storm.into(), 14));
    assert_reason(&run(lv14.clone()), "missing_scenario_input:enemy_level");

    let mut too_high = lv14.clone();
    too_high.scenario.enemy_level = Some(73);
    assert_reason(&run(too_high), "enemy_above_level_limit");

    // Baseline without Drenched (expired at t = 2.0s).
    lv14.scenario.enemy_level = Some(72);
    let mut expired = lv14.clone();
    set_var(&mut expired, Drenched, 2.0);
    let base = checked(run(expired));
    approx(base.skill_use["drenched_duration_seconds"], 2.0);
    approx(base.skill_use["drenched_freeze_more_pct"], 0.0);
    approx(base.skill_use["drenched_shock_more_pct"], 0.0);
    approx(base.metrics[&FreezeBuildup], 100.0);

    // Active Drenched at 0% quality: +25% more freeze buildup, +50% more shock chance.
    let active = checked(run(lv14.clone()));
    approx(active.skill_use["drenched_freeze_more_pct"], 25.0);
    approx(active.skill_use["drenched_shock_more_pct"], 50.0);
    approx(active.metrics[&FreezeBuildup], 125.0);
    approx(
        active.metrics[&ShockChance],
        base.metrics[&ShockChance] * 1.5,
    );

    // 20% quality adds `active_skill_drenched_magnitude_+%_final = 20` -> 30% freeze, 60% shock.
    let mut q20 = lv14;
    q20.active_buff_qualities.push((storm.into(), 20));
    let active_q20 = checked(run(q20));
    approx(active_q20.skill_use["drenched_freeze_more_pct"], 30.0);
    approx(active_q20.skill_use["drenched_shock_more_pct"], 60.0);
    approx(active_q20.metrics[&FreezeBuildup], 130.0);
    approx(
        active_q20.metrics[&ShockChance],
        base.metrics[&ShockChance] * 1.6,
    );

    // Level 20 Thunderstorm has level cap = 0 (unrestricted) and works at high enemy levels.
    let mut lv20 = missing_src;
    lv20.active_buffs.push(level_20(storm));
    lv20.scenario.enemy_level = Some(82);
    let active_lv20 = checked(run(lv20));
    approx(active_lv20.metrics[&FreezeBuildup], 125.0);
    assert!(active_lv20.relevant_vars.contains(&Drenched));
}

#[test]
fn support_gem_family_mutual_exclusivity_fails_closed() {
    let run = |b| pack_eval(b, &[SkillDuration, MainHandAvgHit]);

    // Main skill: two ProlongedDuration supports cannot stack.
    let mut one = skill("SparkPlayer", 20);
    link_main_support(&mut one, "ProlongedDurationSupportPlayer");
    let r_one = checked(run(one.clone()));

    let mut two = one;
    link_main_support(&mut two, "ProlongedDurationSupportPlayerTwo");
    let r_two = run(two);
    assert_reason(&r_two, "duplicate_support_family");
    approx(r_two.metrics[&SkillDuration], r_one.metrics[&SkillDuration]);

    // Active buff: two supports sharing `ProlongedDuration` fail closed without stacking.
    let mut buff_one = fire_spell();
    buff_one.active_buffs.push(level_20("FreezingMarkPlayer"));
    link_buff(
        &mut buff_one,
        "FreezingMarkPlayer",
        "ProlongedDurationSupportPlayer",
    );
    let rb_one = checked(run(buff_one.clone()));

    let mut buff_two = buff_one;
    link_buff(
        &mut buff_two,
        "FreezingMarkPlayer",
        "ProlongedDurationSupportPlayerTwo",
    );
    let rb_two = run(buff_two);
    assert_reason(&rb_two, "duplicate_support_family");
    approx(
        rb_two.buff_stats["FreezingMarkPlayer"]["duration_seconds"],
        rb_one.buff_stats["FreezingMarkPlayer"]["duration_seconds"],
    );
}

#[test]
fn wave3_crit_ignore_res_blackfire_duration_min_use_time_flameblast_and_ember_fusillade() {
    use pobr_core::ScenarioVar::{
        ChannelStages, MinionsInPresence, SecondsSinceExtractedImpale,
        SecondsSinceInflictedDamagingAilment, SecondsSinceSupportedIgnite,
    };
    let add_slot = |build: &mut BuildSpec, id: &str, slot: SlotKind, stat: &str, value: f64| {
        build.packets.push(pobr_core::SourcePacket {
            instance_id: pobr_core::SourceInstanceId(id.into()),
            domain: pobr_core::SourceDomain::Item {
                slot,
                is_local_section: true,
            },
            provenance: pobr_core::Provenance::default(),
            slots: vec![pobr_core::StatSlot {
                stat_id: stat.into(),
                value,
                is_local: true,
            }],
        });
    };

    // 1. `CritIgnoreEnemyRes`: crits ignore BOTH positive and negative enemy resistance (1.0x),
    //    while non-crits still respect resistance, and lightning-only leaves fire untouched.
    let mut crit_b = BuildSpec {
        spell_base: Some(spell(&[DamageType::Fire, DamageType::Lightning], 100.)),
        ..Default::default()
    };
    crit_b.spell_base.as_mut().unwrap().base_crit_pct = 50.0;
    crit_b.scenario.apply_crit_average = true;
    crit_b.scenario.enemy_resists[1] = 50.0; // Fire +50%
    crit_b.scenario.enemy_resists[3] = -50.0; // Lightning -50%
    add_stat(
        &mut crit_b,
        "ign_light",
        "critical_strikes_ignore_lightning_resistance",
        1.,
    );
    // Fire: 50% non-crit (100 * 0.5 = 50) + 50% crit (200 * 0.5 = 100) => avg 75.
    // Lightning: 50% non-crit (100 * 1.5 = 150) + 50% crit ignoring -50% res (200 * 1.0 = 200) => avg 175.
    approx(
        checked(pack_eval(crit_b.clone(), &[MainHandAvgHit])).metrics[&MainHandAvgHit],
        250.0,
    );
    // Adding `critical_strikes_ignore_elemental_resistances` makes Fire crits ignore +50% res (200 * 1.0 = 200) => Fire avg 125, total 300.
    add_stat(
        &mut crit_b,
        "ign_elem",
        "critical_strikes_ignore_elemental_resistances",
        1.,
    );
    approx(
        checked(pack_eval(crit_b, &[MainHandAvgHit])).metrics[&MainHandAvgHit],
        300.0,
    );

    // 2. `local_blackfire_implicit_ignite_duration_+%_final` applies to Attacks using that weapon,
    //    NOT to Spells holding the weapon, and fails closed on non-weapon slots or dual wield.
    let ign_dur = |b: BuildSpec| {
        checked(pack_eval(b, &[IgniteDps]))
            .skill_use
            .get("ignite_duration_seconds")
            .copied()
            .unwrap_or(5.0)
    };
    let mut bf_atk = common::physical(100.);
    bf_atk.scenario.enemy_ailment_threshold = Some(1000.);
    add_stat(
        &mut bf_atk,
        "fire_conv",
        "base_physical_damage_%_to_convert_to_fire",
        100.,
    );
    add_stat(&mut bf_atk, "ign_ch", "base_chance_to_ignite_%", 100.);
    let base_ign = ign_dur(bf_atk.clone());
    add_slot(
        &mut bf_atk,
        "xbow_bf",
        WeaponMain,
        "local_blackfire_implicit_ignite_duration_+%_final",
        20.,
    );
    approx(ign_dur(bf_atk), base_ign * 1.2);
    // Non-weapon slot fails closed.
    let mut bf_bad_slot = common::physical(100.);
    add_slot(
        &mut bf_bad_slot,
        "ring_bf",
        SlotKind::Jewellery,
        "local_blackfire_implicit_ignite_duration_+%_final",
        20.,
    );
    assert_rejected_stat(
        &pack_eval(bf_bad_slot, &[IgniteDps]),
        "unexecuted_mod_key",
        "local_blackfire_implicit_ignite_duration_+%_final",
    );
    // Spell holding the weapon does NOT gain weapon-local Attack ignite duration.
    let mut bf_spell = fire_spell();
    bf_spell.weapons = vec![weapon(WeaponMain, 100., 100.)];
    bf_spell.scenario.enemy_ailment_threshold = Some(1000.);
    add_stat(&mut bf_spell, "ign_ch", "base_chance_to_ignite_%", 100.);
    let spell_ign_base = ign_dur(bf_spell.clone());
    add_slot(
        &mut bf_spell,
        "xbow_bf",
        WeaponMain,
        "local_blackfire_implicit_ignite_duration_+%_final",
        20.,
    );
    approx(ign_dur(bf_spell), spell_ign_base);

    // 3. `skill_minimum_use_time_ms` caps high-speed Leap Slam (`650ms`) and rejects negative values.
    let mut leap = skill("LeapSlamPlayer", 20);
    leap.weapons = vec![weapon(WeaponMain, 100., 100.)];
    leap.equipped_bases.push((
        WeaponMain,
        "Metadata/Items/Weapons/TwoHandWeapons/TwoHandMaces/FourTwoHandMace1".into(),
    ));
    add_stat(&mut leap, "fast", "attack_speed_+%", 5000.);
    let r_leap = checked(pack_eval(leap.clone(), &[CombinedAps, StunBuildup]));
    approx(r_leap.skill_use["minimum_use_time_seconds"], 0.65);
    approx(r_leap.metrics[&CombinedAps], 1000. / 650.);
    // `active_skill_consume_enemy_fully_broken_armour_to_gain_hit_damage_stun_multiplier_+%` activates on broken armour.
    let stun_off = r_leap.metrics[&StunBuildup];
    activate(&mut leap, ConditionKey::EnemyArmourBroken);
    let r_leap_brk = checked(pack_eval(leap, &[StunBuildup]));
    approx(r_leap_brk.metrics[&StunBuildup], stun_off * 6.0);

    let mut bad_min = common::physical(100.);
    bad_min.skill_minimum_use_time_ms = Some(-100.);
    assert_reason(
        &pack_eval(bad_min, &[CombinedAps]),
        "invalid_skill_minimum_use_time",
    );

    // 4. `FlameblastPlayer`: missing/fractional stages fail closed, valid stages clamp at 10,
    //    scale damage by `1 + 0.75 * stages`, report `explosion_radius_m` scaled by AoE,
    //    and throttle sustained `HitDps` by release cadence (`max(min_channel, hold, stages/aps)`).
    let mut fb = skill("FlameblastPlayer", 20);
    let fb_miss = pack_eval(fb.clone(), &[MainHandAvgHit, AreaOfEffect, HitDps]);
    assert_reason(&fb_miss, "missing_scenario_input:channel_stages");
    approx(fb_miss.skill_use["channel_stage_limit"], 10.);
    assert!(!fb_miss.skill_use.contains_key("explosion_radius_m"));
    assert!(
        fb_miss
            .relevant_vars
            .contains(&pobr_core::ScenarioVar::ChannellingSeconds)
    );
    let fb_base = fb_miss.metrics[&MainHandAvgHit];

    set_var(&mut fb, ChannelStages, 1.5);
    assert_reason(
        &pack_eval(fb.clone(), &[MainHandAvgHit]),
        "missing_scenario_input:channel_stages",
    );

    add_stat(&mut fb, "aoe", "base_skill_area_of_effect_+%", 100.);
    for (input, clamped, expected_cycle_s) in [
        (0., 0., 0.49),
        (1., 1., 0.49),
        (4., 4., 1.0),
        (15., 10., 2.5),
    ] {
        set_var(&mut fb, ChannelStages, input);
        let r = checked(pack_eval(fb.clone(), &[MainHandAvgHit, HitDps]));
        approx(r.skill_use["channel_stages"], clamped);
        let expected_hit = fb_base * (1. + 0.75 * clamped);
        approx(r.metrics[&MainHandAvgHit], expected_hit);
        approx(r.skill_use["hit_rate"], 1. / expected_cycle_s);
        approx(r.metrics[&HitDps], expected_hit / expected_cycle_s);
        if clamped > 0. {
            approx(
                r.skill_use["explosion_radius_m"],
                (6. * clamped * 2.0_f64.sqrt()).floor() / 10.,
            );
        } else {
            assert!(!r.skill_use.contains_key("explosion_radius_m"));
        }
    }
    // Explicit longer hold (`ChannellingSeconds = 3.0`) overrides stage buildup time (`2.5s`).
    set_var(&mut fb, ChannelStages, 10.);
    set_var(&mut fb, pobr_core::ScenarioVar::ChannellingSeconds, 3.0);
    let r_fb_held = checked(pack_eval(fb, &[MainHandAvgHit, HitDps]));
    approx(r_fb_held.skill_use["hit_rate"], 1. / 3.0);
    approx(
        r_fb_held.metrics[&HitDps],
        r_fb_held.metrics[&MainHandAvgHit] / 3.0,
    );

    // Non-Flameblast skill rejects `charged_blast_spell_damage_+%_final_per_stack`.
    let mut bad_fb = fire_spell();
    set_var(&mut bad_fb, ChannelStages, 5.);
    add_stat(
        &mut bad_fb,
        "bad_fb",
        "charged_blast_spell_damage_+%_final_per_stack",
        75.,
    );
    assert_rejected_stat(
        &pack_eval(bad_fb, &[MainHandAvgHit]),
        "unexecuted_mod_key",
        "charged_blast_spell_damage_+%_final_per_stack",
    );

    // 5. `EmberFusilladePlayer` & `ScatteringCalamityPlayer`: projectile modifiers (including
    //    probabilistic +1/+2/double rolls) redirect to accumulated embers per use with exact
    //    per-outcome ceiling clamping, keep `ProjectileCount == 1`, model Lightning Infusion on
    //    `EmberFusilladeBeamPlayer`, and still reject Wildshards nova rolls.
    let mut ef0 = skill("EmberFusilladePlayer", 20);
    let r_ef0 = checked(pack_eval(ef0.clone(), &[MainHandAvgHit, ProjectileCount]));
    approx(r_ef0.metrics[&ProjectileCount], 1.);
    approx(r_ef0.skill_use["embers_per_use"], 1.);
    approx(r_ef0.skill_use["max_accumulated_embers"], 10.);
    approx(r_ef0.skill_use["ember_damage_step_pct"], 5.);
    approx(r_ef0.skill_use["single_use_avg_ember_mult_pct"], 100.);
    approx(r_ef0.skill_use["full_volley_avg_ember_mult_pct"], 122.5);
    approx(r_ef0.skill_use["final_ember_damage_mult_pct"], 145.);

    ef0.skill_set_index = 1;
    ef0.skill_quality = 20;
    let r_ef1 = checked(pack_eval(ef0.clone(), &[MainHandAvgHit]));
    approx(r_ef1.skill_use["max_accumulated_embers"], 10.);
    approx(r_ef1.skill_use["ember_damage_step_pct"], 7.);
    approx(r_ef1.skill_use["final_ember_damage_mult_pct"], 163.);

    ef0.skill_set_index = 2;
    let r_ef2 = checked(pack_eval(ef0, &[MainHandAvgHit]));
    assert!(r_ef2.metrics[&MainHandAvgHit] > 0.);

    let mut sc1 = skill("ScatteringCalamityPlayer", 20);
    sc1.skill_set_index = 1;
    sc1.skill_quality = 20;
    let r_sc1 = checked(pack_eval(sc1, &[MainHandAvgHit]));
    approx(r_sc1.skill_use["max_accumulated_embers"], 10.);
    // 10% base + 2% quality = 12% (never 14% from double-counted quality).
    approx(r_sc1.skill_use["ember_damage_step_pct"], 12.);

    // SupportMultishotPlayer (+2 projectiles) redirects to `embers_per_use = 3` (NOT `ProjectileCount = 3`),
    // updates single-use volley multipliers, preserves ceiling `10`, executes +1/+2 stochastic rolls
    // with exact ceiling clamping, and still rejects Wildshards nova.
    let mut sc_ms = skill("ScatteringCalamityPlayer", 20);
    link_main_support(&mut sc_ms, "SupportMultishotPlayer");
    let r_sc_ms = checked(pack_eval(sc_ms.clone(), &[MainHandAvgHit, ProjectileCount]));
    approx(r_sc_ms.metrics[&ProjectileCount], 1.);
    approx(r_sc_ms.skill_use["embers_per_use"], 3.);
    approx(r_sc_ms.skill_use["max_accumulated_embers"], 10.);
    approx(r_sc_ms.skill_use["single_use_avg_ember_mult_pct"], 110.);
    approx(r_sc_ms.skill_use["single_use_final_ember_mult_pct"], 120.);
    approx(r_sc_ms.skill_use["full_volley_avg_ember_mult_pct"], 145.);

    let mut sc_cap = sc_ms.clone();
    add_stat(
        &mut sc_cap,
        "many_proj",
        "number_of_additional_projectiles",
        15.,
    );
    let r_sc_cap = checked(pack_eval(sc_cap, &[ProjectileCount]));
    approx(r_sc_cap.metrics[&ProjectileCount], 1.);
    approx(r_sc_cap.skill_use["embers_per_use"], 10.);
    approx(r_sc_cap.skill_use["single_use_avg_ember_mult_pct"], 145.);

    // Surpassing +1 (50%) on base 3 -> 0.5*3 + 0.5*4 = 3.5; +2 volley (50%) near ceiling 10
    // on base 9 -> 0.5*9 + 0.5*min(11,10) = 9.5 (clamped per outcome).
    let mut sc_rng = sc_ms.clone();
    add_stat(
        &mut sc_rng,
        "rng_proj",
        "chance_to_fire_1_additional_projectile_%_with_rollover",
        50.,
    );
    let r_sc_rng = checked(pack_eval(sc_rng, &[ProjectileCount]));
    approx(r_sc_rng.metrics[&ProjectileCount], 1.);
    approx(r_sc_rng.skill_use["embers_per_use"], 3.5);
    approx(r_sc_rng.skill_use["single_use_avg_ember_mult_pct"], 112.5);

    let mut sc_near_cap = sc_ms.clone();
    add_stat(
        &mut sc_near_cap,
        "extra6",
        "number_of_additional_projectiles",
        6.,
    );
    add_stat(
        &mut sc_near_cap,
        "volley2",
        "spell_skills_fire_2_additional_projectiles_final_chance_%",
        50.,
    );
    let r_sc_nc = checked(pack_eval(sc_near_cap, &[ProjectileCount]));
    approx(r_sc_nc.skill_use["embers_per_use"], 9.5);
    approx(r_sc_nc.skill_use["single_use_avg_ember_mult_pct"], 142.5);

    let mut sc_wild = skill("ScatteringCalamityPlayer", 20);
    link_main_support(&mut sc_wild, "SupportWildshardsPlayerThree");
    assert_rejected_stat(
        &pack_eval(sc_wild, &[ProjectileCount]),
        "unexecuted_mod_key",
        "gain_X_wildshard_stacks_on_cast",
    );

    // 6. Minions in presence capped attack damage, 8s ailment/impale windows, and heavy-stun armour break.
    let mut pack_enc = common::physical(100.);
    add_stat(
        &mut pack_enc,
        "pack_enc",
        "gain_attack_damage_+%_for_each_your_minion_in_presence_capped",
        5.,
    );
    set_var(&mut pack_enc, MinionsInPresence, 4.9);
    approx(
        checked(pack_eval(pack_enc.clone(), &[MainHandAvgHit])).metrics[&MainHandAvgHit],
        120.,
    );
    set_var(&mut pack_enc, MinionsInPresence, 20.);
    approx(
        checked(pack_eval(pack_enc, &[MainHandAvgHit])).metrics[&MainHandAvgHit],
        180.,
    );

    let mut wp = common::physical(100.);
    add_stat(
        &mut wp,
        "wp1",
        "damage_+%_if_applied_damage_ailment_past_8_seconds",
        16.,
    );
    add_stat(
        &mut wp,
        "wp2",
        "damage_+%_if_extracted_impale_past_8_seconds",
        16.,
    );
    approx(
        checked(pack_eval(wp.clone(), &[MainHandAvgHit])).metrics[&MainHandAvgHit],
        100.,
    );
    set_var(&mut wp, SecondsSinceSupportedIgnite, 5.);
    set_var(&mut wp, SecondsSinceExtractedImpale, 7.5);
    approx(
        checked(pack_eval(wp.clone(), &[MainHandAvgHit])).metrics[&MainHandAvgHit],
        132.,
    );
    set_var(&mut wp, SecondsSinceInflictedDamagingAilment, 8.0);
    set_var(&mut wp, SecondsSinceSupportedIgnite, 9.0);
    set_var(&mut wp, SecondsSinceExtractedImpale, 8.0);
    approx(
        checked(pack_eval(wp, &[MainHandAvgHit])).metrics[&MainHandAvgHit],
        100.,
    );

    let mut hs_brk = common::physical(100.);
    hs_brk.scenario.enemy_armour = Some(2000.);
    add_stat(
        &mut hs_brk,
        "hs_brk",
        "armour_break_%_of_armour_on_heavy_stunning",
        20.,
    );
    // Rarity scaling: Normal 3x (60% -> 1200), Magic 2x (40% -> 800), Rare/Unique 1x (20% -> 400).
    let r_hs_norm = checked(pack_eval(hs_brk.clone(), &[MainHandAvgHit]));
    approx(r_hs_norm.skill_use["armour_break_on_heavy_stun_pct"], 60.);
    approx(r_hs_norm.skill_use["armour_break_on_heavy_stun"], 1200.);
    let mut hs_magic = hs_brk.clone();
    activate(&mut hs_magic, ConditionKey::EnemyMagic);
    let r_hs_magic = checked(pack_eval(hs_magic, &[MainHandAvgHit]));
    approx(r_hs_magic.skill_use["armour_break_on_heavy_stun_pct"], 40.);
    approx(r_hs_magic.skill_use["armour_break_on_heavy_stun"], 800.);
    let mut hs_rare = hs_brk.clone();
    activate(&mut hs_rare, ConditionKey::EnemyRare);
    let r_hs_rare = checked(pack_eval(hs_rare.clone(), &[MainHandAvgHit]));
    approx(r_hs_rare.skill_use["armour_break_on_heavy_stun_pct"], 20.);
    approx(r_hs_rare.skill_use["armour_break_on_heavy_stun"], 400.);
    // Armour break amount scaling + 100% cap: 50% * 1.5 = 75% on Rare (1500), 225% -> 100% on Normal (2000).
    add_stat(
        &mut hs_rare,
        "hs_brk2",
        "armour_break_%_of_armour_on_heavy_stunning",
        30.,
    );
    add_stat(&mut hs_rare, "ab_inc", "armour_break_amount_+%", 50.);
    let r_hs_scaled = checked(pack_eval(hs_rare.clone(), &[MainHandAvgHit]));
    approx(r_hs_scaled.skill_use["armour_break_on_heavy_stun_pct"], 75.);
    approx(r_hs_scaled.skill_use["armour_break_on_heavy_stun"], 1500.);
    let mut hs_cap = hs_brk.clone();
    add_stat(
        &mut hs_cap,
        "hs_brk2",
        "armour_break_%_of_armour_on_heavy_stunning",
        30.,
    );
    add_stat(&mut hs_cap, "ab_inc", "armour_break_amount_+%", 50.);
    let r_hs_cap = checked(pack_eval(hs_cap, &[MainHandAvgHit]));
    approx(r_hs_cap.skill_use["armour_break_on_heavy_stun_pct"], 100.);
    approx(r_hs_cap.skill_use["armour_break_on_heavy_stun"], 2000.);
    // `cannot_break_armour`, `cannot_heavy_stun`, and `support_pin_buildup_pin_instead_of_stun`
    // all suppress heavy-stun armour break cleanly.
    for blocker in [
        "cannot_break_armour",
        "cannot_heavy_stun",
        "support_pin_buildup_pin_instead_of_stun",
    ] {
        let mut blocked = hs_brk.clone();
        add_stat(&mut blocked, "blk", blocker, 1.);
        let r_blk = checked(pack_eval(blocked, &[MainHandAvgHit]));
        assert!(
            !r_blk
                .skill_use
                .contains_key("armour_break_on_heavy_stun_pct"),
            "blocker {blocker} must suppress heavy-stun armour break"
        );
    }

    // 7. Shield-skill speed applies ONLY to Shield Skills (never unrelated spells holding a shield),
    //    dual-wield projectile scaling, and honest complex_mechanic exclusions.
    let mut arc_shield = skill("ArcPlayer", 20);
    arc_shield
        .equipped_bases
        .push((WeaponOff, BASIC_SHIELD.into()));
    let arc_base_aps = checked(pack_eval(arc_shield.clone(), &[CombinedAps])).metrics[&CombinedAps];
    add_stat(
        &mut arc_shield,
        "sh_spd",
        "attack_and_cast_speed_+%_with_shield_skills",
        20.,
    );
    approx(
        checked(pack_eval(arc_shield, &[CombinedAps])).metrics[&CombinedAps],
        arc_base_aps,
    );
    let mut sh_wall = skill("ShieldWallPlayer", 20);
    sh_wall
        .equipped_bases
        .push((WeaponOff, BASIC_SHIELD.into()));
    let sw_base_aps = checked(pack_eval(sh_wall.clone(), &[CombinedAps])).metrics[&CombinedAps];
    add_stat(
        &mut sh_wall,
        "sh_spd",
        "attack_and_cast_speed_+%_with_shield_skills",
        20.,
    );
    approx(
        checked(pack_eval(sh_wall, &[CombinedAps])).metrics[&CombinedAps],
        sw_base_aps * 1.2,
    );
    let mut dw_proj = common::physical(100.);
    dw_proj.active_skill_types = vec![
        "Attack".into(),
        "Projectile".into(),
        "ProjectileNumber".into(),
    ];
    dw_proj.weapons = vec![
        weapon(WeaponMain, 100., 100.),
        weapon(WeaponOff, 100., 100.),
    ];
    add_stat(&mut dw_proj, "base_p", "base_number_of_projectiles", 4.);
    add_stat(
        &mut dw_proj,
        "dw_p",
        "active_skill_projectile_count_+%_final_while_dual_wielding",
        50.,
    );
    approx(
        checked(pack_eval(dw_proj, &[ProjectileCount])).metrics[&ProjectileCount],
        6.0,
    );

    let mut excl_b = common::physical(100.);
    add_stat(&mut excl_b, "sg", "projectiles_can_shotgun", 1.);
    add_stat(
        &mut excl_b,
        "heat",
        "active_skill_all_damage_%_as_fire_if_heat_is_consumed",
        50.,
    );
    add_stat(
        &mut excl_b,
        "pvp",
        "pvp_skill_dot_attack_time_override_ms",
        100.,
    );
    let r_excl = pack_eval(excl_b, &[MainHandAvgHit]);
    assert!(r_excl.coverage_gate.unsupported.is_empty());
    assert_eq!(r_excl.coverage_gate.excluded.len(), 2);
    assert!(
        r_excl
            .coverage_gate
            .excluded
            .iter()
            .all(|e| e.reason == "complex_mechanic")
    );
}

#[test]
fn wave4_archon_ignite_sand_disk_poise_light_radius_and_buff_mechanics() {
    use pobr_core::ConditionKey::{
        ArchonActive, EnemyMagic, EnemyOnChilledGround, EnemyRareOrUnique,
    };
    use pobr_core::MetricId::{CritMult, IgniteDps, MainHandAvgHit};

    let pack = load_pack();
    let skill = |id: &str, lv: u16| BuildSpec {
        skill_level: Some((id.into(), lv)),
        ..Default::default()
    };

    // 1. Elemental Archon on Ignite: main skill support and buff-hit support.
    let mut archon_base = skill("EmberFusilladePlayer", 20);
    let fb_base =
        checked(eval_pack(&pack, archon_base.clone(), &[MainHandAvgHit])).metrics[&MainHandAvgHit];
    link_main_support(&mut archon_base, "SupportArbitersIgnitionPlayer");
    let r_arch_idle = checked(eval_pack(&pack, archon_base.clone(), &[MainHandAvgHit]));
    approx(r_arch_idle.skill_use["archon_on_ignite_chance_pct"], 100.);
    assert!(r_arch_idle.skill_use["archon_duration_seconds"] > 0.);
    assert!(r_arch_idle.relevant_conditions.contains(&ArchonActive));
    approx(r_arch_idle.metrics[&MainHandAvgHit], fb_base);
    archon_base.scenario.conditions.insert(ArchonActive);
    let r_arch_on = checked(eval_pack(&pack, archon_base, &[MainHandAvgHit]));
    approx(r_arch_on.metrics[&MainHandAvgHit], fb_base * 1.25);

    let mut exp_buff = skill("ArcPlayer", 20);
    add_stat(
        &mut exp_buff,
        "gain_fire",
        "non_skill_base_all_damage_%_to_gain_as_fire",
        20.,
    );
    let arc_base =
        checked(eval_pack(&pack, exp_buff.clone(), &[MainHandAvgHit])).metrics[&MainHandAvgHit];
    exp_buff
        .active_buffs
        .push(("ExplosiveTransmutationPlayer".into(), 20));
    exp_buff.active_buff_supports.push((
        "ExplosiveTransmutationPlayer".into(),
        "SupportArbitersIgnitionPlayer".into(),
    ));
    let r_exp = checked(eval_pack(&pack, exp_buff.clone(), &[MainHandAvgHit]));
    approx(
        r_exp.buff_stats["TriggeredExplosiveTransmutationExplosionPlayer"]["archon_on_ignite_chance_pct"],
        100.,
    );
    assert!(
        !r_exp
            .buff_stats
            .get("ExplosiveTransmutationPlayer")
            .is_some_and(|m| m.contains_key("archon_on_ignite_chance_pct"))
    );
    assert!(r_exp.skill_use["archon_duration_seconds"] > 0.);
    assert!(r_exp.relevant_conditions.contains(&ArchonActive));
    let mut exp_on = exp_buff.clone();
    exp_on.scenario.conditions.insert(ArchonActive);
    approx(
        checked(eval_pack(&pack, exp_on, &[MainHandAvgHit])).metrics[&MainHandAvgHit],
        arc_base * 1.25,
    );
    // Blocking Ignite on the buff suppresses both buff-row chance and Elemental Archon grant.
    exp_buff.active_buff_supports.push((
        "ExplosiveTransmutationPlayer".into(),
        "SupportElementalFocusPlayer".into(),
    ));
    exp_buff.scenario.conditions.insert(ArchonActive);
    let r_exp_blocked = checked(eval_pack(&pack, exp_buff, &[MainHandAvgHit]));
    assert!(
        !r_exp_blocked.buff_stats["TriggeredExplosiveTransmutationExplosionPlayer"]
            .contains_key("archon_on_ignite_chance_pct")
    );
    approx(r_exp_blocked.metrics[&MainHandAvgHit], arc_base);

    // Non-igniting skills/buffs, global CannotBuild(IGNITE), and unrelated Archon stats stay sound.
    let mut cold_arch = skill("FrostboltPlayer", 20);
    let cold_base =
        checked(eval_pack(&pack, cold_arch.clone(), &[MainHandAvgHit])).metrics[&MainHandAvgHit];
    link_main_support(&mut cold_arch, "SupportArbitersIgnitionPlayer");
    cold_arch.scenario.conditions.insert(ArchonActive);
    let r_cold_arch = checked(eval_pack(&pack, cold_arch, &[MainHandAvgHit]));
    assert!(
        !r_cold_arch
            .skill_use
            .contains_key("archon_on_ignite_chance_pct")
    );
    approx(r_cold_arch.metrics[&MainHandAvgHit], cold_base);

    let mut zero_fire_buff = skill("ArcPlayer", 20);
    let pure_arc = checked(eval_pack(&pack, zero_fire_buff.clone(), &[MainHandAvgHit])).metrics
        [&MainHandAvgHit];
    zero_fire_buff
        .active_buffs
        .push(("ExplosiveTransmutationPlayer".into(), 20));
    zero_fire_buff.active_buff_supports.push((
        "ExplosiveTransmutationPlayer".into(),
        "SupportArbitersIgnitionPlayer".into(),
    ));
    zero_fire_buff.scenario.conditions.insert(ArchonActive);
    approx(
        checked(eval_pack(&pack, zero_fire_buff, &[MainHandAvgHit])).metrics[&MainHandAvgHit],
        pure_arc,
    );

    let mut global_block = skill("EmberFusilladePlayer", 20);
    let ember_base =
        checked(eval_pack(&pack, global_block.clone(), &[MainHandAvgHit])).metrics[&MainHandAvgHit];
    add_stat(
        &mut global_block,
        "fire44",
        "gain_archon_elemental_when_you_ignite_enemy_chance_%",
        20.,
    );
    add_stat(
        &mut global_block,
        "no_elem_ail",
        "cannot_inflict_elemental_ailments",
        1.,
    );
    global_block.scenario.conditions.insert(ArchonActive);
    let r_gblock = checked(eval_pack(&pack, global_block, &[MainHandAvgHit]));
    assert!(
        !r_gblock
            .skill_use
            .contains_key("archon_on_ignite_chance_pct")
    );
    approx(r_gblock.metrics[&MainHandAvgHit], ember_base);

    // Global `Archon of the Flame` (`33646`) requires an actual pre-Archon Ignite source.
    let mut cold_global = skill("FrostboltPlayer", 20);
    cold_global.allocated_passives.push(33646);
    cold_global.scenario.conditions.insert(ArchonActive);
    let r_cold_global = checked(eval_pack(&pack, cold_global.clone(), &[MainHandAvgHit]));
    assert!(
        !r_cold_global
            .skill_use
            .contains_key("archon_on_ignite_chance_pct")
    );
    approx(r_cold_global.metrics[&MainHandAvgHit], cold_base);
    // Adding an igniting buff (`RadiancePlayer`) activates the global passive cleanly.
    cold_global.active_buffs.push(("RadiancePlayer".into(), 20));
    let r_cold_rad = checked(eval_pack(&pack, cold_global, &[MainHandAvgHit]));
    approx(r_cold_rad.skill_use["archon_on_ignite_chance_pct"], 20.);
    approx(r_cold_rad.metrics[&MainHandAvgHit], cold_base * 1.25);

    // Generic Archon passives (e.g. `41394`: all elemental res) still scale with `ArchonActive`
    // even when Elemental Archon is NOT granted.
    let mut generic_arch = skill("FrostboltPlayer", 20);
    generic_arch.allocated_passives.push(41394);
    generic_arch.scenario.conditions.insert(ArchonActive);
    let r_gen_arch = checked(eval_pack(&pack, generic_arch, &[MainHandAvgHit, FireRes]));
    approx(r_gen_arch.skill_use["archon_active_effect_pct"], 100.);
    approx(r_gen_arch.metrics[&FireRes], 20.);
    approx(r_gen_arch.metrics[&MainHandAvgHit], cold_base);

    // Blocked Ignite support must NOT wipe unrelated Archon duration/effect stats.
    let mut unrelated_arch = skill("EmberFusilladePlayer", 20);
    link_main_support(&mut unrelated_arch, "SupportElementalFocusPlayer");
    link_main_support(&mut unrelated_arch, "SupportArbitersIgnitionPlayer");
    add_stat(&mut unrelated_arch, "adur", "archon_duration_+%", 50.);
    add_stat(&mut unrelated_arch, "aeff", "archon_effect_on_you_+%", 20.);
    unrelated_arch.scenario.conditions.insert(ArchonActive);
    let r_unrel = checked(eval_pack(&pack, unrelated_arch, &[MainHandAvgHit]));
    approx(r_unrel.skill_use["archon_duration_seconds"], 15.);
    approx(r_unrel.skill_use["archon_recovery_seconds"], 20.);
    approx(r_unrel.skill_use["archon_active_effect_pct"], 120.);
    approx(r_unrel.metrics[&MainHandAvgHit], ember_base * 1.25);

    // Unique Dusk Vigil Blazing Cluster recognizes `EmberFusilladeBeamPlayer` without `ConsumesInfusion`.
    let mut dusk = skill("UniqueDuskVigilTriggeredBlazingClusterPlayer", 20);
    dusk.skill_set_index = 2;
    let r_dusk = eval_pack(&pack, dusk, &[MainHandAvgHit]);
    assert!(
        !r_dusk
            .coverage_gate
            .unsupported
            .iter()
            .any(|u| u.stat_id == "active_skill_consumes_a_lightning_infusion")
    );

    // 2. Sand Disk travel distance + armour break (rarity scaling & CannotBreakArmour guard).
    let mut sd = skill("SandblastPlayer", 20);
    add_stat(&mut sd, "sd_travel", "sand_disk_movement_speed_+%", 30.);
    add_stat(&mut sd, "sd_break_inc", "armour_break_amount_+%", 50.);
    link_main_support(&mut sd, "SupportErodingSandsPlayer");
    let r_sd_norm = checked(eval_pack(&pack, sd.clone(), &[MainHandAvgHit]));
    approx(r_sd_norm.skill_use["sand_disk_travel_distance_mult"], 130.);
    assert!(r_sd_norm.relevant_conditions.contains(&EnemyMagic));
    let brk_norm = r_sd_norm.skill_use["sand_disk_armour_break"];
    assert!(brk_norm > 0.);
    let mut sd_magic = sd.clone();
    sd_magic.scenario.conditions.insert(EnemyMagic);
    approx(
        checked(eval_pack(&pack, sd_magic, &[MainHandAvgHit])).skill_use["sand_disk_armour_break"],
        brk_norm * 2. / 3.,
    );
    let mut sd_rare = sd.clone();
    sd_rare.scenario.conditions.insert(EnemyRareOrUnique);
    approx(
        checked(eval_pack(&pack, sd_rare, &[MainHandAvgHit])).skill_use["sand_disk_armour_break"],
        brk_norm / 3.,
    );
    let mut sd_no_break = sd;
    add_stat(&mut sd_no_break, "no_brk", "cannot_break_armour", 1.);
    assert!(
        !checked(eval_pack(&pack, sd_no_break, &[MainHandAvgHit]))
            .skill_use
            .contains_key("sand_disk_armour_break")
    );

    let mut bad_sd = skill("ArcPlayer", 20);
    link_main_support(&mut bad_sd, "SupportErodingSandsPlayer");
    assert_rejected_stat(
        &eval_pack(&pack, bad_sd, &[MainHandAvgHit]),
        "inapplicable_support",
        "SupportErodingSandsPlayer",
    );
    let mut bad_sd_stat = skill("ArcPlayer", 20);
    add_stat(
        &mut bad_sd_stat,
        "bad_sd",
        "support_sand_disk_break_X_armour_on_hit",
        500.,
    );
    assert_rejected_stat(
        &eval_pack(&pack, bad_sd_stat, &[MainHandAvgHit]),
        "unexecuted_mod_key",
        "support_sand_disk_break_X_armour_on_hit",
    );

    // 3. Surpassing Endurance Charge per monster power on full armour break.
    let mut no_brk_arc = skill("ArcPlayer", 20);
    link_main_support(&mut no_brk_arc, "SupportEnduranceChargeOnArmourBreak");
    assert!(
        !checked(eval_pack(&pack, no_brk_arc, &[MainHandAvgHit]))
            .skill_use
            .contains_key("endurance_charges_per_power_on_full_armour_break")
    );
    let mut end_brk = common::physical(100.);
    add_stat(
        &mut end_brk,
        "phys_brk",
        "armour_break_physical_damage_%_dealt_as_armour_break",
        50.,
    );
    link_main_support(&mut end_brk, "SupportEnduranceChargeOnArmourBreak");
    let r_end_brk = checked(eval_pack(&pack, end_brk.clone(), &[MainHandAvgHit]));
    assert!(r_end_brk.skill_use["endurance_charges_per_power_on_full_armour_break"] > 0.);
    add_stat(&mut end_brk, "no_brk", "cannot_break_armour", 1.);
    assert!(
        !checked(eval_pack(&pack, end_brk, &[MainHandAvgHit]))
            .skill_use
            .contains_key("endurance_charges_per_power_on_full_armour_break")
    );

    // 4. Immobilise buildup threshold (`50%` -> 2x Freeze buildup; invalid `0` rejected).
    let mut poise = skill("FrostboltPlayer", 20);
    let base_freeze =
        checked(eval_pack(&pack, poise.clone(), &[MainHandAvgHit])).skill_use["freeze_buildup_hit"];
    add_stat(
        &mut poise,
        "poise50",
        "crowd_control_effects_are_triggered_at_%_poise_threshold_instead",
        50.,
    );
    let r_poise = checked(eval_pack(&pack, poise, &[MainHandAvgHit]));
    approx(r_poise.skill_use["immobilise_buildup_threshold_pct"], 50.);
    approx(r_poise.skill_use["freeze_buildup_hit"], base_freeze * 2.);

    let mut bad_poise = skill("FrostboltPlayer", 20);
    add_stat(
        &mut bad_poise,
        "poise0",
        "crowd_control_effects_are_triggered_at_%_poise_threshold_instead",
        0.,
    );
    assert_rejected_stat(
        &eval_pack(&pack, bad_poise, &[MainHandAvgHit]),
        "unexecuted_mod_key",
        "crowd_control_effects_are_triggered_at_%_poise_threshold_instead",
    );

    // 5. Chilling ground on Freeze + relevant condition surfacing.
    let mut cg = skill("FrostboltPlayer", 20);
    add_stat(&mut cg, "cg", "create_chilling_ground_on_freeze", 1.);
    let r_cg = checked(eval_pack(&pack, cg.clone(), &[MainHandAvgHit]));
    approx(r_cg.skill_use["creates_chilling_ground_on_freeze"], 1.);
    assert!(r_cg.relevant_conditions.contains(&EnemyOnChilledGround));
    add_stat(&mut cg, "no_frz", "cannot_inflict_elemental_ailments", 1.);
    assert!(
        !checked(eval_pack(&pack, cg, &[MainHandAvgHit]))
            .skill_use
            .contains_key("creates_chilling_ground_on_freeze")
    );
    let mut cg_no_cold = skill("ArcPlayer", 20);
    add_stat(
        &mut cg_no_cold,
        "cg",
        "create_chilling_ground_on_freeze",
        1.,
    );
    assert!(
        !checked(eval_pack(&pack, cg_no_cold.clone(), &[MainHandAvgHit]))
            .skill_use
            .contains_key("creates_chilling_ground_on_freeze")
    );
    // Freezing buff hit still reports `creates_chilling_ground_on_freeze` on the buff row.
    cg_no_cold
        .active_buffs
        .push(("ExplosiveTransmutationPlayer".into(), 20));
    add_stat(
        &mut cg_no_cold,
        "gain_cold",
        "non_skill_base_all_damage_%_to_gain_as_cold",
        20.,
    );
    let r_cg_buff = checked(eval_pack(&pack, cg_no_cold, &[MainHandAvgHit]));
    approx(
        r_cg_buff.buff_stats["TriggeredExplosiveTransmutationExplosionPlayer"]["creates_chilling_ground_on_freeze"],
        1.,
    );

    // 6. Light Radius -> Ignite Magnitude AND RadiancePlayer local Light Radius -> Area (no leak).
    let mut lr_ign = skill("EmberFusilladePlayer", 20);
    add_stat(&mut lr_ign, "lr", "light_radius_+%", 50.);
    let ign_before = checked(eval_pack(&pack, lr_ign.clone(), &[IgniteDps])).metrics[&IgniteDps];
    add_stat(
        &mut lr_ign,
        "lr_to_ign",
        "additive_modifiers_to_light_radius_also_apply_to_ignite_magnitude",
        1.,
    );
    let ign_after = checked(eval_pack(&pack, lr_ign, &[IgniteDps])).metrics[&IgniteDps];
    approx(ign_after, ign_before * 1.5);

    let mut rad = skill("EmberFusilladePlayer", 20);
    rad.skill_set_index = 1;
    rad.active_buffs.push(("RadiancePlayer".into(), 20));
    let r_rad_base = checked(eval_pack(&pack, rad.clone(), &[MainHandAvgHit]));
    let fb_area_base = r_rad_base.skill_use.get("area_mult").copied();
    let rad_area_base = r_rad_base.buff_stats["RadiancePlayer"]["area_mult"];
    add_stat(&mut rad, "lr", "light_radius_+%", 40.);
    let r_rad_lr = checked(eval_pack(&pack, rad, &[MainHandAvgHit]));
    approx(
        r_rad_lr.buff_stats["RadiancePlayer"]["area_mult"],
        rad_area_base * 1.4,
    );
    assert_eq!(r_rad_lr.skill_use.get("area_mult").copied(), fb_area_base);

    // Non-owning global packet for Radiance-only `LightRadiusToAreaOfEffect` fails closed.
    let mut bad_rad = skill("FrostboltPlayer", 20);
    bad_rad
        .active_buffs
        .push(("ExplosiveTransmutationPlayer".into(), 20));
    add_stat(&mut bad_rad, "lr", "light_radius_+%", 50.);
    add_stat(
        &mut bad_rad,
        "bad_lr_aoe",
        "additive_modifiers_to_light_radius_also_apply_to_area_of_effect",
        1.,
    );
    assert_rejected_stat(
        &eval_pack(&pack, bad_rad, &[MainHandAvgHit]),
        "unexecuted_mod_key",
        "additive_modifiers_to_light_radius_also_apply_to_area_of_effect",
    );

    // 7. Stealth darkness (`BloodstalkerPlayer` + `SupportConcealPlayer`), `CloakOfDarknessPlayer`,
    //    `no_inherent_rage_loss`, `ballista_critical_damage_+%`, and honest `decimating_strike` exclusion.
    let mut stealth = skill("ArcPlayer", 20);
    stealth.active_buffs.push(("BloodstalkerPlayer".into(), 20));
    stealth
        .active_buff_supports
        .push(("BloodstalkerPlayer".into(), "SupportConcealPlayer".into()));
    stealth
        .active_buffs
        .push(("CloakOfDarknessPlayer".into(), 20));
    add_stat(&mut stealth, "no_rage_loss", "no_inherent_rage_loss", 1.);
    let r_sb = checked(eval_pack(&pack, stealth, &[MainHandAvgHit]));
    approx(
        r_sb.buff_stats["BloodstalkerPlayer"]["stealth_darkness_gained"],
        10.,
    );
    approx(
        r_sb.buff_stats["CloakOfDarknessPlayer"]["guard_per_darkness_consumed"],
        22.,
    );
    approx(
        r_sb.buff_stats["CloakOfDarknessPlayer"]["guard_on_darkness_consumed_duration_seconds"],
        4.,
    );
    approx(r_sb.skill_use["no_inherent_rage_loss"], 1.);
    approx(r_sb.skill_use["rage_loss_per_second"], 0.);

    let mut ballista = BuildSpec {
        weapons: vec![common::main_hand(100., 1., 100.)],
        active_skill_types: vec!["Attack".into(), "Totem".into(), "TotemsAreBallistae".into()],
        ..Default::default()
    };
    approx(
        checked(eval_build(ballista.clone(), &[CritMult])).metrics[&CritMult],
        2.0,
    );
    add_stat(&mut ballista, "b_crit", "ballista_critical_damage_+%", 50.);
    approx(
        checked(eval_build(ballista, &[CritMult])).metrics[&CritMult],
        2.5,
    );

    let mut non_ballista = BuildSpec {
        weapons: vec![common::main_hand(100., 1., 100.)],
        active_skill_types: vec!["Attack".into()],
        ..Default::default()
    };
    add_stat(
        &mut non_ballista,
        "b_crit",
        "ballista_critical_damage_+%",
        50.,
    );
    approx(
        checked(eval_build(non_ballista, &[CritMult])).metrics[&CritMult],
        2.0,
    );

    let mut dec = skill("ArcPlayer", 20);
    add_stat(&mut dec, "dec", "decimating_strike", 1.);
    let r_dec = eval_pack(&pack, dec, &[MainHandAvgHit]);
    assert!(!r_dec.complete);
    assert!(r_dec.coverage_gate.unsupported.is_empty());
    assert!(
        r_dec
            .coverage_gate
            .excluded
            .iter()
            .any(|e| e.stat_id == "decimating_strike" && e.reason == "in_game_random_effect")
    );
}
