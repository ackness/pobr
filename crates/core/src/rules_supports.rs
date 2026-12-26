//! Family-expanded conversion, support gem, and conditional rules using orthogonal `ModKey + TagMask + ModTag`.

use crate::rules::{
    AggMode as M, BindingRegistry, ConditionKey as C, EffectOp, FlagId as F, ModKey as K,
    ModTag as Tag, ScenarioVar as V, StatRef as SR, TagMask as TM, TargetSel as T, UnitKind as U,
};
use crate::rules_damage::gain;
use crate::rules_items::{m, mc, mflag, mt, reg_all};
use crate::types::DamageType as D;

pub(crate) fn register_supports(reg: &mut BindingRegistry) -> Result<(), String> {
    for (id, target, unit, since) in [
        (
            "support_mothers_declaration_intimidate_enemies_when_they_enter_your_presence_base_duration_ms",
            T::BuffOwner,
            U::Milliseconds,
            V::SecondsSinceEnemyEnteredPresence,
        ),
        (
            "intimidate_enemies_for_X_seconds_when_they_hit_you",
            T::Player,
            U::Flat,
            V::SecondsSinceEnemyHitYou,
        ),
    ] {
        reg.register_single(
            id,
            vec![mt(
                target,
                K::Flag(F::Intimidate),
                M::Flag,
                unit,
                TM::NONE,
                vec![Tag::During(since)],
            )],
        )?;
    }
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
    // Archmage expressed purely via orthogonal ConvertOrGain + PerStat(MaxMana, 100) + exc: CHANNEL!
    reg.register_single(
        "archmage_all_damage_%_to_gain_as_lightning_to_grant_to_non_channelling_spells_per_100_max_mana",
        vec![EffectOp::ConvertOrGain {
            target: T::Player,
            req: TM::SPELL,
            exc: TM::CHANNEL,
            from: None,
            to: D::Lightning,
            pct_slot: 0,
            is_gain: true,
            tags: vec![Tag::PerStat {
                stat: SR::MaxMana,
                div: 100.0,
                cap: None,
            }],
        }],
    )?;

    #[rustfmt::skip]
    reg_all(reg, T::SupportedSkill, &[
        ("support_attack_skills_elemental_damage_+%_final", K::Damage, M::More, U::PercentPoints, TM::ATTACK | TM::ELEM),
        ("support_melee_physical_damage_attack_speed_+%_final", K::Speed, M::More, U::PercentPoints, TM::ATTACK),
        ("support_steel_infusion_elemental_damage_+%_final", K::Damage, M::More, U::PercentPoints, TM::ELEM),
        ("support_mobility_damage_+%_final", K::Damage, M::More, U::PercentPoints, TM::NONE),
        ("support_deceleration_projectile_damage_+%_final", K::Damage, M::More, U::PercentPoints, TM::PROJECTILE),
        ("support_spell_cascade_damage_+%_final", K::Damage, M::More, U::PercentPoints, TM::SPELL),
        ("support_slow_cast_spell_damage_+%_final", K::Damage, M::More, U::PercentPoints, TM::SPELL),
        ("support_slow_cast_cast_speed_+%_final", K::Speed, M::More, U::PercentPoints, TM::SPELL),
        ("support_gem_elemental_damage_+%_final", K::Damage, M::More, U::PercentPoints, TM::ELEM),
        ("support_deliberation_damage_+%_final", K::Damage, M::More, U::PercentPoints, TM::NONE),
        ("support_additional_fissures_damage_+%_final", K::Damage, M::More, U::PercentPoints, TM::NONE),
        ("support_additional_fissures_skill_speed_+%_final", K::Speed, M::More, U::PercentPoints, TM::ATTACK),
        ("support_heft_maximum_physical_damage_+%_final", K::DamageMax, M::More, U::PercentPoints, TM::PHYS),
        ("active_skill_damage_+%_final", K::Damage, M::More, U::PercentPoints, TM::NONE),
        ("active_skill_physical_damage_+%_final", K::Damage, M::More, U::PercentPoints, TM::PHYS),
        ("active_skill_fire_damage_+%_final", K::Damage, M::More, U::PercentPoints, TM::FIRE),
        ("active_skill_cold_damage_+%_final", K::Damage, M::More, U::PercentPoints, TM::COLD),
        ("active_skill_lightning_damage_+%_final", K::Damage, M::More, U::PercentPoints, TM::LIGHTNING),
        ("active_skill_attack_speed_+%_final", K::Speed, M::More, U::PercentPoints, TM::ATTACK),
        ("supplementary_stat_container_attack_speed_+%_final", K::Speed, M::More, U::PercentPoints, TM::ATTACK),
        ("active_skill_cast_speed_+%_final", K::Speed, M::More, U::PercentPoints, TM::SPELL),
        ("active_skill_critical_strike_chance_+%_final", K::CritChance, M::More, U::PercentPoints, TM::NONE),
        ("active_skill_area_of_effect_+%_final", K::AreaOfEffect, M::More, U::PercentPoints, TM::NONE),
        ("active_skill_projectile_speed_+%_final", K::ProjectileSpeed, M::More, U::PercentPoints, TM::NONE),
        ("active_skill_ignite_chance_+%_final", K::AilmentChance, M::More, U::PercentPoints, TM::IGNITE),
        ("active_skill_shock_chance_+%_final", K::AilmentChance, M::More, U::PercentPoints, TM::SHOCK),
        ("active_skill_ignite_effect_+%_final", K::AilmentEffect, M::More, U::PercentPoints, TM::IGNITE),
        ("active_skill_bleeding_effect_+%_final", K::AilmentEffect, M::More, U::PercentPoints, TM::BLEED),
        ("active_skill_poison_effect_+%_final", K::AilmentEffect, M::More, U::PercentPoints, TM::POISON),
        ("active_skill_chill_effect_+%_final", K::AilmentEffect, M::More, U::PercentPoints, TM::CHILL),
        ("active_skill_shock_effect_+%_final", K::AilmentEffect, M::More, U::PercentPoints, TM::SHOCK),
        ("active_skill_ignite_duration_+%_final", K::AilmentDuration, M::More, U::PercentPoints, TM::IGNITE),
        ("active_skill_freeze_duration_+%_final", K::AilmentDuration, M::More, U::PercentPoints, TM::FREEZE),
        ("active_skill_hit_damage_stun_multiplier_+%_final", K::StunBuildup, M::More, U::PercentPoints, TM::NONE),
        ("active_skill_pins_as_though_dealt_damage_+%_final", K::Unmodeled, M::More, U::PercentPoints, TM::NONE),
        ("active_skill_hit_damage_freeze_multiplier_+%_final", K::AilmentEffect, M::More, U::PercentPoints, TM::FREEZE),
        ("active_skill_electrocutes_as_though_dealt_damage_+%_final", K::Unmodeled, M::More, U::PercentPoints, TM::SHOCK),
        ("base_skill_effect_duration", K::SkillDuration, M::Base, U::Milliseconds, TM::NONE),
        ("base_secondary_skill_effect_duration", K::SkillDuration, M::Base, U::Milliseconds, TM::NONE),
        ("support_area_concentrate_area_damage_+%_final", K::Damage, M::More, U::PercentPoints, TM::AREA),
        ("support_concentrated_effect_skill_area_of_effect_+%_final", K::AreaOfEffect, M::More, U::PercentPoints, TM::NONE),
        ("support_controlled_destruction_spell_damage_+%_final", K::Damage, M::More, U::PercentPoints, TM::SPELL),
        ("support_multiple_damage_+%_final", K::Damage, M::More, U::PercentPoints, TM::NONE),
        ("support_nova_projectiles_damage_+%_final", K::Damage, M::More, U::PercentPoints, TM::NONE),
        ("support_scattershot_skill_speed_+%_final", K::Speed, M::More, U::PercentPoints, TM::NONE),
        ("support_slower_projectiles_projectile_speed_+%_final", K::ProjectileSpeed, M::More, U::PercentPoints, TM::PROJECTILE),
        ("support_multicast_cast_speed_+%_final", K::Speed, M::More, U::PercentPoints, TM::SPELL),
        ("echoed_spell_area_of_effect_+%", K::AreaOfEffect, M::Inc, U::PercentPoints, TM::SPELL),
        ("support_faster_attacks_damage_+%_final", K::Damage, M::More, U::PercentPoints, TM::ATTACK),
        ("support_hourglass_damage_+%_final", K::Damage, M::More, U::PercentPoints, TM::NONE),
        ("support_lingering_mirage_damage_+%_final", K::Damage, M::More, U::PercentPoints, TM::NONE),
        ("trigger_meta_gem_damage_+%_final", K::Damage, M::More, U::PercentPoints, TM::NONE),
        ("support_deadly_heralds_damage_+%_final", K::Damage, M::More, U::PercentPoints, TM::NONE),
        ("support_decay_damage_+%_final", K::Damage, M::More, U::PercentPoints, TM::NONE),
        ("support_reduced_duration_damage_+%_final", K::Damage, M::More, U::PercentPoints, TM::NONE),
        ("support_minion_pact_damage_+%_final", K::Damage, M::More, U::PercentPoints, TM::NONE),
        ("support_trap_damage_+%_final", K::Damage, M::More, U::PercentPoints, TM::TRAP),
        ("support_rage_attack_damage_+%_final", K::Damage, M::More, U::PercentPoints, TM::ATTACK),
        ("support_pinpoint_critical_strike_chance_+%_final", K::CritChance, M::More, U::PercentPoints, TM::NONE),
        ("support_pinpoint_critical_strike_multiplier_+%_final", K::CritMult, M::More, U::PercentPoints, TM::NONE),
        ("support_rapid_decay_damage_over_time_+%_final", K::Damage, M::More, U::PercentPoints, TM::DOT),
        ("support_swift_affliction_damaging_ailment_effect_+%_final", K::AilmentEffect, M::More, U::PercentPoints, TM::DAMAGING_AILMENT),
        ("support_stronger_ignites_hit_damage_+%_final", K::HitDamage, M::More, U::PercentPoints, TM::NONE),
        ("support_deadly_poison_hit_damage_+%_final", K::HitDamage, M::More, U::PercentPoints, TM::NONE),
        ("support_deep_cuts_hit_damage_+%_final", K::HitDamage, M::More, U::PercentPoints, TM::NONE),
        ("support_multi_poison_poison_duration_+%_final", K::AilmentDuration, M::More, U::PercentPoints, TM::POISON),
        ("support_stronger_ignites_ignite_effect_+%_final", K::AilmentEffect, M::More, U::PercentPoints, TM::IGNITE),
        ("support_deadly_poison_poison_effect_+%_final", K::AilmentEffect, M::More, U::PercentPoints, TM::POISON),
        ("support_deep_cuts_bleeding_effect_+%_final", K::AilmentEffect, M::More, U::PercentPoints, TM::BLEED),
        ("support_ignition_chance_to_ignite_+%_final", K::AilmentChance, M::More, U::PercentPoints, TM::IGNITE),
        ("support_hypothermia_hit_damage_freeze_multiplier_+%_final", K::AilmentEffect, M::More, U::PercentPoints, TM::FREEZE),
        ("support_overpower_hit_damage_stun_multiplier_+%_final", K::StunBuildup, M::More, U::PercentPoints, TM::NONE),
        ("support_brink_hit_damage_stun_multiplier_+%_final", K::StunBuildup, M::More, U::PercentPoints, TM::NONE),
        ("wall_maximum_length_+%", K::WallLength, M::Inc, U::PercentPoints, TM::NONE),
        ("active_skill_knockback_distance_+%_final", K::KnockbackDistance, M::More, U::PercentPoints, TM::NONE),
        ("support_arms_length_knockback_distance_+%_final", K::KnockbackDistance, M::More, U::PercentPoints, TM::NONE),
        ("support_ritual_curse_curse_delay_+%_final", K::CurseDelay, M::More, U::PercentPoints, TM::CURSE),
        ("support_more_duration_skill_effect_duration_+%_final", K::SkillDuration, M::More, U::PercentPoints, TM::NONE),
        ("support_reduced_duration_skill_effect_duration_+%_final", K::SkillDuration, M::More, U::PercentPoints, TM::NONE),
        ("base_cooldown_speed_+%_final", K::CooldownRecovery, M::More, U::PercentPoints, TM::NONE),
        ("support_cooldown_reduction_cooldown_recovery_+%", K::CooldownRecovery, M::Inc, U::PercentPoints, TM::NONE),
        ("support_inspiration_cost_+%_final", K::ManaCostEfficiency, M::More, U::NegatedPercent, TM::NONE),
        ("blood_magic_skill_life_cost_+%_final", K::ManaCostEfficiency, M::More, U::NegatedPercent, TM::LIFE),
        ("support_increased_armour_break_armour_break_amount_+%_final", K::ArmourBreakAmount, M::More, U::PercentPoints, TM::NONE),
        ("support_blasphemy_curse_effect_+%_final", K::Unmodeled, M::More, U::PercentPoints, TM::NONE),
        ("support_buffed_heralds_buff_effect_+%_final", K::Unmodeled, M::More, U::PercentPoints, TM::NONE),
        ("support_totem_life_+%_final", K::Life, M::More, U::PercentPoints, TM::TOTEM),
        ("support_double_barrel_number_of_crossbow_bolts_+", K::CrossbowBolts, M::Base, U::Flat, TM::CROSSBOW),
        ("support_double_barrel_crossbow_reload_speed_-%_final", K::ReloadSpeed, M::More, U::NegatedPercent, TM::NONE),
        ("support_ammo_conservation_crossbow_reload_speed_+%_final", K::ReloadSpeed, M::More, U::PercentPoints, TM::NONE),
        ("support_auto_shotgun_reload_speed_+%_final", K::ReloadSpeed, M::More, U::PercentPoints, TM::NONE),
        ("support_innervate_chance_to_shock_+%_final", K::AilmentChance, M::More, U::PercentPoints, TM::SHOCK),
        ("support_innervate_buff_base_duration_ms", K::Unmodeled, M::Base, U::Milliseconds, TM::NONE),
        ("support_damage_+%_final", K::Damage, M::More, U::PercentPoints, TM::NONE),
        ("support_attack_damage_+%_final", K::Damage, M::More, U::PercentPoints, TM::ATTACK),
        ("support_spell_damage_+%_final", K::Damage, M::More, U::PercentPoints, TM::SPELL),
        ("support_elemental_damage_+%_final", K::Damage, M::More, U::PercentPoints, TM::ATTACK | TM::ELEM),
        ("support_melee_physical_damage_+%_final", K::Damage, M::More, U::PercentPoints, TM::MELEE | TM::PHYS),
        ("support_projectile_damage_+%_final", K::Damage, M::More, U::PercentPoints, TM::PROJECTILE),
        ("support_attack_speed_+%_final", K::Speed, M::More, U::PercentPoints, TM::ATTACK),
        ("support_cast_speed_+%_final", K::Speed, M::More, U::PercentPoints, TM::SPELL),
        ("support_critical_strike_chance_+%_final", K::CritChance, M::More, U::PercentPoints, TM::NONE),
        ("support_critical_strike_multiplier_+", K::CritMult, M::Base, U::PercentPoints, TM::NONE),
        ("support_brutality_physical_damage_+%_final", K::Damage, M::More, U::PercentPoints, TM::PHYS),
        ("projectiles_nova", K::Unmodeled, M::Base, U::PercentPoints, TM::NONE),
    ])?;
    #[rustfmt::skip]
    reg_all(reg, T::Player, &[
        ("unique_quill_rain_damage_+%_final", K::Damage, M::More, U::PercentPoints, TM::ATTACK),
        ("elemental_damage_+%_final", K::Damage, M::More, U::PercentPoints, TM::ELEM),
        ("number_of_additional_projectiles", K::Unmodeled, M::Base, U::Flat, TM::NONE),
        ("number_of_chains", K::ProjectileChains, M::Base, U::Flat, TM::PROJECTILE),
        ("life_regeneration_rate_per_minute_%", K::LifeRegenPct, M::Base, U::PerMinute, TM::NONE),
        ("life_regeneration_rate_+%", K::LifeRegen, M::Inc, U::PercentPoints, TM::NONE),
        ("demon_form_grants_cast_speed_+%", K::Speed, M::Inc, U::PercentPoints, TM::SPELL),
        ("empower_barrage_base_number_of_barrage_repeats", K::BarrageRepeats, M::Base, U::Flat, TM::NONE),
        ("empower_barrage_damage_-%_final_with_repeated_projectiles", K::BarrageRepeatDamage, M::More, U::NegatedPercent, TM::NONE),
    ])?;
    #[rustfmt::skip]
    reg_all(reg, T::Minion, &[
        ("feeding_frenzy_minion_damage_+%_final", K::Damage, M::More, U::PercentPoints, TM::MINION),
        ("support_meat_shield_minion_damage_+%_final", K::Damage, M::More, U::PercentPoints, TM::MINION),
        ("support_command_skill_damage_+%_final", K::Damage, M::More, U::PercentPoints, TM::MINION),
        ("feeding_frenzy_minion_damage_taken_+%_final", K::DamageTaken, M::More, U::PercentPoints, TM::MINION),
        ("support_minion_defensive_stance_minion_damage_taken_+%_final", K::DamageTaken, M::More, U::PercentPoints, TM::MINION),
        ("support_trusty_companion_minion_life_+%_final", K::Life, M::More, U::PercentPoints, TM::MINION),
    ])?;
    #[rustfmt::skip]
    reg_all(reg, T::Enemy, &[
        ("enemy_damage_+%_final_from_curse", K::Damage, M::More, U::PercentPoints, TM::NONE),
    ])?;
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
        ("spell_damage_+%_if_have_crit_recently", T::Player, K::Damage, M::Inc, TM::SPELL, C::CritRecently),
        ("support_attack_damage_spirit_cost_attack_damage_+%_on_low_life", T::BuffOwner, K::Damage, M::Inc, TM::ATTACK, C::OnLowLife),
        ("attack_damage_+%_when_on_full_life", T::Player, K::Damage, M::Inc, TM::ATTACK, C::OnFullLife),
        ("attack_speed_+%_if_have_been_hit_recently", T::Player, K::Speed, M::Inc, TM::ATTACK, C::BeenHitRecently),
        ("damage_+%_while_affected_by_a_herald", T::Player, K::Damage, M::Inc, TM::NONE, C::AffectedByHerald),
        ("evasion_rating_+%_while_surrounded", T::Player, K::Evasion, M::Inc, TM::NONE, C::WhileSurrounded),
        ("armour_+%_while_surrounded", T::Player, K::Armour, M::Inc, TM::NONE, C::WhileSurrounded),
        ("evasion_rating_+%_if_have_not_been_hit_recently", T::Player, K::Evasion, M::Inc, TM::NONE, C::NotHitRecently),
        ("evasion_rating_+%_while_moving", T::Player, K::Evasion, M::Inc, TM::NONE, C::WhileMoving),
        ("attack_damage_+%_while_moving", T::Player, K::Damage, M::Inc, TM::ATTACK, C::WhileMoving),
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
        ("active_skill_damage_+%_final_vs_immobilised_enemies", T::SupportedSkill, K::Damage, M::More, TM::NONE, C::EnemyImmobilised),
        ("support_bloodlust_melee_physical_damage_+%_final_vs_bleeding_enemies", T::SupportedSkill, K::Damage, M::More, TM::MELEE | TM::PHYS, C::EnemyBleeding),
        ("support_retreating_assault_projectile_damage_+%_final_if_melee_hit_in_past_8_seconds", T::SupportedSkill, K::Damage, M::More, TM::PROJECTILE, C::MeleeHitRecently),
        ("shield_wall_damage_+%_final_when_slammed", T::SupportedSkill, K::Damage, M::More, TM::NONE, C::ShieldWallSlammed),
        ("arc_damage_+%_final_from_infusion_consumption", T::SupportedSkill, K::Damage, M::More, TM::SPELL, C::InfusionCollected(D::Lightning)),
        ("spiral_volley_damage_+%_final_when_frenzy_charges_consumed", T::SupportedSkill, K::Damage, M::More, TM::PROJECTILE, C::ConsumedFrenzyChargeRecently),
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
    // A requirement and its payoff belong to the same support instance.
    #[rustfmt::skip]
    let thresholds = [
        ("support_momentum_distance_travelled_to_gain_momentum", "support_momnetum_damage_+%_final_with_momentum", TM::MOVE, U::Decimetres, C::HaveMomentum),
        ("support_rageforged_consumes_X_rage_to_enrage_skill_use", "support_rageforged_enraged_damage_+%_final", TM::RAGE, U::Flat, C::EnragedSkill),
    ];
    for (required, bonus, resource, unit, condition) in thresholds {
        reg.register_multi(
            vec![required.into(), bonus.into()],
            vec![
                m(T::SupportedSkill, K::UseThreshold, M::Base, unit, resource),
                EffectOp::Mod {
                    target: T::SupportedSkill,
                    key: K::Damage,
                    mode: M::More,
                    unit: U::PercentPoints,
                    req: TM::NONE,
                    exc: TM::NONE,
                    expr: crate::ValueExpr::Slot(1),
                    tags: vec![Tag::Cond(condition, false)],
                },
            ],
        )?;
    }
    register_scaling(reg)?;
    register_gains(reg)?;
    reg.register_single(
        "arc_chains_gained_from_infusion_consumption",
        vec![mc(
            T::SupportedSkill,
            K::ProjectileChains,
            M::Base,
            U::Flat,
            TM::SPELL,
            C::InfusionCollected(D::Lightning),
        )],
    )?;
    reg.register_single(
        "all_damage_gained_as_cold_instead",
        vec![mflag(T::Player, F::GainAllAsColdInstead, TM::NONE, vec![])],
    )?;
    reg.register_single(
        "support_swift_affliction_skill_effect_and_damaging_ailment_duration_+%_final",
        vec![
            m(
                T::SupportedSkill,
                K::SkillDuration,
                M::More,
                U::PercentPoints,
                TM::NONE,
            ),
            m(
                T::SupportedSkill,
                K::AilmentDuration,
                M::More,
                U::PercentPoints,
                TM::DAMAGING_AILMENT,
            ),
        ],
    )?;
    // Support & active-skill implicit restriction/behavior flags.
    for &(id, flag) in &[
        ("global_always_hit", F::AlwaysHit),
        ("global_cannot_crit", F::CannotCrit),
        ("deal_no_elemental_damage", F::DealNoElementalDamage),
        ("base_deal_no_chaos_damage", F::DealNoChaosDamage),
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
            ],
        )?;
    }
    Ok(())
}

fn register_scaling(reg: &mut BindingRegistry) -> Result<(), String> {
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
        ("faster_poison_%_per_current_rage", T::SupportedSkill, K::AilmentFaster, M::Inc, U::PercentPoints, TM::POISON, V::Rage, 1.),
        ("support_medveds_felling_attack_speed_+%_per_5_rage", T::SupportedSkill, K::Speed, M::Inc, U::PercentPoints, TM::ATTACK, V::Rage, 5.),
        ("demon_form_spell_damage_+%_final_per_stack", T::Player, K::Damage, M::More, U::PercentPoints, TM::SPELL, V::DemonFlameStacks, 1.),
        ("empower_barrage_number_of_barrage_repeats_per_frenzy_charge", T::Player, K::BarrageRepeats, M::Base, U::Flat, TM::NONE, V::FrenzyCharges, 1.),
        ("damage_+%_per_enemy_elemental_ailment", T::Player, K::Damage, M::Inc, U::PercentPoints, TM::NONE, V::EnemyElementalAilments, 1.),
        ("support_elemental_armament_attack_damage_+%_final_per_elemental_ailment_on_target", T::SupportedSkill, K::Damage, M::More, U::PercentPoints, TM::ATTACK, V::EnemyElementalAilments, 1.),
    ];
    for (id, target, key, mode, unit, req, var, div) in counts {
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
        ("physical_damage_%_to_gain_as_fire_vs_heavy_stunned", T::Player, TM::NONE, Some(D::Physical), D::Fire, Some(C::EnemyImmobilised)),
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
