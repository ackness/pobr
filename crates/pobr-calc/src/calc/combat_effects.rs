//! Results for explicit combat events and secondary targets.
use pobr_data::prelude::*;

use crate::{CalcConfig, HandTag, ModDb, Modifier};

use super::{Env, LeechResource, PassCondition};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct CombatEffects {
    pub sprint_hit_heavy_stun_buildup: f64,
    pub armour_break_duration: f64,
    pub armour_break_taken: f64,
    pub armour_break_maim_active: bool,
    pub enemy_life_regeneration_blocked: bool,
    pub enemy_life_regeneration: f64,
    pub withered_stacks: f64,
    pub withered_stacks_persist: bool,
    pub abyssal_wasting_active: bool,
    pub abyssal_wasting_persists: bool,
    pub splash_targets: f64,
    pub splash_secondary_dps: f64,
    pub ignite_spread_delay: f64,
    pub ignite_spread_targets: f64,
    pub ignite_spread_total_damage: f64,
    pub curse_spread_targets: f64,
    pub curse_spread_applications: f64,
    pub crushing_blow_primed_threshold: f64,
    pub crushing_blow_heavy_stuns: bool,
    pub totem_cannot_die: bool,
    pub blood_loss_life_leech: f64,
    pub blood_loss_life_leech_rate: f64,
    pub ally_shared_life_leech_rate: f64,
    pub companion_revive_time: f64,
    pub minion_revival_speed_modifier: f64,
    pub purify_on_killing_blow_chance: f64,
    pub purify_explosion_base_damage: f64,
    pub overkill_nearby_damage: f64,
    pub decay_transferred_on_kill: f64,
    pub offering_life: f64,
    pub offering_cannot_be_damaged: bool,
    pub hit_thorns_chance: f64,
    pub hit_thorns_average_damage: f64,
    pub decimating_strike_active: bool,
}

/// Non-critical average Thorns hit damage before enemy mitigation, shared by
/// standalone Thorns event previews and hit-triggered Thorns chances.
pub fn thorns_average_hit(db: &ModDb, cfg: &CalcConfig) -> Option<f64> {
    let mut thorns_cfg = cfg.clone().with_flags(ModFlags::THORNS);
    let average = [
        DamageType::Physical,
        DamageType::Fire,
        DamageType::Cold,
        DamageType::Lightning,
        DamageType::Chaos,
    ]
    .into_iter()
    .filter_map(|damage_type| {
        thorns_cfg.damage_type = Some(damage_type);
        let prefix = damage_type.as_str();
        let typed_damage = format!("{prefix}Damage");
        // Mods.datc64's thorns_minimum/maximum_base_*_damage supply
        // the event's range. Text ranges use the DamageMin/Max
        // names; skill stat maps also use the shorter Min/Max.
        let range_end = |end| {
            db.sum_where(
                ModType::Base,
                &thorns_cfg,
                &[format!("{prefix}{end}"), format!("{typed_damage}{end}")],
                |modifier| modifier.flags.intersects(ModFlags::THORNS),
            )
        };
        let base = f64::midpoint(range_end("Min"), range_end("Max"));
        if base <= 0.0 {
            return None;
        }
        let names = ["Damage", typed_damage.as_str(), "ElementalDamage"];
        let names = if damage_type.is_elemental() {
            &names[..]
        } else {
            &names[..2]
        };
        let inc = db.sum_by_name(ModType::Inc, &thorns_cfg, names);
        Some((base * (1.0 + inc / 100.0) * db.more_by_name(&thorns_cfg, names)).max(0.0))
    })
    .reduce(|total, damage| total + damage);
    average.filter(|damage| damage.is_finite())
}

fn factor(db: &ModDb, cfg: &CalcConfig, names: &[&str]) -> f64 {
    (1.0 + db.sum_by_name(ModType::Inc, cfg, names) / 100.0).max(0.0) * db.more_by_name(cfg, names)
}

fn player_broke_armour(env: &Env) -> bool {
    env.cfg.mode_effective
        && env.cfg.condition("EnemyArmourFullyBroken")
        && super::armour_break::configured_age(env)
            .is_some_and(|age| age < super::armour_break::duration(env))
}

fn apply_enemy_maim_from(env: &mut Env, flag_name: &str) {
    let player = &env.player.mod_db;
    let enemy = &env.enemy.mod_db;
    let cfg = &env.cfg;
    if player.flag(cfg, flag_name)
        && !player.flag(cfg, "CannotMaim")
        && !enemy.flag(cfg, "MaimImmune")
        && !enemy
            .named("Evasion")
            .any(|modifier| modifier.source.as_deref() == Some("Maim"))
    {
        let origin = player.flag_source(cfg, flag_name).cloned();
        let maim = Modifier::number("Evasion", ModType::Inc, -15.0).with_source("Maim");
        env.enemy.mod_db.add_mod(match origin {
            Some(origin) => {
                maim.with_origin(origin.with_stat("Evasion").with_mod_type(ModType::Inc))
            }
            None => maim,
        });
        env.cfg.set_pass_condition(PassCondition::EnemyMaimed, true);
    }
}

fn armour_break_maim_applies(env: &Env) -> bool {
    player_broke_armour(env)
        && super::armour_break::configured_age(env)
            .is_some_and(|age| age < super::effect_views::MAIM_BASE_DURATION)
        && env.player.mod_db.flag(&env.cfg, "MaimOnFullArmourBreak")
        && !env.player.mod_db.flag(&env.cfg, "CannotMaim")
        && !env.enemy.mod_db.flag(&env.cfg, "MaimImmune")
}

/// Punctured Lung (maim_enemy_on_full_armour_break) applies Maim once
/// when the player fully breaks Armour. The Maim keyword reduces Evasion
/// Rating by 15% for four seconds (BuffDefinitions.maim; KeywordPopups.Maim).
pub(super) fn apply_maim_on_armour_break(env: &mut Env) {
    if armour_break_maim_applies(env) {
        apply_enemy_maim_from(env, "MaimOnFullArmourBreak");
    }
}

/// `enemies_are_maimed_for_x_seconds_after_becoming_unpinned`: applies Maim
/// when the user configures that the enemy recently became Unpinned.
pub(super) fn apply_maim_after_unpinned(env: &mut Env) {
    if env.cfg.mode_effective
        && (env.cfg.condition("EnemyBecameUnpinnedRecently")
            || env
                .player
                .mod_db
                .flag(&env.cfg, "Condition:EnemyBecameUnpinnedRecently"))
    {
        apply_enemy_maim_from(env, "MaimAfterUnpinned");
    }
}

/// Covered in Ash (`KeywordPopups.CoverInAsh`, `BuffDefinitions.cover_in_ash`,
/// `GameConstants.CoveredInAshFlammabilityOnSelfToApply = 100`):
/// increases Flammability magnitude inflicted on the target by 100%.
pub(super) fn apply_covered_in_ash(env: &mut Env) {
    if !env.cfg.mode_effective {
        return;
    }
    let from_config =
        env.player
            .mod_db
            .sum_by_name(ModType::Base, &env.cfg, &["CoveredInAshEffect"])
            > 0.0;
    let from_enemy_flag = env.enemy.mod_db.flag(&env.cfg, "Condition:CoveredInAsh");
    if !from_config && !from_enemy_flag {
        return;
    }
    env.cfg
        .conditions
        .insert("EnemyCoveredInAsh".to_string(), true);
    if env
        .enemy
        .mod_db
        .named("SelfIgniteChance")
        .any(|modifier| modifier.source.as_deref() == Some("Covered in Ash"))
    {
        return;
    }
    let origin = if from_config {
        env.player
            .mod_db
            .named("CoveredInAshEffect")
            .find(|m| m.matches(&env.cfg))
            .and_then(|m| m.origin.clone())
    } else {
        env.enemy
            .mod_db
            .flag_source(&env.cfg, "Condition:CoveredInAsh")
            .cloned()
    };
    let debuff =
        Modifier::number("SelfIgniteChance", ModType::Inc, 100.0).with_source("Covered in Ash");
    env.enemy.mod_db.add_mod(match origin {
        Some(origin) => debuff.with_origin(
            origin
                .with_stat("SelfIgniteChance")
                .with_mod_type(ModType::Inc),
        ),
        None => debuff,
    });
}

/// Target: Maligaro's Workshop (`your_impale_explosions_apply_paralysis`).
/// At 100% Neurotoxin accumulation, the target is Paralysed
/// (`BuffDefinitions.paralysed`, `GameConstants.BaseParalysisDuration` = 5s):
/// it becomes Immobilised (`Condition:Immobilised` / `EnemyImmobilised`) and
/// takes increased Chaos Damage (`GameConstants.BaseParalysisIncreasedChaosDamageTaken`
/// = 20%).
pub(super) fn apply_neurotoxin(env: &mut Env) {
    let cfg = &env.cfg;
    let player = &env.player.mod_db;
    if !cfg.mode_effective
        || !(cfg.condition("EnemyParalysedByNeurotoxin")
            || player.flag(cfg, "Condition:EnemyParalysedByNeurotoxin"))
        || !player.flag(cfg, "ImpaleExplosionsInflictNeurotoxin")
    {
        return;
    }
    let origin = player
        .flag_source(cfg, "ImpaleExplosionsInflictNeurotoxin")
        .cloned();
    if !env
        .enemy
        .mod_db
        .named("ChaosDamageTaken")
        .any(|modifier| modifier.source.as_deref() == Some("Neurotoxin"))
    {
        let chaos_taken = cfg.constants.game().paralysis_chaos_damage_taken_pct;
        let debuff = Modifier::number("ChaosDamageTaken", ModType::Inc, chaos_taken)
            .with_source("Neurotoxin");
        env.enemy.mod_db.add_mod(match origin.clone() {
            Some(origin) => debuff.with_origin(
                origin
                    .with_stat("ChaosDamageTaken")
                    .with_mod_type(ModType::Inc),
            ),
            None => debuff,
        });
    }
    if !env
        .enemy
        .mod_db
        .named("Condition:Immobilised")
        .any(|modifier| modifier.source.as_deref() == Some("Neurotoxin"))
    {
        let immobilised = Modifier::flag("Condition:Immobilised").with_source("Neurotoxin");
        env.enemy.mod_db.add_mod(match origin {
            Some(origin) => immobilised.with_origin(
                origin
                    .with_stat("Condition:Immobilised")
                    .with_mod_type(ModType::Flag),
            ),
            None => immobilised,
        });
    }
    env.cfg.conditions.insert("EnemyImmobilised".into(), true);
}

fn is_proxy_skill(cfg: &CalcConfig) -> bool {
    super::recovery::proxy(cfg)
        || cfg.skill_types_intersect(pobr_data::skill::SkillTypes::SUMMONS_TOTEM)
}

fn crushing_blow_threshold(env: &Env) -> f64 {
    let cfg = &env.cfg;
    let player = &env.player.mod_db;
    let enemy = &env.enemy.mod_db;
    // KeywordPopups.CrushingBlow / PrimedForStun, Crushing Impacts passive.
    if cfg.flags.intersects(ModFlags::HIT)
        && player.flag(cfg, "CrushingBlows")
        && !is_proxy_skill(cfg)
        && !player.flag(cfg, "CannotHeavyStun")
        && !player.flag(cfg, "CannotStun")
        && !player.flag(cfg, "PinBuildupInsteadOfHeavyStunBuildup")
        && !enemy.flag(cfg, "HeavyStunImmune")
    {
        super::effect_views::primed_buildup_threshold(enemy, cfg)
    } else {
        0.0
    }
}

fn crushing_blow_primed(env: &Env, threshold: f64) -> bool {
    threshold > 0.0
        && env.cfg.mode_effective
        && !env.cfg.condition("EnemyHeavyStunned")
        && env
            .enemy
            .mod_db
            .override_(&env.cfg, "EnemyHeavyStunBuildupBeforeHit")
            .is_some_and(|buildup| (threshold..100.0).contains(&buildup))
}

pub(super) fn apply_crushing_blow(env: &mut Env) {
    if crushing_blow_primed(env, crushing_blow_threshold(env)) {
        env.cfg
            .set_pass_condition(PassCondition::AlwaysHeavyStunning, true);
    }
}

/// Evaluates whether Abyssal Wasting is currently active and whether it has
/// infinite duration (`BuffDefinitions.abyssal_wasting`: 6s base duration,
/// source from `AbyssalWasted` on enemy).
pub(super) fn abyssal_wasting_state(env: &Env) -> (bool, bool) {
    if !env.cfg.mode_effective {
        return (false, false);
    }
    let can_waste = env.enemy.mod_db.flag(&env.cfg, "AbyssalWasted");
    let persists = can_waste
        && env
            .player
            .mod_db
            .flag(&env.cfg, "AbyssalWastingInfiniteDuration");
    let active = can_waste
        && env
            .enemy
            .mod_db
            .override_(&env.cfg, "AbyssalWastingTime")
            .is_some_and(|age| age.is_finite() && age >= 0.0 && (age < 6.0 || persists));
    (active, persists)
}

/// Applies active Abyssal Wasting state and Grip of Kulemak's Abyssal Wasting
/// modifier riders (`BuffDefinitions.abyssal_wasting` resistance reductions,
/// crit prevention, implied Hinder/Blind/Debilitate debuffs, and doubled enemy
/// Power in Presence). Idempotent across repeated `env_finalize` calls.
pub(super) fn apply_abyssal_wasting(env: &mut Env) {
    const DOUBLE_POWER_SOURCE: &str = "Abyssal Wasting (Double Power)";
    let (active, _) = abyssal_wasting_state(env);
    if !active {
        return;
    }
    env.cfg
        .set_pass_condition(PassCondition::EnemyAbyssalWasted, true);

    let effect = factor(&env.player.mod_db, &env.cfg, &["AbyssalWastingEffect"]);
    for (player_stat, enemy_stat, id) in [
        (
            "AbyssalWastingFireResistance",
            "FireResist",
            "abyssal_wasting.fire_res",
        ),
        (
            "AbyssalWastingColdResistance",
            "ColdResist",
            "abyssal_wasting.cold_res",
        ),
        (
            "AbyssalWastingLightningResistance",
            "LightningResist",
            "abyssal_wasting.lightning_res",
        ),
    ] {
        let base = env
            .player
            .mod_db
            .sum_by_name(ModType::Base, &env.cfg, &[player_stat]);
        if base != 0.0 {
            env.enemy.mod_db.replace_mod(
                Modifier::number(enemy_stat, ModType::Base, base * effect)
                    .with_source("Abyssal Wasting")
                    .with_origin(ModifierSource::new(SourceId::new(SourceKind::Buff, id))),
            );
        }
    }

    // `BuffDefinitions.abyssal_wasting`: `chance_%_to_explode_from_abyssal_wasting_on_death_for_10%_of_maximum_life`
    // is a scalable stat on the buff (`Stats.IsScalable = true`), so it scales with `AbyssalWastingEffect`.
    let explode_base =
        env.player
            .mod_db
            .sum_by_name(ModType::Base, &env.cfg, &["AbyssalWastingExplodeChance"]);
    if explode_base != 0.0 {
        env.player.mod_db.replace_mod(
            Modifier::number("EnemyExplodeChance", ModType::Base, explode_base * effect)
                .with_source("Abyssal Wasting")
                .with_origin(ModifierSource::new(SourceId::new(
                    SourceKind::Buff,
                    "abyssal_wasting.explode",
                ))),
        );
    }

    if env
        .player
        .mod_db
        .flag(&env.cfg, "AbyssalWastingPreventsCrits")
    {
        env.enemy.mod_db.replace_mod(
            Modifier::flag("NeverCrit")
                .with_source("Abyssal Wasting")
                .with_origin(ModifierSource::new(SourceId::new(
                    SourceKind::Buff,
                    "abyssal_wasting.never_crit",
                ))),
        );
    }

    for (flag_name, enemy_cond, id) in [
        (
            "AbyssalWastingHinders",
            "Condition:Hindered",
            "abyssal_wasting.hindered",
        ),
        (
            "AbyssalWastingBlinds",
            "Condition:Blinded",
            "abyssal_wasting.blinded",
        ),
        (
            "AbyssalWastingDebilitates",
            "Condition:Debilitated",
            "abyssal_wasting.debilitated",
        ),
    ] {
        if flag_name == "AbyssalWastingBlinds" && env.player.mod_db.flag(&env.cfg, "CannotBlind") {
            continue;
        }
        if env.player.mod_db.flag(&env.cfg, flag_name) {
            env.enemy.mod_db.replace_mod(
                Modifier::flag(enemy_cond)
                    .with_source("Abyssal Wasting")
                    .with_origin(ModifierSource::new(SourceId::new(SourceKind::Buff, id))),
            );
        }
    }

    if env.cfg.condition("EnemyInPresence")
        && env
            .player
            .mod_db
            .flag(&env.cfg, "AbyssalWastingDoubleEnemyPower")
    {
        let already_applied = env
            .player
            .mod_db
            .named("Multiplier:EnemyPower")
            .any(|m| m.source.as_deref() == Some(DOUBLE_POWER_SOURCE));
        if !already_applied {
            let current_power =
                env.player
                    .mod_db
                    .sum_by_name(ModType::Base, &env.cfg, &["Multiplier:EnemyPower"]);
            // Ordinary enemies have an implicit base Power of 1 when no tier
            // preset injects `Multiplier:EnemyPower`; adding 2 doubles 1 -> 2,
            // while adding `current_power` doubles Boss/Pinnacle 20 -> 40.
            let added_power = if current_power > 0.0 {
                current_power
            } else {
                2.0
            };
            env.player.mod_db.add_mod(
                Modifier::number("Multiplier:EnemyPower", ModType::Base, added_power)
                    .with_source(DOUBLE_POWER_SOURCE)
                    .with_origin(ModifierSource::new(SourceId::new(
                        SourceKind::Buff,
                        "abyssal_wasting.double_enemy_power",
                    ))),
            );
            let current_warcry =
                env.player
                    .mod_db
                    .sum_by_name(ModType::Base, &env.cfg, &["WarcryPower"]);
            if current_warcry > 0.0 {
                env.player.mod_db.add_mod(
                    Modifier::number("WarcryPower", ModType::Base, current_warcry)
                        .with_source(DOUBLE_POWER_SOURCE)
                        .with_origin(ModifierSource::new(SourceId::new(
                            SourceKind::Buff,
                            "abyssal_wasting.double_warcry_power",
                        ))),
                );
            }
        }
    }
}

fn enemy_recovery(env: &Env, effects: &mut CombatEffects) {
    if !env.cfg.mode_effective {
        return;
    }
    let player = &env.player.mod_db;
    let enemy = &env.enemy.mod_db;
    let cfg = &env.cfg;
    let baseline_regeneration = enemy
        .override_(cfg, "EnemyLifeRegenerationBase")
        .unwrap_or(0.0)
        .max(0.0);

    // Grip of Kulemak. BuffDefinitions.abyssal_wasting and the in-game
    // keyword describe 50% reduced Life regeneration rate for six seconds.
    // Source comes from vnd_inflict_abyssal_wasting_on_hit (`AbyssalWasted` on enemy).
    let (active, persists) = abyssal_wasting_state(env);
    effects.abyssal_wasting_active = active;
    effects.abyssal_wasting_persists = persists;

    effects.enemy_life_regeneration_blocked =
        player_broke_armour(env) && player.flag(cfg, "DisableEnemyRegenerationOnFullArmourBreak");
    let wasting = if effects.abyssal_wasting_active {
        50.0 * factor(player, cfg, &["AbyssalWastingEffect"])
    } else {
        0.0
    };
    let names = ["LifeRegen", "LifeRegenerationRate"];
    let player_regen_mod = player.sum_by_name(ModType::Inc, cfg, &["EnemyLifeRegenRate"]);
    if !effects.enemy_life_regeneration_blocked && !enemy.flag(cfg, "NoLifeRegen") {
        effects.enemy_life_regeneration = baseline_regeneration
            * (1.0
                + (enemy.sum_by_name(ModType::Inc, cfg, &names) + player_regen_mod - wasting)
                    / 100.0)
                .max(0.0)
            * enemy.more_by_name(cfg, &names);
    }
}

fn secondary_targets(env: &Env, effects: &mut CombatEffects) {
    let cfg = &env.cfg;
    let db = &env.player.mod_db;
    let out = &env.player.output;
    let nearby = db
        .override_(cfg, "NearbySecondaryEnemyCount")
        .unwrap_or(0.0)
        .max(0.0)
        .floor();

    // Weapon Mastery: Ruin (melee_splash); each other enemy in Splash
    // range receives a separate hit. The secondary-target preview uses the
    // selected enemy profile for each of those enemies.
    if db.flag(cfg, "StrikeHasMeleeSplash") && out.hit_speed > 0.0 {
        effects.splash_targets = nearby;
        effects.splash_secondary_dps =
            out.average_damage * out.hit_speed * nearby * factor(db, cfg, &["MeleeSplashDamage"]);
    }
    // Veilpiercer's transfer_hexes_to_X_nearby_enemies_on_kill transfers
    // the player's active Hexes, excluding Marks and curses from allies.
    if db.flag(cfg, "CurseSpreadOnDeath")
        && (db.flag(cfg, "Condition:CursedEnemyDied") || cfg.condition("CursedEnemyDied"))
    {
        let hexes = env
            .curse_pass_output
            .as_ref()
            .map_or(0, |curse| curse.player_hexes);
        if hexes > 0 {
            effects.curse_spread_targets = nearby;
            effects.curse_spread_applications = nearby * hexes as f64;
        }
    }

    if !db.has_name("WeaponIgniteSpreadDelay") && !db.has_name("IgniteSpreadDelay") {
        return;
    }
    let Some((_, ignite)) = out
        .ailment_terms
        .iter()
        .find(|(kind, _)| *kind == AilmentType::Ignite)
    else {
        return;
    };
    let stay = db.override_(cfg, "NearbyIgniteStayTime").unwrap_or(0.0);
    for (hand, hand_cfg, _) in super::perform::pass_scopes(env) {
        let Some((_, terms)) = ignite
            .passes
            .iter()
            .find(|(tag, terms)| *tag == hand && terms.apply_chance_rolled > 0.0)
        else {
            continue;
        };
        // The Flame of Hope: 0.5 s within 2 m. Faster burn shortens the
        // weapon spread delay only; target-side expiration rates do not hasten spread.
        let weapon_rate = if db.has_name("WeaponIgniteSpreadDelay")
            && db.flag(&hand_cfg, "IgniteFasterAffectsSpread")
        {
            factor(
                db,
                &super::ailment::ailment_scoped_cfg(&hand_cfg, AilmentType::Ignite),
                &["IgniteFaster"],
            )
        } else {
            1.0
        };
        // Take the shortest positive effective delay across every matching weapon
        // or global Ignite spread source (never sum delays when multiple coexist).
        let mut shortest: Option<(&crate::Modifier, f64)> = None;
        for name in ["WeaponIgniteSpreadDelay", "IgniteSpreadDelay"] {
            let rate = if name == "WeaponIgniteSpreadDelay" {
                weapon_rate
            } else {
                1.0
            };
            if rate <= 0.0 {
                continue;
            }
            for modifier in db.named(name) {
                if modifier.mod_type != ModType::Base || !modifier.matches(&hand_cfg) {
                    continue;
                }
                let Some(value) = modifier.effective_number(&hand_cfg) else {
                    continue;
                };
                if value <= 0.0 {
                    continue;
                }
                let effective = value / rate;
                if shortest.is_none_or(|(_, current)| effective < current) {
                    shortest = Some((modifier, effective));
                }
            }
        }
        let Some((winner, delay)) = shortest else {
            continue;
        };
        db.note_used(winner);
        effects.ignite_spread_delay = if effects.ignite_spread_delay > 0.0 {
            effects.ignite_spread_delay.min(delay)
        } else {
            delay
        };
        if stay >= delay && terms.duration > delay {
            effects.ignite_spread_targets = nearby;
            let damage = terms.magnitude_dps * (terms.duration - delay) * nearby;
            effects.ignite_spread_total_damage = effects.ignite_spread_total_damage.max(damage);
        }
    }
}

fn killing_blow(env: &Env, effects: &mut CombatEffects) {
    let cfg = &env.cfg;
    let db = &env.player.mod_db;
    let enemy = &env.enemy.mod_db;
    if is_proxy_skill(cfg) {
        return;
    }

    // Conviction (leech_%_blood_loss_of_target_on_kill) creates one Life
    // leech instance. Its source is already the actual Blood Loss on the
    // slain target; it isn't a share of the selected attack's hit damage.
    let share = db.sum_by_name(ModType::Base, cfg, &["KillingBlowBloodLossLeech"]);
    let blood_loss = db
        .override_(cfg, "KillingBlowEnemyBloodLoss")
        .unwrap_or(0.0);
    if share > 0.0
        && blood_loss > 0.0
        && !db.flag(cfg, "CannotGainLife")
        && !db.flag(cfg, "CannotLeechLife")
        && !enemy.flag(cfg, "CannotLeechLifeFromSelf")
    {
        let amount = blood_loss
            * (share / 100.0)
            * super::survivability::leech_modifier_factor(db, cfg, "LifeLeechAmount");
        let instant_fraction = if db.flag(cfg, "InstantLifeLeech") {
            1.0
        } else {
            (db.sum_by_name(ModType::Base, cfg, &["InstantLifeLeech"]) / 100.0).clamp(0.0, 1.0)
        };
        let recovery = super::survivability::leech_modifier_factor(db, cfg, "LifeRecoveryRate");
        let speed = super::survivability::leech_modifier_factor(db, cfg, "LifeLeechRate");
        let cap = super::survivability::leech_cap_terms(
            db,
            cfg,
            env.player.output.life,
            LeechResource::Life,
        );
        let gradual =
            super::survivability::leech_instance(amount * (1.0 - instant_fraction), speed, cap);
        effects.blood_loss_life_leech =
            gradual.instance_total * recovery + amount * instant_fraction;
        effects.blood_loss_life_leech_rate = gradual.display_rate_per_second * recovery;
    }

    // Trampletoe (overkill_damage_%_to_nearby_enemies): explicit overkill
    // splash from a user-configured overkill amount on the killing blow.
    let overkill_share = db.sum_by_name(ModType::Base, cfg, &["OverkillDamageToNearbyPercent"]);
    let overkill = db
        .override_(cfg, "KillingBlowOverkillDamage")
        .filter(|v| v.is_finite())
        .unwrap_or(0.0)
        .max(0.0);
    if overkill_share.is_finite() && overkill_share > 0.0 && overkill > 0.0 {
        effects.overkill_nearby_damage = overkill * (overkill_share / 100.0);
    }

    // Necrolyte (inflict_%_of_killed_targets_decay_to_another_target): Decay
    // magnitude transferred from the slain target to another nearby enemy.
    let decay_share = db.sum_by_name(ModType::Base, cfg, &["DecayTransferOnKillPercent"]);
    let decay = db
        .override_(cfg, "KillingBlowEnemyDecay")
        .filter(|v| v.is_finite())
        .unwrap_or(0.0)
        .max(0.0);
    if decay_share.is_finite() && decay_share > 0.0 && decay > 0.0 {
        effects.decay_transferred_on_kill = decay * (decay_share / 100.0);
    }

    if !cfg.flags.intersects(ModFlags::HIT) || !db.has_name("PurifyOnKillingBlowChance") {
        return;
    }
    let passes = super::perform::pass_scopes(env);
    let preferred = if db.flag(cfg, "Condition:KillingBlowWithOffHand")
        || cfg.condition("KillingBlowWithOffHand")
    {
        HandTag::OffHand
    } else {
        HandTag::MainHand
    };
    let Some((_, hand_cfg, _)) = passes
        .iter()
        .find(|(hand, _, _)| *hand == preferred)
        .or_else(|| (passes.len() == 1).then(|| &passes[0]))
    else {
        return;
    };
    let chance = db
        .sum_by_name(ModType::Base, hand_cfg, &["PurifyOnKillingBlowChance"])
        .clamp(0.0, 100.0);
    effects.purify_on_killing_blow_chance = chance;
    // GameConstants.PurifiedCorpseExplodeLifePercent = 10; KeywordPopups.PurifyCorpse:
    // purified Undead or Demons explode for 10% of their maximum Life as base Lightning.
    let life = db
        .override_(cfg, "PurifiedCorpseLife")
        .unwrap_or(0.0)
        .max(0.0);
    effects.purify_explosion_base_damage = (chance / 100.0) * (life / 10.0);
}

fn offering_life_factor(db: &ModDb, cfg: &CalcConfig) -> f64 {
    let mut inc = db.sum_by_name(ModType::Inc, cfg, &["OfferingLife"]);
    let mut more = db.more_by_name(cfg, &["OfferingLife"]);
    for entry in super::minion::granted_minion_modifiers(db, cfg) {
        if entry.minion_type.is_some()
            || !matches!(entry.inner.name.as_str(), "Life" | "MaximumLife")
            || !entry.inner.matches(cfg)
        {
            continue;
        }
        if let Some(value) = entry.inner.effective_number(cfg) {
            match entry.inner.mod_type {
                ModType::Inc => inc += value,
                ModType::More => more *= (1.0 + value / 100.0).max(0.0),
                _ => {}
            }
        }
    }
    (1.0 + inc / 100.0).max(0.0) * more.max(0.0)
}

pub(super) fn calculate(env: &mut Env) {
    let cfg = &env.cfg;
    let db = &env.player.mod_db;
    let out = &env.player.output;
    let mut effects = CombatEffects {
        armour_break_taken: out.combat_effects.armour_break_taken,
        ..Default::default()
    };
    if cfg.condition("Sprinting") && !db.flag(cfg, "StunImmune") && !db.flag(cfg, "HeavyStunImmune")
    {
        effects.sprint_hit_heavy_stun_buildup = db
            .override_(cfg, "SprintHitHeavyStunBuildup")
            .unwrap_or(100.0)
            .clamp(0.0, 100.0);
    }
    if out.effect_terms.armour_break.per_hit() > 0.0
        || db.has_name("ArmourBreakDuration")
        || env.enemy.mod_db.flag(cfg, "ArmourBreakConfigured")
        || db.flag(cfg, "Condition:CanArmourBreak")
    {
        effects.armour_break_duration = super::armour_break::duration(env);
    }
    effects.armour_break_maim_active = armour_break_maim_applies(env);
    (effects.withered_stacks, effects.withered_stacks_persist) = super::withered::snapshot(env);
    effects.crushing_blow_primed_threshold = crushing_blow_threshold(env);
    effects.crushing_blow_heavy_stuns =
        crushing_blow_primed(env, effects.crushing_blow_primed_threshold)
            && out.hit_chance > 0.0
            && out.total_hit_avg > 0.0;
    effects.totem_cannot_die = out.totem_life > 0.0
        && (db.flag(cfg, "Condition:SelectedTotemSummonedRecently")
            || cfg.condition("SelectedTotemSummonedRecently"))
        && db.flag(cfg, "RecentlySummonedTotemsCannotDie");

    if env
        .minions
        .iter()
        .any(|minion| minion.is_companion && !minion.is_undamageable)
    {
        // 1.0.0 patch notes: a Companion takes 15 seconds to revive.
        // minion_resummon_speed_+% (`MinionRevivalSpeed`) always applies;
        // minion_resummon_speed_+%_if_all_active_minions_are_companions
        // (`CompanionOnlyReviveSpeed`) applies only when every active minion is a Companion.
        let all_companions = env.minions.iter().all(|minion| minion.is_companion);
        let speed = if all_companions {
            factor(db, cfg, &["MinionRevivalSpeed", "CompanionOnlyReviveSpeed"])
        } else {
            factor(db, cfg, &["MinionRevivalSpeed"])
        };
        if speed > 0.0 {
            effects.companion_revive_time = 15.0 / speed;
        }
    }
    if env
        .minions
        .iter()
        .any(|minion| minion.is_reviving && !minion.is_companion && !minion.is_undamageable)
    {
        // Reviving persistent minions carry `is_resummoning_minion` in
        // `granted_effect_stat_sets`. No machine-readable base revive duration
        // exists in `GameConstants`, `BuffDefinitions`, or `Stats` (client
        // `KeywordPopups.RevivingMinions` states 8 seconds while external 1.0.0
        // patch notes state 7.5 seconds), so report the deterministic revival
        // speed modifier (%) instead of hardcoding a base timer.
        let speed = factor(db, cfg, &["MinionRevivalSpeed"]);
        effects.minion_revival_speed_modifier = super::round((speed - 1.0) * 100.0);
    }
    let offering = db.sum_by_name(ModType::Base, cfg, &["OfferingBaseLife"]);
    if offering > 0.0 {
        effects.offering_life = (offering * offering_life_factor(db, cfg)).round();
        effects.offering_cannot_be_damaged = (db
            .flag(cfg, "Condition:SelectedOfferingCreatedRecently")
            || cfg.condition("SelectedOfferingCreatedRecently"))
            && db.flag(cfg, "RecentlyCreatedOfferingsCannotBeDamaged");
    }
    if db.flag(cfg, "ShareHitLifeLeechWithAllies") {
        effects.ally_shared_life_leech_rate = out.life_leech_gain_rate;
    }
    let hit_thorns_chance = db
        .sum_by_name(ModType::Base, cfg, &["HitThornsChance"])
        .clamp(0.0, 100.0);
    effects.hit_thorns_chance = hit_thorns_chance;
    if hit_thorns_chance > 0.0
        && let Some(thorns_hit) = thorns_average_hit(db, cfg)
    {
        effects.hit_thorns_average_damage = super::round(thorns_hit * hit_thorns_chance / 100.0);
    }
    // Decimating Strike (Aerisvane's Wings / Judge, Jury, and Executioner):
    // triggers before a Hit deals damage against a Full Life enemy. The random
    // 5-30% removal band is absent from GameConstants, so report only the
    // deterministic eligibility state without inventing a percentage.
    let has_decimating_strike = db.flag(cfg, "DecimatingStrike");
    effects.decimating_strike_active = has_decimating_strike
        && cfg.flags.intersects(ModFlags::HIT)
        && (cfg.condition("EnemyFullLife") || db.flag(cfg, "Condition:EnemyFullLife"));
    enemy_recovery(env, &mut effects);
    if cfg.mode_effective {
        secondary_targets(env, &mut effects);
        killing_blow(env, &mut effects);
    }
    env.player.output.combat_effects = effects;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calc::actor::{Actor, ActorBaseStats};
    use crate::{ModDb, Modifier};

    #[test]
    fn non_finite_killing_blow_inputs_produce_zero_not_nan_or_inf() {
        for bad in [f64::INFINITY, f64::NEG_INFINITY, f64::NAN] {
            let mut db = ModDb::new();
            db.add_mod(Modifier::number(
                "OverkillDamageToNearbyPercent",
                ModType::Base,
                30.0,
            ));
            db.add_mod(Modifier::number(
                "KillingBlowOverkillDamage",
                ModType::Override,
                bad,
            ));
            db.add_mod(Modifier::number(
                "DecayTransferOnKillPercent",
                ModType::Base,
                20.0,
            ));
            db.add_mod(Modifier::number(
                "KillingBlowEnemyDecay",
                ModType::Override,
                bad,
            ));
            let mut player = Actor::new(80, ActorBaseStats::default());
            player.mod_db = db;
            let mut env = Env::new(player);
            env.cfg.mode_effective = true;
            let mut effects = CombatEffects::default();
            killing_blow(&env, &mut effects);
            assert_eq!(effects.overkill_nearby_damage, 0.0);
            assert_eq!(effects.decay_transferred_on_kill, 0.0);
        }
    }

    #[test]
    fn apply_abyssal_wasting_doubles_enemy_power_idempotently_in_presence() {
        let mut env = Env::new(Actor::new(80, ActorBaseStats::default()));
        env.cfg.mode_effective = true;
        env.cfg
            .set_pass_condition(PassCondition::EnemyInPresence, true);
        env.enemy.mod_db.add_mod(Modifier::flag("AbyssalWasted"));
        env.enemy.mod_db.add_mod(Modifier::number(
            "AbyssalWastingTime",
            ModType::Override,
            2.0,
        ));
        env.player
            .mod_db
            .add_mod(Modifier::flag("AbyssalWastingDoubleEnemyPower"));
        env.player.mod_db.add_mod(Modifier::number(
            "Multiplier:EnemyPower",
            ModType::Base,
            20.0,
        ));
        env.player
            .mod_db
            .add_mod(Modifier::number("WarcryPower", ModType::Base, 20.0));

        apply_abyssal_wasting(&mut env);
        apply_abyssal_wasting(&mut env);

        assert!(env.cfg.condition("EnemyAbyssalWasted"));
        assert_eq!(
            env.player
                .mod_db
                .sum_by_name(ModType::Base, &env.cfg, &["Multiplier:EnemyPower"]),
            40.0
        );
        assert_eq!(
            env.player
                .mod_db
                .sum_by_name(ModType::Base, &env.cfg, &["WarcryPower"]),
            40.0
        );
    }

    #[test]
    fn apply_abyssal_wasting_writes_short_enemy_resist_scales_explode_and_respects_cannot_blind() {
        let mut env = Env::new(Actor::new(80, ActorBaseStats::default()));
        env.cfg.mode_effective = true;
        env.enemy.mod_db.add_mod(Modifier::flag("AbyssalWasted"));
        env.enemy.mod_db.add_mod(Modifier::number(
            "AbyssalWastingTime",
            ModType::Override,
            2.0,
        ));
        env.player.mod_db.add_mod(Modifier::number(
            "AbyssalWastingFireResistance",
            ModType::Base,
            -15.0,
        ));
        env.player.mod_db.add_mod(Modifier::number(
            "AbyssalWastingColdResistance",
            ModType::Base,
            -10.0,
        ));
        env.player.mod_db.add_mod(Modifier::number(
            "AbyssalWastingLightningResistance",
            ModType::Base,
            -12.0,
        ));
        env.player.mod_db.add_mod(Modifier::number(
            "AbyssalWastingExplodeChance",
            ModType::Base,
            10.0,
        ));
        env.player.mod_db.add_mod(Modifier::number(
            "AbyssalWastingEffect",
            ModType::Inc,
            100.0,
        ));
        env.player
            .mod_db
            .add_mod(Modifier::flag("AbyssalWastingBlinds"));
        env.player.mod_db.add_mod(Modifier::flag("CannotBlind"));

        apply_abyssal_wasting(&mut env);
        apply_abyssal_wasting(&mut env);

        assert_eq!(
            env.enemy
                .mod_db
                .sum_by_name(ModType::Base, &env.cfg, &["FireResist"]),
            -30.0
        );
        assert_eq!(
            env.enemy
                .mod_db
                .sum_by_name(ModType::Base, &env.cfg, &["ColdResist"]),
            -20.0
        );
        assert_eq!(
            env.enemy
                .mod_db
                .sum_by_name(ModType::Base, &env.cfg, &["LightningResist"]),
            -24.0
        );
        assert_eq!(
            env.enemy
                .mod_db
                .sum_by_name(ModType::Base, &env.cfg, &["FireResistance"]),
            0.0
        );
        assert_eq!(
            env.player
                .mod_db
                .sum_by_name(ModType::Base, &env.cfg, &["EnemyExplodeChance"]),
            20.0
        );
        assert!(
            !env.enemy.mod_db.flag(&env.cfg, "Condition:Blinded"),
            "CannotBlind on player must prevent AbyssalWastingBlinds from blinding the enemy"
        );
    }

    #[test]
    fn maim_after_unpinned_does_not_activate_armour_break_maim_indicator() {
        let mut env = Env::new(Actor::new(80, ActorBaseStats::default()));
        env.cfg = CalcConfig::attack()
            .with_mode_effective(true)
            .with_condition("EnemyBecameUnpinnedRecently", true);
        env.player
            .mod_db
            .add_mod(Modifier::flag("MaimAfterUnpinned"));

        apply_maim_on_armour_break(&mut env);
        apply_maim_after_unpinned(&mut env);
        calculate(&mut env);

        assert!(env.cfg.condition("EnemyMaimed"));
        assert_eq!(
            env.enemy
                .mod_db
                .sum_by_name(ModType::Inc, &env.cfg, &["Evasion"]),
            -15.0
        );
        assert!(!env.player.output.combat_effects.armour_break_maim_active);
    }

    #[test]
    fn armour_break_maim_respects_age_and_immunities() {
        let setup = |age: f64, cannot_maim: bool, enemy_immune: bool| {
            let mut env = Env::new(Actor::new(80, ActorBaseStats::default()));
            env.cfg = CalcConfig::attack()
                .with_mode_effective(true)
                .with_condition("EnemyArmourFullyBroken", true);
            env.player
                .mod_db
                .add_mod(Modifier::flag("MaimOnFullArmourBreak"));
            if cannot_maim {
                env.player.mod_db.add_mod(Modifier::flag("CannotMaim"));
            }
            if enemy_immune {
                env.enemy.mod_db.add_mod(Modifier::flag("MaimImmune"));
            }
            env.enemy
                .mod_db
                .add_mod(Modifier::number("ArmourBreakTime", ModType::Override, age));
            apply_maim_on_armour_break(&mut env);
            calculate(&mut env);
            env
        };

        let active = setup(2.0, false, false);
        assert!(active.cfg.condition("EnemyMaimed"));
        assert!(active.player.output.combat_effects.armour_break_maim_active);

        let expired = setup(4.0, false, false);
        assert!(!expired.cfg.condition("EnemyMaimed"));
        assert!(
            !expired
                .player
                .output
                .combat_effects
                .armour_break_maim_active
        );

        let blocked_player = setup(2.0, true, false);
        assert!(
            !blocked_player
                .player
                .output
                .combat_effects
                .armour_break_maim_active
        );

        let blocked_enemy = setup(2.0, false, true);
        assert!(
            !blocked_enemy
                .player
                .output
                .combat_effects
                .armour_break_maim_active
        );
    }

    #[test]
    fn offering_life_factor_scales_tagged_minion_life_and_clamps_negative_more() {
        use crate::{ModTag, ModValue};

        let mut db = ModDb::new();
        db.add_mod(Modifier::number("OfferingLife", ModType::Inc, 20.0));
        // Tagged minion maximum Life (`+5% inc Life per 10 Int`, with Int = 40 -> +20% inc).
        let tagged_inc = Modifier::number("Life", ModType::Inc, 5.0).with_tag(ModTag::PerStat {
            stat: "Int".into(),
            div: 10.0,
            limit: None,
            limit_var: None,
            actor: None,
        });
        db.add_mod(Modifier::new(
            "MinionModifier",
            ModType::List,
            ModValue::NestedMods(vec![tagged_inc]),
        ));
        let mut cfg = CalcConfig::default();
        cfg.stats.insert("Int".into(), 40.0);
        // 1 + (20 + 20) / 100 = 1.40
        assert!((offering_life_factor(&db, &cfg) - 1.4).abs() < 1e-9);

        // Two < -100% More modifiers must clamp each factor at 0 instead of multiplying negatives.
        let mut neg_db = ModDb::new();
        for _ in 0..2 {
            neg_db.add_mod(Modifier::new(
                "MinionModifier",
                ModType::List,
                ModValue::NestedMods(vec![Modifier::number("Life", ModType::More, -150.0)]),
            ));
        }
        assert_eq!(offering_life_factor(&neg_db, &cfg), 0.0);
    }
}
