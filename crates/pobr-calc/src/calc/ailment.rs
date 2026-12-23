//! Ailment and debuff DoT calculation (08-mechanics §2.4, §2.5; `docs/mechanics/reference/ailments.md`).
//!
//! Damaging ailments' magnitude is based on the pre-mitigation hit: bleed/poison use
//! physical/chaos, ignite uses fire. Magnitude is then scaled by the corresponding ailment
//! damage inc/more and duration modifier.
//! Corrupted Blood is not bleeding — it goes through [`DebuffInstance`] (up to 10 stacks).
//!
//! ## Chance to apply / effMult / crit weighting (matches PoB2 `CalcOffence.lua`'s ailment
//! section line by line)
//!
//! - **Chance to apply** (gap: no-ailment-chance-pipeline):
//!   - Chance-derived ailments (ignite/shock): `finalChance = clamp(100,
//!     (hitAvg/threshold * ChanceMultiplier + base) * (1 + inc/100) * more)`
//!     (PoB2 `hitElementalAilmentChance`; `ShockChanceMultiplier=25`, `IgniteChanceMultiplier=20`).
//!   - Intrinsic-chance ailments (bleed/poison): `chance = clamp(100, base * (1 + inc/100) * more)`,
//!     with base coming from `BleedChance`/`PoisonChance`/`AilmentChance` (+ the enemy's `Self<Ailment>Chance`).
//!     **Chance of 0 → doesn't apply** (PoE2: even a huge physical hit doesn't bleed if `BleedChance=0`).
//! - **Crit weighting** (gap: ailment-crit-weighting-missing): the base damage is weighted by
//!   hit/crit source
//!   `baseFromHit = sourceHitDmg·chanceFromHit/total + sourceCritDmg·chanceFromCrit/total`
//!   (PoB2 `calcAilmentDamage`). The `AilmentsAreNeverFromCrit` flag forces the non-crit path.
//! - **effMult** (gap: ailment-effmult-missing): the DoT is corrected by the enemy's
//!   corresponding resistance + `DamageTaken`/`DamageTakenOverTime`/`<Type>DamageTaken*`:
//!   `effMult = (1 - resist/100) * (1 + takenInc/100) * takenMore`, only under `mode_effective`.
//! - **Panel DPS convention**: pobr changes "unconditionally output the DoT" to "chance × DoT
//!   expected value" (stacking/StackPotential deferred; see `13-gap-analysis`). Magnitude is
//!   still kept separately.
//!
//! Source: PoB2 `src/Modules/CalcOffence.lua` (`calcAilmentDamage` / `calcDamagingAilmentOutputs`
//!       / `Calculate scaling threshold ailment chance` / the effMult section), docs/mechanics/reference/ailments.md.

use std::borrow::Cow;

use pobr_data::monster::{
    CHILL_EFFECT_MULTIPLIER, CHILL_MAX_EFFECT, CHILL_MIN_EFFECT, ELECTROCUTE_DAMAGE_SCALE,
    FREEZE_DAMAGE_SCALE, IGNITE_CHANCE_MULTIPLIER, PLAYER_AILMENT_THRESHOLD_LIFE_FACTOR,
    SHOCK_CHANCE_MULTIPLIER,
};
use pobr_data::prelude::*;

use crate::{CalcConfig, ModDb, TraceGraph, TraceNodeId, TraceOperation};

use super::output::StoredDamageRange;
use super::{DamageComponent, round};

/// The hit-source damage for one damaging ailment type (pre-mitigation average hit, split into
/// a non-crit and a crit figure).
///
/// `hit_avg` is the non-crit average hit (from damage_components); `crit_avg` is the crit
/// average hit (= `hit_avg × crit_multiplier`, PoB2 `<Type>CritAverage`). `crit_chance` is a fraction.
#[derive(Debug, Clone, Copy)]
pub struct AilmentSource {
    pub hit_avg: f64,
    pub crit_avg: f64,
    pub crit_chance: f64,
}

impl AilmentSource {
    /// Constructs from the non-crit average hit + crit multiplier + crit chance.
    /// When `never_from_crit=true` (`AilmentsAreNeverFromCrit`), the crit source is set to the
    /// non-crit damage and the crit chance is zeroed.
    pub fn new(
        hit_avg: f64,
        crit_multiplier: f64,
        crit_chance: f64,
        never_from_crit: bool,
    ) -> Self {
        if never_from_crit {
            Self {
                hit_avg,
                crit_avg: hit_avg,
                crit_chance: 0.0,
            }
        } else {
            Self {
                hit_avg,
                crit_avg: round(hit_avg * crit_multiplier),
                crit_chance,
            }
        }
    }
}

/// The base source damage after ailment application chance + crit weighting (the pure-function
/// version of `calcAilmentDamage`).
///
/// Returns `(chance, base_source_damage)`:
/// - `chance` (fraction 0..1) = `chanceFromHit + chanceFromCrit`, where
///   `chanceFromHit = chanceOnHit·(1-critChance)`, `chanceFromCrit = chanceOnCrit·critChance`.
/// - `base_source_damage` = `sourceHitDmg·chanceFromHit/total + sourceCritDmg·chanceFromCrit/total`
///   (degenerates to the non-crit damage when total=0, with chance 0).
///
/// Source: PoB2 `CalcOffence.lua::calcAilmentDamage`.
pub fn weighted_source_damage(
    source: &AilmentSource,
    chance_on_hit: f64,
    chance_on_crit: f64,
) -> (f64, f64) {
    // chance_on_hit/crit are **percentage points** (0..100, PoB2's convention); crit_chance is a fraction.
    let crit_chance = source.crit_chance.clamp(0.0, 1.0);
    let chance_from_hit = chance_on_hit * (1.0 - crit_chance);
    let chance_from_crit = chance_on_crit * crit_chance;
    let total = chance_from_hit + chance_from_crit;
    if total <= 0.0 {
        // No chance to apply: base falls back to the non-crit damage (matches PoB2: baseVal
        // takes sourceHitDmg), chance=0.
        return (0.0, source.hit_avg);
    }
    // total cancels out in the ratio inside base, so it doesn't matter whether it's expressed as
    // percentage points or a fraction.
    let base =
        source.hit_avg * chance_from_hit / total + source.crit_avg * chance_from_crit / total;
    // Chance to apply = chanceFromHit + chanceFromCrit (percentage points) → fraction, clamp [0,1].
    let chance = (total / 100.0).clamp(0.0, 1.0);
    (round(chance), round(base))
}

/// Chance-derived application chance (ignite/shock), returns `(chance_on_hit, chance_on_crit)`
/// (percentage points, clamped to 100).
///
/// `hit_avg`/`crit_avg` are the non-crit/crit average hits (pre-mitigation), `threshold` is the
/// effective ailment threshold after multiplying by `EnemyAilmentThreshold`, `multiplier` is
/// `<Ailment>ChanceMultiplier`, and `base/inc/more` come from `Enemy<Ailment>Chance`/`AilmentChance`
/// (+ the enemy's `Self<Ailment>Chance`).
///
/// Source: PoB2 `CalcOffence.lua` "Calculate scaling threshold ailment chance".
pub fn threshold_derived_chance(
    hit_avg: f64,
    crit_avg: f64,
    threshold: f64,
    multiplier: f64,
    base: f64,
    inc: f64,
    more: f64,
) -> (f64, f64) {
    let (hit, crit) =
        threshold_magnitudes((hit_avg, crit_avg), threshold, multiplier, base, inc, more);
    (hit.clamp(0.0, 100.0), crit.clamp(0.0, 100.0))
}

fn threshold_magnitudes(
    (hit_avg, crit_avg): (f64, f64),
    threshold: f64,
    multiplier: f64,
    base: f64,
    inc: f64,
    more: f64,
) -> (f64, f64) {
    if threshold <= 0.0 {
        return (0.0, 0.0);
    }
    let scale = (1.0 + inc / 100.0) * more;
    let on_hit = (hit_avg / threshold * multiplier + base) * scale;
    let on_crit = (crit_avg / threshold * multiplier + base) * scale;
    (on_hit.max(0.0), on_crit.max(0.0))
}

/// Intrinsic-chance application chance (bleed/poison), returns `chance` (percentage points,
/// clamped to 100).
///
/// `base` comes from `<Ailment>Chance`/`AilmentChance` (+ the enemy's `Self<Ailment>Chance`),
/// `inc`/`more` are aggregated under the same name. **Chance of 0 means it doesn't apply** (PoE2
/// bleed/poison need an explicit chance).
///
/// Source: PoB2 `CalcOffence.lua` "Calculate flat chance ailment (Poison, Bleed)".
pub fn flat_chance(base: f64, inc: f64, more: f64) -> f64 {
    (base * (1.0 + inc / 100.0) * more).clamp(0.0, 100.0)
}

/// Applies a set of ailment damage modifiers (inc summed, more multiplied) to the base magnitude.
fn scale_magnitude(base: f64, db: &ModDb, cfg: &CalcConfig, names: &[&str]) -> f64 {
    let inc = db.sum_by_name(ModType::Inc, cfg, names);
    let more = db.more_by_name(cfg, names);
    base * (1.0 + inc / 100.0) * more
}

/// Applies a duration modifier (inc summed + more multiplied — vendor's durationMod =
/// `calcLib.mod(...)`, i.e. `(1+Σinc/100)×Πmore`, CalcOffence.lua:5037-5039;
/// support payloads like Escalating Poison's `EnemyPoisonDuration MORE -20` go through the MORE leg).
fn scale_duration(base: f64, db: &ModDb, cfg: &CalcConfig, names: &[&str]) -> f64 {
    let inc = db.sum_by_name(ModType::Inc, cfg, names);
    let more = db.more_by_name(cfg, names);
    base * (1.0 + inc / 100.0) * more
}

/// The keyword-scoped cfg for an ailment (vendor's dotCfg, CalcOffence.lua:5005:
/// `keywordFlags = (cfg.kw \ Hit) | KeywordFlag[ailment] | Ailment |
/// <Type>Dot`). Makes keyword-scoped mods like `AilmentMagnitude MORE kw=Poison` (Deadly Poison)
/// apply only to their corresponding ailment — PoBR's `matches_context` is an ANY-overlap check,
/// so a mod like that never matches unless the cfg has the bit set; this also strips the Hit bit
/// (hit-scoped mods don't apply to ailments).
pub fn ailment_scoped_cfg(cfg: &CalcConfig, ailment: AilmentType) -> CalcConfig {
    let kw = ailment_keyword(ailment);
    if kw == KeywordFlags::NONE {
        return cfg.clone();
    }
    let type_dot = match ailment {
        AilmentType::Bleed => KeywordFlags::PHYSICAL_DOT,
        AilmentType::Ignite => KeywordFlags::FIRE_DOT,
        AilmentType::Poison => KeywordFlags::CHAOS_DOT,
        _ => KeywordFlags::NONE,
    };
    let stripped = cfg.keyword_flags.without(KeywordFlags::HIT);
    cfg.clone()
        .with_keyword_flags(stripped | KeywordFlags::AILMENT | kw | type_dot)
        // vendor dotCfg `skillCond["CriticalStrike"] = true` (CalcOffence.lua:5006):
        // ailment magnitude/damage is always treated as "from a crit" (the stacked-crit model),
        // so ailment mods scoped `with Critical Hits` (e.g. "increased Magnitude of Damaging
        // Ailments you inflict with Critical Hits") always apply on the ailment side.
        .with_condition("CriticalStrike", true)
}

/// Ailment name (`"Bleed"`/`"Ignite"`/`"Poison"`/…) → [`AilmentType`] (a string-argument bridge
/// for the chance path; unknown names fall back to Chill — [`ailment_keyword`] returns NONE for
/// it, so the scoping passes through unchanged).
fn ailment_type_of(name: &str) -> AilmentType {
    match name {
        "Bleed" => AilmentType::Bleed,
        "Ignite" => AilmentType::Ignite,
        "Poison" => AilmentType::Poison,
        _ => AilmentType::Chill,
    }
}

/// The KeywordFlag for an ailment (the three damaging-ailment types; everything else has no
/// dedicated bit → NONE).
fn ailment_keyword(ailment: AilmentType) -> KeywordFlags {
    match ailment {
        AilmentType::Bleed => KeywordFlags::BLEED,
        AilmentType::Ignite => KeywordFlags::IGNITE,
        AilmentType::Poison => KeywordFlags::POISON,
        _ => KeywordFlags::NONE,
    }
}

/// The effective duration (seconds) of an ailment the player inflicts: the
/// base duration (from the injected constant pack `cfg.constants`) scaled by
/// the corresponding duration mod.
///
/// Uses the same source as the `scale_duration` call inside each `*_instance` function; exported
/// separately so the active-stack estimate ([`estimate_active_stacks`]'s `duration_secs`
/// parameter) can read it before an instance is constructed.
/// Supports the damaging ailments, Shock and Chill; other types return 0.
pub fn ailment_duration(ailment: AilmentType, db: &ModDb, cfg: &CalcConfig) -> f64 {
    ailment_duration_terms(ailment, db, None, cfg).map_or_default(|t| round(t.value()))
}

/// The inputs of an inflicted ailment's duration before the enemy's debuff
/// expiration: `base * (1 + increased / 100) * more`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct AilmentDurationTerms {
    pub base: f64,
    pub increased: f64,
    pub more: f64,
}

impl AilmentDurationTerms {
    pub fn value(&self) -> f64 {
        self.base * (1.0 + self.increased / 100.0) * self.more
    }
}

/// [`ailment_duration`]'s inputs. With `enemy`, the target's own duration
/// modifiers (`Self<Ailment>Duration`, `SelfAilmentDuration` and, for
/// elemental ailments, `SelfElementalAilmentDuration`) add to the increases
/// and multiply into the more factor: "reduced Shock duration on you"
/// shortens the Shock inflicted on that target.
pub fn ailment_duration_terms(
    ailment: AilmentType,
    player: &ModDb,
    enemy: Option<&ModDb>,
    cfg: &CalcConfig,
) -> Option<AilmentDurationTerms> {
    let base = resolved_ailment_base_duration(ailment, player, cfg)?;
    let scoped = ailment_scoped_cfg(cfg, ailment);
    let names = duration_mod_names_for(ailment, player, cfg);
    let mut terms = AilmentDurationTerms {
        base,
        increased: player.sum_by_name(ModType::Inc, &scoped, names),
        more: player.more_by_name(&scoped, names),
    };
    if let Some(enemy) = enemy {
        let names = self_duration_mod_names(ailment);
        terms.increased += enemy.sum_by_name(ModType::Inc, cfg, names);
        terms.more *= enemy.more_by_name(cfg, names);
    }
    Some(terms)
}

/// Base seconds for an ailment inflicted on the enemy monster, before modifiers.
/// The 1.0 patch notes give Bleeding a separate duration on monsters.
/// Shock and Chill use their non-player durations from the game's keyword text.
pub fn ailment_base_duration(ailment: AilmentType, cfg: &CalcConfig) -> Option<f64> {
    let gc = cfg.constants.game();
    match ailment {
        AilmentType::Bleed if cfg.constants.poe_1_0_enemy_rules => Some(8.0),
        AilmentType::Bleed => Some(gc.bleed_base_duration),
        AilmentType::Ignite => Some(gc.ignite_base_duration),
        AilmentType::Poison => Some(gc.poison_base_duration),
        AilmentType::Shock => Some(gc.shock_base_duration),
        AilmentType::Chill => Some(gc.chill_base_duration),
        AilmentType::Freeze => Some(gc.freeze_base_duration),
        AilmentType::Electrocute => Some(gc.electrocute_base_duration),
        _ => None,
    }
}

/// The game's base duration with an applicable base replacement. Crimson
/// Assault sets Bleeding's base to one second. Skills with
/// `poison_duration_is_skill_duration` (e.g. Poisonburst Arrow's cloud) start
/// from the skill's own base duration; duration increases, more multipliers
/// and damage rate still apply afterwards.
pub fn resolved_ailment_base_duration(
    ailment: AilmentType,
    player: &ModDb,
    cfg: &CalcConfig,
) -> Option<f64> {
    let scoped = ailment_scoped_cfg(cfg, ailment);
    if ailment == AilmentType::Bleed
        && let Some(duration) = player.override_(&scoped, "BaseBleedingDuration")
    {
        return Some(duration);
    }
    if ailment == AilmentType::Poison && player.flag(&scoped, "PoisonDurationIsSkillDuration") {
        let skill_base = player.sum_by_name(
            ModType::Base,
            cfg,
            &["SkillDurationBase", "Duration", "PrimaryDuration"],
        );
        if skill_base > 0.0 {
            return Some(skill_base);
        }
    }
    ailment_base_duration(ailment, cfg)
}

/// The modifier names [`ailment_duration`] scales the base duration by,
/// including skill-effect duration when `PoisonDurationIsSkillDuration` is set.
pub(crate) fn duration_mod_names_for(
    ailment: AilmentType,
    player: &ModDb,
    cfg: &CalcConfig,
) -> &'static [&'static str] {
    if ailment == AilmentType::Poison
        && player.flag(
            &ailment_scoped_cfg(cfg, ailment),
            "PoisonDurationIsSkillDuration",
        )
    {
        return &[
            "PoisonDuration",
            "DamagingAilmentDuration",
            "AilmentDuration",
            "EnemyAilmentDuration",
            "Duration",
            "PrimaryDuration",
        ];
    }
    duration_mod_names(ailment)
}

/// The modifier names [`ailment_duration`] scales the base duration by.
/// "increased duration of Ailments you inflict" reads as
/// `EnemyAilmentDuration`; supports' stats map to `AilmentDuration`.
pub(crate) fn duration_mod_names(ailment: AilmentType) -> &'static [&'static str] {
    match ailment {
        // "increased Shock / Chill / Freeze Duration" (`shock_duration_+%`,
        // `chill_duration_+%`, `freeze_duration_+%`, and both of
        // `chill_and_freeze_duration_+%`) reads as the inflicted
        // `Enemy<Ailment>Duration`.
        AilmentType::Shock => &[
            "EnemyShockDuration",
            "AilmentDuration",
            "EnemyAilmentDuration",
            "EnemyElementalAilmentDuration",
        ],
        AilmentType::Chill => &[
            "EnemyChillDuration",
            "AilmentDuration",
            "EnemyAilmentDuration",
            "EnemyElementalAilmentDuration",
        ],
        AilmentType::Freeze => &[
            "EnemyFreezeDuration",
            "AilmentDuration",
            "EnemyAilmentDuration",
            "EnemyElementalAilmentDuration",
        ],
        // An OVERRIDE (`BaseBleedingDuration`), not part of the INC/MORE sums.
        // Keep the base replacement visible among the duration's attributed source rows.
        AilmentType::Bleed => &[
            "BleedDuration",
            "DamagingAilmentDuration",
            "AilmentDuration",
            "EnemyAilmentDuration",
            "BaseBleedingDuration",
        ],
        AilmentType::CorruptedBlood => &[
            "BleedDuration",
            "DamagingAilmentDuration",
            "AilmentDuration",
            "EnemyAilmentDuration",
        ],
        // "Duration of Elemental Ailments on Enemies" affects Ignite, Shock and
        // Chill, not Bleeding or Poison; skill-effect duration alone affects none
        // unless `PoisonDurationIsSkillDuration` links Poison to skill duration.
        AilmentType::Ignite => &[
            "IgniteDuration",
            "DamagingAilmentDuration",
            "AilmentDuration",
            "EnemyAilmentDuration",
            "EnemyElementalAilmentDuration",
        ],
        AilmentType::Poison => &[
            "PoisonDuration",
            "DamagingAilmentDuration",
            "AilmentDuration",
            "EnemyAilmentDuration",
        ],
        AilmentType::Electrocute => &[
            "ElectrocuteDuration",
            "AilmentDuration",
            "EnemyAilmentDuration",
        ],
    }
}

/// The target's own duration modifier names [`ailment_duration_terms`] reads
/// from the enemy database.
pub(crate) fn self_duration_mod_names(ailment: AilmentType) -> &'static [&'static str] {
    match ailment {
        AilmentType::Bleed | AilmentType::CorruptedBlood => {
            &["SelfBleedDuration", "SelfAilmentDuration"]
        }
        AilmentType::Ignite => &[
            "SelfIgniteDuration",
            "SelfAilmentDuration",
            "SelfElementalAilmentDuration",
        ],
        AilmentType::Poison => &["SelfPoisonDuration", "SelfAilmentDuration"],
        AilmentType::Shock => &[
            "SelfShockDuration",
            "SelfAilmentDuration",
            "SelfElementalAilmentDuration",
        ],
        AilmentType::Chill => &[
            "SelfChillDuration",
            "SelfAilmentDuration",
            "SelfElementalAilmentDuration",
        ],
        AilmentType::Freeze => &[
            "SelfFreezeDuration",
            "SelfAilmentDuration",
            "SelfElementalAilmentDuration",
        ],
        AilmentType::Electrocute => &["SelfElectrocuteDuration", "SelfAilmentDuration"],
    }
}

/// The player modifier names behind the chance to apply `ailment` (`"Bleed"`
/// / `"Poison"` / `"Ignite"` / `"Shock"`): the intrinsic chance of bleed and
/// poison, or the chance derived from the hit for the others.
pub(crate) fn chance_mod_names(ailment: &str, from_hit_size: bool) -> [Cow<'static, str>; 2] {
    let own = match (ailment, from_hit_size) {
        ("Bleed", false) => Cow::Borrowed("BleedChance"),
        ("Bleed", true) => Cow::Borrowed("EnemyBleedChance"),
        ("Poison", false) => Cow::Borrowed("PoisonChance"),
        ("Poison", true) => Cow::Borrowed("EnemyPoisonChance"),
        ("Ignite", false) => Cow::Borrowed("IgniteChance"),
        ("Ignite", true) => Cow::Borrowed("EnemyIgniteChance"),
        ("Shock", false) => Cow::Borrowed("ShockChance"),
        ("Shock", true) => Cow::Borrowed("EnemyShockChance"),
        ("Chill", false) => Cow::Borrowed("ChillChance"),
        ("Chill", true) => Cow::Borrowed("EnemyChillChance"),
        ("Freeze", false) => Cow::Borrowed("FreezeChance"),
        ("Freeze", true) => Cow::Borrowed("EnemyFreezeChance"),
        ("Electrocute", false) => Cow::Borrowed("ElectrocuteChance"),
        ("Electrocute", true) => Cow::Borrowed("EnemyElectrocuteChance"),
        (_, true) => Cow::Owned(format!("Enemy{ailment}Chance")),
        (_, false) => Cow::Owned(format!("{ailment}Chance")),
    };
    [own, Cow::Borrowed("AilmentChance")]
}

fn self_chance_mod_name(ailment: &str) -> Cow<'static, str> {
    match ailment {
        "Bleed" => Cow::Borrowed("SelfBleedChance"),
        "Poison" => Cow::Borrowed("SelfPoisonChance"),
        "Ignite" => Cow::Borrowed("SelfIgniteChance"),
        "Shock" => Cow::Borrowed("SelfShockChance"),
        "Chill" => Cow::Borrowed("SelfChillChance"),
        "Freeze" => Cow::Borrowed("SelfFreezeChance"),
        "Electrocute" => Cow::Borrowed("SelfElectrocuteChance"),
        _ => Cow::Owned(format!("Self{ailment}Chance")),
    }
}

/// The player modifier names [`ailment_rate_mod`] reads: `(faster, slower)`.
pub(crate) fn rate_mod_names(ailment_name: &str) -> (Cow<'static, str>, Cow<'static, str>) {
    match ailment_name {
        "Bleed" => (Cow::Borrowed("BleedFaster"), Cow::Borrowed("BleedSlower")),
        "Poison" => (Cow::Borrowed("PoisonFaster"), Cow::Borrowed("PoisonSlower")),
        "Ignite" => (Cow::Borrowed("IgniteFaster"), Cow::Borrowed("IgniteSlower")),
        _ => (
            Cow::Owned(format!("{ailment_name}Faster")),
            Cow::Owned(format!("{ailment_name}Slower")),
        ),
    }
}

/// The player modifier name [`ailment_effect_mod`] reads.
pub(crate) fn effect_mod_names() -> [&'static str; 1] {
    ["AilmentEffect"]
}

/// The debuff/ailment duration factor `debuffDurationMult` (vendor CalcOffence.lua:1833-1835):
///
/// ```text
/// debuffDurationMult = 1 / max(BuffExpirationSlowCap, calcLib.mod(enemyDB, cfg, "BuffExpireFaster"))
/// ```
///
/// The aggregated expiration rate of effects on the enemy (`(1 + ΣINC/100) × ΠMORE`) — Temporal
/// Chains writes a negative `BuffExpireFaster MORE` on the enemy side (expire **slower**; the
/// curse-domain data channel `map_curse_stat` feeds it into the enemy db via buff_pass) →
/// aggregate < 1 → factor > 1 (debuffs/ailments last longer); floored at
/// `BuffExpirationSlowCap = 0.25` (Data.lua:177, at most 4×).
/// Only participates under the effective convention (vendor :1834 `if env.mode_effective`,
/// consistent with the curse-injection gating; the panel convention is always 1). Consumer =
/// ailment duration (:5040 `durationBase * durationMod / rateMod * debuffDurationMult`, feeding
/// into DPS via the active-stack estimate).
pub fn debuff_duration_mult(enemy_db: &ModDb, cfg: &CalcConfig) -> f64 {
    if !cfg.mode_effective {
        return 1.0;
    }
    let names = ["BuffExpireFaster"];
    let aggregated = (1.0 + enemy_db.sum_by_name(ModType::Inc, cfg, &names) / 100.0)
        * enemy_db.more_by_name(cfg, &names);
    1.0 / aggregated.max(cfg.constants.game().buff_expiration_slow_cap)
}

/// PoE2 Bleed deals +100% MORE damage while the target is moving or when the
/// Bleed is Aggravated (non-stacking), unless prevented by the corresponding
/// prohibition flags (`CannotAggravate` / `NoExtraBleedDamageToMovingEnemy`).
pub(crate) fn bleed_aggravated_multiplier(db: &ModDb, cfg: &CalcConfig) -> f64 {
    let aggravated = cfg.condition("EnemyBleedAggravated")
        && !db.flag(cfg, "CannotAggravate")
        && !db.flag(cfg, "Condition:CannotAggravate");
    let moving = cfg.condition("EnemyMoving")
        && !db.flag(cfg, "NoExtraBleedDamageToMovingEnemy")
        && !db.flag(cfg, "Condition:NoExtraBleedDamageToMovingEnemy");
    if aggravated || moving { 2.0 } else { 1.0 }
}

/// Bleeding on an enemy monster deals a fraction of the pre-mitigation physical hit each second.
pub fn bleed_instance(
    pre_mitigation_phys_hit: f64,
    db: &ModDb,
    cfg: &CalcConfig,
) -> AilmentInstance {
    let gc = cfg.constants.game();
    let base_dps = pre_mitigation_phys_hit * gc.bleed_base_fraction;
    // Keyword scope (vendor dotTypeCfg): mods with KeywordFlag.Bleed apply only to bleed.
    let cfg = &ailment_scoped_cfg(cfg, AilmentType::Bleed);
    // PoE2 damaging-ailment magnitude is scaled only by `AilmentMagnitude` (= PoB2's
    // ailmentPercentBase, the calcLib.mod(AilmentMagnitude) factor, inc+more aggregated). PoE1's
    // BleedDamage/PhysicalDamageOverTime/DamageOverTime don't exist in PoE2 and don't
    // participate in damaging-ailment magnitude; `AilmentEffect` is applied as a separate factor
    // in finalize_ailment_dps (PoB2's effectMod, not double-counted).
    // Source: PoB2 CalcOffence.lua L5145-5146 / L5190.
    let magnitude_dps = scale_magnitude(base_dps, db, cfg, &["AilmentMagnitude"])
        * bleed_aggravated_multiplier(db, cfg);
    let duration_secs = ailment_duration(AilmentType::Bleed, db, cfg);
    AilmentInstance {
        ailment: AilmentType::Bleed,
        magnitude_dps: round(magnitude_dps),
        duration_secs: round(duration_secs),
        source_component: Some(DamageSource::Attack),
        bypasses_es: true,
    }
}

/// Ignite instance: magnitude = 20% pre-mitigation fire hit/second, lasts 4s.
pub fn ignite_instance(
    pre_mitigation_fire_hit: f64,
    db: &ModDb,
    cfg: &CalcConfig,
) -> AilmentInstance {
    let cfg = &ailment_scoped_cfg(cfg, AilmentType::Ignite);
    ignite_instance_in_scope(pre_mitigation_fire_hit, db, cfg)
}

/// Non-hit ground cannot critically strike. Keep the shared magnitude/duration
/// calculation while bypassing the hit panel's stacked-critical scope.
pub(crate) fn ground_ignite_instance(source: f64, db: &ModDb, cfg: &CalcConfig) -> AilmentInstance {
    ignite_instance_in_scope(source, db, cfg)
}

fn ignite_instance_in_scope(
    pre_mitigation_fire_hit: f64,
    db: &ModDb,
    cfg: &CalcConfig,
) -> AilmentInstance {
    let gc = cfg.constants.game();
    let base_dps = pre_mitigation_fire_hit * gc.ignite_base_fraction;
    // Caller supplies either the hit ailment scope or the independent ground scope.
    // PoE2 ignite magnitude is scaled only by `AilmentMagnitude` (PoB2's ailmentPercentBase factor).
    // Source: PoB2 CalcOffence.lua L5145-5146.
    let magnitude_dps = scale_magnitude(base_dps, db, cfg, &["AilmentMagnitude"]);
    let duration_secs = scale_duration(
        gc.ignite_base_duration,
        db,
        cfg,
        duration_mod_names(AilmentType::Ignite),
    );
    AilmentInstance {
        ailment: AilmentType::Ignite,
        magnitude_dps: round(magnitude_dps),
        duration_secs: round(duration_secs),
        source_component: None,
        bypasses_es: false,
    }
}

/// Poison deals a fraction of the eligible pre-mitigation hit as chaos damage each second.
pub fn poison_instance(pre_mitigation_hit: f64, db: &ModDb, cfg: &CalcConfig) -> AilmentInstance {
    let gc = cfg.constants.game();
    let base_dps = pre_mitigation_hit * gc.poison_base_fraction;
    // Keyword scope (vendor dotTypeCfg): mods with KeywordFlag.Poison (e.g. Deadly Poison's
    // `AilmentMagnitude MORE kw=Poison`) apply only to poison.
    let scoped = ailment_scoped_cfg(cfg, AilmentType::Poison);
    // PoE2 poison magnitude is scaled only by `AilmentMagnitude` (PoB2's ailmentPercentBase factor).
    // Source: PoB2 CalcOffence.lua L5145-5146.
    let magnitude_dps = scale_magnitude(base_dps, db, &scoped, &["AilmentMagnitude"]);
    let duration_secs = ailment_duration(AilmentType::Poison, db, cfg);
    AilmentInstance {
        ailment: AilmentType::Poison,
        magnitude_dps: round(magnitude_dps),
        duration_secs: round(duration_secs),
        source_component: None,
        bypasses_es: true,
    }
}

/// The shock damage-taken-increase magnitude: `0.5 * (hit/threshold)^0.4`, clamped to [20%, 100%].
///
/// **Bug#9 fix (shock-min-clamp-bug)**:
/// PoE2 0.5.0's `BaseShockMagnitude = 20`, so shock's minimum effective value is **20%** (not
/// PoE1's 5%). The maximum is 100% (`ShockMaxEffect = 100`, well above the usual achievable 50%).
/// Source: docs/mechanics/reference/ailments.md §Shock, PoB2 `nonDamagingAilmentsConfig.Shock`:
///   `Shock.effect = 50 * (damage/enemyThreshold)^0.4 * effectMod, clamp [min=20, max=100]`
/// `min_effect_pct` is injected by the caller from the constant pack
/// (`cfg.constants.game().shock_min_effect`, fallback == the old const = 20, value unchanged).
pub fn shock_effect(
    pre_mitigation_lightning_hit: f64,
    target_ailment_threshold: f64,
    min_effect_pct: f64,
) -> f64 {
    shock_effect_with_mods(
        pre_mitigation_lightning_hit,
        target_ailment_threshold,
        1.0,
        min_effect_pct,
    )
}

/// The shock damage-taken-increase magnitude (with the effectMod multiplier):
/// `50 * (hit/threshold)^0.4 * effectMod`, clamped to [20%, 100%] (clamp applied after effectMod).
/// `effect_mod` = the attacker's `AilmentMagnitude`/`EnemyShockMagnitude` × (the defender's
/// corresponding reduction; multiplier semantics, 1.0 = no bonus).
///
/// Source: PoB2 `CalcOffence.lua` `Shock.effect = 50*(damage/enemyThreshold)^0.4*effectMod` (L5472),
/// `effectMod = mod(EnemyShockMagnitude, AilmentMagnitude) * mod(enemyDB, SelfShockMagnitude, AilmentMagnitude)` (L5523).
pub fn shock_effect_with_mods(
    pre_mitigation_lightning_hit: f64,
    target_ailment_threshold: f64,
    effect_mod: f64,
    min_effect_pct: f64,
) -> f64 {
    if pre_mitigation_lightning_hit <= 0.0 || target_ailment_threshold <= 0.0 {
        return 0.0;
    }
    let ratio = pre_mitigation_lightning_hit / target_ailment_threshold;
    // 50 * ratio^0.4 * effectMod → expressed in percentage points; min_effect_pct is passed in
    // as an integer percentage point (20), converted to a decimal fraction at the end (the value
    // comes from the injected constant pack `shock_min_effect`, fallback == the old const).
    let effect_pct = 50.0 * ratio.powf(0.4) * effect_mod;
    let min_pct = min_effect_pct; // 20.0 (percent)
    let max_pct = 100.0;
    round(effect_pct.clamp(min_pct, max_pct) / 100.0)
}

/// The player's ailment threshold (used for the strength of non-damaging ailments inflicted
/// **on the player themself**) = `maxLife × 0.5`.
///
/// **Bug fix (player-ailment-threshold-bug)**: PoE2's player ailment threshold is 50% of max
/// life (`PlayerAilmentThresholdLifeFactor = 0.5`), not full life. Source: docs/mechanics/reference/ailments.md
/// §Ailment threshold and the game keyword Elemental Ailment Threshold
/// (https://poe2db.tw/us/Keywords).
pub fn player_ailment_threshold(max_life: f64) -> f64 {
    round(max_life * PLAYER_AILMENT_THRESHOLD_LIFE_FACTOR)
}

/// The Corrupted Blood debuff (physical DoT, up to 10 stacks, not classified as bleeding).
pub fn corrupted_blood_instance(dps_per_stack: f64) -> DebuffInstance {
    DebuffInstance {
        label: "Corrupted Blood".into(),
        current_stacks: 10,
        max_stacks: 10,
        dps_per_stack: round(dps_per_stack),
        duration_secs: 8.0,
    }
}

// effMult: how the enemy's resistance + DamageTaken/DamageTakenOverTime correct ailment DoT

/// The effMult of an ailment DoT (only meaningful as < 1 under `mode_effective`):
/// `effMult = (1 - resist/100) * (1 + takenInc/100) * takenMore`.
///
/// `damage_type` is the type used to settle resistance/taken for this ailment (bleed=physical,
/// ignite=fire, poison=chaos). The taken name set = `DamageTaken` / `DamageTakenOverTime` /
/// `<Type>DamageTaken` / `<Type>DamageTakenOverTime` (elemental also adds `ElementalDamageTaken`).
/// Physical has no resistance-based mitigation (ailments ignore armour, treated as resist=0).
///
/// Source: PoB2 `CalcOffence.lua` damaging-ailment effMult section.
pub fn effmult_for_ailment(
    enemy: &ModDb,
    cfg: &CalcConfig,
    damage_type: DamageType,
    mode_effective: bool,
) -> f64 {
    let (resist, taken_inc, taken_more) = effmult_terms(enemy, cfg, damage_type, mode_effective);
    round((1.0 - resist / 100.0) * (1.0 + taken_inc / 100.0) * taken_more)
}

pub fn effmult_terms(
    enemy: &ModDb,
    cfg: &CalcConfig,
    damage_type: DamageType,
    mode_effective: bool,
) -> (f64, f64, f64) {
    if !mode_effective {
        return (0.0, 0.0, 1.0);
    }
    let type_cfg = cfg.clone().with_damage_type(damage_type);
    let taken_names = taken_mod_names(damage_type);
    let taken_inc = enemy.sum_by_name(ModType::Inc, &type_cfg, taken_names);
    let taken_more = enemy.more_by_name(&type_cfg, taken_names);

    let resist = ailment_resist(enemy, &type_cfg, damage_type);
    (resist, taken_inc, taken_more)
}

/// The enemy's resistance for an ailment's corresponding type (physical has no resistance-based
/// mitigation → 0; elemental/chaos go through the same [`enemy_resist_final`] used by hits —
/// vendor's ailment EffMult also gets its final resistance via `calcResistForType`,
/// CalcOffence.lua:5156/:5166/:5176).
///
/// [`enemy_resist_final`]: super::offence::enemy_resist_final
fn ailment_resist(enemy: &ModDb, type_cfg: &CalcConfig, damage_type: DamageType) -> f64 {
    if damage_type == DamageType::Physical {
        return 0.0;
    }
    super::offence::enemy_resist_final(enemy, type_cfg, damage_type)
}

/// The damage-taken-chain ModName set (DamageTaken / DamageTakenOverTime / per-type + elemental).
fn taken_mod_names(damage_type: DamageType) -> &'static [&'static str] {
    match damage_type {
        DamageType::Physical => &[
            "DamageTaken",
            "DamageTakenOverTime",
            "PhysicalDamageTaken",
            "PhysicalDamageTakenOverTime",
        ],
        DamageType::Fire => &[
            "DamageTaken",
            "DamageTakenOverTime",
            "FireDamageTaken",
            "FireDamageTakenOverTime",
            "ElementalDamageTaken",
        ],
        DamageType::Cold => &[
            "DamageTaken",
            "DamageTakenOverTime",
            "ColdDamageTaken",
            "ColdDamageTakenOverTime",
            "ElementalDamageTaken",
        ],
        DamageType::Lightning => &[
            "DamageTaken",
            "DamageTakenOverTime",
            "LightningDamageTaken",
            "LightningDamageTakenOverTime",
            "ElementalDamageTaken",
        ],
        DamageType::Chaos => &[
            "DamageTaken",
            "DamageTakenOverTime",
            "ChaosDamageTaken",
            "ChaosDamageTakenOverTime",
        ],
    }
}

use super::damage_type_prefix as type_prefix;

// High level: chance + crit weighting + magnitude + effMult (with TraceGraph attribution)

/// Canonical Cannot<Ailment> gates precede chance, magnitude and buildup bonuses.
/// Keep the disabling source on the zero output rather than dropping attribution.
fn prohibited_ailment_node(
    player: &ModDb,
    cfg: &CalcConfig,
    flag: &str,
    output: &str,
    trace: &mut TraceGraph,
) -> Option<TraceNodeId> {
    if !player.flag(cfg, flag) {
        return None;
    }
    let source = super::crit::flag_source(player, cfg, flag);
    let flag_node = trace.add_source_node(flag, 1.0, source);
    let node = trace.add_node(output, 0.0, TraceOperation::Chance);
    trace.add_edge(flag_node, node);
    Some(node)
}

/// The complete panel result for one damaging ailment type.
#[derive(Debug, Clone, Copy)]
pub struct DamagingAilmentOutput {
    /// Chance to apply (fraction 0..1).
    pub chance: f64,
    /// effMult (enemy resistance + the taken chain).
    pub eff_mult: f64,
    /// magnitude DPS (crit-weighted + inc/more + effMult; not multiplied by chance — this is for
    /// a single fully-applied stack).
    pub magnitude_dps: f64,
    /// Duration (seconds).
    pub duration_secs: f64,
    /// Panel expected DPS = `chance × magnitude_dps` (pobr's convention while stacking is deferred).
    pub expected_dps: f64,
    /// The crit-weighted source hit the magnitude starts from ([`weighted_source_damage`]).
    pub source_damage: f64,
}

/// The numbers one pass of the damaging ailment stage computed with, kept so
/// the displayed DPS can be shown step by step ([`AilmentTerms::formula`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AilmentTerms {
    /// The non-critical and critical source hits at `damage_roll`.
    pub source_hit: f64,
    pub source_crit: f64,
    /// Where in the damage range the source hit is taken (percent; 50 = the
    /// average hit, higher when more instances are applied than can be active).
    pub damage_roll: f64,
    /// The chance that the hit behind an active instance is a critical hit (fraction).
    pub crit_share: f64,
    /// The source hit weighted by `crit_share` and the chance to apply on each kind of hit.
    pub source_damage: f64,
    /// The percentage of the source hit one instance deals per second.
    pub per_second_pct: f64,
    /// The `AilmentMagnitude` INC total and MORE product.
    pub magnitude_inc: f64,
    pub magnitude_more: f64,
    /// The enemy's resistance and damage taken as one multiplier.
    pub enemy: f64,
    /// One instance's damage per second against the enemy.
    pub magnitude_dps: f64,
    /// `magnitude_dps × apply_chance_rolled`, what the stage uses without a hit rate.
    pub expected_dps: f64,
    /// The chance for a hit to apply the ailment at the average hit and at
    /// `damage_roll` (fractions).
    pub apply_chance: f64,
    /// Estimated percentage points contributed by earlier hits on this target.
    pub prior_flammability: f64,
    /// Average source damage of a newly applied instance, before over-stacking.
    pub application_source_damage: f64,
    pub apply_chance_rolled: f64,
    /// The inputs of the active instance estimate
    /// `hit_chance × apply_chance × duration × hits_per_second`.
    pub hit_chance: f64,
    pub duration: f64,
    /// Player-scaled duration before enemy expiration and faster/slower damage.
    pub duration_before_rate: f64,
    /// Stack potential used for the roll and crit bias (fraction).
    pub stack_potential: f64,
    pub hits_per_second: f64,
    /// `duration` before modifiers, and the multiplier from how fast effects
    /// expire on the enemy. `duration` is also divided by `rate`: dealing
    /// the damage faster ends the instance sooner.
    pub base_duration: f64,
    pub enemy_duration: f64,
    /// The estimate (0 = no hit rate to estimate from) and the most that can be active.
    pub stacks: f64,
    /// Zero denotes an uncapped ailment, not an infinite JSON number.
    pub max_stacks: f64,
    /// The `AilmentEffect` multiplier and the faster / slower damage rate.
    pub effect: f64,
    pub rate: f64,
    /// The damage over time cap.
    pub cap: f64,
    /// The pass's damage per second.
    pub dps: f64,
}

impl AilmentTerms {
    /// The share of `source_damage` that is the critical source hit
    /// (fraction). Above `crit_share` when a critical hit is more likely to
    /// apply the ailment than a non-critical one.
    pub fn crit_weight(&self) -> f64 {
        let spread = self.source_crit - self.source_hit;
        if spread == 0.0 {
            self.crit_share
        } else {
            ((self.source_damage - self.source_hit) / spread).clamp(0.0, 1.0)
        }
    }

    /// The instances counted as active: the estimate, limited to `max_stacks`.
    pub fn active(&self) -> f64 {
        if self.max_stacks == 0.0 {
            self.stacks
        } else {
            self.stacks.min(self.max_stacks)
        }
    }

    pub fn formula(&self) -> super::StatFormula {
        use super::FormulaOp;
        let mut b = super::formula::FormulaBuilder::default();
        b.set(
            FormulaOp::AilmentSource,
            self.source_damage,
            self.source_damage,
        );
        b.set(
            FormulaOp::PerSecond,
            self.per_second_pct,
            b.current() * self.per_second_pct / 100.0,
        );
        b.increased(self.magnitude_inc);
        b.more(self.magnitude_more);
        if self.enemy != 1.0 {
            b.set(FormulaOp::EnemyMitigation, self.enemy, self.magnitude_dps);
        }
        if self.stacks > 0.0 {
            let active = self.active();
            b.set(FormulaOp::ActiveStacks, active, b.current() * active);
        } else {
            b.set(
                FormulaOp::ChanceToApply,
                self.apply_chance_rolled * 100.0,
                self.expected_dps,
            );
        }
        if self.effect != 1.0 {
            b.set(
                FormulaOp::AilmentEffect,
                self.effect,
                b.current() * self.effect,
            );
        }
        if self.rate != 1.0 {
            b.set(FormulaOp::AilmentRate, self.rate, b.current() * self.rate);
        }
        b.at_most(FormulaOp::Cap, self.cap);
        b.finish(self.dps)
    }
}

/// `(percent of the source hit per second, INC total, MORE product)` of a
/// damaging ailment's magnitude, as the `*_instance` functions scale it.
pub fn magnitude_scaling(ailment: AilmentType, db: &ModDb, cfg: &CalcConfig) -> (f64, f64, f64) {
    let gc = cfg.constants.game();
    let fraction = match ailment {
        AilmentType::Bleed => gc.bleed_base_fraction,
        AilmentType::Ignite => gc.ignite_base_fraction,
        AilmentType::Poison => gc.poison_base_fraction,
        _ => 0.0,
    };
    let cfg = &ailment_scoped_cfg(cfg, ailment);
    let names = magnitude_mod_names(ailment);
    let extra_more = if ailment == AilmentType::Bleed {
        bleed_aggravated_multiplier(db, cfg)
    } else {
        1.0
    };
    (
        fraction * 100.0,
        db.sum_by_name(ModType::Inc, cfg, &names),
        db.more_by_name(cfg, &names) * extra_more,
    )
}

/// Computes the bleed panel output (chance + crit weighting + magnitude + effMult), and writes
/// it into the TraceGraph.
///
/// `source` is the physical source hit (including its crit-weighted share). Bleed chance comes
/// from `BleedChance`/`AilmentChance`.
pub fn bleed_traced(
    source: &AilmentSource,
    player: &ModDb,
    enemy: &ModDb,
    cfg: &CalcConfig,
    trace: &mut TraceGraph,
) -> (DamagingAilmentOutput, TraceNodeId) {
    let (chance_pct, chance_node) = flat_chance_traced(player, enemy, cfg, "Bleed", trace);
    compute_damaging_ailment(
        source,
        player,
        enemy,
        cfg,
        AilmentType::Bleed,
        DamageType::Physical,
        chance_pct,
        chance_pct,
        chance_node,
        trace,
    )
}

/// Computes the poison panel output (chance from `PoisonChance`/`AilmentChance`, chaos DoT).
pub fn poison_traced(
    source: &AilmentSource,
    player: &ModDb,
    enemy: &ModDb,
    cfg: &CalcConfig,
    trace: &mut TraceGraph,
) -> (DamagingAilmentOutput, TraceNodeId) {
    let (chance_pct, chance_node) = flat_chance_traced(player, enemy, cfg, "Poison", trace);
    compute_damaging_ailment(
        source,
        player,
        enemy,
        cfg,
        AilmentType::Poison,
        DamageType::Chaos,
        chance_pct,
        chance_pct,
        chance_node,
        trace,
    )
}

/// The resulting Ignite damage type, shared by calculation and displayed mitigation.
pub fn ignite_damage_type(player: &ModDb, cfg: &CalcConfig) -> DamageType {
    if player.flag(cfg, "IgniteToChaos") {
        DamageType::Chaos
    } else {
        DamageType::Fire
    }
}

/// Computes the ignite panel output (chance-derived: source hit/threshold × IgniteChanceMultiplier + AilmentChance).
pub fn ignite_traced(
    source: &AilmentSource,
    player: &ModDb,
    enemy: &ModDb,
    cfg: &CalcConfig,
    threshold: f64,
    trace: &mut TraceGraph,
) -> (DamagingAilmentOutput, TraceNodeId) {
    let chance = ignite_application(source, player, enemy, cfg, threshold, trace)
        .chance("Ignite", 0.0, trace);
    ignite_from_application(source, player, enemy, cfg, chance, trace)
}

#[derive(Clone, Copy)]
pub(super) struct ApplicationChance {
    on_hit: f64,
    on_crit: f64,
    pub prior_flammability: f64,
    node: TraceNodeId,
}

pub(super) fn ignite_application(
    source: &AilmentSource,
    player: &ModDb,
    enemy: &ModDb,
    cfg: &CalcConfig,
    threshold: f64,
    trace: &mut TraceGraph,
) -> ThresholdApplication {
    threshold_application_traced(source, player, enemy, cfg, "Ignite", threshold, trace)
}

pub(super) fn ignite_from_application(
    source: &AilmentSource,
    player: &ModDb,
    enemy: &ModDb,
    cfg: &CalcConfig,
    chance: ApplicationChance,
    trace: &mut TraceGraph,
) -> (DamagingAilmentOutput, TraceNodeId) {
    if let Some(node) = prohibited_ailment_node(player, cfg, "CannotIgnite", "IgniteDPS", trace) {
        return (
            DamagingAilmentOutput {
                chance: 0.0,
                eff_mult: 1.0,
                magnitude_dps: 0.0,
                duration_secs: 0.0,
                expected_dps: 0.0,
                source_damage: 0.0,
            },
            node,
        );
    }
    let damage_type = ignite_damage_type(player, cfg);
    let (output, node) = compute_damaging_ailment(
        source,
        player,
        enemy,
        cfg,
        AilmentType::Ignite,
        damage_type,
        chance.on_hit,
        chance.on_crit,
        chance.node,
        trace,
    );
    if damage_type == DamageType::Chaos {
        let source = super::crit::flag_source(player, cfg, "IgniteToChaos");
        let flag_node = trace.add_source_node("IgniteToChaos", 1.0, source);
        trace.add_edge(flag_node, node);
    }
    (output, node)
}

#[cfg(test)]
mod flammability_tests {
    use super::*;

    #[test]
    fn previous_hits_contribute_their_ordinary_mean_once_before_each_leg_is_capped() {
        let db = ModDb::new();
        let cfg = CalcConfig::new();
        let chance = |rate: f64| {
            let source = AilmentSource {
                hit_avg: 500.0,
                crit_avg: 6000.0,
                crit_chance: 0.25,
            };
            let mut trace = TraceGraph::new();
            let application = ignite_application(&source, &db, &db, &cfg, 1000.0, &mut trace);
            let prior_hits = (rate * pobr_data::monster::FLAMMABILITY_DURATION - 1.0).max(0.0);
            let prior = application.flammability(source.crit_chance, prior_hits);
            application.chance("Ignite", prior, &mut trace)
        };
        // One normal hit adds 10 points and a critical hit adds 120. At
        // two hits per window the one prior hit therefore contributes 37.5.
        for rate in [0.0, 0.1, 0.125] {
            let first = chance(rate);
            assert_eq!(first.prior_flammability, 0.0);
            assert_eq!((first.on_hit, first.on_crit), (10.0, 100.0));
        }
        let second = chance(0.25);
        assert_eq!(second.prior_flammability, 37.5);
        assert_eq!((second.on_hit, second.on_crit), (47.5, 100.0));
        let saturated = chance(10.0);
        assert_eq!((saturated.on_hit, saturated.on_crit), (100.0, 100.0));
    }
}

/// Shock's chance-derived chance + effect magnitude (a non-damaging ailment), writes to the TraceGraph.
///
/// Returns `(chance, shock_effect_magnitude, node)`: `chance` is the chance to apply (fraction),
/// `shock_effect_magnitude` is the shock damage-taken-increase magnitude (fraction, from
/// [`shock_effect`]). How the panel presents "chance × magnitude" is deferred to perform; this
/// function returns both values.
pub fn shock_traced(
    source: &AilmentSource,
    player: &ModDb,
    enemy: &ModDb,
    cfg: &CalcConfig,
    threshold: f64,
    trace: &mut TraceGraph,
) -> (f64, f64, TraceNodeId) {
    if let Some(node) = prohibited_ailment_node(player, cfg, "CannotShock", "ShockEffect", trace) {
        return (0.0, 0.0, node);
    }
    let chance_terms =
        threshold_application_traced(source, player, enemy, cfg, "Shock", threshold, trace)
            .chance("Shock", 0.0, trace);
    let (chance, _base) = weighted_source_damage(source, chance_terms.on_hit, chance_terms.on_crit);
    // Shock magnitude is computed from the crit-weighted source damage's ratio to the threshold
    // (PoB2 uses average damage).
    let weighted_hit =
        source.hit_avg * (1.0 - source.crit_chance) + source.crit_avg * source.crit_chance;
    // effectMod: the attacker's and the target's magnitude factors.
    let mag_names = ["AilmentMagnitude", "EnemyShockMagnitude"];
    let (attacker, defender) =
        effect_mod_factors(AilmentType::Shock, player, enemy, cfg, source.crit_chance);
    let effect_mod = attacker * defender;
    let magnitude = shock_effect_with_mods(
        weighted_hit,
        threshold,
        effect_mod,
        cfg.constants.game().shock_min_effect,
    );
    let node = trace.add_node("ShockEffect", round(magnitude), TraceOperation::Chance);
    // Chain the chance contribution into the shock-effect node, so the effect can be traced back
    // to its ShockChance source.
    trace.add_edge(chance_terms.node, node);
    // Chain the effectMod mod attribution into the shock-effect node (mirrors chill_traced).
    let mag_inc_traced =
        player.sum_traced_by_name(ModType::Inc, cfg, &mag_names, trace, "Shock magnitude INC");
    trace.add_edge(mag_inc_traced.node_id, node);
    let mag_more_traced =
        player.more_traced_by_name(cfg, &mag_names, trace, "Shock magnitude MORE");
    trace.add_edge(mag_more_traced.node_id, node);
    (chance, magnitude, node)
}

/// The intrinsic chance (bleed/poison) with trace: base+inc+more come from
/// `<Ailment>Chance`/`AilmentChance` (+ the enemy's `Self<Ailment>Chance`). Returns a percentage-point chance.
fn flat_chance_traced(
    player: &ModDb,
    enemy: &ModDb,
    cfg: &CalcConfig,
    ailment: &str,
    trace: &mut TraceGraph,
) -> (f64, TraceNodeId) {
    // Keyword scope: chance mods with the corresponding KeywordFlag apply only to this ailment.
    let cfg = &ailment_scoped_cfg(cfg, ailment_type_of(ailment));
    // "Always Poison" is a guarantee, not +100% base chance that can be
    // reduced again. CannotPoison is checked by compute_damaging_ailment.
    let (chance_override, override_node) = player.override_traced(
        cfg,
        &format!("{ailment}Chance"),
        trace,
        format!("{ailment}Chance OVERRIDE"),
    );
    if let Some(chance) = chance_override {
        return (chance.clamp(0.0, 100.0), override_node);
    }
    let chance_names = chance_mod_names(ailment, false);
    let self_chance = [self_chance_mod_name(ailment)];

    let base = player.sum_traced_by_name(
        ModType::Base,
        cfg,
        &chance_names,
        trace,
        format!("{ailment}Chance BASE"),
    );
    let enemy_base = enemy.sum_traced_by_name(
        ModType::Base,
        cfg,
        &self_chance,
        trace,
        format!("enemy Self{ailment}Chance BASE"),
    );
    let inc = player.sum_by_name(ModType::Inc, cfg, &chance_names);
    let more = player.more_by_name(cfg, &chance_names);
    let chance = flat_chance(base.value + enemy_base.value, inc, more);
    let node = trace.add_node(
        format!("{ailment}Chance"),
        round(chance),
        TraceOperation::Chance,
    );
    trace.add_edge(base.node_id, node);
    trace.add_edge(enemy_base.node_id, node);
    (chance, node)
}

#[derive(Clone, Copy)]
pub(super) struct ThresholdApplication {
    hit: f64,
    crit: f64,
    base: TraceNodeId,
    enemy_base: TraceNodeId,
}

impl ThresholdApplication {
    pub(super) fn flammability(self, crit_chance: f64, hits: f64) -> f64 {
        if hits <= 0.0 {
            return 0.0;
        }
        let crit_share = crit_chance.clamp(0.0, 1.0);
        (self.hit * (1.0 - crit_share) + self.crit * crit_share) * hits
    }

    pub(super) fn chance(
        self,
        ailment: &str,
        prior_flammability: f64,
        trace: &mut TraceGraph,
    ) -> ApplicationChance {
        let prior_flammability = prior_flammability.min(100.0);
        let on_hit = (self.hit + prior_flammability).min(100.0);
        let on_crit = (self.crit + prior_flammability).min(100.0);
        let node = trace.add_node(
            format!("{ailment}ChanceOnHit"),
            round(on_hit),
            TraceOperation::Chance,
        );
        trace.add_edge(self.base, node);
        trace.add_edge(self.enemy_base, node);
        ApplicationChance {
            on_hit,
            on_crit,
            prior_flammability,
            node,
        }
    }
}

/// Resolve the uncapped threshold magnitudes for ordinary and critical hits.
fn threshold_application_traced(
    source: &AilmentSource,
    player: &ModDb,
    enemy: &ModDb,
    cfg: &CalcConfig,
    ailment: &str,
    threshold: f64,
    trace: &mut TraceGraph,
) -> ThresholdApplication {
    // Keyword scope: chance mods with the corresponding KeywordFlag apply only to this ailment
    // (non-damaging ailments like shock have no dedicated KeywordFlag → the cfg passes through unchanged).
    let cfg = &ailment_scoped_cfg(cfg, ailment_type_of(ailment));
    if ailment == "Ignite" && player.flag(cfg, "AlwaysIgnite") {
        let source = super::crit::flag_source(player, cfg, "AlwaysIgnite");
        let always = trace.add_source_node("AlwaysIgnite", 100.0, source);
        let enemy_base =
            trace.add_node("enemy SelfIgniteChance BASE", 0.0, TraceOperation::QuerySum);
        return ThresholdApplication {
            hit: 100.0,
            crit: 100.0,
            base: always,
            enemy_base,
        };
    }
    let chance_names = chance_mod_names(ailment, true);
    let self_chance = [self_chance_mod_name(ailment)];

    let base = player.sum_traced_by_name(
        ModType::Base,
        cfg,
        &chance_names,
        trace,
        format!("{ailment}Chance BASE"),
    );
    let enemy_base = enemy.sum_traced_by_name(
        ModType::Base,
        cfg,
        &self_chance,
        trace,
        format!("enemy Self{ailment}Chance BASE"),
    );
    let inc = player.sum_by_name(ModType::Inc, cfg, &chance_names)
        + enemy.sum_by_name(ModType::Inc, cfg, &self_chance);
    let more = player.more_by_name(cfg, &chance_names) * enemy.more_by_name(cfg, &self_chance);

    let (hit, crit) = threshold_magnitudes(
        (source.hit_avg, source.crit_avg),
        threshold,
        if ailment == "Ignite" {
            IGNITE_CHANCE_MULTIPLIER
        } else {
            SHOCK_CHANCE_MULTIPLIER
        },
        base.value + enemy_base.value,
        inc,
        more,
    );
    ThresholdApplication {
        hit,
        crit,
        base: base.node_id,
        enemy_base: enemy_base.node_id,
    }
}

/// The core of damaging ailments: crit-weighted base → magnitude (inc/more) → effMult →
/// chance × magnitude.
///
/// Chains the chance node, magnitude's inc/more contributions, and effMult's enemy
/// resistance/taken contributions all into the final `<Ailment>DPS` node, making the output
/// traceable (gap: ailment-trace-attribution-missing).
#[expect(
    clippy::too_many_arguments,
    reason = "internal damaging-ailment core helper shared by bleed, ignite, and poison"
)]
fn compute_damaging_ailment(
    source: &AilmentSource,
    player: &ModDb,
    enemy: &ModDb,
    cfg: &CalcConfig,
    ailment: AilmentType,
    damage_type: DamageType,
    chance_on_hit: f64,
    chance_on_crit: f64,
    chance_node: TraceNodeId,
    trace: &mut TraceGraph,
) -> (DamagingAilmentOutput, TraceNodeId) {
    // An ailment can use one hit type and deal another: Physical hits can
    // Poison, but Poison still deals Chaos damage. Covenant's Ignite uses
    // its resolved Chaos type here, while ordinary Ignite deals Fire.
    let scoped = ailment_scoped_cfg(cfg, ailment);
    for flag in [
        &format!("Cannot{ailment:?}"),
        "DealNoDamage",
        &format!("DealNo{}", type_prefix(damage_type)),
    ] {
        if let Some(node) =
            prohibited_ailment_node(player, &scoped, flag, &format!("{ailment:?}DPS"), trace)
        {
            return (
                DamagingAilmentOutput {
                    chance: 0.0,
                    eff_mult: 1.0,
                    magnitude_dps: 0.0,
                    duration_secs: 0.0,
                    expected_dps: 0.0,
                    source_damage: 0.0,
                },
                node,
            );
        }
    }
    let (chance, base_source) = weighted_source_damage(source, chance_on_hit, chance_on_crit);
    // A hit can still apply an ailment even if its owner cannot deal DoT.
    let no_dot = player.flag(&scoped, "DealNoDamageOverTime");
    let base_source = if no_dot { 0.0 } else { base_source };

    // base magnitude (crit-weighted source × per-second fraction) goes through the same inc/more
    // scaling as a bare instance.
    let instance = match ailment {
        AilmentType::Bleed => bleed_instance(base_source, player, cfg),
        AilmentType::Ignite => ignite_instance(base_source, player, cfg),
        AilmentType::Poison => poison_instance(base_source, player, cfg),
        _ => bleed_instance(base_source, player, cfg),
    };

    let eff_mult = effmult_for_ailment(enemy, &scoped, damage_type, cfg.mode_effective);
    let magnitude_dps = round(instance.magnitude_dps * eff_mult);
    let expected_dps = round(magnitude_dps * chance);

    let dps_node = trace.add_node(
        format!("{ailment:?}DPS"),
        expected_dps,
        TraceOperation::Aggregate,
    );
    // Chain the chance into DPS (DPS = chance × magnitude).
    trace.add_edge(chance_node, dps_node);
    // The magnitude node (crit-weighted source + inc/more) chains into DPS.
    let mag_node = trace.add_node(
        format!("{ailment:?}Magnitude"),
        magnitude_dps,
        TraceOperation::Multiply,
    );
    record_magnitude_trace(player, cfg, ailment, mag_node, trace);
    if no_dot {
        let flag = "DealNoDamageOverTime";
        let source = super::crit::flag_source(player, &scoped, flag);
        let node = trace.add_source_node(flag, 1.0, source);
        trace.add_edge(node, mag_node);
    }
    trace.add_edge(mag_node, dps_node);
    // The effMult node (enemy resistance + the taken chain) chains into DPS.
    if cfg.mode_effective {
        let eff_node = record_effmult_trace(enemy, &scoped, damage_type, eff_mult, trace);
        trace.add_edge(eff_node, dps_node);
    }

    let duration_secs = ailment_duration_terms(ailment, player, Some(enemy), cfg)
        .map_or(instance.duration_secs, |t| round(t.value().max(0.0)));

    (
        DamagingAilmentOutput {
            chance,
            eff_mult,
            magnitude_dps,
            duration_secs,
            expected_dps,
            source_damage: base_source,
        },
        dps_node,
    )
}

/// Chains an ailment's magnitude inc/more mod contributions into the magnitude node.
fn record_magnitude_trace(
    player: &ModDb,
    cfg: &CalcConfig,
    ailment: AilmentType,
    mag_node: TraceNodeId,
    trace: &mut TraceGraph,
) {
    // Same keyword scope as the magnitude aggregation in *_instance (so trace edges don't miss
    // keyword-scoped mods).
    let cfg = &ailment_scoped_cfg(cfg, ailment);
    let names = magnitude_mod_names(ailment);
    let inc = player.sum_traced_by_name(
        ModType::Inc,
        cfg,
        &names,
        trace,
        format!("{ailment:?} magnitude INC"),
    );
    trace.add_edge(inc.node_id, mag_node);
    let more =
        player.more_traced_by_name(cfg, &names, trace, format!("{ailment:?} magnitude MORE"));
    trace.add_edge(more.node_id, mag_node);
}

/// Chains effMult's enemy resistance + taken-chain contributions into the effMult node, returns that node.
fn record_effmult_trace(
    enemy: &ModDb,
    cfg: &CalcConfig,
    damage_type: DamageType,
    eff_mult: f64,
    trace: &mut TraceGraph,
) -> TraceNodeId {
    let type_cfg = cfg.clone().with_damage_type(damage_type);
    let eff_node = trace.add_node("AilmentEffMult", round(eff_mult), TraceOperation::Mitigate);

    let taken_names = taken_mod_names(damage_type);
    let taken_inc = enemy.sum_traced_by_name(
        ModType::Inc,
        &type_cfg,
        taken_names,
        trace,
        "ailment DamageTaken INC",
    );
    trace.add_edge(taken_inc.node_id, eff_node);
    let taken_more =
        enemy.more_traced_by_name(&type_cfg, taken_names, trace, "ailment DamageTaken MORE");
    trace.add_edge(taken_more.node_id, eff_node);

    if damage_type != DamageType::Physical {
        let prefix = type_prefix(damage_type);
        let resist_name = match damage_type {
            DamageType::Fire => "FireResist",
            DamageType::Cold => "ColdResist",
            DamageType::Lightning => "LightningResist",
            DamageType::Chaos => "ChaosResist",
            DamageType::Physical => unreachable!(),
        };
        let resist = enemy.sum_traced_by_name(
            ModType::Base,
            &type_cfg,
            &[resist_name],
            trace,
            format!("enemy {prefix}Resist BASE"),
        );
        trace.add_edge(resist.node_id, eff_node);
    }
    eff_node
}

// Chill effect calculation

/// The duration and magnitude-modifier inputs of a Shock, Chill, Freeze or
/// Electrocute the selected skill inflicts, retained for `ShockDuration`,
/// `ChillDuration`, `FreezeDuration`, `ElectrocuteDuration` and
/// `ChillEffectMod` and their derived views.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct NonDamagingAilmentTerms {
    pub duration: AilmentDurationTerms,
    /// [`debuff_duration_mult`]: how slowly effects on the enemy expire.
    pub enemy_duration: f64,
    pub attacker_effect: f64,
    pub defender_effect: f64,
}

impl NonDamagingAilmentTerms {
    pub fn duration(&self) -> f64 {
        self.duration.value() * self.enemy_duration
    }

    pub fn effect_mod(&self) -> f64 {
        self.attacker_effect * self.defender_effect
    }
}

/// The share of a hit's ailments that come from critical hits (a fraction):
/// the hit's critical chance, or 0 under `AilmentsAreNeverFromCrit`.
pub(crate) fn ailment_crit_share(player: &ModDb, cfg: &CalcConfig, crit_chance: f64) -> f64 {
    if player.flag(cfg, "AilmentsAreNeverFromCrit") {
        0.0
    } else {
        crit_chance.clamp(0.0, 1.0)
    }
}

/// [`NonDamagingAilmentTerms`] for Shock, Chill or Freeze (`None` for other
/// ailments).
///
/// `crit_chance` (a fraction) is the hit's critical share, see
/// [`effect_mod_factors`].
pub fn non_damaging_ailment_terms(
    ailment: AilmentType,
    player: &ModDb,
    enemy: &ModDb,
    cfg: &CalcConfig,
    crit_chance: f64,
) -> Option<NonDamagingAilmentTerms> {
    if !matches!(
        ailment,
        AilmentType::Shock | AilmentType::Chill | AilmentType::Freeze | AilmentType::Electrocute
    ) {
        return None;
    }
    let (attacker_effect, defender_effect) =
        effect_mod_factors(ailment, player, enemy, cfg, crit_chance);
    Some(NonDamagingAilmentTerms {
        duration: ailment_duration_terms(ailment, player, Some(enemy), cfg)?,
        enemy_duration: debuff_duration_mult(enemy, cfg),
        attacker_effect,
        defender_effect,
    })
}

/// The magnitude modifier of a non-damaging ailment the player inflicts, as
/// `(attacker, defender)` multipliers (neutral 1): the player's
/// `Enemy<Ailment>Magnitude` / `AilmentMagnitude`, and the target's
/// `Self<Ailment>Magnitude` / `AilmentMagnitude` from the enemy database.
/// Each is `(1 + increased / 100) * more`. Shock and Chill magnitudes and
/// the `ShockEffectMod` / `ChillEffectMod` views share this function.
///
/// The attacker factor is weighted by the hit's critical share
/// `crit_chance` (a fraction): the critical share reads the modifiers under
/// the `CriticalStrike` condition, so "increased Magnitude of Shock / Chill
/// you inflict with Critical Hits" (game stats
/// `shock_effect_+%_with_critical_strikes`,
/// `chill_effect_+%_with_critical_strikes`) applies to the ailments critical
/// hits inflict: `(1 - c) * factor + c * factor_on_crit`.
pub(crate) fn effect_mod_factors(
    ailment: AilmentType,
    player: &ModDb,
    enemy: &ModDb,
    cfg: &CalcConfig,
    crit_chance: f64,
) -> (f64, f64) {
    let (attacker_name, defender_name) = match ailment {
        AilmentType::Bleed | AilmentType::CorruptedBlood => {
            ("EnemyBleedMagnitude", "SelfBleedMagnitude")
        }
        AilmentType::Ignite => ("EnemyIgniteMagnitude", "SelfIgniteMagnitude"),
        AilmentType::Poison => ("EnemyPoisonMagnitude", "SelfPoisonMagnitude"),
        AilmentType::Shock => ("EnemyShockMagnitude", "SelfShockMagnitude"),
        AilmentType::Chill => ("EnemyChillMagnitude", "SelfChillMagnitude"),
        AilmentType::Freeze => ("EnemyFreezeMagnitude", "SelfFreezeMagnitude"),
        AilmentType::Electrocute => ("EnemyElectrocuteMagnitude", "SelfElectrocuteMagnitude"),
    };
    let factor = |db: &ModDb, cfg: &CalcConfig, name: &str| {
        let names = [name, "AilmentMagnitude"];
        ((1.0 + db.sum_by_name(ModType::Inc, cfg, &names) / 100.0) * db.more_by_name(cfg, &names))
            .max(0.0)
    };
    let crit = crit_chance.clamp(0.0, 1.0);
    let mut attacker = factor(player, cfg, attacker_name);
    if crit > 0.0 && !cfg.condition("CriticalStrike") {
        let on_crit = factor(
            player,
            &cfg.clone().with_condition("CriticalStrike", true),
            attacker_name,
        );
        attacker = attacker * (1.0 - crit) + on_crit * crit;
    }
    (attacker, factor(enemy, cfg, defender_name))
}

/// The chill effect (action speed reduction percentage, integer scale):
/// `chillEffect = ChillEffectMultiplier × (damage / enemyThreshold) × effectMod`.
///
/// Clamped to `[CHILL_MIN_EFFECT=30, CHILL_MAX_EFFECT=50]` (default).
/// **Discarded if the magnitude is < 30%** (0.5.0: minimum threshold 30%, not PoE1's 5%).
///
/// `damage` = pre-mitigation cold hit; `enemy_threshold` = the effective threshold after
/// multiplying by the `EnemyAilmentThreshold` mod (`enemy_ailment_threshold(lv) × mod`).
///
/// Source: PoB2 `CalcOffence.lua` `nonDamagingAilmentsConfig.Chill`:
///   `Chill.effect = ChillEffectMultiplier * (damage/enemyThreshold) * effectMod, clamp [30,50]`
/// docs/mechanics/reference/ailments.md §Chill effect.
pub fn chill_effect(damage: f64, enemy_threshold: f64) -> f64 {
    chill_effect_with_mods(damage, enemy_threshold, 1.0)
}

/// The chill effect (with the effectMod multiplier):
/// `chillEffect = CHILL_EFFECT_MULTIPLIER × (damage / enemyThreshold) × effectMod`,
/// clamped to `[min_effect, max_effect]`.
///
/// `effect_mod` = the attacker's `AilmentMagnitude`/`EnemyChillMagnitude` × the defender's
/// corresponding reduction (PoB2 multiplier semantics: 1.0 = no bonus).
/// `min_effect` and `max_effect` use the `CHILL_MIN_EFFECT` (30)/`CHILL_MAX_EFFECT` (50) defaults.
///
/// **Returns 0.0** when the computed result is < CHILL_MIN_EFFECT (chill doesn't apply — the
/// discard logic).
///
/// Source: PoB2 `CalcOffence.lua` `nonDamagingAilmentsConfig.Chill`:
///   `chillEffect = clamp(ChillEffectMultiplier*(damage/threshold)*effectMod, min=30, max=50)`
///   checked against `> chillMinEffect` before applying (i.e. discarded if < 30%).
pub fn chill_effect_with_mods(damage: f64, enemy_threshold: f64, effect_mod: f64) -> f64 {
    if damage <= 0.0 || enemy_threshold <= 0.0 {
        return 0.0;
    }
    let raw = CHILL_EFFECT_MULTIPLIER * (damage / enemy_threshold) * effect_mod;
    if raw < CHILL_MIN_EFFECT {
        // Magnitude below the minimum threshold, chill doesn't apply.
        return 0.0;
    }
    round(raw.clamp(CHILL_MIN_EFFECT, CHILL_MAX_EFFECT))
}

/// The traced version for shock/chill: the chill effect with inc/more mod attribution written
/// into the TraceGraph.
///
/// `AilmentMagnitude`/`EnemyChillMagnitude` (attacker) combine into effect_mod:
/// `effect_mod = (1 + inc/100) * more`.
///
/// Returns `(chill_effect_pct, node_id)`: `chill_effect_pct` is a percentage on an integer scale
/// (e.g. 30.0 = 30%), 0.0 meaning chill doesn't apply (magnitude below 30%).
pub fn chill_traced(
    damage: f64,
    enemy_threshold: f64,
    player: &ModDb,
    enemy: &ModDb,
    cfg: &CalcConfig,
    crit_chance: f64,
    trace: &mut TraceGraph,
) -> (f64, TraceNodeId) {
    if let Some(node) = prohibited_ailment_node(player, cfg, "CannotChill", "ChillEffect", trace) {
        return (0.0, node);
    }
    let mag_names = ["AilmentMagnitude", "EnemyChillMagnitude"];
    let (attacker, defender) =
        effect_mod_factors(AilmentType::Chill, player, enemy, cfg, crit_chance);
    let effect_mod = attacker * defender;

    let effect = chill_effect_with_mods(damage, enemy_threshold, effect_mod);
    let node = trace.add_node("ChillEffect", effect, TraceOperation::Multiply);

    // Record the effectMod contribution into the chill-effect node.
    let inc_traced =
        player.sum_traced_by_name(ModType::Inc, cfg, &mag_names, trace, "Chill magnitude INC");
    trace.add_edge(inc_traced.node_id, node);
    let more_traced = player.more_traced_by_name(cfg, &mag_names, trace, "Chill magnitude MORE");
    trace.add_edge(more_traced.node_id, node);

    (effect, node)
}

// Freeze / Electrocute / Heavy Stun Poise Buildup

/// Poise buildup percentage (each unit of damage's contribution to poise buildup, expressed as a
/// percentage):
/// `poiseBuildup% = DamageScale / enemyPoiseThreshold × (1 + inc/100) × more × 100`.
///
/// When the player deals hit damage, this instance's buildup = `hitDamage × poiseBuildup% / 100`.
/// At ≥ 100% buildup, the corresponding status is applied for a fixed duration and buildup resets to 0.
///
/// Returns a percentage (e.g. 2.1/300000 × 100 ≈ 0.0007%, higher for lower-level monsters).
///
/// Source: PoB2 `CalcOffence.lua`:
///   `poiseBuildup = data.gameConstants[ailment.."DamageScale"] / enemyPoiseThreshold
///                   * (1 + inc/100) * more * 100`
fn poise_buildup_inner(damage_scale: f64, enemy_poise_threshold: f64, inc: f64, more: f64) -> f64 {
    if enemy_poise_threshold <= 0.0 {
        return 0.0;
    }
    let pct = damage_scale / enemy_poise_threshold * (1.0 + inc / 100.0) * more * 100.0;
    round(pct)
}

/// Terms retained by the calculation and reused verbatim by the derived view.
#[derive(Debug, Clone, Default)]
pub struct HeavyStunTerms {
    pub physical: f64,
    pub other: f64,
    pub melee_multiplier: f64,
    pub threshold: f64,
    pub damage_scale: f64,
    pub increased: f64,
    pub more: f64,
    pub enemy_multiplier: f64,
    pub enabled: bool,
}

impl HeavyStunTerms {
    pub fn value(&self) -> f64 {
        if !self.enabled || self.threshold <= 0.0 {
            return 0.0;
        }
        (self.physical * 1.5 + self.other)
            * self.melee_multiplier
            * poise_buildup_inner(self.damage_scale, self.threshold, self.increased, self.more)
            * self.enemy_multiplier
    }
}

/// Game Keywords (Stun / Heavy Stun / Cold Damage): player physical damage
/// and melee hits each have 50% more buildup, multiplicatively; cold cannot
/// build Heavy Stun. The monster 100% physical / 33% melee constants describe
/// damage dealt BY monsters and do not apply to the player's outgoing hit.
/// https://poe2db.tw/us/Keywords
pub(crate) fn heavy_stun_terms(env: &super::Env, combined: &[(DamageType, f64)]) -> HeavyStunTerms {
    // Named skills carry the resolved Hit flag. The legacy MinimalInput API
    // has no selected skill and supplies hit damage directly.
    let can_hit = env.cfg.flags.intersects(ModFlags::HIT) || env.cfg.skill_name.is_none();
    let mut cfg = env.cfg.clone();
    cfg.keyword_flags = cfg.keyword_flags | KeywordFlags::HIT;
    cfg.flags |= ModFlags::HIT;
    let player = &env.player.mod_db;
    let enemy = &env.enemy.mod_db;
    let names = ["EnemyHeavyStunBuildup", "EnemyImmobilisationBuildup"];
    let enemy_names = ["HeavyStunBuildup", "StunBuildup", "ImmobilisationBuildup"];
    let thresholds = ["PoiseThreshold", "HeavyStunThreshold", "EnemyStunThreshold"];
    let threshold = (cfg
        .constants
        .monster_scaling
        .poise_threshold_at(env.enemy.level as u32) as f64
        * (1.0 + enemy.sum_by_name(ModType::Inc, &cfg, &thresholds) / 100.0)
        * enemy.more_by_name(&cfg, &thresholds))
    .floor();
    let mut terms = HeavyStunTerms {
        melee_multiplier: if cfg.flags.intersects(ModFlags::MELEE) {
            1.5
        } else {
            1.0
        },
        threshold,
        damage_scale: cfg.constants.game().heavy_stun_damage_scale,
        increased: player.sum_by_name(ModType::Inc, &cfg, &names),
        more: player.more_by_name(&cfg, &names),
        enemy_multiplier: (1.0 + enemy.sum_by_name(ModType::Inc, &cfg, &enemy_names) / 100.0)
            * enemy.more_by_name(&cfg, &enemy_names),
        // A skill that Pins instead of Stunning (Pin support: "making it unable
        // to Stun", `support_pin_buildup_pin_instead_of_stun`) builds no Heavy
        // Stun; its damage counts toward Pin (`pin_terms`).
        enabled: can_hit
            && !player.flag(&cfg, "CannotHeavyStun")
            && !player.flag(&cfg, "CannotStun")
            && !player.flag(&cfg, "PinBuildupInsteadOfHeavyStunBuildup")
            && !player.flag(&cfg, "FreezeBuildupInsteadOfStunBuildup"),
        ..Default::default()
    };
    let parts = hit_damage_parts(env, combined);
    for part in &parts {
        for &(kind, damage) in *part {
            match kind {
                DamageType::Physical => terms.physical += damage / parts.len() as f64,
                DamageType::Cold => {}
                _ => terms.other += damage / parts.len() as f64,
            }
        }
    }
    terms
}

/// KeywordPopups[55]/[57]: buildup depends on damage dealt. Reuse the
/// effective-DPS pass's per-type damage, which already mitigates each crit
/// leg separately (including armour) before weighting. Panel mode omits
/// enemy mitigation. Alternating weapons contribute equally per hit, so each
/// returned part has weight `1 / parts.len()`.
fn hit_damage_parts<'a>(
    env: &'a super::Env,
    combined: &'a [(DamageType, f64)],
) -> Vec<&'a [(DamageType, f64)]> {
    let hands: Vec<_> = env
        .player
        .output
        .main_hand
        .iter()
        .chain(env.player.output.off_hand.iter())
        .collect();
    if hands.is_empty() {
        return vec![combined];
    }
    hands
        .iter()
        .map(|hand| {
            if hand.mitigated_avg.is_empty() {
                hand.stored_combined_avg.as_slice()
            } else {
                hand.mitigated_avg.as_slice()
            }
        })
        .collect()
}

/// Terms of `FreezeBuildupAvg`, retained by the calculation and reused by
/// its derived view.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct FreezeBuildupTerms {
    /// Average Freeze-building damage per hit (Cold, plus any type flagged
    /// `<Type>CanFreeze`), crit-weighted and after the enemy's mitigation
    /// (as Heavy Stun buildup reads it).
    pub source: f64,
    /// `FreezeBuildupPct`: buildup percent of the threshold per point of damage.
    pub buildup_pct: f64,
    /// The target's `FreezeBuildup` / `ImmobilisationBuildup` multiplier.
    pub enemy_multiplier: f64,
    pub enabled: bool,
}

impl FreezeBuildupTerms {
    pub fn value(&self) -> f64 {
        if !self.enabled {
            return 0.0;
        }
        self.source * self.buildup_pct * self.enemy_multiplier
    }
}

/// The average Freeze buildup of one hit as a percentage of the target's
/// Freeze threshold: the Cold damage the hit deals times `FreezeBuildupPct`
/// (the game's Freeze keyword: Cold damage from hits builds up Freeze), plus
/// any type the player flags `<Type>CanFreeze`.
/// `buildup_pct` is the already-calculated `FreezeBuildupPct`, kept as is.
pub(crate) fn freeze_buildup_terms(
    env: &super::Env,
    combined: &[(DamageType, f64)],
    buildup_pct: f64,
) -> FreezeBuildupTerms {
    let can_hit = env.cfg.flags.intersects(ModFlags::HIT) || env.cfg.skill_name.is_none();
    let mut cfg = env.cfg.clone();
    cfg.keyword_flags = cfg.keyword_flags | KeywordFlags::HIT;
    cfg.flags |= ModFlags::HIT;
    let enemy = &env.enemy.mod_db;
    let enemy_names = ["FreezeBuildup", "ImmobilisationBuildup"];
    let parts = hit_damage_parts(env, combined);
    // Cold builds Freeze; another type also does when the player carries
    // its `<Type>CanFreeze` flag (Pinnacle of Power's per-Power-Charge
    // `elemental_power_*`: "Fire and Lightning Damage contribute to Freeze").
    let player = &env.player.mod_db;
    let builds = |kind: DamageType| {
        kind == DamageType::Cold || player.flag(&cfg, &format!("{}CanFreeze", type_prefix(kind)))
    };
    let source = parts
        .iter()
        .flat_map(|part| part.iter())
        .filter(|(kind, _)| builds(*kind))
        .map(|(_, damage)| damage / parts.len() as f64)
        .sum();
    FreezeBuildupTerms {
        source,
        buildup_pct,
        enemy_multiplier: ((1.0 + enemy.sum_by_name(ModType::Inc, &cfg, &enemy_names) / 100.0)
            * enemy.more_by_name(&cfg, &enemy_names))
        .max(0.0),
        enabled: can_hit && buildup_pct > 0.0 && !env.player.mod_db.flag(&cfg, "CannotFreeze"),
    }
}

/// Damage types in the order `PinTerms::damage` stores them.
pub const PIN_DAMAGE_TYPES: [DamageType; 5] = [
    DamageType::Physical,
    DamageType::Fire,
    DamageType::Cold,
    DamageType::Lightning,
    DamageType::Chaos,
];

fn can_pin_flag(kind: DamageType) -> &'static str {
    match kind {
        DamageType::Physical => "PhysicalCanPin",
        DamageType::Fire => "FireCanPin",
        DamageType::Cold => "ColdCanPin",
        DamageType::Lightning => "LightningCanPin",
        DamageType::Chaos => "ChaosCanPin",
    }
}

/// One hand's average hit damage per type and its critical-leg share.
struct PinHandDamage<'a> {
    /// `Some(true)` for the main hand, `Some(false)` for the off hand, `None`
    /// when the calculation has no hand split.
    main_hand: Option<bool>,
    total: &'a [(DamageType, f64)],
    crit: &'a [(DamageType, f64)],
}

/// Terms of Pin buildup, retained by the calculation and reused verbatim by
/// the derived view.
#[derive(Debug, Clone, Default)]
pub struct PinTerms {
    /// Average hit damage that builds Pin, per type in [`PIN_DAMAGE_TYPES`]
    /// order (mitigated when the effective pass ran).
    pub damage: [f64; 5],
    pub threshold: f64,
    pub damage_scale: f64,
    pub increased: f64,
    pub more: f64,
    pub enemy_multiplier: f64,
    pub enabled: bool,
}

impl PinTerms {
    pub fn pinning_damage(&self) -> f64 {
        self.damage.iter().sum()
    }

    pub fn value(&self) -> f64 {
        if !self.enabled || self.threshold <= 0.0 {
            return 0.0;
        }
        self.pinning_damage()
            * poise_buildup_inner(self.damage_scale, self.threshold, self.increased, self.more)
            * self.enemy_multiplier
    }
}

/// Pin buildup per hit, as a percentage of the enemy's Pin threshold.
///
/// Game Keywords ("Pinned", KeywordPopups 60): "Certain skills and effects allow
/// damage to build up Pinned. Once this build up passes the enemy's Pinned
/// Threshold, they are Pinned". Damage is opt-in: a hit builds Pin only for
/// the types that an applying source enables, which is the skill's
/// `base_physical_damage_can_pin` / `base_all_damage_can_pin`, the weapon's
/// `local_all_damage_can_pin` (that hand only), `all_projectile_damage_can_pin`
/// (projectile hits), `physical_spell_damage_can_pin_on_critical_hit` (the
/// critical portion of physical spell hits) and the Pin support's
/// `support_pin_physical_damage_can_pin`; `cannot_pin` forces 0. These are the
/// `CanPin` / `<Type>CanPin` flags.
///
/// The scale is `GameConstants.PinDamageScale` (4.2) over the same poise
/// threshold as Heavy Stun (`PinThresholdModifier` = `HeavyStunThresholdModifier`
/// = 500). Heavy Stun's physical and melee multipliers are not applied: the
/// game text gives them only for Light Stun chance and Heavy Stun buildup.
/// This is a convention with no in-game test.
///
/// `combined` is the per-type average (effective when the mitigation pass ran)
/// and `crit` is its crit-weighted crit-leg share, so the critical-only source
/// can take the crit portion alone.
pub(crate) fn pin_terms(
    env: &super::Env,
    combined: &[(DamageType, f64)],
    crit: &[(DamageType, f64)],
) -> PinTerms {
    let can_hit = env.cfg.flags.intersects(ModFlags::HIT) || env.cfg.skill_name.is_none();
    let mut cfg = env.cfg.clone();
    cfg.keyword_flags = cfg.keyword_flags | KeywordFlags::HIT;
    cfg.flags |= ModFlags::HIT;
    let player = &env.player.mod_db;
    let enemy = &env.enemy.mod_db;
    let names = ["EnemyPinBuildup", "EnemyImmobilisationBuildup"];
    let enemy_names = ["PinBuildup", "ImmobilisationBuildup"];
    let thresholds = ["PoiseThreshold"];
    let threshold = (cfg
        .constants
        .monster_scaling
        .poise_threshold_at(env.enemy.level as u32) as f64
        * (1.0 + enemy.sum_by_name(ModType::Inc, &cfg, &thresholds) / 100.0)
        * enemy.more_by_name(&cfg, &thresholds))
    .floor();
    let mut terms = PinTerms {
        threshold,
        damage_scale: cfg.constants.game().pin_damage_scale,
        increased: player.sum_by_name(ModType::Inc, &cfg, &names),
        more: player.more_by_name(&cfg, &names),
        enemy_multiplier: (1.0 + enemy.sum_by_name(ModType::Inc, &cfg, &enemy_names) / 100.0)
            * enemy.more_by_name(&cfg, &enemy_names),
        enabled: can_hit && !player.flag(&cfg, "CannotPin"),
        ..Default::default()
    };
    if !terms.enabled {
        return terms;
    }
    // Each hand is a separate source of damage (a weapon's own Pin source
    // names its hand); alternating weapons contribute equally per hit.
    let output = &env.player.output;
    let mut parts: Vec<PinHandDamage> = Vec::new();
    for (is_main, hand) in [(true, &output.main_hand), (false, &output.off_hand)] {
        if let Some(hand) = hand {
            let total = if hand.mitigated_avg.is_empty() {
                hand.stored_combined_avg.as_slice()
            } else {
                hand.mitigated_avg.as_slice()
            };
            parts.push(PinHandDamage {
                main_hand: Some(is_main),
                total,
                crit: hand.crit_avg.as_slice(),
            });
        }
    }
    if parts.is_empty() {
        parts.push(PinHandDamage {
            main_hand: None,
            total: combined,
            crit,
        });
    }
    let share = 1.0 / parts.len() as f64;
    for part in parts {
        let (total, crit_share) = (part.total, part.crit);
        let mut leg_cfg = cfg.clone();
        if let Some(is_main) = part.main_hand {
            leg_cfg.conditions.insert("MainHandAttack".into(), is_main);
            leg_cfg.conditions.insert("OffHandAttack".into(), !is_main);
        }
        let hit_cfg = leg_cfg.clone().with_condition("CriticalStrike", false);
        let crit_cfg = leg_cfg.with_condition("CriticalStrike", true);
        for &(kind, damage) in total {
            let crit_damage = crit_share
                .iter()
                .find(|(crit_kind, _)| *crit_kind == kind)
                .map_or_default(|(_, value)| value.min(damage));
            let opted_in = |leg: &CalcConfig| {
                player.flag(leg, "CanPin") || player.flag(leg, can_pin_flag(kind))
            };
            let mut pinning = 0.0;
            if opted_in(&hit_cfg) {
                pinning += damage - crit_damage;
            }
            if crit_damage > 0.0 && opted_in(&crit_cfg) {
                pinning += crit_damage;
            }
            if let Some(slot) = PIN_DAMAGE_TYPES.iter().position(|&known| known == kind) {
                terms.damage[slot] += pinning * share;
            }
        }
    }
    terms
}

/// Freeze poise buildup percentage (buildup per unit of cold hit damage, %).
///
/// `freezeBuildup% = FREEZE_DAMAGE_SCALE / enemyPoiseThreshold × inc_more × 100`
///
/// inc/more come from `FreezeBuildup`/`EnemyFreezeBuildup` and the shared immobilisation modifiers
/// (attacker side). This function takes an already-aggregated `inc` (percentage points) and
/// `more` (multiplier, 1.0 = no more).
///
/// `enemy_poise_threshold` should be the poise threshold after applying the
/// `PoiseThreshold`/`FreezeThreshold`/`EnemyAilmentThreshold` mods and flooring.
///
/// Source: docs/mechanics/reference/ailments.md §Freeze/Electrocute buildup, PoB2 `CalcOffence.lua` poise buildup section.
pub fn freeze_poise_buildup(enemy_poise_threshold: f64, inc: f64, more: f64) -> f64 {
    poise_buildup_inner(FREEZE_DAMAGE_SCALE, enemy_poise_threshold, inc, more)
}

/// Electrocute poise buildup percentage (buildup per unit of lightning hit damage, %).
///
/// `electrocuteBuildup% = ELECTROCUTE_DAMAGE_SCALE / enemyPoiseThreshold × inc_more × 100`
///
/// inc/more come from `ElectrocuteBuildup`/`EnemyElectrocuteBuildup` and the shared immobilisation modifiers.
///
/// Source: docs/mechanics/reference/ailments.md §Electrocute buildup, PoB2 `CalcOffence.lua` poise buildup section.
pub fn electrocute_poise_buildup(enemy_poise_threshold: f64, inc: f64, more: f64) -> f64 {
    poise_buildup_inner(ELECTROCUTE_DAMAGE_SCALE, enemy_poise_threshold, inc, more)
}

/// Freeze poise buildup with trace: writes mod contributions into the TraceGraph, returns
/// `(buildup_pct, node)`.
///
/// inc/more come from `FreezeBuildup`/`EnemyFreezeBuildup` and the shared immobilisation modifiers.
pub fn freeze_poise_buildup_traced(
    enemy_poise_threshold: f64,
    player: &ModDb,
    cfg: &CalcConfig,
    trace: &mut TraceGraph,
) -> (f64, TraceNodeId) {
    if let Some(node) =
        prohibited_ailment_node(player, cfg, "CannotFreeze", "FreezePoiseBuildup", trace)
    {
        return (0.0, node);
    }
    poise_buildup_traced(
        "Freeze",
        FREEZE_DAMAGE_SCALE,
        enemy_poise_threshold,
        player,
        cfg,
        trace,
    )
}

/// Electrocute poise buildup with trace: writes mod contributions into the TraceGraph, returns
/// `(buildup_pct, node)`.
pub fn electrocute_poise_buildup_traced(
    enemy_poise_threshold: f64,
    player: &ModDb,
    cfg: &CalcConfig,
    trace: &mut TraceGraph,
) -> (f64, TraceNodeId) {
    if let Some(node) = prohibited_ailment_node(
        player,
        cfg,
        "CannotElectrocute",
        "ElectrocutePoiseBuildup",
        trace,
    ) {
        return (0.0, node);
    }
    poise_buildup_traced(
        "Electrocute",
        ELECTROCUTE_DAMAGE_SCALE,
        enemy_poise_threshold,
        player,
        cfg,
        trace,
    )
}

/// The shared traced poise-buildup implementation (used by both Freeze and Electrocute).
fn poise_buildup_traced(
    ailment: &str,
    damage_scale: f64,
    enemy_poise_threshold: f64,
    player: &ModDb,
    cfg: &CalcConfig,
    trace: &mut TraceGraph,
) -> (f64, TraceNodeId) {
    let (own, enemy_own): (Cow<'static, str>, Cow<'static, str>) = match ailment {
        "Freeze" => (
            Cow::Borrowed("FreezeBuildup"),
            Cow::Borrowed("EnemyFreezeBuildup"),
        ),
        "Electrocute" => (
            Cow::Borrowed("ElectrocuteBuildup"),
            Cow::Borrowed("EnemyElectrocuteBuildup"),
        ),
        _ => (
            Cow::Owned(format!("{ailment}Buildup")),
            Cow::Owned(format!("Enemy{ailment}Buildup")),
        ),
    };
    let stun_as_freeze =
        ailment == "Freeze" && player.flag(cfg, "FreezeBuildupInsteadOfStunBuildup");
    let mut buildup_names = vec![
        own.as_ref(),
        enemy_own.as_ref(),
        "EnemyImmobilisationBuildup",
        "ImmobilisationBuildup",
    ];
    if stun_as_freeze {
        buildup_names.push("EnemyHeavyStunBuildup");
        buildup_names.push("StunBuildup");
    }
    let inc = player.sum_by_name(ModType::Inc, cfg, &buildup_names);
    let more = player.more_by_name(cfg, &buildup_names);

    let buildup = poise_buildup_inner(damage_scale, enemy_poise_threshold, inc, more);
    let node = trace.add_node(
        format!("{ailment}PoiseBuildup"),
        buildup,
        TraceOperation::Multiply,
    );

    let inc_tr = player.sum_traced_by_name(
        ModType::Inc,
        cfg,
        &buildup_names,
        trace,
        format!("{ailment} poise buildup INC"),
    );
    trace.add_edge(inc_tr.node_id, node);
    let more_tr = player.more_traced_by_name(
        cfg,
        &buildup_names,
        trace,
        format!("{ailment} poise buildup MORE"),
    );
    trace.add_edge(more_tr.node_id, node);

    (buildup, node)
}

// Stacking and weighted-average DPS (Ailment Stacking)

/// Stacking config: determines a damaging ailment's max stack count and active stack count.
///
/// Corresponds to PoB2's `<Ailment>CanStack`/`<Ailment>Stacks`/`<Ailment>MaxStacks` flags.
#[derive(Debug, Clone, Copy)]
pub struct StackConfig {
    /// Max stack count (`maxStacks = Override or (1 + ΣbaseStacks) * more(Stacks)`).
    /// Defaults to Some(1) (no stacking); None means every instance can affect the target.
    pub max_stacks: Option<u32>,
    /// Potential instances from the application-rate × duration estimate.
    /// Zero means the rate signal is missing: use the finite cap, or one
    /// instance when uncapped, rather than inventing an application history.
    pub active_stacks: f64,
}

impl Default for StackConfig {
    fn default() -> Self {
        Self {
            max_stacks: Some(1),
            active_stacks: 0.0,
        }
    }
}

impl StackConfig {
    /// A single stack (no stacking by default).
    pub fn single() -> Self {
        Self::default()
    }

    /// Specifies a stacking config. When `active_stacks=0`, `max_stacks` is used as the active-stack upper bound.
    pub fn new(max_stacks: u32, active_stacks: f64) -> Self {
        Self {
            max_stacks: Some(max_stacks),
            active_stacks,
        }
    }

    /// Splinter of Lorrata's poisons ignore the stack limit. The rate estimate
    /// remains finite; missing rate information never implies infinite stacks.
    pub fn unlimited(active_stacks: f64) -> Self {
        Self {
            max_stacks: None,
            active_stacks,
        }
    }

    /// Potential instances, with the legacy full-cap fallback only for finite caps.
    pub fn estimated_stacks(&self) -> f64 {
        if self.active_stacks > 0.0 {
            self.active_stacks
        } else {
            self.max_stacks.map_or(1.0, f64::from)
        }
    }

    /// Finite display contract: zero means no ceiling for an applying ailment.
    pub fn displayed_max(&self) -> f64 {
        self.max_stacks.map_or_default(f64::from)
    }

    /// Instances doing damage, rather than potential instances competing for a cap.
    pub fn active(&self) -> f64 {
        let estimate = self.estimated_stacks();
        self.max_stacks
            .map_or(estimate, |max| estimate.min(f64::from(max)))
    }
}

/// Estimates the average active stack count (panel convention, PoB2's `ailmentStacks`):
/// `ailmentStacks ≈ hitChance × applyChance × duration × hitSpeed`
/// (the no-cooldown attack/spell single-cast branch, CalcOffence.lua L5046 + L5053).
///
/// - `hit_chance_frac` = the chance to hit (fraction, `output.hit_chance/100`);
/// - `apply_chance_frac` = this hit's chance to apply the ailment (fraction, the hit/crit-weighted `ailmentChance`);
/// - `duration_secs` = the ailment's effective duration (already scaled by the duration mod / rateMod);
/// - `hit_speed` = hits per second (`output.effective_action_rate`, actions/s).
///
/// Returns an estimated stack count (can be < 1, can be > max_stacks — overflow is captured by
/// [`stack_potential`] not clamping). Returns 0.0 if any input is missing (rate/duration/hit
/// chance/apply chance is 0); the caller then falls back to the `max_stacks` upper bound (the old
/// "always full stacks" placeholder convention, for backward compatibility with rate-less pure
/// single-hit builds).
///
/// **Deferred**: PoB2 also has `skillData.dpsMultiplier` (multi-hit skills), a cooldown branch
/// (`duration / max(cooldown, hitTime)`), a totem multiplier, and the `Multiplier:<Ailment>Stacks`
/// config override. This estimate only covers the most common no-cooldown single-cast case; the
/// rest is deferred (missing panel signals like cooldown/dpsMultiplier).
///
/// Source: PoB2 `CalcOffence.lua` L5046-5053.
pub fn estimate_active_stacks(
    hit_chance_frac: f64,
    apply_chance_frac: f64,
    duration_secs: f64,
    hit_speed: f64,
) -> f64 {
    if hit_speed <= 0.0
        || duration_secs <= 0.0
        || hit_chance_frac <= 0.0
        || apply_chance_frac <= 0.0
    {
        return 0.0;
    }
    let stacks = hit_chance_frac.clamp(0.0, 1.0)
        * apply_chance_frac.clamp(0.0, 1.0)
        * duration_secs
        * hit_speed;
    (stacks).max(0.0)
}

/// Stacking's StackPotential: the ratio of active stacks to max stacks.
///
/// `stack_potential = active_stacks / max_stacks`. PoB2 (`CalcOffence.lua` L5069) **doesn't
/// clamp** this, allowing > 1 (stack overflow) — this is the trigger condition for the
/// over-stacking crit amplification (`ailment_crit_chance`) and the RollAverage high-end bias.
/// Only a lower-bound guard (non-negative) is applied here.
/// Uncapped instances have zero stack pressure: none are discarded in favour
/// of a stronger damage roll or a critical hit.
///
/// Source: PoB2 `CalcOffence.lua` `StackPotential = ailmentStacks / maxStacks`.
pub fn stack_potential(cfg: &StackConfig) -> f64 {
    let active = cfg.estimated_stacks();
    let max = cfg.displayed_max();
    if max <= 0.0 {
        return 0.0;
    }
    (active / max).max(0.0)
}

/// The ailment crit share (over-stacking correction): when stacks overflow, the probability of
/// "at least one stack crits" is higher than the single-hit crit rate.
///
/// `crit_chance` is the single-hit crit rate (fraction 0..1); `stack_potential` is the stacking
/// potential (can be > 1). Returns the crit share fraction fed into the ailment's weighted base:
/// `1 - (1 - crit)^max(SP, 1)`.
/// When `SP <= 1` (including the current default SP=1), this degenerates to the bare crit rate,
/// for backward compatibility.
///
/// Source: PoB2 `CalcOffence.lua` L5144
/// `ailmentCritChance = 100*(1 - (1 - CritChance/100)^m_max(StackPotential, 1))`.
pub fn ailment_crit_chance(crit_chance: f64, stack_potential: f64) -> f64 {
    let c = crit_chance.clamp(0.0, 1.0);
    let exp = stack_potential.max(1.0);
    (1.0 - (1.0 - c).powf(exp)).clamp(0.0, 1.0)
}

/// Stacking RollAverage (PoB2's interpolation for "when StackPotential > 100%, roll biases toward the high end"):
/// - `StackPotential >= 1.0` (overflow): `roll_avg = (active - (max-1)/2) / (active+1) * 100`
/// - `StackPotential < 1.0` (no overflow): `roll_avg = 50.0` (interval midpoint, percentage)
///
/// This function is only used internally by `stacking_ailment_dps`; exported separately here to
/// make it testable.
/// Returns a percentage (0..100).
///
/// Source: PoB2 `CalcOffence.lua` RollAverage section.
pub fn roll_average(cfg: &StackConfig) -> f64 {
    let Some(max) = cfg.max_stacks else {
        // Every poison contributes: there is no strongest-instance selection.
        return 50.0;
    };
    let active = cfg.estimated_stacks();
    let max = f64::from(max);
    if active > max && active + 1.0 > 0.0 {
        // Overflow: roll biases toward the high end.
        ((active - (max - 1.0) / 2.0) / (active + 1.0) * 100.0).clamp(0.0, 100.0)
    } else {
        // No overflow: 50% midpoint.
        50.0
    }
}

/// Stacking weighted-average DPS (the damaging-ailment stacking convention).
///
/// Formula (PoB2 `ailmentDPS = baseVal * effectMod * rateMod * activeAilments * effMult`):
/// - `single_layer_dps` = a single stack's magnitude_dps (already includes effMult)
/// - `active_stacks` = `stack_cfg.active_stacks` (>0) or `stack_cfg.max_stacks`
/// - final DPS = `single_layer_dps × active_stacks` (each stack independent, not compounded)
///
/// **Note**: this function only does a simplified linear aggregation of active stacks
/// (replacing Wave1d's single-stack-expected-value simplification). The `rateMod`
/// (Faster/Slower) dimension is deferred until the full stacking implementation is added.
///
/// Source: docs/mechanics/reference/ailments.md §Stacking and weighted average, PoB2 `CalcOffence.lua` ailmentDPS section.
pub fn stacking_ailment_dps(single_layer_dps: f64, stack_cfg: &StackConfig) -> f64 {
    let active = stack_cfg.estimated_stacks();
    round(single_layer_dps * active)
}

/// Stacking weighted-average DPS with trace (written into the TraceGraph, attributed to the
/// active stack count).
///
/// Returns `(stacked_dps, node_id)`.
pub fn stacking_ailment_dps_traced(
    single_layer_dps: f64,
    stack_cfg: &StackConfig,
    ailment: AilmentType,
    trace: &mut TraceGraph,
) -> (f64, TraceNodeId) {
    let stacked = stacking_ailment_dps(single_layer_dps, stack_cfg);
    let node = trace.add_node(
        format!("{ailment:?}StackedDPS"),
        stacked,
        TraceOperation::Aggregate,
    );
    let active = stack_cfg.estimated_stacks();
    let stacks_node = trace.add_node(
        format!("{ailment:?}ActiveStacks"),
        active,
        TraceOperation::Aggregate,
    );
    trace.add_edge(stacks_node, node);
    (stacked, node)
}

// Feature 1: the AilmentEffect / Faster / Slower three dimensions

/// The Ailment Effect factor: `calcLib.mod(skillModList, dotCfg, "AilmentEffect")`.
///
/// Corresponds to `effectMod` in PoB2's damaging-ailment DPS formula:
/// `ailmentDPS = baseVal * effectMod * rateMod * activeAilments * effMult`.
///
/// `AilmentEffect` is aggregated as `(1 + ΣINC / 100).max(0) × ΠMORE`
/// (PoB2's `calcLib.mod`), source:
/// PoB2 `CalcOffence.lua` l.5190 `local effectMod = calcLib.mod(skillModList, dotCfg, "AilmentEffect")`.
pub fn ailment_effect_mod(db: &ModDb, cfg: &CalcConfig) -> f64 {
    let names = effect_mod_names();
    (1.0 + db.sum_by_name(ModType::Inc, cfg, &names) / 100.0).max(0.0)
        * db.more_by_name(cfg, &names)
}

/// The Ailment Rate factor (cadence correction): `mod(Faster) / mod(Slower)`.
///
/// `rateMod` both amplifies DPS and **proportionally shortens** the duration, keeping total
/// damage unchanged while raising DPS. Reads the attacker's `<Ailment>Faster`/`<Ailment>Slower`
/// separately (calcLib.mod convention = the INC+MORE two-leg aggregate, CalcTools.lua:16-18; the
/// statmap `faster_burn_%` family produces INC, wired via k3) and the enemy's
/// `Self<Ailment>Faster` (INC summed then divided by 100, added into the faster numerator).
///
/// Source: PoB2 `CalcOffence.lua` l.5036
/// ```lua
/// local rateMod = (calcLib.mod(skillModList, cfg, ailment .. "Faster")
///     + enemyDB:Sum("INC", nil, "Self" .. ailment .. "Faster") / 100)
///   / calcLib.mod(skillModList, cfg, ailment .. "Slower")
/// ```
///
/// `ailment_name` = `"Bleed"` / `"Poison"` / `"Ignite"`.
pub fn ailment_rate_mod(
    player: &ModDb,
    enemy: &ModDb,
    cfg: &CalcConfig,
    ailment_name: &str,
) -> f64 {
    let (faster_name, slower_name) = rate_mod_names(ailment_name);
    let self_faster_name: Cow<'static, str> = match ailment_name {
        "Bleed" => Cow::Borrowed("SelfBleedFaster"),
        "Poison" => Cow::Borrowed("SelfPoisonFaster"),
        "Ignite" => Cow::Borrowed("SelfIgniteFaster"),
        _ => Cow::Owned(format!("Self{ailment_name}Faster")),
    };

    // faster: the calcLib.mod (INC+MORE two-leg) aggregate (player) + the enemy's INC/100 bonus.
    let player_faster = (1.0
        + player.sum_by_name(ModType::Inc, cfg, &[faster_name.as_ref()]) / 100.0)
        * player.more_by_name(cfg, &[faster_name.as_ref()]);
    let enemy_faster_inc =
        enemy.sum_by_name(ModType::Inc, cfg, &[self_faster_name.as_ref()]) / 100.0;
    let faster = player_faster + enemy_faster_inc;

    // slower: the calcLib.mod (INC+MORE two-leg) aggregate (player).
    let slower = (1.0 + player.sum_by_name(ModType::Inc, cfg, &[slower_name.as_ref()]) / 100.0)
        * player.more_by_name(cfg, &[slower_name.as_ref()]);

    // rateMod = faster / slower (the ratio of the two factors).
    if slower <= 0.0 {
        faster
    } else {
        faster / slower
    }
}

/// Applies `rateMod` to an `AilmentInstance`: DPS × rateMod, duration / rateMod.
///
/// Source: PoB2 `ailmentDPS *= rateMod`; `duration /= rateMod`.
/// `rate_mod` = 1.0 means no correction; > 1.0 means burn faster (DPS up, duration shortened).
pub fn apply_rate_mod_to_instance(inst: AilmentInstance, rate_mod: f64) -> AilmentInstance {
    if rate_mod <= 0.0 || (rate_mod - 1.0).abs() < f64::EPSILON {
        return inst;
    }
    AilmentInstance {
        magnitude_dps: round(inst.magnitude_dps * rate_mod),
        duration_secs: round(inst.duration_secs / rate_mod),
        ..inst
    }
}

/// Applies the `AilmentEffect` factor to an `AilmentInstance`: magnitude_dps × effect_mod.
///
/// Source: PoB2 `ailmentDPS = baseVal * effectMod * ...`.
/// `effect_mod` = 1.0 means no correction (defaults to MORE = 1.0).
pub fn apply_effect_mod_to_instance(inst: AilmentInstance, effect_mod: f64) -> AilmentInstance {
    if (effect_mod - 1.0).abs() < f64::EPSILON {
        return inst;
    }
    AilmentInstance {
        magnitude_dps: round(inst.magnitude_dps * effect_mod),
        ..inst
    }
}

/// Applies both `effectMod` and `rateMod`: effect first, then rate (DPS × effectMod × rateMod).
///
/// Duration is only affected by `rateMod` (/ rateMod), not by `effectMod`.
/// Matches PoB2's formula `ailmentDPS = baseVal * effectMod * rateMod * ...` semantics.
pub fn apply_effect_and_rate_mod(
    inst: AilmentInstance,
    effect_mod: f64,
    rate_mod: f64,
) -> AilmentInstance {
    let after_effect = apply_effect_mod_to_instance(inst, effect_mod);
    apply_rate_mod_to_instance(after_effect, rate_mod)
}

/// Traced version: writes effectMod + rateMod attribution into the TraceGraph, and returns the
/// corrected instance.
///
/// Builds one TraceNode each for effectMod and rateMod, chained into the magnitude node (passed
/// in by the caller). Returns the corrected `AilmentInstance`.
pub fn apply_effect_and_rate_mod_traced(
    inst: AilmentInstance,
    effect_mod: f64,
    rate_mod: f64,
    ailment_name: &str,
    mag_node: TraceNodeId,
    trace: &mut TraceGraph,
) -> AilmentInstance {
    if (effect_mod - 1.0).abs() > f64::EPSILON {
        let n = trace.add_node(
            format!("{ailment_name}EffectMod"),
            effect_mod,
            TraceOperation::Multiply,
        );
        trace.add_edge(n, mag_node);
    }
    if rate_mod > 0.0 && (rate_mod - 1.0).abs() > f64::EPSILON {
        let n = trace.add_node(
            format!("{ailment_name}RateMod"),
            rate_mod,
            TraceOperation::Multiply,
        );
        trace.add_edge(n, mag_node);
    }
    apply_effect_and_rate_mod(inst, effect_mod, rate_mod)
}

// Feature 2: cross-type application (<Type>Can<Ailment>)

/// Computes the effective source hit for a damaging ailment (including the cross-type
/// application `<Type>Can<Ailment>` flag).
///
/// The default damage types (Bleed=Physical, Ignite=Fire, Poison=Physical+Chaos) contribute to
/// the source hit; if the player's `ModDb` carries a `<Type>Can<Ailment>` flag (e.g.
/// `FireCanBleed`, `ChaosCanShock`), that type's hit damage is also counted toward the source.
///
/// `damage_components` are this hit's per-type average hits (the `component_avg` convention);
/// returns the combined pre-mitigation source hit value.
///
/// Source: PoB2 `CalcOffence.lua` l.4809-4825 `canDoAilment` + l.5453-5456 which handles the
///   `type.."Can"..damagingAilment` flag; docs/mechanics/reference/ailments.md §Exceptions to the application rules.
pub fn cross_type_source_hit(
    ailment: AilmentType,
    damage_components: &[DamageComponent],
    player: &ModDb,
    cfg: &CalcConfig,
) -> f64 {
    // Default roll = 50% (interval midpoint) → `(min+max)/2`, for backward compatibility with
    // the old fixed-50%-roll convention.
    cross_type_source_hit_at_roll(ailment, damage_components, player, cfg, 50.0)
}

/// Cross-type source hit, interpolated on each component's `[min, max]` by the given
/// RollAverage (percentage 0..100):
/// `hit = min + (max - min) * roll_pct / 100` (PoB2 `hitAvg = hitMin + (hitMax-hitMin)*rollAvg/100`,
/// CalcOffence.lua L5125).
///
/// `roll_pct = 50` degenerates to the interval midpoint (= [`cross_type_source_hit`], for
/// backward compatibility); on stack overflow (StackPotential > 1), `roll_pct > 50` and the
/// source hit biases toward the high end (05-04 RollAverage).
///
/// Source: PoB2 `CalcOffence.lua` L5125 + the cross-type `<Type>Can<Ailment>` flag (L5453-5456).
pub fn cross_type_source_hit_at_roll(
    ailment: AilmentType,
    damage_components: &[DamageComponent],
    player: &ModDb,
    cfg: &CalcConfig,
    roll_pct: f64,
) -> f64 {
    let roll = (roll_pct / 100.0).clamp(0.0, 1.0);
    let mut total = 0.0;
    for component in damage_components {
        let dt = component.damage_type;
        if ailment_damage_type_applies(ailment, dt, player, cfg) {
            total += component.min + (component.max - component.min) * roll;
        }
    }
    total
}

/// Computes a damaging ailment's two-leg source damage from the Stored family
/// (`Stored<Type>{Hit,Crit}{Min,Max}`, vendor `:4050-4056`) — the pure-function version of
/// `calcMinMaxUnmitigatedAilmentSourceDamage` (CalcOffence.lua:4833-4857) +
/// the RollAverage interpolation (`:5125-5126`).
///
/// Per-type gating (`canDoAilment`, `:4791-4809`): a default source type ([`is_default_source`],
/// = vendor's `defaultDamageTypes`/ScalesFrom table) or the player's `<Type>Can<Ailment>` flag
/// is present; each type is multiplied by `More(<Type><Ailment>Buildup)` (`:4844`). The crit leg
/// is accumulated separately from `Stored<Type>Crit{Min,Max}` (includes crit-leg-specific mods
/// and ×CritMultiplier) — replacing the old `hit × CritMultiplier` approximation.
///
/// Returns `(hit_avg, crit_avg)`: `hit = hitMin + (hitMax−hitMin)×roll` (crit is structured the same way).
/// `roll_pct = 50` is the interval midpoint; on stack overflow (StackPotential > 1), the roll
/// biases toward the high end.
pub fn stored_source_at_roll(
    ailment: AilmentType,
    ranges: &[StoredDamageRange],
    player: &ModDb,
    cfg: &CalcConfig,
    roll_pct: f64,
) -> (f64, f64) {
    let roll = (roll_pct / 100.0).clamp(0.0, 1.0);
    let (mut hit_min, mut hit_max) = (0.0, 0.0);
    let (mut crit_min, mut crit_max) = (0.0, 0.0);
    for range in stored_source_ranges(ailment, ranges, player, cfg) {
        hit_min += range.hit_min;
        hit_max += range.hit_max;
        crit_min += range.crit_min;
        crit_max += range.crit_max;
    }
    (
        hit_min + (hit_max - hit_min) * roll,
        crit_min + (crit_max - crit_min) * roll,
    )
}

/// The damage types that can apply `ailment`, each with its range scaled by
/// that type's buildup multiplier: what [`stored_source_at_roll`] adds up.
fn stored_source_ranges(
    ailment: AilmentType,
    ranges: &[StoredDamageRange],
    player: &ModDb,
    cfg: &CalcConfig,
) -> Vec<StoredDamageRange> {
    let ailment_name = ailment_mod_name(ailment);
    ranges
        .iter()
        .filter_map(|range| {
            let dt = range.damage_type;
            let prefix = type_prefix(dt);
            let applies = ailment_damage_type_applies(ailment, dt, player, cfg);
            applies.then(|| {
                // vendor `:4844`: `more = More(damageType .. ailment .. "Buildup")`.
                let buildup = format!("{prefix}{ailment_name}Buildup");
                let more = player.more_by_name(cfg, &[buildup.as_str()]);
                StoredDamageRange {
                    damage_type: dt,
                    hit_min: range.hit_min * more,
                    hit_max: range.hit_max * more,
                    crit_min: range.crit_min * more,
                    crit_max: range.crit_max * more,
                }
            })
        })
        .collect()
}

/// One damage type's share of the hit that applies an ailment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AilmentSourcePart {
    /// Non-critical source range, after this damage type's buildup multiplier.
    pub hit_min: f64,
    pub hit_max: f64,
    pub damage_type: DamageType,
    /// The non-critical and the critical hit of this type at the damage roll.
    pub hit: f64,
    pub crit: f64,
}

/// [`stored_source_at_roll`] per damage type: the parts add up to its result.
pub fn stored_source_parts_at_roll(
    ailment: AilmentType,
    ranges: &[StoredDamageRange],
    player: &ModDb,
    cfg: &CalcConfig,
    roll_pct: f64,
) -> Vec<AilmentSourcePart> {
    let roll = (roll_pct / 100.0).clamp(0.0, 1.0);
    stored_source_ranges(ailment, ranges, player, cfg)
        .iter()
        .map(|range| AilmentSourcePart {
            hit_min: range.hit_min,
            hit_max: range.hit_max,
            damage_type: range.damage_type,
            hit: range.hit_min + (range.hit_max - range.hit_min) * roll,
            crit: range.crit_min + (range.crit_max - range.crit_min) * roll,
        })
        .collect()
}

/// Merges the damaging-ailment DPS from the MH/OH dual pass (vendor's combineStat
/// `CHANCE_AILMENT`, CalcOffence.lua:2498-2533 + the call site at `:5738`).
///
/// `maxInstanceStacks = min(1, stacks / maxStacks)`: within the stack-fill fraction, use the max
/// instance; for the remaining fraction, use the min instance — `max×s + min×(1−s)`. `stacks` is
/// the active-stack estimate ([`estimate_active_stacks`]), `max_stacks` is the cap; when the
/// estimate is missing (stacks=0, no panel rate signal), s=1 is conservatively assumed (entirely
/// the max instance — matches vendor's stackName defaulting to 1/1 when there's no estimate).
pub fn merge_hand_ailment_dps(mh_dps: f64, oh_dps: f64, stacks: f64, max_stacks: f64) -> f64 {
    HandAilmentMerge::new(mh_dps, oh_dps, stacks, max_stacks).dps()
}

/// The terms of [`merge_hand_ailment_dps`]: the stronger and the weaker
/// hand's DPS and the share of active instances that use the stronger one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HandAilmentMerge {
    pub stronger: f64,
    pub weaker: f64,
    /// `min(1, stacks / max_stacks)` (fraction).
    pub stronger_share: f64,
    /// Normally the complement of stronger_share; independent uncapped
    /// weapon poisons contribute alongside the other hand instead.
    pub weaker_share: f64,
    /// The combined DoT ceiling for independent contributions.
    pub cap: Option<f64>,
}

impl HandAilmentMerge {
    pub fn new(mh_dps: f64, oh_dps: f64, stacks: f64, max_stacks: f64) -> Self {
        let stronger_share = if stacks > 0.0 && max_stacks > 0.0 {
            (stacks / max_stacks).min(1.0)
        } else {
            1.0
        };
        Self {
            stronger: mh_dps.max(oh_dps),
            weaker: mh_dps.min(oh_dps),
            stronger_share,
            weaker_share: 1.0 - stronger_share,
            cap: None,
        }
    }

    /// Each hand has already applied its own stack ceiling and application rate.
    pub fn independent(mh_dps: f64, oh_dps: f64, cap: f64) -> Self {
        Self {
            stronger: mh_dps.max(oh_dps),
            weaker: mh_dps.min(oh_dps),
            stronger_share: 1.0,
            weaker_share: 1.0,
            cap: Some(cap),
        }
    }

    pub fn dps(&self) -> f64 {
        let dps = self.stronger * self.stronger_share + self.weaker * self.weaker_share;
        round(self.cap.map_or(dps, |cap| dps.min(cap)))
    }

    pub(crate) fn formula(&self) -> super::StatFormula {
        use super::FormulaOp;
        let s = self.stronger_share;
        let mut b = super::formula::FormulaBuilder::default();
        b.set(FormulaOp::StrongerHand, self.stronger, self.stronger);
        if s != 1.0 {
            b.set(FormulaOp::StrongerShare, s * 100.0, self.stronger * s);
        }
        if self.weaker_share != 0.0 {
            b.set(
                FormulaOp::WeakerHand,
                self.weaker,
                self.stronger * s + self.weaker * self.weaker_share,
            );
        }
        if let Some(cap) = self.cap {
            b.at_most(FormulaOp::Cap, cap);
        }
        b.finish(self.dps())
    }
}

/// Orders two hands' per-pass ailment damages (`dps * duration`) to match
/// [`HandAilmentMerge`]'s stronger/weaker hand choice (higher DPS first,
/// tie-breaking by higher total damage).
pub fn ordered_hand_ailment_damages(a: &AilmentTerms, b: &AilmentTerms) -> (f64, f64) {
    let a_damage = a.dps * a.duration;
    let b_damage = b.dps * b.duration;
    if a.dps > b.dps || (a.dps == b.dps && a_damage >= b_damage) {
        (a_damage, b_damage)
    } else {
        (b_damage, a_damage)
    }
}

/// What the damaging ailment stage computed one ailment with: the terms of
/// every pass that applies it (the skill pass, or a weapon hand each) and,
/// when two passes do, how their DPS was merged.
#[derive(Debug, Clone, PartialEq)]
pub struct AilmentStageTerms {
    /// Includes hands that cannot apply the ailment when averaging chance.
    pub pass_count: usize,
    pub stacked_merge: Option<HandAilmentMerge>,
    pub passes: Vec<(crate::HandTag, AilmentTerms)>,
    /// Per pass, the source hit by damage type: the parts add up to that
    /// pass's `source_hit` and `source_crit`.
    pub sources: Vec<Vec<AilmentSourcePart>>,
    pub merge: Option<HandAilmentMerge>,
}

/// Whether `damage_type` contributes to `ailment`, honoring both cross-type
/// `<Type>Can<Ailment>` flags and `LightningCannotShock` ("Lightning damage
/// from Hits does not Contribute to Shock Chance").
fn ailment_damage_type_applies(
    ailment: AilmentType,
    damage_type: DamageType,
    player: &ModDb,
    cfg: &CalcConfig,
) -> bool {
    if ailment == AilmentType::Shock
        && damage_type == DamageType::Lightning
        && player.flag(cfg, "LightningCannotShock")
    {
        return false;
    }
    let ailment_name = ailment_mod_name(ailment);
    is_default_source(ailment, damage_type)
        || player.flag(
            cfg,
            &format!(
                "{prefix}Can{ailment_name}",
                prefix = type_prefix(damage_type)
            ),
        )
}

/// Whether this is an ailment's default source damage type (no `Can<Ailment>` flag needed).
fn is_default_source(ailment: AilmentType, damage_type: DamageType) -> bool {
    match ailment {
        AilmentType::Bleed | AilmentType::CorruptedBlood => damage_type == DamageType::Physical,
        AilmentType::Ignite => damage_type == DamageType::Fire,
        AilmentType::Poison => {
            damage_type == DamageType::Physical || damage_type == DamageType::Chaos
        }
        AilmentType::Shock => damage_type == DamageType::Lightning,
        AilmentType::Chill | AilmentType::Freeze => damage_type == DamageType::Cold,
        // Electrocute requires an explicit `<Type>CanElectrocute` enabling source.
        AilmentType::Electrocute => false,
    }
}

/// `AilmentType` → the stable name used in modifier/flag names (PoB2 convention).
fn ailment_mod_name(ailment: AilmentType) -> &'static str {
    match ailment {
        AilmentType::Bleed | AilmentType::CorruptedBlood => "Bleed",
        AilmentType::Ignite => "Ignite",
        AilmentType::Poison => "Poison",
        AilmentType::Shock => "Shock",
        AilmentType::Chill => "Chill",
        AilmentType::Freeze => "Freeze",
        AilmentType::Electrocute => "Electrocute",
    }
}

// Feature 3: DotDpsCap

/// Applies the global DoT DPS cap: `min(dps, cap)` (cap = `DotDpsCap`).
///
/// **05-07 hardening (PoB2-faithful)**: in PoB2, `DotDpsCap` is a hardcoded `Data.lua` constant
/// (`data.misc.DotDpsCap = 35791394`), with **no modDB / Override mechanism whatsoever** — every
/// `m_min(_, data.misc.DotDpsCap)` call site (CalcOffence/Calcs/BuildDisplayStats) reads the
/// constant directly. So the original modDB `DotDpsCap` Base read (a PoE1-style pseudo-override
/// that doesn't exist in PoE2) has been removed, and the constant value is always used (now
/// injected via the constant pack `dot_dps_cap`, with no modDB channel).
///
/// Source: PoB2 `CalcOffence.lua` l.5193
///   `local ailmentDPSCapped = m_min(ailmentDPSUncapped, data.misc.DotDpsCap)`
///   + `Data.lua` `DotDpsCap = 35791394` (grepping all of src finds no `Override(..,"DotDpsCap")`).
///
/// `cap` is injected by the caller from the constant pack (`cfg.constants.game().dot_dps_cap`,
/// fallback == the old const = 35791394, value unchanged).
pub fn apply_dot_dps_cap(dps: f64, cap: f64) -> f64 {
    round(dps.min(cap))
}

/// Applies effectMod + rateMod + DotDpsCap together to the final DPS (the full pipeline).
///
/// Calculation flow: `base_dps * effect_mod * rate_mod → clamp(DotDpsCap)`.
/// This is the pure-function version of PoB2's
/// `ailmentDPS = m_min(baseVal * effectMod * rateMod * activeAilments * effMult, DotDpsCap)`
/// minus the `activeAilments * effMult` portion.
///
/// The caller calls this function after applying stacking (× activeAilments) and effMult
/// (× enemy mitigation), or after effMult alone (either order gives the same final result, since
/// DotDpsCap is a global absolute ceiling).
pub fn dps_with_effect_rate_cap(base_dps: f64, effect_mod: f64, rate_mod: f64, cap: f64) -> f64 {
    let uncapped = round(base_dps * effect_mod * rate_mod);
    apply_dot_dps_cap(uncapped, cap)
}

/// Traced version of the full pipeline: effectMod + rateMod + DotDpsCap, written into the TraceGraph.
///
/// Returns `(final_dps, dps_node_id)`. If DPS is clamped by the cap, an extra Cap node is added.
pub fn dps_with_effect_rate_cap_traced(
    base_dps: f64,
    effect_mod: f64,
    rate_mod: f64,
    cap: f64,
    ailment_name: &str,
    trace: &mut TraceGraph,
) -> (f64, TraceNodeId) {
    let uncapped = round(base_dps * effect_mod * rate_mod);
    let capped = apply_dot_dps_cap(uncapped, cap);
    let label = format!("{ailment_name}DPSFull");
    let node = trace.add_node(&label, capped, TraceOperation::Aggregate);

    if (effect_mod - 1.0).abs() > f64::EPSILON {
        let eff_n = trace.add_node(
            format!("{ailment_name}EffectMod"),
            effect_mod,
            TraceOperation::Multiply,
        );
        trace.add_edge(eff_n, node);
    }
    if rate_mod > 0.0 && (rate_mod - 1.0).abs() > f64::EPSILON {
        let rate_n = trace.add_node(
            format!("{ailment_name}RateMod"),
            rate_mod,
            TraceOperation::Multiply,
        );
        trace.add_edge(rate_n, node);
    }
    if capped < uncapped {
        let cap_n = trace.add_node("DotDpsCap", cap, TraceOperation::Mitigate);
        trace.add_edge(cap_n, node);
    }

    (capped, node)
}

/// The inc/more ModName set for an ailment's magnitude scaling (matches `scale_magnitude` in the
/// `*_instance` functions).
///
/// PoE2: the only scaling lever for damaging-ailment magnitude is `AilmentMagnitude` (PoB2's
/// ailmentPercentBase factor, CalcOffence.lua L5145-5146). PoE1's `BleedDamage`/`DamageOverTime`
/// etc. don't exist in PoE2; the attribution name set must match the actual scaling source, or
/// trace will show mods that no longer take effect.
pub(super) fn magnitude_mod_names(_ailment: AilmentType) -> [&'static str; 1] {
    ["AilmentMagnitude"]
}
