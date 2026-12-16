//! The defence panel family: Block / Spirit / Ward / Deflection's
//! "base data → aggregation → OutputTable" pure-function calculations.
//!
//! Kept in a separate file from `defence.rs` (Track D: avoids fighting Track
//! C/E for function-level real estate in defence.rs). Each function only
//! reads `ModDb`/`CalcConfig` and never writes `Env`; writes to `Env` are
//! centralized in [`fill_defence_panels`] (a single call from perform).
//!
//! Vendor reference: `vendor/PathOfBuilding-PoE2/src/Modules/CalcDefence.lua`
//! - Block: :961-1058 (the BlockChanceMax system, four variants, lucky/unlucky powers)
//! - Ward: :1144-1273 (per-slot aggregation + EnergyShieldToWard)
//! - Deflection: :48-54 (the `deflectChance` formula) + :1516-1522 (rating
//!   composition, vendor line numbers from 0.22.0; re-verified against 0.5.4b with no formula change)
//! - Spirit: :73-126 (the unified Life/Mana/Spirit pool formula)

use crate::{CalcConfig, ModDb};
use pobr_data::prelude::*;

use super::env::Env;
use super::formula::{FormulaBuilder, FormulaOp, StatFormula};
use super::round;

/// Equivalent to `calcLib.mod`: `(1 + Σinc/100) × Πmore` (vendor CalcTools.lua).
fn scaling_mod(db: &ModDb, cfg: &CalcConfig, names: &[&str]) -> f64 {
    (1.0 + db.sum_by_name(ModType::Inc, cfg, names) / 100.0) * db.more_by_name(cfg, names)
}

// Block (CalcDefence.lua:961-1058)

/// Block panel calculation result (attack/projectile/spell/spell-projectile
/// variants, plus ceilings, effective values, and damage taken).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct BlockResult {
    /// Attack block chance (%; after cap).
    pub block_chance: f64,
    /// Attack block chance ceiling (%).
    pub block_chance_max: f64,
    /// Projectile attack block chance (%).
    pub projectile_block_chance: f64,
    /// Spell block chance (%).
    pub spell_block_chance: f64,
    /// Spell block chance ceiling (%).
    pub spell_block_chance_max: f64,
    /// Spell projectile block chance (%).
    pub spell_projectile_block_chance: f64,
    /// Effective attack block chance (%; after the lucky/unlucky power).
    pub effective_block_chance: f64,
    /// Effective spell block chance (%).
    pub effective_spell_block_chance: f64,
    /// Effective projectile attack block chance (%). The EHP average block
    /// chance is the mean of all four variants (vendor :1067).
    pub effective_projectile_block_chance: f64,
    /// Effective spell projectile block chance (%).
    pub effective_spell_projectile_block_chance: f64,
    /// Block damage-taken share (%; the fraction of damage still taken from
    /// a blocked hit = Σ BASE BlockEffect, vendor `DamageTakenOnBlock`; 0 = fully blocked).
    pub block_effect_taken_pct: f64,
}

/// The lucky/unlucky power transform (CalcDefence.lua:1038-1052): lucky
/// (best of two rolls) → `(1 − (1−p)²)`; unlucky (worst of two rolls) → `p²`.
fn luck_transform(chance_pct: f64, lucky: bool, unlucky: bool) -> f64 {
    // vendor `luck = luck × (lucky and 2 or 1) / (unlucky and 2 or 1)` -- cancels out when both hold.
    if lucky && !unlucky {
        (1.0 - (1.0 - chance_pct / 100.0).powi(2)) * 100.0
    } else if unlucky && !lucky {
        chance_pct / 100.0 * chance_pct
    } else {
        chance_pct
    }
}

/// Block panel calculation (mirrors CalcDefence.lua:961-1058 section by section).
///
/// Input convention: the shield's base block chance has already been
/// injected by the build layer as `ShieldBlockChance` BASE (vendor :975-979
/// reads Weapon 2/3's `armourData.BlockChance`; PoBR's `calc_orchestrator`
/// injects it from the Weapon2 slot's base catalog value). Local block mods
/// on the shield item are left in the global bucket, which is mathematically
/// equivalent (`(base+ΣBASE)×mod` doesn't care which additive/multiplicative
/// term an item's mod belongs to, differing from vendor only by the
/// item-level `floor`, at the ≤1% level) — not worth splitting out per-item.
///
/// Formulas (vendor line numbers):
/// - Ceiling (:961-965): `BlockChanceMax = Override ‖ (ΣBASE BaseBlockChanceMax +
///   ΣBASE BlockChanceMax)`, min with `BlockChanceCap`(90); the character's
///   inherent `BaseBlockChanceMax` of 50 comes from
///   `cfg.constants.game().base_block_chance_max` (injected by vendor
///   CalcSetup.lua:28, sourced from Misc.lua:147).
/// - Attack (:1033-1036): `round((ShieldBlockChance + ΣBASE BlockChance) ×
///   calcLib.mod(BlockChance))`, then min with the ceiling.
/// - Projectile (:994): `block + ΣBASE ProjectileBlockChance × mod(BlockChance)`, then capped.
/// - Spell ceiling (:995-998): the `SpellBlockChanceMaxIsBlockChanceMax` flag
///   → same as the attack ceiling; otherwise `Override ‖ (ΣBASE
///   BaseSpellBlockChanceMax + ΣBASE SpellBlockChanceMax)`, capped.
/// - Spell: 1.0 generic block applies to blockable hits. A separate
///   spell base still uses its own modifiers. The explicit equality flag
///   mirrors both attack variants. Legacy bases use `ΣBASE SpellBlockChance ×
///   mod(SpellBlockChance)`, capped; spell projectile =
///   `max(spell + ΣBASE ProjectileSpellBlockChance × mod, projectile, 0)`.
/// - `CannotBlockAttacks`/`CannotBlockSpells` (:1026-1033) → zeroes the corresponding variants.
/// - Effective (:1034-1052): the lucky/unlucky flag power transform (enemy
///   `reduceEnemyBlock` is always 0 and omitted -- the enemy ModDb has no source for it).
/// - Damage taken (:1054-1058): `DamageTakenOnBlock = ΣBASE BlockEffect`
///   (vendor's `BlockEffect = 100 − Σ` gives the blocked-off share; this struct gives the taken share directly).
pub fn calc_block(db: &ModDb, cfg: &CalcConfig) -> BlockResult {
    let cap = cfg.constants.game().block_chance_cap;
    let inherent_max = cfg.constants.game().base_block_chance_max;

    // :961-965 attack block chance ceiling.
    let block_max = db
        .override_(cfg, "BlockChanceMax")
        .unwrap_or_else(|| {
            inherent_max
                + db.sum_by_name(ModType::Base, cfg, &["BaseBlockChanceMax"])
                + db.sum_by_name(ModType::Base, cfg, &["BlockChanceMax"])
        })
        .min(cap)
        .max(0.0);

    // :975-980 shield base (injected by the build layer; dual-shield = sum of both slots, matching vendor's addition).
    // Renly's Training: "Gain 35% Base Chance to Block from Equipped Shield
    // instead of the Shield's value" (while using a shield).
    let shield_base = db
        .override_(cfg, "ReplaceShieldBlock")
        .unwrap_or_else(|| db.sum_by_name(ModType::Base, cfg, &["ShieldBlockChance"]));

    // :1033-1036 attack block chance, rounded to a whole percent before the cap.
    let block_names = ["BlockChance"];
    let total_block = super::vendor_round(
        (shield_base + db.sum_by_name(ModType::Base, cfg, &block_names))
            * scaling_mod(db, cfg, &block_names),
    );
    let mut block = total_block.clamp(0.0, block_max);

    // :994 projectile attack block chance (the incremental BASE also picks up the BlockChance factor).
    let mut projectile = (block
        + db.sum_by_name(ModType::Base, cfg, &["ProjectileBlockChance"])
            * scaling_mod(db, cfg, &block_names))
    .clamp(0.0, block_max);

    // Generic Block in 1.0 covers strikes and projectiles regardless of
    // the hit's source. Keep a distinct spell base when explicitly given.
    let shared = cfg.constants.poe_1_0_enemy_rules
        && !db
            .named("SpellBlockChance")
            .any(|m| m.mod_type == ModType::Base && m.matches(cfg));
    let spell_max = if db.flag(cfg, "SpellBlockChanceMaxIsBlockChanceMax") {
        block_max
    } else {
        db.override_(cfg, "SpellBlockChanceMax")
            .unwrap_or_else(|| {
                (if shared { block_max } else { inherent_max })
                    + db.sum_by_name(ModType::Base, cfg, &["BaseSpellBlockChanceMax"])
                    + db.sum_by_name(ModType::Base, cfg, &["SpellBlockChanceMax"])
            })
            .min(cap)
            .max(0.0)
    };

    // :1003-1014 spell / spell projectile block chance.
    let spell_names = ["SpellBlockChance"];
    let (mut spell, mut spell_projectile) = if db.flag(cfg, "SpellBlockChanceIsBlockChance") {
        (block, projectile)
    } else {
        let base = if shared {
            block
        } else {
            db.sum_by_name(ModType::Base, cfg, &spell_names)
        };
        let spell = (base * scaling_mod(db, cfg, &spell_names)).clamp(0.0, spell_max);
        let spell_proj = (spell
            + db.sum_by_name(ModType::Base, cfg, &["ProjectileSpellBlockChance"])
                * scaling_mod(db, cfg, &spell_names))
        .min(spell_max)
        .max(if shared {
            projectile.min(spell_max)
        } else {
            projectile
        })
        .max(0.0);
        (spell, spell_proj)
    };

    // :1026-1033 cannot-block flags.
    if db.flag(cfg, "CannotBlockAttacks") {
        block = 0.0;
        projectile = 0.0;
    }
    if db.flag(cfg, "CannotBlockSpells") {
        spell = 0.0;
        spell_projectile = 0.0;
    }

    // :1034-1052 effective values (the lucky/unlucky power).
    let effective = |v: f64, lucky_flag: &str, unlucky_flag: &str| -> f64 {
        let lucky = db.flag(cfg, lucky_flag);
        let unlucky = db.flag(cfg, unlucky_flag);
        round(luck_transform(v, lucky, unlucky))
    };

    BlockResult {
        block_chance: round(block),
        block_chance_max: round(block_max),
        projectile_block_chance: round(projectile),
        spell_block_chance: round(spell),
        spell_block_chance_max: round(spell_max),
        spell_projectile_block_chance: round(spell_projectile),
        effective_block_chance: effective(block, "BlockChanceIsLucky", "BlockChanceIsUnlucky"),
        effective_spell_block_chance: effective(
            spell,
            "SpellBlockChanceIsLucky",
            "SpellBlockChanceIsUnlucky",
        ),
        effective_projectile_block_chance: effective(
            projectile,
            "ProjectileBlockChanceIsLucky",
            "ProjectileBlockChanceIsUnlucky",
        ),
        effective_spell_projectile_block_chance: effective(
            spell_projectile,
            "SpellProjectileBlockChanceIsLucky",
            "SpellProjectileBlockChanceIsUnlucky",
        ),
        // :1054-1058 damage-taken share (clamped to [0,100]; overshoot mitigation never goes negative).
        block_effect_taken_pct: db
            .sum_by_name(ModType::Base, cfg, &["BlockEffect"])
            .clamp(0.0, 100.0),
    }
}

// Ward pool (CalcDefence.lua:1144-1273)

/// Ward pool aggregation (CalcDefence.lua:1158-1186's per-slot sum + :1275-1296's global BASE).
///
/// `Ward = ΣBASE Ward × calcLib.mod(Ward, Defences)`; under the
/// `EnergyShieldToWard` keystone (passed in from the C-1 snapshot), the inc
/// name set adds `EnergyShield` (ES's inc is lent to Ward, :1162-1163's
/// `Sum("INC", slotCfg, "Ward", "Defences", "EnergyShield")`).
///
/// Item-level base values (rolled `Ward:` lines / catalog base ward) are
/// injected by the build layer as `Ward` BASE (with a SlotName tag), sharing
/// the same bucket as global `+N to Ward` mods -- "multiply each item by the
/// global factor then sum" and "sum then multiply by the global factor" are
/// equivalent (same equivalence argument as defence_base_modifiers; the gap
/// for slot-scoped inc mods and `DoubleBodyArmourDefence`'s item-level
/// doubling follows the same path as armour, to be filled in later).
/// Vendor rounding: no explicit round after the per-slot sum, so this follows suit down to 1e-9.
pub fn calc_ward(db: &ModDb, cfg: &CalcConfig, es_to_ward: bool) -> f64 {
    if let Some(override_value) = db.override_(cfg, "Ward") {
        return round(override_value).max(0.0);
    }
    let base = db.sum_by_name(ModType::Base, cfg, &["Ward"]);
    if base <= 0.0 {
        return 0.0;
    }
    let inc_names: &[&str] = if es_to_ward {
        &["Ward", "Defences", "EnergyShield"]
    } else {
        &["Ward", "Defences"]
    };
    let more_names = ["Ward", "Defences"];
    let inc = db.sum_by_name(ModType::Inc, cfg, inc_names);
    let more = db.more_by_name(cfg, &more_names);
    round(base * (1.0 + inc / 100.0) * more)
}

// Deflection (CalcDefence.lua:48-54 / :1516-1522)

/// Deflection panel result.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct DeflectionResult {
    /// Deflection rating.
    pub rating: f64,
    /// Deflection chance (%; after the DeflectIsLucky power).
    pub chance: f64,
    /// Deflection mitigation magnitude (%; base 40 + ΣBASE DeflectEffect,
    /// clamped to [0,100]; folded into the mitigation layer by Track F).
    pub effect_pct: f64,
}

/// Equivalent to `calcs.deflectChance` (CalcDefence.lua:48-54):
/// `chanceToNotDeflect = acc/(acc + deflection×0.12) × 150 − 50`,
/// `chance = clamp(100 − round(notDeflect), 0, DeflectionChanceCap)`;
/// `deflection < 1` → 0.
pub fn deflect_chance_pct(deflection: f64, accuracy: f64, cap: f64) -> f64 {
    if deflection < 1.0 {
        return 0.0;
    }
    let chance_to_not_deflect = accuracy / (accuracy + deflection * 0.12) * 150.0 - 50.0;
    (100.0 - chance_to_not_deflect.round()).clamp(0.0, cap)
}

/// Deflection composition (CalcDefence.lua:1516-1522).
///
/// `DeflectionRating = ΣBASE DeflectionRating + (Evasion × ΣBASE
/// EvasionGainAsDeflection/100 + Armour × ΣBASE ArmourGainAsDeflection/100)
/// × calcLib.mod(DeflectionRating)` -- vendor's parenthesization means the
/// inc/more factor **only applies to the GainAs-derived portion** (per the
/// source at :1490). `DeflectChance = deflectChance(rating, enemyAccuracy)`;
/// `DeflectIsLucky` → `(1−(1−p)²)` (:1518-1521); `DeflectEffect = clamp(base
/// 40 + ΣBASE, 0, 100)` (:1522, constant `cfg.constants.game().deflect_effect`).
pub fn deflection_rating_terms(
    db: &ModDb,
    cfg: &CalcConfig,
    armour: f64,
    evasion: f64,
) -> (f64, f64, f64, f64) {
    let rating_names = ["DeflectionRating"];
    let gain_from_evasion =
        evasion * db.sum_by_name(ModType::Base, cfg, &["EvasionGainAsDeflection"]) / 100.0;
    let gain_from_armour =
        armour * db.sum_by_name(ModType::Base, cfg, &["ArmourGainAsDeflection"]) / 100.0;
    (
        db.sum_by_name(ModType::Base, cfg, &rating_names),
        gain_from_evasion,
        gain_from_armour,
        scaling_mod(db, cfg, &rating_names),
    )
}

/// The magnitude of a deflected hit's mitigation: the game constant
/// `deflect_effect` (40%) plus the BASE `DeflectEffect` modifiers.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DeflectEffectTerms {
    pub game_base: f64,
    pub added: f64,
}

impl DeflectEffectTerms {
    /// The prevented share of a deflected hit (%), held between 0 and 100.
    pub(crate) fn percent(self) -> f64 {
        (self.game_base + self.added).clamp(0.0, 100.0)
    }
}

pub fn deflect_effect_terms(db: &ModDb, cfg: &CalcConfig) -> DeflectEffectTerms {
    DeflectEffectTerms {
        game_base: cfg.constants.game().deflect_effect,
        added: db.sum_by_name(ModType::Base, cfg, &["DeflectEffect"]),
    }
}

pub fn calc_deflection(
    db: &ModDb,
    cfg: &CalcConfig,
    armour: f64,
    evasion: f64,
    enemy_accuracy: f64,
) -> DeflectionResult {
    let (base, from_evasion, from_armour, scaling) =
        deflection_rating_terms(db, cfg, armour, evasion);
    let rating = base + (from_evasion + from_armour) * scaling;

    let mut chance = deflect_chance_pct(
        rating,
        enemy_accuracy,
        cfg.constants.game().deflection_chance_cap,
    );
    // Guaranteed deflection takes priority over rating and luck.
    if db.flag(cfg, "DeflectAllHits") {
        chance = 100.0;
    } else if db.flag(cfg, "DeflectIsLucky") {
        chance = luck_transform(chance, true, false);
    }
    let effect_pct = deflect_effect_terms(db, cfg).percent();

    DeflectionResult {
        rating: round(rating),
        chance: round(chance),
        effect_pct: round(effect_pct),
    }
}

// Spirit pool (CalcDefence.lua:73-126)

/// Base Spirit pool value (CalcDefence.lua:87-95, the unified Life/Mana/Spirit formula).
///
/// `Spirit = Override ‖ max(round((ΣBASE Spirit × (1−conv/100) + ΣBASE ExtraSpirit)
/// × (1+Σinc/100) × Πmore), 1)`, where
/// `conv = min(ΣBASE SpiritConvertTo{EnergyShield,Armour,Evasion}, 100)` (:92).
/// Rounded with vendor `round` (nearest integer); floors at 1, same as Life/Mana (:95).
///
/// Source: base Spirit (sceptre `Spirit:` lines / catalog `spirit`, injected
/// by the build layer as `Spirit` BASE), plus quest rewards' `+30/+30/+40 to
/// Spirit` (a global mod from xml_build), plus tree/equipment `+N to Spirit`.
pub fn calc_spirit_pool(db: &ModDb, cfg: &CalcConfig) -> f64 {
    spirit_terms(db, cfg).value
}

/// The Spirit pool with the terms it was built from.
#[derive(Debug, Clone, Copy)]
pub(crate) struct SpiritTerms {
    flat: f64,
    converted_pct: f64,
    /// `ExtraSpirit`, which the conversion does not reduce.
    extra: f64,
    inc: f64,
    more: f64,
    override_value: Option<f64>,
    pub(crate) value: f64,
}

impl SpiritTerms {
    /// The steps from the flat total to `value`.
    pub(crate) fn formula(&self) -> StatFormula {
        let mut steps = FormulaBuilder::default();
        if let Some(value) = self.override_value {
            steps.set(FormulaOp::Override, value, value);
            return steps.finish(self.value);
        }
        steps.add(FormulaOp::Flat, self.flat);
        steps.converted(self.converted_pct);
        steps.add(FormulaOp::Gained, self.extra);
        steps.increased(self.inc);
        steps.more(self.more);
        let rounded = steps.current().round();
        if rounded != steps.current() {
            steps.set(FormulaOp::Round, 0.0, rounded);
        }
        steps.at_least(1.0);
        steps.finish(self.value)
    }
}

/// Whether a Spirit BASE modifier comes from equipment (suppressed by
/// "Cannot gain Spirit from Equipment", passive 8143 Lead me through Grace...).
///
/// Equipment Spirit is: the per-item base Spirit (sceptre `Spirit:` lines /
/// catalog `spirit`, injected as `Spirit` BASE with `SourceKind::Item`), plus
/// explicit `+N to Spirit` lines on equipment and runes socketed in it
/// (`SourceKind::ItemAffix` / `ItemImplicit` / `ItemEnchant`). Quest rewards
/// (`CampaignReward`), tree/passive grants (`PassiveNode` / `AscendancyNode`),
/// and test fixtures (no origin) are kept — including the node's own
/// "+1 to Spirit for every 8 Item ES / 20 Evasion on Equipped Body Armour"
/// (a passive's Spirit, not equipment's). Only BASE is filtered; INC/MORE
/// (e.g. "% increased Spirit" scaling the remaining pool) still applies.
fn is_equipment_spirit(m: &crate::Modifier) -> bool {
    matches!(
        m.origin.as_ref().map(|o| &o.source_id.kind),
        Some(
            pobr_data::source::SourceKind::Item
                | pobr_data::source::SourceKind::ItemAffix
                | pobr_data::source::SourceKind::ItemImplicit
                | pobr_data::source::SourceKind::ItemEnchant
                | pobr_data::source::SourceKind::ItemQuality
        )
    )
}

/// The equipment-sourced `Spirit` BASE total (for the CannotGainSpirit exclusion).
/// Evaluates each modifier (PerStat scaling included) so passive per-defence
/// Spirit (which has no equipment origin) is never subtracted here — the
/// caller subtracts this from the full BASE total. The full total's `db.sum`
/// already marks all Spirit mods (including equipment ones) as read, so no
/// extra ledger marking is needed here.
fn equipment_spirit_base(db: &ModDb, cfg: &CalcConfig) -> f64 {
    use crate::model::config::EvalContext;
    let ctx = EvalContext::new(cfg);
    db.named("Spirit")
        .filter(|m| m.mod_type == ModType::Base && m.matches(cfg) && is_equipment_spirit(m))
        .filter_map(|m| m.effective_number_ref(&ctx))
        .sum()
}

pub(crate) fn spirit_terms(db: &ModDb, cfg: &CalcConfig) -> SpiritTerms {
    let names = ["Spirit"];
    let override_value = db.override_(cfg, "Spirit");
    let total_base = db.sum_by_name(ModType::Base, cfg, &names);
    // Invoker's "Cannot gain Spirit from Equipment" (passive 8143): equipment
    // BASE (per-item Spirit + explicit +N lines + runes) is not gained; the
    // node's own per-ES/Evasion Spirit (passive origin) still counts. The flag
    // read marks CannotGainSpiritFromEquipment applied (was unread).
    let base = if db.flag(cfg, "CannotGainSpiritFromEquipment") {
        (total_base - equipment_spirit_base(db, cfg)).max(0.0)
    } else {
        total_base
    };
    let extra = db.sum_by_name(ModType::Base, cfg, &["ExtraSpirit"]);
    let conv = db
        .sum_by_name(
            ModType::Base,
            cfg,
            &[
                "SpiritConvertToEnergyShield",
                "SpiritConvertToArmour",
                "SpiritConvertToEvasion",
            ],
        )
        .min(100.0);
    let inc = db.sum_by_name(ModType::Inc, cfg, &names);
    let more = db.more_by_name(cfg, &names);
    // `(1 + Σinc/100) × Πmore` is vendor's `calcLib.mod`.
    let retained = super::formula::FormulaBuilder::retained_fraction(conv);
    let value = override_value.unwrap_or_else(|| {
        ((base * retained + extra) * (1.0 + inc / 100.0) * more)
            .round()
            .max(1.0)
    });
    SpiritTerms {
        flat: base,
        converted_pct: conv,
        extra,
        inc,
        more,
        override_value,
        value,
    }
}

// fill orchestration

/// Track D fill orchestration: writes the Block / Spirit / Ward / Deflection
/// panel family into [`super::OutputTable`]. Must be called after
/// `fill_skill_mechanics` (spirit_unreserved reads `spirit_reserved`, already written by the skill side).
///
/// Keystone switches are passed in via the snapshot.
pub fn fill_defence_panels(env: &mut Env, keystones: &crate::calc::keystones::DefenceKeystones) {
    let db = &env.player.mod_db;
    let cfg = &env.cfg;

    // Block (CalcDefence.lua:961-1058)
    // Overwrites fill_mechanics's earlier bare Σ BASE clamp (which lacked
    // the shield base and the inc factor), aligning with vendor's full
    // `(shield_base + ΣBASE) × mod` formula.
    let block = calc_block(db, cfg);
    env.player.output.block_chance = block.block_chance;
    env.player.output.spell_block_chance = block.spell_block_chance;
    env.player.output.block_chance_max = block.block_chance_max;
    env.player.output.spell_block_chance_max = block.spell_block_chance_max;
    env.player.output.effective_block_chance = block.effective_block_chance;
    env.player.output.effective_spell_block_chance = block.effective_spell_block_chance;
    env.player.output.effective_projectile_block_chance = block.effective_projectile_block_chance;
    env.player.output.effective_spell_projectile_block_chance =
        block.effective_spell_projectile_block_chance;
    env.player.output.block_effect = block.block_effect_taken_pct;
    let block_recovery_names = ["BlockRecovery"];
    env.player.output.block_recovery_modifier = ((100.0
        + db.sum_by_name(ModType::Inc, cfg, &block_recovery_names))
        * db.more_by_name(cfg, &block_recovery_names))
    .max(0.0);

    // Base Spirit pool value + unreserved remainder (CalcDefence.lua:73-126 / :330-337)
    // The skill side's spirit_reserved is already written by
    // fill_skill_mechanics beforehand; this section only computes the pool
    // value and the difference.
    // vendor :337's `Unreserved = max − reserved` has no floor -- over-reservation
    // (reserved > pool) goes negative, matching golden (SpiritUnreserved can be −130, etc.).
    env.player.output.spirit = calc_spirit_pool(db, cfg);
    env.player.output.spirit_unreserved =
        env.player.output.spirit - env.player.output.spirit_reserved;

    // Capacity is static. A Nightguard reservation depends on recent losses,
    // so do not add the entire pool to the character's EHP or maximum hit.
    let capacity = db.sum_by_name(ModType::Base, cfg, &["MaximumNightguard"]);
    let duration = db.max_of_by_name(ModType::Base, cfg, &["NightguardReservationDuration"]);
    env.player.output.maximum_nightguard = (capacity > 0.0).then_some(capacity.floor());
    env.player.output.nightguard_reservation_duration = (duration > 0.0).then_some(duration);

    // Ward pool (CalcDefence.lua:1144-1296; EnergyShieldToWard comes from the C-1 snapshot)
    env.player.output.ward = calc_ward(db, cfg, keystones.energy_shield_to_ward);
    // Ward regeneration (CalcDefence.lua:1712-1746): the shared regen formula over the
    // ward pool, `round(regen, 1)`; `NoWardRegen` / `CannotGainWard` zero it (:1722).
    env.player.output.ward_regen = if db.flag(cfg, "NoWardRegen") || db.flag(cfg, "CannotGainWard")
    {
        0.0
    } else {
        let regen = super::survivability::calc_regen(db, cfg, env.player.output.ward, "WardRegen");
        (regen * 10.0 + 0.5).floor() / 10.0
    };

    // Deflection (CalcDefence.lua:48-54 / :1516-1522)
    // The same enemy Accuracy Rating as the evade chances.
    let deflect = calc_deflection(
        db,
        cfg,
        env.player.output.armour,
        env.player.output.evasion,
        super::setup_env::enemy_accuracy_for_player(&env.enemy, db, cfg),
    );
    env.player.output.deflection_rating = deflect.rating;
    env.player.output.deflect_chance = deflect.chance;
    env.player.output.deflect_effect = deflect.effect_pct;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_block_uses_the_capped_chance_before_each_kinds_luck() {
        use crate::Modifier;
        let mut cfg = CalcConfig::new();
        let mut db = ModDb::new();
        db.add_list([
            Modifier::number("ShieldBlockChance", ModType::Base, 41.0),
            Modifier::flag("BlockChanceIsLucky"),
        ]);
        assert_eq!(calc_block(&db, &cfg).spell_block_chance, 0.0);
        std::sync::Arc::make_mut(&mut cfg.constants).poe_1_0_enemy_rules = true;
        let block = calc_block(&db, &cfg);
        assert_eq!(block.effective_block_chance, 65.19);
        assert_eq!(block.effective_spell_block_chance, 41.0);
        db.add_list([
            Modifier::number("BlockChanceMax", ModType::Base, 2.0),
            Modifier::number("BlockChance", ModType::Base, 20.0),
        ]);
        assert_eq!(calc_block(&db, &cfg).spell_block_chance, 52.0);
        db.add_mod(Modifier::number("SpellBlockChance", ModType::Base, 15.0));
        assert_eq!(calc_block(&db, &cfg).spell_block_chance, 15.0);
        db.add_mod(Modifier::flag("CannotBlockSpells"));
        assert_eq!(calc_block(&db, &cfg).effective_spell_block_chance, 0.0);
    }

    /// Lucky power: 50% → 75%; unlucky power: 50% → 25%; both flags cancel out.
    /// (Hand-computed against CalcDefence.lua:1038-1052)
    #[test]
    fn luck_transform_powers() {
        assert_eq!(luck_transform(50.0, true, false), 75.0);
        assert_eq!(luck_transform(50.0, false, true), 25.0);
        assert_eq!(luck_transform(50.0, true, true), 50.0);
        assert_eq!(luck_transform(50.0, false, false), 50.0);
    }

    #[test]
    fn ward_override_zeroes_and_replaces_base_before_scaling() {
        use crate::Modifier;

        let mut db = ModDb::new();
        db.add_list([
            Modifier::number("Ward", ModType::Base, 207.0),
            Modifier::number("Ward", ModType::Inc, 50.0),
            Modifier::number("EnergyShield", ModType::Inc, 100.0),
            Modifier::number("Ward", ModType::More, 20.0),
            Modifier::number("Ward", ModType::Override, 0.0),
        ]);
        let cfg = CalcConfig::new();
        assert_eq!(calc_ward(&db, &cfg, false), 0.0);
        assert_eq!(calc_ward(&db, &cfg, true), 0.0);

        let mut override_only = ModDb::new();
        override_only.add_list([
            Modifier::number("Ward", ModType::Inc, 100.0),
            Modifier::number("Ward", ModType::Override, 125.0),
        ]);
        assert_eq!(calc_ward(&override_only, &cfg, false), 125.0);
    }

    #[test]
    fn spirit_conversion_rounding_matches_formula_last_step() {
        use crate::Modifier;

        let mut db = ModDb::new();
        db.add_list([
            Modifier::number("Spirit", ModType::Base, 105.0),
            Modifier::number("SpiritConvertToEnergyShield", ModType::Base, 90.0),
        ]);
        let cfg = CalcConfig::new();
        let terms = spirit_terms(&db, &cfg);
        let formula = terms.formula();
        assert_eq!(terms.value, 11.0);
        assert_eq!(calc_spirit_pool(&db, &cfg), 11.0);
        assert_eq!(formula.value, 11.0);
        assert_eq!(formula.steps.last().unwrap().result, 11.0);

        let mut combined = ModDb::new();
        combined.add_list([
            Modifier::number("Spirit", ModType::Base, 375.0),
            Modifier::number("SpiritConvertToEnergyShield", ModType::Base, 70.0),
            Modifier::number("Spirit", ModType::Inc, 15.0),
            Modifier::number("Spirit", ModType::More, -20.0),
        ]);
        let combined_terms = spirit_terms(&combined, &cfg);
        let combined_formula = combined_terms.formula();
        assert_eq!(combined_terms.value, 104.0);
        assert_eq!(calc_spirit_pool(&combined, &cfg), 104.0);
        assert_eq!(combined_formula.value, 104.0);
        assert_eq!(combined_formula.steps.last().unwrap().result, 104.0);
    }
}
