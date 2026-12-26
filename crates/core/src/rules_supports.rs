//! Family-expanded conversion, support gem, and conditional rules using orthogonal `ModKey + TagMask + ModTag`.

use crate::rules::{
    AggMode as M, BindingRegistry, ConditionKey as C, EffectOp, FlagId as F, ModKey as K,
    ModTag as Tag, ScenarioVar as V, StatRef as SR, TagMask as TM, TargetSel as T, UnitKind as U,
};
use crate::rules_items::{m, mc, mflag, mt};
use crate::types::DamageType as D;

pub(crate) fn register_conversion_and_support_families(
    reg: &mut BindingRegistry,
) -> Result<(), String> {
    const TYPES: [(&str, D); 5] = [
        ("physical", D::Physical),
        ("fire", D::Fire),
        ("cold", D::Cold),
        ("lightning", D::Lightning),
        ("chaos", D::Chaos),
    ];

    // Closed family: PoE2 two-phase damage conversion (src -> dst).
    for (src_name, src_dt) in TYPES {
        for (dst_name, dst_dt) in TYPES {
            if src_dt == dst_dt {
                continue;
            }
            for (target, id) in [
                (
                    T::SupportedSkill,
                    format!("active_skill_base_{src_name}_damage_%_to_convert_to_{dst_name}"),
                ),
                (
                    T::SupportedSkill,
                    format!("active_skill_{src_name}_damage_%_to_convert_to_{dst_name}"),
                ),
                (
                    T::SupportedSkill,
                    format!("skill_{src_name}_damage_%_to_convert_to_{dst_name}"),
                ),
                (
                    T::Player,
                    format!("base_{src_name}_damage_%_to_convert_to_{dst_name}"),
                ),
                (
                    T::Player,
                    format!("non_skill_base_{src_name}_damage_%_to_convert_to_{dst_name}"),
                ),
                (
                    T::Player,
                    format!("non_skill_{src_name}_damage_%_to_convert_to_{dst_name}"),
                ),
            ] {
                reg.register_single(
                    id,
                    vec![EffectOp::ConvertOrGain {
                        target,
                        req: TM::NONE,
                        exc: TM::NONE,
                        from: Some(src_dt),
                        to: dst_dt,
                        pct_slot: 0,
                        is_gain: false,
                        tags: vec![],
                    }],
                )?;
            }
        }
    }

    reg.register_single(
        "local_weapon_no_physical_damage",
        vec![mflag(T::SelfItem, F::LocalWeaponNoPhys, TM::NONE, vec![])],
    )?;
    reg.register_single(
        "life_regeneration_rate_per_minute_%",
        vec![m(
            T::Player,
            K::LifeRegenPct,
            M::Base,
            U::PerMinute,
            TM::NONE,
        )],
    )?;
    reg.register_single(
        "life_regeneration_rate_+%",
        vec![m(
            T::Player,
            K::LifeRegen,
            M::Inc,
            U::PercentPoints,
            TM::NONE,
        )],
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
    let support_rows: &[(&str, T, K, M, U, TM)] = &[
        ("support_attack_skills_elemental_damage_+%_final", T::SupportedSkill, K::Damage, M::More, U::PercentPoints, TM::ATTACK | TM::ELEM),
        ("support_melee_physical_damage_attack_speed_+%_final", T::SupportedSkill, K::Speed, M::More, U::PercentPoints, TM::ATTACK),
        ("support_steel_infusion_elemental_damage_+%_final", T::SupportedSkill, K::Damage, M::More, U::PercentPoints, TM::ELEM),
        ("support_mobility_damage_+%_final", T::SupportedSkill, K::Damage, M::More, U::PercentPoints, TM::NONE),
        ("support_deceleration_projectile_damage_+%_final", T::SupportedSkill, K::Damage, M::More, U::PercentPoints, TM::PROJECTILE),
        ("support_spell_cascade_damage_+%_final", T::SupportedSkill, K::Damage, M::More, U::PercentPoints, TM::SPELL),
        ("support_slow_cast_spell_damage_+%_final", T::SupportedSkill, K::Damage, M::More, U::PercentPoints, TM::SPELL),
        ("support_slow_cast_cast_speed_+%_final", T::SupportedSkill, K::Speed, M::More, U::PercentPoints, TM::SPELL),
        ("support_gem_elemental_damage_+%_final", T::SupportedSkill, K::Damage, M::More, U::PercentPoints, TM::ELEM),
        ("support_deliberation_damage_+%_final", T::SupportedSkill, K::Damage, M::More, U::PercentPoints, TM::NONE),
        ("unique_quill_rain_damage_+%_final", T::Player, K::Damage, M::More, U::PercentPoints, TM::ATTACK),
        ("support_additional_fissures_damage_+%_final", T::SupportedSkill, K::Damage, M::More, U::PercentPoints, TM::NONE),
        ("support_additional_fissures_skill_speed_+%_final", T::SupportedSkill, K::Speed, M::More, U::PercentPoints, TM::ATTACK),
        ("elemental_damage_+%_final", T::Player, K::Damage, M::More, U::PercentPoints, TM::ELEM),
        ("eviscerate_attack_speed_+%_final_while_flickering", T::Player, K::Speed, M::More, U::PercentPoints, TM::ATTACK),
        // Exact `[min, max]` Heft binding: scales ONLY maximum physical damage, never minimum!
        ("support_heft_maximum_physical_damage_+%_final", T::SupportedSkill, K::DamageMax, M::More, U::PercentPoints, TM::PHYS),
        // Active-skill `_final`, projectiles, chains, duration (Family 2d)
        ("active_skill_damage_+%_final", T::SupportedSkill, K::Damage, M::More, U::PercentPoints, TM::NONE),
        ("active_skill_physical_damage_+%_final", T::SupportedSkill, K::Damage, M::More, U::PercentPoints, TM::PHYS),
        ("active_skill_fire_damage_+%_final", T::SupportedSkill, K::Damage, M::More, U::PercentPoints, TM::FIRE),
        ("active_skill_cold_damage_+%_final", T::SupportedSkill, K::Damage, M::More, U::PercentPoints, TM::COLD),
        ("active_skill_lightning_damage_+%_final", T::SupportedSkill, K::Damage, M::More, U::PercentPoints, TM::LIGHTNING),
        ("active_skill_attack_speed_+%_final", T::SupportedSkill, K::Speed, M::More, U::PercentPoints, TM::ATTACK),
        ("supplementary_stat_container_attack_speed_+%_final", T::SupportedSkill, K::Speed, M::More, U::PercentPoints, TM::ATTACK),
        ("active_skill_cast_speed_+%_final", T::SupportedSkill, K::Speed, M::More, U::PercentPoints, TM::SPELL),
        ("active_skill_critical_strike_chance_+%_final", T::SupportedSkill, K::CritChance, M::More, U::PercentPoints, TM::NONE),
        ("active_skill_area_of_effect_+%_final", T::SupportedSkill, K::AreaOfEffect, M::More, U::PercentPoints, TM::NONE),
        ("active_skill_projectile_speed_+%_final", T::SupportedSkill, K::ProjectileSpeed, M::More, U::PercentPoints, TM::NONE),
        ("active_skill_ignite_chance_+%_final", T::SupportedSkill, K::AilmentChance, M::More, U::PercentPoints, TM::IGNITE),
        ("active_skill_shock_chance_+%_final", T::SupportedSkill, K::AilmentChance, M::More, U::PercentPoints, TM::SHOCK),
        ("active_skill_ignite_effect_+%_final", T::SupportedSkill, K::AilmentEffect, M::More, U::PercentPoints, TM::IGNITE),
        ("active_skill_bleeding_effect_+%_final", T::SupportedSkill, K::AilmentEffect, M::More, U::PercentPoints, TM::BLEED),
        ("active_skill_poison_effect_+%_final", T::SupportedSkill, K::AilmentEffect, M::More, U::PercentPoints, TM::POISON),
        ("active_skill_chill_effect_+%_final", T::SupportedSkill, K::AilmentEffect, M::More, U::PercentPoints, TM::CHILL),
        ("active_skill_shock_effect_+%_final", T::SupportedSkill, K::AilmentEffect, M::More, U::PercentPoints, TM::SHOCK),
        ("active_skill_ignite_duration_+%_final", T::SupportedSkill, K::AilmentDuration, M::More, U::PercentPoints, TM::IGNITE),
        ("active_skill_freeze_duration_+%_final", T::SupportedSkill, K::AilmentDuration, M::More, U::PercentPoints, TM::FREEZE),
        ("active_skill_hit_damage_stun_multiplier_+%_final", T::SupportedSkill, K::StunBuildup, M::More, U::PercentPoints, TM::NONE),
        ("active_skill_pins_as_though_dealt_damage_+%_final", T::SupportedSkill, K::Unmodeled, M::More, U::PercentPoints, TM::NONE),
        ("active_skill_hit_damage_freeze_multiplier_+%_final", T::SupportedSkill, K::AilmentEffect, M::More, U::PercentPoints, TM::FREEZE),
        ("active_skill_electrocutes_as_though_dealt_damage_+%_final", T::SupportedSkill, K::Unmodeled, M::More, U::PercentPoints, TM::SHOCK),
        ("number_of_additional_projectiles", T::Player, K::Unmodeled, M::Base, U::Flat, TM::NONE),
        ("number_of_chains", T::Player, K::ProjectileChains, M::Base, U::Flat, TM::PROJECTILE),
        ("base_skill_effect_duration", T::SupportedSkill, K::SkillDuration, M::Base, U::Milliseconds, TM::NONE),
        ("base_secondary_skill_effect_duration", T::SupportedSkill, K::SkillDuration, M::Base, U::Milliseconds, TM::NONE),
        // Key PoE2 support gems (Family 4)
        ("support_area_concentrate_area_damage_+%_final", T::SupportedSkill, K::Damage, M::More, U::PercentPoints, TM::AREA),
        ("support_concentrated_effect_skill_area_of_effect_+%_final", T::SupportedSkill, K::AreaOfEffect, M::More, U::PercentPoints, TM::NONE),
        ("support_controlled_destruction_spell_damage_+%_final", T::SupportedSkill, K::Damage, M::More, U::PercentPoints, TM::SPELL),
        ("support_multiple_damage_+%_final", T::SupportedSkill, K::Damage, M::More, U::PercentPoints, TM::NONE),
        ("support_nova_projectiles_damage_+%_final", T::SupportedSkill, K::Damage, M::More, U::PercentPoints, TM::NONE),
        ("support_scattershot_skill_speed_+%_final", T::SupportedSkill, K::Speed, M::More, U::PercentPoints, TM::NONE),
        ("support_slower_projectiles_projectile_speed_+%_final", T::SupportedSkill, K::ProjectileSpeed, M::More, U::PercentPoints, TM::PROJECTILE),
        ("support_multicast_cast_speed_+%_final", T::SupportedSkill, K::Speed, M::More, U::PercentPoints, TM::SPELL),
        ("echoed_spell_area_of_effect_+%", T::SupportedSkill, K::AreaOfEffect, M::Inc, U::PercentPoints, TM::SPELL),
        ("support_faster_attacks_damage_+%_final", T::SupportedSkill, K::Damage, M::More, U::PercentPoints, TM::ATTACK),
        ("support_hourglass_damage_+%_final", T::SupportedSkill, K::Damage, M::More, U::PercentPoints, TM::NONE),
        ("support_lingering_mirage_damage_+%_final", T::SupportedSkill, K::Damage, M::More, U::PercentPoints, TM::NONE),
        ("trigger_meta_gem_damage_+%_final", T::SupportedSkill, K::Damage, M::More, U::PercentPoints, TM::NONE),
        ("support_deadly_heralds_damage_+%_final", T::SupportedSkill, K::Damage, M::More, U::PercentPoints, TM::NONE),
        ("support_decay_damage_+%_final", T::SupportedSkill, K::Damage, M::More, U::PercentPoints, TM::NONE),
        ("support_reduced_duration_damage_+%_final", T::SupportedSkill, K::Damage, M::More, U::PercentPoints, TM::NONE),
        ("support_minion_pact_damage_+%_final", T::SupportedSkill, K::Damage, M::More, U::PercentPoints, TM::NONE),
        ("support_trap_damage_+%_final", T::SupportedSkill, K::Damage, M::More, U::PercentPoints, TM::TRAP),
        ("support_rage_attack_damage_+%_final", T::SupportedSkill, K::Damage, M::More, U::PercentPoints, TM::ATTACK),
        ("support_pinpoint_critical_strike_chance_+%_final", T::SupportedSkill, K::CritChance, M::More, U::PercentPoints, TM::NONE),
        ("support_pinpoint_critical_strike_multiplier_+%_final", T::SupportedSkill, K::CritMult, M::More, U::PercentPoints, TM::NONE),
        ("support_rapid_decay_damage_over_time_+%_final", T::SupportedSkill, K::Damage, M::More, U::PercentPoints, TM::DOT),
        ("support_swift_affliction_damaging_ailment_effect_+%_final", T::SupportedSkill, K::AilmentEffect, M::More, U::PercentPoints, TM::DAMAGING_AILMENT),
        ("support_stronger_ignites_hit_damage_+%_final", T::SupportedSkill, K::HitDamage, M::More, U::PercentPoints, TM::NONE),
        ("support_deadly_poison_hit_damage_+%_final", T::SupportedSkill, K::HitDamage, M::More, U::PercentPoints, TM::NONE),
        ("support_deep_cuts_hit_damage_+%_final", T::SupportedSkill, K::HitDamage, M::More, U::PercentPoints, TM::NONE),
        ("support_multi_poison_poison_duration_+%_final", T::SupportedSkill, K::AilmentDuration, M::More, U::PercentPoints, TM::POISON),
        ("support_stronger_ignites_ignite_effect_+%_final", T::SupportedSkill, K::AilmentEffect, M::More, U::PercentPoints, TM::IGNITE),
        ("support_deadly_poison_poison_effect_+%_final", T::SupportedSkill, K::AilmentEffect, M::More, U::PercentPoints, TM::POISON),
        ("support_deep_cuts_bleeding_effect_+%_final", T::SupportedSkill, K::AilmentEffect, M::More, U::PercentPoints, TM::BLEED),
        ("support_ignition_chance_to_ignite_+%_final", T::SupportedSkill, K::AilmentChance, M::More, U::PercentPoints, TM::IGNITE),
        ("support_hypothermia_hit_damage_freeze_multiplier_+%_final", T::SupportedSkill, K::AilmentEffect, M::More, U::PercentPoints, TM::FREEZE),
        ("support_overpower_hit_damage_stun_multiplier_+%_final", T::SupportedSkill, K::StunBuildup, M::More, U::PercentPoints, TM::NONE),
        ("support_brink_hit_damage_stun_multiplier_+%_final", T::SupportedSkill, K::StunBuildup, M::More, U::PercentPoints, TM::NONE),
        ("support_more_duration_skill_effect_duration_+%_final", T::SupportedSkill, K::SkillDuration, M::More, U::PercentPoints, TM::NONE),
        ("support_reduced_duration_skill_effect_duration_+%_final", T::SupportedSkill, K::SkillDuration, M::More, U::PercentPoints, TM::NONE),
        ("base_cooldown_speed_+%_final", T::SupportedSkill, K::CooldownRecovery, M::More, U::PercentPoints, TM::NONE),
        ("support_cooldown_reduction_cooldown_recovery_+%", T::SupportedSkill, K::CooldownRecovery, M::Inc, U::PercentPoints, TM::NONE),
        ("support_inspiration_cost_+%_final", T::SupportedSkill, K::ManaCostEfficiency, M::More, U::NegatedPercent, TM::NONE),
        ("blood_magic_skill_life_cost_+%_final", T::SupportedSkill, K::ManaCostEfficiency, M::More, U::NegatedPercent, TM::LIFE),
        ("support_increased_armour_break_armour_break_amount_+%_final", T::SupportedSkill, K::ArmourBreakAmount, M::More, U::PercentPoints, TM::NONE),
        ("support_blasphemy_curse_effect_+%_final", T::SupportedSkill, K::Unmodeled, M::More, U::PercentPoints, TM::NONE),
        ("support_buffed_heralds_buff_effect_+%_final", T::SupportedSkill, K::Unmodeled, M::More, U::PercentPoints, TM::NONE),
        ("support_totem_life_+%_final", T::SupportedSkill, K::Life, M::More, U::PercentPoints, TM::TOTEM),
        ("support_double_barrel_number_of_crossbow_bolts_+", T::SupportedSkill, K::CrossbowBolts, M::Base, U::Flat, TM::CROSSBOW),
        ("support_double_barrel_crossbow_reload_speed_-%_final", T::SupportedSkill, K::ReloadSpeed, M::More, U::NegatedPercent, TM::NONE),
        ("support_ammo_conservation_crossbow_reload_speed_+%_final", T::SupportedSkill, K::ReloadSpeed, M::More, U::PercentPoints, TM::NONE),
        ("support_auto_shotgun_reload_speed_+%_final", T::SupportedSkill, K::ReloadSpeed, M::More, U::PercentPoints, TM::NONE),
        ("support_innervate_chance_to_shock_+%_final", T::SupportedSkill, K::AilmentChance, M::More, U::PercentPoints, TM::SHOCK),
        ("support_innervate_buff_base_duration_ms", T::SupportedSkill, K::Unmodeled, M::Base, U::Milliseconds, TM::NONE),
        // Minion supports (Family 4)
        ("feeding_frenzy_minion_damage_+%_final", T::Minion, K::Damage, M::More, U::PercentPoints, TM::MINION),
        ("support_meat_shield_minion_damage_+%_final", T::Minion, K::Damage, M::More, U::PercentPoints, TM::MINION),
        ("support_command_skill_damage_+%_final", T::Minion, K::Damage, M::More, U::PercentPoints, TM::MINION),
        ("feeding_frenzy_minion_damage_taken_+%_final", T::Minion, K::DamageTaken, M::More, U::PercentPoints, TM::MINION),
        ("support_minion_defensive_stance_minion_damage_taken_+%_final", T::Minion, K::DamageTaken, M::More, U::PercentPoints, TM::MINION),
    ];
    for &(id, target, key, mode, unit, req) in support_rows {
        reg.register_single(id, vec![m(target, key, mode, unit, req)])?;
    }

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

    // Multi-element support penalties
    for (id, d1, d2) in [
        (
            "support_cold_and_lightning_damage_+%_final",
            D::Cold,
            D::Lightning,
        ),
        (
            "support_fire_and_lightning_damage_+%_final",
            D::Fire,
            D::Lightning,
        ),
        ("support_cold_and_fire_damage_+%_final", D::Cold, D::Fire),
    ] {
        reg.register_single(
            id,
            vec![
                m(
                    T::SupportedSkill,
                    K::Damage,
                    M::More,
                    U::PercentPoints,
                    TM::element_req(d1),
                ),
                m(
                    T::SupportedSkill,
                    K::Damage,
                    M::More,
                    U::PercentPoints,
                    TM::element_req(d2),
                ),
            ],
        )?;
    }

    #[rustfmt::skip]
    let cond_rows: &[(&str, T, K, M, TM, C)] = &[
        ("spell_damage_+%_if_have_crit_recently", T::Player, K::Damage, M::Inc, TM::SPELL, C::CritRecently),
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
        ("support_momnetum_damage_+%_final_with_momentum", T::SupportedSkill, K::Damage, M::More, TM::NONE, C::HaveMomentum),
        ("support_rageforged_enraged_damage_+%_final", T::SupportedSkill, K::Damage, M::More, TM::NONE, C::HasRage),
        ("support_spell_damage_+%_final_while_above_90%_maximum_mana", T::SupportedSkill, K::Damage, M::More, TM::SPELL, C::Above90PctMana),
        ("support_rigwald_attack_speed_+%_in_weapon_set_one", T::SupportedSkill, K::Speed, M::Inc, TM::ATTACK, C::WeaponSetOne),
        ("support_rigwald_damage_+%_final_in_weapon_set_one", T::SupportedSkill, K::Damage, M::More, TM::NONE, C::WeaponSetOne),
        ("support_rigwald_attack_speed_+%_in_weapon_set_two", T::SupportedSkill, K::Speed, M::Inc, TM::ATTACK, C::WeaponSetTwo),
        ("support_rigwald_damage_+%_final_in_weapon_set_two", T::SupportedSkill, K::Damage, M::More, TM::NONE, C::WeaponSetTwo),
        ("active_skill_damage_+%_final_vs_immobilised_enemies", T::SupportedSkill, K::Damage, M::More, TM::NONE, C::EnemyImmobilised),
        ("support_bloodlust_melee_physical_damage_+%_final_vs_bleeding_enemies", T::SupportedSkill, K::Damage, M::More, TM::MELEE | TM::PHYS, C::EnemyBleeding),
        ("support_retreating_assault_projectile_damage_+%_final_if_melee_hit_in_past_8_seconds", T::SupportedSkill, K::Damage, M::More, TM::PROJECTILE, C::MeleeHitRecently),
    ];
    for &(id, target, key, mode, req, cond) in cond_rows {
        reg.register_single(id, vec![mc(target, key, mode, U::PercentPoints, req, cond)])?;
    }

    reg.register_single(
        "non_skill_base_all_damage_%_to_gain_as_cold_fire_lightning",
        vec![D::Fire, D::Cold, D::Lightning]
            .into_iter()
            .map(|to| EffectOp::ConvertOrGain {
                target: T::Player,
                req: TM::NONE,
                exc: TM::NONE,
                from: None,
                to,
                pct_slot: 0,
                is_gain: true,
                tags: vec![],
            })
            .collect(),
    )?;

    reg.register_single(
        "support_ice_bite_buff_grant_%_added_cold_attack_damage",
        vec![EffectOp::ConvertOrGain {
            target: T::SupportedSkill,
            req: TM::ATTACK,
            exc: TM::NONE,
            from: None,
            to: D::Cold,
            pct_slot: 0,
            is_gain: true,
            tags: vec![Tag::Cond(C::HasIceBite, false)],
        }],
    )?;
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
    reg.register_single(
        "support_close_combat_attack_damage_+%_final_from_distance",
        vec![mt(
            T::SupportedSkill,
            K::Damage,
            M::More,
            U::PercentPoints,
            TM::ATTACK,
            vec![Tag::DistanceRamp {
                near: 10.0,
                far: 35.0,
                near_mult: 1.0,
                far_mult: 0.0,
            }],
        )],
    )?;
    reg.register_single(
        "deadeye_projectile_damage_+%_final_max_as_distance_travelled_increases",
        vec![mt(
            T::Player,
            K::Damage,
            M::More,
            U::PercentPoints,
            TM::PROJECTILE,
            vec![Tag::DistanceRamp {
                near: 35.0,
                far: 70.0,
                near_mult: 0.0,
                far_mult: 1.0,
            }],
        )],
    )?;
    reg.register_single(
        "deadeye_projectile_damage_+%_final_max_as_distance_travelled_decreases",
        vec![mt(
            T::Player,
            K::Damage,
            M::More,
            U::PercentPoints,
            TM::PROJECTILE,
            vec![Tag::DistanceRamp {
                near: 35.0,
                far: 70.0,
                near_mult: 1.0,
                far_mult: 0.0,
            }],
        )],
    )?;
    reg.register_single(
        "faster_poison_%_per_current_rage",
        vec![mt(
            T::SupportedSkill,
            K::AilmentFaster,
            M::Inc,
            U::PercentPoints,
            TM::POISON,
            vec![Tag::PerVar {
                var: V::Rage,
                div: 1.0,
                cap: None,
            }],
        )],
    )?;
    reg.register_single(
        "support_medveds_felling_attack_speed_+%_per_5_rage",
        vec![mt(
            T::SupportedSkill,
            K::Speed,
            M::Inc,
            U::PercentPoints,
            TM::ATTACK,
            vec![Tag::PerVar {
                var: V::Rage,
                div: 5.0,
                cap: None,
            }],
        )],
    )?;
    reg.register_single(
        "demon_form_spell_damage_+%_final_per_stack",
        vec![mt(
            T::Player,
            K::Damage,
            M::More,
            U::PercentPoints,
            TM::SPELL,
            vec![Tag::PerVar {
                var: V::DemonFlameStacks,
                div: 1.0,
                cap: None,
            }],
        )],
    )?;
    reg.register_single(
        "demon_form_grants_cast_speed_+%",
        vec![m(T::Player, K::Speed, M::Inc, U::PercentPoints, TM::SPELL)],
    )?;
    reg.register_single(
        "empower_barrage_base_number_of_barrage_repeats",
        vec![m(T::Player, K::BarrageRepeats, M::Base, U::Flat, TM::NONE)],
    )?;
    reg.register_single(
        "empower_barrage_number_of_barrage_repeats_per_frenzy_charge",
        vec![mt(
            T::Player,
            K::BarrageRepeats,
            M::Base,
            U::Flat,
            TM::NONE,
            vec![Tag::PerVar {
                var: V::FrenzyCharges,
                div: 1.0,
                cap: None,
            }],
        )],
    )?;
    reg.register_single(
        "empower_barrage_damage_-%_final_with_repeated_projectiles",
        vec![m(
            T::Player,
            K::BarrageRepeatDamage,
            M::More,
            U::NegatedPercent,
            TM::NONE,
        )],
    )?;
    reg.register_single(
        "arrow_critical_strike_damage_+%_max_as_distance_travelled_increases",
        vec![mt(
            T::Player,
            K::CritMult,
            M::Base,
            U::PercentPoints,
            TM::PROJECTILE | TM::BOW,
            vec![Tag::DistanceRamp {
                near: 35.0,
                far: 70.0,
                near_mult: 0.0,
                far_mult: 1.0,
            }],
        )],
    )?;
    reg.register_single(
        "support_brutality_physical_damage_+%_final",
        vec![m(
            T::SupportedSkill,
            K::Damage,
            M::More,
            U::PercentPoints,
            TM::PHYS,
        )],
    )?;
    reg.register_single(
        "shield_wall_damage_+%_final_when_slammed",
        vec![mc(
            T::SupportedSkill,
            K::Damage,
            M::More,
            U::PercentPoints,
            TM::NONE,
            C::ShieldWallSlammed,
        )],
    )?;
    // Arc / Infusion / Spiral Volley / Chain / No-Fear / Companion / Frenzy gain supports
    reg.register_single(
        "arc_damage_+%_final_from_infusion_consumption",
        vec![mc(
            T::SupportedSkill,
            K::Damage,
            M::More,
            U::PercentPoints,
            TM::SPELL,
            C::InfusionCollected(D::Lightning),
        )],
    )?;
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
        "spiral_volley_damage_+%_final_when_frenzy_charges_consumed",
        vec![mc(
            T::SupportedSkill,
            K::Damage,
            M::More,
            U::PercentPoints,
            TM::PROJECTILE,
            C::ConsumedFrenzyChargeRecently,
        )],
    )?;
    reg.register_single(
        "spiral_volley_damage_+%_final_per_frenzy_charge_consumed",
        vec![mt(
            T::SupportedSkill,
            K::Damage,
            M::More,
            U::PercentPoints,
            TM::PROJECTILE,
            vec![
                Tag::Cond(C::ConsumedFrenzyChargeRecently, false),
                Tag::PerVar {
                    var: V::FrenzyCharges,
                    div: 1.0,
                    cap: None,
                },
            ],
        )],
    )?;
    reg.register_single(
        "spiral_volley_X_chains_per_frenzy_charge_consumed",
        vec![mt(
            T::SupportedSkill,
            K::ProjectileChains,
            M::Base,
            U::Flat,
            TM::PROJECTILE,
            vec![
                Tag::Cond(C::ConsumedFrenzyChargeRecently, false),
                Tag::PerVar {
                    var: V::FrenzyCharges,
                    div: 1.0,
                    cap: None,
                },
            ],
        )],
    )?;
    reg.register_single(
        "support_trusty_companion_minion_life_+%_final",
        vec![m(T::Minion, K::Life, M::More, U::PercentPoints, TM::MINION)],
    )?;
    reg.register_single(
        "physical_damage_%_to_gain_as_fire_vs_heavy_stunned",
        vec![EffectOp::ConvertOrGain {
            target: T::Player,
            req: TM::NONE,
            exc: TM::NONE,
            from: Some(D::Physical),
            to: D::Fire,
            pct_slot: 0,
            is_gain: true,
            tags: vec![Tag::Cond(C::EnemyImmobilised, false)],
        }],
    )?;
    for (id, to) in [
        (
            "non_skill_base_all_damage_%_to_gain_as_fire_with_skills_that_have_consumed_frenzy_charges",
            D::Fire,
        ),
        (
            "non_skill_base_all_damage_%_to_gain_as_cold_with_skills_that_have_consumed_frenzy_charges",
            D::Cold,
        ),
    ] {
        reg.register_single(
            id,
            vec![EffectOp::ConvertOrGain {
                target: T::Player,
                req: TM::NONE,
                exc: TM::NONE,
                from: None,
                to,
                pct_slot: 0,
                is_gain: true,
                tags: vec![Tag::Cond(C::ConsumedFrenzyChargeRecently, false)],
            }],
        )?;
    }
    reg.register_single(
        "frozen_monsters_take_increased_damage",
        vec![mc(
            T::Enemy,
            K::EnemyDamageTaken,
            M::Inc,
            U::PercentPoints,
            TM::NONE,
            C::EnemyFrozen,
        )],
    )?;
    reg.register_single(
        "non_skill_base_all_damage_%_to_gain_as_random_element_per_socketed_rune",
        vec![D::Fire, D::Cold, D::Lightning]
            .into_iter()
            .map(|to| EffectOp::ConvertOrGain {
                target: T::Player,
                req: TM::NONE,
                exc: TM::NONE,
                from: None,
                to,
                pct_slot: 0,
                is_gain: true,
                tags: vec![
                    Tag::PerVar {
                        var: V::SocketedRunes,
                        div: 1.0,
                        cap: None,
                    },
                    Tag::Scale(1.0 / 3.0),
                ],
            })
            .collect(),
    )?;

    reg.register_single(
        "damage_+%_per_enemy_elemental_ailment",
        vec![mt(
            T::Player,
            K::Damage,
            M::Inc,
            U::PercentPoints,
            TM::NONE,
            vec![Tag::PerVar {
                var: V::EnemyElementalAilments,
                div: 1.0,
                cap: None,
            }],
        )],
    )?;
    reg.register_single(
        "all_damage_gained_as_cold_instead",
        vec![mflag(T::Player, F::GainAllAsColdInstead, TM::NONE, vec![])],
    )?;

    // Closed gain-as-extra families (active skill + non-skill cross-element, Family 2d)
    for (dst_name, dst_dt) in [
        ("fire", D::Fire),
        ("cold", D::Cold),
        ("lightning", D::Lightning),
        ("chaos", D::Chaos),
    ] {
        reg.register_single(
            format!("active_skill_base_all_damage_%_to_gain_as_{dst_name}"),
            vec![EffectOp::ConvertOrGain {
                target: T::SupportedSkill,
                req: TM::NONE,
                exc: TM::NONE,
                from: None,
                to: dst_dt,
                pct_slot: 0,
                is_gain: true,
                tags: vec![],
            }],
        )?;
        reg.register_single(
            format!("active_skill_base_physical_damage_%_to_gain_as_{dst_name}"),
            vec![EffectOp::ConvertOrGain {
                target: T::SupportedSkill,
                req: TM::NONE,
                exc: TM::NONE,
                from: Some(D::Physical),
                to: dst_dt,
                pct_slot: 0,
                is_gain: true,
                tags: vec![],
            }],
        )?;
        for (src_name, src_dt) in [
            ("physical", D::Physical),
            ("fire", D::Fire),
            ("cold", D::Cold),
            ("lightning", D::Lightning),
        ] {
            if src_dt == dst_dt
                || (src_dt == D::Physical && matches!(dst_dt, D::Fire | D::Cold | D::Chaos))
            {
                continue;
            }
            reg.register_single(
                format!("non_skill_base_{src_name}_damage_%_to_gain_as_{dst_name}"),
                vec![EffectOp::ConvertOrGain {
                    target: T::Player,
                    req: TM::NONE,
                    exc: TM::NONE,
                    from: Some(src_dt),
                    to: dst_dt,
                    pct_slot: 0,
                    is_gain: true,
                    tags: vec![],
                }],
            )?;
        }
    }
    reg.register_single(
        "non_skill_base_all_damage_%_to_gain_as_chaos_with_attacks",
        vec![EffectOp::ConvertOrGain {
            target: T::Player,
            req: TM::ATTACK,
            exc: TM::NONE,
            from: None,
            to: D::Chaos,
            pct_slot: 0,
            is_gain: true,
            tags: vec![],
        }],
    )?;
    for (dst_name, dst_dt) in [
        ("fire", D::Fire),
        ("lightning", D::Lightning),
        ("chaos", D::Chaos),
    ] {
        reg.register_single(
            format!("non_skill_base_elemental_damage_%_to_gain_as_{dst_name}"),
            [D::Fire, D::Cold, D::Lightning]
                .into_iter()
                .map(|src| EffectOp::ConvertOrGain {
                    target: T::Player,
                    req: TM::NONE,
                    exc: TM::NONE,
                    from: Some(src),
                    to: dst_dt,
                    pct_slot: 0,
                    is_gain: true,
                    tags: vec![],
                })
                .collect(),
        )?;
    }

    // Longshot, Swift Affliction duration, Elemental Armament per-ailment, Charged Shots, Innervate
    reg.register_single(
        "support_far_combat_attack_damage_+%_final_from_distance",
        vec![mt(
            T::SupportedSkill,
            K::Damage,
            M::More,
            U::PercentPoints,
            TM::ATTACK,
            vec![Tag::DistanceRamp {
                near: 35.0,
                far: 70.0,
                near_mult: 0.0,
                far_mult: 1.0,
            }],
        )],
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
    reg.register_single(
        "support_elemental_armament_attack_damage_+%_final_per_elemental_ailment_on_target",
        vec![mt(
            T::SupportedSkill,
            K::Damage,
            M::More,
            U::PercentPoints,
            TM::ATTACK,
            vec![Tag::PerVar {
                var: V::EnemyElementalAilments,
                div: 1.0,
                cap: None,
            }],
        )],
    )?;
    reg.register_single(
        "support_innervate_buff_grant_%_added_lightning_attack_damage",
        vec![EffectOp::ConvertOrGain {
            target: T::SupportedSkill,
            req: TM::ATTACK,
            exc: TM::NONE,
            from: None,
            to: D::Lightning,
            pct_slot: 0,
            is_gain: true,
            tags: vec![],
        }],
    )?;
    reg.register_single(
        "support_charged_shots_%_damage_to_gain_as_lightning",
        vec![EffectOp::ConvertOrGain {
            target: T::SupportedSkill,
            req: TM::ATTACK,
            exc: TM::NONE,
            from: None,
            to: D::Lightning,
            pct_slot: 0,
            is_gain: true,
            tags: vec![],
        }],
    )?;
    // Support & active-skill implicit restriction/behavior flags.
    for &(id, flag) in &[
        ("global_always_hit", F::AlwaysHit),
        ("global_cannot_crit", F::CannotCrit),
        ("deal_no_elemental_damage", F::DealNoElementalDamage),
        ("base_deal_no_chaos_damage", F::DealNoChaosDamage),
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
    reg.register_single(
        "projectiles_fork",
        vec![mflag(
            T::SupportedSkill,
            F::ProjectilesFork,
            TM::PROJECTILE,
            vec![],
        )],
    )?;
    reg.register_single(
        "never_freeze",
        vec![mflag(T::SupportedSkill, F::CannotFreeze, TM::NONE, vec![])],
    )?;
    reg.register_single(
        "always_pierce",
        vec![EffectOp::Mod {
            target: T::SupportedSkill,
            key: K::ProjectileChains,
            mode: M::Base,
            unit: U::Flat,
            req: TM::PROJECTILE,
            exc: TM::NONE,
            expr: crate::rules::ValueExpr::Const(1.0),
            tags: vec![],
        }],
    )?;
    reg.register_single(
        "projectiles_nova",
        vec![m(
            T::SupportedSkill,
            K::Unmodeled,
            M::Base,
            U::PercentPoints,
            TM::NONE,
        )],
    )?;
    Ok(())
}
