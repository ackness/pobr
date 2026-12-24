use pobr_data::prelude::*;

use crate::{CalcConfig, ModDb, ModValue, Modifier};

use super::ailment::{
    AilmentSource, AilmentStageTerms, AilmentTerms, HandAilmentMerge, StackConfig,
    ailment_crit_chance, ailment_duration_terms, ailment_effect_mod, ailment_rate_mod,
    apply_dot_dps_cap, bleed_traced, chill_traced, cross_type_source_hit, debuff_duration_mult,
    electrocute_poise_buildup_traced, estimate_active_stacks, freeze_poise_buildup_traced,
    ignite_traced, merge_hand_ailment_dps, poison_traced, roll_average, shock_traced,
    stack_potential, stacking_ailment_dps_traced, stored_source_at_roll,
};
use super::output::StoredDamageRange;
use super::skill_mechanics::{
    calc_aoe, calc_cooldown, calc_projectile_count, calc_spirit_reservation,
};
use super::trigger::{
    RotationSkill, TriggerSourceStats, calc_cwc_trigger_rate_traced, calc_multi_spell_rotation,
    resolve_trigger_rate_traced,
};
use super::{
    BreakdownTable, CalcError, EhpOptions, Env, LeechResource, MinimalInput, MinionOutput,
    MitigationInputs, OutputTable, ResistanceSuite, build_mitigation_ctx, calc_avoidance,
    calc_crit_extra_reduction, calc_defence, calc_ehp_with_opts, calc_es_recharge, calc_regen,
    calc_skill_use_time, calc_taken_multi_suite, calculate_minimal_vs_enemy, enemy_crit_effect,
    es_recharge_per_second, reservation, resolve_all_charges, round, taken_mult_for_type_default,
};
use crate::{TraceGraph, TraceOperation};

/// The player's input to the offence pass: the actor base plus the enemy's evasion.
pub fn player_input(env: &Env) -> MinimalInput {
    let mut input = MinimalInput::from(env.player.base);
    input.enemy_evasion = super::setup_env::enemy_evasion(&env.enemy, &env.cfg);
    input
}

/// The scope the main-hand pass computes in (`None` without weapon passes).
pub fn main_hand_scope(env: &Env) -> Option<(CalcConfig, MinimalInput)> {
    let input = player_input(env);
    env.hand_sources
        .iter()
        .find(|h| matches!(h.label, crate::HandTag::MainHand | crate::HandTag::Single))
        .or(env.hand_sources.first())
        .map(|hand| super::hand_pass::hand_scope(&env.player.mod_db, hand, &env.cfg, &input))
}

/// The scope of every offence pass, in the order `run_hand_passes` runs
/// them: one per weapon hand (at most two), or the single skill pass.
pub fn pass_scopes(env: &Env) -> Vec<(crate::HandTag, CalcConfig, MinimalInput)> {
    let input = player_input(env);
    super::hand_pass::hand_scopes(
        &env.player.mod_db,
        &env.cfg,
        &env.hand_sources,
        &input,
        env.double_hits_when_dual_wielding,
    )
}

pub(crate) fn own_skill_use_rate(env: &Env) -> f64 {
    let use_rate = |cfg: &CalcConfig, input: &MinimalInput| {
        super::offence::resolve_use_rate(&env.player.mod_db, cfg, input)
    };
    if env.cfg.constants.poe_1_0_enemy_rules && env.hand_sources.len() == 2 {
        let scopes = pass_scopes(env);
        if let [(_, mh, mh_input), (_, oh, oh_input)] = scopes.as_slice()
            && let Some(cadence) = mh.hand_cadence.as_deref()
        {
            if let Some(rate) = cadence.shared_rate {
                return rate.uses;
            }
            return crate::CombineMode::HarmonicMean
                .combine(&[use_rate(mh, mh_input), use_rate(oh, oh_input)])
                .unwrap();
        }
    }
    if let Some((cfg, input)) = main_hand_scope(env) {
        use_rate(&cfg, &input)
    } else {
        use_rate(&env.cfg, &player_input(env))
    }
}

pub fn perform(env: &mut Env) -> Result<(), CalcError> {
    if env.performed {
        return Err(CalcError::AlreadyPerformed);
    }
    if env.player.level == 0 {
        return Err(CalcError::InvalidActorState(
            "player level must be greater than 0",
        ));
    }

    if !env.minion_counts_bridged {
        super::minion::bridge_count_multipliers(&env.player.mod_db, &mut env.cfg);
        env.minion_counts_bridged = true;
    }

    super::env_finalize::env_finalize(env); // M3 env-finalize stage (T0 is entirely no-op; blueprint §1 D1)
    super::skill_mechanics::curse_duration_state(&env.player.mod_db, &env.enemy.mod_db, &env.cfg)
        .apply(&mut env.cfg);
    // Cry's explicitly active buff is now available; select one boosted use
    // before damage, area and Strike-target queries consume the shared state.
    super::session::preparation::bridge_ancestral_boost(env);

    // Projectile speed → projectile damage conversion (vendor CalcOffence.lua:840-845: when the
    // `ProjectileSpeedAppliesToProjectileDamage` flag is active, each INC ProjectileSpeed mod is
    // copied as a Damage INC, with flags replaced wholesale by ModFlag.Projectile).
    // Must run after env_finalize (buff/flask sources already merged) and before aggregation.
    apply_projectile_speed_to_damage(env);

    super::channel::resolve_stages(&env.player.mod_db, &mut env.cfg);
    super::aftershock::prepare(&env.player.mod_db, &mut env.cfg);
    super::flameblast::configure(&env.player.mod_db, &mut env.cfg);

    // Resolve charge overrides/defaults before per-charge modifiers expand.
    // Charges have no inherent bonuses; disabled use retains only the minimum.
    env.cfg = super::survivability::charge_multipliers_panel_default(&env.player.mod_db, &env.cfg);

    // Barrage empowers the attack it grants repeats to. The configured
    // empowered state also covers skills with another source of empowerment.
    if env.player.mod_db.flag(&env.cfg, "Condition:Empowered")
        || (env.cfg.is_attack()
            && super::scaled_damage::barrage_repeats(&env.player.mod_db, &env.cfg) > 0.0)
    {
        env.cfg
            .set_pass_condition(super::PassCondition::Empowered, true);
    }
    let damage_with_shades = env
        .player
        .mod_db
        .flag(&env.cfg, "Condition:DamageWithShades");
    env.cfg
        .set_pass_condition(super::PassCondition::DamageWithShades, damage_with_shades);

    apply_resistance_scaled_defences(env);

    // Snapshot positive capped Chaos Resistance before the resource conversion matrix
    // so mods like Decree of Loyalty ("Convert 1% of maximum Life to twice as much Armour
    // per 1% Chaos Resistance above 0%") can read `CappedChaosResistance` during conversion.
    {
        let chaos =
            super::offence::resolve_resistance(&env.player.mod_db, &env.cfg, 0.0, "Chaos", false);
        env.cfg
            .stats
            .insert("CappedChaosResistance".into(), chaos.final_value.max(0.0));
    }

    // Five-way defensive resource conversion matrix (PoB2 CalcDefence.lua:1301-1390): the amount
    // converted from defence sources (Armour/Evasion/ES) to non-defence targets (Life/Mana) is
    // injected as ExtraLife/ExtraMana BASE before the minimal calculation (corresponds to
    // PoB2's `NewMod("Extra"..name, "BASE", …)` :1383, subject to the Life/Mana global factors).
    // The old dedicated ES→Mana channel (es_to_mana_rate) has been folded into this matrix (the
    // ES-side shrinking happens inside calc_defence); with no matrix mods present, the converted
    // amount is always 0 and this block is a no-op.
    {
        let keystones =
            crate::calc::keystones::DefenceKeystones::from_db(&env.player.mod_db, &env.cfg);
        let (resources, _, converted_totals) = super::defence::defence_resource_terms_and_totals(
            &env.player.mod_db,
            &env.cfg,
            &env.player.base,
            &keystones,
        );
        let extras = [
            ("ExtraLife", resources.extra_life),
            ("ExtraMana", resources.extra_mana),
            ("Ward", resources.extra_ward),
        ];
        for (name, value) in extras {
            if value > 0.0 {
                env.player.mod_db.add_list([crate::Modifier::number(
                    ModName::from(name),
                    ModType::Base,
                    value,
                )
                .with_source("defence resource conversion")]);
            }
        }
        env.player.mod_db.add_list(converted_totals);

        // Snapshot the defence output back into cfg.stats (vendor's calcs.defence runs before
        // offence, CalcPerform.lua:3298/:3361 — so offence and later stages' GetStat calls can
        // read the final defence values; PoBR's hand_pass runs before calc_defence, so the three
        // final defence values from the same calc_defence_resources call are backfilled early
        // here. The later calc_defence call recomputes from the original inputs:
        // Extra* outputs are only read by pools, so they cannot feed the matrix twice.
        // MaximumEnergyShield and EnergyShield
        // share the same value under two keys (CalcDefence.lua:1400-1401);
        // LowestOfArmourAndEvasion is at :1414.
        // Note: if a stat-self-referencing mod ever appears (e.g. PercentStat{EnergyShield}→ES
        // BASE), the snapshot value and calc_defence's final value would diverge — vendor is
        // likewise sensitive to GetStat timing, and this would need to be pinned against vendor's
        // exact per-stat calculation order.
        env.cfg.stats.insert("Armour".into(), resources.armour);
        env.cfg.stats.insert("Evasion".into(), resources.evasion);
        env.cfg
            .stats
            .insert("EnergyShield".into(), resources.energy_shield);
        env.cfg
            .stats
            .insert("MaximumEnergyShield".into(), resources.energy_shield);
        env.cfg.stats.insert(
            "LowestOfArmourAndEvasion".into(),
            resources.armour.min(resources.evasion),
        );
        // "1% increased Damage per 1% Chance to Block": the chances to
        // Block, as the defences give them.
        let block = super::defence_panels::calc_block(&env.player.mod_db, &env.cfg);
        for (name, value) in [
            ("BlockChance", block.block_chance),
            ("SpellBlockChance", block.spell_block_chance),
        ] {
            env.cfg.stats.insert(name.into(), value);
            env.cfg.multipliers.insert(name.into(), value);
        }
        // Refresh the initial actor snapshots after buffs and defence conversion.
        let (life_pool, mana_pool) = super::session::preparation::life_mana_pools(env);
        env.cfg.stats.insert("Life".into(), life_pool);
        env.cfg.stats.insert("Mana".into(), mana_pool);
        // Multiplier and GetStat consumers must read the same post-conversion pools.
        env.cfg.multipliers.insert("Mana".into(), mana_pool);
        env.cfg.multipliers.insert("Life".into(), life_pool);
        // Refresh Spirit after Life/Mana so PerStat(Life/Mana -> Spirit) propagates.
        let spirit_pool = super::calc_spirit_pool(&env.player.mod_db, &env.cfg);
        env.cfg.stats.insert("Spirit".into(), spirit_pool);
        env.cfg.multipliers.insert("Spirit".into(), spirit_pool);
        // "per N current Life / unreserved Mana": the pools less what is
        // reserved. Current Life is not something a build states, so the
        // character is taken to be at full unreserved Life.
        let (life_res, mana_res) =
            pool_reservations(&env.player.mod_db, &env.cfg, life_pool, mana_pool);
        for (name, value) in [
            ("LifeUnreserved", life_res.unreserved),
            ("ManaUnreserved", mana_res.unreserved),
            ("LifeReserved", life_res.reserved),
            ("ManaReserved", mana_res.reserved),
        ] {
            env.cfg.stats.insert(name.into(), value);
            env.cfg.multipliers.insert(name.into(), value);
        }
        // What the skill costs in Life, now that buffs can add to it and the
        // Mana pool they read is final: existing per-use LifeCost consumers
        // include "per N Life cost" damage modifiers.
        let life_cost = super::skill_mechanics::skill_costs(&env.player.mod_db, &env.cfg).life;
        if life_cost > 0.0 || env.cfg.stats.contains_key("LifeCost") {
            env.cfg.stats.insert("LifeCost".into(), life_cost);
            env.cfg.multipliers.insert("LifeCost".into(), life_cost);
        }
        let db = &env.player.mod_db;
        let cfg = &env.cfg;
        let spell_pays_life = cfg.is_spell()
            && !cfg.skill_types_intersect(SkillTypes::ATTACK | SkillTypes::TRIGGERED)
            && !cfg
                .skill_type_table
                .from_name("InbuiltTrigger")
                .is_some_and(|kind| cfg.skill_types_intersect(kind))
            && !db.flag(cfg, "SkillIsTriggered")
            && !db.flag(cfg, super::trigger::EVENT_RATE_UNMODELLED)
            && super::skill_mechanics::pays_life(db, cfg, life_cost);
        env.cfg
            .set_pass_condition(super::PassCondition::SpellPaysLife, spell_pays_life);
    }

    super::env_finalize::resolve_unholy_might_magnitude(env);
    // Refresh after env_finalize, charges, and resource snapshots so flask,
    // aura, buff, and conditional CullPercent INC sources (and direct perform)
    // reach IncreasedCullingStrikeThreshold consumers before offence runs.
    super::session::preparation::bridge_culling_strike_threshold(env);

    // Growing Peril counts full positive points after the player's resistance
    // cap. Use the same resistance as the defence panel, before skill damage.
    let chaos =
        super::offence::resolve_resistance(&env.player.mod_db, &env.cfg, 0.0, "Chaos", false);
    env.cfg
        .stats
        .insert("CappedChaosResistance".into(), chaos.final_value.max(0.0));

    // Exposure, after the buffs and debuffs that apply it and the defences
    // some of it scales with: every `<El>Exposure` on the enemy comes down to
    // the strongest, folded into its resistance. The sole reduction point:
    // `CalculationSession::apply_enemy_exposure` only injects (reducing
    // twice would lower the resistance twice).
    let exposed = super::setup_env::reduce_enemy_exposure(
        &mut env.enemy.mod_db,
        &env.player.mod_db,
        &env.cfg,
    );
    env.cfg
        .set_pass_condition(super::PassCondition::EnemyHasExposure, exposed);
    super::setup_env::scale_enemy_daze(&mut env.enemy.mod_db, &env.player.mod_db, &env.cfg);
    super::setup_env::apply_enemy_incision(&mut env.enemy.mod_db, &env.player.mod_db, &env.cfg);

    // Doryani's Prototype sets the enemy's resistance to the player's final
    // resistance, after buffs, charges and resource-dependent modifiers. An
    // override replaces the enemy's own resistance, including curses/exposure;
    // the shared enemy DB also makes this apply to minions and damage over time.
    // Retain the existing priority of explicit enemy resistance overrides and
    // the enemy's own maximum-resistance clamp in enemy_own_resist.
    if env
        .player
        .mod_db
        .flag(&env.cfg, "EnemyLightningResistEqualToYours")
        && env
            .enemy
            .mod_db
            .override_(&env.cfg, "LightningResist")
            .is_none()
    {
        let resistance = super::offence::resolve_resistance(
            &env.player.mod_db,
            &env.cfg,
            env.player.base.lightning_resistance,
            "Lightning",
            true,
        );
        let source = env
            .player
            .mod_db
            .flag_source(&env.cfg, "EnemyLightningResistEqualToYours")
            .cloned()
            .unwrap_or_else(|| {
                ModifierSource::new(SourceId::new(
                    SourceKind::Derived,
                    "EnemyLightningResistEqualToYours",
                ))
            })
            .with_stat("LightningResist")
            .with_mod_type(ModType::Override);
        env.enemy.mod_db.add_mod(
            Modifier::number("LightningResist", ModType::Override, resistance.final_value)
                .with_source("Enemies in your Presence have Lightning Resistance equal to yours")
                .with_origin(source),
        );
    }

    // Warcry uptime machinery (backlog #9, vendor CalcOffence.lua:3203-3256): injects the
    // uptime-scaled warcry offensive effect (Infernal's `DamageGainAsFire`) into the player db
    // **before** hand pass — vendor likewise writes into skillModList before the damage section,
    // so both hits and their derived DoT (ignite) get this bonus. The main skill's Speed uses the
    // same use cadence as the offence passes. Gain-as does not feed back into speed.
    super::warcry::apply_warcry_uptime(env);

    super::skill_mechanics::snapshot_remaining_chains(
        &env.player.mod_db,
        &env.enemy.mod_db,
        &mut env.cfg,
    );
    super::utility::snapshot_flask_charges_consumed(env);
    snapshot_crossbow_bolts_reloaded(env);
    let impale_limit = super::effect_views::impale_limit(&env.player.mod_db, &env.cfg);
    let impales = super::effect_views::configured_impales(env, impale_limit);
    env.cfg.multipliers.insert(
        super::PassMultiplier::ImpalesOnTarget.as_str().into(),
        impales,
    );
    let pillar_limit =
        env.player
            .mod_db
            .sum_by_name(ModType::Base, &env.cfg, &["EarthshatterPillarLimit"]);
    if pillar_limit.is_finite() && pillar_limit > 0.0 {
        let count = env
            .cfg
            .multiplier_if_set("ConfiguredEarthshatterPillars")
            .filter(|value| value.is_finite() && value.fract() == 0.0)
            .unwrap_or(0.0)
            .clamp(0.0, pillar_limit.floor());
        env.cfg.multipliers.insert(
            super::PassMultiplier::EarthshatterPillars.as_str().into(),
            count,
        );
    }

    apply_facebreaker_unarmed_damage(env);
    super::utility::apply_lethal_draw_bow_damage(env);
    let input = player_input(env);
    super::flameblast::configure_burgeon(&env.player.mod_db, &mut env.cfg, &input);
    apply_unleash_seal_dps(env, &input);
    // The hand-pass entry point. When `hand_sources` is empty (non-attack skill / old entry
    // point), `run_hand_passes` passes straight through to `calculate_minimal_vs_enemy`, behavior
    // unchanged bit-for-bit; once the orchestration layer assembles a HandSource, it goes through
    // the per-hand pipeline + combineStat merge.
    let calculate_hit = |env: &Env| {
        super::hand_pass::run_hand_passes(
            &env.player.mod_db,
            &env.enemy.mod_db,
            &env.cfg,
            &env.hand_sources,
            &input,
            env.double_hits_when_dual_wielding,
        )
    };
    let mut hand_pass = calculate_hit(env);
    // Effigy's own Poison eligibility needs the resolved hit, but its
    // target count changes DPS (including ailment application count), not
    // hit damage. Only that skill can require a second, pure hit query;
    // no buffs or environment-finalization stages are run twice.
    if super::dark_effigy::apply(env, &hand_pass.combined) {
        hand_pass = calculate_hit(env);
    }
    let output = hand_pass.combined;
    // The ailment Stored-family fallback source when there's no hand pass (spell / old-entry-point
    // single "Skill" pass) — crit_pass produces Stored for spells too (vendor spells also go
    // through `:4047-4057` to land the values), but `OutputTable::from` doesn't flatten that
    // family and main_hand=None, so it's captured here and passed to fill_ailments.
    let ailment_fallback_ranges = output.stored_ranges.clone();
    env.player.output = OutputTable::from(&output);
    super::utility::calculate(env);
    super::charge_generation::calculate(env);
    super::resource_generation::calculate(env);
    super::combo::calculate(env);
    super::player_debuffs::calculate_views(env);
    super::totem::calculate(env);
    env.player.output.crit_hit_avg = output.stored_crit_avg.iter().map(|(_, avg)| avg).sum();
    env.player.output.main_hand = hand_pass.main_hand;
    env.player.output.off_hand = hand_pass.off_hand;
    env.player.output.strength = env.cfg.stat("Strength");
    env.player.output.dexterity = env.cfg.stat("Dexterity");
    env.player.output.intelligence = env.cfg.stat("Intelligence");
    env.player.output.rage = env.cfg.stat("Rage");
    // Backfill the curse panel (buff_pass produces this during env_finalize stage 4, before the
    // whole-table overwrite above, relayed via Env::curse_pass_output; None = buff_pass didn't
    // run, keeps the Default 0).
    if let Some(curse) = &env.curse_pass_output {
        env.player.output.enemy_curse_limit = curse.enemy_curse_limit;
        env.player.output.curse_slots = curse.curse_slots.clone();
    }
    env.player.breakdown = BreakdownTable::from_steps(output.breakdown);
    let enemy_accuracy =
        super::setup_env::enemy_accuracy_for_player(&env.enemy, &env.player.mod_db, &env.cfg);
    calc_defence(&mut env.player, &env.cfg, enemy_accuracy);
    super::armour_break::player_armour_break(env);

    // Minions (Lane4): each minion is an independent Actor, reusing the player's same
    // offence/defence pipeline. This block is a no-op with no minions. Positioned **before**
    // fill_mechanics (vendor precedent: CalcPerform.lua:3323-3370's calcMinionLifePool computes
    // minion life before calcs.defence(env.player)) — companion total life
    // (inject_companion_life) must be written into the player ModDb before the EHP/max-hit pool
    // setup.
    perform_minions(env);
    inject_companion_life(env);

    fill_mechanics(env);
    // Crossbow reload conversion: runs right after fill_mechanics — vendor's order is server-tick
    // cap first (inside calc_skill_use_time), then reload (CalcOffence.lua:2864-2867); downstream,
    // fill_ailments' stacking rate estimate / fill_skill_dot_stage's DPS base consume the
    // post-conversion value.
    fill_crossbow_reload(env);
    // A spell in an Energy meta gem happens as often as the gem triggers it;
    // the stages below read the rate.
    super::energy::apply_energy_trigger(env);
    // Ailments: chance + crit weighting + magnitude + effMult. Damaging ailments (bleed/ignite/poison)
    // go through the Stored-family per-pass pipeline; non-damaging ailments (chill/shock/poise) use
    // the component approximation. Kept as its own block to avoid conflicting with the immutable
    // borrow of player.mod_db inside fill_mechanics.
    fill_ailments(env, &ailment_fallback_ranges);
    let stun_damage = if output.mitigated_avg.is_empty() {
        &output.stored_combined_avg
    } else {
        &output.mitigated_avg
    };
    let mut stun = super::ailment::heavy_stun_terms(env, stun_damage);
    stun.enabled &= !no_trigger_events(env);
    env.player.output.heavy_stun_buildup_avg = stun.value();
    env.heavy_stun_terms = Some(stun);
    let mut freeze = super::ailment::freeze_buildup_terms(
        env,
        stun_damage,
        env.player.output.freeze_buildup_pct,
    );
    freeze.enabled &= !no_trigger_events(env);
    env.player.output.freeze_buildup_avg = freeze.value();
    env.freeze_buildup_terms = Some(freeze);
    let mut pin = super::ailment::pin_terms(env, stun_damage, &output.crit_avg);
    pin.enabled &= !no_trigger_events(env);
    env.player.output.pin_buildup_avg = pin.value();
    env.pin_terms = Some(pin);
    // Skill DoT + combined-DPS family: runs after fill_ailments — TotalDotDPS only reads the
    // current bleed/poison/ignite values, including an explicitly established charm Ignite.
    super::beira_ground::calculate(env);
    fill_skill_dot_stage(env);
    fill_damage_views(env);
    fill_resource_cost_rates(env);
    super::sidebar::fill_sidebar(env);
    super::effect_views::fill(
        env,
        stun_damage,
        &output.crit_avg,
        &output.stored_combined_avg,
    );
    // Report the duration when the hit builds Freeze or applies it directly
    // with an Opening Blow. GameConstants.FreezeDuration supplies the base.
    if (freeze.value() > 0.0 || env.player.output.effect_terms.opening_blow_freeze_chance > 0.0)
        && let Some(terms) = super::ailment::non_damaging_ailment_terms(
            AilmentType::Freeze,
            &env.player.mod_db,
            &env.enemy.mod_db,
            &env.cfg,
            super::ailment::ailment_crit_share(
                &env.player.mod_db,
                &env.cfg,
                env.player.output.crit_chance,
            ),
        )
    {
        env.player.output.freeze_duration = terms.duration();
        env.non_damaging_terms.push((AilmentType::Freeze, terms));
    }
    super::remnant_pickup::calculate(env);
    env.player.output.channel_time_to_trigger =
        super::energy::channel_time_to_trigger(&env.player.mod_db, &env.cfg);

    super::recovery::fill_recovery(env, &output.stored_hit_avg, &output.stored_crit_avg);
    super::combat_effects::calculate(env);

    env.performed = true;
    Ok(())
}

/// Facebreaker (`UseFacebreakerItemDamage`): replaces the unarmed base damage
/// with the gloves' flat damage plus per-Boss's-Face-Broken scaling.
fn apply_facebreaker_unarmed_damage(env: &mut Env) {
    if !env.cfg.is_attack()
        || !env.cfg.flags.intersects(ModFlags::UNARMED)
        || !env.player.mod_db.flag(&env.cfg, "UseFacebreakerItemDamage")
    {
        return;
    }
    let db = &env.player.mod_db;
    let cfg = &env.cfg;
    let phys_min = db.sum_by_name(ModType::Base, cfg, &["FacebreakerPhysicalMin"]);
    let phys_max = db.sum_by_name(ModType::Base, cfg, &["FacebreakerPhysicalMax"]);
    let mut extras = Vec::new();
    for (prefix, min_name, max_name) in [
        ("Fire", "FacebreakerFireMin", "FacebreakerFireMax"),
        ("Cold", "FacebreakerColdMin", "FacebreakerColdMax"),
        (
            "Lightning",
            "FacebreakerLightningMin",
            "FacebreakerLightningMax",
        ),
        ("Chaos", "FacebreakerChaosMin", "FacebreakerChaosMax"),
    ] {
        let min = db.sum_by_name(ModType::Base, cfg, &[min_name]);
        let max = db.sum_by_name(ModType::Base, cfg, &[max_name]);
        if min > 0.0 || max > 0.0 {
            let flags = ModFlags::ATTACK | ModFlags::UNARMED;
            extras.push(
                Modifier::number(format!("{prefix}DamageMin"), ModType::Base, min)
                    .with_flags(flags)
                    .with_source("Facebreaker"),
            );
            extras.push(
                Modifier::number(format!("{prefix}DamageMax"), ModType::Base, max)
                    .with_flags(flags)
                    .with_source("Facebreaker"),
            );
        }
    }
    if phys_min > 0.0 || phys_max > 0.0 || !extras.is_empty() {
        for hand in &mut env.hand_sources {
            if hand.weapon.flags.intersects(ModFlags::UNARMED) {
                hand.weapon.hit_min = phys_min;
                hand.weapon.hit_max = phys_max;
            }
        }
        if env.hand_sources.is_empty() {
            env.player.base.hit_min = phys_min;
            env.player.base.hit_max = phys_max;
        }
    }
    if !extras.is_empty() {
        env.player.mod_db.add_list(extras);
    }
}

/// Skin of the Loyal's defence increases use the total resistance before its
/// maximum and minimum caps. Resolve after buffs and charges, before the
/// defence conversion matrix applies increases to its destination resources.
fn apply_resistance_scaled_defences(env: &mut Env) {
    for (flag, target, element, base) in [
        (
            "ArmourIncreasedByUncappedFireRes",
            "Armour",
            "Fire",
            env.player.base.fire_resistance,
        ),
        (
            "EnergyShieldIncreasedByUncappedColdRes",
            "EnergyShield",
            "Cold",
            env.player.base.cold_resistance,
        ),
        (
            "EvasionRatingIncreasedByUncappedLightningRes",
            "Evasion",
            "Lightning",
            env.player.base.lightning_resistance,
        ),
        (
            "AilmentThresholdIncreasedByUncappedChaosRes",
            "AilmentThreshold",
            "Chaos",
            0.0,
        ),
    ] {
        if !env.player.mod_db.flag(&env.cfg, flag) {
            continue;
        }
        // Resource-dependent resistance uses the post-buff pools. Conversion
        // has not run yet; feeding converted resources back would create a cycle.
        let mut cfg = env.cfg.clone();
        let (life, mana) = super::session::preparation::life_mana_pools(env);
        for (name, value) in [("Life", life), ("Mana", mana)] {
            cfg.stats.insert(name.into(), value);
            cfg.multipliers.insert(name.into(), value);
        }
        let resistance = super::offence::resolve_resistance(
            &env.player.mod_db,
            &cfg,
            base,
            element,
            element != "Chaos",
        );
        let origin = env
            .player
            .mod_db
            .flag_source(&env.cfg, flag)
            .cloned()
            .unwrap_or_else(|| ModifierSource::new(SourceId::new(SourceKind::Derived, flag)))
            .with_stat(target)
            .with_mod_type(ModType::Inc);
        env.player.mod_db.add_mod(
            Modifier::number(target, ModType::Inc, resistance.total)
                .with_source(flag)
                .with_origin(origin),
        );
    }
}

/// (#12 companion allies layer) Writes the companion total life into the db (vendor
/// CalcPerform.lua:3364-3370): when the player has `TakenFromCompanionBeforeYou` (the Loyalty
/// support's `companion_takes_%_damage_before_you_from_support` buff payload) and no
/// `TotalCompanionLife` Override (config override channel), sums the life of every **damageable
/// companion** minion (Companion membership and damageability come from the summoning
/// skill's types) and writes it into the player's `TotalCompanionLife` BASE. Consumer =
/// `pool_setup::build_pool_state`'s companion pre-deduction layer (shared by EHP's reduce_pools
/// and max-hit's extend_total_hit_pool).
fn inject_companion_life(env: &mut Env) {
    let taken_name = ["TakenFromCompanionBeforeYou"];
    if env
        .player
        .mod_db
        .sum_by_name(ModType::Base, &env.cfg, &taken_name)
        == 0.0
    {
        return;
    }
    if env
        .player
        .mod_db
        .override_(&env.cfg, "TotalCompanionLife")
        .is_some()
    {
        return;
    }
    let total: f64 = env
        .minions
        .iter()
        .filter(|m| m.is_companion && !m.is_undamageable)
        .map(|m| m.output.life)
        .sum();
    env.player.mod_db.add_mod(
        crate::Modifier::number("TotalCompanionLife", ModType::Base, total).with_origin(
            ModifierSource::new(SourceId::new(
                SourceKind::GameConstant,
                "companion.total_life",
            )),
        ),
    );
}

/// A minion keeps the resolved player count snapshot and uses its own skill.
/// The count is already bridged: reading its source modifiers again would add
/// the created population twice and discard the independent Presence override.
pub fn minion_cfg(env: &Env, minion: &super::Actor) -> CalcConfig {
    let mut cfg = env.cfg.clone();
    cfg.set_pass_condition(super::PassCondition::SpellPaysLife, false);
    cfg.conditions
        .remove(super::PassCondition::Empowered.as_str());
    cfg.conditions
        .remove(super::PassCondition::DamageWithShades.as_str());
    // The shared resistance pass reads the actor's inherent maximum.
    // A minion uses the monster default (75%), independent of the player.
    // This is the one place a configuration's shared constants are edited, so only
    // a minion pays for its own copy.
    let monster_maximum = cfg.constants.monster().base_maximum_all_resistances_pct;
    std::sync::Arc::make_mut(&mut cfg.constants)
        .game_constants
        .character
        .base_maximum_all_resistances_pct = monster_maximum;
    if let Some(skill) = minion
        .minion
        .as_ref()
        .map(|identity| &identity.skill)
        .filter(|skill| skill.is_known())
    {
        cfg = cfg
            .with_flags(skill.flags())
            .with_keyword_flags(crate::calc::skill_flags::skill_keyword_flags(
                skill.type_bits(),
                &env.cfg.skill_type_table,
            ))
            .with_skill_types(skill.type_bits())
            .with_skill_name(None)
            .with_damage_keywords(Vec::new());
        if skill.command {
            cfg = cfg.with_condition(crate::calc::constants::COMMAND_SKILL, true);
        }
        if skill.skip_slam_aftershocks {
            cfg.skip_slam_aftershocks = true;
        }
    }
    if let Some(m) = minion.minion.as_deref()
        && m.has_own_attributes
    {
        // Clear player weapon/grip/armour conditions and attributes so Squire uses its own equipment.
        for cond in [
            "DualWielding",
            "UsingShield",
            "UsingFocus",
            "UsingOneHandedWeapon",
            "UsingTwoHandedWeapon",
            "UsingMartialWeapon",
            "UsingMeleeWeapon",
            "UsingOneHandedMelee",
            "UsingTwoHandedMelee",
            "UsingQuarterstaff",
            "UsingFishing",
            "OffHandIsEmpty",
            "UsingMace",
            "UsingSword",
            "UsingAxe",
            "UsingDagger",
            "UsingClaw",
            "UsingStaff",
            "UsingSpear",
            "UsingFlail",
            "UsingBow",
            "UsingCrossbow",
            "UsingWand",
            "UsingSceptre",
            "UsingTalisman",
            "UsingUnarmed",
            "NormalBodyArmourEquipped",
            "AllEquippedArmourGrantEnergyShield",
            "AllEquippedArmourGrantEvasion",
        ] {
            cfg.conditions.remove(cond);
        }
        if m.is_dual_wielding {
            cfg.conditions.insert("DualWielding".into(), true);
        }
        if m.using_shield {
            cfg.conditions.insert("UsingShield".into(), true);
        }
        for cond in &m.weapon_type_conditions {
            cfg.conditions.insert(cond.clone(), true);
        }
        for attr in ["Strength", "Dexterity", "Intelligence"] {
            let snapshot = format!("{}.{attr}", crate::ActorRef::Player.key());
            cfg.actor_multipliers
                .entry(snapshot)
                .or_insert_with(|| env.cfg.stats.get(attr).copied().unwrap_or(0.0));
            cfg.stats.insert(attr.into(), 0.0);
            cfg.multipliers.insert(attr.into(), 0.0);
        }
    }
    derive_minion_state(env, &minion.mod_db, &mut cfg);
    cfg
}

/// The states of an actor that a minion's own configuration states ("Are
/// your Minions always on Full Life?", "Minion is Leeching Energy Shield?",
/// "Minion Rage:"), besides its buffs and charges. The character's value of
/// them is the character's, never its minions'.
const MINION_STATED_CONDITIONS: &[&str] = &[
    "FullLife",
    "FullEnergyShield",
    "Leeching",
    "LeechingEnergyShield",
    "CanGainRage",
    "HaveMaximumRage",
    // The character's Archon buff, which its minions do not share.
    crate::calc::archon::CONDITION,
];

/// The multipliers of an actor's own Rage and buffs that a minion holds for
/// itself, besides its charge counts.
const MINION_OWN_MULTIPLIERS: &[&str] = &[
    "TotalCharges",
    "RemovableTotalCharges",
    "Rage",
    "RageStack",
    "UnholyMightMagnitude",
];

/// The calculation context's state that belongs to a minion itself: the
/// buffs it has, its charges, its Rage, standing on Consecrated Ground and
/// the conditions its own configuration states. Every actor holds its own;
/// the character having Onslaught, Power Charges or Full Life says nothing
/// about its minions. Each is rebuilt from the minion's own modifiers:
///
/// - a condition holds when the minion has the `Condition:<name>` flag (the
///   minion's configuration gives it these flags);
/// - the minion is in combat whenever the calculation is, which is what its
///   configured buffs, charges and Rage are stated for;
/// - its charges and Rage come from the character's own charge and Rage
///   rules, applied to the minion's modifiers.
///
/// Derived from the modifiers alone, so the detail views that rebuild the
/// context see the same state the calculation did.
fn derive_minion_state(env: &Env, db: &ModDb, cfg: &mut CalcConfig) {
    let buff_triggers = env.buff_definitions.iter().flat_map(|def| {
        let flag = def.trigger_flag.as_str();
        [flag, flag.strip_prefix("Condition:").unwrap_or(flag)]
    });
    let charge_uses = super::survivability::CHARGE_MULTIPLIER_INPUTS
        .iter()
        .map(|&(_, _, use_condition)| use_condition);
    for name in MINION_STATED_CONDITIONS
        .iter()
        .copied()
        .chain(buff_triggers)
        .chain(charge_uses)
        .chain(["OnConsecratedGround"])
    {
        cfg.conditions.remove(name);
    }
    let charge_counts = super::survivability::CHARGE_MULTIPLIER_INPUTS
        .iter()
        .flat_map(|&(kind, _, _)| {
            let key = kind.multiplier_key();
            [key.to_string(), format!("Removable{key}")]
        });
    let own_multipliers = charge_counts.chain(MINION_OWN_MULTIPLIERS.iter().map(|n| n.to_string()));
    for name in own_multipliers {
        // "… per Power Charge you have" on a minion still counts the
        // character's: keep the character's value as its actor snapshot,
        // including zero, so a missing count never falls back to the minion's.
        let snapshot = format!("{}.{name}", crate::ActorRef::Player.key());
        cfg.actor_multipliers
            .entry(snapshot)
            .or_insert_with(|| env.cfg.multipliers.get(&name).copied().unwrap_or(0.0));
        cfg.multipliers.remove(&name);
    }
    cfg.stats.remove("Rage");

    cfg.conditions.insert("Combat".into(), cfg.mode_combat);
    // A state of the minion itself, not one stated for a kind of hit ("on
    // Hit"): evaluated without the skill's flags, as the buff expansion
    // reads the character's.
    let mut character_cfg = cfg.clone();
    character_cfg.flags = ModFlags::NONE;
    character_cfg.keyword_flags = KeywordFlags::NONE;
    character_cfg.skill_types = pobr_data::skill::SkillTypes::NONE;
    let stated: std::collections::BTreeSet<&str> = db
        .iter_mods()
        .filter(|m| m.mod_type == ModType::Flag)
        .filter_map(|m| m.name.as_str().strip_prefix("Condition:"))
        .collect();
    for var in stated {
        if db.flag(&character_cfg, &format!("Condition:{var}")) {
            cfg.conditions.insert(var.to_string(), true);
        }
    }
    // A named buff belongs to its recipient. Ally grants install their own
    // magnitude.
    let magnitude = db.get_multiplier("UnholyMightMagnitude", cfg);
    cfg.multipliers
        .insert("UnholyMightMagnitude".into(), magnitude);
    // Standing on ground is per actor: only the minion's explicit Condition
    // flag places it there.
    let on_ground = super::consecrated_ground::is_active(db, cfg);
    cfg.conditions
        .insert("OnConsecratedGround".into(), on_ground);
    // Without a stated use, an actor holds its minimum charges.
    *cfg = super::survivability::charge_multipliers_panel_default(db, cfg);
    if let Some(rage) = super::rage::rage_state(db, cfg) {
        rage.write(cfg);
    }
}

/// "Your Minions are Gigantic" (`minions_are_gigantic`, the minion's
/// `is_gigantic`): "Gigantic Minions have 20% more Maximum Life, 20% more
/// Damage and 20% increased size". The snapshot's game data gives no
/// magnitude for it (`is_gigantic_magnitude` has no value).
fn apply_gigantic(minion: &mut super::Actor, cfg: &CalcConfig) {
    if !minion.mod_db.flag(cfg, super::minion::GIGANTIC) {
        return;
    }
    let origin = || {
        ModifierSource::new(SourceId::new(SourceKind::GameConstant, "minion.gigantic"))
            .with_raw_text("Gigantic")
    };
    minion.mod_db.add_list([
        Modifier::number("MaximumLife", ModType::More, 20.0).with_origin(origin()),
        Modifier::number("Damage", ModType::More, 20.0).with_origin(origin()),
    ]);
}

/// Main-hand weapon damage shared with a minion's attacks. Companion grants
/// use the parent's multiplier; Presence auras carry their own recipient-local
/// share so they cannot make companion-only grants apply to other allies.
fn apply_main_hand_share(minion: &mut super::Actor, cfg: &CalcConfig, env: &Env) {
    if !cfg.flags.intersects(ModFlags::ATTACK) || minion.mod_db.flag(cfg, "HiddenMonster") {
        return;
    }
    let gains_companion_share = minion.mod_db.flag(cfg, "GainMainHandDmgFromParent");
    let companion_share = if gains_companion_share {
        env.player
            .mod_db
            .get_multiplier("MainHandDamageToAllies", &env.cfg)
    } else {
        0.0
    };
    // The ExtraAura pass already handles blocked ally auras and recipient
    // effect scaling. An explicit absence from Presence excludes this grant.
    let in_presence = !env
        .cfg
        .multiplier_if_set("MinionPresenceCount")
        .is_some_and(|n| n <= 0.0)
        && (!minion.is_companion || env.cfg.conditions.get("CompanionInPresence") != Some(&false));
    let aura_share = if in_presence {
        minion
            .mod_db
            .sum_by_name(ModType::Base, cfg, &["MainHandDamageToAllies"])
    } else {
        0.0
    };
    let share = companion_share + aura_share;
    if share <= 0.0 {
        return;
    }
    // The aggregate queries above preserve multiplier precedence and source
    // read tracking. Keep their evaluated contributions separate for details,
    // including their original rule, parent source and raw game text.
    let base_sources = |db: &ModDb, scope: &CalcConfig, name: &str| {
        db.evaluate_by_name(scope, name)
            .into_iter()
            .filter(|row| row.active && row.modifier.mod_type == ModType::Base)
            .filter_map(|row| Some((row.modifier.clone(), row.value?)))
            .collect::<Vec<_>>()
    };
    let mut sources = Vec::new();
    if gains_companion_share {
        let name = "Multiplier:MainHandDamageToAllies";
        let overridden = env
            .player
            .mod_db
            .evaluate_by_name(&env.cfg, name)
            .into_iter()
            .rev()
            .filter(|row| row.active && row.modifier.mod_type == ModType::Override)
            .find_map(|row| {
                Some((
                    row.modifier.clone(),
                    row.modifier.effective_number(&env.cfg)?,
                ))
            });
        if let Some(source) = overridden {
            sources.push(source);
        } else {
            sources.extend(base_sources(&env.player.mod_db, &env.cfg, name));
            let configured = env.cfg.multiplier("MainHandDamageToAllies");
            if configured != 0.0 {
                sources.push((
                    Modifier::number(name, ModType::Base, configured).with_origin(
                        ModifierSource::new(SourceId::new(
                            SourceKind::Config,
                            "MainHandDamageToAllies",
                        )),
                    ),
                    configured,
                ));
            }
        }
    }
    if in_presence {
        sources.extend(base_sources(&minion.mod_db, cfg, "MainHandDamageToAllies"));
    }
    for (source, percent) in sources {
        if percent == 0.0 {
            continue;
        }
        for &(kind, min, max) in &env.main_hand_weapon_damage {
            for (bound, damage) in [("Min", min), ("Max", max)] {
                let mut added = source.clone();
                added.name = format!("{kind:?}Damage{bound}").into();
                added.mod_type = ModType::Base;
                added.value = ModValue::Number(damage * percent / 100.0);
                // Eligibility and scaling were evaluated in the source's
                // actor scope. Do not reapply them to the recipient's flat
                // damage; the ExtraAura pass already scaled aura effect.
                added.flags = ModFlags::NONE;
                added.keyword_flags = KeywordFlags::NONE;
                added.tags.clear();
                if let Some(origin) = &mut added.origin {
                    origin.stat_id = Some(added.name.clone());
                    origin.mod_type = Some(ModType::Base);
                }
                minion.mod_db.add_mod(added);
            }
        }
    }
}

/// "Allies in your Presence have …" (`ExtraAura`, an aura of the
/// character's that affects only its allies): each minion has the aura's
/// modifiers, scaled by the increased and more effect of buffs and auras on
/// the minion itself. Not for a hidden monster, nor when the character's
/// auras cannot affect allies.
fn apply_extra_auras(
    minion: &mut super::Actor,
    cfg: &mut CalcConfig,
    env: &Env,
    in_presence: bool,
) {
    if minion.mod_db.flag(cfg, "HiddenMonster") {
        return;
    }
    let mut auras = extra_aura_mods(env);
    if in_presence && env.cfg.mode_buffs && super::buff_pass::can_share_auras(env) {
        use super::buff_pass::PresenceRegeneration;
        auras.extend(PresenceRegeneration::MaximumLife.grants(env));
        auras.extend(PresenceRegeneration::BaseLifeRegen.grants(env));
        auras.extend(super::buff_pass::rally_weapon_damage_grants(env));
    }
    // A Companion-tagged MinionModifier can grant an ExtraAura only to
    // that summoning skill's recipients. Keep it nested until this pass so
    // it obeys the same ally block and recipient effect scaling as the
    // character's other Presence auras. Explicit zero excludes all minions;
    // explicit CompanionInPresence=false excludes this companion grant.
    // An absent condition keeps the existing in-Presence default, and a
    // positive count does not assign individual actors a position.
    if !env
        .player
        .mod_db
        .flag(&env.cfg, "SelfAurasCannotAffectAllies")
        && !env
            .cfg
            .multiplier_if_set("MinionPresenceCount")
            .is_some_and(|n| n <= 0.0)
        && env.cfg.conditions.get("CompanionInPresence") != Some(&false)
    {
        auras.extend(extra_aura_payloads(&minion.mod_db, cfg));
    }
    if auras.is_empty() {
        return;
    }
    let is_unholy_might_grant = |m: &Modifier| {
        m.name.as_str() == "Condition:UnholyMight"
            && m.mod_type == ModType::Flag
            && m.value.as_bool() == Some(true)
            && m.matches(&env.cfg)
    };
    let unholy_might_grant = auras.iter().find(|m| is_unholy_might_grant(m)).cloned();
    // A zero Presence count explicitly excludes all minions from the grant.
    // Its flag would otherwise give the minion the buff through its own
    // misc-buff pass.
    let excluded_by_presence = env
        .cfg
        .multiplier_if_set("MinionPresenceCount")
        .is_some_and(|n| n <= 0.0);
    if excluded_by_presence {
        auras.retain(|m| !is_unholy_might_grant(m));
    }
    let names = ["BuffEffectOnSelf", "AuraEffectOnSelf"];
    let scale = (1.0 + minion.mod_db.sum_by_name(ModType::Inc, &*cfg, &names) / 100.0)
        * minion.mod_db.more_by_name(&*cfg, &names);
    for aura in auras {
        minion
            .mod_db
            .scale_add_mod(aura, scale, &env.high_precision);
    }
    // Necromantic Conduit's ally flag arrives after the player's misc-buff
    // pass. Expand only this named grant, with the caster's magnitude and the
    // recipient's buff effect. A zero Presence count explicitly excludes all
    // minions; a positive count does not assign positions to individual actors.
    if let Some(grant) = unholy_might_grant
        && cfg.mode_combat
        && !excluded_by_presence
    {
        expand_ally_unholy_might(minion, cfg, env, &grant);
    }
}

fn expand_ally_unholy_might(
    minion: &mut super::Actor,
    cfg: &mut CalcConfig,
    env: &Env,
    grant: &Modifier,
) {
    let Some(expander) = env.buff_expander.as_deref() else {
        return;
    };
    let Some(definition) = env
        .buff_definitions
        .iter()
        .find(|def| def.id == "UnholyMight")
    else {
        return;
    };
    if minion.mod_db.iter_mods().any(|m| {
        m.origin.as_ref().is_some_and(|o| {
            o.source_id.kind == SourceKind::Buff && o.source_id.id == "buff.UnholyMight"
        })
    }) {
        return;
    }
    let mut expansion =
        expander.expand_single_buff(&minion.mod_db, Some(&env.enemy.mod_db), cfg, definition);
    for modifier in &mut expansion.mods {
        if let (Some(origin), Some(source)) = (&mut modifier.origin, &grant.origin) {
            origin.parent_source_id = Some(source.source_id.clone());
            origin.raw_text = source.raw_text.clone();
        }
    }
    // Keep each Blackened Heart source, but resolve its per-Mana value on the
    // caster before crossing actors. The definition's base magnitude is 100;
    // each percent increase is one additional point of that magnitude.
    for source in env.player.mod_db.named("UnholyMightGrantedMagnitude") {
        if source.mod_type != ModType::Inc || !source.matches(&env.cfg) {
            continue;
        }
        let Some(value) = source.effective_number(&env.cfg) else {
            continue;
        };
        let mut modifier = source.clone();
        modifier.name = ModName::from("Multiplier:UnholyMightMagnitude");
        modifier.mod_type = ModType::Base;
        modifier.value = ModValue::Number(value);
        modifier.tags.clear();
        if let Some(origin) = &mut modifier.origin {
            origin.stat_id = Some(modifier.name.clone());
            origin.mod_type = Some(modifier.mod_type);
        }
        expansion.mods.push(modifier);
    }
    minion.mod_db.add_list(expansion.mods);
    // Start from the recipient's own table; the parent's resolved multiplier
    // must not be inherited or added a second time.
    cfg.multipliers.remove("UnholyMightMagnitude");
    let magnitude = minion.mod_db.get_multiplier("UnholyMightMagnitude", cfg);
    cfg.multipliers
        .insert("UnholyMightMagnitude".into(), magnitude);
    for condition in expansion.conditions_set {
        cfg.conditions.insert(condition, true);
    }
}

/// The modifiers of the character's ally-only auras (`ExtraAura`, "Allies in
/// your Presence have …"), unscaled; empty when the character's auras cannot
/// affect allies.
pub fn extra_aura_mods(env: &Env) -> Vec<Modifier> {
    let player = &env.player.mod_db;
    if player.flag(&env.cfg, "SelfAurasCannotAffectAllies") {
        return Vec::new();
    }
    extra_aura_payloads(player, &env.cfg)
}

fn extra_aura_payloads(db: &ModDb, cfg: &CalcConfig) -> Vec<Modifier> {
    db.named("ExtraAura")
        .filter(|outer| outer.mod_type == ModType::List && outer.matches(cfg))
        .flat_map(|outer| {
            outer
                .value
                .as_nested_mods()
                .into_iter()
                .flatten()
                .map(|inner| {
                    let mut inner = inner.clone();
                    if inner.source.is_none() {
                        inner.source = outer.source.clone();
                    }
                    if inner.origin.is_none() {
                        inner.origin = outer.origin.clone();
                    }
                    inner
                })
        })
        .collect()
}

fn perform_minions(env: &mut Env) {
    if env.minions.is_empty() {
        return;
    }

    let minion_limit = env.cfg.multiplier("SummonedMinion");

    // Cross-Actor attribution: player source (the count cap) → minion output; builds one source
    // node for the trace DAG to connect to.
    let mut trace = TraceGraph::new();
    let player_limit_node = trace.add_source_node(
        "summoned minion limit (player)",
        minion_limit,
        SourceId::new(SourceKind::GameConstant, "minion.limit"),
    );

    let mut snapshots = Vec::with_capacity(env.minions.len());
    let mut minions = std::mem::take(&mut env.minions);
    for minion in &mut minions {
        // Minions use their own skill and hit the same enemy as the player.
        let mut minion_cfg = minion_cfg(env, minion);
        let in_presence = !env
            .cfg
            .multiplier_if_set("MinionPresenceCount")
            .is_some_and(|count| count <= 0.0)
            && (!minion.is_companion
                || env.cfg.conditions.get("CompanionInPresence") != Some(&false))
            && !minion.mod_db.flag(&minion_cfg, "HiddenMonster");
        super::consecrated_ground::apply(&mut minion.mod_db, &mut minion_cfg);
        apply_gigantic(minion, &minion_cfg);
        let (auras, conditions) =
            super::buff_pass::auras_on_minion(env, &minion.mod_db, &minion_cfg, in_presence);
        minion.mod_db.add_list(auras);
        for condition in conditions {
            minion_cfg.conditions.insert(condition, true);
        }
        let (links, link_conditions) =
            super::buff_pass::link_buffs_on_minion(env, minion, &minion_cfg);
        minion.mod_db.add_list(links);
        for condition in link_conditions {
            minion_cfg.conditions.insert(condition, true);
        }
        apply_extra_auras(minion, &mut minion_cfg, env, in_presence);
        if in_presence && env.cfg.mode_buffs {
            super::forward_base_grants(
                &env.player.mod_db,
                &env.cfg,
                "AllyRageRegen",
                "RageRegen",
                &mut minion.mod_db,
            );
            // This Presence modifier grants flat Armour from the item, with
            // the recipient's own Armour modifiers applied in its defence pass.
            super::forward_base_grants(
                &env.player.mod_db,
                &env.cfg,
                "ArmourGrantedToAllies",
                "Armour",
                &mut minion.mod_db,
            );
        }
        // "Every Rage also grants you N% increased Minion Damage" / "Every five
        // Rage also grants you N% increased Minion Attack Speed": evaluate on
        // the player's Rage before crossing actors so the minion receives the
        // player's current Rage bonus without borrowing player Rage stacks.
        for (input, output, flags) in [
            ("MinionDamageFromPlayerRage", "Damage", ModFlags::NONE),
            ("MinionAttackSpeedFromPlayerRage", "Speed", ModFlags::ATTACK),
        ] {
            for row in env.player.mod_db.evaluate_by_name(&env.cfg, input) {
                if !row.active || row.modifier.mod_type != ModType::Inc {
                    continue;
                }
                let Some(val) = row.value else {
                    continue;
                };
                if val == 0.0 {
                    continue;
                }
                let mut granted = row.modifier.clone();
                granted.name = output.into();
                granted.flags |= flags;
                granted.value = ModValue::Number(val);
                granted.tags.clear();
                minion.mod_db.add_mod(granted);
            }
        }
        // "Minions' Resistances are equal to yours" (Carrion Call): override
        // minion elemental and chaos resistances with the player's final values.
        if env
            .player
            .mod_db
            .flag(&env.cfg, "MinionResistancesEqualYours")
        {
            let origin = ModifierSource::new(SourceId::new(
                SourceKind::GameConstant,
                "minion.resistances_equal_yours",
            ))
            .with_raw_text("Minions' Resistances are equal to yours");
            for (name, value) in [
                ("FireResist", env.player.output.fire_resistance),
                ("ColdResist", env.player.output.cold_resistance),
                ("LightningResist", env.player.output.lightning_resistance),
                ("ChaosResist", env.player.output.chaos_resistance),
            ] {
                minion.mod_db.add_mod(
                    Modifier::number(name, ModType::Override, value).with_origin(origin.clone()),
                );
            }
        }
        let own_attributes = minion
            .has_own_attributes()
            .then(|| resolve_minion_own_attributes(minion, &mut minion_cfg));
        // The minion's own buffs and Rage, after the buffs, auras, and
        // attribute resolution that grant or gate them.
        derive_minion_state(env, &minion.mod_db, &mut minion_cfg);
        let enemy_mods = super::env_finalize::expand_actor_misc_buffs(
            &mut minion.mod_db,
            &mut minion_cfg,
            &env.enemy.mod_db,
            &env.buff_definitions,
            env.buff_expander.as_deref(),
        );
        env.enemy.mod_db.add_list(enemy_mods);
        super::rage::apply_actor_rage(&mut minion.mod_db, &mut minion_cfg);
        // Squire Toughness: increases/reductions to Maximum Life apply to
        // Toughness (less Damage Taken) instead of scaling Maximum Life.
        let toughness_ratio =
            minion
                .mod_db
                .sum_by_name(ModType::Base, &minion_cfg, &["LifeIncToToughnessPercent"])
                / 100.0;
        if toughness_ratio > 0.0 {
            let life_inc = minion
                .mod_db
                .sum_by_name(ModType::Inc, &minion_cfg, &["MaximumLife"]);
            if life_inc != 0.0 {
                let origin = ModifierSource::new(SourceId::new(
                    SourceKind::GameConstant,
                    "minion.squire.toughness",
                ))
                .with_raw_text(
                    "Increases and Reductions to Maximum Life instead apply to Toughness",
                );
                minion.mod_db.add_mod(
                    Modifier::number("MaximumLife", ModType::Inc, -life_inc)
                        .with_origin(origin.clone()),
                );
                let toughness_pct = life_inc * toughness_ratio;
                let taken_more = ((1.0 / (1.0 + toughness_pct / 100.0).max(0.01)) - 1.0) * 100.0;
                minion.mod_db.add_mod(
                    Modifier::number("DamageTaken", ModType::More, taken_more).with_origin(origin),
                );
            }
        }
        apply_main_hand_share(minion, &minion_cfg, env);
        super::skill_mechanics::snapshot_remaining_chains(
            &minion.mod_db,
            &env.enemy.mod_db,
            &mut minion_cfg,
        );
        // Snapshot this recipient's completed pool after its buffs and Life
        // factors, before either offence or defence reads PercentStat(Life).
        let life = super::offence::scaled_pool(
            &minion.mod_db,
            &minion_cfg,
            minion.base.life,
            "MaximumLife",
        );
        minion_cfg.stats.insert("Life".into(), life);
        let mut input = MinimalInput::from(minion.base);
        input.enemy_evasion = super::setup_env::enemy_evasion(&env.enemy, &minion_cfg);

        let (output, main_hand, off_hand) = if !minion.hand_sources().is_empty() {
            let pass = super::hand_pass::run_hand_passes(
                &minion.mod_db,
                &env.enemy.mod_db,
                &minion_cfg,
                minion.hand_sources(),
                &input,
                false,
            );
            (pass.combined, pass.main_hand, pass.off_hand)
        } else {
            (
                calculate_minimal_vs_enemy(&minion.mod_db, &env.enemy.mod_db, &minion_cfg, &input),
                None,
                None,
            )
        };
        minion.output = OutputTable::from(&output);
        minion.output.main_hand = main_hand;
        minion.output.off_hand = off_hand;
        if let Some([str_total, dex_total, int_total]) = own_attributes {
            minion.output.strength = str_total;
            minion.output.dexterity = dex_total;
            minion.output.intelligence = int_total;
        }
        let chaos =
            super::offence::resolve_resistance(&minion.mod_db, &minion_cfg, 0.0, "Chaos", false);
        minion.output.chaos_resistance = chaos.final_value;
        minion.output.max_chaos_resistance = chaos.max;
        minion.output.chaos_resistance_over_cap = chaos.over_cap;
        minion.breakdown = BreakdownTable::from_steps(output.breakdown);
        let enemy_accuracy = super::setup_env::enemy_accuracy(&env.enemy, &minion_cfg);
        calc_defence(minion, &minion_cfg, enemy_accuracy);
        if minion.has_own_attributes() {
            let block = super::defence_panels::calc_block(&minion.mod_db, &minion_cfg);
            minion.output.block_chance = block.block_chance;
            minion.output.spell_block_chance = block.spell_block_chance;
        }
        minion.output.life_regen =
            calc_regen(&minion.mod_db, &minion_cfg, minion.output.life, "LifeRegen");
        minion.output.curse_effect_on_self = 100.0
            * minion
                .mod_db
                .factor_by_name(&minion_cfg, &["CurseEffectOnSelf"]);
        minion.output.limit_views.movement_speed_mod = minion
            .mod_db
            .override_(&minion_cfg, "MovementSpeed")
            .unwrap_or_else(|| {
                (1.0 + minion
                    .mod_db
                    .sum_by_name(ModType::Base, &minion_cfg, &["MovementSpeed"]))
                    * (1.0
                        + minion
                            .mod_db
                            .sum_by_name(ModType::Inc, &minion_cfg, &["MovementSpeed"])
                            / 100.0)
                    * minion.mod_db.more_by_name(&minion_cfg, &["MovementSpeed"])
            })
            .max(0.0);

        // Cross-Actor trace edge: player count cap → this minion's DPS output (player-source → minion-output).
        let minion_dps_node =
            trace.add_node("minion dps", minion.output.dps, TraceOperation::Aggregate);
        trace.add_edge(player_limit_node, minion_dps_node);

        snapshots.push(build_minion_output_snapshot(minion, &minion_cfg));
    }
    env.minions = minions;
    env.player.output.minions = snapshots;
}

/// Bridges per-slot filled-socket multipliers (`Multiplier:RunesSocketedIn*`)
/// into `cfg.multipliers` so `per Socket filled` mods on equipped minions evaluate.
pub(super) fn populate_minion_rune_multipliers(minion: &super::Actor, cfg: &mut CalcConfig) {
    let mut rune_slots: std::collections::BTreeMap<String, f64> = std::collections::BTreeMap::new();
    for m in minion.mod_db.iter_mods() {
        if m.mod_type == ModType::Base
            && let Some(var) = m.name.as_str().strip_prefix("Multiplier:RunesSocketedIn")
            && let Some(val) = m.value.as_number()
        {
            *rune_slots
                .entry(format!("RunesSocketedIn{var}"))
                .or_insert(0.0) += val;
        }
    }
    for (var, val) in rune_slots {
        cfg.multipliers.insert(var, val);
    }
}

/// Snapshots a minion's resolved `[Strength, Dexterity, Intelligence]` and `Level`
/// into both `cfg.stats` and `cfg.multipliers`.
pub(super) fn write_minion_attribute_snapshot(
    cfg: &mut CalcConfig,
    [str_total, dex_total, int_total]: [f64; 3],
    level: u8,
) {
    for (name, val) in [
        ("Strength", str_total),
        ("Dexterity", dex_total),
        ("Intelligence", int_total),
        (
            super::PassMultiplier::LowestAttribute.as_str(),
            str_total.min(dex_total).min(int_total),
        ),
        ("Level", f64::from(level)),
    ] {
        cfg.stats.insert(name.into(), val);
        cfg.multipliers.insert(name.into(), val);
    }
}

/// Resolves a minion's own Strength/Dexterity/Intelligence pool (Summon Squire)
/// and injects the `+2 Life per Strength` delta above `infused_strength`.
#[inline(never)]
fn resolve_minion_own_attributes(
    minion: &mut super::Actor,
    minion_cfg: &mut CalcConfig,
) -> [f64; 3] {
    populate_minion_rune_multipliers(minion, minion_cfg);
    let resolve_attr = |name: &str| -> f64 {
        let names = [name, "AllAttributes"];
        let base = minion
            .mod_db
            .sum_by_name(ModType::Base, &*minion_cfg, &names);
        let inc = minion
            .mod_db
            .sum_by_name(ModType::Inc, &*minion_cfg, &names);
        let more = minion.mod_db.more_by_name(&*minion_cfg, &names);
        (base * (1.0 + inc / 100.0) * more).round().max(0.0)
    };
    let attrs = [
        resolve_attr("Strength"),
        resolve_attr("Dexterity"),
        resolve_attr("Intelligence"),
    ];
    write_minion_attribute_snapshot(minion_cfg, attrs, minion.level);
    let infused = minion.minion.as_deref().map_or(0.0, |m| m.infused_strength);
    let extra_str = attrs[0] - infused;
    if extra_str != 0.0 {
        minion.mod_db.add_mod(
            Modifier::number(
                "MaximumLife",
                ModType::Base,
                extra_str * super::minion::LIFE_PER_STRENGTH,
            )
            .with_origin(ModifierSource::new(SourceId::new(
                SourceKind::GameConstant,
                "minion.attributes.strength_life",
            ))),
        );
    }
    attrs
}

#[inline(never)]
fn build_minion_output_snapshot(minion: &super::Actor, minion_cfg: &CalcConfig) -> MinionOutput {
    let mut stats: std::collections::BTreeMap<String, f64> = super::minion::MINION_RESISTANCE_STATS
        .into_iter()
        .chain(["LifeRegen", "CurseEffectOnSelf", "MovementSpeedMod"])
        .map(|id| {
            (
                id.into(),
                super::minion::minion_stat_value(&minion.output, id),
            )
        })
        .collect();
    if minion.has_own_attributes() {
        // Surface Squire's own attributes, block chance, and effective DamageTaken multiplier
        // (which combines intrinsic -80%, Toughness, and Link buffs like Holyflame Link).
        for id in ["Strength", "Dexterity", "Intelligence", "BlockChance"] {
            stats.insert(
                id.into(),
                super::minion::minion_stat_value(&minion.output, id),
            );
        }
        let damage_taken_mult = minion
            .mod_db
            .factor_by_name(minion_cfg, &["DamageTaken"])
            .max(0.0);
        stats.insert("DamageTakenMultiplier".into(), damage_taken_mult);
    }
    let identity = minion.minion.as_deref().cloned().unwrap_or_default();
    MinionOutput {
        summoner: identity.summoner,
        minion_id: identity.minion_id,
        summoned_by: identity.summoned_by,
        skill_id: identity.skill.id,
        level: minion.level as u32,
        dps: minion.output.dps,
        life: minion.output.life,
        armour: minion.output.armour,
        evasion: minion.output.evasion,
        energy_shield: minion.output.energy_shield,
        stats,
    }
}

/// Fill stage: on top of base offence + defence, writes skill-use-time / ailment / EHP /
/// reservation / regen / defensive chances into [`OutputTable`]. Purely additive, doesn't
/// change existing fields.
/// What the character's reservations take from its Life and Mana pools.
///
/// Skill reservations are scaled by `floor(More(ReservationMultiplier), 4)` and
/// divided by Reservation Efficiency (increases and more/less as a divisor; the
/// divisor is floored at a tiny positive number, so at -100% efficiency the raw
/// value diverges and the `[0, pool]` clamp resolves it to "the pool is fully
/// reserved"). The character's own permanent share (`Extra<Pool>Reserved`, e.g.
/// "Reserves 25% of Life") is added afterwards, unscaled.
fn pool_reservations(
    db: &ModDb,
    cfg: &CalcConfig,
    life: f64,
    mana: f64,
) -> (
    super::survivability::Reservation,
    super::survivability::Reservation,
) {
    let reservation_mult =
        (db.more_by_name(cfg, &["ReservationMultiplier"]) * 10_000.0).floor() / 10_000.0;
    let res_eff_divisor = |eff_name: &str| -> f64 {
        let names = [eff_name, "ReservationEfficiency"];
        let inc = db.sum_by_name(ModType::Inc, cfg, &names).max(-100.0);
        ((1.0 + inc / 100.0) * db.more_by_name(cfg, &names)).max(1e-12)
    };
    let life_factor = reservation_mult / res_eff_divisor("LifeReservationEfficiency");
    let mana_factor = reservation_mult / res_eff_divisor("ManaReservationEfficiency");
    (
        reservation(
            life,
            db.sum_by_name(ModType::Base, cfg, &["LifeReserved"]) * life_factor,
            db.sum_by_name(ModType::Inc, cfg, &["LifeReservedPercent"]) * life_factor
                + db.sum_by_name(ModType::Base, cfg, &["SkillLifeReservedPercent"])
                + super::survivability::permanent_reserved_percent(db, cfg, "Life"),
        ),
        reservation(
            mana,
            db.sum_by_name(ModType::Base, cfg, &["ManaReserved"]) * mana_factor,
            db.sum_by_name(ModType::Inc, cfg, &["ManaReservedPercent"]) * mana_factor
                + super::survivability::permanent_reserved_percent(db, cfg, "Mana"),
        ),
    )
}

fn fill_mechanics(env: &mut Env) {
    // Read the enemy's crit chance/damage up front (avoids a later conflict between a mutable
    // borrow of player.mod_db and an immutable borrow of enemy).
    let enemy_crit_chance = env
        .enemy
        .mod_db
        .sum_by_name(ModType::Base, &env.cfg, &["CritChance"]);
    let enemy_crit_damage =
        env.enemy
            .mod_db
            .sum_by_name(ModType::Base, &env.cfg, &["CritMultiplier"]);

    let db = &env.player.mod_db;
    let cfg = &env.cfg;

    // Keystone toggle snapshot (built once centrally; downstream mechanic sections only read this struct)
    let keystones = crate::calc::keystones::DefenceKeystones::from_db(db, cfg);

    // Skill use time / effective action rate
    // Now that weapon rate has moved to HandSource, the panel's base rate is read from the first
    // hand source (a single MainHand source = the old base_input-derived value, unchanged
    // bit-for-bit; dual-wield's merge convention will align with combineStat Speed later). With
    // no hand source, falls back to base.action_rate.
    let panel_base_rate = env
        .hand_sources
        .first()
        .and_then(|hand| hand.weapon.attack_rate)
        .filter(|rate| *rate > 0.0)
        .unwrap_or(env.player.base.action_rate);
    let base_use_time = if panel_base_rate > 0.0 {
        1.0 / panel_base_rate
    } else {
        0.0
    };
    let is_channelling = cfg.condition("Channelling");
    let mut skill_use_time = calc_skill_use_time(db, cfg, base_use_time, 0.0, is_channelling);
    // Cooldown rate limiting: for skills with an inherent cooldown (grenades, etc.), the
    // effective rate is clamped by `min(rate, repeats/effective_cooldown)` (vendor
    // CalcOffence.lua:2852-2856, the same `apply_cooldown_cap` used by offence's main chain).
    // Downstream mechanics that consume `effective_action_rate` (ailment stacking, crossbow
    // reload, etc.) thus get the real firing rate after cooldown governs it.
    skill_use_time.effective_rate = super::round(super::offence::apply_cooldown_cap(
        db,
        cfg,
        skill_use_time.effective_rate,
    ));
    // The effective firing rate is now read from offence's merged output `output.action_rate`
    // (= vendor's `globalOutput.Speed`, the rate source for CalcOffence.lua:5051-5053's
    // ailmentStacks). The local `calc_skill_use_time` chain is missing the
    // TotalCastTime/TotalAttackTime section (apply_total_time) and the speed MORE/typed bucket —
    // spell builds (comet, etc.) would drop the gem's cast-time contribution entirely (measured
    // 1.62 vs the panel's 0.618, a 2.6x over-count of the rate signal feeding ailment
    // stacking/skill DoT). `action_rate` already includes the typed speed bucket inc/more,
    // TotalCastTime, ActionSpeed, cooldown rate limiting, and the server-tick cap
    // (offence.rs:264-274), matching vendor's Speed convention exactly (bow-shot 1.342 = vendor
    // Speed 1.342 bit-for-bit). When action_rate=0 (a rate-less build), the local fallback chain
    // is kept (backward compatible with pure-single-hit entry points).
    if env.player.output.action_rate > 0.0
        || db.flag(cfg, super::trigger::EVENT_RATE_UNMODELLED)
        || db.flag(cfg, super::trigger::EXTERNAL_EVENT)
    {
        skill_use_time.effective_rate = env.player.output.action_rate;
    }
    env.player.output.effective_action_rate = skill_use_time.effective_rate;
    env.player.output.skill_use_time = Some(skill_use_time);

    // EHP / max hit
    // Chaos resist goes through the same full-channel vendor convention as the three
    // elements (Override/INC/MORE + the dual-name convention + resist_floor; vendor's
    // resistTypeList includes Chaos, and isElemental=false doesn't merge in the shared name).
    let chaos_resistance = super::offence::resolve_resistance(db, cfg, 0.0, "Chaos", false);
    env.player.output.chaos_resistance = chaos_resistance.final_value;
    env.player.output.max_chaos_resistance = chaos_resistance.max;
    env.player.output.chaos_resistance_over_cap = chaos_resistance.over_cap;
    env.player.output.chaos_resistance_total = chaos_resistance.total;
    env.player.output.resistance_over_time = {
        let input = player_input(env);
        [
            ("Fire", input.base_fire_resistance, true),
            ("Cold", input.base_cold_resistance, true),
            ("Lightning", input.base_lightning_resistance, true),
            ("Chaos", 0.0, false),
        ]
        .map(|(element, base, elemental)| {
            super::offence::resolve_resistance_over_time(db, cfg, base, element, elemental)
                .final_value
        })
    };
    // Accuracy rating as the main-hand pass reads it (the hit chance input).
    env.player.output.accuracy = {
        let input = player_input(env);
        let hand = main_hand_scope(env);
        let (hand_cfg, hand_input) = match &hand {
            Some((cfg, input)) => (cfg, input),
            None => (cfg, &input),
        };
        super::offence::accuracy_terms(db, hand_cfg, hand_input).value
    };
    let effective_resist = |dtype: DamageType, value: f64| {
        if super::taken::self_ignores_resistance(db, cfg, dtype) {
            0.0
        } else {
            value
        }
    };
    let resistances = ResistanceSuite {
        physical_pdr: physical_pdr_fraction(db, cfg),
        fire: effective_resist(DamageType::Fire, env.player.output.fire_resistance),
        cold: effective_resist(DamageType::Cold, env.player.output.cold_resistance),
        lightning: effective_resist(
            DamageType::Lightning,
            env.player.output.lightning_resistance,
        ),
        chaos: effective_resist(DamageType::Chaos, env.player.output.chaos_resistance),
    };
    let reference_hit = (env.player.output.life + env.player.output.energy_shield).max(1.0);
    // -2 (13-G7): unify mitigation-side setup into MitigationCtx — ArmourAppliesTo switches to a
    // percentage model (single source of the mod: ModParser.lua:2519-2544's three variants →
    // ArmourAppliesTo<X>DamageTaken BASE + the ArmourDoesNotApplyToPhysicalDamageTaken flag;
    // composed per CalcDefence.lua:2336-2362, with the physical implicit BASE 100 at
    // :1862-1863); DamageReductionMax / overwhelm are folded into ctx too (per-type cap at
    // :2333; the global default comes from cfg.constants).
    let mit_ctx = build_mitigation_ctx(
        db,
        cfg,
        &MitigationInputs {
            armour: env.player.output.armour,
            evasion: env.player.output.evasion,
            energy_shield: env.player.output.energy_shield,
            resist_pct: [
                0.0, // Physical has no resistance (mitigation goes through armour/flat DR)
                env.player.output.fire_resistance,
                env.player.output.cold_resistance,
                env.player.output.lightning_resistance,
                env.player.output.chaos_resistance,
            ],
            // Deflect multiplier: folded in by F once Track D wires up the DeflectChance/DeflectEffect output; currently 0 → 1.
            deflect_chance_pct: 0.0,
            deflect_effect_pct: 0.0,
        },
    );
    let phys = DamageType::Physical as usize;
    // The "instead of physical" full redirect (physical armour zeroed **only in this variant**;
    // the flag routes the physical share to 0 via armour_applies_pct). The old EhpOptions'
    // [bool;3] could only express this shape: elemental gets full armour + physical zeroed; the
    // percentage/"also" variants keep the old behavior under the legacy max-hit convention
    // (physical keeps armour, elemental doesn't get armour yet), with the full percentage
    // convention taking effect once Track F consumes taken_hit_from_damage.
    let instead_redirect = mit_ctx.armour_applies_pct[phys] <= 0.0;
    // CI wiring (13-G16): now driven by the keystone snapshot instead of hardcoded false. A CI
    // build's ES acts as the life pool, with chaos immunity (EhpOptions semantics). Vendor:
    // CalcDefence.lua:85 (flag read), :120-123 (Life=1 + FullLife), :2537-2539 (CI uses "Life
    // before CI" as the stun-threshold base).
    let ehp_opts = EhpOptions {
        chaos_inoculation: keystones.chaos_inoculation,
        physical_overwhelm: mit_ctx.overwhelm_pct[phys] / 100.0,
        armour_applies_to_element: [
            instead_redirect && mit_ctx.armour_applies_pct[DamageType::Fire as usize] > 0.0,
            instead_redirect && mit_ctx.armour_applies_pct[DamageType::Cold as usize] > 0.0,
            instead_redirect && mit_ctx.armour_applies_pct[DamageType::Lightning as usize] > 0.0,
        ],
        damage_reduction_caps: crate::calc::ehp::DamageReductionCaps {
            global: mit_ctx.dr_max_pct[phys] / 100.0,
        },
    };
    let ehp = calc_ehp_with_opts(
        env.player.output.life,
        env.player.output.energy_shield,
        env.player.output.mana,
        &resistances,
        env.player.output.armour,
        reference_hit,
        ehp_opts,
    );
    // Damage-taken factor (player-side hit convention): uses `taken_mult_for_type_default`,
    // matching PoB2's default `damageCategoryConfig = "Average"` (CalcDefence.lua L2013/L2429) —
    // the base (`DamageTaken`/`<Type>DamageTaken`[/`ElementalDamageTaken`]) stacks with WhenHit,
    // then the mean of the Attack/Spell layers (`AttackDamageTaken`/`SpellDamageTaken`) is taken.
    // Without Attack/Spell mods the two layers are equal, degenerating to the base hit
    // convention, staying consistent with existing regression output.
    // PoE2 has removed spell suppression and deflect is rarely used, both omitted as 1.0
    // (matching PoB2's default single-hit convention).
    // Max hit taken = ehp / dt (dt<1 → takes less → can take a bigger hit). dt≤0 (full immunity) → ∞.
    // Source: PoB2 CalcDefence.lua:2250-2269 (TakenHitMult aggregation), 2422-2430 (damageCategory selection).
    let apply_dt = |max_hit: f64, dtype: DamageType| -> f64 {
        let dt = taken_mult_for_type_default(db, cfg, dtype);
        if dt <= 0.0 {
            f64::INFINITY
        } else {
            round(max_hit / dt)
        }
    };
    env.player.output.physical_max_hit = apply_dt(ehp.physical_max_hit, DamageType::Physical);
    env.player.output.fire_max_hit = apply_dt(ehp.fire_max_hit, DamageType::Fire);
    env.player.output.cold_max_hit = apply_dt(ehp.cold_max_hit, DamageType::Cold);
    env.player.output.lightning_max_hit = apply_dt(ehp.lightning_max_hit, DamageType::Lightning);
    env.player.output.chaos_max_hit = apply_dt(ehp.chaos_max_hit, DamageType::Chaos);
    env.player.output.total_ehp = ehp.total_ehp;
    // A supplementary metric under the old lowest-max-hit convention (after F-3 the sole
    // authoritative output: the canonical `total_ehp`/`*_max_hit` written above get overwritten
    // by the new convention at the end of `fill_ehp_pob2`; this old pipeline's code is kept as-is
    // — reverting fill_ehp_pob2's switchover section brings back the old convention).
    env.player.output.total_ehp_lowest_max_hit = ehp.total_ehp;
    env.legacy_ehp_terms = Some(ehp);

    // Reservation / remaining
    let (life_res, mana_res) =
        pool_reservations(db, cfg, env.player.output.life, env.player.output.mana);
    env.player.output.life_reserved = life_res.reserved;
    env.player.output.life_unreserved = life_res.unreserved;
    env.player.output.mana_reserved = mana_res.reserved;
    env.player.output.mana_unreserved = mana_res.unreserved;

    // Per-second recovery (Lane A: calc_regen's behavior superset, includes the XRecoveryRate global recovery rate)
    env.player.output.life_regen = calc_regen(db, cfg, env.player.output.life, "LifeRegen");
    env.player.output.mana_regen = calc_regen(db, cfg, env.player.output.mana, "ManaRegen");
    env.player.output.energy_shield_regen = calc_regen(
        db,
        cfg,
        env.player.output.energy_shield,
        "EnergyShieldRegen",
    );

    // Defensive chances
    env.player.output.block_chance = super::block_chance(
        db.sum_by_name(ModType::Base, cfg, &["BlockChance"]),
        cfg.constants.game().block_chance_cap,
    );
    env.player.output.spell_block_chance = super::block_chance(
        db.sum_by_name(ModType::Base, cfg, &["SpellBlockChance"]),
        cfg.constants.game().block_chance_cap,
    );

    // ES recharge (Lane2: recharge is independent of regen; the energy_shield_regen field keeps its existing logic)
    let zealots_oath = db.flag(cfg, "ZealotsOath");
    let es_recharge = calc_es_recharge(db, cfg, env.player.output.energy_shield, zealots_oath);
    let (life_recharge, life_recharge_delay) =
        super::defence::calc_life_recharge(db, cfg, env.player.output.life);
    env.player.output.es_recharge_rate = es_recharge.rate_fraction;
    env.player.output.es_recharge_delay = if es_recharge.rate_fraction > 0.0 {
        es_recharge.delay_seconds
    } else {
        life_recharge_delay.unwrap_or(es_recharge.delay_seconds)
    };
    env.player.output.es_recharge_per_second =
        es_recharge_per_second(&es_recharge, env.player.output.energy_shield);
    env.player.output.life_recharge_per_second = life_recharge;

    // Avoidance chances (Lane2: hit/projectile/each ailment)
    // (CalcDefence.lua:2554-2557): the ES-halving condition for stun avoidance is now "ES >
    // totalTakenHit and not EB"; before Track F is wired in, totalTakenHit is approximated by
    // reference_hit (= life + ES, same source as EhpOptions).
    // The EB flag comes from the C-1 keystone snapshot.
    let avoidance = calc_avoidance(
        db,
        cfg,
        env.player.output.energy_shield,
        reference_hit,
        keystones.energy_shield_protects_mana,
    );
    env.player.output.avoid_all_damage_from_hits = avoidance.avoid_all_damage_from_hits;
    env.player.output.avoid_projectile_damage = avoidance.avoid_projectile_damage;
    env.player.output.avoid_stun = avoidance.avoid_stun;
    env.player.output.avoid_ignite = avoidance.avoid_ignite;
    env.player.output.avoid_shock = avoidance.avoid_shock;
    env.player.output.avoid_electrocute = avoidance.avoid_electrocute;
    env.player.output.avoid_chill = avoidance.avoid_chill;
    env.player.output.avoid_freeze = avoidance.avoid_freeze;
    env.player.output.avoid_poison = avoidance.avoid_poison;
    env.player.output.avoid_bleeding = avoidance.avoid_bleeding;

    // Damage-taken multiplier (Lane2: hit convention, per type)
    let taken = calc_taken_multi_suite(db, cfg);
    env.player.output.taken_multi_physical = taken.physical_when_hit;
    env.player.output.taken_multi_fire = taken.fire_when_hit;
    env.player.output.taken_multi_cold = taken.cold_when_hit;
    env.player.output.taken_multi_lightning = taken.lightning_when_hit;
    env.player.output.taken_multi_chaos = taken.chaos_when_hit;

    // Crit extra damage reduction + enemy crit effect (Lane2)
    let crit_red = calc_crit_extra_reduction(db, cfg);
    env.player.output.crit_extra_damage_reduction = crit_red.reduction_pct;
    env.player.output.enemy_crit_effect =
        enemy_crit_effect(enemy_crit_chance, enemy_crit_damage, &crit_red);

    // Charge state (Lane A: for per-charge mods to reference and panel display; current=0, maximum=3 with no source)
    let charges = resolve_all_charges(db, cfg);
    env.player.output.charge_power_current = charges.power.current;
    env.player.output.charge_power_maximum = charges.power.maximum;
    env.player.output.charge_power_duration = super::survivability::charge_duration_terms(
        db,
        cfg,
        super::survivability::ChargeKind::Power,
    )
    .seconds();
    env.player.output.charge_frenzy_current = charges.frenzy.current;
    env.player.output.charge_frenzy_maximum = charges.frenzy.maximum;
    env.player.output.charge_frenzy_duration = super::survivability::charge_duration_terms(
        db,
        cfg,
        super::survivability::ChargeKind::Frenzy,
    )
    .seconds();
    env.player.output.charge_endurance_current = charges.endurance.current;
    env.player.output.charge_endurance_maximum = charges.endurance.maximum;
    env.player.output.charge_endurance_duration = super::survivability::charge_duration_terms(
        db,
        cfg,
        super::survivability::ChargeKind::Endurance,
    )
    .seconds();

    // Leech uses each attacking hand's post-conversion damage and
    // that hand's modifier scope. Never pair an off-hand leech affix with the
    // main hand's hit. Preserve the current single-instance panel model:
    // among hands, only the strongest recovery instance is active.
    let leech_rates = leech_panel_terms(env)
        .into_iter()
        .fold([0.0_f64; 3], |mut rates, pass| {
            for (rate, term) in rates.iter_mut().zip(pass) {
                *rate = rate.max(term.display_rate_per_second);
            }
            rates
        });
    [
        env.player.output.life_leech_rate,
        env.player.output.mana_leech_rate,
        env.player.output.es_leech_rate,
    ] = leech_rates;
    let [life_cap, mana_cap, es_cap] = leech_cap_terms_for(env);
    env.player.output.max_life_leech_rate = life_cap.rate();
    env.player.output.max_mana_leech_rate = mana_cap.rate();
    env.player.output.max_energy_shield_leech_rate = es_cap.rate();
    env.player.output.max_life_leech_rate_percent = life_cap.percent();

    // Skill mechanics (Lane C: AoE / projectiles / cooldown / cost)
    fill_skill_mechanics(env);

    // Trigger rate (Lane B: cooldown-gated / CWC; stays 0 with no trigger mods)
    fill_trigger(env);

    // Evade four-way split + Stun
    super::defence::fill_evade_stun(env, &keystones);

    // The Block/Spirit/Ward/Deflection panel family
    super::defence_panels::fill_defence_panels(env, &keystones);
    super::utility::calculate_guard_views(env);

    // --- EHP PoB2-convention pipeline (must run after both the D/E fills — the not-hit/block/
    //     deflect layers read their OutputTable output, defaulting to 0 → neutral 1.0). Starting
    //     from F-3, at the end this switches the canonical `total_ehp`/`*_max_hit` to the new
    //     convention's values, and overwrites avoid_stun / the Stun system with the real
    //     totalTakenHit value. ---
    let recoupable_by_type = super::ehp::fill_ehp_pob2(env, &keystones, &resistances);
    let recoupable_total: f64 = recoupable_by_type.iter().sum();

    // Life, Mana and ES use damage accumulated in the mitigated EHP loop. Life
    // additionally recoups Physical and Chaos damage prevented by mitigation,
    // Mana recoups Chaos damage prevented, and ES retains its per-type
    // damage-taken percentages. Shared terms also supply the derived details.
    let (life_recoup_rate, mana_recoup_rate, es_recoup_rate) = {
        let db = &env.player.mod_db;
        let cfg = &env.cfg;
        let prevented = env
            .player
            .output
            .ehp_terms
            .as_ref()
            .map_or_default(|terms| terms.prevented());
        (
            super::survivability::life_recoup_terms(db, cfg, recoupable_by_type, prevented)
                .rate_per_second,
            super::survivability::mana_recoup_terms(db, cfg, recoupable_total, prevented)
                .rate_per_second,
            super::survivability::calc_es_recoup_rate_by_type(db, cfg, recoupable_by_type),
        )
    };
    env.player.output.life_recoup_rate = life_recoup_rate;
    env.player.output.mana_recoup_rate = mana_recoup_rate;
    env.player.output.es_recoup_rate = es_recoup_rate;
}

/// The leech rate ceilings of Life, Mana and Energy Shield over the final pools.
pub fn leech_cap_terms_for(env: &Env) -> [super::survivability::LeechCapTerms; 3] {
    let out = &env.player.output;
    [
        (LeechResource::Life, out.life),
        (LeechResource::Mana, out.mana),
        (LeechResource::EnergyShield, out.energy_shield),
    ]
    .map(|(resource, pool)| {
        super::survivability::leech_cap_terms(&env.player.mod_db, &env.cfg, pool, resource)
    })
}

pub fn leech_panel_terms(env: &Env) -> Vec<[super::survivability::LeechResult; 3]> {
    let db = &env.player.mod_db;
    let cfg = &env.cfg;
    let leech_rates_for = |scope: &CalcConfig, components: &[super::DamageComponent]| {
        let damage: Vec<_> = components
            .iter()
            .map(|c| (c.damage_type, c.avg()))
            .collect();
        [
            (LeechResource::Life, env.player.output.life),
            (LeechResource::Mana, env.player.output.mana),
            (LeechResource::EnergyShield, env.player.output.energy_shield),
        ]
        .map(|(resource, pool)| {
            super::survivability::calc_leech_for_hit(db, scope, pool, &damage, resource)
        })
    };
    let has_leech_source = ["Life", "Mana", "EnergyShield"].iter().any(|resource| {
        [
            "",
            "Damage",
            "PhysicalDamage",
            "FireDamage",
            "ColdDamage",
            "LightningDamage",
            "ChaosDamage",
            "ElementalDamage",
        ]
        .iter()
        .any(|prefix| {
            db.named(&format!("{prefix}{resource}Leech"))
                .next()
                .is_some()
        })
    });
    if !has_leech_source {
        // Most build variants have no leech: avoid cloning per-hand scopes.
        Vec::new()
    } else if env.hand_sources.is_empty() {
        vec![leech_rates_for(cfg, &env.player.output.damage_components)]
    } else {
        let mut rates = Vec::new();
        for source in &env.hand_sources {
            let hand = match source.label {
                crate::HandTag::MainHand | crate::HandTag::Single => {
                    env.player.output.main_hand.as_ref()
                }
                crate::HandTag::OffHand => env.player.output.off_hand.as_ref(),
            };
            let Some(hand) = hand else { continue };
            // Damage is already calculated in HandOutput; only reuse the
            // hand scope here, so the returned input is deliberately unused.
            let (mut hand_cfg, _) =
                super::hand_pass::hand_scope(db, source, cfg, &player_input(env));
            hand_cfg.conditions.insert(
                "MainHandAttack".into(),
                matches!(
                    source.label,
                    crate::HandTag::MainHand | crate::HandTag::Single
                ),
            );
            hand_cfg.conditions.insert(
                "OffHandAttack".into(),
                matches!(source.label, crate::HandTag::OffHand),
            );
            rates.push(leech_rates_for(&hand_cfg, &hand.damage_components));
        }
        rates
    }
}

/// Crossbow reload fill: folds the magazine-cycle average
/// (bolt_count shots × attack speed + the reload interval) into the effective rate and DPS.
///
/// Data channel: `CrossbowReloadTimeBase` BASE (seconds, injected by the orchestration layer from
/// the weapon's `reload_time_ms`, only for CrossbowSkill main skills that aren't
/// Grenade/AmmoSkill) + `CrossbowBoltCount` BASE (the ammo skill stat
/// `base_number_of_crossbow_bolts` via statmap, floored at 1) + `ChanceToNotConsumeAmmo` /
/// `InstantReloadChance` BASE.
/// With no reload mods (non-crossbow / missing data), this whole block is a no-op, output
/// unchanged bit-for-bit.
///
/// Where the conversion lands: vendor directly rewrites `output.Speed` (DPS = avg × Speed scales
/// along with it, `CalcOffence.lua:2867-2887`); pobr's `dps`/`action_rate` are already produced
/// in the offence section, so they're scaled proportionally by the rate factor (equivalent to
/// where vendor's multiplication happens); `effective_action_rate`/`skill_use_time.effective_rate`
/// are synced to the cycle-average rate.
/// Snapshots `BoltsReloadedPastSixSeconds` / `BoltsReloadedPastEightSeconds`
/// into `env.cfg.multipliers` before hit damage runs so Fresh Clip I/II
/// (`Multiplier:BoltsReloadedPastSix/EightSeconds`) scale hits and derived
/// ailments. Respects explicit user OVERRIDE configuration when present.
fn snapshot_crossbow_bolts_reloaded(env: &mut Env) {
    let db = &env.player.mod_db;
    let cfg = &env.cfg;
    let base_reload = db.sum_by_name(ModType::Base, cfg, &["CrossbowReloadTimeBase"]);
    if base_reload <= 0.0 || db.flag(cfg, "CrossbowHasNoAmmo") {
        return;
    }
    let input = player_input(env);
    let hand = main_hand_scope(env);
    let (rate_cfg, rate_input) = hand
        .as_ref()
        .map_or((cfg, &input), |(cfg, input)| (cfg, input));
    let firing_rate = super::offence::resolve_use_rate(db, rate_cfg, rate_input);
    if firing_rate <= 0.0 {
        return;
    }
    let reload_time = super::skill_use_time::crossbow_reload_time(db, cfg, base_reload);
    let bolt_count = db.sum_by_name(ModType::Base, cfg, &["CrossbowBoltCount"]);
    let chance_not_consume = db.sum_by_name(ModType::Base, cfg, &["ChanceToNotConsumeAmmo"]);
    let instant_reload = db.sum_by_name(ModType::Base, cfg, &["InstantReloadChance"]);
    let reload = super::skill_use_time::apply_crossbow_reload(
        firing_rate,
        bolt_count,
        reload_time,
        chance_not_consume,
        instant_reload,
    );
    for (var, window_s) in [
        ("BoltsReloadedPastFourSeconds", 4.0),
        ("BoltsReloadedPastSixSeconds", 6.0),
        ("BoltsReloadedPastEightSeconds", 8.0),
    ] {
        if env.cfg.multipliers.contains_key(var) {
            continue;
        }
        let mod_name = format!("Multiplier:{var}");
        let value = env
            .player
            .mod_db
            .override_(&env.cfg, &mod_name)
            .unwrap_or_else(|| {
                super::skill_use_time::crossbow_bolts_reloaded_in_window(
                    &reload, bolt_count, window_s,
                )
            });
        if value > 0.0 {
            env.cfg.multipliers.insert(var.into(), value);
        }
    }
}

fn fill_crossbow_reload(env: &mut Env) {
    let db = &env.player.mod_db;
    let cfg = &env.cfg;
    let base_reload = db.sum_by_name(ModType::Base, cfg, &["CrossbowReloadTimeBase"]);
    if base_reload <= 0.0 {
        return; // Non-crossbow skill / no reload data: no-op.
    }
    // Hailstorm's target lockout reduces hits, not the rate bolts consume
    // the magazine. Reload timing must retain the actual attack cadence.
    let firing_rate = if db.flag(cfg, super::rain::USE_CADENCE) {
        let input = player_input(env);
        let hand = main_hand_scope(env);
        let (cfg, input) = hand
            .as_ref()
            .map_or((cfg, &input), |(cfg, input)| (cfg, input));
        super::offence::resolve_use_rate(db, cfg, input)
    } else {
        env.player.output.effective_action_rate
    };
    if firing_rate <= 0.0 {
        return;
    }
    env.player.output.firing_rate = firing_rate;
    if db.flag(cfg, "CrossbowHasNoAmmo") {
        return;
    }
    let reload_time = super::skill_use_time::crossbow_reload_time(db, cfg, base_reload);
    env.player.output.reload_time = reload_time;
    let bolt_count = db.sum_by_name(ModType::Base, cfg, &["CrossbowBoltCount"]);
    let chance_not_consume = db.sum_by_name(ModType::Base, cfg, &["ChanceToNotConsumeAmmo"]);
    let instant_reload = db.sum_by_name(ModType::Base, cfg, &["InstantReloadChance"]);
    let reload = super::skill_use_time::apply_crossbow_reload(
        firing_rate,
        bolt_count,
        reload_time,
        chance_not_consume,
        instant_reload,
    );
    let factor = reload.effective_rate / firing_rate;
    if !(factor.is_finite() && factor > 0.0) || (factor - 1.0).abs() < f64::EPSILON {
        return; // Degenerate case (doesn't consume ammo, etc.): rate unchanged, no-op.
    }
    env.crossbow_reload = Some(reload);
    let out = &mut env.player.output;
    out.effective_action_rate = round(out.action_rate * factor);
    if let Some(sut) = &mut out.skill_use_time {
        sut.effective_rate = out.effective_action_rate;
    }
    // Proportionally scales DPS / panel rate (equivalent to vendor rewriting Speed in
    // `TotalDPS = AverageDamage × Speed`; the AverageDamage = dps/action_rate identity is unaffected).
    out.dps = round(out.dps * factor);
    out.action_rate = round(out.action_rate * factor);
}

/// Use the same terms for the output and its damage breakdowns.
fn fill_skill_dot_stage(env: &mut Env) {
    let terms = skill_dot_terms(env);
    env.player.output.cull_multiplier = terms.cull_multiplier;
    env.player.output.reservation_dps_multiplier = terms.reservation_multiplier;
    // Culling Strike removes the last part of the enemy's Life. The same
    // threshold multiplier already contributes to CombinedDPS.
    env.player.output.culling_dps =
        round((terms.base_dps + terms.total_dot_dps) * (terms.cull_multiplier - 1.0));
    env.player.output.reservation_dps =
        round((terms.base_dps + terms.total_dot_dps) * (terms.reservation_multiplier - 1.0));
    let dot = terms.output();
    super::skill_dot::fill_skill_dot(&mut env.player.output, &dot);
}

/// Sustained Unleash seal DPS multiplier (`CalcOffence.lua:1291-1313`).
/// Periodic skills use `hitTimeOverride` and skip sustained DPS scaling while keeping burst.
fn apply_unleash_seal_dps(env: &mut Env, input: &MinimalInput) {
    let seal_more = {
        let db = &env.player.mod_db;
        let cfg = &env.cfg;
        if !(db.flag(cfg, "HasSeals")
            && db.flag(cfg, "DamageSeal")
            && !db.flag(cfg, "NoRepeatBonuses")
            && !db.flag(cfg, "UseMaxUnleash")
            && !super::periodic::is_periodic(db, cfg)
            && input.base_action_rate > 0.0)
        {
            return;
        }
        let cast_time = 1.0 / input.base_action_rate;
        let speed_names = super::skill_use_time::speed_names_slice(cfg);
        let speed_mod = ((1.0 + db.sum_by_name(ModType::Inc, cfg, speed_names) / 100.0)
            * db.more_by_name(cfg, speed_names))
        .max(0.0);
        let total_cast_speed = input.base_action_rate * speed_mod;
        let seal_gain_base = db.sum_by_name(ModType::Base, cfg, &["SealGainFrequency"]);
        let seal_gain_mod = ((1.0
            + db.sum_by_name(ModType::Inc, cfg, &["SealGainFrequency"]) / 100.0)
            * db.more_by_name(cfg, &["SealGainFrequency"]))
        .max(0.0);
        if total_cast_speed <= 0.0 || seal_gain_base <= 0.0 || seal_gain_mod <= 0.0 {
            return;
        }
        let seal_cooldown = cast_time * seal_gain_base / seal_gain_mod / 100.0;
        let repeat_penalty = ((1.0
            + db.sum_by_name(ModType::Inc, cfg, &["SealRepeatPenalty"]) / 100.0)
            * db.more_by_name(cfg, &["SealRepeatPenalty"]))
        .max(0.0);
        if repeat_penalty <= 0.0 {
            return;
        }
        ((1.0 / seal_cooldown / (total_cast_speed * 1.1) * repeat_penalty * 100.0) * 100.0).round()
            / 100.0
    };
    let origin = env
        .player
        .mod_db
        .flag_source(&env.cfg, "DamageSeal")
        .cloned()
        .unwrap_or_else(|| ModifierSource::new(SourceId::new(SourceKind::Derived, "DamageSeal")))
        .with_stat("DPS")
        .with_mod_type(ModType::More);
    env.player.mod_db.add_mod(
        Modifier::number("DPS", ModType::More, seal_more)
            .with_source("DamageSeal")
            .with_origin(origin),
    );
}

/// Views of the already-resolved hit and ailment stages. Repeats affect a
/// burst's damage; quantity affects throughput, not damage per hit.
pub struct DamageViewTerms {
    pub burst: BurstTerms,
    pub show_average: bool,
    pub base: f64,
}

/// How many hits one use deals as a burst: the extra flickers from consumed
/// Power Charges, Unleash seals, or else the repeats.
#[derive(Clone, Copy)]
pub enum BurstTerms {
    Repeats(f64),
    Flickers {
        per_charge: f64,
        charges: f64,
        doubled_percent: f64,
    },
    Seals {
        seals: f64,
        repeat_penalty: f64,
    },
}

impl BurstTerms {
    pub fn hits(self) -> f64 {
        match self {
            Self::Repeats(repeats) => repeats,
            Self::Flickers {
                per_charge,
                charges,
                doubled_percent,
            } => 1.0 + per_charge * charges * (1.0 + doubled_percent / 100.0),
            Self::Seals { seals, .. } => seals,
        }
    }

    pub fn damage_multiplier(self) -> f64 {
        match self {
            Self::Seals {
                seals,
                repeat_penalty,
            } => 1.0 + (seals - 1.0) * repeat_penalty,
            _ => self.hits(),
        }
    }
}

pub fn damage_view_terms(env: &Env) -> DamageViewTerms {
    let db = &env.player.mod_db;
    let cfg = &env.cfg;
    let repeats = super::offence::repeats(db, cfg);
    let flickers = db.sum_by_name(ModType::Base, cfg, &["AdditionalFlickersPerPowerCharge"]);
    let removable = if cfg.skill_types_intersect(SkillTypes::CANNOT_CONSUME_CHARGES) {
        0.0
    } else {
        cfg.multiplier("RemovablePowerCharge")
    };
    let burst = if flickers > 0.0 && removable > 0.0 {
        let extra = db.sum_by_name(
            ModType::Base,
            cfg,
            &["Multiplier:ExtraConsumablePowerCharges"],
        );
        let doubled = db
            .sum_by_name(ModType::Base, cfg, &["ConsumedChargeBenefitDoubleChance"])
            .clamp(0.0, 100.0);
        BurstTerms::Flickers {
            per_charge: flickers,
            charges: (removable + extra).max(0.0),
            doubled_percent: doubled,
        }
    } else if db.flag(cfg, "HasSeals")
        && db.flag(cfg, "DamageSeal")
        && !db.flag(cfg, "NoRepeatBonuses")
    {
        let seal_max = db.sum_by_name(ModType::Base, cfg, &["SealCount"]);
        if seal_max > 0.0 {
            let repeat_penalty = ((1.0
                + db.sum_by_name(ModType::Inc, cfg, &["SealRepeatPenalty"]) / 100.0)
                * db.more_by_name(cfg, &["SealRepeatPenalty"]))
            .max(0.0);
            BurstTerms::Seals {
                seals: seal_max,
                repeat_penalty,
            }
        } else {
            BurstTerms::Repeats(repeats)
        }
    } else {
        BurstTerms::Repeats(repeats)
    };
    let out = &env.player.output;
    let is_self_cast = !cfg.skill_types_intersect(
        SkillTypes::USED_BY_TOTEM
            | SkillTypes::SUMMONS_TOTEM
            | SkillTypes::TRAPPED
            | SkillTypes::REMOTE_MINED,
    );
    let show_average = db.flag(cfg, "ShowAverageDamage")
        && (!is_self_cast || out.cooldown == 0.0)
        && out.reload_time == 0.0
        && out.skill_trigger_rate == 0.0
        && !super::periodic::is_periodic(db, cfg);
    let base = if show_average {
        out.average_damage
    } else {
        out.dps
    };
    DamageViewTerms {
        burst,
        show_average,
        base,
    }
}

fn fill_damage_views(env: &mut Env) {
    let DamageViewTerms {
        burst,
        show_average,
        base,
    } = damage_view_terms(env);
    let burst_hits = burst.hits();
    let burst_mult = burst.damage_multiplier();
    let db = &env.player.mod_db;
    let cfg = &env.cfg;
    let out = &mut env.player.output;
    out.average_burst_damage = round(out.average_damage * burst_mult);
    out.average_burst_hits = burst_hits;
    out.hit_speed = out.effective_action_rate;
    out.repeats = super::offence::repeats(db, cfg);
    out.quantity_multiplier =
        super::scaled_damage::dps_end_factors(db, cfg, None).quantity_multiplier;
    out.combined_avg = if show_average {
        base + out.ignite_damage + out.bleed_damage + out.poison_damage
    } else {
        base
    };
    out.with_ignite_dps = base
        + if show_average {
            out.ignite_damage
        } else {
            out.ignite_stacked_dps.max(out.ignite_dps)
        };
    out.with_bleed_dps = base
        + if show_average {
            out.bleed_damage
        } else {
            out.bleed_stacked_dps.max(out.bleed_dps)
        };
    out.with_poison_dps = base
        + if show_average {
            out.poison_damage
        } else {
            out.poison_stacked_dps.max(out.poison_dps)
        };
}

/// A support's active debuff or ground has its own damage per minute.
/// One non-stacking instance needs no application rate. Hit ailments
/// and explicitly configured external triggers still require events.
fn skill_dot_suppressed(env: &Env, no_events: bool) -> bool {
    if !no_events {
        return false;
    }
    let db = &env.player.mod_db;
    let cfg = &env.cfg;
    !db.flag(cfg, super::trigger::EVENT_RATE_UNMODELLED)
        || db.flag(cfg, "DotCanStack")
        || !cfg
            .skill_type_table
            .from_name("SkillGrantedBySupport")
            .is_some_and(|kind| cfg.skill_types_intersect(kind))
}

/// The skill DoT stage's terms, from the hit and ailment values already in the output.
pub fn skill_dot_terms(env: &Env) -> super::skill_dot::SkillDotTerms {
    let no_events = no_trigger_events(env);
    if skill_dot_suppressed(env, no_events) {
        return super::skill_dot::SkillDotTerms {
            cap: env.cfg.constants.game().dot_dps_cap,
            cull_multiplier: 1.0,
            reservation_multiplier: super::skill_dot::reservation_multiplier(
                &env.enemy.mod_db,
                &env.cfg,
            ),
            ..Default::default()
        };
    }
    let out = &env.player.output;
    let pick = |stacked: f64, single: f64| if stacked > 0.0 { stacked } else { single };
    let inputs = super::skill_dot::SkillDotInputs {
        speed: out.effective_action_rate.max(0.0),
        duration: out.duration,
        base_dps: out.dps,
        bleed_dps: pick(out.bleed_stacked_dps, out.bleed_dps),
        poison_dps: pick(out.poison_stacked_dps, out.poison_dps),
        ignite_dps: out
            .utility_stats
            .get("CombinedIgniteDPS")
            .copied()
            .unwrap_or_else(|| pick(out.ignite_stacked_dps, out.ignite_dps)),
        crit_chance: out.crit_chance,
    };
    super::skill_dot::skill_dot_terms_with_hits(
        &env.player.mod_db,
        &env.enemy.mod_db,
        &env.cfg,
        &inputs,
        !no_events,
    )
}

/// Trigger rate fill (Lane B): reads cooldown-gated / CWC trigger mods, writes `trigger_rate_cap` /
/// `skill_trigger_rate`.
///
/// Two trigger models with a cooldown or a cadence of their own (a meta gem that fills with
/// Energy has neither; it is `energy::apply_energy_trigger`, a later stage):
/// - **Cooldown-gated** (`TriggerCooldownBase` BASE, seconds): the source skill itself has a
///   trigger cooldown. `action_cd = max(TriggeredSkillCooldown, TriggerCooldownBase / icdr)`,
///   `cap = 1/ceil_tick(action_cd)`, `rate = min(cap, effective_action_rate)`.
/// - **CWC** (`CWCTriggerTime` BASE, seconds): channelling trigger, cadence set by the
///   channelling interval rounded to the frame, clamped by the triggered skill's cooldown.
///
/// `icdr` = `(1 + Σinc_CooldownRecovery/100) × Πmore_CooldownRecovery` (PoB2's `calcLib.mod`),
/// used as the trigger cooldown's divisor. Source-rate gating prefers the build layer's injected
/// `TriggerSourceRate` BASE (the trigger source skill's effective cast/attack rate, corresponding
/// to PoB2's EffectiveSourceRate); when not injected, falls back to the main skill's
/// `effective_action_rate` (placeholder semantics — the main skill isn't actually the trigger
/// source). The trigger rate is then multiplied by triggerChance at the end (hit/crit/explicit
/// trigger-chance conversion, PoB2 CalcTriggers.lua L715-777).
///
/// Both fields stay 0 with no `TriggerCooldownBase` / `CWCTriggerTime` mods (an ordinary build
/// with no trigger doesn't enter either branch, panel stays 0). **The build layer's
/// `calc_orchestrator` now injects `TriggeredSkillCooldown` + `TriggerCooldownBase` for built-in
/// triggers (`Triggered` / `InbuiltTrigger` main skills), and injects `TriggerSourceRate` when
/// there's a trigger-source skill in the group; CWC main skills get `CWCTriggerTime` +
/// `CWCAddsCastTime` injected.**
/// Source: docs/mechanics/reference/triggers.md §3 / §4.2; the Lane B integration_spec; PoB2 CalcTriggers.lua
/// L74-86 findTriggerSkill / L702-707 EffectiveSourceRate / L715-777 triggerChance;
/// CWCHandler L262-263 (finding 03-06: CWC goes through calcMultiSpellRotationImpact).
fn fill_trigger(env: &mut Env) {
    let db = &env.player.mod_db;
    let cfg = &env.cfg;
    if db.flag(cfg, super::trigger::EXTERNAL_EVENT) {
        let rate = external_event_rate(db, cfg);
        env.player.output.trigger_rate_cap = rate.trigger_rate_cap;
        env.player.output.skill_trigger_rate = rate.skill_trigger_rate;
        return;
    }

    let trigger_cd = db.sum_by_name(ModType::Base, cfg, &["TriggerCooldownBase"]);
    let triggered_cd = db.sum_by_name(ModType::Base, cfg, &["TriggeredSkillCooldown"]);
    let cwc_trigger_time = db.sum_by_name(ModType::Base, cfg, &["CWCTriggerTime"]);

    // The ICDR multiplier (CooldownRecovery INC/MORE folded together; defaults to 1.0, used as the trigger cooldown's divisor).
    let icdr = cooldown_recovery_multiplier(db, cfg);
    // Trigger source rate: PoB2's EffectiveSourceRate comes from the trigger source skill (the
    // HitSpeed/Speed of the skill matched by findTriggerSkill, CalcTriggers.lua L74-86/L702-707),
    // not the triggered main skill's own rate. The build layer runs a full sub-calculation for
    // the source skill (a minimal equivalent of GlobalCache), injecting the **post-calculation**
    // effective cast/attack rate as `TriggerSourceRate` BASE (fixes 14-G2: the source rate now
    // grows with attack-speed factors); when not injected (=0), falls back to the main skill's
    // `effective_action_rate` (backward compatible; the fallback value is only placeholder semantics).
    let injected_source_rate = db.sum_by_name(ModType::Base, cfg, &["TriggerSourceRate"]);
    let source_rate = if injected_source_rate > 0.0 {
        injected_source_rate
    } else {
        env.player.output.effective_action_rate
    };
    // The trigger source's hit/crit chance (`TriggerSourceStats`): the build layer's
    // sub-calculation result, injected as percentage BASE mods (0 = not injected, the fold-in is
    // skipped; on the triggerOnUse path, the injecting side doesn't inject a hit chance).
    let source_stats = TriggerSourceStats {
        action_rate: source_rate,
        hit_chance: db.sum_by_name(ModType::Base, cfg, &["TriggerSourceHitChance"]) / 100.0,
        crit_chance: db.sum_by_name(ModType::Base, cfg, &["TriggerSourceCritChance"]) / 100.0,
        ..Default::default()
    };
    let has_source_stats = source_stats.hit_chance > 0.0 || source_stats.crit_chance > 0.0;
    // triggerOnCrit (the CoC path): either a cfg condition (the legacy channel) or the build
    // layer's data-driven recognition injecting the `TriggerOnCrit` FLAG.
    let trigger_on_crit = cfg.condition("TriggerOnCrit") || db.flag(cfg, "TriggerOnCrit");
    // Trigger-chance conversion (PoB2 CalcTriggers.lua's defaultTriggerHandler L715-777):
    // defaults to 1.0 (=100%), only slows down when the attack source doesn't always hit /
    // triggerOnCrit / an explicit trigger chance <100%. When source stats are injected, prefers
    // the **source's** hit/crit (vendor :721/:748 read from GlobalCache source data); falls back
    // to the main skill's output convention when not injected.
    let trigger_chance = trigger_chance_multiplier(
        cfg,
        &env.player.output,
        has_source_stats.then_some(&source_stats),
        trigger_on_crit,
    );
    // Data-driven recognition of injected trigger context:
    // - `TriggerSourceGlobal` FLAG: vendor's skillFlags.globalTrigger — doesn't depend on the
    //   source rate, EffectiveSourceRate = TriggerRateCap (CalcTriggers.lua:705-707).
    // - `TriggerRateCapOverride` BASE: vendor's skillData.triggerRateCapOverride
    //   (e.g. The Hidden Blade = 2/s).
    // - `SkillIsTriggered` FLAG: gates a recognized trigger relationship with no cooldown data
    //   (vendor's triggerCD=nil → the simulation degenerates to pure source rate).
    let is_global = db.flag(cfg, "TriggerSourceGlobal");
    let rate_cap_override = db.sum_by_name(ModType::Base, cfg, &["TriggerRateCapOverride"]);
    let is_triggered_flagged = db.flag(cfg, "SkillIsTriggered");

    let mut trace = TraceGraph::new();

    if rate_cap_override > 0.0 {
        // Rate cap override: cap = override (vendor replaces the frame-rounded cap directly);
        // when global, the source rate equals the cap, otherwise min(cap, sourceRate); multiplied
        // by triggerChance at the end.
        let gated = if is_global {
            rate_cap_override
        } else {
            source_rate.min(rate_cap_override)
        };
        env.player.output.trigger_rate_cap = round(rate_cap_override);
        env.player.output.skill_trigger_rate = round(gated * trigger_chance);
    } else if trigger_cd > 0.0 {
        // Cooldown-gated: double-gated min(cap, sourceRate), then multiplied by triggerChance
        // (matches PoB2's calcMultiSpellRotationImpact single-skill steady state:
        // rate ≈ min(cap, sourceRate) × geometric(chance)).
        // Global triggers aren't gated by the source rate (passing source rate 0 makes resolve take the cap).
        let (tr, _) = resolve_trigger_rate_traced(
            trigger_cd,
            triggered_cd,
            icdr,
            if is_global { 0.0 } else { source_rate },
            cfg.constants.game().server_tick_seconds,
            &mut trace,
        );
        env.player.output.trigger_rate_cap = tr.trigger_rate_cap;
        env.player.output.skill_trigger_rate = round(tr.skill_trigger_rate * trigger_chance);
    } else if is_triggered_flagged && cwc_trigger_time <= 0.0 {
        // A recognized trigger relationship but no cooldown data: vendor's triggerCD/triggeredCD
        // are both empty → the trigger rate is driven purely by the source rate (no steady-state
        // rate semantics when global, stays 0). The cap panel stays 0 (no cooldown).
        if !is_global && source_rate > 0.0 {
            env.player.output.skill_trigger_rate = round(source_rate * trigger_chance);
        }
    } else if cwc_trigger_time > 0.0 {
        // CWC: a channelling trigger, clamped by the triggered skill's cooldown. adds_cast_time
        // is injected by the build layer via `CWCAddsCastTime` BASE (the triggered spell's
        // base_cast_time/cast_speed; 0 if none).
        let adds_cast_time = db.sum_by_name(ModType::Base, cfg, &["CWCAddsCastTime"]);
        let (cwc, _) = calc_cwc_trigger_rate_traced(
            cwc_trigger_time,
            triggered_cd,
            adds_cast_time,
            icdr,
            cfg.constants.game().server_tick_seconds,
            &mut trace,
        );
        env.player.output.trigger_rate_cap = cwc.trigger_rate_cap;
        // PoB2's CWCHandler (CalcTriggers.lua L262-263): cap = min(1/effCD, channellingRate),
        // then SkillTriggerRate = calcMultiSpellRotationImpact(triggeredSkills, channellingRate, 0).
        // The single-triggered-skill path (finding 03-06): feeds channelling_rate as the source
        // rate into a single-skill rotation, takes that skill's steady-state rate, then clamps it
        // by the cap. Splitting the rotation across multiple triggered skills is left to expand
        // once gem-link data is wired in.
        let rotation = calc_multi_spell_rotation(
            &[RotationSkill::new(cwc.effective_triggered_cd)],
            cwc.channelling_trigger_rate,
            cfg.constants.game().server_tick_seconds,
        );
        let rotated = rotation.rates.first().copied().unwrap_or(0.0);
        env.player.output.skill_trigger_rate = round(rotated.min(cwc.trigger_rate_cap));
    }
    // A missing event rate is distinct from an unlimited source. In
    // particular, resolve_trigger_rate treats a zero source as cap-limited.
    if db.flag(cfg, super::trigger::EVENT_RATE_UNMODELLED) {
        env.player.output.skill_trigger_rate = 0.0;
    }
}

/// GrantedEffectLevels sets the cooldown. The configured frequency counts
/// successful qualifying events, so the triggered hit's accuracy and weapon
/// speed must never adjust it. Zero (including an absent rate) stays zero.
pub(super) fn external_event_rate(db: &ModDb, cfg: &CalcConfig) -> super::trigger::TriggerRate {
    let base = |name| db.sum_by_name(ModType::Base, cfg, &[name]);
    let mut result = super::trigger::resolve_trigger_rate(
        base("TriggerCooldownBase"),
        base("TriggeredSkillCooldown"),
        cooldown_recovery_multiplier(db, cfg),
        0.0,
        cfg.constants.game().server_tick_seconds,
    );
    let interval_cap = base("TriggerRateCapOverride").max(0.0);
    if interval_cap > 0.0 {
        result.trigger_rate_cap = interval_cap;
    }
    let raw_moving = base("PressureMovingFraction");
    let moving = if raw_moving.is_finite() {
        raw_moving.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let source = if moving > 0.0 {
        // UniqueMountainsWake1: 250 ms stationary per stack, 200 ms moving
        // per use. Assume short alternating phases with no waste at 15 stacks.
        let pressure_rate = base("CrushingPressurePerSecond").max(0.0);
        (moving * interval_cap).min((1.0 - moving) * pressure_rate)
    } else {
        base("TriggerSourceRate").max(0.0)
    };
    result.skill_trigger_rate = if result.trigger_rate_cap > 0.0 {
        source.min(result.trigger_rate_cap)
    } else {
        source
    };
    result.skill_trigger_rate = round(result.skill_trigger_rate.max(0.0));
    result
}

/// The cooldown-recovery-rate multiplier (`CooldownRecovery` INC/MORE folded together):
/// `(1 + Σinc/100) × Πmore`.
///
/// Same semantics as `skill_mechanics::calc_cooldown`'s recovery_rate, but only takes the
/// INC/MORE multiplier for use as the trigger cooldown's divisor (doesn't handle Base/Override —
/// the trigger gem's cooldown is given by the gem data). Defaults to 1.0 (no bonus).
fn cooldown_recovery_multiplier(db: &ModDb, cfg: &CalcConfig) -> f64 {
    let names = ["CooldownRecovery"];
    let inc = db.sum_by_name(ModType::Inc, cfg, &names);
    let more = db.more_by_name(cfg, &names);
    ((1.0 + inc / 100.0) * more).max(f64::EPSILON)
}

/// The trigger-chance multiplier (fraction, 0.0-1.0): ports PoB2 `CalcTriggers.lua`
/// `defaultTriggerHandler`'s triggerChance (L715-777).
///
/// - **Source hit rate**: when the build layer injects trigger-source sub-calculation stats,
///   multiplies by the **source's** hit rate (vendor :721 `GlobalCache.cachedData[uuid].HitChance`
///   — folds in the source skill's hit chance, not the triggered main skill's); when not
///   injected, falls back to the legacy convention — when the trigger source is an attack skill
///   (`cfg.is_attack()`, matching L720's `source.skillTypes[Melee] or [Attack]`) and its hit rate
///   ≠ 100%, multiplies by `output.hit_chance` (a main-skill approximation).
/// - **triggerOnCrit crit rate**: when either the `cfg` condition `TriggerOnCrit` (the legacy
///   channel) or the build layer's data-driven recognition injects the FLAG, multiplies by the
///   source's crit rate (takes the **source's** crit when source stats are injected, vendor
///   :748; falls back to `output.crit_chance` when not injected, matching L743-767).
/// - **Explicit trigger chance**: when `cfg.multipliers["TriggerChance"]` (a percentage, injected
///   by the build layer) is <100%, multiplies by its `/100` (matching L772-776). **Uses `.get()`
///   to distinguish "not injected" from "injected as 0" — `cfg.multiplier()`'s default return of
///   0.0 would wrongly treat "not injected" as a 0% chance.**
///
/// Returns 1.0 with no trigger context injected at all (matching legacy output). `hit_chance`/`crit_chance`
/// in `output` / `TriggerSourceStats` are already fractions, so they can be multiplied directly.
fn trigger_chance_multiplier(
    cfg: &CalcConfig,
    output: &OutputTable,
    source_stats: Option<&TriggerSourceStats>,
    trigger_on_crit: bool,
) -> f64 {
    let mut chance = 1.0_f64;
    match source_stats {
        // Source sub-calculation stats are present → hit/crit folding uses the source's
        // convention entirely (contract 4).
        Some(stats) => {
            chance *= stats.chance_multiplier(trigger_on_crit);
        }
        // Legacy fallback: main-skill output approximation (only folds in hit for an attack cfg).
        None => {
            if cfg.is_attack() && output.hit_chance < 1.0 {
                chance *= output.hit_chance.clamp(0.0, 1.0);
            }
            if trigger_on_crit && output.crit_chance < 1.0 {
                chance *= output.crit_chance.clamp(0.0, 1.0);
            }
        }
    }
    if let Some(pct) = cfg.multiplier_if_set("TriggerChance")
        && pct < 100.0
    {
        chance *= (pct / 100.0).clamp(0.0, 1.0);
    }
    chance.clamp(0.0, 1.0)
}

/// Skill mechanics fill (Lane C): AoE radius / projectile count / cooldown / resource cost.
///
/// These mechanics depend on skill base parameters (base radius / base cooldown / base cost);
/// `Actor` doesn't have corresponding fields yet (the Build layer's injection is pending), so the
/// base values are read from BASE mods on the player's `mod_db`:
/// - `SkillAreaRadiusBase` / `SkillCooldownBase` / `SkillManaCostBase` /
///   `SkillLifeCostBase` / `SkillSpiritReservationBase` (with no mod present, that item is
///   skipped and the output stays 0).
///
/// This avoids changing `Actor`/`Env` (avoiding a field ripple across lane-shared files), while
/// letting builds that have these base parameters (injected via item/gem BASE mods) go through
/// the full aggregation pipeline. Turning the base parameters into proper fields as skill-gem
/// data gets wired in is deferred to the Build layer.
fn fill_skill_mechanics(env: &mut Env) {
    let db = &env.player.mod_db;
    let cfg = &env.cfg;

    // Projectile count: always computed (with no projectile mods, calc_projectile_count uses
    // base=0 → count=0). Only written to the panel when a projectile source is present
    // (base_count > 0), avoiding wrongly tagging a non-projectile skill with a non-zero value.
    let proj = calc_projectile_count(db, cfg);
    if proj.base_count > 0.0 {
        env.player.output.projectile_count = proj.projectile_count;
    }
    if !db.flag(cfg, "NoAdditionalProjectiles") {
        let projectile_attack = (ModFlags::ATTACK | ModFlags::PROJECTILE).is_subset_of(cfg.flags);
        let hand = projectile_attack.then(|| main_hand_scope(env)).flatten();
        let attack_cfg = hand.as_ref().map_or(cfg, |(cfg, _)| cfg);
        let chance = db.sum_by_name(ModType::Base, attack_cfg, &["DoubleProjectileChance"]);
        if chance > 0.0 {
            env.player.output.double_projectile_chance = chance.min(100.0);
        }
    }
    let branch_chance = db.sum_by_name(ModType::Base, cfg, &["AdditionalFissureBranchChance"]);
    env.player.output.additional_fissure_chance = db
        .sum_by_name(ModType::Base, cfg, &["AdditionalFissureChance"])
        .max(0.0)
        + db.sum_by_name(ModType::Base, cfg, &["OrdinaryAdditionalFissureChance"])
            .clamp(0.0, 100.0);
    if branch_chance > 0.0 {
        env.player.output.additional_fissure_branch_chance = branch_chance;
    }
    if cfg.flags.intersects(ModFlags::PROJECTILE) || proj.base_count > 0.0 {
        let projectile_speed = ["ProjectileSpeed"];
        env.player.output.projectile_speed_mod = (1.0
            + db.sum_by_name(ModType::Inc, cfg, &projectile_speed) / 100.0)
            * db.more_by_name(cfg, &projectile_speed);
    }

    let requirements = super::skill_mechanics::attribute_requirements(db, cfg);
    [
        env.player.output.req_str,
        env.player.output.req_dex,
        env.player.output.req_int,
    ] = requirements;
    let timings = super::skill_mechanics::skill_timings(
        db,
        cfg,
        if env.player.base.action_rate > 0.0 {
            1.0 / env.player.base.action_rate
        } else {
            0.0
        },
    );
    env.player.output.total_totem_placement_time = timings.totem;
    env.player.output.trap_throwing_time = timings.trap;
    env.player.output.trap_throw_count = timings.trap_count;
    env.player.output.mine_laying_time = timings.mine;
    env.player.output.mine_throw_count = timings.mine_count;
    env.player.output.warcry_cast_time = timings.warcry;
    env.player.output.channel_time = timings.channel;
    let behaviors = super::skill_mechanics::projectile_behavior_counts(db, &env.enemy.mod_db, cfg);
    env.player.output.pierce_count = behaviors.pierce;
    env.player.output.fork_count = behaviors.fork;
    env.player.output.chain_max = behaviors.chain;
    env.player.output.split_count = behaviors.split;
    env.player.output.bounce_count = behaviors.bounce;
    env.player.output.terrain_chain_chance = behaviors.terrain_chain_chance;
    env.player.output.detonation_time = super::skill_mechanics::calc_detonation_time(db, cfg);
    env.player.output.melee_strike_range = super::skill_mechanics::calc_melee_strike_range(env);

    let durations = super::skill_mechanics::skill_durations(db, &env.enemy.mod_db, cfg);
    env.player.output.duration = durations.primary;
    env.player.output.curse_never_expires = super::skill_mechanics::curse_never_expires(db, cfg);
    env.player.output.duration_secondary = durations.secondary;
    env.player.output.aura_duration = durations.aura;
    env.player.output.reserve_duration = durations.reservation;

    // Area scaling is defined even when the skill has no known base radius.
    // Only the radius itself remains zero without SkillAreaRadiusBase.
    let base_radius = db.sum_by_name(ModType::Base, cfg, &["SkillAreaRadiusBase"]);
    let extra = db.sum_by_name(ModType::Base, cfg, &["SkillAreaRadiusExtra"]);
    let aoe = calc_aoe(db, cfg, base_radius, extra);
    env.player.output.aoe_area_mod = aoe.area_mod;
    if base_radius > 0.0 {
        env.player.output.aoe_radius = aoe.radius;
    }
    if !cfg.skip_slam_aftershocks && cfg.skill_types_contain(SkillTypes::ATTACK | SkillTypes::SLAM)
    {
        let shock = super::skill_mechanics::calc_aftershock_aoe(db, cfg, base_radius, extra);
        env.player.output.aftershock_area_mod = shock.area_mod;
        env.player.output.aftershock_radius = shock.radius;
    }

    // Cooldown: needs the skill's base cooldown (SkillCooldownBase or CooldownRecovery BASE, seconds). Skipped if absent.
    let base_cd = db.sum_by_name(ModType::Base, cfg, &["SkillCooldownBase"]);
    let extra_cd = db.sum_by_name(ModType::Base, cfg, &["CooldownRecovery"]);
    if let Some(cd) = super::skill_mechanics::socketed_grenade_cooldown(db, cfg) {
        env.player.output.cooldown = cd;
        if cd > 0.0 {
            env.player.output.cooldown_stored_uses = db
                .sum_by_name(ModType::Base, cfg, &["SkillStoredUsesBase"])
                .max(1.0) as u32
                + db.sum_by_name(ModType::Base, cfg, &["AdditionalCooldownUses"]) as u32;
        }
    } else if base_cd > 0.0 || extra_cd > 0.0 {
        let stored = db
            .sum_by_name(ModType::Base, cfg, &["SkillStoredUsesBase"])
            .max(1.0) as u32;
        let cd = calc_cooldown(db, cfg, base_cd, stored);
        env.player.output.cooldown = cd.cooldown;
        env.player.output.cooldown_stored_uses = cd.stored_uses;
    }

    let out = &mut env.player.output;
    if cfg.condition("CrossbowGrenadeSpendsCooldownPerProjectile")
        && !db.flag(cfg, "CooldownBypass")
        && out.cooldown > 0.0
        && out.cooldown.is_finite()
    {
        // One naturally recovered cooldown use funds one launch, regardless of stock.
        out.grenade_recharge_rate = Some(out.cooldown.recip());
        // The generic projectile display rounds an expected count. It cannot say
        // how many launches a proc requests, or whether a redirected extra fires.
        if out.projectile_count > 0.0
            && ![
                "AdditionalProjectilesAddChainsInstead",
                "AdditionalProjectilesAddSplitsInstead",
                "AdditionalProjectilesAddBouncesInstead",
            ]
            .iter()
            .any(|name| db.flag(cfg, name))
            && [
                "TwoAdditionalProjectilesChance",
                "SurpassingProjectileChance",
            ]
            .iter()
            .all(|name| db.sum_by_name(ModType::Base, cfg, &[*name]) == 0.0)
        {
            out.grenades_from_full_stock = Some(
                out.projectile_count
                    .min(f64::from(out.cooldown_stored_uses)),
            );
        }
    }

    // Cost: each resource needs a base cost, its own or one moved to it; one
    // without stays 0.
    let costs = crate::calc::skill_mechanics::skill_costs(db, cfg);
    env.player.output.mana_cost = costs.mana;
    env.player.output.life_cost = costs.life;
    let base_sr = db.sum_by_name(ModType::Base, cfg, &["SkillSpiritReservationBase"]);
    if base_sr > 0.0 {
        env.player.output.spirit_reserved = calc_spirit_reservation(db, cfg, base_sr).final_cost;
    }
    // Skills that reserve a share of the pool (Companions): the shares add
    // up, and the pool reserves that share of itself, rounded up.
    let share = db.sum_by_name(ModType::Base, cfg, &["SkillSpiritReservationPercent"]);
    if share > 0.0 {
        let pool = crate::calc::defence_panels::calc_spirit_pool(db, cfg);
        env.player.output.spirit_reserved += (pool * share / 100.0).ceil();
    }
}

/// The ailment calculation context for a single pass (a subset of vendor's per-pass `output`
/// surface: the Stored family + that pass's crit/hit/rate).
///
/// - Attack skills: one ctx per hand sub-table (vendor's per-hand passList);
/// - Spells/old entry points: a single "Skill" pass, with the Stored family coming from
///   offence's merged output (captured by perform).
struct AilmentPassCtx {
    /// The weapon hand of this pass (`Single` for the skill pass).
    hand: crate::HandTag,
    ranges: Vec<StoredDamageRange>,
    /// This pass's crit rate (fraction).
    crit_chance: f64,
    /// This pass's hit rate (fraction).
    hit_chance: f64,
    /// This pass's hit rate (actions/s; a single pass uses the top-level effective rate —
    /// includes the server-tick cap and crossbow-reload conversion; dual-wield per-hand uses
    /// each hand's Speed).
    speed: f64,
    /// Cached `dps_end_factors().hit_rate_multiplier.max(0.0)` for this pass's hand.
    hit_rate_mult: f64,
}

impl AilmentPassCtx {
    fn source(
        &self,
        (hit, crit): (f64, f64),
        crit_chance: f64,
        never_from_crit: bool,
    ) -> AilmentSource {
        // The Stored critical leg already includes the real crit damage.
        AilmentSource {
            hit_avg: hit,
            crit_avg: if never_from_crit { hit } else { crit },
            crit_chance: if never_from_crit { 0.0 } else { crit_chance },
        }
    }
}

/// One damaging ailment's result for a single pass (the input surface for CHANCE_AILMENT's cross-hand merge).
struct AilmentPassResult {
    dps: f64,
    stacked_dps: f64,
    /// The panel's `*_active_stacks`: the raw estimate when available (can be > max, an SP
    /// signal), otherwise falls back to the max_stacks upper bound (the legacy convention).
    active_stacks_panel: f64,
    /// The raw stacking estimate (0 = signal missing); CHANCE_AILMENT's `stacks` input.
    stacks_estimate: f64,
    max_stacks: f64,
    hand: crate::HandTag,
    /// What this pass computed with, for the displayed steps.
    terms: AilmentTerms,
    /// The source hit of `terms` by damage type.
    source_parts: Vec<super::AilmentSourcePart>,
}

/// The complete vendor pipeline for a single ailment on a single pass:
///
/// 1. Stored-family 50%-roll probe (`:4833-4857` + `:5125`) → the chance to apply (chance-derived/intrinsic);
/// 2. The active-stack estimate (`ailmentStacks`, `:5046-5053`) → StackPotential (`:5096`);
/// 3. Over-stacking crit amplification (`:5144`) + the RollAverage high-end bias (`:5101-5108`);
/// 4. Recompute the source at the high roll → `calcAilmentDamage`'s crit-weighted baseVal
///    (`:4904-4918`) × percentBase × AilmentMagnitude (`:5145-5146`) × effMult (`:5149-5186`);
/// 5. **The uptime convention** (`:5189-5193`): `DPS = baseVal × effectMod × rateMod ×
///    min(ailmentStacks, maxStacks) × effMult` — the chance to apply only enters through
///    ailmentStacks (uptime), it isn't multiplied into DPS directly. When the estimate's signal
///    is missing (no rate, a pure single-hit build), falls back to the old conservative
///    `chance × magnitude` convention + the full-stacks upper bound (backward compatible).
#[expect(
    clippy::too_many_arguments,
    reason = "internal per-pass damaging ailment helper mirroring pass context and actor inputs"
)]
fn damaging_ailment_for_pass(
    kind: AilmentType,
    ctx: &AilmentPassCtx,
    speed: f64,
    player: &ModDb,
    enemy: &ModDb,
    cfg: &CalcConfig,
    threshold: f64,
    never_from_crit: bool,
    sustained: Option<super::ailment::ApplicationChance>,
    trace: &mut TraceGraph,
) -> Option<AilmentPassResult> {
    let (name, cannot_flag) = match kind {
        AilmentType::Bleed => ("Bleed", "CannotBleed"),
        AilmentType::Ignite => ("Ignite", "CannotIgnite"),
        AilmentType::Poison => ("Poison", "CannotPoison"),
        _ => return None,
    };
    if player.flag(cfg, cannot_flag) {
        return None;
    }
    // Pass 1 (50% roll, bare crit): the chance to apply + duration → the active-stack estimate.
    let (hit50, crit50) = stored_source_at_roll(kind, &ctx.ranges, player, cfg, 50.0);
    if hit50 <= 0.0 && crit50 <= 0.0 {
        return None;
    }
    let probe = ctx.source((hit50, crit50), ctx.crit_chance, never_from_crit);
    let run = |source: &AilmentSource, trace: &mut TraceGraph| match kind {
        AilmentType::Bleed => bleed_traced(source, player, enemy, cfg, trace),
        AilmentType::Ignite if let Some(chance) = sustained => {
            super::ailment::ignite_from_application(source, player, enemy, cfg, chance, trace)
        }
        AilmentType::Ignite => ignite_traced(source, player, enemy, cfg, threshold, trace),
        AilmentType::Poison => poison_traced(source, player, enemy, cfg, trace),
        _ => unreachable!("damaging ailment only"),
    };
    let (probe_out, _) = run(&probe, trace);
    // A prohibited or zero-chance ailment has no active instance. Do not turn
    // it into the missing-rate fallback's assumed maximum stack count.
    if probe_out.chance == 0.0 {
        return None;
    }
    // Stacking mods use the ailment-scoped cfg (vendor :5024's cfg = that ailment's dotCfg).
    let scoped_cfg = super::ailment::ailment_scoped_cfg(cfg, kind);
    // How long an instance lasts: its duration, stretched by how slowly
    // effects on the enemy expire (Temporal Chains), and shortened by
    // "Damaging Ailments deal damage #% faster" — the same damage in less
    // time, so fewer instances are active at once.
    let rate = ailment_rate_mod(player, enemy, cfg, name);
    let duration_before_rate = ailment_duration_terms(kind, player, Some(enemy), cfg)
        .map_or_default(|t| round(t.value().max(0.0)));
    let duration = duration_before_rate * debuff_duration_mult(enemy, cfg)
        / if rate > 0.0 { rate } else { 1.0 };
    let stack = resolve_stack_config(
        player,
        &scoped_cfg,
        name,
        ctx.hit_chance,
        probe_out.chance,
        duration,
        speed,
    );
    let sp = stack_potential(&stack);
    if dbg_env!("POBR_DBG_AILMENT").is_some() {
        eprintln!(
            "[POBR_AILMENT] {name}: hit50={hit50:.2} crit50={crit50:.2} probe_chance={:.4} duration={:.4} speed={:.4} hit_chance={:.4} active={:.4} max={:?} sp={sp:.4}",
            probe_out.chance,
            duration,
            speed,
            ctx.hit_chance,
            stack.active_stacks,
            stack.max_stacks,
        );
    }
    let ailment_crit = ailment_crit_chance(ctx.crit_chance, sp);
    let roll = roll_average(&stack);
    // Pass 2: the high-roll source + over-stacking crit → the final magnitude.
    let rolled = stored_source_at_roll(kind, &ctx.ranges, player, cfg, roll);
    let source = ctx.source(rolled, ailment_crit, never_from_crit);
    let (hit_rolled, crit_rolled) = rolled;
    let (out, _) = run(&source, trace);
    if dbg_env!("POBR_DBG_AILMENT").is_some() {
        eprintln!(
            "[POBR_AILMENT] {name}: roll={roll:.2} hit_rolled={hit_rolled:.2} crit_rolled={crit_rolled:.2} ailment_crit={ailment_crit:.4} chance={:.4} eff_mult={:.4} magnitude_dps={:.4} duration={:.4}",
            out.chance, out.eff_mult, out.magnitude_dps, out.duration_secs,
        );
    }

    let (per_second_pct, magnitude_inc, magnitude_more) =
        super::ailment::magnitude_scaling(kind, player, cfg);
    let effect = ailment_effect_mod(player, &scoped_cfg);
    let cap = cfg.constants.game().dot_dps_cap;
    let terms = AilmentTerms {
        source_hit: source.hit_avg,
        source_crit: source.crit_avg,
        damage_roll: roll,
        crit_share: source.crit_chance,
        source_damage: out.source_damage,
        per_second_pct,
        magnitude_inc,
        magnitude_more,
        enemy: out.eff_mult,
        magnitude_dps: out.magnitude_dps,
        expected_dps: out.expected_dps,
        apply_chance: probe_out.chance,
        prior_flammability: sustained.map_or(0.0, |chance| chance.prior_flammability),
        application_source_damage: probe_out.source_damage,
        apply_chance_rolled: out.chance,
        hit_chance: ctx.hit_chance,
        duration,
        duration_before_rate,
        stack_potential: sp,
        hits_per_second: speed,
        base_duration: super::ailment::resolved_ailment_base_duration(kind, player, cfg)
            .unwrap_or(0.0),
        enemy_duration: debuff_duration_mult(enemy, cfg),
        stacks: stack.active_stacks,
        max_stacks: stack.displayed_max(),
        effect,
        rate,
        cap,
        dps: 0.0,
    };
    // The crit column follows the source: without crit-applied ailments it
    // is the non-critical hit.
    let source_parts: Vec<_> =
        super::ailment::stored_source_parts_at_roll(kind, &ctx.ranges, player, cfg, roll)
            .into_iter()
            .map(|part| super::AilmentSourcePart {
                crit: if never_from_crit { part.hit } else { part.crit },
                ..part
            })
            .collect();

    if stack.active_stacks > 0.0 {
        // vendor's uptime convention (`:5189-5193`): activeAilments = min(stacks, max).
        // magnitude_dps already includes percentBase × AilmentMagnitude × effMult;
        // finalize adds effectMod × rateMod + DotDpsCap.
        let active_ailments = stack.active();
        let dps = finalize_ailment_dps(out.magnitude_dps * active_ailments, effect, rate, cap);
        Some(AilmentPassResult {
            dps,
            // vendor's `Total<Ailment>DPS = <Ailment>DPS` (`:5238-5242`, stacking is already
            // folded into activeAilments) — the stacked value and the single value are the same.
            stacked_dps: dps,
            active_stacks_panel: stack.active_stacks,
            stacks_estimate: stack.active_stacks,
            max_stacks: stack.displayed_max(),
            hand: ctx.hand,
            terms: AilmentTerms { dps, ..terms },
            source_parts,
        })
    } else {
        // Fallback when the signal is missing (the old convention): `chance × magnitude`,
        // stacking uses the full-stacks upper bound.
        let dps = finalize_ailment_dps(out.expected_dps, effect, rate, cap);
        let (stacked, _) = stacking_ailment_dps_traced(dps, &stack, kind, trace);
        Some(AilmentPassResult {
            dps,
            stacked_dps: apply_dot_dps_cap(stacked, cap),
            active_stacks_panel: active_stacks_of(&stack),
            stacks_estimate: 0.0,
            max_stacks: stack.displayed_max(),
            hand: ctx.hand,
            terms: AilmentTerms { dps, ..terms },
            source_parts,
        })
    }
}

/// Merges the ailment result from the MH/OH dual pass (vendor's combineStat `CHANCE_AILMENT`,
/// `:2498-2533` + `:5738`). A single pass passes straight through; the dual pass computes
/// `max×s + min×(1−s)`, `s = min(1, stacks/max)`. The last element is the merge of the two
/// passes' DPS (`None` for a single pass).
fn merge_ailment_passes(
    results: &[AilmentPassResult],
) -> Option<(f64, f64, f64, f64, Option<HandAilmentMerge>)> {
    match results {
        [] => None,
        [only] => Some((
            only.dps,
            only.stacked_dps,
            only.active_stacks_panel,
            only.max_stacks,
            None,
        )),
        [a, b, ..] => {
            let stacks = a.stacks_estimate.max(b.stacks_estimate);
            // local_hits_with_this_weapon_ignore_poison_limit bypasses the
            // cap only for that weapon. Its poisons coexist with the other
            // hand's (still capped) contribution, rather than competing for
            // the strongest instance across both hands.
            let independent = a.max_stacks == 0.0 || b.max_stacks == 0.0;
            let max_stacks = if independent {
                0.0
            } else {
                a.max_stacks.max(b.max_stacks)
            };
            let merge = if independent {
                HandAilmentMerge::independent(a.dps, b.dps, a.terms.cap)
            } else {
                HandAilmentMerge::new(a.dps, b.dps, stacks, max_stacks)
            };
            let stacked = if independent {
                HandAilmentMerge::independent(a.stacked_dps, b.stacked_dps, a.terms.cap).dps()
            } else {
                merge_hand_ailment_dps(a.stacked_dps, b.stacked_dps, stacks, max_stacks)
            };
            Some((
                merge.dps(),
                stacked,
                if independent {
                    a.active_stacks_panel + b.active_stacks_panel
                } else {
                    a.active_stacks_panel.max(b.active_stacks_panel)
                },
                max_stacks,
                Some(merge),
            ))
        }
    }
}

/// Ailment fill: damaging ailments (bleed/ignite/poison) go through the Stored-family per-pass
/// pipeline — the source hit is read from vendor's `Stored<Type>{Hit,Crit}{Min,Max}`
/// (pre-resist, includes allMult, with the crit leg aggregated for real ×CritMultiplier),
/// computed once per hand pass and merged via CHANCE_AILMENT; with no hand output (a spell's
/// single "Skill" pass) it falls back to the same Stored family from offence's merged output.
///
/// Non-damaging ailments (chill/shock/poise buildup) still use the non-crit component
/// approximation (vendor's other family, `HitAverage/CritAverage` input — a separate, independent gap).
///
/// The enemy ailment threshold uses a monster-level lookup table × the `EnemyAilmentThreshold`
/// mod. Chance-derived ailments (ignite/shock) consume the threshold; intrinsic-chance ailments
/// (bleed/poison) consume `BleedChance`/`PoisonChance`.
/// Projectile speed → projectile damage conversion (vendor CalcOffence.lua:840-845): when the
/// `ProjectileSpeedAppliesToProjectileDamage` flag (Projectile Acceleration III's implicit stat
/// `projectile_speed_additive_modifiers_also_apply_to_projectile_damage`,
/// SkillStatMap.lua:888) is active, each INC `ProjectileSpeed` mod is copied as a `Damage` INC:
/// - flags are **replaced wholesale** with Projectile (vendor `NewMod(..., ModFlag.Projectile, ...)`),
///   keyword_flags / tags / source / origin pass through unchanged (`unpack(mod)`);
/// - vendor's Tabulate uses an **empty cfg** (`{ }`) → source mods with flags set (e.g. scoped
///   `for Spell Skills`) don't participate in the conversion; here that's filtered by the same
///   convention, requiring `flags == NONE`;
/// - idempotent: skipped if an equal-valued Damage+Projectile copy from the same source already
///   exists (a defense against repeated perform calls).
fn apply_projectile_speed_to_damage(env: &mut Env) {
    // The projectile variant (vendor :840-845): Tabulate's empty cfg → source mod flags == NONE;
    // the copy's flags = Projectile.
    copy_projectile_speed_as_damage(
        env,
        "ProjectileSpeedAppliesToProjectileDamage",
        ModFlags::NONE,
        ModFlags::PROJECTILE,
    );
    // The bow variant (vendor CalcOffence.lua:796-802, the tree notable "Feathered Fletching"):
    // Tabulate `{ flags = ModFlag.Bow }` → source mod flags ⊆ Bow (both unflagged and
    // Bow-scoped mods participate); the copy's flags are **replaced wholesale** with Bow|Hit
    // (vendor `NewMod(..., bor(ModFlag.Bow, ModFlag.Hit), ...)`).
    copy_projectile_speed_as_damage(
        env,
        "ProjectileSpeedAppliesToBowDamage",
        ModFlags::BOW,
        ModFlags::BOW | ModFlags::HIT,
    );
}

/// The copy kernel for a single "projectile speed → damage" flag variant (vendor's Tabulate +
/// NewMod shape): `source_subset` = Tabulate cfg's flags (the source mod's flags must be a
/// subset of it, matching vendor's ModList matching semantics); `target_flags` = the flags the
/// copy is replaced with wholesale. keyword_flags / tags / source / origin pass through
/// unchanged (`unpack(mod)`); idempotent: skipped if an equal-valued copy from the same source
/// already exists (a defense against repeated perform calls).
fn copy_projectile_speed_as_damage(
    env: &mut Env,
    flag: &str,
    source_subset: ModFlags,
    target_flags: ModFlags,
) {
    if !env.player.mod_db.flag(&env.cfg, flag) {
        return;
    }
    let copies: Vec<crate::Modifier> = env
        .player
        .mod_db
        .named("ProjectileSpeed")
        .filter(|m| m.mod_type == ModType::Inc && m.flags.is_subset_of(source_subset))
        .map(|m| {
            let mut copy = m.clone();
            copy.name = ModName::from("Damage");
            copy.flags = target_flags;
            copy
        })
        .collect();
    if copies.is_empty() {
        return;
    }
    // Idempotency guard: skips injection if an equal-valued copy already exists (repeated call).
    let existing: Vec<crate::Modifier> = env
        .player
        .mod_db
        .named("Damage")
        .filter(|m| m.flags == target_flags)
        .cloned()
        .collect();
    let fresh: Vec<crate::Modifier> = copies
        .into_iter()
        .filter(|c| !existing.iter().any(|e| e == c))
        .collect();
    env.player.mod_db.add_list(fresh);
}

pub(super) fn no_trigger_events(env: &Env) -> bool {
    super::dark_effigy::has_no_target(env)
        || env.player.output.effective_action_rate == 0.0
            && (env.player.output.energy_trigger.is_some()
                || env
                    .player
                    .mod_db
                    .flag(&env.cfg, super::trigger::EXTERNAL_EVENT)
                || env
                    .player
                    .mod_db
                    .flag(&env.cfg, super::trigger::EVENT_RATE_UNMODELLED))
}

fn fill_ailments(env: &mut Env, fallback_ranges: &[StoredDamageRange]) {
    env.player.output.enemy_ailment_threshold =
        enemy_ailment_threshold_effective(&env.enemy.mod_db, &env.cfg, env.enemy.level);
    if no_trigger_events(env) {
        return;
    }
    let cfg = &env.cfg;

    let crit_mult = if env.player.output.crit_multiplier > 0.0 {
        env.player.output.crit_multiplier
    } else {
        1.0
    };
    let crit_chance = env.player.output.crit_chance;
    let never_from_crit = env.player.mod_db.flag(cfg, "AilmentsAreNeverFromCrit");

    // The panel signals needed for the active-stack estimate (PoB2's
    // `ailmentStacks = hitChance × applyChance × duration × speed`). `output.hit_chance` is
    // already a fraction; the hit rate is taken from the effective action rate already written
    // by fill_mechanics (0 if there's no rate).
    let hit_chance_frac = env.player.output.hit_chance.clamp(0.0, 1.0);
    let hit_speed = env.player.output.effective_action_rate.max(0.0);
    // vendor :3878 folds the `DPS` factor into `skillData.dpsMultiplier` before the ailment
    // section, so :5046's `ailmentStacks` picks it up too (e.g. Payload's second detonation
    // ×1.5). PoBR uses the same source as TotalDPS, taking `dps_end_factors().hit_rate_multiplier`
    // (the root cause of deadeye's ignite-dot 0.69x underestimate — stacks were missing the
    // ×1.5). quantity_multiplier doesn't participate (vendor only multiplies it in at the very
    // end of TotalDPS).
    // Reuse the offence scopes, including each hand's weapon flags. Explicitly
    // clear the opposite hand (and both for spells) before querying local mods.
    let scopes: Vec<_> = pass_scopes(env)
        .into_iter()
        .map(|(hand, scope, _)| {
            let hand = if hand == crate::HandTag::Single && !env.hand_sources.is_empty() {
                crate::HandTag::MainHand
            } else {
                hand
            };
            let scope = scope
                .with_condition("MainHandAttack", hand == crate::HandTag::MainHand)
                .with_condition("OffHandAttack", hand == crate::HandTag::OffHand);
            (hand, scope)
        })
        .collect();
    let hand_hit_rate_mult = |hand: crate::HandTag| -> f64 {
        let pass_cfg = scopes
            .iter()
            .find(|(h, _)| *h == hand)
            .map_or(cfg, |(_, scope)| scope);
        super::scaled_damage::dps_end_factors(&env.player.mod_db, pass_cfg, None)
            .hit_rate_multiplier
            .max(0.0)
    };

    // The pass contexts (cloned up front to avoid a borrow conflict with the output writes below).
    let passes: Vec<AilmentPassCtx> = {
        let out = &env.player.output;
        let hands: Vec<_> = out.main_hand.iter().chain(out.off_hand.iter()).collect();
        match hands.len() {
            // speed is uniformly folded into ailment_dps_mult (vendor :3880
            // `hitRate = HitChance × Speed × dpsMultiplier`; ctx.speed only feeds the stacking
            // estimate).
            0 => {
                let hit_rate_mult = hand_hit_rate_mult(crate::HandTag::Single);
                vec![AilmentPassCtx {
                    hand: crate::HandTag::Single,
                    ranges: fallback_ranges.to_vec(),
                    crit_chance,
                    hit_chance: hit_chance_frac,
                    speed: hit_speed * hit_rate_mult,
                    hit_rate_mult,
                }]
            }
            // Single hand (passes straight through via OR): rate/hit use the top-level effective
            // values (includes the tick cap / reload conversion).
            1 => {
                let hand = if out.main_hand.is_some() {
                    crate::HandTag::MainHand
                } else {
                    crate::HandTag::OffHand
                };
                let hit_rate_mult = hand_hit_rate_mult(hand);
                vec![AilmentPassCtx {
                    hand,
                    ranges: hands[0].stored_ranges.clone(),
                    crit_chance: hands[0].crit_chance,
                    hit_chance: hit_chance_frac,
                    speed: hit_speed * hit_rate_mult,
                    hit_rate_mult,
                }]
            }
            _ => hands
                .iter()
                .zip([crate::HandTag::MainHand, crate::HandTag::OffHand])
                .map(|(hand, tag)| {
                    let hit_rate_mult = hand_hit_rate_mult(tag);
                    AilmentPassCtx {
                        hand: tag,
                        ranges: hand.stored_ranges.clone(),
                        crit_chance: hand.crit_chance,
                        hit_chance: hand.hit_chance.clamp(0.0, 1.0),
                        speed: hand.speed.max(0.0) * hit_rate_mult,
                        hit_rate_mult,
                    }
                })
                .collect(),
        }
    };

    let player = &env.player.mod_db;
    let enemy = &env.enemy.mod_db;
    let has_unlimited_poison = scopes
        .iter()
        .any(|(_, scope)| player.flag(scope, "PoisonStacksUnlimited"));

    // The enemy ailment threshold (a monster-level lookup table × the EnemyAilmentThreshold mod);
    // falls back to the bare table with no enemy config.
    let threshold = enemy_ailment_threshold_effective(enemy, cfg, env.enemy.level);
    // The enemy poise threshold (used by freeze/electrocute poise buildup; parallels the ailment
    // threshold, includes flooring).
    let poise_thr = enemy_poise_threshold_effective(enemy, cfg, env.enemy.level);

    // A temporary graph for the trace and this step's aggregation attribution, kept outside
    // player.breakdown: writing the output fields is enough here; the complete trace is
    // consolidated by the traced offence/attribution path (this function builds and retains the
    // contribution-node topology).
    let mut trace = TraceGraph::new();
    let mut ailment_terms = Vec::new();

    let poison_without_hit = player.flag(cfg, "PoisonWithoutHit");
    let scoped_passes: Vec<_> = passes
        .iter()
        .filter_map(|ctx| {
            let pass_cfg = &scopes.iter().find(|(hand, _)| *hand == ctx.hand)?.1;
            let cadence_rate = pass_cfg
                .hand_cadence
                .as_deref()
                .map(|cadence| cadence.dps_rate.max(0.0) * ctx.hit_rate_mult);
            Some((ctx, pass_cfg, cadence_rate))
        })
        .collect();
    // Damaging ailments: bleed / ignite / poison (Stored-family per-pass + CHANCE_AILMENT merge)
    for kind in [AilmentType::Bleed, AilmentType::Ignite, AilmentType::Poison] {
        if poison_without_hit && kind != AilmentType::Poison {
            continue;
        }
        let history: Vec<_> = if kind == AilmentType::Ignite
            && scoped_passes
                .iter()
                .any(|(_, scope, _)| scope.condition("SustainedFlammability"))
        {
            let simultaneous = env.double_hits_when_dual_wielding
                || player.flag(cfg, super::hand_pass::SIMULTANEOUS_DUAL_WIELD_ATTACK);
            let hand_share = if simultaneous { 1.0 } else { 0.5 };
            scoped_passes
                .iter()
                .map(|&(ctx, scope, cadence_rate)| {
                    if player.flag(scope, "CannotIgnite") {
                        return None;
                    }
                    let roll = stored_source_at_roll(kind, &ctx.ranges, player, scope, 50.0);
                    if roll.0 <= 0.0 && roll.1 <= 0.0 {
                        return None;
                    }
                    let speed = if passes.len() == 2 {
                        cadence_rate.unwrap_or(hit_speed * ctx.hit_rate_mult * hand_share)
                    } else {
                        ctx.speed
                    };
                    // BaseFlammabilityDuration in 1.0.0.2.5 is 8 s against monsters.
                    let window_hits =
                        speed * ctx.hit_chance * pobr_data::monster::FLAMMABILITY_DURATION;
                    let source = ctx.source(roll, ctx.crit_chance, never_from_crit);
                    let application = super::ailment::ignite_application(
                        &source, player, enemy, scope, threshold, &mut trace,
                    );
                    Some((application, source.crit_chance, window_hits))
                })
                .collect()
        } else {
            Vec::new()
        };
        let independent_poison =
            kind == AilmentType::Poison && has_unlimited_poison && passes.len() == 2;
        let mut surviving_scopes = Vec::new();
        let mut results: Vec<AilmentPassResult> = scoped_passes
            .iter()
            .enumerate()
            .filter_map(|(index, &(ctx, pass_cfg, cadence_rate))| {
                let sustained = history.get(index).copied().flatten().and_then(
                    |(application, _, window_hits)| {
                        if !pass_cfg.condition("SustainedFlammability") {
                            return None;
                        }
                        // The inspected hit supplies its own magnitude below. Each other
                        // hit contributes its hand's ordinary (pre-selection) mean.
                        let prior: f64 = history
                            .iter()
                            .enumerate()
                            .filter_map(|(hand, entry)| {
                                let (other, crit_chance, hits) = (*entry)?;
                                let current = if hand == index { 1.0 } else { 0.0 };
                                Some(other.flammability(crit_chance, hits - current))
                            })
                            .sum();
                        (window_hits > 1.0 || prior > 0.0)
                            .then(|| application.chance("Ignite", prior, &mut trace))
                    },
                );
                let speed = if let Some(per_hand_rate) = cadence_rate {
                    if independent_poison || passes.len() != 2 {
                        per_hand_rate
                    } else {
                        // Shared-pool finite ailments merge via max/convex weighting in
                        // merge_ailment_passes rather than summing both hands, so both-hand
                        // estimates need the combined dual-wield application rate.
                        2.0 * per_hand_rate
                    }
                } else if independent_poison {
                    // Alternating attacks use each weapon every second action;
                    // simultaneous dual hits use both each action. Summing
                    // uncapped instances must not double the application rate.
                    hit_speed
                        * ctx.hit_rate_mult
                        * if env.double_hits_when_dual_wielding {
                            1.0
                        } else {
                            0.5
                        }
                } else {
                    ctx.speed
                };
                let result = damaging_ailment_for_pass(
                    kind,
                    ctx,
                    speed,
                    player,
                    enemy,
                    pass_cfg,
                    threshold,
                    never_from_crit,
                    sustained,
                    &mut trace,
                )?;
                surviving_scopes.push((ctx, pass_cfg, cadence_rate, sustained));
                Some(result)
            })
            .collect();
        // If only one weapon inflicts a finite-cap ailment, its true cadence is
        // that single weapon's per-hand rate rather than the combined two-hand rate.
        if passes.len() == 2
            && results.len() == 1
            && !(kind == AilmentType::Poison && has_unlimited_poison)
            && let Some(&(ctx, pass_cfg, Some(per_hand_rate), sustained)) = surviving_scopes.first()
            && let Some(single) = damaging_ailment_for_pass(
                kind,
                ctx,
                per_hand_rate,
                player,
                enemy,
                pass_cfg,
                threshold,
                never_from_crit,
                sustained,
                &mut trace,
            )
        {
            results[0] = single;
        }
        let Some((dps, stacked, active, max_stacks, merge)) = merge_ailment_passes(&results) else {
            continue;
        };
        ailment_terms.push((
            kind,
            AilmentStageTerms {
                pass_count: passes.len(),
                passes: results
                    .iter()
                    .take(2)
                    .map(|pass| (pass.hand, pass.terms))
                    .collect(),
                sources: results
                    .iter()
                    .take(2)
                    .map(|pass| pass.source_parts.clone())
                    .collect(),
                stacked_merge: results.get(1).map(|b| {
                    let a = &results[0];
                    if a.max_stacks == 0.0 || b.max_stacks == 0.0 {
                        HandAilmentMerge::independent(a.stacked_dps, b.stacked_dps, a.terms.cap)
                    } else {
                        HandAilmentMerge::new(
                            a.stacked_dps,
                            b.stacked_dps,
                            a.stacks_estimate.max(b.stacks_estimate),
                            a.max_stacks.max(b.max_stacks),
                        )
                    }
                }),
                merge,
            },
        ));
        let damage = match (&merge, results.as_slice()) {
            (Some(merge), [a, b, ..]) => {
                let (stronger_damage, weaker_damage) =
                    super::ailment::ordered_hand_ailment_damages(&a.terms, &b.terms);
                round(stronger_damage * merge.stronger_share + weaker_damage * merge.weaker_share)
            }
            _ => round(dps * results[0].terms.duration),
        };
        let out = &mut env.player.output;
        match kind {
            AilmentType::Bleed => {
                out.bleed_dps = dps;
                out.bleed_damage = damage;
                out.bleed_stacked_dps = stacked;
                out.bleed_active_stacks = active;
                out.bleed_max_stacks = max_stacks;
            }
            AilmentType::Ignite => {
                out.ignite_dps = dps;
                out.ignite_damage = damage;
                out.ignite_stacked_dps = stacked;
                out.ignite_active_stacks = active;
                out.ignite_max_stacks = max_stacks;
            }
            AilmentType::Poison => {
                out.poison_dps = dps;
                out.poison_damage = damage;
                out.poison_stacked_dps = stacked;
                out.poison_active_stacks = active;
                out.poison_max_stacks = max_stacks;
            }
            _ => unreachable!(),
        }
    }

    // Non-damaging ailments: chill / shock / poise buildup (still uses the non-crit component approximation)
    // Lane C cross-type application: the source hit aggregates non-default-type components per
    // the `<Type>Can<Ailment>` flag; with no flag, degenerates to the default type (shock=lightning,
    // chill=cold), matching the old hardcoded-component convention.
    let components = &env.player.output.damage_components;
    let cold_hit = cross_type_source_hit(AilmentType::Chill, components, player, cfg);
    let lightning_hit = cross_type_source_hit(AilmentType::Shock, components, player, cfg);
    let freeze_hit = cross_type_source_hit(AilmentType::Freeze, components, player, cfg);
    let electrocute_hit = cross_type_source_hit(AilmentType::Electrocute, components, player, cfg);

    let mut non_damaging_terms = Vec::new();
    // The critical share of the hit's ailments: "with Critical Hits"
    // magnitude lines apply to it.
    let ailment_crit = if never_from_crit { 0.0 } else { crit_chance };
    if cold_hit > 0.0 {
        // Lane B: chill's action-speed reduction (%). 0 (doesn't apply) when the magnitude is below the minimum threshold.
        let (chill, _) = chill_traced(
            cold_hit,
            threshold,
            player,
            enemy,
            cfg,
            ailment_crit,
            &mut trace,
        );
        env.player.output.chill_effect = chill;
        // The duration and magnitude modifier of a Chill this hit can inflict.
        if !player.flag(cfg, "CannotChill")
            && let Some(terms) = super::ailment::non_damaging_ailment_terms(
                AilmentType::Chill,
                player,
                enemy,
                cfg,
                ailment_crit,
            )
        {
            env.player.output.chill_duration = terms.duration();
            env.player.output.chill_effect_mod = terms.effect_mod();
            non_damaging_terms.push((AilmentType::Chill, terms));
        }
    }
    if freeze_hit > 0.0 {
        // Freeze permission is independent of Chill, including non-Cold sources.
        let (freeze_buildup, _) = freeze_poise_buildup_traced(poise_thr, player, cfg, &mut trace);
        env.player.output.freeze_buildup_pct = freeze_buildup;
    }
    if lightning_hit > 0.0 {
        let source = AilmentSource::new(lightning_hit, crit_mult, crit_chance, never_from_crit);
        // Shock is a non-damaging ailment: the panel's `shock_effect` is kept as the **effect
        // magnitude** (fraction), not multiplied by chance (a different convention from DoT's
        // chance × expected-value). chance is already written to trace for attribution/future stacking.
        let (chance, magnitude, _) =
            shock_traced(&source, player, enemy, cfg, threshold, &mut trace);
        env.player.output.shock_chance = chance;
        env.player.output.shock_effect = magnitude;
        if chance > 0.0
            && let Some(terms) = super::ailment::non_damaging_ailment_terms(
                AilmentType::Shock,
                player,
                enemy,
                cfg,
                ailment_crit,
            )
        {
            env.player.output.shock_duration = terms.duration();
            non_damaging_terms.push((AilmentType::Shock, terms));
        }
    }
    let electrocute_buildup = if lightning_hit > 0.0 || electrocute_hit > 0.0 {
        // Lane B: electrocute poise buildup (% per damage point). Keep computing for
        // ordinary lightning hits (existing coefficient contract) and any cross-type
        // Electrocute source.
        let (buildup, _) = electrocute_poise_buildup_traced(poise_thr, player, cfg, &mut trace);
        env.player.output.electrocute_buildup_pct = buildup;
        buildup
    } else {
        0.0
    };
    if electrocute_hit > 0.0
        && electrocute_buildup > 0.0
        && !player.flag(cfg, "CannotElectrocute")
        && !no_trigger_events(env)
        && let Some(terms) = super::ailment::non_damaging_ailment_terms(
            AilmentType::Electrocute,
            player,
            enemy,
            cfg,
            ailment_crit,
        )
    {
        env.player.output.electrocute_duration = terms.duration();
        non_damaging_terms.push((AilmentType::Electrocute, terms));
    }
    env.player.output.ailment_terms = ailment_terms;
    env.non_damaging_terms = non_damaging_terms;
}

/// Lane C: applies `AilmentEffect` (INC + MORE) × `rateMod` (Faster/Slower) to a damaging ailment's
/// expected DPS, then clamps by the global `DotDpsCap`.
///
/// - `effect`: `ailment_effect_mod` evaluated on the ailment's `scoped_cfg` (defaults to 1.0).
/// - `rate`: `ailment_rate_mod` evaluated on raw `cfg` (defaults to 1.0).
/// - DPS = `expected_dps × effect × rate`, clamped `min(_, dot_dps_cap)`.
///
/// Source: PoB2 `CalcOffence.lua` l.5190/l.5035/l.5193; the Lane C integration_spec.
fn finalize_ailment_dps(expected_dps: f64, effect: f64, rate: f64, dot_dps_cap: f64) -> f64 {
    let scaled = expected_dps * effect * rate;
    apply_dot_dps_cap(scaled, dot_dps_cap)
}

/// Resolves the stack ceiling and the existing rate × duration estimate.
/// Poisons normally have one affecting instance, with additional stacks
/// explicitly enabled by modifiers. Splinter of Lorrata's
/// local_hits_with_this_weapon_ignore_poison_limit bypasses that ceiling for
/// its own hand only. Without a rate, uncapped poison reports a single
/// instance, never an invented infinite population.
fn resolve_stack_config(
    db: &ModDb,
    cfg: &CalcConfig,
    ailment: &str,
    hit_chance_frac: f64,
    apply_chance_frac: f64,
    duration_secs: f64,
    hit_speed: f64,
) -> StackConfig {
    let active_stacks =
        estimate_active_stacks(hit_chance_frac, apply_chance_frac, duration_secs, hit_speed);
    if ailment == "Poison" && db.flag(cfg, "PoisonStacksUnlimited") {
        return StackConfig::unlimited(active_stacks);
    }
    let (stacks_name, can_stack_flag): (std::borrow::Cow<'_, str>, std::borrow::Cow<'_, str>) =
        match ailment {
            "Bleed" => (
                std::borrow::Cow::Borrowed("BleedStacks"),
                std::borrow::Cow::Borrowed("BleedCanStack"),
            ),
            "Ignite" => (
                std::borrow::Cow::Borrowed("IgniteStacks"),
                std::borrow::Cow::Borrowed("IgniteCanStack"),
            ),
            "Poison" => (
                std::borrow::Cow::Borrowed("PoisonStacks"),
                std::borrow::Cow::Borrowed("PoisonCanStack"),
            ),
            _ => (
                std::borrow::Cow::Owned(format!("{ailment}Stacks")),
                std::borrow::Cow::Owned(format!("{ailment}CanStack")),
            ),
        };
    let can_stack = db.flag(cfg, can_stack_flag.as_ref());
    let max_stacks = if can_stack {
        match db.override_(cfg, stacks_name.as_ref()) {
            Some(v) => v.max(1.0) as u32,
            None => {
                let names = [stacks_name.as_ref()];
                let base = db.sum_by_name(ModType::Base, cfg, &names);
                let more = db.more_by_name(cfg, &names);
                ((1.0 + base) * more).max(1.0) as u32
            }
        }
    } else {
        1
    };
    StackConfig::new(max_stacks, active_stacks)
}

/// The potential instance count, with a single-instance fallback when uncapped.
fn active_stacks_of(cfg: &StackConfig) -> f64 {
    cfg.estimated_stacks()
}

/// The effective enemy poise threshold = `poise_threshold_at(level) × mod(...)`, then floored.
///
/// The mod set matches the Lane B spec: `PoiseThreshold` / `FreezeThreshold` /
/// `EnemyAilmentThreshold`, INC/MORE aggregated into a multiplier. Degenerates to the bare table
/// value with no enemy mod_db.
fn enemy_poise_threshold_effective(enemy: &ModDb, cfg: &CalcConfig, level: u8) -> f64 {
    let base = cfg
        .constants
        .monster_scaling
        .poise_threshold_at(level as u32) as f64;
    let names = ["PoiseThreshold", "FreezeThreshold", "EnemyAilmentThreshold"];
    let inc = enemy.sum_by_name(ModType::Inc, cfg, &names);
    let more = enemy.more_by_name(cfg, &names);
    (base * (1.0 + inc / 100.0) * more).floor()
}

/// The effective enemy ailment threshold = `ailment_threshold_at(level) × mod(EnemyAilmentThreshold)`.
///
/// `EnemyAilmentThreshold` is aggregated as INC/MORE into a multiplier (PoB2's `calcLib.mod`).
/// Degenerates to the bare table value with no enemy mod_db (compatible with old entry points
/// that construct Env directly).
pub(super) fn enemy_ailment_threshold_effective(enemy: &ModDb, cfg: &CalcConfig, level: u8) -> f64 {
    enemy_ailment_threshold_terms(enemy, cfg, level).value()
}

/// The three factors of the enemy ailment threshold: the monster-level table
/// value, the increases and the more/less multiplier.
#[derive(Clone, Copy)]
pub struct EnemyAilmentThresholdTerms {
    pub table: f64,
    pub increased: f64,
    pub more: f64,
}

impl EnemyAilmentThresholdTerms {
    pub fn value(self) -> f64 {
        self.table * (1.0 + self.increased / 100.0) * self.more
    }
}

pub fn enemy_ailment_threshold_terms(
    enemy: &ModDb,
    cfg: &CalcConfig,
    level: u8,
) -> EnemyAilmentThresholdTerms {
    let names = ["EnemyAilmentThreshold"];
    EnemyAilmentThresholdTerms {
        table: cfg
            .constants
            .monster_scaling
            .ailment_threshold_at(level as u32) as f64,
        increased: enemy.sum_by_name(ModType::Inc, cfg, &names),
        more: enemy.more_by_name(cfg, &names),
    }
}

/// The flat physical damage reduction bonus (fraction), from `PhysicalDamageReduction` Base (percentage points → fraction).
fn physical_pdr_fraction(db: &ModDb, cfg: &CalcConfig) -> f64 {
    let pct = db.sum_by_name(ModType::Base, cfg, &["PhysicalDamageReduction"]);
    // Doesn't clamp early at 0.9 here: PoB2 only clamps by DamageReductionMax once, after summing
    // armour+flat (CalcDefence.lua:396); the upper-bound clamp is handled uniformly by the ehp
    // layer (a variable dr_max). This only guarantees non-negativity.
    (pct / 100.0).max(0.0)
}

/// How often the selected skill uses its cooldown, not how often it hits or pays an ammo cost.
pub fn skill_cooldown_use_rate(env: &Env) -> Option<f64> {
    let out = &env.player.output;
    if out.skill_trigger_rate > 0.0 || out.trigger_rate_cap > 0.0 {
        return None;
    }
    let rate = own_skill_use_rate(env) / super::offence::repeats(&env.player.mod_db, &env.cfg);
    Some(env.crossbow_reload.as_ref().map_or(rate, |reload| {
        rate * reload.effective_rate / out.firing_rate
    }))
}

/// Costs are paid at uses, reloads, or triggers, not at every projectile hit.
pub fn resource_cost_use_rate(env: &Env) -> f64 {
    let (cfg, input) = main_hand_scope(env).unwrap_or_else(|| (env.cfg.clone(), player_input(env)));
    let mut rate = if cfg.constants.poe_1_0_enemy_rules && env.hand_sources.len() == 2 {
        own_skill_use_rate(env)
    } else {
        super::offence::resolve_use_rate(&env.player.mod_db, &cfg, &input)
    };
    if env.player.output.skill_trigger_rate > 0.0 {
        rate = env.player.output.skill_trigger_rate;
    } else if let Some(reload) = &env.crossbow_reload {
        rate = if cfg.constants.poe_1_0_enemy_rules {
            reload.effective_rate
        } else {
            let cycle = reload.total_firing_time + reload.effective_reload_time;
            if cycle > 0.0 { 1.0 / cycle } else { 0.0 }
        };
    } else if !cfg.constants.poe_1_0_enemy_rules
        && env
            .player
            .mod_db
            .sum_by_name(ModType::Base, &cfg, &["CrossbowReloadTimeBase"])
            > 0.0
        && env
            .player
            .mod_db
            .sum_by_name(ModType::Base, &cfg, &["ChanceToNotConsumeAmmo"])
            >= 100.0
    {
        rate = 0.0;
    }
    // In 1.0, the player pays for the totem's skill each time the totem uses it.
    // Keep its cost cadence separate from placing the totem.
    let totem_use = cfg.constants.poe_1_0_enemy_rules
        && cfg.skill_types_contain(SkillTypes::USED_BY_TOTEM)
        && !cfg.skill_types_contain(SkillTypes::SUMMONS_TOTEM);
    let placement = [
        (env.player.output.mine_laying_time, true),
        (env.player.output.trap_throwing_time, true),
        (
            if totem_use {
                0.0
            } else {
                env.player.output.total_totem_placement_time
            },
            cfg.constants.poe_1_0_enemy_rules,
        ),
        (env.player.output.warcry_cast_time, true),
    ]
    .into_iter()
    .find(|(time, _)| *time > 0.0);
    if let Some((time, clamp_by_cooldown)) = placement
        && env.player.output.skill_trigger_rate <= 0.0
    {
        rate = 1.0 / time;
        if clamp_by_cooldown && env.player.output.cooldown > 0.0 {
            rate = rate.min(1.0 / env.player.output.cooldown);
        }
    }
    let repeats = 1.0
        + env
            .player
            .mod_db
            .sum_by_name(ModType::Base, &cfg, &["RepeatCount"])
            .max(0.0);
    if env.crossbow_reload.is_none() || cfg.constants.poe_1_0_enemy_rules {
        rate /= repeats;
    }
    rate
}

fn fill_resource_cost_rates(env: &mut Env) {
    let costs = super::skill_mechanics::resource_costs(&env.player.mod_db, &env.cfg);
    let rate = resource_cost_use_rate(env);
    let (cfg, input) = main_hand_scope(env).unwrap_or_else(|| (env.cfg.clone(), player_input(env)));
    let rate_terms = super::offence::action_rate_terms(&env.player.mod_db, &cfg, &input);
    if let Some(channel) = rate_terms.channel {
        env.player.output.channel_time = round(channel.channel_time);
    } else if env.player.output.channel_time == 0.0
        && cfg.skill_types_contain(SkillTypes::CHANNEL)
        && rate_terms.timed != rate_terms.scaled
        && rate_terms.uncapped > 0.0
    {
        // Charge-and-release channelled skills such as Plasma Blast use added
        // attack/cast time instead of ChannelCycle (`calc::channel`); their
        // channel time excludes release and reload.
        env.player.output.channel_time = round(1.0 / rate_terms.uncapped);
    }
    let out = &mut env.player.output;
    [
        out.mana_cost,
        out.life_cost,
        out.es_cost,
        out.rage_cost,
        out.ward_cost,
    ] = costs.upfront;
    [
        out.mana_percent_cost,
        out.life_percent_cost,
        out.es_percent_cost,
        _,
        out.ward_percent_cost,
    ] = costs.percent;
    // A sustained skill's explicit drain already describes ongoing payment.
    // Its upfront cost starts the channel; each attack during it does not
    // start another channel. Keep that cost visible without charging it again.
    let ongoing =
        |drain: f64, upfront: f64| round(if drain > 0.0 { drain } else { upfront * rate });
    let per_second =
        std::array::from_fn::<_, 5, _>(|i| ongoing(costs.per_second[i], costs.upfront[i]));
    [
        out.mana_per_second_cost,
        out.life_per_second_cost,
        out.es_per_second_cost,
        out.rage_per_second_cost,
        out.ward_per_second_cost,
    ] = per_second;
    let percent_per_second =
        std::array::from_fn::<_, 5, _>(|i| ongoing(costs.percent_per_second[i], costs.percent[i]));
    [
        out.mana_percent_per_second_cost,
        out.life_percent_per_second_cost,
        out.es_percent_per_second_cost,
        _,
        out.ward_percent_per_second_cost,
    ] = percent_per_second;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ModTag;
    use crate::calc::{Actor, ActorBaseStats};

    #[test]
    fn perform_refreshes_culling_strike_threshold_after_env_finalize() {
        let mut env = Env::new(Actor::new(
            80,
            ActorBaseStats {
                hit_min: 100.0,
                hit_max: 100.0,
                action_rate: 1.0,
                ..Default::default()
            },
        ));
        env.cfg = CalcConfig::spell()
            .with_mode_combat(true)
            .with_mode_effective(true);
        // Active flask grants +25% CullPercent INC and sets UsingFlask;
        // Stage 7 ShockOverride sets EnemyShocked which gates another +25% CullPercent INC.
        let flask_mods = vec![Modifier::number("CullPercent", ModType::Inc, 25.0)];
        env.player.mod_db.add_list([
            Modifier::new(
                super::super::constants::FLASK_BUFF_LIST_NAME,
                ModType::List,
                ModValue::NestedMods(flask_mods),
            )
            .with_source("Flask 1"),
            Modifier::number("ShockOverride", ModType::Base, 20.0),
            Modifier::number("CullPercent", ModType::Inc, 25.0)
                .with_tag(ModTag::condition("EnemyShocked", false)),
            Modifier::number("CriticalStrikeMultiplier", ModType::Inc, 1.0).with_tag(
                ModTag::multiplier("IncreasedCullingStrikeThreshold", 5.0, None),
            ),
        ]);

        perform(&mut env).unwrap();
        assert_eq!(env.cfg.multiplier("IncreasedCullingStrikeThreshold"), 50.0);
        // Base 2.0 crit mult + 10% (50 / 5 * 1%) = 2.1.
        assert!((env.player.output.crit_multiplier - 2.1).abs() < 1e-9);
    }

    #[test]
    fn external_event_rate_clamps_moving_fraction_and_negative_rates() {
        let cfg = CalcConfig::default();

        // Moving fraction > 1.0 must clamp to 1.0 (0.0 rate, never negative).
        let mut over_one = ModDb::new();
        over_one.add_list([
            Modifier::number("TriggerRateCapOverride", ModType::Base, 5.0),
            Modifier::number("PressureMovingFraction", ModType::Base, 1.5),
            Modifier::number("CrushingPressurePerSecond", ModType::Base, 4.0),
        ]);
        assert_eq!(external_event_rate(&over_one, &cfg).skill_trigger_rate, 0.0);

        // Negative CrushingPressurePerSecond must not produce a negative trigger rate.
        let mut neg_pressure = ModDb::new();
        neg_pressure.add_list([
            Modifier::number("TriggerRateCapOverride", ModType::Base, 5.0),
            Modifier::number("PressureMovingFraction", ModType::Base, 0.5),
            Modifier::number("CrushingPressurePerSecond", ModType::Base, -4.0),
        ]);
        assert_eq!(
            external_event_rate(&neg_pressure, &cfg).skill_trigger_rate,
            0.0
        );

        // Negative TriggerSourceRate must clamp to 0.0.
        let mut neg_source = ModDb::new();
        neg_source.add_mod(Modifier::number("TriggerSourceRate", ModType::Base, -3.0));
        assert_eq!(
            external_event_rate(&neg_source, &cfg).skill_trigger_rate,
            0.0
        );

        // Negative or NaN PressureMovingFraction falls back to TriggerSourceRate >= 0.
        for bad_moving in [-0.5, f64::NAN] {
            let mut db = ModDb::new();
            db.add_list([
                Modifier::number("PressureMovingFraction", ModType::Base, bad_moving),
                Modifier::number("TriggerSourceRate", ModType::Base, 2.5),
            ]);
            assert_eq!(
                external_event_rate(&db, &cfg).skill_trigger_rate,
                2.5,
                "bad_moving={bad_moving:?}"
            );
        }

        // Valid moving fraction within [0, 1] preserves exact alternating rate.
        let mut normal = ModDb::new();
        normal.add_list([
            Modifier::number("TriggerRateCapOverride", ModType::Base, 5.0),
            Modifier::number("PressureMovingFraction", ModType::Base, 0.5),
            Modifier::number("CrushingPressurePerSecond", ModType::Base, 4.0),
        ]);
        assert_eq!(external_event_rate(&normal, &cfg).skill_trigger_rate, 2.0);
    }
}
