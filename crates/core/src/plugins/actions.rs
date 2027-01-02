//! Atomic stat tuples for a single skill use. Absent parameters leave the family unbound.
use std::collections::{BTreeMap, BTreeSet};

use crate::StatSlot;
use crate::calc::{ModView, ResolvedBuild, Survival};
use crate::rules::{
    BindingRegistry, ConditionKey, EffectOp, ModKey as K, PluginId as P, ScenarioVar as V, StageId,
    TagMask as T,
};

pub(crate) const CORPSES: &str = "volatile_dead_base_number_of_corpses_to_consume";

// These native offsets describe events within a use. They do not set repeat speed.
pub(crate) fn detail(
    id: &str,
    value: f64,
    infused: bool,
) -> Option<(&'static str, crate::UnitKind)> {
    use crate::UnitKind::{Decimetres, Flat, Milliseconds, PercentPoints};
    if !value.is_finite() {
        return None;
    }
    Some(match id {
        "infernal_cry_explosion_delay_ms" => ("combust_delay_seconds", Milliseconds),
        "base_warcry_echo_X_times" => ("warcry_echoes", Flat),
        "warcry_echo_delay_ms_from_support" => ("warcry_echo_delay_seconds", Milliseconds),
        "warcry_echo_area_of_effect_+%_final_per_repeat" => {
            ("echo_area_per_repeat_pct", PercentPoints)
        }
        "skill_unusable_until_moved_X_distance" => ("reuse_distance_m", Decimetres),
        "warcry_bypass_cooldown_spending_X_rage_instead_of_endurance_charge" => {
            ("cooldown_bypass_rage", Flat)
        }
        "wall_expand_delay_ms" => ("wall_step_seconds", Milliseconds),
        "slice_delay_ms" => ("slice_delay_seconds", Milliseconds),
        "spell_maximum_action_distance_+%" => ("spell_action_distance_inc_pct", PercentPoints),
        "comet_fall_time_ms" => ("impact_delay_seconds", Milliseconds),
        "aftershock_delay_ms" => ("aftershock_delay_seconds", Milliseconds),
        "cascade_aftershock_spacing_area_%_override" => ("aftershock_spacing_pct", PercentPoints),
        "cascade_aftershock_angle_offset_override" => ("aftershock_angle_degrees", Flat),
        "crushing_earth_automatically_end_channelling_at_max_stats_after_x_ms" => {
            ("auto_release_delay_seconds", Milliseconds)
        }
        "base_number_of_allowed_bone_storm_projectiles" => ("channel_projectile_limit", Flat),
        "base_minimum_channel_time_ms" => ("minimum_channel_seconds", Milliseconds),
        "channel_skill_end_animation_duration_override_ms" => {
            ("channel_release_seconds", Milliseconds)
        }
        "active_skill_override_turn_duration_ms" => ("turn_seconds", Milliseconds),
        "time_freeze_resistance_duration_ms" => ("time_freeze_resistance_seconds", Milliseconds),
        "skill_combat_frenzy_x_ms_cooldown" => ("interval_seconds", Milliseconds),
        "orb_of_storms_maximum_number_of_hits" => ("bolts_before_expiry", Flat),
        "skill_lightning_rod_burst_delay_ms_override_on_damaging_lightning_rod" => {
            ("lightning_rod_burst_delay_seconds", Milliseconds)
        }
        "melee_dash_placement_added_range" => ("dash_placement_offset_m", Decimetres),
        "base_melee_dash_range" => ("base_dash_range_m", Decimetres),
        "range_backflip_conditional_distance" => ("backstep_range_m", Decimetres),
        "bell_shockwave_cooldown_ms" => ("shockwave_cooldown_seconds", Milliseconds),
        "bell_distance_limit_for_recall" => ("recall_distance_limit_m", Decimetres),
        "skill_unscalable_fall_time_ms" => ("unscalable_fall_seconds", Milliseconds),
        "frozen_claws_dash_cooldown_ms" => ("dash_cooldown_seconds", Milliseconds),
        "overcharged_spear_detonated_duration_ms" => ("detonated_duration_seconds", Milliseconds),
        "overcharged_spear_detonate_number_of_beams" => ("detonation_beams", Flat),
        "cyclone_empower_duration_ms" => ("empower_duration_seconds", Milliseconds),
        "cyclone_sand_coating_disk_frequency_ms" => ("sand_disk_interval_seconds", Milliseconds),
        "shapeshift_minimum_channel_time_ms_+" => {
            ("shapeshift_channel_offset_seconds", Milliseconds)
        }
        "bear_rampage_base_movement_speed" => ("rampage_base_speed_mps", Decimetres),
        "remote_spear_mine_minimum_target_distance" => ("minimum_target_distance_m", Decimetres),
        "spark_min_time_between_target_clearing_ms" => ("rehit_delay_seconds", Milliseconds),
        "twister_base_movement_speed" => ("twister_base_speed_mps", Decimetres),
        "twister_bounce_check_angle" => ("bounce_check_angle_degrees", Flat),
        "minimum_per_projectile_spread_angle_degrees" => {
            ("minimum_projectile_spread_degrees", Flat)
        }
        "spark_pathing_width_bounds" => ("pathing_width_m", Decimetres),
        "sword_storm_spawn_wedge_angle" => ("spawn_wedge_angle_degrees", Flat),
        "sword_storm_number_of_blades_to_create" => ("created_blades", Flat),
        "channel_start_lock_cancelling_of_attack_time_%" => {
            ("channel_cancel_lock_pct", PercentPoints)
        }
        "main_channelling_action_sustains_every_%_of_attack_time" => {
            ("channel_sustain_cadence_pct", PercentPoints)
        }
        "vicious_hex_explosion_delay_ms_maximum" => ("doom_blast_max_delay_seconds", Milliseconds),
        "blasphemy_base_spirit_reservation_per_socketed_curse" => {
            ("spirit_per_socketed_curse", Flat)
        }
        "enduring_legacy_base_spirit_reservation_per_socketed_banner" => {
            ("spirit_per_socketed_banner", Flat)
        }
        "skill_can_add_multiple_charges_per_action" if value == 1. => {
            ("multiple_charges_per_action", Flat)
        }
        "ball_lightning_infused_acceleration" if infused && value != 0. => {
            ("infused_projectile_acceleration", Flat)
        }
        "ball_lightning_infused_burning_ground_interval_ms" if infused && value > 0. => {
            ("infused_ignited_ground_interval_seconds", Milliseconds)
        }
        "skill_base_oil_exposure_-_to_total_elemental_resistance" => {
            ("oil_exposure_pct", PercentPoints)
        }
        "skill_base_oil_movement_speed_+%_final_to_apply" => ("oil_slow_pct", PercentPoints),
        "blazing_cluster_subsequent_targeting_radius" => {
            ("subsequent_targeting_radius_m", Decimetres)
        }
        "blazing_cluster_delay_between_projectiles_ms" => {
            ("projectile_volley_delay_seconds", Milliseconds)
        }
        "ice_nova_number_of_frost_bolts_to_cast_on" => ("frostbolt_targets_per_cast", Flat),
        "leap_slam_always_knockback_within_range" => ("guaranteed_knockback_radius_m", Decimetres),
        "skill_added_attack_time_by_distance_ms" => {
            ("max_distance_added_attack_time_seconds", Milliseconds)
        }
        "channel_start_duration_as_%_of_use_time" => ("channel_start_use_time_pct", PercentPoints),
        _ => return None,
    })
}

pub(crate) fn register_actions(reg: &mut BindingRegistry) -> Result<(), String> {
    let mut group = |id, fields: &[&str]| {
        let ops = vec![EffectOp::Plugin {
            id,
            stage: StageId::PostPools,
        }];
        match fields {
            [stat] => reg.register_single(*stat, ops),
            _ => reg.register_multi(fields.iter().map(|s| s.to_string()).collect(), ops),
        }
    };
    group(
        P::ProfaneRitual,
        &["ritual_of_power_maximum_number_of_rituals"],
    )?;
    group(P::CorpseCores, &[CORPSES])?;
    group(
        P::RaiseShield,
        &[
            "raise_shield_base_retaliation_duration_ms",
            "active_block_light_stun_threshold_+%_final",
            "active_skill_heavy_stun_decay_after_action_delay_ms",
            "active_skill_does_not_decay_heavy_stun_during_action",
            "always_light_stun",
        ],
    )?;
    group(
        P::WardboundMinions,
        &[
            "base_number_of_wardbound_minions_allowed",
            "wardbound_minion_maximum_number_of_casts",
            "wardbound_minions_summon_minion_for_every_X_runic_ward_spent",
        ],
    )?;
    group(
        P::LivingBomb,
        &[
            "living_bomb_base_number_of_bombs_allowed",
            "living_bomb_damage_threshold_%_of_ailment_threshold",
        ],
    )?;
    group(
        P::FrenzyStrikes,
        &[
            "active_skill_requires_X_frenzy_charges",
            "eviscerate_number_of_flickers_per_frenzy_charges_consumed",
            "eviscerate_attack_speed_+%_final_while_flickering",
            "skill_kill_zone_damage_+%_final_per_flicker",
            "eviscerate_additional_flickers_from_normal_kills",
            "eviscerate_additional_flickers_from_magic_kills",
            "eviscerate_additional_flickers_from_rare_and_unique_kills",
            "eviscerate_base_zone_radius",
            "eviscerate_radius_+%_per_kill",
            "eviscerate_radius_+%_per_kill_maximum",
            "cannot_gain_frenzy_charges_during_skill",
            "killing_blows_will_slice_enemies",
        ],
    )?;
    group(
        P::PowerStrikes,
        &[
            "flicker_strike_additional_flickers_from_power_charges",
            "flicker_strike_repeat_attack_speed_+%_final",
            "cannot_gain_power_charges_during_skill",
        ],
    )?;
    group(
        P::StagedProjectile,
        &[
            "crushing_earth_max_stages",
            "crushing_earth_max_stages_per_additional_projectile",
            "number_of_projectiles_override",
        ],
    )?;
    group(
        P::FlameBreath,
        &[
            "wyvern_devour_empowered_flame_breath_base_all_damage_%_to_gain_as_lightning",
            "wyvern_devour_empowered_flame_breath_rage_consumption_+%",
        ],
    )?;
    group(
        P::FlameStrikes,
        &[
            "passions_rebuke_base_flicker_count",
            "passions_rebuke_extra_flickers_per_sacrificial_flame_stack",
            "flicker_strike_repeat_attack_speed_+%_final",
            "damage_+%_final_per_sacrificial_flame_stack",
            "take_x_fire_damage_per_sacrificial_flame_stack_on_skill_use",
            "gain_1_sacrificial_flame_on_skill_use",
        ],
    )?;
    group(
        P::Wave,
        &[
            "sunder_wave_radius_+_per_step",
            "sunder_wave_max_steps",
            "sunder_shockwave_limit_per_cascade",
        ],
    )?;
    group(
        P::Flameblast,
        &[
            "flameblast_maximum_stages",
            "vaal_flameblast_radius_+_per_stage",
        ],
    )?;
    group(
        P::EmberFusillade,
        &[
            "blazing_cluster_maximum_number_of_projectiles_allowed",
            "ember_fusillade_damage_+%_final_per_ember_fired",
        ],
    )?;
    group(
        P::ShieldWall,
        &[
            "is_shield_barricade_segment",
            "shield_wall_maximum_life",
            "base_number_of_shield_walls_allowed",
            "wall_maximum_length",
            "shield_wall_damage_+%_final_for_first_500_ms_when_not_killed_by_self",
        ],
    )
}

/// Fixed-size arrays are checked at the binding boundary, before any modifiers apply.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Action {
    RaiseShield([f64; 5]),
    Wardbound([f64; 3]),
    Bomb([f64; 2]),
    Ritual(f64),
    Cores(f64),
    Frenzy([f64; 12]),
    Power([f64; 3]),
    FlameBreath([f64; 2]),
    StagedProjectile([f64; 3]),
    Flame([f64; 6]),
    Wall([f64; 5]),
    Wave([f64; 3]),
    Flameblast([f64; 2]),
    EmberFusillade([f64; 2]),
}

impl Action {
    pub fn bind(id: P, slots: &[StatSlot]) -> Option<Self> {
        fn values<const N: usize>(slots: &[StatSlot]) -> Option<[f64; N]> {
            Some(
                <&[StatSlot; N]>::try_from(slots)
                    .ok()?
                    .each_ref()
                    .map(|s| s.value),
            )
        }
        let action = match id {
            P::RaiseShield => Self::RaiseShield(values(slots)?),
            P::WardboundMinions => Self::Wardbound(values(slots)?),
            P::LivingBomb => Self::Bomb(values(slots)?),
            P::ProfaneRitual => Self::Ritual(values::<1>(slots)?[0]),
            P::CorpseCores => Self::Cores(values::<1>(slots)?[0]),
            P::FrenzyStrikes => Self::Frenzy(values(slots)?),
            P::StagedProjectile => Self::StagedProjectile(values(slots)?),
            P::FlameBreath => Self::FlameBreath(values(slots)?),
            P::PowerStrikes => Self::Power(values(slots)?),
            P::FlameStrikes => Self::Flame(values(slots)?),
            P::Wave => Self::Wave(values(slots)?),
            P::Flameblast => Self::Flameblast(values(slots)?),
            P::EmberFusillade => Self::EmberFusillade(values(slots)?),
            P::ShieldWall => Self::Wall(values(slots)?),
            P::DarkEffigyTargetCount | P::Ambrosia => return None,
        };
        let positive_count = |n: f64| n >= 1. && n.fract() == 0.;
        // Require the charge locks, dismemberment and wall segment flags.
        match action {
            Self::RaiseShield([window, threshold, delay, 1., 1.])
                if window > 0. && threshold > -100. && delay >= 0. =>
            {
                Some(action)
            }
            Self::Wardbound(values) if values.into_iter().all(positive_count) => Some(action),
            Self::Bomb([limit, threshold]) if positive_count(limit) && threshold > 0. => {
                Some(action)
            }
            Self::Ritual(n) | Self::Cores(n) if positive_count(n) => Some(action),
            Self::Frenzy([min, per, .., 1., 1.]) if min >= 1. && per > 0. => Some(action),
            Self::StagedProjectile(values) if values.into_iter().all(positive_count) => {
                Some(action)
            }
            Self::FlameBreath([gain, rage]) if gain > 0. && (-100. ..=0.).contains(&rage) => {
                Some(action)
            }
            Self::Power([per, _, 1.]) if per > 0. => Some(action),
            Self::Flame([base, per, _, _, taken, 1.]) if base >= 1. && per >= 0. && taken >= 0. => {
                Some(action)
            }
            Self::Wave([_, steps, limit]) if steps >= 1. && limit > 0. => Some(action),
            Self::Flameblast([max_stages, radius])
                if positive_count(max_stages) && radius > 0. && radius.is_finite() =>
            {
                Some(action)
            }
            Self::EmberFusillade([max_embers, step])
                if positive_count(max_embers) && step >= 0. && step.is_finite() =>
            {
                Some(action)
            }
            Self::Wall([1., _, limit, ..]) if positive_count(limit) => Some(action),
            _ => None,
        }
    }

    pub fn limit_scope(self) -> Option<T> {
        match self {
            Self::Wardbound(_) => Some(T::MINION),
            Self::Ritual(_) | Self::Bomb(_) | Self::Wall(_) => Some(T::NONE),
            _ => None,
        }
    }

    pub fn charges(self) -> T {
        match self {
            Self::Frenzy(_) => T::FRENZY,
            Self::Power(_) | Self::FlameBreath(_) => T::POWER,
            Self::RaiseShield(_)
            | Self::StagedProjectile(_)
            | Self::Wall(_)
            | Self::Wave(_)
            | Self::Flameblast(_)
            | Self::EmberFusillade(_)
            | Self::Flame(_)
            | Self::Ritual(_)
            | Self::Cores(_)
            | Self::Wardbound(_)
            | Self::Bomb(_) => T::NONE,
        }
    }

    pub(crate) fn relevant_inputs(
        self,
        conds: &mut BTreeSet<ConditionKey>,
        vars: &mut BTreeSet<V>,
    ) {
        match self {
            Self::Frenzy(_) => vars.extend([
                V::FrenzyCharges,
                V::NormalKillsDuringSkill,
                V::MagicKillsDuringSkill,
                V::RareOrUniqueKillsDuringSkill,
            ]),
            Self::StagedProjectile(_) | Self::Flameblast(_) => {
                vars.insert(V::ChannelStages);
            }
            Self::Power(_) | Self::FlameBreath(_) => {
                vars.insert(V::PowerCharges);
            }
            Self::Flame(_) => {
                vars.insert(V::SacrificialFlames);
            }
            Self::Wall(_) => {
                conds.insert(ConditionKey::ShieldWallSlammed);
                vars.extend([V::SecondsSinceShieldWallPlaced, V::ShieldWallSegmentDamage]);
            }
            Self::Wardbound(_) => {
                vars.insert(V::MissingWardPct);
            }
            Self::RaiseShield(_)
            | Self::Bomb(_)
            | Self::Ritual(_)
            | Self::Cores(_)
            | Self::Wave(_)
            | Self::EmberFusillade(_) => {}
        }
    }
}

pub(crate) struct SkillUse {
    pub speed: f64,
    damage: f64,
    strikes: f64,
    stats: BTreeMap<String, f64>,
}

impl SkillUse {
    pub fn new(
        build: &crate::BuildSpec,
        resolved: &ResolvedBuild,
        p: ModView<'_>,
        ctx: T,
        ward_cost: Option<f64>,
        survival: &Survival,
    ) -> Self {
        let s = p.snap;
        let types = &build.active_skill_types;
        let ailment_threshold = build.scenario.enemy_ailment_threshold;
        let params = &resolved.active_skill_stats;
        let mut out = Self {
            speed: 1.,
            damage: 1.,
            strikes: 0.,
            stats: BTreeMap::new(),
        };
        let mut put = |id: &str, v: f64| {
            out.stats.insert(id.to_owned(), v);
        };
        let blade_bonus = p.base(K::BuriedBladeLimit, ctx);
        if let Some(limit) = resolved.limit {
            let base = if crate::resolve::has_ci(types, "BuriedBlade") {
                limit + blade_bonus
            } else {
                limit
            };
            put("skill_limit", p.skill_limit(ctx, base));
        }
        if crate::resolve::has_ci(types, "CreatesBuriedBlades")
            && !crate::resolve::has_ci(types, "BuriedBlade")
        {
            // TriggeredBladePillarPlayer has a base limit of 12 Buried Blades.
            let limit = 12. + blade_bonus;
            put(
                "buried_blade_limit",
                if crate::resolve::has_ci(types, "Limit") {
                    p.skill_limit(ctx, limit)
                } else {
                    limit.max(0.)
                },
            );
        }
        let font_radius = p.base(K::BuriedBladeFontRadius, ctx);
        if font_radius > 0. {
            put("buried_blade_font_radius_m", font_radius);
        }
        let triggers_buried_blades = crate::resolve::has_ci(types, "CreatesBuriedBlades")
            || crate::resolve::has_ci(types, "BuriedBlade")
            || (!build.deals_no_damage && ctx.matches(T::SLAM, T::TOTEM | T::TRIGGERED | T::PROXY));
        if triggers_buried_blades
            && let Some(cap) = p
                .entries(K::BuriedBladeTriggerLimit, ctx)
                .filter_map(|e| p.entry_value(e))
                .filter(|&n| n >= 1.)
                .reduce(f64::min)
        {
            put("buried_blade_trigger_limit", cap);
        }
        let cascades = p.base(K::SpellCascadesPerSide, ctx);
        if cascades > 0. {
            put("cascades_per_side", cascades);
            let side_area = p.inc(K::CascadeSideArea, ctx);
            if side_area != 0. {
                put("cascade_side_area_pct", side_area);
            }
        }
        let sb_dur = p.base(K::SharpenedBladesDuration, ctx);
        if sb_dur > 0. {
            put("sharpened_blades_duration_seconds", sb_dur);
        }
        let sb_cap = p.base(K::StackLimit(V::SharpenedBladesStacks), ctx);
        if sb_cap > 0. {
            put("sharpened_blades_max_stacks", sb_cap);
        }
        if s.is_sand_disk
            && let Some(&(base_r, _)) = params.get("active_skill_base_area_of_effect_radius")
        {
            let area = p.mult(K::AreaOfEffect, ctx | T::AREA);
            put("sand_disk_radius_m", crate::calc::area_radius(base_r, area));
            let final_pct = p.base(K::SandDiskFinalArea, ctx);
            if final_pct != 0. {
                put(
                    "sand_disk_final_radius_m",
                    crate::calc::area_radius(base_r, area * (1. + final_pct / 100.).max(0.)),
                );
            }
        }
        let hits = p.base(K::ObjectHitLimit, ctx);
        if hits > 0. {
            put("object_hit_limit", hits);
        }
        let infused = build
            .skill_costs
            .as_ref()
            .and_then(|c| c.infusion)
            .is_some_and(|t| t != T::NONE)
            && !s.inhibited;
        for (id, &(v, _)) in params {
            if let Some((name, unit)) = detail(id, v, infused) {
                put(name, unit.normalize(v));
            }
        }
        if ctx.matches(T::HAZARD, T::NONE)
            || ctx.matches(T::TRAP, T::NONE)
            || ctx.matches(T::GRENADE, T::NONE)
        {
            let rearm = p.base(K::RearmChance, ctx).max(0.);
            if rearm > 0. {
                let chance = if ctx.matches(T::GRENADE, T::NONE) {
                    rearm.min(100.)
                } else {
                    rearm
                };
                put("rearm_chance_pct", chance);
                put("expected_rearms", chance / 100.);
            }
        }
        if let Some(shade) = resolved.shade {
            shade.report(p, ctx, &mut put);
        }
        if ctx.matches(T::FISSURE, T::NONE) {
            let count = p.base(K::BaseFissures, ctx).max(1.)
                + p.base(K::ExtraFissures, ctx)
                + p.base(K::FissureChance, ctx).max(0.) / 100.;
            put("fissures_per_use", count.max(0.));
            let branches = p.base(K::FissureBranches, ctx);
            if branches > 0. {
                put("extra_branches_per_fissure", branches / 100.);
            }
        }
        let Some(action) = resolved.action else {
            return out;
        };
        let count = |var| s.var(var).max(0.).floor();
        let (charges, double, left) = p.charge_use_for(ctx, action.charges());
        // One normal-speed action is either a windup or the initial hit.
        let (first, extra, per, speed, step) = match action {
            Action::RaiseShield([ms, threshold, delay, ..]) => {
                put("shield_bash_window_seconds", ms / 1000.);
                // Raising the shield trades evasion for avoidance of Heavy Stun buildup.
                if let Some(chance) = survival.evade_chance {
                    put("raised_heavy_stun_avoidance_pct", chance);
                }
                put(
                    "raised_light_stun_threshold",
                    survival.stun_threshold * (1. + threshold / 100.),
                );
                put("heavy_stun_decay_delay_after_release", delay / 1000.);
                let cannot_stun = p.flag(crate::FlagId::CannotBuild, ctx | T::STUN);
                put(
                    "shield_bash_light_stun_pct",
                    if cannot_stun { 0. } else { 100. },
                );
                return out;
            }
            Action::Wardbound([base, casts, step]) => {
                // This is a temporary minion cap, independent of elemental skill limits.
                let limit = p.skill_limit(T::MINION, base);
                put("wardbound_limit", limit);
                put("casts_per_wardbound", casts);
                if let Some(cost) = ward_cost {
                    // The initial payment is modified by cost efficiency. Only surplus
                    // Ward buys additional casters, at the skill's native step.
                    let ward = s.ward.floor();
                    let n = if ward >= cost {
                        1. + ((ward - cost) / step).floor()
                    } else {
                        0.
                    };
                    put("ward_spent", if n > 0. { ward } else { 0. });
                    let summoned = n.min(limit);
                    put("wardbound_summoned", summoned);
                    put("wardbound_cast_limit", summoned * casts);
                }
                return out;
            }
            Action::Bomb([limit, threshold]) => {
                put("living_bomb_limit", p.skill_limit(ctx, limit));
                put("bomb_threshold_pct", threshold);
                if let Some(t) = ailment_threshold.filter(|t| *t > 0.) {
                    put(
                        "bomb_damage_required",
                        t * p.enemy_threshold_mult(T::AILMENT) * threshold / 100.,
                    );
                }
                return out;
            }
            Action::Ritual(limit) | Action::Cores(limit) => {
                let maximum = if matches!(action, Action::Ritual(_)) {
                    put("ritual_limit", p.skill_limit(ctx, limit));
                    p.grant_charges(T::POWER, 1., "per_ritual", &mut put);
                    1.
                } else {
                    limit
                };
                // Retention prevents destruction, not consumption or its rewards.
                let chance = p.base(K::CorpseRetention, ctx).clamp(0., 100.);
                put("max_corpses_per_use", maximum);
                put("corpse_retention_pct", chance);
                put(
                    "expected_corpses_destroyed_at_limit",
                    maximum * (1. - chance / 100.),
                );
                return out;
            }
            Action::Frenzy([min, per, speed, step, n, m, r, radius, growth, cap, _, _]) => {
                if charges < min {
                    out.speed = 0.;
                    out.damage = 0.;
                    put("frenzy_charges_needed", min - charges);
                    return out;
                }
                let [normal, magic, rare] = [
                    V::NormalKillsDuringSkill,
                    V::MagicKillsDuringSkill,
                    V::RareOrUniqueKillsDuringSkill,
                ]
                .map(count);
                let kills = normal + magic + rare;
                let scale = 1. + (growth * kills).min(cap) / 100.;
                put(
                    "zone_radius_m",
                    radius * scale * p.mult(K::AreaOfEffect, ctx).sqrt() / 10.,
                );
                put("dismembered", kills);
                (0., normal * n + magic * m + rare * r, per, speed, step)
            }
            Action::FlameBreath(_) | Action::StagedProjectile(_) => return out,
            Action::Flameblast([_, radius_per_stage]) => {
                if let Some(stages) = s.count(V::ChannelStages)
                    && stages > 0.
                {
                    let area = p.mult(K::AreaOfEffect, ctx | T::AREA);
                    put(
                        "explosion_radius_m",
                        crate::calc::area_radius(radius_per_stage * stages, area),
                    );
                }
                return out;
            }
            Action::EmberFusillade([max_embers, step]) => {
                // Modifiers to number of projectiles apply to Embers/Wellsprites accumulated per use,
                // capped by the skill's native accumulation ceiling on every probabilistic outcome.
                let base = p.base(K::BaseProjectiles, ctx);
                let base = if base > 0. { base } else { 1. };
                let (per_use, avg_mult, final_mult) = if !ctx.matches(T::PROJECTILE_NUMBER, T::NONE)
                    || ctx.matches(T::FIXED_PROJECTILES, T::NONE)
                {
                    let c = base.clamp(1., max_embers);
                    (c, 1. + step * (c - 1.) / 200., 1. + step * (c - 1.) / 100.)
                } else {
                    let surpass = p.base(K::ExtraProjectileChance, ctx).max(0.) / 100.;
                    let guaranteed = surpass.floor();
                    let rem = surpass - guaranteed;
                    let volley2 = p.base(K::ExtraVolleyChance(2), ctx).clamp(0., 100.) / 100.;
                    let double = p.base(K::DoubleProjectilesChance, ctx).clamp(0., 100.) / 100.;
                    // Convolve the independent Bernoulli rolls (at most 8 outcomes) before clamping.
                    let mut dist = vec![(1.0, base + guaranteed)];
                    let split = |dist: Vec<(f64, f64)>, prob: f64, f: fn(f64) -> f64| {
                        if prob <= 0. {
                            return dist;
                        }
                        let mut next = Vec::with_capacity(dist.len() * 2);
                        for (w, n) in dist {
                            if prob < 1. {
                                next.push((w * (1. - prob), n));
                            }
                            next.push((w * prob, f(n)));
                        }
                        next
                    };
                    dist = split(dist, rem, |n| n + 1.);
                    dist = split(dist, volley2, |n| n + 2.);
                    for (_, n) in &mut dist {
                        *n = p.eval(K::ExtraProjectiles, ctx, *n).floor().max(0.);
                    }
                    dist = split(dist, double, |n| n * 2.);
                    let (mut exp_n, mut exp_avg, mut exp_final) = (0., 0., 0.);
                    for (w, n) in dist {
                        let c = n.clamp(1., max_embers);
                        exp_n += w * c;
                        exp_avg += w * (1. + step * (c - 1.) / 200.);
                        exp_final += w * (1. + step * (c - 1.) / 100.);
                    }
                    (exp_n, exp_avg, exp_final)
                };
                put("embers_per_use", per_use);
                put("max_accumulated_embers", max_embers);
                put("ember_damage_step_pct", step);
                put("single_use_avg_ember_mult_pct", 100. * avg_mult);
                put("single_use_final_ember_mult_pct", 100. * final_mult);
                put(
                    "full_volley_avg_ember_mult_pct",
                    100. * (1. + step * (max_embers - 1.) / 200.),
                );
                put(
                    "final_ember_damage_mult_pct",
                    100. * (1. + step * (max_embers - 1.) / 100.),
                );
                return out;
            }
            Action::Power([per, speed, _]) => (1., 0., per, speed, 0.),
            Action::Flame([base, per, speed, bonus, taken, _]) => {
                let flames = count(V::SacrificialFlames);
                put("fire_self_hit", taken * flames);
                out.damage += bonus * flames / 100.;
                (1., base - 1. + per * flames, 0., speed, 0.)
            }
            Action::Wave([growth, steps, sources]) => {
                let area = p.mult(K::AreaOfEffect, ctx);
                if let Some(&(base, _)) = params.get("active_skill_base_area_of_effect_radius") {
                    let last = base + (steps - 1.) * growth;
                    put("last_wave_length_m", crate::calc::area_radius(last, area));
                }
                put("wave_steps", steps);
                put("max_shockwaves_per_wave", sources);
                return out;
            }
            Action::Wall([_, life, limit, length, early]) => {
                let shattered = s.has_cond(ConditionKey::ShieldWallSlammed);
                if !shattered && s.within(V::SecondsSinceShieldWallPlaced, 0.5) {
                    out.damage = (1. + early / 100.).max(0.);
                }
                let span = length * p.mult(K::WallLength, ctx) / 10.;
                put("max_wall_span_m", p.skill_limit(ctx, limit) * span);
                if p.flag(crate::FlagId::WallOnFissure, ctx) {
                    put("fissure_wall_length_m", span);
                }
                let remaining = (life - s.var(V::ShieldWallSegmentDamage).max(0.)).max(0.);
                put("segment_life_left", if shattered { 0. } else { remaining });
                return out;
            }
        };
        let normal = first + extra + charges * per;
        let doubled = normal + charges * per;
        let strikes = normal + (doubled - normal) * double;
        out.strikes = strikes;
        out.speed = strikes / (1. + (strikes - first) / (1. + speed / 100.).max(0.01));
        // Average over hits, not activations: longer sequences contribute more hits.
        let pairs = |n: f64| n * (n - 1.) / 2.;
        out.damage +=
            step * ((1. - double) * pairs(normal) + double * pairs(doubled)) / (100. * strikes);
        put("strikes_per_use", strikes);
        put("average_strike_damage_mult", out.damage * 100.);
        if action.charges() != T::NONE {
            put("expected_charges_left", left);
        }
        out
    }

    pub fn attack_scale(&self, build: &crate::BuildSpec) -> f64 {
        build.skill_base_multiplier.unwrap_or(1.).max(0.) * self.damage
    }

    pub fn report(mut self, aps: f64, rage_left: Option<f64>) -> BTreeMap<String, f64> {
        if let Some(left) = rage_left {
            self.stats.insert("expected_rage_left".into(), left);
        }
        if self.strikes > 0. && aps > 0. {
            self.stats
                .insert("seconds_per_use".into(), self.strikes / aps);
        }
        self.stats
    }
}
