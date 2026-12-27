//! Family-expanded conversion, support gem, and conditional rules using orthogonal `ModKey + TagMask + ModTag`.

use crate::rules::{
    AggMode as M, BindingRegistry, ConditionKey as C, EffectOp, FlagId as F, ModKey as K,
    ModTag as Tag, ProjectileStat as P, ScenarioVar as V, StatRef as SR, TagMask as TM,
    TargetSel as T, UnitKind as U,
};
use crate::rules_damage::gain;
use crate::rules_items::{
    FLAG, FLAT, INC, MILLISECONDS, MORE, PER_MINUTE, PERCENT, m, mc, mflag, mt, reg_all,
};
use crate::types::DamageType as D;

// All parameters of a linked effect must come from the same support instance.
#[rustfmt::skip]
fn linked_parameters(reg: &mut BindingRegistry) -> Result<(), String> {
    let mut group = |fields: &[crate::rules_items::Field<'_>]| crate::rules_items::bundle(reg, T::SupportedSkill, fields);
    group(&[
        ("support_arcane_surge_gain_buff_on_%_of_maximum_mana_use_threshold", K::UseThreshold, PERCENT, TM::ARCANE_SURGE, None),
        ("support_arcane_surge_base_duration_ms", K::Flag(F::GrantArcaneSurge), (M::Flag, U::Milliseconds), TM::MANA, Some(Tag::During(V::SecondsSinceSupportedManaThreshold))),
    ])?;
    group(&[
        ("base_decay_to_consume_per_minute", K::DecayConsumption, PER_MINUTE, TM::DOT, None),
        ("base_chaos_damage_to_deal_per_minute_if_target_has_decay", K::DecayBonusDps, PER_MINUTE, TM::DOT, None),
    ])?;
    let infused = || Some(Tag::Cond(C::LightningInfused, false));
    group(&[
        ("active_skill_consumes_a_lightning_infusion", K::InfusionUse, FLAT, TM::SPELL, infused()),
        ("arc_damage_+%_final_from_infusion_consumption", K::Damage, MORE, TM::SPELL, infused()),
        ("arc_chains_gained_from_infusion_consumption", K::ProjectileChains, FLAT, TM::SPELL, infused()),
    ])?;
    for (cost, bonus, resource, unit, condition) in [
        ("support_momentum_distance_travelled_to_gain_momentum", "support_momnetum_damage_+%_final_with_momentum", TM::MOVE, U::Decimetres, C::HaveMomentum),
        ("support_rageforged_consumes_X_rage_to_enrage_skill_use", "support_rageforged_enraged_damage_+%_final", TM::RAGE, U::Flat, C::EnragedSkill),
    ] {
        group(&[
            (cost, K::UseThreshold, (M::Base, unit), resource, None),
            (bonus, K::Damage, MORE, TM::NONE, Some(Tag::Cond(condition, false))),
        ])?;
    }
    for (interval, capacity, req) in [
        ("ancestral_slam_interval_duration", "support_ancestral_slam_big_hit_max_count", TM::SLAM),
        ("ancestral_call_spirit_strike_interval_ms", "support_ancestral_call_strike_is_ancestral_boosted", TM::ATTACK),
    ] {
        group(&[
            (interval, K::AncestralInterval, MILLISECONDS, req, None),
            (capacity, K::AncestralUses, FLAT, req, None),
        ])?;
    }
    group(&[
        ("ancestral_advantage_ancestrally_boost_next_X_attacks_on_consuming_parried", K::BoostsOnParry, FLAT, TM::NONE, None),
        ("ancestral_advantage_cooldown_ms", K::ParryBoostCooldown, MILLISECONDS, TM::NONE, None),
        ("ancestral_advantage_duration_ms", K::ParryBoostDuration, MILLISECONDS, TM::NONE, None),
    ])
}

pub(crate) fn register_supports(reg: &mut BindingRegistry) -> Result<(), String> {
    #[rustfmt::skip]
    reg_all(reg, T::BuffOwner, &[
        ("support_clarity_mana_regeneration_rate_+%", K::ManaRegen, INC, TM::NONE),
        ("support_vitality_life_regeneration_rate_per_minute_%", K::LifeRegenPct, PER_MINUTE, TM::NONE),
        ("support_cannibalism_recover_%_maximum_life_on_kill", K::LifeOnKillPct, PERCENT, TM::LIFE),
        ("support_precision_accuracy_rating_+%", K::Accuracy, INC, TM::NONE),
        ("support_thorns_spirit_cost_thorns_damage_+%", K::Thorns, INC, TM::THORNS),
        ("support_tempered_valour_%_armour_to_apply_to_elemental_damage", K::ArmourAppliesToElem, PERCENT, TM::ELEM),
        ("support_tempered_valour_deflection_rating_%_of_evasion_rating", K::DeflectionFromEvasion, PERCENT, TM::NONE),
        ("support_herbalism_life_recovery_+%_from_life_flasks", K::FlaskRecovery, INC, TM::FLASK | TM::LIFE),
    ])?;
    #[rustfmt::skip]
    let windows = [
        ("unique_gain_onslaught_when_hit_duration_ms", T::Player, F::GrantOnslaught, U::Milliseconds, TM::NONE, V::SecondsSinceEnemyHitYou),
        ("onslaught_buff_duration_on_kill_ms", T::Player, F::GrantOnslaught, U::Milliseconds, TM::NONE, V::SecondsSinceKill),
        ("gain_onslaught_for_x_seconds_when_your_marks_activate", T::Player, F::GrantOnslaught, U::Flat, TM::NONE, V::SecondsSinceMarkActivation),
        ("next_attack_is_ancestrally_boosted_for_x_seconds_on_heavy_stunning_unique_or_rare_enemy", T::Player, F::AncestralReady, U::Flat, TM::ATTACK, V::SecondsSinceRareHeavyStun),
        ("inflict_withered_for_x_seconds_on_unwithered_enemies_when_they_enter_your_presence", T::Player, F::WitherOnEntry, U::Flat, TM::NONE, V::SecondsSinceEnemyEnteredPresence),
        ("support_mothers_declaration_intimidate_enemies_when_they_enter_your_presence_base_duration_ms", T::BuffOwner, F::Intimidate, U::Milliseconds, TM::NONE, V::SecondsSinceEnemyEnteredPresence),
        ("enemies_intimidated_x_seconds_when_immobilised", T::Player, F::Intimidate, U::Flat, TM::NONE, V::SecondsSinceImmobilisingTarget),
        ("enemies_you_blind_have_no_crit_bonus_for_x_seconds", T::Player, F::NoExtraCritDamageTaken, U::Flat, TM::NONE, V::SecondsSinceBlindingTarget),
        ("intimidate_enemies_for_X_seconds_when_they_hit_you", T::Player, F::Intimidate, U::Flat, TM::NONE, V::SecondsSinceEnemyHitYou),
        ("support_atmospheric_mana_spells_usable_without_mana_cost_for_X_ms_on_reaching_low_mana", T::BuffOwner, F::IgnoreInsufficientMana, U::Milliseconds, TM::SPELL, V::SecondsSinceReachingLowMana),
    ];
    for (id, target, flag, unit, req, since) in windows {
        reg.register_single(
            id,
            vec![mt(
                target,
                K::Flag(flag),
                M::Flag,
                unit,
                req,
                vec![Tag::During(since)],
            )],
        )?;
    }
    linked_parameters(reg)?;
    reg.register_single(
        "support_lineage_remnants_grant_cdr_buff_on_collection",
        vec![mt(
            T::BuffOwner,
            K::CooldownRecovery,
            M::Inc,
            U::PercentPoints,
            TM::NONE,
            vec![
                Tag::Scale(5.),
                Tag::PerVar {
                    var: V::KhatalStacks,
                    div: 1.,
                    cap: Some(40.),
                },
            ],
        )],
    )?;
    reg.register_single(
        "local_weapon_no_physical_damage",
        vec![mflag(T::SelfItem, F::LocalWeaponNoPhys, TM::NONE, vec![])],
    )?;
    #[rustfmt::skip]
    let mana_buffs = [
        ("archmage_all_damage_%_to_gain_as_lightning_to_grant_to_non_channelling_spells_per_100_max_mana",
         "archmage_max_mana_permyriad_to_add_to_non_channelled_spell_mana_cost",
         TM::ARCHMAGE, D::Lightning, SR::MaxMana, vec![]),
        ("pyromantic_pact_all_damage_%_to_gain_as_fire_to_grant_to_non_channelling_spells_per_100_current_mana",
         "pyromantic_pact_max_mana_permyriad_to_add_to_non_channelled_spell_mana_cost",
         TM::SPELL, D::Fire, SR::CurrentMana, vec![Tag::ScaleWhen(C::HighMana, 2.)]),
    ];
    for (damage, cost, req, to, stat, scale) in mana_buffs {
        let mut tags = scale.clone();
        tags.push(Tag::PerStat {
            stat,
            div: 100.,
            cap: None,
        });
        let gain = EffectOp::ConvertOrGain {
            target: T::Player,
            req,
            exc: TM::CHANNEL,
            from: None,
            to,
            pct_slot: 0,
            is_gain: true,
            tags,
        };
        if stat == SR::CurrentMana {
            reg.register_input(damage, V::MissingManaPct, gain)?;
        } else {
            reg.register_single(damage, vec![gain])?;
        }
        let mut tags = scale;
        tags.push(Tag::PercentStat {
            stat: SR::MaxMana,
            cap: None,
        });
        reg.register_single(
            cost,
            vec![EffectOp::Mod {
                target: T::Player,
                key: K::BaseCost,
                mode: M::Base,
                unit: U::Permyriad,
                req: req | TM::MANA,
                exc: TM::CHANNEL,
                expr: crate::ValueExpr::Slot(0),
                tags,
            }],
        )?;
    }
    #[rustfmt::skip]
    reg_all(reg, T::SupportedSkill, &[
        ("support_ancestral_call_damage_+%_final", K::Damage, MORE, TM::ATTACK),
        ("support_attack_skills_elemental_damage_+%_final", K::Damage, MORE, TM::ATTACK | TM::ELEM),
        ("support_melee_physical_damage_attack_speed_+%_final", K::Speed, MORE, TM::ATTACK),
        ("support_steel_infusion_elemental_damage_+%_final", K::Damage, MORE, TM::ELEM),
        ("support_mobility_movement_speed_penalty_+%_final_while_performing_action", K::MovementPenalty, MORE, TM::NONE),
        ("support_deliberation_movement_speed_penalty_+%_final_while_performing_action", K::MovementPenalty, MORE, TM::NONE),
        ("support_mobility_damage_+%_final", K::Damage, MORE, TM::NONE),
        ("support_deceleration_projectile_damage_+%_final", K::Damage, MORE, TM::PROJECTILE),
        ("support_spell_cascade_damage_+%_final", K::Damage, MORE, TM::SPELL),
        ("support_spell_cascade_area_of_effect_+%_final", K::AreaOfEffect, MORE, TM::NONE),
        ("support_impending_doom_curse_duration_+%_final", K::SkillDuration, MORE, TM::CURSE),
        ("support_slow_cast_spell_damage_+%_final", K::Damage, MORE, TM::SPELL),
        ("support_slow_cast_cast_speed_+%_final", K::Speed, MORE, TM::SPELL),
        ("support_gem_elemental_damage_+%_final", K::Damage, MORE, TM::ELEM),
        ("support_deliberation_damage_+%_final", K::Damage, MORE, TM::NONE),
        ("support_additional_fissures_damage_+%_final", K::Damage, MORE, TM::NONE),
        ("support_additional_fissures_skill_speed_+%_final", K::Speed, MORE, TM::ATTACK),
        ("support_heft_maximum_physical_damage_+%_final", K::DamageMax, MORE, TM::PHYS),
        ("support_crescendo_non_final_strike_attack_speed_+%", K::Speed, INC, TM::NORMAL_STRIKE),
        ("supplementary_stat_container_attack_speed_+%_final", K::Speed, MORE, TM::ATTACK),
        ("active_skill_projectile_speed_+%_final", K::ProjectileSpeed, MORE, TM::NONE),
        ("active_skill_ignite_chance_+%_final", K::AilmentChance, MORE, TM::IGNITE),
        ("active_skill_shock_chance_+%_final", K::AilmentChance, MORE, TM::SHOCK),
        ("active_skill_ignite_effect_+%_final", K::AilmentEffect, MORE, TM::IGNITE),
        ("active_skill_bleeding_effect_+%_final", K::AilmentEffect, MORE, TM::BLEED),
        ("active_skill_poison_effect_+%_final", K::AilmentEffect, MORE, TM::POISON),
        ("active_skill_chill_effect_+%_final", K::AilmentEffect, MORE, TM::CHILL),
        ("active_skill_shock_effect_+%_final", K::AilmentEffect, MORE, TM::SHOCK),
        ("active_skill_ignite_duration_+%_final", K::AilmentDuration, MORE, TM::IGNITE),
        ("active_skill_electrocute_duration_+%_final", K::AilmentDuration, MORE, TM::ELECTROCUTE),
        ("support_pin_pin_duration_+%_final", K::AilmentDuration, MORE, TM::PIN),
        ("support_pinned_pin_duration_+%_final", K::AilmentDuration, MORE, TM::PIN),
        ("active_skill_freeze_duration_+%_final", K::AilmentDuration, MORE, TM::FREEZE),
        ("active_skill_hit_damage_stun_multiplier_+%_final", K::Buildup, MORE, TM::STUN),
        ("active_skill_pins_as_though_dealt_damage_+%_final", K::Buildup, MORE, TM::PIN),
        ("active_skill_hit_damage_freeze_multiplier_+%_final", K::Buildup, MORE, TM::FREEZE),
        ("active_skill_electrocutes_as_though_dealt_damage_+%_final", K::Buildup, MORE, TM::ELECTROCUTE),
        ("base_skill_effect_duration", K::SkillDuration, MILLISECONDS, TM::NONE),
        ("base_secondary_skill_effect_duration", K::SkillDuration, MILLISECONDS, TM::NONE),
        ("support_area_concentrate_area_damage_+%_final", K::Damage, MORE, TM::AREA),
        ("support_concentrated_effect_skill_area_of_effect_+%_final", K::AreaOfEffect, MORE, TM::NONE),
        ("support_controlled_destruction_spell_damage_+%_final", K::Damage, MORE, TM::SPELL),
        ("support_multiple_damage_+%_final", K::Damage, MORE, TM::NONE),
        ("support_nova_projectiles_damage_+%_final", K::Damage, MORE, TM::NONE),
        ("support_scattershot_skill_speed_+%_final", K::Speed, MORE, TM::NONE),
        ("support_fork_forked_projectile_damage_+%_final", K::Projectile(P::AfterFork), MORE, TM::NONE),
        ("support_pierce_projectile_damage_+%_final_if_pierced_enemy", K::Projectile(P::AfterPierce), MORE, TM::NONE),
        ("support_chain_hit_damage_+%_final_after_chaining", K::Projectile(P::AfterChain), MORE, TM::NONE),
        ("support_slower_projectiles_projectile_speed_+%_final", K::ProjectileSpeed, MORE, TM::PROJECTILE_SPEED),
        ("support_multiple_arrows_projectile_speed_+%_final", K::ProjectileSpeed, MORE, TM::PROJECTILE_SPEED),
        ("cast_speed_additive_modifiers_also_apply_to_projectile_speed_at_%_value", K::ProjectileSpeedFromCast, PERCENT, TM::SPELL),
        ("support_multicast_cast_speed_+%_final", K::Speed, MORE, TM::SPELL),
        ("echoed_spell_area_of_effect_+%", K::AreaOfEffect, INC, TM::SPELL),
        ("support_faster_attacks_damage_+%_final", K::Damage, MORE, TM::ATTACK),
        ("support_hourglass_display_cooldown_time_ms", K::CooldownTime, MILLISECONDS, TM::NONE),
        ("restore_%_life_on_skill_use_per_1000_ms_cooldown", K::LifeOnCooldown, PERCENT, TM::NONE),
        ("support_hourglass_damage_+%_final", K::Damage, MORE, TM::NONE),
        ("support_lingering_mirage_damage_+%_final", K::Damage, MORE, TM::NONE),
        ("trigger_meta_gem_damage_+%_final", K::Damage, MORE, TM::NONE),
        ("support_deadly_heralds_damage_+%_final", K::Damage, MORE, TM::NONE),
        ("support_decay_damage_+%_final", K::Damage, MORE, TM::NONE),
        ("support_decay_decay_inflicted_+%_final", K::Decay, MORE, TM::NONE),
        ("base_decay_to_inflict_per_minute", K::Decay, PER_MINUTE, TM::DOT),
        ("base_chaos_damage_to_deal_per_minute", K::Damage, PER_MINUTE, TM::CHAOS | TM::DOT),
        ("support_reduced_duration_damage_+%_final", K::Damage, MORE, TM::NONE),
        ("support_minion_pact_damage_+%_final", K::Damage, MORE, TM::NONE),
        ("support_trap_damage_+%_final", K::Damage, MORE, TM::TRAP),
        ("support_rage_attack_damage_+%_final", K::Damage, MORE, TM::ATTACK),
        ("support_pinpoint_critical_strike_chance_+%_final", K::CritChance, MORE, TM::NONE),
        ("support_pinpoint_critical_strike_multiplier_+%_final", K::CritMult, MORE, TM::NONE),
        ("support_rapid_decay_damage_over_time_+%_final", K::Damage, MORE, TM::DOT),
        ("support_swift_affliction_damaging_ailment_effect_+%_final", K::AilmentEffect, MORE, TM::DAMAGING_AILMENT),
        ("support_stronger_ignites_hit_damage_+%_final", K::HitDamage, MORE, TM::NONE),
        ("support_deadly_poison_hit_damage_+%_final", K::HitDamage, MORE, TM::NONE),
        ("support_deep_cuts_hit_damage_+%_final", K::HitDamage, MORE, TM::NONE),
        ("support_multi_poison_poison_duration_+%_final", K::AilmentDuration, MORE, TM::POISON),
        ("support_stronger_ignites_ignite_effect_+%_final", K::AilmentEffect, MORE, TM::IGNITE),
        ("support_scouring_flame_ignite_effect_+%_final", K::AilmentEffect, MORE, TM::IGNITE),
        ("support_deadly_poison_poison_effect_+%_final", K::AilmentEffect, MORE, TM::POISON),
        ("support_deep_cuts_bleeding_effect_+%_final", K::AilmentEffect, MORE, TM::BLEED),
        ("support_ignition_chance_to_ignite_+%_final", K::AilmentChance, MORE, TM::IGNITE),
        ("support_hypothermia_hit_damage_freeze_multiplier_+%_final", K::Buildup, MORE, TM::FREEZE),
        ("support_overpower_hit_damage_stun_multiplier_+%_final", K::Buildup, MORE, TM::STUN),
        ("support_brink_hit_damage_stun_multiplier_+%_final", K::Buildup, MORE, TM::STUN),
        ("base_number_of_fissures", K::BaseFissures, FLAT, TM::FISSURE),
        ("base_number_of_additional_fissures", K::ExtraFissures, FLAT, TM::FISSURE),
        ("wall_is_created_along_a_fissure_instead", K::Flag(F::WallOnFissure), FLAG, TM::FISSURE),
        ("wall_maximum_length_+%", K::WallLength, INC, TM::NONE),
        ("active_skill_knockback_distance_+%_final", K::KnockbackDistance, MORE, TM::NONE),
        ("support_arms_length_knockback_distance_+%_final", K::KnockbackDistance, MORE, TM::NONE),
        ("support_focus_curse_curse_delay_+%_final", K::CurseDelay, MORE, TM::CURSE),
        ("support_ritual_curse_curse_delay_+%_final", K::CurseDelay, MORE, TM::CURSE),
        ("support_more_duration_skill_effect_duration_+%_final", K::SkillDuration, MORE, TM::NONE),
        ("support_reduced_duration_skill_effect_duration_+%_final", K::SkillDuration, MORE, TM::NONE),
        ("base_cooldown_speed_+%_final", K::CooldownRecovery, MORE, TM::NONE),
        ("support_cooldown_reduction_cooldown_recovery_+%", K::CooldownRecovery, INC, TM::NONE),
        ("support_inspiration_cost_+%_final", K::Cost, MORE, TM::NONE),
        ("blood_magic_skill_life_cost_+%_final", K::Cost, MORE, TM::LIFE),
        ("support_increased_armour_break_armour_break_amount_+%_final", K::ArmourBreakAmount, MORE, TM::NONE),
        ("support_blasphemy_curse_effect_+%_final", K::Unmodeled, MORE, TM::NONE),
        ("support_buffed_heralds_buff_effect_+%_final", K::Unmodeled, MORE, TM::NONE),
        ("support_totem_life_+%_final", K::Life, MORE, TM::TOTEM),
        ("support_double_barrel_number_of_crossbow_bolts_+", K::CrossbowBolts, FLAT, TM::CROSSBOW),
        ("support_double_barrel_crossbow_reload_speed_-%_final", K::ReloadSpeed, (M::More, U::NegatedPercent), TM::NONE),
        ("support_ammo_conservation_crossbow_reload_speed_+%_final", K::ReloadSpeed, MORE, TM::NONE),
        ("support_auto_shotgun_reload_speed_+%_final", K::ReloadSpeed, MORE, TM::NONE),
        ("support_innervate_chance_to_shock_+%_final", K::AilmentChance, MORE, TM::SHOCK),
        ("support_innervate_buff_base_duration_ms", K::Unmodeled, MILLISECONDS, TM::NONE),
        ("support_damage_+%_final", K::Damage, MORE, TM::NONE),
        ("support_attack_damage_+%_final", K::Damage, MORE, TM::ATTACK),
        ("support_spell_damage_+%_final", K::Damage, MORE, TM::SPELL),
        ("support_elemental_damage_+%_final", K::Damage, MORE, TM::ATTACK | TM::ELEM),
        ("support_melee_physical_damage_+%_final", K::Damage, MORE, TM::MELEE | TM::PHYS),
        ("support_projectile_damage_+%_final", K::Damage, MORE, TM::PROJECTILE),
        ("support_attack_speed_+%_final", K::Speed, MORE, TM::ATTACK),
        ("support_cast_speed_+%_final", K::Speed, MORE, TM::SPELL),
        ("support_critical_strike_chance_+%_final", K::CritChance, MORE, TM::NONE),
        ("support_critical_strike_multiplier_+", K::CritMult, PERCENT, TM::NONE),
        ("support_brutality_physical_damage_+%_final", K::Damage, MORE, TM::PHYS),
        ("projectiles_nova", K::Unmodeled, PERCENT, TM::NONE),
        ("is_source_of_chaining_lightning_damage", K::Flag(F::ChainingLightning), (M::Flag,U::Flat), TM::NONE),
        ("gain_X_wildshard_stacks_on_cast", K::WildshardsPerCast, FLAT, TM::SPELL),
        ("spell_skill_%_chance_to_fire_8_additional_projectiles_in_nova", K::ExtraVolleyChance(8), PERCENT, TM::SPELL),
        ("cannot_consume_infusions", K::Flag(F::CannotConsumeInfusion), (M::Flag,U::Flat), TM::NONE),
        ("cannot_consume_lightning_infusions", K::Flag(F::CannotConsumeInfusion), (M::Flag,U::Flat), TM::LIGHTNING),
    ])?;
    #[rustfmt::skip]
    reg_all(reg, T::Player, &[
        ("unique_quill_rain_damage_+%_final", K::Damage, MORE, TM::ATTACK),
        ("elemental_damage_+%_final", K::Damage, MORE, TM::ELEM),
        ("base_number_of_projectiles", K::BaseProjectiles, FLAT, TM::NONE),
        ("number_of_additional_projectiles", K::ExtraProjectiles, FLAT, TM::NONE),
        ("number_of_chains", K::ProjectileChains, FLAT, TM::PROJECTILE),
        ("life_regeneration_rate_per_minute_%", K::LifeRegenPct, PER_MINUTE, TM::NONE),
        ("life_regeneration_rate_+%", K::LifeRegen, INC, TM::NONE),
        ("demon_form_grants_cast_speed_+%", K::Speed, INC, TM::SPELL),
        ("empower_barrage_base_number_of_barrage_repeats", K::BarrageRepeats, FLAT, TM::NONE),
        ("empower_barrage_damage_-%_final_with_repeated_projectiles", K::BarrageRepeatDamage, (M::More, U::NegatedPercent), TM::NONE),
    ])?;
    #[rustfmt::skip]
    reg_all(reg, T::Minion, &[
        ("feeding_frenzy_minion_damage_+%_final", K::Damage, MORE, TM::MINION),
        ("support_meat_shield_minion_damage_+%_final", K::Damage, MORE, TM::MINION),
        ("support_command_skill_damage_+%_final", K::Damage, MORE, TM::MINION),
        ("feeding_frenzy_minion_damage_taken_+%_final", K::DamageTaken, MORE, TM::MINION),
        ("support_minion_defensive_stance_minion_damage_taken_+%_final", K::DamageTaken, MORE, TM::MINION),
        ("support_trusty_companion_minion_life_+%_final", K::Life, MORE, TM::MINION),
    ])?;
    #[rustfmt::skip]
    reg_all(reg, T::Enemy, &[
        ("base_temporal_chains_other_buff_time_passed_+%_to_apply", K::EnemyExpiry, INC, TM::NONE),
        ("enemy_damage_+%_final_from_curse", K::Damage, MORE, TM::NONE),
    ])?;
    reg.register_single(
        "support_rage_attack_speed_+%_while_not_at_maximum_rage",
        vec![mt(
            T::SupportedSkill,
            K::Speed,
            M::Inc,
            U::PercentPoints,
            TM::ATTACK,
            vec![Tag::Cond(C::AtMaxRage, true)],
        )],
    )?;
    // Defy II: exact Lucky attack damage while surrounded (`(min + 2*max)/3` via `[min, max]`!)
    reg.register_single(
        "attack_damage_is_lucky_if_surrounded",
        vec![mflag(
            T::SupportedSkill,
            F::LuckyDamage,
            TM::ATTACK,
            vec![Tag::Cond(C::WhileSurrounded, false)],
        )],
    )?;

    for (a, b, first, second) in [
        ("cold", "lightning", TM::COLD, TM::LIGHTNING),
        ("fire", "lightning", TM::FIRE, TM::LIGHTNING),
        ("cold", "fire", TM::COLD, TM::FIRE),
    ] {
        reg.register_single(
            format!("support_{a}_and_{b}_damage_+%_final"),
            [first, second]
                .map(|req| m(T::SupportedSkill, K::Damage, M::More, U::PercentPoints, req))
                .into(),
        )?;
    }

    #[rustfmt::skip]
    let cond_rows: &[(&str, T, K, M, TM, C)] = &[
        ("support_attack_damage_spirit_cost_attack_damage_+%_on_low_life", T::BuffOwner, K::Damage, M::Inc, TM::ATTACK, C::OnLowLife),
        ("damage_+%_while_affected_by_a_herald", T::Player, K::Damage, M::Inc, TM::NONE, C::AffectedByHerald),
        ("evasion_rating_+%_if_have_not_been_hit_recently", T::Player, K::Evasion, M::Inc, TM::NONE, C::NotHitRecently),
        ("fire_damage_+%_while_affected_by_herald_of_ash", T::Player, K::Damage, M::Inc, TM::FIRE, C::AffectedByHeraldAsh),
        ("cold_damage_+%_while_affected_by_herald_of_ice", T::Player, K::Damage, M::Inc, TM::COLD, C::AffectedByHeraldIce),
        ("lightning_damage_+%_while_affected_by_herald_of_thunder", T::Player, K::Damage, M::Inc, TM::LIGHTNING, C::AffectedByHeraldThunder),
        ("active_skill_damage_+%_final_while_dual_wielding", T::Player, K::Damage, M::More, TM::NONE, C::DualWielding),
        ("active_skill_attack_speed_+%_final_while_dual_wielding", T::Player, K::Speed, M::More, TM::ATTACK, C::DualWielding),
        ("support_executioner_damage_+%_final_while_on_low_life", T::SupportedSkill, K::Damage, M::More, TM::NONE, C::OnLowLife),
        ("support_executioner_damage_vs_enemies_on_low_life_+%_final", T::SupportedSkill, K::Damage, M::More, TM::NONE, C::EnemyLowLife),
        ("support_voranas_siege_hit_damage_+%_final_vs_isolated_enemies", T::SupportedSkill, K::Damage, M::More, TM::NONE, C::EnemyIsolated),
        ("support_spell_damage_+%_final_while_above_90%_maximum_mana", T::SupportedSkill, K::Damage, M::More, TM::SPELL, C::Above90PctMana),
        ("support_rigwald_attack_speed_+%_in_weapon_set_one", T::SupportedSkill, K::Speed, M::Inc, TM::ATTACK, C::WeaponSetOne),
        ("support_rigwald_damage_+%_final_in_weapon_set_one", T::SupportedSkill, K::Damage, M::More, TM::NONE, C::WeaponSetOne),
        ("support_rigwald_attack_speed_+%_in_weapon_set_two", T::SupportedSkill, K::Speed, M::Inc, TM::ATTACK, C::WeaponSetTwo),
        ("support_rigwald_damage_+%_final_in_weapon_set_two", T::SupportedSkill, K::Damage, M::More, TM::NONE, C::WeaponSetTwo),
        ("skills_are_usable_without_mana_cost_while_surrounded", T::SupportedSkill, K::Flag(F::IgnoreInsufficientMana), M::Flag, TM::NONE, C::WhileSurrounded),
        ("support_bloodlust_melee_physical_damage_+%_final_vs_bleeding_enemies", T::SupportedSkill, K::Damage, M::More, TM::MELEE | TM::PHYS, C::EnemyBleeding),
        ("support_retreating_assault_projectile_damage_+%_final_if_melee_hit_in_past_8_seconds", T::SupportedSkill, K::Damage, M::More, TM::PROJECTILE, C::Within(V::SecondsSinceMeleeHit, 8)),
        ("shield_wall_damage_+%_final_when_slammed", T::SupportedSkill, K::Damage, M::More, TM::NONE, C::ShieldWallSlammed),
        ("spiral_volley_damage_+%_final_when_frenzy_charges_consumed", T::SupportedSkill, K::Damage, M::More, TM::PROJECTILE, C::ConsumedFrenzyChargeRecently),
        ("electrocuted_enemy_damage_taken_+%", T::Enemy, K::EnemyDamageTaken, M::Inc, TM::NONE, C::EnemyElectrocutedByYou),
        ("frozen_monsters_take_increased_damage", T::Enemy, K::EnemyDamageTaken, M::Inc, TM::NONE, C::EnemyFrozen),
    ];
    for &(id, target, key, mode, req, cond) in cond_rows {
        reg.register_single(id, vec![mc(target, key, mode, U::PercentPoints, req, cond)])?;
    }

    for (id, req) in [
        ("hits_ignore_enemy_fire_resistance", TM::FIRE),
        ("hits_ignore_enemy_cold_resistance", TM::COLD),
        ("hits_ignore_enemy_lightning_resistance", TM::LIGHTNING),
        ("hits_ignore_enemy_chaos_resistance", TM::CHAOS),
        ("hits_ignore_enemy_elemental_resistances", TM::ELEM),
    ] {
        reg.register_single(id, vec![mflag(T::Player, F::IgnoreEnemyRes, req, vec![])])?;
    }
    reg.register_single(
        "empowered_skills_treat_enemy_resistances_as_negated_on_elemental_damage_hit_%_chance",
        vec![mflag(
            T::SupportedSkill,
            F::InvertEnemyRes,
            TM::ELEM,
            vec![],
        )],
    )?;
    #[rustfmt::skip]
    reg_all(reg, T::SupportedSkill, &[
        ("inflict_exposure_for_x_ms_on_ignite", K::ExposureDuration, MILLISECONDS, TM::IGNITE),
        ("inflict_exposure_for_x_ms_on_shock", K::ExposureDuration, MILLISECONDS, TM::SHOCK),
        ("support_apply_exposure_for_X_ms_on_freeze", K::ExposureDuration, MILLISECONDS, TM::FREEZE),
        ("all_exposure_on_hit_for_duration_ms", K::ExposureDuration, MILLISECONDS, TM::WARCRY),
    ])?;
    reg.register_single(
        "support_tempered_valour_banner_applies_%_elemental_exposure_per_1000_armour",
        vec![mt(
            T::SupportedSkill,
            K::BannerExposure,
            M::Base,
            U::PercentPoints,
            TM::BANNER,
            vec![Tag::PerStat {
                stat: SR::Armour,
                div: 1000.,
                cap: Some(50.),
            }],
        )],
    )?;
    reg.register_input(
        "spell_skill_%_chance_to_fire_8_additional_projectiles_in_nova_per_wildshard_stack",
        V::Wildshards,
        mt(
            T::SupportedSkill,
            K::ExtraVolleyChance(8),
            M::Base,
            U::PercentPoints,
            TM::SPELL,
            vec![Tag::per_var(V::Wildshards, 1.)],
        ),
    )?;
    register_scaling(reg)?;
    register_gains(reg)?;
    reg.register_single(
        "all_damage_gained_as_cold_instead",
        vec![mflag(T::Player, F::GainAllAsColdInstead, TM::NONE, vec![])],
    )?;
    // A poison can inherit skill duration. Apply a shared roll only once in that context.
    let mut skill = m(
        T::SupportedSkill,
        K::SkillDuration,
        M::More,
        U::PercentPoints,
        TM::NONE,
    );
    if let EffectOp::Mod { exc, .. } = &mut skill {
        *exc = TM::POISON;
    }
    let ailment = m(
        T::SupportedSkill,
        K::AilmentDuration,
        M::More,
        U::PercentPoints,
        TM::DAMAGING_AILMENT,
    );
    reg.register_single(
        "support_swift_affliction_skill_effect_and_damaging_ailment_duration_+%_final",
        vec![skill, ailment],
    )?;
    // The native grammar uses "base_" for pin, electrocution and poison.
    #[rustfmt::skip]
    let contributions = [
        ("pin", TM::PIN, "base_", TM::PHYS | TM::FIRE | TM::COLD | TM::LIGHTNING | TM::CHAOS),
        ("electrocute", TM::ELECTROCUTE, "base_", TM::PHYS | TM::FIRE | TM::COLD | TM::LIGHTNING | TM::CHAOS),
        ("poison", TM::POISON, "base_", TM::FIRE | TM::COLD | TM::LIGHTNING),
        ("freeze", TM::FREEZE, "", TM::PHYS | TM::FIRE | TM::LIGHTNING | TM::CHAOS),
        ("shock", TM::SHOCK, "", TM::PHYS | TM::FIRE | TM::COLD | TM::CHAOS),
        ("ignite", TM::IGNITE, "", TM::COLD | TM::LIGHTNING),
    ];
    for (verb, kind, prefix, sources) in contributions {
        for (dt, element) in D::ALL.into_iter().zip(D::NAMES) {
            let tag = TM::element_req(dt);
            if sources.matches(tag, TM::NONE) {
                reg.register_single(
                    format!("{prefix}{element}_damage_can_{verb}"),
                    vec![mflag(T::Player, F::Contributes, kind | tag, vec![])],
                )?;
            }
        }
        let all = if kind == TM::PIN { "base_all" } else { "all" };
        reg.register_single(
            format!("{all}_damage_can_{verb}"),
            vec![mflag(T::Player, F::Contributes, kind, vec![])],
        )?;
    }
    #[rustfmt::skip]
    let flags = [
        ("support_pin_physical_damage_can_pin", F::Contributes, TM::PHYS | TM::PIN),
        ("base_chaos_damage_can_ignite", F::Contributes, TM::CHAOS | TM::IGNITE),
        ("all_attack_damage_can_electrocute", F::Contributes, TM::ELECTROCUTE | TM::ATTACK),
        ("all_projectile_damage_can_pin", F::Contributes, TM::PIN | TM::PROJECTILE),
        ("all_spell_damage_can_pin", F::Contributes, TM::PIN | TM::SPELL),
        ("final_strike_is_ancestrally_boosted", F::AncestralReady, TM::FINAL_STRIKE),
        ("repeat_last_step_of_combo_attack", F::RepeatFinalStrike, TM::NONE),
        ("cannot_stun", F::CannotBuild, TM::STUN),
        ("cannot_electrocute", F::CannotBuild, TM::ELECTROCUTE),
        ("cannot_pin", F::CannotBuild, TM::PIN),
    ];
    for (id, flag, req) in flags {
        reg.register_single(id, vec![mflag(T::Player, flag, req, vec![])])?;
    }
    // Support & active-skill implicit restriction/behavior flags.
    for &(id, flag) in &[
        ("global_always_hit", F::AlwaysHit),
        ("global_cannot_crit", F::CannotCrit),
        ("deal_no_elemental_damage", F::DealNoElementalDamage),
        ("base_deal_no_chaos_damage", F::DealNoChaosDamage),
        ("support_pin_buildup_pin_instead_of_stun", F::StunToPin),
        (
            "poison_duration_is_skill_duration",
            F::PoisonUsesSkillDuration,
        ),
        ("never_freeze", F::CannotFreeze),
        ("never_ignite", F::CannotIgnite),
        ("never_shock", F::CannotShock),
        ("lightning_damage_cannot_shock", F::CannotShock),
        ("cannot_cause_bleeding", F::CannotBleed),
        ("crossbow_skill_has_no_ammo", F::CrossbowNoAmmo),
    ] {
        reg.register_single(id, vec![mflag(T::SupportedSkill, flag, TM::NONE, vec![])])?;
    }
    for id in [
        "cannot_inflict_elemental_ailments",
        "active_skill_never_freeze_shock_ignite",
    ] {
        reg.register_single(
            id,
            vec![
                mflag(T::SupportedSkill, F::CannotIgnite, TM::NONE, vec![]),
                mflag(T::SupportedSkill, F::CannotShock, TM::NONE, vec![]),
                mflag(T::SupportedSkill, F::CannotFreeze, TM::NONE, vec![]),
                mflag(T::SupportedSkill, F::CannotBuild, TM::ELECTROCUTE, vec![]),
            ],
        )?;
    }
    Ok(())
}

fn register_scaling(reg: &mut BindingRegistry) -> Result<(), String> {
    reg.register_single(
        "support_double_number_of_cooldown_uses",
        vec![mt(
            T::SupportedSkill,
            K::CooldownUses,
            M::More,
            U::PercentPoints,
            TM::NONE,
            vec![Tag::Scale(100.)],
        )],
    )?;
    let at_range = Tag::DistanceRamp {
        near: 35.,
        far: 70.,
        near_mult: 0.,
        far_mult: 1.,
    };
    #[rustfmt::skip]
    let ramps = [
        ("support_close_combat_attack_damage_+%_final_from_distance", T::SupportedSkill, K::Damage, M::More, TM::ATTACK, Tag::DistanceRamp { near: 10., far: 35., near_mult: 1., far_mult: 0. }),
        ("support_far_combat_attack_damage_+%_final_from_distance", T::SupportedSkill, K::Damage, M::More, TM::ATTACK, at_range.clone()),
        ("deadeye_projectile_damage_+%_final_max_as_distance_travelled_increases", T::Player, K::Damage, M::More, TM::PROJECTILE, at_range.clone()),
        ("deadeye_projectile_damage_+%_final_max_as_distance_travelled_decreases", T::Player, K::Damage, M::More, TM::PROJECTILE, Tag::DistanceRamp { near: 35., far: 70., near_mult: 1., far_mult: 0. }),
        ("arrow_critical_strike_damage_+%_max_as_distance_travelled_increases", T::Player, K::CritMult, M::Base, TM::PROJECTILE | TM::BOW, at_range),
    ];
    for (id, target, key, mode, req, ramp) in ramps {
        reg.register_single(
            id,
            vec![mt(target, key, mode, U::PercentPoints, req, vec![ramp])],
        )?;
    }
    #[rustfmt::skip]
    let counts = [
        ("support_uhtred_damage_+%_final_per_different_cooldown_skill_in_last_8_seconds", T::SupportedSkill, K::Damage, MORE, TM::NONE, V::CooldownSkillsUsedLastEightSeconds, 1.),
        ("cooldown_recovery_rate_+%_per_different_skill_with_cooldown_used_in_last_8_seconds", T::Player, K::CooldownRecovery, INC, TM::NONE, V::CooldownSkillsUsedLastEightSeconds, 1.),
        ("hit_damage_+%_per_different_skill_on_cooldown", T::Player, K::HitDamage, INC, TM::NONE, V::SkillsOnCooldown, 1.),
        ("support_cast_speed_+%_per_num_unique_spells_cast_in_last_8_seconds", T::SupportedSkill, K::Speed, INC, TM::SPELL, V::UniqueSpellsCastRecently, 1.),
        ("faster_poison_%_per_current_rage", T::SupportedSkill, K::AilmentFaster, INC, TM::POISON, V::Rage, 1.),
        ("support_medveds_felling_attack_speed_+%_per_5_rage", T::SupportedSkill, K::Speed, INC, TM::ATTACK, V::Rage, 5.),
        ("demon_form_spell_damage_+%_final_per_stack", T::Player, K::Damage, MORE, TM::SPELL, V::DemonFlameStacks, 1.),
        ("empower_barrage_number_of_barrage_repeats_per_frenzy_charge", T::Player, K::BarrageRepeats, FLAT, TM::NONE, V::FrenzyCharges, 1.),
        ("damage_+%_per_enemy_elemental_ailment", T::Player, K::Damage, INC, TM::NONE, V::EnemyElementalAilments, 1.),
        ("support_elemental_armament_attack_damage_+%_final_per_elemental_ailment_on_target", T::SupportedSkill, K::Damage, MORE, TM::ATTACK, V::EnemyElementalAilments, 1.),
    ];
    for (id, target, key, (mode, unit), req, var, div) in counts {
        reg.register_single(
            id,
            vec![mt(
                target,
                key,
                mode,
                unit,
                req,
                vec![Tag::per_var(var, div)],
            )],
        )?;
    }
    for (id, key, mode, unit) in [
        (
            "spiral_volley_damage_+%_final_per_frenzy_charge_consumed",
            K::Damage,
            M::More,
            U::PercentPoints,
        ),
        (
            "spiral_volley_X_chains_per_frenzy_charge_consumed",
            K::ProjectileChains,
            M::Base,
            U::Flat,
        ),
    ] {
        let tags = vec![
            Tag::Cond(C::ConsumedFrenzyChargeRecently, false),
            Tag::per_var(V::FrenzyCharges, 1.),
        ];
        reg.register_single(
            id,
            vec![mt(T::SupportedSkill, key, mode, unit, TM::PROJECTILE, tags)],
        )?;
    }
    Ok(())
}

fn register_gains(reg: &mut BindingRegistry) -> Result<(), String> {
    #[rustfmt::skip]
    let rows = [
        ("support_ice_bite_buff_grant_%_added_cold_attack_damage", T::SupportedSkill, TM::ATTACK, None, D::Cold, Some(C::HasIceBite)),
        ("support_innervate_buff_grant_%_added_lightning_attack_damage", T::SupportedSkill, TM::ATTACK, None, D::Lightning, None),
        ("support_charged_shots_%_damage_to_gain_as_lightning", T::SupportedSkill, TM::ATTACK, None, D::Lightning, None),
        ("physical_damage_%_to_gain_as_fire_vs_heavy_stunned", T::Player, TM::NONE, Some(D::Physical), D::Fire, Some(C::EnemyHeavyStunned)),
        ("non_skill_base_all_damage_%_to_gain_as_fire_with_skills_that_have_consumed_frenzy_charges", T::Player, TM::NONE, None, D::Fire, Some(C::ConsumedFrenzyChargeRecently)),
        ("non_skill_base_all_damage_%_to_gain_as_cold_with_skills_that_have_consumed_frenzy_charges", T::Player, TM::NONE, None, D::Cold, Some(C::ConsumedFrenzyChargeRecently)),
    ];
    for (id, target, req, from, to, condition) in rows {
        let tags = condition
            .into_iter()
            .map(|cond| Tag::Cond(cond, false))
            .collect();
        reg.register_single(id, vec![gain(target, req, from, to, tags)])?;
    }
    let per = Tag::per_var(V::SocketedRunes, 1.);
    reg.register_single(
        "non_skill_base_all_damage_%_to_gain_as_random_element_per_socketed_rune",
        [D::Fire, D::Cold, D::Lightning]
            .map(|to| {
                gain(
                    T::Player,
                    TM::NONE,
                    None,
                    to,
                    vec![per.clone(), Tag::Scale(1. / 3.)],
                )
            })
            .into(),
    )
}
