//! Family-expanded conversion, support gem, and recovery rules backed by real calc consumers.
//! Zero ad-hoc per-stat branching: families expand deterministically over closed DamageType sets.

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

pub(crate) fn register_conversion_and_support_families(
    reg: &mut BindingRegistry,
) -> Result<(), String> {
    const TYPES: [(&str, D); 5] = [
        ("physical", D::Physical),
        ("fire", D::Fire),
        ("cold", D::Cold),
        ("lightning", D::Lightning),
        ("chaos", D::Chaos),
    ];

    // Closed family: PoE2 two-phase damage conversion (src -> dst).
    // Skill-phase conversions target `SupportedSkill`; non-skill/global conversions target `Player`.
    for (src_name, src_dt) in TYPES {
        for (dst_name, dst_dt) in TYPES {
            if src_dt == dst_dt {
                continue;
            }
            for (target, id) in [
                (
                    T::SupportedSkill,
                    format!("active_skill_base_{src_name}_damage_%_to_convert_to_{dst_name}"),
                ),
                (
                    T::SupportedSkill,
                    format!("active_skill_{src_name}_damage_%_to_convert_to_{dst_name}"),
                ),
                (
                    T::SupportedSkill,
                    format!("skill_{src_name}_damage_%_to_convert_to_{dst_name}"),
                ),
                (
                    T::Player,
                    format!("base_{src_name}_damage_%_to_convert_to_{dst_name}"),
                ),
                (
                    T::Player,
                    format!("non_skill_base_{src_name}_damage_%_to_convert_to_{dst_name}"),
                ),
                (
                    T::Player,
                    format!("non_skill_{src_name}_damage_%_to_convert_to_{dst_name}"),
                ),
            ] {
                reg.register_single(
                    id,
                    vec![EffectOp::ConvertOrGain {
                        target,
                        scope: S::All,
                        from: Some(src_dt),
                        to: dst_dt,
                        pct_slot: 0,
                        is_gain: false,
                        condition: C::Always,
                        per_scenario: None,
                    }],
                )?;
            }
        }
    }

    // Weapon-local physical removal (e.g. elemental weapons with zero physical base)
    reg.register_single(
        "local_weapon_no_physical_damage",
        vec![m(T::SelfItem, K::LocalWeaponNoPhys, M::Flag, U::Flat)],
    )?;

    // Real Stage 6 survival recovery stats (consumed by Survival::life_regen)
    reg.register_single(
        "life_regeneration_rate_per_minute_%",
        vec![m(T::Player, K::LifeRegenPct, M::Base, U::PerMinute)],
    )?;
    reg.register_single(
        "life_regeneration_rate_+%",
        vec![m(T::Player, K::LifeRegen, M::Inc, U::PercentPoints)],
    )?;

    // High-frequency support gem constant_stats backed by real 5-element / speed consumers
    let support_rows: &[(&str, T, K, M, U)] = &[
        (
            "support_attack_skills_elemental_damage_+%_final",
            T::SupportedSkill,
            K::ElemAttackDamage,
            M::More,
            U::PercentPoints,
        ),
        (
            "support_melee_physical_damage_attack_speed_+%_final",
            T::SupportedSkill,
            K::AttackSpeed,
            M::More,
            U::PercentPoints,
        ),
        // Intentionally unmapped (stay honest `Unsupported` in coverage_gate):
        // - `support_close_combat_attack_damage_+%_final_from_distance`: requires enemy distance ramp.
        // - `support_heft_maximum_physical_damage_+%_final`: scales max physical only, not average hit.
        (
            "support_steel_infusion_elemental_damage_+%_final",
            T::SupportedSkill,
            K::ElemDamage,
            M::More,
            U::PercentPoints,
        ),
        (
            "support_mobility_damage_+%_final",
            T::SupportedSkill,
            K::Damage(S::All),
            M::More,
            U::PercentPoints,
        ),
        (
            "support_deceleration_projectile_damage_+%_final",
            T::SupportedSkill,
            K::Damage(S::Projectile),
            M::More,
            U::PercentPoints,
        ),
        (
            "support_spell_cascade_damage_+%_final",
            T::SupportedSkill,
            K::Damage(S::Spell),
            M::More,
            U::PercentPoints,
        ),
        (
            "support_slow_cast_spell_damage_+%_final",
            T::SupportedSkill,
            K::Damage(S::Spell),
            M::More,
            U::PercentPoints,
        ),
        (
            "support_slow_cast_cast_speed_+%_final",
            T::SupportedSkill,
            K::CastSpeed,
            M::More,
            U::PercentPoints,
        ),
        (
            "support_gem_elemental_damage_+%_final",
            T::SupportedSkill,
            K::ElemDamage,
            M::More,
            U::PercentPoints,
        ),
        (
            "support_deliberation_damage_+%_final",
            T::SupportedSkill,
            K::Damage(S::All),
            M::More,
            U::PercentPoints,
        ),
        (
            "archmage_all_damage_%_to_gain_as_lightning_to_grant_to_non_channelling_spells_per_100_max_mana",
            T::Player,
            K::ArchmageGainLightningPer100Mana,
            M::Base,
            U::PercentPoints,
        ),
        (
            "unique_quill_rain_damage_+%_final",
            T::Player,
            K::Damage(S::Attack),
            M::More,
            U::PercentPoints,
        ),
        (
            "support_additional_fissures_damage_+%_final",
            T::SupportedSkill,
            K::Damage(S::All),
            M::More,
            U::PercentPoints,
        ),
        (
            "support_additional_fissures_skill_speed_+%_final",
            T::SupportedSkill,
            K::AttackSpeed,
            M::More,
            U::PercentPoints,
        ),
        (
            "elemental_damage_+%_final",
            T::Player,
            K::ElemDamage,
            M::More,
            U::PercentPoints,
        ),
    ];
    for &(id, target, stat, mode, unit) in support_rows {
        reg.register_single(id, vec![m(target, stat, mode, unit)])?;
    }

    // Multi-element support penalties (e.g. Added Fire/Cold/Lightning Support: -50% other elements more)
    for (id, d1, d2) in [
        (
            "support_cold_and_lightning_damage_+%_final",
            D::Cold,
            D::Lightning,
        ),
        (
            "support_fire_and_lightning_damage_+%_final",
            D::Fire,
            D::Lightning,
        ),
        ("support_cold_and_fire_damage_+%_final", D::Cold, D::Fire),
    ] {
        reg.register_single(
            id,
            vec![
                m(
                    T::SupportedSkill,
                    K::ElementDamage(d1),
                    M::More,
                    U::PercentPoints,
                ),
                m(
                    T::SupportedSkill,
                    K::ElementDamage(d2),
                    M::More,
                    U::PercentPoints,
                ),
            ],
        )?;
    }

    // Conditional high-frequency support & passive stats backed by explicit ScenarioInput conditions
    for (id, target, stat, mode, cond) in [
        (
            "spell_damage_+%_if_have_crit_recently",
            T::Player,
            K::Damage(S::Spell),
            M::Inc,
            C::CritRecently,
        ),
        (
            "attack_damage_+%_when_on_full_life",
            T::Player,
            K::Damage(S::Attack),
            M::Inc,
            C::OnFullLife,
        ),
        (
            "attack_speed_+%_if_have_been_hit_recently",
            T::Player,
            K::AttackSpeed,
            M::Inc,
            C::BeenHitRecently,
        ),
        (
            "damage_+%_while_affected_by_a_herald",
            T::Player,
            K::Damage(S::All),
            M::Inc,
            C::AffectedByHerald,
        ),
        (
            "evasion_rating_+%_while_surrounded",
            T::Player,
            K::Evasion,
            M::Inc,
            C::WhileSurrounded,
        ),
        (
            "armour_+%_while_surrounded",
            T::Player,
            K::Armour,
            M::Inc,
            C::WhileSurrounded,
        ),
        (
            "evasion_rating_+%_if_have_not_been_hit_recently",
            T::Player,
            K::Evasion,
            M::Inc,
            C::NotHitRecently,
        ),
        (
            "evasion_rating_+%_while_moving",
            T::Player,
            K::Evasion,
            M::Inc,
            C::WhileMoving,
        ),
        (
            "attack_damage_+%_while_moving",
            T::Player,
            K::Damage(S::Attack),
            M::Inc,
            C::WhileMoving,
        ),
        (
            "fire_damage_+%_while_affected_by_herald_of_ash",
            T::Player,
            K::ElementDamage(D::Fire),
            M::Inc,
            C::AffectedByHeraldAsh,
        ),
        (
            "cold_damage_+%_while_affected_by_herald_of_ice",
            T::Player,
            K::ElementDamage(D::Cold),
            M::Inc,
            C::AffectedByHeraldIce,
        ),
        (
            "lightning_damage_+%_while_affected_by_herald_of_thunder",
            T::Player,
            K::ElementDamage(D::Lightning),
            M::Inc,
            C::AffectedByHeraldThunder,
        ),
    ] {
        reg.register_single(
            id,
            vec![EffectOp::Mod {
                target,
                stat,
                mode,
                unit: U::PercentPoints,
                expr: ValueExpr::Slot(0),
                condition: cond,
            }],
        )?;
    }

    // All-element gain-as-extra (e.g. `Gain 5% of Damage as Extra Damage of all Elements`)
    reg.register_single(
        "non_skill_base_all_damage_%_to_gain_as_cold_fire_lightning",
        vec![
            EffectOp::ConvertOrGain {
                target: T::Player,
                scope: S::All,
                from: None,
                to: D::Fire,
                pct_slot: 0,
                is_gain: true,
                condition: C::Always,
                per_scenario: None,
            },
            EffectOp::ConvertOrGain {
                target: T::Player,
                scope: S::All,
                from: None,
                to: D::Cold,
                pct_slot: 0,
                is_gain: true,
                condition: C::Always,
                per_scenario: None,
            },
            EffectOp::ConvertOrGain {
                target: T::Player,
                scope: S::All,
                from: None,
                to: D::Lightning,
                pct_slot: 0,
                is_gain: true,
                condition: C::Always,
                per_scenario: None,
            },
        ],
    )?;

    // Damage per enemy elemental ailment (backed by ScenarioVar::EnemyElementalAilments)
    reg.register_single(
        "damage_+%_per_enemy_elemental_ailment",
        vec![EffectOp::Mod {
            target: T::Player,
            stat: K::Damage(S::All),
            mode: M::Inc,
            unit: U::PercentPoints,
            expr: ValueExpr::PerScenario {
                slot: 0,
                var: crate::rules::ScenarioVar::EnemyElementalAilments,
                divisor: 1.0,
                cap: None,
            },
            condition: C::Always,
        }],
    )?;
    reg.register_single(
        "eviscerate_attack_speed_+%_final_while_flickering",
        vec![m(T::Player, K::AttackSpeed, M::More, U::PercentPoints)],
    )?;
    reg.register_single(
        "active_skill_damage_+%_final_while_dual_wielding",
        vec![EffectOp::Mod {
            target: T::Player,
            stat: K::Damage(S::All),
            mode: M::More,
            unit: U::PercentPoints,
            expr: ValueExpr::Slot(0),
            condition: C::DualWielding,
        }],
    )?;
    reg.register_single(
        "active_skill_attack_speed_+%_final_while_dual_wielding",
        vec![EffectOp::Mod {
            target: T::Player,
            stat: K::AttackSpeed,
            mode: M::More,
            unit: U::PercentPoints,
            expr: ValueExpr::Slot(0),
            condition: C::DualWielding,
        }],
    )?;
    reg.register_single(
        "all_damage_gained_as_cold_instead",
        vec![m(T::Player, K::GainAllAsColdInstead, M::Flag, U::Flat)],
    )?;

    for (id, stat, mode, condition) in [
        (
            "support_executioner_damage_+%_final_while_on_low_life",
            K::Damage(S::All),
            M::More,
            C::OnLowLife,
        ),
        (
            "support_rageforged_enraged_damage_+%_final",
            K::Damage(S::All),
            M::More,
            C::HasRage,
        ),
        (
            "support_spell_damage_+%_final_while_above_90%_maximum_mana",
            K::Damage(S::Spell),
            M::More,
            C::Above90PctMana,
        ),
        (
            "support_rigwald_attack_speed_+%_in_weapon_set_one",
            K::AttackSpeed,
            M::Inc,
            C::WeaponSetOne,
        ),
        (
            "support_rigwald_damage_+%_final_in_weapon_set_one",
            K::Damage(S::All),
            M::More,
            C::WeaponSetOne,
        ),
        (
            "support_rigwald_attack_speed_+%_in_weapon_set_two",
            K::AttackSpeed,
            M::Inc,
            C::WeaponSetTwo,
        ),
        (
            "support_rigwald_damage_+%_final_in_weapon_set_two",
            K::Damage(S::All),
            M::More,
            C::WeaponSetTwo,
        ),
    ] {
        reg.register_single(
            id,
            vec![EffectOp::Mod {
                target: T::SupportedSkill,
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
