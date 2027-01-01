//! Family-expanded conversion, support gem, and conditional rules using orthogonal `ModKey + TagMask + ModTag`.

use crate::rules::dsl::{
    FLAG, FLAT, Field, INC, MILLISECONDS, MORE, PER_MINUTE, PERCENT, PERMYRIAD, bundle, m, mflag,
    modifier, mt, per, percent, reg_all, reg_tagged,
};
use crate::rules::{
    AggMode as M, BindingRegistry, ConditionKey as C, EffectOp, FlagId as F, ModKey as K,
    ModTag as Tag, NamedBuff as NB, ProjectileStat as P, ScenarioVar as V, StatRef as SR,
    TagMask as TM, TargetSel as T, UnitKind as U, ValueExpr,
};
use crate::types::DamageType as D;

// All parameters of a linked effect must come from the same support instance.
#[rustfmt::skip]
fn linked_parameters(reg: &mut BindingRegistry) -> Result<(), String> {
    // A previous Electrocution can leave Jolts after it ends. Its age alone cannot prove stacks.
    let jolt = "targets_electrocuted_by_you_gain_1_jolt_per_second";
    reg.require_input(jolt, V::JoltStacks);
    reg.register_multi(
        vec![jolt.into(), "jolt_lightning_damage_taken_+%_per_stack".into()],
        vec![modifier(T::BuffOwner, K::JoltDamageTaken, PERCENT, TM::NONE, TM::NONE,
            ValueExpr::Slot(1), vec![Tag::per_var(V::JoltStacks, 1.)])],
    )?;
    let movement = V::MetresMovedSinceLastUse;
    let rate = "support_static_charge_charge_gain_per_metre";
    reg.require_input(rate, movement);
    let charged = |per_slot, step| ValueExpr::PerResourceStep {
        per_slot, rate_slot: 0, cap_slot: 1, step, var: movement,
    };
    let projectile = TM::PROJECTILE | TM::ATTACK;
    reg.register_multi(
        vec![
            rate.into(),
            "support_static_charge_maximum_charge".into(),
            "support_static_charge_%_damage_gained_as_lightning_per_10_charge".into(),
            "support_static_charge_X_chains_per_40_charge".into(),
        ],
        vec![
            EffectOp::ConvertOrGain {
                target: T::SupportedSkill, req: projectile, exc: TM::NONE,
                from: None, to: D::Lightning, expr: charged(2, 10),
                is_gain: true, window_ms: None, tags: vec![],
            },
            modifier(T::SupportedSkill, K::ProjectileChains, FLAT, projectile, TM::NONE, charged(3, 40), vec![]),
        ],
    )?;
    let stages = Tag::per_var(V::ChannelStages, 1.);
    let damage = "crushing_earth_damage_+%_final_per_stage";
    reg.require_input(damage, V::ChannelStages);
    bundle(reg, T::SupportedSkill, &[
        (damage, K::Damage, MORE, TM::CHANNEL, [stages.clone()]),
        ("crushing_earth_area_of_effect_+%_final_per_stage", K::AreaOfEffect, MORE, TM::CHANNEL, [stages.clone()]),
        ("crushing_earth_stun_buildup_+%_final_per_stage", K::Buildup, MORE, TM::CHANNEL | TM::STUN, [stages.clone()]),
    ])?;
    let flameblast = "charged_blast_spell_damage_+%_final_per_stack";
    reg.require_input(flameblast, V::ChannelStages);
    reg.register_single(
        flameblast,
        vec![mt(T::SupportedSkill, K::Damage, MORE, TM::CHANNEL | TM::SPELL, vec![stages])],
    )?;
    let cap = "skill_maximum_number_of_combo_stacks";
    reg.require_input(cap, V::Combo);
    bundle(reg, T::BuffOwner, &[
        ("support_arcane_surge_gain_buff_on_%_of_maximum_mana_use_threshold", K::UseThreshold, PERCENT, TM::ARCANE_SURGE, None),
        ("support_arcane_surge_base_duration_ms", K::Flag(F::GrantArcaneSurge), (M::Flag, U::Milliseconds), TM::MANA, Some(Tag::During(V::SecondsSinceSupportedManaThreshold))),
    ])?;
    let cost = "support_medveds_felling_lose_x%_of_life_per_5_rage_on_skill_use";
    let speed = "support_medveds_felling_attack_speed_+%_per_5_rage";
    reg.require_input(speed, V::Rage);
    reg.require_input(cost, V::MissingLifePct);
    let step = Tag::per_var(V::Rage, 5.);
    let paid = Tag::Cond(C::PaidLifeCost, false);
    bundle(reg, T::SupportedSkill, &[
        (speed, K::Speed, INC, TM::ATTACK, [paid.clone(), step.clone()]),
        (cost, K::UseThreshold, PERCENT, TM::LIFE, [step, percent(SR::MaxLife)]),
        ("support_medveds_felling_gain_x%_of_maximum_rage_on_melee_hit", K::GainOnHit, PERCENT, TM::MELEE | TM::RAGE, [paid, percent(SR::MaxRage)]),
    ])?;
    let mut group = |fields: &[Field<'_>]| bundle(reg, T::SupportedSkill, fields);
    group(&[
        ("chilling_ice_freezing_area_base_radius", K::GroundRadius, FLAT, TM::FREEZE, None),
        ("chilling_ice_create_chilled_ground_on_freeze_base_duration_ms", K::GroundDuration, MILLISECONDS, TM::FREEZE, None),
    ])?;
    group(&[
        ("support_combo_finisher_required_number_of_combo_stacks", K::UseThreshold, FLAT, TM::COMBO, None),
        ("support_combo_finisher_damage_+%_final", K::Damage, MORE, TM::COMBO, None),
    ])?;
    for (bonus, key, kind) in [
        ("support_culmination_damage_+%_final_per_combo_stack", K::Damage, MORE),
        ("area_of_effect_+%_per_combo_stack", K::AreaOfEffect, INC),
    ] {
        group(&[
            (cap, K::ComboLimit, FLAT, TM::COMBO, None),
            (bonus, key, kind, TM::COMBO, Some(Tag::per_var(V::Combo, 1.))),
        ])?;
    }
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
    ])?;
    reg.register_multi(
        vec!["support_chanelling_damage_+%_final_per_second_channelling".into(), "support_channelling_damage_cap".into()],
        vec![modifier(T::SupportedSkill, K::Damage, MORE, TM::CHANNEL, TM::NONE,
            ValueExpr::CappedPerVar { per_slot: 0, cap_slot: 1, var: V::ChannellingSeconds }, vec![])],
    )?;
    // The current Stoicism cap is 20% despite the native stat name.
    reg.register_multi(
        vec!["support_no_fear_damage_+%_final_per_second_up_to_30%".into(), "skill_using_no_fear".into()],
        vec![modifier(T::SupportedSkill, K::Damage, MORE, TM::ATTACK, TM::NONE,
            ValueExpr::IfEnabled { slot: 0, flag_slot: 1 }, vec![
                Tag::Cond(C::DodgeRolling, true),
                Tag::PerVar { var: V::StoicismSeconds, div: 1., cap: Some(20.) },
            ])],
    )?;
    let shot = |slot| ValueExpr::Periodic { slot, period_slot: 0, var: V::ShotNumber };
    let mut ids = vec!["support_charged_shots_applies_every_X_shots".into(),
                       "support_charged_shots_%_damage_to_gain_as_lightning".into()];
    let gain = EffectOp::ConvertOrGain {
        target: T::SupportedSkill, req: TM::ATTACK, exc: TM::NONE, from: None, to: D::Lightning,
        expr: shot(1), is_gain: true, window_ms: None, tags: vec![],
    };
    reg.register_multi(ids.clone(), vec![gain.clone()])?;
    ids.push("support_charged_shots_recover_%_mana_cost_on_use".into());
    let refund = modifier(T::SupportedSkill, K::ManaCostRefund, PERCENT, TM::ATTACK, TM::NONE, shot(2), vec![]);
    reg.register_multi(ids, vec![gain, refund])?;
    reg.register_multi(
        vec![
            "support_buried_blade_fountain_melee_weapon_damage_+%_final".into(),
            "buried_blade_damage_font_radius".into(),
        ],
        vec![
            modifier(
                T::SupportedSkill,
                K::BuriedBladeFontRadius,
                (M::Base, U::Decimetres),
                TM::NONE,
                TM::NONE,
                ValueExpr::Slot(1),
                vec![],
            ),
            modifier(
                T::BuffOwner,
                K::Damage,
                MORE,
                TM::MELEE | TM::MELEE_WEAPON,
                TM::NONE,
                ValueExpr::Slot(0),
                vec![Tag::per_var(V::NearbyBuriedBlades, 1.)],
            ),
        ],
    )?;
    reg.register_multi(
        vec![
            "sharpened_blades_gain_%_of_damage_as_physical_on_slicing".into(),
            "sharpened_blades_duration_ms".into(),
            "sharpened_blades_max_stacks".into(),
        ],
        vec![
            modifier(
                T::SupportedSkill,
                K::SharpenedBladesDuration,
                MILLISECONDS,
                TM::NONE,
                TM::NONE,
                ValueExpr::Slot(1),
                vec![],
            ),
            modifier(
                T::SupportedSkill,
                K::StackLimit(V::SharpenedBladesStacks),
                FLAT,
                TM::NONE,
                TM::NONE,
                ValueExpr::Slot(2),
                vec![],
            ),
            EffectOp::ConvertOrGain {
                target: T::BuffOwner,
                req: TM::NONE,
                exc: TM::NONE,
                from: None,
                to: D::Physical,
                expr: ValueExpr::PerVarCappedStacks {
                    per_slot: 0,
                    max_stacks_slot: 2,
                    var: V::SharpenedBladesStacks,
                },
                is_gain: true,
                window_ms: None,
                tags: vec![],
            },
        ],
    )?;
    reg.register_multi(
        vec![
            "twister_consumes_wind_storm".into(),
            "twister_damage_+%_final_per_whirling_slash_stage".into(),
        ],
        vec![
            modifier(
                T::SupportedSkill,
                K::ExtraProjectiles,
                FLAT,
                TM::PROJECTILE,
                TM::NONE,
                ValueExpr::Slot(0),
                vec![Tag::per_var(V::WhirlwindStages, 1.)],
            ),
            modifier(
                T::SupportedSkill,
                K::Damage,
                MORE,
                TM::PROJECTILE,
                TM::NONE,
                ValueExpr::Slot(1),
                vec![Tag::per_var(V::WhirlwindStages, 1.)],
            ),
        ],
    )
}

pub(crate) fn register_supports(reg: &mut BindingRegistry) -> Result<(), String> {
    #[rustfmt::skip]
    reg_all(reg, T::BuffOwner, &[
        ("support_clarity_mana_regeneration_rate_+%", K::ManaRegen, INC, TM::NONE),
        ("support_vitality_life_regeneration_rate_per_minute_%", K::LifeRegenPct, PER_MINUTE, TM::NONE),
        ("support_cannibalism_recover_%_maximum_life_on_kill", K::LifeOnKillPct, PERCENT, TM::LIFE),
        ("support_precision_accuracy_rating_+%", K::Accuracy, INC, TM::NONE),
        ("support_thorns_spirit_cost_thorns_damage_+%", K::Damage, INC, TM::THORNS),
        ("support_tempered_valour_%_armour_to_apply_to_elemental_damage", K::ArmourAppliesToElem, PERCENT, TM::ELEM),
        ("support_herbalism_life_recovery_+%_from_life_flasks", K::FlaskRecovery, INC, TM::FLASK | TM::LIFE),
        ("support_seraphs_heart_enemy_hits_%_chance_to_treat_all_resistances_as_90%", K::TreatResistsAs90Chance, PERCENT, TM::NONE),
    ])?;
    #[rustfmt::skip]
    let windows = [
        ("unique_gain_onslaught_when_hit_duration_ms", T::Player, F::GrantOnslaught, U::Milliseconds, TM::NONE, V::SecondsSinceHitTaken),
        ("onslaught_buff_duration_on_kill_ms", T::Player, F::GrantOnslaught, U::Milliseconds, TM::NONE, V::SecondsSinceKill),
        ("boosted_skills_grant_onslaught_on_killing_blow_for_x_ms", T::Player, F::GrantOnslaught, U::Milliseconds, TM::NONE, V::SecondsSinceBoostedKill),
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
        let op = mt(
            target,
            K::Flag(flag),
            (M::Flag, unit),
            req,
            vec![Tag::During(since)],
        );
        reg.register_single(id, vec![op])?;
    }
    linked_parameters(reg)?;
    reg.register_single(
        "support_lineage_remnants_grant_cdr_buff_on_collection",
        vec![mt(
            T::BuffOwner,
            K::CooldownRecovery,
            INC,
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
        tags.push(per(stat, 100.));
        let gain = EffectOp::ConvertOrGain {
            target: T::Player,
            req,
            exc: TM::CHANNEL,
            from: None,
            to,
            expr: ValueExpr::Slot(0),
            is_gain: true,
            window_ms: None,
            tags,
        };
        // Current mana can be supplied in points. Validate it after the pool settles.
        reg.register_single(damage, vec![gain])?;
        let mut tags = scale;
        tags.push(percent(SR::MaxMana));
        let op = modifier(
            T::Player,
            K::BaseCost,
            PERMYRIAD,
            req | TM::MANA,
            TM::CHANNEL,
            ValueExpr::Slot(0),
            tags,
        );
        reg.register_single(cost, vec![op])?;
    }
    // Group verified support families by what they multiply. The suffix alone cannot
    // distinguish the supported skill from a proxy such as Mirage Archer.
    #[rustfmt::skip]
    let multipliers: &[(&str, K, TM, &[&str])] = &[
        ("damage", K::Damage, TM::NONE, &[
            "additional_fissures", "auto_shotgun", "deadly_heralds", "decay", "deliberation", "hourglass",
            "lingering_mirage", "minion_pact", "mobility", "multiple", "nova_projectiles",
            "reduced_duration", "unstable_earth",
        ]),
        ("damage", K::Damage, TM::ATTACK, &["ancestral_call", "attack", "faster_attacks", "rage_attack"]),
        ("damage", K::Damage, TM::SPELL, &["controlled_destruction_spell", "slow_cast_spell", "spell", "spell_cascade"]),
        ("damage", K::Damage, TM::ATTACK | TM::ELEM, &["attack_skills_elemental", "elemental"]),
        ("damage", K::Damage, TM::ELEM, &["gem_elemental", "steel_infusion_elemental"]),
        ("damage", K::Damage, TM::PROJECTILE, &["deceleration_projectile", "projectile"]),
        ("damage", K::Damage, TM::MELEE | TM::PHYS, &["melee_physical"]),
        ("damage", K::Damage, TM::PHYS, &["brutality_physical"]),
        ("damage", K::Damage, TM::AREA, &["area_concentrate_area"]),
        ("damage", K::Damage, TM::TRAP, &["trap"]),
        ("attack_speed", K::Speed, TM::ATTACK, &[
            "auto_shotgun", "dual_cascade_aftershocks", "melee_physical_damage", "titanic_arrows",
        ]),
        ("cast_speed", K::Speed, TM::SPELL, &["multicast", "slow_cast"]),
        ("skill_speed", K::Speed, TM::NONE, &[
            "additional_fissures", "fusillade", "mobile_assault", "scattershot",
        ]),
        ("pin_duration", K::AilmentDuration, TM::PIN, &["pin", "pinned"]),
        ("projectile_speed", K::ProjectileSpeed, TM::PROJECTILE_SPEED, &[
            "multiple_arrows", "slower_projectiles", "titanic_arrows",
        ]),
        ("skill_effect_duration", K::SkillDuration, TM::NONE, &[
            "limit", "more_duration", "reduced_duration",
        ]),
        ("reload_speed", K::ReloadSpeed, TM::NONE, &["ammo_conservation_crossbow", "auto_shotgun"]),
    ];
    for &(stat, key, req, names) in multipliers {
        let op = m(T::SupportedSkill, key, MORE, req);
        for name in names {
            reg.register_single(format!("support_{name}_{stat}_+%_final"), vec![op.clone()])?;
        }
    }
    #[rustfmt::skip]
    reg_all(reg, T::SupportedSkill, &[
        ("surpassing_chance_x%_to_gain_endurance_charge_per_monster_power_on_heavy_stun", K::Charge(crate::rules::Charge::EndurancePerPowerOnHeavyStun), PERCENT, TM::NONE),
        ("surpassing_chance_%_to_gain_endurance_charge_per_monster_power_on_full_armour_break", K::Charge(crate::rules::Charge::EndurancePerPowerOnFullArmourBreak), PERCENT, TM::NONE),
        (crate::resolve::COMBO_COST, K::UseThreshold, FLAT, TM::COMBO),
        ("gain_X_flask_and_charm_charges_on_kill", K::ItemChargesOnKill, FLAT, TM::NONE),
        ("gain_X_flask_and_charm_charges_after_4_seconds_after_on_kill", K::DelayedItemChargesOnKill, FLAT, TM::NONE),
        ("inflict_exposure_for_x_ms_on_ignite", K::ExposureDuration, MILLISECONDS, TM::IGNITE),
        ("inflict_exposure_for_x_ms_on_shock", K::ExposureDuration, MILLISECONDS, TM::SHOCK),
        ("support_apply_exposure_for_X_ms_on_freeze", K::ExposureDuration, MILLISECONDS, TM::FREEZE),
        ("all_exposure_on_hit_for_duration_ms", K::ExposureDuration, MILLISECONDS, TM::WARCRY),
        ("support_corrupting_cry_area_of_effect_+%_final", K::AreaOfEffect, MORE, TM::WARCRY),
        ("support_echoing_cry_area_of_effect_+%_final", K::AreaOfEffect, MORE, TM::WARCRY),
        ("support_echoing_cry_damage_+%_final", K::Damage, MORE, TM::WARCRY),
        ("support_echoing_cry_warcry_monster_power_+%_final", K::WarcryPower, MORE, TM::WARCRY),
        ("support_mobility_movement_speed_penalty_+%_final_while_performing_action", K::MovementPenalty, MORE, TM::NONE),
        ("support_deliberation_movement_speed_penalty_+%_final_while_performing_action", K::MovementPenalty, MORE, TM::NONE),
        ("support_spell_cascade_area_of_effect_+%_final", K::AreaOfEffect, MORE, TM::NONE),
        ("support_impending_doom_curse_duration_+%_final", K::SkillDuration, MORE, TM::CURSE),
        ("support_heft_maximum_physical_damage_+%_final", K::DamageMax, MORE, TM::PHYS),
        ("support_crescendo_non_final_strike_attack_speed_+%", K::Speed, INC, TM::NORMAL_STRIKE),
        ("supplementary_stat_container_attack_speed_+%_final", K::Speed, MORE, TM::ATTACK),
        ("active_skill_projectile_speed_+%_final", K::ProjectileSpeed, MORE, TM::NONE),
        ("active_skill_aftershock_damage_+%_final", K::AftershockDamage, MORE, TM::SLAM),
        ("active_skill_chill_as_though_damage_+%_final", K::ChillDamage, MORE, TM::CHILL),
        ("active_skill_hit_damage_stun_multiplier_+%_final", K::Buildup, MORE, TM::STUN),
        ("active_skill_pins_as_though_dealt_damage_+%_final", K::Buildup, MORE, TM::PIN),
        ("active_skill_hit_damage_freeze_multiplier_+%_final", K::Buildup, MORE, TM::FREEZE),
        ("active_skill_electrocutes_as_though_dealt_damage_+%_final", K::Buildup, MORE, TM::ELECTROCUTE),
        ("base_skill_effect_duration", K::SkillDuration, MILLISECONDS, TM::NONE),
        ("base_secondary_skill_effect_duration", K::SkillDuration, MILLISECONDS, TM::NONE),
        ("base_skill_detonation_time", K::DetonationTime, MILLISECONDS, TM::NONE),
        ("support_fast_forward_detonation_time_+%_final", K::DetonationTime, MORE, TM::NONE),
        ("support_short_fuse_damage_+%_final", K::Damage, MORE, TM::NONE),
        ("active_skill_impale_magnitude_+%_final", K::ImpaleMagnitude, MORE, TM::NONE),
        ("support_retreating_assault_melee_damage_+%_final", K::Damage, MORE, TM::MELEE),
        // PoE2 Tectonic Slams scopes both Aftershock area and damage strictly to Supported Slams.
        ("aftershock_area_of_effect_+%_final_from_support_dual_cascade_aftershocks", K::AreaOfEffect, MORE, TM::SLAM | TM::AFTERSHOCK),
        ("aftershock_damage_+%_final_from_support_dual_cascade_aftershocks", K::AftershockDamage, MORE, TM::SLAM),
        ("active_skill_withered_base_duration_ms", K::BuffDuration, (M::Override, U::Milliseconds), TM::WITHER),
        ("support_withered_base_duration_ms", K::BuffDuration, (M::Override, U::Milliseconds), TM::WITHER),
        ("apply_x_wither_on_hit", K::WitherStacksOnHit, FLAT, TM::NONE),
        ("withered_on_hit_chance_%_for_every_100%_target_ailment_threshold_dealt_as_chaos_damage", K::WitherThresholdChance, PERCENT, TM::NONE),
        ("armour_break_for_%_of_poison_damage_over_poison_duration", K::CorrosionArmourBreakPct, PERCENT, TM::NONE),
        ("support_concentrated_effect_skill_area_of_effect_+%_final", K::AreaOfEffect, MORE, TM::NONE),
        ("support_zerphis_legacy_area_of_effect_+%", K::AreaOfEffect, INC, TM::NONE),
        ("support_zerphis_legacy_damage_+%_final", K::Damage, MORE, TM::NONE),
        ("support_fork_forked_projectile_damage_+%_final", K::Projectile(P::AfterFork), MORE, TM::NONE),
        ("support_pierce_projectile_damage_+%_final_if_pierced_enemy", K::Projectile(P::AfterPierce), MORE, TM::NONE),
        ("support_chain_hit_damage_+%_final_after_chaining", K::Projectile(P::AfterChain), MORE, TM::NONE),
        ("cast_speed_additive_modifiers_also_apply_to_projectile_speed_at_%_value", K::ProjectileSpeedFromCast, PERCENT, TM::SPELL),
        ("echoed_spell_area_of_effect_+%", K::AreaOfEffect, INC, TM::SPELL | TM::ECHO),
        ("support_spell_echo_number_of_echo_cascades", K::SpellEchoes, FLAT, TM::SPELL | TM::CASCADABLE),
        ("base_spell_%_chance_to_echo", K::EchoChance, PERCENT, TM::SPELL | TM::CASCADABLE),
        ("restore_%_life_on_skill_use_per_1000_ms_cooldown", K::LifeOnCooldown, PERCENT, TM::NONE),
        ("support_uhtreds_chalice_buff_on_skill_use_duration_ms_per_1000_ms_cooldown", K::NamedBuffDuration(NB::OverflowingChalice), MILLISECONDS, TM::NONE),
        ("trigger_meta_gem_damage_+%_final", K::Damage, MORE, TM::NONE),
        ("skill_maximum_energy_+%", K::InvocationCapacity, INC, TM::INVOCATION),
        ("support_decay_decay_inflicted_+%_final", K::Decay, MORE, TM::NONE),
        ("base_decay_to_inflict_per_minute", K::Decay, PER_MINUTE, TM::DOT),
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
        ("support_conduction_chance_to_shock_+%_final", K::AilmentChance, MORE, TM::SHOCK),
        ("support_ignite_proliferation_radius", K::IgniteSpreadRadius, FLAT, TM::IGNITE),
        ("skill_count_as_consuming_darkness_amount_+%_final", K::DarknessConsumed, MORE, TM::NONE),
        ("support_hypothermia_hit_damage_freeze_multiplier_+%_final", K::Buildup, MORE, TM::FREEZE),
        ("support_overpower_damage_+%_final", K::Damage, MORE, TM::NONE),
        ("support_overpower_hit_damage_stun_multiplier_+%_final", K::Buildup, MORE, TM::STUN),
        ("support_brink_hit_damage_stun_multiplier_+%_final", K::Buildup, MORE, TM::STUN),
        ("base_number_of_fissures", K::BaseFissures, FLAT, TM::FISSURE),
        ("base_number_of_additional_fissures", K::ExtraFissures, FLAT, TM::FISSURE),
        ("wall_is_created_along_a_fissure_instead", K::Flag(F::WallOnFissure), FLAG, TM::FISSURE),
        ("wall_maximum_length_+%", K::WallLength, INC, TM::NONE),
        ("active_skill_knockback_distance_+%_final", K::KnockbackDistance, MORE, TM::NONE),
        ("generic_knockback_distance_limit", K::KnockbackLimit, (M::Base, U::Decimetres), TM::NONE),
        ("lightning_arrow_maximum_number_of_extra_targets", K::LightningArrowTargets, FLAT, TM::PROJECTILE),
        ("melee_strike_bonus_attack_distance", K::MeleeRange, FLAT, TM::MELEE),
        ("main_hand_weapon_range_+", K::MeleeRange, FLAT, TM::MAIN_HAND),
        ("support_arms_length_knockback_distance_+%_final", K::KnockbackDistance, MORE, TM::NONE),
        ("support_focus_curse_curse_delay_+%_final", K::CurseDelay, MORE, TM::CURSE),
        ("support_ritual_curse_curse_delay_+%_final", K::CurseDelay, MORE, TM::CURSE),
        ("curse_pacify_for_final_%_of_duration", K::CursePacifyPct, FLAT, TM::CURSE),
        ("apply_unaffected_by_pacifying_curses_for_x_ms_on_curse_expiry", K::CursePacifyImmunity, MILLISECONDS, TM::CURSE),
        ("transfer_hexes_to_X_nearby_enemies_on_kill", K::HexTransferTargets, FLAT, TM::CURSE),
        ("support_storm_base_movement_speed", K::StormBaseSpeed, (M::Base, U::Decimetres), TM::STORM),
        ("support_approaching_storms_movement_speed_+%_final", K::StormSpeed, MORE, TM::STORM),
        ("support_approaching_storms_area_of_effect_+%_final", K::AreaOfEffect, MORE, TM::STORM),
        ("support_storm_skill_limit_+", K::ExtraLimit, FLAT, TM::STORM),
        ("ground_effect_duration_+%", K::GroundDuration, INC, TM::NONE),
        ("support_ground_effect_radius_+%_final_per_second", K::GroundRadiusGrowthPerSec, FLAT, TM::NONE),
        ("support_ground_effect_radius_+%_final_per_second_max", K::GroundRadiusGrowthMax, FLAT, TM::NONE),
        ("skill_consume_corpse_within_X_units_on_use", K::CorpseConsumeRadius, (M::Base, U::Decimetres), TM::NONE),
        ("skill_consume_up_to_X_corpses_on_use", K::MaxCorpsesPerUse, FLAT, TM::NONE),
        ("base_limit_+", K::ExtraLimit, FLAT, TM::NONE),
        ("anvil_hit_limit", K::ObjectHitLimit, FLAT, TM::NONE),
        ("tornado_shot_number_of_hits_allowed", K::ObjectHitLimit, FLAT, TM::NONE),
        ("base_cooldown_speed_+%_final", K::CooldownRecovery, MORE, TM::NONE),
        ("support_cooldown_reduction_cooldown_recovery_+%", K::CooldownRecovery, INC, TM::NONE),
        ("support_inspiration_cost_+%_final", K::Cost, MORE, TM::NONE),
        ("blood_magic_skill_life_cost_+%_final", K::Cost, MORE, TM::LIFE),
        ("support_increased_armour_break_armour_break_amount_+%_final", K::ArmourBreakAmount, MORE, TM::NONE),
        ("armour_breaker_armour_break_amount_+%_final", K::ArmourBreakAmount, MORE, TM::NONE),
        ("active_skill_faster_burn_%_final", K::AilmentFaster, MORE, TM::IGNITE),
        ("support_blasphemy_curse_effect_+%_final", K::Unmodeled, MORE, TM::NONE),
        ("enduring_legacy_aura_effect_+%_final", K::Unmodeled, MORE, TM::BANNER),
        ("enduring_legacy_banner_area_of_effect_+%_final", K::AreaOfEffect, MORE, TM::BANNER),
        ("support_buffed_heralds_buff_effect_+%_final", K::Unmodeled, MORE, TM::NONE),
        ("support_totem_life_+%_final", K::Life, MORE, TM::TOTEM),
        ("support_double_barrel_number_of_crossbow_bolts_+", K::CrossbowBolts, FLAT, TM::CROSSBOW),
        ("support_double_barrel_crossbow_reload_speed_-%_final", K::ReloadSpeed, (M::More, U::NegatedPercent), TM::NONE),
        ("support_innervate_chance_to_shock_+%_final", K::AilmentChance, MORE, TM::SHOCK),
        ("support_damage_+%_final", K::Damage, MORE, TM::NONE),
        ("support_attack_speed_+%_final", K::Speed, MORE, TM::ATTACK),
        ("support_cast_speed_+%_final", K::Speed, MORE, TM::SPELL),
        ("support_critical_damage_critical_strike_chance_+%_final", K::CritChance, MORE, TM::NONE),
        ("support_critical_strike_chance_+%_final", K::CritChance, MORE, TM::NONE),
        ("support_critical_strike_multiplier_+", K::CritMult, PERCENT, TM::NONE),
        ("projectiles_nova", K::Flag(F::ProjectileNova), FLAG, TM::PROJECTILE),
        ("sand_disk_final_area_of_effect_+%_final", K::SandDiskFinalArea, PERCENT, TM::NONE),
        ("support_sand_disk_break_X_armour_on_hit", K::SandDiskArmourBreak, FLAT, TM::NONE),
        ("support_enter_shadow_gain_darkness_on_entering_stealth", K::StealthDarknessGain, FLAT, TM::NONE),
        ("recoup_mana_%_on_minion_death", K::MinionDeathManaRecoupPct, PERCENT, TM::MINION),
        ("twister_gain_%_elemental_damage_of_corresponding_type", K::ElementalGroundGainPct, PERCENT, TM::NONE),
        ("dummy_+_maximum_number_of_blade_pillars_allowed", K::BuriedBladeLimit, FLAT, TM::NONE),
        ("support_spell_cascade_number_of_cascades_per_side", K::SpellCascadesPerSide, FLAT, TM::SPELL | TM::CASCADABLE),
        ("support_spell_cascade_area_of_effect_+%_for_cascade", K::CascadeSideArea, INC, TM::SPELL | TM::CASCADABLE),
        ("support_vampiric_strikes_empower_after_x_ms", K::VampiricBoostInterval, MILLISECONDS, TM::STRIKE),
        ("your_strikes_are_vampirically_boosted", K::Flag(F::VampiricBoost), FLAG, TM::STRIKE),
        ("consume_parry_debuff_on_hit_to_gain_X_frenzy_charges", K::FrenzyOnParryConsume, FLAT, TM::NONE),
        ("bear_skills_additional_base_attack_time_when_performing_from_default_stance", K::DefaultStanceAttackTime, MILLISECONDS, TM::BEAR),
        ("is_source_of_chaining_lightning_damage", K::Flag(F::ChainingLightning), FLAG, TM::NONE),
        ("gain_X_wildshard_stacks_on_cast", K::WildshardsPerCast, FLAT, TM::SPELL),
        ("spell_skill_%_chance_to_fire_8_additional_projectiles_in_nova", K::ExtraVolleyChance(8), PERCENT, TM::SPELL),
        ("cannot_consume_infusions", K::Flag(F::CannotConsumeInfusion), FLAG, TM::NONE),
    ])?;
    reg.register_single(
        "earthshatter_damage_+%_final_per_spike",
        vec![mt(
            T::SupportedSkill,
            K::HitDamage,
            MORE,
            TM::SLAM | TM::FISSURE,
            vec![Tag::per_var(V::EarthenPillars, 1.)],
        )],
    )?;
    for (id, var) in [
        (
            "support_damage_+%_final_per_crossbow_bolt_reloaded_in_past_4_seconds",
            V::CrossbowBoltsReloadedLastFourSeconds,
        ),
        (
            "support_damage_+%_final_per_crossbow_bolt_reloaded_in_past_8_seconds",
            V::CrossbowBoltsReloadedLastEightSeconds,
        ),
    ] {
        reg.register_single(
            id,
            vec![mt(
                T::SupportedSkill,
                K::Damage,
                MORE,
                TM::CROSSBOW,
                vec![Tag::per_var(var, 1.)],
            )],
        )?;
    }
    reg.register_single(
        "lose_%_of_life_es_and_mana_when_skill_is_used",
        vec![
            mt(
                T::SupportedSkill,
                K::OnUseResourceLoss,
                PERCENT,
                TM::LIFE,
                vec![percent(SR::MaxLife)],
            ),
            mt(
                T::SupportedSkill,
                K::OnUseResourceLoss,
                PERCENT,
                TM::MANA,
                vec![percent(SR::MaxMana)],
            ),
            mt(
                T::SupportedSkill,
                K::OnUseResourceLoss,
                PERCENT,
                TM::ES,
                vec![percent(SR::MaxEs)],
            ),
        ],
    )?;
    #[rustfmt::skip]
    reg_all(reg, T::Player, &[
        ("guard_on_stun_guard_duration_ms", K::GuardDuration, MILLISECONDS, TM::NONE),
        ("unique_quill_rain_damage_+%_final", K::Damage, MORE, TM::ATTACK),
        ("all_damage_gained_as_cold_instead", K::Flag(F::GainAllAsColdInstead), FLAG, TM::NONE),
        ("hits_ignore_enemy_elemental_resistances", K::Flag(F::IgnoreEnemyRes), FLAG, TM::ELEM),
        ("base_number_of_projectiles", K::BaseProjectiles, FLAT, TM::NONE),
        ("twister_%_chance_for_additional_twister", K::ExtraProjectileChance, PERCENT, TM::PROJECTILE),
        ("number_of_additional_projectiles", K::ExtraProjectiles, FLAT, TM::NONE),
        ("number_of_chains", K::ProjectileChains, FLAT, TM::PROJECTILE),
        ("demon_form_grants_cast_speed_+%", K::Speed, INC, TM::SPELL),
        ("empower_barrage_base_number_of_barrage_repeats", K::BarrageRepeats, FLAT, TM::NONE),
        ("empower_barrage_damage_-%_final_with_repeated_projectiles", K::BarrageRepeatDamage, (M::More, U::NegatedPercent), TM::NONE),
    ])?;
    #[rustfmt::skip]
    reg_all(reg, T::Minion, &[
        ("feeding_frenzy_minion_damage_+%_final", K::Damage, MORE, TM::MINION),
        ("support_meat_shield_minion_damage_+%_final", K::Damage, MORE, TM::MINION),
        ("support_command_skill_damage_+%_final", K::Damage, MORE, TM::MINION | TM::COMMAND),
        ("feeding_frenzy_minion_damage_taken_+%_final", K::DamageTaken, MORE, TM::MINION),
        ("support_minion_defensive_stance_minion_damage_taken_+%_final", K::DamageTaken, MORE, TM::MINION),
        ("support_trusty_companion_minion_life_+%_final", K::Life, MORE, TM::MINION),
        ("minion_fire_damage_%_of_maximum_life_taken_per_minute", K::MinionSelfFireTakenPct, PER_MINUTE, TM::MINION | TM::FIRE),
        ("support_minions_ignite_for_%_max_life", K::InfernalLegionLifePct, PERCENT, TM::MINION | TM::FIRE),
        ("infernal_legion_minion_burning_effect_radius", K::InfernalLegionRadius, FLAT, TM::MINION | TM::AREA),
        ("explode_on_low_life_%_maximum_life_to_deal", K::MinionInstabilityPct, PERCENT, TM::MINION | TM::FIRE | TM::AREA),
    ])?;
    #[rustfmt::skip]
    reg_all(reg, T::Enemy, &[
        ("base_temporal_chains_other_buff_time_passed_+%_to_apply", K::EnemyExpiry, INC, TM::NONE),
        ("enemy_damage_+%_final_from_curse", K::Damage, MORE, TM::NONE),
    ])?;
    for (a, b, first, second) in [
        ("cold", "lightning", TM::COLD, TM::LIGHTNING),
        ("fire", "lightning", TM::FIRE, TM::LIGHTNING),
        ("cold", "fire", TM::COLD, TM::FIRE),
    ] {
        reg.register_single(
            format!("support_{a}_and_{b}_damage_+%_final"),
            [first, second]
                .map(|req| m(T::SupportedSkill, K::Damage, MORE, req))
                .into(),
        )?;
    }

    #[rustfmt::skip]
    reg_tagged(reg, T::BuffOwner, &[
        ("support_attack_damage_spirit_cost_attack_damage_+%_on_low_life", K::Damage, INC, TM::ATTACK, Tag::Cond(C::OnLowLife, false)),
        ("support_tempered_valour_deflection_rating_%_of_evasion_rating", K::DeflectionRating, FLAT, TM::NONE, percent(SR::Evasion)),
    ])?;
    #[rustfmt::skip]
    reg_tagged(reg, T::Player, &[
        ("damage_+%_while_affected_by_a_herald", K::Damage, INC, TM::NONE, C::AffectedByHerald),
        ("fire_damage_+%_while_affected_by_herald_of_ash", K::Damage, INC, TM::FIRE, C::AffectedByHeraldAsh),
        ("cold_damage_+%_while_affected_by_herald_of_ice", K::Damage, INC, TM::COLD, C::AffectedByHeraldIce),
        ("lightning_damage_+%_while_affected_by_herald_of_thunder", K::Damage, INC, TM::LIGHTNING, C::AffectedByHeraldThunder),
        ("active_skill_damage_+%_final_while_dual_wielding", K::Damage, MORE, TM::NONE, C::DualWielding),
        ("active_skill_attack_speed_+%_final_while_dual_wielding", K::Speed, MORE, TM::ATTACK, C::DualWielding),
    ])?;
    // The fissure expires more slowly. This scales duration by the inverse rate.
    reg.register_single(
        "entangle_duration_speed_+%_when_wet",
        vec![modifier(
            T::SupportedSkill,
            K::SkillDuration,
            MORE,
            TM::PLANT,
            TM::NONE,
            ValueExpr::DurationFromExpiryRate(0),
            vec![C::PlantOvergrown.into()],
        )],
    )?;
    #[rustfmt::skip]
    reg_tagged(reg, T::SupportedSkill, &[
        ("plant_skill_damage_+%_final_when_wet", K::Damage, MORE, TM::PLANT, C::PlantOvergrown),
        ("vine_arrow_area_of_effect_+%_final_when_wet", K::AreaOfEffect, MORE, TM::PLANT, C::PlantOvergrown),
        ("awakened_forest_area_of_effect_+%_final_when_wet", K::AreaOfEffect, MORE, TM::PLANT, C::PlantOvergrown),
        ("support_steadfast_stun_threshold_+%_final_while_channelling", K::StunThreshold, MORE, TM::NONE, C::Channelling),
        ("support_steadfast_ailment_threshold_+%_final_while_channelling", K::AilmentThreshold, MORE, TM::NONE, C::Channelling),
        ("empowered_skills_treat_enemy_resistances_as_negated_on_elemental_damage_hit_%_chance", K::InvertResChance, PERCENT, TM::ELEM, C::EmpoweredAttack),
        ("support_executioner_damage_+%_final_while_on_low_life", K::HitDamage, MORE, TM::NONE, C::OnLowLife),
        ("support_executioner_damage_vs_enemies_on_low_life_+%_final", K::HitDamage, MORE, TM::NONE, C::EnemyLowLife),
        ("culling_strike_vs_rare_or_unique_enemy", K::Flag(F::CullingStrike), FLAG, TM::NONE, C::EnemyRareOrUnique),
        ("support_culling_strike_threshold_+%_on_cull_for_seconds_from_code", K::CullThreshold, INC, TM::NONE, C::Within(V::SecondsSinceSupportedCull, 20)),
        ("active_skill_damage_+%_final_vs_fully_broken_armour", K::Damage, MORE, TM::NONE, C::EnemyArmourBroken),
        ("active_skill_consume_enemy_fully_broken_armour_to_gain_hit_damage_stun_multiplier_+%", K::Buildup, MORE, TM::STUN, C::EnemyArmourBroken),
        ("active_skill_projectile_count_+%_final_while_dual_wielding", K::ExtraProjectiles, MORE, TM::NONE, C::DualWielding),
        ("support_morrigans_refuge_damage_+%_final_vs_frozen_enemies", K::Damage, MORE, TM::NONE, C::EnemyFrozen),
        ("support_voranas_siege_hit_damage_+%_final_vs_isolated_enemies", K::HitDamage, MORE, TM::NONE, C::EnemyIsolated),
        ("support_spell_damage_+%_final_while_above_90%_maximum_mana", K::Damage, MORE, TM::SPELL, C::Above90PctMana),
        ("support_rigwald_attack_speed_+%_in_weapon_set_one", K::Speed, INC, TM::ATTACK, C::WeaponSetOne),
        ("support_rigwald_damage_+%_final_in_weapon_set_one", K::Damage, MORE, TM::NONE, C::WeaponSetOne),
        ("support_rigwald_attack_speed_+%_in_weapon_set_two", K::Speed, INC, TM::ATTACK, C::WeaponSetTwo),
        ("support_rigwald_damage_+%_final_in_weapon_set_two", K::Damage, MORE, TM::NONE, C::WeaponSetTwo),
        ("skills_are_usable_without_mana_cost_while_surrounded", K::Flag(F::IgnoreInsufficientMana), (M::Flag, U::PercentPoints), TM::NONE, C::WhileSurrounded),
        ("support_bloodlust_melee_physical_damage_+%_final_vs_bleeding_enemies", K::Damage, MORE, TM::MELEE | TM::PHYS, C::EnemyBleeding),
        ("support_retreating_assault_projectile_damage_+%_final_if_melee_hit_in_past_8_seconds", K::Damage, MORE, TM::PROJECTILE, C::Within(V::SecondsSinceMeleeHit, 8)),
        ("support_uhtreds_chalice_damage_+%_final_if_used_life_flask_in_past_8_seconds", K::Damage, MORE, TM::NONE, C::Within(V::SecondsSinceLifeFlaskUse, 8)),
        ("support_retreating_assault_projectile_damage_+%_final_if_melee_hit_in_past_4_seconds", K::Damage, MORE, TM::PROJECTILE, C::MeleeHitRecently),
        ("support_long_fuse_detonation_damage_+%_final", K::Damage, MORE, TM::AREA, C::DetonationHit),
        ("skill_area_of_effect_+%_final_if_sprinted_recently", K::AreaOfEffect, MORE, TM::NONE, C::SprintedRecently),
        ("shield_wall_damage_+%_final_when_slammed", K::Damage, MORE, TM::NONE, C::ShieldWallSlammed),
        ("support_charge_inhibitor_damage_+%_final_if_you_have_charge", K::Damage, MORE, TM::NONE, C::HasCharge),
        // Defy II uses (min + 2 * max) / 3 for lucky attack damage while surrounded.
        ("attack_damage_is_lucky_if_surrounded", K::Flag(F::LuckyDamage), FLAG, TM::ATTACK, C::WhileSurrounded),
    ])?;
    #[rustfmt::skip]
    reg_tagged(reg, T::Enemy, &[
        ("electrocuted_enemy_damage_taken_+%", K::EnemyDamageTaken, INC, TM::NONE, C::EnemyElectrocutedByYou),
        ("frozen_monsters_take_increased_damage", K::EnemyDamageTaken, INC, TM::NONE, C::EnemyFrozen),
    ])?;
    reg.register_input(
        "spell_skill_%_chance_to_fire_8_additional_projectiles_in_nova_per_wildshard_stack",
        V::Wildshards,
        mt(
            T::SupportedSkill,
            K::ExtraVolleyChance(8),
            PERCENT,
            TM::SPELL,
            vec![Tag::per_var(V::Wildshards, 1.)],
        ),
    )?;
    register_scaling(reg)?;
    // A poison can inherit skill duration. Apply a shared roll only once in that context.
    let duration = |key, req, exc| {
        modifier(
            T::SupportedSkill,
            key,
            MORE,
            req,
            exc,
            ValueExpr::Slot(0),
            vec![],
        )
    };
    reg.register_single(
        "support_swift_affliction_skill_effect_and_damaging_ailment_duration_+%_final",
        vec![
            duration(K::SkillDuration, TM::NONE, TM::POISON),
            duration(K::AilmentDuration, TM::DAMAGING_AILMENT, TM::NONE),
        ],
    )?;
    reg.register_multi(
        vec![
            "consume_%_of_maximum_mana_flask_charges_on_skill_use".into(),
            "gain_%_damage_as_lighting_per_mana_flask_charge_consumed".into(),
        ],
        vec![crate::EffectOp::Plugin {
            id: crate::PluginId::Ambrosia,
            stage: crate::StageId::PostPools,
        }],
    )?;
    #[rustfmt::skip]
    let flags = [
        ("support_pin_physical_damage_can_pin", F::Contributes, TM::PHYS | TM::PIN),
        ("final_strike_is_ancestrally_boosted", F::AncestralReady, TM::FINAL_STRIKE),
        ("repeat_last_step_of_combo_attack", F::RepeatFinalStrike, TM::NONE),
        ("cannot_stun", F::CannotBuild, TM::STUN),
        ("cannot_heavy_stun", F::CannotBuild, TM::STUN | TM::IMMOBILISATION),
        ("cannot_immobilise_enemies", F::CannotBuild, TM::IMMOBILISATION),
        ("cannot_inflict_elemental_ailments", F::CannotBuild, TM::ELEM | TM::AILMENT),
        ("cannot_cause_bleeding", F::CannotBuild, TM::BLEED),
        ("cannot_poison", F::CannotBuild, TM::POISON),
        ("cannot_electrocute", F::CannotBuild, TM::ELECTROCUTE),
        ("cannot_pin", F::CannotBuild, TM::PIN),
    ];
    for (id, flag, req) in flags {
        reg.register_single(id, vec![mflag(T::Player, flag, req)])?;
    }
    // Support & active-skill implicit restriction/behavior flags.
    for &(id, flag) in &[
        ("global_always_hit", F::AlwaysHit),
        ("global_cannot_crit", F::CannotCrit),
        (
            "cannot_consume_power_frenzy_endurance_charges",
            F::CannotConsumeCharges,
        ),
        ("deal_no_elemental_damage", F::DealNoElementalDamage),
        ("base_deal_no_chaos_damage", F::DealNoChaosDamage),
        ("support_pin_buildup_pin_instead_of_stun", F::StunToPin),
        (
            "poison_duration_is_skill_duration",
            F::PoisonUsesSkillDuration,
        ),
        ("poisons_you_inflict_can_stack_infintely", F::NecroticPoison),
        ("crossbow_skill_has_no_ammo", F::CrossbowNoAmmo),
        ("wither_on_hit_chance_rollovercapped", F::SurpassingWither),
        ("base_cannot_apply_parried", F::CannotApplyParried),
        ("skill_cannot_be_stunned", F::SkillCannotBeStunned),
        (
            "skill_cannot_gain_rage_during_use",
            F::CannotGainRageDuringUse,
        ),
        ("ignores_proximity_shield", F::IgnoresProximityShield),
        (
            "infusions_have_infinite_pickup_range",
            F::InfiniteInfusionPickupRange,
        ),
        ("ground_effects_cannot_trigger", F::GroundCannotTrigger),
    ] {
        reg.register_single(id, vec![mflag(T::SupportedSkill, flag, TM::NONE)])?;
    }
    for (id, flag) in [
        (
            "storm_skills_spawn_at_initiator_location",
            F::StormSpawnsAtCaster,
        ),
        (
            "self_targeted_storm_skills_target_a_location_instead",
            F::StormTargetsLocation,
        ),
    ] {
        reg.register_single(id, vec![mflag(T::SupportedSkill, flag, TM::STORM)])?;
    }
    reg.register_single(
        "nova_skills_cast_at_target_location",
        vec![mflag(T::SupportedSkill, F::NovaTargetsLocation, TM::NOVA)],
    )?;
    reg.register_single(
        "freeze_applies_%_physical_damage_taken_as_armour_break",
        vec![mt(
            T::BuffOwner,
            K::ArmourBreakFromDamage,
            PERCENT,
            TM::PHYS,
            vec![C::EnemyFrozen.into(), C::EnemyFrozenByBrittleArmour.into()],
        )],
    )?;
    reg.register_single(
        "active_skill_damage_+%_final_while_dual_wielding_when_ambushing",
        vec![
            mt(
                T::SupportedSkill,
                K::Damage,
                MORE,
                TM::NONE,
                vec![C::DualWielding.into(), C::Ambushing.into()],
            ),
            modifier(
                T::SupportedSkill,
                K::Flag(F::SimultaneousWhenAmbushing),
                FLAG,
                TM::NONE,
                TM::NONE,
                ValueExpr::Const(1.),
                vec![C::DualWielding.into(), C::Ambushing.into()],
            ),
        ],
    )?;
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
    reg_tagged(reg, T::SupportedSkill, &[
        ("sacrifice_%_life_on_skill_use", K::OnUseResourceLoss, PERCENT, TM::LIFE, percent(SR::MaxLife)),
        ("support_pierce_damage_+%_final_per_pierced_target", K::Projectile(P::AfterPierce), MORE, TM::NONE, per(SR::TargetsPierced, 1.)),
        ("spiral_volley_damage_+%_final_when_frenzy_charges_consumed", K::Damage, MORE, TM::PROJECTILE, Tag::at_least(V::FrenzyChargesOnUse, 1.)),
        ("spiral_volley_damage_+%_final_per_frenzy_charge_consumed", K::Damage, MORE, TM::PROJECTILE, Tag::per_var(V::FrenzyChargesOnUse, 1.)),
        ("spiral_volley_X_chains_per_frenzy_charge_consumed", K::ProjectileChains, FLAT, TM::PROJECTILE, Tag::per_var(V::FrenzyChargesOnUse, 1.)),
        ("support_rage_attack_speed_+%_while_not_at_maximum_rage", K::Speed, INC, TM::ATTACK, Tag::Cond(C::AtMaxRage, true)),
        ("support_double_number_of_cooldown_uses", K::CooldownUses, MORE, TM::NONE, Tag::Scale(100.)),
        ("support_slam_chance_for_one_additional_aftershock_%", K::AftershockChance, PERCENT, TM::SLAM, Tag::Scale(1.)),
        ("support_slam_chance_for_two_additional_aftershocks_%", K::AftershockChance, PERCENT, TM::SLAM, Tag::Scale(2.)),
        ("support_slam_chance_for_three_additional_aftershocks_%", K::AftershockChance, PERCENT, TM::SLAM, Tag::Scale(3.)),
        ("number_of_dual_cascade_aftershocks", K::AftershockChance, PERCENT, TM::SLAM, Tag::Scale(100.)),
        ("support_elemental_damage_+%_final_per_different_elemental_skill_used_in_the_past_8_seconds", K::Damage, MORE, TM::ELEM, Tag::per_var(V::ElementalSkillsUsedLastEightSeconds, 1.)),
        ("support_tempered_valour_banner_applies_%_elemental_exposure_per_1000_armour", K::BannerExposure, PERCENT, TM::BANNER, Tag::PerStat { stat: SR::Armour, div: 1000., cap: Some(50.) }),
        ("support_close_combat_attack_damage_+%_final_from_distance", K::Damage, MORE, TM::ATTACK, Tag::DistanceRamp { near: 10., far: 35., near_mult: 1., far_mult: 0. }),
        ("support_far_combat_attack_damage_+%_final_from_distance", K::Damage, MORE, TM::ATTACK, at_range.clone()),
        ("support_uhtred_damage_+%_final_per_different_cooldown_skill_in_last_8_seconds", K::Damage, MORE, TM::NONE, Tag::per_var(V::CooldownSkillsUsedLastEightSeconds, 1.)),
        ("support_cast_speed_+%_per_num_unique_spells_cast_in_last_8_seconds", K::Speed, INC, TM::SPELL, Tag::per_var(V::UniqueSpellsCastRecently, 1.)),
        ("faster_poison_%_per_current_rage", K::AilmentFaster, INC, TM::POISON, Tag::per_var(V::Rage, 1.)),
        ("support_elemental_armament_attack_damage_+%_final_per_elemental_ailment_on_target", K::Damage, MORE, TM::ATTACK, Tag::per_var(V::EnemyElementalAilments, 1.)),
        ("apply_X_stacks_of_critical_weakness_on_hit_vs_enemies_on_full_life", K::CriticalWeaknessOnHit, FLAT, TM::NONE, Tag::Cond(C::EnemyFullLife, false)),
        ("support_chaos_damage_+%_final_if_corpse_consumed_on_use", K::Damage, MORE, TM::CHAOS, Tag::at_least(V::CorpsesConsumedOnUse, 1.)),
        ("support_chaos_damage_+%_final_per_corpse_consumed_on_use", K::Damage, MORE, TM::CHAOS, Tag::per_var(V::CorpsesConsumedOnUse, 1.)),
    ])?;
    #[rustfmt::skip]
    reg_tagged(reg, T::Player, &[
        ("deadeye_projectile_damage_+%_final_max_as_distance_travelled_increases", K::HitDamage, MORE, TM::PROJECTILE, at_range.clone()),
        ("deadeye_projectile_damage_+%_final_max_as_distance_travelled_decreases", K::HitDamage, MORE, TM::PROJECTILE, Tag::DistanceRamp { near: 35., far: 70., near_mult: 1., far_mult: 0. }),
        ("arrow_critical_strike_damage_+%_max_as_distance_travelled_increases", K::CritMult, INC, TM::ARROW, at_range),
        ("cooldown_recovery_rate_+%_per_different_skill_with_cooldown_used_in_last_8_seconds", K::CooldownRecovery, INC, TM::NONE, Tag::per_var(V::CooldownSkillsUsedLastEightSeconds, 1.)),
        ("hit_damage_+%_per_different_skill_on_cooldown", K::HitDamage, INC, TM::NONE, Tag::per_var(V::SkillsOnCooldown, 1.)),
        ("demon_form_spell_damage_+%_final_per_stack", K::Damage, MORE, TM::SPELL, Tag::per_var(V::DemonFlameStacks, 1.)),
        ("empower_barrage_number_of_barrage_repeats_per_frenzy_charge", K::BarrageRepeats, FLAT, TM::NONE, Tag::per_var(V::FrenzyCharges, 1.)),
        ("damage_+%_per_enemy_elemental_ailment", K::Damage, INC, TM::NONE, Tag::per_var(V::EnemyElementalAilments, 1.)),
    ])?;
    reg.register_single(
        "slam_aftershocks_+_if_sprinted_recently",
        vec![mt(
            T::SupportedSkill,
            K::AftershockChance,
            PERCENT,
            TM::SLAM,
            vec![Tag::Scale(100.), C::SprintedRecently.into()],
        )],
    )?;
    Ok(())
}
