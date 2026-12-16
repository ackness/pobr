//! Multiplier groups and the DPS end factors: the Double/Triple Damage
//! multiplier + the allMult placeholder struct + the two DPS end factors.
//!
//! **Modules first, wiring last**: this file only provides self-contained
//! calculation units with a frozen signature; consumption by `offence.rs` /
//! `crit_pass` happens via T2 wiring (contract 2, §3.3).

use pobr_data::prelude::*;

use crate::{CalcConfig, ModDb};

/// Double/Triple Damage multiplier resolution result (PoB2 `CalcOffence.lua:3840-3861`).
///
/// - [`double_chance`](Self::double_chance) / [`triple_chance`](Self::triple_chance):
///   **percentages 0..=100** (aligned with vendor `output.DoubleDamageChance` / `TripleDamageChance`).
///   `double_chance` already has the Triple deduction applied
///   (`DD = max(DD − TD×DD/100, 0)`, `:3858`).
/// - [`effect`](Self::effect): `ScaledDamageEffect = 1 × (1 + DD/100 + 2×TD/100)` (`:3861`).
///   Vendor initializes `ScaledDamageEffect = 1` and **only** DD/TD multiply into it (`:3840`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScaledDamage {
    /// `1 + DoubleDamageEffect + TripleDamageEffect`, multiplied into allMult.
    pub effect: f64,
    /// Final Double Damage chance (percentage, Triple already deducted).
    pub double_chance: f64,
    /// Final Triple Damage chance (percentage).
    pub triple_chance: f64,
}

/// Double/Triple Damage multiplier.
///
/// `crit_chance` is a **fraction 0..=1** (i.e. [`crate::calc::resolve_crit`]'s
/// `chance`; equivalent to vendor `output.CritChance / 100` — the
/// `OnCrit × CritChance / 100` folding at `:3844/:3849`).
///
/// Line-by-line mirror of PoB2 `CalcOffence.lua:3842-3861`:
///
/// - `TripleDamageChanceOnCrit = min(Sum(BASE), 100)`; `TripleDamageChance =
///   min(Sum(BASE) + enemy.SelfTripleDamageChance(effective mode only) + OnCrit×crit, 100)`.
/// - Double mirrors the same structure (`:3848-3849`).
/// - Intimidating Cry (`:4052-4055`): only when an active cry publishes an
///   `IntimidatingUpTimeRatio` (including zero), DD=100 under WarcryMaxHit;
///   otherwise its uptime is added and capped before Triple's deduction.
/// - Triple deducts from Double (`:3855-3859`): `DD = max(DD − TD×DD/100, 0)`.
/// - `ScaledDamageEffect = 1 × (1 + DD/100 + 2×TD/100)` (`:3860-3861`).
///
/// Note: vendor `:3845` (the Triple line) reads `Sum(...) or 0 + (...)`; due
/// to Lua operator precedence (`+` binds tighter than `or`) this actually
/// only evaluates to `Sum(...)`, dropping the enemy/OnCrit terms — which is
/// structurally inconsistent with the neighboring Double line (`:3849`, no
/// `or`), so this is judged a vendor typo; this implementation follows the
/// apparent **intended semantics** (mirroring Double).
///
pub fn scaled_damage_effect(
    db: &ModDb,
    enemy_db: &ModDb,
    cfg: &CalcConfig,
    crit_chance: f64,
) -> ScaledDamage {
    scaled_damage_effect_for_target(db, cfg.mode_effective.then_some(enemy_db), cfg, crit_chance)
}

/// `None` is a genuinely target-free query: no empty enemy database is manufactured.
pub(crate) fn scaled_damage_effect_for_target(
    db: &ModDb,
    enemy: Option<&ModDb>,
    cfg: &CalcConfig,
    crit_chance: f64,
) -> ScaledDamage {
    let triple_on_crit = db
        .sum_by_name(ModType::Base, cfg, &["TripleDamageChanceOnCrit"])
        .min(100.0);
    let enemy_self_triple = enemy.map_or_default(|enemy| {
        #[cfg(test)]
        super::hit_read_probe::dependency("enemy scaled damage");
        enemy.sum_by_name(ModType::Base, cfg, &["SelfTripleDamageChance"])
    });
    let triple_chance = (db.sum_by_name(ModType::Base, cfg, &["TripleDamageChance"])
        + enemy_self_triple
        + triple_on_crit * crit_chance)
        .min(100.0);

    let double_on_crit = db
        .sum_by_name(ModType::Base, cfg, &["DoubleDamageChanceOnCrit"])
        .min(100.0);
    let enemy_self_double = enemy.map_or_default(|enemy| {
        #[cfg(test)]
        super::hit_read_probe::dependency("enemy scaled damage");
        enemy.sum_by_name(ModType::Base, cfg, &["SelfDoubleDamageChance"])
    });
    let mut double_chance = (db.sum_by_name(ModType::Base, cfg, &["DoubleDamageChance"])
        + enemy_self_double
        + double_on_crit * crit_chance)
        .min(100.0);
    // The ratio is an injected BASE mod rather than a defaulted output: its
    // presence (not its nonzero value) is the vendor globalOutput gate.
    if db
        .named("IntimidatingUpTimeRatio")
        .any(|m| m.mod_type == ModType::Base && m.matches(cfg))
    {
        if db.flag(cfg, "Condition:WarcryMaxHit") || cfg.condition("WarcryMaxHit") {
            double_chance = 100.0;
        } else {
            double_chance = (double_chance
                + db.sum_by_name(ModType::Base, cfg, &["IntimidatingUpTimeRatio"]))
            .min(100.0);
        }
    }

    // Triple deducts from Double: when both roll, Triple takes precedence, so the overlapping probability is subtracted (:3855-3859).
    if triple_chance > 0.0 {
        double_chance = (double_chance - triple_chance * double_chance / 100.0).max(0.0);
    }

    ScaledDamage {
        effect: 1.0 + double_chance / 100.0 + 2.0 * triple_chance / 100.0,
        double_chance,
        triple_chance,
    }
}

/// Placeholder struct for allMult's remaining five factors (PoB2 `CalcOffence.lua:4023-4025`).
///
/// `allMult = ScaledDamageEffect × FistOfWarDamageEffect × AncestralCallDamageEffect ×
/// AncestralEmpowermentDamageEffect × AncestralEmpowermentCombinedDamageEffect ×
/// OffensiveWarcryEffect (swaps to the Max variant under WarcryMaxHit)`.
///
/// Only ScaledDamageEffect is implemented; warcry / ancestral are separate
/// mechanics, so this struct defaults every factor to 1.0 as a placeholder,
/// keeping the interface stable to avoid rework later.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AllMultExtras {
    pub fist_of_war: f64,
    pub ancestral_call: f64,
    pub ancestral_empowerment: f64,
    pub ancestral_empowerment_combined: f64,
    /// `OffensiveWarcryEffect`, or (under `Condition:WarcryMaxHit`)
    /// `MaxOffensiveWarcryEffect`, to be selected and supplied by a future warcry implementation.
    pub offensive_warcry: f64,
}

impl Default for AllMultExtras {
    fn default() -> Self {
        Self {
            fist_of_war: 1.0,
            ancestral_call: 1.0,
            ancestral_empowerment: 1.0,
            ancestral_empowerment_combined: 1.0,
            offensive_warcry: 1.0,
        }
    }
}

impl AllMultExtras {
    /// Product of the five factors.
    pub fn product(&self) -> f64 {
        self.fist_of_war
            * self.ancestral_call
            * self.ancestral_empowerment
            * self.ancestral_empowerment_combined
            * self.offensive_warcry
    }
}

/// Full allMult (`ScaledDamageEffect × the five factors`, PoB2 `CalcOffence.lua:4023-4025`).
/// Degenerates to `scaled.effect` when extras defaults to all 1.0.
pub fn all_mult(scaled: &ScaledDamage, extras: &AllMultExtras) -> f64 {
    scaled.effect * extras.product()
}

/// The two DPS end factors (PoB2 `CalcOffence.lua:3128-3130` / `:3863` / `:4407`).
///
/// `TotalDPS = AverageDamage × (HitSpeed or Speed) × dps_multiplier × quantity_multiplier`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct DpsEndFactors {
    pub skill: f64,
    pub increased: f64,
    pub more: f64,
    pub grenade: f64,
    pub barrage: f64,
    pub aftershocks: super::aftershock::Aftershocks,
    /// Expected-hit multiplier from `ExtraSpellRepeatChance` and
    /// `CascadableSpellEchoChance` (`1 + (repeat + echo) / 100`).
    pub spell_repeat_echo: f64,
    /// Repeated hits for on-hit effects, before Aftershock-only damage scaling.
    pub hit_rate_multiplier: f64,
    /// `skillData.dpsMultiplier × calcLib.mod(skillModList, cfg, "DPS")` (`:3863`),
    /// folded with grenade, barrage, spell repeat/echo, and aftershock factors.
    pub dps_multiplier: f64,
    /// `max(Sum(BASE, cfg, "QuantityMultiplier"), 1)` (`:3128`, floors at 1.0).
    pub quantity_multiplier: f64,
}

/// Resolves the two DPS end factors.
///
/// - `skill_dps_multiplier`: the `dpsMultiplier` carried by skill data
///   (catalog `SkillStatSetDef/SkillLevelDef.dps_multiplier`, passed through
///   from the T4 data layer; defaults to 1.0 when absent — vendor
///   `skillData.dpsMultiplier or 1`).
/// - The `"DPS"` ModName's inc/more are consumed here (`calcLib.mod` =
///   `(1 + Sum(INC)/100) × More`, CalcTools.lua:16-18).
/// - `QuantityMultiplier` is aggregated via ModDb BASE and floored at 1.0
///   (vendor only writes `output.QuantityMultiplier` when >1, which is
///   numerically equivalent to a floor).
pub fn dps_end_factors(
    db: &ModDb,
    cfg: &CalcConfig,
    skill_dps_multiplier: Option<f64>,
) -> DpsEndFactors {
    let dps_names = ["DPS"];
    //  Grenade second detonation (vendor CalcOffence.lua:1124-1127):
    // `DPS MORE min(Sum(BASE,"GrenadeActivateTwice"),100)`. Vendor gates this
    // folding on skillTypes[Grenade]; PoBR doesn't add that gate here —
    // this ModName is only produced by SupportPayload's statmap stat
    // (SkillStatMap.lua:2795-2797), and Payload's
    // require_skill_types = Grenade (sup_dex.lua:3561) already confines its
    // source to grenade skills in the support adaptation decision, so
    // non-grenade skills' db always has this name absent (=0).
    let activate_twice = db
        .sum_by_name(ModType::Base, cfg, &["GrenadeActivateTwice"])
        .min(100.0);
    // Barrage repeats (vendor CalcOffence.lua:962-976): when a Barrageable
    // skill is granted SequentialProjectiles + BarrageRepeats by the Barrage
    // buff, it writes `DPS MORE (1 + Σ BarrageRepeats) × mod(BarrageRepeatDamage)`.
    // Vendor treats this value **as-is** as a MORE percentage (repeats=1 →
    // MORE 2 → ×1.02, confirmed by oracle on spirit-walker-twister
    // DpsMultiplier=1.02) — faithfully reproduced, not converted to a multiplier.
    // ponytail: the else branch of that same vendor block (crossbow barrage's
    // additionalProjectiles → attack speed penalty ReplaceMod) has no fixture
    // coverage and is not implemented for now.
    let barrage_repeats_more = {
        let repeats = barrage_repeats(db, cfg);
        if repeats > 0.0 {
            let repeat_damage_names = ["BarrageRepeatDamage"];
            let repeat_damage = (1.0
                + db.sum_by_name(ModType::Inc, cfg, &repeat_damage_names) / 100.0)
                * db.more_by_name(cfg, &repeat_damage_names);
            let dps_multi = (1.0 + repeats) * repeat_damage;
            // Vendor's MoreInternal rounds each named bucket's percentage
            // (ModList.lua:143 `result * round(modResult, 2)`): the Barrage
            // Repeats DPS MORE bucket is folded and then rounded to 0.01
            // (1.65 → ×1.0165 → ×1.02, confirmed by oracle on spirit-walker
            // DpsMultiplier=1.02).
            // ponytail: rounds this separately from db.more("DPS")'s bucket —
            // vendor merges both into the same "DPS" named bucket, multiplies,
            // then rounds; no corpus case has them coexist, merge the buckets
            // if one shows up.
            ((1.0 + dps_multi / 100.0) * 100.0).round() / 100.0
        } else {
            1.0
        }
    };
    let skill = skill_dps_multiplier.unwrap_or(1.0);
    let increased = db.sum_by_name(ModType::Inc, cfg, &dps_names);
    let more = db.more_by_name(cfg, &dps_names);
    let grenade = 1.0 + activate_twice / 100.0;
    let (repeat_chance, echo_chance) = spell_repeat_echo_chances(db, cfg);
    // Additive expected extra hits: PoE2 glossary ("Cascadable") states that a
    // Cascadable Spell that Repeats will not Cascade or Echo while Repeating,
    // so an extra Repeat does not generate an extra Echo. Repeat's 5% cast-time
    // slowdown per repeat is not published in GameConstants.json and is not
    // modelled here.
    let spell_repeat_echo = 1.0 + (repeat_chance + echo_chance) / 100.0;
    let factor = skill
        * (1.0 + increased / 100.0)
        * more
        * grenade
        * barrage_repeats_more
        * spell_repeat_echo;
    let aftershocks = super::aftershock::resolve(db, cfg);
    let dps_multiplier = factor * aftershocks.damage_factor();
    let quantity_multiplier = db
        .sum_by_name(ModType::Base, cfg, &["QuantityMultiplier"])
        .max(1.0);
    DpsEndFactors {
        skill,
        increased,
        more,
        grenade,
        barrage: barrage_repeats_more,
        aftershocks,
        spell_repeat_echo,
        hit_rate_multiplier: factor * (aftershocks.impact + aftershocks.hits),
        dps_multiplier,
        quantity_multiplier,
    }
}

/// Effective `(ExtraSpellRepeatChance, CascadableSpellEchoChance)` percentages
/// in `0..=100` for the active skill.
///
/// Game sources:
/// - `ascendancy_spell_deja_vu_spell_%_chance_to_reoccur_an_additional_time`
///   (PassiveSkills `10987` *Now and Again*, `AssassinCoinNowandAgainRepeat1`).
/// - `ascendancy_spell_deja_vu_skill_echo_chance_%`
///   (PassiveSkills `10987` *Now and Again*, `AssassinCoinNowandAgainEcho1`).
///
/// PoE2 glossary ("Repeat"): Triggered skills, Instant skills, and Channelling
/// skills cannot Repeat; `CannotRepeat` also suppresses Repeats.
/// PoE2 glossary ("Cascadable"): Non-Channelling area/targeted Spells can Echo
/// after `SpellEchoCascadeDelayMs` (500 ms, no extra player cast time).
pub(super) fn spell_repeat_echo_chances(db: &ModDb, cfg: &CalcConfig) -> (f64, f64) {
    let is_channel = cfg.skill_types_intersect(SkillTypes::CHANNEL);
    let is_instant = cfg
        .skill_type_table
        .from_name("Instant")
        .is_some_and(|instant| cfg.skill_types_intersect(instant));
    let is_inbuilt_trigger = cfg
        .skill_type_table
        .from_name("InbuiltTrigger")
        .is_some_and(|kind| cfg.skill_types_intersect(kind));
    let can_repeat = !db.flag(cfg, "CannotRepeat")
        && !is_channel
        && !is_instant
        && !cfg.skill_types_intersect(SkillTypes::TRIGGERED)
        && !is_inbuilt_trigger
        && !db.flag(cfg, "SkillIsTriggered");
    let repeat = if can_repeat {
        db.sum_by_name(ModType::Base, cfg, &["ExtraSpellRepeatChance"])
            .clamp(0.0, 100.0)
    } else {
        0.0
    };
    let echo = if !is_channel {
        db.sum_by_name(ModType::Base, cfg, &["CascadableSpellEchoChance"])
            .clamp(0.0, 100.0)
    } else {
        0.0
    };
    (repeat, echo)
}

/// Repeats granted to the selected skill by the active Barrage buff.
pub(super) fn barrage_repeats(db: &ModDb, cfg: &CalcConfig) -> f64 {
    if cfg.skill_types_intersect(SkillTypes::BARRAGEABLE)
        && db.flag(cfg, "SequentialProjectiles")
        && !db.flag(cfg, "OneShotProj")
        && !db.flag(cfg, "NoAdditionalProjectiles")
        && !db.flag(cfg, "TriggeredBySnipe")
    {
        db.sum_by_name(ModType::Base, cfg, &["BarrageRepeats"])
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Modifier;
    use pobr_data::catalog::skill_types::ActiveSkillTypeDef;
    use pobr_data::skill::SkillTypeTable;

    #[test]
    fn spell_repeat_excludes_skill_is_triggered_and_inbuilt_trigger() {
        let mut db = ModDb::new();
        db.add_list([
            Modifier::number("ExtraSpellRepeatChance", ModType::Base, 40.0),
            Modifier::number("CascadableSpellEchoChance", ModType::Base, 25.0),
        ]);
        let rows: Vec<_> = ["Channel", "Triggered", "InbuiltTrigger", "Instant"]
            .into_iter()
            .enumerate()
            .map(|(i, id)| ActiveSkillTypeDef {
                id: id.into(),
                index: i as u32 + 1,
            })
            .collect();
        let table = SkillTypeTable::new(&rows).unwrap();
        let inbuilt = table.from_name("InbuiltTrigger").unwrap();
        let instant = table.from_name("Instant").unwrap();

        let mut base_cfg = CalcConfig::spell();
        base_cfg.skill_type_table = table;

        // Normal self-cast spell gets both repeat and echo.
        assert_eq!(spell_repeat_echo_chances(&db, &base_cfg), (40.0, 25.0));

        // InbuiltTrigger suppresses repeat while keeping echo.
        let mut inbuilt_cfg = base_cfg.clone();
        inbuilt_cfg.skill_types |= inbuilt;
        assert_eq!(spell_repeat_echo_chances(&db, &inbuilt_cfg), (0.0, 25.0));

        // SkillTypes::TRIGGERED suppresses repeat.
        let mut triggered_cfg = base_cfg.clone();
        triggered_cfg.skill_types |= SkillTypes::TRIGGERED;
        assert_eq!(spell_repeat_echo_chances(&db, &triggered_cfg), (0.0, 25.0));

        // Instant suppresses repeat.
        let mut instant_cfg = base_cfg.clone();
        instant_cfg.skill_types |= instant;
        assert_eq!(spell_repeat_echo_chances(&db, &instant_cfg), (0.0, 25.0));

        // Channel suppresses both repeat and echo.
        let mut channel_cfg = base_cfg.clone();
        channel_cfg.skill_types |= SkillTypes::CHANNEL;
        assert_eq!(spell_repeat_echo_chances(&db, &channel_cfg), (0.0, 0.0));

        // ModDb `SkillIsTriggered` flag suppresses repeat while keeping echo.
        let mut flagged_db = db.clone();
        flagged_db.add_mod(Modifier::flag("SkillIsTriggered"));
        assert_eq!(
            spell_repeat_echo_chances(&flagged_db, &base_cfg),
            (0.0, 25.0)
        );

        // `CannotRepeat` suppresses repeat.
        let mut cannot_db = db;
        cannot_db.add_mod(Modifier::flag("CannotRepeat"));
        assert_eq!(
            spell_repeat_echo_chances(&cannot_db, &base_cfg),
            (0.0, 25.0)
        );
    }
}
