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
                format!("local_minimum_added_{e}_damage_per_player_level"),
                format!("local_maximum_added_{e}_damage_per_player_level"),
            ),
            T::SelfItem,
            TM::ATTACK,
            dt,
            vec![Tag::PerStat {
                stat: SR::Level,
                div: 1.0,
                cap: None,
            }],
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
            "skill_buff_grants_jagged_edge_melee_attack_minimum_added_physical_damage",
            "skill_buff_grants_jagged_edge_melee_attack_maximum_added_physical_damage",
        ),
        T::Player,
        TM::ATTACK | TM::MELEE,
        D::Physical,
        vec![Tag::PerVar {
            var: V::JaggedEdges,
            div: 1.0,
            cap: None,
        }],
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
        ("local_life_gain_per_target", K::LifeGainOnHit, M::Base, U::Flat, TM::LIFE),
        ("local_life_leech_from_physical_damage_permyriad", K::LifeLeechAmount, M::Base, U::Permyriad, TM::LIFE | TM::PHYS),
        ("local_mana_leech_from_physical_damage_permyriad", K::LifeLeechAmount, M::Base, U::Permyriad, TM::MANA | TM::PHYS),
        ("local_base_stun_duration_+%", K::StunBuildup, M::Inc, U::PercentPoints, TM::NONE),
        ("local_hit_damage_stun_multiplier_+%", K::StunBuildup, M::Inc, U::PercentPoints, TM::NONE),
    ])?;
    reg.register_single("local_additional_attack_chain_chance_%", vec![
        mt(T::Player, K::ProjectileChains, M::Base, U::Flat, TM::ATTACK | TM::PROJECTILE, vec![Tag::Scale(0.01)]),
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
        ("attack_crit_chance_override_%", K::BaseCritChance, M::Override, U::PercentPoints, TM::ATTACK),
        ("fire_spell_additional_critical_strike_chance_permyriad", K::BaseCritChance, M::Base, U::Permyriad, TM::SPELL),
        ("accuracy_rating", K::Accuracy, M::Base, U::Flat, TM::NONE),
        ("reduce_enemy_elemental_resistance_%", K::Penetration, M::Base, U::PercentPoints, TM::ELEM),
        ("base_penetrate_elemental_resistances_%", K::Penetration, M::Base, U::PercentPoints, TM::ELEM),
        ("base_attack_damage_penetrates_elemental_resist_%", K::Penetration, M::Base, U::PercentPoints, TM::ATTACK | TM::ELEM),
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
        ("number_of_additional_curses_allowed", K::Unmodeled, M::Base, U::Flat, TM::CURSE),
        ("curse_delay_+%", K::SkillDuration, M::Inc, U::PercentPoints, TM::CURSE),
        ("mark_effect_+%", K::MarkEffect, M::Inc, U::PercentPoints, TM::MARK),
        ("mark_skill_duration_+%", K::SkillDuration, M::Inc, U::PercentPoints, TM::MARK),
        ("mark_use_speed_+%", K::Speed, M::Inc, U::PercentPoints, TM::MARK),
        ("marked_enemy_damage_taken_+%", K::EnemyDamageTaken, M::Inc, U::PercentPoints, TM::MARK),
        ("your_marks_spread_to_a_nearby_enemies_on_consume_%_chance", K::Unmodeled, M::Base, U::PercentPoints, TM::NONE),
        ("base_cooldown_speed_+%", K::CooldownRecovery, M::Inc, U::PercentPoints, TM::NONE),
        ("base_spell_cooldown_speed_+%", K::CooldownRecovery, M::Inc, U::PercentPoints, TM::SPELL),
        ("grenade_skill_cooldown_speed_+%", K::CooldownRecovery, M::Inc, U::PercentPoints, TM::GRENADE),
        ("grenade_skill_cooldown_count_+", K::CooldownUses, M::Base, U::Flat, TM::GRENADE),
        ("added_cooldown_count_if_not_instant", K::CooldownUses, M::Base, U::Flat, TM::NONE),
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
        ("base_chance_to_pierce_%", K::ProjectileChains, M::Base, U::PercentPoints, TM::PROJECTILE),
        ("projectile_base_number_of_targets_to_pierce", K::ProjectileChains, M::Base, U::Flat, TM::PROJECTILE),
        ("base_additional_chain_chance_%", K::ProjectileChains, M::Base, U::PercentPoints, TM::PROJECTILE),
        ("projectile_chance_to_chain_1_extra_time_from_terrain_%", K::ProjectileChains, M::Base, U::PercentPoints, TM::PROJECTILE),
        ("chance_to_fork_extra_projectile_%", K::ProjectileChains, M::Base, U::PercentPoints, TM::PROJECTILE),
        ("projectile_chance_to_fork_%", K::ProjectileChains, M::Base, U::PercentPoints, TM::PROJECTILE),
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
        ("warcry_monster_power_+%", K::WarcryPower, M::Inc, U::PercentPoints, TM::WARCRY),
        ("warcry_empowers_next_x_melee_attacks", K::ExertedAttacks, M::Base, U::Flat, TM::WARCRY),
        ("skill_additional_fissure_chance_%", K::FissureChance, M::Base, U::PercentPoints, TM::SLAM),
        ("physical_damage_to_return_to_melee_attacker", K::Thorns, M::Base, U::Flat, TM::THORNS),
        ("enemies_explode_on_kill", K::Unmodeled, M::Flag, U::Flat, TM::NONE),
        ("explode_burning_enemies_for_10%_life_as_fire_on_kill_chance_%", K::Unmodeled, M::Base, U::PercentPoints, TM::FIRE),
        ("explode_enemies_for_10%_life_as_physical_on_kill_chance_%", K::Unmodeled, M::Base, U::PercentPoints, TM::PHYS),
        ("explode_enemies_for_25%_life_as_chaos_on_kill_chance_%", K::Unmodeled, M::Base, U::PercentPoints, TM::CHAOS),
        ("shapeshift_form_stats_effect_+%", K::BuffEffect, M::Inc, U::PercentPoints, TM::SHAPESHIFT),
        ("archon_duration_+%", K::SkillDuration, M::Inc, U::PercentPoints, TM::ARCHON),
        ("archon_effect_on_you_+%", K::ArchonEffect, M::Inc, U::PercentPoints, TM::ARCHON),
        ("archon_effect_on_you_+%_final_from_passive", K::ArchonEffect, M::More, U::PercentPoints, TM::ARCHON),
        ("arcane_surge_effect_on_self_+%", K::BuffEffect, M::Inc, U::PercentPoints, TM::ARCANE_SURGE),
        ("base_slow_potency_+%", K::SlowPotency, M::Inc, U::PercentPoints, TM::NONE),
        ("debuff_time_passed_+%", K::SkillDuration, M::Inc, U::PercentPoints, TM::NONE),
        ("created_remnants_have_%_chance_to_duplicate_pick_up_results", K::RemnantEffect, M::Inc, U::PercentPoints, TM::NONE),
        ("additional_maximum_infusion_stacks", K::ComboInfusionBonus, M::Base, U::Flat, TM::NONE),
        ("maximum_lightning_infusion_stacks", K::ComboInfusionBonus, M::Base, U::Flat, TM::NONE),
        ("surpassing_chance_%_to_gain_1_puppeteer_stack_on_using_command_skill", K::Unmodeled, M::Base, U::PercentPoints, TM::MINION),
        ("max_puppet_master_stacks_+", K::Unmodeled, M::Base, U::Flat, TM::MINION),
        ("additional_combo_gain_chance_%", K::ComboInfusionBonus, M::Base, U::PercentPoints, TM::NONE),
        ("gain_X_glory_when_an_enemy_is_killed", K::GloryGen, M::Base, U::Flat, TM::BANNER),
        ("glory_generation_+%", K::GloryGen, M::Inc, U::PercentPoints, TM::BANNER),
        ("chance_to_retain_40%_of_glory_on_use_%", K::GloryGen, M::Inc, U::PercentPoints, TM::GLORY),
        ("on_banner_expiry_recover_%_of_required_glory", K::GloryGen, M::Inc, U::PercentPoints, TM::BANNER),
        ("skill_glory_gain_per_2_seconds", K::GloryGen, M::Base, U::Flat, TM::GLORY),
        ("active_skill_generates_X_glory_per_boosted_skill_use", K::GloryGen, M::Base, U::Flat, TM::GLORY),
        ("gain_x_rage_when_hit", K::RageOnHit, M::Base, U::Flat, TM::NONE),
        ("gain_x_rage_on_melee_hit", K::RageOnHit, M::Base, U::Flat, TM::MELEE),
        ("rage_skip_consume_chance_%", K::RageOnHit, M::Inc, U::PercentPoints, TM::NONE),
        ("rage_loss_delay_ms_+", K::SkillDuration, M::Base, U::Milliseconds, TM::NONE),
        ("base_maximum_seals_for_skill", K::Unmodeled, M::Base, U::Flat, TM::SPELL),
        ("seal_gain_frequency_+%", K::Unmodeled, M::Inc, U::PercentPoints, TM::SPELL),
        ("max_frenzy_charges", K::MaxCharges, M::Base, U::Flat, TM::FRENZY),
        ("max_power_charges", K::MaxCharges, M::Base, U::Flat, TM::POWER),
        ("max_endurance_charges", K::MaxCharges, M::Base, U::Flat, TM::ENDURANCE),
        ("charge_skip_consume_chance_%", K::ChargeGenChance, M::Base, U::PercentPoints, TM::NONE),
        ("chance_%_to_double_effect_of_removing_charges", K::ChargeGenChance, M::Base, U::PercentPoints, TM::NONE),
        ("chance_to_gain_1_more_random_charge_%", K::ChargeGenChance, M::Base, U::PercentPoints, TM::NONE),
        ("add_power_charge_on_critical_strike_%", K::ChargeGenChance, M::Base, U::PercentPoints, TM::NONE),
        ("chance_to_gain_1_more_endurance_charge_%", K::ChargeGenChance, M::Base, U::PercentPoints, TM::NONE),
        ("chance_to_gain_1_more_frenzy_charge_%", K::ChargeGenChance, M::Base, U::PercentPoints, TM::NONE),
        ("chance_to_gain_1_more_power_charge_%", K::ChargeGenChance, M::Base, U::PercentPoints, TM::NONE),
        ("chance_to_gain_power_charge_on_stun_%", K::ChargeGenChance, M::Base, U::PercentPoints, TM::NONE),
        ("power_charge_on_block_%_chance", K::ChargeGenChance, M::Base, U::PercentPoints, TM::NONE),
        ("power_frenzy_or_endurance_charge_on_kill_%", K::ChargeGenChance, M::Base, U::PercentPoints, TM::NONE),
        ("chance_%_to_gain_archon_of_nature_on_overgrowing_plant", K::Unmodeled, M::Base, U::PercentPoints, TM::ARCHON),
        ("chance_%_to_gain_archon_of_undeath_when_you_create_an_offering", K::Unmodeled, M::Base, U::PercentPoints, TM::ARCHON),
        ("chance_to_not_consume_infusion_%_if_lost_archon_in_past_6_seconds", K::Unmodeled, M::Base, U::PercentPoints, TM::ARCHON),
        ("base_movement_velocity_+%", K::Speed, M::Inc, U::PercentPoints, TM::MOVE),
        ("sprint_movement_speed_+%", K::Speed, M::Inc, U::PercentPoints, TM::SPRINT),
        ("movement_speed_penalty_+%_while_performing_action", K::Speed, M::Inc, U::PercentPoints, TM::MOVE),
        ("invocation_skill_maximum_energy_+%", K::MetaEnergyGen, M::Inc, U::PercentPoints, TM::TRIGGERED),
        ("bell_hit_limit", K::Unmodeled, M::Base, U::Flat, TM::TOTEM),
        ("elemental_skill_limit_+", K::Unmodeled, M::Base, U::Flat, TM::TOTEM),
        ("base_number_of_essence_spirits_allowed", K::Unmodeled, M::Base, U::Flat, TM::MINION),
        ("base_number_of_shades_limit_+", K::Unmodeled, M::Base, U::Flat, TM::MINION),
        ("local_non_unique_item_explicit_prefix_mod_magnitudes_+%", K::Unmodeled, M::Inc, U::PercentPoints, TM::NONE),
        ("local_rune_effect_+%", K::Unmodeled, M::Inc, U::PercentPoints, TM::NONE),
        ("local_additional_charm_slots", K::Unmodeled, M::Base, U::Flat, TM::CHARM),
        ("charm_charges_gained_+%", K::CharmUtility, M::Inc, U::PercentPoints, TM::CHARM),
        ("charm_charges_used_+%", K::CharmUtility, M::Inc, U::NegatedPercent, TM::CHARM),
        ("base_avoid_chill_%", K::SelfAilmentAvoidance, M::Base, U::PercentPoints, TM::CHILL),
        ("base_avoid_freeze_%", K::SelfAilmentAvoidance, M::Base, U::PercentPoints, TM::FREEZE),
        ("base_avoid_ignite_%", K::SelfAilmentAvoidance, M::Base, U::PercentPoints, TM::IGNITE),
        ("base_avoid_shock_%", K::SelfAilmentAvoidance, M::Base, U::PercentPoints, TM::SHOCK),
        ("base_self_chill_duration_-%", K::SelfAilmentDuration, M::Inc, U::NegatedPercent, TM::CHILL),
        ("base_self_freeze_duration_-%", K::SelfAilmentDuration, M::Inc, U::NegatedPercent, TM::FREEZE),
        ("base_self_ignite_duration_-%", K::SelfAilmentDuration, M::Inc, U::NegatedPercent, TM::IGNITE),
        ("base_self_shock_duration_-%", K::SelfAilmentDuration, M::Inc, U::NegatedPercent, TM::SHOCK),
        ("base_all_ailment_duration_on_self_+%", K::SelfAilmentDuration, M::Inc, U::PercentPoints, TM::AILMENT),
        ("self_bleed_duration_+%", K::SelfAilmentDuration, M::Inc, U::PercentPoints, TM::BLEED),
        ("self_poison_duration_+%", K::SelfAilmentDuration, M::Inc, U::PercentPoints, TM::POISON),
        ("cannot_be_poisoned", K::SelfImmunity, M::Base, U::Flat, TM::POISON),
        ("base_immune_to_chill", K::SelfImmunity, M::Base, U::Flat, TM::CHILL),
        ("base_cannot_be_frozen", K::SelfImmunity, M::Base, U::Flat, TM::FREEZE),
        ("base_cannot_be_electrocuted", K::SelfImmunity, M::Base, U::Flat, TM::SHOCK),
        ("immune_to_maim", K::SelfImmunity, M::Base, U::Flat, TM::NONE),
        ("immune_to_hinder", K::SelfImmunity, M::Base, U::Flat, TM::NONE),
        ("immune_to_exposure", K::SelfImmunity, M::Base, U::Flat, TM::NONE),
        ("cannot_be_inflicted_by_corrupted_blood", K::SelfImmunity, M::Base, U::Flat, TM::BLEED),
        ("elemental_resistance_cannot_be_lowered_by_curses", K::SelfImmunity, M::Base, U::Flat, TM::NONE),
        ("self_take_no_extra_damage_from_critical_strikes", K::Flag(F::NoExtraCritDamageTaken), M::Flag, U::Flat, TM::NONE),
        ("you_count_as_low_life", K::Flag(F::AlwaysLowLife), M::Flag, U::Flat, TM::NONE),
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
        ("base_life_gained_on_enemy_death", K::LifeOnKillFlat, M::Base, U::Flat, TM::LIFE),
        ("base_mana_gained_on_enemy_death", K::ManaOnKillFlat, M::Base, U::Flat, TM::MANA),
        ("recover_%_maximum_life_on_kill", K::LifeOnKillPct, M::Base, U::PercentPoints, TM::LIFE),
        ("recover_%_maximum_mana_on_kill", K::ManaOnKillPct, M::Base, U::PercentPoints, TM::MANA),
        ("maximum_mana_%_gained_on_kill", K::ManaOnKillPct, M::Base, U::PercentPoints, TM::MANA),
        ("recover_mana_%_on_enemy_death_in_presence", K::ManaOnKillPct, M::Base, U::PercentPoints, TM::MANA),
        ("recover_life_%_on_enemy_death_in_presence", K::LifeOnKillPct, M::Base, U::PercentPoints, TM::LIFE),
        ("recover_maximum_life_on_enemy_killed_chance_%", K::LifeOnKillPct, M::Base, U::PercentPoints, TM::LIFE),
        ("base_life_gain_per_target", K::LifeGainOnHit, M::Base, U::Flat, TM::LIFE),
        ("life_gained_on_block", K::BlockRecovery, M::Base, U::Flat, TM::LIFE),
        ("recover_X_life_on_block", K::BlockRecovery, M::Base, U::Flat, TM::LIFE),
        ("mana_gained_on_block", K::BlockRecovery, M::Base, U::Flat, TM::MANA),
        ("mana_%_gained_on_block", K::BlockRecovery, M::Base, U::PercentPoints, TM::MANA),
        ("recover_X_ward_on_block", K::Ward, M::Base, U::Flat, TM::NONE),
        ("recover_X_ward_on_charm_use", K::Ward, M::Base, U::Flat, TM::NONE),
        ("restore_life_on_warcry_%", K::WarcryRecoveryPct, M::Base, U::PercentPoints, TM::WARCRY),
        ("recover_10%_of_maximum_mana_on_skill_use_%", K::Unmodeled, M::Base, U::PercentPoints, TM::MANA),
        ("mana_degeneration_%_per_minute_not_in_grace", K::ManaDegenPct, M::Base, U::PerMinute, TM::NONE),
        // Flask & Charm recovery, charges, guard & spirit mechanics
        ("flask_life_recovery_rate_+%", K::FlaskRecovery, M::Inc, U::PercentPoints, TM::FLASK | TM::LIFE),
        ("flask_mana_recovery_rate_+%", K::FlaskRecovery, M::Inc, U::PercentPoints, TM::FLASK | TM::MANA),
        ("flask_charges_gained_+%", K::FlaskChargesPerMin, M::Inc, U::PercentPoints, TM::FLASK),
        ("flask_charges_used_+%", K::FlaskRecovery, M::Inc, U::NegatedPercent, TM::FLASK),
        ("local_charges_used_+%", K::FlaskRecovery, M::Inc, U::NegatedPercent, TM::FLASK),
        ("local_charges_added_+%", K::FlaskChargesPerMin, M::Inc, U::PercentPoints, TM::FLASK),
        ("local_%_chance_to_gain_flask_charge_on_kill", K::FlaskChargeOnKillChance, M::Base, U::PercentPoints, TM::FLASK),
        ("local_flask_always_drinking", K::Flag(F::FlaskAlwaysActive), M::Flag, U::Flat, TM::NONE),
        ("unique_local_flask_recovers_no_mana", K::Flag(F::FlaskNoManaRecovery), M::Flag, U::Flat, TM::NONE),
        ("local_flask_gain_X_charges_every_minute", K::FlaskChargesPerMin, M::Base, U::PerMinute, TM::FLASK),
        ("local_flask_recovery_amount_%_to_recover_instantly", K::FlaskInstantPct, M::Base, U::PercentPoints, TM::FLASK),
        ("local_flask_recovers_instantly", K::FlaskInstantPct, M::Base, U::PercentPoints, TM::FLASK),
        ("generate_x_charges_for_any_flask_per_minute", K::FlaskChargesPerMin, M::Base, U::PerMinute, TM::FLASK),
        ("generate_x_charges_for_life_flasks_per_minute", K::FlaskChargesPerMin, M::Base, U::PerMinute, TM::FLASK | TM::LIFE),
        ("generate_x_charges_for_mana_flasks_per_minute", K::FlaskChargesPerMin, M::Base, U::PerMinute, TM::FLASK | TM::MANA),
        ("life_recovery_from_flasks_also_recovers_energy_shield", K::Flag(F::LifeFlaskRecoversEs), M::Flag, U::Flat, TM::NONE),
        ("additive_modifiers_to_mana_regeneration_also_apply_to_mana_flask_recovery_amount", K::Flag(F::ManaRegenToManaFlask), M::Flag, U::Flat, TM::NONE),
        ("generate_x_charges_for_charms_per_minute", K::Unmodeled, M::Base, U::PerMinute, TM::CHARM),
        ("cannot_use_charms", K::Flag(F::CannotUseCharms), M::Flag, U::Flat, TM::NONE),
        ("charm_energy_shield_recharge_starts_when_used", K::Flag(F::CharmStartsEsRecharge), M::Flag, U::Flat, TM::NONE),
        ("charm_gain_X_guard_for_duration", K::GuardPool, M::Base, U::Flat, TM::NONE),
        ("charm_recover_X_life_when_used", K::CharmRecovery, M::Base, U::Flat, TM::CHARM | TM::LIFE),
        ("charm_recover_X_mana_when_used", K::CharmRecovery, M::Base, U::Flat, TM::CHARM | TM::MANA),
        ("charm_ignite_ground_as_though_dealing_fire_damage_equal_to_x%_of_your_maximum_life_when_used", K::CharmIgniteGroundPct, M::Base, U::PercentPoints, TM::CHARM),
        ("charm_possesed_by_stag_spirit_for_x_seconds_when_used", K::CharmSpiritDuration, M::Base, U::Flat, TM::CHARM),
        ("charm_possesed_by_cat_spirit_for_x_seconds_when_used", K::CharmSpiritDuration, M::Base, U::Flat, TM::CHARM),
        ("charm_possesed_by_ox_spirit_for_x_seconds_when_used", K::CharmSpiritDuration, M::Base, U::Flat, TM::CHARM),
        ("charm_possesed_by_wolf_spirit_for_x_seconds_when_used", K::CharmSpiritDuration, M::Base, U::Flat, TM::CHARM),
        ("charm_possesed_by_bear_spirit_for_x_seconds_when_used", K::CharmSpiritDuration, M::Base, U::Flat, TM::CHARM),
        ("charm_possesed_by_boar_spirit_for_x_seconds_when_used", K::CharmSpiritDuration, M::Base, U::Flat, TM::CHARM),
        ("charm_possesed_by_fox_spirit_for_x_seconds_when_used", K::CharmSpiritDuration, M::Base, U::Flat, TM::CHARM),
        ("charm_possesed_by_monkey_spirit_for_x_seconds_when_used", K::CharmSpiritDuration, M::Base, U::Flat, TM::CHARM),
        ("charm_possesed_by_owl_spirit_for_x_seconds_when_used", K::CharmSpiritDuration, M::Base, U::Flat, TM::CHARM),
        ("charm_possesed_by_primate_spirit_for_x_seconds_when_used", K::CharmSpiritDuration, M::Base, U::Flat, TM::CHARM),
        ("charm_possesed_by_rabbit_spirit_for_x_seconds_when_used", K::CharmSpiritDuration, M::Base, U::Flat, TM::CHARM),
        ("charm_possesed_by_serpent_spirit_for_x_seconds_when_used", K::CharmSpiritDuration, M::Base, U::Flat, TM::CHARM),
        ("enemy_extra_damage_rolls_chance_%", K::EnemyUnluckyDamageChance, M::Base, U::PercentPoints, TM::NONE),
        // Real defence/threshold/mitigation stats
        ("base_block_%_damage_taken", K::BlockDamageTakenPct, M::Base, U::PercentPoints, TM::NONE),
        ("base_all_damage_bypass_energy_shield_%", K::EsBypassPct, M::Base, U::PercentPoints, TM::NONE),
        ("chaos_damage_reduction_%_from_evasion_rating", K::ChaosDrFromEvasion, M::Base, U::PercentPoints, TM::CHAOS),
        ("x%_of_armour_applies_to_elemental_damage_per_elemental_resistance_below_50%", K::ArmourToElemPerLowRes, M::Base, U::PercentPoints, TM::NONE),
        ("ward_+_per_armour_and_evasion_rating_on_body_armour", K::WardFromBodyDef, M::Base, U::Flat, TM::BODY_ARMOUR),
        ("ward_+_per_maximum_energy_shield_on_body_armour", K::WardFromBodyDef, M::Base, U::Flat, TM::ES),
        ("elemental_damage_resistance_+%", K::Resist, M::Inc, U::PercentPoints, TM::ELEM),
        ("base_deflection_rating_%_of_armour", K::DeflectionFromArmour, M::Base, U::PercentPoints, TM::NONE),
        ("add_%_base_armour_on_equipment_to_stun_threshold", K::ArmourToStunThreshold, M::Base, U::PercentPoints, TM::NONE),
        ("evasion_rating_%_to_gain_as_ailment_threshold", K::EvasionToAilmentThreshold, M::Base, U::PercentPoints, TM::NONE),
        ("witch_passive_maximum_lightning_damage_+%_final", K::DamageMax, M::More, U::PercentPoints, TM::LIGHTNING),
        ("gain_X_rage_on_ignite_hit", K::RageOnHit, M::Base, U::Flat, TM::NONE),
        ("banners_gain_X_glory_per_second", K::GloryGen, M::Base, U::Flat, TM::BANNER),
        ("base_mana_cost_efficiency_+%_of_mark_skills", K::ManaCostEfficiency, M::Inc, U::PercentPoints, TM::MARK),
        ("enemies_in_presence_elemental_damage_resisted_by_lowest_elemental_resistance", K::Flag(F::EnemyLowestElemRes), M::Flag, U::Flat, TM::NONE),
        ("fully_broken_armour_and_sundered_armour_you_inflict_also_applies_to_fire_damage", K::Flag(F::BrokenArmourAppliesToFire), M::Flag, U::Flat, TM::NONE),
        ("physical_damage_is_lucky", K::Flag(F::LuckyDamage), M::Flag, U::Flat, TM::PHYS),
        ("chaos_damage_can_freeze", K::Flag(F::ChaosCanFreeze), M::Flag, U::Flat, TM::NONE),
        ("critical_strikes_ignore_positive_elemental_resistances", K::Flag(F::CritIgnorePositiveElemRes), M::Flag, U::Flat, TM::ELEM),
        ("gain_%_of_damage_as_physical_per_20_life_cost_up_to_40_%", K::LifeCostDamagePct, M::Inc, U::PercentPoints, TM::NONE),
        ("attack_added_physical_damage_%_of_life_cost", K::LifeCostDamagePct, M::Base, U::PercentPoints, TM::ATTACK),
        ("melee_range_+_with_sword", K::MeleeRange, M::Base, U::Flat, TM::SWORD),
        ("melee_range_+_with_two_handed", K::MeleeRange, M::Base, U::Flat, TM::TWO_HAND),
        ("melee_hit_damage_stun_multiplier_+%", K::StunBuildup, M::Inc, U::PercentPoints, TM::MELEE),
        ("daze_magnitude_+%", K::StunBuildup, M::Inc, U::PercentPoints, TM::NONE),
        ("sunder_armor_break_extra_magnitude", K::ArmourBreakAmount, M::Inc, U::PercentPoints, TM::NONE),
        ("damage_+%_with_herald_skills", K::Damage, M::Inc, U::PercentPoints, TM::HERALD),
        ("active_skill_area_of_effect_radius_+%_final", K::AreaOfEffect, M::More, U::PercentPoints, TM::NONE),
        ("support_upheaval_area_of_effect_+%_final", K::AreaOfEffect, M::More, U::PercentPoints, TM::NONE),
        ("your_aftershock_area_of_effect_+%", K::AreaOfEffect, M::Inc, U::PercentPoints, TM::SLAM),
        ("fissure_skill_duration_+%", K::SkillDuration, M::Inc, U::PercentPoints, TM::NONE),
        ("pin_duration_+%", K::SkillDuration, M::Inc, U::PercentPoints, TM::NONE),
        ("parry_duration_ms_+", K::SkillDuration, M::Base, U::Milliseconds, TM::NONE),
        ("banner_buff_lingers_for_X_seconds_after_leaving_area", K::SkillDuration, M::Base, U::Flat, TM::BANNER),
        ("support_ice_bite_base_buff_duration", K::SkillDuration, M::Base, U::Milliseconds, TM::NONE),
        ("support_ice_bite_vs_unique_buff_duration_+%_final", K::SkillDuration, M::More, U::PercentPoints, TM::NONE),
        ("support_dominus_grasp_chain_count_+%_final", K::ProjectileChains, M::More, U::PercentPoints, TM::PROJECTILE),
        ("master_at_arms_restraint_rage_effect_+%_final", K::BuffEffect, M::More, U::PercentPoints, TM::RAGE),
        ("shock_effect_+%_with_critical_strikes", K::CritAilmentEffect, M::Inc, U::PercentPoints, TM::SHOCK),
        ("leech_%_blood_loss_of_target_on_kill", K::LifeLeechAmount, M::Inc, U::PercentPoints, TM::LIFE),
        ("titan_maximum_life_+%_final", K::Life, M::More, U::PercentPoints, TM::NONE),
        ("base_intimidate_effect_+%", K::IntimidateEffect, M::Inc, U::PercentPoints, TM::NONE),
        ("arrow_base_number_of_targets_to_pierce", K::ProjectileChains, M::Base, U::Flat, TM::BOW | TM::PROJECTILE),
    ])?;
    reg.register_single(
        "resolute_technique",
        vec![
            mflag(T::Player, F::AlwaysHit, TM::NONE, vec![]),
            mflag(T::Player, F::CannotCrit, TM::NONE, vec![]),
        ],
    )?;
    reg.register_single(
        "damage_+%_per_5_of_your_lowest_attribute",
        vec![mt(
            T::Player,
            K::Damage,
            M::Inc,
            U::PercentPoints,
            TM::NONE,
            vec![Tag::PerStat {
                stat: SR::LowestAttribute,
                div: 5.0,
                cap: None,
            }],
        )],
    )?;
    reg.register_single("ascendancy_titan_damage_reduction_rating_from_body_armour_+%_final", vec![
        mt(T::Player, K::Armour, M::Base, U::Flat, TM::NONE, vec![Tag::PercentStat { stat: SR::BodyArmour, cap: None }]),
    ])?;
    reg.register_single("maximum_life_mana_and_energy_shield_+%", vec![
        m(T::Player, K::Life, M::Inc, U::PercentPoints, TM::NONE),
        m(T::Player, K::Mana, M::Inc, U::PercentPoints, TM::NONE),
        m(T::Player, K::EnergyShield, M::Inc, U::PercentPoints, TM::NONE),
    ])?;
    reg.register_single("charm_gain_onslaught_during_effect", vec![
        EffectOp::Mod { target: T::Player, key: K::Speed, mode: M::Inc, unit: U::PercentPoints, req: TM::NONE, exc: TM::NONE, expr: ValueExpr::Const(20.0), tags: vec![Tag::Cond(C::CharmActive, false)] },
        EffectOp::Mod { target: T::Player, key: K::MovementSpeed, mode: M::Inc, unit: U::PercentPoints, req: TM::NONE, exc: TM::NONE, expr: ValueExpr::Const(10.0), tags: vec![Tag::Cond(C::CharmActive, false)] },
    ])?;
    reg.register_single("charm_defend_with_double_armour_during_effect", vec![
        mflag(T::Player, F::DefendWithDoubleArmour, TM::NONE, vec![Tag::Cond(C::CharmActive, false)]),
    ])?;
    reg.register_single("charm_create_consecrated_ground_when_used", vec![
        EffectOp::Mod { target: T::Player, key: K::LifeRegenPct, mode: M::Base, unit: U::PercentPoints, req: TM::NONE, exc: TM::NONE, expr: ValueExpr::Const(5.0), tags: vec![Tag::Cond(C::CharmActive, false)] },
    ])?;
    reg.register_single("charm_enemies_extra_damage_rolls_with_lightning_damage_during_effect", vec![
        EffectOp::Mod { target: T::Player, key: K::EnemyUnluckyDamageChance, mode: M::Base, unit: U::PercentPoints, req: TM::CHARM, exc: TM::NONE, expr: ValueExpr::Const(100.0), tags: vec![Tag::Cond(C::CharmActive, false)] },
    ])?;
    reg.register_single("enemies_in_presence_have_exposure", vec![
        EffectOp::Mod { target: T::Enemy, key: K::EnemyResist, mode: M::Base, unit: U::PercentPoints, req: TM::ELEM, exc: TM::NONE, expr: ValueExpr::Const(-20.0), tags: vec![] },
    ])?;
    reg.register_single("freeze_applies_cold_resistance_+", vec![
        mc(T::Enemy, K::EnemyResist, M::Base, U::PercentPoints, TM::COLD, C::EnemyFrozen),
    ])?;
    reg.register_single("hits_ignore_elemental_resistances_vs_frozen_enemies", vec![
        mflag(T::Player, F::IgnorePositiveElemRes, TM::ELEM, vec![Tag::Cond(C::EnemyFrozen, false)]),
    ])?;
    reg.register_single("lightning_damage_is_lucky_against_electrocuted_enemies", vec![
        mflag(T::Player, F::LuckyDamage, TM::LIGHTNING, vec![Tag::Cond(C::EnemyElectrocuted, false)]),
    ])?;
    reg.register_single("non_skill_cold_damage_%_to_gain_as_fire_vs_frozen_enemies", vec![EffectOp::ConvertOrGain {
        target: T::Player, from: Some(D::Cold), to: D::Fire, is_gain: true, pct_slot: 0,
        req: TM::NONE, exc: TM::NONE, tags: vec![Tag::Cond(C::EnemyFrozen, false)],
    }])?;
    reg.register_single("non_skill_physical_damage_%_to_convert_to_fire_with_bear_skills", vec![EffectOp::ConvertOrGain {
        target: T::Player, from: Some(D::Physical), to: D::Fire, is_gain: false, pct_slot: 0,
        req: TM::SHAPESHIFT, exc: TM::NONE, tags: vec![],
    }])?;
    reg.register_single("grant_unholy_might_to_self_while_not_on_low_mana", vec![EffectOp::ConvertOrGain {
        target: T::Player, from: None, to: D::Chaos, is_gain: true, pct_slot: 0,
        req: TM::NONE, exc: TM::NONE, tags: vec![Tag::Cond(C::OnLowMana, true), Tag::Scale(30.0)],
    }])?;
    reg.register_single("stun_and_ailment_threshold_+%_while_surrounded", vec![
        mc(T::Player, K::StunThreshold, M::Inc, U::PercentPoints, TM::NONE, C::WhileSurrounded),
        mc(T::Player, K::AilmentThreshold, M::Inc, U::PercentPoints, TM::NONE, C::WhileSurrounded),
    ])?;
    reg.register_single("ailment_threshold_+_from_lowest_of_base_boots_evasion_rating_and_armour", vec![
        mt(T::Player, K::AilmentThreshold, M::Base, U::Flat, TM::NONE, vec![Tag::PercentStat { stat: SR::BootsMinArmourEvasion, cap: None }]),
    ])?;
    reg.register_single("gain_%_of_armour_on_equipped_items_as_guard_for_8_seconds_every_8_seconds", vec![
        mt(T::Player, K::GuardPool, M::Base, U::Flat, TM::NONE, vec![Tag::PercentStat { stat: SR::Armour, cap: None }]),
    ])?;
    reg.register_single("combo_finisher_damage_+%_up_to_40%", vec![
        mt(T::Player, K::Damage, M::Inc, U::PercentPoints, TM::NONE, vec![Tag::PerVar { var: V::Combo, div: 1.0, cap: Some(40.0) }]),
    ])?;
    Ok(())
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
        ("minions_are_gigantic_if_have_revived_recently", K::Unmodeled, M::Flag, U::Flat, TM::MINION),
        ("temporary_minion_limit_+", K::Unmodeled, M::Base, U::Flat, TM::MINION),
        ("base_minion_duration_+%", K::SkillDuration, M::Inc, U::PercentPoints, TM::MINION),
    ])?;
    reg.register_single("minions_are_gigantic", vec![
        EffectOp::Mod { target: T::Minion, key: K::Life, mode: M::More, unit: U::PercentPoints, req: TM::MINION, exc: TM::NONE, expr: ValueExpr::Const(20.0), tags: vec![] },
        EffectOp::Mod { target: T::Minion, key: K::Damage, mode: M::More, unit: U::PercentPoints, req: TM::MINION, exc: TM::NONE, expr: ValueExpr::Const(20.0), tags: vec![] },
    ])?;
    reg_all(reg, T::AlliesInPresence, &[
        ("allies_in_presence_life_regeneration_rate_per_minute", K::LifeRegen, M::Base, U::PerMinute, TM::NONE),
        ("allies_in_presence_life_regeneration_rate_per_minute_equal_to_their_maximum_life_%", K::LifeRegenPct, M::Base, U::PerMinute, TM::NONE),
        ("allies_in_presence_movement_speed_+%", K::MovementSpeed, M::Inc, U::PercentPoints, TM::MOVE),
        ("companion_chance_to_poison_on_hit_%", K::AilmentChance, M::Base, U::PercentPoints, TM::MINION | TM::POISON),
        ("total_base_life_regeneration_rate_per_minute_%_granted_to_allies_in_your_presence", K::LifeRegenPct, M::Base, U::PerMinute, TM::NONE),
        ("allies_in_presence_accuracy_rating", K::Accuracy, M::Base, U::Flat, TM::NONE),
        ("allies_in_presence_damage_+%", K::Damage, M::Inc, U::PercentPoints, TM::NONE),
        ("allies_in_presence_critical_strike_chance_+%", K::CritChance, M::Inc, U::PercentPoints, TM::NONE),
        ("allies_in_presence_critical_strike_multiplier_+", K::CritMult, M::Base, U::PercentPoints, TM::NONE),
        ("allies_in_presence_resist_all_elements_%", K::Resist, M::Base, U::PercentPoints, TM::ELEM),
        ("allies_in_presence_chaos_damage_resistance_%", K::Resist, M::Base, U::PercentPoints, TM::CHAOS),
        ("allies_in_presence_attack_speed_+%", K::Speed, M::Inc, U::PercentPoints, TM::ATTACK),
        ("allies_in_presence_cast_speed_+%", K::Speed, M::Inc, U::PercentPoints, TM::SPELL),
        ("allies_in_presence_glory_generation_+%", K::GloryGen, M::Inc, U::PercentPoints, TM::BANNER),
    ])?;
    reg.register_single("companions_gain_your_strength", vec![EffectOp::Mod {
        target: T::Minion, key: K::Strength, mode: M::Base, unit: U::Flat, req: TM::MINION,
        exc: TM::NONE, expr: ValueExpr::Const(1.0),
        tags: vec![Tag::PerStat { stat: SR::Strength, div: 1.0, cap: None }],
    }])?;
    reg.register_single("allies_in_presence_regenerate_X_rage_per_minute_if_you_gained_rage_recently", vec![
        mc(T::AlliesInPresence, K::RageOnHit, M::Base, U::PerMinute, TM::NONE, C::HasRage),
    ])?;
    reg.register_single("you_and_allies_in_presence_chaos_damage_resistance_%", vec![
        m(T::Player, K::Resist, M::Base, U::PercentPoints, TM::CHAOS),
        m(T::AlliesInPresence, K::Resist, M::Base, U::PercentPoints, TM::CHAOS),
    ])?;
    reg.register_single("allies_in_presence_damage_%_to_gain_as_fire", vec![EffectOp::ConvertOrGain {
        target: T::AlliesInPresence, from: None, to: D::Fire, is_gain: true, pct_slot: 0,
        req: TM::NONE, exc: TM::NONE, tags: vec![],
    }])?;
    reg.register_single("allies_in_presence_have_unholy_might_while_you_not_on_low_mana", vec![EffectOp::ConvertOrGain {
        target: T::AlliesInPresence, from: None, to: D::Chaos, is_gain: true, pct_slot: 0,
        req: TM::NONE, exc: TM::NONE, tags: vec![Tag::Cond(C::OnLowMana, true), Tag::Scale(30.0)],
    }])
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
        ("critical_strike_damage_+%_against_low_life_monsters", K::CritMult, M::Base, U::PercentPoints, TM::NONE, C::EnemyLowLife),
        ("damage_+%_vs_burning_enemies", K::Damage, M::Inc, U::PercentPoints, TM::NONE, C::EnemyIgnited),
        ("damage_+%_if_triggered_skill_recently", K::Damage, M::Inc, U::PercentPoints, TM::NONE, C::TriggeredSkillRecently),
        ("damage_+%_if_used_life_flask_in_past_8_seconds", K::Damage, M::Inc, U::PercentPoints, TM::NONE, C::UsedLifeFlaskRecently),
        ("damage_+%_if_you_have_used_a_skill_from_readied_stance_recently", K::Damage, M::Inc, U::PercentPoints, TM::NONE, C::EmpoweredAttack),
        ("spell_damage_+%_while_es_full", K::Damage, M::Inc, U::PercentPoints, TM::SPELL, C::OnFullEs),
        ("skill_speed_+%_if_consumed_frenzy_charge_in_past_8_seconds", K::Speed, M::Inc, U::PercentPoints, TM::NONE, C::ConsumedFrenzyChargeRecently),
        ("movement_speed_+%_if_used_a_mark_recently", K::MovementSpeed, M::Inc, U::PercentPoints, TM::NONE, C::UsedMarkRecently),
        ("movement_speed_+%_while_in_stealth", K::MovementSpeed, M::Inc, U::PercentPoints, TM::NONE, C::InStealth),
        ("area_of_effect_+%_if_enemy_stunned_with_two_handed_melee_weapon_recently", K::AreaOfEffect, M::Inc, U::PercentPoints, TM::TWO_HAND | TM::MELEE, C::StunnedEnemyRecently),
        ("weaponmaster_life_leech_+%_final_while_at_or_above_maximum_life", K::LifeLeechAmount, M::More, U::PercentPoints, TM::LIFE, C::OnFullLife),
        ("ailment_magnitude_+%_vs_marked_enemies", K::AilmentEffect, M::Inc, U::PercentPoints, TM::AILMENT, C::EnemyMarked),
        ("hit_damage_stun_multiplier_+%_vs_enemies_at_close_range", K::StunBuildup, M::Inc, U::PercentPoints, TM::NONE, C::EnemyCloseRange),
        ("passive_overwhelming_strike_hit_damage_stun_multiplier_+%_final_with_crits", K::StunBuildup, M::More, U::PercentPoints, TM::NONE, C::CritRecently),
        ("opening_strike_damage_+%", K::Damage, M::Inc, U::PercentPoints, TM::NONE, C::EnemyFullLife),
        ("critical_strike_damage_+%_against_enemies_with_fully_broken_armour", K::CritMult, M::Base, U::PercentPoints, TM::NONE, C::EnemyArmourBroken),
        ("local_flask_amount_to_recover_+%_when_on_low_mana", K::FlaskRecovery, M::More, U::PercentPoints, TM::FLASK | TM::MANA, C::OnLowMana),
        ("chance_to_intimidate_enemies_in_presence_on_killing_blow_%", K::IntimidateChance, M::Base, U::PercentPoints, TM::NONE, C::KilledRecently),
        ("base_banner_life_regeneration_rate_per_minute_%_to_apply", K::LifeRegenPct, M::Base, U::PerMinute, TM::NONE, C::BannerPlanted),
        ("cannot_be_light_stunned_while_attacking", K::SelfImmunity, M::Base, U::Flat, TM::NONE, C::Attacking),
        ("cannot_be_light_stunned_if_you_have_been_stunned_recently", K::SelfImmunity, M::Base, U::Flat, TM::NONE, C::BeenHitRecently),
        ("immune_to_ignite_if_majority_red_supports_socketed", K::SelfImmunity, M::Base, U::Flat, TM::IGNITE, C::MajorityRedSupports),
        ("immune_to_shock_if_majority_green_supports_socketed", K::SelfImmunity, M::Base, U::Flat, TM::SHOCK, C::MajorityGreenSupports),
        ("immune_to_chill_if_majority_blue_supports_socketed", K::SelfImmunity, M::Base, U::Flat, TM::CHILL, C::MajorityBlueSupports),
        ("immune_to_bleeding_if_helmet_grants_higher_armour_than_evasion", K::SelfImmunity, M::Base, U::Flat, TM::BLEED, C::HelmetArmourGtEvasion),
        ("immune_to_poison_if_helmet_grants_higher_evasion_than_armour", K::SelfImmunity, M::Base, U::Flat, TM::POISON, C::HelmetEvasionGtArmour),
        ("skill_leylines_damage_+%_final", K::Damage, M::More, U::PercentPoints, TM::NONE, C::OnLeyline),
    ];
    for &(id, key, mode, unit, req, cond) in conds {
        reg.register_single(id, vec![mc(T::Player, key, mode, unit, req, cond)])?;
    }
    reg.register_single("attack_speed_+%_while_not_on_low_mana", vec![
        mt(T::Player, K::Speed, M::Inc, U::PercentPoints, TM::ATTACK, vec![Tag::Cond(C::OnLowMana, true)]),
    ])?;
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
        "local_flask_use_on_fire_damage_taken",
        "local_flask_use_on_cold_damage_taken",
        "local_flask_use_on_lightning_damage_taken",
        "local_flask_use_on_affected_by_poison",
        "local_flask_use_on_affected_by_chill",
        "local_is_alternate_tree_jewel",
        "local_unique_jewel_nearby_disconnected_passives_can_be_allocated",
        "local_jewel_variable_ring_radius_value",
        "ignore_attribute_requirements_for_gloves",
        "keystone_lord_of_the_wilds",
        "enable_chakras",
        "ascendancy_hand_wraps",
        "eviscerate_base_zone_radius",
        "eviscerate_radius_+%_per_kill",
        "eviscerate_radius_+%_per_kill_maximum",
        "eviscerate_additional_flickers_from_normal_kills",
        "eviscerate_additional_flickers_from_magic_kills",
        "eviscerate_additional_flickers_from_rare_and_unique_kills",
        "slice_delay_ms",
        "killing_blows_will_slice_enemies",
        "wall_expand_delay_ms",
        "base_number_of_shield_walls_allowed",
        "wall_maximum_length",
        "wall_maximum_length_+%",
        "shield_wall_maximum_life",
        "is_shield_barricade_segment",
        "sunder_wave_radius_+_per_step",
        "sunder_wave_max_steps",
        "sunder_shockwave_limit_per_cascade",
        "cascade_aftershock_spacing_area_%_override",
        "cascade_aftershock_angle_offset_override",
        "support_ancestral_slam_big_hit_max_count",
        "ancestral_slam_interval_duration",
        "ancestral_call_spirit_strike_interval_ms",
        "ritual_of_power_maximum_number_of_rituals",
        "support_momentum_distance_travelled_to_gain_momentum",
        "max_demon_form_stacks",
        // Consumed in resolve.rs / build_code.rs for life reservation, life cost, shield block,
        // Ingenuity/Mystic Attunement jewellery scaling, Arcane Archery, Phylactery, and Time-Lost radius jewels.
        "can_only_spawn_purple_flame_of_chayula_remnants",
        "can_only_spawn_red_flame_of_chayula_remnants",
        "can_only_spawn_blue_flame_of_chayula_remnants",
        "demon_form_has_no_max_stacks",
        "life_reserved_by_stat_only_for_midnight_bargain_and_infernalist_%",
        "skill_cost_base_life_equal_to_base_mana",
        "base_skill_gain_life_cost_%_of_mana_cost",
        "block_chance_from_equipped_shield_is_%",
        "equipped_ring1_effect_of_bonuses_+%",
        "equipped_ring2_effect_of_bonuses_+%",
        "equipped_jewellery_effect_of_bonuses_+%",
        "keystone_arcane_archery",
        "phylactery_jewel_socket_effect_+%",
        "local_jewel_notable_passive_in_radius_effect_+%",
        "local_jewel_small_passive_in_radius_effect_+%",
        // Audited S0 Wave 4: strictly non-static / non-combat metadata (Headhunter on-kill random
        // monster/shrine mods, flask charge-generation/overflow/ailment-removal utility, structural
        // slot/keystone rules, Stone Skin/Infusion/Arcane Surge/Archon proc triggers, and skill
        // animation/usage-gate/distance metadata).
        "gain_rare_monster_mods_on_kill_ms",
        "headhunter_corruption_mod_index_X_into_random_shrine_mod",
        "unique_local_flask_gain_x_charges_for_each_%_of_maximum_life_spent_on_upfront_skill_costs",
        "local_unique_flask_mana_flask_recovery_can_overcap_mana_during_flask_effect",
        "charms_%_chance_on_use_to_use_another_charm_without_consuming_charges",
        "flasks_%_chance_to_not_consume_charges",
        "remove_corrupted_blood_on_life_flask_use",
        "remove_bleed_on_life_flask_use",
        "remove_ignite_on_mana_flask_use",
        "remove_ignite_on_warcry",
        "life_flask_effects_are_not_removed_at_full_life",
        "keystone_conduit",
        "mana_globe_is_lava",
        "enable_ring_slot_3",
        "phylactery_can_only_contain_non_unique_jewel",
        "cannot_use_non_normal_body_armour",
        "local_item_benefit_socketable_as_if_gloves",
        "local_requirements_%_to_convert_to_intelligence",
        "chance_%_to_gain_one_stone_skin_stack_on_immobilising",
        "stone_skin_grants_damage_reduction_life_threshold_%",
        "stone_skin_duration_ms",
        "stone_skin_maximum_stacks",
        "active_skill_consumes_a_lightning_infusion",
        "active_skill_consumes_a_fire_infusion",
        "gain_a_power_charge_when_you_consume_an_elemental_infusion",
        "chance_%_for_extra_infusion_on_infused_remnant_pickup",
        "remnants_you_create_reappear_X_ms_after_being_collected",
        "collect_all_remnants_in_presence_when_losing_stealth",
        "maximum_cold_infusion_stacks",
        "maximum_fire_infusion_stacks",
        "gain_arcane_surge_for_8_seconds_after_spending_100%_of_maximum_mana",
        "gain_arcane_surge_on_mana_flask_use",
        "gain_archon_elemental_after_spending_100%_of_your_maximum_mana",
        "archon_no_recovery_period",
        "archon_delay_expires_x%_faster",
        "active_skill_requires_X_frenzy_charges",
        "cannot_gain_frenzy_charges_during_skill",
        "support_rageforged_consumes_X_rage_to_enrage_skill_use",
        "skills_maximum_glory_is_double_required_glory",
        "base_chance_to_not_consume_corpse_%",
        "local_weapon_purifies_corpse_on_killing_blow_chance_%",
        "wall_is_created_along_a_fissure_instead",
        "shield_wall_damage_+%_final_for_first_500_ms_when_not_killed_by_self",
        "base_minimum_channel_time_ms",
        "channel_skill_end_animation_duration_override_ms",
        "skill_animation_duration_multiplier_override",
        "active_skill_heavy_stun_decay_after_action_delay_ms",
        "active_skill_does_not_decay_heavy_stun_during_action",
        "raise_shield_base_retaliation_duration_ms",
        "range_backflip_conditional_distance",
        "comet_fall_time_ms",
        "skill_desired_initial_amount",
        "monster_no_life_es_scaling_from_rarity",
        "active_skill_enable_movement_cancelling",
        "item_found_rarity_+%_when_on_low_life",
        "skill_effect_duration_is_sundered_armour_duration",
        "base_number_of_additional_fissures",
        "gain_1_random_charge_on_reaching_maximum_rage_no_more_than_once_every_X_ms",
        "lose_all_rage_on_reaching_maximum_rage",
        "rage_gained_on_life_flask_use",
        "movement_speed_penalty_+%_while_performing_ready_stance",
        "chance_to_grant_endurance_charge_to_nearby_allies_on_hit_%",
        "chance_to_grant_frenzy_charge_to_nearby_allies_on_hit_%",
        "chance_to_grant_power_charge_to_nearby_allies_on_hit_%",
        "enemies_in_presence_life_regeneration_+%",
        "broken_armour_enemies_cannot_regenerate_life",
        "global_knockback",
        "knockback_on_crit_with_quarterstaff",
        "active_skill_knockback_distance_+%_final",
        "active_skill_knockback_distance_+%_final_while_dual_wielding",
        "notable_knockback_distance_+%_final_for_blocked_hits",
        "lightning_arrow_maximum_number_of_extra_targets",
        "skill_lightning_rod_burst_delay_ms_override_on_damaging_lightning_rod",
        "base_skill_is_sealed_skill",
        "orb_skill_limit_+",
        "base_maximum_number_of_gemling_barrier_stacks",
        "base_remnant_duration_ms",
        "ward_remnants_chance_to_spawn_orb_on_killing_enemy_%",
        "ward_remnants_chance_to_spawn_remnant_on_immobilise_%",
        "support_last_gasp_duration_ms",
        "support_withered_base_duration_ms",
        "the_wendigo_manifests_every_x_seconds",
        "corrupted_skill_gem_level_+",
        "wardbound_minion_maximum_number_of_casts",
        "channelled_skill_suppress_ongoing_rage_cost_for_first_X_ms",
        "charm_grants_frenzy_charge_when_used",
        "charm_grants_up_to_your_maximum_rage_when_used",
        "totems_cannot_die_if_summoned_recently",
        "base_cannot_apply_parried",
        "consume_parry_debuff_on_hit_to_gain_X_frenzy_charges",
        "ancestral_advantage_ancestrally_boost_next_X_attacks_on_consuming_parried",
        "ancestral_advantage_cooldown_ms",
        "ancestral_advantage_duration_ms",
        "guard_on_stun_guard_duration_ms",
        "support_chain_hit_damage_+%_final_after_chaining",
    ];
    for &id in S0 {
        reg.register_single(id, vec![EffectOp::NoCombatEffect])?;
    }
    Ok(())
}
