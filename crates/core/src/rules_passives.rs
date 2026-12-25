//! Passive tree & global defence/offence stat bindings derived from real PoE2 builds.
//! Strictly additive to `rules_items.rs`; duplicate stat_ids fail fast at registry construction.

use crate::rules::{
    AggMode as M, BindingRegistry, ConditionKey as C, EffectOp, Scope as S, StatKey as K,
    TargetSel as T, UnitKind as U, ValueExpr,
};
use crate::types::DamageType as D;

const fn m(target: T, stat: K, mode: M, unit: U) -> EffectOp {
    EffectOp::Mod {
        target,
        stat,
        mode,
        unit,
        expr: ValueExpr::Slot(0),
        condition: C::Always,
    }
}

pub(crate) fn register_passive_and_defence_rules(reg: &mut BindingRegistry) -> Result<(), String> {
    // PoE2 small attribute passive nodes emit this UI placeholder stat; real attribute choice
    // is carried by allocated attribute override slots.
    reg.register_single(
        "display_passive_attribute_text",
        vec![EffectOp::NoCombatEffect],
    )?;
    reg.register_single(
        "display_travellers_wisdom_extra_attribute_options",
        vec![EffectOp::NoCombatEffect],
    )?;

    // Base & hybrid attributes
    let single_rows: &[(&str, K, M, U)] = &[
        ("base_strength", K::Strength, M::Base, U::Flat),
        ("base_dexterity", K::Dexterity, M::Base, U::Flat),
        ("base_intelligence", K::Intelligence, M::Base, U::Flat),
        // Speed & offence
        (
            "skill_speed_+%",
            K::SkillSpeed(S::All),
            M::Inc,
            U::PercentPoints,
        ),
        (
            "physical_damage_+%",
            K::ElementDamage(D::Physical),
            M::Inc,
            U::PercentPoints,
        ),
        (
            "elemental_damage_+%",
            K::ElemDamage,
            M::Inc,
            U::PercentPoints,
        ),
        (
            "melee_damage_+%",
            K::Damage(S::Melee),
            M::Inc,
            U::PercentPoints,
        ),
        (
            "attack_area_damage_+%",
            K::Damage(S::AttackArea),
            M::Inc,
            U::PercentPoints,
        ),
        (
            "damage_+%_with_two_handed_weapons",
            K::Damage(S::Attack),
            M::Inc,
            U::PercentPoints,
        ),
        (
            "critical_strike_multiplier_+",
            K::CritMult(S::All),
            M::Base,
            U::PercentPoints,
        ),
        ("accuracy_rating_+%", K::Accuracy, M::Inc, U::PercentPoints),
        (
            "ailment_chance_+%",
            K::AilmentChance(S::All),
            M::Inc,
            U::PercentPoints,
        ),
        // Defences & mitigation (PoB2 TestDefence parity)
        ("block_chance_+%", K::BlockChance, M::Inc, U::PercentPoints),
        (
            "base_physical_damage_reduction_%",
            K::PhysDamageReduction,
            M::Base,
            U::PercentPoints,
        ),
        ("damage_taken_+%", K::DamageTaken, M::Inc, U::PercentPoints),
        (
            "sword_damage_+%",
            K::Damage(S::Sword),
            M::Inc,
            U::PercentPoints,
        ),
        ("bow_damage_+%", K::Damage(S::Bow), M::Inc, U::PercentPoints),
        (
            "dagger_damage_+%",
            K::Damage(S::Dagger),
            M::Inc,
            U::PercentPoints,
        ),
        (
            "bow_critical_strike_multiplier_+",
            K::CritMult(S::Bow),
            M::Base,
            U::PercentPoints,
        ),
        (
            "damage_+%_with_two_handed_melee_weapons",
            K::Damage(S::TwoHandMelee),
            M::Inc,
            U::PercentPoints,
        ),
        (
            "damage_+%_with_one_handed_weapons",
            K::Damage(S::OneHand),
            M::Inc,
            U::PercentPoints,
        ),
        (
            "attack_skills_damage_+%_while_holding_shield",
            K::Damage(S::WhileShield),
            M::Inc,
            U::PercentPoints,
        ),
        (
            "base_physical_damage_reduction_rating_no_display",
            K::Armour,
            M::Base,
            U::Flat,
        ),
        (
            "body_armour_+%",
            K::BodyArmourDefPct,
            M::Base,
            U::PercentPoints,
        ),
        (
            "body_armour_evasion_rating_+%",
            K::BodyArmourEvasionPct,
            M::Base,
            U::PercentPoints,
        ),
        (
            "energy_shield_from_focus_+%",
            K::FocusEsPct,
            M::Base,
            U::PercentPoints,
        ),
        (
            "shield_armour_evasion_energy_shield_+%",
            K::ShieldDefPct,
            M::Base,
            U::PercentPoints,
        ),
        (
            "maximum_life_%_to_convert_to_maximum_energy_shield",
            K::LifeToEsPct,
            M::Base,
            U::PercentPoints,
        ),
        (
            "evasion_rating_+%_while_you_have_energy_shield",
            K::EvasionWhileEs,
            M::Inc,
            U::PercentPoints,
        ),
        (
            "fire_attack_damage_+%",
            K::ElemAttackDamageByType(D::Fire),
            M::Inc,
            U::PercentPoints,
        ),
        (
            "cold_attack_damage_+%",
            K::ElemAttackDamageByType(D::Cold),
            M::Inc,
            U::PercentPoints,
        ),
        (
            "lightning_attack_damage_+%",
            K::ElemAttackDamageByType(D::Lightning),
            M::Inc,
            U::PercentPoints,
        ),
        (
            "evasion_rating_+%_final",
            K::Evasion,
            M::More,
            U::PercentPoints,
        ),
        (
            "physical_damage_reduction_rating_+%_final",
            K::Armour,
            M::More,
            U::PercentPoints,
        ),
        (
            "maximum_energy_shield_+%_final",
            K::MaxEnergyShield,
            M::More,
            U::PercentPoints,
        ),
        (
            "charge_mastery_skill_speed_+%_with_frenzy_charges",
            K::SkillSpeed(S::All),
            M::Inc,
            U::PercentPoints,
        ),
        (
            "charge_mastery_crit_chance_+%_with_power_charges",
            K::CritChance(S::All),
            M::Inc,
            U::PercentPoints,
        ),
        (
            "damage_taken_+%_final",
            K::DamageTaken,
            M::More,
            U::PercentPoints,
        ),
    ];
    for &(id, stat, mode, unit) in single_rows {
        reg.register_single(id, vec![m(T::Player, stat, mode, unit)])?;
    }

    // Condition-gated attack modifiers (default inactive -> zero false inflation)
    reg.register_single(
        "empowered_attack_damage_+%",
        vec![EffectOp::Mod {
            target: T::Player,
            stat: K::Damage(S::Attack),
            mode: M::Inc,
            unit: U::PercentPoints,
            expr: ValueExpr::Slot(0),
            condition: C::EmpoweredAttack,
        }],
    )?;
    reg.register_single(
        "attack_damage_+%_while_surrounded",
        vec![EffectOp::Mod {
            target: T::Player,
            stat: K::Damage(S::Attack),
            mode: M::Inc,
            unit: U::PercentPoints,
            expr: ValueExpr::Slot(0),
            condition: C::WhileSurrounded,
        }],
    )?;
    reg.register_single(
        "block_chance_+%_while_surrounded",
        vec![EffectOp::Mod {
            target: T::Player,
            stat: K::BlockChance,
            mode: M::Inc,
            unit: U::PercentPoints,
            expr: ValueExpr::Slot(0),
            condition: C::WhileSurrounded,
        }],
    )?;

    // Core PoE2 defence Keystones consumed directly by `calc::survival`.
    let keystone_rows: &[(&str, K)] = &[
        ("keystone_chaos_inoculation", K::KeystoneChaosInoculation),
        ("keystone_eldritch_battery", K::KeystoneEldritchBattery),
        ("keystone_iron_reflexes", K::KeystoneIronReflexes),
        ("keystone_blood_magic", K::KeystoneBloodMagic),
        ("keystone_mana_shield", K::KeystoneMindOverMatter),
    ];
    for &(id, stat) in keystone_rows {
        reg.register_single(id, vec![m(T::Player, stat, M::Flag, U::Flat)])?;
    }
    reg.register_single(
        "spell_damage_+%_per_100_maximum_mana",
        vec![m(
            T::Player,
            K::SpellDmgPer100MaxMana,
            M::Base,
            U::PercentPoints,
        )],
    )?;
    reg.register_single(
        "evasion_rating_+_per_1_helmet_energy_shield",
        vec![m(T::Player, K::EvasionPerHelmetEs, M::Base, U::Flat)],
    )?;
    reg.register_single(
        "maximum_energy_shield_+1_per_x_body_armour_evasion_rating",
        vec![m(T::Player, K::EsPerXBodyEvasion, M::Base, U::Flat)],
    )?;

    // Companion stats target `TargetSel::Minion` and are evaluated by `calc::minions`.
    let companion_rows: &[(&str, K, M, U)] = &[
        (
            "companion_damage_+%",
            K::MinionDamage,
            M::Inc,
            U::PercentPoints,
        ),
        (
            "companion_maximum_life_+%",
            K::MinionLife,
            M::Inc,
            U::PercentPoints,
        ),
        (
            "companion_movement_speed_%",
            K::MinionMoveSpeed,
            M::Inc,
            U::PercentPoints,
        ),
    ];
    for &(id, stat, mode, unit) in companion_rows {
        reg.register_single(id, vec![m(T::Minion, stat, mode, unit)])?;
    }

    // Dual-stat passives emitting two effects from one slot value
    reg.register_single(
        "base_strength_and_dexterity",
        vec![
            m(T::Player, K::Strength, M::Base, U::Flat),
            m(T::Player, K::Dexterity, M::Base, U::Flat),
        ],
    )?;
    reg.register_single(
        "base_dexterity_and_intelligence",
        vec![
            m(T::Player, K::Dexterity, M::Base, U::Flat),
            m(T::Player, K::Intelligence, M::Base, U::Flat),
        ],
    )?;
    reg.register_single(
        "base_strength_and_intelligence",
        vec![
            m(T::Player, K::Strength, M::Base, U::Flat),
            m(T::Player, K::Intelligence, M::Base, U::Flat),
        ],
    )?;
    reg.register_single(
        "evasion_and_physical_damage_reduction_rating_+%",
        vec![
            m(T::Player, K::Evasion, M::Inc, U::PercentPoints),
            m(T::Player, K::Armour, M::Inc, U::PercentPoints),
        ],
    )?;

    reg.register_single(
        "chaos_damage_resistance_is_doubled",
        vec![m(T::Player, K::ChaosResistDoubled, M::Flag, U::Flat)],
    )?;
    reg.register_single(
        "arrow_speed_additive_modifiers_also_apply_to_bow_damage",
        vec![m(
            T::Player,
            K::ArrowSpeedAppliesToBowDamage,
            M::Flag,
            U::Flat,
        )],
    )?;

    for &(id, stat) in &[
        ("damage_+%_if_used_warcry_recently", K::Damage(S::All)),
        (
            "attack_damage_+%_if_used_warcry_recently",
            K::Damage(S::Attack),
        ),
        (
            "melee_damage_+%_if_used_warcry_recently",
            K::Damage(S::Melee),
        ),
        ("attack_speed_+%_if_used_warcry_recently", K::AttackSpeed),
    ] {
        reg.register_single(
            id,
            vec![EffectOp::Mod {
                target: T::Player,
                stat,
                mode: M::Inc,
                unit: U::PercentPoints,
                expr: ValueExpr::Slot(0),
                condition: C::UsedWarcryRecently,
            }],
        )?;
    }

    reg.register_single(
        "consecrated_ground_while_stationary_radius",
        vec![EffectOp::NoCombatEffect],
    )?;

    for &(id, stat, mode, condition) in &[
        (
            "damage_+%_to_rare_and_unique_enemies",
            K::Damage(S::All),
            M::Inc,
            C::EnemyRareOrUnique,
        ),
        (
            "attack_damage_+%_vs_rare_or_unique_enemy",
            K::Damage(S::Attack),
            M::Inc,
            C::EnemyRareOrUnique,
        ),
        (
            "ascendancy_assassin_damage_vs_rare_and_unique_enemies_+%_final",
            K::Damage(S::All),
            M::More,
            C::EnemyRareOrUnique,
        ),
        (
            "damage_+%_vs_dazed_enemies",
            K::Damage(S::All),
            M::Inc,
            C::EnemyDazed,
        ),
        (
            "quarterstaff_critical_strike_multiplier_+",
            K::CritMult(S::Quarterstaff),
            M::Base,
            C::Always,
        ),
        (
            "quarterstaff_attack_speed_+%",
            K::SkillSpeed(S::Quarterstaff),
            M::Inc,
            C::Always,
        ),
        (
            "critical_strike_multiplier_with_dagger_+",
            K::CritMult(S::Dagger),
            M::Base,
            C::Always,
        ),
        (
            "one_handed_melee_critical_strike_multiplier_+",
            K::CritMult(S::OneHand),
            M::Base,
            C::Always,
        ),
    ] {
        reg.register_single(
            id,
            vec![EffectOp::Mod {
                target: T::Player,
                stat,
                mode,
                unit: U::PercentPoints,
                expr: ValueExpr::Slot(0),
                condition,
            }],
        )?;
    }

    Ok(())
}
