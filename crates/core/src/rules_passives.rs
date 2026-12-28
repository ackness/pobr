//! Passive tree & global defence/offence stat bindings using orthogonal `ModKey + TagMask + ModTag`.
//! Zero per-stat calc branches; `PerStat`/`InvPerStat`/`StatThresh` handle all cross-stat scaling.

use crate::resolve::reservation;
use crate::rules::{
    AggMode as M, BindingRegistry, CmpOp, ConditionKey as C, FlagId as F, ModKey as K,
    ModTag as Tag, ScenarioVar as V, StatRef as SR, TagMask as TM, TargetSel as T, UnitKind as U,
    ValueExpr,
};
use crate::rules_items::{
    FLAG, FLAT, INC, MILLISECONDS, MORE, PER_MINUTE, PERCENT, PERMYRIAD, m, mflag, modifier, mt,
    per, percent, reg_all, reg_conditions, reg_tagged,
};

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
    #[rustfmt::skip]
    reg_all(reg, T::Player, &[
        ("base_strength", K::Strength, FLAT, TM::NONE),
        ("base_dexterity", K::Dexterity, FLAT, TM::NONE),
        ("base_intelligence", K::Intelligence, FLAT, TM::NONE),
        // Speed & offence
        ("skill_speed_+%", K::Speed, INC, TM::NONE),
        ("reload_speed_+%", K::ReloadSpeed, INC, TM::NONE),
        ("active_skill_reload_speed_+%_final", K::ReloadSpeed, MORE, TM::NONE),
        ("damage_+%_with_two_handed_weapons", K::Damage, INC, TM::ATTACK | TM::TWO_HAND),
        // These client templates say "increased" even though their native IDs end in "+".
        ("critical_strike_multiplier_+", K::CritMult, INC, TM::NONE),
        ("base_critical_strike_multiplier_+", K::CritMult, INC, TM::NONE),
        ("base_spell_critical_strike_multiplier_+", K::CritMult, INC, TM::SPELL),
        ("attack_critical_strike_multiplier_+", K::CritMult, INC, TM::ATTACK),
        ("bow_critical_strike_multiplier_+", K::CritMult, INC, TM::ATTACK | TM::BOW),
        ("quarterstaff_critical_strike_multiplier_+", K::CritMult, INC, TM::ATTACK | TM::QUARTERSTAFF),
        ("spear_critical_strike_multiplier_+", K::CritMult, INC, TM::ATTACK | TM::SPEAR),
        ("one_handed_melee_critical_strike_multiplier_+", K::CritMult, INC, TM::ONE_HAND | TM::MARTIAL_WEAPON | TM::ATTACK),
        ("gain_arcane_surge_on_crit_%_chance", K::OnHitChance, PERCENT, TM::CRITICAL | TM::ARCANE_SURGE),
        ("oracle_hits_eventually_crit_with_critical_strike_multiplier_+%_final_per_failed_roll", K::RerollCritLoss, (M::Base, U::NegatedPercent), TM::NONE),
        ("attack_hits_eventually_crit_with_critical_strike_multiplier_+%_final_per_failed_roll", K::RerollCritLoss, (M::Base, U::NegatedPercent), TM::ATTACK),
        ("accuracy_rating_+%", K::Accuracy, INC, TM::NONE),
        ("ailment_chance_+%", K::AilmentChance, INC, TM::NONE),
        ("block_chance_+%", K::BlockChance, INC, TM::NONE),
        ("base_physical_damage_reduction_%", K::PhysDamageReduction, PERCENT, TM::NONE),
        ("lose_%_of_life_loss_over_4_seconds_instead", K::DelayedLifeLoss, PERCENT, TM::NONE),
        ("damage_taken_+%", K::DamageTaken, INC, TM::NONE),
        ("damage_taken_+%_final", K::DamageTaken, MORE, TM::NONE),
        ("critical_strike_multiplier_with_dagger_+", K::CritMult, INC, TM::ATTACK | TM::DAGGER),
        ("damage_+%_with_two_handed_melee_weapons", K::Damage, INC, TM::MELEE | TM::TWO_HAND),
        ("damage_+%_with_one_handed_weapons", K::Damage, INC, TM::ATTACK | TM::ONE_HAND),
        ("attack_skills_damage_+%_while_holding_shield", K::Damage, INC, TM::ATTACK | TM::SHIELD),
        // Defences & slot scaling
        ("base_physical_damage_reduction_rating_no_display", K::Armour, FLAT, TM::NONE),
        ("body_armour_+%", K::SlotArmourPct, PERCENT, TM::BODY_ARMOUR),
        ("body_armour_evasion_rating_+%", K::SlotEvasionPct, PERCENT, TM::BODY_ARMOUR),
        ("energy_shield_from_focus_+%", K::SlotEsPct, PERCENT, TM::FOCUS),
        ("maximum_life_%_to_convert_to_maximum_energy_shield", K::LifeToEsPct, PERCENT, TM::NONE),
        ("evasion_rating_+%_final", K::Evasion, MORE, TM::NONE),
        ("physical_damage_reduction_rating_+%_final", K::Armour, MORE, TM::NONE),
        ("maximum_energy_shield_+%_final", K::EnergyShield, MORE, TM::NONE),
        // Surrounded threshold offset & broader weapon-class offence (Family 1 + u128 weapon classes)
        ("required_enemies_to_be_considered_surrounded_offset", K::SurroundedOffset, FLAT, TM::NONE),
        ("damage_+%_with_one_handed_melee_weapons", K::Damage, INC, TM::MELEE | TM::ONE_HAND),
        ("one_handed_attack_ailment_chance_+%", K::AilmentChance, INC, TM::ATTACK | TM::ONE_HAND),
        ("projectile_speed_+%_with_crossbow_skills", K::ProjectileSpeed, INC, TM::CROSSBOW),
        ("attack_area_of_effect_+%_while_wielding_quarterstaff", K::AreaOfEffect, INC, TM::ATTACK | TM::QUARTERSTAFF),
        ("quarterstaff_hit_damage_stun_multiplier_+%", K::Buildup, INC, TM::STUN | TM::QUARTERSTAFF),
        ("mace_hit_damage_stun_multiplier_+%", K::Buildup, INC, TM::STUN | TM::MACE),
        ("quarterstaff_hit_damage_freeze_multiplier_+%", K::Buildup, INC, TM::FREEZE | TM::QUARTERSTAFF),
        ("your_mace_slam_aftershock_chance_%", K::AftershockChance, PERCENT, TM::MACE | TM::SLAM),
        ("spell_critical_strike_multiplier_+_while_wielding_staff", K::CritMult, PERCENT, TM::SPELL | TM::STAFF),
        ("projectile_speed_+%_with_daggers", K::ProjectileSpeed, INC, TM::DAGGER),
        ("damage_+%_with_shield_skills", K::Damage, INC, TM::SHIELD_SKILL),
        ("damage_+%_while_wielding_wand", K::Damage, INC, TM::WAND),
        ("spell_damage_+%_while_wielding_martial_weapon", K::Damage, INC, TM::SPELL | TM::MARTIAL_WEAPON),
        // Skill-type, totem, shapeshift, grenade, thorns, trap, channel, area, banner, slam (Family 2a)
        ("totem_life_+%", K::Life, INC, TM::TOTEM),
        ("base_totem_duration", K::Unmodeled, MILLISECONDS, TM::TOTEM),
        ("totem_elemental_resistance_%", K::Resist, PERCENT, TM::TOTEM | TM::ELEM),
        ("totem_chaos_resistance_%", K::Resist, PERCENT, TM::TOTEM | TM::CHAOS),
        ("totem_maximum_all_elemental_resistances_%", K::MaxResist, PERCENT, TM::TOTEM | TM::ELEM),
        ("base_number_of_totems_allowed", K::Unmodeled, FLAT, TM::TOTEM),
        ("number_of_additional_totems_allowed", K::Unmodeled, FLAT, TM::TOTEM),
        ("skills_used_by_totem_mana_cost_efficiency_+%", K::CostEfficiency, INC, TM::TOTEM | TM::MANA),
        ("thorns_damage_+%", K::Thorns, INC, TM::THORNS),
        ("skill_speed_+%_with_channelling_skills", K::Speed, INC, TM::CHANNEL),
        ("attack_and_cast_speed_+%_with_elemental_skills", K::Speed, INC, TM::ELEM),
        ("attack_and_cast_speed_+%_with_lightning_skills", K::Speed, INC, TM::LIGHTNING),
        ("ancestral_slam_every_other_slam", K::Flag(F::AlternateSlam), FLAG, TM::SLAM),
        ("double_ancestral_boost_effect", K::Flag(F::DoubleAncestral), FLAG, TM::NONE),
        ("strikes_are_ancestrally_boosted", K::Flag(F::AncestralReady), FLAG, TM::ATTACK),
        ("parry_area_of_effect_+%", K::AreaOfEffect, INC, TM::NONE),
        ("parry_skill_effect_duration_+%", K::SkillDuration, INC, TM::NONE),
        ("keystone_giants_blood", K::Flag(F::GiantsBlood), FLAG, TM::NONE),
        ("slam_aftershock_chance_%", K::AftershockChance, PERCENT, TM::SLAM),
        ("offering_life_+%", K::Life, INC, TM::OFFERING),
        ("spell_skill_projectile_speed_+%", K::ProjectileSpeed, INC, TM::SPELL),
        // Ailments, buildup, stun, and debuffs (Family 2b)
        ("hit_damage_stun_multiplier_+%", K::Buildup, INC, TM::STUN),
        ("hit_damage_immobilisation_multiplier_+%", K::Buildup, INC, TM::NONE),
        ("hit_damage_pin_multiplier_+%", K::Buildup, INC, TM::PIN),
        ("hit_damage_electrocute_multiplier_+%", K::Buildup, INC, TM::ELECTROCUTE),
        ("chill_effect_+%", K::AilmentEffect, INC, TM::CHILL),
        ("chill_duration_+%", K::AilmentDuration, INC, TM::CHILL),
        ("shock_duration_+%", K::AilmentDuration, INC, TM::SHOCK),
        ("electrocute_duration_+%", K::AilmentDuration, INC, TM::ELECTROCUTE),
        ("ascendancy_tactician_suppressing_fire_hit_damage_immobilisation_multiplier_+%_final", K::Buildup, MORE, TM::NONE),
        ("freeze_duration_+%", K::AilmentDuration, INC, TM::FREEZE),
        ("faster_bleed_%", K::AilmentFaster, INC, TM::BLEED),
        ("base_chance_to_inflict_bleeding_%", K::AilmentChance, PERCENT, TM::BLEED),
        ("projectile_ailment_chance_+%", K::AilmentChance, INC, TM::PROJECTILE | TM::AILMENT),
        ("impale_magnitude_+%", K::Unmodeled, INC, TM::PHYS),
        ("blind_effect_+%", K::BlindEffect, INC, TM::BLIND),
        ("blind_duration_+%", K::BuffDuration, INC, TM::BLIND),
        ("blind_on_shock_inflicted", K::Flag(F::BlindOnShock), FLAG, TM::NONE),
        ("ascendancy_chronomancer_apex_of_the_moment_base_slow_aura_value", K::PresenceSlow, (M::Base, U::NegatedPercent), TM::NONE),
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
        ("recover_%_maximum_life_over_10_seconds_on_reaching_low_life_once_per_30_seconds", K::LowLifeRecovery, PERCENT,TM::NONE),
        ("life_reserved_by_stat_only_for_midnight_bargain_and_infernalist_%", K::LifeReservedPct, PERCENT, TM::NONE),
        ("life_recovery_rate_+%", K::RecoveryRate, INC, TM::LIFE),
        ("mana_recovery_rate_+%", K::RecoveryRate, INC, TM::MANA),
        ("energy_shield_gained_on_block", K::BlockRecovery, FLAT, TM::ES),
        ("gain_guard_equal_to_%_of_damage_blocked_on_block", K::GuardFromBlock, PERCENT, TM::NONE),
        ("flask_recovery_amount_%_to_recover_instantly", K::FlaskInstantPct, PERCENT, TM::FLASK),
        ("gain_arcane_surge_for_8_seconds_after_spending_100%_of_maximum_mana", K::UseThreshold, PERCENT, TM::MANA),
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
        ("rage_decay_speed_+%", K::RageDecay, INC, TM::NONE),
        ("energy_generated_+%", K::MetaEnergyGen, INC, TM::TRIGGERED),
        ("active_skill_energy_generated_+%_final", K::MetaEnergyGen, MORE, TM::TRIGGERED),
        ("remnant_effect_+%", K::RemnantEffect, INC, TM::NONE),
        ("remnants_you_create_reappear_X_ms_after_being_collected", K::RemnantReappearTime, MILLISECONDS, TM::NONE),
        ("glory_generation_+%_for_banners", K::GloryGen, INC, TM::BANNER),
        ("surpassing_chance_%_to_create_an_additional_fissure", K::FissureChance, PERCENT, TM::FISSURE),
        ("surpassing_chance_%_for_fissures_to_branch", K::FissureBranches, PERCENT, TM::FISSURE),
        ("chance_%_to_create_additional_remnant", K::AdditionalRemnantChance, PERCENT, TM::NONE),
        ("parried_magnitude_+%", K::ParryEffect, INC, TM::NONE),
        ("base_gain_x_rage_on_hit", K::GainOnHit, FLAT, TM::RAGE),
        ("gain_max_rage_on_rage_gain_from_hit_%_chance", K::MaxRageOnGain, PERCENT, TM::NONE),
        ("maim_on_hit_%", K::OnHitChance, PERCENT, TM::ATTACK | TM::MAIM),
        ("area_skill_knockback_chance_%", K::OnHitChance, PERCENT, TM::AREA | TM::KNOCKBACK),
        ("knockback_distance_+%", K::KnockbackDistance, INC, TM::NONE),
        ("restore_life_and_mana_on_warcry_%", K::WarcryRecoveryPct, PERCENT, TM::WARCRY),
        ("chance_to_not_consume_infusion_%", K::InfusionRetention, PERCENT, TM::NONE),
        ("base_chance_to_not_consume_corpse_%", K::CorpseRetention, PERCENT, TM::NONE),
        ("chance_%_for_extra_infusion_on_infused_remnant_pickup", K::ExtraInfusionChance, PERCENT, TM::NONE),
        ("armour_break_taken_+%", K::ArmourBreakAmount, INC, TM::NONE),
        ("armour_break_+%_on_critical_strikes", K::ArmourBreakAmount, INC, TM::NONE),
        ("non_damaging_ailment_effect_+%_on_self", K::SelfAilmentEffect, INC, TM::NON_DAMAGING_AILMENT),
        ("exposure_you_inflict_lowers_affected_resistance_by_extra_%", K::ExposureEffect, PERCENT, TM::NONE),
        ("damage_+%_with_invocated_spells", K::Damage, INC, TM::SPELL | TM::INVOCATION),
        ("invocation_spell_critical_strike_multiplier_+", K::CritMult, INC, TM::SPELL | TM::INVOCATION),
        ("invocation_spell_chance_to_cost_half_energy_%", K::HalfEnergyChance, PERCENT, TM::INVOCATION),
        ("trigger_skills_refund_half_energy_spent_chance_%", K::EnergyRefundChance, PERCENT, TM::TRIGGERED),
        ("base_mana_cost_efficiency_+%_of_command_skills", K::CostEfficiency, INC, TM::MANA | TM::COMMAND),
        ("all_damage_taken_%_as_fire_damage", K::PhysTakenAs, PERCENT, TM::FIRE),
        ("maximum_life_%_to_convert_to_twice_as_much_armour_per_1%_chaos_resistance", K::LifeToArmourPerChaosRes, PERCENT, TM::NONE),
        ("shade_maximum_life_+%", K::Life, INC, TM::MINION),
        ("shade_duration_+%", K::SkillDuration, INC, TM::MINION),
        ("warcries_have_minimum_10_power", K::Flag(F::WarcryMinimum), FLAG, TM::WARCRY),
        ("warcries_bypass_cooldown", K::Flag(F::FreeWarcry), FLAG, TM::WARCRY),
        ("withered_effect_on_self_+%", K::SelfAilmentEffect, INC, TM::WITHER),
        ("wither_inflicted_also_does_fire_hits", K::Flag(F::WitheredHits), FLAG, TM::FIRE),
        ("deal_no_damage_over_time", K::Flag(F::DealNoDot), FLAG, TM::NONE),
        ("base_deal_no_damage_over_time", K::Flag(F::DealNoDot), FLAG, TM::NONE),
        ("mana_tempest_affects_attacks", K::Flag(F::TempestAttacks), FLAG, TM::NONE),
        ("archmage_affects_attacks", K::Flag(F::ArchmageAttacks), FLAG, TM::NONE),
        ("ignore_armour_movement_penalties", K::Flag(F::IgnoreArmourMovementPenalties), FLAG, TM::NONE),
        ("buff_time_passed_+%_only_buff_category", K::SkillDuration, INC, TM::NONE),
        ("recover_%_maximum_life_when_you_place_a_banner", K::BannerRecoveryPct, PERCENT, TM::BANNER | TM::LIFE),
        ("recover_%_maximum_mana_when_you_place_a_banner", K::BannerRecoveryPct, PERCENT, TM::BANNER | TM::MANA),
        ("remove_all_damaging_ailments_when_you_place_a_banner", K::SelfImmunity, FLAT, TM::NONE),
        // Executed persistent buff stats routed from resolve_active_buffs
        ("scavenged_plating_thorns_minimum_physical_damage", K::Thorns, FLAT, TM::THORNS),
        ("scavenged_plating_thorns_maximum_physical_damage", K::Thorns, FLAT, TM::THORNS),
        ("skill_overwhelming_pressure_aura_enemy_ailment_threshold_+%_final", K::EnemyThreshold, MORE, TM::AILMENT),
        ("skill_overwhelming_pressure_aura_enemy_stun_threshold_+%_final", K::EnemyThreshold, MORE, TM::STUN),
        ("skill_base_rage_effect_+%_to_apply", K::BuffEffect, INC, TM::RAGE),
        ("ceaseless_rage_base_rage_regeneration_per_minute", K::RageRegen, PER_MINUTE, TM::NONE),
        ("skill_base_life_loss_%_per_minute_per_rage_while_not_losing_rage_to_apply", K::RageLifeDegenPct, PER_MINUTE, TM::NONE),
        ("skill_igneous_shield_grants_block_chance_+%", K::BlockChance, INC, TM::NONE),
        ("herald_of_blood_bleeding_effect_granted_+%", K::AilmentEffect, INC, TM::BLEED),
        ("skill_grants_%_of_physical_hit_damage_you_deal_causes_additional_blood_loss", K::BloodLossOnHit, PERCENT, TM::NONE),
        ("%_of_physical_hit_damage_you_deal_causes_additional_blood_loss", K::BloodLossOnHit, PERCENT, TM::NONE),
        ("skill_mana_degeneration_per_minute", K::ManaDegenPct, PER_MINUTE, TM::NONE),
        ("base_spell_critical_strike_chance_override_permyriad", K::BaseCritChance, (M::Override, U::Permyriad), TM::SPELL),
        ("body_armour_grants_x_maximum_life_+%", K::Life, INC, TM::NONE),
        ("body_armour_grants_spirit_+%", K::Spirit, INC, TM::NONE),
        ("body_armour_grants_x_physical_damage_taken_%_as_fire", K::PhysTakenAs, PERCENT, TM::FIRE),
        ("cold_hit_and_dot_damage_%_taken_as_fire", K::PhysTakenAs, PERCENT, TM::FIRE),
        ("lightning_hit_and_dot_damage_%_taken_as_fire", K::PhysTakenAs, PERCENT, TM::FIRE),
        ("tactician_spirit_reservation_+%_final_for_permanent_buffs", K::ReservationAmount, MORE, TM::PERSISTENT_BUFF),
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
        ("base_thorns_critical_strike_multiplier_+", K::CritMult, INC, TM::THORNS),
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
        ("minion_command_skill_cooldown_speed_+%", K::CooldownRecovery, INC, TM::MINION | TM::COMMAND),
        ("minion_chaos_resistance_%", K::Resist, PERCENT, TM::MINION | TM::CHAOS),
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
        ("warcries_debilitate_enemies_for_1_second", F::WarcryDebilitate),
        ("unique_no_curse_delay", F::NoCurseDelay),
        ("you_are_cursed_with_despair", F::SelfDespair),
        ("immune_to_curses", F::CurseImmune),
        ("keystone_avatar_of_fire", F::AvatarOfFire),
        ("chaos_damage_resistance_is_doubled", F::ChaosResistDoubled),
        ("arrow_speed_additive_modifiers_also_apply_to_bow_damage", F::ArrowSpeedToBowDamage),
        ("no_inherent_mana_regeneration", F::NoInherentManaRegen),
        ("spirit_does_not_exist", F::SpiritDoesNotExist),
        ("base_should_have_arcane_surge_from_stat", F::GrantArcaneSurge),
        ("arcane_surge_mana_regen_modifier_on_you_applies_to_life_regen_instead", F::ArcaneSurgeToLifeRegen),
        ("keystone_add_mana_to_thresholds_instead_of_energy_shield", F::IndomitableWill),
        ("fully_broken_armour_and_sundered_armour_you_inflict_applies_to_all_damage", F::BrokenArmourHits),
        ("body_armour_grants_base_armour_applies_to_chaos_damage", F::ArmourAppliesToChaos),
        ("lightning_resistance_does_not_apply_to_lighting_damage", F::NoLightningResForLightning),
        ("crits_have_culling_strike", F::CritCullingStrike),
        ("critical_strike_chance_cannot_be_rerolled", F::CannotRerollCrit),
        ("you_count_as_full_mana_while_on_low_mana", F::FullManaOnLowMana),
        ("abyssal_wasting_on_hit", F::WastingOnHit),
        ("collect_all_remnants_in_presence_when_losing_stealth", F::CollectOnStealthBreak),
    ];
    for (id, flag) in flags {
        reg.register_single(id, vec![mflag(T::Player, flag, TM::NONE, vec![])])?;
    }
    reg.register_single(
        "keystone_darkness",
        vec![
            mflag(T::Player, F::SpiritDoesNotExist, TM::NONE, vec![]),
            mflag(T::Player, F::Nightguard, TM::NONE, vec![]),
        ],
    )?;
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
    crate::rules_items::bundle(reg, T::Player, &[
        ("chance_%_to_gain_one_stone_skin_stack_on_immobilising", K::OnImmobiliseChance, PERCENT, TM::TEACHINGS, None),
        ("stone_skin_maximum_stacks", K::StackLimit, FLAT, TM::TEACHINGS, None),
        ("stone_skin_duration_ms", K::BuffDuration, MILLISECONDS, TM::TEACHINGS, None),
        ("stone_skin_grants_damage_reduction_life_threshold_%", K::SmallHitTaken, PERCENT, TM::NONE, None),
    ])?;
    reg.register_single(
        "stone_skin_grants_attack_damage_+%_final_you_use_yourself",
        vec![modifier(
            T::Player,
            K::Damage,
            MORE,
            TM::ATTACK,
            TM::TRIGGERED | TM::TOTEM | TM::TRAP,
            ValueExpr::Slot(0),
            vec![Tag::Cond(C::HasStoneSkin, false)],
        )],
    )?;
    #[rustfmt::skip]
    reg_conditions(reg, T::Player, &[
        ("mana_regeneration_rate_+%_if_enemy_shocked_recently", K::ManaRegen, INC, TM::NONE, C::ShockedEnemyRecently),
        ("elemental_damage_+%_if_enemy_chilled_recently", K::Damage, INC, TM::ELEM, C::ChilledEnemyRecently),
        ("elemental_damage_+%_if_enemy_ignited_recently", K::Damage, INC, TM::ELEM, C::IgnitedEnemyRecently),
        ("elemental_damage_+%_if_enemy_shocked_recently", K::Damage, INC, TM::ELEM, C::ShockedEnemyRecently),
        ("empowered_attack_damage_+%", K::Damage, INC, TM::ATTACK, C::EmpoweredAttack),
        ("enemies_cursed_by_you_have_life_regeneration_rate_+%", K::EnemyLifeRegen, INC, TM::NONE, C::EnemyCursedByYou),
        ("enemies_you_curse_cannot_recharge_energy_shield", K::Flag(F::EnemyCannotRechargeEs), FLAG, TM::NONE, C::EnemyCursedByYou),
        ("damage_+%_to_rare_and_unique_enemies", K::Damage, INC, TM::NONE, C::EnemyRareOrUnique),
        ("attack_damage_+%_vs_rare_or_unique_enemy", K::Damage, INC, TM::ATTACK, C::EnemyRareOrUnique),
        ("ascendancy_assassin_damage_vs_rare_and_unique_enemies_+%_final", K::Damage, MORE, TM::NONE, C::EnemyRareOrUnique),
        ("hit_damage_electrocute_multiplier_+%_vs_shocked_enemies", K::Buildup, INC, TM::ELECTROCUTE, C::EnemyShocked),
        ("shock_chance_+%_vs_electrocuted_enemies", K::AilmentChance, INC, TM::SHOCK, C::EnemyElectrocuted),
        ("number_of_additional_poison_stacks_while_dual_wielding", K::PoisonStackLimit, FLAT, TM::NONE, C::DualWielding),
        ("armour_+%_while_bleeding", K::Armour, INC, TM::NONE, C::WhileBleeding),
        ("damage_+%_vs_dazed_enemies", K::Damage, INC, TM::NONE, C::EnemyDazed),
        ("attack_speed_while_dual_wielding_+%", K::Speed, INC, TM::ATTACK, C::DualWielding),
        ("accuracy_rating_while_dual_wielding_+%", K::Accuracy, INC, TM::ATTACK, C::DualWielding),
        ("damage_vs_shocked_enemies_+%", K::Damage, INC, TM::NONE, C::EnemyShocked),
        ("damage_vs_enemies_on_low_life_+%", K::Damage, INC, TM::NONE, C::EnemyLowLife),
        ("attack_damage_+%_vs_maimed_enemies", K::Damage, INC, TM::ATTACK, C::EnemyMaimed),
        ("knockback_chance_%_against_bleeding_enemies_with_hits", K::OnHitChance, PERCENT, TM::KNOCKBACK, C::EnemyBleeding),
        ("maim_bleeding_enemies_on_hit_%", K::OnHitChance, PERCENT, TM::ATTACK | TM::MAIM, C::EnemyBleeding),
        ("active_skill_knockback_distance_+%_final_while_dual_wielding", K::KnockbackDistance, MORE, TM::ATTACK, C::DualWielding),
        ("attack_damage_vs_bleeding_enemies_+%", K::Damage, INC, TM::ATTACK, C::EnemyBleeding),
        ("enemies_in_presence_lightning_resist_equal_to_yours", K::Flag(F::EnemyLightningResEqualsYours), FLAG, TM::LIGHTNING, C::EnemyInPresence),
        ("enemies_in_presence_have_no_chaos_resistance", K::Flag(F::EnemyNoResistance), FLAG, TM::CHAOS, C::EnemyInPresence),
        ("enemies_in_presence_are_blinded", K::Flag(F::EnemyBlinded), FLAG, TM::NONE, C::EnemyInPresence),
        ("enemies_in_presence_are_blinded_by_the_wendigo", K::Flag(F::EnemyBlinded), FLAG, TM::NONE, C::EnemyInPresence),
        ("enemies_in_presence_are_intimidated", K::Flag(F::Intimidate), FLAG, TM::NONE, C::EnemyInPresence),
        ("enemies_in_presence_have_no_elemental_resistances", K::Flag(F::EnemyNoResistance), FLAG, TM::ELEM, C::EnemyInPresence),
        ("enemies_in_presence_have_exposure", K::Flag(F::NearbyExposure), FLAG, TM::NONE, C::EnemyInPresence),
        ("enemies_in_presence_count_as_low_life", K::Flag(F::EnemyCountsAsLowLife), FLAG, TM::NONE, C::EnemyInPresence),
        ("enemies_in_presence_life_regeneration_+%", K::EnemyLifeRegen, INC, TM::NONE, C::EnemyInPresence),
        ("enemies_you_blind_have_critical_strike_chance_+%", K::EnemyCritChance, INC, TM::NONE, C::EnemyBlinded),
        ("abyssal_wasting_also_blinds", K::Flag(F::EnemyBlinded), FLAG, TM::NONE, C::EnemyWasting),
        ("abyssal_wasting_also_hinders", K::Flag(F::EnemyHindered), FLAG, TM::NONE, C::EnemyWasting),
        ("abyssal_wasting_also_prevents_enemies_from_applying_elemental_ailments", K::Flag(F::EnemyCannotInflictElementalAilments), FLAG, TM::NONE, C::EnemyWasting),
        ("recover_%_maximum_life_on_killing_poisoned_enemy", K::LifeOnKillPct, PERCENT, TM::LIFE, C::EnemyPoisoned),
        ("recover_X_mana_on_killing_blows_which_are_critical_hits", K::ManaOnKillFlat, FLAT, TM::MANA, C::CriticalKill),
        ("projectile_damage_+%_if_youve_dealt_melee_hit_recently", K::Damage, INC, TM::PROJECTILE, C::MeleeHitRecently),
        ("skill_base_ghost_dance_grants_%_evasion_as_es_regeneration_per_minute_if_have_lost_ghost_dance_shroud_recently", K::EsRegenFromEvasion, PER_MINUTE, TM::ES, C::LostGhostShroudRecently),
        ("evasion_+%_if_hit_recently", K::Evasion, INC, TM::NONE, C::BeenHitRecently),
        ("life_recovery_+%_from_flasks_while_on_low_life", K::FlaskRecovery, INC, TM::FLASK | TM::LIFE, C::OnLowLife),
        ("surrounded_area_of_effect_+%", K::AreaOfEffect, INC, TM::NONE, C::WhileSurrounded),
        ("ancestral_boosted_attack_damage_+%", K::Damage, INC, TM::ATTACK, C::AncestrallyBoosted),
        ("ancestral_boosted_area_of_effect_+%", K::AreaOfEffect, INC, TM::ATTACK, C::AncestrallyBoosted),
        ("ancestral_boosted_attack_hit_damage_stun_multiplier_+%", K::Buildup, INC, TM::STUN | TM::ATTACK, C::AncestrallyBoosted),
        ("boosted_skills_area_of_effect_+%", K::AreaOfEffect, INC, TM::NONE, C::Boosted),
        ("boosted_skills_damage_+%", K::Damage, INC, TM::NONE, C::Boosted),
        ("ambushing_skill_damage_+%", K::Damage, INC, TM::NONE, C::Ambushing),
        ("ambushing_skill_critical_strike_damage_+%", K::CritMult, INC, TM::NONE, C::Ambushing),
        ("critical_hit_chance_+%_against_enemies_entered_your_presence_recently", K::CritChance, INC, TM::NONE, C::Within(V::SecondsSinceEnemyEnteredPresence, 4)),
        ("critical_hit_damage_+%_against_enemies_exited_your_presence_recently", K::CritMult, INC, TM::NONE, C::Within(V::SecondsSinceEnemyLeftPresence, 4)),
        ("critical_strike_multiplier_+_if_gained_power_charge_recently", K::CritMult, INC, TM::NONE, C::Within(V::SecondsSincePowerChargeGained, 4)),
        ("base_bleeding_effect_+%_if_used_from_readied", K::AilmentEffect, INC, TM::BLEED, C::UsedFromReadied),
        ("base_leech_amount_+%_if_used_from_readied", K::LeechAmount, INC, TM::NONE, C::UsedFromReadied),
        ("sword_skills_used_from_readied_stance_gain_additional_echoing_strike_chance_%", K::EchoChance, PERCENT, TM::SWORD, C::UsedFromReadied),
        ("damage_+%_against_enemies_with_fully_broken_armour", K::Damage, INC, TM::NONE, C::EnemyArmourBroken),
        ("spell_damage_+%_if_have_consumed_infusion_recently", K::Damage, INC, TM::SPELL, C::ConsumedInfusionRecently),
        ("damage_+%_if_you_have_consumed_a_corpse_recently", K::Damage, INC, TM::NONE, C::ConsumedCorpseRecently),
        ("skill_speed_+%_while_at_maximum_rage", K::Speed, INC, TM::NONE, C::AtMaxRage),
        ("projectile_damage_+%_vs_enemies_within_2m_distance", K::Damage, INC, TM::PROJECTILE, C::EnemyCloseRange),
        ("critical_hit_damage_bonus_+%_vs_enemies_within_2m_distance", K::CritMult, INC, TM::PROJECTILE, C::EnemyCloseRange),
        ("boosted_skills_%_chance_to_intimidate_on_hit", K::IntimidateChance, PERCENT, TM::NONE, C::Boosted),
        ("effect_of_initimidate_applied_by_boosted_skills_+%", K::IntimidateEffect, INC, TM::NONE, C::Boosted),
        ("movement_speed_penalty_+%_final_while_performing_action_if_green_support_count_highest", K::MovementPenalty, MORE, TM::NONE, C::MostSupports(V::GreenSupportsSocketed)),
        ("armour_+%_if_hit_enemy_with_melee_attack_recently", K::Armour, INC, TM::NONE, C::MeleeHitEnemyRecently),
        ("stone_skin_grants_damage_taken_+%_final", K::SmallHitTaken, MORE, TM::NONE, C::HasStoneSkin),
        ("stone_skin_grants_stun_threshold_+%_final", K::StunThreshold, MORE, TM::NONE, C::HasStoneSkin),
        ("defend_with_%_armour_while_on_low_life", K::ArmourDefendPct, (M::Override, U::PercentPoints), TM::NONE, C::OnLowLife),
        ("passive_tree_mace_damage_+%_final_vs_heavy_stunned_enemies", K::Damage, MORE, TM::MACE, C::EnemyHeavyStunned),
        ("titan_damage_+%_final_against_heavy_stunned_enemies", K::Damage, MORE, TM::NONE, C::EnemyHeavyStunned),
        ("damage_with_hits_is_lucky_vs_heavy_stunned_enemies", K::Flag(F::LuckyDamage), FLAG, TM::NONE, C::EnemyHeavyStunned),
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
        ("damage_while_dual_wielding_+%", K::Damage, INC, TM::NONE, C::DualWielding),
        ("melee_damage_+%_at_close_range", K::Damage, INC, TM::MELEE, C::EnemyCloseRange),
        ("knight_damage_taken_+%_final_while_surrounded", K::DamageTaken, MORE, TM::NONE, C::WhileSurrounded),
        ("skill_cost_+%_final_if_blue_support_count_highest", K::Cost, MORE, TM::NONE, C::MostSupports(V::BlueSupportsSocketed)),
        ("evasion_rating_+_when_on_low_life", K::Evasion, FLAT, TM::NONE, C::OnLowLife),
        ("ailment_chance_+%_vs_rare_or_unique_enemy", K::AilmentChance, INC, TM::AILMENT, C::EnemyRareOrUnique),
        ("while_curse_is_50%_expired_curse_effect_+%", K::BuffEffect, INC, TM::CURSE, C::EnemyCursed),
        ("damage_+%_while_in_presence_of_companion", K::Damage, INC, TM::NONE, C::CompanionInPresence),
        ("life_recovery_rate_while_in_presence_of_companion_+%", K::RecoveryRate, INC, TM::LIFE, C::CompanionInPresence),
    ])?;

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
    #[rustfmt::skip]
    reg_conditions(reg, T::Enemy, &[
        ("freeze_applies_cold_resistance_+", K::EnemyResist, PERCENT, TM::COLD, C::EnemyFrozen),
        ("enemies_in_presence_have_fire_resistance_%", K::EnemyResist, PERCENT, TM::FIRE, C::EnemyInPresence),
        ("enemies_chaos_resistance_%_while_cursed", K::EnemyResist, PERCENT, TM::CHAOS, C::EnemyCursedByYou),
        ("enemies_damage_taken_+%_while_cursed", K::EnemyDamageTaken, INC, TM::NONE, C::EnemyCursed),
        ("marked_enemy_damage_taken_+%", K::EnemyDamageTaken, INC, TM::NONE, C::EnemyMarked),
        ("marked_enemy_critical_hit_damage_taken_+%", K::EnemyDamageTaken, INC, TM::CRITICAL, C::EnemyMarked),
    ])?;
    Ok(())
}

fn positive(var: V) -> Tag {
    Tag::VarThresh {
        var,
        op: CmpOp::Gt,
        val: 0.0,
    }
}

fn register_scaling(reg: &mut BindingRegistry) -> Result<(), String> {
    let positive_stat = |stat| Tag::StatThresh {
        stat,
        op: CmpOp::Gt,
        val: 0.,
    };
    reg.register_single(
        "energy_shield_recharge_delay_+_ms_if_all_equipped_armour_items_grant_energy_shield",
        vec![mt(
            T::Player,
            K::EsRechargeDelay,
            M::Base,
            U::Milliseconds,
            TM::NONE,
            vec![positive_stat(SR::LowestItemEs), Tag::Scale(-1.)],
        )],
    )?;
    reg.register_single(
        "double_evasion_rating_while_sprinting",
        vec![mt(
            T::Player,
            K::Evasion,
            M::More,
            U::PercentPoints,
            TM::NONE,
            vec![Tag::Cond(C::Sprinting, false), Tag::Scale(100.)],
        )],
    )?;
    let five = |v| Tag::at_least(v, 5.);
    let max_res = |mask, tags| {
        vec![mt(
            T::Player,
            K::MaxResist,
            M::Base,
            U::PercentPoints,
            mask,
            tags,
        )]
    };
    for ((name, colour, element), var) in [
        ("fire", "red", TM::FIRE),
        ("lightning", "green", TM::LIGHTNING),
        ("cold", "blue", TM::COLD),
    ]
    .into_iter()
    .zip(V::SUPPORTS)
    {
        reg.register_single(
            format!("maximum_{name}_resistance_+%_if_at_least_5_{colour}_supports_socketed"),
            max_res(element, vec![five(var)]),
        )?;
    }
    reg.register_single(
        "additional_maximum_all_elemental_resistances_%_if_at_least_5_red_green_blue_supports_socketed",
        max_res(TM::ELEM, V::SUPPORTS.map(five).into()),
    )?;
    reg.register_input(
        "life_recovery_rate_+%_per_5%_missing_life",
        V::MissingLifePct,
        mt(
            T::Player,
            K::RecoveryRate,
            M::Inc,
            U::PercentPoints,
            TM::LIFE,
            vec![Tag::per_var(V::MissingLifePct, 5.)],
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
    reg_tagged(reg, T::Player, &[
        ("chance_to_gain_3_additional_exerted_attacks_%", K::ExertedAttacks, FLAT, TM::WARCRY, Tag::Scale(0.03)),
        ("archon_grants_movement_speed_+%", K::MovementSpeed, INC, TM::NONE, Tag::BuffGrant(SR::ArchonEffect)),
        ("archon_grants_all_elemental_resistance_+%", K::Resist, PERCENT, TM::ELEM, Tag::BuffGrant(SR::ArchonEffect)),
        ("archon_grants_base_critical_strike_multiplier_+", K::CritMult, INC, TM::NONE, Tag::BuffGrant(SR::ArchonEffect)),
        ("archon_grants_critical_strike_chance_+%", K::CritChance, INC, TM::NONE, Tag::BuffGrant(SR::ArchonEffect)),
        ("add_%_maximum_energy_shield_to_stun_threshold", K::StunThreshold, PERCENT, TM::NONE, percent(SR::ThresholdEsPool)),
        ("stun_threshold_+_per_strength", K::StunThreshold, FLAT, TM::NONE, per(SR::Strength, 1.)),
        ("recover_%_of_maximum_life_on_block", K::BlockRecovery, PERCENT, TM::LIFE, percent(SR::MaxLife)),
        ("base_body_armour_permyriad_to_gain_as_physical_thorns_damage", K::Thorns, PERMYRIAD, TM::THORNS, percent(SR::BodyArmour)),
        ("movement_speed_+%_if_all_equipped_armour_items_grant_evasion", K::MovementSpeed, INC, TM::NONE, positive_stat(SR::LowestItemEvasion)),
        ("defend_with_%_armour_while_you_have_energy_shield", K::ArmourDefendPct, (M::Override, U::PercentPoints), TM::NONE, positive_stat(SR::CurrentEsPct)),
        ("add_%_maximum_energy_shield_to_ailment_threshold", K::AilmentThreshold, PERCENT, TM::NONE, percent(SR::ThresholdEsPool)),
        ("add_%_maximum_energy_shield_to_freeze_threshold", K::AilmentThreshold, PERCENT, TM::FREEZE, percent(SR::ThresholdEsPool)),
        ("evasion_rating_%_to_gain_as_armour", K::Armour, PERCENT, TM::NONE, percent(SR::Evasion)),
        ("attack_maximum_added_lightning_damage_%_of_maximum_mana", K::DamageMax, PERCENT, TM::ATTACK | TM::LIGHTNING, percent(SR::MaxMana)),
        ("damage_+%_with_shield_skills_per_2%_attack_block", K::Damage, INC, TM::SHIELD_SKILL, per(SR::BlockChance, 2.0)),
        ("gain_X_max_life_per_8_armour_on_equipped_helmet", K::Life, FLAT, TM::NONE, per(SR::HelmetArmour, 8.0)),
        ("spell_damage_+%_per_100_maximum_mana", K::Damage, INC, TM::SPELL, per(SR::MaxMana, 100.0)),
        ("unholy_might_granted_magnitude_+%_per_100_maximum_mana", K::BuffEffect, INC, TM::UNHOLY_MIGHT, per(SR::MaxMana, 100.)),
        ("evasion_rating_+_per_1_helmet_energy_shield", K::Evasion, FLAT, TM::NONE, per(SR::HelmetEs, 1.0)),
        ("maximum_energy_shield_+1_per_x_body_armour_evasion_rating", K::EnergyShield, FLAT, TM::NONE, Tag::InvPerStat { stat: SR::BodyEvasion }),
        ("attack_damage_+%_per_75_armour_or_evasion_on_shield", K::Damage, INC, TM::ATTACK, per(SR::ShieldArmourOrEvasion, 75.0)),
        ("charge_mastery_skill_speed_+%_with_frenzy_charges", K::Speed, INC, TM::NONE, positive(V::FrenzyCharges)),
        ("charge_mastery_crit_chance_+%_with_power_charges", K::CritChance, INC, TM::NONE, positive(V::PowerCharges)),
        ("attack_speed_+%_per_sacrificial_flame", K::Speed, INC, TM::ATTACK, Tag::per_var(V::SacrificialFlames, 1.)),
        ("gain_frenzy_charge_every_x_ms_at_maximum_sacrificial_flame", K::Charge(crate::rules::Charge::Interval), MILLISECONDS, TM::FRENZY, Tag::at_least(V::SacrificialFlames, 3.)),
        ("attack_speed_+%_if_rare_or_unique_enemy_nearby", K::Speed, INC, TM::ATTACK, positive(V::NearbyRareOrUniqueEnemies)),
        ("knight_damage_+%_final_when_there_is_exactly_one_rare_or_unique_enemy_in_your_presence", K::Damage, MORE, TM::NONE, Tag::VarThresh { var: V::NearbyRareOrUniqueEnemies, op: CmpOp::Eq, val: 1. }),
        ("skills_gain_damage_+%_per_sockted_or_adjacent_red_support_gem", K::Damage, INC, TM::NONE, Tag::PerConnectedSupport(0)),
        ("skills_gain_skill_speed_+%_per_sockted_or_adjacent_green_support_gem", K::Speed, INC, TM::NONE, Tag::PerConnectedSupport(1)),
        ("skills_gain_critical_strike_chance_+%_per_sockted_or_adjacent_blue_support_gem", K::CritChance, INC, TM::NONE, Tag::PerConnectedSupport(2)),
        ("circle_of_power_spell_damage_+%_final_per_stage", K::Damage, MORE, TM::SPELL, Tag::per_var(V::SigilStages, 1.)),
        ("sacred_ground_life_regeneration_for_allies_per_minute_per_stage", K::LifeRegen, PER_MINUTE, TM::NONE, Tag::per_var(V::RestorationStages, 1.)),
        ("wind_dancer_evasion_rating_+%_final_per_stage", K::Evasion, MORE, TM::NONE, Tag::per_var(V::WindDancerStacks, 1.0)),
        ("scavenged_plating_armour_+%_final_per_stack", K::Armour, MORE, TM::NONE, Tag::per_var(V::ScavengedPlatingStacks, 1.0)),
        // The native ID retains the old step. The client description uses 30 total Affinity.
        ("trinity_damage_+%_final_to_grant_per_50_resonance", K::Damage, MORE, TM::ELEM, Tag::per_var(V::TrinityResonance, 30.0)),
        ("lose_permilliage_of_life_per_rage_over_4_seconds_instead", K::DelayedLifeLoss, (M::Base, U::Permille), TM::NONE, Tag::PerVar { var: V::Rage, div: 1., cap: Some(50.) }),
        ("gain_%_life_from_body_es", K::Life, PERCENT, TM::NONE, percent(SR::BodyEs)),
        ("unique_body_armour_maximum_energy_shield_override_is_%_of_strength", K::EnergyShield, (M::Override, U::PercentPoints), TM::NONE, percent(SR::Strength)),
        ("base_life_regeneration_rate_per_minute_per_10_intelligence", K::LifeRegen, PER_MINUTE, TM::NONE, per(SR::Intelligence, 10.0)),
        ("trinity_skill_speed_+%_while_all_resonance_is_at_least_250_to_grant", K::Speed, INC, TM::NONE, Tag::at_least(V::TrinityResonance, 250.0)),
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
        ("damage_+%_vs_enemies_affected_by_status_ailments", K::Damage, INC, TM::NONE, positive(V::EnemyElementalAilments)),
        ("hit_damage_+%_vs_enemies_affected_by_ailments", K::HitDamage, INC, TM::NONE, positive(V::EnemyElementalAilments)),
        ("abyss_mod_spell_damage_+%_final_with_spells_that_cost_life", K::Damage, MORE, TM::SPELL, positive(V::SkillLifeCost)),
        ("ascendancy_beidats_gaze_mana_+_per_X_maximum_life", K::Mana, FLAT, TM::NONE, Tag::InvPerStat { stat: SR::MaxLife }),
        ("ascendancy_beidats_hand_energy_shield_+_per_X_maximum_life", K::EnergyShield, FLAT, TM::NONE, Tag::InvPerStat { stat: SR::MaxLife }),
        ("ascendancy_beidats_will_spirit_+_per_X_maximum_life", K::Spirit, FLAT, TM::NONE, Tag::InvPerStat { stat: SR::MaxLife }),
    ])?;
    #[rustfmt::skip]
    reg_tagged(reg, T::Minion, &[
        ("minion_damage_+%_per_100_max_life", K::Damage, INC, TM::MINION, per(SR::MinionMaxLife, 100.)),
        ("minion_critical_strike_chance_+%_per_100_max_life", K::CritChance, INC, TM::MINION, per(SR::MinionMaxLife, 100.)),
    ])?;

    #[rustfmt::skip]
    let per_var = [
        ("physical_damage_+%_per_10_rage", K::Damage, TM::PHYS, V::Rage, 10.0, None),
        ("stun_threshold_+%_per_rage", K::StunThreshold, TM::NONE, V::Rage, 1.0, None),
        ("spell_damage_+%_per_rage", K::Damage, TM::SPELL, V::Rage, 1.0, None),
        ("armour_+%_per_rage", K::Armour, TM::NONE, V::Rage, 1.0, None),
        ("fire_damage_+%_per_rage", K::Damage, TM::FIRE, V::Rage, 1.0, None),
        ("energy_shield_recharge_rate_+%_per_5%_missing_energy_shield", K::EsRechargeRate, TM::NONE, V::MissingEnergyShieldPct, 5., None),
        ("arcane_surge_effect_on_self_+%_per_10%_missing_mana", K::BuffEffect, TM::ARCANE_SURGE, V::MissingManaPct, 10., None),
        ("mana_regeneration_rate_+%_per_10%_missing_mana", K::ManaRegen, TM::NONE, V::MissingManaPct, 10.0, None),
        ("damage_+%_per_different_warcry_used_recently", K::Damage, TM::NONE, V::DifferentWarcriesUsedRecently, 1.0, None),
        ("damage_+%_per_warcry_used_recently", K::Damage, TM::NONE, V::WarcriesUsedRecently, 1.0, None),
        ("attack_speed_+%_per_attack_used_recently_up_to_12%", K::Speed, TM::ATTACK, V::AttacksUsedRecently, 1.0, Some(12.0)),
        ("poison_duration_+%_per_poison_applied_recently", K::AilmentDuration, TM::POISON, V::PoisonsAppliedRecently, 1., Some(100.)),
        ("bleeding_magnitude_+%_for_each_time_you_have_hit_recently_up_to_50%", K::AilmentEffect, TM::BLEED, V::HitsDealtRecently, 1., Some(50.)),
        ("stun_threshold_+%_for_each_time_hit_recently_up_to_100%", K::StunThreshold, TM::NONE, V::EnemyHitsTakenRecently, 1.0, Some(100.0)),
        ("physical_damage_+%_per_blind_enemy_in_your_presence", K::Damage, TM::PHYS, V::BlindedEnemiesInPresence, 1.0, None),
        ("attack_area_of_effect_+%_per_enemy_ignited_last_8_seconds", K::AreaOfEffect, TM::ATTACK, V::EnemiesIgnitedLastEightSeconds, 1.0, Some(40.0)),
        ("skill_effect_duration_+%_per_enemy_frozen_last_8_seconds", K::SkillDuration, TM::NONE, V::EnemiesFrozenLastEightSeconds, 1.0, Some(40.0)),
        // Despite the native ID, the current client counts blocks in a ten-second window.
        ("movement_speed_+%_for_4_seconds_on_block", K::MovementSpeed, TM::NONE, V::BlocksLastTenSeconds, 1., None),
        ("cast_speed_+%_per_num_unique_spells_cast_in_last_8_seconds", K::Speed, TM::SPELL, V::UniqueSpellsCastRecently, 1.0, None),
        ("damage_+%_per_active_curse_on_self", K::Damage, TM::NONE, V::SelfCurses, 1.0, None),
    ];
    for (id, key, req, var, div, cap) in per_var {
        let tag = Tag::PerVar { var, div, cap };
        let op = mt(T::Player, key, M::Inc, U::PercentPoints, req, vec![tag]);
        reg.register_single(id, vec![op])?;
    }
    // Both slots must come from the same packet. A lone value or cap stays unsupported.
    for (stat, key, req) in [
        ("attack_speed", K::Speed, TM::ATTACK | TM::SWORD),
        ("area_of_effect", K::AreaOfEffect, TM::SWORD),
    ] {
        let stem = format!("sword_notable_{stat}_+%_per_enemy_killed_recently");
        let expr = ValueExpr::CappedPerVar {
            var: V::EnemiesKilledRecently,
            per_slot: 0,
            cap_slot: 1,
        };
        reg.register_multi(
            vec![format!("{stem}_with_cap"), format!("{stem}_cap")],
            vec![modifier(T::Player, key, INC, req, TM::NONE, expr, vec![])],
        )?;
    }
    #[rustfmt::skip]
    let base_costs = [
        ("attacks_base_mana_cost_+_%_of_maximum_mana", K::BaseCost, PERCENT, TM::ATTACK | TM::MANA, TM::NONE, vec![percent(SR::MaxMana)]),
        ("base_life_cost_+_with_non_channelling_spells_%_maximum_life", K::BaseCost, PERCENT, TM::SPELL | TM::LIFE, TM::CHANNEL, vec![percent(SR::MaxLife)]),
        ("base_mana_cost_+_with_non_channelling_skills", K::Cost, FLAT, TM::MANA, TM::CHANNEL, vec![]),
    ];
    for (id, key, kind, req, exc, tags) in base_costs {
        let op = modifier(T::Player, key, kind, req, exc, ValueExpr::Slot(0), tags);
        reg.register_single(id, vec![op])?;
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
        ("sacred_ground_armour_evasion_energy_shield_+%_final_per_stage", &defences[..], M::More, TM::NONE, Some(Tag::per_var(V::RestorationStages, 1.))),
        ("global_armour_evasion_energy_shield_+%", &defences[..], M::Inc, TM::NONE, None),
        ("vivisection_armour_evasion_energy_shield_+%_final", &defences, M::More, TM::NONE, None),
        ("maximum_life_mana_and_energy_shield_+%", &[K::Life, K::Mana, K::EnergyShield], M::Inc, TM::NONE, None),
        ("stun_and_ailment_threshold_+%_while_surrounded", &[K::StunThreshold, K::AilmentThreshold], M::Inc, TM::NONE, Some(Tag::Cond(C::WhileSurrounded, false))),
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
        let tags = tag.as_slice();
        let ops = keys
            .iter()
            .map(|&key| mt(T::Player, key, mode, U::PercentPoints, req, tags.to_vec()))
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
        ("non_damaging_ailment_effect_+%_with_critical_strikes", K::AilmentEffect, M::Inc, [TM::CHILL | TM::CRITICAL, TM::SHOCK | TM::CRITICAL]),
    ];
    for (id, key, mode, pair) in pairs {
        reg.register_single(
            id,
            pair.map(|req| m(T::Player, key, mode, U::PercentPoints, req))
                .into(),
        )?;
    }
    Ok(())
}

fn register_grants(reg: &mut BindingRegistry) -> Result<(), String> {
    #[rustfmt::skip]
    let guaranteed = [
        ("global_knockback", K::OnHitChance, TM::KNOCKBACK, None),
        ("apply_exposure_on_hit_while_ruby_emerald_socketed", K::OnHitChance, TM::EXPOSURE, Some(C::HasRubyEmerald)),
        ("apply_debilitate_on_hit_while_emerald_sapphire_socketed", K::OnHitChance, TM::DEBILITATE, Some(C::HasEmeraldSapphire)),
        ("apply_blind_on_hit_while_ruby_sapphire_socketed", K::OnHitChance, TM::BLIND, Some(C::HasRubySapphire)),
        ("blind_on_hit_vs_enemies_on_full_life", K::OnHitChance, TM::BLIND, Some(C::EnemyFullLife)),
        ("physical_spells_inflict_bleed", K::AilmentChance, TM::BLEED | TM::SPELL | TM::PHYS, None),
        ("support_rupture_aggravate_bleeding_on_hitting_heavy_stunned_enemy", K::OnHitChance, TM::BLEED, Some(C::EnemyHeavyStunned)),
        ("aggravate_bleeding_when_inflicted_vs_pinned_enemy", K::AggravateBleedChance, TM::BLEED, Some(C::EnemyPinned)),
        ("aggravate_bleeding_when_inflicted_vs_cursed_enemy", K::AggravateBleedChance, TM::BLEED, Some(C::EnemyCursed)),
        ("aggravate_bleeding_inflicted_vs_shocked_enemy", K::AggravateBleedChance, TM::BLEED, Some(C::EnemyShocked)),
    ];
    for (id, key, tag, cond) in guaranteed {
        let mut tags = vec![Tag::Scale(100.)];
        if let Some(c) = cond {
            tags.push(Tag::Cond(c, false));
        }
        reg.register_single(
            id,
            vec![mt(T::Player, key, M::Base, U::PercentPoints, tag, tags)],
        )?;
    }
    reg.register_single(
        "no_self_critical_strike_multiplier_if_red_support_count_highest",
        vec![mflag(
            T::Player,
            F::NoExtraCritDamageTaken,
            TM::NONE,
            vec![Tag::Cond(C::MostSupports(V::RedSupportsSocketed), false)],
        )],
    )?;

    let fixed = |key, kind, req, value, tags| {
        modifier(
            T::Player,
            key,
            kind,
            req,
            TM::NONE,
            ValueExpr::Const(value),
            tags,
        )
    };
    #[rustfmt::skip]
    let grants = [
        ("slows_have_no_potency_on_you", K::SlowEffectOnSelf, MORE, TM::NONE, -100., vec![]),
        ("enemy_hits_are_unlucky_vs_rare_and_unique_enemies", K::EnemyUnluckyDamageChance, PERCENT, TM::NONE, 100., vec![Tag::Cond(C::EnemyRareOrUnique, false)]),
        ("charm_enemies_extra_damage_rolls_with_lightning_damage_during_effect", K::EnemyUnluckyDamageChance, PERCENT, TM::CHARM, 100., vec![Tag::Cond(C::CharmActive, false)]),
        ("blind_reflected_to_self", K::Accuracy, MORE, TM::NONE, -20., vec![Tag::Cond(C::EnemyBlinded, false)]),
        ("enemies_you_curse_have_15%_hinder", K::HinderMagnitude, PERCENT, TM::NONE, 15., vec![Tag::Cond(C::EnemyCursedByYou, false)]),
        ("keystone_pain_attunement", K::Damage, MORE, TM::NONE, 20., vec![Tag::Cond(C::OnLowLife, false), Tag::Cond(C::BeenHitRecently, false)]),
        ("gain_accuracy_rating_equal_to_intelligence", K::Accuracy, FLAT, TM::NONE, 1., vec![per(SR::Intelligence, 1.)]),
    ];
    for (id, key, kind, req, value, tags) in grants {
        reg.register_single(id, vec![fixed(key, kind, req, value, tags)])?;
    }
    let efficiency = |tag, exc, kind, value| {
        modifier(
            T::Player,
            K::ReservationEfficiency,
            kind,
            tag,
            exc,
            value,
            vec![],
        )
    };
    let skill = reservation::SCOPES
        .map(|(scope, tag)| (format!("reservation_efficiency_+%_of_{scope}_skills"), tag));
    let resources = [
        ("life", TM::LIFE),
        ("spirit", TM::SPIRIT),
        ("mana", TM::MANA),
    ];
    let pools =
        resources.map(|(name, tag)| (format!("base_{name}_reservation_efficiency_+%"), tag));
    for (id, tag) in skill.into_iter().chain(pools) {
        reg.register_single(id, vec![efficiency(tag, TM::NONE, INC, ValueExpr::Slot(0))])?;
    }
    let non_minion_efficiency = |kind, value| efficiency(TM::NONE, TM::MINION, kind, value);
    reg.register_single(
        "reservation_efficiency_+%_of_non_minion_skills",
        vec![non_minion_efficiency(INC, ValueExpr::Slot(0))],
    )?;
    const PENALTY: f64 = -50.;
    reg.register_single(
        reservation::LORD_OF_THE_WILDS,
        vec![
            fixed(K::Spirit, MORE, TM::NONE, PENALTY, vec![]),
            non_minion_efficiency(MORE, ValueExpr::Const(PENALTY)),
        ],
    )?;
    reg.register_single(
        "keystone_oasis",
        vec![
            mflag(T::Player, F::CannotUseCharms, TM::NONE, vec![]),
            fixed(K::FlaskRecovery, MORE, TM::FLASK, 30., vec![]),
        ],
    )?;
    reg.register_single(
        "boosted_skills_grant_onslaught_on_killing_blow_for_x_ms",
        [(K::Speed, 20.), (K::MovementSpeed, 10.)]
            .map(|(key, value)| {
                fixed(
                    key,
                    INC,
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
            (K::Accuracy, MORE, 20.),
            (K::Evasion, MORE, 20.),
            (K::CritChance, INC, 30.),
        ]
        .map(|(key, kind, value)| {
            fixed(
                key,
                kind,
                TM::NONE,
                value,
                vec![Tag::BuffGrant(SR::StolenSightEffect)],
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
            INC,
            req,
            value,
            vec![Tag::PerVar {
                var: V::TailwindStacks,
                div: 1.0,
                cap: Some(10.0 * value),
            }],
        )
    });
    reg.register_single("gain_tailwind_stack_on_skill_use", tailwind.into())
}
