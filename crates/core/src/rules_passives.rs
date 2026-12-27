//! Passive tree & global defence/offence stat bindings using orthogonal `ModKey + TagMask + ModTag`.
//! Zero per-stat calc branches; `PerStat`/`InvPerStat`/`StatThresh` handle all cross-stat scaling.

use crate::rules::{
    AggMode as M, BindingRegistry, CmpOp, ConditionKey as C, EffectOp, FlagId as F, ModKey as K,
    ModTag as Tag, ScenarioVar as V, StatRef as SR, TagMask as TM, TargetSel as T, UnitKind as U,
    ValueExpr,
};
use crate::rules_items::{
    FLAG, FLAT, INC, MILLISECONDS, MORE, PER_MINUTE, PERCENT, PERMYRIAD, m, mc, mflag, mt, reg_all,
};
use crate::types::DamageType as D;

pub(crate) fn register_passive_and_defence_rules(reg: &mut BindingRegistry) -> Result<(), String> {
    // The green template grants maximum ES despite the legacy delay stat name.
    #[rustfmt::skip]
    let motes = [
        ("gem_barrier_red_grants_maximum_life_+%", K::Life, V::StrengthMotes),
        ("gem_barrier_blue_grants_life_regeneration_rate_+%", K::LifeRegen, V::IntelligenceMotes),
        ("gem_barrier_blue_grants_mana_regeneration_rate_+%", K::ManaRegen, V::IntelligenceMotes),
        ("gem_barrier_green_grants_energy_shield_delay_-%", K::EnergyShield, V::DexterityMotes),
        ("gem_barrier_green_grants_evasion_rating_+%", K::Evasion, V::DexterityMotes),
        ("gem_barrier_green_grants_physical_damage_reduction_rating_+%", K::Armour, V::DexterityMotes),
    ];
    for (id, key, var) in motes {
        let op = mt(
            T::Player,
            key,
            M::Inc,
            U::PercentPoints,
            TM::NONE,
            vec![Tag::per_var(var, 1.)],
        );
        reg.register_input(id, var, op)?;
    }
    for (action, mask) in [
        ("action", TM::NONE),
        ("spells", TM::SPELL),
        ("attacks", TM::ATTACK),
        ("command_skill", TM::COMMAND),
        ("fire_skills", TM::FIRE),
        ("cold_skills", TM::COLD),
        ("lightning_skills", TM::LIGHTNING),
        ("chaos_skills", TM::CHAOS),
    ] {
        reg.register_single(
            format!("movement_speed_penalty_+%_while_performing_{action}"),
            vec![m(
                T::Player,
                K::MovementPenalty,
                M::Inc,
                U::PercentPoints,
                mask,
            )],
        )?;
    }
    for id in [
        "display_passive_attribute_text",
        "display_travellers_wisdom_extra_attribute_options",
    ] {
        reg.register_single(id, vec![EffectOp::NoCombatEffect])?;
    }

    for (kind, tag) in [
        ("sword", TM::SWORD),
        ("dagger", TM::DAGGER),
        ("mace", TM::MACE),
        ("spear", TM::SPEAR),
        ("flail", TM::FLAIL),
        ("claw", TM::CLAW),
        ("axe", TM::AXE),
        ("staff", TM::STAFF),
    ] {
        reg.register_single(
            format!("melee_range_+_with_{kind}"),
            vec![m(T::Player, K::MeleeRange, M::Base, U::Flat, tag)],
        )?;
    }
    for (weapon, tag) in [
        ("sword", TM::SWORD),
        ("mace", TM::MACE),
        ("axe", TM::AXE),
        ("dagger", TM::DAGGER),
        ("bow", TM::BOW),
        ("crossbow", TM::CROSSBOW),
        ("quarterstaff", TM::QUARTERSTAFF),
        ("spear", TM::SPEAR),
    ] {
        reg_all(
            reg,
            T::Player,
            &[
                (
                    &format!("{weapon}_damage_+%"),
                    K::Damage,
                    INC,
                    TM::ATTACK | tag,
                ),
                (
                    &format!("{weapon}_attack_speed_+%"),
                    K::Speed,
                    INC,
                    TM::ATTACK | tag,
                ),
            ],
        )?;
    }
    #[rustfmt::skip]
    reg_all(reg, T::Player, &[
        ("base_strength", K::Strength, FLAT, TM::NONE),
        ("base_dexterity", K::Dexterity, FLAT, TM::NONE),
        ("base_intelligence", K::Intelligence, FLAT, TM::NONE),
        // Speed & offence
        ("skill_speed_+%", K::Speed, INC, TM::NONE),
        ("reload_speed_+%", K::ReloadSpeed, INC, TM::NONE),
        ("active_skill_reload_speed_+%_final", K::ReloadSpeed, MORE, TM::NONE),
        ("physical_damage_+%", K::Damage, INC, TM::PHYS),
        ("elemental_damage_+%", K::Damage, INC, TM::ELEM),
        ("melee_damage_+%", K::Damage, INC, TM::MELEE),
        ("attack_area_damage_+%", K::Damage, INC, TM::ATTACK | TM::AREA),
        ("damage_+%_with_two_handed_weapons", K::Damage, INC, TM::ATTACK | TM::TWO_HAND),
        ("critical_strike_multiplier_+", K::CritMult, PERCENT, TM::NONE),
        ("accuracy_rating_+%", K::Accuracy, INC, TM::NONE),
        ("ailment_chance_+%", K::AilmentChance, INC, TM::NONE),
        ("block_chance_+%", K::BlockChance, INC, TM::NONE),
        ("base_physical_damage_reduction_%", K::PhysDamageReduction, PERCENT, TM::NONE),
        ("damage_taken_+%", K::DamageTaken, INC, TM::NONE),
        ("damage_taken_+%_final", K::DamageTaken, MORE, TM::NONE),
        ("bow_critical_strike_multiplier_+", K::CritMult, PERCENT, TM::ATTACK | TM::BOW),
        ("quarterstaff_critical_strike_multiplier_+", K::CritMult, PERCENT, TM::ATTACK | TM::QUARTERSTAFF),
        ("critical_strike_multiplier_with_dagger_+", K::CritMult, PERCENT, TM::ATTACK | TM::DAGGER),
        ("one_handed_melee_critical_strike_multiplier_+", K::CritMult, PERCENT, TM::MELEE | TM::ONE_HAND),
        ("damage_+%_with_two_handed_melee_weapons", K::Damage, INC, TM::MELEE | TM::TWO_HAND),
        ("damage_+%_with_one_handed_weapons", K::Damage, INC, TM::ATTACK | TM::ONE_HAND),
        ("attack_skills_damage_+%_while_holding_shield", K::Damage, INC, TM::ATTACK | TM::SHIELD),
        ("fire_attack_damage_+%", K::Damage, INC, TM::ATTACK | TM::FIRE),
        ("cold_attack_damage_+%", K::Damage, INC, TM::ATTACK | TM::COLD),
        ("lightning_attack_damage_+%", K::Damage, INC, TM::ATTACK | TM::LIGHTNING),
        // Defences & slot scaling
        ("base_physical_damage_reduction_rating_no_display", K::Armour, FLAT, TM::NONE),
        ("body_armour_+%", K::SlotArmourPct, PERCENT, TM::BODY_ARMOUR),
        ("body_armour_evasion_rating_+%", K::SlotEvasionPct, PERCENT, TM::BODY_ARMOUR),
        ("energy_shield_from_focus_+%", K::SlotEsPct, PERCENT, TM::FOCUS),
        ("maximum_life_%_to_convert_to_maximum_energy_shield", K::LifeToEsPct, PERCENT, TM::NONE),
        ("evasion_rating_+%_final", K::Evasion, MORE, TM::NONE),
        ("physical_damage_reduction_rating_+%_final", K::Armour, MORE, TM::NONE),
        ("maximum_energy_shield_+%_final", K::EnergyShield, MORE, TM::NONE),
        ("base_armour_%_applies_to_fire_damage", K::ArmourAppliesToElem, PERCENT, TM::FIRE),
        ("base_armour_%_applies_to_cold_damage", K::ArmourAppliesToElem, PERCENT, TM::COLD),
        ("base_armour_%_applies_to_lightning_damage", K::ArmourAppliesToElem, PERCENT, TM::LIGHTNING),
        ("base_armour_%_applies_to_chaos_damage", K::ArmourAppliesToElem, PERCENT, TM::CHAOS),
        // Surrounded threshold offset & broader weapon-class offence (Family 1 + u128 weapon classes)
        ("required_enemies_to_be_considered_surrounded_offset", K::SurroundedOffset, FLAT, TM::NONE),
        ("damage_+%_with_one_handed_melee_weapons", K::Damage, INC, TM::MELEE | TM::ONE_HAND),
        ("one_handed_attack_speed_+%", K::Speed, INC, TM::ATTACK | TM::ONE_HAND),
        ("one_handed_melee_attack_speed_+%", K::Speed, INC, TM::MELEE | TM::ONE_HAND),
        ("one_handed_melee_accuracy_rating_+%", K::Accuracy, INC, TM::MELEE | TM::ONE_HAND),
        ("one_handed_melee_critical_strike_chance_+%", K::CritChance, INC, TM::MELEE | TM::ONE_HAND),
        ("one_handed_attack_ailment_chance_+%", K::AilmentChance, INC, TM::ATTACK | TM::ONE_HAND),
        ("two_handed_melee_accuracy_rating_+%", K::Accuracy, INC, TM::MELEE | TM::TWO_HAND),
        ("two_handed_melee_critical_strike_multiplier_+", K::CritMult, PERCENT, TM::MELEE | TM::TWO_HAND),
        ("two_handed_melee_area_of_effect_+%", K::AreaOfEffect, INC, TM::MELEE | TM::TWO_HAND),
        ("bow_accuracy_rating_+%", K::Accuracy, INC, TM::ATTACK | TM::BOW),
        ("physical_bow_damage_+%", K::Damage, INC, TM::ATTACK | TM::BOW | TM::PHYS),
        ("crossbow_critical_strike_multiplier_+", K::CritMult, PERCENT, TM::ATTACK | TM::CROSSBOW),
        ("projectile_speed_+%_with_crossbow_skills", K::ProjectileSpeed, INC, TM::CROSSBOW),
        ("quarterstaff_accuracy_rating_+%", K::Accuracy, INC, TM::ATTACK | TM::QUARTERSTAFF),
        ("attack_area_of_effect_+%_while_wielding_quarterstaff", K::AreaOfEffect, INC, TM::ATTACK | TM::QUARTERSTAFF),
        ("quarterstaff_hit_damage_stun_multiplier_+%", K::StunBuildup, INC, TM::QUARTERSTAFF),
        ("mace_hit_damage_stun_multiplier_+%", K::StunBuildup, INC, TM::MACE),
        ("quarterstaff_hit_damage_freeze_multiplier_+%", K::AilmentEffect, INC, TM::FREEZE | TM::QUARTERSTAFF),
        ("your_mace_slam_aftershock_chance_%", K::AftershockChance, PERCENT, TM::MACE | TM::SLAM),
        ("spell_staff_damage_+%", K::Damage, INC, TM::SPELL | TM::STAFF),
        ("spell_critical_strike_multiplier_+_while_wielding_staff", K::CritMult, PERCENT, TM::SPELL | TM::STAFF),
        ("projectile_speed_+%_with_daggers", K::ProjectileSpeed, INC, TM::DAGGER),
        ("damage_+%_with_shield_skills", K::Damage, INC, TM::SHIELD_SKILL),
        ("flail_damage_+%", K::Damage, INC, TM::ATTACK | TM::FLAIL),
        ("flail_attack_speed_+%", K::Speed, INC, TM::ATTACK | TM::FLAIL),
        ("spear_critical_strike_multiplier_+", K::CritMult, PERCENT, TM::ATTACK | TM::SPEAR),
        ("spear_accuracy_rating_+%", K::Accuracy, INC, TM::ATTACK | TM::SPEAR),
        ("damage_+%_while_wielding_wand", K::Damage, INC, TM::WAND),
        ("claw_damage_+%", K::Damage, INC, TM::ATTACK | TM::CLAW),
        ("claw_attack_speed_+%", K::Speed, INC, TM::ATTACK | TM::CLAW),
        ("claw_accuracy_rating_+%", K::Accuracy, INC, TM::ATTACK | TM::CLAW),
        ("spell_damage_+%_while_wielding_martial_weapon", K::Damage, INC, TM::SPELL | TM::MARTIAL_WEAPON),
        // Skill-type, totem, shapeshift, grenade, thorns, trap, channel, area, banner, slam (Family 2a)
        ("totem_damage_+%", K::Damage, INC, TM::TOTEM),
        ("totem_skill_cast_speed_+%", K::Speed, INC, TM::SPELL | TM::TOTEM),
        ("totem_skill_attack_speed_+%", K::Speed, INC, TM::ATTACK | TM::TOTEM),
        ("totem_life_+%", K::Life, INC, TM::TOTEM),
        ("totem_duration_+%", K::SkillDuration, INC, TM::TOTEM),
        ("base_totem_duration", K::Unmodeled, MILLISECONDS, TM::TOTEM),
        ("totem_elemental_resistance_%", K::Resist, PERCENT, TM::TOTEM | TM::ELEM),
        ("totem_chaos_resistance_%", K::Resist, PERCENT, TM::TOTEM | TM::CHAOS),
        ("totem_maximum_all_elemental_resistances_%", K::MaxResist, PERCENT, TM::TOTEM | TM::ELEM),
        ("base_number_of_totems_allowed", K::Unmodeled, FLAT, TM::TOTEM),
        ("number_of_additional_totems_allowed", K::Unmodeled, FLAT, TM::TOTEM),
        ("skills_used_by_totem_mana_cost_efficiency_+%", K::CostEfficiency, INC, TM::TOTEM | TM::MANA),
        ("grenade_skill_damage_+%", K::Damage, INC, TM::GRENADE),
        ("thorns_damage_+%", K::Thorns, INC, TM::THORNS),
        ("trap_damage_+%", K::Damage, INC, TM::TRAP),
        ("triggered_spell_spell_damage_+%", K::Damage, INC, TM::SPELL | TM::TRIGGERED),
        ("channelled_skill_damage_+%", K::Damage, INC, TM::CHANNEL),
        ("skill_speed_+%_with_channelling_skills", K::Speed, INC, TM::CHANNEL),
        ("area_damage_+%", K::Damage, INC, TM::AREA),
        ("spell_area_damage_+%", K::Damage, INC, TM::SPELL | TM::AREA),
        ("projectile_attack_damage_+%", K::Damage, INC, TM::ATTACK | TM::PROJECTILE),
        ("melee_attack_speed_+%", K::Speed, INC, TM::MELEE | TM::ATTACK),
        ("attack_and_cast_speed_+%_with_elemental_skills", K::Speed, INC, TM::ELEM),
        ("attack_and_cast_speed_+%_with_lightning_skills", K::Speed, INC, TM::LIGHTNING),
        ("curse_area_of_effect_+%", K::AreaOfEffect, INC, TM::CURSE),
        ("banner_area_of_effect_+%", K::AreaOfEffect, INC, TM::BANNER),
        ("banner_duration_+%", K::SkillDuration, INC, TM::BANNER),
        ("slam_skill_area_of_effect_+%", K::AreaOfEffect, INC, TM::SLAM),
        ("ancestral_slam_every_other_slam", K::Flag(F::AlternateSlam), FLAG, TM::SLAM),
        ("double_ancestral_boost_effect", K::Flag(F::DoubleAncestral), FLAG, TM::NONE),
        ("strikes_are_ancestrally_boosted", K::Flag(F::AncestralReady), FLAG, TM::ATTACK),
        ("parry_area_of_effect_+%", K::AreaOfEffect, INC, TM::NONE),
        ("parry_skill_effect_duration_+%", K::SkillDuration, INC, TM::NONE),
        ("keystone_giants_blood", K::Flag(F::GiantsBlood), FLAG, TM::NONE),
        ("slam_aftershock_chance_%", K::AftershockChance, PERCENT, TM::SLAM),
        ("offering_life_+%", K::Life, INC, TM::OFFERING),
        ("spell_skill_projectile_speed_+%", K::ProjectileSpeed, INC, TM::SPELL),
        ("damage_+%_while_shapeshifted", K::Damage, INC, TM::SHAPESHIFT),
        ("skill_speed_+%_while_shapeshifted", K::Speed, INC, TM::SHAPESHIFT),
        ("elemental_damage_+%_while_shapeshifted", K::Damage, INC, TM::SHAPESHIFT | TM::ELEM),
        ("physical_damage_+%_while_shapeshifted", K::Damage, INC, TM::SHAPESHIFT | TM::PHYS),
        ("penetrate_elemental_resistance_%_while_shapeshifted", K::Penetration, PERCENT, TM::SHAPESHIFT | TM::ELEM),
        // Ailments, buildup, stun, and debuffs (Family 2b)
        ("hit_damage_stun_multiplier_+%", K::StunBuildup, INC, TM::NONE),
        ("hit_damage_immobilisation_multiplier_+%", K::StunBuildup, INC, TM::NONE),
        ("hit_damage_pin_multiplier_+%", K::Unmodeled, INC, TM::NONE),
        ("hit_damage_electrocute_multiplier_+%", K::Unmodeled, INC, TM::SHOCK),
        ("chill_effect_+%", K::AilmentEffect, INC, TM::CHILL),
        ("chill_duration_+%", K::AilmentDuration, INC, TM::CHILL),
        ("shock_duration_+%", K::AilmentDuration, INC, TM::SHOCK),
        ("freeze_duration_+%", K::AilmentDuration, INC, TM::FREEZE),
        ("faster_bleed_%", K::AilmentFaster, INC, TM::BLEED),
        ("base_chance_to_inflict_bleeding_%", K::AilmentChance, PERCENT, TM::BLEED),
        ("projectile_ailment_chance_+%", K::AilmentChance, INC, TM::PROJECTILE | TM::AILMENT),
        ("impale_magnitude_+%", K::Unmodeled, INC, TM::PHYS),
        ("blind_effect_+%", K::BlindEffect, INC, TM::BLIND),
        ("blind_duration_+%", K::BuffDuration, INC, TM::BLIND),
        ("abyssal_wasting_effect_+%", K::BuffEffect, INC, TM::WASTING),
        ("base_debuff_slow_magnitude_+%", K::SlowPotency, INC, TM::NONE),
        // Defences, thresholds, deflection, block, recovery, flasks, reservation, costs (Family 3)
        ("freeze_threshold_+%", K::FreezeThreshold, INC, TM::FREEZE),
        ("base_stun_recovery_+%", K::StunRecovery, INC, TM::NONE),
        ("deflection_rating_+%", K::DeflectionFromEvasion, INC, TM::NONE),
        ("additional_maximum_block_%", K::MaxBlock, (M::Cap, U::PercentPoints), TM::NONE),
        ("shield_evasion_rating_+%", K::SlotEvasionPct, PERCENT, TM::SHIELD),
        ("maximum_energy_shield_from_body_armour_+%", K::SlotEsPct, PERCENT, TM::BODY_ARMOUR),
        ("chill_effectiveness_on_self_+%", K::SelfAilmentEffect, INC, TM::CHILL),
        ("ignite_effect_on_self_+%", K::SelfAilmentEffect, INC, TM::IGNITE),
        ("shocked_effect_on_self_+%", K::SelfAilmentEffect, INC, TM::SHOCK),
        ("self_elemental_status_duration_-%", K::SelfAilmentDuration, (M::Inc, U::NegatedPercent), TM::ELEM),
        ("physical_damage_taken_recouped_as_life_%", K::LifeRecoup, PERCENT, TM::PHYS),
        ("physical_damage_prevented_recouped_as_life_%", K::LifeRecoup, PERCENT, TM::PHYS),
        ("recoup_%_elemental_damage_as_energy_shield", K::LifeRecoup, PERCENT, TM::ES | TM::ELEM),
        ("recoup_speed_+%", K::LifeRecoup, INC, TM::NONE),
        ("base_mana_leech_amount_+%", K::LifeLeechAmount, INC, TM::MANA),
        ("recover_%_maximum_life_over_10_seconds_on_reaching_low_life_once_per_30_seconds", K::LowLifeRecovery, PERCENT,TM::NONE),
        ("life_reserved_by_stat_only_for_midnight_bargain_and_infernalist_%", K::LifeReservedPct, PERCENT, TM::NONE),
        ("life_recovery_rate_+%", K::RecoveryRate, INC, TM::LIFE),
        ("mana_recovery_rate_+%", K::RecoveryRate, INC, TM::MANA),
        ("energy_shield_gained_on_block", K::BlockRecovery, FLAT, TM::ES),
        ("flask_recovery_amount_%_to_recover_instantly", K::FlaskInstantPct, PERCENT, TM::FLASK),
        ("base_spirit_reservation_efficiency_+%", K::ReservationEfficiency, INC, TM::NONE),
        ("reservation_efficiency_+%_of_herald_skills", K::ReservationEfficiency, INC, TM::NONE),
        ("reservation_efficiency_+%_of_meta_skills", K::ReservationEfficiency, INC, TM::TRIGGERED),
        ("reservation_efficiency_+%_of_companion_skills", K::ReservationEfficiency, INC, TM::MINION),
        ("reservation_efficiency_+%_of_aura_skills", K::ReservationEfficiency, INC, TM::AURA),
        ("reservation_efficiency_+%_of_non_minion_skills", K::ReservationEfficiency, INC, TM::NONE),
        ("gain_arcane_surge_for_8_seconds_after_spending_100%_of_maximum_mana", K::UseThreshold, PERCENT, TM::MANA),
        ("base_skill_cost_efficiency_+%", K::CostEfficiency, INC, TM::NONE),
        ("base_attack_skill_cost_efficiency_+%", K::CostEfficiency, INC, TM::ATTACK),
        ("base_life_cost_efficiency_+%", K::CostEfficiency, INC, TM::LIFE),
        ("base_mana_cost_-%", K::Cost, (M::Inc, U::NegatedPercent), TM::MANA),
        ("base_life_cost_+%", K::Cost, INC, TM::LIFE),
        ("base_skill_cost_life_instead_of_mana_%", K::ManaCostToLife, PERCENT, TM::NONE),
        ("spells_cost_life_instead_of_mana_%", K::ManaCostToLife, PERCENT, TM::SPELL),
        ("base_skill_gain_life_cost_%_of_mana_cost", K::ExtraCost, PERCENT, TM::LIFE),
        ("base_skill_ward_cost_as_%_of_life_and_mana_cost", K::ExtraCost, PERCENT, TM::WARD),
        ("skill_cost_base_life_equal_to_base_mana", K::Flag(F::MatchManaCostWithLife), FLAG, TM::NONE),
        ("skills_deal_you_x%_of_mana_cost_as_physical_damage", K::SelfHitFromManaCost, PERCENT, TM::NONE),
        ("infusion_duration_+%", K::InfusionDuration, INC, TM::NONE),
        ("rage_decay_speed_+%", K::Unmodeled, INC, TM::NONE),
        ("energy_generated_+%", K::MetaEnergyGen, INC, TM::TRIGGERED),
        ("active_skill_energy_generated_+%_final", K::MetaEnergyGen, MORE, TM::TRIGGERED),
        ("remnant_effect_+%", K::RemnantEffect, INC, TM::NONE),
        ("remnants_you_create_reappear_X_ms_after_being_collected", K::RemnantReappearTime, MILLISECONDS, TM::NONE),
        ("glory_generation_+%_for_banners", K::GloryGen, INC, TM::BANNER),
        ("surpassing_chance_%_to_create_an_additional_fissure", K::FissureChance, PERCENT, TM::NONE),
        ("surpassing_chance_%_for_fissures_to_branch", K::FissureChance, PERCENT, TM::NONE),
        ("chance_%_to_create_additional_remnant", K::AdditionalRemnantChance, PERCENT, TM::NONE),
        ("parried_magnitude_+%", K::ParryEffect, INC, TM::NONE),
        ("base_gain_x_rage_on_hit", K::RageOnHit, FLAT, TM::NONE),
        ("gain_max_rage_on_rage_gain_from_hit_%_chance", K::MaxRageOnGain, PERCENT, TM::NONE),
        ("maim_on_hit_%", K::OnHitChance, PERCENT, TM::ATTACK | TM::MAIM),
        ("area_skill_knockback_chance_%", K::OnHitChance, PERCENT, TM::AREA | TM::KNOCKBACK),
        ("knockback_distance_+%", K::KnockbackDistance, INC, TM::NONE),
        ("restore_life_and_mana_on_warcry_%", K::WarcryRecoveryPct, PERCENT, TM::WARCRY),
        ("chance_to_not_consume_infusion_%", K::InfusionRetention, PERCENT, TM::NONE),
        ("chance_%_for_extra_infusion_on_infused_remnant_pickup", K::ExtraInfusionChance, PERCENT, TM::NONE),
        ("armour_break_taken_+%", K::ArmourBreakAmount, INC, TM::NONE),
        ("armour_break_+%_on_critical_strikes", K::ArmourBreakAmount, INC, TM::NONE),
        ("non_damaging_ailment_effect_+%_on_self", K::SelfAilmentEffect, INC, TM::NON_DAMAGING_AILMENT),
        ("exposure_you_inflict_lowers_affected_resistance_by_extra_%", K::ExposureEffect, PERCENT, TM::NONE),
        ("damage_+%_with_invocated_spells", K::Damage, INC, TM::SPELL | TM::TRIGGERED),
        ("base_mana_cost_efficiency_+%_of_command_skills", K::CostEfficiency, INC, TM::MANA | TM::COMMAND),
        ("physical_hit_and_dot_damage_%_taken_as_fire", K::PhysTakenAs, PERCENT, TM::FIRE),
        ("physical_hit_and_dot_damage_%_taken_as_cold", K::PhysTakenAs, PERCENT, TM::COLD),
        ("physical_hit_and_dot_damage_%_taken_as_lightning", K::PhysTakenAs, PERCENT, TM::LIGHTNING),
        ("physical_hit_and_dot_damage_%_taken_as_chaos", K::PhysTakenAs, PERCENT, TM::CHAOS),
        ("all_damage_taken_%_as_fire_damage", K::PhysTakenAs, PERCENT, TM::FIRE),
        ("maximum_life_%_to_convert_to_twice_as_much_armour_per_1%_chaos_resistance", K::LifeToArmourPerChaosRes, PERCENT, TM::NONE),
        ("shade_maximum_life_+%", K::Life, INC, TM::MINION),
        ("shade_duration_+%", K::SkillDuration, INC, TM::MINION),
        ("warcries_have_minimum_10_power", K::WarcryPower, FLAT, TM::WARCRY),
        ("withered_effect_on_self_+%", K::SelfAilmentEffect, INC, TM::WITHER),
        ("wither_inflicted_also_does_fire_hits", K::Flag(F::WitheredHits), FLAG, TM::FIRE),
        ("deal_no_damage_over_time", K::Flag(F::DealNoDot), FLAG, TM::NONE),
        ("base_deal_no_damage_over_time", K::Flag(F::DealNoDot), FLAG, TM::NONE),
        ("archmage_affects_attacks", K::Flag(F::ArchmageAttacks), FLAG, TM::NONE),
        ("ignore_armour_movement_penalties", K::Flag(F::IgnoreArmourMovementPenalties), FLAG, TM::NONE),
        ("buff_time_passed_+%_only_buff_category", K::SkillDuration, INC, TM::NONE),
        ("chance_to_gain_3_additional_exerted_attacks_%", K::ExertedAttacks, INC, TM::WARCRY),
        ("recover_%_maximum_life_when_you_place_a_banner", K::BannerRecoveryPct, PERCENT, TM::BANNER | TM::LIFE),
        ("recover_%_maximum_mana_when_you_place_a_banner", K::BannerRecoveryPct, PERCENT, TM::BANNER | TM::MANA),
        ("remove_all_damaging_ailments_when_you_place_a_banner", K::SelfImmunity, FLAT, TM::NONE),
        // Executed persistent buff stats routed from resolve_active_buffs
        ("scavenged_plating_thorns_minimum_physical_damage", K::Thorns, FLAT, TM::THORNS),
        ("scavenged_plating_thorns_maximum_physical_damage", K::Thorns, FLAT, TM::THORNS),
        ("skill_overwhelming_pressure_aura_enemy_ailment_threshold_+%_final", K::AilmentEffect, INC, TM::AILMENT),
        ("skill_overwhelming_pressure_aura_enemy_stun_threshold_+%_final", K::StunBuildup, INC, TM::NONE),
        ("skill_base_rage_effect_+%_to_apply", K::BuffEffect, INC, TM::RAGE),
        ("ceaseless_rage_base_rage_regeneration_per_minute", K::RageRegen, PER_MINUTE, TM::NONE),
        ("skill_base_life_loss_%_per_minute_per_rage_while_not_losing_rage_to_apply", K::RageLifeDegenPct, PER_MINUTE, TM::NONE),
        ("skill_igneous_shield_grants_block_chance_+%", K::BlockChance, INC, TM::NONE),
        ("herald_of_blood_bleeding_effect_granted_+%", K::AilmentEffect, INC, TM::BLEED),
        ("skill_grants_%_of_physical_hit_damage_you_deal_causes_additional_blood_loss", K::AilmentEffect, INC, TM::BLEED),
        ("skill_grants_leech_%_blood_loss_of_target_on_kill", K::LifeLeechAmount, INC, TM::LIFE),
        ("skill_grants_leech_life_equal_to_%_blood_loss_consumed", K::LifeLeechAmount, INC, TM::LIFE),
        ("skill_mana_degeneration_per_minute", K::ManaDegenPct, PER_MINUTE, TM::NONE),
        ("base_spell_critical_strike_chance_override_permyriad", K::BaseCritChance, (M::Override, U::Permyriad), TM::SPELL),
        ("body_armour_grants_x_maximum_life_+%", K::Life, INC, TM::NONE),
        ("body_armour_grants_spirit_+%", K::Spirit, INC, TM::NONE),
        ("body_armour_grants_x_physical_damage_taken_%_as_fire", K::PhysTakenAs, PERCENT, TM::FIRE),
        ("cold_hit_and_dot_damage_%_taken_as_fire", K::PhysTakenAs, PERCENT, TM::FIRE),
        ("lightning_hit_and_dot_damage_%_taken_as_fire", K::PhysTakenAs, PERCENT, TM::FIRE),
        ("tactician_spirit_reservation_+%_final_for_permanent_buffs", K::ReservationEfficiency, MORE, TM::NONE),
        ("deadeye_movement_speed_penalty_+%_final_while_performing_action", K::MovementPenalty, MORE, TM::NONE),
        ("movement_speed_penalty_+%_while_raising_shield", K::MovementPenalty, INC, TM::ACTIVE_BLOCK),
        ("marked_enemy_accuracy_rating_+%", K::Evasion, (M::Inc, U::NegatedPercent), TM::MARK),
        ("defend_with_%_of_armour_against_critical_hits", K::CritDamageReduction, PERCENT, TM::NONE),
        ("attacks_chance_to_maim_on_hit_%", K::OnHitChance, PERCENT, TM::ATTACK | TM::MAIM),
        ("skill_time_of_need_gain_x_life", K::LifeRegen, FLAT, TM::NONE),
        ("mana_remnants_mana_gain_per_globe", K::ManaRemnantGain, FLAT, TM::MANA),
        ("hits_ignore_enemy_monster_physical_damage_reduction_%_chance", K::IgnorePhysDrChance, PERCENT, TM::PHYS),
        ("elemental_damage_reduction_%_from_evasion_rating", K::ChaosDrFromEvasion, PERCENT, TM::ELEM),
        ("chronomancer_damage_taken_+%_final", K::DamageTaken, MORE, TM::NONE),
        ("physical_attack_damage_taken_+", K::DamageTaken, FLAT, TM::PHYS),
        ("local_spirit", K::Spirit, FLAT, TM::NONE),
        ("base_cannot_be_chilled_or_frozen", K::SelfImmunity, FLAT, TM::CHILL | TM::FREEZE),
        ("immune_to_poison", K::SelfImmunity, FLAT, TM::POISON),
        ("body_armour_grants_unaffected_by_damaging_ailments", K::SelfImmunity, FLAT, TM::DAMAGING_AILMENT),
        ("body_armour_grants_x_base_fire_damage_resistance_%", K::Resist, PERCENT, TM::FIRE),
        ("body_armour_grants_x_base_self_critical_strike_multiplier_-%", K::CritDamageReduction, PERCENT, TM::NONE),
        ("skill_alchemists_boon_generate_x_charges_for_any_flask_per_minute", K::ChargesPerMinute, FLAT, TM::FLASK),
        ("energy_shield_from_helmet_+%", K::SlotEsPct, PERCENT, TM::HELMET),
        ("elemental_damage_taken_%_recouped_as_life", K::LifeRecoup, PERCENT, TM::NONE),
        ("number_of_additional_chains_for_spell_projectiles", K::ProjectileChains, FLAT, TM::SPELL),
        ("additional_critical_strike_chance_permyriad_with_herald_skills", K::BaseCritChance, PERMYRIAD, TM::HERALD),
        ("armour_break_damage_%_dealt_as_armour_break", K::ArmourBreakAmount, INC, TM::NONE),
        ("armour_break_physical_damage_%_dealt_as_armour_break", K::ArmourBreakAmount, INC, TM::PHYS),
        ("local_apply_X_armour_break_on_hit", K::ArmourBreakAmount, FLAT, TM::NONE),
        ("base_mana_cost_efficiency_+%_of_channelling_skills", K::CostEfficiency, INC, TM::MANA | TM::CHANNEL),
        ("base_thorns_critical_strike_chance", K::BaseCritChance, PERCENT, TM::THORNS),
        ("base_thorns_critical_strike_multiplier_+", K::CritMult, PERCENT, TM::THORNS),
        ("hinder_duration_+%", K::BuffDuration, INC, TM::HINDER),
        ("spells_chance_to_hinder_on_hit_%", K::OnHitChance, PERCENT, TM::SPELL | TM::HINDER),
        ("maximum_block_chance_override", K::MaxBlock, (M::Override, U::PercentPoints), TM::NONE),
        ("base_block_chance_luck", K::BlockChanceLuck, FLAT, TM::NONE),
        ("elemental_penetration_can_go_down_to_override", K::Flag(F::ElemPenBelowZero), FLAG, TM::ELEM),
        ("chance_for_extra_damage_roll_%", K::ExtraDamageRollChance, PERCENT, TM::NONE),
        ("chance_for_extra_damage_roll_with_lightning_damage_%", K::ExtraDamageRollChance, PERCENT, TM::LIGHTNING),
    ])?;
    #[rustfmt::skip]
    reg_all(reg, T::Minion, &[
        ("companion_damage_+%", K::Damage, INC, TM::COMPANION),
        ("companion_attack_speed_+%", K::Speed, INC, TM::COMPANION | TM::ATTACK),
        ("companion_maximum_life_+%", K::Life, INC, TM::COMPANION),
        ("companion_movement_speed_%", K::Speed, INC, TM::COMPANION | TM::MOVE),
        ("companion_elemental_resistance_%", K::Resist, PERCENT, TM::COMPANION | TM::ELEM),
        ("companion_area_of_effect_+%", K::AreaOfEffect, INC, TM::COMPANION),
        ("companion_chaos_resistance_%", K::Resist, PERCENT, TM::COMPANION | TM::CHAOS),
        ("minion_attack_speed_+%", K::Speed, INC, TM::MINION | TM::ATTACK),
        ("minion_command_skill_cooldown_speed_+%", K::CooldownRecovery, INC, TM::MINION),
        ("minion_chaos_resistance_%", K::Resist, PERCENT, TM::MINION | TM::CHAOS),
        ("minion_fire_damage_resistance_%", K::Resist, PERCENT, TM::MINION | TM::FIRE),
        ("minion_additional_physical_damage_reduction_%", K::PhysDamageReduction, PERCENT, TM::MINION),
        ("active_skill_minion_damage_+%_final", K::Damage, MORE, TM::MINION),
        ("active_skill_hidden_minion_damage_+%_final", K::Damage, MORE, TM::MINION),
        ("active_skill_minion_life_+%_final", K::Life, MORE, TM::MINION),
        ("active_skill_minion_movement_velocity_+%_final", K::Speed, MORE, TM::MINION | TM::MOVE),
    ])?;

    #[rustfmt::skip]
    let flags = [
        ("has_alternating_damage_taken_+%_final", F::RunicInflux),
        ("companion_damage_increases_and_reductions_also_affects_you", F::CompanionDamageToPlayer),
        ("additive_modifiers_to_mana_regeneration_also_apply_to_energy_shield_recharge_rate", F::ManaRegenToEsRecharge),
        ("keystone_chaos_inoculation", F::ChaosInoculation),
        ("keystone_eldritch_battery", F::EldritchBattery),
        ("keystone_iron_reflexes", F::IronReflexes),
        ("keystone_blood_magic", F::BloodMagic),
        ("keystone_mana_shield", F::MindOverMatter),
        ("keystone_unwavering_stance", F::UnwaveringStance),
        ("keystone_zealots_oath", F::ZealotsOath),
        ("keystone_hex_master", F::HexMaster),
        ("keystone_avatar_of_fire", F::AvatarOfFire),
        ("chaos_damage_resistance_is_doubled", F::ChaosResistDoubled),
        ("arrow_speed_additive_modifiers_also_apply_to_bow_damage", F::ArrowSpeedToBowDamage),
        ("no_inherent_mana_regeneration", F::NoInherentManaRegen),
        ("spirit_does_not_exist", F::SpiritDoesNotExist),
        ("base_should_have_arcane_surge_from_stat", F::GrantArcaneSurge),
        ("arcane_surge_mana_regen_modifier_on_you_applies_to_life_regen_instead", F::ArcaneSurgeToLifeRegen),
        ("keystone_add_mana_to_thresholds_instead_of_energy_shield", F::IndomitableWill),
        ("fully_broken_armour_and_sundered_armour_you_inflict_applies_to_all_damage", F::BrokenArmourAppliesToAll),
        ("chaos_damage_can_shock", F::ChaosCanShock),
        ("body_armour_grants_base_armour_applies_to_chaos_damage", F::ArmourAppliesToChaos),
        ("lightning_resistance_does_not_apply_to_lighting_damage", F::NoLightningResForLightning),
        ("crits_have_culling_strike", F::CritCullingStrike),
        ("you_count_as_full_mana_while_on_low_mana", F::FullManaOnLowMana),
        ("abyssal_wasting_on_hit", F::WastingOnHit),
        ("collect_all_remnants_in_presence_when_losing_stealth", F::CollectOnStealthBreak),
    ];
    for (id, flag) in flags {
        reg.register_single(id, vec![mflag(T::Player, flag, TM::NONE, vec![])])?;
    }
    register_conditions(reg)?;
    // Current default Surge duration is eight seconds, including the old minion-death ID.
    let surge = |event| {
        mflag(
            T::Player,
            F::GrantArcaneSurge,
            TM::NONE,
            vec![Tag::Cond(C::Within(event, 8), false)],
        )
    };
    reg.register_input(
        "gain_arcane_surge_on_mana_flask_use",
        V::SecondsSinceManaFlaskUse,
        surge(V::SecondsSinceManaFlaskUse),
    )?;
    reg.register_single(
        "gain_arcane_surge_for_4_seconds_on_minion_death",
        vec![surge(V::SecondsSinceMinionDeath)],
    )?;
    register_scaling(reg)?;
    register_groups(reg)?;
    register_grants(reg)
}

fn register_conditions(reg: &mut BindingRegistry) -> Result<(), String> {
    #[rustfmt::skip]
    let rows = [
        ("mana_regeneration_rate_+%_if_enemy_shocked_recently", K::ManaRegen, INC, TM::NONE, C::ShockedEnemyRecently),
        ("elemental_damage_+%_if_enemy_chilled_recently", K::Damage, INC, TM::ELEM, C::ChilledEnemyRecently),
        ("elemental_damage_+%_if_enemy_ignited_recently", K::Damage, INC, TM::ELEM, C::IgnitedEnemyRecently),
        ("elemental_damage_+%_if_enemy_shocked_recently", K::Damage, INC, TM::ELEM, C::ShockedEnemyRecently),
        ("empowered_attack_damage_+%", K::Damage, INC, TM::ATTACK, C::EmpoweredAttack),
        ("damage_+%_to_rare_and_unique_enemies", K::Damage, INC, TM::NONE, C::EnemyRareOrUnique),
        ("attack_damage_+%_vs_rare_or_unique_enemy", K::Damage, INC, TM::ATTACK, C::EnemyRareOrUnique),
        ("ascendancy_assassin_damage_vs_rare_and_unique_enemies_+%_final", K::Damage, MORE, TM::NONE, C::EnemyRareOrUnique),
        ("damage_+%_vs_dazed_enemies", K::Damage, INC, TM::NONE, C::EnemyDazed),
        ("attack_speed_while_dual_wielding_+%", K::Speed, INC, TM::ATTACK, C::DualWielding),
        ("accuracy_rating_while_dual_wielding_+%", K::Accuracy, INC, TM::ATTACK, C::DualWielding),
        ("damage_vs_enemies_on_low_life_+%", K::Damage, INC, TM::NONE, C::EnemyLowLife),
        ("attack_damage_+%_vs_maimed_enemies", K::Damage, INC, TM::ATTACK, C::EnemyMaimed),
        ("knockback_chance_%_against_bleeding_enemies_with_hits", K::OnHitChance, PERCENT, TM::KNOCKBACK, C::EnemyBleeding),
        ("maim_bleeding_enemies_on_hit_%", K::OnHitChance, PERCENT, TM::ATTACK | TM::MAIM, C::EnemyBleeding),
        ("active_skill_knockback_distance_+%_final_while_dual_wielding", K::KnockbackDistance, MORE, TM::ATTACK, C::DualWielding),
        ("attack_damage_vs_bleeding_enemies_+%", K::Damage, INC, TM::ATTACK, C::EnemyBleeding),
        ("enemies_in_presence_lightning_resist_equal_to_yours", K::Flag(F::EnemyLightningResEqualsYours), FLAG, TM::LIGHTNING, C::EnemyInPresence),
        ("enemies_in_presence_have_no_chaos_resistance", K::Flag(F::IgnoreEnemyRes), FLAG, TM::CHAOS, C::EnemyInPresence),
        ("enemies_in_presence_are_blinded", K::Flag(F::BlindOnHit), FLAG, TM::NONE, C::EnemyInPresence),
        ("enemies_in_presence_are_blinded_by_the_wendigo", K::Flag(F::BlindOnHit), FLAG, TM::NONE, C::EnemyInPresence),
        ("enemies_in_presence_are_intimidated", K::Flag(F::Intimidate), FLAG, TM::NONE, C::EnemyInPresence),
        ("enemies_in_presence_have_no_elemental_resistances", K::Flag(F::IgnoreEnemyRes), FLAG, TM::ELEM, C::EnemyInPresence),
        ("enemies_in_presence_have_exposure", K::Flag(F::NearbyExposure), FLAG, TM::NONE, C::EnemyInPresence),
        ("enemies_in_presence_count_as_low_life", K::Flag(F::EnemyCountsAsLowLife), FLAG, TM::NONE, C::EnemyInPresence),
        ("enemies_in_presence_life_regeneration_+%", K::EnemyLifeRegen, INC, TM::NONE, C::EnemyInPresence),
        ("enemies_you_blind_have_critical_strike_chance_+%", K::EnemyCritChance, INC, TM::NONE, C::EnemyBlinded),
        ("abyssal_wasting_also_blinds", K::Flag(F::BlindOnHit), FLAG, TM::NONE, C::EnemyWasting),
        ("abyssal_wasting_also_hinders", K::Flag(F::EnemyHindered), FLAG, TM::NONE, C::EnemyWasting),
        ("abyssal_wasting_also_prevents_enemies_from_applying_elemental_ailments", K::Flag(F::EnemyCannotInflictElementalAilments), FLAG, TM::NONE, C::EnemyWasting),
        ("recover_%_maximum_life_on_killing_poisoned_enemy", K::LifeOnKillPct, PERCENT, TM::LIFE, C::EnemyPoisoned),
        ("recover_X_mana_on_killing_blows_which_are_critical_hits", K::ManaOnKillFlat, FLAT, TM::MANA, C::CriticalKill),
        ("spell_damage_+%_while_you_have_arcane_surge", K::Damage, INC, TM::SPELL, C::ArcaneSurge),
        ("projectile_damage_+%_if_youve_dealt_melee_hit_recently", K::Damage, INC, TM::PROJECTILE, C::MeleeHitRecently),
        ("stun_threshold_+%_when_on_full_life", K::StunThreshold, INC, TM::NONE, C::OnFullLife),
        ("skill_base_ghost_dance_grants_%_evasion_as_es_regeneration_per_minute_if_have_lost_ghost_dance_shroud_recently", K::EsRegenFromEvasion, PER_MINUTE, TM::ES, C::LostGhostShroudRecently),
        ("evasion_+%_if_hit_recently", K::Evasion, INC, TM::NONE, C::BeenHitRecently),
        ("armour_+%_if_have_been_hit_recently", K::Armour, INC, TM::NONE, C::BeenHitRecently),
        ("life_recovery_+%_from_flasks_while_on_low_life", K::FlaskRecovery, INC, TM::FLASK | TM::LIFE, C::OnLowLife),
        ("attack_speed_+%_if_used_flask_in_past_8_seconds", K::Speed, INC, TM::ATTACK, C::UsedFlaskWithin(8)),
        ("surrounded_area_of_effect_+%", K::AreaOfEffect, INC, TM::NONE, C::WhileSurrounded),
        ("ancestral_boosted_attack_damage_+%", K::Damage, INC, TM::ATTACK, C::AncestrallyBoosted),
        ("ancestral_boosted_area_of_effect_+%", K::AreaOfEffect, INC, TM::ATTACK, C::AncestrallyBoosted),
        ("ancestral_boosted_attack_hit_damage_stun_multiplier_+%", K::StunBuildup, INC, TM::ATTACK, C::AncestrallyBoosted),
        ("boosted_skills_area_of_effect_+%", K::AreaOfEffect, INC, TM::NONE, C::Boosted),
        ("boosted_skills_damage_+%", K::Damage, INC, TM::NONE, C::Boosted),
        ("ambushing_skill_damage_+%", K::Damage, INC, TM::NONE, C::Ambushing),
        ("ambushing_skill_critical_strike_damage_+%", K::CritMult, INC, TM::NONE, C::Ambushing),
        ("base_bleeding_effect_+%_if_used_from_readied", K::AilmentEffect, INC, TM::BLEED, C::UsedFromReadied),
        ("base_leech_amount_+%_if_used_from_readied", K::LifeLeechAmount, INC, TM::NONE, C::UsedFromReadied),
        ("sword_skills_used_from_readied_stance_gain_additional_echoing_strike_chance_%", K::EchoChance, PERCENT, TM::SWORD, C::UsedFromReadied),
        ("damage_+%_against_enemies_with_fully_broken_armour", K::Damage, INC, TM::NONE, C::EnemyArmourBroken),
        ("spell_damage_+%_if_have_consumed_infusion_recently", K::Damage, INC, TM::SPELL, C::ConsumedInfusionRecently),
        ("skill_speed_+%_while_at_maximum_rage", K::Speed, INC, TM::NONE, C::AtMaxRage),
        ("movement_velocity_+%_when_on_low_life", K::MovementSpeed, INC, TM::NONE, C::OnLowLife),
        ("projectile_damage_+%_vs_enemies_within_2m_distance", K::Damage, INC, TM::PROJECTILE, C::EnemyCloseRange),
        ("critical_hit_damage_bonus_+%_vs_enemies_within_2m_distance", K::CritMult, PERCENT, TM::PROJECTILE, C::EnemyCloseRange),
        ("elemental_damage_with_attack_skills_+%_if_used_flask_in_past_8_seconds", K::Damage, INC, TM::ATTACK | TM::ELEM, C::UsedFlaskWithin(8)),
        ("attack_speed_+%_if_rare_or_unique_enemy_nearby", K::Speed, INC, TM::ATTACK, C::EnemyRareOrUnique),
        ("boosted_skills_%_chance_to_intimidate_on_hit", K::IntimidateChance, PERCENT, TM::NONE, C::Boosted),
        ("effect_of_initimidate_applied_by_boosted_skills_+%", K::IntimidateEffect, INC, TM::NONE, C::Boosted),
        ("movement_speed_penalty_+%_final_while_performing_action_if_green_support_count_highest", K::MovementPenalty, MORE, TM::NONE, C::MajorityGreenSupports),
        ("armour_+%_if_hit_enemy_with_melee_attack_recently", K::Armour, INC, TM::NONE, C::MeleeHitEnemyRecently),
        ("damage_+%_while_life_leeching", K::Damage, INC, TM::NONE, C::WhileLeeching),
        ("stone_skin_grants_attack_damage_+%_final_you_use_yourself", K::Damage, MORE, TM::ATTACK, C::HasStoneSkin),
        ("stone_skin_grants_damage_taken_+%_final", K::DamageTaken, MORE, TM::NONE, C::HasStoneSkin),
        ("stone_skin_grants_stun_threshold_+%_final", K::StunThreshold, MORE, TM::NONE, C::HasStoneSkin),
        ("defend_with_%_armour_while_on_low_life", K::ArmourDefendPct, (M::Override, U::PercentPoints), TM::NONE, C::OnLowLife),
        ("passive_tree_mace_damage_+%_final_vs_heavy_stunned_enemies", K::Damage, MORE, TM::MACE, C::EnemyHeavyStunned),
        ("life_flask_recovery_amount_%_to_recover_instantly_while_on_low_life", K::FlaskInstantPct, PERCENT, TM::FLASK | TM::LIFE, C::OnLowLife),
        ("immune_to_shock_while_archon", K::SelfImmunity, FLAT, TM::SHOCK, C::ArchonActive),
        ("immune_to_freeze_chill_while_archon", K::SelfImmunity, FLAT, TM::CHILL | TM::FREEZE, C::ArchonActive),
        ("immune_to_ignite_while_archon", K::SelfImmunity, FLAT, TM::IGNITE, C::ArchonActive),
        ("immune_to_bleeding_while_archon", K::SelfImmunity, FLAT, TM::BLEED, C::ArchonActive),
        ("energy_shield_recharge_rate_+%_while_affected_by_archon", K::EsRechargeRate, INC, TM::NONE, C::ArchonActive),
        ("energy_shield_delay_-%_while_affected_by_archon", K::EsRechargeDelay, (M::Inc, U::NegatedPercent), TM::NONE, C::ArchonActive),
        ("gain_X_guard_on_stun", K::GuardPool, FLAT, TM::NONE, C::StunnedEnemyRecently),
        ("gain_X_guard_on_heavy_stun", K::GuardPool, FLAT, TM::NONE, C::HeavyStunnedEnemyRecently),
        ("x%_of_armour_applies_to_elemental_damage_while_shapeshifted", K::ArmourAppliesToElem, PERCENT, TM::ELEM, C::Shapeshifted),
        ("maximum_rage_+_while_shapeshifted", K::MaxRage, FLAT, TM::NONE, C::Shapeshifted),
        ("damage_while_dual_wielding_+%", K::Damage, INC, TM::NONE, C::DualWielding),
        ("melee_damage_+%_at_close_range", K::Damage, INC, TM::MELEE, C::EnemyCloseRange),
        ("knight_damage_+%_final_when_there_is_exactly_one_rare_or_unique_enemy_in_your_presence", K::Damage, MORE, TM::NONE, C::EnemyRareOrUnique),
        ("knight_damage_taken_+%_final_while_surrounded", K::DamageTaken, MORE, TM::NONE, C::WhileSurrounded),
        ("skill_cost_+%_final_if_blue_support_count_highest", K::Cost, MORE, TM::NONE, C::MajorityBlueSupports),
        ("evasion_rating_+_when_on_low_life", K::Evasion, FLAT, TM::NONE, C::OnLowLife),
        ("ailment_chance_+%_vs_rare_or_unique_enemy", K::AilmentChance, INC, TM::AILMENT, C::EnemyRareOrUnique),
        ("while_curse_is_50%_expired_curse_effect_+%", K::BuffEffect, INC, TM::CURSE, C::EnemyCursed),
        ("attack_damage_+%_while_ally_in_presence", K::Damage, INC, TM::ATTACK, C::HasAllyInPresence),
        ("damage_+%_while_in_presence_of_companion", K::Damage, INC, TM::NONE, C::CompanionInPresence),
        ("life_recovery_rate_while_in_presence_of_companion_+%", K::RecoveryRate, INC, TM::LIFE, C::CompanionInPresence),
    ];
    for (id, key, (mode, unit), req, cond) in rows {
        reg.register_single(id, vec![mc(T::Player, key, mode, unit, req, cond)])?;
    }

    reg.register_single(
        "keystone_withering_disintegration",
        vec![
            mflag(T::Player, F::WitheredHits, TM::CHAOS, vec![]),
            mflag(T::Player, F::DealNoDot, TM::NONE, vec![]),
        ],
    )?;
    reg.register_single(
        "withered_enemies_deal_+%_damage",
        vec![mt(
            T::Enemy,
            K::Damage,
            M::Inc,
            U::PercentPoints,
            TM::NONE,
            vec![Tag::per_var(V::WitheredStacks, 1.)],
        )],
    )?;
    reg.register_single(
        "enemies_damage_taken_+%_while_cursed",
        vec![mc(
            T::Enemy,
            K::EnemyDamageTaken,
            M::Inc,
            U::PercentPoints,
            TM::NONE,
            C::EnemyCursed,
        )],
    )?;
    reg.register_single(
        "enemies_in_presence_have_fire_resistance_%",
        vec![mc(
            T::Enemy,
            K::EnemyResist,
            M::Base,
            U::PercentPoints,
            TM::FIRE,
            C::EnemyInPresence,
        )],
    )?;

    Ok(())
}

fn per(stat: SR, div: f64) -> Tag {
    Tag::PerStat {
        stat,
        div,
        cap: None,
    }
}

fn positive(var: V) -> Tag {
    Tag::VarThresh {
        var,
        op: CmpOp::Gt,
        val: 0.0,
    }
}

fn register_scaling(reg: &mut BindingRegistry) -> Result<(), String> {
    reg.register_input(
        "life_recovery_rate_+%_per_5%_missing_life",
        V::MissingLifePct,
        mt(
            T::Player,
            K::RecoveryRate,
            M::Inc,
            U::PercentPoints,
            TM::LIFE,
            vec![Tag::PerVar {
                var: V::MissingLifePct,
                div: 5.,
                cap: None,
            }],
        ),
    )?;
    reg.register_input(
        "missing_life_%_gained_as_life_before_hit",
        V::MissingLifePct,
        m(
            T::Player,
            K::MissingLifeRecoveredBeforeHit,
            M::Base,
            U::PercentPoints,
            TM::NONE,
        ),
    )?;

    let percent = |stat| Tag::PercentStat { stat, cap: None };
    let pickup = V::SecondsSinceRemnantPickup;
    for (pool, key, stat) in [
        ("life", K::LifeRegen, SR::MaxLife),
        ("mana", K::ManaRegen, SR::MaxMana),
    ] {
        reg.register_input(
            &format!("recover_%_{pool}_per_minute_while_you_have_picked_up_a_remnant_recently"),
            pickup,
            mt(
                T::Player,
                key,
                M::Base,
                U::PerMinute,
                TM::NONE,
                vec![percent(stat), Tag::Cond(C::Within(pickup, 4), false)],
            ),
        )?;
    }
    #[rustfmt::skip]
    let rows = [
        ("archon_grants_movement_speed_+%", K::MovementSpeed, INC, TM::NONE, Tag::ArchonGrant),
        ("archon_grants_all_elemental_resistance_+%", K::Resist, PERCENT, TM::ELEM, Tag::ArchonGrant),
        ("archon_grants_base_critical_strike_multiplier_+", K::CritMult, PERCENT, TM::NONE, Tag::ArchonGrant),
        ("archon_grants_critical_strike_chance_+%", K::CritChance, INC, TM::NONE, Tag::ArchonGrant),
        ("add_%_maximum_energy_shield_to_stun_threshold", K::StunThreshold, PERCENT, TM::NONE, percent(SR::ThresholdEsPool)),
        ("add_%_maximum_energy_shield_to_ailment_threshold", K::AilmentThreshold, PERCENT, TM::NONE, percent(SR::ThresholdEsPool)),
        ("add_%_maximum_energy_shield_to_freeze_threshold", K::AilmentThreshold, PERCENT, TM::FREEZE, percent(SR::ThresholdEsPool)),
        ("evasion_rating_%_to_gain_as_armour", K::Armour, PERCENT, TM::NONE, percent(SR::Evasion)),
        ("attack_maximum_added_lightning_damage_%_of_maximum_mana", K::DamageMax, PERCENT, TM::ATTACK | TM::LIGHTNING, percent(SR::MaxMana)),
        ("damage_+%_with_shield_skills_per_2%_attack_block", K::Damage, INC, TM::SHIELD_SKILL, per(SR::BlockChance, 2.0)),
        ("gain_X_max_life_per_8_armour_on_equipped_helmet", K::Life, FLAT, TM::NONE, per(SR::HelmetArmour, 8.0)),
        ("evasion_rating_+%_while_you_have_energy_shield", K::Evasion, INC, TM::NONE, Tag::StatThresh { stat: SR::CurrentEsPct, op: CmpOp::Gt, val: 0.0 }),
        ("spell_damage_+%_per_100_maximum_mana", K::Damage, INC, TM::SPELL, per(SR::MaxMana, 100.0)),
        ("evasion_rating_+_per_1_helmet_energy_shield", K::Evasion, FLAT, TM::NONE, per(SR::HelmetEs, 1.0)),
        ("maximum_energy_shield_+1_per_x_body_armour_evasion_rating", K::EnergyShield, FLAT, TM::NONE, Tag::InvPerStat { stat: SR::BodyEvasion }),
        ("attack_damage_+%_per_75_armour_or_evasion_on_shield", K::Damage, INC, TM::ATTACK, per(SR::ShieldArmourOrEvasion, 75.0)),
        ("charge_mastery_skill_speed_+%_with_frenzy_charges", K::Speed, INC, TM::NONE, positive(V::FrenzyCharges)),
        ("charge_mastery_crit_chance_+%_with_power_charges", K::CritChance, INC, TM::NONE, positive(V::PowerCharges)),
        ("attack_speed_+%_per_sacrificial_flame", K::Speed, INC, TM::ATTACK, Tag::per_var(V::SacrificialFlames, 1.)),
        ("gain_frenzy_charge_every_x_ms_at_maximum_sacrificial_flame", K::Charge(crate::rules::Charge::Interval), MILLISECONDS, TM::FRENZY, Tag::VarThresh { var: V::SacrificialFlames, op: CmpOp::Ge, val: 3. }),
        ("wind_dancer_evasion_rating_+%_final_per_stage", K::Evasion, MORE, TM::NONE, Tag::per_var(V::WindDancerStacks, 1.0)),
        ("scavenged_plating_armour_+%_final_per_stack", K::Armour, MORE, TM::NONE, Tag::per_var(V::ScavengedPlatingStacks, 1.0)),
        ("trinity_damage_+%_final_to_grant_per_50_resonance", K::Damage, MORE, TM::ELEM, Tag::per_var(V::TrinityResonance, 50.0)),
        ("gain_%_life_from_body_es", K::Life, PERCENT, TM::NONE, percent(SR::BodyEs)),
        ("unique_body_armour_maximum_energy_shield_override_is_%_of_strength", K::EnergyShield, (M::Override, U::PercentPoints), TM::NONE, percent(SR::Strength)),
        ("base_life_regeneration_rate_per_minute_per_10_intelligence", K::LifeRegen, PER_MINUTE, TM::NONE, per(SR::Intelligence, 10.0)),
        ("trinity_skill_speed_+%_while_all_resonance_is_at_least_250_to_grant", K::Speed, INC, TM::NONE, Tag::VarThresh { var: V::TrinityResonance, op: CmpOp::Ge, val: 250.0 }),
        ("armour_+_from_%_strength_requirements_from_boots_gloves_helmets", K::Armour, FLAT, TM::NONE, percent(SR::BootsGlovesHelmetReqStr)),
        ("armour_+_per_1_spirit", K::Armour, FLAT, TM::NONE, per(SR::Spirit, 1.0)),
        ("armour_+_per_1_boots_energy_shield", K::Armour, FLAT, TM::NONE, per(SR::BootsEs, 1.0)),
        ("evasion_rating_+_per_1_armour_on_gloves", K::Evasion, FLAT, TM::NONE, per(SR::GlovesArmour, 1.0)),
        ("base_maximum_life_%_to_gain_as_maximum_ward", K::Ward, FLAT, TM::NONE, percent(SR::MaxLife)),
        ("mana_%_to_gain_as_armour", K::Armour, FLAT, TM::NONE, percent(SR::MaxMana)),
        ("regenerate_mana_equal_to_x%_of_life_per_minute", K::ManaRegen, PER_MINUTE, TM::NONE, percent(SR::MaxLife)),
        ("damage_+%_per_15_strength", K::Damage, INC, TM::NONE, per(SR::Strength, 15.0)),
        ("evasion_+%_per_10_intelligence", K::Evasion, INC, TM::NONE, per(SR::Intelligence, 10.0)),
        ("elemental_resistance_%_per_stackable_unique_jewel", K::Resist, PERCENT, TM::ELEM, Tag::per_var(V::GrandSpectrumCount, 1.0)),
        ("resist_all_elements_%_per_power_charge", K::Resist, PERCENT, TM::ELEM, Tag::per_var(V::PowerCharges, 1.0)),
        ("lich_mana_cost_+%_final_if_you_have_no_energy_shield", K::Cost, MORE, TM::MANA, Tag::StatThresh { stat: SR::CurrentEsPct, op: CmpOp::Le, val: 0.0 }),
        ("defend_with_%_of_armour_while_not_on_low_energy_shield", K::ArmourDefendPct, (M::Override, U::PercentPoints), TM::NONE, Tag::StatThresh { stat: SR::CurrentEsPct, op: CmpOp::Gt, val: 35.0 }),
        ("energy_shield_+_per_8_helmet_armour", K::EnergyShield, FLAT, TM::NONE, per(SR::HelmetArmour, 8.0)),
        ("damage_+%_per_1%_block_chance", K::Damage, INC, TM::NONE, per(SR::BlockChance, 1.0)),
    ];
    for (id, key, (mode, unit), req, tag) in rows {
        reg.register_single(id, vec![mt(T::Player, key, mode, unit, req, vec![tag])])?;
    }
    for (id, key) in [
        ("minion_damage_+%_per_100_max_life", K::Damage),
        (
            "minion_critical_strike_chance_+%_per_100_max_life",
            K::CritChance,
        ),
    ] {
        reg.register_single(
            id,
            vec![mt(
                T::Minion,
                key,
                M::Inc,
                U::PercentPoints,
                TM::MINION,
                vec![per(SR::MinionMaxLife, 100.)],
            )],
        )?;
    }

    #[rustfmt::skip]
    let per_var = [
        ("physical_damage_+%_per_10_rage", K::Damage, TM::PHYS, V::Rage, 10.0, None),
        ("armour_+%_per_rage", K::Armour, TM::NONE, V::Rage, 1.0, None),
        ("fire_damage_+%_per_rage", K::Damage, TM::FIRE, V::Rage, 1.0, None),
        ("energy_shield_recharge_rate_+%_per_5%_missing_energy_shield", K::EsRechargeRate, TM::NONE, V::MissingEnergyShieldPct, 5., None),
        ("arcane_surge_effect_on_self_+%_per_10%_missing_mana", K::BuffEffect, TM::ARCANE_SURGE, V::MissingManaPct, 10., None),
        ("mana_regeneration_rate_+%_per_10%_missing_mana", K::ManaRegen, TM::NONE, V::MissingManaPct, 10.0, None),
        ("damage_+%_per_different_warcry_used_recently", K::Damage, TM::NONE, V::DifferentWarcriesUsedRecently, 1.0, None),
        ("damage_+%_per_warcry_used_recently", K::Damage, TM::NONE, V::WarcriesUsedRecently, 1.0, None),
        ("attack_speed_+%_per_attack_used_recently_up_to_12%", K::Speed, TM::ATTACK, V::AttacksUsedRecently, 1.0, Some(12.0)),
        ("stun_threshold_+%_for_each_time_hit_recently_up_to_100%", K::StunThreshold, TM::NONE, V::EnemyHitsTakenRecently, 1.0, Some(100.0)),
        ("physical_damage_+%_per_blind_enemy_in_your_presence", K::Damage, TM::PHYS, V::BlindedEnemiesInPresence, 1.0, None),
        ("attack_area_of_effect_+%_per_enemy_ignited_last_8_seconds", K::AreaOfEffect, TM::ATTACK, V::EnemiesIgnitedLastEightSeconds, 1.0, Some(40.0)),
        ("skill_effect_duration_+%_per_enemy_frozen_last_8_seconds", K::SkillDuration, TM::NONE, V::EnemiesFrozenLastEightSeconds, 1.0, Some(40.0)),
        ("skills_gain_damage_+%_per_sockted_or_adjacent_red_support_gem", K::Damage, TM::NONE, V::RedSupportsSocketed, 1.0, None),
        ("skills_gain_skill_speed_+%_per_sockted_or_adjacent_green_support_gem", K::Speed, TM::NONE, V::GreenSupportsSocketed, 1.0, None),
        ("skills_gain_critical_strike_chance_+%_per_sockted_or_adjacent_blue_support_gem", K::CritChance, TM::NONE, V::BlueSupportsSocketed, 1.0, None),
        // Despite the native ID, the current client counts blocks in a ten-second window.
        ("movement_speed_+%_for_4_seconds_on_block", K::MovementSpeed, TM::NONE, V::BlocksLastTenSeconds, 1., None),
        ("cast_speed_+%_per_num_unique_spells_cast_in_last_8_seconds", K::Speed, TM::SPELL, V::UniqueSpellsCastRecently, 1.0, None),
        ("damage_+%_per_active_curse_on_self", K::Damage, TM::NONE, V::SelfCurses, 1.0, None),
    ];
    for (id, key, req, var, div, cap) in per_var {
        reg.register_single(
            id,
            vec![mt(
                T::Player,
                key,
                M::Inc,
                U::PercentPoints,
                req,
                vec![Tag::PerVar { var, div, cap }],
            )],
        )?;
    }
    // Both slots must come from the same packet. A lone value or cap stays unsupported.
    for (stat, key, req) in [
        ("attack_speed", K::Speed, TM::ATTACK | TM::SWORD),
        ("area_of_effect", K::AreaOfEffect, TM::SWORD),
    ] {
        let stem = format!("sword_notable_{stat}_+%_per_enemy_killed_recently");
        reg.register_multi(
            vec![format!("{stem}_with_cap"), format!("{stem}_cap")],
            vec![EffectOp::Mod {
                target: T::Player,
                key,
                mode: M::Inc,
                unit: U::PercentPoints,
                req,
                exc: TM::NONE,
                expr: ValueExpr::CappedPerVar {
                    var: V::EnemiesKilledRecently,
                    per_slot: 0,
                    cap_slot: 1,
                },
                tags: vec![],
            }],
        )?;
    }
    for (id, req) in [
        ("damage_+%_vs_enemies_affected_by_status_ailments", TM::NONE),
        ("hit_damage_+%_vs_enemies_affected_by_ailments", TM::NONE),
    ] {
        reg.register_single(
            id,
            vec![mt(
                T::Player,
                K::Damage,
                M::Inc,
                U::PercentPoints,
                req,
                vec![positive(V::EnemyElementalAilments)],
            )],
        )?;
    }
    for (id, key) in [
        ("ascendancy_beidats_gaze_mana_+_per_X_maximum_life", K::Mana),
        (
            "ascendancy_beidats_hand_energy_shield_+_per_X_maximum_life",
            K::EnergyShield,
        ),
        (
            "ascendancy_beidats_will_spirit_+_per_X_maximum_life",
            K::Spirit,
        ),
    ] {
        reg.register_single(
            id,
            vec![mt(
                T::Player,
                key,
                M::Base,
                U::Flat,
                TM::NONE,
                vec![Tag::InvPerStat { stat: SR::MaxLife }],
            )],
        )?;
    }
    #[rustfmt::skip]
    let base_costs = [
        ("attacks_base_mana_cost_+_%_of_maximum_mana", U::PercentPoints, TM::ATTACK | TM::MANA, TM::NONE, SR::MaxMana),
        ("base_life_cost_+_with_non_channelling_spells_%_maximum_life", U::PercentPoints, TM::SPELL | TM::LIFE, TM::CHANNEL, SR::MaxLife),
    ];
    for (id, unit, req, exc, stat) in base_costs {
        reg.register_single(
            id,
            vec![EffectOp::Mod {
                target: T::Player,
                key: K::BaseCost,
                mode: M::Base,
                unit,
                req,
                exc,
                expr: ValueExpr::Slot(0),
                tags: vec![Tag::PercentStat { stat, cap: None }],
            }],
        )?;
    }
    reg.register_single(
        "base_mana_cost_+_with_non_channelling_skills",
        vec![EffectOp::Mod {
            target: T::Player,
            key: K::Cost,
            mode: M::Base,
            unit: U::Flat,
            req: TM::MANA,
            exc: TM::CHANNEL,
            expr: ValueExpr::Slot(0),
            tags: vec![],
        }],
    )?;
    reg.register_single(
        "abyss_mod_spell_damage_+%_final_with_spells_that_cost_life",
        vec![mt(
            T::Player,
            K::Damage,
            M::More,
            U::PercentPoints,
            TM::SPELL,
            vec![Tag::VarThresh {
                var: V::SkillLifeCost,
                op: CmpOp::Gt,
                val: 0.,
            }],
        )],
    )?;

    Ok(())
}

fn register_groups(reg: &mut BindingRegistry) -> Result<(), String> {
    for (a, b, first, second) in [
        ("strength", "dexterity", K::Strength, K::Dexterity),
        ("strength", "intelligence", K::Strength, K::Intelligence),
        ("dexterity", "intelligence", K::Dexterity, K::Intelligence),
    ] {
        reg.register_single(
            format!("{a}_and_{b}_+%"),
            [first, second]
                .map(|key| m(T::Player, key, M::Inc, U::PercentPoints, TM::NONE))
                .into(),
        )?;
        for prefix in ["base", "additional"] {
            reg.register_single(
                format!("{prefix}_{a}_and_{b}"),
                [first, second]
                    .map(|key| m(T::Player, key, M::Base, U::Flat, TM::NONE))
                    .into(),
            )?;
        }
    }

    let attributes = [K::Strength, K::Dexterity, K::Intelligence];
    let defences = [K::Armour, K::Evasion, K::EnergyShield];
    #[rustfmt::skip]
    let groups = [
        ("global_armour_evasion_energy_shield_+%", &defences[..], M::Inc, TM::NONE, None),
        ("hand_wraps_evasion_rating_and_energy_shield_+%_final", &defences[1..], M::More, TM::NONE, None),
        ("all_attributes_+%", &attributes[..], M::Inc, TM::NONE, None),
        ("evasion_and_physical_damage_reduction_rating_+%", &[K::Evasion, K::Armour], M::Inc, TM::NONE, None),
        ("shield_armour_evasion_energy_shield_+%", &[K::SlotArmourPct, K::SlotEvasionPct, K::SlotEsPct], M::Base, TM::SHIELD, None),
        ("witchhunter_armour_evasion_+%_final", &defences[..2], M::More, TM::NONE, None),
        ("armour_evasion_+%_while_leeching", &defences[..2], M::Inc, TM::NONE, Some(Tag::Cond(C::WhileLeeching, false))),
        ("armour_and_evasion_on_low_life_+%", &defences[..2], M::Inc, TM::NONE, Some(Tag::Cond(C::OnLowLife, false))),
        ("charge_mastery_armour_evasion_energy_shield_+%_final_with_endurance_charges", &defences, M::More, TM::NONE, Some(positive(V::EnduranceCharges))),
        ("global_armour_evasion_energy_shield_while_in_presence_of_companion_+%", &defences, M::Inc, TM::NONE, Some(Tag::Cond(C::CompanionInPresence, false))),
    ];
    for (id, keys, mode, req, tag) in groups {
        let ops = keys
            .iter()
            .map(|&key| {
                mt(
                    T::Player,
                    key,
                    mode,
                    U::PercentPoints,
                    req,
                    tag.as_slice().to_vec(),
                )
            })
            .collect();
        reg.register_single(id, ops)?;
    }
    #[rustfmt::skip]
    let pairs = [
        ("attack_and_cast_speed_+%", K::Speed, M::Inc, [TM::ATTACK, TM::SPELL]),
        ("fire_and_cold_damage_resistance_%", K::Resist, M::Base, [TM::FIRE, TM::COLD]),
        ("fire_and_lightning_damage_resistance_%", K::Resist, M::Base, [TM::FIRE, TM::LIGHTNING]),
        ("cold_and_lightning_damage_resistance_%", K::Resist, M::Base, [TM::COLD, TM::LIGHTNING]),
        ("additional_maximum_all_resistances_%", K::MaxResist, M::Base, [TM::ELEM, TM::CHAOS]),
        ("non_damaging_ailment_effect_+%", K::AilmentEffect, M::Inc, [TM::CHILL, TM::SHOCK]),
        ("non_damaging_ailment_effect_+%_with_critical_strikes", K::CritAilmentEffect, M::Inc, [TM::CHILL, TM::SHOCK]),
    ];
    for (id, key, mode, pair) in pairs {
        reg.register_single(
            id,
            pair.map(|req| m(T::Player, key, mode, U::PercentPoints, req))
                .into(),
        )?;
    }
    reg.register_single(
        "you_and_allies_in_presence_attack_speed_+%",
        [T::Player, T::AlliesInPresence]
            .map(|t| m(t, K::Speed, M::Inc, U::PercentPoints, TM::ATTACK))
            .into(),
    )?;
    Ok(())
}

fn register_grants(reg: &mut BindingRegistry) -> Result<(), String> {
    for (id, tag, cond) in [
        ("global_knockback", TM::KNOCKBACK, None),
        (
            "blind_on_hit_vs_enemies_on_full_life",
            TM::BLIND,
            Some(C::EnemyFullLife),
        ),
    ] {
        let mut tags = vec![Tag::Scale(100.)];
        if let Some(c) = cond {
            tags.push(Tag::Cond(c, false));
        }
        reg.register_single(
            id,
            vec![mt(T::Player, K::OnHitChance, M::Base, U::Flat, tag, tags)],
        )?;
    }
    let gain = |to, tags| crate::rules_damage::gain(T::Player, TM::NONE, None, to, tags);
    reg.register_single(
        "non_skill_base_all_damage_%_to_gain_as_fire_per_sacrificial_flame",
        vec![gain(D::Fire, vec![Tag::per_var(V::SacrificialFlames, 1.)])],
    )?;
    for div in [1, 2] {
        reg.register_single(
            format!("non_skill_all_damage_%_to_gain_as_fire_+_per_{div}%_attack_block_chance"),
            vec![gain(D::Fire, vec![per(SR::BlockChance, f64::from(div))])],
        )?;
    }

    reg.register_single(
        "aura_grant_%_base_main_hand_attack_damage_to_nearby_allies",
        vec![EffectOp::CrossActorSnapshot {
            from_target: T::SelfItem,
            to_target: T::AlliesInPresence,
            ratio_slot: 0,
            tags: vec![],
        }],
    )?;
    reg.register_single(
        "apply_exposure_on_hit_while_ruby_emerald_socketed",
        vec![mflag(
            T::Player,
            F::ExposureOnHit,
            TM::ELEM,
            vec![
                Tag::Cond(C::HasRubyEmerald, false),
                Tag::Cond(C::EffectiveMode, false),
            ],
        )],
    )?;
    reg.register_single(
        "apply_blind_on_hit_while_ruby_sapphire_socketed",
        vec![mflag(
            T::Player,
            F::BlindOnHit,
            TM::NONE,
            vec![Tag::Cond(C::HasRubySapphire, false)],
        )],
    )?;
    reg.register_single(
        "no_self_critical_strike_multiplier_if_red_support_count_highest",
        vec![mflag(
            T::Player,
            F::NoExtraCritDamageTaken,
            TM::NONE,
            vec![Tag::Cond(C::MajorityRedSupports, false)],
        )],
    )?;

    let fixed = |key, mode, req, value, tags| EffectOp::Mod {
        target: T::Player,
        key,
        mode,
        req,
        exc: TM::NONE,
        unit: U::PercentPoints,
        expr: ValueExpr::Const(value),
        tags,
    };
    #[rustfmt::skip]
    let grants = [
        ("enemy_hits_are_unlucky_vs_rare_and_unique_enemies", K::EnemyUnluckyDamageChance, M::Base, 100., C::EnemyRareOrUnique),
        ("apply_debilitate_on_hit_while_emerald_sapphire_socketed", K::DamageTaken, M::More, -10., C::HasEmeraldSapphire),
        ("warcries_debilitate_enemies_for_1_second", K::DamageTaken, M::More, -10., C::UsedWarcryRecently),
        ("blind_reflected_to_self", K::Accuracy, M::More, -20., C::EnemyBlinded),
        ("enemies_you_curse_have_15%_hinder", K::HinderMagnitude, M::Base, 15., C::EnemyCursedByYou),
    ];
    for (id, key, mode, value, cond) in grants {
        reg.register_single(
            id,
            vec![fixed(
                key,
                mode,
                TM::NONE,
                value,
                vec![Tag::Cond(cond, false)],
            )],
        )?;
    }
    reg.register_single(
        "keystone_pain_attunement",
        vec![fixed(
            K::Damage,
            M::More,
            TM::NONE,
            20.,
            vec![
                Tag::Cond(C::OnLowLife, false),
                Tag::Cond(C::BeenHitRecently, false),
            ],
        )],
    )?;
    reg.register_single(
        "keystone_oasis",
        vec![
            mflag(T::Player, F::CannotUseCharms, TM::NONE, vec![]),
            fixed(K::FlaskRecovery, M::More, TM::FLASK, 30., vec![]),
        ],
    )?;
    reg.register_single(
        "boosted_skills_grant_onslaught_on_killing_blow_for_x_ms",
        [(K::Speed, 20.), (K::MovementSpeed, 10.)]
            .map(|(key, value)| {
                fixed(
                    key,
                    M::Inc,
                    TM::NONE,
                    value,
                    vec![
                        Tag::Cond(C::Boosted, false),
                        Tag::Cond(C::KilledRecently, false),
                    ],
                )
            })
            .into(),
    )?;
    reg.register_single(
        "you_have_stolen_sight_while_blind_enemy_in_your_presence",
        [
            (K::Accuracy, M::More, 20.),
            (K::Evasion, M::More, 20.),
            (K::CritChance, M::Inc, 30.),
        ]
        .map(|(key, mode, value)| {
            fixed(
                key,
                mode,
                TM::NONE,
                value,
                vec![Tag::Cond(C::EnemyBlinded, false)],
            )
        })
        .into(),
    )?;
    let tailwind = [
        (K::Speed, TM::ATTACK, 2.),
        (K::Speed, TM::SPELL, 2.),
        (K::MovementSpeed, TM::NONE, 1.),
        (K::Evasion, TM::NONE, 10.),
    ]
    .map(|(key, req, value)| {
        fixed(
            key,
            M::Inc,
            req,
            value,
            vec![Tag::PerVar {
                var: V::TailwindStacks,
                div: 1.0,
                cap: Some(10.0 * value),
            }],
        )
    });
    reg.register_single("gain_tailwind_stack_on_skill_use", tailwind.into())?;

    reg.register_single(
        "gain_accuracy_rating_equal_to_intelligence",
        vec![EffectOp::Mod {
            target: T::Player,
            key: K::Accuracy,
            mode: M::Base,
            unit: U::Flat,
            req: TM::NONE,
            exc: TM::NONE,
            expr: ValueExpr::Const(1.0),
            tags: vec![Tag::PerStat {
                stat: SR::Intelligence,
                div: 1.0,
                cap: None,
            }],
        }],
    )?;
    Ok(())
}
