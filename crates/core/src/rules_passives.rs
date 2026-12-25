//! Passive tree & global defence/offence stat bindings using orthogonal `ModKey + TagMask + ModTag`.
//! Zero per-stat calc branches; `PerStat`/`InvPerStat`/`StatThresh` handle all cross-stat scaling.

use crate::rules::{
    AggMode as M, BindingRegistry, CmpOp, ConditionKey as C, EffectOp, FlagId as F, ModKey as K,
    ModTag as Tag, ScenarioVar as V, StatRef as SR, TagMask as TM, TargetSel as T, UnitKind as U,
};
use crate::rules_items::{m, mc, mflag, mt, reg_all};

pub(crate) fn register_passive_and_defence_rules(reg: &mut BindingRegistry) -> Result<(), String> {
    for id in [
        "display_passive_attribute_text",
        "display_travellers_wisdom_extra_attribute_options",
        "consecrated_ground_while_stationary_radius",
    ] {
        reg.register_single(id, vec![EffectOp::NoCombatEffect])?;
    }

    #[rustfmt::skip]
    reg_all(reg, T::Player, &[
        ("base_strength", K::Strength, M::Base, U::Flat, TM::NONE),
        ("base_dexterity", K::Dexterity, M::Base, U::Flat, TM::NONE),
        ("base_intelligence", K::Intelligence, M::Base, U::Flat, TM::NONE),
        // Speed & offence
        ("skill_speed_+%", K::Speed, M::Inc, U::PercentPoints, TM::NONE),
        ("physical_damage_+%", K::Damage, M::Inc, U::PercentPoints, TM::PHYS),
        ("elemental_damage_+%", K::Damage, M::Inc, U::PercentPoints, TM::ELEM),
        ("melee_damage_+%", K::Damage, M::Inc, U::PercentPoints, TM::MELEE),
        ("attack_area_damage_+%", K::Damage, M::Inc, U::PercentPoints, TM::ATTACK | TM::AREA),
        ("damage_+%_with_two_handed_weapons", K::Damage, M::Inc, U::PercentPoints, TM::ATTACK),
        ("critical_strike_multiplier_+", K::CritMult, M::Base, U::PercentPoints, TM::NONE),
        ("accuracy_rating_+%", K::Accuracy, M::Inc, U::PercentPoints, TM::NONE),
        ("ailment_chance_+%", K::AilmentChance, M::Inc, U::PercentPoints, TM::NONE),
        ("block_chance_+%", K::BlockChance, M::Inc, U::PercentPoints, TM::NONE),
        ("base_physical_damage_reduction_%", K::PhysDamageReduction, M::Base, U::PercentPoints, TM::NONE),
        ("damage_taken_+%", K::DamageTaken, M::Inc, U::PercentPoints, TM::NONE),
        ("damage_taken_+%_final", K::DamageTaken, M::More, U::PercentPoints, TM::NONE),
        // Orthogonal weapon-class families (damage / speed / crit via TagMask)
        ("sword_damage_+%", K::Damage, M::Inc, U::PercentPoints, TM::ATTACK | TM::SWORD),
        ("sword_attack_speed_+%", K::Speed, M::Inc, U::PercentPoints, TM::ATTACK | TM::SWORD),
        ("bow_damage_+%", K::Damage, M::Inc, U::PercentPoints, TM::ATTACK | TM::BOW),
        ("bow_attack_speed_+%", K::Speed, M::Inc, U::PercentPoints, TM::ATTACK | TM::BOW),
        ("dagger_damage_+%", K::Damage, M::Inc, U::PercentPoints, TM::ATTACK | TM::DAGGER),
        ("dagger_attack_speed_+%", K::Speed, M::Inc, U::PercentPoints, TM::ATTACK | TM::DAGGER),
        ("mace_damage_+%", K::Damage, M::Inc, U::PercentPoints, TM::ATTACK | TM::MACE),
        ("mace_attack_speed_+%", K::Speed, M::Inc, U::PercentPoints, TM::ATTACK | TM::MACE),
        ("crossbow_damage_+%", K::Damage, M::Inc, U::PercentPoints, TM::ATTACK | TM::CROSSBOW),
        ("crossbow_attack_speed_+%", K::Speed, M::Inc, U::PercentPoints, TM::ATTACK | TM::CROSSBOW),
        ("quarterstaff_damage_+%", K::Damage, M::Inc, U::PercentPoints, TM::ATTACK | TM::QUARTERSTAFF),
        ("quarterstaff_attack_speed_+%", K::Speed, M::Inc, U::PercentPoints, TM::ATTACK | TM::QUARTERSTAFF),
        ("bow_critical_strike_multiplier_+", K::CritMult, M::Base, U::PercentPoints, TM::ATTACK | TM::BOW),
        ("quarterstaff_critical_strike_multiplier_+", K::CritMult, M::Base, U::PercentPoints, TM::ATTACK | TM::QUARTERSTAFF),
        ("critical_strike_multiplier_with_dagger_+", K::CritMult, M::Base, U::PercentPoints, TM::ATTACK | TM::DAGGER),
        ("one_handed_melee_critical_strike_multiplier_+", K::CritMult, M::Base, U::PercentPoints, TM::MELEE | TM::ONE_HAND),
        ("damage_+%_with_two_handed_melee_weapons", K::Damage, M::Inc, U::PercentPoints, TM::MELEE | TM::TWO_HAND),
        ("damage_+%_with_one_handed_weapons", K::Damage, M::Inc, U::PercentPoints, TM::ATTACK | TM::ONE_HAND),
        ("attack_skills_damage_+%_while_holding_shield", K::Damage, M::Inc, U::PercentPoints, TM::ATTACK | TM::SHIELD),
        ("fire_attack_damage_+%", K::Damage, M::Inc, U::PercentPoints, TM::ATTACK | TM::FIRE),
        ("cold_attack_damage_+%", K::Damage, M::Inc, U::PercentPoints, TM::ATTACK | TM::COLD),
        ("lightning_attack_damage_+%", K::Damage, M::Inc, U::PercentPoints, TM::ATTACK | TM::LIGHTNING),
        // Defences & slot scaling
        ("base_physical_damage_reduction_rating_no_display", K::Armour, M::Base, U::Flat, TM::NONE),
        ("body_armour_+%", K::SlotArmourPct, M::Base, U::PercentPoints, TM::BODY_ARMOUR),
        ("body_armour_evasion_rating_+%", K::SlotEvasionPct, M::Base, U::PercentPoints, TM::BODY_ARMOUR),
        ("energy_shield_from_focus_+%", K::SlotEsPct, M::Base, U::PercentPoints, TM::FOCUS),
        ("maximum_life_%_to_convert_to_maximum_energy_shield", K::LifeToEsPct, M::Base, U::PercentPoints, TM::NONE),
        ("evasion_rating_+%_final", K::Evasion, M::More, U::PercentPoints, TM::NONE),
        ("physical_damage_reduction_rating_+%_final", K::Armour, M::More, U::PercentPoints, TM::NONE),
        ("maximum_energy_shield_+%_final", K::EnergyShield, M::More, U::PercentPoints, TM::NONE),
        ("base_armour_%_applies_to_fire_damage", K::ArmourAppliesToElem, M::Base, U::PercentPoints, TM::FIRE),
        ("base_armour_%_applies_to_cold_damage", K::ArmourAppliesToElem, M::Base, U::PercentPoints, TM::COLD),
        ("base_armour_%_applies_to_lightning_damage", K::ArmourAppliesToElem, M::Base, U::PercentPoints, TM::LIGHTNING),
        ("base_armour_%_applies_to_chaos_damage", K::ArmourAppliesToElem, M::Base, U::PercentPoints, TM::CHAOS),
    ])?;

    reg.register_single(
        "gain_X_max_life_per_8_armour_on_equipped_helmet",
        vec![mt(
            T::Player,
            K::Life,
            M::Base,
            U::Flat,
            TM::NONE,
            vec![Tag::PerStat {
                stat: SR::HelmetArmour,
                div: 8.0,
                cap: None,
            }],
        )],
    )?;

    reg.register_single(
        "shield_armour_evasion_energy_shield_+%",
        vec![
            m(
                T::Player,
                K::SlotArmourPct,
                M::Base,
                U::PercentPoints,
                TM::SHIELD,
            ),
            m(
                T::Player,
                K::SlotEvasionPct,
                M::Base,
                U::PercentPoints,
                TM::SHIELD,
            ),
            m(
                T::Player,
                K::SlotEsPct,
                M::Base,
                U::PercentPoints,
                TM::SHIELD,
            ),
        ],
    )?;

    // Cross-stat scaling via generic ModTags (zero calc.rs / survival.rs special cases!)
    reg.register_single(
        "evasion_rating_+%_while_you_have_energy_shield",
        vec![mt(
            T::Player,
            K::Evasion,
            M::Inc,
            U::PercentPoints,
            TM::NONE,
            vec![Tag::StatThresh {
                stat: SR::MaxEs,
                op: CmpOp::Gt,
                val: 0.0,
            }],
        )],
    )?;
    reg.register_single(
        "spell_damage_+%_per_100_maximum_mana",
        vec![mt(
            T::Player,
            K::Damage,
            M::Inc,
            U::PercentPoints,
            TM::SPELL,
            vec![Tag::PerStat {
                stat: SR::MaxMana,
                div: 100.0,
                cap: None,
            }],
        )],
    )?;
    reg.register_single(
        "evasion_rating_+_per_1_helmet_energy_shield",
        vec![mt(
            T::Player,
            K::Evasion,
            M::Base,
            U::Flat,
            TM::NONE,
            vec![Tag::PerStat {
                stat: SR::HelmetEs,
                div: 1.0,
                cap: None,
            }],
        )],
    )?;
    reg.register_single(
        "maximum_energy_shield_+1_per_x_body_armour_evasion_rating",
        vec![mt(
            T::Player,
            K::EnergyShield,
            M::Base,
            U::Flat,
            TM::NONE,
            vec![Tag::InvPerStat {
                stat: SR::BodyEvasion,
            }],
        )],
    )?;
    reg.register_single(
        "attack_damage_+%_per_75_armour_or_evasion_on_shield",
        vec![mt(
            T::Player,
            K::Damage,
            M::Inc,
            U::PercentPoints,
            TM::ATTACK,
            vec![Tag::PerStat {
                stat: SR::ShieldArmourOrEvasion,
                div: 75.0,
                cap: None,
            }],
        )],
    )?;

    // Buff & Charge Regulation native stats (driven by ModStore tags, zero resolve.rs whitelist!)
    reg.register_single(
        "charge_mastery_skill_speed_+%_with_frenzy_charges",
        vec![mt(
            T::Player,
            K::Speed,
            M::Inc,
            U::PercentPoints,
            TM::NONE,
            vec![Tag::VarThresh {
                var: V::FrenzyCharges,
                op: CmpOp::Gt,
                val: 0.0,
            }],
        )],
    )?;
    reg.register_single(
        "charge_mastery_crit_chance_+%_with_power_charges",
        vec![mt(
            T::Player,
            K::CritChance,
            M::Inc,
            U::PercentPoints,
            TM::NONE,
            vec![Tag::VarThresh {
                var: V::PowerCharges,
                op: CmpOp::Gt,
                val: 0.0,
            }],
        )],
    )?;
    reg.register_single(
        "charge_mastery_armour_evasion_energy_shield_+%_final_with_endurance_charges",
        vec![
            mt(
                T::Player,
                K::Armour,
                M::More,
                U::PercentPoints,
                TM::NONE,
                vec![Tag::VarThresh {
                    var: V::EnduranceCharges,
                    op: CmpOp::Gt,
                    val: 0.0,
                }],
            ),
            mt(
                T::Player,
                K::Evasion,
                M::More,
                U::PercentPoints,
                TM::NONE,
                vec![Tag::VarThresh {
                    var: V::EnduranceCharges,
                    op: CmpOp::Gt,
                    val: 0.0,
                }],
            ),
            mt(
                T::Player,
                K::EnergyShield,
                M::More,
                U::PercentPoints,
                TM::NONE,
                vec![Tag::VarThresh {
                    var: V::EnduranceCharges,
                    op: CmpOp::Gt,
                    val: 0.0,
                }],
            ),
        ],
    )?;
    reg.register_single(
        "wind_dancer_evasion_rating_+%_final_per_stage",
        vec![mt(
            T::Player,
            K::Evasion,
            M::More,
            U::PercentPoints,
            TM::NONE,
            vec![Tag::PerVar {
                var: V::WindDancerStacks,
                div: 1.0,
                cap: None,
            }],
        )],
    )?;
    reg.register_single(
        "scavenged_plating_armour_+%_final_per_stack",
        vec![mt(
            T::Player,
            K::Armour,
            M::More,
            U::PercentPoints,
            TM::NONE,
            vec![Tag::PerVar {
                var: V::ScavengedPlatingStacks,
                div: 1.0,
                cap: None,
            }],
        )],
    )?;
    reg.register_single(
        "trinity_damage_+%_final_to_grant_per_50_resonance",
        vec![mt(
            T::Player,
            K::Damage,
            M::More,
            U::PercentPoints,
            TM::ELEM,
            vec![Tag::PerVar {
                var: V::TrinityResonance,
                div: 50.0,
                cap: None,
            }],
        )],
    )?;

    // Keystones & boolean flags
    for &(id, flag) in &[
        ("keystone_chaos_inoculation", F::ChaosInoculation),
        ("keystone_eldritch_battery", F::EldritchBattery),
        ("keystone_iron_reflexes", F::IronReflexes),
        ("keystone_blood_magic", F::BloodMagic),
        ("keystone_mana_shield", F::MindOverMatter),
        ("chaos_damage_resistance_is_doubled", F::ChaosResistDoubled),
        (
            "arrow_speed_additive_modifiers_also_apply_to_bow_damage",
            F::ArrowSpeedToBowDamage,
        ),
    ] {
        reg.register_single(id, vec![mflag(T::Player, flag, TM::NONE, vec![])])?;
    }

    // Companion stats
    reg_all(
        reg,
        T::Minion,
        &[
            (
                "companion_damage_+%",
                K::Damage,
                M::Inc,
                U::PercentPoints,
                TM::MINION,
            ),
            (
                "companion_maximum_life_+%",
                K::Life,
                M::Inc,
                U::PercentPoints,
                TM::MINION,
            ),
            (
                "companion_movement_speed_%",
                K::Speed,
                M::Inc,
                U::PercentPoints,
                TM::MINION | TM::MOVE,
            ),
        ],
    )?;

    // Dual-stat passives
    for &(id, k1, k2, mode, unit) in &[
        (
            "base_strength_and_dexterity",
            K::Strength,
            K::Dexterity,
            M::Base,
            U::Flat,
        ),
        (
            "base_dexterity_and_intelligence",
            K::Dexterity,
            K::Intelligence,
            M::Base,
            U::Flat,
        ),
        (
            "base_strength_and_intelligence",
            K::Strength,
            K::Intelligence,
            M::Base,
            U::Flat,
        ),
        (
            "evasion_and_physical_damage_reduction_rating_+%",
            K::Evasion,
            K::Armour,
            M::Inc,
            U::PercentPoints,
        ),
    ] {
        reg.register_single(
            id,
            vec![
                m(T::Player, k1, mode, unit, TM::NONE),
                m(T::Player, k2, mode, unit, TM::NONE),
            ],
        )?;
    }

    // Condition-gated passive modifiers
    for &(id, key, mode, req, cond) in &[
        (
            "empowered_attack_damage_+%",
            K::Damage,
            M::Inc,
            TM::ATTACK,
            C::EmpoweredAttack,
        ),
        (
            "attack_damage_+%_while_surrounded",
            K::Damage,
            M::Inc,
            TM::ATTACK,
            C::WhileSurrounded,
        ),
        (
            "block_chance_+%_while_surrounded",
            K::BlockChance,
            M::Inc,
            TM::NONE,
            C::WhileSurrounded,
        ),
        (
            "damage_+%_if_used_warcry_recently",
            K::Damage,
            M::Inc,
            TM::NONE,
            C::UsedWarcryRecently,
        ),
        (
            "attack_damage_+%_if_used_warcry_recently",
            K::Damage,
            M::Inc,
            TM::ATTACK,
            C::UsedWarcryRecently,
        ),
        (
            "melee_damage_+%_if_used_warcry_recently",
            K::Damage,
            M::Inc,
            TM::MELEE,
            C::UsedWarcryRecently,
        ),
        (
            "attack_speed_+%_if_used_warcry_recently",
            K::Speed,
            M::Inc,
            TM::ATTACK,
            C::UsedWarcryRecently,
        ),
        (
            "damage_+%_to_rare_and_unique_enemies",
            K::Damage,
            M::Inc,
            TM::NONE,
            C::EnemyRareOrUnique,
        ),
        (
            "attack_damage_+%_vs_rare_or_unique_enemy",
            K::Damage,
            M::Inc,
            TM::ATTACK,
            C::EnemyRareOrUnique,
        ),
        (
            "ascendancy_assassin_damage_vs_rare_and_unique_enemies_+%_final",
            K::Damage,
            M::More,
            TM::NONE,
            C::EnemyRareOrUnique,
        ),
        (
            "damage_+%_vs_dazed_enemies",
            K::Damage,
            M::Inc,
            TM::NONE,
            C::EnemyDazed,
        ),
    ] {
        reg.register_single(
            id,
            vec![mc(T::Player, key, mode, U::PercentPoints, req, cond)],
        )?;
    }

    Ok(())
}
