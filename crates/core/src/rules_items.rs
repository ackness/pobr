//! Finite family-expanded and exact semantic bindings using orthogonal `ModKey + TagMask + ModTag`.
//! Zero regexes, zero control flow in rule tables; families expand deterministically over closed sets.

use crate::rules::{
    AggMode as M, BindingRegistry, ConditionKey as C, EffectOp, FlagId as F, ModKey as K,
    ModTag as Tag, PluginId, ScenarioVar as V, StageId, StatRef as SR, TagMask as TM,
    TargetSel as T, UnitKind as U, ValueExpr,
};
use crate::types::DamageType as D;

pub(crate) fn m(target: T, key: K, mode: M, unit: U, req: TM) -> EffectOp {
    EffectOp::Mod {
        target,
        key,
        mode,
        unit,
        req,
        exc: TM::NONE,
        expr: ValueExpr::Slot(0),
        tags: Vec::new(),
    }
}

pub(crate) fn mt(target: T, key: K, mode: M, unit: U, req: TM, tags: Vec<Tag>) -> EffectOp {
    EffectOp::Mod {
        target,
        key,
        mode,
        unit,
        req,
        exc: TM::NONE,
        expr: ValueExpr::Slot(0),
        tags,
    }
}

pub(crate) fn mc(target: T, key: K, mode: M, unit: U, req: TM, cond: C) -> EffectOp {
    mt(target, key, mode, unit, req, vec![Tag::Cond(cond, false)])
}

pub(crate) fn mflag(target: T, flag: F, req: TM, tags: Vec<Tag>) -> EffectOp {
    mt(target, K::Flag(flag), M::Flag, U::Flat, req, tags)
}

pub(crate) fn reg_all(
    reg: &mut BindingRegistry,
    target: T,
    rows: &[(&str, K, M, U, TM)],
) -> Result<(), String> {
    for &(id, key, mode, unit, req) in rows {
        reg.register_single(id, vec![m(target, key, mode, unit, req)])?;
    }
    Ok(())
}

/// Builds the compile-time checked default binding registry.
pub fn build_default_registry() -> Result<BindingRegistry, String> {
    let mut reg = BindingRegistry::new();
    register_damage_range_families(&mut reg)?;
    register_element_families(&mut reg)?;
    register_attribute_pool_and_defence(&mut reg)?;
    register_local_item_stats(&mut reg)?;
    register_offence_and_skill_stats(&mut reg)?;
    register_recovery_and_utility_stats(&mut reg)?;
    register_minion_and_ally_stats(&mut reg)?;
    register_conditional_and_scaling_stats(&mut reg)?;
    register_stage1_skill_stress_bindings(&mut reg)?;
    register_audited_no_combat_stats(&mut reg)?;
    crate::rules_passives::register_passive_and_defence_rules(&mut reg)?;
    crate::rules_supports::register_conversion_and_support_families(&mut reg)?;
    Ok(reg)
}

fn reg_pair(
    reg: &mut BindingRegistry,
    ids: (impl Into<String>, impl Into<String>),
    target: T,
    req: TM,
    element: D,
    tags: Vec<Tag>,
) -> Result<(), String> {
    reg.register_multi(
        vec![ids.0.into(), ids.1.into()],
        vec![EffectOp::AddDamageRange {
            target,
            req,
            exc: TM::NONE,
            element,
            min_slot: 0,
            max_slot: 1,
            tags,
        }],
    )
}

fn reg_conv(
    reg: &mut BindingRegistry,
    id: impl Into<String>,
    req: TM,
    from_to: (Option<D>, D),
    is_gain: bool,
    tags: Vec<Tag>,
) -> Result<(), String> {
    reg.register_single(
        id,
        vec![EffectOp::ConvertOrGain {
            target: T::Player,
            req,
            exc: TM::NONE,
            from: from_to.0,
            to: from_to.1,
            pct_slot: 0,
            is_gain,
            tags,
        }],
    )
}

fn register_damage_range_families(reg: &mut BindingRegistry) -> Result<(), String> {
    const ELEMS: [(&str, D); 5] = [
        ("physical", D::Physical),
        ("fire", D::Fire),
        ("cold", D::Cold),
        ("lightning", D::Lightning),
        ("chaos", D::Chaos),
    ];
    for (e, dt) in ELEMS {
        reg_pair(
            reg,
            (
                format!("local_minimum_added_{e}_damage"),
                format!("local_maximum_added_{e}_damage"),
            ),
            T::SelfItem,
            TM::ATTACK,
            dt,
            vec![],
        )?;
        reg_pair(
            reg,
            (
                format!("attack_minimum_added_{e}_damage"),
                format!("attack_maximum_added_{e}_damage"),
            ),
            T::Player,
            TM::ATTACK,
            dt,
            vec![],
        )?;
        reg_pair(
            reg,
            (
                format!("allies_in_presence_attack_minimum_added_{e}_damage"),
                format!("allies_in_presence_attack_maximum_added_{e}_damage"),
            ),
            T::AlliesInPresence,
            TM::ATTACK,
            dt,
            vec![],
        )?;
        if dt != D::Physical && dt != D::Chaos {
            reg_pair(
                reg,
                (
                    format!("spell_minimum_added_{e}_damage"),
                    format!("spell_maximum_added_{e}_damage"),
                ),
                T::Player,
                TM::SPELL,
                dt,
                vec![],
            )?;
        }
    }
    reg_pair(
        reg,
        (
            "thorns_minimum_base_physical_damage",
            "thorns_maximum_base_physical_damage",
        ),
        T::Player,
        TM::THORNS,
        D::Physical,
        vec![],
    )?;
    reg_pair(
        reg,
        (
            "minimum_added_cold_damage_per_frenzy_charge",
            "maximum_added_cold_damage_per_frenzy_charge",
        ),
        T::Player,
        TM::NONE,
        D::Cold,
        vec![Tag::PerVar {
            var: V::FrenzyCharges,
            div: 1.0,
            cap: None,
        }],
    )?;
    reg_pair(
        reg,
        (
            "minimum_added_fire_damage_if_blocked_recently",
            "maximum_added_fire_damage_if_blocked_recently",
        ),
        T::Player,
        TM::NONE,
        D::Fire,
        vec![Tag::Cond(C::BlockedRecently, false)],
    )?;
    reg_pair(
        reg,
        (
            "local_display_socketed_gems_minimum_added_fire_damage",
            "local_display_socketed_gems_maximum_added_fire_damage",
        ),
        T::SelfItem,
        TM::NONE,
        D::Fire,
        vec![],
    )
}

fn register_element_families(reg: &mut BindingRegistry) -> Result<(), String> {
    const ALL5: [(&str, D); 5] = [
        ("physical", D::Physical),
        ("fire", D::Fire),
        ("cold", D::Cold),
        ("lightning", D::Lightning),
        ("chaos", D::Chaos),
    ];
    const NON_PHYS: [(&str, D); 4] = [
        ("fire", D::Fire),
        ("cold", D::Cold),
        ("lightning", D::Lightning),
        ("chaos", D::Chaos),
    ];
    const ELEM3: [(&str, D); 3] = [
        ("fire", D::Fire),
        ("cold", D::Cold),
        ("lightning", D::Lightning),
    ];

    for (e, dt) in NON_PHYS {
        let er = TM::element_req(dt);
        reg.register_single(
            format!("{e}_damage_+%"),
            vec![m(T::Player, K::Damage, M::Inc, U::PercentPoints, er)],
        )?;
        reg.register_single(
            format!("base_{e}_damage_resistance_%"),
            vec![m(T::Player, K::Resist, M::Base, U::PercentPoints, er)],
        )?;
        reg.register_single(
            format!("base_maximum_{e}_damage_resistance_%"),
            vec![m(T::Player, K::MaxResist, M::Base, U::PercentPoints, er)],
        )?;
        reg_conv(
            reg,
            format!("non_skill_base_all_damage_%_to_gain_as_{e}"),
            TM::NONE,
            (None, dt),
            true,
            vec![],
        )?;
        reg_conv(
            reg,
            format!("non_skill_base_all_damage_%_to_gain_as_{e}_with_spells"),
            TM::SPELL,
            (None, dt),
            true,
            vec![],
        )?;
        reg_conv(
            reg,
            format!("non_skill_base_all_damage_%_to_gain_as_{e}_while_missing_ward"),
            TM::NONE,
            (None, dt),
            true,
            vec![Tag::Cond(C::WhileMissingWard, false)],
        )?;
    }
    for (e, dt) in ALL5 {
        let er = TM::element_req(dt);
        reg.register_single(
            format!("{e}_spell_skill_gem_level_+"),
            vec![m(T::Player, K::Unmodeled, M::Base, U::Flat, TM::SPELL | er)],
        )?;
        if dt != D::Chaos {
            reg_conv(
                reg,
                format!("non_skill_base_all_damage_%_to_gain_as_{e}_with_attacks"),
                TM::ATTACK,
                (None, dt),
                true,
                vec![],
            )?;
        }
        if dt != D::Lightning {
            reg.register_single(
                format!("{e}_dot_multiplier_+"),
                vec![m(T::Player, K::Unmodeled, M::Base, U::PercentPoints, er)],
            )?;
        }
    }
    for (e, dt) in ELEM3 {
        let er = TM::element_req(dt);
        reg.register_single(
            format!("base_reduce_enemy_{e}_resistance_%"),
            vec![m(T::Player, K::Penetration, M::Base, U::PercentPoints, er)],
        )?;
        reg.register_single(
            format!("{e}_and_chaos_damage_resistance_%"),
            vec![
                m(T::Player, K::Resist, M::Base, U::PercentPoints, er),
                m(T::Player, K::Resist, M::Base, U::PercentPoints, TM::CHAOS),
            ],
        )?;
        reg.register_single(
            format!("{e}_damage_taken_goes_to_life_over_4_seconds_%"),
            vec![m(T::Player, K::LifeRecoup, M::Base, U::PercentPoints, er)],
        )?;
        reg.register_single(
            format!("physical_damage_taken_%_as_{e}"),
            vec![m(T::Player, K::PhysTakenAs, M::Base, U::PercentPoints, er)],
        )?;
    }
    reg.register_single(
        "physical_damage_from_hits_%_taken_as_random_element",
        vec![
            EffectOp::Mod {
                target: T::Player,
                key: K::PhysTakenAs,
                mode: M::Base,
                unit: U::PercentPoints,
                req: TM::FIRE,
                exc: TM::NONE,
                expr: ValueExpr::Scale {
                    slot: 0,
                    factor: 1.0 / 3.0,
                },
                tags: vec![],
            },
            EffectOp::Mod {
                target: T::Player,
                key: K::PhysTakenAs,
                mode: M::Base,
                unit: U::PercentPoints,
                req: TM::COLD,
                exc: TM::NONE,
                expr: ValueExpr::Scale {
                    slot: 0,
                    factor: 1.0 / 3.0,
                },
                tags: vec![],
            },
            EffectOp::Mod {
                target: T::Player,
                key: K::PhysTakenAs,
                mode: M::Base,
                unit: U::PercentPoints,
                req: TM::LIGHTNING,
                exc: TM::NONE,
                expr: ValueExpr::Scale {
                    slot: 0,
                    factor: 1.0 / 3.0,
                },
                tags: vec![],
            },
        ],
    )?;
    reg.register_single(
        "physical_damage_taken_%_as_chaos",
        vec![m(
            T::Player,
            K::PhysTakenAs,
            M::Base,
            U::PercentPoints,
            TM::CHAOS,
        )],
    )?;
    reg_conv(
        reg,
        "non_skill_base_all_damage_%_to_gain_as_physical",
        TM::NONE,
        (None, D::Physical),
        true,
        vec![],
    )?;
    reg.register_single(
        "non_skill_base_elemental_damage_%_to_gain_as_cold",
        [D::Fire, D::Cold, D::Lightning]
            .into_iter()
            .map(|src| EffectOp::ConvertOrGain {
                target: T::Player,
                req: TM::NONE,
                exc: TM::NONE,
                from: Some(src),
                to: D::Cold,
                pct_slot: 0,
                is_gain: true,
                tags: vec![],
            })
            .collect(),
    )?;
    reg_conv(
        reg,
        "non_skill_base_physical_damage_%_to_gain_as_fire",
        TM::NONE,
        (Some(D::Physical), D::Fire),
        true,
        vec![],
    )?;
    reg_conv(
        reg,
        "non_skill_base_physical_damage_%_to_gain_as_cold",
        TM::NONE,
        (Some(D::Physical), D::Cold),
        true,
        vec![],
    )?;
    reg_conv(
        reg,
        "non_skill_base_physical_damage_%_to_gain_as_chaos",
        TM::NONE,
        (Some(D::Physical), D::Chaos),
        true,
        vec![],
    )?;
    reg_conv(
        reg,
        "non_skill_base_physical_damage_%_to_gain_as_cold_vs_dazed_enemies",
        TM::NONE,
        (Some(D::Physical), D::Cold),
        true,
        vec![Tag::Cond(C::EnemyDazed, false)],
    )?;
    reg_conv(
        reg,
        "non_skill_lightning_damage_%_to_convert_to_chaos_with_attacks",
        TM::ATTACK,
        (Some(D::Lightning), D::Chaos),
        false,
        vec![],
    )?;
    reg_conv(
        reg,
        "non_skill_physical_damage_%_to_gain_as_fire_per_rage",
        TM::NONE,
        (Some(D::Physical), D::Fire),
        true,
        vec![Tag::PerVar {
            var: V::Rage,
            div: 1.0,
            cap: None,
        }],
    )
}

#[rustfmt::skip]
fn register_attribute_pool_and_defence(reg: &mut BindingRegistry) -> Result<(), String> {
    reg_all(reg, T::Player, &[
        ("base_maximum_life", K::Life, M::Base, U::Flat, TM::NONE),
        ("maximum_life_+%", K::Life, M::Inc, U::PercentPoints, TM::NONE),
        ("base_maximum_mana", K::Mana, M::Base, U::Flat, TM::NONE),
        ("maximum_mana_+%", K::Mana, M::Inc, U::PercentPoints, TM::NONE),
        ("base_maximum_energy_shield", K::EnergyShield, M::Base, U::Flat, TM::NONE),
        ("maximum_energy_shield_+%", K::EnergyShield, M::Inc, U::PercentPoints, TM::NONE),
        ("base_maximum_ward", K::Ward, M::Base, U::Flat, TM::NONE),
        ("maximum_ward_+%", K::Ward, M::Inc, U::PercentPoints, TM::NONE),
        ("local_ward", K::Ward, M::Base, U::Flat, TM::NONE),
        ("base_spirit_from_equipment", K::Spirit, M::Base, U::Flat, TM::NONE),
        ("base_spirit", K::Spirit, M::Base, U::Flat, TM::NONE),
        ("spirit_+%", K::Spirit, M::Inc, U::PercentPoints, TM::NONE),
        ("maximum_rage", K::MaxRage, M::Base, U::Flat, TM::NONE),
        ("maximum_darkness", K::Ward, M::Base, U::Flat, TM::NONE),
        ("additional_strength", K::Strength, M::Base, U::Flat, TM::NONE),
        ("additional_dexterity", K::Dexterity, M::Base, U::Flat, TM::NONE),
        ("additional_intelligence", K::Intelligence, M::Base, U::Flat, TM::NONE),
        ("additional_all_attributes", K::AllAttributes, M::Base, U::Flat, TM::NONE),
        ("base_all_attributes", K::AllAttributes, M::Base, U::Flat, TM::NONE),
        ("strength_+%", K::Strength, M::Inc, U::PercentPoints, TM::NONE),
        ("dexterity_+%", K::Dexterity, M::Inc, U::PercentPoints, TM::NONE),
        ("intelligence_+%", K::Intelligence, M::Inc, U::PercentPoints, TM::NONE),
        ("base_physical_damage_reduction_rating", K::Armour, M::Base, U::Flat, TM::NONE),
        ("physical_damage_reduction_rating_+%", K::Armour, M::Inc, U::PercentPoints, TM::NONE),
        ("base_evasion_rating", K::Evasion, M::Base, U::Flat, TM::NONE),
        ("evasion_rating_+%", K::Evasion, M::Inc, U::PercentPoints, TM::NONE),
        ("base_resist_all_elements_%", K::Resist, M::Base, U::PercentPoints, TM::ELEM),
        ("additional_maximum_all_elemental_resistances_%", K::MaxResist, M::Base, U::PercentPoints, TM::ELEM),
        ("base_additional_physical_damage_reduction_%", K::PhysDamageReduction, M::Base, U::PercentPoints, TM::NONE),
        ("armour_%_applies_to_fire_cold_lightning_damage", K::ArmourAppliesToElem, M::Base, U::PercentPoints, TM::ELEM),
        ("base_deflection_rating_%_of_evasion_rating", K::DeflectionFromEvasion, M::Base, U::PercentPoints, TM::NONE),
        ("base_damage_%_deflected", K::DeflectedDamagePct, M::Base, U::PercentPoints, TM::NONE),
        ("additional_block_%", K::BlockChance, M::Base, U::PercentPoints, TM::NONE),
        ("additional_block_chance_against_projectiles_%", K::BlockChance, M::Base, U::PercentPoints, TM::PROJECTILE),
        ("damage_taken_goes_to_mana_%", K::ManaRecoup, M::Base, U::PercentPoints, TM::NONE),
        ("base_damage_removed_from_mana_before_life_%", K::ManaBeforeLife, M::Base, U::PercentPoints, TM::NONE),
        ("damage_taken_goes_to_life_over_4_seconds_%", K::LifeRecoup, M::Base, U::PercentPoints, TM::PHYS),
        ("damage_taken_goes_to_life_mana_es_over_4_seconds_%", K::LifeRecoup, M::Base, U::PercentPoints, TM::NONE),
        ("deflected_hit_damage_taken_%_recouped_as_life", K::LifeRecoup, M::Base, U::PercentPoints, TM::PHYS),
        ("base_self_critical_strike_multiplier_-%", K::CritDamageReduction, M::Base, U::PercentPoints, TM::NONE),
        ("defend_with_%_armour_against_critical_strikes", K::CritDamageReduction, M::Base, U::PercentPoints, TM::NONE),
        ("stun_threshold_+", K::StunThreshold, M::Base, U::Flat, TM::NONE),
        ("stun_threshold_+%", K::StunThreshold, M::Inc, U::PercentPoints, TM::NONE),
        ("ailment_threshold_+", K::AilmentThreshold, M::Base, U::Flat, TM::NONE),
        ("ailment_threshold_+%", K::AilmentThreshold, M::Inc, U::PercentPoints, TM::NONE),
        ("avoid_all_elemental_status_%", K::AilmentThreshold, M::Base, U::PercentPoints, TM::AILMENT),
        ("base_avoid_stun_%", K::StunThreshold, M::Base, U::PercentPoints, TM::NONE),
        ("chaos_damage_taken_over_time_+%", K::DamageTaken, M::Inc, U::PercentPoints, TM::CHAOS),
        ("curse_effect_on_self_+%", K::CurseEffectOnSelf, M::Inc, U::PercentPoints, TM::NONE),
        ("base_enemy_critical_strike_chance_+%_against_self", K::CritDamageReduction, M::Base, U::PercentPoints, TM::NONE),
        ("enemies_in_presence_are_blinded", K::BlindEffect, M::Base, U::Flat, TM::BLIND),
        ("life_lost_%_per_minute_nonlethal", K::LifeRegenPct, M::Base, U::NegatedPercent, TM::NONE),
        ("oracle_maximum_life_+%_final", K::Life, M::More, U::PercentPoints, TM::NONE),
        ("oracle_maximum_mana_+%_final", K::Mana, M::More, U::PercentPoints, TM::NONE),
        ("berserker_damage_+%_final", K::Damage, M::More, U::PercentPoints, TM::NONE),
        ("damage_removed_from_spectres_before_life_or_es_%", K::Unmodeled, M::Base, U::PercentPoints, TM::NONE),
        ("reflect_damage_taken_and_minion_reflect_damage_taken_+%", K::Unmodeled, M::Inc, U::PercentPoints, TM::NONE),
        ("essence_buff_elemental_damage_taken_+%", K::Unmodeled, M::Inc, U::PercentPoints, TM::ELEM),
        ("essence_display_elemental_damage_taken_while_not_moving_+%", K::Unmodeled, M::Inc, U::PercentPoints, TM::ELEM),
    ])?;
    reg.register_single("strength_and_dexterity_+%", vec![m(T::Player, K::Strength, M::Inc, U::PercentPoints, TM::NONE), m(T::Player, K::Dexterity, M::Inc, U::PercentPoints, TM::NONE)])?;
    reg.register_single("strength_and_intelligence_+%", vec![m(T::Player, K::Strength, M::Inc, U::PercentPoints, TM::NONE), m(T::Player, K::Intelligence, M::Inc, U::PercentPoints, TM::NONE)])?;
    reg.register_single("dexterity_and_intelligence_+%", vec![m(T::Player, K::Dexterity, M::Inc, U::PercentPoints, TM::NONE), m(T::Player, K::Intelligence, M::Inc, U::PercentPoints, TM::NONE)])?;
    reg.register_single("global_armour_evasion_energy_shield_+%", vec![m(T::Player, K::Armour, M::Inc, U::PercentPoints, TM::NONE), m(T::Player, K::Evasion, M::Inc, U::PercentPoints, TM::NONE), m(T::Player, K::EnergyShield, M::Inc, U::PercentPoints, TM::NONE)])?;
    reg.register_single(
        "elemental_ailment_types_apply_damage_taken_+%",
        vec![mt(T::Enemy, K::EnemyDamageTaken, M::Inc, U::PercentPoints, TM::NONE, vec![Tag::PerVar { var: V::EnemyElementalAilments, div: 1.0, cap: None }])],
    )?;
    reg.register_single("hand_wraps_evasion_rating_and_energy_shield_+%_final", vec![m(T::Player, K::Evasion, M::More, U::PercentPoints, TM::NONE), m(T::Player, K::EnergyShield, M::More, U::PercentPoints, TM::NONE)])
}

#[rustfmt::skip]
fn register_local_item_stats(reg: &mut BindingRegistry) -> Result<(), String> {
    reg_all(reg, T::SelfItem, &[
        ("local_physical_damage_+%", K::LocalWeaponPhysPct, M::Inc, U::PercentPoints, TM::NONE),
        ("local_attack_speed_+%", K::LocalWeaponAttackSpeedPct, M::Inc, U::PercentPoints, TM::NONE),
        ("local_critical_strike_chance", K::LocalWeaponCritFlat, M::Base, U::Permyriad, TM::NONE),
        ("local_critical_strike_chance_+%", K::LocalWeaponCritPct, M::Inc, U::PercentPoints, TM::NONE),
        ("local_critical_strike_multiplier_+", K::LocalWeaponCritMult, M::Base, U::PercentPoints, TM::NONE),
        ("local_accuracy_rating", K::LocalWeaponAccuracy, M::Base, U::Flat, TM::NONE),
        ("local_weapon_range_+", K::Unmodeled, M::Base, U::Flat, TM::NONE),
        ("local_always_hit", K::Flag(F::AlwaysHit), M::Flag, U::Flat, TM::NONE),
        ("local_base_physical_damage_reduction_rating", K::Unmodeled, M::Base, U::Flat, TM::NONE),
        ("local_physical_damage_reduction_rating_+%", K::Unmodeled, M::Inc, U::PercentPoints, TM::NONE),
        ("local_base_evasion_rating", K::Unmodeled, M::Base, U::Flat, TM::NONE),
        ("local_evasion_rating_+%", K::Unmodeled, M::Inc, U::PercentPoints, TM::NONE),
        ("local_energy_shield", K::Unmodeled, M::Base, U::Flat, TM::NONE),
        ("local_energy_shield_+%", K::Unmodeled, M::Inc, U::PercentPoints, TM::NONE),
        ("local_ward_+%", K::Unmodeled, M::Inc, U::PercentPoints, TM::NONE),
        ("local_maximum_quality_+", K::Unmodeled, M::Base, U::Flat, TM::NONE),
        ("local_chance_to_bleed_on_hit_%", K::LocalBleedChance, M::Base, U::PercentPoints, TM::NONE),
        ("local_chance_to_bleed_on_hit_25%", K::LocalBleedChance, M::Base, U::PercentPoints, TM::NONE),
        ("local_chaos_penetration_%", K::Penetration, M::Base, U::PercentPoints, TM::CHAOS),
        ("local_display_socketed_gems_attack_and_cast_speed_+%_final", K::Unmodeled, M::More, U::PercentPoints, TM::NONE),
        ("local_display_socketed_gems_damage_over_time_+%_final", K::Unmodeled, M::More, U::PercentPoints, TM::DOT),
        ("local_display_socketed_gems_elemental_damage_+%_final", K::Unmodeled, M::More, U::PercentPoints, TM::ELEM),
        ("local_display_socketed_gems_additional_critical_strike_chance_%", K::Unmodeled, M::Base, U::PercentPoints, TM::NONE),
        ("local_display_socketed_gems_have_%_chance_to_ignite_with_fire_damage", K::Unmodeled, M::Base, U::PercentPoints, TM::IGNITE),
        ("local_display_socketed_non_curse_aura_gems_effect_+%", K::Unmodeled, M::Inc, U::PercentPoints, TM::AURA),
        ("local_socketed_aura_gem_level_+", K::Unmodeled, M::Base, U::Flat, TM::AURA),
        ("local_socketed_support_gem_level_+", K::Unmodeled, M::Base, U::Flat, TM::NONE),
        ("local_explicit_elemental_damage_mod_effect_+%", K::Unmodeled, M::Inc, U::PercentPoints, TM::ELEM),
        ("gain_alchemists_genius_on_flask_use_%", K::Unmodeled, M::Base, U::PercentPoints, TM::FLASK),
        ("local_chance_to_gain_onslaught_on_killing_blow_%", K::Unmodeled, M::Base, U::PercentPoints, TM::ONSLAUGHT),
    ])?;
    // Local weapon/shield/sceptre modifiers that affect player combat stats directly.
    reg_all(reg, T::Player, &[
        ("local_block_chance_+%", K::BlockChance, M::Inc, U::PercentPoints, TM::NONE),
        ("local_additional_block_chance_%", K::BlockChance, M::Base, U::PercentPoints, TM::NONE),
        ("local_spirit_+%", K::Spirit, M::Inc, U::PercentPoints, TM::NONE),
        ("local_additional_attack_chain_chance_%", K::ResourceGen, M::Base, U::PercentPoints, TM::ATTACK),
        ("local_life_gain_per_target", K::ResourceGen, M::Base, U::Flat, TM::LIFE),
        ("local_life_leech_from_physical_damage_permyriad", K::LifeLeechAmount, M::Base, U::Permyriad, TM::LIFE | TM::PHYS),
        ("local_mana_leech_from_physical_damage_permyriad", K::LifeLeechAmount, M::Base, U::Permyriad, TM::MANA | TM::PHYS),
        ("local_base_stun_duration_+%", K::StunBuildup, M::Inc, U::PercentPoints, TM::NONE),
        ("local_hit_damage_stun_multiplier_+%", K::StunBuildup, M::Inc, U::PercentPoints, TM::NONE),
    ])?;
    // PoB2 already bakes socketed augment scaling into exported `{rune}` lines; avoid double-scaling.
    reg.register_single("local_socketed_items_effect_+%", vec![EffectOp::NoCombatEffect])?;
    reg.register_single("local_display_socketed_gems_damage_+%_final_while_on_low_life", vec![mc(T::SelfItem, K::Unmodeled, M::More, U::PercentPoints, TM::NONE, C::OnLowLife)])?;
    reg.register_single("local_armour_and_evasion_+%", vec![m(T::SelfItem, K::Unmodeled, M::Inc, U::PercentPoints, TM::NONE), m(T::SelfItem, K::Unmodeled, M::Inc, U::PercentPoints, TM::NONE)])?;
    reg.register_single("local_armour_and_energy_shield_+%", vec![m(T::SelfItem, K::Unmodeled, M::Inc, U::PercentPoints, TM::NONE), m(T::SelfItem, K::Unmodeled, M::Inc, U::PercentPoints, TM::NONE)])?;
    reg.register_single("local_evasion_and_energy_shield_+%", vec![m(T::SelfItem, K::Unmodeled, M::Inc, U::PercentPoints, TM::NONE), m(T::SelfItem, K::Unmodeled, M::Inc, U::PercentPoints, TM::NONE)])?;
    reg.register_single("local_armour_and_evasion_and_energy_shield_+%", vec![m(T::SelfItem, K::Unmodeled, M::Inc, U::PercentPoints, TM::NONE), m(T::SelfItem, K::Unmodeled, M::Inc, U::PercentPoints, TM::NONE), m(T::SelfItem, K::Unmodeled, M::Inc, U::PercentPoints, TM::NONE)])
}

#[rustfmt::skip]
fn register_offence_and_skill_stats(reg: &mut BindingRegistry) -> Result<(), String> {
    reg_all(reg, T::Player, &[
        ("damage_+%", K::Damage, M::Inc, U::PercentPoints, TM::NONE),
        ("spell_damage_+%", K::Damage, M::Inc, U::PercentPoints, TM::SPELL),
        ("spell_physical_damage_+%", K::Damage, M::Inc, U::PercentPoints, TM::SPELL | TM::PHYS),
        ("attack_damage_+%", K::Damage, M::Inc, U::PercentPoints, TM::ATTACK),
        ("elemental_damage_with_attack_skills_+%", K::Damage, M::Inc, U::PercentPoints, TM::ATTACK | TM::ELEM),
        ("damage_+%_with_bow_skills", K::Damage, M::Inc, U::PercentPoints, TM::ATTACK | TM::BOW),
        ("projectile_damage_+%", K::Damage, M::Inc, U::PercentPoints, TM::PROJECTILE),
        ("warcry_damage_+%", K::Damage, M::Inc, U::PercentPoints, TM::WARCRY),
        ("staff_mod_all_spell_damage_+%_final", K::Damage, M::More, U::PercentPoints, TM::SPELL),
        ("wand_mod_all_spell_damage_+%_final", K::Damage, M::More, U::PercentPoints, TM::SPELL),
        ("foci_mod_all_spell_damage_+%_final", K::Damage, M::More, U::PercentPoints, TM::SPELL),
        ("attack_speed_+%", K::Speed, M::Inc, U::PercentPoints, TM::ATTACK),
        ("base_cast_speed_+%", K::Speed, M::Inc, U::PercentPoints, TM::SPELL),
        ("critical_strike_chance_+%", K::CritChance, M::Inc, U::PercentPoints, TM::NONE),
        ("attack_critical_strike_chance_+%", K::CritChance, M::Inc, U::PercentPoints, TM::ATTACK),
        ("spell_critical_strike_chance_+%", K::CritChance, M::Inc, U::PercentPoints, TM::SPELL),
        ("base_critical_strike_multiplier_+", K::CritMult, M::Base, U::PercentPoints, TM::NONE),
        ("attack_critical_strike_multiplier_+", K::CritMult, M::Base, U::PercentPoints, TM::ATTACK),
        ("base_spell_critical_strike_multiplier_+", K::CritMult, M::Base, U::PercentPoints, TM::SPELL),
        ("additional_base_critical_strike_chance", K::BaseCritChance, M::Base, U::Permyriad, TM::NONE),
        ("fire_spell_additional_critical_strike_chance_permyriad", K::BaseCritChance, M::Base, U::Permyriad, TM::SPELL),
        ("accuracy_rating", K::Accuracy, M::Base, U::Flat, TM::NONE),
        ("reduce_enemy_elemental_resistance_%", K::Penetration, M::Base, U::PercentPoints, TM::ELEM),
        ("base_penetrate_elemental_resistances_%", K::Penetration, M::Base, U::PercentPoints, TM::ELEM),
        ("local_elemental_penetration_%", K::Penetration, M::Base, U::PercentPoints, TM::ELEM),
        ("reduce_enemy_chaos_resistance_with_weapons_%", K::Penetration, M::Base, U::PercentPoints, TM::CHAOS),
        ("projectile_speed_additive_modifiers_also_apply_to_projectile_damage", K::Flag(F::ProjSpeedToDamage), M::Flag, U::Flat, TM::NONE),
        ("spell_skill_gem_level_+", K::Unmodeled, M::Base, U::Flat, TM::SPELL),
        ("attack_skill_gem_level_+", K::Unmodeled, M::Base, U::Flat, TM::ATTACK),
        ("melee_skill_gem_level_+", K::Unmodeled, M::Base, U::Flat, TM::MELEE),
        ("projectile_skill_gem_level_+", K::Unmodeled, M::Base, U::Flat, TM::PROJECTILE),
        ("minion_skill_gem_level_+", K::Unmodeled, M::Base, U::Flat, TM::MINION),
        ("trap_skill_gem_level_+", K::Unmodeled, M::Base, U::Flat, TM::TRAP),
        ("mark_skill_gem_level_+", K::Unmodeled, M::Base, U::Flat, TM::MARK),
        ("all_skill_gem_quality_+", K::Unmodeled, M::Base, U::Flat, TM::NONE),
        ("ignite_chance_+%", K::AilmentChance, M::Inc, U::PercentPoints, TM::IGNITE),
        ("base_chance_to_ignite_%", K::AilmentChance, M::Base, U::PercentPoints, TM::IGNITE),
        ("shock_chance_+%", K::AilmentChance, M::Inc, U::PercentPoints, TM::SHOCK),
        ("base_chance_to_shock_%", K::AilmentChance, M::Base, U::PercentPoints, TM::SHOCK),
        ("bleed_on_hit_with_attacks_%", K::AilmentChance, M::Base, U::PercentPoints, TM::BLEED),
        ("base_chance_to_poison_on_hit_%", K::AilmentChance, M::Base, U::PercentPoints, TM::POISON),
        ("hit_damage_freeze_multiplier_+%", K::AilmentEffect, M::Inc, U::PercentPoints, TM::FREEZE),
        ("ailment_effect_+%", K::AilmentEffect, M::Inc, U::PercentPoints, TM::AILMENT),
        ("base_damaging_ailment_effect_+%", K::AilmentEffect, M::Inc, U::PercentPoints, TM::DAMAGING_AILMENT),
        ("base_bleeding_effect_+%", K::AilmentEffect, M::Inc, U::PercentPoints, TM::BLEED),
        ("base_ignite_effect_+%", K::AilmentEffect, M::Inc, U::PercentPoints, TM::IGNITE),
        ("shock_effect_+%", K::AilmentEffect, M::Inc, U::PercentPoints, TM::SHOCK),
        ("base_poison_effect_+%", K::AilmentEffect, M::Inc, U::PercentPoints, TM::POISON),
        ("critical_hit_damaging_ailment_effect_+%", K::CritAilmentEffect, M::Inc, U::PercentPoints, TM::NONE),
        ("spell_elemental_ailment_magnitude_+%", K::AilmentEffect, M::Inc, U::PercentPoints, TM::SPELL),
        ("spell_impale_magnitude_+%", K::Unmodeled, M::Inc, U::PercentPoints, TM::SPELL),
        ("base_all_ailment_duration_+%", K::AilmentDuration, M::Inc, U::PercentPoints, TM::AILMENT),
        ("damaging_ailment_duration_+%", K::AilmentDuration, M::Inc, U::PercentPoints, TM::DAMAGING_AILMENT),
        ("base_bleed_duration_+%", K::AilmentDuration, M::Inc, U::PercentPoints, TM::BLEED),
        ("base_poison_duration_+%", K::AilmentDuration, M::Inc, U::PercentPoints, TM::POISON),
        ("damaging_ailments_deal_damage_+%_faster", K::AilmentFaster, M::Inc, U::PercentPoints, TM::DAMAGING_AILMENT),
        ("faster_burn_%", K::AilmentFaster, M::Inc, U::PercentPoints, TM::IGNITE),
        ("faster_poison_%", K::AilmentFaster, M::Inc, U::PercentPoints, TM::POISON),
        ("ignite_duration_+%", K::AilmentDuration, M::Inc, U::PercentPoints, TM::IGNITE),
        ("number_of_additional_poison_stacks", K::PoisonStackLimit, M::Base, U::Flat, TM::NONE),
        ("all_damage_can_poison", K::Flag(F::AllDamageCanPoison), M::Flag, U::Flat, TM::NONE),
        ("kill_enemy_on_hit_if_under_10%_life", K::Flag(F::CullingStrike), M::Flag, U::Flat, TM::NONE),
        ("withered_magnitude_+%", K::WitheredEffect, M::Inc, U::PercentPoints, TM::NONE),
        ("exposure_effect_+%", K::ExposureEffect, M::Inc, U::PercentPoints, TM::NONE),
        ("curse_effect_+%", K::BuffEffect, M::Inc, U::PercentPoints, TM::CURSE),
        ("base_curse_duration_+%", K::SkillDuration, M::Inc, U::PercentPoints, TM::NONE),
        ("number_of_additional_curses_allowed", K::ResourceGen, M::Base, U::Flat, TM::CURSE),
        ("curse_delay_+%", K::SkillDuration, M::Inc, U::PercentPoints, TM::CURSE),
        ("mark_effect_+%", K::BuffEffect, M::Inc, U::PercentPoints, TM::MARK),
        ("mark_skill_duration_+%", K::SkillDuration, M::Inc, U::PercentPoints, TM::MARK),
        ("mark_use_speed_+%", K::Speed, M::Inc, U::PercentPoints, TM::MARK),
        ("marked_enemy_damage_taken_+%", K::EnemyDamageTaken, M::Inc, U::PercentPoints, TM::MARK),
        ("your_marks_spread_to_a_nearby_enemies_on_consume_%_chance", K::Unmodeled, M::Base, U::PercentPoints, TM::NONE),
        ("base_cooldown_speed_+%", K::CooldownRecovery, M::Inc, U::PercentPoints, TM::NONE),
        ("base_spell_cooldown_speed_+%", K::CooldownRecovery, M::Inc, U::PercentPoints, TM::SPELL),
        ("grenade_skill_cooldown_speed_+%", K::CooldownRecovery, M::Inc, U::PercentPoints, TM::GRENADE),
        ("grenade_skill_cooldown_count_+", K::Unmodeled, M::Base, U::Flat, TM::GRENADE),
        ("placing_traps_cooldown_recovery_+%", K::CooldownRecovery, M::Inc, U::PercentPoints, TM::TRAP),
        ("warcry_cooldown_speed_+%", K::CooldownRecovery, M::Inc, U::PercentPoints, TM::WARCRY),
        ("base_mana_cost_efficiency_+%", K::ManaCostEfficiency, M::Inc, U::PercentPoints, TM::NONE),
        ("base_spell_mana_cost_efficiency_+%", K::ManaCostEfficiency, M::Inc, U::PercentPoints, TM::SPELL),
        ("base_rage_cost_efficiency_+%", K::ManaCostEfficiency, M::Inc, U::PercentPoints, TM::ATTACK),
        ("attack_mana_cost_+%", K::ManaCostEfficiency, M::Inc, U::NegatedPercent, TM::ATTACK),
        ("base_mana_cost_+_with_non_channelling_skills", K::ManaCostEfficiency, M::Base, U::Flat, TM::NONE),
        ("base_mana_reservation_efficiency_+%", K::ReservationEfficiency, M::Inc, U::PercentPoints, TM::NONE),
        ("base_reservation_efficiency_+%", K::ReservationEfficiency, M::Inc, U::PercentPoints, TM::NONE),
        ("reservation_efficiency_+%_of_minion_skills", K::ReservationEfficiency, M::Inc, U::PercentPoints, TM::MINION),
        ("attack_area_of_effect_+%", K::AreaOfEffect, M::Inc, U::PercentPoints, TM::ATTACK),
        ("spell_area_of_effect_+%", K::AreaOfEffect, M::Inc, U::PercentPoints, TM::SPELL),
        ("base_skill_area_of_effect_+%", K::AreaOfEffect, M::Inc, U::PercentPoints, TM::NONE),
        ("warcry_skill_area_of_effect_+%", K::AreaOfEffect, M::Inc, U::PercentPoints, TM::WARCRY),
        ("skill_effect_duration_+%", K::SkillDuration, M::Inc, U::PercentPoints, TM::NONE),
        ("offering_duration_+%", K::Unmodeled, M::Inc, U::PercentPoints, TM::OFFERING),
        ("offering_spells_effect_+%", K::BuffEffect, M::Inc, U::PercentPoints, TM::OFFERING),
        ("aura_effect_+%", K::BuffEffect, M::Inc, U::PercentPoints, TM::AURA),
        ("base_projectile_speed_+%", K::ProjectileSpeed, M::Inc, U::PercentPoints, TM::NONE),
        ("base_arrow_speed_+%", K::ProjectileSpeed, M::Inc, U::PercentPoints, TM::NONE),
        ("chance_to_fire_1_additional_projectile_%_with_rollover", K::ExtraProjectileChance, M::Base, U::PercentPoints, TM::NONE),
        ("chance_to_fire_1_additional_projectile_%_with_rollover_with_bow_attacks", K::ExtraProjectileChance, M::Base, U::PercentPoints, TM::BOW),
        ("number_of_additional_arrows", K::ExtraProjectileChance, M::Base, U::Flat, TM::BOW),
        ("melee_attacks_number_of_additional_projectiles", K::ExtraProjectileChance, M::Base, U::Flat, TM::MELEE),
        ("grenade_skill_number_of_additional_projectiles", K::ExtraProjectileChance, M::Base, U::Flat, TM::GRENADE),
        ("spell_skills_fire_2_additional_projectiles_final_chance_%", K::ExtraProjectileChance, M::Base, U::PercentPoints, TM::SPELL),
        ("base_chance_to_pierce_%", K::ResourceGen, M::Base, U::PercentPoints, TM::PROJECTILE),
        ("projectile_base_number_of_targets_to_pierce", K::ResourceGen, M::Base, U::Flat, TM::PROJECTILE),
        ("base_additional_chain_chance_%", K::ResourceGen, M::Base, U::PercentPoints, TM::PROJECTILE),
        ("projectile_chance_to_chain_1_extra_time_from_terrain_%", K::ResourceGen, M::Base, U::PercentPoints, TM::PROJECTILE),
        ("chance_to_fork_extra_projectile_%", K::ResourceGen, M::Base, U::PercentPoints, TM::PROJECTILE),
        ("projectile_chance_to_fork_%", K::ResourceGen, M::Base, U::PercentPoints, TM::PROJECTILE),
        ("your_slam_aftershock_chance_%", K::AftershockChance, M::Base, U::PercentPoints, TM::SLAM),
        ("armour_break_amount_+%", K::ArmourBreakAmount, M::Inc, U::PercentPoints, TM::NONE),
        ("broken_armour_and_sundered_armour_debuff_effect_+%", K::ArmourBreakAmount, M::Inc, U::PercentPoints, TM::NONE),
        ("armour_break_and_sundered_armour_duration_+%", K::SkillDuration, M::Inc, U::PercentPoints, TM::NONE),
        ("base_aggravate_bleeding_on_attack_hit_chance_%", K::AggravateBleedChance, M::Base, U::PercentPoints, TM::NONE),
        ("aggravate_bleeding_older_than_ms_on_hit", K::AggravateBleedChance, M::Base, U::Milliseconds, TM::NONE),
        ("base_bleed_chance_is_poison_chance_instead", K::Flag(F::BleedBecomesPoison), M::Flag, U::Flat, TM::NONE),
        ("base_poison_chance_is_bleed_chance_instead", K::Flag(F::PoisonBecomesBleed), M::Flag, U::Flat, TM::NONE),
        ("lightning_damage_can_ignite", K::Flag(F::LightningCanIgnite), M::Flag, U::Flat, TM::NONE),
        ("poison_on_critical_strike", K::Flag(F::PoisonOnCrit), M::Flag, U::Flat, TM::NONE),
        ("poison_reflected_to_self", K::Unmodeled, M::Flag, U::Flat, TM::POISON),
        ("apply_anaemia_magnitude_on_hit", K::AilmentEffect, M::Base, U::Flat, TM::BLEED),
        ("decay_inflicted_+%", K::AilmentEffect, M::Inc, U::PercentPoints, TM::AILMENT),
        ("chance_to_crush_on_hit_%", K::Unmodeled, M::Base, U::PercentPoints, TM::CRUSH),
        ("attacks_chance_to_blind_on_hit_%", K::Unmodeled, M::Base, U::PercentPoints, TM::BLIND),
        ("base_chance_to_daze_%", K::Unmodeled, M::Base, U::PercentPoints, TM::DAZE),
        ("base_onlsaught_on_hit_%_chance", K::Unmodeled, M::Base, U::PercentPoints, TM::ONSLAUGHT),
        ("gain_onslaught_for_3_seconds_%_chance_when_hit", K::Unmodeled, M::Base, U::PercentPoints, TM::ONSLAUGHT),
        ("unique_gain_onslaught_when_hit_duration_ms", K::Unmodeled, M::Base, U::Milliseconds, TM::ONSLAUGHT),
        ("summon_totem_cast_speed_+%", K::Speed, M::Inc, U::PercentPoints, TM::TOTEM),
        ("additional_ballista_totems_allowed", K::Unmodeled, M::Base, U::Flat, TM::TOTEM),
        ("base_number_of_traps_allowed", K::Unmodeled, M::Base, U::Flat, TM::TRAP),
        ("trap_trigger_radius_+%", K::Unmodeled, M::Inc, U::PercentPoints, TM::TRAP),
        ("base_number_of_crossbow_bolts", K::CrossbowBolts, M::Override, U::Flat, TM::CROSSBOW),
        ("warcry_speed_+%", K::Speed, M::Inc, U::PercentPoints, TM::WARCRY),
        ("warcry_monster_power_+%", K::BuffEffect, M::Inc, U::PercentPoints, TM::WARCRY),
        ("warcry_empowers_next_x_melee_attacks", K::ResourceGen, M::Base, U::Flat, TM::WARCRY),
        ("skill_additional_fissure_chance_%", K::ResourceGen, M::Base, U::PercentPoints, TM::SLAM),
        ("physical_damage_to_return_to_melee_attacker", K::Thorns, M::Base, U::Flat, TM::THORNS),
        ("enemies_explode_on_kill", K::Unmodeled, M::Flag, U::Flat, TM::NONE),
        ("explode_burning_enemies_for_10%_life_as_fire_on_kill_chance_%", K::ResourceGen, M::Base, U::PercentPoints, TM::FIRE),
        ("explode_enemies_for_10%_life_as_physical_on_kill_chance_%", K::ResourceGen, M::Base, U::PercentPoints, TM::PHYS),
        ("explode_enemies_for_25%_life_as_chaos_on_kill_chance_%", K::ResourceGen, M::Base, U::PercentPoints, TM::CHAOS),
        ("shapeshift_form_stats_effect_+%", K::BuffEffect, M::Inc, U::PercentPoints, TM::SHAPESHIFT),
        ("archon_duration_+%", K::SkillDuration, M::Inc, U::PercentPoints, TM::ARCHON),
        ("archon_effect_on_you_+%", K::BuffEffect, M::Inc, U::PercentPoints, TM::ARCHON),
        ("arcane_surge_effect_on_self_+%", K::BuffEffect, M::Inc, U::PercentPoints, TM::ARCANE_SURGE),
        ("base_slow_potency_+%", K::SlowPotency, M::Inc, U::PercentPoints, TM::NONE),
        ("debuff_time_passed_+%", K::SkillDuration, M::Inc, U::PercentPoints, TM::NONE),
        ("created_remnants_have_%_chance_to_duplicate_pick_up_results", K::ResourceGen, M::Base, U::PercentPoints, TM::NONE),
        ("additional_maximum_infusion_stacks", K::ResourceGen, M::Base, U::Flat, TM::NONE),
        ("surpassing_chance_%_to_gain_1_puppeteer_stack_on_using_command_skill", K::ResourceGen, M::Base, U::PercentPoints, TM::MINION),
        ("max_puppet_master_stacks_+", K::ResourceGen, M::Base, U::Flat, TM::MINION),
        ("additional_combo_gain_chance_%", K::ResourceGen, M::Base, U::PercentPoints, TM::NONE),
        ("gain_X_glory_when_an_enemy_is_killed", K::ResourceGen, M::Base, U::Flat, TM::NONE),
        ("glory_generation_+%", K::ResourceGen, M::Inc, U::PercentPoints, TM::NONE),
        ("chance_to_retain_40%_of_glory_on_use_%", K::ResourceGen, M::Base, U::PercentPoints, TM::NONE),
        ("gain_x_rage_when_hit", K::ResourceGen, M::Base, U::Flat, TM::NONE),
        ("gain_x_rage_on_melee_hit", K::ResourceGen, M::Base, U::Flat, TM::MELEE),
        ("rage_loss_delay_ms_+", K::SkillDuration, M::Base, U::Milliseconds, TM::NONE),
        ("base_maximum_seals_for_skill", K::ResourceGen, M::Base, U::Flat, TM::SPELL),
        ("seal_gain_frequency_+%", K::ResourceGen, M::Inc, U::PercentPoints, TM::SPELL),
        ("charge_skip_consume_chance_%", K::ResourceGen, M::Base, U::PercentPoints, TM::NONE),
        ("add_power_charge_on_critical_strike_%", K::ResourceGen, M::Base, U::PercentPoints, TM::NONE),
        ("chance_to_gain_1_more_endurance_charge_%", K::ResourceGen, M::Base, U::PercentPoints, TM::NONE),
        ("chance_to_gain_1_more_frenzy_charge_%", K::ResourceGen, M::Base, U::PercentPoints, TM::NONE),
        ("chance_to_gain_1_more_power_charge_%", K::ResourceGen, M::Base, U::PercentPoints, TM::NONE),
        ("chance_to_gain_power_charge_on_stun_%", K::ResourceGen, M::Base, U::PercentPoints, TM::NONE),
        ("power_charge_on_block_%_chance", K::ResourceGen, M::Base, U::PercentPoints, TM::NONE),
        ("power_frenzy_or_endurance_charge_on_kill_%", K::ResourceGen, M::Base, U::PercentPoints, TM::NONE),
        ("chance_%_to_gain_archon_of_nature_on_overgrowing_plant", K::ResourceGen, M::Base, U::PercentPoints, TM::ARCHON),
        ("chance_%_to_gain_archon_of_undeath_when_you_create_an_offering", K::ResourceGen, M::Base, U::PercentPoints, TM::ARCHON),
        ("chance_to_not_consume_infusion_%_if_lost_archon_in_past_6_seconds", K::ResourceGen, M::Base, U::PercentPoints, TM::ARCHON),
        ("base_movement_velocity_+%", K::Speed, M::Inc, U::PercentPoints, TM::MOVE),
        ("sprint_movement_speed_+%", K::Speed, M::Inc, U::PercentPoints, TM::SPRINT),
        ("movement_speed_penalty_+%_while_performing_action", K::Speed, M::Inc, U::PercentPoints, TM::MOVE),
        ("invocation_skill_maximum_energy_+%", K::ResourceGen, M::Inc, U::PercentPoints, TM::TRIGGERED),
        ("bell_hit_limit", K::Unmodeled, M::Base, U::Flat, TM::TOTEM),
        ("elemental_skill_limit_+", K::Unmodeled, M::Base, U::Flat, TM::TOTEM),
        ("base_number_of_essence_spirits_allowed", K::ResourceGen, M::Base, U::Flat, TM::MINION),
        ("base_number_of_shades_limit_+", K::ResourceGen, M::Base, U::Flat, TM::MINION),
        ("local_non_unique_item_explicit_prefix_mod_magnitudes_+%", K::Unmodeled, M::Inc, U::PercentPoints, TM::NONE),
        ("local_rune_effect_+%", K::Unmodeled, M::Inc, U::PercentPoints, TM::NONE),
        ("local_additional_charm_slots", K::CharmUtility, M::Base, U::Flat, TM::CHARM),
        ("charm_charges_gained_+%", K::Unmodeled, M::Inc, U::PercentPoints, TM::CHARM),
        ("charm_charges_used_+%", K::Unmodeled, M::Inc, U::PercentPoints, TM::CHARM),
        ("base_avoid_chill_%", K::Unmodeled, M::Base, U::PercentPoints, TM::CHILL),
        ("base_avoid_freeze_%", K::Unmodeled, M::Base, U::PercentPoints, TM::FREEZE),
        ("base_avoid_ignite_%", K::Unmodeled, M::Base, U::PercentPoints, TM::IGNITE),
        ("base_avoid_shock_%", K::Unmodeled, M::Base, U::PercentPoints, TM::SHOCK),
        ("base_self_chill_duration_-%", K::Unmodeled, M::Inc, U::NegatedPercent, TM::CHILL),
        ("base_self_freeze_duration_-%", K::Unmodeled, M::Inc, U::NegatedPercent, TM::FREEZE),
        ("base_self_ignite_duration_-%", K::Unmodeled, M::Inc, U::NegatedPercent, TM::IGNITE),
        ("base_self_shock_duration_-%", K::Unmodeled, M::Inc, U::NegatedPercent, TM::SHOCK),
        ("base_all_ailment_duration_on_self_+%", K::Unmodeled, M::Inc, U::PercentPoints, TM::AILMENT),
        ("self_bleed_duration_+%", K::Unmodeled, M::Inc, U::PercentPoints, TM::BLEED),
        ("self_poison_duration_+%", K::Unmodeled, M::Inc, U::PercentPoints, TM::POISON),
        ("cannot_be_poisoned", K::Unmodeled, M::Flag, U::Flat, TM::POISON),
        ("nearby_enemies_chilled_on_block", K::AilmentChance, M::Base, U::Flat, TM::CHILL),
    ])?;
    reg.register_single("attack_and_cast_speed_+%", vec![m(T::Player, K::Speed, M::Inc, U::PercentPoints, TM::ATTACK), m(T::Player, K::Speed, M::Inc, U::PercentPoints, TM::SPELL)])?;
    reg.register_single("mana_reservation_efficiency_-2%_per_1", vec![EffectOp::Mod { target: T::Player, key: K::Unmodeled, mode: M::Inc, unit: U::PercentPoints, req: TM::NONE, exc: TM::NONE, expr: ValueExpr::Scale { slot: 0, factor: -2.0 }, tags: vec![] }])?;
    reg.register_single("max_fortification_+1_per_5", vec![EffectOp::Mod { target: T::Player, key: K::PhysDamageReduction, mode: M::Cap, unit: U::Flat, req: TM::NONE, exc: TM::NONE, expr: ValueExpr::Scale { slot: 0, factor: 0.2 }, tags: vec![] }])
}

#[rustfmt::skip]
fn register_recovery_and_utility_stats(reg: &mut BindingRegistry) -> Result<(), String> {
    reg_all(reg, T::Player, &[
        ("base_life_regeneration_rate_per_minute", K::LifeRegen, M::Base, U::PerMinute, TM::NONE),
        ("mana_regeneration_rate_+%", K::ManaRegen, M::Inc, U::PercentPoints, TM::NONE),
        ("energy_shield_recharge_rate_+%", K::EsRechargeDelay, M::Inc, U::PercentPoints, TM::NONE),
        ("energy_shield_delay_-%", K::EsRechargeDelay, M::Inc, U::NegatedPercent, TM::NONE),
        ("ward_regeneration_rate_+%", K::Ward, M::Inc, U::PercentPoints, TM::NONE),
        ("base_life_leech_from_physical_attack_damage_permyriad", K::LifeLeechAmount, M::Base, U::Permyriad, TM::LIFE | TM::PHYS),
        ("base_mana_leech_from_physical_attack_damage_permyriad", K::LifeLeechAmount, M::Base, U::Permyriad, TM::MANA | TM::PHYS),
        ("base_life_leech_rate_+%", K::LifeLeechAmount, M::Inc, U::PercentPoints, TM::LIFE),
        ("base_mana_leech_rate_+%", K::LifeLeechAmount, M::Inc, U::PercentPoints, TM::MANA),
        ("base_life_leech_amount_+%", K::LifeLeechAmount, M::Inc, U::PercentPoints, TM::LIFE),
        ("base_life_leech_does_not_stop_at_full_life", K::LifeLeechAmount, M::Base, U::Flat, TM::LIFE),
        ("life_leech_can_overcap_life", K::LifeLeechAmount, M::Base, U::Flat, TM::LIFE),
        ("base_life_gained_on_enemy_death", K::LifeOnKillPct, M::Base, U::Flat, TM::LIFE),
        ("base_mana_gained_on_enemy_death", K::ManaOnKillPct, M::Base, U::Flat, TM::MANA),
        ("recover_%_maximum_life_on_kill", K::LifeOnKillPct, M::Base, U::PercentPoints, TM::LIFE),
        ("recover_%_maximum_mana_on_kill", K::ManaOnKillPct, M::Base, U::PercentPoints, TM::MANA),
        ("maximum_mana_%_gained_on_kill", K::ManaOnKillPct, M::Base, U::PercentPoints, TM::MANA),
        ("recover_mana_%_on_enemy_death_in_presence", K::ManaOnKillPct, M::Base, U::PercentPoints, TM::MANA),
        ("base_life_gain_per_target", K::ResourceGen, M::Base, U::Flat, TM::LIFE),
        ("life_gained_on_block", K::ResourceGen, M::Base, U::Flat, TM::LIFE),
        ("mana_gained_on_block", K::ResourceGen, M::Base, U::Flat, TM::MANA),
        ("mana_%_gained_on_block", K::ResourceGen, M::Base, U::PercentPoints, TM::MANA),
        ("recover_X_ward_on_block", K::Ward, M::Base, U::Flat, TM::NONE),
        ("recover_X_ward_on_charm_use", K::CharmUtility, M::Base, U::Flat, TM::CHARM),
        ("restore_life_on_warcry_%", K::ResourceGen, M::Base, U::PercentPoints, TM::WARCRY),
        ("recover_10%_of_maximum_mana_on_skill_use_%", K::ResourceGen, M::Base, U::PercentPoints, TM::MANA),
        // Flask & Charm recovery, charges & duration (most local_flask_* & charm_* handled via rules_patterns)
        ("flask_life_recovery_rate_+%", K::FlaskRecovery, M::Inc, U::PercentPoints, TM::FLASK | TM::LIFE),
        ("flask_mana_recovery_rate_+%", K::FlaskRecovery, M::Inc, U::PercentPoints, TM::FLASK | TM::MANA),
        ("flask_charges_gained_+%", K::FlaskRecovery, M::Inc, U::PercentPoints, TM::FLASK),
        ("flask_charges_used_+%", K::FlaskRecovery, M::Inc, U::PercentPoints, TM::FLASK),
        ("generate_x_charges_for_any_flask_per_minute", K::FlaskRecovery, M::Base, U::PerMinute, TM::FLASK),
        ("generate_x_charges_for_life_flasks_per_minute", K::FlaskRecovery, M::Base, U::PerMinute, TM::FLASK | TM::LIFE),
        ("generate_x_charges_for_mana_flasks_per_minute", K::FlaskRecovery, M::Base, U::PerMinute, TM::FLASK | TM::MANA),
        ("life_recovery_from_flasks_also_recovers_energy_shield", K::FlaskRecovery, M::Base, U::Flat, TM::FLASK),
        ("additive_modifiers_to_mana_regeneration_also_apply_to_mana_flask_recovery_amount", K::FlaskRecovery, M::Base, U::Flat, TM::FLASK | TM::MANA),
        ("generate_x_charges_for_charms_per_minute", K::CharmUtility, M::Base, U::PerMinute, TM::CHARM),
    ])
}

#[rustfmt::skip]
fn register_minion_and_ally_stats(reg: &mut BindingRegistry) -> Result<(), String> {
    reg_all(reg, T::Minion, &[
        ("minion_maximum_life_+%", K::Life, M::Inc, U::PercentPoints, TM::MINION),
        ("minion_damage_+%", K::Damage, M::Inc, U::PercentPoints, TM::MINION),
        ("minion_commanded_skill_damage_+%", K::Damage, M::Inc, U::PercentPoints, TM::MINION),
        ("minion_critical_strike_chance_+%", K::CritChance, M::Inc, U::PercentPoints, TM::MINION),
        ("minion_critical_strike_multiplier_+", K::CritMult, M::Base, U::PercentPoints, TM::MINION),
        ("minion_elemental_resistance_%", K::Resist, M::Base, U::PercentPoints, TM::MINION | TM::ELEM),
        ("minion_attack_and_cast_speed_+%", K::Speed, M::Inc, U::PercentPoints, TM::MINION),
        ("minion_command_skill_skill_speed_+%", K::Speed, M::Inc, U::PercentPoints, TM::MINION),
        ("minion_movement_speed_+%", K::MovementSpeed, M::Inc, U::PercentPoints, TM::MINION | TM::MOVE),
        ("minion_resummon_speed_+%", K::Unmodeled, M::Inc, U::PercentPoints, TM::MINION),
        ("minion_skill_area_of_effect_+%", K::AreaOfEffect, M::Inc, U::PercentPoints, TM::MINION),
        ("minion_hit_damage_immobilisation_multiplier_+%", K::Unmodeled, M::Inc, U::PercentPoints, TM::MINION),
        ("minion_base_damaging_ailment_effect_+%", K::AilmentEffect, M::Inc, U::PercentPoints, TM::DAMAGING_AILMENT),
        ("minion_cooldown_recovery_+%", K::CooldownRecovery, M::Inc, U::PercentPoints, TM::MINION),
        ("minion_chance_to_fire_1_additional_projectile_%_with_rollover", K::Unmodeled, M::Base, U::PercentPoints, TM::MINION),
        ("minion_armour_break_physical_damage_%_dealt_as_armour_break", K::Unmodeled, M::Base, U::PercentPoints, TM::MINION),
        ("minion_melee_splash", K::Unmodeled, M::Flag, U::Flat, TM::MINION),
        ("minions_are_gigantic_if_have_revived_recently", K::Damage, M::Flag, U::Flat, TM::MINION),
        ("temporary_minion_limit_+", K::Unmodeled, M::Base, U::Flat, TM::MINION),
        ("base_minion_duration_+%", K::Unmodeled, M::Inc, U::PercentPoints, TM::MINION),
    ])?;
    reg_all(reg, T::AlliesInPresence, &[
        ("allies_in_presence_life_regeneration_rate_per_minute", K::LifeRegen, M::Base, U::PerMinute, TM::NONE),
        ("allies_in_presence_accuracy_rating", K::Accuracy, M::Base, U::Flat, TM::NONE),
        ("allies_in_presence_damage_+%", K::Damage, M::Inc, U::PercentPoints, TM::NONE),
        ("allies_in_presence_critical_strike_chance_+%", K::CritChance, M::Inc, U::PercentPoints, TM::NONE),
        ("allies_in_presence_critical_strike_multiplier_+", K::CritMult, M::Base, U::PercentPoints, TM::NONE),
        ("allies_in_presence_resist_all_elements_%", K::Resist, M::Base, U::PercentPoints, TM::ELEM),
        ("allies_in_presence_attack_speed_+%", K::Speed, M::Inc, U::PercentPoints, TM::ATTACK),
        ("allies_in_presence_cast_speed_+%", K::Speed, M::Inc, U::PercentPoints, TM::SPELL),
    ])
}

#[rustfmt::skip]
fn register_conditional_and_scaling_stats(reg: &mut BindingRegistry) -> Result<(), String> {
    let conds: &[(&str, K, M, U, TM, C)] = &[
        ("hand_wraps_damage_taken_+%_final_on_low_life", K::DamageTaken, M::More, U::PercentPoints, TM::PHYS, C::OnLowLife),
        ("hand_wraps_attack_damage_+%_final_on_low_mana", K::Damage, M::More, U::PercentPoints, TM::ATTACK, C::OnLowMana),
        ("spell_damage_+%_during_mana_flask_effect", K::Damage, M::Inc, U::PercentPoints, TM::SPELL, C::DuringManaFlask),
        ("cast_speed_+%_during_mana_flask_effect", K::Speed, M::Inc, U::PercentPoints, TM::SPELL, C::DuringManaFlask),
        ("additional_physical_damage_reduction_%_during_flask_effect", K::PhysDamageReduction, M::Base, U::PercentPoints, TM::NONE, C::DuringFlask),
        ("chaos_resistance_+_while_using_flask", K::Resist, M::Base, U::PercentPoints, TM::CHAOS, C::DuringFlask),
        ("elemental_penetration_%_during_flask_effect", K::Penetration, M::Base, U::PercentPoints, TM::ELEM, C::DuringFlask),
        ("attack_speed_+%_while_missing_ward", K::Speed, M::Inc, U::PercentPoints, TM::ATTACK, C::WhileMissingWard),
        ("critical_strike_chance_+%_vs_marked_enemies", K::CritChance, M::Inc, U::PercentPoints, TM::NONE, C::EnemyMarked),
        ("damage_+%_against_enemies_marked_by_you", K::Damage, M::Inc, U::PercentPoints, TM::NONE, C::EnemyMarked),
        ("life_gained_on_attack_hit_if_crit_recently", K::Unmodeled, M::Base, U::Flat, TM::LIFE, C::CritRecently),
        ("life_gained_on_attack_hit_vs_cursed_enemies", K::Unmodeled, M::Base, U::Flat, TM::LIFE, C::EnemyCursed),
        ("mana_gained_on_attack_hit_vs_cursed_enemies", K::Unmodeled, M::Base, U::Flat, TM::MANA, C::EnemyCursed),
        ("projectiles_fork_chance_%_if_youve_dealt_melee_hit_recently", K::Unmodeled, M::Base, U::PercentPoints, TM::NONE, C::MeleeHitRecently),
        ("fire_damage_+%_if_fire_infusion_collected_last_8_seconds", K::Damage, M::Inc, U::PercentPoints, TM::FIRE, C::InfusionCollected(D::Fire)),
        ("cold_damage_+%_cold_infusion_collected_last_8_seconds", K::Damage, M::Inc, U::PercentPoints, TM::COLD, C::InfusionCollected(D::Cold)),
        ("lightning_damage_+%_if_lightning_infusion_collected_last_8_seconds", K::Damage, M::Inc, U::PercentPoints, TM::LIGHTNING, C::InfusionCollected(D::Lightning)),
        ("life_regeneration_per_minute_%_while_frozen", K::LifeRegen, M::Base, U::PerMinute, TM::NONE, C::WhileFrozen),
        ("mana_regeneration_rate_+%_while_shocked", K::ManaRegen, M::Inc, U::PercentPoints, TM::NONE, C::WhileShocked),
        ("movement_speed_+%_while_on_burning_chilled_shocked_ground", K::Speed, M::Inc, U::PercentPoints, TM::MOVE, C::OnElementalGround),
    ];
    for &(id, key, mode, unit, req, cond) in conds {
        reg.register_single(id, vec![mc(T::Player, key, mode, unit, req, cond)])?;
    }
    reg.register_single("attack_and_cast_speed_+%_during_flask_effect", vec![mc(T::Player, K::Speed, M::Inc, U::PercentPoints, TM::ATTACK, C::DuringFlask), mc(T::Player, K::Speed, M::Inc, U::PercentPoints, TM::SPELL, C::DuringFlask)])?;

    type PerRow<'a> = (&'a str, T, K, M, TM, Tag);
    let per_rows: &[PerRow<'_>] = &[
        ("projectile_damage_+%_per_power_charge", T::Player, K::Damage, M::Inc, TM::PROJECTILE, Tag::PerVar { var: V::PowerCharges, div: 1.0, cap: None }),
        ("chaos_damage_resistance_%_per_poison_stack", T::Player, K::Resist, M::Base, TM::CHAOS, Tag::PerVar { var: V::PoisonStacksOnEnemy, div: 1.0, cap: None }),
        ("damage_+%_per_poison_up_to_75%", T::Player, K::Damage, M::Inc, TM::NONE, Tag::PerVar { var: V::PoisonStacksOnEnemy, div: 1.0, cap: Some(75.0) }),
        ("movement_speed_+%_per_poison_up_to_50%", T::Player, K::Speed, M::Inc, TM::MOVE, Tag::PerVar { var: V::PoisonStacksOnEnemy, div: 1.0, cap: Some(50.0) }),
        ("damage_vs_cursed_enemies_per_enemy_curse_+%", T::Player, K::Damage, M::Inc, TM::NONE, Tag::PerVar { var: V::CursesOnEnemy, div: 1.0, cap: None }),
        ("attack_area_of_effect_+%_per_10_int", T::Player, K::AreaOfEffect, M::Inc, TM::ATTACK, Tag::PerStat { stat: SR::Intelligence, div: 10.0, cap: None }),
        ("attack_added_chaos_damage_%_of_maximum_life", T::Player, K::Damage, M::Base, TM::ATTACK | TM::CHAOS, Tag::PercentStat { stat: SR::MaxLife, cap: None }),
        ("attack_added_physical_damage_%_of_maximum_life", T::Player, K::Damage, M::Base, TM::ATTACK | TM::PHYS, Tag::PercentStat { stat: SR::MaxLife, cap: None }),
        ("attack_skills_have_added_lightning_damage_equal_to_%_of_maximum_mana", T::Player, K::Damage, M::Base, TM::ATTACK | TM::LIGHTNING, Tag::PercentStat { stat: SR::MaxMana, cap: None }),
        ("minion_damage_+%_per_different_command_skills_used_in_last_15_seconds", T::Minion, K::Damage, M::Inc, TM::MINION, Tag::PerVar { var: V::CommandSkillsUsedRecently, div: 1.0, cap: None }),
        ("local_hand_wraps_evasion_rating_per_2_levels", T::Player, K::Evasion, M::Base, TM::NONE, Tag::PerStat { stat: SR::Level, div: 2.0, cap: None }),
        ("local_hand_wraps_energy_shield_per_2_levels", T::Player, K::EnergyShield, M::Base, TM::NONE, Tag::PerStat { stat: SR::Level, div: 2.0, cap: None }),
        ("maximum_life_+%_per_equipped_corrupted_item", T::Player, K::Life, M::Inc, TM::NONE, Tag::PerVar { var: V::CorruptedItems, div: 1.0, cap: None }),
        ("spirit_+%_per_equipped_corrupted_item", T::Player, K::Spirit, M::Inc, TM::NONE, Tag::PerVar { var: V::CorruptedItems, div: 1.0, cap: None }),
        ("maximum_life_+%_per_stackable_unique_jewel", T::Player, K::Life, M::Inc, TM::NONE, Tag::PerVar { var: V::GrandSpectrumCount, div: 1.0, cap: None }),
    ];
    for (id, target, key, mode, req, tag) in per_rows {
        let unit = if matches!(mode, M::Base) && matches!(key, K::Evasion | K::EnergyShield) {
            U::Flat
        } else {
            U::PercentPoints
        };
        reg.register_single(*id, vec![mt(*target, *key, *mode, unit, *req, vec![tag.clone()])])?;
    }
    reg_conv(
        reg,
        "pyromantic_pact_all_damage_%_to_gain_as_fire_to_grant_to_non_channelling_spells_per_100_current_mana",
        TM::SPELL,
        (None, D::Fire),
        true,
        vec![Tag::PerStat {
            stat: SR::MaxMana,
            div: 100.0,
            cap: None,
        }],
    )
}

fn register_stage1_skill_stress_bindings(reg: &mut BindingRegistry) -> Result<(), String> {
    reg.register_multi(
        vec![
            "ignite_effect_+%_final_against_frozen_enemies".into(),
            "support_frostfire_ignite_effect_+%_final_per_freeze_consumption".into(),
        ],
        vec![EffectOp::Mod {
            target: T::SupportedSkill,
            key: K::AilmentEffect,
            mode: M::GroupedMore(1),
            unit: U::PercentPoints,
            req: TM::IGNITE,
            exc: TM::NONE,
            expr: ValueExpr::BasePlusPerVar {
                base_slot: 0,
                per_slot: 1,
                var: V::FreezeConsumed,
            },
            tags: vec![Tag::Cond(C::EnemyFrozen, false)],
        }],
    )?;
    reg.register_single(
        "rally_allies_in_presence_gain_%_of_main_hand_weapon_damage",
        vec![EffectOp::CrossActorSnapshot {
            from_target: T::SelfItem,
            to_target: T::AlliesInPresence,
            ratio_slot: 0,
            tags: vec![],
        }],
    )?;
    reg.register_single(
        "dark_effigy_fires_projectile_per_chaos_dot_on_enemy",
        vec![EffectOp::Plugin {
            id: PluginId::DarkEffigyTargetCount,
            stage: StageId::PostHit,
        }],
    )?;
    reg_all(
        reg,
        T::SupportedSkill,
        &[
            (
                "support_damage_+%_final",
                K::Damage,
                M::More,
                U::PercentPoints,
                TM::NONE,
            ),
            (
                "support_attack_damage_+%_final",
                K::Damage,
                M::More,
                U::PercentPoints,
                TM::ATTACK,
            ),
            (
                "support_spell_damage_+%_final",
                K::Damage,
                M::More,
                U::PercentPoints,
                TM::SPELL,
            ),
            (
                "support_elemental_damage_+%_final",
                K::Damage,
                M::More,
                U::PercentPoints,
                TM::ATTACK | TM::ELEM,
            ),
            (
                "support_melee_physical_damage_+%_final",
                K::Damage,
                M::More,
                U::PercentPoints,
                TM::MELEE | TM::PHYS,
            ),
            (
                "support_projectile_damage_+%_final",
                K::Damage,
                M::More,
                U::PercentPoints,
                TM::PROJECTILE,
            ),
            (
                "support_attack_speed_+%_final",
                K::Speed,
                M::More,
                U::PercentPoints,
                TM::ATTACK,
            ),
            (
                "support_cast_speed_+%_final",
                K::Speed,
                M::More,
                U::PercentPoints,
                TM::SPELL,
            ),
            (
                "support_critical_strike_chance_+%_final",
                K::CritChance,
                M::More,
                U::PercentPoints,
                TM::NONE,
            ),
            (
                "support_critical_strike_multiplier_+",
                K::CritMult,
                M::Base,
                U::PercentPoints,
                TM::NONE,
            ),
        ],
    )
}

fn register_audited_no_combat_stats(reg: &mut BindingRegistry) -> Result<(), String> {
    const S0: &[&str] = &[
        "dummy_stat_display_nothing",
        "base_item_found_rarity_+%",
        "gold_+%_from_enemies",
        "light_radius_+%",
        "experience_gain_+%",
        "dodge_roll_base_travel_distance",
        "fish_quantity_+%",
        "fish_rarity_+%",
        "fishing_hook_type",
        "fishing_line_strength_+%",
        "fishing_lure_type",
        "fishing_pool_consumption_+%",
        "fishing_range_+%",
        "map_extra_content_weighting",
        "map_item_drop_quantity_+%",
        "map_num_extra_invasion_bosses",
        "essence_abyss_guaranteed_pick",
        "local_force_corruption_outcome_two_enchants",
        // Audited S0 skill geometry / animation / action-movement / crafting metadata (Family 5)
        "active_skill_base_area_of_effect_radius",
        "active_skill_base_secondary_area_of_effect_radius",
        "active_skill_base_tertiary_area_of_effect_radius",
        "movement_speed_+%_final_while_performing_action",
        "movement_speed_acceleration_+%_per_second_while_performing_action",
        "movement_speed_while_performing_action_locked_duration_%",
        "skill_desired_amount_override",
        "melee_conditional_step_distance",
        "skill_specific_stat_description_mode",
        "attack_maximum_action_distance_+",
        "base_melee_dash_range",
        "active_skill_override_turn_duration_ms",
        "action_allowed_queue_time_override_ms",
        "action_required_target_facing_angle_tolerance_degrees",
        "knockback_distance_+%",
        "base_knockback_distance",
        "generic_knockback_distance_limit",
        "skill_disabled_unless_cloned",
        "skill_fragment_min_firing_distance",
        "skill_fragment_max_firing_distance",
        "skill_fragment_firing_cone_angle",
        "display_minion_monster_type",
        "channel_end_duration_as_%_of_use_time",
        "channel_start_duration_as_%_of_use_time",
        "channel_start_lock_cancelling_of_attack_time_%",
        "active_skill_projectile_speed_+%_variation_final",
        "active_skill_projectile_speed_+%_variation_final_if_multiple_projectiles",
        "spell_maximum_action_distance_+%",
        "melee_dash_placement_added_range",
        "command_minion_skill_index_offset",
        "fixed_projectile_spread",
        "base_totem_range",
        "base_osm_duration",
        "dps_display_statset_index",
        "global_item_attribute_requirements_+%",
        "global_weapon_attribute_requirements_+%",
        "local_attribute_requirements_+%",
        "weapon_swap_speed_+%",
        "num_charm_slots",
        "num_additional_skill_slots",
        "enable_third_weapon_set",
        "titan_expanded_main_inventory",
        "dummy_master_at_arms_warband_required",
        "dummy_display_stat_rune_create_jewel_socket",
        "dummy_display_weaponmaster_culture",
        "dummy_stat_zarokhs_gift_jewel_slot",
        "soul_core_cannot_roll_no_outcome_with_corruption",
        "display_can_take_character_start_point",
        "map_reliquary_set",
        "local_maximum_prefixes_allowed_+",
        "local_maximum_suffixes_allowed_+",
        "local_has_X_sockets",
        "local_level_requirement_override",
        "local_item_max_sockets_+",
        "local_charm_slots",
        "local_item_can_be_instilled",
        "local_can_have_additional_crafted_mods",
        "local_no_attribute_requirements",
        "global_equipment_no_attribute_requirements",
        "local_ring_duplicate_other_ring",
        "presence_area_+%",
        "unique_double_presence_radius",
        "remnant_pickup_range_+%",
        "local_flask_use_on_affected_by_freeze",
        "local_flask_use_on_affected_by_slow",
        "local_flask_use_on_affected_by_ignite",
        "local_flask_use_on_affected_by_bleed",
        "local_flask_use_on_affected_by_shock",
        "local_flask_use_on_chaos_damage_taken",
        "local_flask_use_on_poisoned",
        "local_flask_use_on_dealing_critical_strike",
        "local_flask_use_on_stunned",
        "local_flask_use_on_killing_rare_or_unique_enemy",
    ];
    for &id in S0 {
        reg.register_single(id, vec![EffectOp::NoCombatEffect])?;
    }
    Ok(())
}
