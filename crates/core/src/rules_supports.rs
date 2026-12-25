//! Family-expanded conversion, support gem, and conditional rules using orthogonal `ModKey + TagMask + ModTag`.

use crate::rules::{
    AggMode as M, BindingRegistry, ConditionKey as C, EffectOp, FlagId as F, ModKey as K,
    ModTag as Tag, ScenarioVar as V, StatRef as SR, TagMask as TM, TargetSel as T, UnitKind as U,
};
use crate::rules_items::{m, mc, mflag, mt};
use crate::types::DamageType as D;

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
                        req: TM::NONE,
                        exc: TM::NONE,
                        from: Some(src_dt),
                        to: dst_dt,
                        pct_slot: 0,
                        is_gain: false,
                        tags: vec![],
                    }],
                )?;
            }
        }
    }

    reg.register_single(
        "local_weapon_no_physical_damage",
        vec![mflag(T::SelfItem, F::LocalWeaponNoPhys, TM::NONE, vec![])],
    )?;
    reg.register_single(
        "life_regeneration_rate_per_minute_%",
        vec![m(
            T::Player,
            K::LifeRegenPct,
            M::Base,
            U::PerMinute,
            TM::NONE,
        )],
    )?;
    reg.register_single(
        "life_regeneration_rate_+%",
        vec![m(
            T::Player,
            K::LifeRegen,
            M::Inc,
            U::PercentPoints,
            TM::NONE,
        )],
    )?;

    // Archmage expressed purely via orthogonal ConvertOrGain + PerStat(MaxMana, 100) + exc: CHANNEL!
    reg.register_single(
        "archmage_all_damage_%_to_gain_as_lightning_to_grant_to_non_channelling_spells_per_100_max_mana",
        vec![EffectOp::ConvertOrGain {
            target: T::Player,
            req: TM::SPELL,
            exc: TM::CHANNEL,
            from: None,
            to: D::Lightning,
            pct_slot: 0,
            is_gain: true,
            tags: vec![Tag::PerStat {
                stat: SR::MaxMana,
                div: 100.0,
                cap: None,
            }],
        }],
    )?;

    #[rustfmt::skip]
    let support_rows: &[(&str, T, K, M, U, TM)] = &[
        ("support_attack_skills_elemental_damage_+%_final", T::SupportedSkill, K::Damage, M::More, U::PercentPoints, TM::ATTACK | TM::ELEM),
        ("support_melee_physical_damage_attack_speed_+%_final", T::SupportedSkill, K::Speed, M::More, U::PercentPoints, TM::ATTACK),
        ("support_steel_infusion_elemental_damage_+%_final", T::SupportedSkill, K::Damage, M::More, U::PercentPoints, TM::ELEM),
        ("support_mobility_damage_+%_final", T::SupportedSkill, K::Damage, M::More, U::PercentPoints, TM::NONE),
        ("support_deceleration_projectile_damage_+%_final", T::SupportedSkill, K::Damage, M::More, U::PercentPoints, TM::PROJECTILE),
        ("support_spell_cascade_damage_+%_final", T::SupportedSkill, K::Damage, M::More, U::PercentPoints, TM::SPELL),
        ("support_slow_cast_spell_damage_+%_final", T::SupportedSkill, K::Damage, M::More, U::PercentPoints, TM::SPELL),
        ("support_slow_cast_cast_speed_+%_final", T::SupportedSkill, K::Speed, M::More, U::PercentPoints, TM::SPELL),
        ("support_gem_elemental_damage_+%_final", T::SupportedSkill, K::Damage, M::More, U::PercentPoints, TM::ELEM),
        ("support_deliberation_damage_+%_final", T::SupportedSkill, K::Damage, M::More, U::PercentPoints, TM::NONE),
        ("unique_quill_rain_damage_+%_final", T::Player, K::Damage, M::More, U::PercentPoints, TM::ATTACK),
        ("support_additional_fissures_damage_+%_final", T::SupportedSkill, K::Damage, M::More, U::PercentPoints, TM::NONE),
        ("support_additional_fissures_skill_speed_+%_final", T::SupportedSkill, K::Speed, M::More, U::PercentPoints, TM::ATTACK),
        ("elemental_damage_+%_final", T::Player, K::Damage, M::More, U::PercentPoints, TM::ELEM),
        ("eviscerate_attack_speed_+%_final_while_flickering", T::Player, K::Speed, M::More, U::PercentPoints, TM::ATTACK),
        // Exact `[min, max]` Heft binding: scales ONLY maximum physical damage, never minimum!
        ("support_heft_maximum_physical_damage_+%_final", T::SupportedSkill, K::DamageMax, M::More, U::PercentPoints, TM::PHYS),
    ];
    for &(id, target, key, mode, unit, req) in support_rows {
        reg.register_single(id, vec![m(target, key, mode, unit, req)])?;
    }

    // Defy II: exact Lucky attack damage while surrounded (`(min + 2*max)/3` via `[min, max]`!)
    reg.register_single(
        "attack_damage_is_lucky_if_surrounded",
        vec![mflag(
            T::SupportedSkill,
            F::LuckyDamage,
            TM::ATTACK,
            vec![Tag::Cond(C::WhileSurrounded, false)],
        )],
    )?;

    // Multi-element support penalties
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
                    K::Damage,
                    M::More,
                    U::PercentPoints,
                    TM::element_req(d1),
                ),
                m(
                    T::SupportedSkill,
                    K::Damage,
                    M::More,
                    U::PercentPoints,
                    TM::element_req(d2),
                ),
            ],
        )?;
    }

    #[rustfmt::skip]
    let cond_rows: &[(&str, T, K, M, TM, C)] = &[
        ("spell_damage_+%_if_have_crit_recently", T::Player, K::Damage, M::Inc, TM::SPELL, C::CritRecently),
        ("attack_damage_+%_when_on_full_life", T::Player, K::Damage, M::Inc, TM::ATTACK, C::OnFullLife),
        ("attack_speed_+%_if_have_been_hit_recently", T::Player, K::Speed, M::Inc, TM::ATTACK, C::BeenHitRecently),
        ("damage_+%_while_affected_by_a_herald", T::Player, K::Damage, M::Inc, TM::NONE, C::AffectedByHerald),
        ("evasion_rating_+%_while_surrounded", T::Player, K::Evasion, M::Inc, TM::NONE, C::WhileSurrounded),
        ("armour_+%_while_surrounded", T::Player, K::Armour, M::Inc, TM::NONE, C::WhileSurrounded),
        ("evasion_rating_+%_if_have_not_been_hit_recently", T::Player, K::Evasion, M::Inc, TM::NONE, C::NotHitRecently),
        ("evasion_rating_+%_while_moving", T::Player, K::Evasion, M::Inc, TM::NONE, C::WhileMoving),
        ("attack_damage_+%_while_moving", T::Player, K::Damage, M::Inc, TM::ATTACK, C::WhileMoving),
        ("fire_damage_+%_while_affected_by_herald_of_ash", T::Player, K::Damage, M::Inc, TM::FIRE, C::AffectedByHeraldAsh),
        ("cold_damage_+%_while_affected_by_herald_of_ice", T::Player, K::Damage, M::Inc, TM::COLD, C::AffectedByHeraldIce),
        ("lightning_damage_+%_while_affected_by_herald_of_thunder", T::Player, K::Damage, M::Inc, TM::LIGHTNING, C::AffectedByHeraldThunder),
        ("active_skill_damage_+%_final_while_dual_wielding", T::Player, K::Damage, M::More, TM::NONE, C::DualWielding),
        ("active_skill_attack_speed_+%_final_while_dual_wielding", T::Player, K::Speed, M::More, TM::ATTACK, C::DualWielding),
        ("support_executioner_damage_+%_final_while_on_low_life", T::SupportedSkill, K::Damage, M::More, TM::NONE, C::OnLowLife),
        ("support_executioner_damage_vs_enemies_on_low_life_+%_final", T::SupportedSkill, K::Damage, M::More, TM::NONE, C::EnemyLowLife),
        ("support_voranas_siege_hit_damage_+%_final_vs_isolated_enemies", T::SupportedSkill, K::Damage, M::More, TM::NONE, C::EnemyIsolated),
        ("support_momnetum_damage_+%_final_with_momentum", T::SupportedSkill, K::Damage, M::More, TM::NONE, C::HaveMomentum),
        ("support_rageforged_enraged_damage_+%_final", T::SupportedSkill, K::Damage, M::More, TM::NONE, C::HasRage),
        ("support_spell_damage_+%_final_while_above_90%_maximum_mana", T::SupportedSkill, K::Damage, M::More, TM::SPELL, C::Above90PctMana),
        ("support_rigwald_attack_speed_+%_in_weapon_set_one", T::SupportedSkill, K::Speed, M::Inc, TM::ATTACK, C::WeaponSetOne),
        ("support_rigwald_damage_+%_final_in_weapon_set_one", T::SupportedSkill, K::Damage, M::More, TM::NONE, C::WeaponSetOne),
        ("support_rigwald_attack_speed_+%_in_weapon_set_two", T::SupportedSkill, K::Speed, M::Inc, TM::ATTACK, C::WeaponSetTwo),
        ("support_rigwald_damage_+%_final_in_weapon_set_two", T::SupportedSkill, K::Damage, M::More, TM::NONE, C::WeaponSetTwo),
    ];
    for &(id, target, key, mode, req, cond) in cond_rows {
        reg.register_single(id, vec![mc(target, key, mode, U::PercentPoints, req, cond)])?;
    }

    reg.register_single(
        "non_skill_base_all_damage_%_to_gain_as_cold_fire_lightning",
        vec![D::Fire, D::Cold, D::Lightning]
            .into_iter()
            .map(|to| EffectOp::ConvertOrGain {
                target: T::Player,
                req: TM::NONE,
                exc: TM::NONE,
                from: None,
                to,
                pct_slot: 0,
                is_gain: true,
                tags: vec![],
            })
            .collect(),
    )?;

    reg.register_single(
        "support_ice_bite_buff_grant_%_added_cold_attack_damage",
        vec![EffectOp::ConvertOrGain {
            target: T::SupportedSkill,
            req: TM::ATTACK,
            exc: TM::NONE,
            from: None,
            to: D::Cold,
            pct_slot: 0,
            is_gain: true,
            tags: vec![Tag::Cond(C::HasIceBite, false)],
        }],
    )?;
    for (id, req) in [
        ("hits_ignore_enemy_fire_resistance", TM::FIRE),
        ("hits_ignore_enemy_cold_resistance", TM::COLD),
        ("hits_ignore_enemy_lightning_resistance", TM::LIGHTNING),
        ("hits_ignore_enemy_chaos_resistance", TM::CHAOS),
        ("hits_ignore_enemy_elemental_resistances", TM::ELEM),
    ] {
        reg.register_single(id, vec![mflag(T::Player, F::IgnoreEnemyRes, req, vec![])])?;
    }
    reg.register_single(
        "empowered_skills_treat_enemy_resistances_as_negated_on_elemental_damage_hit_%_chance",
        vec![mflag(
            T::SupportedSkill,
            F::InvertEnemyRes,
            TM::ELEM,
            vec![],
        )],
    )?;
    reg.register_single(
        "support_close_combat_attack_damage_+%_final_from_distance",
        vec![mt(
            T::SupportedSkill,
            K::Damage,
            M::More,
            U::PercentPoints,
            TM::ATTACK,
            vec![Tag::DistanceRamp {
                near: 10.0,
                far: 35.0,
                near_mult: 1.0,
                far_mult: 0.0,
            }],
        )],
    )?;
    reg.register_single(
        "deadeye_projectile_damage_+%_final_max_as_distance_travelled_increases",
        vec![mt(
            T::Player,
            K::Damage,
            M::More,
            U::PercentPoints,
            TM::PROJECTILE,
            vec![Tag::DistanceRamp {
                near: 35.0,
                far: 70.0,
                near_mult: 0.0,
                far_mult: 1.0,
            }],
        )],
    )?;
    reg.register_single(
        "support_brutality_physical_damage_+%_final",
        vec![m(
            T::SupportedSkill,
            K::Damage,
            M::More,
            U::PercentPoints,
            TM::PHYS,
        )],
    )?;
    reg.register_single(
        "shield_wall_damage_+%_final_when_slammed",
        vec![m(
            T::SupportedSkill,
            K::Damage,
            M::More,
            U::PercentPoints,
            TM::NONE,
        )],
    )?;
    reg.register_single(
        "frozen_monsters_take_increased_damage",
        vec![mc(
            T::Enemy,
            K::EnemyDamageTaken,
            M::Inc,
            U::PercentPoints,
            TM::NONE,
            C::EnemyFrozen,
        )],
    )?;
    reg.register_single(
        "non_skill_base_all_damage_%_to_gain_as_random_element_per_socketed_rune",
        vec![D::Fire, D::Cold, D::Lightning]
            .into_iter()
            .map(|to| EffectOp::ConvertOrGain {
                target: T::Player,
                req: TM::NONE,
                exc: TM::NONE,
                from: None,
                to,
                pct_slot: 0,
                is_gain: true,
                tags: vec![Tag::PerVar {
                    var: V::SocketedRunes,
                    div: 3.0,
                    cap: None,
                }],
            })
            .collect(),
    )?;

    reg.register_single(
        "damage_+%_per_enemy_elemental_ailment",
        vec![mt(
            T::Player,
            K::Damage,
            M::Inc,
            U::PercentPoints,
            TM::NONE,
            vec![Tag::PerVar {
                var: V::EnemyElementalAilments,
                div: 1.0,
                cap: None,
            }],
        )],
    )?;
    reg.register_single(
        "all_damage_gained_as_cold_instead",
        vec![mflag(T::Player, F::GainAllAsColdInstead, TM::NONE, vec![])],
    )
}
