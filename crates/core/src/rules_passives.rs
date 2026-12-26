//! Passive tree & global defence/offence stat bindings using orthogonal `ModKey + TagMask + ModTag`.
//! Zero per-stat calc branches; `PerStat`/`InvPerStat`/`StatThresh` handle all cross-stat scaling.

use crate::rules::{
    AggMode as M, BindingRegistry, CmpOp, ConditionKey as C, EffectOp, FlagId as F, ModKey as K,
    ModTag as Tag, ScenarioVar as V, StatRef as SR, TagMask as TM, TargetSel as T, UnitKind as U,
};
use crate::rules_items::{m, mc, mflag, mt, reg_all};
use crate::types::DamageType as D;

pub(crate) fn register_passive_and_defence_rules(reg: &mut BindingRegistry) -> Result<(), String> {
    for id in [
        "display_passive_attribute_text",
        "display_travellers_wisdom_extra_attribute_options",
        "consecrated_ground_while_stationary_radius",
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
        ("base_stun_recovery_+%", K::SelfAilmentDuration, M::Inc, U::NegatedPercent, TM::NONE),
        ("deflection_rating_+%", K::DeflectionFromEvasion, M::Inc, U::PercentPoints, TM::NONE),
        ("additional_maximum_block_%", K::MaxBlock, M::Cap, U::PercentPoints, TM::NONE),
        ("shield_evasion_rating_+%", K::SlotEvasionPct, M::Base, U::PercentPoints, TM::SHIELD),
        ("maximum_energy_shield_from_body_armour_+%", K::SlotEsPct, M::Base, U::PercentPoints, TM::BODY_ARMOUR),
        ("chill_effectiveness_on_self_+%", K::SelfAilmentDuration, M::Inc, U::PercentPoints, TM::CHILL),
        ("ignite_effect_on_self_+%", K::SelfAilmentDuration, M::Inc, U::PercentPoints, TM::IGNITE),
        ("shocked_effect_on_self_+%", K::SelfAilmentDuration, M::Inc, U::PercentPoints, TM::SHOCK),
        ("self_elemental_status_duration_-%", K::SelfAilmentDuration, M::Inc, U::NegatedPercent, TM::ELEM),
        ("physical_damage_taken_recouped_as_life_%", K::LifeRecoup, M::Base, U::PercentPoints, TM::PHYS),
        ("physical_damage_prevented_recouped_as_life_%", K::LifeRecoup, M::Base, U::PercentPoints, TM::PHYS),
        ("recoup_%_elemental_damage_as_energy_shield", K::LifeRecoup, M::Base, U::PercentPoints, TM::ES | TM::ELEM),
        ("recoup_speed_+%", K::LifeRecoup, M::Inc, U::PercentPoints, TM::NONE),
        ("base_mana_leech_amount_+%", K::LifeLeechAmount, M::Inc, U::PercentPoints, TM::MANA),
        ("life_recovery_rate_+%", K::LifeRegen, M::Inc, U::PercentPoints, TM::LIFE),
        ("mana_recovery_rate_+%", K::ManaRecoveryRate, M::Inc, U::PercentPoints, TM::MANA),
        ("energy_shield_gained_on_block", K::BlockRecovery, M::Base, U::Flat, TM::ES),
        ("flask_mana_to_recover_+%", K::FlaskRecovery, M::Inc, U::PercentPoints, TM::FLASK | TM::MANA),
        ("flask_life_to_recover_+%", K::FlaskRecovery, M::Inc, U::PercentPoints, TM::FLASK | TM::LIFE),
        ("flask_life_and_mana_to_recover_+%", K::FlaskRecovery, M::Inc, U::PercentPoints, TM::FLASK),
        ("life_flask_charges_gained_+%", K::FlaskRecovery, M::Inc, U::PercentPoints, TM::FLASK | TM::LIFE),
        ("mana_flask_charges_gained_+%", K::FlaskRecovery, M::Inc, U::PercentPoints, TM::FLASK | TM::MANA),
        ("flask_mana_charges_used_+%", K::FlaskRecovery, M::Inc, U::PercentPoints, TM::FLASK | TM::MANA),
        ("flask_duration_+%", K::FlaskRecovery, M::Inc, U::PercentPoints, TM::FLASK),
        ("guard_flask_effect_+%", K::FlaskRecovery, M::Inc, U::PercentPoints, TM::FLASK),
        ("charm_effect_+%", K::CharmUtility, M::Inc, U::PercentPoints, TM::CHARM),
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
        ("chance_%_to_create_additional_remnant", K::RemnantEffect, M::Inc, U::PercentPoints, TM::NONE),
        ("parried_magnitude_+%", K::ParryEffect, M::Inc, U::PercentPoints, TM::NONE),
        ("base_gain_x_rage_on_hit", K::RageOnHit, M::Base, U::Flat, TM::NONE),
        ("gain_max_rage_on_rage_gain_from_hit_%_chance", K::RageOnHit, M::Inc, U::PercentPoints, TM::NONE),
        ("maim_on_hit_%", K::SlowPotency, M::Base, U::PercentPoints, TM::NONE),
        ("restore_life_and_mana_on_warcry_%", K::WarcryRecoveryPct, M::Base, U::PercentPoints, TM::WARCRY),
        ("chance_to_not_consume_infusion_%", K::ComboInfusionBonus, M::Base, U::PercentPoints, TM::NONE),
        ("ancestral_boosted_area_of_effect_+%", K::AreaOfEffect, M::Inc, U::PercentPoints, TM::NONE),
        ("armour_break_taken_+%", K::ArmourBreakAmount, M::Inc, U::PercentPoints, TM::NONE),
        ("armour_break_+%_on_critical_strikes", K::ArmourBreakAmount, M::Inc, U::PercentPoints, TM::NONE),
        ("non_damaging_ailment_effect_+%_on_self", K::SelfAilmentDuration, M::Inc, U::PercentPoints, TM::AILMENT),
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
        ("breach_flame_life_leech_%", K::LifeLeechAmount, M::Base, U::PercentPoints, TM::LIFE),
        ("breach_flame_mana_leech_%", K::LifeLeechAmount, M::Base, U::PercentPoints, TM::MANA),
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
        ("mana_regeneration_rate_+%_per_10%_missing_mana", K::ManaRegen, M::Inc, U::PercentPoints, TM::NONE),
        ("life_recovery_rate_+%_per_5%_missing_life", K::LifeRegen, M::Inc, U::PercentPoints, TM::NONE),
        ("missing_life_%_gained_as_life_before_hit", K::LifeRegen, M::Base, U::PercentPoints, TM::NONE),
        ("damage_+%_per_different_warcry_used_recently", K::Damage, M::Inc, U::PercentPoints, TM::NONE),
        ("attack_speed_+%_per_attack_used_recently_up_to_12%", K::Speed, M::Inc, U::PercentPoints, TM::ATTACK),
        ("sword_notable_attack_speed_+%_per_enemy_killed_recently_with_cap", K::Speed, M::Inc, U::PercentPoints, TM::ATTACK | TM::SWORD),
        ("sword_notable_area_of_effect_+%_per_enemy_killed_recently_with_cap", K::AreaOfEffect, M::Inc, U::PercentPoints, TM::SWORD),
        ("marked_enemy_accuracy_rating_+%", K::Evasion, M::Inc, U::NegatedPercent, TM::MARK),
        ("enemies_you_blind_have_critical_strike_chance_+%", K::CritDamageReduction, M::Base, U::NegatedPercent, TM::BLIND),
        ("defend_with_%_of_armour_against_critical_hits", K::CritDamageReduction, M::Base, U::PercentPoints, TM::NONE),
        ("attacks_chance_to_maim_on_hit_%", K::SlowPotency, M::Base, U::PercentPoints, TM::ATTACK),
        ("skill_time_of_need_gain_x_life", K::LifeRegen, M::Base, U::Flat, TM::NONE),
        ("ward_remnants_gain_per_globe", K::Ward, M::Base, U::Flat, TM::NONE),
        ("mana_remnants_mana_gain_per_globe", K::ManaRemnantGain, M::Base, U::Flat, TM::MANA),
        ("skill_base_ghost_dance_grants_%_evasion_as_es_regeneration_per_minute_if_have_lost_ghost_dance_shroud_recently", K::EsRegenFromEvasion, M::Base, U::PerMinute, TM::ES),
    ])?;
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
    reg.register_single(
        "boosted_skills_%_chance_to_intimidate_on_hit",
        vec![mc(
            T::Player,
            K::IntimidateChance,
            M::Base,
            U::PercentPoints,
            TM::NONE,
            C::EmpoweredAttack,
        )],
    )?;
    reg.register_single(
        "effect_of_initimidate_applied_by_boosted_skills_+%",
        vec![mc(
            T::Player,
            K::IntimidateEffect,
            M::Inc,
            U::PercentPoints,
            TM::NONE,
            C::EmpoweredAttack,
        )],
    )?;
    reg.register_single(
        "boosted_skills_grant_onslaught_on_killing_blow_for_x_ms",
        vec![
            EffectOp::Mod {
                target: T::Player,
                key: K::Speed,
                mode: M::Inc,
                unit: U::PercentPoints,
                req: TM::NONE,
                exc: TM::NONE,
                expr: crate::rules::ValueExpr::Const(20.0),
                tags: vec![
                    Tag::Cond(C::EmpoweredAttack, false),
                    Tag::Cond(C::KilledRecently, false),
                ],
            },
            EffectOp::Mod {
                target: T::Player,
                key: K::MovementSpeed,
                mode: M::Inc,
                unit: U::PercentPoints,
                req: TM::NONE,
                exc: TM::NONE,
                expr: crate::rules::ValueExpr::Const(10.0),
                tags: vec![
                    Tag::Cond(C::EmpoweredAttack, false),
                    Tag::Cond(C::KilledRecently, false),
                ],
            },
        ],
    )?;

    // Real Companion / Ally-in-Presence Gain-as-Extra-Element & Tactician Rally Aura
    for &(id, tgt, el) in &[
        ("companion_%_damage_as_fire", T::Minion, D::Fire),
        ("companion_%_damage_as_cold", T::Minion, D::Cold),
        ("companion_%_damage_as_lightning", T::Minion, D::Lightning),
        ("companion_%_damage_as_chaos", T::Minion, D::Chaos),
        (
            "allies_in_presence_non_skill_base_all_damage_%_to_gain_as_fire",
            T::AlliesInPresence,
            D::Fire,
        ),
        (
            "allies_in_presence_non_skill_base_all_damage_%_to_gain_as_cold",
            T::AlliesInPresence,
            D::Cold,
        ),
        (
            "allies_in_presence_non_skill_base_all_damage_%_to_gain_as_lightning",
            T::AlliesInPresence,
            D::Lightning,
        ),
        (
            "allies_in_presence_non_skill_base_all_damage_%_to_gain_as_chaos",
            T::AlliesInPresence,
            D::Chaos,
        ),
    ] {
        reg.register_single(
            id,
            vec![EffectOp::ConvertOrGain {
                target: tgt,
                req: TM::NONE,
                exc: TM::NONE,
                from: None,
                to: el,
                pct_slot: 0,
                is_gain: true,
                tags: vec![],
            }],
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
    // Conditional movement/armour passives (strictly false by default)
    reg.register_single(
        "movement_speed_penalty_+%_while_raising_shield",
        vec![mc(
            T::Player,
            K::MovementSpeed,
            M::Inc,
            U::NegatedPercent,
            TM::NONE,
            C::RaisingShield,
        )],
    )?;
    reg.register_single(
        "armour_+%_if_hit_enemy_with_melee_attack_recently",
        vec![mc(
            T::Player,
            K::Armour,
            M::Inc,
            U::PercentPoints,
            TM::NONE,
            C::MeleeHitEnemyRecently,
        )],
    )?;

    // Multi-op attributes, dual resistances, non-damaging ailments, and cross-stat thresholds (Family 3)
    reg.register_single(
        "all_attributes_+%",
        vec![
            m(T::Player, K::Strength, M::Inc, U::PercentPoints, TM::NONE),
            m(T::Player, K::Dexterity, M::Inc, U::PercentPoints, TM::NONE),
            m(
                T::Player,
                K::Intelligence,
                M::Inc,
                U::PercentPoints,
                TM::NONE,
            ),
        ],
    )?;
    for &(id, t1, t2) in &[
        ("fire_and_cold_damage_resistance_%", TM::FIRE, TM::COLD),
        (
            "fire_and_lightning_damage_resistance_%",
            TM::FIRE,
            TM::LIGHTNING,
        ),
        (
            "cold_and_lightning_damage_resistance_%",
            TM::COLD,
            TM::LIGHTNING,
        ),
    ] {
        reg.register_single(
            id,
            vec![
                m(T::Player, K::Resist, M::Base, U::PercentPoints, t1),
                m(T::Player, K::Resist, M::Base, U::PercentPoints, t2),
            ],
        )?;
    }
    reg.register_single(
        "additional_maximum_all_resistances_%",
        vec![
            m(T::Player, K::MaxResist, M::Base, U::PercentPoints, TM::ELEM),
            m(
                T::Player,
                K::MaxResist,
                M::Base,
                U::PercentPoints,
                TM::CHAOS,
            ),
        ],
    )?;
    reg.register_single(
        "non_damaging_ailment_effect_+%",
        vec![
            m(
                T::Player,
                K::AilmentEffect,
                M::Inc,
                U::PercentPoints,
                TM::CHILL,
            ),
            m(
                T::Player,
                K::AilmentEffect,
                M::Inc,
                U::PercentPoints,
                TM::SHOCK,
            ),
        ],
    )?;
    reg.register_single(
        "witchhunter_armour_evasion_+%_final",
        vec![
            m(T::Player, K::Armour, M::More, U::PercentPoints, TM::NONE),
            m(T::Player, K::Evasion, M::More, U::PercentPoints, TM::NONE),
        ],
    )?;
    reg.register_single(
        "armour_evasion_+%_while_leeching",
        vec![
            mc(
                T::Player,
                K::Armour,
                M::Inc,
                U::PercentPoints,
                TM::NONE,
                C::WhileLeeching,
            ),
            mc(
                T::Player,
                K::Evasion,
                M::Inc,
                U::PercentPoints,
                TM::NONE,
                C::WhileLeeching,
            ),
        ],
    )?;
    reg.register_single(
        "you_and_allies_in_presence_attack_speed_+%",
        vec![
            m(T::Player, K::Speed, M::Inc, U::PercentPoints, TM::ATTACK),
            m(
                T::AlliesInPresence,
                K::Speed,
                M::Inc,
                U::PercentPoints,
                TM::ATTACK,
            ),
        ],
    )?;
    for &(id, key, req, stat) in &[
        (
            "add_%_maximum_energy_shield_to_stun_threshold",
            K::StunThreshold,
            TM::NONE,
            SR::ThresholdEsPool,
        ),
        (
            "add_%_maximum_energy_shield_to_ailment_threshold",
            K::AilmentThreshold,
            TM::NONE,
            SR::ThresholdEsPool,
        ),
        (
            "add_%_maximum_energy_shield_to_freeze_threshold",
            K::AilmentThreshold,
            TM::FREEZE,
            SR::ThresholdEsPool,
        ),
        (
            "evasion_rating_%_to_gain_as_armour",
            K::Armour,
            TM::NONE,
            SR::Evasion,
        ),
        (
            "attack_maximum_added_lightning_damage_%_of_maximum_mana",
            K::DamageMax,
            TM::ATTACK | TM::LIGHTNING,
            SR::MaxMana,
        ),
    ] {
        reg.register_single(
            id,
            vec![mt(
                T::Player,
                key,
                M::Base,
                U::PercentPoints,
                req,
                vec![Tag::PercentStat { stat, cap: None }],
            )],
        )?;
    }
    reg.register_single(
        "damage_+%_with_shield_skills_per_2%_attack_block",
        vec![mt(
            T::Player,
            K::Damage,
            M::Inc,
            U::PercentPoints,
            TM::SHIELD_SKILL,
            vec![Tag::PerStat {
                stat: SR::BlockChance,
                div: 2.0,
                cap: None,
            }],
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
        "gain_X_max_life_per_8_armour_on_equipped_helmet",
        vec![mt(
            T::Player,
            K::Life,
            M::Base,
            U::Flat,
            TM::NONE,
            vec![Tag::PerStat {
                stat: SR::HelmetArmour,
                div: 8.0,
                cap: None,
            }],
        )],
    )?;

    reg.register_single(
        "shield_armour_evasion_energy_shield_+%",
        vec![
            m(
                T::Player,
                K::SlotArmourPct,
                M::Base,
                U::PercentPoints,
                TM::SHIELD,
            ),
            m(
                T::Player,
                K::SlotEvasionPct,
                M::Base,
                U::PercentPoints,
                TM::SHIELD,
            ),
            m(
                T::Player,
                K::SlotEsPct,
                M::Base,
                U::PercentPoints,
                TM::SHIELD,
            ),
        ],
    )?;

    // Cross-stat scaling via generic ModTags (zero calc.rs / survival.rs special cases!)
    reg.register_single(
        "evasion_rating_+%_while_you_have_energy_shield",
        vec![mt(
            T::Player,
            K::Evasion,
            M::Inc,
            U::PercentPoints,
            TM::NONE,
            vec![Tag::StatThresh {
                stat: SR::MaxEs,
                op: CmpOp::Gt,
                val: 0.0,
            }],
        )],
    )?;
    reg.register_single(
        "spell_damage_+%_per_100_maximum_mana",
        vec![mt(
            T::Player,
            K::Damage,
            M::Inc,
            U::PercentPoints,
            TM::SPELL,
            vec![Tag::PerStat {
                stat: SR::MaxMana,
                div: 100.0,
                cap: None,
            }],
        )],
    )?;
    reg.register_single(
        "evasion_rating_+_per_1_helmet_energy_shield",
        vec![mt(
            T::Player,
            K::Evasion,
            M::Base,
            U::Flat,
            TM::NONE,
            vec![Tag::PerStat {
                stat: SR::HelmetEs,
                div: 1.0,
                cap: None,
            }],
        )],
    )?;
    reg.register_single(
        "maximum_energy_shield_+1_per_x_body_armour_evasion_rating",
        vec![mt(
            T::Player,
            K::EnergyShield,
            M::Base,
            U::Flat,
            TM::NONE,
            vec![Tag::InvPerStat {
                stat: SR::BodyEvasion,
            }],
        )],
    )?;
    reg.register_single(
        "attack_damage_+%_per_75_armour_or_evasion_on_shield",
        vec![mt(
            T::Player,
            K::Damage,
            M::Inc,
            U::PercentPoints,
            TM::ATTACK,
            vec![Tag::PerStat {
                stat: SR::ShieldArmourOrEvasion,
                div: 75.0,
                cap: None,
            }],
        )],
    )?;

    // Buff & Charge Regulation native stats (driven by ModStore tags, zero resolve.rs whitelist!)
    reg.register_single(
        "charge_mastery_skill_speed_+%_with_frenzy_charges",
        vec![mt(
            T::Player,
            K::Speed,
            M::Inc,
            U::PercentPoints,
            TM::NONE,
            vec![Tag::VarThresh {
                var: V::FrenzyCharges,
                op: CmpOp::Gt,
                val: 0.0,
            }],
        )],
    )?;
    reg.register_single(
        "charge_mastery_crit_chance_+%_with_power_charges",
        vec![mt(
            T::Player,
            K::CritChance,
            M::Inc,
            U::PercentPoints,
            TM::NONE,
            vec![Tag::VarThresh {
                var: V::PowerCharges,
                op: CmpOp::Gt,
                val: 0.0,
            }],
        )],
    )?;
    reg.register_single(
        "charge_mastery_armour_evasion_energy_shield_+%_final_with_endurance_charges",
        vec![
            mt(
                T::Player,
                K::Armour,
                M::More,
                U::PercentPoints,
                TM::NONE,
                vec![Tag::VarThresh {
                    var: V::EnduranceCharges,
                    op: CmpOp::Gt,
                    val: 0.0,
                }],
            ),
            mt(
                T::Player,
                K::Evasion,
                M::More,
                U::PercentPoints,
                TM::NONE,
                vec![Tag::VarThresh {
                    var: V::EnduranceCharges,
                    op: CmpOp::Gt,
                    val: 0.0,
                }],
            ),
            mt(
                T::Player,
                K::EnergyShield,
                M::More,
                U::PercentPoints,
                TM::NONE,
                vec![Tag::VarThresh {
                    var: V::EnduranceCharges,
                    op: CmpOp::Gt,
                    val: 0.0,
                }],
            ),
        ],
    )?;
    reg.register_single(
        "wind_dancer_evasion_rating_+%_final_per_stage",
        vec![mt(
            T::Player,
            K::Evasion,
            M::More,
            U::PercentPoints,
            TM::NONE,
            vec![Tag::PerVar {
                var: V::WindDancerStacks,
                div: 1.0,
                cap: None,
            }],
        )],
    )?;
    reg.register_single(
        "scavenged_plating_armour_+%_final_per_stack",
        vec![mt(
            T::Player,
            K::Armour,
            M::More,
            U::PercentPoints,
            TM::NONE,
            vec![Tag::PerVar {
                var: V::ScavengedPlatingStacks,
                div: 1.0,
                cap: None,
            }],
        )],
    )?;
    reg.register_single(
        "trinity_damage_+%_final_to_grant_per_50_resonance",
        vec![mt(
            T::Player,
            K::Damage,
            M::More,
            U::PercentPoints,
            TM::ELEM,
            vec![Tag::PerVar {
                var: V::TrinityResonance,
                div: 50.0,
                cap: None,
            }],
        )],
    )?;

    // Keystones & boolean flags
    for &(id, flag) in &[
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
        (
            "arrow_speed_additive_modifiers_also_apply_to_bow_damage",
            F::ArrowSpeedToBowDamage,
        ),
    ] {
        reg.register_single(id, vec![mflag(T::Player, flag, TM::NONE, vec![])])?;
    }
    // Stat-driven Blood Mage Crimson Power & Knight/Unique ES-from-Strength override
    reg.register_single(
        "gain_%_life_from_body_es",
        vec![mt(
            T::Player,
            K::Life,
            M::Base,
            U::PercentPoints,
            TM::NONE,
            vec![Tag::PercentStat {
                stat: SR::BodyEs,
                cap: None,
            }],
        )],
    )?;
    reg.register_single(
        "unique_body_armour_maximum_energy_shield_override_is_%_of_strength",
        vec![mt(
            T::Player,
            K::EnergyShield,
            M::Override,
            U::PercentPoints,
            TM::NONE,
            vec![Tag::PercentStat {
                stat: SR::Strength,
                cap: None,
            }],
        )],
    )?;
    reg.register_single(
        "minion_damage_+%_per_100_max_life",
        vec![mt(
            T::Minion,
            K::Damage,
            M::Inc,
            U::PercentPoints,
            TM::MINION,
            vec![Tag::PerStat {
                stat: SR::MinionMaxLife,
                div: 100.0,
                cap: None,
            }],
        )],
    )?;
    reg.register_single(
        "minion_critical_strike_chance_+%_per_100_max_life",
        vec![mt(
            T::Minion,
            K::CritChance,
            M::Inc,
            U::PercentPoints,
            TM::MINION,
            vec![Tag::PerStat {
                stat: SR::MinionMaxLife,
                div: 100.0,
                cap: None,
            }],
        )],
    )?;
    reg.register_single(
        "base_life_regeneration_rate_per_minute_per_10_intelligence",
        vec![mt(
            T::Player,
            K::LifeRegen,
            M::Base,
            U::PerMinute,
            TM::NONE,
            vec![Tag::PerStat {
                stat: SR::Intelligence,
                div: 10.0,
                cap: None,
            }],
        )],
    )?;

    // Minion & Companion stats (Family 2c)
    #[rustfmt::skip]
    reg_all(reg, T::Player, &[
        ("attack_damage_+%_while_ally_in_presence", K::Damage, M::Inc, U::PercentPoints, TM::ATTACK),
        ("damage_+%_while_in_presence_of_companion", K::Damage, M::Inc, U::PercentPoints, TM::NONE),
    ])?;
    #[rustfmt::skip]
    reg_all(reg, T::Minion, &[
        ("companion_damage_+%", K::Damage, M::Inc, U::PercentPoints, TM::MINION),
        ("companion_attack_speed_+%", K::Speed, M::Inc, U::PercentPoints, TM::MINION),
        ("companion_maximum_life_+%", K::Life, M::Inc, U::PercentPoints, TM::MINION),
        ("companion_movement_speed_%", K::Speed, M::Inc, U::PercentPoints, TM::MINION | TM::MOVE),
        ("companion_elemental_resistance_%", K::Resist, M::Base, U::PercentPoints, TM::MINION | TM::ELEM),
        ("companion_area_of_effect_+%", K::AreaOfEffect, M::Inc, U::PercentPoints, TM::MINION),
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

    // Dual-stat passives & dual attributes
    for &(id, k1, k2, mode, unit) in &[
        (
            "base_strength_and_dexterity",
            K::Strength,
            K::Dexterity,
            M::Base,
            U::Flat,
        ),
        (
            "base_dexterity_and_intelligence",
            K::Dexterity,
            K::Intelligence,
            M::Base,
            U::Flat,
        ),
        (
            "base_strength_and_intelligence",
            K::Strength,
            K::Intelligence,
            M::Base,
            U::Flat,
        ),
        (
            "additional_strength_and_dexterity",
            K::Strength,
            K::Dexterity,
            M::Base,
            U::Flat,
        ),
        (
            "additional_dexterity_and_intelligence",
            K::Dexterity,
            K::Intelligence,
            M::Base,
            U::Flat,
        ),
        (
            "additional_strength_and_intelligence",
            K::Strength,
            K::Intelligence,
            M::Base,
            U::Flat,
        ),
        (
            "evasion_and_physical_damage_reduction_rating_+%",
            K::Evasion,
            K::Armour,
            M::Inc,
            U::PercentPoints,
        ),
    ] {
        reg.register_single(
            id,
            vec![
                m(T::Player, k1, mode, unit, TM::NONE),
                m(T::Player, k2, mode, unit, TM::NONE),
            ],
        )?;
    }

    // Condition-gated passive modifiers
    for &(id, key, mode, req, cond) in &[
        (
            "empowered_attack_damage_+%",
            K::Damage,
            M::Inc,
            TM::ATTACK,
            C::EmpoweredAttack,
        ),
        (
            "damage_+%_to_rare_and_unique_enemies",
            K::Damage,
            M::Inc,
            TM::NONE,
            C::EnemyRareOrUnique,
        ),
        (
            "attack_damage_+%_vs_rare_or_unique_enemy",
            K::Damage,
            M::Inc,
            TM::ATTACK,
            C::EnemyRareOrUnique,
        ),
        (
            "ascendancy_assassin_damage_vs_rare_and_unique_enemies_+%_final",
            K::Damage,
            M::More,
            TM::NONE,
            C::EnemyRareOrUnique,
        ),
        (
            "damage_+%_vs_dazed_enemies",
            K::Damage,
            M::Inc,
            TM::NONE,
            C::EnemyDazed,
        ),
        (
            "attack_speed_while_dual_wielding_+%",
            K::Speed,
            M::Inc,
            TM::ATTACK,
            C::DualWielding,
        ),
        (
            "accuracy_rating_while_dual_wielding_+%",
            K::Accuracy,
            M::Inc,
            TM::ATTACK,
            C::DualWielding,
        ),
        (
            "damage_vs_enemies_on_low_life_+%",
            K::Damage,
            M::Inc,
            TM::NONE,
            C::EnemyLowLife,
        ),
        (
            "attack_damage_vs_bleeding_enemies_+%",
            K::Damage,
            M::Inc,
            TM::ATTACK,
            C::EnemyBleeding,
        ),
        (
            "critical_strike_chance_+%_vs_immobilised_enemies",
            K::CritChance,
            M::Inc,
            TM::NONE,
            C::EnemyImmobilised,
        ),
        (
            "spell_damage_+%_while_you_have_arcane_surge",
            K::Damage,
            M::Inc,
            TM::SPELL,
            C::ArcaneSurge,
        ),
        (
            "projectile_damage_+%_if_youve_dealt_melee_hit_recently",
            K::Damage,
            M::Inc,
            TM::PROJECTILE,
            C::MeleeHitRecently,
        ),
        (
            "stun_threshold_+%_when_on_full_life",
            K::StunThreshold,
            M::Inc,
            TM::NONE,
            C::OnFullLife,
        ),
        (
            "evasion_+%_if_hit_recently",
            K::Evasion,
            M::Inc,
            TM::NONE,
            C::BeenHitRecently,
        ),
        (
            "armour_+%_if_have_been_hit_recently",
            K::Armour,
            M::Inc,
            TM::NONE,
            C::BeenHitRecently,
        ),
        (
            "life_recovery_+%_from_flasks_while_on_low_life",
            K::FlaskRecovery,
            M::Inc,
            TM::FLASK | TM::LIFE,
            C::OnLowLife,
        ),
        (
            "attack_speed_+%_if_used_flask_in_past_8_seconds",
            K::Speed,
            M::Inc,
            TM::ATTACK,
            C::DuringFlask,
        ),
        (
            "surrounded_area_of_effect_+%",
            K::AreaOfEffect,
            M::Inc,
            TM::NONE,
            C::WhileSurrounded,
        ),
        (
            "ancestral_boosted_attack_damage_+%",
            K::Damage,
            M::Inc,
            TM::ATTACK,
            C::EmpoweredAttack,
        ),
        (
            "boosted_skills_damage_+%",
            K::Damage,
            M::Inc,
            TM::NONE,
            C::EmpoweredAttack,
        ),
        (
            "ambushing_skill_damage_+%",
            K::Damage,
            M::Inc,
            TM::NONE,
            C::EmpoweredAttack,
        ),
        (
            "damage_+%_against_enemies_with_fully_broken_armour",
            K::Damage,
            M::Inc,
            TM::NONE,
            C::EnemyArmourBroken,
        ),
        (
            "spell_damage_+%_if_have_consumed_infusion_recently",
            K::Damage,
            M::Inc,
            TM::SPELL,
            C::ConsumedInfusionRecently,
        ),
        (
            "skill_speed_+%_while_at_maximum_rage",
            K::Speed,
            M::Inc,
            TM::NONE,
            C::AtMaxRage,
        ),
        (
            "movement_velocity_+%_when_on_low_life",
            K::Speed,
            M::Inc,
            TM::MOVE,
            C::OnLowLife,
        ),
    ] {
        reg.register_single(
            id,
            vec![mc(T::Player, key, mode, U::PercentPoints, req, cond)],
        )?;
    }
    // Orthogonal Wave 2C accuracy & coverage bindings (zero engine branches)
    reg.register_single(
        "breach_flame_chaos_addition_%",
        vec![EffectOp::ConvertOrGain {
            target: T::Player,
            req: TM::NONE,
            exc: TM::NONE,
            from: None,
            to: crate::types::DamageType::Chaos,
            pct_slot: 0,
            is_gain: true,
            tags: vec![],
        }],
    )?;
    for (id, key, req, stat, div) in [
        (
            "energy_shield_+_per_8_helmet_armour",
            K::EnergyShield,
            TM::NONE,
            SR::HelmetArmour,
            8.0,
        ),
        (
            "damage_+%_per_1%_block_chance",
            K::Damage,
            TM::NONE,
            SR::BlockChance,
            1.0,
        ),
    ] {
        let mode = if key == K::EnergyShield {
            M::Base
        } else {
            M::Inc
        };
        let unit = if key == K::EnergyShield {
            U::Flat
        } else {
            U::PercentPoints
        };
        reg.register_single(
            id,
            vec![mt(
                T::Player,
                key,
                mode,
                unit,
                req,
                vec![Tag::PerStat {
                    stat,
                    div,
                    cap: None,
                }],
            )],
        )?;
    }
    for (id, key, req, var, div) in [
        (
            "physical_damage_+%_per_10_rage",
            K::Damage,
            TM::PHYS,
            V::Rage,
            10.0,
        ),
        ("fire_damage_+%_per_rage", K::Damage, TM::FIRE, V::Rage, 1.0),
    ] {
        reg.register_single(
            id,
            vec![mt(
                T::Player,
                key,
                M::Inc,
                U::PercentPoints,
                req,
                vec![Tag::PerVar {
                    var,
                    div,
                    cap: None,
                }],
            )],
        )?;
    }
    reg.register_single(
        "trinity_skill_speed_+%_while_all_resonance_is_at_least_250_to_grant",
        vec![mt(
            T::Player,
            K::Speed,
            M::Inc,
            U::PercentPoints,
            TM::NONE,
            vec![Tag::VarThresh {
                var: V::TrinityResonance,
                op: CmpOp::Ge,
                val: 250.0,
            }],
        )],
    )?;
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
                vec![Tag::VarThresh {
                    var: V::EnemyElementalAilments,
                    op: CmpOp::Gt,
                    val: 0.0,
                }],
            )],
        )?;
    }
    reg.register_single(
        "armour_and_evasion_on_low_life_+%",
        vec![
            mc(
                T::Player,
                K::Armour,
                M::Inc,
                U::PercentPoints,
                TM::NONE,
                C::OnLowLife,
            ),
            mc(
                T::Player,
                K::Evasion,
                M::Inc,
                U::PercentPoints,
                TM::NONE,
                C::OnLowLife,
            ),
        ],
    )?;
    reg.register_single(
        "damage_+%_while_life_leeching",
        vec![mc(
            T::Player,
            K::Damage,
            M::Inc,
            U::PercentPoints,
            TM::NONE,
            C::WhileLeeching,
        )],
    )?;
    // Wave 4: Beidat's Gaze/Hand/Will, Pain Attunement (PoE2 1.0), Chernobog's Pillar,
    // block overrides & luck, Str-req armour, negative elem pen, partial Lucky rolls,
    // close-range / flask / rare-nearby / presence resistance stats.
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
    reg.register_single(
        "keystone_pain_attunement",
        vec![EffectOp::Mod {
            target: T::Player,
            key: K::Damage,
            mode: M::More,
            expr: crate::rules::ValueExpr::Const(20.0),
            unit: U::PercentPoints,
            req: TM::NONE,
            exc: TM::NONE,
            tags: vec![
                Tag::Cond(C::OnLowLife, false),
                Tag::Cond(C::BeenHitRecently, false),
            ],
        }],
    )?;
    for (id, div) in [
        (
            "non_skill_all_damage_%_to_gain_as_fire_+_per_1%_attack_block_chance",
            1.0,
        ),
        (
            "non_skill_all_damage_%_to_gain_as_fire_+_per_2%_attack_block_chance",
            2.0,
        ),
    ] {
        reg.register_single(
            id,
            vec![EffectOp::ConvertOrGain {
                target: T::Player,
                req: TM::NONE,
                exc: TM::NONE,
                from: None,
                to: crate::types::DamageType::Fire,
                pct_slot: 0,
                is_gain: true,
                tags: vec![Tag::PerStat {
                    stat: SR::BlockChance,
                    div,
                    cap: None,
                }],
            }],
        )?;
    }
    reg.register_single(
        "maximum_block_chance_override",
        vec![m(
            T::Player,
            K::MaxBlock,
            M::Override,
            U::PercentPoints,
            TM::NONE,
        )],
    )?;
    reg.register_single(
        "base_block_chance_luck",
        vec![m(T::Player, K::BlockChanceLuck, M::Base, U::Flat, TM::NONE)],
    )?;
    reg.register_single(
        "armour_+_from_%_strength_requirements_from_boots_gloves_helmets",
        vec![mt(
            T::Player,
            K::Armour,
            M::Base,
            U::Flat,
            TM::NONE,
            vec![Tag::PercentStat {
                stat: SR::BootsGlovesHelmetReqStr,
                cap: None,
            }],
        )],
    )?;
    reg.register_single(
        "elemental_penetration_can_go_down_to_override",
        vec![m(
            T::Player,
            K::Flag(F::ElemPenBelowZero),
            M::Flag,
            U::Flat,
            TM::ELEM,
        )],
    )?;
    reg.register_single(
        "chance_for_extra_damage_roll_%",
        vec![m(
            T::Player,
            K::ExtraDamageRollChance,
            M::Base,
            U::PercentPoints,
            TM::NONE,
        )],
    )?;
    reg.register_single(
        "chance_for_extra_damage_roll_with_lightning_damage_%",
        vec![m(
            T::Player,
            K::ExtraDamageRollChance,
            M::Base,
            U::PercentPoints,
            TM::LIGHTNING,
        )],
    )?;
    for (id, key, mode, req, cond) in [
        (
            "projectile_damage_+%_vs_enemies_within_2m_distance",
            K::Damage,
            M::Inc,
            TM::PROJECTILE,
            C::EnemyCloseRange,
        ),
        (
            "critical_hit_damage_bonus_+%_vs_enemies_within_2m_distance",
            K::CritMult,
            M::Base,
            TM::PROJECTILE,
            C::EnemyCloseRange,
        ),
        (
            "elemental_damage_with_attack_skills_+%_if_used_flask_in_past_8_seconds",
            K::Damage,
            M::Inc,
            TM::ATTACK | TM::ELEM,
            C::DuringFlask,
        ),
        (
            "attack_speed_+%_if_rare_or_unique_enemy_nearby",
            K::Speed,
            M::Inc,
            TM::ATTACK,
            C::EnemyRareOrUnique,
        ),
    ] {
        reg.register_single(
            id,
            vec![mc(T::Player, key, mode, U::PercentPoints, req, cond)],
        )?;
    }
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
    reg.register_single(
        "enemies_in_presence_have_no_chaos_resistance",
        vec![m(
            T::Player,
            K::Flag(F::IgnoreEnemyRes),
            M::Flag,
            U::Flat,
            TM::CHAOS,
        )],
    )?;

    // Wave 4 Mainline B: Tri-color jewel triggers, Stolen Sight, Stone Skin, Tailwind,
    // Arc/Infusion, Soulless Form, Indomitable Will, Oasis, Sustainable Practices,
    // Doryani's Prototype, Dedication to Kitava, Barrier of Venarius, and PerStat/scaling passives.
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
        "apply_debilitate_on_hit_while_emerald_sapphire_socketed",
        vec![EffectOp::Mod {
            target: T::Player,
            key: K::DamageTaken,
            mode: M::More,
            unit: U::PercentPoints,
            req: TM::NONE,
            exc: TM::NONE,
            expr: crate::rules::ValueExpr::Const(-10.0),
            tags: vec![Tag::Cond(C::HasEmeraldSapphire, false)],
        }],
    )?;
    reg.register_single(
        "warcries_debilitate_enemies_for_1_second",
        vec![EffectOp::Mod {
            target: T::Player,
            key: K::DamageTaken,
            mode: M::More,
            unit: U::PercentPoints,
            req: TM::NONE,
            exc: TM::NONE,
            expr: crate::rules::ValueExpr::Const(-10.0),
            tags: vec![Tag::Cond(C::UsedWarcryRecently, false)],
        }],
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
        "you_have_stolen_sight_while_blind_enemy_in_your_presence",
        vec![
            EffectOp::Mod {
                target: T::Player,
                key: K::Accuracy,
                mode: M::More,
                unit: U::PercentPoints,
                req: TM::NONE,
                exc: TM::NONE,
                expr: crate::rules::ValueExpr::Const(20.0),
                tags: vec![Tag::Cond(C::EnemyBlinded, false)],
            },
            EffectOp::Mod {
                target: T::Player,
                key: K::Evasion,
                mode: M::More,
                unit: U::PercentPoints,
                req: TM::NONE,
                exc: TM::NONE,
                expr: crate::rules::ValueExpr::Const(20.0),
                tags: vec![Tag::Cond(C::EnemyBlinded, false)],
            },
            EffectOp::Mod {
                target: T::Player,
                key: K::CritChance,
                mode: M::Inc,
                unit: U::PercentPoints,
                req: TM::NONE,
                exc: TM::NONE,
                expr: crate::rules::ValueExpr::Const(30.0),
                tags: vec![Tag::Cond(C::EnemyBlinded, false)],
            },
        ],
    )?;
    reg.register_single(
        "blind_reflected_to_self",
        vec![EffectOp::Mod {
            target: T::Player,
            key: K::Accuracy,
            mode: M::More,
            unit: U::PercentPoints,
            req: TM::NONE,
            exc: TM::NONE,
            expr: crate::rules::ValueExpr::Const(-20.0),
            tags: vec![Tag::Cond(C::EnemyBlinded, false)],
        }],
    )?;
    // Gathering Winds (`gain_tailwind_stack_on_skill_use`): driven by ScenarioVar::TailwindStacks (cap 10).
    reg.register_single(
        "gain_tailwind_stack_on_skill_use",
        vec![
            EffectOp::Mod {
                target: T::Player,
                key: K::Speed,
                mode: M::Inc,
                unit: U::PercentPoints,
                req: TM::ATTACK,
                exc: TM::NONE,
                expr: crate::rules::ValueExpr::Const(2.0),
                tags: vec![Tag::PerVar {
                    var: V::TailwindStacks,
                    div: 1.0,
                    cap: Some(20.0),
                }],
            },
            EffectOp::Mod {
                target: T::Player,
                key: K::Speed,
                mode: M::Inc,
                unit: U::PercentPoints,
                req: TM::SPELL,
                exc: TM::NONE,
                expr: crate::rules::ValueExpr::Const(2.0),
                tags: vec![Tag::PerVar {
                    var: V::TailwindStacks,
                    div: 1.0,
                    cap: Some(20.0),
                }],
            },
            EffectOp::Mod {
                target: T::Player,
                key: K::MovementSpeed,
                mode: M::Inc,
                unit: U::PercentPoints,
                req: TM::NONE,
                exc: TM::NONE,
                expr: crate::rules::ValueExpr::Const(1.0),
                tags: vec![Tag::PerVar {
                    var: V::TailwindStacks,
                    div: 1.0,
                    cap: Some(10.0),
                }],
            },
            EffectOp::Mod {
                target: T::Player,
                key: K::Evasion,
                mode: M::Inc,
                unit: U::PercentPoints,
                req: TM::NONE,
                exc: TM::NONE,
                expr: crate::rules::ValueExpr::Const(10.0),
                tags: vec![Tag::PerVar {
                    var: V::TailwindStacks,
                    div: 1.0,
                    cap: Some(100.0),
                }],
            },
        ],
    )?;
    // Way of the Mountain / Stone Skin (explicit ConditionKey::HasStoneSkin toggle).
    reg.register_single(
        "stone_skin_grants_attack_damage_+%_final_you_use_yourself",
        vec![mc(
            T::Player,
            K::Damage,
            M::More,
            U::PercentPoints,
            TM::ATTACK,
            C::HasStoneSkin,
        )],
    )?;
    reg.register_single(
        "stone_skin_grants_damage_taken_+%_final",
        vec![mc(
            T::Player,
            K::DamageTaken,
            M::More,
            U::PercentPoints,
            TM::NONE,
            C::HasStoneSkin,
        )],
    )?;
    reg.register_single(
        "stone_skin_grants_stun_threshold_+%_final",
        vec![mc(
            T::Player,
            K::StunThreshold,
            M::More,
            U::PercentPoints,
            TM::NONE,
            C::HasStoneSkin,
        )],
    )?;
    // Oasis keystone: Cannot use Charms + 30% more Recovery from Flasks.
    reg.register_single(
        "keystone_oasis",
        vec![
            mflag(T::Player, F::CannotUseCharms, TM::NONE, vec![]),
            EffectOp::Mod {
                target: T::Player,
                key: K::FlaskRecovery,
                mode: M::More,
                unit: U::PercentPoints,
                req: TM::FLASK,
                exc: TM::NONE,
                expr: crate::rules::ValueExpr::Const(30.0),
                tags: vec![],
            },
        ],
    )?;
    // New real combat flags & direct scaling stats.
    reg_all(
        reg,
        T::Player,
        &[
            (
                "no_inherent_mana_regeneration",
                K::Flag(F::NoInherentManaRegen),
                M::Flag,
                U::Flat,
                TM::NONE,
            ),
            (
                "spirit_does_not_exist",
                K::Flag(F::SpiritDoesNotExist),
                M::Flag,
                U::Flat,
                TM::NONE,
            ),
            (
                "arcane_surge_mana_regen_modifier_on_you_applies_to_life_regen_instead",
                K::Flag(F::ArcaneSurgeToLifeRegen),
                M::Flag,
                U::Flat,
                TM::NONE,
            ),
            (
                "keystone_add_mana_to_thresholds_instead_of_energy_shield",
                K::Flag(F::IndomitableWill),
                M::Flag,
                U::Flat,
                TM::NONE,
            ),
            (
                "fully_broken_armour_and_sundered_armour_you_inflict_applies_to_all_damage",
                K::Flag(F::BrokenArmourAppliesToAll),
                M::Flag,
                U::Flat,
                TM::NONE,
            ),
            (
                "chaos_damage_can_shock",
                K::Flag(F::ChaosCanShock),
                M::Flag,
                U::Flat,
                TM::NONE,
            ),
            (
                "body_armour_grants_base_armour_applies_to_chaos_damage",
                K::Flag(F::ArmourAppliesToChaos),
                M::Flag,
                U::Flat,
                TM::NONE,
            ),
            (
                "enemies_in_presence_lightning_resist_equal_to_yours",
                K::Flag(F::EnemyLightningResEqualsYours),
                M::Flag,
                U::Flat,
                TM::LIGHTNING,
            ),
            (
                "lightning_resistance_does_not_apply_to_lighting_damage",
                K::Flag(F::NoLightningResForLightning),
                M::Flag,
                U::Flat,
                TM::NONE,
            ),
            (
                "crits_have_culling_strike",
                K::Flag(F::CritCullingStrike),
                M::Flag,
                U::Flat,
                TM::NONE,
            ),
            (
                "you_count_as_full_mana_while_on_low_mana",
                K::Flag(F::FullManaOnLowMana),
                M::Flag,
                U::Flat,
                TM::NONE,
            ),
            (
                "hits_ignore_enemy_monster_physical_damage_reduction_%_chance",
                K::IgnorePhysDrChance,
                M::Base,
                U::PercentPoints,
                TM::PHYS,
            ),
            (
                "elemental_damage_reduction_%_from_evasion_rating",
                K::ChaosDrFromEvasion,
                M::Base,
                U::PercentPoints,
                TM::ELEM,
            ),
            (
                "chronomancer_damage_taken_+%_final",
                K::DamageTaken,
                M::More,
                U::PercentPoints,
                TM::NONE,
            ),
            (
                "physical_attack_damage_taken_+",
                K::DamageTaken,
                M::Base,
                U::Flat,
                TM::PHYS,
            ),
            ("local_spirit", K::Spirit, M::Base, U::Flat, TM::NONE),
            (
                "base_cannot_be_chilled_or_frozen",
                K::SelfImmunity,
                M::Base,
                U::Flat,
                TM::CHILL | TM::FREEZE,
            ),
            (
                "immune_to_poison",
                K::SelfImmunity,
                M::Base,
                U::Flat,
                TM::POISON,
            ),
            (
                "body_armour_grants_unaffected_by_damaging_ailments",
                K::SelfImmunity,
                M::Base,
                U::Flat,
                TM::DAMAGING_AILMENT,
            ),
            (
                "body_armour_grants_x_base_fire_damage_resistance_%",
                K::Resist,
                M::Base,
                U::PercentPoints,
                TM::FIRE,
            ),
            (
                "body_armour_grants_x_base_self_critical_strike_multiplier_-%",
                K::CritDamageReduction,
                M::Base,
                U::PercentPoints,
                TM::NONE,
            ),
            (
                "melee_range_+_with_dagger",
                K::MeleeRange,
                M::Base,
                U::Flat,
                TM::MELEE | TM::DAGGER,
            ),
            (
                "support_tempered_valour_%_armour_to_apply_to_elemental_damage",
                K::ArmourAppliesToElem,
                M::Base,
                U::PercentPoints,
                TM::ELEM,
            ),
            (
                "support_tempered_valour_deflection_rating_%_of_evasion_rating",
                K::DeflectionFromEvasion,
                M::Base,
                U::PercentPoints,
                TM::NONE,
            ),
            (
                "skill_alchemists_boon_generate_x_charges_for_any_flask_per_minute",
                K::FlaskChargesPerMin,
                M::Base,
                U::PerMinute,
                TM::FLASK,
            ),
            (
                "support_herbalism_life_recovery_+%_from_life_flasks",
                K::FlaskRecovery,
                M::Inc,
                U::PercentPoints,
                TM::FLASK | TM::LIFE,
            ),
            (
                "energy_shield_from_helmet_+%",
                K::SlotEsPct,
                M::Base,
                U::PercentPoints,
                TM::HELMET,
            ),
            (
                "elemental_damage_taken_%_recouped_as_life",
                K::LifeRecoup,
                M::Base,
                U::PercentPoints,
                TM::NONE,
            ),
            (
                "number_of_additional_chains_for_spell_projectiles",
                K::ProjectileChains,
                M::Base,
                U::Flat,
                TM::SPELL,
            ),
            (
                "additional_critical_strike_chance_permyriad_with_herald_skills",
                K::BaseCritChance,
                M::Base,
                U::Permyriad,
                TM::HERALD,
            ),
            (
                "armour_break_damage_%_dealt_as_armour_break",
                K::ArmourBreakAmount,
                M::Inc,
                U::PercentPoints,
                TM::NONE,
            ),
            (
                "armour_break_physical_damage_%_dealt_as_armour_break",
                K::ArmourBreakAmount,
                M::Inc,
                U::PercentPoints,
                TM::PHYS,
            ),
            (
                "local_apply_X_armour_break_on_hit",
                K::ArmourBreakAmount,
                M::Base,
                U::Flat,
                TM::NONE,
            ),
            (
                "base_mana_cost_efficiency_+%_of_channelling_skills",
                K::ManaCostEfficiency,
                M::Inc,
                U::PercentPoints,
                TM::CHANNEL,
            ),
            (
                "base_thorns_critical_strike_chance",
                K::BaseCritChance,
                M::Base,
                U::PercentPoints,
                TM::THORNS,
            ),
            (
                "base_thorns_critical_strike_multiplier_+",
                K::CritMult,
                M::Base,
                U::PercentPoints,
                TM::THORNS,
            ),
            (
                "hinder_duration_+%",
                K::SlowPotency,
                M::Inc,
                U::PercentPoints,
                TM::NONE,
            ),
            (
                "abyssal_wasting_also_blinds",
                K::Flag(F::BlindOnHit),
                M::Flag,
                U::Flat,
                TM::NONE,
            ),
        ],
    )?;
    // Non-damaging ailment effect with crits (Chill & Shock).
    reg.register_single(
        "non_damaging_ailment_effect_+%_with_critical_strikes",
        vec![
            m(
                T::Player,
                K::CritAilmentEffect,
                M::Inc,
                U::PercentPoints,
                TM::CHILL,
            ),
            m(
                T::Player,
                K::CritAilmentEffect,
                M::Inc,
                U::PercentPoints,
                TM::SHOCK,
            ),
        ],
    )?;
    // PerStat / PercentStat / StatThresh / PerVar scaling rules.
    for (id, key, mode, unit, req, tag) in [
        (
            "armour_+_per_1_spirit",
            K::Armour,
            M::Base,
            U::Flat,
            TM::NONE,
            Tag::PerStat {
                stat: SR::Spirit,
                div: 1.0,
                cap: None,
            },
        ),
        (
            "armour_+_per_1_boots_energy_shield",
            K::Armour,
            M::Base,
            U::Flat,
            TM::NONE,
            Tag::PerStat {
                stat: SR::BootsEs,
                div: 1.0,
                cap: None,
            },
        ),
        (
            "evasion_rating_+_per_1_armour_on_gloves",
            K::Evasion,
            M::Base,
            U::Flat,
            TM::NONE,
            Tag::PerStat {
                stat: SR::GlovesArmour,
                div: 1.0,
                cap: None,
            },
        ),
        (
            "base_maximum_life_%_to_gain_as_maximum_ward",
            K::Ward,
            M::Base,
            U::Flat,
            TM::NONE,
            Tag::PercentStat {
                stat: SR::MaxLife,
                cap: None,
            },
        ),
        (
            "mana_%_to_gain_as_armour",
            K::Armour,
            M::Base,
            U::Flat,
            TM::NONE,
            Tag::PercentStat {
                stat: SR::MaxMana,
                cap: None,
            },
        ),
        (
            "regenerate_mana_equal_to_x%_of_life_per_minute",
            K::ManaRegen,
            M::Base,
            U::PerMinute,
            TM::NONE,
            Tag::PercentStat {
                stat: SR::MaxLife,
                cap: None,
            },
        ),
        (
            "damage_+%_per_15_strength",
            K::Damage,
            M::Inc,
            U::PercentPoints,
            TM::NONE,
            Tag::PerStat {
                stat: SR::Strength,
                div: 15.0,
                cap: None,
            },
        ),
        (
            "evasion_+%_per_10_intelligence",
            K::Evasion,
            M::Inc,
            U::PercentPoints,
            TM::NONE,
            Tag::PerStat {
                stat: SR::Intelligence,
                div: 10.0,
                cap: None,
            },
        ),
        (
            "elemental_resistance_%_per_stackable_unique_jewel",
            K::Resist,
            M::Base,
            U::PercentPoints,
            TM::ELEM,
            Tag::PerVar {
                var: V::GrandSpectrumCount,
                div: 1.0,
                cap: None,
            },
        ),
        (
            "resist_all_elements_%_per_power_charge",
            K::Resist,
            M::Base,
            U::PercentPoints,
            TM::ELEM,
            Tag::PerVar {
                var: V::PowerCharges,
                div: 1.0,
                cap: None,
            },
        ),
        (
            "skills_gain_damage_+%_per_sockted_or_adjacent_red_support_gem",
            K::Damage,
            M::Inc,
            U::PercentPoints,
            TM::NONE,
            Tag::PerVar {
                var: V::RedSupportsSocketed,
                div: 1.0,
                cap: None,
            },
        ),
        (
            "skills_gain_skill_speed_+%_per_sockted_or_adjacent_green_support_gem",
            K::Speed,
            M::Inc,
            U::PercentPoints,
            TM::NONE,
            Tag::PerVar {
                var: V::GreenSupportsSocketed,
                div: 1.0,
                cap: None,
            },
        ),
        (
            "skills_gain_critical_strike_chance_+%_per_sockted_or_adjacent_blue_support_gem",
            K::CritChance,
            M::Inc,
            U::PercentPoints,
            TM::NONE,
            Tag::PerVar {
                var: V::BlueSupportsSocketed,
                div: 1.0,
                cap: None,
            },
        ),
        (
            "cast_speed_+%_per_num_unique_spells_cast_in_last_8_seconds",
            K::Speed,
            M::Inc,
            U::PercentPoints,
            TM::SPELL,
            Tag::PerVar {
                var: V::UniqueSpellsCastRecently,
                div: 1.0,
                cap: None,
            },
        ),
        (
            "damage_+%_per_active_curse_on_self",
            K::Damage,
            M::Inc,
            U::PercentPoints,
            TM::NONE,
            Tag::PerVar {
                var: V::SelfCurses,
                div: 1.0,
                cap: None,
            },
        ),
        (
            "lich_mana_cost_+%_final_if_you_have_no_energy_shield",
            K::ManaCostEfficiency,
            M::More,
            U::NegatedPercent,
            TM::NONE,
            Tag::StatThresh {
                stat: SR::MaxEs,
                op: CmpOp::Le,
                val: 0.0,
            },
        ),
        (
            "defend_with_%_of_armour_while_not_on_low_energy_shield",
            K::ArmourDefendPct,
            M::Override,
            U::PercentPoints,
            TM::NONE,
            Tag::StatThresh {
                stat: SR::MaxEs,
                op: CmpOp::Gt,
                val: 0.0,
            },
        ),
        (
            "defend_with_%_armour_while_on_low_life",
            K::ArmourDefendPct,
            M::Override,
            U::PercentPoints,
            TM::NONE,
            Tag::Cond(C::OnLowLife, false),
        ),
        (
            "passive_tree_mace_damage_+%_final_vs_heavy_stunned_enemies",
            K::Damage,
            M::More,
            U::PercentPoints,
            TM::MACE,
            Tag::Cond(C::EnemyImmobilised, false),
        ),
        (
            "life_flask_recovery_amount_%_to_recover_instantly_while_on_low_life",
            K::FlaskInstantPct,
            M::Base,
            U::PercentPoints,
            TM::FLASK,
            Tag::Cond(C::OnLowLife, false),
        ),
        (
            "archon_grants_movement_speed_+%",
            K::MovementSpeed,
            M::Inc,
            U::PercentPoints,
            TM::NONE,
            Tag::Cond(C::ArchonActive, false),
        ),
        (
            "archon_grants_all_elemental_resistance_+%",
            K::Resist,
            M::Base,
            U::PercentPoints,
            TM::ELEM,
            Tag::Cond(C::ArchonActive, false),
        ),
        (
            "gain_X_guard_on_stun",
            K::GuardPool,
            M::Base,
            U::Flat,
            TM::NONE,
            Tag::Cond(C::StunnedEnemyRecently, false),
        ),
        (
            "gain_X_guard_on_heavy_stun",
            K::GuardPool,
            M::Base,
            U::Flat,
            TM::NONE,
            Tag::Cond(C::EnemyImmobilised, false),
        ),
        (
            "stun_threshold_+%_for_each_time_hit_recently_up_to_100%",
            K::StunThreshold,
            M::Inc,
            U::PercentPoints,
            TM::NONE,
            Tag::Cond(C::BeenHitRecently, false),
        ),
        (
            "x%_of_armour_applies_to_elemental_damage_while_shapeshifted",
            K::ArmourAppliesToElem,
            M::Base,
            U::PercentPoints,
            TM::ELEM,
            Tag::Cond(C::Shapeshifted, false),
        ),
        (
            "maximum_rage_+_while_shapeshifted",
            K::MaxRage,
            M::Base,
            U::Flat,
            TM::NONE,
            Tag::Cond(C::Shapeshifted, false),
        ),
        (
            "damage_while_dual_wielding_+%",
            K::Damage,
            M::Inc,
            U::PercentPoints,
            TM::NONE,
            Tag::Cond(C::DualWielding, false),
        ),
        (
            "melee_damage_+%_at_close_range",
            K::Damage,
            M::Inc,
            U::PercentPoints,
            TM::MELEE,
            Tag::Cond(C::EnemyCloseRange, false),
        ),
        (
            "physical_damage_+%_per_blind_enemy_in_your_presence",
            K::Damage,
            M::Inc,
            U::PercentPoints,
            TM::PHYS,
            Tag::Cond(C::EnemyBlinded, false),
        ),
        (
            "knight_damage_+%_final_when_there_is_exactly_one_rare_or_unique_enemy_in_your_presence",
            K::Damage,
            M::More,
            U::PercentPoints,
            TM::NONE,
            Tag::Cond(C::EnemyRareOrUnique, false),
        ),
        (
            "knight_damage_taken_+%_final_while_surrounded",
            K::DamageTaken,
            M::More,
            U::PercentPoints,
            TM::NONE,
            Tag::Cond(C::WhileSurrounded, false),
        ),
        (
            "skill_cost_+%_final_if_blue_support_count_highest",
            K::ManaCostEfficiency,
            M::More,
            U::NegatedPercent,
            TM::NONE,
            Tag::Cond(C::MajorityBlueSupports, false),
        ),
        (
            "evasion_rating_+_when_on_low_life",
            K::Evasion,
            M::Base,
            U::Flat,
            TM::NONE,
            Tag::Cond(C::OnLowLife, false),
        ),
        (
            "damage_+%_per_warcry_used_recently",
            K::Damage,
            M::Inc,
            U::PercentPoints,
            TM::NONE,
            Tag::Cond(C::UsedWarcryRecently, false),
        ),
        (
            "mana_regeneration_rate_+%_if_enemy_shocked_recently",
            K::ManaRegen,
            M::Inc,
            U::PercentPoints,
            TM::NONE,
            Tag::VarThresh {
                var: V::EnemyElementalAilments,
                op: CmpOp::Gt,
                val: 0.0,
            },
        ),
        (
            "ailment_chance_+%_vs_rare_or_unique_enemy",
            K::AilmentChance,
            M::Inc,
            U::PercentPoints,
            TM::AILMENT,
            Tag::Cond(C::EnemyRareOrUnique, false),
        ),
        (
            "while_curse_is_50%_expired_curse_effect_+%",
            K::BuffEffect,
            M::Inc,
            U::PercentPoints,
            TM::CURSE,
            Tag::Cond(C::EnemyCursed, false),
        ),
        (
            "attack_area_of_effect_+%_per_enemy_ignited_last_8_seconds",
            K::AreaOfEffect,
            M::Inc,
            U::PercentPoints,
            TM::ATTACK,
            Tag::Cond(C::EnemyIgnited, false),
        ),
        (
            "skill_effect_duration_+%_per_enemy_frozen_last_8_seconds",
            K::SkillDuration,
            M::Inc,
            U::PercentPoints,
            TM::NONE,
            Tag::Cond(C::EnemyFrozen, false),
        ),
        (
            "life_recovery_rate_while_in_presence_of_companion_+%",
            K::LifeRegen,
            M::Inc,
            U::PercentPoints,
            TM::NONE,
            Tag::Cond(C::HasAllyInPresence, false),
        ),
    ] {
        reg.register_single(id, vec![mt(T::Player, key, mode, unit, req, vec![tag])])?;
    }
    reg.register_single(
        "gain_accuracy_rating_equal_to_intelligence",
        vec![EffectOp::Mod {
            target: T::Player,
            key: K::Accuracy,
            mode: M::Base,
            unit: U::Flat,
            req: TM::NONE,
            exc: TM::NONE,
            expr: crate::rules::ValueExpr::Const(1.0),
            tags: vec![Tag::PerStat {
                stat: SR::Intelligence,
                div: 1.0,
                cap: None,
            }],
        }],
    )?;
    reg.register_single(
        "enemies_you_curse_have_15%_hinder",
        vec![EffectOp::Mod {
            target: T::Player,
            key: K::SlowPotency,
            mode: M::Base,
            unit: U::PercentPoints,
            req: TM::NONE,
            exc: TM::NONE,
            expr: crate::rules::ValueExpr::Const(15.0),
            tags: vec![Tag::Cond(C::EnemyCursed, false)],
        }],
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
    reg.register_single(
        "global_armour_evasion_energy_shield_while_in_presence_of_companion_+%",
        vec![
            mc(
                T::Player,
                K::Armour,
                M::Inc,
                U::PercentPoints,
                TM::NONE,
                C::HasAllyInPresence,
            ),
            mc(
                T::Player,
                K::Evasion,
                M::Inc,
                U::PercentPoints,
                TM::NONE,
                C::HasAllyInPresence,
            ),
            mc(
                T::Player,
                K::EnergyShield,
                M::Inc,
                U::PercentPoints,
                TM::NONE,
                C::HasAllyInPresence,
            ),
        ],
    )?;
    reg.register_single(
        "igneous_shield_gain_endurance_charge_on_block",
        vec![EffectOp::Mod {
            target: T::Player,
            key: K::ChargeGenChance,
            mode: M::Base,
            unit: U::PercentPoints,
            req: TM::NONE,
            exc: TM::NONE,
            expr: crate::rules::ValueExpr::Const(100.0),
            tags: vec![Tag::Cond(C::BlockedRecently, false)],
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
            expr: crate::rules::ValueExpr::Scale {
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
