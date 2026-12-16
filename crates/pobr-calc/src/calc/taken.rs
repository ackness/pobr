//! The taken-as pipeline plus effectiveAppliedArmour (13-G1 / 13-G7).
//!
//! Vendor PoB2 mirror (`Modules/CalcDefence.lua`, line numbers verified 2026-06-11):
//! - `:2171-2190` assembles the defence side's `actor.damageShiftTable` (a
//!   BASE sum of `<Src>DamageTakenAs<Dst>` / `<Src>DamageFromHitsTakenAs<Dst>`
//!   plus elemental variants; the source type retains `max(100−total, 0)`) →
//!   [`damage_shift_table`]; the offence side's parallel sum is at `:356-365`'s
//!   `applyDmgTakenConversion`.
//! - `:2336-2362` composes per-type `EffectiveAppliedArmour`
//!   (`ArmourAppliesTo<X>DamageTaken` percentage × `(1 + ArmourDefense)` plus
//!   Evasion/ES borrowed terms) → [`effective_applied_armour`]; `:1862-1863`'s
//!   implicit physical `ArmourAppliesToPhysicalDamageTaken` BASE 100 (vendor
//!   writes this into modDB; this implementation folds it in equivalently inside the function and **does not write to ModDb**).
//! - `:422-455`'s `takenHitFromDamage(rawDamage, damageType, actor)` equivalent
//!   entry point → [`taken_hit_from_damage`] (per converted type: effArmour
//!   armour mitigation + flat DR − overwhelm (clamped to the per-type
//!   `DamageReductionMax`) × the resistance-taken multiplier + takenFlat, then × `AfterReductionTakenHitMulti`).
//!
//! Design:
//! - [`MitigationCtx`] is a mitigation snapshot that doesn't change per hit —
//!   assembly ([`build_mitigation_ctx`], reads ModDb) is kept separate from
//!   evaluation ([`taken_hit_from_damage`], pure arithmetic), mirroring
//!   `pool_damage`'s PoolCtx/evaluation split; its consumer is Track F's new max-hit / EHP pipeline.
//! - **Transitional semantics**: before F is wired up, the old `ehp.rs`'s
//!   `armour_applies_to_element: [bool;3]` path keeps its original behavior;
//!   this module's percentage model is only consumed by new tests and by F
//!   (starting at B-2, `perform` derives that `[bool;3]` from this ctx, unifying the mod as a single source of truth).
//!
//! Per-type array index convention = `DamageType as usize`
//! (Physical/Fire/Cold/Lightning/Chaos, same convention as `pool_damage::PoolState`).

use pobr_data::prelude::*;

use crate::{CalcConfig, ModDb};

use super::defence::{armour_reduction, average_taken_mult};
use super::round;

/// Damage types in enum order (the per-type array index order).
///
/// Note this differs from PoB2's defence traversal order
/// (`pool_damage::POB2_DAMAGE_ORDER`); this module's per-type calculations
/// are mutually independent with no shared pool consumption, so traversal
/// order doesn't affect the result, hence enum order is used.
const DAMAGE_TYPE_BY_INDEX: [DamageType; 5] = [
    DamageType::Physical,
    DamageType::Fire,
    DamageType::Cold,
    DamageType::Lightning,
    DamageType::Chaos,
];

use super::vendor_round;

// damage shift table (13-G1)

/// Per-type modifier names for taken-damage mitigation, indexed by [`DamageType`].
struct TakenTypeNames {
    armour_does_not_apply: &'static str,
    armour_applies: &'static str,
    evasion_does_not_apply: &'static str,
    evasion_applies: &'static str,
    es_does_not_apply: &'static str,
    es_applies: &'static str,
    dr_max: &'static str,
    dr_names: &'static [&'static str],
    enemy_overwhelm: &'static str,
    self_ignore_resist: &'static str,
    taken: &'static str,
    taken_when_hit: &'static str,
    taken_from_attacks: &'static str,
    taken_from_proj_attacks: &'static str,
    taken_from_spells: &'static str,
    taken_from_spell_proj: &'static str,
}

macro_rules! taken_type_entry {
    ($t:literal, elemental) => {
        TakenTypeNames {
            armour_does_not_apply: concat!("ArmourDoesNotApplyTo", $t, "DamageTaken"),
            armour_applies: concat!("ArmourAppliesTo", $t, "DamageTaken"),
            evasion_does_not_apply: concat!("EvasionDoesNotApplyTo", $t, "DamageTaken"),
            evasion_applies: concat!("EvasionAppliesTo", $t, "DamageTaken"),
            es_does_not_apply: concat!("EnergyShieldDoesNotApplyTo", $t, "DamageTaken"),
            es_applies: concat!("EnergyShieldAppliesTo", $t, "DamageTaken"),
            dr_max: concat!($t, "DamageReductionMax"),
            dr_names: &[concat!($t, "DamageReduction"), "ElementalDamageReduction"],
            enemy_overwhelm: concat!("Enemy", $t, "Overwhelm"),
            self_ignore_resist: concat!("SelfIgnore", $t, "Resistance"),
            taken: concat!($t, "DamageTaken"),
            taken_when_hit: concat!($t, "DamageTakenWhenHit"),
            taken_from_attacks: concat!($t, "DamageTakenFromAttacks"),
            taken_from_proj_attacks: concat!($t, "DamageTakenFromProjectileAttacks"),
            taken_from_spells: concat!($t, "DamageTakenFromSpells"),
            taken_from_spell_proj: concat!($t, "DamageTakenFromSpellProjectiles"),
        }
    };
    ($t:literal, plain) => {
        TakenTypeNames {
            armour_does_not_apply: concat!("ArmourDoesNotApplyTo", $t, "DamageTaken"),
            armour_applies: concat!("ArmourAppliesTo", $t, "DamageTaken"),
            evasion_does_not_apply: concat!("EvasionDoesNotApplyTo", $t, "DamageTaken"),
            evasion_applies: concat!("EvasionAppliesTo", $t, "DamageTaken"),
            es_does_not_apply: concat!("EnergyShieldDoesNotApplyTo", $t, "DamageTaken"),
            es_applies: concat!("EnergyShieldAppliesTo", $t, "DamageTaken"),
            dr_max: concat!($t, "DamageReductionMax"),
            dr_names: &[concat!($t, "DamageReduction")],
            enemy_overwhelm: concat!("Enemy", $t, "Overwhelm"),
            self_ignore_resist: concat!("SelfIgnore", $t, "Resistance"),
            taken: concat!($t, "DamageTaken"),
            taken_when_hit: concat!($t, "DamageTakenWhenHit"),
            taken_from_attacks: concat!($t, "DamageTakenFromAttacks"),
            taken_from_proj_attacks: concat!($t, "DamageTakenFromProjectileAttacks"),
            taken_from_spells: concat!($t, "DamageTakenFromSpells"),
            taken_from_spell_proj: concat!($t, "DamageTakenFromSpellProjectiles"),
        }
    };
}

/// Whether the defender ignores their own resistance to `dt` for damage taken
/// (e.g. Doryani's Prototype's "Lightning Resistance does not affect Lightning
/// damage taken"). The character's resolved resistance value is unchanged for
/// display and enemy inheritance; only incoming damage mitigation ignores it.
pub(crate) fn self_ignores_resistance(db: &ModDb, cfg: &CalcConfig, dt: DamageType) -> bool {
    db.flag(cfg, TAKEN_TYPE_NAMES[dt as usize].self_ignore_resist)
}

const TAKEN_TYPE_NAMES: [TakenTypeNames; 5] = [
    taken_type_entry!("Physical", plain),
    taken_type_entry!("Fire", elemental),
    taken_type_entry!("Cold", elemental),
    taken_type_entry!("Lightning", elemental),
    taken_type_entry!("Chaos", plain),
];

macro_rules! shift_names_for_src {
    ($src:literal, elemental, $dst:expr) => {
        match $dst {
            DamageType::Physical => &[
                concat!($src, "DamageTakenAsPhysical"),
                concat!($src, "DamageFromHitsTakenAsPhysical"),
                "ElementalDamageTakenAsPhysical",
                "ElementalDamageFromHitsTakenAsPhysical",
            ],
            DamageType::Fire => &[
                concat!($src, "DamageTakenAsFire"),
                concat!($src, "DamageFromHitsTakenAsFire"),
                "ElementalDamageTakenAsFire",
                "ElementalDamageFromHitsTakenAsFire",
            ],
            DamageType::Cold => &[
                concat!($src, "DamageTakenAsCold"),
                concat!($src, "DamageFromHitsTakenAsCold"),
                "ElementalDamageTakenAsCold",
                "ElementalDamageFromHitsTakenAsCold",
            ],
            DamageType::Lightning => &[
                concat!($src, "DamageTakenAsLightning"),
                concat!($src, "DamageFromHitsTakenAsLightning"),
                "ElementalDamageTakenAsLightning",
                "ElementalDamageFromHitsTakenAsLightning",
            ],
            DamageType::Chaos => &[
                concat!($src, "DamageTakenAsChaos"),
                concat!($src, "DamageFromHitsTakenAsChaos"),
                "ElementalDamageTakenAsChaos",
                "ElementalDamageFromHitsTakenAsChaos",
            ],
        }
    };
    ($src:literal, plain, $dst:expr) => {
        match $dst {
            DamageType::Physical => &[
                concat!($src, "DamageTakenAsPhysical"),
                concat!($src, "DamageFromHitsTakenAsPhysical"),
            ],
            DamageType::Fire => &[
                concat!($src, "DamageTakenAsFire"),
                concat!($src, "DamageFromHitsTakenAsFire"),
            ],
            DamageType::Cold => &[
                concat!($src, "DamageTakenAsCold"),
                concat!($src, "DamageFromHitsTakenAsCold"),
            ],
            DamageType::Lightning => &[
                concat!($src, "DamageTakenAsLightning"),
                concat!($src, "DamageFromHitsTakenAsLightning"),
            ],
            DamageType::Chaos => &[
                concat!($src, "DamageTakenAsChaos"),
                concat!($src, "DamageFromHitsTakenAsChaos"),
            ],
        }
    };
}

fn shift_names(src: DamageType, dst: DamageType) -> &'static [&'static str] {
    match src {
        DamageType::Physical => shift_names_for_src!("Physical", plain, dst),
        DamageType::Fire => shift_names_for_src!("Fire", elemental, dst),
        DamageType::Cold => shift_names_for_src!("Cold", elemental, dst),
        DamageType::Lightning => shift_names_for_src!("Lightning", elemental, dst),
        DamageType::Chaos => shift_names_for_src!("Chaos", plain, dst),
    }
}

/// Builds the defence side's taken-as conversion matrix `shift[src][dst]` (fraction, 0-1).
///
/// Vendor: CalcDefence.lua:2171-2190 (the hit-view shiftTable; the DoT
/// view's `damageOverTimeShiftTable` has no FromHits mods, left to be
/// extended when Track F/DoT is wired up):
/// - `dst ≠ src`: `Σ BASE(<Src>DamageTakenAs<Dst>, <Src>DamageFromHitsTakenAs<Dst>
///   [, ElementalDamageTakenAs<Dst>, ElementalDamageFromHitsTakenAs<Dst> if src is elemental]) / 100`;
/// - `dst = src` (source retention): `max(1 − Σtargets/100, 0)` — when the
///   total conversion exceeds 100%, only the source is clamped to 0, and
///   individual target shares are **not normalized** (matching vendor's
///   semantics: total damage taken can exceed raw).
pub fn damage_shift_table(db: &ModDb, cfg: &CalcConfig) -> [[f64; 5]; 5] {
    let mut shift = [[0.0; 5]; 5];
    for src in DAMAGE_TYPE_BY_INDEX {
        let s = src as usize;
        let mut total_pct = 0.0;
        for dst in DAMAGE_TYPE_BY_INDEX {
            if dst == src {
                continue;
            }
            let pct = db.sum_by_name(ModType::Base, cfg, shift_names(src, dst));
            shift[s][dst as usize] = pct / 100.0;
            total_pct += pct;
        }
        // Source retention max(1−total, 0) (vendor :2189's `m_max(100 - destTotal, 0)`).
        shift[s][s] = (1.0 - total_pct / 100.0).max(0.0);
    }
    shift
}

// effectiveAppliedArmour (13-G7 percentage model)

/// The "armour applies percentage" for a damage type (`ArmourAppliesTo<X>DamageTaken`, %).
///
/// Vendor: CalcDefence.lua:2353-2358 —
/// - This type's share is 0 under the `ArmourDoesNotApplyTo<X>DamageTaken`
///   flag (exclusive to the "instead" variant, ModParser.lua:2523);
/// - The implicit physical BASE 100 (vendor :1862-1863's
///   `NewMod("ArmourAppliesToPhysicalDamageTaken", "BASE", 100)` injects into
///   modDB; this implementation folds it in as `+100` inside the non-flag
///   branch instead, without writing to ModDb);
/// - Elemental types additionally add `ArmourAppliesToElementalDamageTaken`
///   (independently gated by the `ArmourDoesNotApplyToElementalDamageTaken` flag).
pub fn armour_applies_pct(db: &ModDb, cfg: &CalcConfig, dtype: DamageType) -> f64 {
    armour_applies_pct_for_inputs(db, cfg, None, dtype)
}

fn armour_applies_pct_for_inputs(
    db: &ModDb,
    cfg: &CalcConfig,
    inputs: Option<&MitigationInputs>,
    dtype: DamageType,
) -> f64 {
    let names = &TAKEN_TYPE_NAMES[dtype as usize];
    let mut pct = if db.flag(cfg, names.armour_does_not_apply) {
        0.0
    } else {
        let base = db.sum_by_name(ModType::Base, cfg, &[names.armour_applies]);
        // Implicit physical BASE 100 (:1862-1863): implemented inline here, not written to ModDb.
        if dtype == DamageType::Physical {
            base + 100.0
        } else {
            base
        }
    };
    if dtype.is_elemental() && !db.flag(cfg, "ArmourDoesNotApplyToElementalDamageTaken") {
        pct += db.sum_by_name(ModType::Base, cfg, &["ArmourAppliesToElementalDamageTaken"]);
        if let Some(inputs) = inputs {
            let below_50 = [DamageType::Fire, DamageType::Cold, DamageType::Lightning]
                .into_iter()
                .filter(|&elem| inputs.resist_pct[elem as usize] < 50.0)
                .count() as f64;
            let per_res = db.sum_by_name(
                ModType::Base,
                cfg,
                &["ArmourAppliesToElementalDamageTakenPerResBelow50"],
            );
            if below_50 > 0.0 && per_res != 0.0 {
                pct += below_50 * per_res;
            }
        }
    }
    pct
}

/// The effective applied armour (`EffectiveAppliedArmour`) for a damage type.
///
/// Vendor: CalcDefence.lua:2336-2362 —
/// `Armour × pct/100 × (1 + ArmourDefense)` (ArmourDefense =
/// `Max("ArmourDefense")/100`, :1392) `+ max(Evasion × pctEvasion/100, 0) +
/// max(ES × pctES/100, 0)`; the Evasion/ES shares are each controlled by the
/// `<Def>DoesNotApplyTo<X>DamageTaken` flag and the `<Def>AppliesTo<X>DamageTaken` BASE.
pub fn effective_applied_armour(
    db: &ModDb,
    cfg: &CalcConfig,
    armour: f64,
    evasion: f64,
    energy_shield: f64,
    dtype: DamageType,
) -> f64 {
    effective_applied_armour_with_defence(
        db,
        cfg,
        &MitigationInputs {
            armour,
            evasion,
            energy_shield,
            ..Default::default()
        },
        dtype,
        armour_defence(db, cfg, HitCategory::Average, false),
    )
}

fn armour_defence(db: &ModDb, cfg: &CalcConfig, category: HitCategory, critical: bool) -> f64 {
    // “Defend with” uses the strongest applicable percentage for the incoming hit.
    let names: &[&str] = match (category, critical) {
        (HitCategory::Projectile, true) => &[
            "ArmourDefense",
            "ArmourDefenseAgainstProjectileAttacks",
            "ArmourDefenseAgainstCriticalHits",
        ],
        (HitCategory::Projectile, false) => {
            &["ArmourDefense", "ArmourDefenseAgainstProjectileAttacks"]
        }
        (_, true) => &["ArmourDefense", "ArmourDefenseAgainstCriticalHits"],
        (_, false) => &["ArmourDefense"],
    };
    let mut bonus = db.max_of_by_name(ModType::Base, cfg, names);
    // Impenetrable Shell checks the attacker at the incoming hit. Six
    // metres is an excluded boundary (ten game distance units per metre).
    if cfg.skill_distance.is_some_and(|distance| distance > 60.0) {
        bonus =
            bonus.max(db.max_of_by_name(ModType::Base, cfg, &["ArmourDefenseAgainstDistantHits"]));
    }
    bonus / 100.0
}

fn effective_applied_armour_with_defence(
    db: &ModDb,
    cfg: &CalcConfig,
    inputs: &MitigationInputs,
    dtype: DamageType,
    armour_defence: f64,
) -> f64 {
    let names = &TAKEN_TYPE_NAMES[dtype as usize];
    let armour_pct = armour_applies_pct_for_inputs(db, cfg, Some(inputs), dtype);
    let other_pct = |does_not_apply: &str, applies: &str| -> f64 {
        if db.flag(cfg, does_not_apply) {
            0.0
        } else {
            db.sum_by_name(ModType::Base, cfg, &[applies])
        }
    };
    let from_armour = (inputs.armour * armour_pct / 100.0) * (1.0 + armour_defence);
    // Evasion/ES borrowed terms each get their own max(…, 0) (vendor :2356/:2358).
    let from_evasion =
        (inputs.evasion * other_pct(names.evasion_does_not_apply, names.evasion_applies) / 100.0)
            .max(0.0);
    let from_es = (inputs.energy_shield * other_pct(names.es_does_not_apply, names.es_applies)
        / 100.0)
        .max(0.0);
    round(from_armour + from_evasion + from_es)
}

/// Blade Catcher applies the percentage of Armour to enemy critical hits.
/// Borrowed Evasion or Energy Shield contributes the same amount to both hits.
pub(crate) fn critical_hit_applied_armour(
    db: &ModDb,
    cfg: &CalcConfig,
    inputs: &MitigationInputs,
    category: HitCategory,
) -> Option<[f64; 5]> {
    let defence = armour_defence(db, cfg, category, true);
    (defence > armour_defence(db, cfg, category, false)).then(|| {
        DAMAGE_TYPE_BY_INDEX
            .map(|dtype| effective_applied_armour_with_defence(db, cfg, inputs, dtype, defence))
    })
}

// MitigationCtx: a per-actor mitigation snapshot (assembly kept separate from evaluation)

/// A mitigation context that doesn't change per hit (per-type array index = `DamageType as usize`).
///
/// Corresponds to the per-type intermediate values on vendor's `actor.output`
/// (written by CalcDefence.lua:2336-2437, consumed by `:422-455`'s
/// `takenHitFromDamage`). Assembly entry point: [`build_mitigation_ctx`];
/// evaluation entry point: [`taken_hit_from_damage`] (pure arithmetic, doesn't read ModDb).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MitigationCtx {
    /// The taken-as conversion matrix `shift[src][dst]` (fraction, includes source retention; [`damage_shift_table`]).
    pub shift: [[f64; 5]; 5],
    /// Per-type armour-applies percentage ([`armour_applies_pct`]; physical includes the implicit 100).
    pub armour_applies_pct: [f64; 5],
    /// Per-type effective applied armour (`<X>EffectiveAppliedArmour`, :2434).
    pub effective_applied_armour: [f64; 5],
    /// Per-type flat damage reduction (`Base<X>DamageReduction`, %; already
    /// `max(0)`'d and clamped to the per-type ceiling, :2336-2340).
    pub flat_dr_pct: [f64; 5],
    /// Per-type damage reduction ceiling (`<X>DamageReductionMax`, %; taken as the min with the global ceiling, :2333).
    pub dr_max_pct: [f64; 5],
    /// Per-type enemy overwhelm (`<X>EnemyOverwhelm`, %; :2045/:2134 — pobr
    /// models this as the player-side `Enemy<X>Overwhelm` BASE).
    pub overwhelm_pct: [f64; 5],
    /// Per-type resistance-taken multiplier (`<X>ResistTakenHitMulti = 1 −
    /// resist/100`, :2363/:2435; always 1 for physical, which has no
    /// resistance. Enemy penetration is left for config_interpreter).
    pub resist_taken_multi: [f64; 5],
    /// Per-type flat added damage taken on hit (`<X>takenFlat`, :2365-2373, Average view).
    pub taken_flat: [f64; 5],
    /// Per-type post-reduction multiplier (`<X>AfterReductionTakenHitMulti` =
    /// taken inc/more (Average view) × the deflect multiplier, :2436-2437;
    /// PoE2 has no spell suppression).
    pub after_reduction_multi: [f64; 5],
    /// Hit damage-taken multiplier for the selected hit category, before
    /// deflection (`after_reduction_multi = hit_taken_multi × deflect_multi`).
    pub hit_taken_multi: [f64; 5],
    /// Damage-taken multipliers of attack and spell hits (`<X>AttackTakenHitMult`
    /// / `<X>SpellTakenHitMult`); Average uses their mean.
    pub attack_taken_multi: [f64; 5],
    pub spell_taken_multi: [f64; 5],
    /// Deflection multiplier, applied only when deflection is certain.
    pub deflect_multi: f64,
    /// Global ceiling (`DamageReductionMax`) and the highest modifiers it came
    /// from (0 when absent: the global ceiling falls back to the game constant,
    /// a per-type ceiling to the global one).
    pub dr_max_global: f64,
    pub dr_max_global_modifier: f64,
    pub dr_max_type_modifier: [f64; 5],
}

impl Default for MitigationCtx {
    /// The neutral snapshot: identity shift, no armour/reduction, a ceiling
    /// of 90 (vendor Data.lua:178's DamageReductionCap, same value as the
    /// `game_constants` fallback), all multipliers 1.
    fn default() -> Self {
        let mut shift = [[0.0; 5]; 5];
        for (i, row) in shift.iter_mut().enumerate() {
            row[i] = 1.0;
        }
        Self {
            shift,
            armour_applies_pct: [100.0, 0.0, 0.0, 0.0, 0.0],
            effective_applied_armour: [0.0; 5],
            flat_dr_pct: [0.0; 5],
            dr_max_pct: [90.0; 5],
            overwhelm_pct: [0.0; 5],
            resist_taken_multi: [1.0; 5],
            taken_flat: [0.0; 5],
            after_reduction_multi: [1.0; 5],
            hit_taken_multi: [1.0; 5],
            attack_taken_multi: [1.0; 5],
            spell_taken_multi: [1.0; 5],
            deflect_multi: 1.0,
            dr_max_global: 90.0,
            dr_max_global_modifier: 0.0,
            dr_max_type_modifier: [0.0; 5],
        }
    }
}

/// [`build_mitigation_ctx`]'s non-ModDb inputs (final panel armour/evasion/ES plus final resistances).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct MitigationInputs {
    /// Panel armour (the final value after global inc/more, vendor `output.Armour`).
    pub armour: f64,
    /// Panel evasion (`output.Evasion`, the base for the Evasion borrowed term).
    pub evasion: f64,
    /// Panel ES (`output.EnergyShield`, the base for the ES borrowed term).
    pub energy_shield: f64,
    /// Per-type final resistance (%, after cap; the Physical slot is always
    /// 0 — physical mitigation goes through armour/flat DR instead).
    pub resist_pct: [f64; 5],
    /// Deflect chance (%; 0 until Track D is wired up. Vendor :2433: the
    /// deflect multiplier only takes effect when `DeflectChance == 100`).
    pub deflect_chance_pct: f64,
    /// Deflect mitigation magnitude (%; `DeflectEffect`).
    pub deflect_effect_pct: f64,
}

/// The global damage reduction ceiling: the highest `DamageReductionMax`
/// modifier (0 when absent) and the ceiling it gives, else the game constant.
pub(crate) fn global_damage_reduction_max(db: &ModDb, cfg: &CalcConfig) -> (f64, f64) {
    let modifier = db.max_of_by_name(ModType::Base, cfg, &["DamageReductionMax"]);
    let cap = if modifier > 0.0 {
        modifier
    } else {
        cfg.constants
            .character()
            .maximum_physical_damage_reduction_pct
    };
    (modifier, cap)
}

/// One type's damage reduction ceiling: the highest `<X>DamageReductionMax`
/// modifier (0 when absent) and the ceiling, at most the global one.
pub(crate) fn type_damage_reduction_max(
    db: &ModDb,
    cfg: &CalcConfig,
    dt: DamageType,
    global_cap: f64,
) -> (f64, f64) {
    let modifier = db.max_of_by_name(ModType::Base, cfg, &[TAKEN_TYPE_NAMES[dt as usize].dr_max]);
    let cap = if modifier > 0.0 {
        modifier.min(global_cap)
    } else {
        global_cap
    };
    (modifier, cap)
}

/// A type's additional damage reduction, not from Armour: `Σ BASE
/// <X>DamageReduction` (elemental types add `ElementalDamageReduction`),
/// between 0 and the type's ceiling. It reduces hits and damage over time
/// alike: additional Physical Damage Reduction also reduces Bleeding, where
/// Armour does not (docs/mechanics/reference/armour.md).
pub(crate) fn base_damage_reduction(db: &ModDb, cfg: &CalcConfig, dt: DamageType, cap: f64) -> f64 {
    db.sum_by_name(ModType::Base, cfg, TAKEN_TYPE_NAMES[dt as usize].dr_names)
        .clamp(0.0, cap)
}

/// Assembles a [`MitigationCtx`] from a ModDb (assembling the per-type
/// intermediate values from vendor CalcDefence.lua:2326-2437's defence mitigation section).
pub fn build_mitigation_ctx(
    db: &ModDb,
    cfg: &CalcConfig,
    inputs: &MitigationInputs,
) -> MitigationCtx {
    build_mitigation_ctx_for_category(db, cfg, inputs, HitCategory::Average)
}

pub(crate) fn build_mitigation_ctx_for_category(
    db: &ModDb,
    cfg: &CalcConfig,
    inputs: &MitigationInputs,
    category: HitCategory,
) -> MitigationCtx {
    let (global_dr_max_modifier, global_dr_max) = global_damage_reduction_max(db, cfg);
    // Deflect multiplier: `DeflectChance == 100 and (1 − DeflectEffect/100) or 1` (:2433).
    let deflect_multi = if inputs.deflect_chance_pct >= 100.0 {
        1.0 - inputs.deflect_effect_pct / 100.0
    } else {
        1.0
    };

    let mut ctx = MitigationCtx {
        shift: damage_shift_table(db, cfg),
        deflect_multi,
        dr_max_global: global_dr_max,
        dr_max_global_modifier: global_dr_max_modifier,
        ..MitigationCtx::default()
    };
    let armour_defence = armour_defence(db, cfg, category, false);
    for dt in DAMAGE_TYPE_BY_INDEX {
        let i = dt as usize;
        let names = &TAKEN_TYPE_NAMES[i];
        (ctx.dr_max_type_modifier[i], ctx.dr_max_pct[i]) =
            type_damage_reduction_max(db, cfg, dt, global_dr_max);
        ctx.flat_dr_pct[i] = base_damage_reduction(db, cfg, dt, ctx.dr_max_pct[i]);
        // Enemy overwhelm (pobr's `Enemy<X>Overwhelm` BASE mod; currently only physical has a source).
        ctx.overwhelm_pct[i] = db.sum_by_name(ModType::Base, cfg, &[names.enemy_overwhelm]);
        // Resistance-taken multiplier (:2363; enemy penetration is left for config).
        ctx.resist_taken_multi[i] = if self_ignores_resistance(db, cfg, dt) {
            1.0
        } else {
            1.0 - inputs.resist_pct[i] / 100.0
        };
        // Flat damage taken follows the selected attack/spell and projectile
        // context; Average gives each of the four categories equal weight.
        ctx.taken_flat[i] = db.sum_by_name(
            ModType::Base,
            cfg,
            &[
                "DamageTaken",
                names.taken,
                "DamageTakenWhenHit",
                names.taken_when_hit,
            ],
        ) + db.sum_by_name(
            ModType::Base,
            cfg,
            &["DamageTakenFromAttacks", names.taken_from_attacks],
        ) * category.select([1.0, 1.0, 0.0, 0.0], 0.0)
            + db.sum_by_name(ModType::Base, cfg, &[names.taken_from_proj_attacks])
                * category.select([0.0, 1.0, 0.0, 0.0], 0.0)
            + db.sum_by_name(
                ModType::Base,
                cfg,
                &["DamageTakenFromSpells", names.taken_from_spells],
            ) * category.spell_share()
            + db.sum_by_name(
                ModType::Base,
                cfg,
                &[
                    "DamageTakenFromSpellProjectiles",
                    names.taken_from_spell_proj,
                ],
            ) * category.select([0.0, 0.0, 0.0, 1.0], 0.0);
        // Post-reduction multiplier (:2429/:2436-2437): taken inc/more (Average) × deflect; PoE2 has no suppression.
        use super::defence::{HitSource, taken_mult_for_type_with_source};
        let attack = taken_mult_for_type_with_source(db, cfg, dt, Some(HitSource::Attack));
        let spell = taken_mult_for_type_with_source(db, cfg, dt, Some(HitSource::Spell));
        ctx.attack_taken_multi[i] = attack;
        ctx.spell_taken_multi[i] = spell;
        let taken_mult = match category {
            HitCategory::Average => average_taken_mult(attack, spell),
            HitCategory::Untyped => taken_mult_for_type_with_source(db, cfg, dt, None),
            HitCategory::Melee | HitCategory::Projectile => attack,
            HitCategory::Spell | HitCategory::SpellProjectile => spell,
        };
        ctx.hit_taken_multi[i] = taken_mult;
        ctx.after_reduction_multi[i] = taken_mult * deflect_multi;
        // Armour-applies percentage and effective applied armour (13-G7 percentage model).
        ctx.armour_applies_pct[i] = armour_applies_pct_for_inputs(db, cfg, Some(inputs), dt);
        ctx.effective_applied_armour[i] =
            effective_applied_armour_with_defence(db, cfg, inputs, dt, armour_defence);
    }
    ctx
}

// The takenHitFromDamage equivalent entry point

/// Converts single-type raw incoming damage into actual damage taken after
/// taken-as conversion and mitigation (total, plus per-type components).
///
/// Vendor: CalcDefence.lua:422-455's `takenHitFromDamage` — for each
/// conversion target type in `shift[src]`:
/// ```text
/// armourDR  = armourReductionF(<conv>EffectiveAppliedArmour, convertedDamage)
/// totalDR   = min(<src>DamageReductionMax, armourDR + <conv>flatDR)
/// drMulti   = 1 − max(min(<src>DamageReductionMax, totalDR − <conv>overwhelm), 0)/100
/// reduced   = round(max(converted × <conv>ResistTakenHitMulti × drMulti + <conv>takenFlat, 0)
///                   × <conv>AfterReductionTakenHitMulti)
/// ```
/// Note: the damage reduction ceiling is indexed by the **source** type
/// (vendor :429/:431's `output[damageType..…]` closure captures the outer
/// damageType), while everything else is indexed by the converted type.
/// `VaalArcticArmourMitigation` (:441, a PoE1 leftover) has no mod source and is omitted.
pub fn taken_hit_from_damage(
    raw_damage: f64,
    dtype: DamageType,
    mit: &MitigationCtx,
) -> (f64, [f64; 5]) {
    let src = dtype as usize;
    let dr_max = mit.dr_max_pct[src];
    let mut total = 0.0;
    let mut parts = [0.0; 5];
    for conv in DAMAGE_TYPE_BY_INDEX {
        let c = conv as usize;
        let convert_frac = mit.shift[src][c];
        let taken_flat = mit.taken_flat[c];
        if convert_frac <= 0.0 && taken_flat == 0.0 {
            continue;
        }
        let converted = raw_damage * convert_frac;
        let armour_dr_pct = armour_reduction(mit.effective_applied_armour[c], converted) * 100.0;
        let total_dr_pct = (armour_dr_pct + mit.flat_dr_pct[c]).min(dr_max);
        // vendor :431's `m_max(m_min(drMax, totalDR − overwhelm), 0)`; dr_max is always >0, so clamp is equivalent.
        let dr_multi = 1.0 - (total_dr_pct - mit.overwhelm_pct[c]).clamp(0.0, dr_max) / 100.0;
        let mult = mit.resist_taken_multi[c] * dr_multi;
        let reduced =
            vendor_round((converted * mult + taken_flat).max(0.0) * mit.after_reduction_multi[c]);
        total += reduced;
        parts[c] = reduced;
    }
    (total, parts)
}

/// Which incoming hits the configured enemy uses. Untyped hits do not
/// inherit attack/spell evasion, block or damage-taken modifiers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HitCategory {
    Average,
    Untyped,
    Melee,
    Projectile,
    Spell,
    SpellProjectile,
}

impl HitCategory {
    pub(crate) fn from_enemy(db: &ModDb, cfg: &CalcConfig) -> Self {
        match db.override_(cfg, "EnemyHitCategory") {
            Some(1.0) => Self::Untyped,
            Some(2.0) => Self::Melee,
            Some(3.0) => Self::Projectile,
            Some(4.0) => Self::Spell,
            Some(5.0) => Self::SpellProjectile,
            _ => Self::Average,
        }
    }

    pub(crate) fn select(self, values: [f64; 4], untyped: f64) -> f64 {
        match self {
            Self::Average => values.iter().sum::<f64>() / 4.0,
            Self::Untyped => untyped,
            Self::Melee => values[0],
            Self::Projectile => values[1],
            Self::Spell => values[2],
            Self::SpellProjectile => values[3],
        }
    }

    pub(crate) fn spell_share(self) -> f64 {
        self.select([0.0, 0.0, 1.0, 1.0], 0.0)
    }

    pub(crate) fn projectile_share(self) -> f64 {
        self.select([0.0, 1.0, 0.0, 1.0], 0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Per-type array index convention (same as pool_damage): enum order, Physical=0 … Chaos=4.
    #[test]
    fn damage_type_index_convention() {
        assert_eq!(DamageType::Physical as usize, 0);
        assert_eq!(DamageType::Fire as usize, 1);
        assert_eq!(DamageType::Cold as usize, 2);
        assert_eq!(DamageType::Lightning as usize, 3);
        assert_eq!(DamageType::Chaos as usize, 4);
    }

    /// Vendor round = floor(x + 0.5) (Modules/Common.lua).
    #[test]
    fn vendor_round_half_up() {
        assert_eq!(vendor_round(357.142_857), 357.0);
        assert_eq!(vendor_round(0.5), 1.0);
        assert_eq!(vendor_round(124.999), 125.0);
    }

    /// Neutral ctx: identity shift, all multipliers 1 → damage taken = round(raw).
    #[test]
    fn neutral_ctx_identity() {
        let ctx = MitigationCtx::default();
        let (sum, parts) = taken_hit_from_damage(1000.0, DamageType::Fire, &ctx);
        assert_eq!(sum, 1000.0);
        assert_eq!(parts[DamageType::Fire as usize], 1000.0);
        assert_eq!(parts[DamageType::Physical as usize], 0.0);
    }
}

#[cfg(test)]
mod configured_hit_tests {
    use super::*;
    use crate::Modifier;

    #[test]
    fn selected_hit_uses_only_its_damage_taken_buckets() {
        let mut db = ModDb::new();
        db.add_mod(Modifier::number("AttackDamageTaken", ModType::Inc, -50.0));
        db.add_mod(Modifier::number(
            "DamageTakenFromAttacks",
            ModType::Base,
            -10.0,
        ));
        db.add_mod(Modifier::number(
            "PhysicalDamageTakenFromProjectileAttacks",
            ModType::Base,
            -5.0,
        ));
        db.add_mod(Modifier::number(
            "DamageTakenFromSpellProjectiles",
            ModType::Base,
            -7.0,
        ));
        for (category, flat, mult) in [
            (HitCategory::Average, -8.0, 0.75),
            (HitCategory::Untyped, 0.0, 1.0),
            (HitCategory::Melee, -10.0, 0.5),
            (HitCategory::Projectile, -15.0, 0.5),
            (HitCategory::Spell, 0.0, 1.0),
            (HitCategory::SpellProjectile, -7.0, 1.0),
        ] {
            let ctx = build_mitigation_ctx_for_category(
                &db,
                &CalcConfig::default(),
                &MitigationInputs::default(),
                category,
            );
            assert_eq!(ctx.taken_flat[0], flat);
            assert_eq!(ctx.after_reduction_multi[0], mult);
        }
    }

    #[test]
    fn impenetrable_shell_distant_armour_defense_excludes_60_and_applies_at_61() {
        let mut db = ModDb::new();
        db.add_mod(Modifier::number(
            "ArmourDefenseAgainstDistantHits",
            ModType::Base,
            100.0,
        ));
        let base_cfg = CalcConfig::default();

        // Excluded boundary: None and <= 60 units (6.0 m) do not trigger distant armour bonus.
        for distance in [None, Some(0.0), Some(60.0)] {
            let cfg = base_cfg.clone().with_skill_distance(distance);
            assert_eq!(
                armour_defence(&db, &cfg, HitCategory::Average, false),
                0.0,
                "distance={distance:?}"
            );
            assert_eq!(
                effective_applied_armour(&db, &cfg, 1000.0, 0.0, 0.0, DamageType::Physical),
                1000.0,
                "distance={distance:?}"
            );
        }

        // > 60 units (e.g. 61 units = 6.1 m) activates the bonus (100% -> 2x applied armour).
        let distant_cfg = base_cfg.clone().with_skill_distance(Some(61.0));
        assert_eq!(
            armour_defence(&db, &distant_cfg, HitCategory::Average, false),
            1.0
        );
        assert_eq!(
            effective_applied_armour(&db, &distant_cfg, 1000.0, 0.0, 0.0, DamageType::Physical),
            2000.0
        );

        // Takes the strongest applicable "Defend with" value rather than summing.
        db.add_mod(Modifier::number("ArmourDefense", ModType::Base, 50.0));
        assert_eq!(
            armour_defence(
                &db,
                &base_cfg.clone().with_skill_distance(Some(60.0)),
                HitCategory::Average,
                false
            ),
            0.5
        );
        assert_eq!(
            armour_defence(&db, &distant_cfg, HitCategory::Average, false),
            1.0
        );
    }
}
