//! Passive tree & global defence/offence stat bindings using orthogonal `ModKey + TagMask + ModTag`.
//! Zero per-stat calc branches; `PerStat`/`InvPerStat`/`StatThresh` handle all cross-stat scaling.

use crate::rules::{
    AggMode as M, BindingRegistry, CmpOp, ConditionKey as C, EffectOp, FlagId as F, ModKey as K,
    ModTag as Tag, ScenarioVar as V, StatRef as SR, TagMask as TM, TargetSel as T, UnitKind as U,
    ValueExpr,
};
use crate::rules_items::{m, mc, mflag, mt, reg_all};
use crate::types::DamageType as D;

pub(crate) fn register_passive_and_defence_rules(reg: &mut BindingRegistry) -> Result<(), String> {
    for id in [
        "display_passive_attribute_text",
        "display_travellers_wisdom_extra_attribute_options",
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
        ("reload_speed_+%", K::ReloadSpeed, M::Inc, U::PercentPoints, TM::NONE),
        ("active_skill_reload_speed_+%_final", K::ReloadSpeed, M::More, U::PercentPoints, TM::NONE),
        ("physical_damage_+%", K::Damage, M::Inc, U::PercentPoints, TM::PHYS),
        ("elemental_damage_+%", K::Damage, M::Inc, U::PercentPoints, TM::ELEM),
        ("melee_damage_+%", K::Damage, M::Inc, U::PercentPoints, TM::MELEE),
        ("attack_area_damage_+%", K::Damage, M::Inc, U::PercentPoints, TM::ATTACK | TM::AREA),
        ("damage_+%_with_two_handed_weapons", K::Damage, M::Inc, U::PercentPoints, TM::ATTACK | TM::TWO_HAND),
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
        // Surrounded threshold offset & broader weapon-class offence (Family 1 + u128 weapon classes)
        ("required_enemies_to_be_considered_surrounded_offset", K::SurroundedOffset, M::Base, U::Flat, TM::NONE),
        ("damage_+%_with_one_handed_melee_weapons", K::Damage, M::Inc, U::PercentPoints, TM::MELEE | TM::ONE_HAND),
        ("one_handed_attack_speed_+%", K::Speed, M::Inc, U::PercentPoints, TM::ATTACK | TM::ONE_HAND),
        ("one_handed_melee_attack_speed_+%", K::Speed, M::Inc, U::PercentPoints, TM::MELEE | TM::ONE_HAND),
        ("one_handed_melee_accuracy_rating_+%", K::Accuracy, M::Inc, U::PercentPoints, TM::MELEE | TM::ONE_HAND),
        ("one_handed_melee_critical_strike_chance_+%", K::CritChance, M::Inc, U::PercentPoints, TM::MELEE | TM::ONE_HAND),
        ("one_handed_attack_ailment_chance_+%", K::AilmentChance, M::Inc, U::PercentPoints, TM::ATTACK | TM::ONE_HAND),
        ("two_handed_melee_accuracy_rating_+%", K::Accuracy, M::Inc, U::PercentPoints, TM::MELEE | TM::TWO_HAND),
        ("two_handed_melee_critical_strike_multiplier_+", K::CritMult, M::Base, U::PercentPoints, TM::MELEE | TM::TWO_HAND),
        ("two_handed_melee_area_of_effect_+%", K::AreaOfEffect, M::Inc, U::PercentPoints, TM::MELEE | TM::TWO_HAND),
        ("bow_accuracy_rating_+%", K::Accuracy, M::Inc, U::PercentPoints, TM::ATTACK | TM::BOW),
        ("physical_bow_damage_+%", K::Damage, M::Inc, U::PercentPoints, TM::ATTACK | TM::BOW | TM::PHYS),
        ("crossbow_critical_strike_multiplier_+", K::CritMult, M::Base, U::PercentPoints, TM::ATTACK | TM::CROSSBOW),
        ("projectile_speed_+%_with_crossbow_skills", K::ProjectileSpeed, M::Inc, U::PercentPoints, TM::CROSSBOW),
        ("quarterstaff_accuracy_rating_+%", K::Accuracy, M::Inc, U::PercentPoints, TM::ATTACK | TM::QUARTERSTAFF),
        ("attack_area_of_effect_+%_while_wielding_quarterstaff", K::AreaOfEffect, M::Inc, U::PercentPoints, TM::ATTACK | TM::QUARTERSTAFF),
        ("quarterstaff_hit_damage_stun_multiplier_+%", K::StunBuildup, M::Inc, U::PercentPoints, TM::QUARTERSTAFF),
        ("mace_hit_damage_stun_multiplier_+%", K::StunBuildup, M::Inc, U::PercentPoints, TM::MACE),
        ("quarterstaff_hit_damage_freeze_multiplier_+%", K::AilmentEffect, M::Inc, U::PercentPoints, TM::FREEZE | TM::QUARTERSTAFF),
        ("your_mace_slam_aftershock_chance_%", K::AftershockChance, M::Base, U::PercentPoints, TM::MACE | TM::SLAM),
        ("spell_staff_damage_+%", K::Damage, M::Inc, U::PercentPoints, TM::SPELL | TM::STAFF),
        ("spell_critical_strike_multiplier_+_while_wielding_staff", K::CritMult, M::Base, U::PercentPoints, TM::SPELL | TM::STAFF),
        ("projectile_speed_+%_with_daggers", K::ProjectileSpeed, M::Inc, U::PercentPoints, TM::DAGGER),
        ("damage_+%_with_shield_skills", K::Damage, M::Inc, U::PercentPoints, TM::SHIELD_SKILL),
        ("flail_damage_+%", K::Damage, M::Inc, U::PercentPoints, TM::ATTACK | TM::FLAIL),
        ("flail_attack_speed_+%", K::Speed, M::Inc, U::PercentPoints, TM::ATTACK | TM::FLAIL),
        ("spear_damage_+%", K::Damage, M::Inc, U::PercentPoints, TM::ATTACK | TM::SPEAR),
        ("spear_attack_speed_+%", K::Speed, M::Inc, U::PercentPoints, TM::ATTACK | TM::SPEAR),
        ("spear_critical_strike_multiplier_+", K::CritMult, M::Base, U::PercentPoints, TM::ATTACK | TM::SPEAR),
        ("spear_accuracy_rating_+%", K::Accuracy, M::Inc, U::PercentPoints, TM::ATTACK | TM::SPEAR),
        ("damage_+%_while_wielding_wand", K::Damage, M::Inc, U::PercentPoints, TM::WAND),
        ("claw_damage_+%", K::Damage, M::Inc, U::PercentPoints, TM::ATTACK | TM::CLAW),
        ("claw_attack_speed_+%", K::Speed, M::Inc, U::PercentPoints, TM::ATTACK | TM::CLAW),
        ("claw_accuracy_rating_+%", K::Accuracy, M::Inc, U::PercentPoints, TM::ATTACK | TM::CLAW),
        ("axe_damage_+%", K::Damage, M::Inc, U::PercentPoints, TM::ATTACK | TM::AXE),
        ("axe_attack_speed_+%", K::Speed, M::Inc, U::PercentPoints, TM::ATTACK | TM::AXE),
        ("spell_damage_+%_while_wielding_martial_weapon", K::Damage, M::Inc, U::PercentPoints, TM::SPELL | TM::MARTIAL_WEAPON),
        // Skill-type, totem, shapeshift, grenade, thorns, trap, channel, area, banner, slam (Family 2a)
        ("totem_damage_+%", K::Damage, M::Inc, U::PercentPoints, TM::TOTEM),
        ("totem_skill_cast_speed_+%", K::Speed, M::Inc, U::PercentPoints, TM::SPELL | TM::TOTEM),
        ("totem_skill_attack_speed_+%", K::Speed, M::Inc, U::PercentPoints, TM::ATTACK | TM::TOTEM),
        ("totem_life_+%", K::Life, M::Inc, U::PercentPoints, TM::TOTEM),
        ("totem_duration_+%", K::SkillDuration, M::Inc, U::PercentPoints, TM::TOTEM),
        ("base_totem_duration", K::Unmodeled, M::Base, U::Milliseconds, TM::TOTEM),
        ("totem_elemental_resistance_%", K::Resist, M::Base, U::PercentPoints, TM::TOTEM | TM::ELEM),
        ("totem_chaos_resistance_%", K::Resist, M::Base, U::PercentPoints, TM::TOTEM | TM::CHAOS),
        ("totem_maximum_all_elemental_resistances_%", K::MaxResist, M::Base, U::PercentPoints, TM::TOTEM | TM::ELEM),
        ("base_number_of_totems_allowed", K::Unmodeled, M::Base, U::Flat, TM::TOTEM),
        ("number_of_additional_totems_allowed", K::Unmodeled, M::Base, U::Flat, TM::TOTEM),
        ("skills_used_by_totem_mana_cost_efficiency_+%", K::ManaCostEfficiency, M::Inc, U::PercentPoints, TM::TOTEM),
        ("grenade_skill_damage_+%", K::Damage, M::Inc, U::PercentPoints, TM::GRENADE),
        ("thorns_damage_+%", K::Thorns, M::Inc, U::PercentPoints, TM::THORNS),
        ("trap_damage_+%", K::Damage, M::Inc, U::PercentPoints, TM::TRAP),
        ("triggered_spell_spell_damage_+%", K::Damage, M::Inc, U::PercentPoints, TM::SPELL | TM::TRIGGERED),
        ("channelled_skill_damage_+%", K::Damage, M::Inc, U::PercentPoints, TM::CHANNEL),
        ("skill_speed_+%_with_channelling_skills", K::Speed, M::Inc, U::PercentPoints, TM::CHANNEL),
        ("area_damage_+%", K::Damage, M::Inc, U::PercentPoints, TM::AREA),
        ("spell_area_damage_+%", K::Damage, M::Inc, U::PercentPoints, TM::SPELL | TM::AREA),
        ("projectile_attack_damage_+%", K::Damage, M::Inc, U::PercentPoints, TM::ATTACK | TM::PROJECTILE),
        ("melee_attack_speed_+%", K::Speed, M::Inc, U::PercentPoints, TM::MELEE | TM::ATTACK),
        ("attack_and_cast_speed_+%_with_elemental_skills", K::Speed, M::Inc, U::PercentPoints, TM::ELEM),
        ("attack_and_cast_speed_+%_with_lightning_skills", K::Speed, M::Inc, U::PercentPoints, TM::LIGHTNING),
        ("curse_area_of_effect_+%", K::AreaOfEffect, M::Inc, U::PercentPoints, TM::CURSE),
        ("banner_area_of_effect_+%", K::AreaOfEffect, M::Inc, U::PercentPoints, TM::BANNER),
        ("banner_duration_+%", K::SkillDuration, M::Inc, U::PercentPoints, TM::BANNER),
        ("slam_skill_area_of_effect_+%", K::AreaOfEffect, M::Inc, U::PercentPoints, TM::SLAM),
        ("boosted_skills_area_of_effect_+%", K::AreaOfEffect, M::Inc, U::PercentPoints, TM::NONE),
        ("parry_area_of_effect_+%", K::AreaOfEffect, M::Inc, U::PercentPoints, TM::NONE),
        ("parry_skill_effect_duration_+%", K::SkillDuration, M::Inc, U::PercentPoints, TM::NONE),
        ("keystone_giants_blood", K::Flag(F::GiantsBlood), M::Flag, U::Flat, TM::NONE),
        ("slam_aftershock_chance_%", K::AftershockChance, M::Base, U::PercentPoints, TM::SLAM),
        ("offering_life_+%", K::Life, M::Inc, U::PercentPoints, TM::OFFERING),
        ("spell_skill_projectile_speed_+%", K::ProjectileSpeed, M::Inc, U::PercentPoints, TM::SPELL),
        ("damage_+%_while_shapeshifted", K::Damage, M::Inc, U::PercentPoints, TM::SHAPESHIFT),
        ("skill_speed_+%_while_shapeshifted", K::Speed, M::Inc, U::PercentPoints, TM::SHAPESHIFT),
        ("elemental_damage_+%_while_shapeshifted", K::Damage, M::Inc, U::PercentPoints, TM::SHAPESHIFT | TM::ELEM),
        ("physical_damage_+%_while_shapeshifted", K::Damage, M::Inc, U::PercentPoints, TM::SHAPESHIFT | TM::PHYS),
        ("penetrate_elemental_resistance_%_while_shapeshifted", K::Penetration, M::Base, U::PercentPoints, TM::SHAPESHIFT | TM::ELEM),
        // Ailments, buildup, stun, and debuffs (Family 2b)
        ("hit_damage_stun_multiplier_+%", K::StunBuildup, M::Inc, U::PercentPoints, TM::NONE),
        ("hit_damage_immobilisation_multiplier_+%", K::StunBuildup, M::Inc, U::PercentPoints, TM::NONE),
        ("hit_damage_pin_multiplier_+%", K::Unmodeled, M::Inc, U::PercentPoints, TM::NONE),
        ("hit_damage_electrocute_multiplier_+%", K::Unmodeled, M::Inc, U::PercentPoints, TM::SHOCK),
        ("chill_effect_+%", K::AilmentEffect, M::Inc, U::PercentPoints, TM::CHILL),
        ("chill_duration_+%", K::AilmentDuration, M::Inc, U::PercentPoints, TM::CHILL),
        ("shock_duration_+%", K::AilmentDuration, M::Inc, U::PercentPoints, TM::SHOCK),
        ("freeze_duration_+%", K::AilmentDuration, M::Inc, U::PercentPoints, TM::FREEZE),
        ("faster_bleed_%", K::AilmentFaster, M::Inc, U::PercentPoints, TM::BLEED),
        ("base_chance_to_inflict_bleeding_%", K::AilmentChance, M::Base, U::PercentPoints, TM::BLEED),
        ("projectile_ailment_chance_+%", K::AilmentChance, M::Inc, U::PercentPoints, TM::PROJECTILE | TM::AILMENT),
        ("impale_magnitude_+%", K::Unmodeled, M::Inc, U::PercentPoints, TM::PHYS),
        ("blind_effect_+%", K::BlindEffect, M::Inc, U::PercentPoints, TM::BLIND),
        ("base_debuff_slow_magnitude_+%", K::SlowPotency, M::Inc, U::PercentPoints, TM::NONE),
        // Defences, thresholds, deflection, block, recovery, flasks, reservation, costs (Family 3)
        ("freeze_threshold_+%", K::FreezeThreshold, M::Inc, U::PercentPoints, TM::FREEZE),
        ("base_stun_recovery_+%", K::StunRecovery, M::Inc, U::PercentPoints, TM::NONE),
        ("deflection_rating_+%", K::DeflectionFromEvasion, M::Inc, U::PercentPoints, TM::NONE),
        ("additional_maximum_block_%", K::MaxBlock, M::Cap, U::PercentPoints, TM::NONE),
        ("shield_evasion_rating_+%", K::SlotEvasionPct, M::Base, U::PercentPoints, TM::SHIELD),
        ("maximum_energy_shield_from_body_armour_+%", K::SlotEsPct, M::Base, U::PercentPoints, TM::BODY_ARMOUR),
        ("chill_effectiveness_on_self_+%", K::SelfAilmentEffect, M::Inc, U::PercentPoints, TM::CHILL),
        ("ignite_effect_on_self_+%", K::SelfAilmentEffect, M::Inc, U::PercentPoints, TM::IGNITE),
        ("shocked_effect_on_self_+%", K::SelfAilmentEffect, M::Inc, U::PercentPoints, TM::SHOCK),
        ("self_elemental_status_duration_-%", K::SelfAilmentDuration, M::Inc, U::NegatedPercent, TM::ELEM),
        ("physical_damage_taken_recouped_as_life_%", K::LifeRecoup, M::Base, U::PercentPoints, TM::PHYS),
        ("physical_damage_prevented_recouped_as_life_%", K::LifeRecoup, M::Base, U::PercentPoints, TM::PHYS),
        ("recoup_%_elemental_damage_as_energy_shield", K::LifeRecoup, M::Base, U::PercentPoints, TM::ES | TM::ELEM),
        ("recoup_speed_+%", K::LifeRecoup, M::Inc, U::PercentPoints, TM::NONE),
        ("base_mana_leech_amount_+%", K::LifeLeechAmount, M::Inc, U::PercentPoints, TM::MANA),
        ("recover_%_maximum_life_over_10_seconds_on_reaching_low_life_once_per_30_seconds", K::LowLifeRecovery, M::Base, U::PercentPoints,TM::NONE),
        ("life_reserved_by_stat_only_for_midnight_bargain_and_infernalist_%", K::LifeReservedPct, M::Base, U::PercentPoints, TM::NONE),
        ("life_recovery_rate_+%", K::RecoveryRate, M::Inc, U::PercentPoints, TM::LIFE),
        ("mana_recovery_rate_+%", K::RecoveryRate, M::Inc, U::PercentPoints, TM::MANA),
        ("energy_shield_gained_on_block", K::BlockRecovery, M::Base, U::Flat, TM::ES),
        ("flask_recovery_amount_%_to_recover_instantly", K::FlaskInstantPct, M::Base, U::PercentPoints, TM::FLASK),
        ("base_spirit_reservation_efficiency_+%", K::ReservationEfficiency, M::Inc, U::PercentPoints, TM::NONE),
        ("reservation_efficiency_+%_of_herald_skills", K::ReservationEfficiency, M::Inc, U::PercentPoints, TM::NONE),
        ("reservation_efficiency_+%_of_meta_skills", K::ReservationEfficiency, M::Inc, U::PercentPoints, TM::TRIGGERED),
        ("reservation_efficiency_+%_of_companion_skills", K::ReservationEfficiency, M::Inc, U::PercentPoints, TM::MINION),
        ("reservation_efficiency_+%_of_aura_skills", K::ReservationEfficiency, M::Inc, U::PercentPoints, TM::AURA),
        ("reservation_efficiency_+%_of_non_minion_skills", K::ReservationEfficiency, M::Inc, U::PercentPoints, TM::NONE),
        ("base_skill_cost_efficiency_+%", K::ManaCostEfficiency, M::Inc, U::PercentPoints, TM::NONE),
        ("base_attack_skill_cost_efficiency_+%", K::ManaCostEfficiency, M::Inc, U::PercentPoints, TM::ATTACK),
        ("base_life_cost_efficiency_+%", K::ManaCostEfficiency, M::Inc, U::PercentPoints, TM::LIFE),
        ("base_mana_cost_-%", K::ManaCostEfficiency, M::Inc, U::PercentPoints, TM::MANA),
        ("base_life_cost_+%", K::ManaCostEfficiency, M::Inc, U::NegatedPercent, TM::LIFE),
        ("base_skill_cost_life_instead_of_mana_%", K::ManaCostEfficiency, M::Base, U::PercentPoints, TM::LIFE),
        ("spells_cost_life_instead_of_mana_%", K::ManaCostEfficiency, M::Base, U::PercentPoints, TM::SPELL | TM::LIFE),
        ("base_frenzy_charge_duration_+%", K::SkillDuration, M::Inc, U::PercentPoints, TM::NONE),
        ("power_charge_duration_+%", K::SkillDuration, M::Inc, U::PercentPoints, TM::NONE),
        ("endurance_charge_duration_+%", K::SkillDuration, M::Inc, U::PercentPoints, TM::NONE),
        ("charge_duration_+%", K::SkillDuration, M::Inc, U::PercentPoints, TM::NONE),
        ("infusion_duration_+%", K::SkillDuration, M::Inc, U::PercentPoints, TM::NONE),
        ("chance_to_gain_1_more_charge_%", K::ChargeGenChance, M::Base, U::PercentPoints, TM::NONE),
        ("rage_decay_speed_+%", K::Unmodeled, M::Inc, U::PercentPoints, TM::NONE),
        ("energy_generated_+%", K::MetaEnergyGen, M::Inc, U::PercentPoints, TM::TRIGGERED),
        ("active_skill_energy_generated_+%_final", K::MetaEnergyGen, M::More, U::PercentPoints, TM::TRIGGERED),
        ("remnant_effect_+%", K::RemnantEffect, M::Inc, U::PercentPoints, TM::NONE),
        ("glory_generation_+%_for_banners", K::GloryGen, M::Inc, U::PercentPoints, TM::BANNER),
        ("surpassing_chance_%_to_create_an_additional_fissure", K::FissureChance, M::Base, U::PercentPoints, TM::NONE),
        ("surpassing_chance_%_for_fissures_to_branch", K::FissureChance, M::Base, U::PercentPoints, TM::NONE),
        ("chance_%_to_create_additional_remnant", K::AdditionalRemnantChance, M::Base, U::PercentPoints, TM::NONE),
        ("parried_magnitude_+%", K::ParryEffect, M::Inc, U::PercentPoints, TM::NONE),
        ("base_gain_x_rage_on_hit", K::RageOnHit, M::Base, U::Flat, TM::NONE),
        ("gain_max_rage_on_rage_gain_from_hit_%_chance", K::RageOnHit, M::Inc, U::PercentPoints, TM::NONE),
        ("maim_on_hit_%", K::OnHitChance, M::Base, U::PercentPoints, TM::ATTACK | TM::MAIM),
        ("area_skill_knockback_chance_%", K::OnHitChance, M::Base, U::PercentPoints, TM::AREA | TM::KNOCKBACK),
        ("knockback_distance_+%", K::KnockbackDistance, M::Inc, U::PercentPoints, TM::NONE),
        ("restore_life_and_mana_on_warcry_%", K::WarcryRecoveryPct, M::Base, U::PercentPoints, TM::WARCRY),
        ("chance_to_not_consume_infusion_%", K::ComboInfusionBonus, M::Base, U::PercentPoints, TM::NONE),
        ("ancestral_boosted_area_of_effect_+%", K::AreaOfEffect, M::Inc, U::PercentPoints, TM::NONE),
        ("armour_break_taken_+%", K::ArmourBreakAmount, M::Inc, U::PercentPoints, TM::NONE),
        ("armour_break_+%_on_critical_strikes", K::ArmourBreakAmount, M::Inc, U::PercentPoints, TM::NONE),
        ("non_damaging_ailment_effect_+%_on_self", K::SelfAilmentEffect, M::Inc, U::PercentPoints, TM::NON_DAMAGING_AILMENT),
        ("exposure_you_inflict_lowers_affected_resistance_by_extra_%", K::ExposureEffect, M::Base, U::PercentPoints, TM::NONE),
        ("damage_+%_with_invocated_spells", K::Damage, M::Inc, U::PercentPoints, TM::SPELL | TM::TRIGGERED),
        ("abyss_mod_spell_damage_+%_final_with_spells_that_cost_life", K::Damage, M::More, U::PercentPoints, TM::SPELL),
        ("physical_hit_and_dot_damage_%_taken_as_fire", K::PhysTakenAs, M::Base, U::PercentPoints, TM::FIRE),
        ("physical_hit_and_dot_damage_%_taken_as_cold", K::PhysTakenAs, M::Base, U::PercentPoints, TM::COLD),
        ("physical_hit_and_dot_damage_%_taken_as_lightning", K::PhysTakenAs, M::Base, U::PercentPoints, TM::LIGHTNING),
        ("physical_hit_and_dot_damage_%_taken_as_chaos", K::PhysTakenAs, M::Base, U::PercentPoints, TM::CHAOS),
        ("all_damage_taken_%_as_fire_damage", K::PhysTakenAs, M::Base, U::PercentPoints, TM::FIRE),
        ("maximum_life_%_to_convert_to_twice_as_much_armour_per_1%_chaos_resistance", K::LifeToArmourPerChaosRes, M::Base, U::PercentPoints, TM::NONE),
        ("shade_maximum_life_+%", K::Life, M::Inc, U::PercentPoints, TM::MINION),
        ("shade_duration_+%", K::SkillDuration, M::Inc, U::PercentPoints, TM::MINION),
        ("warcries_have_minimum_10_power", K::WarcryPower, M::Base, U::Flat, TM::WARCRY),
        ("ignore_armour_movement_penalties", K::MovementSpeed, M::Inc, U::PercentPoints, TM::NONE),
        ("buff_time_passed_+%_only_buff_category", K::SkillDuration, M::Inc, U::PercentPoints, TM::NONE),
        ("chance_to_gain_3_additional_exerted_attacks_%", K::ExertedAttacks, M::Inc, U::PercentPoints, TM::WARCRY),
        ("recover_%_maximum_life_when_you_place_a_banner", K::BannerRecoveryPct, M::Base, U::PercentPoints, TM::BANNER | TM::LIFE),
        ("recover_%_maximum_mana_when_you_place_a_banner", K::BannerRecoveryPct, M::Base, U::PercentPoints, TM::BANNER | TM::MANA),
        ("remove_all_damaging_ailments_when_you_place_a_banner", K::SelfImmunity, M::Base, U::Flat, TM::NONE),
        // Executed persistent buff stats routed from resolve_active_buffs
        ("scavenged_plating_thorns_minimum_physical_damage", K::Thorns, M::Base, U::Flat, TM::THORNS),
        ("scavenged_plating_thorns_maximum_physical_damage", K::Thorns, M::Base, U::Flat, TM::THORNS),
        ("skill_overwhelming_pressure_aura_enemy_ailment_threshold_+%_final", K::AilmentEffect, M::Inc, U::PercentPoints, TM::AILMENT),
        ("skill_overwhelming_pressure_aura_enemy_stun_threshold_+%_final", K::StunBuildup, M::Inc, U::PercentPoints, TM::NONE),
        ("skill_base_rage_effect_+%_to_apply", K::BuffEffect, M::Inc, U::PercentPoints, TM::RAGE),
        ("ceaseless_rage_base_rage_regeneration_per_minute", K::RageOnHit, M::Base, U::PerMinute, TM::NONE),
        ("skill_base_life_loss_%_per_minute_per_rage_while_not_losing_rage_to_apply", K::RageLifeDegenPct, M::Base, U::PerMinute, TM::NONE),
        ("skill_igneous_shield_grants_block_chance_+%", K::BlockChance, M::Inc, U::PercentPoints, TM::NONE),
        ("herald_of_blood_bleeding_effect_granted_+%", K::AilmentEffect, M::Inc, U::PercentPoints, TM::BLEED),
        ("skill_grants_%_of_physical_hit_damage_you_deal_causes_additional_blood_loss", K::AilmentEffect, M::Inc, U::PercentPoints, TM::BLEED),
        ("skill_grants_leech_%_blood_loss_of_target_on_kill", K::LifeLeechAmount, M::Inc, U::PercentPoints, TM::LIFE),
        ("skill_grants_leech_life_equal_to_%_blood_loss_consumed", K::LifeLeechAmount, M::Inc, U::PercentPoints, TM::LIFE),
        ("gem_barrier_red_grants_maximum_life_+%", K::Life, M::Inc, U::PercentPoints, TM::NONE),
        ("gem_barrier_blue_grants_life_regeneration_rate_+%", K::LifeRegen, M::Inc, U::PercentPoints, TM::NONE),
        ("gem_barrier_blue_grants_mana_regeneration_rate_+%", K::ManaRegen, M::Inc, U::PercentPoints, TM::NONE),
        ("gem_barrier_green_grants_energy_shield_delay_-%", K::EsRechargeDelay, M::Inc, U::NegatedPercent, TM::NONE),
        ("gem_barrier_green_grants_evasion_rating_+%", K::Evasion, M::Inc, U::PercentPoints, TM::NONE),
        ("gem_barrier_green_grants_physical_damage_reduction_rating_+%", K::Armour, M::Inc, U::PercentPoints, TM::NONE),
        ("skill_mana_degeneration_per_minute", K::ManaDegenPct, M::Base, U::PerMinute, TM::NONE),
        ("base_spell_critical_strike_chance_override_permyriad", K::BaseCritChance, M::Override, U::Permyriad, TM::SPELL),
        ("body_armour_grants_x_maximum_life_+%", K::Life, M::Inc, U::PercentPoints, TM::NONE),
        ("body_armour_grants_spirit_+%", K::Spirit, M::Inc, U::PercentPoints, TM::NONE),
        ("body_armour_grants_x_physical_damage_taken_%_as_fire", K::PhysTakenAs, M::Base, U::PercentPoints, TM::FIRE),
        ("cold_hit_and_dot_damage_%_taken_as_fire", K::PhysTakenAs, M::Base, U::PercentPoints, TM::FIRE),
        ("lightning_hit_and_dot_damage_%_taken_as_fire", K::PhysTakenAs, M::Base, U::PercentPoints, TM::FIRE),
        ("tactician_spirit_reservation_+%_final_for_permanent_buffs", K::ReservationEfficiency, M::More, U::PercentPoints, TM::NONE),
        ("deadeye_movement_speed_penalty_+%_final_while_performing_action", K::MovementSpeed, M::More, U::PercentPoints, TM::NONE),
        ("marked_enemy_accuracy_rating_+%", K::Evasion, M::Inc, U::NegatedPercent, TM::MARK),
        ("enemies_you_blind_have_critical_strike_chance_+%", K::CritDamageReduction, M::Base, U::NegatedPercent, TM::BLIND),
        ("defend_with_%_of_armour_against_critical_hits", K::CritDamageReduction, M::Base, U::PercentPoints, TM::NONE),
        ("attacks_chance_to_maim_on_hit_%", K::OnHitChance, M::Base, U::PercentPoints, TM::ATTACK | TM::MAIM),
        ("skill_time_of_need_gain_x_life", K::LifeRegen, M::Base, U::Flat, TM::NONE),
        ("mana_remnants_mana_gain_per_globe", K::ManaRemnantGain, M::Base, U::Flat, TM::MANA),
        ("skill_base_ghost_dance_grants_%_evasion_as_es_regeneration_per_minute_if_have_lost_ghost_dance_shroud_recently", K::EsRegenFromEvasion, M::Base, U::PerMinute, TM::ES),
        ("enemies_in_presence_lightning_resist_equal_to_yours", K::Flag(F::EnemyLightningResEqualsYours), M::Flag, U::Flat, TM::LIGHTNING),
        ("hits_ignore_enemy_monster_physical_damage_reduction_%_chance", K::IgnorePhysDrChance, M::Base, U::PercentPoints, TM::PHYS),
        ("elemental_damage_reduction_%_from_evasion_rating", K::ChaosDrFromEvasion, M::Base, U::PercentPoints, TM::ELEM),
        ("chronomancer_damage_taken_+%_final", K::DamageTaken, M::More, U::PercentPoints, TM::NONE),
        ("physical_attack_damage_taken_+", K::DamageTaken, M::Base, U::Flat, TM::PHYS),
        ("local_spirit", K::Spirit, M::Base, U::Flat, TM::NONE),
        ("base_cannot_be_chilled_or_frozen", K::SelfImmunity, M::Base, U::Flat, TM::CHILL | TM::FREEZE),
        ("immune_to_poison", K::SelfImmunity, M::Base, U::Flat, TM::POISON),
        ("body_armour_grants_unaffected_by_damaging_ailments", K::SelfImmunity, M::Base, U::Flat, TM::DAMAGING_AILMENT),
        ("body_armour_grants_x_base_fire_damage_resistance_%", K::Resist, M::Base, U::PercentPoints, TM::FIRE),
        ("body_armour_grants_x_base_self_critical_strike_multiplier_-%", K::CritDamageReduction, M::Base, U::PercentPoints, TM::NONE),
        ("melee_range_+_with_dagger", K::MeleeRange, M::Base, U::Flat, TM::MELEE | TM::DAGGER),
        ("support_tempered_valour_%_armour_to_apply_to_elemental_damage", K::ArmourAppliesToElem, M::Base, U::PercentPoints, TM::ELEM),
        ("support_tempered_valour_deflection_rating_%_of_evasion_rating", K::DeflectionFromEvasion, M::Base, U::PercentPoints, TM::NONE),
        ("skill_alchemists_boon_generate_x_charges_for_any_flask_per_minute", K::ChargesPerMinute, M::Base, U::Flat, TM::FLASK),
        ("support_herbalism_life_recovery_+%_from_life_flasks", K::FlaskRecovery, M::Inc, U::PercentPoints, TM::FLASK | TM::LIFE),
        ("energy_shield_from_helmet_+%", K::SlotEsPct, M::Base, U::PercentPoints, TM::HELMET),
        ("elemental_damage_taken_%_recouped_as_life", K::LifeRecoup, M::Base, U::PercentPoints, TM::NONE),
        ("number_of_additional_chains_for_spell_projectiles", K::ProjectileChains, M::Base, U::Flat, TM::SPELL),
        ("additional_critical_strike_chance_permyriad_with_herald_skills", K::BaseCritChance, M::Base, U::Permyriad, TM::HERALD),
        ("armour_break_damage_%_dealt_as_armour_break", K::ArmourBreakAmount, M::Inc, U::PercentPoints, TM::NONE),
        ("armour_break_physical_damage_%_dealt_as_armour_break", K::ArmourBreakAmount, M::Inc, U::PercentPoints, TM::PHYS),
        ("local_apply_X_armour_break_on_hit", K::ArmourBreakAmount, M::Base, U::Flat, TM::NONE),
        ("base_mana_cost_efficiency_+%_of_channelling_skills", K::ManaCostEfficiency, M::Inc, U::PercentPoints, TM::CHANNEL),
        ("base_thorns_critical_strike_chance", K::BaseCritChance, M::Base, U::PercentPoints, TM::THORNS),
        ("base_thorns_critical_strike_multiplier_+", K::CritMult, M::Base, U::PercentPoints, TM::THORNS),
        ("hinder_duration_+%", K::SlowPotency, M::Inc, U::PercentPoints, TM::NONE),
        ("maximum_block_chance_override", K::MaxBlock, M::Override, U::PercentPoints, TM::NONE),
        ("base_block_chance_luck", K::BlockChanceLuck, M::Base, U::Flat, TM::NONE),
        ("elemental_penetration_can_go_down_to_override", K::Flag(F::ElemPenBelowZero), M::Flag, U::Flat, TM::ELEM),
        ("chance_for_extra_damage_roll_%", K::ExtraDamageRollChance, M::Base, U::PercentPoints, TM::NONE),
        ("chance_for_extra_damage_roll_with_lightning_damage_%", K::ExtraDamageRollChance, M::Base, U::PercentPoints, TM::LIGHTNING),
        ("enemies_in_presence_have_no_chaos_resistance", K::Flag(F::IgnoreEnemyRes), M::Flag, U::Flat, TM::CHAOS),
    ])?;
    #[rustfmt::skip]
    reg_all(reg, T::Minion, &[
        ("companion_damage_+%", K::Damage, M::Inc, U::PercentPoints, TM::COMPANION),
        ("companion_attack_speed_+%", K::Speed, M::Inc, U::PercentPoints, TM::COMPANION | TM::ATTACK),
        ("companion_maximum_life_+%", K::Life, M::Inc, U::PercentPoints, TM::COMPANION),
        ("companion_movement_speed_%", K::Speed, M::Inc, U::PercentPoints, TM::COMPANION | TM::MOVE),
        ("companion_elemental_resistance_%", K::Resist, M::Base, U::PercentPoints, TM::COMPANION | TM::ELEM),
        ("companion_area_of_effect_+%", K::AreaOfEffect, M::Inc, U::PercentPoints, TM::COMPANION),
        ("companion_chaos_resistance_%", K::Resist, M::Base, U::PercentPoints, TM::COMPANION | TM::CHAOS),
        ("minion_attack_speed_+%", K::Speed, M::Inc, U::PercentPoints, TM::MINION | TM::ATTACK),
        ("minion_command_skill_cooldown_speed_+%", K::CooldownRecovery, M::Inc, U::PercentPoints, TM::MINION),
        ("minion_chaos_resistance_%", K::Resist, M::Base, U::PercentPoints, TM::MINION | TM::CHAOS),
        ("minion_fire_damage_resistance_%", K::Resist, M::Base, U::PercentPoints, TM::MINION | TM::FIRE),
        ("minion_additional_physical_damage_reduction_%", K::PhysDamageReduction, M::Base, U::PercentPoints, TM::MINION),
        ("active_skill_minion_damage_+%_final", K::Damage, M::More, U::PercentPoints, TM::MINION),
        ("active_skill_hidden_minion_damage_+%_final", K::Damage, M::More, U::PercentPoints, TM::MINION),
        ("active_skill_minion_life_+%_final", K::Life, M::More, U::PercentPoints, TM::MINION),
        ("active_skill_minion_movement_velocity_+%_final", K::Speed, M::More, U::PercentPoints, TM::MINION | TM::MOVE),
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
        ("arcane_surge_mana_regen_modifier_on_you_applies_to_life_regen_instead", F::ArcaneSurgeToLifeRegen),
        ("keystone_add_mana_to_thresholds_instead_of_energy_shield", F::IndomitableWill),
        ("fully_broken_armour_and_sundered_armour_you_inflict_applies_to_all_damage", F::BrokenArmourAppliesToAll),
        ("chaos_damage_can_shock", F::ChaosCanShock),
        ("body_armour_grants_base_armour_applies_to_chaos_damage", F::ArmourAppliesToChaos),
        ("lightning_resistance_does_not_apply_to_lighting_damage", F::NoLightningResForLightning),
        ("crits_have_culling_strike", F::CritCullingStrike),
        ("you_count_as_full_mana_while_on_low_mana", F::FullManaOnLowMana),
        ("abyssal_wasting_also_blinds", F::BlindOnHit),
    ];
    for (id, flag) in flags {
        reg.register_single(id, vec![mflag(T::Player, flag, TM::NONE, vec![])])?;
    }
    register_conditions(reg)?;
    register_scaling(reg)?;
    register_groups(reg)?;
    register_grants(reg)
}

fn register_conditions(reg: &mut BindingRegistry) -> Result<(), String> {
    #[rustfmt::skip]
    let rows = [
        ("empowered_attack_damage_+%", K::Damage, M::Inc, U::PercentPoints, TM::ATTACK, C::EmpoweredAttack),
        ("damage_+%_to_rare_and_unique_enemies", K::Damage, M::Inc, U::PercentPoints, TM::NONE, C::EnemyRareOrUnique),
        ("attack_damage_+%_vs_rare_or_unique_enemy", K::Damage, M::Inc, U::PercentPoints, TM::ATTACK, C::EnemyRareOrUnique),
        ("ascendancy_assassin_damage_vs_rare_and_unique_enemies_+%_final", K::Damage, M::More, U::PercentPoints, TM::NONE, C::EnemyRareOrUnique),
        ("damage_+%_vs_dazed_enemies", K::Damage, M::Inc, U::PercentPoints, TM::NONE, C::EnemyDazed),
        ("attack_speed_while_dual_wielding_+%", K::Speed, M::Inc, U::PercentPoints, TM::ATTACK, C::DualWielding),
        ("accuracy_rating_while_dual_wielding_+%", K::Accuracy, M::Inc, U::PercentPoints, TM::ATTACK, C::DualWielding),
        ("damage_vs_enemies_on_low_life_+%", K::Damage, M::Inc, U::PercentPoints, TM::NONE, C::EnemyLowLife),
        ("attack_damage_+%_vs_maimed_enemies", K::Damage, M::Inc, U::PercentPoints, TM::ATTACK, C::EnemyMaimed),
        ("knockback_chance_%_against_bleeding_enemies_with_hits", K::OnHitChance, M::Base, U::PercentPoints, TM::KNOCKBACK, C::EnemyBleeding),
        ("maim_bleeding_enemies_on_hit_%", K::OnHitChance, M::Base, U::PercentPoints, TM::ATTACK | TM::MAIM, C::EnemyBleeding),
        ("active_skill_knockback_distance_+%_final_while_dual_wielding", K::KnockbackDistance, M::More, U::PercentPoints, TM::ATTACK, C::DualWielding),
        ("attack_damage_vs_bleeding_enemies_+%", K::Damage, M::Inc, U::PercentPoints, TM::ATTACK, C::EnemyBleeding),
        ("critical_strike_chance_+%_vs_immobilised_enemies", K::CritChance, M::Inc, U::PercentPoints, TM::NONE, C::EnemyImmobilised),
        ("spell_damage_+%_while_you_have_arcane_surge", K::Damage, M::Inc, U::PercentPoints, TM::SPELL, C::ArcaneSurge),
        ("projectile_damage_+%_if_youve_dealt_melee_hit_recently", K::Damage, M::Inc, U::PercentPoints, TM::PROJECTILE, C::MeleeHitRecently),
        ("stun_threshold_+%_when_on_full_life", K::StunThreshold, M::Inc, U::PercentPoints, TM::NONE, C::OnFullLife),
        ("evasion_+%_if_hit_recently", K::Evasion, M::Inc, U::PercentPoints, TM::NONE, C::BeenHitRecently),
        ("armour_+%_if_have_been_hit_recently", K::Armour, M::Inc, U::PercentPoints, TM::NONE, C::BeenHitRecently),
        ("life_recovery_+%_from_flasks_while_on_low_life", K::FlaskRecovery, M::Inc, U::PercentPoints, TM::FLASK | TM::LIFE, C::OnLowLife),
        ("attack_speed_+%_if_used_flask_in_past_8_seconds", K::Speed, M::Inc, U::PercentPoints, TM::ATTACK, C::DuringFlask),
        ("surrounded_area_of_effect_+%", K::AreaOfEffect, M::Inc, U::PercentPoints, TM::NONE, C::WhileSurrounded),
        ("ancestral_boosted_attack_damage_+%", K::Damage, M::Inc, U::PercentPoints, TM::ATTACK, C::EmpoweredAttack),
        ("boosted_skills_damage_+%", K::Damage, M::Inc, U::PercentPoints, TM::NONE, C::EmpoweredAttack),
        ("ambushing_skill_damage_+%", K::Damage, M::Inc, U::PercentPoints, TM::NONE, C::EmpoweredAttack),
        ("damage_+%_against_enemies_with_fully_broken_armour", K::Damage, M::Inc, U::PercentPoints, TM::NONE, C::EnemyArmourBroken),
        ("spell_damage_+%_if_have_consumed_infusion_recently", K::Damage, M::Inc, U::PercentPoints, TM::SPELL, C::ConsumedInfusionRecently),
        ("skill_speed_+%_while_at_maximum_rage", K::Speed, M::Inc, U::PercentPoints, TM::NONE, C::AtMaxRage),
        ("movement_velocity_+%_when_on_low_life", K::Speed, M::Inc, U::PercentPoints, TM::MOVE, C::OnLowLife),
        ("projectile_damage_+%_vs_enemies_within_2m_distance", K::Damage, M::Inc, U::PercentPoints, TM::PROJECTILE, C::EnemyCloseRange),
        ("critical_hit_damage_bonus_+%_vs_enemies_within_2m_distance", K::CritMult, M::Base, U::PercentPoints, TM::PROJECTILE, C::EnemyCloseRange),
        ("elemental_damage_with_attack_skills_+%_if_used_flask_in_past_8_seconds", K::Damage, M::Inc, U::PercentPoints, TM::ATTACK | TM::ELEM, C::DuringFlask),
        ("attack_speed_+%_if_rare_or_unique_enemy_nearby", K::Speed, M::Inc, U::PercentPoints, TM::ATTACK, C::EnemyRareOrUnique),
        ("boosted_skills_%_chance_to_intimidate_on_hit", K::IntimidateChance, M::Base, U::PercentPoints, TM::NONE, C::EmpoweredAttack),
        ("effect_of_initimidate_applied_by_boosted_skills_+%", K::IntimidateEffect, M::Inc, U::PercentPoints, TM::NONE, C::EmpoweredAttack),
        ("movement_speed_penalty_+%_while_raising_shield", K::MovementSpeed, M::Inc, U::NegatedPercent, TM::NONE, C::RaisingShield),
        ("armour_+%_if_hit_enemy_with_melee_attack_recently", K::Armour, M::Inc, U::PercentPoints, TM::NONE, C::MeleeHitEnemyRecently),
        ("damage_+%_while_life_leeching", K::Damage, M::Inc, U::PercentPoints, TM::NONE, C::WhileLeeching),
        ("stone_skin_grants_attack_damage_+%_final_you_use_yourself", K::Damage, M::More, U::PercentPoints, TM::ATTACK, C::HasStoneSkin),
        ("stone_skin_grants_damage_taken_+%_final", K::DamageTaken, M::More, U::PercentPoints, TM::NONE, C::HasStoneSkin),
        ("stone_skin_grants_stun_threshold_+%_final", K::StunThreshold, M::More, U::PercentPoints, TM::NONE, C::HasStoneSkin),
        ("defend_with_%_armour_while_on_low_life", K::ArmourDefendPct, M::Override, U::PercentPoints, TM::NONE, C::OnLowLife),
        ("passive_tree_mace_damage_+%_final_vs_heavy_stunned_enemies", K::Damage, M::More, U::PercentPoints, TM::MACE, C::EnemyImmobilised),
        ("life_flask_recovery_amount_%_to_recover_instantly_while_on_low_life", K::FlaskInstantPct, M::Base, U::PercentPoints, TM::FLASK | TM::LIFE, C::OnLowLife),
        ("archon_grants_movement_speed_+%", K::MovementSpeed, M::Inc, U::PercentPoints, TM::NONE, C::ArchonActive),
        ("archon_grants_all_elemental_resistance_+%", K::Resist, M::Base, U::PercentPoints, TM::ELEM, C::ArchonActive),
        ("gain_X_guard_on_stun", K::GuardPool, M::Base, U::Flat, TM::NONE, C::StunnedEnemyRecently),
        ("gain_X_guard_on_heavy_stun", K::GuardPool, M::Base, U::Flat, TM::NONE, C::EnemyImmobilised),
        ("x%_of_armour_applies_to_elemental_damage_while_shapeshifted", K::ArmourAppliesToElem, M::Base, U::PercentPoints, TM::ELEM, C::Shapeshifted),
        ("maximum_rage_+_while_shapeshifted", K::MaxRage, M::Base, U::Flat, TM::NONE, C::Shapeshifted),
        ("damage_while_dual_wielding_+%", K::Damage, M::Inc, U::PercentPoints, TM::NONE, C::DualWielding),
        ("melee_damage_+%_at_close_range", K::Damage, M::Inc, U::PercentPoints, TM::MELEE, C::EnemyCloseRange),
        ("knight_damage_+%_final_when_there_is_exactly_one_rare_or_unique_enemy_in_your_presence", K::Damage, M::More, U::PercentPoints, TM::NONE, C::EnemyRareOrUnique),
        ("knight_damage_taken_+%_final_while_surrounded", K::DamageTaken, M::More, U::PercentPoints, TM::NONE, C::WhileSurrounded),
        ("skill_cost_+%_final_if_blue_support_count_highest", K::ManaCostEfficiency, M::More, U::NegatedPercent, TM::NONE, C::MajorityBlueSupports),
        ("evasion_rating_+_when_on_low_life", K::Evasion, M::Base, U::Flat, TM::NONE, C::OnLowLife),
        ("ailment_chance_+%_vs_rare_or_unique_enemy", K::AilmentChance, M::Inc, U::PercentPoints, TM::AILMENT, C::EnemyRareOrUnique),
        ("while_curse_is_50%_expired_curse_effect_+%", K::BuffEffect, M::Inc, U::PercentPoints, TM::CURSE, C::EnemyCursed),
        ("attack_damage_+%_while_ally_in_presence", K::Damage, M::Inc, U::PercentPoints, TM::ATTACK, C::HasAllyInPresence),
        ("damage_+%_while_in_presence_of_companion", K::Damage, M::Inc, U::PercentPoints, TM::NONE, C::CompanionInPresence),
        ("life_recovery_rate_while_in_presence_of_companion_+%", K::RecoveryRate, M::Inc, U::PercentPoints, TM::LIFE, C::CompanionInPresence),
    ];
    for (id, key, mode, unit, req, cond) in rows {
        reg.register_single(id, vec![mc(T::Player, key, mode, unit, req, cond)])?;
    }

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
        vec![m(
            T::Enemy,
            K::EnemyResist,
            M::Base,
            U::PercentPoints,
            TM::FIRE,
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
    #[rustfmt::skip]
    let rows = [
        ("add_%_maximum_energy_shield_to_stun_threshold", K::StunThreshold, M::Base, U::PercentPoints, TM::NONE, percent(SR::ThresholdEsPool)),
        ("add_%_maximum_energy_shield_to_ailment_threshold", K::AilmentThreshold, M::Base, U::PercentPoints, TM::NONE, percent(SR::ThresholdEsPool)),
        ("add_%_maximum_energy_shield_to_freeze_threshold", K::AilmentThreshold, M::Base, U::PercentPoints, TM::FREEZE, percent(SR::ThresholdEsPool)),
        ("evasion_rating_%_to_gain_as_armour", K::Armour, M::Base, U::PercentPoints, TM::NONE, percent(SR::Evasion)),
        ("attack_maximum_added_lightning_damage_%_of_maximum_mana", K::DamageMax, M::Base, U::PercentPoints, TM::ATTACK | TM::LIGHTNING, percent(SR::MaxMana)),
        ("damage_+%_with_shield_skills_per_2%_attack_block", K::Damage, M::Inc, U::PercentPoints, TM::SHIELD_SKILL, per(SR::BlockChance, 2.0)),
        ("gain_X_max_life_per_8_armour_on_equipped_helmet", K::Life, M::Base, U::Flat, TM::NONE, per(SR::HelmetArmour, 8.0)),
        ("evasion_rating_+%_while_you_have_energy_shield", K::Evasion, M::Inc, U::PercentPoints, TM::NONE, Tag::StatThresh { stat: SR::MaxEs, op: CmpOp::Gt, val: 0.0 }),
        ("spell_damage_+%_per_100_maximum_mana", K::Damage, M::Inc, U::PercentPoints, TM::SPELL, per(SR::MaxMana, 100.0)),
        ("evasion_rating_+_per_1_helmet_energy_shield", K::Evasion, M::Base, U::Flat, TM::NONE, per(SR::HelmetEs, 1.0)),
        ("maximum_energy_shield_+1_per_x_body_armour_evasion_rating", K::EnergyShield, M::Base, U::Flat, TM::NONE, Tag::InvPerStat { stat: SR::BodyEvasion }),
        ("attack_damage_+%_per_75_armour_or_evasion_on_shield", K::Damage, M::Inc, U::PercentPoints, TM::ATTACK, per(SR::ShieldArmourOrEvasion, 75.0)),
        ("charge_mastery_skill_speed_+%_with_frenzy_charges", K::Speed, M::Inc, U::PercentPoints, TM::NONE, positive(V::FrenzyCharges)),
        ("charge_mastery_crit_chance_+%_with_power_charges", K::CritChance, M::Inc, U::PercentPoints, TM::NONE, positive(V::PowerCharges)),
        ("wind_dancer_evasion_rating_+%_final_per_stage", K::Evasion, M::More, U::PercentPoints, TM::NONE, Tag::per_var(V::WindDancerStacks, 1.0)),
        ("scavenged_plating_armour_+%_final_per_stack", K::Armour, M::More, U::PercentPoints, TM::NONE, Tag::per_var(V::ScavengedPlatingStacks, 1.0)),
        ("trinity_damage_+%_final_to_grant_per_50_resonance", K::Damage, M::More, U::PercentPoints, TM::ELEM, Tag::per_var(V::TrinityResonance, 50.0)),
        ("gain_%_life_from_body_es", K::Life, M::Base, U::PercentPoints, TM::NONE, percent(SR::BodyEs)),
        ("unique_body_armour_maximum_energy_shield_override_is_%_of_strength", K::EnergyShield, M::Override, U::PercentPoints, TM::NONE, percent(SR::Strength)),
        ("base_life_regeneration_rate_per_minute_per_10_intelligence", K::LifeRegen, M::Base, U::PerMinute, TM::NONE, per(SR::Intelligence, 10.0)),
        ("trinity_skill_speed_+%_while_all_resonance_is_at_least_250_to_grant", K::Speed, M::Inc, U::PercentPoints, TM::NONE, Tag::VarThresh { var: V::TrinityResonance, op: CmpOp::Ge, val: 250.0 }),
        ("armour_+_from_%_strength_requirements_from_boots_gloves_helmets", K::Armour, M::Base, U::Flat, TM::NONE, percent(SR::BootsGlovesHelmetReqStr)),
        ("armour_+_per_1_spirit", K::Armour, M::Base, U::Flat, TM::NONE, per(SR::Spirit, 1.0)),
        ("armour_+_per_1_boots_energy_shield", K::Armour, M::Base, U::Flat, TM::NONE, per(SR::BootsEs, 1.0)),
        ("evasion_rating_+_per_1_armour_on_gloves", K::Evasion, M::Base, U::Flat, TM::NONE, per(SR::GlovesArmour, 1.0)),
        ("base_maximum_life_%_to_gain_as_maximum_ward", K::Ward, M::Base, U::Flat, TM::NONE, percent(SR::MaxLife)),
        ("mana_%_to_gain_as_armour", K::Armour, M::Base, U::Flat, TM::NONE, percent(SR::MaxMana)),
        ("regenerate_mana_equal_to_x%_of_life_per_minute", K::ManaRegen, M::Base, U::PerMinute, TM::NONE, percent(SR::MaxLife)),
        ("damage_+%_per_15_strength", K::Damage, M::Inc, U::PercentPoints, TM::NONE, per(SR::Strength, 15.0)),
        ("evasion_+%_per_10_intelligence", K::Evasion, M::Inc, U::PercentPoints, TM::NONE, per(SR::Intelligence, 10.0)),
        ("elemental_resistance_%_per_stackable_unique_jewel", K::Resist, M::Base, U::PercentPoints, TM::ELEM, Tag::per_var(V::GrandSpectrumCount, 1.0)),
        ("resist_all_elements_%_per_power_charge", K::Resist, M::Base, U::PercentPoints, TM::ELEM, Tag::per_var(V::PowerCharges, 1.0)),
        ("lich_mana_cost_+%_final_if_you_have_no_energy_shield", K::ManaCostEfficiency, M::More, U::NegatedPercent, TM::NONE, Tag::StatThresh { stat: SR::MaxEs, op: CmpOp::Le, val: 0.0 }),
        ("defend_with_%_of_armour_while_not_on_low_energy_shield", K::ArmourDefendPct, M::Override, U::PercentPoints, TM::NONE, Tag::StatThresh { stat: SR::MaxEs, op: CmpOp::Gt, val: 0.0 }),
        ("mana_regeneration_rate_+%_if_enemy_shocked_recently", K::ManaRegen, M::Inc, U::PercentPoints, TM::NONE, positive(V::EnemyElementalAilments)),
        ("energy_shield_+_per_8_helmet_armour", K::EnergyShield, M::Base, U::Flat, TM::NONE, per(SR::HelmetArmour, 8.0)),
        ("damage_+%_per_1%_block_chance", K::Damage, M::Inc, U::PercentPoints, TM::NONE, per(SR::BlockChance, 1.0)),
    ];
    for (id, key, mode, unit, req, tag) in rows {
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
        ("fire_damage_+%_per_rage", K::Damage, TM::FIRE, V::Rage, 1.0, None),
        ("energy_shield_recharge_rate_+%_per_5%_missing_energy_shield", K::EsRechargeRate, TM::NONE, V::MissingEnergyShieldPct, 5., None),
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
        ("elemental_damage_+%_if_enemy_chilled_recently", TM::ELEM),
        ("elemental_damage_+%_if_enemy_ignited_recently", TM::ELEM),
        ("elemental_damage_+%_if_enemy_shocked_recently", TM::ELEM),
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
    for id in [
        "archmage_max_mana_permyriad_to_add_to_non_channelled_spell_mana_cost",
        "pyromantic_pact_max_mana_permyriad_to_add_to_non_channelled_spell_mana_cost",
    ] {
        reg.register_single(
            id,
            vec![mt(
                T::Player,
                K::ManaCostEfficiency,
                M::Inc,
                U::Permyriad,
                TM::SPELL,
                vec![Tag::Scale(-1.0)],
            )],
        )?;
    }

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
        ("apply_debilitate_on_hit_while_emerald_sapphire_socketed", K::DamageTaken, M::More, -10., C::HasEmeraldSapphire),
        ("warcries_debilitate_enemies_for_1_second", K::DamageTaken, M::More, -10., C::UsedWarcryRecently),
        ("blind_reflected_to_self", K::Accuracy, M::More, -20., C::EnemyBlinded),
        ("enemies_you_curse_have_15%_hinder", K::SlowPotency, M::Base, 15., C::EnemyCursed),
        ("igneous_shield_gain_endurance_charge_on_block", K::ChargeGenChance, M::Base, 100., C::BlockedRecently),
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
                        Tag::Cond(C::EmpoweredAttack, false),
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
    reg.register_single(
        "local_unique_flask_life_loss_%_per_minute_while_you_have_no_runic_ward_during_flask_effect",
        vec![EffectOp::Mod {
            target: T::Player,
            key: K::LifeRegenPct,
            mode: M::Base,
            unit: U::PerMinute,
            req: TM::NONE,
            exc: TM::NONE,
            expr: ValueExpr::Scale {
                slot: 0,
                factor: -1.0,
            },
            tags: vec![
                Tag::Cond(C::DuringFlask, false),
                Tag::Cond(C::WhileMissingWard, false),
            ],
        }],
    )?;

    Ok(())
}
