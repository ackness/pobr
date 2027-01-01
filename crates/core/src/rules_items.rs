//! Finite family-expanded and exact semantic bindings using orthogonal `ModKey + TagMask + ModTag`.
//! Zero regexes, zero control flow in rule tables; families expand deterministically over closed sets.

pub use crate::rules::dsl::build_default_registry;
use crate::rules::dsl::{
    FLAG, FLAT, INC, MILLISECONDS, MORE, OVERRIDE_PCT, PER_MINUTE, PERCENT, PERMYRIAD, PRESENCE,
    RECIPIENT_STATS, SHADE_RULES, bundle, mflag, modifier, mt, per, percent, reg_all, reg_tagged,
};
pub(crate) use crate::rules::dsl::{POWER_EVENTS, m, presence_fields};
use crate::rules::{
    AggMode as M, BindingRegistry, Charge as Q, ConditionKey as C, EffectOp, FlagId as F,
    Glory as G, ModKey as K, ModTag as Tag, NamedBuff as NB, PluginId, ProjectileStat as P,
    ScenarioVar as V, StageId, StatRef as SR, TagMask as TM, TargetSel as T, UnitKind as U,
    ValueExpr,
};
use crate::types::DamageType as D;

pub(crate) fn register_items(reg: &mut BindingRegistry) -> Result<(), String> {
    register_attribute_pool_and_defence(reg)?;
    register_local_item_stats(reg)?;
    crate::resolve::equipment::register(reg)?;
    register_offence_and_skill_stats(reg)?;
    register_self_ailments(reg)?;
    register_glory(reg)?;
    register_recovery_and_utility_stats(reg)?;
    register_minion_and_ally_stats(reg)?;
    register_conditional_and_scaling_stats(reg)?;
    register_skill_mechanics(reg)?;
    crate::plugins::register_actions(reg)?;
    register_audited_no_combat_stats(reg)
}

fn register_glory(reg: &mut BindingRegistry) -> Result<(), String> {
    for &(event, key) in POWER_EVENTS {
        reg.register_single(
            format!("active_skill_generates_mp_%_glory_per_{event}"),
            vec![m(T::Player, K::Glory(key), PERCENT, TM::NONE)],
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
    for (id, stat, kind, req) in rows {
        reg.register_single(id, vec![m(T::Player, K::Glory(stat), kind, req)])?;
    }
    Ok(())
}

fn register_self_ailments(reg: &mut BindingRegistry) -> Result<(), String> {
    let immune = K::SelfImmunity;
    let unaffected = K::Flag(F::UnaffectedByAilment);
    let remove = K::Flag(F::RemoveAilment);
    let cannot_be = |base: &str, name: &str| {
        let state = match name {
            "freeze" => "frozen",
            _ => &format!("{}ed", name.trim_suffix('e')),
        };
        format!("{base}cannot_be_{state}")
    };
    for (name, tag) in TM::AILMENTS {
        let (base, suppression, sign, kind) = match tag {
            TM::BLEED | TM::POISON => ("", "base_", '+', INC),
            _ => ("base_", "", '-', (M::Inc, U::NegatedPercent)),
        };
        let id = format!("{base}self_{name}_duration_{sign}%");
        reg.register_single(id, vec![m(T::Player, K::SelfAilmentDuration, kind, tag)])?;
        if tag != TM::BLEED {
            reg.register_single(cannot_be(base, name), vec![m(T::Player, immune, FLAT, tag)])?;
        }
        if tag == TM::ELECTROCUTE {
            continue;
        }
        let noun = if tag == TM::BLEED { "bleeding" } else { name };
        #[rustfmt::skip]
        reg_all(reg, T::Player, &[
            (&format!("base_avoid_{name}_%"), K::SelfAilmentAvoidance, PERCENT, tag),
            (&format!("{base}immune_to_{noun}"), immune, FLAT, tag),
            (&format!("{suppression}unaffected_by_{noun}"), unaffected, FLAG, tag),
        ])?;
        if matches!(tag, TM::BLEED | TM::IGNITE) {
            let id = format!("remove_{noun}_on_warcry");
            reg.register_single(id, vec![m(T::Player, remove, FLAG, tag | TM::WARCRY)])?;
        }
        if matches!(tag, TM::FREEZE | TM::IGNITE | TM::SHOCK) {
            let id =
                format!("support_{name}_protection_spirit_cost_{name}_duration_on_self_+%_final");
            reg.register_single(id, vec![m(T::BuffOwner, K::SelfAilmentDuration, MORE, tag)])?;
        }
    }
    for (name, tag) in TM::OTHER_DEBUFFS {
        let id = match tag {
            TM::BLIND => cannot_be("", name),
            TM::FLAMMABILITY => "cannot_gain_flammability".into(),
            _ => format!("immune_to_{name}"),
        };
        reg.register_single(id, vec![m(T::Player, immune, FLAT, tag)])?;
    }
    #[rustfmt::skip]
    let rows = [
        ("base_cannot_be_chilled_or_frozen", immune, FLAT, TM::COLD | TM::AILMENT),
        ("base_immune_to_cold_ailments", immune, FLAT, TM::COLD | TM::AILMENT),
        ("base_immune_to_elemental_ailments", immune, FLAT, TM::ELEM | TM::AILMENT),
        ("cannot_be_inflicted_by_corrupted_blood", immune, FLAT, TM::CORRUPTED_BLOOD),
        ("you_cannot_be_hindered", immune, FLAT, TM::HINDER),
        ("deflected_hits_cannot_inflict_bleeding_on_self", K::Flag(F::DeflectedHitImmune), FLAG, TM::BLEED),
        ("deflected_hits_cannot_directly_inflict_maim_on_self", K::Flag(F::DeflectedHitImmune), FLAG, TM::MAIM),
        ("elemental_resistance_cannot_be_lowered_by_curses", immune, FLAT, TM::CURSE | TM::ELEM),
        ("unaffected_by_damaging_ailments", unaffected, FLAG, TM::DAMAGING_AILMENT),
        ("remove_all_damaging_ailments_when_you_place_a_banner", remove, FLAG, TM::BANNER | TM::DAMAGING_AILMENT),
        ("remove_all_damaging_ailments_on_warcry", remove, FLAG, TM::WARCRY | TM::DAMAGING_AILMENT),
    ];
    reg_all(reg, T::Player, &rows)
}

#[rustfmt::skip]
fn register_attribute_pool_and_defence(reg: &mut BindingRegistry) -> Result<(), String> {
    reg_all(reg, T::Player, &[
        ("base_maximum_life", K::Life, FLAT, TM::NONE),
        ("maximum_life_+%", K::Life, INC, TM::NONE),
        ("base_maximum_mana", K::Mana, FLAT, TM::NONE),
        ("maximum_mana_+%", K::Mana, INC, TM::NONE),
        ("base_maximum_energy_shield", K::EnergyShield, FLAT, TM::NONE),
        ("base_total_maximum_energy_shield_+", K::EnergyShield, (M::Total, U::Flat), TM::NONE),
        ("base_total_evasion_+", K::Evasion, (M::Total, U::Flat), TM::NONE),
        ("base_total_armour_+", K::Armour, (M::Total, U::Flat), TM::NONE),
        ("maximum_energy_shield_+%", K::EnergyShield, INC, TM::NONE),
        ("base_maximum_ward", K::Ward, FLAT, TM::NONE),
        ("maximum_ward_+%", K::Ward, INC, TM::NONE),
        ("base_spirit_from_equipment", K::Spirit, FLAT, TM::NONE),
        ("base_spirit", K::Spirit, FLAT, TM::NONE),
        ("spirit_+%", K::Spirit, INC, TM::NONE),
        ("vivisection_spirit_+%_final", K::Spirit, MORE, TM::NONE),
        ("maximum_rage", K::MaxRage, FLAT, TM::NONE),
        ("maximum_darkness", K::Darkness, FLAT, TM::NONE),
        ("skill_buff_grants_base_darkness_regeneration_per_minute", K::DarknessRegen, PER_MINUTE, TM::NONE),
        ("skill_buff_grants_skills_count_as_consuming_darkness_amount_+%", K::DarknessConsumed, INC, TM::NONE),
        ("skills_count_as_consuming_darkness_amount_+%", K::DarknessConsumed, INC, TM::NONE),
        ("hazard_rearm_surpassing_%_chance", K::RearmChance, PERCENT, TM::HAZARD),
        ("hazard_area_of_effect_+%", K::AreaOfEffect, INC, TM::HAZARD),
        ("trap_rearm_surpassing_%_chance", K::RearmChance, PERCENT, TM::TRAP),
        ("grenade_skill_%_chance_to_explode_twice", K::RearmChance, PERCENT, TM::GRENADE),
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
        ("override_maximum_damage_resistance_%", K::MaxResist, OVERRIDE_PCT, TM::NONE),
        ("your_elemental_resistances_do_not_exist", K::Flag(F::NoResistance), FLAG, TM::ELEM),
        ("your_lightning_resistance_does_not_exist", K::Flag(F::NoResistance), FLAG, TM::LIGHTNING),
        ("base_additional_physical_damage_reduction_%", K::PhysDamageReduction, PERCENT, TM::NONE),
        ("armour_%_applies_to_fire_cold_lightning_damage", K::ArmourAppliesToElem, PERCENT, TM::ELEM),
        ("x%_of_armour_applies_to_elemental_damage", K::ArmourAppliesToElem, PERCENT, TM::ELEM),
        ("additional_deflection_rating", K::DeflectionRating, FLAT, TM::NONE),
        ("base_damage_%_deflected", K::DeflectedDamagePct, PERCENT, TM::NONE),
        ("base_damage_%_deflected_vs_crit", K::DeflectedDamagePct, PERCENT, TM::CRITICAL),
        ("base_damage_%_deflected_vs_elemental_damage", K::DeflectedDamagePct, PERCENT, TM::ELEM),
        ("additional_block_%", K::BlockChance, PERCENT, TM::NONE),
        ("additional_block_chance_against_projectiles_%", K::BlockChance, PERCENT, TM::PROJECTILE),
        ("base_damage_removed_from_mana_before_life_%", K::ManaBeforeLife, PERCENT, TM::NONE),
        ("base_self_critical_strike_multiplier_-%", K::CritDamageReduction, PERCENT, TM::NONE),
        ("defend_with_%_armour_against_critical_strikes", K::ArmourDefendPct, OVERRIDE_PCT, TM::CRITICAL),
        ("defend_with_%_armour_against_ranged_attacks", K::ArmourDefendPct, OVERRIDE_PCT, TM::ATTACK | TM::PROJECTILE),
        ("stun_threshold_+", K::StunThreshold, FLAT, TM::NONE),
        ("stun_threshold_+%", K::StunThreshold, INC, TM::NONE),
        ("ailment_threshold_+", K::AilmentThreshold, FLAT, TM::NONE),
        ("ailment_threshold_+%", K::AilmentThreshold, INC, TM::NONE),
        ("ailment_threshold_+%_final", K::AilmentThreshold, MORE, TM::NONE),
        ("avoid_all_elemental_status_%", K::SelfAilmentAvoidance, PERCENT, TM::ELEM),
        ("base_avoid_stun_%", K::StunAvoidance, PERCENT, TM::NONE),
        ("avoid_stun_%", K::StunAvoidance, PERCENT, TM::NONE),
        ("cannot_be_heavy_stunned", K::Flag(F::CannotBeHeavyStunned), FLAG, TM::NONE),
        ("cannot_be_light_stunned", K::Flag(F::CannotBeLightStunned), FLAG, TM::NONE),
        ("cannot_be_light_stunned_by_deflected_hits", K::Flag(F::CannotBeLightStunnedByDeflected), FLAG, TM::NONE),
        ("life_recoup_also_applies_to_energy_shield", K::Flag(F::LifeRecoupAlsoAppliesToEs), FLAG, TM::NONE),
        ("ignore_hexproof", K::Flag(F::CursesIgnoreHexproof), FLAG, TM::CURSE),
        ("wither_never_expires", K::Flag(F::WitherNeverExpires), FLAG, TM::WITHER),
        ("chaos_damage_taken_over_time_+%", K::DamageTaken, INC, TM::CHAOS | TM::DOT),
        ("curse_effect_on_self_+%", K::CurseEffectOnSelf, INC, TM::NONE),
        ("base_enemy_critical_strike_chance_+%_against_self", K::EnemyCritChance, INC, TM::NONE),
        ("oracle_maximum_life_+%_final", K::Life, MORE, TM::NONE),
        ("oracle_maximum_mana_+%_final", K::Mana, MORE, TM::NONE),
        ("berserker_damage_+%_final", K::Damage, MORE, TM::NONE),
        ("damage_removed_from_spectres_before_life_or_es_%", K::Unmodeled, PERCENT, TM::NONE),
        ("reflect_damage_taken_and_minion_reflect_damage_taken_+%", K::Unmodeled, INC, TM::NONE),
        ("essence_buff_elemental_damage_taken_+%", K::Unmodeled, INC, TM::ELEM),
        ("essence_display_elemental_damage_taken_while_not_moving_+%", K::Unmodeled, INC, TM::ELEM),
    ])?;
    reg.register_single(
        "base_cannot_be_stunned",
        vec![
            m(T::Player, K::Flag(F::CannotBeLightStunned), FLAG, TM::NONE),
            m(T::Player, K::Flag(F::CannotBeHeavyStunned), FLAG, TM::NONE),
        ],
    )?;
    reg.register_single(
        "elemental_ailment_types_apply_damage_taken_+%",
        vec![mt(T::Enemy, K::EnemyDamageTaken, INC, TM::NONE, vec![Tag::per_var(V::EnemyElementalAilments, 1.0)])],
    )
}

#[rustfmt::skip]
fn register_local_item_stats(reg: &mut BindingRegistry) -> Result<(), String> {
    reg_all(reg, T::SelfItem, &[
        ("local_base_stun_duration_+%", K::AilmentDuration, INC, TM::STUN | TM::ATTACK),
        ("local_hit_damage_stun_multiplier_+%", K::Buildup, INC, TM::STUN | TM::ATTACK),
        ("local_additional_attack_chain_chance_%", K::Projectile(P::ChainChance), PERCENT, TM::ATTACK),
        ("local_physical_damage_+%", K::LocalWeaponPhysPct, INC, TM::NONE),
        ("local_attack_speed_+%", K::LocalWeaponAttackSpeedPct, INC, TM::NONE),
        ("local_critical_strike_chance", K::LocalWeaponCritFlat, PERMYRIAD, TM::NONE),
        ("local_critical_strike_chance_+%", K::LocalWeaponCritPct, INC, TM::NONE),
        ("local_critical_strike_multiplier_+", K::LocalWeaponCritMult, PERCENT, TM::NONE),
        ("local_accuracy_rating", K::LocalWeaponAccuracy, FLAT, TM::NONE),
        ("local_weapon_implicit_strikes_are_ancestral_boosted_once_every_x_ms", K::AncestralInterval, MILLISECONDS, TM::STRIKE),
        ("local_weapon_implicit_strikes_are_vampirically_boosted_once_every_x_ms", K::VampiricBoostInterval, MILLISECONDS, TM::STRIKE),
        ("local_weapon_range_+", K::MeleeRange, FLAT, TM::NONE),
        ("local_+%_weapon_range", K::MeleeRange, INC, TM::NONE),
        ("local_readied_stance_movement_speed_penalty_+%_final", K::MovementPenalty, MORE, TM::READIED_STANCE),
        ("local_weapon_no_physical_damage", K::Flag(F::LocalWeaponNoPhys), FLAG, TM::NONE),
        ("local_always_hit", K::Flag(F::AlwaysHit), FLAG, TM::NONE),
        ("local_weapon_accuracy_is_unaffected_by_distance", K::Flag(F::NoAccuracyPenalty), FLAG, TM::NONE),
        ("local_chance_to_bleed_on_hit_%", K::LocalBleedChance, PERCENT, TM::NONE),
        ("local_chance_to_bleed_on_hit_25%", K::LocalBleedChance, PERCENT, TM::NONE),
        ("local_inflict_%_of_physical_damage_as_corrupted_blood_on_hit", K::CorruptedBloodOnHitPct, PERCENT, TM::PHYS),
        ("local_aura_grant_%_base_attack_damage_to_nearby_allies", K::LocalWeaponRallyPct, PERCENT, TM::NONE),
        ("local_weapon_purifies_corpse_on_killing_blow_chance_%", K::LocalWeaponPurifyPct, PERCENT, TM::NONE),
        ("local_chaos_penetration_%", K::Penetration, PERCENT, TM::CHAOS),
        ("local_elemental_penetration_%", K::Penetration, PERCENT, TM::ELEM),
        ("local_display_socketed_gems_attack_and_cast_speed_+%_final", K::Unmodeled, MORE, TM::NONE),
        ("local_display_socketed_gems_damage_over_time_+%_final", K::Unmodeled, MORE, TM::DOT),
        ("local_display_socketed_gems_elemental_damage_+%_final", K::Unmodeled, MORE, TM::ELEM),
        ("local_display_socketed_gems_additional_critical_strike_chance_%", K::Unmodeled, PERCENT, TM::NONE),
        ("local_display_socketed_gems_have_%_chance_to_ignite_with_fire_damage", K::Unmodeled, PERCENT, TM::IGNITE),
        ("local_display_socketed_non_curse_aura_gems_effect_+%", K::Unmodeled, INC, TM::AURA),
        ("local_socketed_aura_gem_level_+", K::Unmodeled, FLAT, TM::AURA),
        ("local_socketed_support_gem_level_+", K::Unmodeled, FLAT, TM::NONE),
        ("local_explicit_elemental_damage_mod_effect_+%", K::Unmodeled, INC, TM::ELEM),
        ("local_non_unique_item_explicit_prefix_mod_magnitudes_+%", K::Unmodeled, INC, TM::NONE),
        ("local_rune_effect_+%", K::Unmodeled, INC, TM::NONE),
        ("gain_alchemists_genius_on_flask_use_%", K::Unmodeled, PERCENT, TM::FLASK),
        ("local_chance_to_gain_onslaught_on_killing_blow_%", K::OnKillChance, PERCENT, TM::ATTACK | TM::ONSLAUGHT),
        ("local_life_gain_per_target", K::GainOnHit, FLAT, TM::ATTACK | TM::LIFE),
        ("local_weapon_daze_chance_%", K::OnHitChance, PERCENT, TM::ATTACK | TM::DAZE),
        ("local_blackfire_implicit_ignite_duration_+%_final", K::AilmentDuration, MORE, TM::ATTACK | TM::IGNITE),
    ])?;
    reg_tagged(reg, T::SelfItem, &[
        ("local_cold_penetration_%_vs_frozen_enemies", K::Penetration, PERCENT, TM::COLD, C::EnemyFrozen),
        ("local_always_freeze_on_opening_strike", K::Flag(F::AlwaysFreeze), FLAG, TM::ATTACK, C::EnemyFullLife),
        ("local_always_ignite_on_full_life", K::Flag(F::AlwaysIgnite), FLAG, TM::ATTACK, C::EnemyFullLife),
        ("local_damage_lucky_with_ambushing_skills", K::Flag(F::LuckyDamage), FLAG, TM::ATTACK, C::Ambushing),
        ("local_ambushing_strikes_inflict_corrupted_blood_%_damage_dealt", K::CorruptedBloodOnHitPct, PERCENT, TM::ATTACK, C::Ambushing),
        ("local_hits_with_this_weapon_inflict_X_impales_against_frozen_enemies", K::ImpalesOnHit, FLAT, TM::ATTACK, C::EnemyFrozen),
        ("local_display_socketed_gems_damage_+%_final_while_on_low_life", K::Unmodeled, MORE, TM::NONE, C::OnLowLife),
    ])?;
    reg.register_single(
        "local_ignite_proliferation_radius",
        vec![modifier(
            T::SelfItem,
            K::IgniteSpreadRadius,
            FLAT,
            TM::IGNITE,
            TM::NONE,
            ValueExpr::Const(20.),
            vec![],
        )],
    )
}

#[rustfmt::skip]
fn register_offence_and_skill_stats(reg: &mut BindingRegistry) -> Result<(), String> {
    reg.register_input("lose_all_rage_on_reaching_maximum_rage", V::Rage, mflag(T::Player, F::LoseRageAtMaximum, TM::NONE))?;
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
        .map(|tag| m(T::Player,K::AilmentDuration,INC,tag)).into())?;
    reg_all(reg, T::Player, &[
        ("damage_+%", K::Damage, INC, TM::NONE),
        ("damage_over_time_+%", K::Damage, INC, TM::DOT),
        ("elemental_damage_with_attack_skills_+%", K::Damage, INC, TM::ATTACK | TM::ELEM),
        ("staff_mod_all_spell_damage_+%_final", K::Damage, MORE, TM::SPELL),
        ("wand_mod_all_spell_damage_+%_final", K::Damage, MORE, TM::SPELL),
        ("foci_mod_all_spell_damage_+%_final", K::Damage, MORE, TM::SPELL),
        ("abyss_mod_damage_+%_final_with_invocated_spells", K::Damage, MORE, TM::SPELL | TM::INVOCATION),
        ("attack_speed_+%", K::Speed, INC, TM::ATTACK),
        ("critical_strike_chance_+%", K::CritChance, INC, TM::NONE),
        ("additional_base_critical_strike_chance", K::BaseCritChance, PERMYRIAD, TM::NONE),
        ("attack_crit_chance_override_%", K::BaseCritChance, OVERRIDE_PCT, TM::ATTACK),
        ("fire_spell_additional_critical_strike_chance_permyriad", K::BaseCritChance, PERMYRIAD, TM::FIRE_SKILL | TM::SPELL),
        ("accuracy_rating", K::Accuracy, FLAT, TM::NONE),
        ("accuracy_range_penalty_+%", K::AccuracyPenalty, INC, TM::ATTACK),
        ("distance_scaled_accuracy_rating_penalty_+%", K::AccuracyPenalty, INC, TM::ATTACK),
        ("accuracy_is_unaffected_by_distance", K::Flag(F::NoAccuracyPenalty), FLAG, TM::NONE),
        ("accuracy_rating_is_doubled", K::Flag(F::DoubleAccuracy), FLAG, TM::NONE),
        ("deadeye_accuracy_unaffected_by_range", K::Flag(F::NoAccuracyPenalty), FLAG, TM::NONE),
        ("enemy_hits_against_you_have_distance_based_accuracy_falloff", K::Flag(F::EnemyAccuracyFalloff), FLAG, TM::NONE),
        ("critical_hit_damage_bonus_+1%_per_X_accuracy_rating", K::AccuracyPerCritBonus, FLAT, TM::NONE),
        ("reduce_enemy_elemental_resistance_%", K::Penetration, PERCENT, TM::ELEM),
        ("base_penetrate_elemental_resistances_%", K::Penetration, PERCENT, TM::ELEM),
        ("base_attack_damage_penetrates_elemental_resist_%", K::Penetration, PERCENT, TM::ATTACK | TM::ELEM),
        ("reduce_enemy_chaos_resistance_with_weapons_%", K::Penetration, PERCENT, TM::CHAOS),
        ("projectile_speed_additive_modifiers_also_apply_to_projectile_damage", K::Flag(F::ProjSpeedToDamage), FLAG, TM::NONE),
        ("base_chance_to_ignite_%", K::AilmentChance, PERCENT, TM::IGNITE),
        ("base_chance_to_shock_%", K::AilmentChance, PERCENT, TM::SHOCK),
        ("bleed_on_hit_with_attacks_%", K::AilmentChance, PERCENT, TM::ATTACK | TM::BLEED),
        ("chance_to_poison_on_hit_with_attacks_%", K::AilmentChance, PERCENT, TM::ATTACK | TM::POISON),
        ("base_chance_to_poison_on_hit_%", K::AilmentChance, PERCENT, TM::POISON),
        ("hit_damage_freeze_multiplier_+%", K::Buildup, INC, TM::FREEZE),
        ("unique_dagger_freeze_duration_+%_final", K::AilmentDuration, MORE, TM::FREEZE),
        ("ailment_effect_+%", K::AilmentEffect, INC, TM::AILMENT),
        ("critical_hit_bleeding_effect_+%", K::AilmentEffect, INC, TM::BLEED | TM::CRITICAL),
        ("critical_hit_damaging_ailment_effect_+%", K::AilmentEffect, INC, TM::DAMAGING_AILMENT | TM::CRITICAL),
        ("spell_elemental_ailment_magnitude_+%", K::AilmentEffect, INC, TM::SPELL | TM::ELEM),
        ("non_damaging_ailment_effect_+%_with_critical_strikes", K::AilmentEffect, INC, TM::NON_DAMAGING_AILMENT | TM::CRITICAL),
        ("spell_impale_magnitude_+%", K::ImpaleMagnitude, INC, TM::SPELL),
        ("inflict_impale_X_times_on_hit", K::ImpalesOnHit, FLAT, TM::NONE),
        ("base_cold_damage_can_impale", K::Flag(F::Contributes), FLAG, TM::COLD | TM::IMPALE),
        ("base_ignite_deals_chaos_instead", K::Flag(F::IgniteDealsChaos), FLAG, TM::NONE),
        ("chance_to_ignite_is_doubled", K::Flag(F::DoubleFlammability), FLAG, TM::IGNITE),
        ("unique_cooldown_modifier_ms", K::CooldownRecovery, MILLISECONDS, TM::NONE),
        ("curses_never_expire", K::Flag(F::InfiniteCurseDuration), FLAG, TM::CURSE),
        ("fire_skills_cover_in_ash_for_x_seconds_on_hit", K::CoverInAshDuration, FLAT, TM::FIRE_SKILL),
        ("base_all_ailment_duration_+%", K::AilmentDuration, INC, TM::AILMENT),
        ("base_elemental_status_ailment_duration_+%", K::AilmentDuration, INC, TM::ELEM | TM::AILMENT),
        ("damaging_ailments_deal_damage_+%_faster", K::AilmentFaster, INC, TM::DAMAGING_AILMENT),
        ("faster_burn_%", K::AilmentFaster, INC, TM::IGNITE),
        ("faster_poison_%", K::AilmentFaster, INC, TM::POISON),
        ("number_of_additional_poison_stacks", K::PoisonStackLimit, FLAT, TM::NONE),
        ("hit_damage_+%", K::HitDamage, INC, TM::NONE),
        ("base_culling_strike_threshold_+%", K::CullThreshold, INC, TM::NONE),
        ("bow_attacks_have_culling_strike", K::Flag(F::CullingStrike), FLAG, TM::ATTACK | TM::BOW),
        ("kill_enemy_on_hit_if_under_10%_life", K::Flag(F::CullingStrike), FLAG, TM::NONE),
        ("withered_magnitude_+%", K::WitheredEffect, INC, TM::NONE),
        ("exposure_effect_+%", K::ExposureEffect, INC, TM::NONE),
        ("curse_effect_+%", K::BuffEffect, INC, TM::CURSE),
        ("unique_jewel_curse_duration_+%_final", K::SkillDuration, MORE, TM::CURSE),
        ("number_of_additional_curses_allowed", K::CurseLimit, FLAT, TM::CURSE),
        ("curse_delay_+%", K::CurseDelay, INC, TM::CURSE),
        ("mark_effect_+%", K::MarkEffect, INC, TM::MARK),
        ("mark_use_speed_+%", K::Speed, INC, TM::MARK),
        ("your_marks_spread_to_a_nearby_enemies_on_consume_%_chance", K::OnConsumeChance, PERCENT, TM::MARK),
        ("grenade_skill_cooldown_count_+", K::CooldownUses, FLAT, TM::GRENADE),
        ("ascendancy_spell_deja_vu_skill_echo_chance_%", K::EchoChance, PERCENT, TM::SPELL | TM::CASCADABLE),
        ("added_cooldown_count_if_not_instant", K::CooldownUses, FLAT, TM::NONE),
        ("placing_traps_cooldown_recovery_+%", K::CooldownRecovery, INC, TM::TRAP),
        ("base_mana_cost_efficiency_+%", K::CostEfficiency, INC, TM::MANA),
        ("base_spell_mana_cost_efficiency_+%", K::CostEfficiency, INC, TM::SPELL | TM::MANA),
        ("base_ward_cost_efficiency_+%", K::CostEfficiency, INC, TM::WARD),
        ("base_rage_cost_efficiency_+%", K::CostEfficiency, INC, TM::RAGE),
        ("attack_mana_cost_+%", K::Cost, INC, TM::ATTACK | TM::MANA),
        ("skill_effect_duration_+%", K::SkillDuration, INC, TM::NONE),
        ("offering_duration_+%", K::SkillDuration, INC, TM::OFFERING),
        ("offering_area_of_effect_+%", K::AreaOfEffect, INC, TM::OFFERING),
        ("offering_spells_effect_+%", K::BuffEffect, INC, TM::OFFERING),
        ("aura_effect_+%", K::BuffEffect, INC, TM::AURA),
        ("projectile_base_number_of_targets_to_pierce", K::Projectile(P::Pierces), FLAT, TM::NONE),
        ("arrow_base_number_of_targets_to_pierce", K::Projectile(P::Pierces), FLAT, TM::ARROW),
        ("base_chance_to_pierce_%", K::Projectile(P::PierceChance), PERCENT, TM::NONE),
        ("always_pierce", K::Projectile(P::AlwaysPierce), FLAT, TM::NONE),
        ("arrows_always_pierce_after_forking", K::Projectile(P::PierceAfterFork), FLAT, TM::ARROW),
        ("projectiles_fork", K::Projectile(P::Fork), FLAT, TM::NONE),
        ("arrows_fork", K::Projectile(P::Fork), FLAT, TM::ARROW),
        ("attack_projectiles_fork", K::Projectile(P::Fork), FLAT, TM::ATTACK),
        ("non_projectile_chaining_lightning_skill_additional_chains", K::NonProjectileLightningChains, FLAT, TM::NONE),
        ("projectile_chance_to_fork_%", K::Projectile(P::ForkChance), PERCENT, TM::NONE),
        ("chance_to_fork_extra_projectile_%", K::Projectile(P::ExtraFork), PERCENT, TM::NONE),
        ("cannot_pierce", K::Projectile(P::CannotPierce), FLAT, TM::NONE),
        ("projectiles_cannot_fork", K::Projectile(P::CannotFork), FLAT, TM::NONE),
        ("base_projectiles_cannot_chain", K::Projectile(P::CannotChain), FLAT, TM::NONE),
        ("base_additional_chain_chance_%", K::Projectile(P::ChainChance), PERCENT, TM::NONE),
        ("projectile_chance_to_chain_1_extra_time_from_terrain_%", K::Projectile(P::TerrainChance), PERCENT, TM::NONE),
        ("base_arrow_speed_+%", K::ProjectileSpeed, INC, TM::ARROW),
        ("chance_to_fire_1_additional_projectile_%_with_rollover", K::ExtraProjectileChance, PERCENT, TM::NONE),
        ("chance_to_fire_1_additional_projectile_%_with_rollover_with_bow_attacks", K::ExtraProjectileChance, PERCENT, TM::BOW | TM::ATTACK),
        ("number_of_additional_arrows", K::ExtraProjectiles, FLAT, TM::ARROW),
        ("bow_rain_skills_number_of_arrows_+%", K::ExtraProjectiles, INC, TM::BOW | TM::RAIN),
        ("spell_skills_fire_2_additional_projectiles_final_chance_%", K::ExtraVolleyChance(2), PERCENT, TM::SPELL),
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
        ("ignites_reflected_to_self", K::Flag(F::ReflectIgnite), FLAG, TM::IGNITE),
        ("poison_reflected_to_self", K::Flag(F::ReflectPoison), FLAG, TM::POISON),
        ("blind_reflected_to_self", K::Flag(F::ReflectBlind), FLAG, TM::BLIND),
        ("blind_from_sightless_conviction_unique", K::Flag(F::SelfBlind), FLAG, TM::BLIND),
        ("effects_from_blinded_are_inverted", K::Flag(F::InvertSelfBlind), FLAG, TM::BLIND),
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
        ("enemies_explode_on_kill", K::Flag(F::DestroyOnKill), FLAG, TM::NONE),
        ("explode_enemies_for_10%_life_as_physical_on_kill_chance_%", K::ExplodeOnKill(10), PERCENT, TM::PHYS),
        ("explode_enemies_for_25%_life_as_chaos_on_kill_chance_%", K::ExplodeOnKill(25), PERCENT, TM::CHAOS),
        ("corpses_in_your_area_of_effect_explode_dealing_%_maximum_life_physical_damage_on_warcry", K::WarcryCorpseExplodePct, PERCENT, TM::WARCRY),
        ("overkill_damage_%_to_nearby_enemies", K::OverkillSplashPct, PERCENT, TM::NONE),
        ("has_executioner_buff", K::Flag(F::GrantExecutioner), FLAG, TM::NONE),
        ("gain_bloodthirsty_gladiator_for_x_ms_when_enterring_blood_stance", K::NamedBuffDuration(NB::BloodthirstyGladiator), MILLISECONDS, TM::NONE),
        ("gain_skilled_gladiator_for_x_ms_when_enterring_sand_stance", K::NamedBuffDuration(NB::SkilledGladiator), MILLISECONDS, TM::NONE),
        ("gain_gladiators_prowess_for_x_ms_when_you_have_both_bloodthirsty_gladiator_and_skilled_gladiator", K::NamedBuffDuration(NB::GladiatorsProwess), MILLISECONDS, TM::NONE),
        ("gain_X_valour_per_10_glory_consumed", K::StackGain(V::ValourStacks), FLAT, TM::NONE),
        ("base_maximum_valour", K::StackLimit(V::ValourStacks), FLAT, TM::NONE),
        ("gain_x_daressos_dance_when_you_consume_a_frenzy_charge", K::StackGain(V::DaressosDanceStacks), FLAT, TM::NONE),
        ("lose_x_daressos_dance_stacks_when_you_take_damage_from_a_hit", K::StackLoss(V::DaressosDanceStacks), FLAT, TM::NONE),
        ("grant_fear_incarnate_stack_on_culling_enemies", K::StackGain(V::FearIncarnateStacks), FLAT, TM::NONE),
        ("%_attack_damage_per_glory_consumed_for_6_seconds_up_to_100", K::GloryConsumedAttackPct, PERCENT, TM::ATTACK),
        ("enemies_are_maimed_for_x_seconds_after_becoming_unpinned", K::MaimAfterUnpinSeconds, FLAT, TM::PIN),
        ("apply_haunted_for_x_ms_on_blind", K::HauntedOnBlindSeconds, MILLISECONDS, TM::BLIND),
        ("shapeshift_form_stats_effect_+%", K::BuffEffect, INC, TM::SHAPESHIFT),
        ("gain_archon_elemental_after_spending_100%_of_your_maximum_mana", K::Flag(F::GrantElementalArchon), FLAG, TM::MANA),
        ("gain_archon_elemental_when_energy_shield_recharge_starts", K::Flag(F::GrantElementalArchon), FLAG, TM::ES),
        ("gain_archon_elemental_when_you_ignite_enemy_chance_%", K::ArchonOnIgniteChance, PERCENT, TM::IGNITE),
        ("archon_no_recovery_period", K::Flag(F::NoBuffRecovery), FLAG, TM::ARCHON),
        ("archon_delay_expires_x%_faster", K::BuffRecovery, INC, TM::ARCHON),
        ("archon_duration_+%", K::BuffDuration, INC, TM::ARCHON),
        ("archon_effect_on_you_+%", K::BuffEffect, INC, TM::ARCHON),
        ("archon_effect_on_you_+%_final_from_passive", K::BuffEffect, MORE, TM::ARCHON),
        ("arcane_surge_effect_on_self_+%", K::BuffEffect, INC, TM::ARCANE_SURGE),
        ("base_unholy_might_granted_magnitude_+%", K::BuffEffect, INC, TM::UNHOLY_MIGHT),
        ("base_slow_potency_+%", K::SlowEffectOnSelf, INC, TM::NONE),
        ("debuff_time_passed_+%", K::SkillDuration, INC, TM::NONE),
        ("created_remnants_have_%_chance_to_duplicate_pick_up_results", K::DuplicateRemnantPickupChance, PERCENT, TM::NONE),
        ("additional_maximum_infusion_stacks", K::MaxInfusions, FLAT, TM::NONE),
        ("surpassing_chance_%_to_gain_1_puppeteer_stack_on_using_command_skill", K::StackGain(V::PuppetMasterStacks), PERCENT, TM::NONE),
        ("max_puppet_master_stacks_+", K::StackLimit(V::PuppetMasterStacks), FLAT, TM::NONE),
        ("puppet_master_effect_+%", K::PuppetMasterEffect, INC, TM::NONE),
        ("puppet_master_duration_+%", K::PuppetMasterDuration, INC, TM::NONE),
        ("water_djinn_mana_wave_mana_regeneration_rate_+%", K::ManaWaveRegenPct, PERCENT, TM::NONE),
        ("additional_combo_gain_chance_%", K::ExtraComboChance, PERCENT, TM::NONE),
        ("glory_generation_+%", K::GloryGen, INC, TM::NONE),
        ("gain_x_rage_when_hit", K::RageWhenHit, FLAT, TM::NONE),
        ("gain_x_rage_on_melee_hit", K::GainOnHit, FLAT, TM::MELEE | TM::RAGE),
        ("rage_skip_consume_chance_%", K::RageRetention, PERCENT, TM::NONE),
        ("rage_loss_delay_ms_+", K::RageLossDelay, MILLISECONDS, TM::NONE),
        ("rage_loss_delay_recovery_rate_+%", K::RageLossDelay, INC, TM::NONE),
        ("gain_1_random_charge_on_reaching_maximum_rage_no_more_than_once_every_X_ms", K::Charge(Q::RandomOnMaxRage), MILLISECONDS, TM::NONE),
        ("base_maximum_seals_for_skill", K::Unmodeled, FLAT, TM::SPELL),
        ("seal_gain_frequency_+%", K::Unmodeled, INC, TM::SPELL),
        ("charge_skip_consume_chance_%", K::ChargeRetention, PERCENT, TM::NONE),
        ("chance_%_to_double_effect_of_removing_charges", K::ChargeDoubleEffect, PERCENT, TM::NONE),
        ("chance_%_to_double_effect_of_removing_frenzy_charges", K::ChargeDoubleEffect, PERCENT, TM::FRENZY),
        ("keystone_conduit", K::Flag(F::Conduit), FLAG, TM::NONE),
        ("keystone_charge_cycle", K::Flag(F::ChargeCycle), FLAG, TM::NONE),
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
        ("invocation_skill_maximum_energy_+%", K::InvocationCapacity, INC, TM::INVOCATION),
        ("bell_hit_limit", K::ObjectHitLimit, FLAT, TM::NONE),
        ("base_number_of_essence_spirits_allowed", K::Unmodeled, FLAT, TM::MINION),
        ("base_all_ailment_duration_on_self_+%", K::SelfAilmentDuration, INC, TM::AILMENT),
        ("self_take_no_extra_damage_from_critical_strikes", K::Flag(F::NoExtraCritDamageTaken), FLAG, TM::NONE),
        ("you_count_as_low_life", K::Flag(F::AlwaysLowLife), FLAG, TM::NONE),
        ("all_attacks_count_as_exerted", K::Flag(F::AllAttacksExerted), FLAG, TM::NONE),
        ("nearby_enemies_chilled_on_block", K::AilmentChance, FLAT, TM::CHILL),
    ])?;
    // Crossbow bolts exclude grenade projectiles fired from a crossbow.
    reg.register_single(
        "crossbow_bolt_additional_number_of_targets_to_pierce",
        vec![modifier(
            T::Player,
            K::Projectile(P::Pierces),
            FLAT,
            TM::ATTACK | TM::CROSSBOW,
            TM::GRENADE,
            ValueExpr::Slot(0),
            vec![],
        )],
    )?;
    reg.register_single(
        "ascendancy_spell_deja_vu_spell_%_chance_to_reoccur_an_additional_time",
        vec![modifier(
            T::Player,
            K::SpellRepeatChance,
            PERCENT,
            TM::SPELL | TM::REPEATABLE,
            TM::TRIGGERED | TM::CHANNEL | TM::INSTANT | TM::PROXY,
            ValueExpr::Slot(0),
            vec![],
        )],
    )?;
    for (id, key, kind, factor) in [
        ("mana_reservation_efficiency_-2%_per_1", K::Unmodeled, INC, -2.),
        ("max_fortification_+1_per_5", K::PhysDamageReduction, (M::Cap, U::Flat), 0.2),
    ] {
        let expr = ValueExpr::Scale { slot: 0, factor };
        reg.register_single(id, vec![modifier(T::Player, key, kind, TM::NONE, TM::NONE, expr, vec![])])?;
    }
    reg.register_single(
        "has_unique_chaos_shrine_effect",
        vec![modifier(
            T::Player,
            K::ExplodeOnKill(25),
            PERCENT,
            TM::CHAOS,
            TM::NONE,
            ValueExpr::Scale {
                slot: 0,
                factor: 100.,
            },
            vec![],
        )],
    )?;
    reg.register_single(
        "enemies_in_presence_have_double_monster_power",
        vec![modifier(
            T::Player,
            K::WarcryPower,
            MORE,
            TM::WARCRY,
            TM::NONE,
            ValueExpr::Scale {
                slot: 0,
                factor: 100.,
            },
            vec![C::EnemyInPresence.into()],
        )],
    )?;
    reg.register_single(
        "next_spell_you_cast_yourself_ignores_upfront_skill_costs_every_x_ms",
        vec![modifier(
            T::Player,
            K::FreeSelfSpellInterval,
            MILLISECONDS,
            TM::SPELL,
            TM::INDIRECT,
            ValueExpr::Slot(0),
            vec![],
        )],
    )?;
    bundle(
        reg,
        T::Player,
        &[
            (
                "unique_shield_redblade_banner_warcry_power_threshold",
                K::RedbladePowerThreshold,
                FLAT,
                TM::WARCRY,
                None,
            ),
            (
                "unique_shield_redblade_banner_ferocity_duration_ms",
                K::NamedBuffDuration(NB::RedbladeFerocity),
                MILLISECONDS,
                TM::NONE,
                None,
            ),
        ],
    )?;
    Ok(())
}

#[rustfmt::skip]
fn register_recovery_and_utility_stats(reg: &mut BindingRegistry) -> Result<(), String> {
    let non_channel = |key, unit, req, tags| modifier(T::Player, key, unit, req, TM::CHANNEL, ValueExpr::Slot(0), tags);
    reg.register_single("non_channelling_spells_cost_x%_of_your_energy_shield",
        vec![non_channel(K::BaseCost, PERCENT, TM::SPELL | TM::ES, vec![percent(SR::MaxEs)])])?;
    reg.register_single("skill_base_life_loss_%_per_minute_per_rage_while_not_losing_rage_to_apply",
        vec![mt(T::Player, K::ResourceLoss, PER_MINUTE, TM::LIFE, vec![Tag::per_var(V::Rage, 1.), percent(SR::MaxLife)])])?;
    for (name, resource, pool, regen) in [
        ("life", TM::LIFE, SR::MaxLife, K::LifeRegen),
        ("mana", TM::MANA, SR::MaxMana, K::ManaRegen),
    ] {
        let tag = TM::FLASK | resource;
        // Base costs participate in conversion. Total costs adjust the resulting payment.
        for (prefix, key) in [("base", K::BaseCost), ("skill", K::Cost)] {
            let id = format!("{prefix}_{name}_cost_+");
            reg.register_single(format!("{id}_with_non_channelling_skills"), vec![non_channel(key, FLAT, resource, vec![])])?;
            reg.register_single(id, vec![m(T::Player, key, FLAT, resource)])?;
        }
        for (skills, scope) in [("spells", TM::SPELL), ("attacks", TM::ATTACK)] {
            let id = format!("base_{name}_cost_+_with_non_channelling_{skills}_%_maximum_{name}");
            reg.register_single(id, vec![non_channel(K::BaseCost, PERCENT, resource | scope, vec![percent(pool)])])?;
        }
        // Loss bypasses regeneration and recovery multipliers.
        reg.register_single(format!("{name}_degeneration_%_per_minute_not_in_grace"),
            vec![mt(T::Player, K::ResourceLoss, PER_MINUTE, resource, vec![percent(pool)])])?;
        reg_all(reg, T::Player, &[
            (&format!("{name}_degeneration_per_minute_not_in_grace"), K::ResourceLoss, PER_MINUTE, resource),
            (&format!("base_{name}_regeneration_rate_per_minute"), regen, PER_MINUTE, TM::NONE),
            (&format!("{name}_regeneration_rate_+%"), regen, INC, TM::NONE),
            (&format!("flask_{name}_to_recover_+%"), K::FlaskRecovery, INC, tag),
            (&format!("flask_{name}_recovery_rate_+%"), K::FlaskRecoveryRate, INC, tag),
            (&format!("{name}_flask_charges_gained_+%"), K::ChargesPerMinute, INC, tag),
            (&format!("flask_{name}_charges_used_+%"), K::ChargesUsed, INC, tag),
            (&format!("generate_x_charges_for_{name}_flasks_per_minute"), K::ChargesPerMinute, FLAT, tag),
        ])?;
    }
    let spirit = m(T::Player, K::CharmSpiritDuration, FLAT, TM::CHARM);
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
    reg.register_single("leech_also_recovers_based_on_chaos_damage_as_well",
        [TM::LIFE, TM::MANA, TM::ES].map(|r| mflag(T::Player, F::Contributes, r | TM::CHAOS)).into())?;
    reg_all(reg, T::Player, &[
        ("base_mana_cost_+_with_channelling_skills", K::BaseCost, FLAT, TM::MANA | TM::CHANNEL),
        ("life_regeneration_rate_per_minute_%", K::LifeRegenPct, PER_MINUTE, TM::NONE),
        ("base_ward_regeneration_per_minute", K::WardRegen, PER_MINUTE, TM::NONE),
        ("skill_mana_degeneration_per_minute", K::ResourceLoss, PER_MINUTE, TM::MANA),
        ("mana_degeneration_per_minute", K::ResourceLoss, PER_MINUTE, TM::MANA),
        ("energy_shield_recharge_rate_+%", K::EsRechargeRate, INC, TM::NONE),
        ("energy_shield_recharge_starts_X_ms_sooner", K::EsRechargeDelay, MILLISECONDS, TM::NONE),
        ("energy_shield_delay_-%", K::EsRechargeDelay, (M::Inc, U::NegatedPercent), TM::NONE),
        ("ward_regeneration_rate_+%", K::WardRegen, INC, TM::NONE),
        ("mana_regeneration_rate_+%_final_from_caster_weapon_runic_ward_socketable", K::ManaRegen, MORE, TM::NONE),
        ("life_regeneration_rate_+%_final_from_zerips_serape", K::LifeRegen, MORE, TM::NONE),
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
        ("life_gained_on_attack_hit", K::GainOnHit, FLAT, TM::ATTACK | TM::LIFE),
        ("mana_gained_on_attack_hit", K::GainOnHit, FLAT, TM::ATTACK | TM::MANA),
        ("life_gained_on_block", K::BlockRecovery, FLAT, TM::LIFE),
        ("recover_X_life_on_block", K::BlockRecovery, FLAT, TM::LIFE),
        ("mana_gained_on_block", K::BlockRecovery, FLAT, TM::MANA),
        ("mana_%_gained_on_block", K::BlockRecovery, PERCENT, TM::MANA),
        ("recover_X_ward_on_block", K::BlockRecovery, FLAT, TM::WARD),
        ("recover_X_ward_on_charm_use", K::CharmRecovery, FLAT, TM::WARD),
        ("restore_life_on_warcry_%", K::WarcryRecoveryPct, PERCENT, TM::WARCRY),
        ("recover_10%_of_maximum_mana_on_skill_use_%", K::OnUseChance, PERCENT, TM::MANA),
        // Flask & Charm recovery, charges, guard & spirit mechanics
        // Recovery amount is distinct from recovery speed, charges and duration.
        ("unique_body_armour_life_flask_life_recovery_+%_final", K::FlaskRecovery, MORE, TM::FLASK | TM::LIFE),
        ("flask_life_and_mana_to_recover_+%", K::FlaskRecovery, INC, TM::FLASK),
        ("primalist_charm_charges_gained_+%_final", K::ChargesPerMinute, MORE, TM::CHARM),
        ("flask_recovery_speed_+%", K::FlaskRecoveryRate, INC, TM::FLASK),
        ("charm_effect_+%", K::CharmUtility, INC, TM::CHARM),
        ("flask_charges_gained_+%", K::ChargesPerMinute, INC, TM::FLASK),
        ("charm_charges_gained_+%", K::ChargesPerMinute, INC, TM::CHARM),
        ("flask_charges_used_+%", K::ChargesUsed, INC, TM::FLASK),
        ("charm_charges_used_+%", K::ChargesUsed, INC, TM::CHARM),
        ("charm_duration_+%", K::ItemDuration, INC, TM::CHARM),
        ("flask_duration_+%", K::ItemDuration, INC, TM::FLASK),
        ("unique_double_presence_radius", K::Flag(F::DoublePresenceRadius), FLAG, TM::NONE),
        ("presence_area_+%", K::PresenceArea, INC, TM::NONE),
        ("remnant_pickup_range_+%", K::RemnantPickupRange, INC, TM::NONE),
        ("dodge_roll_travel_distance_+", K::DodgeRollDistance, FLAT, TM::NONE),
        ("dodge_roll_speed_+%", K::DodgeRollSpeed, INC, TM::NONE),
        ("dodge_roll_base_travel_distance", K::DodgeRollDistance, FLAT, TM::NONE),
        ("base_should_have_onslaught_from_stat", K::Flag(F::GrantOnslaught), FLAG, TM::NONE),
        ("non_unique_life_flasks_always_applied_with_no_instant_recovery_only_to_you", K::Flag(F::ConstantLifeFlasks), FLAG, TM::NONE),
        ("energy_shield_recharges_on_kill_%", K::OnKillChance, PERCENT, TM::ES),
        ("chance_to_gain_onslaught_on_kill_%", K::OnKillChance, PERCENT, TM::ONSLAUGHT),
        ("body_armour_implicit_gain_power_charge_every_x_ms", K::Charge(Q::Interval), MILLISECONDS, TM::POWER),
        ("body_armour_implicit_gain_frenzy_charge_every_x_ms", K::Charge(Q::Interval), MILLISECONDS, TM::FRENZY),
        ("generate_x_charges_for_any_flask_per_minute", K::ChargesPerMinute, FLAT, TM::FLASK),
        ("life_recovery_from_flasks_also_recovers_energy_shield", K::Flag(F::LifeFlaskRecoversEs), FLAG, TM::NONE),
        ("life_mana_flasks_restore_mana_life", K::Flag(F::CrossFlaskRecovery), FLAG, TM::NONE),
        ("crowd_control_effects_are_triggered_at_%_poise_threshold_instead", K::ImmobiliseThreshold, PERCENT, TM::NONE),
        ("light_radius_+%", K::LightRadius, INC, TM::NONE),
        ("additive_modifiers_to_light_radius_also_apply_to_ignite_magnitude", K::Flag(F::LightRadiusToIgniteMagnitude), FLAG, TM::NONE),
        ("additive_modifiers_to_light_radius_also_apply_to_area_of_effect", K::Flag(F::LightRadiusToAreaOfEffect), FLAG, TM::NONE),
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
        ("unique_body_armour_unfaltering_faith_damage_over_time_does_not_bypass_energy_shield", K::Flag(F::DotCannotBypassEs), FLAG, TM::NONE),
        ("chaos_damage_reduction_%_from_evasion_rating", K::ChaosDrFromEvasion, PERCENT, TM::CHAOS),
        ("elemental_damage_resistance_+%", K::Resist, INC, TM::ELEM),
        ("add_%_base_armour_on_equipment_to_stun_threshold", K::ArmourToStunThreshold, PERCENT, TM::NONE),
        ("evasion_rating_%_to_gain_as_ailment_threshold", K::EvasionToAilmentThreshold, PERCENT, TM::NONE),
        ("witch_passive_maximum_lightning_damage_+%_final", K::DamageMax, MORE, TM::LIGHTNING),
        ("gain_X_rage_on_ignite_hit", K::GainOnHit, FLAT, TM::IGNITE | TM::RAGE),
        ("base_mana_cost_efficiency_+%_of_mark_skills", K::CostEfficiency, INC, TM::MARK | TM::MANA),
        ("cannot_break_armour", K::Flag(F::CannotBreakArmour), FLAG, TM::NONE),
        ("skill_effect_duration_is_sundered_armour_duration", K::Flag(F::SunderDuration), FLAG, TM::NONE),
        ("physical_damage_is_lucky", K::Flag(F::LuckyDamage), FLAG, TM::PHYS),
        ("treat_enemy_resistances_as_negated_on_elemental_damage_hit_%_chance", K::InvertResChance, PERCENT, TM::ELEM),
        ("critical_strikes_ignore_positive_elemental_resistances", K::Flag(F::CritIgnorePositiveElemRes), FLAG, TM::ELEM),
        ("critical_strikes_ignore_elemental_resistances", K::Flag(F::CritIgnoreEnemyRes), FLAG, TM::ELEM),
        ("critical_strikes_ignore_lightning_resistance", K::Flag(F::CritIgnoreEnemyRes), FLAG, TM::LIGHTNING),
        ("gain_%_of_damage_as_physical_per_20_life_cost_up_to_40_%", K::LifeCostDamagePct, INC, TM::NONE),
        ("attack_added_physical_damage_%_of_life_cost", K::LifeCostDamagePct, PERCENT, TM::ATTACK),
        ("melee_splash", K::Flag(F::MeleeSplash), FLAG, TM::STRIKE | TM::MELEE),
        ("melee_range_+", K::MeleeRange, FLAT, TM::NONE),
        ("daze_magnitude_+%", K::BuffEffect, INC, TM::DAZE),
        ("daze_duration_+%", K::BuffDuration, INC, TM::DAZE),
        ("sunder_armor_break_extra_magnitude", K::BrokenArmourEffect, PERCENT, TM::NONE),
        ("active_skill_area_of_effect_radius_+%_final", K::AreaOfEffect, MORE, TM::NONE),
        ("support_upheaval_area_of_effect_+%_final", K::AreaOfEffect, MORE, TM::NONE),
        ("fissure_skill_duration_+%", K::SkillDuration, INC, TM::FISSURE),
        ("parry_duration_ms_+", K::SkillDuration, MILLISECONDS, TM::NONE),
        ("banner_buff_lingers_for_X_seconds_after_leaving_area", K::SkillDuration, FLAT, TM::BANNER),
        ("support_dominus_grasp_chain_count_+%_final", K::ProjectileChains, MORE, TM::PROJECTILE),
        ("master_at_arms_restraint_rage_effect_+%_final", K::BuffEffect, MORE, TM::RAGE),
        ("shock_effect_+%_with_critical_strikes", K::AilmentEffect, INC, TM::SHOCK | TM::CRITICAL),
        ("passive_overwhelming_strike_hit_damage_stun_multiplier_+%_final_with_crits", K::Buildup, MORE, TM::STUN | TM::CRITICAL),
        ("leech_%_blood_loss_of_target_on_kill", K::BloodLossOnKill, PERCENT, TM::NONE),
        ("titan_maximum_life_+%_final", K::Life, MORE, TM::NONE),
        ("base_intimidate_effect_+%", K::IntimidateEffect, INC, TM::NONE),
    ])?;
    reg.register_single(
        "resolute_technique",
        vec![
            mflag(T::Player, F::DoubleAccuracy, TM::NONE),
            mflag(T::Player, F::CannotCrit, TM::NONE),
        ],
    )
}

#[rustfmt::skip]
fn register_minion_and_ally_stats(reg: &mut BindingRegistry) -> Result<(), String> {
    reg_all(reg, T::Shade, SHADE_RULES)?;
    for (actor, scope) in [("minion", TM::MINION), ("companion", TM::COMPANION)] {
        for (name, dt) in crate::rules_damage::types() {
            let damage = m(T::Minion, K::Damage, INC, scope | TM::element_req(dt));
            reg.register_single(format!("{actor}_{name}_damage_+%"), vec![damage])?;
        }
        let shared = RECIPIENT_STATS.iter().map(|&(id, key, kind, tag, _)| (id, key, kind, tag));
        for (field, key, kind, req) in [
            ("maximum_life_+%", K::Life, INC, TM::NONE),
            ("life_regeneration_rate_per_minute_%", K::LifeRegenPct, PER_MINUTE, TM::NONE),
            ("elemental_resistance_%", K::Resist, PERCENT, TM::ELEM),
            ("maximum_all_elemental_resistances_%", K::MaxResist, PERCENT, TM::ELEM),
            ("chaos_resistance_%", K::Resist, PERCENT, TM::CHAOS),
            ("area_of_effect_+%", K::AreaOfEffect, INC, TM::NONE),
            ("hit_damage_stun_multiplier_+%", K::Buildup, INC, TM::STUN),
        ].into_iter().chain(shared) {
            reg.register_single(format!("{actor}_{field}"), vec![m(T::Minion, key, kind, scope | req)])?;
        }
    }
    reg_all(reg, T::Minion, &[
        ("companion_movement_speed_%", K::MovementSpeed, INC, TM::COMPANION | TM::MOVE),
        ("minion_commanded_skill_damage_+%", K::Damage, INC, TM::MINION | TM::COMMAND),
        ("minions_have_%_chance_to_inflict_wither_on_hit", K::OnHitChance, PERCENT, TM::MINION | TM::WITHER),
        ("companion_onslaught_on_kill_%", K::OnKillChance, PERCENT, TM::COMPANION | TM::ONSLAUGHT),
        ("companion_chance_to_poison_on_hit_%", K::AilmentChance, PERCENT, TM::COMPANION | TM::POISON),
        ("minion_all_damage_can_freeze", K::Flag(F::Contributes), FLAG, TM::FREEZE),
        ("minion_attack_and_cast_speed_+%", K::Speed, INC, TM::MINION),
        ("minion_command_skill_skill_speed_+%", K::Speed, INC, TM::MINION | TM::COMMAND),
        ("minion_resummon_speed_+%", K::RevivalSpeed, INC, TM::MINION),
        ("harvester_minion_resummon_speed_+%_final", K::RevivalSpeed, MORE, TM::MINION),
        ("minion_life_recovery_rate_+%", K::RecoveryRate, INC, TM::MINION | TM::LIFE),
        ("minion_skill_area_of_effect_+%", K::AreaOfEffect, INC, TM::MINION),
        ("minion_hit_damage_immobilisation_multiplier_+%", K::Buildup, INC, TM::MINION),
        ("minion_base_damaging_ailment_effect_+%", K::AilmentEffect, INC, TM::DAMAGING_AILMENT),
        ("minion_cooldown_recovery_+%", K::CooldownRecovery, INC, TM::MINION),
        ("minion_chance_to_fire_1_additional_projectile_%_with_rollover", K::ExtraProjectileChance, PERCENT, TM::MINION),
        ("minion_maximum_life_%_to_gain_as_maximum_energy_shield", K::GainedEnergyShield, PERCENT, TM::MINION),
        ("minion_armour_break_physical_damage_%_dealt_as_armour_break", K::ArmourBreakFromDamage, PERCENT, TM::MINION | TM::PHYS),
        ("minion_melee_splash", K::Flag(F::MeleeSplash), FLAG, TM::MINION | TM::MELEE | TM::STRIKE),
        ("minions_are_gigantic_if_have_revived_recently", K::Unmodeled, FLAG, TM::MINION),
        ("base_minion_duration_+%", K::SkillDuration, INC, TM::MINION),
        ("offering_life_+%", K::Life, INC, TM::OFFERING),
    ])?;
    reg.register_single("bone_offering_damage_taken_+%_final", vec![
        modifier(T::Minion, K::DamageTaken, MORE, TM::MINION, TM::DOT, ValueExpr::Slot(0), vec![]),
    ])?;
    reg.register_single("temporary_minion_limit_+", vec![
        modifier(T::Player, K::ExtraLimit, FLAT, TM::MINION, TM::OFFERING, ValueExpr::Slot(0), vec![]),
    ])?;
    let undead = V::RevivingUndeadMinionTypes;
    reg.register_input("support_undead_minion_damage_+%_final_per_different_persistent_undead_minion",
        undead, mt(T::Minion, K::Damage, MORE, TM::MINION, vec![Tag::per_var(undead, 1.)]))?;
    let types = V::PersistentMinionTypesInPresence;
    reg.register_input("minion_commanded_skill_damage_+%_per_different_persistent_minion_in_presence",
        types, mt(T::Minion, K::Damage, INC, TM::MINION | TM::COMMAND, vec![Tag::per_var(types, 1.)]))?;
    reg_tagged(reg, T::Minion, &[
        ("minion_resummon_speed_+%_if_all_active_minions_are_companions", K::RevivalSpeed, INC, TM::MINION, C::AllMinionsAreCompanions),
        ("companions_in_presence_base_resist_all_elements_%", K::Resist, PERCENT, TM::COMPANION | TM::ELEM, C::CompanionInPresence),
        ("companions_in_presence_base_chaos_damage_resistance_%", K::Resist, PERCENT, TM::COMPANION | TM::CHAOS, C::CompanionInPresence),
        ("companions_you_control_gain_damage_+%_against_enemies_marked_by_you", K::Damage, INC, TM::COMPANION, C::EnemyMarked),
        ("minion_damage_+%_while_you_have_at_least_two_different_active_offerings", K::Damage, INC, TM::MINION, C::TwoDifferentActiveOfferings),
    ])?;
    reg.register_single("minions_are_gigantic", [K::Life, K::Damage]
        .map(|key| modifier(T::Minion, key, MORE, TM::MINION, TM::NONE, ValueExpr::Const(20.), vec![])).into())?;
    for &(field, key, kind, tag, _) in PRESENCE.iter().chain(RECIPIENT_STATS) {
        let id = format!("allies_in_presence_{field}");
        let grant = m(T::AlliesInPresence, key, kind, tag);
        if key == K::Speed || (key == K::Resist && tag == TM::CHAOS) {
            reg.register_single(format!("you_and_{id}"), vec![m(T::Player, key, kind, tag), grant.clone()])?;
        }
        reg.register_single(id, vec![grant])?;
    }
    reg.register_single("allies_in_presence_stun_and_ailment_threshold_+%", [K::StunThreshold, K::AilmentThreshold]
        .map(|key| m(T::AlliesInPresence, key, INC, TM::NONE)).into())?;
    reg.register_single("companions_gain_your_strength", vec![
        modifier(T::Minion, K::Strength, FLAT, TM::COMPANION, TM::NONE, ValueExpr::Const(1.), vec![per(SR::Strength, 1.)]),
    ])?;
    let share = |key, stat| mt(T::AlliesInPresence, key, PERCENT, TM::NONE, vec![percent(stat)]);
    reg.register_single("allies_in_your_presence_gain_armour_and_evasion_rating_equal_to_%_of_respective_stats_from_your_armour_items", vec![
        share(K::Armour, SR::EquippedArmour), share(K::Evasion, SR::EquippedEvasion),
    ])?;
    reg_tagged(reg, T::AlliesInPresence, &[
        ("allies_in_presence_regenerate_X_rage_per_minute_if_you_gained_rage_recently", K::RageRegen, PER_MINUTE, TM::NONE, C::GainedRageRecently.into()),
        ("allies_in_your_presence_gain_armour_equal_to_%_of_the_total_armour_on_your_equipped_armour_items", K::Armour, PERCENT, TM::NONE, percent(SR::EquippedArmour)),
        ("allies_in_your_presence_gain_evasion_rating_equal_to_%_of_the_total_evasion_rating_on_your_equipped_armour_items", K::Evasion, PERCENT, TM::NONE, percent(SR::EquippedEvasion)),
        ("allies_in_presence_life_regeneration_rate_per_minute_equal_to_your_maximum_life_%", K::LifeRegen, PER_MINUTE, TM::NONE, percent(SR::MaxLife)),
        ("total_base_life_regeneration_rate_per_minute_%_granted_to_allies_in_your_presence", K::LifeRegen, PERCENT, TM::NONE, percent(SR::BaseLifeRegen)),
        ("allies_in_your_presence_gain_x_life_regen_per_second_equal_to_%_of_your_maximum_life", K::LifeRegen, FLAT, TM::NONE, percent(SR::MaxLife)),
        ("allies_in_your_presence_gain_x_mana_regen_per_second_equal_to_%_of_your_maximum_mana", K::ManaRegen, FLAT, TM::NONE, percent(SR::MaxMana)),
        ("allies_in_presence_have_explode_cursed_enemies_for_25%_life_as_chaos_on_kill_chance_%", K::ExplodeOnKill(25), PERCENT, TM::CHAOS, C::EnemyCursed.into()),
    ])
}

#[rustfmt::skip]
fn register_conditional_and_scaling_stats(reg: &mut BindingRegistry) -> Result<(), String> {
    reg.register_single("treat_frozen_enemy_monster_resistances_as_inverted", vec![
        modifier(T::Player, K::InvertResChance, PERCENT, TM::ELEM, TM::NONE, ValueExpr::Const(100.), vec![Tag::Cond(C::EnemyFrozen, false)]),
    ])?;
    reg.register_single("ignite_proliferation_radius_15", vec![
        modifier(T::Player, K::IgniteSpreadRadius, FLAT, TM::IGNITE, TM::NONE, ValueExpr::Const(15.), vec![]),
    ])?;
    reg_all(reg, T::Player, &[
        ("slams_create_jagged_ground_chance_%", K::JaggedGroundChance, PERCENT, TM::SLAM),
        ("ignite_faster_burn_%_applies_to_ignite_proliferation_delay_ms", K::Flag(F::FasterBurnAppliesToSpread), FLAG, TM::IGNITE),
    ])?;
    reg_tagged(reg, T::Player, &[
        ("charm_gain_onslaught_during_effect", K::Flag(F::GrantOnslaught), FLAG, TM::NONE, C::CharmActive),
        ("gain_onslaught_for_4_seconds_on_minion_death", K::Flag(F::GrantOnslaught), FLAG, TM::NONE, C::Within(V::SecondsSinceMinionDeath, 4)),
        ("gain_onslaught_for_4_seconds_after_sprinting_for_at_least_4_seconds", K::Flag(F::GrantOnslaught), FLAG, TM::NONE, C::Within(V::SecondsSinceLongSprint, 4)),
        ("charm_defend_with_double_armour_during_effect", K::Flag(F::DefendWithDoubleArmour), FLAG, TM::NONE, C::CharmActive),
        ("charm_create_consecrated_ground_when_used", K::Flag(F::ConsecratedGround), FLAG, TM::NONE, C::CharmActive),
        ("hits_ignore_elemental_resistances_vs_frozen_enemies", K::Flag(F::IgnorePositiveElemRes), FLAG, TM::ELEM, C::EnemyFrozen),
        ("lightning_damage_is_lucky_against_electrocuted_enemies", K::Flag(F::LuckyDamage), FLAG, TM::LIGHTNING, C::EnemyElectrocuted),
        ("deflect_chance_is_lucky_while_on_low_life", K::DeflectChanceLuck, FLAT, TM::NONE, C::OnLowLife),
        ("recover_life_%_on_enemy_death_in_presence", K::LifeOnKillPct, PERCENT, TM::LIFE, C::EnemyInPresence),
        ("recover_mana_%_on_enemy_death_in_presence", K::ManaOnKillPct, PERCENT, TM::MANA, C::EnemyInPresence),
        ("enemies_in_presence_elemental_damage_resisted_by_lowest_elemental_resistance", K::Flag(F::EnemyLowestElemRes), FLAG, TM::NONE, C::EnemyInPresence),
        ("projectile_attacks_%_chance_to_fire_2_additional_projectiles_while_moving", K::ExtraVolleyChance(2), PERCENT, TM::ATTACK, C::WhileMoving),
        ("charm_gain_X_guard_for_duration", K::GuardPool, FLAT, TM::NONE, C::CharmActive),
        ("gain_a_power_charge_every_x_ms_while_sprinting", K::Charge(Q::Interval), MILLISECONDS, TM::POWER, C::Sprinting),
        ("gain_x_rage_per_minute_while_sprinting", K::RageRegen, PER_MINUTE, TM::NONE, C::Sprinting),
        ("wildwood_empowerment_damage_over_time_taken_+%_final_while_poisoned", K::DamageTaken, MORE, TM::DOT, C::WhilePoisoned),
        ("hand_wraps_damage_taken_+%_final_on_low_life", K::DamageTaken, MORE, TM::NONE, C::OnLowLife),
        ("hand_wraps_attack_damage_+%_final_on_low_mana", K::Damage, MORE, TM::ATTACK, C::OnLowMana),
        ("chaos_resistance_+_while_using_flask", K::Resist, PERCENT, TM::CHAOS, C::DuringFlask),
        ("elemental_penetration_%_during_flask_effect", K::Penetration, PERCENT, TM::ELEM, C::DuringFlask),
        ("damage_+%_against_enemies_marked_by_you", K::HitDamage, INC, TM::NONE, C::EnemyMarked),
        ("fire_damage_+%_if_fire_infusion_collected_last_8_seconds", K::Damage, INC, TM::FIRE, C::InfusionCollected(D::Fire)),
        ("cold_damage_+%_cold_infusion_collected_last_8_seconds", K::Damage, INC, TM::COLD, C::InfusionCollected(D::Cold)),
        ("lightning_damage_+%_if_lightning_infusion_collected_last_8_seconds", K::Damage, INC, TM::LIGHTNING, C::InfusionCollected(D::Lightning)),
        ("movement_speed_+%_while_on_burning_chilled_shocked_ground", K::MovementSpeed, INC, TM::NONE, C::OnElementalGround),
        ("critical_strike_damage_+%_against_low_life_monsters", K::CritMult, INC, TM::NONE, C::EnemyLowLife),
        // Only the unqualified Burning template says "with Hits". The melee line says "Ignited".
        ("damage_+%_vs_burning_enemies", K::HitDamage, INC, TM::NONE, C::EnemyIgnited),
        ("melee_damage_+%_vs_burning_enemies", K::Damage, INC, TM::MELEE, C::EnemyIgnited),
        // The native description requires a mana flask despite the generic ID.
        ("chaos_damage_resistance_%_if_used_flask_in_past_8_seconds", K::Resist, PERCENT, TM::CHAOS, C::Within(V::SecondsSinceManaFlaskUse, 8)),
        ("culling_strike_vs_marked_enemy", K::Flag(F::CullingStrike), FLAG, TM::NONE, C::EnemyMarked),
        ("additional_critical_strike_chance_permyriad_against_marked_enemies", K::BaseCritChance, PERMYRIAD, TM::NONE, C::EnemyMarked),
        ("weaponmaster_life_leech_+%_final_while_at_or_above_maximum_life", K::LeechAmount, MORE, TM::LIFE, C::OnFullLife),
        ("ailment_magnitude_+%_vs_marked_enemies", K::AilmentEffect, INC, TM::AILMENT, C::EnemyMarked),
        ("hit_damage_stun_multiplier_+%_vs_enemies_at_close_range", K::Buildup, INC, TM::STUN, C::EnemyCloseRange),
        ("opening_strike_damage_+%", K::Damage, INC, TM::NONE, C::EnemyFullLife),
        ("opening_strike_critical_damage_bonus_+", K::CritMult, INC, TM::NONE, C::EnemyFullLife),
        ("opening_strike_critical_strike_chance_+%", K::CritChance, INC, TM::NONE, C::EnemyFullLife),
        ("damage_against_undead_+%", K::Damage, INC, TM::NONE, C::EnemyUndead),
        ("explode_burning_enemies_for_10%_life_as_fire_on_kill_chance_%", K::ExplodeOnKill(10), PERCENT, TM::FIRE, C::EnemyBurning),
        ("explode_cursed_enemies_for_25%_life_as_chaos_on_kill_chance_%", K::ExplodeOnKill(25), PERCENT, TM::CHAOS, C::EnemyCursed),
        ("unique_redblade_banner_enemies_in_presence_monster_power_+%_final", K::WarcryPower, MORE, TM::WARCRY, C::EnemyInPresence),
        ("enemies_you_ignite_wither_does_not_expire", K::Flag(F::WitherNeverExpires), FLAG, TM::WITHER, C::EnemyIgnited),
        ("critical_strike_damage_+%_against_enemies_with_fully_broken_armour", K::CritMult, INC, TM::NONE, C::EnemyArmourBroken),
        ("chance_to_intimidate_enemies_in_presence_on_killing_blow_%", K::IntimidateChance, PERCENT, TM::NONE, C::KilledRecently),
        ("glory_generated_from_unique_monsters_+%_final", K::Glory(G::Power), MORE, TM::NONE, C::EnemyUnique),
        ("glory_skills_generate_x_glory_per_second_if_you_have_used_a_life_flask_recently", K::Glory(G::Second), FLAT, TM::NONE, C::UsedLifeFlaskRecently),
        ("skill_leylines_ward_degeneration_per_minute", K::ResourceLoss, PER_MINUTE, TM::WARD, C::OnLeyline),
        ("skill_leylines_damage_+%_final", K::Damage, MORE, TM::NONE, C::OnLeyline),
    ])?;
    reg_tagged(reg, T::Player, &[
        ("gifts_from_above_consecrated_ground_while_stationary", K::Flag(F::ConsecratedGround), FLAG, TM::NONE, Tag::Cond(C::WhileMoving, true)),
        ("consecrated_ground_while_stationary_radius", K::Flag(F::ConsecratedGround), FLAG, TM::NONE, Tag::Cond(C::WhileMoving, true)),
        ("base_deflection_rating_%_of_evasion_rating", K::DeflectionRating, FLAT, TM::NONE, percent(SR::Evasion)),
        ("base_deflection_rating_%_of_armour", K::DeflectionRating, FLAT, TM::NONE, percent(SR::Armour)),
        ("break_armour_on_attack_hit_%_of_max_ward", K::ArmourBreakAmount, FLAT, TM::ATTACK, percent(SR::MaxWard)),
        ("armour_increased_by_uncapped_fire_resistance", K::Armour, INC, TM::NONE, per(SR::UncappedResist(D::Fire), 1.0)),
        ("energy_shield_increased_by_uncapped_cold_resistance", K::EnergyShield, INC, TM::NONE, per(SR::UncappedResist(D::Cold), 1.0)),
        ("evasion_rating_increased_by_uncapped_lightning_resistance", K::Evasion, INC, TM::NONE, per(SR::UncappedResist(D::Lightning), 1.0)),
        ("ailment_threshold_increased_by_uncapped_chaos_resistance", K::AilmentThreshold, INC, TM::NONE, per(SR::UncappedResist(D::Chaos), 1.0)),
        ("gain_%_of_armour_on_equipped_items_as_guard_for_8_seconds_every_8_seconds", K::GuardPool, FLAT, TM::NONE, percent(SR::EquippedArmour)),
        ("combo_finisher_damage_+%_up_to_40%", K::Damage, INC, TM::COMBO, Tag::PerVar { var: V::Combo, div: 1., cap: Some(40.) }),
        ("damage_+%_per_combo_consumed", K::Damage, INC, TM::COMBO, Tag::per_var(V::Combo, 1.)),
        ("chaos_damage_resistance_%_per_poison_stack", K::Resist, PERCENT, TM::CHAOS, Tag::per_var(V::PoisonStacksOnSelf, 1.0)),
        ("damage_+%_per_poison_up_to_75%", K::Damage, INC, TM::NONE, Tag::PerVar { var: V::PoisonStacksOnSelf, div: 1.0, cap: Some(75.0) }),
        ("movement_speed_+%_per_poison_up_to_50%", K::MovementSpeed, INC, TM::NONE, Tag::PerVar { var: V::PoisonStacksOnSelf, div: 1.0, cap: Some(50.0) }),
        ("damage_vs_cursed_enemies_per_enemy_curse_+%", K::HitDamage, INC, TM::NONE, Tag::per_var(V::CursesOnEnemy, 1.0)),
        ("life_lost_%_per_minute_nonlethal", K::ResourceLoss, PER_MINUTE, TM::LIFE, percent(SR::MaxLife)),
        ("life_loss_%_per_minute", K::ResourceLoss, PER_MINUTE, TM::LIFE, percent(SR::MaxLife)),
        ("mana_degeneration_per_minute_%", K::ResourceLoss, PER_MINUTE, TM::MANA, percent(SR::MaxMana)),
        ("mana_regeneration_rate_per_minute_%", K::ManaRegen, PER_MINUTE, TM::NONE, percent(SR::MaxMana)),
        ("attacks_base_mana_cost_+_%_of_maximum_mana", K::BaseCost, PERCENT, TM::ATTACK | TM::MANA, percent(SR::MaxMana)),
        ("attack_added_chaos_damage_%_of_maximum_life", K::Damage, PERCENT, TM::ATTACK | TM::CHAOS, percent(SR::MaxLife)),
        ("attack_added_physical_damage_%_of_maximum_life", K::Damage, PERCENT, TM::ATTACK | TM::PHYS, percent(SR::MaxLife)),
        ("attack_skills_have_added_lightning_damage_equal_to_%_of_maximum_mana", K::Damage, PERCENT, TM::ATTACK | TM::LIGHTNING, percent(SR::MaxMana)),
        ("base_spirit_per_socketed_idol", K::Spirit, FLAT, TM::NONE, Tag::per_var(V::SocketedIdols, 1.)),
        ("reservation_efficiency_+%_of_skills_per_socketed_idol", K::ReservationEfficiency, INC, TM::NONE, Tag::per_var(V::SocketedIdols, 1.)),
        ("buff_skills_spirit_reservation_efficiency_+%_per_100_maximum_life", K::ReservationEfficiency, INC, TM::PERSISTENT_BUFF | TM::SPIRIT, per(SR::MaxLife, 100.)),
        ("resist_all_elements_%_per_socketed_non_idol_augment", K::Resist, PERCENT, TM::ELEM, Tag::per_var(V::SocketedNonIdolAugments, 1.)),
        ("resist_all_elements_%_per_socketed_rune", K::Resist, PERCENT, TM::ELEM, Tag::per_var(V::SocketedRunes, 1.)),
        ("recover_%_maximum_mana_on_charm_use", K::CharmRecovery, FLAT, TM::MANA, percent(SR::MaxMana)),
        ("you_gain_%_life_when_one_of_your_minions_is_revived", K::MinionReviveRecovery, FLAT, TM::LIFE, percent(SR::MaxLife)),
        ("charm_effect_+%_per_empty_charm_slot", K::CharmUtility, INC, TM::CHARM, per(SR::EmptyCharmSlots, 1.)),
        ("maximum_life_+_per_charm", K::Life, FLAT, TM::NONE, per(SR::EquippedCharms, 1.)),
        ("maximum_life_+%_per_stackable_unique_jewel", K::Life, INC, TM::NONE, Tag::per_var(V::GrandSpectrumCount, 1.0)),
        ("spirit_+%_per_stackable_unique_jewel", K::Spirit, INC, TM::NONE, Tag::per_var(V::GrandSpectrumCount, 1.0)),
        ("witchhunter_chance_to_explode_enemies_for_100%_of_life_as_physical", K::ExplodeOnKill(100), PERCENT, TM::PHYS, Tag::ScaleWhen(C::EnemyUndeadOrDemon, 2.0)),
    ])?;
    reg.register_single(
        "cannot_be_heavy_stunned_while_sprinting_if_hit_recently",
        vec![mt(
            T::Player,
            K::Flag(F::CannotBeHeavyStunned),
            FLAG,
            TM::NONE,
            vec![Tag::Cond(C::Sprinting, false), Tag::Cond(C::BeenHitRecently, false)],
        )],
    )?;
    reg_tagged(reg, T::Minion, &[
        ("minion_damage_+%_per_different_command_skills_used_in_last_15_seconds", K::Damage, INC, TM::MINION, Tag::per_var(V::CommandSkillsUsedRecently, 1.0)),
        ("companion_damage_+%_per_socketed_idol", K::Damage, INC, TM::COMPANION, Tag::per_var(V::SocketedIdols, 1.)),
    ])?;
    reg.register_single(
        "gain_guard_%_of_maximum_life_for_4_seconds_on_taking_savage_hit",
        vec![mt(
            T::Player,
            K::GuardPool,
            PERCENT,
            TM::NONE,
            vec![C::TakenSavageHitRecently.into(), percent(SR::MaxLife)],
        )],
    )
}

fn register_skill_mechanics(reg: &mut BindingRegistry) -> Result<(), String> {
    let frostfire = ValueExpr::BasePlusPerVar {
        base_slot: 0,
        per_slot: 1,
        var: V::FreezeConsumed,
    };
    reg.register_multi(
        vec![
            "ignite_effect_+%_final_against_frozen_enemies".into(),
            "support_frostfire_ignite_effect_+%_final_per_freeze_consumption".into(),
        ],
        vec![modifier(
            T::SupportedSkill,
            K::AilmentEffect,
            (M::GroupedMore(1), U::PercentPoints),
            TM::IGNITE,
            TM::NONE,
            frostfire,
            vec![Tag::Cond(C::EnemyFrozen, false)],
        )],
    )?;
    let weapon_share = |target, scope, dt| {
        mt(
            target,
            K::Damage,
            PERCENT,
            scope | TM::ATTACK | TM::element_req(dt),
            vec![percent(SR::MainHandDamage(dt))],
        )
    };
    let nearby = |dt| weapon_share(T::AlliesInPresence, TM::NONE, dt);
    reg.register_single(
        "rally_allies_in_presence_gain_%_of_main_hand_weapon_damage",
        vec![nearby(D::Physical)],
    )?;
    reg.register_single(
        "aura_grant_%_base_main_hand_attack_damage_to_nearby_allies",
        D::ALL.map(nearby).into(),
    )?;
    reg.register_single(
        "weapon_damage_%_granted_to_companions",
        D::ALL
            .map(|dt| weapon_share(T::Minion, TM::COMPANION, dt))
            .into(),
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
        // The connected nodes already contain the flat armour in their own stat packets.
        "connected_notables_grant_armour_display",
        "display_passive_attribute_text",
        "display_travellers_wisdom_extra_attribute_options",
        "display_can_take_character_start_point",
        "display_minion_monster_type",
        "dummy_stat_zarokhs_gift_jewel_slot",
        "dummy_master_at_arms_warband_required",
        "dummy_display_cadigans_forge",
        "dummy_stat_display_nothing",
        "display_item_can_also_roll_ring_mods",
        "dummy_display_stat_bejewelled_base",
        "base_item_found_rarity_+%",
        "unique_body_armour_item_rarity_only_+%",
        "unique_gloves_item_rarity_only_+%",
        "gold_+%_from_enemies",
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
        "skill_show_decay_indicator_when_enemies_have_X_decay",
        "visual_hit_effect_physical_is_wind",
        "active_skill_ignore_setting_aim_stance",
        // Initial skill settings do not specify the player's active minion count.
        "skill_desired_initial_amount",
        "skill_desired_amount_override",
        "dps_display_statset_index",
        "global_item_attribute_requirements_+%",
        "global_weapon_attribute_requirements_+%",
        "local_attribute_requirements_+%",
        "num_additional_skill_slots",
        "enable_third_weapon_set",
        "titan_expanded_main_inventory",
        "soul_core_cannot_roll_no_outcome_with_corruption",
        "map_reliquary_set",
        "local_maximum_prefixes_allowed_+",
        "local_maximum_suffixes_allowed_+",
        "local_maximum_mods_allowed_+",
        "local_has_X_sockets",
        "local_level_requirement_override",
        "local_hand_wraps_player_level_to_use",
        "local_item_max_sockets_+",
        "local_item_can_be_instilled",
        "local_maximum_quality_+",
        "local_maximum_quality_is_%",
        "item_can_have_catalyst_quality_in_addition_to_base_quality",
        "local_can_have_additional_crafted_mods",
        "local_no_attribute_requirements",
        "global_equipment_no_attribute_requirements",
        "local_is_alternate_tree_jewel",
        "local_unique_jewel_nearby_disconnected_passives_can_be_allocated",
        "local_jewel_variable_ring_radius_value",
        "ignore_attribute_requirements_for_gloves",
        "can_equip_staff_with_focus",
        "can_wield_2h_axe_sword_mace_in_one_hand",
        "gem_requirements_can_be_satisfied_by_highest_attribute",
        "ignore_strength_requirements_of_weapons_equipped_in_main_hand",
        "local_intelligence_requirement_+",
        "phylactery_can_only_contain_non_unique_jewel",
        "cannot_use_non_normal_body_armour",
        "item_found_rarity_+%_when_on_low_life",
        "can_see_monster_categories",
        "terrain_arrow_attachment_chance_reduction_+%",
        "active_skill_enable_movement_cancelling",
        "is_bell_skill",
        "is_spectral_bell_shockwave",
        "skill_show_tempest_bell_on_staff",
        "disable_quadruped_head_movement_when_turning",
        "monster_projectile_variation",
        "skill_animation_duration_multiplier_override",
        // Client input-queue / facing-angle animation metadata on skill constant_stats.
        "action_allowed_queue_time_override_ms",
        "action_required_target_facing_angle_tolerance_degrees",
        "projectiles_move_with_precise_movement",
        "triggerable_in_any_set",
        "skill_has_trigger_from_unique_item",
        "skill_tracks_have_sprinted_recently",
        "combo_only_stacks_from_hits_with_weapon_restriction",
        "cannot_damage_bell_or_anvil",
        "active_skill_on_start_gain_pushiness_+",
        "channel_start_lock_cancelling_scales_with_attack_speed",
        "channel_start_lock_cancelling_scales_with_cast_speed",
        "monster_no_life_es_scaling_from_rarity",
        // `Mods.datc64: ExtraBlood` (`Stats.datc64`: Semantic 4): cosmetic gore VFX only.
        "blood_price_extra_blood",
        // Audited projectile-spread visual variance, bounce physics, and animation markers.
        "fixed_projectile_spread",
        "active_skill_projectile_speed_+%_variation_final_if_multiple_projectiles",
        "active_skill_projectile_speed_+%_variation_final",
        "ballistic_projectiles_always_bounce",
        "can_be_used_instantly_in_any_set",
        "leap_slam_animation_distance_threshold",
        "enable_unfettered_authority_roll_variation",
        // Audited PvP-only override, console aim assist, projectile scatter/spread geometry,
        // cascade spacing, and visual hand-distribution markers (zero PvE numeric impact).
        "pvp_skill_dot_attack_time_override_ms",
        "console_ignore_aim_height_offset",
        "burst_shot_cone_angle",
        "projectile_distance_variance",
        "projectiles_normal_distribution_height_mean",
        "projectiles_normal_distribution_height_standard_deviation",
        "projectiles_normal_distribution_spread_standard_deviation",
        "cascade_aftershock_additional_offset_distance",
        "dual_wielding_distribute_hand_used_for_each_projectiles",
        // Structural marker consumed into `TagMask::BALLISTA` during skill resolution.
        "base_skill_is_ballistified",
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
