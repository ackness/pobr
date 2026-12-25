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
    ];
    for &(id, target, stat, mode, unit) in support_rows {
        reg.register_single(id, vec![m(target, stat, mode, unit)])?;
    }

    // Multi-element support penalty (e.g. Added Fire Support: -50% cold & lightning more)
    reg.register_single(
        "support_cold_and_lightning_damage_+%_final",
        vec![
            m(
                T::SupportedSkill,
                K::ElementDamage(D::Cold),
                M::More,
                U::PercentPoints,
            ),
            m(
                T::SupportedSkill,
                K::ElementDamage(D::Lightning),
                M::More,
                U::PercentPoints,
            ),
        ],
    )?;

    Ok(())
}
