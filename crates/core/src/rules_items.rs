//! Finite family-expanded and exact semantic bindings for PoE2 Domain=1 item affixes
//! plus Stage 1 skill stress cases (Frostfire, Rally, Dark Effigy).
//!
//! Zero regexes, zero wildcards over unknown future IDs: families expand strictly
//! over closed sets at startup and fail-fast on duplicate registrations.

use crate::rules::{
    AggMode as M, BindingRegistry, ConditionKey as C, EffectOp, PluginId, ScenarioVar as V,
    Scope as S, StageId, StatKey as K, TargetSel as T, UnitKind as U, ValueExpr,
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

const fn mc(target: T, stat: K, mode: M, unit: U, condition: C) -> EffectOp {
    EffectOp::Mod {
        target,
        stat,
        mode,
        unit,
        expr: ValueExpr::Slot(0),
        condition,
    }
}

const fn mper(target: T, stat: K, mode: M, var: V, divisor: f64, cap: Option<f64>) -> EffectOp {
    EffectOp::Mod {
        target,
        stat,
        mode,
        unit: U::PercentPoints,
        expr: ValueExpr::PerScenario {
            slot: 0,
            var,
            divisor,
            cap,
        },
        condition: C::Always,
    }
}

fn reg_all(reg: &mut BindingRegistry, target: T, rows: &[(&str, K, M, U)]) -> Result<(), String> {
    for &(id, stat, mode, unit) in rows {
        reg.register_single(id, vec![m(target, stat, mode, unit)])?;
    }
    Ok(())
}

/// Builds the compile-time checked default binding registry for Stage 1 (E2 + E3).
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
    scope: S,
    element: D,
    condition: C,
    per_scenario: Option<V>,
) -> Result<(), String> {
    reg.register_multi(
        vec![ids.0.into(), ids.1.into()],
        vec![EffectOp::AddDamageRange {
            target,
            scope,
            element,
            min_slot: 0,
            max_slot: 1,
            condition,
            per_scenario,
        }],
    )
}

fn reg_conv(
    reg: &mut BindingRegistry,
    id: impl Into<String>,
    scope: S,
    from_to: (Option<D>, D),
    is_gain: bool,
    condition: C,
    per_scenario: Option<V>,
) -> Result<(), String> {
    reg.register_single(
        id,
        vec![EffectOp::ConvertOrGain {
            target: T::Player,
            scope,
            from: from_to.0,
            to: from_to.1,
            pct_slot: 0,
            is_gain,
            condition,
            per_scenario,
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
            S::Attack,
            dt,
            C::Always,
            None,
        )?;
        reg_pair(
            reg,
            (
                format!("attack_minimum_added_{e}_damage"),
                format!("attack_maximum_added_{e}_damage"),
            ),
            T::Player,
            S::Attack,
            dt,
            C::Always,
            None,
        )?;
        reg_pair(
            reg,
            (
                format!("allies_in_presence_attack_minimum_added_{e}_damage"),
                format!("allies_in_presence_attack_maximum_added_{e}_damage"),
            ),
            T::AlliesInPresence,
            S::Attack,
            dt,
            C::Always,
            None,
        )?;
        if dt != D::Physical && dt != D::Chaos {
            reg_pair(
                reg,
                (
                    format!("spell_minimum_added_{e}_damage"),
                    format!("spell_maximum_added_{e}_damage"),
                ),
                T::Player,
                S::Spell,
                dt,
                C::Always,
                None,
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
        S::Thorns,
        D::Physical,
        C::Always,
        None,
    )?;
    reg_pair(
        reg,
        (
            "minimum_added_cold_damage_per_frenzy_charge",
            "maximum_added_cold_damage_per_frenzy_charge",
        ),
        T::Player,
        S::All,
        D::Cold,
        C::Always,
        Some(V::FrenzyCharges),
    )?;
    reg_pair(
        reg,
        (
            "minimum_added_fire_damage_if_blocked_recently",
            "maximum_added_fire_damage_if_blocked_recently",
        ),
        T::Player,
        S::All,
        D::Fire,
        C::BlockedRecently,
        None,
    )?;
    reg_pair(
        reg,
        (
            "local_display_socketed_gems_minimum_added_fire_damage",
            "local_display_socketed_gems_maximum_added_fire_damage",
        ),
        T::SelfItem,
        S::All,
        D::Fire,
        C::Always,
        None,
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
        reg.register_single(
            format!("{e}_damage_+%"),
            vec![m(T::Player, K::ElementDamage(dt), M::Inc, U::PercentPoints)],
        )?;
        reg.register_single(
            format!("base_{e}_damage_resistance_%"),
            vec![m(T::Player, K::Resist(dt), M::Base, U::PercentPoints)],
        )?;
        reg.register_single(
            format!("base_maximum_{e}_damage_resistance_%"),
            vec![m(T::Player, K::MaxResist(dt), M::Base, U::PercentPoints)],
        )?;
        reg_conv(
            reg,
            format!("non_skill_base_all_damage_%_to_gain_as_{e}"),
            S::All,
            (None, dt),
            true,
            C::Always,
            None,
        )?;
        reg_conv(
            reg,
            format!("non_skill_base_all_damage_%_to_gain_as_{e}_with_spells"),
            S::Spell,
            (None, dt),
            true,
            C::Always,
            None,
        )?;
        reg_conv(
            reg,
            format!("non_skill_base_all_damage_%_to_gain_as_{e}_while_missing_ward"),
            S::All,
            (None, dt),
            true,
            C::WhileMissingWard,
            None,
        )?;
    }
    for (e, dt) in ALL5 {
        reg.register_single(
            format!("{e}_spell_skill_gem_level_+"),
            vec![m(T::Player, K::GemLevelElement(dt), M::Base, U::Flat)],
        )?;
        if dt != D::Chaos {
            reg_conv(
                reg,
                format!("non_skill_base_all_damage_%_to_gain_as_{e}_with_attacks"),
                S::Attack,
                (None, dt),
                true,
                C::Always,
                None,
            )?;
        }
        if dt != D::Lightning {
            reg.register_single(
                format!("{e}_dot_multiplier_+"),
                vec![m(T::Player, K::DotMult(dt), M::Base, U::PercentPoints)],
            )?;
        }
    }
    for (e, dt) in ELEM3 {
        reg.register_single(
            format!("base_reduce_enemy_{e}_resistance_%"),
            vec![m(T::Player, K::Penetration(dt), M::Base, U::PercentPoints)],
        )?;
        reg.register_single(
            format!("{e}_and_chaos_damage_resistance_%"),
            vec![
                m(T::Player, K::Resist(dt), M::Base, U::PercentPoints),
                m(T::Player, K::Resist(D::Chaos), M::Base, U::PercentPoints),
            ],
        )?;
        reg.register_single(
            format!("{e}_damage_taken_goes_to_life_over_4_seconds_%"),
            vec![m(T::Player, K::RecoupLife(dt), M::Base, U::PercentPoints)],
        )?;
        reg.register_single(
            format!("physical_damage_taken_%_as_{e}"),
            vec![m(
                T::Player,
                K::DamageTakenOverTime(dt),
                M::Base,
                U::PercentPoints,
            )],
        )?;
    }
    reg.register_single(
        "physical_damage_taken_%_as_chaos",
        vec![m(
            T::Player,
            K::DamageTakenOverTime(D::Chaos),
            M::Base,
            U::PercentPoints,
        )],
    )?;
    reg_conv(
        reg,
        "non_skill_base_all_damage_%_to_gain_as_physical",
        S::All,
        (None, D::Physical),
        true,
        C::Always,
        None,
    )?;
    reg_conv(
        reg,
        "non_skill_base_elemental_damage_%_to_gain_as_cold",
        S::All,
        (None, D::Cold),
        true,
        C::Always,
        None,
    )?;
    reg_conv(
        reg,
        "non_skill_base_physical_damage_%_to_gain_as_fire",
        S::All,
        (Some(D::Physical), D::Fire),
        true,
        C::Always,
        None,
    )?;
    reg_conv(
        reg,
        "non_skill_base_physical_damage_%_to_gain_as_cold",
        S::All,
        (Some(D::Physical), D::Cold),
        true,
        C::Always,
        None,
    )?;
    reg_conv(
        reg,
        "non_skill_base_physical_damage_%_to_gain_as_chaos",
        S::All,
        (Some(D::Physical), D::Chaos),
        true,
        C::Always,
        None,
    )?;
    reg_conv(
        reg,
        "non_skill_base_physical_damage_%_to_gain_as_cold_vs_dazed_enemies",
        S::All,
        (Some(D::Physical), D::Cold),
        true,
        C::EnemyDazed,
        None,
    )?;
    reg_conv(
        reg,
        "non_skill_lightning_damage_%_to_convert_to_chaos_with_attacks",
        S::Attack,
        (Some(D::Lightning), D::Chaos),
        false,
        C::Always,
        None,
    )?;
    reg_conv(
        reg,
        "non_skill_physical_damage_%_to_gain_as_fire_per_rage",
        S::All,
        (Some(D::Physical), D::Fire),
        true,
        C::Always,
        Some(V::Rage),
    )
}

#[rustfmt::skip]
fn register_attribute_pool_and_defence(reg: &mut BindingRegistry) -> Result<(), String> {
    reg_all(reg, T::Player, &[
        ("base_maximum_life", K::MaxLife, M::Base, U::Flat),
        ("maximum_life_+%", K::MaxLife, M::Inc, U::PercentPoints),
        ("base_maximum_mana", K::MaxMana, M::Base, U::Flat),
        ("maximum_mana_+%", K::MaxMana, M::Inc, U::PercentPoints),
        ("base_maximum_energy_shield", K::MaxEnergyShield, M::Base, U::Flat),
        ("maximum_energy_shield_+%", K::MaxEnergyShield, M::Inc, U::PercentPoints),
        ("base_maximum_ward", K::MaxWard, M::Base, U::Flat),
        ("maximum_ward_+%", K::MaxWard, M::Inc, U::PercentPoints),
        ("base_spirit_from_equipment", K::MaxSpirit, M::Base, U::Flat),
        ("spirit_+%", K::MaxSpirit, M::Inc, U::PercentPoints),
        ("maximum_rage", K::MaxRage, M::Base, U::Flat),
        ("maximum_darkness", K::MaxDarkness, M::Base, U::Flat),
        ("additional_strength", K::Strength, M::Base, U::Flat),
        ("additional_dexterity", K::Dexterity, M::Base, U::Flat),
        ("additional_intelligence", K::Intelligence, M::Base, U::Flat),
        ("additional_all_attributes", K::AllAttributes, M::Base, U::Flat),
        ("base_all_attributes", K::AllAttributes, M::Base, U::Flat),
        ("strength_+%", K::Strength, M::Inc, U::PercentPoints),
        ("dexterity_+%", K::Dexterity, M::Inc, U::PercentPoints),
        ("intelligence_+%", K::Intelligence, M::Inc, U::PercentPoints),
        ("base_physical_damage_reduction_rating", K::Armour, M::Base, U::Flat),
        ("physical_damage_reduction_rating_+%", K::Armour, M::Inc, U::PercentPoints),
        ("base_evasion_rating", K::Evasion, M::Base, U::Flat),
        ("evasion_rating_+%", K::Evasion, M::Inc, U::PercentPoints),
        ("base_resist_all_elements_%", K::AllElemResist, M::Base, U::PercentPoints),
        ("additional_maximum_all_elemental_resistances_%", K::MaxAllElemResist, M::Base, U::PercentPoints),
        ("base_additional_physical_damage_reduction_%", K::PhysDamageReduction, M::Base, U::PercentPoints),
        ("armour_%_applies_to_fire_cold_lightning_damage", K::ArmourAppliesToElem, M::Base, U::PercentPoints),
        ("base_deflection_rating_%_of_evasion_rating", K::DeflectionFromEvasion, M::Base, U::PercentPoints),
        ("base_damage_%_deflected", K::DeflectedDamagePct, M::Base, U::PercentPoints),
        ("additional_block_%", K::BlockChance, M::Base, U::PercentPoints),
        ("additional_block_chance_against_projectiles_%", K::ProjectileBlockChance, M::Base, U::PercentPoints),
        ("damage_taken_goes_to_mana_%", K::DamageTakenToMana, M::Base, U::PercentPoints),
        ("base_damage_removed_from_mana_before_life_%", K::ManaBeforeLife, M::Base, U::PercentPoints),
        ("damage_taken_goes_to_life_over_4_seconds_%", K::RecoupLife(D::Physical), M::Base, U::PercentPoints),
        ("damage_taken_goes_to_life_mana_es_over_4_seconds_%", K::DamageTakenToAllPoolsRecoup, M::Base, U::PercentPoints),
        ("deflected_hit_damage_taken_%_recouped_as_life", K::RecoupLife(D::Physical), M::Base, U::PercentPoints),
        ("base_self_critical_strike_multiplier_-%", K::SelfCritMultReduction, M::Base, U::PercentPoints),
        ("stun_threshold_+", K::StunThreshold, M::Base, U::Flat),
        ("stun_threshold_+%", K::StunThreshold, M::Inc, U::PercentPoints),
        ("ailment_threshold_+", K::AilmentThreshold, M::Base, U::Flat),
        ("ailment_threshold_+%", K::AilmentThreshold, M::Inc, U::PercentPoints),
        ("avoid_all_elemental_status_%", K::AvoidAilment(S::Ailment), M::Base, U::PercentPoints),
        ("base_avoid_shock_%", K::AvoidAilment(S::Shock), M::Base, U::PercentPoints),
        ("base_avoid_stun_%", K::AvoidAilment(S::All), M::Base, U::PercentPoints),
        ("base_avoid_chill_%", K::AvoidAilment(S::Chill), M::Base, U::PercentPoints),
        ("base_avoid_freeze_%", K::AvoidAilment(S::Freeze), M::Base, U::PercentPoints),
        ("base_avoid_ignite_%", K::AvoidAilment(S::Ignite), M::Base, U::PercentPoints),
        ("base_self_chill_duration_-%", K::SelfAilmentDuration(S::Chill), M::Inc, U::NegatedPercent),
        ("base_self_freeze_duration_-%", K::SelfAilmentDuration(S::Freeze), M::Inc, U::NegatedPercent),
        ("base_self_ignite_duration_-%", K::SelfAilmentDuration(S::Ignite), M::Inc, U::NegatedPercent),
        ("base_self_shock_duration_-%", K::SelfAilmentDuration(S::Shock), M::Inc, U::NegatedPercent),
        ("self_poison_duration_+%", K::SelfAilmentDuration(S::Poison), M::Inc, U::PercentPoints),
        ("self_bleed_duration_+%", K::SelfAilmentDuration(S::Bleed), M::Inc, U::PercentPoints),
        ("base_all_ailment_duration_on_self_+%", K::SelfAilmentDuration(S::Ailment), M::Inc, U::PercentPoints),
        ("cannot_be_poisoned", K::CannotBePoisoned, M::Flag, U::Flat),
        ("chaos_damage_taken_over_time_+%", K::DamageTakenOverTime(D::Chaos), M::Inc, U::PercentPoints),
        ("curse_effect_on_self_+%", K::CurseEffectOnSelf, M::Inc, U::PercentPoints),
        ("damage_removed_from_spectres_before_life_or_es_%", K::SpectreDamageShift, M::Base, U::PercentPoints),
        ("reflect_damage_taken_and_minion_reflect_damage_taken_+%", K::ReflectTaken, M::Inc, U::PercentPoints),
        ("essence_buff_elemental_damage_taken_+%", K::DamageTakenOverTime(D::Fire), M::Inc, U::PercentPoints),
        ("essence_display_elemental_damage_taken_while_not_moving_+%", K::DamageTakenOverTime(D::Fire), M::Inc, U::PercentPoints),
    ])?;
    reg.register_single("strength_and_dexterity_+%", vec![m(T::Player, K::Strength, M::Inc, U::PercentPoints), m(T::Player, K::Dexterity, M::Inc, U::PercentPoints)])?;
    reg.register_single("strength_and_intelligence_+%", vec![m(T::Player, K::Strength, M::Inc, U::PercentPoints), m(T::Player, K::Intelligence, M::Inc, U::PercentPoints)])?;
    reg.register_single("dexterity_and_intelligence_+%", vec![m(T::Player, K::Dexterity, M::Inc, U::PercentPoints), m(T::Player, K::Intelligence, M::Inc, U::PercentPoints)])?;
    reg.register_single("global_armour_evasion_energy_shield_+%", vec![m(T::Player, K::Armour, M::Inc, U::PercentPoints), m(T::Player, K::Evasion, M::Inc, U::PercentPoints), m(T::Player, K::MaxEnergyShield, M::Inc, U::PercentPoints)])?;
    reg.register_single(
        "elemental_ailment_types_apply_damage_taken_+%",
        vec![EffectOp::Mod {
            target: T::Enemy,
            stat: K::EnemyDamageTaken(S::All),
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
    reg.register_single("hand_wraps_evasion_rating_and_energy_shield_+%_final", vec![m(T::Player, K::Evasion, M::More, U::PercentPoints), m(T::Player, K::MaxEnergyShield, M::More, U::PercentPoints)])
}

#[rustfmt::skip]
fn register_local_item_stats(reg: &mut BindingRegistry) -> Result<(), String> {
    reg_all(reg, T::SelfItem, &[
        ("local_physical_damage_+%", K::LocalWeaponPhysPct, M::Inc, U::PercentPoints),
        ("local_attack_speed_+%", K::LocalWeaponAttackSpeedPct, M::Inc, U::PercentPoints),
        ("local_critical_strike_chance", K::LocalWeaponCritFlat, M::Base, U::Permyriad),
        ("local_critical_strike_chance_+%", K::LocalWeaponCritPct, M::Inc, U::PercentPoints),
        ("local_critical_strike_multiplier_+", K::LocalWeaponCritMult, M::Base, U::PercentPoints),
        ("local_accuracy_rating", K::LocalWeaponAccuracy, M::Base, U::Flat),
        ("local_weapon_range_+", K::LocalWeaponRange, M::Base, U::Flat),
        ("local_always_hit", K::LocalAlwaysHit, M::Flag, U::Flat),
        ("local_base_physical_damage_reduction_rating", K::LocalArmourFlat, M::Base, U::Flat),
        ("local_physical_damage_reduction_rating_+%", K::LocalArmourPct, M::Inc, U::PercentPoints),
        ("local_base_evasion_rating", K::LocalEvasionFlat, M::Base, U::Flat),
        ("local_evasion_rating_+%", K::LocalEvasionPct, M::Inc, U::PercentPoints),
        ("local_energy_shield", K::LocalEsFlat, M::Base, U::Flat),
        ("local_energy_shield_+%", K::LocalEsPct, M::Inc, U::PercentPoints),
        ("local_ward_+%", K::LocalWardPct, M::Inc, U::PercentPoints),
        ("local_block_chance_+%", K::LocalBlockPct, M::Inc, U::PercentPoints),
        ("local_additional_block_chance_%", K::LocalBlockFlat, M::Base, U::PercentPoints),
        ("local_spirit_+%", K::LocalSpiritPct, M::Inc, U::PercentPoints),
        ("local_attribute_requirements_+%", K::LocalAttrReqPct, M::Inc, U::PercentPoints),
        ("local_hand_wraps_evasion_rating_per_2_levels", K::LocalHandWrapsEvPer2Lvl, M::Base, U::Flat),
        ("local_hand_wraps_energy_shield_per_2_levels", K::LocalHandWrapsEsPer2Lvl, M::Base, U::Flat),
        ("local_additional_charm_slots", K::CharmSlots, M::Base, U::Flat),
        ("local_socketed_items_effect_+%", K::LocalSocketedEffectPct, M::Inc, U::PercentPoints),
        ("local_maximum_quality_+", K::LocalMaxQuality, M::Base, U::Flat),
        ("local_chance_to_bleed_on_hit_%", K::LocalBleedChance, M::Base, U::PercentPoints),
        ("local_chance_to_bleed_on_hit_25%", K::LocalBleedChance, M::Base, U::PercentPoints),
        ("local_chaos_penetration_%", K::LocalChaosPen, M::Base, U::PercentPoints),
        ("local_additional_attack_chain_chance_%", K::LocalChainChance, M::Base, U::PercentPoints),
        ("local_life_gain_per_target", K::LocalLifeOnHit, M::Base, U::Flat),
        ("local_life_leech_from_physical_damage_permyriad", K::LocalLifeLeechPhys, M::Base, U::Permyriad),
        ("local_mana_leech_from_physical_damage_permyriad", K::LocalManaLeechPhys, M::Base, U::Permyriad),
        ("local_base_stun_duration_+%", K::LocalStunDuration, M::Inc, U::PercentPoints),
        ("local_hit_damage_stun_multiplier_+%", K::LocalStunMult, M::Inc, U::PercentPoints),
        ("local_display_socketed_gems_attack_and_cast_speed_+%_final", K::LocalSocketedSpeedMore, M::More, U::PercentPoints),
        ("local_display_socketed_gems_damage_over_time_+%_final", K::LocalSocketedDmgMore, M::More, U::PercentPoints),
        ("local_display_socketed_gems_elemental_damage_+%_final", K::LocalSocketedDmgMore, M::More, U::PercentPoints),
        ("local_display_socketed_gems_additional_critical_strike_chance_%", K::LocalSocketedCritFlat, M::Base, U::PercentPoints),
        ("local_display_socketed_gems_have_%_chance_to_ignite_with_fire_damage", K::LocalSocketedIgniteChance, M::Base, U::PercentPoints),
        ("local_display_socketed_non_curse_aura_gems_effect_+%", K::LocalSocketedAuraEffect, M::Inc, U::PercentPoints),
        ("local_socketed_aura_gem_level_+", K::LocalSocketedAuraLevel, M::Base, U::Flat),
        ("local_socketed_support_gem_level_+", K::LocalSocketedSupportLevel, M::Base, U::Flat),
        ("local_explicit_elemental_damage_mod_effect_+%", K::LocalExplicitElemEffect, M::Inc, U::PercentPoints),
        ("gain_alchemists_genius_on_flask_use_%", K::LocalAlchemistGenius, M::Base, U::PercentPoints),
        ("local_chance_to_gain_onslaught_on_killing_blow_%", K::OnslaughtOnHitChance, M::Base, U::PercentPoints),
    ])?;
    reg.register_single("local_display_socketed_gems_damage_+%_final_while_on_low_life", vec![mc(T::SelfItem, K::LocalSocketedDmgMore, M::More, U::PercentPoints, C::OnLowLife)])?;
    reg.register_single("local_armour_and_evasion_+%", vec![m(T::SelfItem, K::LocalArmourPct, M::Inc, U::PercentPoints), m(T::SelfItem, K::LocalEvasionPct, M::Inc, U::PercentPoints)])?;
    reg.register_single("local_armour_and_energy_shield_+%", vec![m(T::SelfItem, K::LocalArmourPct, M::Inc, U::PercentPoints), m(T::SelfItem, K::LocalEsPct, M::Inc, U::PercentPoints)])?;
    reg.register_single("local_evasion_and_energy_shield_+%", vec![m(T::SelfItem, K::LocalEvasionPct, M::Inc, U::PercentPoints), m(T::SelfItem, K::LocalEsPct, M::Inc, U::PercentPoints)])?;
    reg.register_single("local_armour_and_evasion_and_energy_shield_+%", vec![m(T::SelfItem, K::LocalArmourPct, M::Inc, U::PercentPoints), m(T::SelfItem, K::LocalEvasionPct, M::Inc, U::PercentPoints), m(T::SelfItem, K::LocalEsPct, M::Inc, U::PercentPoints)])
}

#[rustfmt::skip]
fn register_offence_and_skill_stats(reg: &mut BindingRegistry) -> Result<(), String> {
    reg_all(reg, T::Player, &[
        ("damage_+%", K::Damage(S::All), M::Inc, U::PercentPoints),
        ("spell_damage_+%", K::Damage(S::Spell), M::Inc, U::PercentPoints),
        ("spell_physical_damage_+%", K::SpellPhysDamage, M::Inc, U::PercentPoints),
        ("attack_damage_+%", K::Damage(S::Attack), M::Inc, U::PercentPoints),
        ("elemental_damage_with_attack_skills_+%", K::ElemAttackDamage, M::Inc, U::PercentPoints),
        ("damage_+%_with_bow_skills", K::Damage(S::Bow), M::Inc, U::PercentPoints),
        ("projectile_damage_+%", K::Damage(S::Projectile), M::Inc, U::PercentPoints),
        ("warcry_damage_+%", K::Damage(S::Warcry), M::Inc, U::PercentPoints),
        ("staff_mod_all_spell_damage_+%_final", K::Damage(S::Spell), M::More, U::PercentPoints),
        ("wand_mod_all_spell_damage_+%_final", K::Damage(S::Spell), M::More, U::PercentPoints),
        ("foci_mod_all_spell_damage_+%_final", K::Damage(S::Spell), M::More, U::PercentPoints),
        ("attack_speed_+%", K::AttackSpeed, M::Inc, U::PercentPoints),
        ("base_cast_speed_+%", K::CastSpeed, M::Inc, U::PercentPoints),
        ("critical_strike_chance_+%", K::CritChance(S::All), M::Inc, U::PercentPoints),
        ("attack_critical_strike_chance_+%", K::CritChance(S::Attack), M::Inc, U::PercentPoints),
        ("spell_critical_strike_chance_+%", K::CritChance(S::Spell), M::Inc, U::PercentPoints),
        ("base_critical_strike_multiplier_+", K::CritMult(S::All), M::Base, U::PercentPoints),
        ("attack_critical_strike_multiplier_+", K::CritMult(S::Attack), M::Base, U::PercentPoints),
        ("base_spell_critical_strike_multiplier_+", K::CritMult(S::Spell), M::Base, U::PercentPoints),
        ("additional_base_critical_strike_chance", K::BaseCritChance(S::All), M::Base, U::Permyriad),
        ("fire_spell_additional_critical_strike_chance_permyriad", K::BaseCritChance(S::Spell), M::Base, U::Permyriad),
        ("accuracy_rating", K::Accuracy, M::Base, U::Flat),
        ("reduce_enemy_elemental_resistance_%", K::AllElemPenetration, M::Base, U::PercentPoints),
        ("base_penetrate_elemental_resistances_%", K::AllElemPenetration, M::Base, U::PercentPoints),
        ("local_elemental_penetration_%", K::AllElemPenetration, M::Base, U::PercentPoints),
        ("reduce_enemy_chaos_resistance_with_weapons_%", K::Penetration(D::Chaos), M::Base, U::PercentPoints),
        ("projectile_speed_additive_modifiers_also_apply_to_projectile_damage", K::ProjSpeedAppliesToDamage, M::Flag, U::Flat),
        ("spell_skill_gem_level_+", K::GemLevel(S::Spell), M::Base, U::Flat),
        ("attack_skill_gem_level_+", K::GemLevel(S::Attack), M::Base, U::Flat),
        ("melee_skill_gem_level_+", K::GemLevel(S::Melee), M::Base, U::Flat),
        ("projectile_skill_gem_level_+", K::GemLevel(S::Projectile), M::Base, U::Flat),
        ("minion_skill_gem_level_+", K::GemLevel(S::Minion), M::Base, U::Flat),
        ("trap_skill_gem_level_+", K::GemLevel(S::Trap), M::Base, U::Flat),
        ("mark_skill_gem_level_+", K::GemLevel(S::Mark), M::Base, U::Flat),
        ("all_skill_gem_quality_+", K::AllGemQuality, M::Base, U::Flat),
        ("ignite_chance_+%", K::AilmentChance(S::Ignite), M::Inc, U::PercentPoints),
        ("base_chance_to_ignite_%", K::AilmentChance(S::Ignite), M::Base, U::PercentPoints),
        ("shock_chance_+%", K::AilmentChance(S::Shock), M::Inc, U::PercentPoints),
        ("base_chance_to_shock_%", K::AilmentChance(S::Shock), M::Base, U::PercentPoints),
        ("bleed_on_hit_with_attacks_%", K::AilmentChance(S::Bleed), M::Base, U::PercentPoints),
        ("base_chance_to_poison_on_hit_%", K::AilmentChance(S::Poison), M::Base, U::PercentPoints),
        ("hit_damage_freeze_multiplier_+%", K::AilmentEffect(S::Freeze), M::Inc, U::PercentPoints),
        ("ailment_effect_+%", K::AilmentEffect(S::Ailment), M::Inc, U::PercentPoints),
        ("base_damaging_ailment_effect_+%", K::AilmentEffect(S::DamagingAilment), M::Inc, U::PercentPoints),
        ("base_bleeding_effect_+%", K::AilmentEffect(S::Bleed), M::Inc, U::PercentPoints),
        ("base_ignite_effect_+%", K::AilmentEffect(S::Ignite), M::Inc, U::PercentPoints),
        ("shock_effect_+%", K::AilmentEffect(S::Shock), M::Inc, U::PercentPoints),
        ("base_poison_effect_+%", K::AilmentEffect(S::Poison), M::Inc, U::PercentPoints),
        ("critical_hit_damaging_ailment_effect_+%", K::CritAilmentEffect, M::Inc, U::PercentPoints),
        ("spell_elemental_ailment_magnitude_+%", K::AilmentEffect(S::Spell), M::Inc, U::PercentPoints),
        ("spell_impale_magnitude_+%", K::AilmentEffect(S::Spell), M::Inc, U::PercentPoints),
        ("base_all_ailment_duration_+%", K::AilmentDuration(S::Ailment), M::Inc, U::PercentPoints),
        ("damaging_ailment_duration_+%", K::AilmentDuration(S::DamagingAilment), M::Inc, U::PercentPoints),
        ("base_bleed_duration_+%", K::AilmentDuration(S::Bleed), M::Inc, U::PercentPoints),
        ("base_poison_duration_+%", K::AilmentDuration(S::Poison), M::Inc, U::PercentPoints),
        ("damaging_ailments_deal_damage_+%_faster", K::AilmentFaster(S::DamagingAilment), M::Inc, U::PercentPoints),
        ("faster_burn_%", K::AilmentFaster(S::Ignite), M::Inc, U::PercentPoints),
        ("ignite_duration_+%", K::AilmentDuration(S::Ignite), M::Inc, U::PercentPoints),
        ("withered_magnitude_+%", K::WitheredEffect, M::Inc, U::PercentPoints),
        ("exposure_effect_+%", K::ExposureEffect, M::Inc, U::PercentPoints),
        ("curse_effect_+%", K::CurseEffect, M::Inc, U::PercentPoints),
        ("base_curse_duration_+%", K::CurseDuration, M::Inc, U::PercentPoints),
        ("number_of_additional_curses_allowed", K::CurseLimit, M::Base, U::Flat),
        ("curse_delay_+%", K::CurseDelay, M::Inc, U::PercentPoints),
        ("mark_effect_+%", K::MarkEffect, M::Inc, U::PercentPoints),
        ("mark_skill_duration_+%", K::MarkDuration, M::Inc, U::PercentPoints),
        ("mark_use_speed_+%", K::MarkSpeed, M::Inc, U::PercentPoints),
        ("marked_enemy_damage_taken_+%", K::EnemyDamageTaken(S::Mark), M::Inc, U::PercentPoints),
        ("your_marks_spread_to_a_nearby_enemies_on_consume_%_chance", K::MarkSpreadChance, M::Base, U::PercentPoints),
        ("base_cooldown_speed_+%", K::CooldownRecovery(S::All), M::Inc, U::PercentPoints),
        ("base_spell_cooldown_speed_+%", K::CooldownRecovery(S::Spell), M::Inc, U::PercentPoints),
        ("grenade_skill_cooldown_speed_+%", K::CooldownRecovery(S::Grenade), M::Inc, U::PercentPoints),
        ("grenade_skill_cooldown_count_+", K::CooldownCharges(S::Grenade), M::Base, U::Flat),
        ("placing_traps_cooldown_recovery_+%", K::CooldownRecovery(S::Trap), M::Inc, U::PercentPoints),
        ("warcry_cooldown_speed_+%", K::CooldownRecovery(S::Warcry), M::Inc, U::PercentPoints),
        ("base_mana_cost_efficiency_+%", K::CostEfficiency(S::All), M::Inc, U::PercentPoints),
        ("base_spell_mana_cost_efficiency_+%", K::CostEfficiency(S::Spell), M::Inc, U::PercentPoints),
        ("base_rage_cost_efficiency_+%", K::CostEfficiency(S::Attack), M::Inc, U::PercentPoints),
        ("attack_mana_cost_+%", K::CostEfficiency(S::Attack), M::Inc, U::NegatedPercent),
        ("base_mana_cost_+_with_non_channelling_skills", K::ManaCostFlat, M::Base, U::Flat),
        ("base_mana_reservation_efficiency_+%", K::ReservationEfficiency(S::All), M::Inc, U::PercentPoints),
        ("base_reservation_efficiency_+%", K::ReservationEfficiency(S::All), M::Inc, U::PercentPoints),
        ("reservation_efficiency_+%_of_minion_skills", K::ReservationEfficiency(S::Minion), M::Inc, U::PercentPoints),
        ("attack_area_of_effect_+%", K::AreaOfEffect(S::Attack), M::Inc, U::PercentPoints),
        ("spell_area_of_effect_+%", K::AreaOfEffect(S::Spell), M::Inc, U::PercentPoints),
        ("base_skill_area_of_effect_+%", K::AreaOfEffect(S::All), M::Inc, U::PercentPoints),
        ("warcry_skill_area_of_effect_+%", K::AreaOfEffect(S::Warcry), M::Inc, U::PercentPoints),
        ("skill_effect_duration_+%", K::SkillDuration(S::All), M::Inc, U::PercentPoints),
        ("offering_duration_+%", K::SkillDuration(S::Offering), M::Inc, U::PercentPoints),
        ("offering_spells_effect_+%", K::AuraEffect, M::Inc, U::PercentPoints),
        ("aura_effect_+%", K::AuraEffect, M::Inc, U::PercentPoints),
        ("presence_area_+%", K::PresenceArea, M::Inc, U::PercentPoints),
        ("base_projectile_speed_+%", K::ProjectileSpeed, M::Inc, U::PercentPoints),
        ("base_arrow_speed_+%", K::ProjectileSpeed, M::Inc, U::PercentPoints),
        ("chance_to_fire_1_additional_projectile_%_with_rollover", K::ProjectileCount(S::All), M::Base, U::PercentPoints),
        ("chance_to_fire_1_additional_projectile_%_with_rollover_with_bow_attacks", K::ProjectileCount(S::Bow), M::Base, U::PercentPoints),
        ("number_of_additional_arrows", K::ProjectileCount(S::Bow), M::Base, U::Flat),
        ("melee_attacks_number_of_additional_projectiles", K::ProjectileCount(S::Melee), M::Base, U::Flat),
        ("grenade_skill_number_of_additional_projectiles", K::ProjectileCount(S::Grenade), M::Base, U::Flat),
        ("spell_skills_fire_2_additional_projectiles_final_chance_%", K::ProjectileCount(S::Spell), M::Base, U::PercentPoints),
        ("base_chance_to_pierce_%", K::PierceChance, M::Base, U::PercentPoints),
        ("projectile_base_number_of_targets_to_pierce", K::PierceTargets, M::Base, U::Flat),
        ("base_additional_chain_chance_%", K::ChainChance, M::Base, U::PercentPoints),
        ("projectile_chance_to_chain_1_extra_time_from_terrain_%", K::ChainChance, M::Base, U::PercentPoints),
        ("chance_to_fork_extra_projectile_%", K::ForkChance, M::Base, U::PercentPoints),
        ("projectile_chance_to_fork_%", K::ForkChance, M::Base, U::PercentPoints),
        ("your_slam_aftershock_chance_%", K::AftershockChance, M::Base, U::PercentPoints),
        ("armour_break_amount_+%", K::ArmourBreakAmount, M::Inc, U::PercentPoints),
        ("broken_armour_and_sundered_armour_debuff_effect_+%", K::ArmourBreakEffect, M::Inc, U::PercentPoints),
        ("armour_break_and_sundered_armour_duration_+%", K::ArmourBreakDuration, M::Inc, U::PercentPoints),
        ("base_aggravate_bleeding_on_attack_hit_chance_%", K::AggravateBleedChance, M::Base, U::PercentPoints),
        ("aggravate_bleeding_older_than_ms_on_hit", K::AggravateBleedChance, M::Base, U::Milliseconds),
        ("base_bleed_chance_is_poison_chance_instead", K::BleedBecomesPoison, M::Flag, U::Flat),
        ("base_poison_chance_is_bleed_chance_instead", K::PoisonBecomesBleed, M::Flag, U::Flat),
        ("lightning_damage_can_ignite", K::LightningCanIgnite, M::Flag, U::Flat),
        ("poison_on_critical_strike", K::PoisonOnCrit, M::Flag, U::Flat),
        ("poison_reflected_to_self", K::SelfAilmentDuration(S::Poison), M::Flag, U::Flat),
        ("apply_anaemia_magnitude_on_hit", K::AilmentEffect(S::Bleed), M::Base, U::Flat),
        ("decay_inflicted_+%", K::AilmentEffect(S::Ailment), M::Inc, U::PercentPoints),
        ("chance_to_crush_on_hit_%", K::CrushOnHitChance, M::Base, U::PercentPoints),
        ("attacks_chance_to_blind_on_hit_%", K::BlindOnHitChance, M::Base, U::PercentPoints),
        ("base_chance_to_daze_%", K::DazeOnHitChance, M::Base, U::PercentPoints),
        ("base_onlsaught_on_hit_%_chance", K::OnslaughtOnHitChance, M::Base, U::PercentPoints),
        ("gain_onslaught_for_3_seconds_%_chance_when_hit", K::OnslaughtOnHitChance, M::Base, U::PercentPoints),
        ("unique_gain_onslaught_when_hit_duration_ms", K::SkillDuration(S::All), M::Base, U::Milliseconds),
        ("summon_totem_cast_speed_+%", K::SkillSpeed(S::Totem), M::Inc, U::PercentPoints),
        ("additional_ballista_totems_allowed", K::TotemLimit, M::Base, U::Flat),
        ("base_number_of_traps_allowed", K::TrapLimit, M::Base, U::Flat),
        ("trap_trigger_radius_+%", K::TrapTriggerRadius, M::Inc, U::PercentPoints),
        ("base_number_of_crossbow_bolts", K::CrossbowBolts, M::Base, U::Flat),
        ("warcry_speed_+%", K::SkillSpeed(S::Warcry), M::Inc, U::PercentPoints),
        ("warcry_monster_power_+%", K::WarcryPower, M::Inc, U::PercentPoints),
        ("warcry_empowers_next_x_melee_attacks", K::WarcryEmpowers, M::Base, U::Flat),
        ("skill_additional_fissure_chance_%", K::FissureChance, M::Base, U::PercentPoints),
        ("physical_damage_to_return_to_melee_attacker", K::Damage(S::Thorns), M::Base, U::Flat),
        ("enemies_explode_on_kill", K::ExplodeOnKill, M::Flag, U::Flat),
        ("explode_burning_enemies_for_10%_life_as_fire_on_kill_chance_%", K::ExplodeOnKill, M::Base, U::PercentPoints),
        ("explode_enemies_for_10%_life_as_physical_on_kill_chance_%", K::ExplodeOnKill, M::Base, U::PercentPoints),
        ("explode_enemies_for_25%_life_as_chaos_on_kill_chance_%", K::ExplodeOnKill, M::Base, U::PercentPoints),
        ("shapeshift_form_stats_effect_+%", K::ShapeshiftEffect, M::Inc, U::PercentPoints),
        ("archon_duration_+%", K::ArchonDuration, M::Inc, U::PercentPoints),
        ("archon_effect_on_you_+%", K::ArchonEffect, M::Inc, U::PercentPoints),
        ("arcane_surge_effect_on_self_+%", K::ArcaneSurgeEffect, M::Inc, U::PercentPoints),
        ("base_slow_potency_+%", K::SlowPotency, M::Inc, U::PercentPoints),
        ("debuff_time_passed_+%", K::DebuffExpireRate, M::Inc, U::PercentPoints),
        ("created_remnants_have_%_chance_to_duplicate_pick_up_results", K::RemnantDuplicateChance, M::Base, U::PercentPoints),
        ("remnant_pickup_range_+%", K::RemnantPickupRange, M::Inc, U::PercentPoints),
        ("additional_maximum_infusion_stacks", K::InfusionMaxStacks, M::Base, U::Flat),
        ("surpassing_chance_%_to_gain_1_puppeteer_stack_on_using_command_skill", K::PuppeteerStacks, M::Base, U::PercentPoints),
        ("max_puppet_master_stacks_+", K::PuppeteerStacks, M::Cap, U::Flat),
        ("additional_combo_gain_chance_%", K::ComboGainChance, M::Base, U::PercentPoints),
        ("gain_X_glory_when_an_enemy_is_killed", K::GloryGain, M::Base, U::Flat),
        ("glory_generation_+%", K::GloryGenRate, M::Inc, U::PercentPoints),
        ("chance_to_retain_40%_of_glory_on_use_%", K::GloryGenRate, M::Base, U::PercentPoints),
        ("gain_x_rage_when_hit", K::RageOnHit, M::Base, U::Flat),
        ("gain_x_rage_on_melee_hit", K::RageOnHit, M::Base, U::Flat),
        ("rage_loss_delay_ms_+", K::RageLossDelay, M::Base, U::Milliseconds),
        ("base_maximum_seals_for_skill", K::SealMax, M::Base, U::Flat),
        ("seal_gain_frequency_+%", K::SealGainFreq, M::Inc, U::PercentPoints),
        ("charge_skip_consume_chance_%", K::ChargeSkipConsumeChance, M::Base, U::PercentPoints),
        ("add_power_charge_on_critical_strike_%", K::ChargeGenChance, M::Base, U::PercentPoints),
        ("chance_to_gain_1_more_endurance_charge_%", K::ChargeGenChance, M::Base, U::PercentPoints),
        ("chance_to_gain_1_more_frenzy_charge_%", K::ChargeGenChance, M::Base, U::PercentPoints),
        ("chance_to_gain_1_more_power_charge_%", K::ChargeGenChance, M::Base, U::PercentPoints),
        ("chance_to_gain_power_charge_on_stun_%", K::ChargeGenChance, M::Base, U::PercentPoints),
        ("power_charge_on_block_%_chance", K::ChargeGenChance, M::Base, U::PercentPoints),
        ("power_frenzy_or_endurance_charge_on_kill_%", K::ChargeGenChance, M::Base, U::PercentPoints),
        ("chance_%_to_gain_archon_of_nature_on_overgrowing_plant", K::ArchonEffect, M::Base, U::PercentPoints),
        ("chance_%_to_gain_archon_of_undeath_when_you_create_an_offering", K::ArchonEffect, M::Base, U::PercentPoints),
        ("chance_to_not_consume_infusion_%_if_lost_archon_in_past_6_seconds", K::ChargeSkipConsumeChance, M::Base, U::PercentPoints),
        ("base_movement_velocity_+%", K::MovementSpeed, M::Inc, U::PercentPoints),
        ("sprint_movement_speed_+%", K::SprintSpeed, M::Inc, U::PercentPoints),
        ("movement_speed_penalty_+%_while_performing_action", K::ActionMovePenalty, M::Inc, U::PercentPoints),
        ("invocation_skill_maximum_energy_+%", K::InvocationMaxEnergy, M::Inc, U::PercentPoints),
        ("bell_hit_limit", K::TotemLimit, M::Base, U::Flat),
        ("elemental_skill_limit_+", K::TotemLimit, M::Base, U::Flat),
        ("base_number_of_essence_spirits_allowed", K::MinionLimit, M::Base, U::Flat),
        ("base_number_of_shades_limit_+", K::MinionLimit, M::Base, U::Flat),
        ("nearby_enemies_chilled_on_block", K::AilmentChance(S::Chill), M::Flag, U::Flat),
    ])?;
    reg.register_single("attack_and_cast_speed_+%", vec![m(T::Player, K::AttackSpeed, M::Inc, U::PercentPoints), m(T::Player, K::CastSpeed, M::Inc, U::PercentPoints)])?;
    reg.register_single("mana_reservation_efficiency_-2%_per_1", vec![EffectOp::Mod { target: T::Player, stat: K::ReservationEfficiency(S::All), mode: M::Inc, unit: U::PercentPoints, expr: ValueExpr::Scale { slot: 0, factor: -2.0 }, condition: C::Always }])?;
    reg.register_single("max_fortification_+1_per_5", vec![EffectOp::Mod { target: T::Player, stat: K::PhysDamageReduction, mode: M::Cap, unit: U::Flat, expr: ValueExpr::Scale { slot: 0, factor: 0.2 }, condition: C::Always }])
}

#[rustfmt::skip]
fn register_recovery_and_utility_stats(reg: &mut BindingRegistry) -> Result<(), String> {
    reg_all(reg, T::Player, &[
        ("base_life_regeneration_rate_per_minute", K::LifeRegen, M::Base, U::PerMinute),
        ("mana_regeneration_rate_+%", K::ManaRegen, M::Inc, U::PercentPoints),
        ("energy_shield_recharge_rate_+%", K::EsRechargeRate, M::Inc, U::PercentPoints),
        ("energy_shield_delay_-%", K::EsRechargeDelay, M::Inc, U::NegatedPercent),
        ("ward_regeneration_rate_+%", K::WardRegen, M::Inc, U::PercentPoints),
        ("base_life_leech_from_physical_attack_damage_permyriad", K::LifeLeechFromPhys, M::Base, U::Permyriad),
        ("base_mana_leech_from_physical_attack_damage_permyriad", K::ManaLeechFromPhys, M::Base, U::Permyriad),
        ("base_life_leech_rate_+%", K::LifeLeechRate, M::Inc, U::PercentPoints),
        ("base_mana_leech_rate_+%", K::ManaLeechRate, M::Inc, U::PercentPoints),
        ("base_life_leech_amount_+%", K::LifeLeechAmount, M::Inc, U::PercentPoints),
        ("base_life_leech_does_not_stop_at_full_life", K::LifeLeechNoStopFull, M::Flag, U::Flat),
        ("life_leech_can_overcap_life", K::LifeLeechOvercap, M::Flag, U::Flat),
        ("base_life_gained_on_enemy_death", K::LifeOnKill, M::Base, U::Flat),
        ("base_mana_gained_on_enemy_death", K::ManaOnKill, M::Base, U::Flat),
        ("recover_%_maximum_life_on_kill", K::LifeOnKillPct, M::Base, U::PercentPoints),
        ("recover_%_maximum_mana_on_kill", K::ManaOnKillPct, M::Base, U::PercentPoints),
        ("recover_mana_%_on_enemy_death_in_presence", K::ManaOnKillPct, M::Base, U::PercentPoints),
        ("base_life_gain_per_target", K::LifeOnHit, M::Base, U::Flat),
        ("life_gained_on_block", K::LifeOnBlock, M::Base, U::Flat),
        ("mana_gained_on_block", K::ManaOnBlock, M::Base, U::Flat),
        ("mana_%_gained_on_block", K::ManaPctOnBlock, M::Base, U::PercentPoints),
        ("recover_X_ward_on_block", K::WardOnBlock, M::Base, U::Flat),
        ("recover_X_ward_on_charm_use", K::WardOnCharm, M::Base, U::Flat),
        ("restore_life_on_warcry_%", K::LifeOnWarcry, M::Base, U::PercentPoints),
        ("recover_10%_of_maximum_mana_on_skill_use_%", K::ManaOnSkillUsePct, M::Base, U::PercentPoints),
        ("flask_life_recovery_rate_+%", K::FlaskLifeRecoveryRate, M::Inc, U::PercentPoints),
        ("flask_mana_recovery_rate_+%", K::FlaskManaRecoveryRate, M::Inc, U::PercentPoints),
        ("flask_charges_gained_+%", K::FlaskChargesGained, M::Inc, U::PercentPoints),
        ("flask_charges_used_+%", K::FlaskChargesUsed, M::Inc, U::PercentPoints),
        ("generate_x_charges_for_any_flask_per_minute", K::FlaskChargeGenPerSec, M::Base, U::PerMinute),
        ("generate_x_charges_for_life_flasks_per_minute", K::FlaskChargeGenPerSec, M::Base, U::PerMinute),
        ("generate_x_charges_for_mana_flasks_per_minute", K::FlaskChargeGenPerSec, M::Base, U::PerMinute),
        ("generate_x_charges_for_charms_per_minute", K::CharmChargesGained, M::Base, U::PerMinute),
        ("charm_charges_gained_+%", K::CharmChargesGained, M::Inc, U::PercentPoints),
        ("charm_charges_used_+%", K::CharmChargesUsed, M::Inc, U::PercentPoints),
        ("charm_duration_+%", K::CharmDuration, M::Inc, U::PercentPoints),
    ])
}

#[rustfmt::skip]
fn register_minion_and_ally_stats(reg: &mut BindingRegistry) -> Result<(), String> {
    reg_all(reg, T::Minion, &[
        ("minion_maximum_life_+%", K::MinionLife, M::Inc, U::PercentPoints),
        ("minion_damage_+%", K::MinionDamage, M::Inc, U::PercentPoints),
        ("minion_commanded_skill_damage_+%", K::MinionDamage, M::Inc, U::PercentPoints),
        ("minion_critical_strike_chance_+%", K::MinionCritChance, M::Inc, U::PercentPoints),
        ("minion_critical_strike_multiplier_+", K::MinionCritMult, M::Base, U::PercentPoints),
        ("minion_elemental_resistance_%", K::MinionElemResist, M::Base, U::PercentPoints),
        ("minion_attack_and_cast_speed_+%", K::MinionSpeed, M::Inc, U::PercentPoints),
        ("minion_command_skill_skill_speed_+%", K::MinionSpeed, M::Inc, U::PercentPoints),
        ("minion_movement_speed_+%", K::MinionMoveSpeed, M::Inc, U::PercentPoints),
        ("minion_resummon_speed_+%", K::MinionResummonSpeed, M::Inc, U::PercentPoints),
        ("minion_skill_area_of_effect_+%", K::AreaOfEffect(S::Minion), M::Inc, U::PercentPoints),
        ("minion_hit_damage_immobilisation_multiplier_+%", K::ImmobiliseMultiplier, M::Inc, U::PercentPoints),
        ("minion_base_damaging_ailment_effect_+%", K::AilmentEffect(S::DamagingAilment), M::Inc, U::PercentPoints),
        ("minion_cooldown_recovery_+%", K::CooldownRecovery(S::Minion), M::Inc, U::PercentPoints),
        ("minion_chance_to_fire_1_additional_projectile_%_with_rollover", K::ProjectileCount(S::Minion), M::Base, U::PercentPoints),
        ("minion_armour_break_physical_damage_%_dealt_as_armour_break", K::MinionArmourBreak, M::Base, U::PercentPoints),
        ("minion_melee_splash", K::MinionSplash, M::Flag, U::Flat),
        ("minions_are_gigantic_if_have_revived_recently", K::MinionDamage, M::Flag, U::Flat),
        ("temporary_minion_limit_+", K::MinionLimit, M::Base, U::Flat),
        ("base_minion_duration_+%", K::MinionDuration, M::Inc, U::PercentPoints),
    ])?;
    reg_all(reg, T::AlliesInPresence, &[
        ("allies_in_presence_life_regeneration_rate_per_minute", K::LifeRegen, M::Base, U::PerMinute),
        ("allies_in_presence_accuracy_rating", K::Accuracy, M::Base, U::Flat),
        ("allies_in_presence_damage_+%", K::Damage(S::All), M::Inc, U::PercentPoints),
        ("allies_in_presence_critical_strike_chance_+%", K::CritChance(S::All), M::Inc, U::PercentPoints),
        ("allies_in_presence_critical_strike_multiplier_+", K::CritMult(S::All), M::Base, U::PercentPoints),
        ("allies_in_presence_resist_all_elements_%", K::AllElemResist, M::Base, U::PercentPoints),
        ("allies_in_presence_attack_speed_+%", K::AttackSpeed, M::Inc, U::PercentPoints),
        ("allies_in_presence_cast_speed_+%", K::CastSpeed, M::Inc, U::PercentPoints),
    ])
}

#[rustfmt::skip]
fn register_conditional_and_scaling_stats(reg: &mut BindingRegistry) -> Result<(), String> {
    let conds: &[(&str, K, M, U, C)] = &[
        ("hand_wraps_damage_taken_+%_final_on_low_life", K::DamageTakenOverTime(D::Physical), M::More, U::PercentPoints, C::OnLowLife),
        ("hand_wraps_attack_damage_+%_final_on_low_mana", K::Damage(S::Attack), M::More, U::PercentPoints, C::OnLowMana),
        ("spell_damage_+%_during_mana_flask_effect", K::Damage(S::Spell), M::Inc, U::PercentPoints, C::DuringManaFlask),
        ("cast_speed_+%_during_mana_flask_effect", K::CastSpeed, M::Inc, U::PercentPoints, C::DuringManaFlask),
        ("additional_physical_damage_reduction_%_during_flask_effect", K::PhysDamageReduction, M::Base, U::PercentPoints, C::DuringFlask),
        ("chaos_resistance_+_while_using_flask", K::Resist(D::Chaos), M::Base, U::PercentPoints, C::DuringFlask),
        ("elemental_penetration_%_during_flask_effect", K::AllElemPenetration, M::Base, U::PercentPoints, C::DuringFlask),
        ("movement_speed_+%_during_flask_effect", K::MovementSpeed, M::Inc, U::PercentPoints, C::DuringFlask),
        ("attack_damage_+%_when_on_low_life", K::Damage(S::Attack), M::Inc, U::PercentPoints, C::OnLowLife),
        ("attack_speed_+%_when_on_full_life", K::AttackSpeed, M::Inc, U::PercentPoints, C::OnFullLife),
        ("attack_speed_+%_if_not_been_hit_recently", K::AttackSpeed, M::Inc, U::PercentPoints, C::NotHitRecently),
        ("attack_speed_+%_while_missing_ward", K::AttackSpeed, M::Inc, U::PercentPoints, C::WhileMissingWard),
        ("damage_+%_while_leeching", K::Damage(S::All), M::Inc, U::PercentPoints, C::WhileLeeching),
        ("evasion_rating_+%_while_leeching", K::Evasion, M::Inc, U::PercentPoints, C::WhileLeeching),
        ("critical_strike_chance_+%_vs_marked_enemies", K::CritChance(S::All), M::Inc, U::PercentPoints, C::EnemyMarked),
        ("damage_+%_against_enemies_marked_by_you", K::Damage(S::All), M::Inc, U::PercentPoints, C::EnemyMarked),
        ("damage_+%_vs_immobilised_enemies", K::Damage(S::All), M::Inc, U::PercentPoints, C::EnemyImmobilised),
        ("life_gained_on_attack_hit_if_crit_recently", K::LifeOnHit, M::Base, U::Flat, C::CritRecently),
        ("life_gained_on_attack_hit_vs_cursed_enemies", K::LifeOnHit, M::Base, U::Flat, C::EnemyCursed),
        ("mana_gained_on_attack_hit_vs_cursed_enemies", K::ManaOnHit, M::Base, U::Flat, C::EnemyCursed),
        ("projectiles_fork_chance_%_if_youve_dealt_melee_hit_recently", K::ForkChance, M::Base, U::PercentPoints, C::MeleeHitRecently),
        ("fire_damage_+%_if_fire_infusion_collected_last_8_seconds", K::ElementDamage(D::Fire), M::Inc, U::PercentPoints, C::InfusionCollected(D::Fire)),
        ("cold_damage_+%_cold_infusion_collected_last_8_seconds", K::ElementDamage(D::Cold), M::Inc, U::PercentPoints, C::InfusionCollected(D::Cold)),
        ("lightning_damage_+%_if_lightning_infusion_collected_last_8_seconds", K::ElementDamage(D::Lightning), M::Inc, U::PercentPoints, C::InfusionCollected(D::Lightning)),
        ("life_regeneration_per_minute_%_while_frozen", K::LifeRegen, M::Base, U::PerMinute, C::WhileFrozen),
        ("mana_regeneration_rate_+%_while_shocked", K::ManaRegen, M::Inc, U::PercentPoints, C::WhileShocked),
        ("movement_speed_+%_while_on_burning_chilled_shocked_ground", K::MovementSpeed, M::Inc, U::PercentPoints, C::OnElementalGround),
    ];
    for &(id, key, mode, unit, cond) in conds {
        reg.register_single(id, vec![mc(T::Player, key, mode, unit, cond)])?;
    }
    reg.register_single("attack_and_cast_speed_+%_during_flask_effect", vec![mc(T::Player, K::AttackSpeed, M::Inc, U::PercentPoints, C::DuringFlask), mc(T::Player, K::CastSpeed, M::Inc, U::PercentPoints, C::DuringFlask)])?;
    type PerVarRow<'a> = (&'a str, T, K, M, V, f64, Option<f64>);
    let per_vars: &[PerVarRow<'_>] = &[
        ("projectile_damage_+%_per_power_charge", T::Player, K::Damage(S::Projectile), M::Inc, V::PowerCharges, 1.0, None),
        ("chaos_damage_resistance_%_per_poison_stack", T::Player, K::Resist(D::Chaos), M::Base, V::PoisonStacksOnEnemy, 1.0, None),
        ("damage_+%_per_poison_up_to_75%", T::Player, K::Damage(S::All), M::Inc, V::PoisonStacksOnEnemy, 1.0, Some(75.0)),
        ("movement_speed_+%_per_poison_up_to_50%", T::Player, K::MovementSpeed, M::Inc, V::PoisonStacksOnEnemy, 1.0, Some(50.0)),
        ("damage_vs_cursed_enemies_per_enemy_curse_+%", T::Player, K::Damage(S::All), M::Inc, V::CursesOnEnemy, 1.0, None),
        ("attack_area_of_effect_+%_per_10_int", T::Player, K::AreaOfEffect(S::Attack), M::Inc, V::PlayerInt, 10.0, None),
        ("attack_added_chaos_damage_%_of_maximum_life", T::Player, K::ElementDamage(D::Chaos), M::Base, V::PlayerMaxLife, 100.0, None),
        ("attack_added_physical_damage_%_of_maximum_life", T::Player, K::ElementDamage(D::Physical), M::Base, V::PlayerMaxLife, 100.0, None),
        ("attack_skills_have_added_lightning_damage_equal_to_%_of_maximum_mana", T::Player, K::ElementDamage(D::Lightning), M::Base, V::PlayerMaxMana, 100.0, None),
        ("minion_damage_+%_per_different_command_skills_used_in_last_15_seconds", T::Minion, K::MinionDamage, M::Inc, V::CommandSkillsUsedRecently, 1.0, None),
    ];
    for &(id, target, key, mode, var, div, cap) in per_vars {
        reg.register_single(id, vec![mper(target, key, mode, var, div, cap)])?;
    }
    Ok(())
}

fn register_stage1_skill_stress_bindings(reg: &mut BindingRegistry) -> Result<(), String> {
    reg.register_multi(
        vec![
            "ignite_effect_+%_final_against_frozen_enemies".into(),
            "support_frostfire_ignite_effect_+%_final_per_freeze_consumption".into(),
        ],
        vec![EffectOp::Mod {
            target: T::SupportedSkill,
            stat: K::AilmentEffect(S::Ignite),
            mode: M::GroupedMore(1),
            unit: U::PercentPoints,
            expr: ValueExpr::BasePlusPerScenario {
                base_slot: 0,
                per_slot: 1,
                var: V::FreezeConsumed,
            },
            condition: C::EnemyFrozen,
        }],
    )?;
    reg.register_single(
        "rally_allies_in_presence_gain_%_of_main_hand_weapon_damage",
        vec![EffectOp::CrossActorSnapshot {
            from_target: T::SelfItem,
            to_target: T::AlliesInPresence,
            source_stat: K::LocalWeaponPhysPct,
            target_stat: K::Damage(S::Attack),
            ratio_slot: 0,
            condition: C::Always,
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
                K::Damage(S::All),
                M::More,
                U::PercentPoints,
            ),
            (
                "support_attack_damage_+%_final",
                K::Damage(S::Attack),
                M::More,
                U::PercentPoints,
            ),
            (
                "support_spell_damage_+%_final",
                K::Damage(S::Spell),
                M::More,
                U::PercentPoints,
            ),
            (
                "support_elemental_damage_+%_final",
                K::ElemAttackDamage,
                M::More,
                U::PercentPoints,
            ),
            (
                "support_melee_physical_damage_+%_final",
                K::Damage(S::Melee),
                M::More,
                U::PercentPoints,
            ),
            (
                "support_projectile_damage_+%_final",
                K::Damage(S::Projectile),
                M::More,
                U::PercentPoints,
            ),
            (
                "support_attack_speed_+%_final",
                K::AttackSpeed,
                M::More,
                U::PercentPoints,
            ),
            (
                "support_cast_speed_+%_final",
                K::CastSpeed,
                M::More,
                U::PercentPoints,
            ),
            (
                "support_critical_strike_chance_+%_final",
                K::CritChance(S::All),
                M::More,
                U::PercentPoints,
            ),
            (
                "support_critical_strike_multiplier_+",
                K::CritMult(S::All),
                M::Base,
                U::PercentPoints,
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
    ];
    for &id in S0 {
        reg.register_single(id, vec![EffectOp::NoCombatEffect])?;
    }
    Ok(())
}
