//! Additional views of the selected skill and character's existing mechanics.

use pobr_data::prelude::*;

use crate::{CalcConfig, ModDb, Modifier};

use super::env::Env;

fn factor(db: &ModDb, cfg: &CalcConfig, names: &[&str]) -> f64 {
    ((1.0 + db.sum_by_name(ModType::Inc, cfg, names) / 100.0) * db.more_by_name(cfg, names))
        .max(0.0)
}

/// Amanamu's Gaze and Queen of the Forest exclude all other Movement Speed
/// modifiers except Sprinting. Match numeric Movement Speed modifiers that
/// share the same item section, slot and combined raw text as an active
/// `MovementSpeedExclusive` flag.
pub fn movement_speed_filter<'a>(
    db: &'a ModDb,
    cfg: &CalcConfig,
) -> impl Fn(&Modifier) -> bool + 'a {
    let origins: Vec<_> = if db.flag(cfg, "MovementSpeedExclusive") {
        db.named("MovementSpeedExclusive")
            .filter(|modifier| {
                modifier.mod_type == ModType::Flag
                    && modifier.matches(cfg)
                    && modifier.value.as_bool().unwrap_or(false)
            })
            .filter_map(|modifier| modifier.origin.as_ref())
            .collect()
    } else {
        Vec::new()
    };
    move |modifier| {
        origins.is_empty()
            || modifier.origin.as_ref().is_some_and(|origin| {
                origins.iter().any(|allowed| {
                    origin.source_id == allowed.source_id
                        && origin.parent_source_id == allowed.parent_source_id
                        && origin.slot == allowed.slot
                        && origin.raw_text == allowed.raw_text
                })
            })
    }
}

/// Loreweave's rarity and exclusion are one game stat. Derived stat/type
/// metadata differs between its numeric and flag modifiers, but their
/// originating item section, slot and combined raw text must all agree.
pub fn loot_rarity_filter<'a>(db: &'a ModDb, cfg: &CalcConfig) -> impl Fn(&Modifier) -> bool + 'a {
    let origins: Vec<_> = if db.flag(cfg, "LootRarityExclusive") {
        db.named("LootRarityExclusive")
            .filter(|modifier| {
                modifier.mod_type == ModType::Flag
                    && modifier.matches(cfg)
                    && modifier.value.as_bool().unwrap_or(false)
            })
            .filter_map(|modifier| modifier.origin.as_ref())
            .collect()
    } else {
        Vec::new()
    };
    move |modifier| {
        origins.is_empty()
            || modifier.origin.as_ref().is_some_and(|origin| {
                origins.iter().any(|allowed| {
                    origin.source_id == allowed.source_id
                        && origin.parent_source_id == allowed.parent_source_id
                        && origin.slot == allowed.slot
                        && origin.raw_text == allowed.raw_text
                })
            })
    }
}

/// One plus the conditional probability that both critical rolls succeed,
/// given at least one success (`attacks_roll_crits_twice`). The catalog stores
/// this multiplier; the display converts it to a percentage. Lucky applies
/// before the two rolls; Inevitable repeats failed pairs and does not change
/// the terminating pair.
fn double_crit_chance(db: &ModDb, cfg: &CalcConfig, capped: f64, hit: f64) -> (bool, f64) {
    if !cfg.mode_effective || !db.flag(cfg, "BifurcateCrit") {
        return (false, 0.0);
    }
    if super::crit::never_crit(db, cfg) {
        return (true, 0.0);
    }
    if db.flag(cfg, "AlwaysCrit") {
        return (true, 1.0);
    }
    let mut chance = (capped * hit).clamp(0.0, 1.0);
    if db.flag(cfg, "CritChanceLucky") {
        chance = 1.0 - (1.0 - chance).powi(2);
    }
    (true, chance)
}

pub fn critical_roll_chances(env: &Env) -> Vec<(bool, f64)> {
    let db = &env.player.mod_db;
    let cfg = &env.cfg;
    let input = super::perform::player_input(env);
    let out = &env.player.output;
    if env.hand_sources.is_empty() {
        let hit = super::offence::hit_chance_terms(db, &env.enemy.mod_db, cfg, &input);
        return vec![double_crit_chance(
            db,
            cfg,
            out.pre_effective_crit_chance,
            hit.accuracy_chance,
        )];
    }
    let mut chances = Vec::new();
    for source in &env.hand_sources {
        let hand = match source.label {
            crate::HandTag::MainHand | crate::HandTag::Single => out.main_hand.as_ref(),
            crate::HandTag::OffHand => out.off_hand.as_ref(),
        };
        let Some(hand) = hand else { continue };
        let (scope, input) = super::hand_pass::hand_scope(db, source, cfg, &input);
        let hit = super::offence::hit_chance_terms(db, &env.enemy.mod_db, &scope, &input);
        chances.push(double_crit_chance(
            db,
            &scope,
            hand.pre_effective_crit_chance,
            hit.accuracy_chance,
        ));
    }
    chances
}

fn critical_roll_view(env: &Env) -> f64 {
    let chances = critical_roll_chances(env);
    if chances.is_empty() {
        0.0
    } else {
        chances
            .iter()
            .map(|(enabled, chance)| {
                if *enabled {
                    1.0 + chance / (2.0 - chance)
                } else {
                    0.0
                }
            })
            .sum::<f64>()
            / chances.len() as f64
    }
}

pub fn character_scope(cfg: &CalcConfig) -> CalcConfig {
    let mut global = cfg.clone();
    global.flags = ModFlags::NONE;
    global.keyword_flags = KeywordFlags::NONE;
    global.skill_types = SkillTypes::NONE;
    global.skill_name = None;
    global
}

/// Radius in game units (ten per metre), also used by enemyDistance.
pub(super) fn presence_radius(db: &ModDb, global: &CalcConfig) -> f64 {
    // Presence is independent of skill AoE. Its base radius is 4 m since
    // Content Update 0.2.0 (pathofexile.com/forum/view-thread/3740562).
    let radius = 40.0 + db.sum_by_name(ModType::Base, global, &["PresenceRadius"]);

    (super::skill_mechanics::calc_radius(radius, factor(db, global, &["PresenceArea"]))
        * factor(db, global, &["PresenceRadius"]))
    .floor()
}

pub(super) fn fill_sidebar(env: &mut Env) {
    fill_threshold_and_kill_views(env);
    let bifurcates = critical_roll_view(env);
    let db = &env.player.mod_db;
    let cfg = &env.cfg;
    let global = character_scope(cfg);
    let archon = crate::calc::archon::timing(db, &global);
    let out = &mut env.player.output;
    // ShockEffectMod describes magnitude scaling, independently of the
    // hit-dependent shock magnitude retained in shock_effect.
    out.shock_effect_mod = if out.shock_effect > 0.0 {
        let (attacker, defender) = super::ailment::effect_mod_factors(
            pobr_data::prelude::AilmentType::Shock,
            db,
            &env.enemy.mod_db,
            cfg,
            super::ailment::ailment_crit_share(db, cfg, out.crit_chance),
        );
        attacker * defender
    } else {
        0.0
    };
    out.archon_duration = archon.duration;
    out.archon_recovery_period = archon.recovery_period;
    // Sprinting's innate +50% increased Movement Speed. Unwavering Stance
    // (keystone_unwavering_stance) halves this bonus alone.
    let sprint_bonus = if global.condition("Sprinting") {
        50.0 * factor(db, &global, &["SprintMovementBonus"])
    } else {
        0.0
    };
    let mut movement = if db.flag(&global, "MovementSpeedExclusive") {
        let exclusive = db.filtered(movement_speed_filter(db, &global));
        let mut inc = exclusive.sum_by_name(ModType::Inc, &global, &["MovementSpeed"]);
        let qotf_divisor =
            db.sum_by_name(ModType::Base, &global, &["QueenOfTheForestEvasionDivisor"]);
        if qotf_divisor > 0.0 {
            let base = db.sum_by_name(
                ModType::Base,
                &global,
                &["QueenOfTheForestMovementSpeedBase"],
            );
            let per_step = db.sum_by_name(
                ModType::Base,
                &global,
                &["QueenOfTheForestMovementSpeedPerStep"],
            );
            let cap = db.sum_by_name(
                ModType::Base,
                &global,
                &["QueenOfTheForestMovementSpeedCap"],
            );
            let qotf_inc =
                (base + (out.evasion.max(0.0) / qotf_divisor).floor() * per_step).min(cap);
            inc += qotf_inc;
        }
        (1.0 + (inc + sprint_bonus) / 100.0) * exclusive.more_by_name(&global, &["MovementSpeed"])
    } else {
        let armour_penalty = if db.flag(&global, "Condition:IgnoreMovementPenalties")
            || global.condition("IgnoreMovementPenalties")
        {
            0.0
        } else {
            db.sum_by_name(ModType::Base, &global, &["ArmourMovementPenalty"])
        };
        db.override_(&global, "MovementSpeed").unwrap_or_else(|| {
            (1.0 + db.sum_by_name(ModType::Base, &global, &["MovementSpeed"]) - armour_penalty)
                * (1.0
                    + (db.sum_by_name(ModType::Inc, &global, &["MovementSpeed"]) + sprint_bonus)
                        / 100.0)
                * db.more_by_name(&global, &["MovementSpeed"])
        })
    }
    .max(0.0);
    if db.flag(&global, "MovementSpeedCannotBeBelowBase") {
        movement = movement.max(1.0);
    }
    let action_speed = super::skill_use_time::action_speed_factor(db, &global);
    out.limit_views.action_speed_mod = action_speed;
    out.limit_views.movement_speed_mod = movement;
    out.limit_views.light_radius_mod = factor(db, &global, &["LightRadius"]);
    out.limit_views.freeze_threshold_added = db
        .sum_by_name(ModType::Base, &global, &["FreezeThreshold"])
        .max(0.0);
    out.limit_views.freeze_threshold_mod = factor(db, &global, &["FreezeThreshold"]);
    out.limit_views.freeze_threshold = (out.ailment_threshold
        + out.limit_views.freeze_threshold_added)
        * out.limit_views.freeze_threshold_mod;
    let mut loot_rarity = if db.has_name("LootRarityExclusive") {
        factor(
            &db.filtered(loot_rarity_filter(db, &global)),
            &global,
            &["LootRarity"],
        )
    } else {
        factor(db, &global, &["LootRarity"])
    };
    if db.flag(&global, "CannotIncreaseLootRarity") {
        loot_rarity = loot_rarity.min(1.0);
    }
    out.effective_loot_rarity_mod = loot_rarity;
    out.gem_level = env
        .main_skill_level
        .map_or_default(|(level, bonus)| f64::from(level) + f64::from(bonus));
    out.effective_movement_speed_mod = (movement * action_speed * 1000.0).round() / 1000.0;
    if cfg.skill_types_intersect(SkillTypes::USABLE_WHILE_MOVING)
        || db.flag(cfg, "UsableWhileMoving")
    {
        let penalty = db
            .override_(cfg, "MovementSpeedPenalty")
            .unwrap_or_else(|| factor(db, cfg, &["MovementSpeedPenalty"]))
            .max(0.0);
        out.movement_speed_while_using_skill =
            movement * (1.0 - (1.0 - factor(db, cfg, &["SkillMovementSpeed"])) * penalty).max(0.0);
    }
    out.presence_radius_metres = presence_radius(db, &global) / 10.0;
    if cfg.skill_types_intersect(SkillTypes::AURA) {
        let names: &[&str] = if db.flag(cfg, "AuraCannotAffectSelf") {
            &["AuraEffect", "SelectedAuraEffect"]
        } else {
            &[
                "AuraEffect",
                "SelectedAuraEffect",
                "SkillAuraEffectOnSelf",
                "SelectedSkillAuraEffectOnSelf",
            ]
        };
        out.aura_effect_mod =
            factor(db, cfg, names) * factor(db, cfg, &["Magnitude", "SelectedMagnitude"]);
    }
    if cfg.skill_types_intersect(SkillTypes::APPLIES_CURSE) {
        out.curse_effect_mod = factor(db, cfg, &["CurseEffect", "SelectedCurseEffect"]);
    }
    out.active_minion_limit = db
        .max_of_by_name(ModType::Base, cfg, &["SelectedMinionLimit"])
        .max(0.0)
        .floor();
    let views = &mut out.limit_views;
    let additional_traps = db.sum_by_name(ModType::Base, &global, &["AdditionalTrapLimit"]);
    if additional_traps != 0.0
        || cfg.skill_types_intersect(SkillTypes::THROWS_TRAP | SkillTypes::TRAPPED)
    {
        // GameConstants.datc64: TrapBaseLimit.
        views.trap_limit = Some((5.0 + additional_traps).max(0.0));
    }
    let orb_base = db.sum_by_name(ModType::Base, cfg, &["OrbLimitBase"]);
    let additional_orbs = db.sum_by_name(ModType::Base, cfg, &["AdditionalOrbLimit"]);
    if orb_base > 0.0 {
        views.orb_limit = Some((orb_base + additional_orbs).max(0.0));
    } else if additional_orbs != 0.0 {
        views.additional_orb_limit = Some(additional_orbs);
    }
    let companion_allowance =
        db.max_of_by_name(ModType::Base, &global, &["DifferentCompanionAllowance"]);
    if companion_allowance > 0.0 {
        views.different_companion_allowance = Some(companion_allowance);
    }
    if cfg
        .skill_type_table
        .from_name("CreatesShades")
        .is_some_and(|types| cfg.skill_types_intersect(types))
    {
        // GameConstants.datc64: BaseMaximumNumberOfShadesLimit and BaseShadeLifetimeMs.
        let additional_shades = db.sum_by_name(ModType::Base, &global, &["AdditionalShadeLimit"]);
        views.shade_limit = Some((3.0 + additional_shades).max(0.0));
        views.shade_duration = Some(6.0 * factor(db, &global, &["ShadeDuration"]));
    }
    out.shade_life = super::pool_setup::shade_maximum_life(db, cfg);
    // These are amounts for one event. Neither predicts a sustained rate.
    let recovery = db.sum_by_name(ModType::Base, cfg, &["ArmourAsEnergyShieldRecoveryOnBlock"]);
    out.base_es_recovery_per_block = (recovery > 0.0).then_some(out.armour * recovery / 100.0);
    let damage = db.sum_by_name(ModType::Base, cfg, &["ManaCostAsPhysicalDamage"]);
    let paid = out.mana_cost + out.mana * out.mana_percent_cost / 100.0;
    out.mana_cost_self_damage = (damage > 0.0).then_some(paid.max(0.0) * damage / 100.0);
    out.explode_chance = db
        .sum_by_name(ModType::Base, cfg, &["EnemyExplodeChance"])
        .clamp(0.0, 100.0);
    let monster_life = f64::from(
        cfg.constants
            .monster_scaling
            .life_at(u32::from(env.enemy.level)),
    );
    if monster_life > 0.0 {
        out.combined_avg_to_monster_life = out.combined_avg / monster_life * 100.0;
    }
    out.crit_bifurcates = bifurcates;
    if db.flag(cfg, "MirageSkill") {
        // Lingering Mirage disables using the socketed skill yourself; its
        // already-resolved damage belongs to the clone, not an extra attack.
        out.mirage_dps = out.combined_dps;
    }
    if db.flag(cfg, "IgnitedGround") {
        out.burning_ground_dps = out.ignite_dps;
    } else if db.flag(cfg, "BurningGround") {
        out.burning_ground_dps = out.skill_total_dot;
    }
    if db.flag(cfg, "MirageSkill") {
        out.mirage_burning_ground_dps = out.burning_ground_dps;
    }
    if db.flag(cfg, "ProfaneDecay") {
        out.decay_dps = out.skill_total_dot;
    }
    let decay_base = db.sum_by_name(ModType::Base, cfg, &["DecayInflicted"]);
    out.decay_inflicted_per_second = decay_base * factor(db, cfg, &["DecayInflicted"]);
    super::limit_display::fill(env);
    super::cadiro_arrows::fill(env);
    super::volatility_events::calculate(env);
    super::action_effects::calculate(env);
}

/// Game keywords: a player's base Elemental Ailment Threshold is half Life.
/// PercentStat modifiers use the final pools already snapshotted in cfg.
fn fill_threshold_and_kill_views(env: &mut Env) {
    let db = &env.player.mod_db;
    let cfg = &env.cfg;
    let out = &mut env.player.output;
    out.ailment_threshold = db
        .override_(cfg, "AilmentThreshold")
        .unwrap_or_else(|| {
            (super::ailment::player_ailment_threshold(out.life)
                + super::stun::sum_threshold_base(db, cfg, "AilmentThreshold", out.mana))
                * factor(db, cfg, &["AilmentThreshold"])
        })
        .max(0.0);
    let hit_cfg = cfg
        .clone()
        .with_flags(cfg.flags | ModFlags::HIT)
        .with_keyword_flags(cfg.keyword_flags | KeywordFlags::HIT);
    out.daze_chance = db
        .sum_by_name(ModType::Base, &hit_cfg, &["DazeChance"])
        .clamp(0.0, 100.0);
    out.fully_broken_armour_effect = super::armour_break::fully_broken_effect(db, cfg);
    for (resource, on_kill_mod, cannot_gain_flag, value) in [
        (
            "Life",
            "LifeOnKill",
            "CannotGainLife",
            &mut out.life_on_kill,
        ),
        (
            "Mana",
            "ManaOnKill",
            "CannotGainMana",
            &mut out.mana_on_kill,
        ),
        (
            "EnergyShield",
            "EnergyShieldOnKill",
            "CannotGainEnergyShield",
            &mut out.energy_shield_on_kill,
        ),
    ] {
        // Flat and PercentStat-tagged gains share this query. A remote
        // skill's hit kills belong to its proxy, not to the player. This
        // view does not estimate kills or damage-over-time kill attribution.
        let gain = db.sum_by_name(ModType::Base, cfg, &[on_kill_mod]);
        *value = if super::recovery::proxy(cfg)
            || cfg.skill_types_contain(SkillTypes::SUMMONS_TOTEM)
            || db.flag(cfg, cannot_gain_flag)
            || resource == "Life" && db.flag(cfg, "CannotRecoverLifeOutsideLeech")
        {
            0.0
        } else {
            gain.max(0.0).floor()
        };
    }
}
