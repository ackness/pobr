//! Passive tree & global defence/offence stat bindings using orthogonal `ModKey + TagMask + ModTag`.
//! Zero per-stat calc branches; `PerStat`/`InvPerStat`/`StatThresh` handle all cross-stat scaling.

use crate::resolve::reservation;
use crate::rules::dsl::{
    FLAG, FLAT, INC, MILLISECONDS, MORE, OVERRIDE_PCT, PER_MINUTE, PERCENT, PERMYRIAD, bundle, m,
    mflag, modifier, mt, per, percent, reg_all, reg_tagged,
};
use crate::rules::{
    AdaptationStat as A, AggMode as M, BindingRegistry, CmpOp, ConditionKey as C, FlagId as F,
    ModKey as K, ModTag as Tag, ProjectileStat as P, ScenarioVar as V, StatRef as SR,
    TagMask as TM, TargetSel as T, UnitKind as U, ValueExpr,
};

pub(crate) fn register_passive_and_defence_rules(reg: &mut BindingRegistry) -> Result<(), String> {
    for (name, tag) in [("chill", TM::CHILL), ("shock", TM::SHOCK)] {
        let limit = mflag(T::Player, F::DoubleAilmentLimit, tag);
        let effect = m(T::Player, K::AilmentEffect, MORE, tag);
        reg.register_single(format!("can_apply_additional_{name}"), vec![limit])?;
        reg.register_single(format!("stormweaver_{name}_effect_+%_final"), vec![effect])?;
    }
    reg.register_single(
        "double_number_of_poison_you_can_inflict",
        vec![mflag(T::Player, F::DoubleAilmentLimit, TM::POISON)],
    )?;
    reg.register_single(
        "poison_effect_+%_vs_non_poisoned_enemies",
        vec![mt(
            T::Player,
            K::AilmentEffect,
            INC,
            TM::POISON,
            vec![Tag::Cond(C::EnemyPoisoned, true)],
        )],
    )?;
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
        let op = mt(T::Player, key, INC, TM::NONE, vec![Tag::per_var(var, 1.)]);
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
            vec![m(T::Player, K::MovementPenalty, INC, mask)],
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
        ("%_chance_for_crossbow_reload_to_be_instant", K::InstantReloadChance, PERCENT, TM::CROSSBOW),
        ("crossbow_attack_%_chance_to_not_consume_ammo", K::CrossbowAmmoConserveChance, PERCENT, TM::ATTACK | TM::CROSSBOW),
        ("critical_strike_multiplier_+", K::CritMult, INC, TM::NONE),
        ("gain_arcane_surge_on_crit_%_chance", K::OnHitChance, PERCENT, TM::CRITICAL | TM::ARCANE_SURGE),
        ("oracle_hits_eventually_crit_with_critical_strike_multiplier_+%_final_per_failed_roll", K::RerollCritLoss, (M::Base, U::NegatedPercent), TM::NONE),
        ("attack_hits_eventually_crit_with_critical_strike_multiplier_+%_final_per_failed_roll", K::RerollCritLoss, (M::Base, U::NegatedPercent), TM::ATTACK),
        ("accuracy_rating_+%", K::Accuracy, INC, TM::NONE),
        ("gain_additional_crit_chance_from_%_chance_to_hit_over_100", K::ExcessHitToCritPct, PERCENT, TM::ATTACK),
        ("real_weapon_attack_added_physical_damage_%_of_weapon_item_accuracy", K::WeaponItemAccuracyToPhysPct, PERCENT, TM::ATTACK | TM::WEAPON),
        ("ailment_chance_+%", K::AilmentChance, INC, TM::NONE),
        ("block_chance_+%", K::BlockChance, INC, TM::NONE),
        ("base_physical_damage_reduction_%", K::PhysDamageReduction, PERCENT, TM::NONE),
        ("lose_%_of_life_loss_over_4_seconds_instead", K::DelayedLifeLoss, PERCENT, TM::NONE),
        ("damage_taken_+%", K::DamageTaken, INC, TM::NONE),
        ("damage_taken_+%_final", K::DamageTaken, MORE, TM::NONE),
        ("critical_strike_multiplier_with_dagger_+", K::CritMult, INC, TM::ATTACK | TM::DAGGER),
        ("attack_skills_damage_+%_while_holding_shield", K::Damage, INC, TM::ATTACK | TM::SHIELD),
        // Defences & slot scaling
        ("modifiers_to_fire_resistance_also_apply_to_cold_lightning_resistance_at_%_value", K::ShareResist, PERCENT, TM::FIRE),
        ("base_physical_damage_reduction_rating_no_display", K::Armour, FLAT, TM::NONE),
        ("body_armour_+%", K::SlotArmourPct, PERCENT, TM::BODY_ARMOUR),
        ("ascendancy_titan_damage_reduction_rating_from_body_armour_+%_final", K::SlotArmourPct, MORE, TM::BODY_ARMOUR),
        ("body_armour_evasion_rating_+%", K::SlotEvasionPct, PERCENT, TM::BODY_ARMOUR),
        ("energy_shield_from_focus_+%", K::SlotEsPct, PERCENT, TM::FOCUS),
        ("maximum_life_%_to_convert_to_maximum_energy_shield", K::LifeToEsPct, PERCENT, TM::NONE),
        ("evasion_rating_+%_final", K::Evasion, MORE, TM::NONE),
        ("physical_damage_reduction_rating_+%_final", K::Armour, MORE, TM::NONE),
        ("maximum_energy_shield_+%_final", K::EnergyShield, MORE, TM::NONE),
        // Surrounded threshold offset & broader weapon-class offence (Family 1 + u128 weapon classes)
        ("required_enemies_to_be_considered_surrounded_offset", K::SurroundedOffset, FLAT, TM::NONE),
        ("one_handed_attack_ailment_chance_+%", K::AilmentChance, INC, TM::ATTACK | TM::ONE_HAND | TM::MARTIAL_WEAPON),
        ("projectile_speed_+%_with_crossbow_skills", K::ProjectileSpeed, INC, TM::CROSSBOW),
        ("projectile_speed_+%_with_daggers", K::ProjectileSpeed, INC, TM::DAGGER),
        // Skill-type, totem, shapeshift, grenade, thorns, trap, channel, area, banner, slam (Family 2a)
        ("enemies_killed_while_afflicted_by_abyssal_wasting_grant_x_volatility", K::StackGain(V::VolatilePowerStacks), FLAT, TM::NONE),
        ("plant_skill_damage_+%", K::Damage, INC, TM::PLANT),
        ("plant_skill_effect_duration_+%", K::SkillDuration, INC, TM::PLANT),
        ("bone_skill_damage_+%", K::Damage, INC, TM::BONE),
        ("bones_buff_effect_+%", K::BuffEffect, INC, TM::DEFILER),
        ("maximum_bones_buff_+", K::StackLimit(V::DefilerStacks), FLAT, TM::NONE),
        ("consume_nearby_corpse_every_3_seconds_to_gain_bones_buff", K::StackInterval(V::DefilerStacks), FLAT, TM::NONE),
        ("chance_%_to_gain_bones_buff_on_hitting_rare_or_unique_with_bone_skill", K::StackGain(V::DefilerStacks), PERCENT, TM::NONE),
        ("lose_x_bones_buff_when_hit_with_physical_damage", K::StackLoss(V::DefilerStacks), FLAT, TM::NONE),
        ("totem_life_+%", K::Life, INC, TM::TOTEM),
        ("base_totem_duration", K::Unmodeled, MILLISECONDS, TM::TOTEM),
        ("totem_elemental_resistance_%", K::Resist, PERCENT, TM::TOTEM | TM::ELEM),
        ("totem_chaos_resistance_%", K::Resist, PERCENT, TM::TOTEM | TM::CHAOS),
        ("totem_maximum_all_elemental_resistances_%", K::MaxResist, PERCENT, TM::TOTEM | TM::ELEM),
        ("base_number_of_totems_allowed", K::Unmodeled, FLAT, TM::TOTEM),
        ("number_of_additional_totems_allowed", K::Unmodeled, FLAT, TM::TOTEM),
        ("skills_used_by_totem_mana_cost_efficiency_+%", K::CostEfficiency, INC, TM::TOTEM | TM::MANA),
        ("skill_speed_+%_with_channelling_skills", K::Speed, INC, TM::CHANNEL),
        ("attack_and_cast_speed_+%_with_elemental_skills", K::Speed, INC, TM::ELEM),
        ("attack_and_cast_speed_+%_with_fire_skills", K::Speed, INC, TM::FIRE),
        ("attack_and_cast_speed_+%_with_cold_skills", K::Speed, INC, TM::COLD),
        ("attack_and_cast_speed_+%_with_lightning_skills", K::Speed, INC, TM::LIGHTNING),
        ("attack_and_cast_speed_+%_with_chaos_skills", K::Speed, INC, TM::CHAOS),
        ("attack_and_cast_speed_+%_with_physical_skills", K::Speed, INC, TM::PHYS),
        ("attack_and_cast_speed_+%_with_channelling_skills", K::Speed, INC, TM::CHANNEL),
        ("attack_and_cast_speed_+%_with_shield_skills", K::Speed, INC, TM::SHIELD_SKILL),
        ("ancestral_slam_every_other_slam", K::Flag(F::AlternateSlam), FLAG, TM::SLAM),
        ("double_ancestral_boost_effect", K::Flag(F::DoubleAncestral), FLAG, TM::NONE),
        ("strikes_are_ancestrally_boosted", K::Flag(F::AncestralReady), FLAG, TM::ATTACK),
        ("parry_area_of_effect_+%", K::AreaOfEffect, INC, TM::NONE),
        ("parry_skill_effect_duration_+%", K::SkillDuration, INC, TM::NONE),
        ("parry_damage_+%", K::ParryDamage, INC, TM::NONE),
        ("sand_disk_area_of_effect_+%", K::SandDiskArea, INC, TM::NONE),
        ("sand_disk_movement_speed_+%", K::SandDiskTravel, INC, TM::NONE),
        ("sand_disks_are_vampiric", K::Flag(F::VampiricSandDisks), FLAG, TM::NONE),
        ("create_chilling_ground_on_freeze", K::Flag(F::ChillingGroundOnFreeze), FLAG, TM::NONE),
        ("no_inherent_rage_loss", K::Flag(F::NoInherentRageLoss), FLAG, TM::NONE),
        ("ballista_critical_damage_+%", K::CritMult, INC, TM::BALLISTA),
        ("charms_%_chance_on_use_to_use_another_charm_without_consuming_charges", K::FreeCharmChance, PERCENT, TM::CHARM),
        ("wind_skills_count_as_empowered_by_ignited_ground_chance_%", K::WindGroundBoostChance, PERCENT, TM::FIRE),
        ("wind_skills_count_as_empowered_by_chilled_ground_chance_%", K::WindGroundBoostChance, PERCENT, TM::COLD),
        ("wind_skills_count_as_empowered_by_shocked_ground_chance_%", K::WindGroundBoostChance, PERCENT, TM::LIGHTNING),
        ("base_maximum_number_of_blade_pillars_allowed", K::BuriedBladeLimit, FLAT, TM::NONE),
        ("weaponmaster_skills_can_only_trigger_up_to_X_buried_blades", K::BuriedBladeTriggerLimit, FLAT, TM::NONE),
        ("gain_corrupted_blood_%_maximum_life_on_hit", K::SelfCorruptedBloodOnHitPct, PERCENT, TM::NONE),
        ("jagged_ground_duration_+%", K::GroundDuration, INC, TM::JAGGED_GROUND),
        ("jagged_ground_effect_+%", K::JaggedGroundEffect, INC, TM::NONE),
        ("bleeding_effect_+%_also_applies_to_blood_ground_physical_damage_over_time", K::Flag(F::BleedEffectToBloodGround), FLAG, TM::NONE),
        ("ground_surface_area_of_effect_+%_final", K::AreaOfEffect, MORE, TM::GROUND),
        ("quarterstaff_skills_that_consume_power_charges_count_as_consuming_x_additional_power_charges", K::ExtraChargesConsumed, FLAT, TM::QUARTERSTAFF | TM::POWER),
        ("cannot_poison_enemies_poisoned_by_non_necrotic_poison", K::Flag(F::NoRestackNonNecroticPoison), FLAG, TM::NONE),
        ("non_necrotic_poison_%_chance_to_reapply_on_expiry", K::PoisonReapplyChance, PERCENT, TM::POISON),
        ("keystone_auto_invocation", K::Flag(F::AutoInvocation), FLAG, TM::NONE),
        ("keystone_giants_blood", K::Flag(F::GiantsBlood), FLAG, TM::NONE),
        ("slam_aftershock_chance_%", K::AftershockChance, PERCENT, TM::SLAM),
        ("mace_slam_aftershock_chance_%", K::AftershockChance, PERCENT, TM::MACE | TM::SLAM),
        ("aftershock_area_of_effect_+%", K::AreaOfEffect, INC, TM::AFTERSHOCK),
        // Ailments, buildup, stun, and debuffs (Family 2b)
        ("hit_damage_stun_multiplier_+%", K::Buildup, INC, TM::STUN),
        ("hit_damage_immobilisation_multiplier_+%", K::Buildup, INC, TM::NONE),
        ("hit_damage_pin_multiplier_+%", K::Buildup, INC, TM::PIN),
        ("hit_damage_electrocute_multiplier_+%", K::Buildup, INC, TM::ELECTROCUTE),
        ("ascendancy_tactician_suppressing_fire_hit_damage_immobilisation_multiplier_+%_final", K::Buildup, MORE, TM::NONE),
        ("faster_bleed_%", K::AilmentFaster, INC, TM::BLEED),
        ("base_chance_to_inflict_bleeding_%", K::AilmentChance, PERCENT, TM::BLEED),
        ("projectile_ailment_chance_+%", K::AilmentChance, INC, TM::PROJECTILE | TM::AILMENT),
        ("impale_magnitude_+%", K::ImpaleMagnitude, INC, TM::NONE),
        ("trap_arming_duration_+%", K::DetonationTime, INC, TM::TRAP),
        ("grenade_fuse_duration_+%", K::DetonationTime, INC, TM::GRENADE),
        ("dagger_skills_%_chance_to_fire_doubled_amount_of_projectiles", K::DoubleProjectilesChance, PERCENT, TM::ATTACK | TM::DAGGER),
        ("merging_skills_%_chance_to_fire_doubled_amount_of_projectiles", K::DoubleProjectilesChance, PERCENT, TM::MERGING),
        ("blind_effect_+%", K::BlindEffect, INC, TM::BLIND),
        ("blind_duration_+%", K::BuffDuration, INC, TM::BLIND),
        ("blind_on_shock_inflicted", K::Flag(F::BlindOnShock), FLAG, TM::NONE),
        ("warcries_inflict_blind", K::Flag(F::WarcryInflictsBlind), FLAG, TM::NONE),
        ("ascendancy_chronomancer_apex_of_the_moment_base_slow_aura_value", K::PresenceSlow, (M::Base, U::NegatedPercent), TM::NONE),
        ("abyssal_wasting_effect_+%", K::BuffEffect, INC, TM::WASTING),
        ("base_debuff_slow_magnitude_+%", K::SlowPotency, INC, TM::NONE),
        // Defences, thresholds, deflection, block, recovery, flasks, reservation, costs (Family 3)
        ("freeze_threshold_+%", K::FreezeThreshold, INC, TM::FREEZE),
        ("base_stun_recovery_+%", K::StunRecovery, INC, TM::STUN),
        ("block_recovery_+%", K::StunRecovery, INC, TM::SHIELD),
        ("heavy_stun_poise_decay_rate_+%", K::StunRecovery, INC, TM::ACTIVE_BLOCK),
        ("master_of_elements_evasion_rating_+%_final", K::Evasion, MORE, TM::NONE),
        ("pathfinder_poison_duration_+%_final", K::AilmentDuration, MORE, TM::POISON),
        ("physical_spell_damage_can_pin_on_critical_hit", K::Flag(F::Contributes), FLAG, TM::PHYS | TM::SPELL | TM::CRITICAL | TM::PIN),
        ("extra_life_loss_+%_from_corrupted_blood", K::SelfAilmentEffect, INC, TM::CORRUPTED_BLOOD),
        ("ascendancy_shaman_reactive_growth_elemental_damage_taken_+%_final", K::DamageTaken, MORE, TM::ELEM),
        ("base_max_adaptations", K::Adaptation(A::Max), (M::Override, U::Flat), TM::NONE),
        ("max_adaptations_+", K::Adaptation(A::Max), (M::Total, U::Flat), TM::NONE),
        ("gain_X_adaptation_matching_type_when_hit_by_elemental_damage", K::Adaptation(A::GainOnHit), FLAT, TM::NONE),
        ("ascendancy_druid_shaman_elemental_damage_taken_+%_final_per_matching_adaptation", K::Adaptation(A::DamageTakenPerStack), PERCENT, TM::NONE),
        ("adaptation_duration_ms", K::Adaptation(A::Duration), MILLISECONDS, TM::NONE),
        ("adaptation_duration_+%", K::Adaptation(A::Duration), INC, TM::NONE),
        ("damage_+%_per_fire_adaptation", K::Adaptation(A::DamagePerFire), PERCENT, TM::NONE),
        ("attack_and_cast_speed_+%_per_cold_adaptation", K::Adaptation(A::SpeedPerCold), PERCENT, TM::NONE),
        ("critical_strike_chance_+%_per_lightning_adaptation", K::Adaptation(A::CritPerLightning), PERCENT, TM::NONE),
        ("companion_takes_%_damage_before_you", K::HitDamageRedirect, PERCENT, TM::COMPANION),
        ("deflection_rating_+%", K::DeflectionRating, INC, TM::NONE),
        ("additional_maximum_block_%", K::MaxBlock, (M::Cap, U::PercentPoints), TM::NONE),
        ("shield_evasion_rating_+%", K::SlotEvasionPct, PERCENT, TM::SHIELD),
        ("maximum_energy_shield_from_body_armour_+%", K::SlotEsPct, PERCENT, TM::BODY_ARMOUR),
        ("chill_effectiveness_on_self_+%", K::SelfAilmentEffect, INC, TM::CHILL),
        ("elementalist_chill_maximum_magnitude_override", K::MaxAilmentMagnitude, OVERRIDE_PCT, TM::CHILL),
        ("ignite_effect_on_self_+%", K::SelfAilmentEffect, INC, TM::IGNITE),
        ("shocked_effect_on_self_+%", K::SelfAilmentEffect, INC, TM::SHOCK),
        ("self_elemental_status_duration_-%", K::SelfAilmentDuration, (M::Inc, U::NegatedPercent), TM::ELEM),
        ("recover_%_maximum_life_over_10_seconds_on_reaching_low_life_once_per_30_seconds", K::LowLifeRecovery, PERCENT,TM::NONE),
        ("life_reserved_by_stat_only_for_midnight_bargain_and_infernalist_%", K::LifeReservedPct, PERCENT, TM::NONE),
        ("life_recovery_rate_+%", K::RecoveryRate, INC, TM::LIFE),
        ("mana_recovery_rate_+%", K::RecoveryRate, INC, TM::MANA),
        ("energy_shield_gained_on_block", K::BlockRecovery, FLAT, TM::ES),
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
        ("ascendancy_energy_generated_+%_final", K::MetaEnergyGen, MORE, TM::TRIGGERED),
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
        ("armour_break_taken_+%", K::ArmourBreakTaken, INC, TM::NONE),
        ("armour_break_+%_on_critical_strikes", K::ArmourBreakAmount, INC, TM::CRITICAL),
        ("armour_break_%_of_armour_on_heavy_stunning", K::ArmourBreakOnHeavyStunPct, PERCENT, TM::NONE),
        ("non_damaging_ailment_effect_+%_on_self", K::SelfAilmentEffect, INC, TM::NON_DAMAGING_AILMENT),
        ("exposure_you_inflict_lowers_affected_resistance_by_extra_%", K::ExposureEffect, PERCENT, TM::NONE),
        ("invocation_spell_critical_strike_multiplier_+", K::CritMult, INC, TM::SPELL | TM::INVOCATION),
        ("invocation_spell_chance_to_cost_half_energy_%", K::HalfEnergyChance, PERCENT, TM::INVOCATION),
        ("trigger_skills_refund_half_energy_spent_chance_%", K::EnergyRefundChance, PERCENT, TM::TRIGGERED),
        ("base_mana_cost_efficiency_+%_of_command_skills", K::CostEfficiency, INC, TM::MANA | TM::COMMAND),
        ("maximum_life_%_to_convert_to_twice_as_much_armour_per_1%_chaos_resistance", K::LifeToArmourPerChaosRes, PERCENT, TM::NONE),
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
        // Executed persistent buff stats routed from resolve_active_buffs
        ("skill_base_rage_effect_+%_to_apply", K::BuffEffect, INC, TM::RAGE),
        ("ceaseless_rage_base_rage_regeneration_per_minute", K::RageRegen, PER_MINUTE, TM::NONE),
        ("skill_igneous_shield_grants_block_chance_+%", K::BlockChance, INC, TM::NONE),
        ("herald_of_blood_bleeding_effect_granted_+%", K::AilmentEffect, INC, TM::BLEED),
        ("skill_grants_%_of_physical_hit_damage_you_deal_causes_additional_blood_loss", K::BloodLossOnHit, PERCENT, TM::NONE),
        ("%_of_physical_hit_damage_you_deal_causes_additional_blood_loss", K::BloodLossOnHit, PERCENT, TM::NONE),
        ("base_spell_critical_strike_chance_override_permyriad", K::BaseCritChance, (M::Override, U::Permyriad), TM::SPELL),
        ("tactician_spirit_reservation_+%_final_for_permanent_buffs", K::ReservationAmount, MORE, TM::PERSISTENT_BUFF),
        ("deadeye_movement_speed_penalty_+%_final_while_performing_action", K::MovementPenalty, MORE, TM::NONE),
        ("movement_speed_penalty_+%_while_raising_shield", K::MovementPenalty, INC, TM::ACTIVE_BLOCK),
        ("marked_enemy_accuracy_rating_+%", K::Evasion, (M::Inc, U::NegatedPercent), TM::MARK),
        ("defend_with_%_of_armour_against_critical_hits", K::ArmourDefendPct, OVERRIDE_PCT, TM::CRITICAL),
        ("attacks_chance_to_maim_on_hit_%", K::OnHitChance, PERCENT, TM::ATTACK | TM::MAIM),
        ("mana_remnants_mana_gain_per_globe", K::ManaRemnantGain, FLAT, TM::MANA),
        ("hits_ignore_enemy_monster_physical_damage_reduction_%_chance", K::IgnorePhysDrChance, PERCENT, TM::PHYS),
        ("elemental_damage_reduction_%_from_evasion_rating", K::ChaosDrFromEvasion, PERCENT, TM::ELEM),
        ("chronomancer_damage_taken_+%_final", K::DamageTaken, MORE, TM::NONE),
        ("chronomancer_take_%_of_hit_damage_4_seconds_after_being_hit", K::DelayedHitDamagePct, PERCENT, TM::NONE),
        ("gain_X_valour_every_2_seconds_while_rare_unique_monster_in_presence", K::StackInterval(V::ValourStacks), FLAT, TM::NONE),
        ("gain_guard_equal_to_%_of_damage_blocked_on_block", K::GuardOnBlockPct, PERCENT, TM::NONE),
        ("drain_%_max_mana_to_activate_expended_charms", K::CharmManaDrainPct, PERCENT, TM::CHARM),
        ("skill_alchemists_boon_generate_x_charges_for_any_flask_per_minute", K::ChargesPerMinute, FLAT, TM::FLASK),
        ("energy_shield_from_helmet_+%", K::SlotEsPct, PERCENT, TM::HELMET),
        ("number_of_additional_chains_for_spell_projectiles", K::ProjectileChains, FLAT, TM::SPELL),
        ("additional_critical_strike_chance_permyriad_with_herald_skills", K::BaseCritChance, PERMYRIAD, TM::HERALD),
        ("base_mana_cost_efficiency_+%_of_channelling_skills", K::CostEfficiency, INC, TM::MANA | TM::CHANNEL),
        ("base_thorns_critical_strike_chance", K::BaseCritChance, PERMYRIAD, TM::THORNS),
        ("base_thorns_critical_strike_multiplier_+", K::CritMult, INC, TM::THORNS),
        ("thorns_damage_has_%_chance_to_ignore_armour", K::IgnoreArmourChance, PERCENT, TM::THORNS),
        ("base_life_leech_from_all_thorns_damage_permyriad", K::HitLeech, PERMYRIAD, TM::THORNS | TM::LIFE),
        ("base_deal_thorns_damage_chance_%_on_hit", K::OnHitChance, PERCENT, TM::THORNS),
        ("melee_attack_deal_thorns_damage_chance_%_on_hit", K::OnHitChance, PERCENT, TM::THORNS | TM::MELEE | TM::ATTACK),
        ("hinder_duration_+%", K::BuffDuration, INC, TM::HINDER),
        ("spells_chance_to_hinder_on_hit_%", K::OnHitChance, PERCENT, TM::SPELL | TM::HINDER),
        ("maximum_block_chance_override", K::MaxBlock, OVERRIDE_PCT, TM::NONE),
        ("base_block_chance_luck", K::BlockChanceLuck, FLAT, TM::NONE),
        ("base_deflect_chance_luck", K::DeflectChanceLuck, FLAT, TM::NONE),
        ("elemental_penetration_can_go_down_to_override", K::Flag(F::ElemPenBelowZero), FLAG, TM::ELEM),
        ("chance_for_extra_damage_roll_%", K::ExtraDamageRollChance, PERCENT, TM::NONE),
        ("chance_for_extra_damage_roll_with_lightning_damage_%", K::ExtraDamageRollChance, PERCENT, TM::LIGHTNING),
    ])?;
    #[rustfmt::skip]
    reg_all(reg, T::Minion, &[
        ("minion_command_skill_cooldown_speed_+%", K::CooldownRecovery, INC, TM::MINION | TM::COMMAND),
        ("minion_additional_physical_damage_reduction_%", K::PhysDamageReduction, PERCENT, TM::MINION),
        ("active_skill_minion_damage_+%_final", K::Damage, MORE, TM::MINION),
        ("active_skill_hidden_minion_damage_+%_final", K::Damage, MORE, TM::MINION),
        ("active_skill_minion_life_+%_final", K::Life, MORE, TM::MINION),
        ("active_skill_minion_movement_velocity_+%_final", K::MovementSpeed, MORE, TM::MINION | TM::MOVE),
    ])?;

    // `physical_witch8` (Bone Armour): flat Physical hit damage taken while Defiler is active.
    reg.register_single(
        "bones_buff_physical_damage_taken_+",
        vec![mt(
            T::Player,
            K::DamageTaken,
            FLAT,
            TM::PHYS,
            vec![Tag::at_least(V::DefilerStacks, 1.)],
        )],
    )?;
    // `physical_witch12` (Bone Spike): paired flag + Bone Spell crit bonus consuming 1 Defiler.
    reg.register_multi(
        vec![
            "skill_consume_bones_buff_to_gain_critical_strike_chance_+%".into(),
            "skill_has_consumed_bones_buff_for_critical_strike_chance_+%".into(),
        ],
        vec![
            modifier(
                T::Player,
                K::CritChance,
                INC,
                TM::BONE | TM::SPELL,
                TM::NONE,
                ValueExpr::IfEnabled {
                    slot: 0,
                    flag_slot: 1,
                },
                vec![Tag::at_least(V::DefilerStacks, 1.)],
            ),
            modifier(
                T::Player,
                K::Flag(F::BoneSpellConsumesDefiler),
                FLAG,
                TM::BONE | TM::SPELL,
                TM::NONE,
                ValueExpr::IfEnabled {
                    slot: 1,
                    flag_slot: 1,
                },
                vec![],
            ),
        ],
    )?;
    reg.require_input(
        "chronomancer_grant_cast_speed_+%",
        V::SecondsSinceSandsOfTime,
    );
    // `AscendancySorceress2Notable8` (Quicksand Hourglass) pairs both stats to grant Sands of Time.
    reg.register_multi(
        vec![
            "chronomancer_grant_cast_speed_+%".into(),
            "chronomancer_grant_area_of_effect_+%".into(),
        ],
        vec![modifier(
            T::Player,
            K::Flag(F::SandsOfTime),
            FLAG,
            TM::NONE,
            TM::NONE,
            ValueExpr::IfEnabled {
                slot: 0,
                flag_slot: 1,
            },
            vec![],
        )],
    )?;
    #[rustfmt::skip]
    let flags = [
        ("has_alternating_damage_taken_+%_final", F::RunicInflux),
        ("keystone_feral", F::Feral),
        ("companion_damage_increases_and_reductions_also_affects_you", F::CompanionDamageToPlayer),
        ("minion_damage_increases_and_reductions_also_affects_you", F::MinionDamageToPlayer),
        ("additive_modifiers_to_mana_regeneration_also_apply_to_energy_shield_recharge_rate", F::ManaRegenToEsRecharge),
        ("increases_and_reductions_to_move_speed_apply_to_es_recharge_rate", F::MoveSpeedToEsRecharge),
        ("evasion_rating_also_reduces_physical_damage", F::EvasionAlsoReducesPhys),
        ("keystone_eldritch_battery", F::EldritchBattery),
        ("energy_shield_cannot_be_converted", F::CannotConvertEnergyShield),
        ("keystone_iron_reflexes", F::IronReflexes),
        ("keystone_iron_grip", F::IronGrip),
        ("keystone_iron_will", F::IronWill),
        ("additive_spell_damage_modifiers_apply_to_attack_damage", F::SpellDamageToAttacks),
        ("keystone_blood_magic", F::BloodMagic),
        ("keystone_mana_shield", F::MindOverMatter),
        ("keystone_unwavering_stance", F::UnwaveringStance),
        ("keystone_zealots_oath", F::ZealotsOath),
        ("keystone_hex_master", F::HexMaster),
        ("warcries_debilitate_enemies_for_1_second", F::WarcryDebilitate),
        ("unique_no_curse_delay", F::NoCurseDelay),
        ("you_are_cursed_with_despair", F::SelfDespair),
        ("immune_to_curses", F::CurseImmune),
        ("tactician_grants_aura_to_deployed_totems", F::TacticianTotemAuras),
        ("keystone_avatar_of_fire", F::AvatarOfFire),
        ("chaos_damage_resistance_is_doubled", F::ChaosResistDoubled),
        ("arrow_speed_additive_modifiers_also_apply_to_bow_damage", F::ArrowSpeedToBowDamage),
        ("no_inherent_mana_regeneration", F::NoInherentManaRegen),
        ("spirit_does_not_exist", F::SpiritDoesNotExist),
        ("cannot_gain_spirit_from_equipment", F::CannotGainEquipmentSpirit),
        ("base_should_have_arcane_surge_from_stat", F::GrantArcaneSurge),
        ("arcane_surge_mana_regen_modifier_on_you_applies_to_life_regen_instead", F::ArcaneSurgeToLifeRegen),
        ("keystone_add_mana_to_thresholds_instead_of_energy_shield", F::IndomitableWill),
        ("fully_broken_armour_and_sundered_armour_you_inflict_applies_to_all_damage", F::BrokenArmourHits),
        ("warbringer_overbreak_armour", F::ArmourOverbreak),
        ("base_armour_applies_to_chaos_damage", F::ArmourAppliesToChaos),
        ("sorcery_ward_applies_to_physical_chaos", F::BarrierAllHits),
        ("lightning_resistance_does_not_apply_to_lighting_damage", F::NoLightningResForLightning),
        ("crits_have_culling_strike", F::CritCullingStrike),
        ("critical_strike_chance_cannot_be_rerolled", F::CannotRerollCrit),
        ("you_count_as_full_mana_while_on_low_mana", F::FullManaOnLowMana),
        ("you_count_as_full_life_while_on_low_life", F::FullLifeOnLowLife),
        ("critical_chance_vs_self_is_unlucky", F::EnemyCritChanceUnlucky),
        ("abyssal_wasting_on_hit", F::WastingOnHit),
        ("collect_all_remnants_in_presence_when_losing_stealth", F::CollectOnStealthBreak),
        ("double_adaptation_effect", F::DoubleAdaptationEffect),
    ];
    for (id, flag) in flags {
        reg.register_single(id, vec![mflag(T::Player, flag, TM::NONE)])?;
    }
    reg.register_single(
        "keystone_chaos_inoculation",
        vec![
            mflag(T::Player, F::ChaosInoculation, TM::NONE),
            m(T::Player, K::SelfImmunity, FLAT, TM::BLEED),
        ],
    )?;
    reg.register_single(
        "keystone_darkness",
        vec![
            mflag(T::Player, F::SpiritDoesNotExist, TM::NONE),
            mflag(T::Player, F::Nightguard, TM::NONE),
        ],
    )?;
    reg.register_single(
        "keystone_fire_spells_become_chaos_spells",
        vec![
            crate::EffectOp::ConvertOrGain {
                target: T::Player,
                req: TM::FIRE_SKILL | TM::SPELL,
                exc: TM::NONE,
                from: Some(crate::DamageType::Fire),
                to: crate::DamageType::Chaos,
                expr: ValueExpr::Const(100.),
                is_gain: false,
                window_ms: None,
                tags: vec![],
            },
            mflag(
                T::Player,
                F::Contributes,
                TM::FIRE_SKILL | TM::SPELL | TM::CHAOS | TM::IGNITE,
            ),
            mflag(T::Player, F::IgniteDealsChaos, TM::FIRE_SKILL | TM::SPELL),
        ],
    )?;
    // A spell matching both native types receives Wildsurge only once.
    let mut wildsurge = Vec::new();
    for (kind, exclude) in [(TM::STORM, TM::NONE), (TM::PLANT, TM::STORM)] {
        for (key, factor) in [(K::Damage, 50.), (K::Cost, -50.), (K::SkillDuration, -75.)] {
            wildsurge.push(modifier(
                T::Player,
                key,
                MORE,
                TM::SPELL | kind,
                exclude,
                ValueExpr::Scale { slot: 0, factor },
                vec![],
            ));
        }
    }
    reg.register_single("keystone_wildsurge_incantation", wildsurge)?;
    reg.register_single(
        "keystone_glancing_blows",
        vec![
            mt(
                T::Player,
                K::EvadeChanceLuck,
                FLAT,
                TM::NONE,
                vec![Tag::Scale(-1.)],
            ),
            m(T::Player, K::DeflectChanceLuck, FLAT, TM::NONE),
        ],
    )?;
    reg.register_single(
        "double_evasion_rating_from_gloves_helmets_boots",
        [TM::HELMET, TM::GLOVES, TM::BOOTS]
            .map(|slot| {
                mt(
                    T::Player,
                    K::SlotEvasionPct,
                    MORE,
                    slot,
                    vec![Tag::Scale(100.)],
                )
            })
            .into(),
    )?;
    reg.register_single(
        "halve_evasion_rating_from_body",
        vec![mt(
            T::Player,
            K::SlotEvasionPct,
            MORE,
            TM::BODY_ARMOUR,
            vec![Tag::Scale(-50.)],
        )],
    )?;
    register_conditions(reg)?;
    // Current default Surge duration is eight seconds, including the old minion-death ID.
    let surge = |event| {
        mt(
            T::Player,
            K::Flag(F::GrantArcaneSurge),
            FLAG,
            TM::NONE,
            vec![C::Within(event, 8).into()],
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
    bundle(reg, T::Player, &[
        ("chance_%_to_gain_one_stone_skin_stack_on_immobilising", K::OnImmobiliseChance, PERCENT, TM::TEACHINGS, None),
        ("stone_skin_maximum_stacks", K::StackLimit(V::MountainTeachings), FLAT, TM::NONE, None),
        ("stone_skin_duration_ms", K::BuffDuration, MILLISECONDS, TM::TEACHINGS, None),
        ("stone_skin_grants_damage_reduction_life_threshold_%", K::SmallHitTaken, PERCENT, TM::NONE, None),
    ])?;
    bundle(
        reg,
        T::Player,
        &[
            (
                "max_jade_stacks",
                K::StackLimit(V::JadeStacks),
                FLAT,
                TM::NONE,
                None,
            ),
            (
                "buildup_jade_every_x_ms",
                K::StackInterval(V::JadeStacks),
                MILLISECONDS,
                TM::NONE,
                None,
            ),
            (
                "additional_physical_damage_reduction_%_per_jade",
                K::PhysDamageReduction,
                PERCENT,
                TM::NONE,
                Some(Tag::per_var(V::JadeStacks, 1.)),
            ),
        ],
    )?;
    #[rustfmt::skip]
    let self_used = [
        ("your_slam_aftershock_chance_%", K::AftershockChance, PERCENT, TM::SLAM, vec![]),
        ("your_mace_slam_aftershock_chance_%", K::AftershockChance, PERCENT, TM::SLAM | TM::MACE, vec![]),
        ("shapeshift_slam_skill_aftershock_chance_%", K::AftershockChance, PERCENT, TM::SLAM | TM::SHAPESHIFT, vec![]),
        ("base_slams_you_use_aftershocks_+", K::AftershockChance, PERCENT, TM::SLAM, vec![Tag::Scale(100.)]),
        ("your_aftershock_area_of_effect_+%", K::AreaOfEffect, INC, TM::AFTERSHOCK, vec![]),
        ("stone_skin_grants_attack_damage_+%_final_you_use_yourself", K::Damage, MORE, TM::ATTACK, vec![Tag::Cond(C::HasStoneSkin, false)]),
    ];
    for (id, key, mode, req, tags) in self_used {
        let value = ValueExpr::Slot(0);
        let op = modifier(T::Player, key, mode, req, TM::INDIRECT, value, tags);
        reg.register_single(id, vec![op])?;
    }
    // A party member's break does not grant effects that require your own full break.
    #[rustfmt::skip]
    let full_break = [
        ("maim_enemy_on_full_armour_break", K::Flag(F::EnemyMaimed), FLAG, 1.),
        ("enemies_you_fully_armour_break_count_as_on_full_life", K::Flag(F::EnemyCountsAsFullLife), FLAG, 1.),
        ("broken_armour_enemies_cannot_regenerate_life", K::EnemyLifeRegen, MORE, -100.),
    ];
    for (id, key, mode, scale) in full_break {
        let tags = vec![
            C::EnemyArmourBroken.into(),
            C::EnemyArmourBrokenByYou.into(),
            Tag::Scale(scale),
        ];
        reg.register_single(id, vec![mt(T::Player, key, mode, TM::NONE, tags)])?;
    }
    reg.register_single(
        "hits_ignore_enemy_monster_physical_damage_reduction_against_pinned_enemies",
        vec![mt(
            T::Player,
            K::IgnorePhysDrChance,
            PERCENT,
            TM::PHYS,
            vec![C::EnemyPinned.into(), Tag::Scale(100.)],
        )],
    )?;
    #[rustfmt::skip]
    reg_tagged(reg, T::Player, &[
        ("pin_stops_enemies", K::Flag(F::EnemyCannotAct), FLAG, TM::NONE, C::EnemyPinned),
        ("armour_from_equipped_boots_+%_final_while_totem_active", K::SlotArmourPct, MORE, TM::BOOTS, C::TotemActive),
        ("pinned_enemies_have_impale_magnitude_on_self_+%", K::ImpaleMagnitude, INC, TM::NONE, C::EnemyPinnedByYou),
        ("hit_damage_freeze_multiplier_+%_with_empowered_attacks", K::Buildup, INC, TM::FREEZE | TM::ATTACK, C::EmpoweredAttack),
        ("aggravate_bleeding_when_inflicted_vs_enemies_on_jagged_ground_chance_%", K::AggravateBleedChance, PERCENT, TM::BLEED, C::EnemyOnJaggedGround),
        ("pinned_enemies_have_hex_time_does_not_tick", K::Flag(F::InfiniteCurseDuration), FLAG, TM::CURSE, C::EnemyPinnedByYou),
        ("empowered_slam_aftershock_chance_%", K::AftershockChance, PERCENT, TM::SLAM, C::EmpoweredAttack),
        ("no_self_critical_strike_multiplier_if_red_support_count_highest", K::Flag(F::NoExtraCritDamageTaken), FLAG, TM::NONE, C::MostSupports(V::RedSupportsSocketed)),
        ("empowered_attack_damage_+%", K::Damage, INC, TM::ATTACK, C::EmpoweredAttack),
        ("enemies_cursed_by_you_have_life_regeneration_rate_+%", K::EnemyLifeRegen, INC, TM::NONE, C::EnemyCursedByYou),
        ("enemies_you_curse_cannot_recharge_energy_shield", K::Flag(F::EnemyCannotRechargeEs), FLAG, TM::NONE, C::EnemyCursedByYou),
        ("bloodlust_reveal_weakness", K::Flag(F::RevealWeakness), FLAG, TM::NONE, C::EnemyRareOrUnique),
        ("damage_+%_final_against_bloodlusting_enemies", K::Damage, MORE, TM::NONE, C::EnemyHasOpenWeakness),
        ("movement_speed_+%_against_bloodlusting_enemies", K::MovementSpeed, INC, TM::NONE, C::OpenWeaknessInPresence),
        ("skill_speed_+%_against_bloodlusting_enemies", K::Speed, INC, TM::NONE, C::OpenWeaknessInPresence),
        ("damage_+%_to_rare_and_unique_enemies", K::HitDamage, INC, TM::NONE, C::EnemyRareOrUnique),
        ("ascendancy_assassin_damage_vs_rare_and_unique_enemies_+%_final", K::Damage, MORE, TM::NONE, C::EnemyRareOrUnique),
        ("attack_speed_while_dual_wielding_+%", K::Speed, INC, TM::ATTACK, C::DualWielding),
        ("accuracy_rating_while_dual_wielding_+%", K::Accuracy, INC, TM::ATTACK, C::DualWielding),
        ("damage_vs_shocked_enemies_+%", K::HitDamage, INC, TM::NONE, C::EnemyShocked),
        ("damage_vs_enemies_on_low_life_+%", K::HitDamage, INC, TM::NONE, C::EnemyLowLife),
        ("knockback_chance_%_against_bleeding_enemies_with_hits", K::OnHitChance, PERCENT, TM::KNOCKBACK, C::EnemyBleeding),
        ("crossbow_attack_%_chance_to_not_consume_ammo_if_reloaded_recently", K::CrossbowAmmoConserveChance, PERCENT, TM::ATTACK | TM::CROSSBOW, C::ReloadedRecently),
        ("maim_bleeding_enemies_on_hit_%", K::OnHitChance, PERCENT, TM::ATTACK | TM::MAIM, C::EnemyBleeding),
        ("active_skill_knockback_distance_+%_final_while_dual_wielding", K::KnockbackDistance, MORE, TM::ATTACK, C::DualWielding),
        ("attack_damage_vs_bleeding_enemies_+%", K::Damage, INC, TM::ATTACK, C::EnemyBleeding),
        ("enemies_in_presence_lightning_resist_equal_to_yours", K::Flag(F::EnemyLightningResEqualsYours), FLAG, TM::LIGHTNING, C::EnemyInPresence),
        ("enemies_in_presence_have_no_chaos_resistance", K::Flag(F::EnemyNoResistance), FLAG, TM::CHAOS, C::EnemyInPresence),
        ("enemies_in_presence_are_blinded", K::Flag(F::EnemyBlinded), FLAG, TM::NONE, C::EnemyInPresence),
        ("enemies_in_presence_are_blinded_by_the_wendigo", K::Flag(F::EnemyBlinded), FLAG, TM::NONE, C::EnemyInPresence),
        ("unique_blood_price_enemies_in_presence_have_at_least_%_life_reserved", K::EnemyLifeReservedPct, PERCENT, TM::NONE, C::EnemyInPresence),
        ("enemies_in_presence_are_intimidated", K::Flag(F::Intimidate), FLAG, TM::NONE, C::EnemyInPresence),
        ("enemies_in_presence_have_no_elemental_resistances", K::Flag(F::EnemyNoResistance), FLAG, TM::ELEM, C::EnemyInPresence),
        ("enemies_in_presence_have_exposure", K::Flag(F::NearbyExposure), FLAG, TM::NONE, C::EnemyInPresence),
        ("enemies_in_presence_count_as_low_life", K::Flag(F::EnemyCountsAsLowLife), FLAG, TM::NONE, C::EnemyInPresence),
        ("enemies_in_presence_life_regeneration_+%", K::EnemyLifeRegen, INC, TM::NONE, C::EnemyInPresence),
        ("enemies_you_blind_have_critical_strike_chance_+%", K::EnemyCritChance, INC, TM::NONE, C::EnemyBlinded),
        ("enemies_blinded_by_you_cannot_inflict_damaging_ailments", K::Flag(F::BlindedEnemiesNoDamagingAilments), FLAG, TM::NONE, C::EnemyBlinded),
        ("abyssal_wasting_also_blinds", K::Flag(F::EnemyBlinded), FLAG, TM::NONE, C::EnemyWasting),
        ("abyssal_wasting_also_hinders", K::Flag(F::EnemyHindered), FLAG, TM::NONE, C::EnemyWasting),
        ("abyssal_wasting_also_prevents_enemies_from_applying_elemental_ailments", K::Flag(F::EnemyCannotInflictElementalAilments), FLAG, TM::NONE, C::EnemyWasting),
        ("enemies_killed_while_afflicted_by_abyssal_wasting_grant_+%_flask_charges", K::EnemyChargesGranted, INC, TM::FLASK, C::EnemyWasting),
        ("recover_%_maximum_life_on_killing_poisoned_enemy", K::LifeOnKillPct, PERCENT, TM::LIFE, C::EnemyPoisoned),
        ("recover_X_mana_on_killing_blows_which_are_critical_hits", K::ManaOnKillFlat, FLAT, TM::MANA, C::CriticalKill),
        ("skill_base_ghost_dance_grants_%_evasion_as_es_regeneration_per_minute_if_have_lost_ghost_dance_shroud_recently", K::EsRegenFromEvasion, PER_MINUTE, TM::ES, C::LostGhostShroudRecently),
        ("life_recovery_+%_from_flasks_while_on_low_life", K::FlaskRecovery, INC, TM::FLASK | TM::LIFE, C::OnLowLife),
        ("knight_damage_+%_final_while_surrounded", K::Damage, MORE, TM::NONE, C::WhileSurrounded),
        ("ignites_you_inflict_on_blinded_targets_deal_damage_+%_faster", K::AilmentFaster, INC, TM::IGNITE, C::EnemyBlinded),
        ("surrounded_area_of_effect_+%", K::AreaOfEffect, INC, TM::NONE, C::WhileSurrounded),
        ("ancestral_boosted_attack_damage_+%", K::Damage, INC, TM::ATTACK, C::AncestrallyBoosted),
        ("ancestral_boosted_area_of_effect_+%", K::AreaOfEffect, INC, TM::ATTACK, C::AncestrallyBoosted),
        ("ancestral_boosted_attack_hit_damage_stun_multiplier_+%", K::Buildup, INC, TM::STUN | TM::ATTACK, C::AncestrallyBoosted),
        ("boosted_skills_area_of_effect_+%", K::AreaOfEffect, INC, TM::NONE, C::Boosted),
        ("boosted_skills_damage_+%", K::Damage, INC, TM::NONE, C::Boosted),
        ("ambushing_skill_damage_+%", K::Damage, INC, TM::NONE, C::Ambushing),
        ("ambushing_skill_critical_strike_damage_+%", K::CritMult, INC, TM::NONE, C::Ambushing),
        ("ambushing_strikes_inflict_corrupted_blood_%_damage_dealt", K::CorruptedBloodOnHitPct, PERCENT, TM::ATTACK, C::Ambushing),
        ("critical_hit_chance_+%_against_enemies_entered_your_presence_recently", K::CritChance, INC, TM::NONE, C::Within(V::SecondsSinceEnemyEnteredPresence, 4)),
        ("critical_hit_damage_+%_against_enemies_exited_your_presence_recently", K::CritMult, INC, TM::NONE, C::Within(V::SecondsSinceEnemyLeftPresence, 4)),
        ("critical_strike_multiplier_+_if_gained_power_charge_recently", K::CritMult, INC, TM::NONE, C::Within(V::SecondsSincePowerChargeGained, 4)),
        ("base_leech_amount_+%_if_used_from_readied", K::LeechAmount, INC, TM::NONE, C::UsedFromReadied),
        ("sword_skills_used_from_readied_stance_gain_additional_echoing_strike_chance_%", K::EchoChance, PERCENT, TM::SWORD, C::UsedFromReadied),
        ("damage_+%_against_enemies_with_fully_broken_armour", K::Damage, INC, TM::NONE, C::EnemyArmourBroken),
        ("spell_damage_+%_if_have_consumed_infusion_recently", K::Damage, INC, TM::SPELL, C::ConsumedInfusionRecently),
        ("damage_+%_if_you_have_consumed_a_corpse_recently", K::Damage, INC, TM::NONE, C::ConsumedCorpseRecently),
        ("skill_speed_+%_while_at_maximum_rage", K::Speed, INC, TM::NONE, C::AtMaxRage),
        ("projectile_damage_+%_vs_enemies_within_2m_distance", K::HitDamage, INC, TM::PROJECTILE, C::EnemyCloseRange),
        ("critical_hit_damage_bonus_+%_vs_enemies_within_2m_distance", K::CritMult, INC, TM::PROJECTILE, C::EnemyCloseRange),
        ("boosted_skills_%_chance_to_intimidate_on_hit", K::IntimidateChance, PERCENT, TM::NONE, C::Boosted),
        ("effect_of_initimidate_applied_by_boosted_skills_+%", K::IntimidateEffect, INC, TM::NONE, C::Boosted),
        ("movement_speed_penalty_+%_final_while_performing_action_if_green_support_count_highest", K::MovementPenalty, MORE, TM::NONE, C::MostSupports(V::GreenSupportsSocketed)),
        ("armour_+%_if_hit_enemy_with_melee_attack_recently", K::Armour, INC, TM::NONE, C::MeleeHitEnemyRecently),
        ("stone_skin_grants_damage_taken_+%_final", K::SmallHitTaken, MORE, TM::NONE, C::HasStoneSkin),
        ("stone_skin_grants_stun_threshold_+%_final", K::StunThreshold, MORE, TM::NONE, C::HasStoneSkin),
        ("defend_with_%_armour_while_on_low_life", K::ArmourDefendPct, OVERRIDE_PCT, TM::NONE, C::OnLowLife),
        ("passive_tree_mace_damage_+%_final_vs_heavy_stunned_enemies", K::Damage, MORE, TM::MACE, C::EnemyHeavyStunned),
        ("titan_damage_+%_final_against_heavy_stunned_enemies", K::Damage, MORE, TM::NONE, C::EnemyHeavyStunned),
        ("damage_with_hits_is_lucky_vs_heavy_stunned_enemies", K::Flag(F::LuckyDamage), FLAG, TM::NONE, C::EnemyHeavyStunned),
        ("thorns_damage_is_lucky_against_enemies_with_fully_broken_armour", K::Flag(F::LuckyDamage), FLAG, TM::THORNS, C::EnemyArmourBroken),
        ("life_flask_recovery_amount_%_to_recover_instantly_while_on_low_life", K::FlaskInstantPct, PERCENT, TM::FLASK | TM::LIFE, C::OnLowLife),
        ("gain_X_guard_on_stun", K::GuardPool, FLAT, TM::NONE, C::StunnedEnemyRecently),
        ("gain_X_guard_on_heavy_stun", K::GuardPool, FLAT, TM::NONE, C::HeavyStunnedEnemyRecently),
        ("damage_while_dual_wielding_+%", K::Damage, INC, TM::NONE, C::DualWielding),
        ("melee_damage_+%_at_close_range", K::HitDamage, INC, TM::MELEE, C::EnemyCloseRange),
        ("knight_damage_taken_+%_final_while_surrounded", K::DamageTaken, MORE, TM::NONE, C::WhileSurrounded),
        ("skill_cost_+%_final_if_blue_support_count_highest", K::Cost, MORE, TM::NONE, C::MostSupports(V::BlueSupportsSocketed)),
        ("evasion_rating_+_when_on_low_life", K::Evasion, FLAT, TM::NONE, C::OnLowLife),
        ("ailment_chance_+%_vs_rare_or_unique_enemy", K::AilmentChance, INC, TM::AILMENT, C::EnemyRareOrUnique),
        ("damage_+%_while_in_presence_of_companion", K::Damage, INC, TM::NONE, C::CompanionInPresence),
        ("life_recovery_rate_while_in_presence_of_companion_+%", K::RecoveryRate, INC, TM::LIFE, C::CompanionInPresence),
        ("djinn_ascendancy_energy_shield_recharge_rate_+%_final_on_low_energy_shield", K::EsRechargeRate, MORE, TM::NONE, C::OnLowEs),
        ("skill_speed_+%_while_in_storm_skills_you_use_yourself", K::Speed, INC, TM::NONE, C::InYourStorm),
        ("all_lightning_damage_to_enemies_on_shocked_ground_can_electrocute", K::Flag(F::Contributes), FLAG, TM::LIGHTNING | TM::ELECTROCUTE, C::EnemyOnShockedGround),
        ("attack_damage_+%_when_no_remaining_life_flask_uses", K::Damage, INC, TM::ATTACK, C::NoLifeFlaskUses),
        ("withered_on_hit_%_chance_with_ambushing_dagger_skills", K::OnHitChance, PERCENT, TM::ATTACK | TM::DAGGER | TM::WITHER, C::Ambushing),
        ("projectiles_pierce_enemies_with_fully_broken_armour", K::Projectile(P::PierceChance), PERCENT, TM::NONE, C::EnemyArmourBroken),
        ("sand_disk_damage_+%_final_against_frozen_enemies", K::SandDiskDamage, MORE, TM::NONE, C::EnemyFrozen),
        ("damage_+%_if_applied_damage_ailment_past_8_seconds", K::Damage, INC, TM::NONE, C::Within(V::SecondsSinceInflictedDamagingAilment, 8)),
        ("damage_+%_if_extracted_impale_past_8_seconds", K::Damage, INC, TM::NONE, C::Within(V::SecondsSinceExtractedImpale, 8)),
    ])?;
    reg.register_single(
        "crossbow_damage_+%_per_ammo_type_fired_in_past_10_seconds",
        vec![mt(
            T::Player,
            K::Damage,
            INC,
            TM::CROSSBOW,
            vec![Tag::per_var(V::CrossbowAmmoTypesFiredLastTenSeconds, 1.)],
        )],
    )?;
    reg.register_single(
        "notable_knockback_distance_+%_final_for_blocked_hits",
        vec![m(T::Enemy, K::KnockbackDistance, MORE, TM::ACTIVE_BLOCK)],
    )?;
    reg.register_single(
        "maximum_elemental_resistance_+%_of_each_elemental_damage_type_youve_been_hit_with_recently",
        [
            (TM::FIRE, C::HitByFireRecently),
            (TM::COLD, C::HitByColdRecently),
            (TM::LIGHTNING, C::HitByLightningRecently),
        ]
        .map(|(req, cond)| mt(T::Player, K::MaxResist, PERCENT, req, vec![cond.into()]))
        .into(),
    )?;
    reg.register_single(
        "while_curse_is_50%_expired_curse_effect_+%",
        vec![mt(
            T::Player,
            K::CurseEffect,
            INC,
            TM::CURSE,
            vec![C::EnemyCursed.into(), C::CurseHalfExpired.into()],
        )],
    )?;
    reg.register_single(
        "culling_strike_vs_beasts_while_in_presence_of_beast_companion",
        vec![mt(
            T::Player,
            K::Flag(F::CullingStrike),
            FLAG,
            TM::NONE,
            vec![C::EnemyBeast.into(), C::CompanionInPresence.into()],
        )],
    )?;

    reg.register_single(
        "keystone_withering_disintegration",
        vec![
            mflag(T::Player, F::WitheredHits, TM::CHAOS),
            mflag(T::Player, F::DealNoDot, TM::NONE),
        ],
    )?;
    reg.register_single(
        "withered_enemies_deal_+%_damage",
        vec![mt(
            T::Enemy,
            K::Damage,
            INC,
            TM::NONE,
            vec![Tag::per_var(V::WitheredStacks, 1.)],
        )],
    )?;
    #[rustfmt::skip]
    reg_tagged(reg, T::Enemy, &[
        ("skill_overwhelming_pressure_aura_enemy_ailment_threshold_+%_final", K::EnemyThreshold, MORE, TM::AILMENT, C::EnemyInPresence),
        ("skill_overwhelming_pressure_aura_enemy_stun_threshold_+%_final", K::EnemyThreshold, MORE, TM::STUN, C::EnemyInPresence),
        ("enemies_in_presence_freeze_threshold_+%_final", K::EnemyThreshold, MORE, TM::FREEZE, C::EnemyInPresence),
        ("ignites_apply_fire_resistance_+", K::EnemyResist, PERCENT, TM::FIRE, C::EnemyIgnitedByYou),
        ("pinned_enemies_have_damage_+%", K::Damage, INC, TM::NONE, C::EnemyPinnedByYou),
        ("extra_damage_taken_from_crit_+%_while_totem_active", K::CritMult, INC, TM::NONE, C::TotemActive),
        ("freeze_applies_cold_resistance_+", K::EnemyResist, PERCENT, TM::COLD, C::EnemyFrozen),
        ("enemies_in_presence_have_fire_resistance_%", K::EnemyResist, PERCENT, TM::FIRE, C::EnemyInPresence),
        ("enemies_chaos_resistance_%_while_cursed", K::EnemyResist, PERCENT, TM::CHAOS, C::EnemyCursedByYou),
        ("enemies_damage_taken_+%_while_cursed", K::EnemyDamageTaken, INC, TM::NONE, C::EnemyCursedByYou),
        ("marked_enemy_damage_taken_+%", K::EnemyDamageTaken, INC, TM::NONE, C::EnemyMarked),
        ("marked_enemy_critical_hit_damage_taken_+%", K::EnemyDamageTaken, INC, TM::CRITICAL, C::EnemyMarked),
        ("enemies_in_your_storms_have_resist_all_elements_%", K::EnemyResist, PERCENT, TM::ELEM, C::EnemyInYourStorm),
        ("enemies_in_chilled_ground_take_+%_fire_damage", K::EnemyDamageTaken, INC, TM::FIRE, C::EnemyOnChilledGround),
        ("enemies_in_ignited_ground_take_+%_cold_damage", K::EnemyDamageTaken, INC, TM::COLD, C::EnemyOnIgnitedGround),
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
    for (pool, shield, source) in [
        ("maximum_life", "maximum_energy_shield", SR::BaseLife),
        ("mana", "energy_shield", SR::BaseMana),
    ] {
        for (defence, key) in [("armour", K::Armour), (shield, K::GainedEnergyShield)] {
            let gain = mt(T::Player, key, PERCENT, TM::NONE, vec![percent(source)]);
            reg.register_single(format!("{pool}_%_to_gain_as_{defence}"), vec![gain])?;
        }
    }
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
            MILLISECONDS,
            TM::NONE,
            vec![positive_stat(SR::LowestItemEs), Tag::Scale(-1.)],
        )],
    )?;
    for (stat, condition) in [
        ("double_evasion_rating_while_sprinting", C::Sprinting),
        (
            "double_evasion_rating_if_you_havent_been_hit_recently",
            C::NotHitRecently,
        ),
    ] {
        reg.register_single(
            stat,
            vec![mt(
                T::Player,
                K::Evasion,
                MORE,
                TM::NONE,
                vec![condition.into(), Tag::Scale(100.)],
            )],
        )?;
    }
    for (stat, key) in [
        (
            "spell_damage_+%_per_100_max_life_with_non_channelling_skills",
            K::Damage,
        ),
        (
            "spell_critical_strike_chance_+%_per_100_max_life_with_non_channelling_skills",
            K::CritChance,
        ),
        (
            "spell_ailment_magnitude_+%_per_100_max_life_with_non_channelling_skills",
            K::AilmentEffect,
        ),
    ] {
        reg.register_single(
            stat,
            vec![modifier(
                T::Player,
                key,
                INC,
                TM::SPELL,
                TM::CHANNEL,
                ValueExpr::Slot(0),
                vec![per(SR::MaxLife, 100.)],
            )],
        )?;
    }
    let five = |v| Tag::at_least(v, 5.);
    let max_res = |mask, tags| vec![mt(T::Player, K::MaxResist, PERCENT, mask, tags)];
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
            INC,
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
            PERCENT,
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
                PER_MINUTE,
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
        ("recover_%_of_maximum_life_on_block", K::BlockRecovery, PERCENT, TM::LIFE, percent(SR::MaxLife)),
        ("recover_energy_shield_equal_to_%_of_armour_rating_over_4_seconds_on_block", K::BlockRecovery, PERCENT, TM::ES, percent(SR::Armour)),
        ("corrupted_blood_%_max_life_removal_per_minute", K::ResourceLoss, PER_MINUTE, TM::CORRUPTED_BLOOD, percent(SR::MaxLife)),
        ("current_energy_shield_%_as_physical_damage_reduction", K::PhysArmourBonus, FLAT, TM::PHYS, percent(SR::CurrentEs)),
        ("current_energy_shield_%_as_elemental_damage_reduction", K::PhysArmourBonus, FLAT, TM::ELEM, percent(SR::CurrentEs)),
        ("your_life_cannot_change_while_you_have_energy_shield", K::Flag(F::EternalLife), FLAG, TM::NONE, positive_stat(SR::CurrentEsPct)),
        ("base_body_armour_permyriad_to_gain_as_physical_thorns_damage", K::Thorns, PERMYRIAD, TM::PHYS, percent(SR::BodyArmour)),
        ("gain_physical_thorns_damage_equal_to_x%_of_maximum_life", K::Thorns, PERCENT, TM::PHYS, percent(SR::MaxLife)),
        ("added_thorns_cold_base_damage_%_of_maximum_mana", K::Thorns, PERCENT, TM::COLD, percent(SR::MaxMana)),
        ("movement_speed_+%_if_all_equipped_armour_items_grant_evasion", K::MovementSpeed, INC, TM::NONE, positive_stat(SR::LowestItemEvasion)),
        ("defend_with_%_armour_while_you_have_energy_shield", K::ArmourDefendPct, OVERRIDE_PCT, TM::NONE, positive_stat(SR::CurrentEsPct)),
        ("add_%_maximum_energy_shield_to_ailment_threshold", K::AilmentThreshold, PERCENT, TM::NONE, percent(SR::ThresholdEsPool)),
        ("add_%_maximum_energy_shield_to_freeze_threshold", K::FreezeThreshold, PERCENT, TM::FREEZE, percent(SR::MaxEs)),
        ("evasion_rating_%_to_gain_as_armour", K::Armour, PERCENT, TM::NONE, percent(SR::BaseEvasion)),
        ("attack_maximum_added_lightning_damage_%_of_maximum_mana", K::DamageMax, PERCENT, TM::ATTACK | TM::LIGHTNING, percent(SR::MaxMana)),
        ("projectile_damage_+%_per_pierced_enemy", K::Projectile(P::AfterPierce), INC, TM::NONE, per(SR::TargetsPierced, 1.)),
        ("fragment_skill_area_of_effect_+%_per_second_of_detonation_time", K::AreaOfEffect, INC, TM::FRAGMENT, per(SR::DetonationTime, 1.)),
        // These grant area bonuses while wielding, including to spells.
        ("two_handed_melee_area_damage_+%", K::Damage, INC, TM::AREA, Tag::Equipped(TM::TWO_HAND | TM::MELEE_WEAPON)),
        ("two_handed_melee_area_of_effect_+%", K::AreaOfEffect, INC, TM::NONE, Tag::Equipped(TM::TWO_HAND | TM::MELEE_WEAPON)),
        ("damage_+%_with_shield_skills_per_2%_attack_block", K::Damage, INC, TM::SHIELD_SKILL, per(SR::BlockChance, 2.0)),
        ("tactician_artillery_ballista_aura_damage_+%_final_vs_immobilised_enemies", K::Damage, MORE, TM::NONE, C::EnemyImmobilised.into()),
        ("gain_X_max_life_per_8_armour_on_equipped_helmet", K::Life, FLAT, TM::NONE, per(SR::HelmetArmour, 8.0)),
        ("gain_X_max_mana_per_3_armour_on_equipped_helmet", K::Mana, FLAT, TM::NONE, per(SR::HelmetArmour, 3.0)),
        ("spirit_+_if_at_least_200_strength", K::Spirit, FLAT, TM::NONE, Tag::StatThresh { stat: SR::Strength, op: CmpOp::Ge, val: 200. }),
        ("spirit_+_if_at_least_200_dexterity", K::Spirit, FLAT, TM::NONE, Tag::StatThresh { stat: SR::Dexterity, op: CmpOp::Ge, val: 200. }),
        ("spirit_+_if_at_least_200_intelligence", K::Spirit, FLAT, TM::NONE, Tag::StatThresh { stat: SR::Intelligence, op: CmpOp::Ge, val: 200. }),
        ("X_life_per_4_dexterity", K::Life, FLAT, TM::NONE, per(SR::Dexterity, 4.)),
        ("spirit_+_per_empty_charm_slot", K::Spirit, FLAT, TM::NONE, per(SR::EmptyCharmSlots, 1.)),
        ("spell_damage_+%_per_10_spirit", K::Damage, INC, TM::SPELL, per(SR::Spirit, 10.)),
        ("recover_%_of_evasion_rating_on_equipped_items_as_life_over_4_seconds_when_you_deflect", K::LifeOnDeflect, FLAT, TM::LIFE, percent(SR::EquippedEvasion)),
        ("spell_damage_+%_per_100_maximum_mana", K::Damage, INC, TM::SPELL, per(SR::MaxMana, 100.0)),
        ("unholy_might_granted_magnitude_+%_per_100_maximum_mana", K::BuffEffect, INC, TM::UNHOLY_MIGHT, per(SR::MaxMana, 100.)),
        ("evasion_rating_+_per_1_helmet_energy_shield", K::Evasion, FLAT, TM::NONE, per(SR::HelmetEs, 1.0)),
        ("+1_spirit_per_X_evasion_rating_on_body_armour", K::Spirit, FLAT, TM::NONE, Tag::InvPerStat { stat: SR::BodyEvasion }),
        ("+1_spirit_per_X_energy_shield_on_body_armour", K::Spirit, FLAT, TM::NONE, Tag::InvPerStat { stat: SR::BodyEs }),
        ("maximum_energy_shield_+1_per_x_body_armour_evasion_rating", K::EnergyShield, FLAT, TM::NONE, Tag::InvPerStat { stat: SR::BodyEvasion }),
        ("attack_damage_+%_per_75_armour_or_evasion_on_shield", K::Damage, INC, TM::ATTACK, per(SR::ShieldArmourOrEvasion, 75.0)),
        ("charge_mastery_skill_speed_+%_with_frenzy_charges", K::Speed, INC, TM::NONE, positive(V::FrenzyCharges)),
        // Unlike the unsuffixed recoup stat, this template redirects damage before Life.
        ("damage_taken_goes_to_mana_%_per_power_charge", K::ManaBeforeLife, PERCENT, TM::NONE, Tag::per_var(V::PowerCharges, 1.)),
        ("charge_mastery_crit_chance_+%_with_power_charges", K::CritChance, INC, TM::NONE, positive(V::PowerCharges)),
        ("gain_frenzy_charge_every_x_ms_at_maximum_sacrificial_flame", K::Charge(crate::rules::Charge::Interval), MILLISECONDS, TM::FRENZY, Tag::at_least(V::SacrificialFlames, 3.)),
        ("attack_speed_+%_if_rare_or_unique_enemy_nearby", K::Speed, INC, TM::ATTACK, positive(V::NearbyRareOrUniqueEnemies)),
        ("knight_damage_+%_final_when_there_is_exactly_one_rare_or_unique_enemy_in_your_presence", K::Damage, MORE, TM::NONE, Tag::VarThresh { var: V::NearbyRareOrUniqueEnemies, op: CmpOp::Eq, val: 1. }),
        ("knight_damage_taken_+%_final_when_there_is_exactly_one_rare_or_unique_enemy_in_your_presence", K::DamageTaken, MORE, TM::NONE, Tag::VarThresh { var: V::NearbyRareOrUniqueEnemies, op: CmpOp::Eq, val: 1. }),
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
        ("unique_body_armour_maximum_energy_shield_override_is_%_of_strength", K::EnergyShield, OVERRIDE_PCT, TM::NONE, percent(SR::Strength)),
        ("trinity_skill_speed_+%_while_all_resonance_is_at_least_250_to_grant", K::Speed, INC, TM::NONE, Tag::at_least(V::TrinityResonance, 250.0)),
        ("armour_+_from_%_strength_requirements_from_boots_gloves_helmets", K::Armour, FLAT, TM::NONE, percent(SR::BootsGlovesHelmetReqStr)),
        ("armour_+_per_1_spirit", K::Armour, FLAT, TM::NONE, per(SR::Spirit, 1.0)),
        ("armour_+_per_1_boots_energy_shield", K::Armour, FLAT, TM::NONE, per(SR::BootsEs, 1.0)),
        ("evasion_rating_+_per_1_armour_on_gloves", K::Evasion, FLAT, TM::NONE, per(SR::GlovesArmour, 1.0)),
        ("base_maximum_life_%_to_gain_as_maximum_ward", K::Ward, PERCENT, TM::NONE, percent(SR::BaseLife)),
        ("ward_+_per_armour_and_evasion_rating_on_body_armour", K::Ward, FLAT, TM::NONE, per(SR::BodyArmourAndEvasion, 5.)),
        ("ward_+_per_maximum_energy_shield_on_body_armour", K::Ward, FLAT, TM::NONE, per(SR::BodyEs, 5.)),
        ("regenerate_mana_equal_to_x%_of_life_per_minute", K::ManaRegen, PER_MINUTE, TM::NONE, percent(SR::MaxLife)),
        ("elemental_resistance_%_per_stackable_unique_jewel", K::Resist, PERCENT, TM::ELEM, Tag::per_var(V::GrandSpectrumCount, 1.0)),
        ("lich_mana_cost_+%_final_if_you_have_no_energy_shield", K::Cost, MORE, TM::MANA, Tag::StatThresh { stat: SR::CurrentEsPct, op: CmpOp::Le, val: 0.0 }),
        ("energy_shield_+_per_8_helmet_armour", K::EnergyShield, FLAT, TM::NONE, per(SR::HelmetArmour, 8.0)),
        ("damage_+%_per_1%_block_chance", K::Damage, INC, TM::NONE, per(SR::BlockChance, 1.0)),
        ("damage_+%_vs_enemies_affected_by_status_ailments", K::HitDamage, INC, TM::NONE, positive(V::EnemyElementalAilments)),
        ("exposure_does_not_expire_on_enemies_affected_by_elemental_ailments", K::Flag(F::ExposureNeverExpires), FLAG, TM::EXPOSURE, positive(V::EnemyElementalAilments)),
        ("spell_damage_+%_with_spells_that_cost_life", K::Damage, INC, TM::SPELL, positive(V::SkillLifeCost)),
        ("abyss_mod_spell_damage_+%_final_with_spells_that_cost_life", K::Damage, MORE, TM::SPELL, positive(V::SkillLifeCost)),
        ("ascendancy_beidats_gaze_mana_+_per_X_maximum_life", K::Mana, FLAT, TM::NONE, Tag::InvPerStat { stat: SR::MaxLife }),
        ("ascendancy_beidats_hand_energy_shield_+_per_X_maximum_life", K::EnergyShield, FLAT, TM::NONE, Tag::InvPerStat { stat: SR::MaxLife }),
        ("ascendancy_beidats_will_spirit_+_per_X_maximum_life", K::Spirit, FLAT, TM::NONE, Tag::InvPerStat { stat: SR::MaxLife }),
    ])?;
    reg.register_single(
        "defend_with_%_of_armour_while_not_on_low_energy_shield",
        vec![mt(
            T::Player,
            K::ArmourDefendPct,
            OVERRIDE_PCT,
            TM::NONE,
            vec![Tag::Cond(C::OnLowEs, true), positive_stat(SR::MaxEs)],
        )],
    )?;
    #[rustfmt::skip]
    let per_var = [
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
        ("critical_strike_multiplier_+_per_enemy_pinned_in_past_8_seconds", K::CritMult, TM::NONE, V::EnemiesPinnedLastEightSeconds, 1., Some(50.)),
        ("attack_area_of_effect_+%_per_enemy_ignited_last_8_seconds", K::AreaOfEffect, TM::ATTACK, V::EnemiesIgnitedLastEightSeconds, 1.0, Some(40.0)),
        ("skill_effect_duration_+%_per_enemy_frozen_last_8_seconds", K::SkillDuration, TM::NONE, V::EnemiesFrozenLastEightSeconds, 1.0, Some(40.0)),
        // Despite the native ID, the current client counts blocks in a ten-second window.
        ("movement_speed_+%_for_4_seconds_on_block", K::MovementSpeed, TM::NONE, V::BlocksLastTenSeconds, 1., None),
        ("cast_speed_+%_per_num_unique_spells_cast_in_last_8_seconds", K::Speed, TM::SPELL, V::UniqueSpellsCastRecently, 1.0, None),
        ("damage_+%_per_active_curse_on_self", K::Damage, TM::NONE, V::SelfCurses, 1.0, None),
        ("gain_attack_damage_+%_for_each_your_minion_in_presence_capped", K::Damage, TM::ATTACK, V::MinionsInPresence, 1.0, Some(80.0)),
    ];
    for (id, key, req, var, div, cap) in per_var {
        let tag = Tag::PerVar { var, div, cap };
        let op = mt(T::Player, key, INC, req, vec![tag]);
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
    reg.register_single(
        "lose_%_of_life_and_energy_shield_when_you_use_a_chaos_skill",
        vec![
            mt(
                T::Player,
                K::OnUseResourceLoss,
                PERCENT,
                TM::CHAOS | TM::LIFE,
                vec![percent(SR::MaxLife)],
            ),
            mt(
                T::Player,
                K::OnUseResourceLoss,
                PERCENT,
                TM::CHAOS | TM::ES,
                vec![percent(SR::MaxEs)],
            ),
        ],
    )?;
    Ok(())
}

fn register_groups(reg: &mut BindingRegistry) -> Result<(), String> {
    for (a, b, first, second) in [
        ("strength", "dexterity", K::Strength, K::Dexterity),
        ("strength", "intelligence", K::Strength, K::Intelligence),
        ("dexterity", "intelligence", K::Dexterity, K::Intelligence),
    ] {
        for (id, kind) in [
            (format!("{a}_and_{b}_+%"), INC),
            (format!("base_{a}_and_{b}"), FLAT),
            (format!("additional_{a}_and_{b}"), FLAT),
        ] {
            let pair = [first, second].map(|key| m(T::Player, key, kind, TM::NONE));
            reg.register_single(id, pair.into())?;
        }
    }

    let attributes = [K::Strength, K::Dexterity, K::Intelligence];
    let defences = [K::Armour, K::Evasion, K::EnergyShield];
    #[rustfmt::skip]
    let groups = [
        ("sacred_ground_armour_evasion_energy_shield_+%_final_per_stage", &defences[..], MORE, TM::NONE, Some(Tag::per_var(V::RestorationStages, 1.))),
        ("global_armour_evasion_energy_shield_+%", &defences[..], INC, TM::NONE, None),
        ("vivisection_armour_evasion_energy_shield_+%_final", &defences, MORE, TM::NONE, None),
        ("maximum_life_mana_and_energy_shield_+%", &[K::Life, K::Mana, K::EnergyShield], INC, TM::NONE, None),
        ("stun_and_ailment_threshold_+%_while_surrounded", &[K::StunThreshold, K::AilmentThreshold], INC, TM::NONE, Some(Tag::Cond(C::WhileSurrounded, false))),
        ("hand_wraps_evasion_rating_and_energy_shield_+%_final", &defences[1..], MORE, TM::NONE, None),
        ("all_attributes_+%", &attributes[..], INC, TM::NONE, None),
        ("evasion_and_physical_damage_reduction_rating_+%", &[K::Evasion, K::Armour], INC, TM::NONE, None),
        ("shield_armour_evasion_energy_shield_+%", &[K::SlotArmourPct, K::SlotEvasionPct, K::SlotEsPct], PERCENT, TM::SHIELD, None),
        ("witchhunter_armour_evasion_+%_final", &defences[..2], MORE, TM::NONE, None),
        ("armour_evasion_+%_final", &defences[..2], MORE, TM::NONE, None),
        ("armour_evasion_+%_while_leeching", &defences[..2], INC, TM::NONE, Some(Tag::Cond(C::WhileLeeching, false))),
        ("armour_and_evasion_on_low_life_+%", &defences[..2], INC, TM::NONE, Some(Tag::Cond(C::OnLowLife, false))),
        ("charge_mastery_armour_evasion_energy_shield_+%_final_with_endurance_charges", &defences, MORE, TM::NONE, Some(positive(V::EnduranceCharges))),
        ("global_armour_evasion_energy_shield_while_in_presence_of_companion_+%", &defences, INC, TM::NONE, Some(Tag::Cond(C::CompanionInPresence, false))),
    ];
    for (id, keys, kind, req, tag) in groups {
        let tags = tag.as_slice();
        let ops = keys
            .iter()
            .map(|&key| mt(T::Player, key, kind, req, tags.to_vec()))
            .collect();
        reg.register_single(id, ops)?;
    }
    #[rustfmt::skip]
    let pairs = [
        ("attack_and_cast_speed_+%", K::Speed, INC, [TM::ATTACK, TM::SPELL]),
        ("fire_and_cold_damage_resistance_%", K::Resist, PERCENT, [TM::FIRE, TM::COLD]),
        ("fire_and_lightning_damage_resistance_%", K::Resist, PERCENT, [TM::FIRE, TM::LIGHTNING]),
        ("cold_and_lightning_damage_resistance_%", K::Resist, PERCENT, [TM::COLD, TM::LIGHTNING]),
        ("all_resistances_%", K::Resist, PERCENT, [TM::ELEM, TM::CHAOS]),
        ("additional_maximum_all_resistances_%", K::MaxResist, PERCENT, [TM::ELEM, TM::CHAOS]),
        ("immune_to_ignite_and_shock", K::SelfImmunity, FLAT, [TM::IGNITE, TM::SHOCK]),
    ];
    for (id, key, kind, pair) in pairs {
        reg.register_single(id, pair.map(|req| m(T::Player, key, kind, req)).into())?;
    }
    Ok(())
}

fn register_grants(reg: &mut BindingRegistry) -> Result<(), String> {
    #[rustfmt::skip]
    let guaranteed = [
        ("modifiers_to_maximum_fire_resistance_apply_to_maximum_cold_and_lightning_resistance", K::ShareMaxResist, TM::FIRE, None),
        ("global_knockback", K::OnHitChance, TM::KNOCKBACK, None),
        ("global_maim_on_hit", K::OnHitChance, TM::MAIM, None),
        ("global_bleed_on_hit", K::AilmentChance, TM::BLEED, None),
        ("global_poison_on_hit", K::AilmentChance, TM::POISON, None),
        ("apply_exposure_on_hit_while_ruby_emerald_socketed", K::OnHitChance, TM::EXPOSURE, Some(C::HasRubyEmerald)),
        ("apply_debilitate_on_hit_while_emerald_sapphire_socketed", K::OnHitChance, TM::DEBILITATE, Some(C::HasEmeraldSapphire)),
        ("apply_blind_on_hit_while_ruby_sapphire_socketed", K::OnHitChance, TM::BLIND, Some(C::HasRubySapphire)),
        ("blind_on_hit_vs_enemies_on_full_life", K::OnHitChance, TM::BLIND, Some(C::EnemyFullLife)),
        ("opening_blows_crush_targets", K::OnHitChance, TM::CRUSH, Some(C::EnemyFullLife)),
        ("knockback_on_crit_with_quarterstaff", K::OnHitChance, TM::ATTACK | TM::QUARTERSTAFF | TM::CRITICAL | TM::KNOCKBACK, None),
        ("physical_spells_inflict_bleed", K::AilmentChance, TM::BLEED | TM::SPELL | TM::PHYS, None),
        ("support_rupture_aggravate_bleeding_on_hitting_heavy_stunned_enemy", K::OnHitChance, TM::BLEED, Some(C::EnemyHeavyStunned)),
        ("aggravate_bleeding_when_inflicted_vs_pinned_enemy", K::AggravateBleedChance, TM::BLEED, Some(C::EnemyPinned)),
        ("aggravate_bleeding_when_inflicted_vs_cursed_enemy", K::AggravateBleedChance, TM::BLEED, Some(C::EnemyCursed)),
        ("aggravate_bleeding_inflicted_vs_shocked_enemy", K::AggravateBleedChance, TM::BLEED, Some(C::EnemyShocked)),
    ];
    for (id, key, tag, cond) in guaranteed {
        let mut tags = vec![Tag::Scale(100.)];
        tags.extend(cond.map(Tag::from));
        reg.register_single(id, vec![mt(T::Player, key, PERCENT, tag, tags)])?;
    }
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
        ("damage_taken_from_hits_is_unlucky", K::EnemyUnluckyDamageChance, PERCENT, TM::NONE, 100., vec![]),
        ("charm_enemies_extra_damage_rolls_with_lightning_damage_during_effect", K::EnemyUnluckyDamageChance, PERCENT, TM::CHARM, 100., vec![Tag::Cond(C::CharmActive, false)]),
        ("enemies_you_curse_have_15%_hinder", K::HinderMagnitude, PERCENT, TM::NONE, 15., vec![Tag::Cond(C::EnemyCursedByYou, false)]),
        ("gain_accuracy_rating_equal_to_strength", K::Accuracy, FLAT, TM::NONE, 1., vec![per(SR::Strength, 1.)]),
        ("gain_accuracy_rating_equal_to_intelligence", K::Accuracy, FLAT, TM::NONE, 1., vec![per(SR::Intelligence, 1.)]),
        // Both notables store raw value 2 with no {0} placeholder; the client grants 1x the lower stat.
        ("ailment_threshold_+_from_lowest_of_base_boots_evasion_rating_and_armour", K::AilmentThreshold, FLAT, TM::NONE, 100., vec![percent(SR::BootsMinArmourEvasion)]),
        ("stun_threshold_+_from_lowest_of_base_helmet_evasion_rating_and_armour", K::StunThreshold, FLAT, TM::NONE, 100., vec![percent(SR::HelmetMinArmourEvasion)]),
    ];
    for (id, key, kind, req, value, tags) in grants {
        reg.register_single(id, vec![fixed(key, kind, req, value, tags)])?;
    }
    // Crimson Assault replaces the base duration before duration and speed modifiers.
    let low_ward = || {
        vec![
            Tag::StatThresh {
                stat: SR::MaxWard,
                op: CmpOp::Gt,
                val: 0.,
            },
            Tag::StatThresh {
                stat: SR::CurrentWardPct,
                op: CmpOp::Le,
                val: 35.,
            },
        ]
    };
    reg.register_single(
        "armour_and_evasion_rating_+%_while_on_low_ward",
        [K::Armour, K::Evasion]
            .map(|key| mt(T::Player, key, INC, TM::NONE, low_ward()))
            .into(),
    )?;
    reg.register_single(
        "spells_penetrates_elemental_resist_%_while_on_low_ward",
        vec![mt(
            T::Player,
            K::Penetration,
            PERCENT,
            TM::SPELL | TM::ELEM,
            low_ward(),
        )],
    )?;
    let mut low_ward_minion = vec![Tag::StatThresh {
        stat: SR::MinionInPresence,
        op: CmpOp::Gt,
        val: 0.,
    }];
    low_ward_minion.extend(low_ward());
    reg.register_single(
        "minions_in_presence_have_onslaught_while_you_are_on_low_ward",
        vec![modifier(
            T::Minion,
            K::Flag(F::GrantOnslaught),
            FLAG,
            TM::MINION,
            TM::NONE,
            ValueExpr::Const(1.),
            low_ward_minion,
        )],
    )?;
    reg.register_single(
        "companions_in_presence_have_onslaught_while_you_are_shapeshifted",
        vec![modifier(
            T::Minion,
            K::Flag(F::GrantOnslaught),
            FLAG,
            TM::COMPANION,
            TM::NONE,
            ValueExpr::Const(1.),
            vec![
                Tag::Cond(C::CompanionInPresence, false),
                Tag::Cond(C::Shapeshifted, false),
            ],
        )],
    )?;
    reg.register_single(
        "keystone_crimson_assault",
        vec![
            fixed(K::AggravateBleedChance, PERCENT, TM::BLEED, 100., vec![]),
            fixed(K::AilmentEffect, MORE, TM::BLEED, 50., vec![]),
            fixed(
                K::AilmentDuration,
                (M::Override, U::Flat),
                TM::BLEED,
                1.,
                vec![],
            ),
        ],
    )?;
    let hit = C::Within(V::SecondsSinceEnemyHitOnLowLife, 8);
    reg.register_single(
        "keystone_pain_attunement",
        vec![
            mt(
                T::Player,
                K::Damage,
                MORE,
                TM::NONE,
                vec![hit.into(), Tag::Scale(20.)],
            ),
            mt(T::Enemy, K::CritMult, MORE, TM::NONE, vec![Tag::Scale(50.)]),
        ],
    )?;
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
        reg.register_single(id, vec![m(T::Player, K::ReservationEfficiency, INC, tag)])?;
    }
    let efficiency = |req, exc, kind, value| {
        modifier(
            T::Player,
            K::ReservationEfficiency,
            kind,
            req,
            exc,
            value,
            vec![],
        )
    };
    reg.register_single(
        "reservation_efficiency_+%_of_non_minion_skills",
        vec![efficiency(TM::NONE, TM::MINION, INC, ValueExpr::Slot(0))],
    )?;
    const PENALTY: f64 = -50.;
    reg.register_single(
        reservation::LORD_OF_THE_WILDS,
        vec![
            fixed(K::Spirit, MORE, TM::NONE, PENALTY, vec![]),
            efficiency(TM::NONE, TM::MINION, MORE, ValueExpr::Const(PENALTY)),
        ],
    )?;
    reg.register_single(
        "keystone_2_companions",
        vec![
            efficiency(TM::COMPANION, TM::NONE, MORE, ValueExpr::Const(30.)),
            efficiency(TM::NONE, TM::COMPANION, MORE, ValueExpr::Const(-20.)),
        ],
    )?;
    reg.register_single(
        "keystone_oasis",
        vec![
            mflag(T::Player, F::CannotUseCharms, TM::NONE),
            fixed(K::FlaskRecovery, MORE, TM::FLASK, 30., vec![]),
        ],
    )?;
    reg.register_single(
        "keystone_druidic_rage",
        vec![
            fixed(K::MaxRage, MORE, TM::NONE, 100., vec![]),
            fixed(
                K::RageRegen,
                FLAT,
                TM::NONE,
                1.,
                vec![Tag::per_var(V::RageSpentRecently, 4.)],
            ),
            fixed(K::BuffEffect, MORE, TM::RAGE, -100., vec![]),
        ],
    )?;
    let sight = [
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
    });
    reg.register_single(
        "you_have_stolen_sight_while_blind_enemy_in_your_presence",
        sight.into(),
    )?;
    let tailwind = [
        (K::Speed, TM::ATTACK, 2.),
        (K::Speed, TM::SPELL, 2.),
        (K::MovementSpeed, TM::NONE, 1.),
        (K::Evasion, TM::NONE, 10.),
    ]
    .map(|(key, req, value)| {
        let tag = Tag::PerVar {
            var: V::TailwindStacks,
            div: 1.,
            cap: Some(10. * value),
        };
        fixed(key, INC, req, value, vec![tag])
    });
    reg.register_single("gain_tailwind_stack_on_skill_use", tailwind.into())
}
