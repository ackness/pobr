//! Enemy modDB initialization (mirrors PoB2 `CalcSetup.lua`'s `enemyDB` injection section).
//!
//! Writes the monster level scaling table plus [`EnemyTier`] tier bonuses
//! into `Env.enemy.mod_db`, attributed to [`SourceKind::EnemyConfig`]. All
//! injected mods are BASE/MORE modifiers, read by offence calculations
//! (`offence.rs`) under `mode_effective`.
//!
//! **Data source**: the per-level table and tier presets are read from the
//! injected [`RuntimeConstants`] (`cfg.constants.monster_scaling` /
//! `.enemy_presets`, sourced from `base/monster_scaling.json` +
//! `base/enemy_presets.json`); without GameData the presets fall back to
//! `Default` (value-for-value equal to the JSON) and the per-level table is
//! empty (all monster stats 0) -- the table has no Rust copy.
//!
//! Design highlights (doc12 §4.2 / §5, accuracy-and-enemy.md §4,§5,§6):
//! - **Monster scaling**: `accuracy/evasion/armour` come from [`EnemyTierDefaults`] (tier multiplier already included).
//! - **Resistances**: `{Fire/Cold/Lightning}Resist BASE`, `ChaosResist BASE`;
//!   explicit enemy base-resistance inputs replace the corresponding preset.
//! - **Uber damage-taken penalty**: `DamageTaken MORE -70`.
//! - **Boss common debuff resistance**: `CurseEffectOnSelf/ExposureEffectOnSelf/SlowEffectOnSelf
//!   MORE -50` etc., weakening the effectiveness of our curses/exposure/slows against a Boss.
//! - **Condition state**: Boss → `Condition:Unique`/`RareOrUnique`; Pinnacle/Uber → `Condition:PinnacleBoss`.
//! - **Penetration**: `tier.pen()` only injects the enemy modDB's
//!   `Enemy<Element>Pen BASE` (consumed on the defence side by EHP/damage
//!   taken, vendor CalcDefence.lua:2363); it does **not** feed the player's offensive penetration.
//! - **Player-applied debuff channel (exposure/curse/armour break/wither)**:
//!   this step only provides the reduction hook [`reduce_enemy_exposure`]
//!   (exposure takes the strongest → writes a `*Resist BASE` deduction);
//!   actual debuff injection is appended by a downstream wave after calling
//!   [`setup_enemy`], which then calls [`reduce_enemy_exposure`].

use pobr_data::catalog::enemy_presets::{EnemyPresetsTable, EnemyTierPreset};
use pobr_data::catalog::monster_scaling::MonsterScalingTable;
use pobr_data::prelude::*;

use crate::{CalcConfig, ModDb, ModTag, Modifier};

use super::{Actor, Env};

/// Base magnitude of Intimidate's damage taken and damage dealt modifiers.
const INTIMIDATE_MAGNITUDE: f64 = 10.0;
/// Base less-damage magnitude of Debilitate (`BuffDefinitions.debilitate`).
const DEBILITATE_DAMAGE_LESS: f64 = 10.0;

/// `EnemyConfig` attribution source (a unified id prefix, so TraceGraph can
/// tell an enemy's inherent stats apart from our applied debuffs).
fn enemy_source(id: &str) -> ModifierSource {
    ModifierSource::new(SourceId::new(SourceKind::EnemyConfig, id))
}

pub(super) fn intimidate_magnitude(db: &ModDb, cfg: &CalcConfig, effects: &[&str]) -> f64 {
    let inc = db.sum_by_name(ModType::Inc, cfg, effects);
    let scale = ((1.0 + inc / 100.0) * db.more_by_name(cfg, effects)).max(0.0);
    (INTIMIDATE_MAGNITUDE * scale).floor()
}

fn intimidate_mods(magnitude: f64, origin: ModifierSource) -> [Modifier; 2] {
    [("DamageTaken", magnitude), ("Damage", -magnitude)].map(|(name, value)| {
        Modifier::number(name, ModType::Inc, value)
            .with_source("enemy intimidated_base")
            .with_origin(origin.clone())
            .with_tag(ModTag::condition("EnemyIntimidated", false))
    })
}

pub(super) fn apply_player_intimidate(env: &mut Env) {
    const FLAG: &str = "IntimidateThisEnemy";
    let db = &env.player.mod_db;
    if !env.cfg.mode_effective || !db.flag(&env.cfg, FLAG) {
        return;
    }
    let magnitude = intimidate_magnitude(db, &env.cfg, &["IntimidateEffect"]);
    let origin = db
        .flag_source(&env.cfg, FLAG)
        .cloned()
        .unwrap_or_else(|| enemy_source("intimidated_base"));
    env.cfg
        .set_pass_condition(super::PassCondition::EnemyIntimidated, true);
    // Every active player source uses the same magnitude. Replace the single
    // modifier pair even when the generic enemy condition is also checked.
    for modifier in intimidate_mods(magnitude, origin) {
        env.enemy.mod_db.replace_mod(modifier);
    }
}

/// The enemy's Evasion Rating, which the chance to hit it is checked against:
/// its base with the increases and multipliers on the enemy.
pub(crate) fn enemy_evasion(enemy: &Actor, cfg: &CalcConfig) -> f64 {
    enemy_rating(enemy, cfg, "Evasion", enemy.base.evasion)
}

/// The enemy's Accuracy Rating, which the chances to evade and to deflect its
/// hits are checked against.
pub fn enemy_accuracy(enemy: &Actor, cfg: &CalcConfig) -> f64 {
    enemy_rating(enemy, cfg, "Accuracy", enemy.base.accuracy)
}

/// The enemy's Accuracy Rating against a defending actor, applying the distance
/// falloff penalty when the defender has `EnemyAccuracyDistancePenalty` (Stay
/// Light, Use Cover / Vigilant View) and an enemy distance is configured.
pub fn enemy_accuracy_for_player(enemy: &Actor, player_db: &ModDb, cfg: &CalcConfig) -> f64 {
    let mut accuracy = enemy_accuracy(enemy, cfg);
    if player_db.flag(cfg, "EnemyAccuracyDistancePenalty")
        && !enemy.mod_db.flag(cfg, "NoAccuracyDistancePenalty")
        && let Some(distance) = cfg.skill_distance
    {
        let game = cfg.constants.game();
        let span = game.accuracy_falloff_end - game.accuracy_falloff_start;
        if span > 0.0 && distance > game.accuracy_falloff_start {
            let t = ((distance - game.accuracy_falloff_start) / span).clamp(0.0, 1.0);
            let factor = (1.0 - t * game.max_accuracy_range_penalty / 100.0).max(0.0);
            accuracy *= factor;
        }
    }
    accuracy
}

fn enemy_rating(enemy: &Actor, cfg: &CalcConfig, name: &str, scalar: f64) -> f64 {
    let names = [name];
    let db = &enemy.mod_db;
    // An environment built without `setup_enemy` holds the rating only as
    // the actor's scalar.
    let stored = db.sum_by_name(ModType::Base, cfg, &names);
    let base = if stored > 0.0 { stored } else { scalar };
    base * (1.0 + db.sum_by_name(ModType::Inc, cfg, &names) / 100.0) * db.more_by_name(cfg, &names)
}

/// Injects a numeric modifier attributed to `EnemyConfig` into the enemy modDB.
fn push_enemy_number(db: &mut ModDb, name: &str, mod_type: ModType, value: f64, id: &str) {
    db.add_mod(
        Modifier::number(ModName::from(name), mod_type, value)
            .with_source(format!("enemy {id}"))
            .with_origin(enemy_source(id)),
    );
}

/// Injects a numeric modifier attributed to `EnemyConfig` into the enemy
/// modDB that only takes effect under the effective-DPS view.
///
/// Tagged with `Condition:Effective` (derived from `mode_effective` by
/// [`CalcConfig::condition`](crate::CalcConfig::condition)): in the panel
/// view (`mode_effective == false`), these enemy-side debuff-resistance mods
/// (curse/exposure/slow effect-on-self) don't participate in aggregation, avoiding contamination of the raw DPS.
fn push_enemy_effective_number(
    db: &mut ModDb,
    name: &str,
    mod_type: ModType,
    value: f64,
    id: &str,
) {
    db.add_mod(
        Modifier::number(ModName::from(name), mod_type, value)
            .with_source(format!("enemy {id}"))
            .with_origin(enemy_source(id))
            .with_tag(ModTag::condition("Effective", false)),
    );
}

/// Injects an Effective-only boss condition (`Condition:<name>`).
/// Mirrors ConfigOptions.lua's enemyIsBoss presets; panel calculations must
/// not acquire Unique/RareOrUnique/PinnacleBoss merely from the selected tier.
fn push_enemy_condition(db: &mut ModDb, condition: &str, id: &str) {
    db.add_mod(
        Modifier::number(
            ModName::from(format!("Condition:{condition}")),
            ModType::Flag,
            1.0,
        )
        .with_source(format!("enemy {id}"))
        .with_origin(enemy_source(id))
        .with_tag(ModTag::condition("Effective", false)),
    );
}

/// Computes tier defaults from the injected runtime constants pack
/// (`cfg.constants`'s `monster_scaling` + `enemy_presets`), replacing the old
/// `EnemyTierDefaults::compute`'s direct lookup into a hardcoded copy of the
/// table (deleted).
///
/// The formula follows the **exact same operation order** as the old path
/// (level is clamped to the tier's floor first, then the MaxEnemyLevel
/// ceiling; multipliers divide by 100 first, then multiply the table value),
/// so it reproduces the old output bit for bit from the imported table.
///
/// Falls back to the `Default` tier presets (the old Rust tier constants)
/// when the injected data is missing a tier (corrupted enemy_presets),
/// still reading the injected per-level table, staying computable with zero I/O.
fn tier_defaults_from_constants(
    constants: &RuntimeConstants,
    config_level: u32,
    tier: EnemyTier,
) -> EnemyTierDefaults {
    if let Some(preset) = constants.enemy_presets.tier_for(tier) {
        return tier_defaults(
            &constants.enemy_presets,
            preset,
            &constants.monster_scaling,
            config_level,
        );
    }
    let presets = EnemyPresetsTable::default();
    let preset = presets
        .tier_for(tier)
        .expect("the default enemy presets cover every tier");
    tier_defaults(&presets, preset, &constants.monster_scaling, config_level)
}

fn tier_defaults(
    presets: &EnemyPresetsTable,
    preset: &EnemyTierPreset,
    scaling: &MonsterScalingTable,
    config_level: u32,
) -> EnemyTierDefaults {
    // Ensures the level meets the tier's minimum requirement, and clamps it to MaxEnemyLevel (same order as the old compute).
    let level = config_level
        .max(preset.min_level)
        .min(presets.max_enemy_level);
    let armour_mult = preset.armour_mult_pct.value() / 100.0;
    let evasion_mult = preset.evasion_mult_pct.value() / 100.0;
    EnemyTierDefaults {
        level,
        accuracy: scaling.accuracy_at(level),
        evasion: scaling.evasion_at(level) as f64 * evasion_mult,
        armour: scaling.armour_at(level) as f64 * armour_mult,
        life: scaling.life_at(level),
        elemental_resist: preset.elemental_resist_bonus,
        chaos_resist: preset.chaos_resist_bonus,
        pen: preset.pen,
        damage_taken_more: preset.damage_taken_more(),
        base_damage_for_ehp: scaling.damage_at(level)
            * presets.ehp_base_damage_mult
            * preset.dps_mult.value(),
    }
}

/// Initializes `Env.enemy` from `(enemy_level, tier)`: writes `enemy.base`
/// (the scalar compatibility entry point) plus `enemy.mod_db` (full modifiers).
///
/// `config_level`: the user-configured monster level (`0` means follow the
/// character's level; the caller resolves this to a concrete value first).
/// When `config_level == 0`, falls back to `min(MaxEnemyLevel, player.level)`
/// (the ceiling reads the injected `cfg.constants.enemy_presets.max_enemy_level`, Default fallback = 85).
///
/// Data source: the per-level table/tier presets read from `env.cfg.constants`
/// (the injection pipeline) -- the caller must call this function **after**
/// `set_constants` (`calculate_with_data` already follows this order). The
/// per-level table has no Rust copy: without injection it is empty and every
/// enemy stat would be 0, which debug builds reject here.
///
/// Add interpreted enemy configuration before this step: an explicit
/// `config.enemy<Type>Resist` BASE, including zero, replaces only that
/// resistance's preset. Exposure, curses and final OVERRIDE mods remain separate.
pub fn setup_enemy(env: &mut Env, config_level: u32, tier: EnemyTier) {
    let constants = &env.cfg.constants;
    debug_assert!(
        constants.monster_scaling.is_loaded(),
        "setup_enemy needs the imported monster_scaling table (set_constants first)"
    );
    let resolved_level = if config_level == 0 {
        (env.player.level as u32).min(constants.enemy_presets.max_enemy_level)
    } else {
        config_level
    };
    let defaults = tier_defaults_from_constants(constants, resolved_level, tier);

    // --- Updates env.enemy in place (mirrors PoB2 CalcSetup.lua:682-691:
    // enemyDB is a persistent, incrementally-built db, not an actor that's
    // replaced wholesale). base scalars are written from the tier scaling;
    // tier mods are **appended** to the existing mod_db, preserving any
    // enemy mods already injected before setup_enemy (exposure, physical
    // damage reduction, custom enemy mods, etc.).
    env.enemy.level = defaults.level.max(1) as u8;
    env.enemy.base.accuracy = defaults.accuracy as f64;
    env.enemy.base.evasion = defaults.evasion;
    env.enemy.base.armour = defaults.armour;
    // These are base-resistance inputs, not additional resistances and not
    // final overrides. Exposure/curses must still lower them; Rakiata's Flow
    // then inverts the resulting resistance for hits, never for ignite.
    let [fire, cold, lightning, _chaos] = [
        ("FireResist", "fire_resist", defaults.elemental_resist),
        ("ColdResist", "cold_resist", defaults.elemental_resist),
        (
            "LightningResist",
            "lightning_resist",
            defaults.elemental_resist,
        ),
        ("ChaosResist", "chaos_resist", defaults.chaos_resist),
    ]
    .map(|(name, id, preset)| {
        let input_id = format!("config.enemy{name}");
        let configured = env
            .enemy
            .mod_db
            .named(name)
            .filter(|modifier| {
                modifier.mod_type == ModType::Base
                    && modifier.matches(&env.cfg)
                    && modifier.origin.as_ref().is_some_and(|origin| {
                        origin.source_id.kind == SourceKind::EnemyConfig
                            && origin.source_id.id == input_id
                    })
            })
            .filter_map(|modifier| modifier.effective_number(&env.cfg))
            .fold(None, |sum, value| Some(sum.unwrap_or(0.0) + value));
        if let Some(value) = configured {
            value
        } else {
            if preset != 0.0 {
                push_enemy_number(&mut env.enemy.mod_db, name, ModType::Base, preset, id);
            }
            preset
        }
    });
    env.enemy.base.fire_resistance = fire;
    env.enemy.base.cold_resistance = cold;
    env.enemy.base.lightning_resistance = lightning;
    inject_enemy_mods(&mut env.enemy.mod_db, &defaults, tier, constants);
    inject_ehp_damage_placeholder(&mut env.enemy.mod_db, constants, defaults.level, tier);

    // The tier preset's **player-side** mod group (data-driven:
    // `enemy_presets.json::tiers[].player_mods`; vendor ConfigOptions.lua
    // L2007-2008 etc.'s `modList:NewMod("WarcryPower","BASE",20, "Boss")` +
    // `Multiplier:EnemyPower`, shared across Boss/Pinnacle/Uber). The first
    // consumer is the warcry uptime engine (`calc::warcry`'s WarcryPower sum,
    // CalcPerform.lua:2120). effective_only entries (none currently in
    // player_mods) are conservatively skipped, avoiding introducing enemy interaction into the panel view.
    if let Some(preset) = env.cfg.constants.enemy_presets.tier_for(tier) {
        let player_mods: Vec<crate::Modifier> = preset
            .player_mods
            .iter()
            .filter(|m| !m.effective_only)
            .filter_map(|m| {
                let mod_type = match m.mod_type.as_str() {
                    "BASE" => ModType::Base,
                    "INC" => ModType::Inc,
                    "MORE" => ModType::More,
                    _ => return None, // Unknown type: conservatively skipped (defensive against data corruption).
                };
                Some(
                    crate::Modifier::number(m.name.as_str(), mod_type, m.value)
                        .with_source(m.source_label.clone())
                        .with_origin(ModifierSource::new(SourceId::new(
                            SourceKind::EnemyConfig,
                            format!("tier_player.{}.{}", preset.id, m.name),
                        ))),
                )
            })
            .collect();
        env.player.mod_db.add_list(player_mods);
    }

    // Note: a Boss's inherent elemental penetration (Pinnacle 3 / Uber 8,
    // vendor `pinnacleBossPen = 15/5` / `uberBossPen = 40/5`,
    // Modules/Data.lua:231/:233) **only applies on the defence side** -- the
    // `enemy{Fire,Cold,Lightning}Pen` config var has no apply function
    // (ConfigOptions.lua:2269-2273, generates no mod), and is only read at
    // CalcDefence.lua:2363 to fold into the player's damage-taken resistance
    // (`resMult = 1 − max(resist − enemyPen, 0)/100`). The corresponding
    // PoBR channel is the `Enemy{Fire,Cold,Lightning}Pen` injected by
    // `inject_ehp_damage_placeholder` (consumed by `ehp::fill_ehp_pob2`). A
    // past version also injected this into the player modDB's
    // `ElementalPenetration BASE` (boosting our offensive penetration) --
    // but vendor's offence-side penetration at CalcOffence.lua:4143 only
    // reads the player's skillModList, with no boss source at all; that
    // injection was a reversed, spurious compensation and has been removed.
}

/// Writes monster ratings and non-resistance tier bonuses into the enemy modDB.
///
/// Boss poise combines unique rarity with the representative game monster's
/// variety percentage. Both are Effective-gated. The vendor preset's extra
/// poise entries remain unused; `boss_poise_thresholds` supplies the game rows.
fn inject_enemy_mods(
    db: &mut ModDb,
    defaults: &EnemyTierDefaults,
    tier: EnemyTier,
    constants: &RuntimeConstants,
) {
    // Monster scaling: accuracy / evasion / armour (tier multiplier already applied within defaults).
    push_enemy_number(
        db,
        "Accuracy",
        ModType::Base,
        defaults.accuracy as f64,
        "accuracy",
    );
    push_enemy_number(db, "Evasion", ModType::Base, defaults.evasion, "evasion");
    push_enemy_number(db, "Armour", ModType::Base, defaults.armour, "armour");

    // Uber: DamageTaken MORE -70 (reduced damage taken).
    if defaults.damage_taken_more != 0.0 {
        push_enemy_number(
            db,
            "DamageTaken",
            ModType::More,
            defaults.damage_taken_more,
            "uber_damage_taken",
        );
    }

    // Boss common debuff resistance (shared by Boss/Pinnacle/Uber; accuracy-and-enemy.md §5).
    // These three effect-on-self mods weaken the effectiveness of our
    // curses/exposure/slows against a Boss, and only take effect under the
    // effective-DPS view (`mode_effective`) -- hence the `Condition:Effective` gate.
    if tier.is_boss() {
        push_enemy_effective_number(
            db,
            "CurseEffectOnSelf",
            ModType::More,
            -50.0,
            "boss_curse_effect",
        );
        push_enemy_effective_number(
            db,
            "ExposureEffectOnSelf",
            ModType::More,
            -50.0,
            "boss_exposure_effect",
        );
        push_enemy_effective_number(
            db,
            "SlowEffectOnSelf",
            ModType::More,
            -50.0,
            "boss_slow_effect",
        );
        push_enemy_effective_number(
            db,
            "PoiseThreshold",
            ModType::More,
            500.0,
            "boss_poise_threshold",
        );
        push_enemy_effective_number(
            db,
            "PoiseThreshold",
            ModType::More,
            f64::from(constants.boss_poise_thresholds.for_tier(tier)) - 100.0,
            "boss_variety_poise_threshold",
        );
        push_enemy_condition(db, "Unique", "boss_unique");
        push_enemy_condition(db, "RareOrUnique", "boss_rare_or_unique");
    }
    if tier.is_pinnacle_or_uber() {
        push_enemy_condition(db, "PinnacleBoss", "pinnacle_boss");
    }

    // Game KeywordPopups[252] Daze: a Dazed enemy receives 50% more Stun Buildup.
    db.add_mod(
        Modifier::number("StunBuildup", ModType::More, 50.0)
            .with_source("enemy dazed_base")
            .with_origin(enemy_source("dazed_base"))
            .with_tag(ModTag::condition("EnemyDazed", false)),
    );

    // BuffDefinitions.intimidated grants base_damage_taken_+% and damage_+%.
    db.add_list(intimidate_mods(
        INTIMIDATE_MAGNITUDE,
        enemy_source("intimidated_base"),
    ));
    // BuffDefinitions.debilitate (`debilitate_damage_+%_final`) makes
    // Debilitated enemies deal 10% less damage.
    db.add_mod(
        Modifier::number("Damage", ModType::More, -DEBILITATE_DAMAGE_LESS)
            .with_source("enemy debilitated_base")
            .with_origin(enemy_source("debilitated_base"))
            .with_tag(ModTag::condition("EnemyDebilitated", false)),
    );
    // Crushed lowers Physical Damage Reduction by 15 (the debuff's stat
    // `base_additional_physical_damage_reduction_%`), below zero too, so the
    // target then takes more physical damage.
    db.add_mod(
        Modifier::number(
            ModName::from("PhysicalDamageReduction"),
            ModType::Base,
            -CRUSHED_PHYSICAL_DAMAGE_REDUCTION,
        )
        .with_source("enemy crushed_base")
        .with_origin(enemy_source("crushed_base"))
        .with_tag(ModTag::condition("EnemyCrushed", false)),
    );
}

/// Injects the EHP incoming-damage placeholder: turns vendor
/// ConfigOptions.lua:1982-1996's enemy single-hit damage default placeholder
/// (the `enemy<X>Damage` config placeholder) into the enemy modDB's
/// `Enemy<X>Damage` BASE -- `default = round(monsterDamageTable[lv] ×
/// ehp_base_damage_mult × DPSMult)`, with chaos additionally `round(/chaos_damage_div)`
/// (the value assembly lives in `ehp::enemy_damage_placeholder`).
///
/// Behaviorally neutral: the injected ModNames are currently only consumed
/// by the new EHP pipeline (`ehp::assemble_enemy_damage`), and every output
/// lands on new fields -- existing output parity is unchanged value-for-value.
/// Once config_interpreter takes over the `enemy<X>Damage` configInput, this
/// injection degenerates into the placeholder path used when there's no config.
fn inject_ehp_damage_placeholder(
    db: &mut ModDb,
    constants: &RuntimeConstants,
    level: u32,
    tier: EnemyTier,
) {
    let damage = super::ehp::enemy_damage_placeholder(constants, level, tier);
    for (name, value) in [
        ("EnemyPhysicalDamage", damage.physical),
        ("EnemyFireDamage", damage.fire),
        ("EnemyColdDamage", damage.cold),
        ("EnemyLightningDamage", damage.lightning),
        ("EnemyChaosDamage", damage.chaos),
    ] {
        if value > 0.0 {
            push_enemy_number(db, name, ModType::Base, value, "ehp_damage_placeholder");
        }
    }
    // Enemy elemental penetration placeholder (vendor ConfigOptions.lua:2072-2074 / :2113-2115:
    // the Pinnacle/Uber presets set the `enemy{Lightning,Cold,Fire}Pen`
    // config placeholder to `pinnacleBossPen = 15/5 = 3` /
    // `uberBossPen = 40/5 = 8`, Modules/Data.lua:231/:233; the defence-side
    // consumption is at CalcDefence.lua:2328 (gated by EnemyCannotPen) / :2363
    // `resMult = 1 − max(resist − enemyPen, 0)/100`). The data comes from
    // enemy_presets.json's `tiers[].pen`; chaos/physical have no pen (vendor's
    // presets only set the three elements). Only the new EHP pipeline
    // (`ehp::fill_ehp_pob2`) consumes this ModName group.
    let presets = &constants.enemy_presets;
    let pen = presets.tier_for(tier).map_or_default(|preset| preset.pen);
    if pen != 0.0 {
        for name in ["EnemyFirePen", "EnemyColdPen", "EnemyLightningPen"] {
            push_enemy_number(db, name, ModType::Base, pen, "boss_ele_pen_placeholder");
        }
    }
}

/// "N% increased Magnitude of Daze" (`daze_magnitude_+%`, `DazeMagnitude`) scales the Stun Buildup a Dazed enemy
/// takes (50% more by default, `inject_enemy_mods`). The factor on the buildup is `1 + 0.5 * (1 + increased)`, and
/// the enemy already carries the `1.5`, so the extra multiplier added here is `(1 + 0.5 * (1 + i)) / 1.5`, which
/// is `1 + i / 3`. Gated on the same `EnemyDazed` state; nothing is added without a Daze Magnitude modifier.
pub fn scale_enemy_daze(db: &mut ModDb, player_db: &ModDb, cfg: &CalcConfig) {
    let increased = player_db.sum_by_name(ModType::Inc, cfg, &["DazeMagnitude"]);
    if increased == 0.0 {
        return;
    }
    db.add_mod(
        Modifier::number(
            "StunBuildup",
            ModType::More,
            100.0 * increased / 100.0 / 3.0,
        )
        .with_source("enemy dazed_magnitude")
        .with_origin(enemy_source("dazed_magnitude"))
        .with_tag(ModTag::condition("EnemyDazed", false)),
    );
}

/// Incision stacks on the enemy give it a chance to be inflicted with Bleeding when hit: "Supported Skills inflict
/// Incision on Hit, which causes Enemies to be increasingly more likely to be inflicted with Bleeding", each stack
/// applying 10% up to 10 stacks (the stack input is clamped to the maximum). The stacks are the configured
/// `Multiplier:IncisionStack` (effective mode), counted only when the character can inflict Incision; the chance is
/// the enemy's own `SelfBleedChance`, the input every bleed already reads. "N% increased effect of Incision" scales
/// the chance. Stacks are removed by the Bleeding they cause, so the configured count is the stacks present when the
/// hit lands; nothing is simulated.
pub const INCISION_BLEED_CHANCE_PER_STACK: f64 = 10.0;

/// Adds the Incision-derived bleed chance to the enemy (see `INCISION_BLEED_CHANCE_PER_STACK`).
pub fn apply_enemy_incision(db: &mut ModDb, player_db: &ModDb, cfg: &CalcConfig) {
    if !player_db.flag(cfg, "Condition:CanInflictIncision") {
        return;
    }
    let stacks = db.sum_by_name(ModType::Base, cfg, &["Multiplier:IncisionStack"]);
    if stacks <= 0.0 {
        return;
    }
    let increased = player_db.sum_by_name(ModType::Inc, cfg, &["IncisionEffect"]);
    let effect = (1.0 + increased / 100.0).max(0.0);
    db.add_mod(
        Modifier::number(
            "SelfBleedChance",
            ModType::Base,
            INCISION_BLEED_CHANCE_PER_STACK * stacks * effect,
        )
        .with_source("enemy incision")
        .with_origin(enemy_source("incision")),
    );
}

/// Reduce each element to its strongest fully scaled Exposure application.
/// Extra Exposure is added before the player's global and source-specific
/// effect and the target's effect-on-self. ExposureMin can raise the result.
pub fn reduce_enemy_exposure(db: &mut ModDb, player_db: &ModDb, cfg: &CalcConfig) -> bool {
    let exposure_effect_on_self = db.more_by_name(cfg, &["ExposureEffectOnSelf"]);
    let cfg = &with_exposure_sources(db, player_db, cfg);
    // Refraction's banner: whole thousands of Armour, capped at 50% in 1.0
    // before comparing with independent sources or applying enemy debuff effect.
    let banner_exposure = player_db.sum_by_name(
        ModType::Base,
        cfg,
        &[crate::calc::constants::ELEMENTAL_EXPOSURE_PER_1000_ARMOUR],
    ) * (cfg.stats.get("Armour").copied().unwrap_or(0.0) / 1000.0).floor();
    let banner_exposure = if cfg.constants.poe_1_0_enemy_rules {
        banner_exposure.min(50.0)
    } else {
        banner_exposure
    };
    let mut exposed = false;
    for (exposure_name, resist_name, extra_name, effect_name) in [
        (
            "FireExposure",
            "FireResist",
            "ExtraFireExposure",
            "FireExposureEffect",
        ),
        (
            "ColdExposure",
            "ColdResist",
            "ExtraColdExposure",
            "ColdExposureEffect",
        ),
        (
            "LightningExposure",
            "LightningResist",
            "ExtraLightningExposure",
            "LightningExposureEffect",
        ),
    ] {
        let extra = player_db.sum_by_name(ModType::Base, cfg, &["ExtraExposure", extra_name]);
        let scale = |raw: f64, source: Option<&str>| {
            if raw <= 0.0 {
                return 0.0;
            }
            let effect_inc = player_db.sum_where(ModType::Inc, cfg, &[effect_name], |modifier| {
                modifier
                    .exposure_source()
                    .is_none_or(|id| Some(id) == source)
            });
            let magnitude =
                ((raw + extra) * (1.0 + effect_inc / 100.0) * exposure_effect_on_self).floor();
            player_db
                .override_(cfg, "ExposureMin")
                .map_or(magnitude, |min| magnitude.max(min))
        };
        let magnitude = db
            .max_scaled_by_name(ModType::Base, cfg, &[exposure_name], |modifier, raw| {
                scale(raw, modifier.exposure_source())
            })
            .max(scale(banner_exposure, None));
        if magnitude > 0.0 {
            exposed = true;
            db.add_mod(
                Modifier::number(ModName::from(resist_name), ModType::Base, -magnitude)
                    .with_source(format!("exposure {exposure_name}"))
                    .with_origin(
                        enemy_source("exposure")
                            .with_parent(SourceId::new(SourceKind::EnemyConfig, exposure_name)),
                    ),
            );
        }
    }
    exposed
}

/// How much Physical Damage Reduction a Crushed target loses.
const CRUSHED_PHYSICAL_DAMAGE_REDUCTION: f64 = 15.0;

/// The elements exposure lowers the resistance of, paired with the
/// calculation-pass condition each configured exposure waits for.
pub const EXPOSURE_ELEMENTS: [(&str, super::PassCondition); 3] = [
    ("Fire", super::PassCondition::CanApplyFireExposure),
    ("Cold", super::PassCondition::CanApplyColdExposure),
    ("Lightning", super::PassCondition::CanApplyLightningExposure),
];

pub fn is_exposure(name: &str) -> bool {
    matches!(name, "FireExposure" | "ColdExposure" | "LightningExposure")
}

pub fn is_exposure_effect(name: &str) -> bool {
    matches!(
        name,
        "FireExposureEffect" | "ColdExposureEffect" | "LightningExposureEffect"
    )
}

/// `cfg` with `CanApply<Element>Exposure` set for each element the character
/// can apply exposure of. Exposure is a debuff the character inflicts, so the
/// configured "Is the enemy Exposed to Fire?" holds only with a source: a
/// skill or support that inflicts it (the orchestration sets the condition
/// for any skill group that does), a "chance to inflict Fire Exposure" or an
/// "inflict Exposure" modifier on the character, a banner applying exposure
/// per Armour, or exposure already on the enemy from something other than the
/// configuration.
fn with_exposure_sources(db: &ModDb, player_db: &ModDb, cfg: &CalcConfig) -> CalcConfig {
    let mut cfg = cfg.clone();
    let inflicts_any = player_db.flag(&cfg, "InflictExposure")
        || player_db.sum_by_name(
            ModType::Base,
            &cfg,
            &[crate::calc::constants::ELEMENTAL_EXPOSURE_PER_1000_ARMOUR],
        ) > 0.0;
    for (cond, chance_name, exposure_name) in [
        (
            super::PassCondition::CanApplyFireExposure,
            "FireExposureChance",
            "FireExposure",
        ),
        (
            super::PassCondition::CanApplyColdExposure,
            "ColdExposureChance",
            "ColdExposure",
        ),
        (
            super::PassCondition::CanApplyLightningExposure,
            "LightningExposureChance",
            "LightningExposure",
        ),
    ] {
        if cfg.condition(cond.as_str()) {
            continue;
        }
        let can_apply = inflicts_any
            || player_db.sum_by_name(ModType::Base, &cfg, &[chance_name]) > 0.0
            // Read without the condition set, so the configured exposure
            // itself does not count.
            || db.max_of_by_name(ModType::Base, &cfg, &[exposure_name]) > 0.0;
        if can_apply {
            cfg.set_pass_condition(cond, true);
        }
    }
    cfg
}

/// Convenience constructor: builds a complete `Env` from a player [`Actor`] and
/// the imported runtime constants (player + enemy scaling + cfg).
///
/// Only the enemy side is populated, by [`setup_enemy`]. Nothing is written to
/// the player modDB here — equipment, tree and gem sources are the caller's job.
pub fn env_with_enemy(
    player: Actor,
    constants: impl Into<std::sync::Arc<RuntimeConstants>>,
    config_level: u32,
    tier: EnemyTier,
) -> Env {
    let mut env = Env::new(player);
    env.cfg.constants = constants.into();
    setup_enemy(&mut env, config_level, tier);
    env
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calc::ActorBaseStats;

    #[test]
    fn apply_player_intimidate_requires_effective_mode() {
        let build_env = |mode_effective: bool| {
            let mut env = Env::new(Actor::new(80, ActorBaseStats::default()));
            env.cfg = CalcConfig::attack().with_mode_effective(mode_effective);
            env.player.mod_db.add_list([
                Modifier::flag("IntimidateThisEnemy"),
                Modifier::number("IntimidateEffect", ModType::Inc, 25.0),
            ]);
            apply_player_intimidate(&mut env);
            env
        };

        // Panel view (`mode_effective == false`): enemy debuff must not leak.
        let panel = build_env(false);
        assert!(!panel.cfg.condition("EnemyIntimidated"));
        assert_eq!(
            panel
                .enemy
                .mod_db
                .sum_by_name(ModType::Inc, &panel.cfg, &["DamageTaken"]),
            0.0
        );
        assert_eq!(
            panel
                .enemy
                .mod_db
                .sum_by_name(ModType::Inc, &panel.cfg, &["Damage"]),
            0.0
        );

        // Effective view (`mode_effective == true`): sets condition and scaled debuffs.
        let effective = build_env(true);
        assert!(effective.cfg.condition("EnemyIntimidated"));
        assert_eq!(
            effective
                .enemy
                .mod_db
                .sum_by_name(ModType::Inc, &effective.cfg, &["DamageTaken"]),
            12.0
        );
        assert_eq!(
            effective
                .enemy
                .mod_db
                .sum_by_name(ModType::Inc, &effective.cfg, &["Damage"]),
            -12.0
        );
    }

    #[test]
    fn enemy_accuracy_for_player_distance_falloff_and_immunity() {
        let mut enemy = Actor::new(80, ActorBaseStats::default());
        enemy.base.accuracy = 1000.0;
        let mut player_db = ModDb::new();
        player_db.add_mod(Modifier::flag("EnemyAccuracyDistancePenalty"));

        // Without distance or without player flag: no penalty.
        let base_cfg = CalcConfig::attack();
        assert_eq!(
            enemy_accuracy_for_player(&enemy, &player_db, &base_cfg),
            1000.0
        );
        assert_eq!(
            enemy_accuracy_for_player(
                &enemy,
                &ModDb::new(),
                &base_cfg.clone().with_skill_distance(Some(90.0)),
            ),
            1000.0
        );

        // Default falloff: start=20, end=90, max_penalty=90%.
        for (distance, expected) in [
            (0.0, 1000.0),
            (20.0, 1000.0),
            (55.0, 550.0),
            (90.0, 100.0),
            (120.0, 100.0),
        ] {
            let cfg = base_cfg.clone().with_skill_distance(Some(distance));
            let actual = enemy_accuracy_for_player(&enemy, &player_db, &cfg);
            assert!(
                (actual - expected).abs() < 1e-9,
                "distance={distance}: expected {expected}, got {actual}"
            );
        }

        // Enemy immunity suppresses the distance penalty at every range.
        enemy
            .mod_db
            .add_mod(Modifier::flag("NoAccuracyDistancePenalty"));
        let far_cfg = base_cfg.with_skill_distance(Some(90.0));
        assert_eq!(
            enemy_accuracy_for_player(&enemy, &player_db, &far_cfg),
            1000.0
        );
    }
}
