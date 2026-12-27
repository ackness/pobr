//! Finite family-expanded and exact semantic bindings using orthogonal `ModKey + TagMask + ModTag`.
//! Zero regexes, zero control flow in rule tables; families expand deterministically over closed sets.

use crate::rules::{
    AggMode as M, BindingRegistry, Charge as Q, ConditionKey as C, EffectOp, FlagId as F,
    Glory as G, ModKey as K, ModTag as Tag, PluginId, ProjectileStat as P, ScenarioVar as V,
    StageId, StatRef as SR, TagMask as TM, TargetSel as T, UnitKind as U, ValueExpr,
};
use crate::types::DamageType as D;

pub(crate) fn m(target: T, key: K, mode: M, unit: U, req: TM) -> EffectOp {
    mt(target, key, mode, unit, req, Vec::new())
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

// Pair aggregation with the usual native unit. Keep exceptional units explicit.
pub(crate) const INC: (M, U) = (M::Inc, U::PercentPoints);
pub(crate) const MORE: (M, U) = (M::More, U::PercentPoints);
pub(crate) const PERCENT: (M, U) = (M::Base, U::PercentPoints);
pub(crate) const FLAT: (M, U) = (M::Base, U::Flat);
pub(crate) const FLAG: (M, U) = (M::Flag, U::Flat);
pub(crate) const PER_MINUTE: (M, U) = (M::Base, U::PerMinute);
pub(crate) const MILLISECONDS: (M, U) = (M::Base, U::Milliseconds);
pub(crate) const PERMYRIAD: (M, U) = (M::Base, U::Permyriad);

pub(crate) type Field<'a> = (&'a str, K, (M, U), TM, Option<Tag>);

/// Bind interdependent parameters from a single source, even if the native order changes.
pub(crate) fn bundle(
    reg: &mut BindingRegistry,
    target: T,
    fields: &[Field<'_>],
) -> Result<(), String> {
    let (names, ops) = fields
        .iter()
        .enumerate()
        .map(|(i, (name, key, (mode, unit), req, tag))| {
            (
                (*name).into(),
                EffectOp::Mod {
                    target,
                    key: *key,
                    mode: *mode,
                    unit: *unit,
                    req: *req,
                    exc: TM::NONE,
                    expr: ValueExpr::Slot(i),
                    tags: tag.clone().into_iter().collect(),
                },
            )
        })
        .unzip();
    reg.register_multi(names, ops)
}

pub(crate) fn reg_all(
    reg: &mut BindingRegistry,
    target: T,
    rows: &[(&str, K, (M, U), TM)],
) -> Result<(), String> {
    for &(id, key, (mode, unit), req) in rows {
        reg.register_single(id, vec![m(target, key, mode, unit, req)])?;
    }
    Ok(())
}

/// Builds the compile-time checked default binding registry.
pub fn build_default_registry() -> Result<BindingRegistry, String> {
    let mut reg = BindingRegistry::new();
    crate::rules_damage::register(&mut reg)?;
    crate::resolve::gems::register(&mut reg)?;
    register_attribute_pool_and_defence(&mut reg)?;
    register_local_item_stats(&mut reg)?;
    crate::resolve::equipment::register(&mut reg)?;
    register_offence_and_skill_stats(&mut reg)?;
    register_self_ailments(&mut reg)?;
    register_glory(&mut reg)?;
    register_recovery_and_utility_stats(&mut reg)?;
    register_minion_and_ally_stats(&mut reg)?;
    register_conditional_and_scaling_stats(&mut reg)?;
    register_skill_mechanics(&mut reg)?;
    crate::plugins::register_actions(&mut reg)?;
    register_audited_no_combat_stats(&mut reg)?;
    crate::rules_passives::register_passive_and_defence_rules(&mut reg)?;
    crate::rules_supports::register_supports(&mut reg)?;
    Ok(reg)
}

/// Only events sourced from monster power scale with the unique-monster penalty.
pub(crate) const POWER_EVENTS: &[(&str, G)] = &[
    ("attack_hit", G::AttackHit),
    ("heavy_stun", G::HeavyStun),
    ("ignite", G::Ignite),
    ("armour_break", G::ArmourBreak),
    ("freeze", G::Freeze),
    ("elemental_hit", G::ElementalHit),
    ("chaos_hit", G::ChaosHit),
];

fn register_glory(reg: &mut BindingRegistry) -> Result<(), String> {
    for &(event, key) in POWER_EVENTS {
        reg.register_single(
            format!("active_skill_generates_mp_%_glory_per_{event}"),
            vec![m(
                T::Player,
                K::Glory(key),
                M::Base,
                U::PercentPoints,
                TM::NONE,
            )],
        )?;
    }
    #[rustfmt::skip]
    let rows = [
        ("active_skill_requires_X_glory", G::Required, FLAT, TM::NONE),
        ("support_glory_required_+%_final", G::Required, MORE, TM::NONE),
        ("skills_maximum_glory_is_double_required_glory", G::DoubleCapacity, FLAT, TM::NONE),
        ("chance_to_retain_40%_of_glory_on_use_%", G::Retain, PERCENT, TM::NONE),
        ("chance_to_not_consume_glory_%", G::Conserve, PERCENT, TM::NONE),
        ("on_banner_expiry_recover_%_of_required_glory", G::Refund, PERCENT, TM::BANNER),
        ("gain_X_glory_when_an_enemy_is_killed", G::Kill, FLAT, TM::NONE),
        ("gain_X_glory_when_hit_by_an_enemy", G::HitTaken, FLAT, TM::NONE),
        ("active_skill_generates_X_glory_per_boosted_skill_use", G::Boost, FLAT, TM::NONE),
        ("banners_gain_X_glory_per_second", G::Second, FLAT, TM::BANNER),
        ("skill_glory_gain_per_2_seconds", G::TwoSeconds, FLAT, TM::NONE),
    ];
    for (id, stat, (mode, unit), req) in rows {
        reg.register_single(id, vec![m(T::Player, K::Glory(stat), mode, unit, req)])?;
    }
    Ok(())
}

fn register_self_ailments(reg: &mut BindingRegistry) -> Result<(), String> {
    for (name, tag) in TM::AILMENTS {
        let mut bind =
            |id, key, mode, unit| reg.register_single(id, vec![m(T::Player, key, mode, unit, tag)]);
        bind(
            format!("base_avoid_{name}_%"),
            K::SelfAilmentAvoidance,
            M::Base,
            U::PercentPoints,
        )?;
        if matches!(tag, TM::BLEED | TM::POISON) {
            bind(
                format!("self_{name}_duration_+%"),
                K::SelfAilmentDuration,
                M::Inc,
                U::PercentPoints,
            )?;
            continue;
        }
        bind(
            format!("base_self_{name}_duration_-%"),
            K::SelfAilmentDuration,
            M::Inc,
            U::NegatedPercent,
        )?;
        if tag != TM::CHILL {
            reg.register_single(
                format!("support_{name}_protection_spirit_cost_{name}_duration_on_self_+%_final"),
                vec![m(
                    T::BuffOwner,
                    K::SelfAilmentDuration,
                    M::More,
                    U::PercentPoints,
                    tag,
                )],
            )?;
        }
    }
    Ok(())
}

#[rustfmt::skip]
fn register_attribute_pool_and_defence(reg: &mut BindingRegistry) -> Result<(), String> {
    reg_all(reg, T::Player, &[
        ("base_maximum_life", K::Life, FLAT, TM::NONE),
        ("maximum_life_+%", K::Life, INC, TM::NONE),
        ("base_maximum_mana", K::Mana, FLAT, TM::NONE),
        ("maximum_mana_+%", K::Mana, INC, TM::NONE),
        ("base_maximum_energy_shield", K::EnergyShield, FLAT, TM::NONE),
        ("maximum_energy_shield_+%", K::EnergyShield, INC, TM::NONE),
        ("base_maximum_ward", K::Ward, FLAT, TM::NONE),
        ("maximum_ward_+%", K::Ward, INC, TM::NONE),
        ("base_spirit_from_equipment", K::Spirit, FLAT, TM::NONE),
        ("base_spirit", K::Spirit, FLAT, TM::NONE),
        ("spirit_+%", K::Spirit, INC, TM::NONE),
        ("maximum_rage", K::MaxRage, FLAT, TM::NONE),
        ("maximum_darkness", K::Darkness, FLAT, TM::NONE),
        ("additional_strength", K::Strength, FLAT, TM::NONE),
        ("additional_dexterity", K::Dexterity, FLAT, TM::NONE),
        ("additional_intelligence", K::Intelligence, FLAT, TM::NONE),
        ("additional_all_attributes", K::AllAttributes, FLAT, TM::NONE),
        ("base_all_attributes", K::AllAttributes, FLAT, TM::NONE),
        ("strength_+%", K::Strength, INC, TM::NONE),
        ("dexterity_+%", K::Dexterity, INC, TM::NONE),
        ("intelligence_+%", K::Intelligence, INC, TM::NONE),
        ("base_physical_damage_reduction_rating", K::Armour, FLAT, TM::NONE),
        ("physical_damage_reduction_rating_+%", K::Armour, INC, TM::NONE),
        ("base_evasion_rating", K::Evasion, FLAT, TM::NONE),
        ("evasion_rating_+%", K::Evasion, INC, TM::NONE),
        ("base_resist_all_elements_%", K::Resist, PERCENT, TM::ELEM),
        ("additional_maximum_all_elemental_resistances_%", K::MaxResist, PERCENT, TM::ELEM),
        ("base_additional_physical_damage_reduction_%", K::PhysDamageReduction, PERCENT, TM::NONE),
        ("armour_%_applies_to_fire_cold_lightning_damage", K::ArmourAppliesToElem, PERCENT, TM::ELEM),
        ("base_deflection_rating_%_of_evasion_rating", K::DeflectionFromEvasion, PERCENT, TM::NONE),
        ("base_damage_%_deflected", K::DeflectedDamagePct, PERCENT, TM::NONE),
        ("additional_block_%", K::BlockChance, PERCENT, TM::NONE),
        ("additional_block_chance_against_projectiles_%", K::BlockChance, PERCENT, TM::PROJECTILE),
        ("damage_taken_goes_to_mana_%", K::ManaRecoup, PERCENT, TM::NONE),
        ("base_damage_removed_from_mana_before_life_%", K::ManaBeforeLife, PERCENT, TM::NONE),
        ("damage_taken_goes_to_life_over_4_seconds_%", K::LifeRecoup, PERCENT, TM::PHYS),
        ("damage_taken_goes_to_life_mana_es_over_4_seconds_%", K::LifeRecoup, PERCENT, TM::NONE),
        ("deflected_hit_damage_taken_%_recouped_as_life", K::LifeRecoup, PERCENT, TM::PHYS),
        ("base_self_critical_strike_multiplier_-%", K::CritDamageReduction, PERCENT, TM::NONE),
        ("defend_with_%_armour_against_critical_strikes", K::CritDamageReduction, PERCENT, TM::NONE),
        ("stun_threshold_+", K::StunThreshold, FLAT, TM::NONE),
        ("stun_threshold_+%", K::StunThreshold, INC, TM::NONE),
        ("ailment_threshold_+", K::AilmentThreshold, FLAT, TM::NONE),
        ("ailment_threshold_+%", K::AilmentThreshold, INC, TM::NONE),
        ("avoid_all_elemental_status_%", K::SelfAilmentAvoidance, PERCENT, TM::ELEM),
        ("base_avoid_stun_%", K::StunThreshold, PERCENT, TM::NONE),
        ("chaos_damage_taken_over_time_+%", K::DamageTaken, INC, TM::CHAOS | TM::DOT),
        ("curse_effect_on_self_+%", K::CurseEffectOnSelf, INC, TM::NONE),
        ("base_enemy_critical_strike_chance_+%_against_self", K::CritDamageReduction, PERCENT, TM::NONE),
        ("life_lost_%_per_minute_nonlethal", K::LifeRegenPct, (M::Base, U::NegatedPercent), TM::NONE),
        ("oracle_maximum_life_+%_final", K::Life, MORE, TM::NONE),
        ("oracle_maximum_mana_+%_final", K::Mana, MORE, TM::NONE),
        ("berserker_damage_+%_final", K::Damage, MORE, TM::NONE),
        ("damage_removed_from_spectres_before_life_or_es_%", K::Unmodeled, PERCENT, TM::NONE),
        ("reflect_damage_taken_and_minion_reflect_damage_taken_+%", K::Unmodeled, INC, TM::NONE),
        ("essence_buff_elemental_damage_taken_+%", K::Unmodeled, INC, TM::ELEM),
        ("essence_display_elemental_damage_taken_while_not_moving_+%", K::Unmodeled, INC, TM::ELEM),
    ])?;
    reg.register_single(
        "elemental_ailment_types_apply_damage_taken_+%",
        vec![mt(T::Enemy, K::EnemyDamageTaken, M::Inc, U::PercentPoints, TM::NONE, vec![Tag::per_var(V::EnemyElementalAilments, 1.0)])],
    )
}

#[rustfmt::skip]
fn register_local_item_stats(reg: &mut BindingRegistry) -> Result<(), String> {
    reg_all(reg, T::SelfItem, &[
        ("local_base_stun_duration_+%", K::AilmentDuration, INC, TM::STUN | TM::ATTACK),
        ("local_hit_damage_stun_multiplier_+%", K::Buildup, INC, TM::STUN | TM::ATTACK),
        ("local_physical_damage_+%", K::LocalWeaponPhysPct, INC, TM::NONE),
        ("local_attack_speed_+%", K::LocalWeaponAttackSpeedPct, INC, TM::NONE),
        ("local_critical_strike_chance", K::LocalWeaponCritFlat, PERMYRIAD, TM::NONE),
        ("local_critical_strike_chance_+%", K::LocalWeaponCritPct, INC, TM::NONE),
        ("local_critical_strike_multiplier_+", K::LocalWeaponCritMult, PERCENT, TM::NONE),
        ("local_accuracy_rating", K::LocalWeaponAccuracy, FLAT, TM::NONE),
        ("local_weapon_range_+", K::MeleeRange, FLAT, TM::NONE),
        ("local_+%_weapon_range", K::MeleeRange, INC, TM::NONE),
        ("local_always_hit", K::Flag(F::AlwaysHit), FLAG, TM::NONE),
        ("local_weapon_accuracy_is_unaffected_by_distance", K::Flag(F::NoAccuracyPenalty), FLAG, TM::NONE),
        ("local_maximum_quality_+", K::Unmodeled, FLAT, TM::NONE),
        ("local_chance_to_bleed_on_hit_%", K::LocalBleedChance, PERCENT, TM::NONE),
        ("local_chance_to_bleed_on_hit_25%", K::LocalBleedChance, PERCENT, TM::NONE),
        ("local_chaos_penetration_%", K::Penetration, PERCENT, TM::CHAOS),
        ("local_display_socketed_gems_attack_and_cast_speed_+%_final", K::Unmodeled, MORE, TM::NONE),
        ("local_display_socketed_gems_damage_over_time_+%_final", K::Unmodeled, MORE, TM::DOT),
        ("local_display_socketed_gems_elemental_damage_+%_final", K::Unmodeled, MORE, TM::ELEM),
        ("local_display_socketed_gems_additional_critical_strike_chance_%", K::Unmodeled, PERCENT, TM::NONE),
        ("local_display_socketed_gems_have_%_chance_to_ignite_with_fire_damage", K::Unmodeled, PERCENT, TM::IGNITE),
        ("local_display_socketed_non_curse_aura_gems_effect_+%", K::Unmodeled, INC, TM::AURA),
        ("local_socketed_aura_gem_level_+", K::Unmodeled, FLAT, TM::AURA),
        ("local_socketed_support_gem_level_+", K::Unmodeled, FLAT, TM::NONE),
        ("local_explicit_elemental_damage_mod_effect_+%", K::Unmodeled, INC, TM::ELEM),
        ("gain_alchemists_genius_on_flask_use_%", K::Unmodeled, PERCENT, TM::FLASK),
        ("local_chance_to_gain_onslaught_on_killing_blow_%", K::OnKillChance, PERCENT, TM::ATTACK | TM::ONSLAUGHT),
        ("local_life_gain_per_target", K::GainOnHit, FLAT, TM::ATTACK | TM::LIFE),
        ("local_weapon_daze_chance_%", K::OnHitChance, PERCENT, TM::ATTACK | TM::DAZE),
    ])?;
    reg.register_single("local_display_socketed_gems_damage_+%_final_while_on_low_life", vec![mc(T::SelfItem, K::Unmodeled, M::More, U::PercentPoints, TM::NONE, C::OnLowLife)])?;
    Ok(())
}

#[rustfmt::skip]
fn register_offence_and_skill_stats(reg: &mut BindingRegistry) -> Result<(), String> {
    for (name, tag) in [("power", TM::POWER), ("frenzy", TM::FRENZY), ("endurance", TM::ENDURANCE)] {
        reg_all(reg, T::Player, &[
            (&format!("max_{name}_charges"), K::MaxCharges, FLAT, tag),
            (&format!("base_{name}_charge_skip_consume_chance_%"), K::ChargeRetention, PERCENT, tag),
            (&format!("chance_to_gain_1_more_{name}_charge_%"), K::Charge(Q::Extra), PERCENT, tag),
            (&format!("chance_to_grant_{name}_charge_to_nearby_allies_on_hit_%"), K::Charge(Q::AllyOnHit), PERCENT, tag),
            (&format!("{}{name}_charge_duration_+%", if name == "frenzy" { "base_" } else { "" }), K::Charge(Q::Duration), INC, tag),
        ])?;
    }
    reg.register_single("ignite_shock_chill_duration_+%", [TM::IGNITE,TM::SHOCK,TM::CHILL]
        .map(|tag| m(T::Player,K::AilmentDuration,M::Inc,U::PercentPoints,tag)).into())?;
    reg_all(reg, T::Player, &[
        ("damage_+%", K::Damage, INC, TM::NONE),
        ("elemental_damage_with_attack_skills_+%", K::Damage, INC, TM::ATTACK | TM::ELEM),
        ("damage_+%_with_bow_skills", K::Damage, INC, TM::ATTACK | TM::BOW),
        ("staff_mod_all_spell_damage_+%_final", K::Damage, MORE, TM::SPELL),
        ("wand_mod_all_spell_damage_+%_final", K::Damage, MORE, TM::SPELL),
        ("foci_mod_all_spell_damage_+%_final", K::Damage, MORE, TM::SPELL),
        ("attack_speed_+%", K::Speed, INC, TM::ATTACK),
        ("critical_strike_chance_+%", K::CritChance, INC, TM::NONE),
        ("additional_base_critical_strike_chance", K::BaseCritChance, PERMYRIAD, TM::NONE),
        ("attack_crit_chance_override_%", K::BaseCritChance, (M::Override, U::PercentPoints), TM::ATTACK),
        ("fire_spell_additional_critical_strike_chance_permyriad", K::BaseCritChance, PERMYRIAD, TM::SPELL),
        ("accuracy_rating", K::Accuracy, FLAT, TM::NONE),
        ("accuracy_range_penalty_+%", K::AccuracyPenalty, INC, TM::ATTACK),
        ("distance_scaled_accuracy_rating_penalty_+%", K::AccuracyPenalty, INC, TM::ATTACK),
        ("accuracy_is_unaffected_by_distance", K::Flag(F::NoAccuracyPenalty), FLAG, TM::NONE),
        ("deadeye_accuracy_unaffected_by_range", K::Flag(F::NoAccuracyPenalty), FLAG, TM::NONE),
        ("enemy_hits_against_you_have_distance_based_accuracy_falloff", K::Flag(F::EnemyAccuracyFalloff), FLAG, TM::NONE),
        ("critical_hit_damage_bonus_+1%_per_X_accuracy_rating", K::AccuracyPerCritBonus, FLAT, TM::NONE),
        ("reduce_enemy_elemental_resistance_%", K::Penetration, PERCENT, TM::ELEM),
        ("base_penetrate_elemental_resistances_%", K::Penetration, PERCENT, TM::ELEM),
        ("base_attack_damage_penetrates_elemental_resist_%", K::Penetration, PERCENT, TM::ATTACK | TM::ELEM),
        ("local_elemental_penetration_%", K::Penetration, PERCENT, TM::ELEM),
        ("reduce_enemy_chaos_resistance_with_weapons_%", K::Penetration, PERCENT, TM::CHAOS),
        ("projectile_speed_additive_modifiers_also_apply_to_projectile_damage", K::Flag(F::ProjSpeedToDamage), FLAG, TM::NONE),
        ("ignite_chance_+%", K::AilmentChance, INC, TM::IGNITE),
        ("base_chance_to_ignite_%", K::AilmentChance, PERCENT, TM::IGNITE),
        ("shock_chance_+%", K::AilmentChance, INC, TM::SHOCK),
        ("base_chance_to_shock_%", K::AilmentChance, PERCENT, TM::SHOCK),
        ("bleed_on_hit_with_attacks_%", K::AilmentChance, PERCENT, TM::ATTACK | TM::BLEED),
        ("base_chance_to_poison_on_hit_%", K::AilmentChance, PERCENT, TM::POISON),
        ("hit_damage_freeze_multiplier_+%", K::Buildup, INC, TM::FREEZE),
        ("ailment_effect_+%", K::AilmentEffect, INC, TM::AILMENT),
        ("base_damaging_ailment_effect_+%", K::AilmentEffect, INC, TM::DAMAGING_AILMENT),
        ("base_bleeding_effect_+%", K::AilmentEffect, INC, TM::BLEED),
        ("base_ignite_effect_+%", K::AilmentEffect, INC, TM::IGNITE),
        ("shock_effect_+%", K::AilmentEffect, INC, TM::SHOCK),
        ("base_poison_effect_+%", K::AilmentEffect, INC, TM::POISON),
        ("critical_hit_damaging_ailment_effect_+%", K::CritAilmentEffect, INC, TM::NONE),
        ("spell_elemental_ailment_magnitude_+%", K::AilmentEffect, INC, TM::SPELL),
        ("spell_impale_magnitude_+%", K::Unmodeled, INC, TM::SPELL),
        ("base_all_ailment_duration_+%", K::AilmentDuration, INC, TM::AILMENT),
        ("damaging_ailment_duration_+%", K::AilmentDuration, INC, TM::DAMAGING_AILMENT),
        ("base_bleed_duration_+%", K::AilmentDuration, INC, TM::BLEED),
        ("base_poison_duration_+%", K::AilmentDuration, INC, TM::POISON),
        ("damaging_ailments_deal_damage_+%_faster", K::AilmentFaster, INC, TM::DAMAGING_AILMENT),
        ("faster_burn_%", K::AilmentFaster, INC, TM::IGNITE),
        ("faster_poison_%", K::AilmentFaster, INC, TM::POISON),
        ("ignite_duration_+%", K::AilmentDuration, INC, TM::IGNITE),
        ("number_of_additional_poison_stacks", K::PoisonStackLimit, FLAT, TM::NONE),
        ("kill_enemy_on_hit_if_under_10%_life", K::Flag(F::CullingStrike), FLAG, TM::NONE),
        ("withered_magnitude_+%", K::WitheredEffect, INC, TM::NONE),
        ("exposure_effect_+%", K::ExposureEffect, INC, TM::NONE),
        ("curse_effect_+%", K::BuffEffect, INC, TM::CURSE),
        ("unique_jewel_curse_duration_+%_final", K::SkillDuration, MORE, TM::CURSE),
        ("number_of_additional_curses_allowed", K::CurseLimit, FLAT, TM::CURSE),
        ("curse_delay_+%", K::CurseDelay, INC, TM::CURSE),
        ("mark_effect_+%", K::MarkEffect, INC, TM::MARK),
        ("mark_use_speed_+%", K::Speed, INC, TM::MARK),
        ("marked_enemy_damage_taken_+%", K::EnemyDamageTaken, INC, TM::MARK),
        ("your_marks_spread_to_a_nearby_enemies_on_consume_%_chance", K::OnConsumeChance, PERCENT, TM::MARK),
        ("grenade_skill_cooldown_count_+", K::CooldownUses, FLAT, TM::GRENADE),
        ("added_cooldown_count_if_not_instant", K::CooldownUses, FLAT, TM::NONE),
        ("placing_traps_cooldown_recovery_+%", K::CooldownRecovery, INC, TM::TRAP),
        ("base_mana_cost_efficiency_+%", K::CostEfficiency, INC, TM::MANA),
        ("base_spell_mana_cost_efficiency_+%", K::CostEfficiency, INC, TM::SPELL | TM::MANA),
        ("base_ward_cost_efficiency_+%", K::CostEfficiency, INC, TM::WARD),
        ("base_rage_cost_efficiency_+%", K::CostEfficiency, INC, TM::RAGE),
        ("attack_mana_cost_+%", K::Cost, INC, TM::ATTACK | TM::MANA),
        ("base_mana_reservation_efficiency_+%", K::ReservationEfficiency, INC, TM::NONE),
        ("reservation_efficiency_+%_of_minion_skills", K::ReservationEfficiency, INC, TM::MINION),
        ("skill_effect_duration_+%", K::SkillDuration, INC, TM::NONE),
        ("offering_duration_+%", K::Unmodeled, INC, TM::OFFERING),
        ("offering_spells_effect_+%", K::BuffEffect, INC, TM::OFFERING),
        ("aura_effect_+%", K::BuffEffect, INC, TM::AURA),
        ("each_arrow_fired_gains_random_perdandus_prefix", K::Projectile(P::RandomArrow), FLAT, TM::BOW | TM::ATTACK),
        ("projectile_base_number_of_targets_to_pierce", K::Projectile(P::Pierces), FLAT, TM::NONE),
        ("arrow_base_number_of_targets_to_pierce", K::Projectile(P::Pierces), FLAT, TM::BOW | TM::ATTACK),
        ("base_chance_to_pierce_%", K::Projectile(P::PierceChance), PERCENT, TM::NONE),
        ("always_pierce", K::Projectile(P::AlwaysPierce), FLAT, TM::NONE),
        ("arrows_always_pierce_after_forking", K::Projectile(P::PierceAfterFork), FLAT, TM::BOW | TM::ATTACK),
        ("projectiles_fork", K::Projectile(P::Fork), FLAT, TM::NONE),
        ("arrows_fork", K::Projectile(P::Fork), FLAT, TM::BOW | TM::ATTACK),
        ("attack_projectiles_fork", K::Projectile(P::Fork), FLAT, TM::ATTACK),
        ("non_projectile_chaining_lightning_skill_additional_chains", K::NonProjectileLightningChains, FLAT, TM::NONE),
        ("projectile_chance_to_fork_%", K::Projectile(P::ForkChance), PERCENT, TM::NONE),
        ("chance_to_fork_extra_projectile_%", K::Projectile(P::ExtraFork), PERCENT, TM::NONE),
        ("base_projectiles_cannot_chain", K::Projectile(P::CannotChain), FLAT, TM::NONE),
        ("base_additional_chain_chance_%", K::Projectile(P::ChainChance), PERCENT, TM::NONE),
        ("local_additional_attack_chain_chance_%", K::Projectile(P::ChainChance), PERCENT, TM::ATTACK),
        ("projectile_chance_to_chain_1_extra_time_from_terrain_%", K::Projectile(P::TerrainChance), PERCENT, TM::NONE),
        ("base_projectile_speed_+%", K::ProjectileSpeed, INC, TM::NONE),
        ("base_arrow_speed_+%", K::ProjectileSpeed, INC, TM::BOW | TM::ATTACK),
        ("chance_to_fire_1_additional_projectile_%_with_rollover", K::ExtraProjectileChance, PERCENT, TM::NONE),
        ("chance_to_fire_1_additional_projectile_%_with_rollover_with_bow_attacks", K::ExtraProjectileChance, PERCENT, TM::BOW | TM::ATTACK),
        ("number_of_additional_arrows", K::ExtraProjectiles, FLAT, TM::BOW | TM::ATTACK),
        ("bow_rain_skills_number_of_arrows_+%", K::ExtraProjectiles, INC, TM::BOW | TM::RAIN),
        ("melee_attacks_number_of_additional_projectiles", K::ExtraProjectiles, FLAT, TM::MELEE),
        ("grenade_skill_number_of_additional_projectiles", K::ExtraProjectiles, FLAT, TM::GRENADE),
        ("spell_skills_fire_2_additional_projectiles_final_chance_%", K::ExtraVolleyChance(2), PERCENT, TM::SPELL),
        ("your_slam_aftershock_chance_%", K::AftershockChance, PERCENT, TM::SLAM),
        ("armour_break_amount_+%", K::ArmourBreakAmount, INC, TM::NONE),
        ("broken_armour_and_sundered_armour_debuff_effect_+%", K::BrokenArmourEffect, INC, TM::NONE),
        ("armour_break_and_sundered_armour_duration_+%", K::ArmourBreakDuration, INC, TM::NONE),
        ("fully_broken_armour_and_sundered_armour_duration_ms_+", K::ArmourBreakDuration, MILLISECONDS, TM::NONE),
        ("base_aggravate_bleeding_on_attack_hit_chance_%", K::OnHitChance, PERCENT, TM::ATTACK | TM::BLEED),
        ("aggravate_bleeding_older_than_ms_on_hit", K::AggravateDelay, MILLISECONDS, TM::ATTACK),
        ("base_aggravate_bleeding_when_inflicted_chance_%", K::AggravateBleedChance, PERCENT, TM::NONE),
        ("base_bleed_chance_is_poison_chance_instead", K::Flag(F::BleedBecomesPoison), FLAG, TM::NONE),
        ("base_poison_chance_is_bleed_chance_instead", K::Flag(F::PoisonBecomesBleed), FLAG, TM::NONE),
        ("poison_on_critical_strike", K::Flag(F::PoisonOnCrit), FLAG, TM::NONE),
        ("poison_reflected_to_self", K::Flag(F::ReflectPoison), FLAG, TM::POISON),
        ("apply_anaemia_magnitude_on_hit", K::AilmentEffect, FLAT, TM::BLEED),
        ("decay_inflicted_+%", K::Decay, INC, TM::NONE),
        ("skill_grants_apply_X_decay_on_hit_with_non_herald_attacks", K::Decay, FLAT, TM::ATTACK),
        ("base_decay_inflicted_on_hit_with_non_herald_attacks", K::Decay, FLAT, TM::ATTACK),
        ("chance_to_crush_on_hit_%", K::OnHitChance, PERCENT, TM::CRUSH),
        ("attacks_chance_to_blind_on_hit_%", K::OnHitChance, PERCENT, TM::ATTACK | TM::BLIND),
        ("base_chance_to_daze_%", K::OnHitChance, PERCENT, TM::DAZE),
        ("base_onlsaught_on_hit_%_chance", K::OnHitChance, PERCENT, TM::ONSLAUGHT),
        ("gain_onslaught_for_3_seconds_%_chance_when_hit", K::WhenHitChance, PERCENT, TM::ONSLAUGHT),
        ("summon_totem_cast_speed_+%", K::Speed, INC, TM::TOTEM),
        ("additional_ballista_totems_allowed", K::Unmodeled, FLAT, TM::TOTEM),
        ("base_number_of_traps_allowed", K::Unmodeled, FLAT, TM::TRAP),
        ("trap_trigger_radius_+%", K::Unmodeled, INC, TM::TRAP),
        ("base_number_of_crossbow_bolts", K::CrossbowBolts, (M::Override, U::Flat), TM::CROSSBOW),
        ("warcry_speed_+%", K::Speed, INC, TM::WARCRY),
        ("warcry_monster_power_+%", K::WarcryPower, INC, TM::WARCRY),
        ("warcry_empowers_next_x_melee_attacks", K::ExertedAttacks, FLAT, TM::WARCRY),
        ("skill_additional_fissure_chance_%", K::FissureChance, PERCENT, TM::FISSURE),
        ("number_of_additional_fissures", K::ExtraFissures, FLAT, TM::FISSURE),
        ("physical_damage_to_return_to_melee_attacker", K::Thorns, FLAT, TM::THORNS),
        ("enemies_explode_on_kill", K::Unmodeled, FLAG, TM::NONE),
        ("explode_burning_enemies_for_10%_life_as_fire_on_kill_chance_%", K::Unmodeled, PERCENT, TM::FIRE),
        ("explode_enemies_for_10%_life_as_physical_on_kill_chance_%", K::Unmodeled, PERCENT, TM::PHYS),
        ("explode_enemies_for_25%_life_as_chaos_on_kill_chance_%", K::Unmodeled, PERCENT, TM::CHAOS),
        ("shapeshift_form_stats_effect_+%", K::BuffEffect, INC, TM::SHAPESHIFT),
        ("gain_archon_elemental_after_spending_100%_of_your_maximum_mana", K::Flag(F::GrantElementalArchon), FLAG, TM::MANA),
        ("gain_archon_elemental_when_energy_shield_recharge_starts", K::Flag(F::GrantElementalArchon), FLAG, TM::ES),
        ("archon_no_recovery_period", K::Flag(F::NoBuffRecovery), FLAG, TM::ARCHON),
        ("archon_delay_expires_x%_faster", K::BuffRecovery, INC, TM::ARCHON),
        ("archon_duration_+%", K::BuffDuration, INC, TM::ARCHON),
        ("archon_effect_on_you_+%", K::BuffEffect, INC, TM::ARCHON),
        ("archon_effect_on_you_+%_final_from_passive", K::BuffEffect, MORE, TM::ARCHON),
        ("arcane_surge_effect_on_self_+%", K::BuffEffect, INC, TM::ARCANE_SURGE),
        ("base_slow_potency_+%", K::SlowEffectOnSelf, INC, TM::NONE),
        ("debuff_time_passed_+%", K::SkillDuration, INC, TM::NONE),
        ("created_remnants_have_%_chance_to_duplicate_pick_up_results", K::DuplicateRemnantPickupChance, PERCENT, TM::NONE),
        ("additional_maximum_infusion_stacks", K::MaxInfusions, FLAT, TM::NONE),
        ("maximum_lightning_infusion_stacks", K::MaxInfusions, FLAT, TM::LIGHTNING),
        ("maximum_cold_infusion_stacks", K::MaxInfusions, FLAT, TM::COLD),
        ("maximum_fire_infusion_stacks", K::MaxInfusions, FLAT, TM::FIRE),
        ("surpassing_chance_%_to_gain_1_puppeteer_stack_on_using_command_skill", K::Unmodeled, PERCENT, TM::MINION),
        ("max_puppet_master_stacks_+", K::Unmodeled, FLAT, TM::MINION),
        ("additional_combo_gain_chance_%", K::ExtraComboChance, PERCENT, TM::NONE),
        ("glory_generation_+%", K::GloryGen, INC, TM::NONE),
        ("gain_x_rage_when_hit", K::RageWhenHit, FLAT, TM::NONE),
        ("gain_x_rage_on_melee_hit", K::GainOnHit, FLAT, TM::MELEE | TM::RAGE),
        ("rage_skip_consume_chance_%", K::RageRetention, PERCENT, TM::NONE),
        ("rage_loss_delay_ms_+", K::RageLossDelay, MILLISECONDS, TM::NONE),
        ("rage_loss_delay_recovery_rate_+%", K::RageLossDelay, INC, TM::NONE),
        ("base_maximum_seals_for_skill", K::Unmodeled, FLAT, TM::SPELL),
        ("seal_gain_frequency_+%", K::Unmodeled, INC, TM::SPELL),
        ("charge_skip_consume_chance_%", K::ChargeRetention, PERCENT, TM::NONE),
        ("chance_%_to_double_effect_of_removing_charges", K::ChargeDoubleEffect, PERCENT, TM::NONE),
        ("chance_%_to_double_effect_of_removing_frenzy_charges", K::ChargeDoubleEffect, PERCENT, TM::FRENZY),
        ("keystone_conduit", K::Flag(F::Conduit), FLAG, TM::NONE),
        ("charge_duration_+%", K::Charge(Q::Duration), INC, TM::NONE),
        ("chance_to_gain_1_more_charge_%", K::Charge(Q::Extra), PERCENT, TM::NONE),
        ("chance_to_gain_1_more_random_charge_%", K::Charge(Q::ExtraRandom), PERCENT, TM::NONE),
        ("gain_a_power_charge_when_you_consume_an_elemental_infusion", K::Charge(Q::PowerOnInfusion), FLAT, TM::NONE),
        ("add_power_charge_on_critical_strike_%", K::Charge(Q::PowerOnCrit), PERCENT, TM::NONE),
        ("chance_to_gain_power_charge_on_stun_%", K::Charge(Q::PowerOnStun), PERCENT, TM::NONE),
        ("power_charge_on_block_%_chance", K::Charge(Q::PowerOnBlock), PERCENT, TM::NONE),
        ("power_frenzy_or_endurance_charge_on_kill_%", K::Charge(Q::RandomOnKill), PERCENT, TM::NONE),
        ("chance_%_to_gain_archon_of_nature_on_overgrowing_plant", K::Unmodeled, PERCENT, TM::ARCHON),
        ("chance_%_to_gain_archon_of_undeath_when_you_create_an_offering", K::Unmodeled, PERCENT, TM::ARCHON),
        ("base_movement_velocity_+%", K::MovementSpeed, INC, TM::NONE),
        ("sprint_movement_speed_+%", K::MovementSpeed, INC, TM::SPRINT),
        ("invocation_skill_maximum_energy_+%", K::MetaEnergyGen, INC, TM::TRIGGERED),
        ("bell_hit_limit", K::Unmodeled, FLAT, TM::TOTEM),
        ("elemental_skill_limit_+", K::Unmodeled, FLAT, TM::TOTEM),
        ("base_number_of_essence_spirits_allowed", K::Unmodeled, FLAT, TM::MINION),
        ("base_number_of_shades_limit_+", K::Unmodeled, FLAT, TM::MINION),
        ("local_non_unique_item_explicit_prefix_mod_magnitudes_+%", K::Unmodeled, INC, TM::NONE),
        ("local_rune_effect_+%", K::Unmodeled, INC, TM::NONE),
        ("local_additional_charm_slots", K::Unmodeled, FLAT, TM::CHARM),
        ("base_all_ailment_duration_on_self_+%", K::SelfAilmentDuration, INC, TM::AILMENT),
        ("immune_to_bleeding", K::SelfImmunity, FLAT, TM::BLEED),
        ("cannot_be_poisoned", K::SelfImmunity, FLAT, TM::POISON),
        ("base_immune_to_chill", K::SelfImmunity, FLAT, TM::CHILL),
        ("base_cannot_be_frozen", K::SelfImmunity, FLAT, TM::FREEZE),
        ("base_cannot_be_electrocuted", K::SelfImmunity, FLAT, TM::ELECTROCUTE),
        ("immune_to_maim", K::SelfImmunity, FLAT, TM::NONE),
        ("immune_to_hinder", K::SelfImmunity, FLAT, TM::NONE),
        ("immune_to_exposure", K::SelfImmunity, FLAT, TM::NONE),
        ("cannot_be_inflicted_by_corrupted_blood", K::SelfImmunity, FLAT, TM::BLEED),
        ("elemental_resistance_cannot_be_lowered_by_curses", K::SelfImmunity, FLAT, TM::NONE),
        ("self_take_no_extra_damage_from_critical_strikes", K::Flag(F::NoExtraCritDamageTaken), FLAG, TM::NONE),
        ("you_count_as_low_life", K::Flag(F::AlwaysLowLife), FLAG, TM::NONE),
        ("nearby_enemies_chilled_on_block", K::AilmentChance, FLAT, TM::CHILL),
    ])?;
    reg.register_single("base_elemental_status_ailment_duration_+%", vec![EffectOp::Mod {
        target: T::Player, key: K::AilmentDuration, mode: M::Inc, unit: U::PercentPoints,
        req: TM::AILMENT, exc: TM::BLEED | TM::POISON, expr: ValueExpr::Slot(0), tags: vec![],
    }])?;
    reg.register_single("mana_reservation_efficiency_-2%_per_1", vec![EffectOp::Mod { target: T::Player, key: K::Unmodeled, mode: M::Inc, unit: U::PercentPoints, req: TM::NONE, exc: TM::NONE, expr: ValueExpr::Scale { slot: 0, factor: -2.0 }, tags: vec![] }])?;
    reg.register_single("max_fortification_+1_per_5", vec![EffectOp::Mod { target: T::Player, key: K::PhysDamageReduction, mode: M::Cap, unit: U::Flat, req: TM::NONE, exc: TM::NONE, expr: ValueExpr::Scale { slot: 0, factor: 0.2 }, tags: vec![] }])
}

#[rustfmt::skip]
fn register_recovery_and_utility_stats(reg: &mut BindingRegistry) -> Result<(), String> {
    for (name, tag) in [("fire", TM::FIRE), ("cold", TM::COLD), ("lightning", TM::LIGHTNING), ("chaos", TM::CHAOS)] {
        reg.register_single(format!("charm_empowerment_{name}_damage_taken_+%_final"), vec![m(T::Player,K::DamageTaken,M::More,U::PercentPoints,tag)])?;
    }
    let spirit = m(T::Player, K::CharmSpiritDuration, M::Base, U::Flat, TM::CHARM);
    for name in ["stag", "cat", "ox", "wolf", "bear", "boar", "fox", "monkey", "owl", "primate", "rabbit", "serpent"] {
        reg.register_single(format!("charm_possesed_by_{name}_spirit_for_x_seconds_when_used"),vec![spirit.clone()])?;
    }

    for (name, resource) in [("life", TM::LIFE), ("mana", TM::MANA), ("energy_shield", TM::ES)] {
        reg_all(reg, T::Player, &[
            (&format!("base_{name}_leech_rate_+%"), K::LeechRate, INC, resource),
            (&format!("base_cannot_leech_{name}"), K::Flag(F::CannotLeech), FLAG, resource),
        ])?;
        if resource != TM::ES {
            reg_all(reg, T::Player, &[
                (&format!("base_{name}_leech_from_physical_attack_damage_permyriad"), K::PhysicalLeech, PERMYRIAD, resource | TM::ATTACK),
                (&format!("base_{name}_leech_amount_+%"), K::LeechAmount, INC, resource),
            ])?;
            reg_all(reg, T::SelfItem, &[
                (&format!("local_{name}_leech_from_physical_damage_permyriad"), K::PhysicalLeech, PERMYRIAD, resource | TM::ATTACK),
            ])?;
        }
    }
    for (name, tag) in [("fire", TM::FIRE), ("cold", TM::COLD), ("lightning", TM::LIGHTNING)] {
        reg.register_single(format!("life_leech_also_recovers_based_on_{name}_damage"),
            vec![mflag(T::Player, F::Contributes, TM::LIFE | tag, vec![])])?;
    }
    reg.register_single("leech_also_recovers_based_on_chaos_damage_as_well",
        [TM::LIFE, TM::MANA, TM::ES].map(|r| mflag(T::Player, F::Contributes, r | TM::CHAOS, vec![])).into())?;
    reg_all(reg, T::Player, &[
        ("local_spirit_+%", K::Spirit, INC, TM::NONE),
        ("base_life_regeneration_rate_per_minute", K::LifeRegen, PER_MINUTE, TM::NONE),
        ("mana_regeneration_rate_+%", K::ManaRegen, INC, TM::NONE),
        ("energy_shield_recharge_rate_+%", K::EsRechargeRate, INC, TM::NONE),
        ("energy_shield_recharge_starts_X_ms_sooner", K::EsRechargeDelay, MILLISECONDS, TM::NONE),
        ("energy_shield_delay_-%", K::EsRechargeDelay, (M::Inc, U::NegatedPercent), TM::NONE),
        ("ward_regeneration_rate_+%", K::WardRegen, INC, TM::NONE),
        ("mana_regeneration_rate_+%_final_from_caster_weapon_runic_ward_socketable", K::ManaRegen, MORE, TM::NONE),
        ("recover_ward_as_well_as_mana_from_mana_regeneration", K::Flag(F::ManaRegenAlsoWard), FLAG, TM::NONE),
        ("base_life_leech_from_any_attack_damage_permyriad", K::HitLeech, PERMYRIAD, TM::LIFE | TM::ATTACK),
        ("base_life_leech_from_all_spell_damage_permyriad", K::HitLeech, PERMYRIAD, TM::LIFE | TM::SPELL),
        ("base_life_leech_does_not_stop_at_full_life", K::Flag(F::RetainLeech), FLAG, TM::LIFE),
        ("life_leech_from_source_not_removed_at_full_life", K::Flag(F::RetainLeech), FLAG, TM::LIFE),
        ("life_leech_can_overcap_life", K::Flag(F::OverflowLeech), FLAG, TM::LIFE),
        ("base_cannot_leech", K::Flag(F::CannotLeech), FLAG, TM::NONE),
        ("convert_all_life_leech_to_energy_shield_leech", K::Flag(F::LeechToEs), FLAG, TM::NONE),
        ("mana_leech_from_elemental_instead", K::Flag(F::ElementalLeech), FLAG, TM::MANA),
        ("mana_leech_also_recovers_based_on_lightning_damage", K::Flag(F::Contributes), FLAG, TM::MANA | TM::LIGHTNING),
        ("skill_grants_leech_%_blood_loss_of_target_on_kill", K::BloodLossOnKill, PERCENT, TM::NONE),
        ("skill_grants_leech_life_equal_to_%_blood_loss_consumed", K::BloodLossConsumed, PERCENT, TM::NONE),
        ("base_life_gained_on_enemy_death", K::LifeOnKillFlat, FLAT, TM::LIFE),
        ("base_mana_gained_on_enemy_death", K::ManaOnKillFlat, FLAT, TM::MANA),
        ("recover_%_maximum_life_on_kill", K::LifeOnKillPct, PERCENT, TM::LIFE),
        ("recover_%_maximum_mana_on_kill", K::ManaOnKillPct, PERCENT, TM::MANA),
        ("maximum_mana_%_gained_on_kill", K::ManaOnKillPct, PERCENT, TM::MANA),
        ("recover_maximum_life_on_enemy_killed_chance_%", K::LifeOnKillPct, PERCENT, TM::LIFE),
        ("base_life_gain_per_target", K::GainOnHit, FLAT, TM::ATTACK | TM::LIFE),
        ("life_gained_on_block", K::BlockRecovery, FLAT, TM::LIFE),
        ("recover_X_life_on_block", K::BlockRecovery, FLAT, TM::LIFE),
        ("mana_gained_on_block", K::BlockRecovery, FLAT, TM::MANA),
        ("mana_%_gained_on_block", K::BlockRecovery, PERCENT, TM::MANA),
        ("recover_X_ward_on_block", K::BlockRecovery, FLAT, TM::WARD),
        ("recover_X_ward_on_charm_use", K::CharmRecovery, FLAT, TM::WARD),
        ("restore_life_on_warcry_%", K::WarcryRecoveryPct, PERCENT, TM::WARCRY),
        ("recover_10%_of_maximum_mana_on_skill_use_%", K::OnUseChance, PERCENT, TM::MANA),
        ("mana_degeneration_%_per_minute_not_in_grace", K::ManaDegenPct, PER_MINUTE, TM::NONE),
        // Flask & Charm recovery, charges, guard & spirit mechanics
        // Recovery amount is distinct from recovery speed, charges and duration.
        ("flask_life_to_recover_+%", K::FlaskRecovery, INC, TM::FLASK | TM::LIFE),
        ("unique_body_armour_life_flask_life_recovery_+%_final", K::FlaskRecovery, MORE, TM::FLASK | TM::LIFE),
        ("flask_mana_to_recover_+%", K::FlaskRecovery, INC, TM::FLASK | TM::MANA),
        ("flask_life_and_mana_to_recover_+%", K::FlaskRecovery, INC, TM::FLASK),
        ("local_flask_life_to_recover_+%", K::FlaskRecovery, INC, TM::FLASK | TM::LIFE),
        ("local_flask_life_to_recover_+%_final", K::FlaskRecovery, MORE, TM::FLASK | TM::LIFE),
        ("local_flask_mana_to_recover_+%", K::FlaskRecovery, INC, TM::FLASK | TM::MANA),
        ("flask_life_recovery_rate_+%", K::FlaskRecoveryRate, INC, TM::FLASK | TM::LIFE),
        ("flask_mana_recovery_rate_+%", K::FlaskRecoveryRate, INC, TM::FLASK | TM::MANA),
        ("primalist_charm_charges_gained_+%_final", K::ChargesPerMinute, MORE, TM::CHARM),
        ("flask_recovery_speed_+%", K::FlaskRecoveryRate, INC, TM::FLASK),
        ("charm_effect_+%", K::CharmUtility, INC, TM::CHARM),
        ("flask_charges_gained_+%", K::ChargesPerMinute, INC, TM::FLASK),
        ("life_flask_charges_gained_+%", K::ChargesPerMinute, INC, TM::FLASK | TM::LIFE),
        ("mana_flask_charges_gained_+%", K::ChargesPerMinute, INC, TM::FLASK | TM::MANA),
        ("charm_charges_gained_+%", K::ChargesPerMinute, INC, TM::CHARM),
        ("flask_charges_used_+%", K::ChargesUsed, INC, TM::FLASK),
        ("flask_life_charges_used_+%", K::ChargesUsed, INC, TM::FLASK | TM::LIFE),
        ("flask_mana_charges_used_+%", K::ChargesUsed, INC, TM::FLASK | TM::MANA),
        ("charm_charges_used_+%", K::ChargesUsed, INC, TM::CHARM),
        ("charm_duration_+%", K::ItemDuration, INC, TM::CHARM),
        ("flask_duration_+%", K::ItemDuration, INC, TM::FLASK),
        ("unique_double_presence_radius", K::Flag(F::DoublePresenceRadius), FLAG, TM::NONE),
        ("presence_area_+%", K::PresenceArea, INC, TM::NONE),
        ("remnant_pickup_range_+%", K::RemnantPickupRange, INC, TM::NONE),
        ("dodge_roll_travel_distance_+", K::DodgeRollDistance, FLAT, TM::NONE),
        ("dodge_roll_speed_+%", K::DodgeRollSpeed, INC, TM::NONE),
        ("dodge_roll_base_travel_distance", K::DodgeRollDistance, FLAT, TM::NONE),
        ("local_%_chance_to_gain_flask_charge_on_kill", K::FlaskChargeOnKillChance, PERCENT, TM::FLASK),
        ("local_flask_always_drinking", K::Flag(F::FlaskAlwaysActive), FLAG, TM::NONE),
        ("energy_shield_recharges_on_kill_%", K::OnKillChance, PERCENT, TM::ES),
        ("chance_to_gain_onslaught_on_kill_%", K::OnKillChance, PERCENT, TM::ONSLAUGHT),
        ("body_armour_implicit_gain_power_charge_every_x_ms", K::Charge(Q::Interval), MILLISECONDS, TM::POWER),
        ("body_armour_implicit_gain_frenzy_charge_every_x_ms", K::Charge(Q::Interval), MILLISECONDS, TM::FRENZY),
        ("generate_x_charges_for_any_flask_per_minute", K::ChargesPerMinute, FLAT, TM::FLASK),
        ("generate_x_charges_for_life_flasks_per_minute", K::ChargesPerMinute, FLAT, TM::FLASK | TM::LIFE),
        ("generate_x_charges_for_mana_flasks_per_minute", K::ChargesPerMinute, FLAT, TM::FLASK | TM::MANA),
        ("life_recovery_from_flasks_also_recovers_energy_shield", K::Flag(F::LifeFlaskRecoversEs), FLAG, TM::NONE),
        ("additive_modifiers_to_mana_regeneration_also_apply_to_mana_flask_recovery_amount", K::Flag(F::ManaRegenToManaFlask), FLAG, TM::NONE),
        ("generate_x_charges_for_charms_per_minute", K::ChargesPerMinute, FLAT, TM::CHARM),
        ("cannot_use_charms", K::Flag(F::CannotUseCharms), FLAG, TM::NONE),
        ("charm_energy_shield_recharge_starts_when_used", K::Flag(F::CharmStartsEsRecharge), FLAG, TM::NONE),
        ("double_armour_effect", K::Flag(F::DefendWithDoubleArmour), FLAG, TM::NONE),
        ("unique_boots_secondary_ground_ignite_while_moving_base_fire_damage_%_of_life", K::GroundIgniteLifePct, PERCENT, TM::MOVE),
        ("chance_to_double_armour_effect_on_hit_%", K::DoubleArmourChance, PERCENT, TM::NONE),
        ("charm_ignite_ground_as_though_dealing_fire_damage_equal_to_x%_of_your_maximum_life_when_used", K::GroundIgniteLifePct, PERCENT, TM::CHARM),
        ("enemy_extra_damage_rolls_chance_%", K::EnemyUnluckyDamageChance, PERCENT, TM::NONE),
        // Real defence/threshold/mitigation stats
        ("base_block_%_damage_taken", K::BlockDamageTakenPct, PERCENT, TM::NONE),
        ("base_all_damage_bypass_energy_shield_%", K::EsBypassPct, PERCENT, TM::NONE),
        ("chaos_damage_reduction_%_from_evasion_rating", K::ChaosDrFromEvasion, PERCENT, TM::CHAOS),
        ("x%_of_armour_applies_to_elemental_damage_per_elemental_resistance_below_50%", K::ArmourToElemPerLowRes, PERCENT, TM::NONE),
        ("ward_+_per_armour_and_evasion_rating_on_body_armour", K::WardFromBodyDef, FLAT, TM::BODY_ARMOUR),
        ("ward_+_per_maximum_energy_shield_on_body_armour", K::WardFromBodyDef, FLAT, TM::ES),
        ("elemental_damage_resistance_+%", K::Resist, INC, TM::ELEM),
        ("base_deflection_rating_%_of_armour", K::DeflectionFromArmour, PERCENT, TM::NONE),
        ("add_%_base_armour_on_equipment_to_stun_threshold", K::ArmourToStunThreshold, PERCENT, TM::NONE),
        ("evasion_rating_%_to_gain_as_ailment_threshold", K::EvasionToAilmentThreshold, PERCENT, TM::NONE),
        ("witch_passive_maximum_lightning_damage_+%_final", K::DamageMax, MORE, TM::LIGHTNING),
        ("gain_X_rage_on_ignite_hit", K::GainOnHit, FLAT, TM::IGNITE | TM::RAGE),
        ("base_mana_cost_efficiency_+%_of_mark_skills", K::CostEfficiency, INC, TM::MARK | TM::MANA),
        ("cannot_break_armour", K::Flag(F::CannotBreakArmour), FLAG, TM::NONE),
        ("skill_effect_duration_is_sundered_armour_duration", K::Flag(F::SunderDuration), FLAG, TM::NONE),
        ("physical_damage_is_lucky", K::Flag(F::LuckyDamage), FLAG, TM::PHYS),
        ("critical_strikes_ignore_positive_elemental_resistances", K::Flag(F::CritIgnorePositiveElemRes), FLAG, TM::ELEM),
        ("gain_%_of_damage_as_physical_per_20_life_cost_up_to_40_%", K::LifeCostDamagePct, INC, TM::NONE),
        ("attack_added_physical_damage_%_of_life_cost", K::LifeCostDamagePct, PERCENT, TM::ATTACK),
        ("melee_splash", K::Flag(F::MeleeSplash), FLAG, TM::STRIKE | TM::MELEE),
        ("melee_range_+", K::MeleeRange, FLAT, TM::NONE),
        ("melee_range_+_with_one_handed", K::MeleeRange, FLAT, TM::ONE_HAND),
        ("melee_range_+_with_two_handed", K::MeleeRange, FLAT, TM::TWO_HAND),
        ("melee_hit_damage_stun_multiplier_+%", K::Buildup, INC, TM::STUN | TM::MELEE),
        ("daze_magnitude_+%", K::BuffEffect, INC, TM::DAZE),
        ("daze_duration_+%", K::BuffDuration, INC, TM::DAZE),
        ("sunder_armor_break_extra_magnitude", K::BrokenArmourEffect, PERCENT, TM::NONE),
        ("damage_+%_with_herald_skills", K::Damage, INC, TM::HERALD),
        ("active_skill_area_of_effect_radius_+%_final", K::AreaOfEffect, MORE, TM::NONE),
        ("support_upheaval_area_of_effect_+%_final", K::AreaOfEffect, MORE, TM::NONE),
        ("your_aftershock_area_of_effect_+%", K::AreaOfEffect, INC, TM::SLAM),
        ("fissure_skill_duration_+%", K::SkillDuration, INC, TM::FISSURE),
        ("pin_duration_+%", K::AilmentDuration, INC, TM::PIN),
        ("parry_duration_ms_+", K::SkillDuration, MILLISECONDS, TM::NONE),
        ("banner_buff_lingers_for_X_seconds_after_leaving_area", K::SkillDuration, FLAT, TM::BANNER),
        ("support_ice_bite_base_buff_duration", K::SkillDuration, MILLISECONDS, TM::NONE),
        ("support_ice_bite_vs_unique_buff_duration_+%_final", K::SkillDuration, MORE, TM::NONE),
        ("support_dominus_grasp_chain_count_+%_final", K::ProjectileChains, MORE, TM::PROJECTILE),
        ("master_at_arms_restraint_rage_effect_+%_final", K::BuffEffect, MORE, TM::RAGE),
        ("shock_effect_+%_with_critical_strikes", K::CritAilmentEffect, INC, TM::SHOCK),
        ("leech_%_blood_loss_of_target_on_kill", K::BloodLossOnKill, PERCENT, TM::NONE),
        ("titan_maximum_life_+%_final", K::Life, MORE, TM::NONE),
        ("base_intimidate_effect_+%", K::IntimidateEffect, INC, TM::NONE),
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
    for (id, cond) in [
        ("charm_gain_onslaught_during_effect", C::CharmActive),
        ("gain_onslaught_for_4_seconds_on_minion_death", C::Within(V::SecondsSinceMinionDeath, 4)),
        ("gain_onslaught_for_4_seconds_after_sprinting_for_at_least_4_seconds", C::Within(V::SecondsSinceLongSprint, 4)),
    ] {
        reg.register_single(id, vec![mflag(T::Player, F::GrantOnslaught, TM::NONE, vec![Tag::Cond(cond,false)])])?;
    }
    reg.register_single("charm_defend_with_double_armour_during_effect", vec![
        mflag(T::Player, F::DefendWithDoubleArmour, TM::NONE, vec![Tag::Cond(C::CharmActive, false)]),
    ])?;
    for (id, tag) in [
        ("charm_create_consecrated_ground_when_used", Tag::Cond(C::CharmActive,false)),
        ("gifts_from_above_consecrated_ground_while_stationary", Tag::Cond(C::WhileMoving,true)),
        ("consecrated_ground_while_stationary_radius", Tag::Cond(C::WhileMoving,true)),
    ] {
        reg.register_single(id,vec![mflag(T::Player, F::ConsecratedGround,TM::NONE,vec![tag])])?;
    }
    reg.register_single("charm_enemies_extra_damage_rolls_with_lightning_damage_during_effect", vec![
        EffectOp::Mod { target: T::Player, key: K::EnemyUnluckyDamageChance, mode: M::Base, unit: U::PercentPoints, req: TM::CHARM, exc: TM::NONE, expr: ValueExpr::Const(100.0), tags: vec![Tag::Cond(C::CharmActive, false)] },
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

// A single definition drives both binding and per-recipient projections.
type PresenceGrant = (&'static str, K, (M, U), TM, &'static str);
#[rustfmt::skip]
pub(crate) const PRESENCE: &[PresenceGrant] = &[
    ("allies_in_presence_life_regeneration_rate_per_minute", K::LifeRegen, PER_MINUTE, TM::NONE, "ally_life_regen"),
    ("allies_in_presence_life_regeneration_rate_per_minute_equal_to_their_maximum_life_%", K::LifeRegenPct, PER_MINUTE, TM::NONE, "ally_life_regen_pct"),
    ("allies_in_presence_mana_regeneration_rate_+%", K::ManaRegen, INC, TM::NONE, "ally_mana_regen_mult"),
    ("allies_in_presence_movement_speed_+%", K::MovementSpeed, INC, TM::MOVE, "ally_movement_speed_mult"),
    ("allies_in_presence_damage_+%", K::Damage, INC, TM::NONE, "ally_damage_mult"),
    ("allies_in_presence_critical_strike_chance_+%", K::CritChance, INC, TM::NONE, "ally_crit_chance_mult"),
    ("allies_in_presence_critical_strike_multiplier_+", K::CritMult, PERCENT, TM::NONE, "ally_crit_bonus_pct"),
    ("allies_in_presence_resist_all_elements_%", K::Resist, PERCENT, TM::ELEM, "ally_elemental_resist_pct"),
    ("allies_in_presence_additional_maximum_all_elemental_resistances_%", K::MaxResist, PERCENT, TM::ELEM, "ally_max_elemental_resist_pct"),
    ("allies_in_presence_chaos_damage_resistance_%", K::Resist, PERCENT, TM::CHAOS, "ally_chaos_resist_pct"),
    ("allies_in_presence_attack_speed_+%", K::Speed, INC, TM::ATTACK, "ally_attack_speed_mult"),
    ("allies_in_presence_cast_speed_+%", K::Speed, INC, TM::SPELL, "ally_cast_speed_mult"),
    ("allies_in_presence_glory_generation_+%", K::GloryGen, INC, TM::BANNER, "ally_glory_gen_mult"),
    ("allies_in_presence_all_ailment_duration_on_self_+%", K::SelfAilmentDuration, INC, TM::AILMENT, "ally_self_ailment_duration_mult"),
];

#[rustfmt::skip]
fn register_minion_and_ally_stats(reg: &mut BindingRegistry) -> Result<(), String> {
    reg_all(reg, T::Minion, &[
        ("minion_maximum_life_+%", K::Life, INC, TM::MINION),
        ("minion_damage_+%", K::Damage, INC, TM::MINION),
        ("minion_commanded_skill_damage_+%", K::Damage, INC, TM::MINION),
        ("minion_critical_strike_chance_+%", K::CritChance, INC, TM::MINION),
        ("minion_critical_strike_multiplier_+", K::CritMult, PERCENT, TM::MINION),
        ("minion_elemental_resistance_%", K::Resist, PERCENT, TM::MINION | TM::ELEM),
        ("minion_attack_and_cast_speed_+%", K::Speed, INC, TM::MINION),
        ("minion_command_skill_skill_speed_+%", K::Speed, INC, TM::MINION),
        ("minion_movement_speed_+%", K::MovementSpeed, INC, TM::MINION | TM::MOVE),
        ("minion_resummon_speed_+%", K::Unmodeled, INC, TM::MINION),
        ("minion_skill_area_of_effect_+%", K::AreaOfEffect, INC, TM::MINION),
        ("minion_hit_damage_immobilisation_multiplier_+%", K::Buildup, INC, TM::MINION),
        ("minion_base_damaging_ailment_effect_+%", K::AilmentEffect, INC, TM::DAMAGING_AILMENT),
        ("minion_cooldown_recovery_+%", K::CooldownRecovery, INC, TM::MINION),
        ("minion_chance_to_fire_1_additional_projectile_%_with_rollover", K::Unmodeled, PERCENT, TM::MINION),
        ("minion_armour_break_physical_damage_%_dealt_as_armour_break", K::Unmodeled, PERCENT, TM::MINION),
        ("minion_melee_splash", K::Unmodeled, FLAG, TM::MINION),
        ("minions_are_gigantic_if_have_revived_recently", K::Unmodeled, FLAG, TM::MINION),
        ("temporary_minion_limit_+", K::Unmodeled, FLAT, TM::MINION),
        ("base_minion_duration_+%", K::SkillDuration, INC, TM::MINION),
    ])?;
    reg.register_single("minions_are_gigantic", vec![
        EffectOp::Mod { target: T::Minion, key: K::Life, mode: M::More, unit: U::PercentPoints, req: TM::MINION, exc: TM::NONE, expr: ValueExpr::Const(20.0), tags: vec![] },
        EffectOp::Mod { target: T::Minion, key: K::Damage, mode: M::More, unit: U::PercentPoints, req: TM::MINION, exc: TM::NONE, expr: ValueExpr::Const(20.0), tags: vec![] },
    ])?;
    for &(id, key, (mode, unit), tag, _) in PRESENCE {
        let grant = m(T::AlliesInPresence, key, mode, unit, tag);
        if key == K::Speed || (key == K::Resist && tag == TM::CHAOS) {
            reg.register_single(format!("you_and_{id}"), vec![m(T::Player, key, mode, unit, tag), grant.clone()])?;
        }
        reg.register_single(id, vec![grant])?;
    }
    reg_all(reg, T::AlliesInPresence, &[
        ("total_base_life_regeneration_rate_per_minute_%_granted_to_allies_in_your_presence", K::LifeRegenPct, PER_MINUTE, TM::NONE),
        ("companion_chance_to_poison_on_hit_%", K::AilmentChance, PERCENT, TM::MINION | TM::POISON),
        ("allies_in_presence_accuracy_rating", K::Accuracy, FLAT, TM::NONE),
    ])?;
    reg.register_single("allies_in_presence_stun_and_ailment_threshold_+%", [K::StunThreshold, K::AilmentThreshold]
        .map(|key| m(T::AlliesInPresence, key, M::Inc, U::PercentPoints, TM::NONE)).into())?;
    reg.register_single("companions_gain_your_strength", vec![EffectOp::Mod {
        target: T::Minion, key: K::Strength, mode: M::Base, unit: U::Flat, req: TM::MINION,
        exc: TM::NONE, expr: ValueExpr::Const(1.0),
        tags: vec![Tag::PerStat { stat: SR::Strength, div: 1.0, cap: None }],
    }])?;
    reg.register_single("allies_in_presence_regenerate_X_rage_per_minute_if_you_gained_rage_recently", vec![
        mc(T::AlliesInPresence, K::RageRegen, M::Base, U::PerMinute, TM::NONE, C::GainedRageRecently),
    ])?;
    for (id, key, unit, stat) in [
        ("allies_in_presence_life_regeneration_rate_per_minute_equal_to_your_maximum_life_%", K::LifeRegen, U::PerMinute, SR::MaxLife),
        ("allies_in_your_presence_gain_x_life_regen_per_second_equal_to_%_of_your_maximum_life", K::LifeRegen, U::Flat, SR::MaxLife),
        ("allies_in_your_presence_gain_x_mana_regen_per_second_equal_to_%_of_your_maximum_mana", K::ManaRegen, U::Flat, SR::MaxMana),
    ] {
        reg.register_single(id, vec![mt(T::AlliesInPresence, key, M::Base, unit, TM::NONE, vec![Tag::PercentStat { stat, cap: None }])])?;
    }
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
    let conds = [
        ("recover_life_%_on_enemy_death_in_presence", K::LifeOnKillPct, PERCENT, TM::LIFE, C::EnemyInPresence),
        ("recover_mana_%_on_enemy_death_in_presence", K::ManaOnKillPct, PERCENT, TM::MANA, C::EnemyInPresence),
        ("enemies_in_presence_elemental_damage_resisted_by_lowest_elemental_resistance", K::Flag(F::EnemyLowestElemRes), FLAG, TM::NONE, C::EnemyInPresence),
        ("projectile_attacks_%_chance_to_fire_2_additional_projectiles_while_moving", K::ExtraVolleyChance(2), PERCENT, TM::ATTACK, C::WhileMoving),
        ("charm_gain_X_guard_for_duration", K::GuardPool, FLAT, TM::NONE, C::CharmActive),
        ("gain_a_power_charge_every_x_ms_while_sprinting", K::Charge(Q::Interval), MILLISECONDS, TM::POWER, C::Sprinting),
        ("gain_x_rage_per_minute_while_sprinting", K::RageRegen, PER_MINUTE, TM::NONE, C::Sprinting),
        ("wildwood_empowerment_damage_over_time_taken_+%_final_while_poisoned", K::DamageTaken, MORE, TM::DOT, C::WhilePoisoned),
        ("hand_wraps_damage_taken_+%_final_on_low_life", K::DamageTaken, MORE, TM::NONE, C::OnLowLife),
        ("maim_on_hit_%_vs_poisoned_enemies", K::OnHitChance, PERCENT, TM::ATTACK | TM::MAIM, C::EnemyPoisoned),
        ("hand_wraps_attack_damage_+%_final_on_low_mana", K::Damage, MORE, TM::ATTACK, C::OnLowMana),
        ("spell_damage_+%_during_mana_flask_effect", K::Damage, INC, TM::SPELL, C::DuringManaFlask),
        ("cast_speed_+%_during_mana_flask_effect", K::Speed, INC, TM::SPELL, C::DuringManaFlask),
        ("chaos_resistance_+_while_using_flask", K::Resist, PERCENT, TM::CHAOS, C::DuringFlask),
        ("elemental_penetration_%_during_flask_effect", K::Penetration, PERCENT, TM::ELEM, C::DuringFlask),
        ("critical_strike_chance_+%_vs_marked_enemies", K::CritChance, INC, TM::NONE, C::EnemyMarked),
        ("damage_+%_against_enemies_marked_by_you", K::Damage, INC, TM::NONE, C::EnemyMarked),
        ("life_gained_on_attack_hit_if_crit_recently", K::GainOnHit, FLAT, TM::ATTACK | TM::LIFE, C::CritRecently),
        ("life_gained_on_attack_hit_vs_cursed_enemies", K::GainOnHit, FLAT, TM::ATTACK | TM::LIFE, C::EnemyCursed),
        ("mana_gained_on_attack_hit_vs_cursed_enemies", K::GainOnHit, FLAT, TM::ATTACK | TM::MANA, C::EnemyCursed),
        ("mana_gained_on_attack_hit_if_used_mana_flask_in_past_10_seconds", K::GainOnHit, FLAT, TM::ATTACK | TM::MANA, C::Within(V::SecondsSinceManaFlaskUse, 10)),
        ("projectiles_fork_chance_%_if_youve_dealt_melee_hit_recently", K::Projectile(P::ForkChance), PERCENT, TM::NONE, C::MeleeHitRecently),
        ("chance_to_not_consume_infusion_%_if_lost_archon_in_past_6_seconds", K::InfusionRetention, PERCENT, TM::NONE, C::Within(V::SecondsSinceArchonLost, 6)),
        ("fire_damage_+%_if_fire_infusion_collected_last_8_seconds", K::Damage, INC, TM::FIRE, C::InfusionCollected(D::Fire)),
        ("cold_damage_+%_cold_infusion_collected_last_8_seconds", K::Damage, INC, TM::COLD, C::InfusionCollected(D::Cold)),
        ("lightning_damage_+%_if_lightning_infusion_collected_last_8_seconds", K::Damage, INC, TM::LIGHTNING, C::InfusionCollected(D::Lightning)),
        ("life_regeneration_per_minute_%_while_frozen", K::LifeRegen, PER_MINUTE, TM::NONE, C::WhileFrozen),
        ("mana_regeneration_rate_+%_while_shocked", K::ManaRegen, INC, TM::NONE, C::WhileShocked),
        ("movement_speed_+%_while_on_burning_chilled_shocked_ground", K::MovementSpeed, INC, TM::NONE, C::OnElementalGround),
        ("critical_strike_damage_+%_against_low_life_monsters", K::CritMult, PERCENT, TM::NONE, C::EnemyLowLife),
        ("damage_+%_vs_burning_enemies", K::Damage, INC, TM::NONE, C::EnemyIgnited),
        ("damage_+%_if_triggered_skill_recently", K::Damage, INC, TM::NONE, C::TriggeredSkillRecently),
        // The native description requires a mana flask despite the generic ID.
        ("chaos_damage_resistance_%_if_used_flask_in_past_8_seconds", K::Resist, PERCENT, TM::CHAOS, C::Within(V::SecondsSinceManaFlaskUse, 8)),
        ("damage_+%_if_you_have_used_a_skill_from_readied_stance_recently", K::Damage, INC, TM::NONE, C::UsedFromReadiedRecently),
        ("spell_damage_+%_while_es_full", K::Damage, INC, TM::SPELL, C::OnFullEs),
        ("skill_speed_+%_if_consumed_frenzy_charge_in_past_8_seconds", K::Speed, INC, TM::NONE, C::Within(V::SecondsSinceFrenzyChargeConsumed, 8)),
        ("movement_speed_+%_if_used_a_mark_recently", K::MovementSpeed, INC, TM::NONE, C::UsedMarkRecently),
        ("movement_speed_+%_while_in_stealth", K::MovementSpeed, INC, TM::NONE, C::InStealth),
        ("area_of_effect_+%_if_enemy_stunned_with_two_handed_melee_weapon_recently", K::AreaOfEffect, INC, TM::NONE, C::StunnedWithTwoHandedMeleeRecently),
        ("weaponmaster_life_leech_+%_final_while_at_or_above_maximum_life", K::LeechAmount, MORE, TM::LIFE, C::OnFullLife),
        ("ailment_magnitude_+%_vs_marked_enemies", K::AilmentEffect, INC, TM::AILMENT, C::EnemyMarked),
        ("hit_damage_stun_multiplier_+%_vs_enemies_at_close_range", K::Buildup, INC, TM::STUN, C::EnemyCloseRange),
        ("passive_overwhelming_strike_hit_damage_stun_multiplier_+%_final_with_crits", K::Buildup, MORE, TM::STUN, C::CritRecently),
        ("opening_strike_damage_+%", K::Damage, INC, TM::NONE, C::EnemyFullLife),
        ("critical_strike_damage_+%_against_enemies_with_fully_broken_armour", K::CritMult, PERCENT, TM::NONE, C::EnemyArmourBroken),
        ("chance_to_intimidate_enemies_in_presence_on_killing_blow_%", K::IntimidateChance, PERCENT, TM::NONE, C::KilledRecently),
        ("base_banner_life_regeneration_rate_per_minute_%_to_apply", K::LifeRegenPct, PER_MINUTE, TM::NONE, C::BannerPlanted),
        ("cannot_be_light_stunned_while_attacking", K::SelfImmunity, FLAT, TM::NONE, C::Attacking),
        ("cannot_be_light_stunned_if_you_have_been_stunned_recently", K::SelfImmunity, FLAT, TM::NONE, C::BeenHitRecently),
        ("glory_generated_from_unique_monsters_+%_final", K::Glory(G::Power), MORE, TM::NONE, C::EnemyUnique),
        ("glory_skills_generate_x_glory_per_second_if_you_have_used_a_life_flask_recently", K::Glory(G::Second), FLAT, TM::NONE, C::UsedLifeFlaskRecently),
        ("immune_to_ignite_if_majority_red_supports_socketed", K::SelfImmunity, FLAT, TM::IGNITE, C::MajorityRedSupports),
        ("immune_to_shock_if_majority_green_supports_socketed", K::SelfImmunity, FLAT, TM::SHOCK, C::MajorityGreenSupports),
        ("immune_to_chill_if_majority_blue_supports_socketed", K::SelfImmunity, FLAT, TM::CHILL, C::MajorityBlueSupports),
        ("immune_to_bleeding_if_helmet_grants_higher_armour_than_evasion", K::SelfImmunity, FLAT, TM::BLEED, C::HelmetArmourGtEvasion),
        ("immune_to_poison_if_helmet_grants_higher_evasion_than_armour", K::SelfImmunity, FLAT, TM::POISON, C::HelmetEvasionGtArmour),
        ("skill_leylines_ward_degeneration_per_minute", K::WardDrain, PER_MINUTE, TM::NONE, C::OnLeyline),
        ("skill_leylines_damage_+%_final", K::Damage, MORE, TM::NONE, C::OnLeyline),
    ];
    for (id, key, (mode, unit), req, cond) in conds {
        reg.register_single(id, vec![mc(T::Player, key, mode, unit, req, cond)])?;
    }
    reg.register_single("attack_speed_+%_while_not_on_low_mana", vec![
        mt(T::Player, K::Speed, M::Inc, U::PercentPoints, TM::ATTACK, vec![Tag::Cond(C::OnLowMana, true)]),
    ])?;

    type PerRow<'a> = (&'a str, T, K, M, TM, Tag);
    let per_rows: &[PerRow<'_>] = &[
        ("projectile_damage_+%_per_power_charge", T::Player, K::Damage, M::Inc, TM::PROJECTILE, Tag::per_var(V::PowerCharges, 1.0)),
        ("chaos_damage_resistance_%_per_poison_stack", T::Player, K::Resist, M::Base, TM::CHAOS, Tag::per_var(V::PoisonStacksOnSelf, 1.0)),
        ("damage_+%_per_poison_up_to_75%", T::Player, K::Damage, M::Inc, TM::NONE, Tag::PerVar { var: V::PoisonStacksOnSelf, div: 1.0, cap: Some(75.0) }),
        ("movement_speed_+%_per_poison_up_to_50%", T::Player, K::MovementSpeed, M::Inc, TM::NONE, Tag::PerVar { var: V::PoisonStacksOnSelf, div: 1.0, cap: Some(50.0) }),
        ("damage_vs_cursed_enemies_per_enemy_curse_+%", T::Player, K::Damage, M::Inc, TM::NONE, Tag::per_var(V::CursesOnEnemy, 1.0)),
        ("decay_inflicted_+%_per_100_max_life", T::Player, K::Decay, M::Inc, TM::NONE, Tag::PerStat { stat: SR::MaxLife, div: 100., cap: None }),
        ("attack_area_of_effect_+%_per_10_int", T::Player, K::AreaOfEffect, M::Inc, TM::ATTACK, Tag::PerStat { stat: SR::Intelligence, div: 10.0, cap: None }),
        ("attack_added_chaos_damage_%_of_maximum_life", T::Player, K::Damage, M::Base, TM::ATTACK | TM::CHAOS, Tag::PercentStat { stat: SR::MaxLife, cap: None }),
        ("attack_added_physical_damage_%_of_maximum_life", T::Player, K::Damage, M::Base, TM::ATTACK | TM::PHYS, Tag::PercentStat { stat: SR::MaxLife, cap: None }),
        ("attack_skills_have_added_lightning_damage_equal_to_%_of_maximum_mana", T::Player, K::Damage, M::Base, TM::ATTACK | TM::LIGHTNING, Tag::PercentStat { stat: SR::MaxMana, cap: None }),
        ("minion_damage_+%_per_different_command_skills_used_in_last_15_seconds", T::Minion, K::Damage, M::Inc, TM::MINION, Tag::per_var(V::CommandSkillsUsedRecently, 1.0)),
        ("local_hand_wraps_evasion_rating_per_2_levels", T::Player, K::Evasion, M::Base, TM::NONE, Tag::PerStat { stat: SR::Level, div: 2.0, cap: None }),
        ("local_hand_wraps_energy_shield_per_2_levels", T::Player, K::EnergyShield, M::Base, TM::NONE, Tag::PerStat { stat: SR::Level, div: 2.0, cap: None }),
        ("maximum_life_+%_per_equipped_corrupted_item", T::Player, K::Life, M::Inc, TM::NONE, Tag::per_var(V::CorruptedItems, 1.0)),
        ("spirit_+%_per_equipped_corrupted_item", T::Player, K::Spirit, M::Inc, TM::NONE, Tag::per_var(V::CorruptedItems, 1.0)),
        ("base_chaos_damage_resistance_%_per_equipped_corrupted_item", T::Player, K::Resist, M::Base, TM::CHAOS, Tag::per_var(V::CorruptedItems, 1.)),
        ("base_spirit_per_socketed_idol", T::Player, K::Spirit, M::Base, TM::NONE, Tag::per_var(V::SocketedIdols, 1.)),
        ("reservation_efficiency_+%_of_skills_per_socketed_idol", T::Player, K::ReservationEfficiency, M::Inc, TM::NONE, Tag::per_var(V::SocketedIdols, 1.)),
        ("companion_damage_+%_per_socketed_idol", T::Minion, K::Damage, M::Inc, TM::COMPANION, Tag::per_var(V::SocketedIdols, 1.)),
        ("resist_all_elements_%_per_socketed_rune", T::Player, K::Resist, M::Base, TM::ELEM, Tag::per_var(V::SocketedRunes, 1.)),
        ("maximum_life_+%_per_stackable_unique_jewel", T::Player, K::Life, M::Inc, TM::NONE, Tag::per_var(V::GrandSpectrumCount, 1.0)),
    ];
    for (id, target, key, mode, req, tag) in per_rows {
        let unit = if matches!(mode, M::Base) && matches!(key, K::Evasion | K::EnergyShield | K::Spirit) {
            U::Flat
        } else {
            U::PercentPoints
        };
        reg.register_single(*id, vec![mt(*target, *key, *mode, unit, *req, vec![tag.clone()])])?;
    }
    Ok(())
}

fn register_skill_mechanics(reg: &mut BindingRegistry) -> Result<(), String> {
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
    )
}

fn register_audited_no_combat_stats(reg: &mut BindingRegistry) -> Result<(), String> {
    const S0: &[&str] = &[
        "dummy_stat_display_nothing",
        "support_pin_spell_pinned_art_variation",
        "support_scouring_flame_ignite_art_variation",
        "base_item_found_rarity_+%",
        "gold_+%_from_enemies",
        "light_radius_+%",
        "experience_gain_+%",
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
        // Presentation, crafting, requirements and inventory only.
        "skill_specific_stat_description_mode",
        "display_minion_monster_type",
        "dps_display_statset_index",
        "global_item_attribute_requirements_+%",
        "global_weapon_attribute_requirements_+%",
        "local_attribute_requirements_+%",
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
        "item_can_have_catalyst_quality_in_addition_to_base_quality",
        "local_can_have_additional_crafted_mods",
        "local_no_attribute_requirements",
        "global_equipment_no_attribute_requirements",
        "local_is_alternate_tree_jewel",
        "local_unique_jewel_nearby_disconnected_passives_can_be_allocated",
        "local_jewel_variable_ring_radius_value",
        "ignore_attribute_requirements_for_gloves",
        "enable_ring_slot_3",
        "phylactery_can_only_contain_non_unique_jewel",
        "cannot_use_non_normal_body_armour",
        "local_requirements_%_to_convert_to_intelligence",
        "item_found_rarity_+%_when_on_low_life",
    ];
    // Warping runes only unlock crafting tags. Their bonded grants bind separately.
    for index in 1..=6 {
        reg.register_single(
            format!("warping_rune_add_item_tag_{index}"),
            vec![EffectOp::NoCombatEffect],
        )?;
    }
    for &id in S0 {
        reg.register_single(id, vec![EffectOp::NoCombatEffect])?;
    }
    Ok(())
}
