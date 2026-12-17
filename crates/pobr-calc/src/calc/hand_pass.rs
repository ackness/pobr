//! MH/OH dual pass and combineStat merging.
//!
//! PoB2's offence outer layer runs the pipeline once each for main hand and
//! off hand (`CalcOffence.lua:2369-2449`'s passList: one pass each for
//! `weapon1Attack`/`weapon2Attack`, labeled "Main Hand"/"Off Hand", each with
//! its own weaponData source and weapon1Cfg/weapon2Cfg); at the end,
//! `combineStat` (`:2451-2545`, 8 modes) merges the two hands per [`COMBINE_TABLE`].
//!
//! PoBR's shape: the orchestration layer (pobr-build's `calc_orchestrator`
//! weapon section) assembles the weapon bases into [`HandSource`]s, this
//! module runs `calculate_minimal_vs_enemy` once per source (per-hand
//! condition flips plus weapon base injected into [`MinimalInput`]), then merges per the vendor modes.
//!
//! ## Single-pass passthrough invariant (I3, the correctness proof for the fallback switch)
//!
//! - `passes` empty: equivalent to calling `calculate_minimal_vs_enemy`
//!   directly (a non-attack skill, vendor's single "Skill" pass).
//! - A single [`HandSource`]: when vendor's `not skillFlags.bothWeaponAttack`
//!   holds, **every** stat takes the OR passthrough (`:2453`
//!   `if mode == "OR" or not skillFlags.bothWeaponAttack`), and the output is
//!   **value-for-value equal** to "the weapon base folded into
//!   `MinimalInput` and run once" — pinned by the equivalence tests.
//!
//! ## Per-hand weapon flags
//!
//! Per-hand cfg has two flip paths (equivalent to PoB2's weapon1Cfg/weapon2Cfg):
//! 1. Condition (`MainHandAttack`/`OffHandAttack`);
//! 2. Weapon flags: `cfg.flags = cfg.flags.replace_weapon_flags(weapon.flags)` —
//!    when [`WeaponBase::flags`] is non-empty, the cfg's whole
//!    `WEAPON_SEGMENT` is replaced with **that hand's** weapon flags (so a
//!    `with Maces` mod's flag routing only reaches the matching hand); when
//!    empty (a non-weapon-attack source), it identically passes through the
//!    upstream flags unchanged. See the `ModFlags::replace_weapon_flags` docs for the equivalence proof.

use pobr_data::prelude::{ModFlags, SkillTypes};

use crate::{CalcConfig, CombineMode, HandTag, ModDb};

use super::PassCondition;
use super::formula::{FormulaBuilder, FormulaOp};
use super::offence::{
    ActionRateTerms, MinimalInput, MinimalOutput, calculate_minimal_vs_enemy, resolve_action_rate,
    scaled_skill_rate, shared_action_rate_terms,
};
use super::output::HandOutput;
use super::{BreakdownStep, round};

/// The stat a hand's Accuracy Rating is read by ("per 400 Accuracy Rating").
const HAND_ACCURACY: &str = "Accuracy";

/// The selected skill hits with both weapons on each use instead of alternating.
pub const SIMULTANEOUS_DUAL_WIELD_ATTACK: &str = "SimultaneousDualWieldAttack";

#[derive(Debug, Clone, Copy)]
pub(crate) struct HandCadence {
    pub(crate) shared_rate: Option<ActionRateTerms>,
    /// How often this hand actually attacks, not how fast it could attack alone.
    pub(crate) dps_rate: f64,
}

/// One hand's weapon base contribution (assembled by the orchestration
/// layer, already folded to exactly the same semantics as the current
/// `MinimalInput` injection: local mods × quality × skill baseMultiplier /
/// attackSpeedMultiplier are all already multiplied in).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct WeaponBase {
    /// Base hit damage lower/upper bound (added to `MinimalInput::base_hit_min/max`).
    pub hit_min: f64,
    pub hit_max: f64,
    /// Attack rate override (`Some` overrides
    /// `MinimalInput::base_action_rate`; `None`/non-positive means the input
    /// rate is used as-is — same semantics as the current orchestration's `w.attack_rate > 0.0` gate).
    pub attack_rate: Option<f64>,
    /// Weapon base crit chance after local modifiers (percentage points, e.g. 5.0).
    /// The orchestration layer injects this as `SkillBaseCritChance BASE`
    /// with a hand condition, keeping it separate from global crit increases.
    pub crit_chance: f64,
    /// This hand's ModFlags weapon flags (vendor `getWeaponFlags`, derived by
    /// the orchestration layer from `weapon_types.json` via
    /// `ModFlags::weapon_flags`). When non-empty, the per-hand cfg's weapon
    /// flag segment is replaced with this value (see the module docs); a
    /// non-weapon-attack source always has `NONE` (identically passes
    /// through the upstream cfg).
    pub flags: ModFlags,
    /// Base weapon strike range in game distance units (decimetres; /10 gives metres).
    pub range: f64,
}

/// Per-hand calculation context override (equivalent to PoB2's weapon1Cfg/weapon2Cfg).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct HandCfg {
    /// Condition flips (e.g. `("MainHandAttack", true)`).
    pub conditions: Vec<(String, bool)>,
}

/// A single hand's pass input.
#[derive(Debug, Clone, PartialEq)]
pub struct HandSource {
    pub label: HandTag,
    pub weapon: WeaponBase,
    pub cfg_overrides: HandCfg,
}

impl HandSource {
    /// Main hand pass: sets `MainHandAttack` true and `OffHandAttack` false (PoB2's weapon1Cfg).
    pub fn main_hand(weapon: WeaponBase) -> Self {
        Self {
            label: HandTag::MainHand,
            weapon,
            cfg_overrides: HandCfg {
                conditions: vec![
                    ("MainHandAttack".to_string(), true),
                    ("OffHandAttack".to_string(), false),
                ],
            },
        }
    }

    /// Off hand pass: sets `OffHandAttack` true and `MainHandAttack` false (PoB2's weapon2Cfg;
    /// a non-weapon-attack source like Shield Wall is also off-hand, `CalcOffence.lua:2418-2431`).
    pub fn off_hand(weapon: WeaponBase) -> Self {
        Self {
            label: HandTag::OffHand,
            weapon,
            cfg_overrides: HandCfg {
                conditions: vec![
                    ("MainHandAttack".to_string(), false),
                    ("OffHandAttack".to_string(), true),
                ],
            },
        }
    }
}

/// The end-of-pipeline merge table (a **verbatim copy** of vendor
/// `CalcOffence.lua`'s combineStat call sites; kept as a framework since this
/// mechanic's logic has been stable across versions). Currently covers the
/// stat subset the PoBR offence model implements plus already-planned
/// fields; vendor's remaining entries (the leech family `:4563-4587` all
/// DPS, the crossbow family `:4602-4610` all AVERAGE, the ailment family
/// `:5737-5755` AVERAGE/CHANCE_AILMENT/CHANCE) get added the same way once
/// the corresponding mechanic lands.
pub const COMBINE_TABLE: &[(&str, CombineMode)] = &[
    ("AccuracyHitChance", CombineMode::Average),      // :3023
    ("HitChance", CombineMode::Average),              // :3024
    ("Speed", CombineMode::HarmonicMean),             // :3026
    ("HitSpeed", CombineMode::Or),                    // :3027
    ("HitTime", CombineMode::Or),                     // :3028
    ("PreEffectiveCritChance", CombineMode::Average), // :4554
    ("CritChance", CombineMode::Crit { double_hits: false }), // :4555 (doubleHits flipped by skill data)
    ("PreEffectiveCritMultiplier", CombineMode::Average),
    ("CritMultiplier", CombineMode::Average), // :4557
    ("AverageDamage", CombineMode::Dps { double_hits: false }), // :4559
    ("DpsMultiplier", CombineMode::Dps { double_hits: false }),
    ("TotalDPS", CombineMode::Dps { double_hits: false }), // :4561
    ("StoredCombinedAvg", CombineMode::Dps { double_hits: false }), // :4588 (per damage type)
];

/// Looks up [`COMBINE_TABLE`]; the table's `double_hits` is a `false`
/// placeholder, flipped by the `double_hits` argument (vendor reads
/// `skillData.doubleHitsWhenDualWielding` inside combineStat).
pub fn combine_mode_for(stat: &str, double_hits: bool) -> Option<CombineMode> {
    COMBINE_TABLE
        .iter()
        .find(|(name, _)| *name == stat)
        .map(|(_, mode)| match mode {
            CombineMode::Dps { .. } => CombineMode::Dps { double_hits },
            CombineMode::Crit { .. } => CombineMode::Crit { double_hits },
            other => *other,
        })
}

/// The steps that merge the two hands' values of a [`COMBINE_TABLE`] stat:
/// the main-hand value, then the off-hand value folded in by the stat's
/// mode. The merged value comes from the same [`CombineMode::combine`] call
/// as [`combine_legs`]; `None` for a stat or mode without such steps.
pub(crate) fn combined_steps(
    stat: &str,
    main_hand: f64,
    off_hand: f64,
    double_hits: bool,
    scheduled: bool,
) -> Option<FormulaBuilder> {
    let mode = if scheduled && stat == "TotalDPS" {
        CombineMode::Add
    } else {
        combine_mode_for(stat, double_hits)?
    };
    let op = match mode {
        CombineMode::Average
        | CombineMode::Crit { double_hits: false }
        | CombineMode::Dps { double_hits: false } => FormulaOp::OffHandAverage,
        CombineMode::Add | CombineMode::Dps { double_hits: true } => FormulaOp::OffHandAdded,
        CombineMode::Crit { double_hits: true } => FormulaOp::OffHandEither,
        CombineMode::HarmonicMean => FormulaOp::OffHandAlternating,
        CombineMode::Or
        | CombineMode::Chance
        | CombineMode::ChanceAilment
        | CombineMode::CritBlend => return None,
    };
    let mut steps = FormulaBuilder::default();
    steps.set(FormulaOp::MainHand, main_hand, main_hand);
    steps.set(op, off_hand, mode.combine(&[main_hand, off_hand])?);
    Some(steps)
}

/// Result of running the dual pass: the merged output plus per-hand sub-tables.
#[derive(Debug, Clone, PartialEq)]
pub struct HandPassOutput {
    /// Output after combineStat (a single-hand build = OR passthrough, value-for-value equal to a single pass).
    pub combined: MinimalOutput,
    pub main_hand: Option<HandOutput>,
    pub off_hand: Option<HandOutput>,
}

/// Runs the offence pipeline once per hand source for an attack skill, then
/// merges per vendor combineStat.
///
/// - `passes` empty = a non-attack skill's single "Skill" pass: passes through to `calculate_minimal_vs_enemy`.
/// - `double_hits` selects the original double-hit merge modes for callers that
///   already supply counted hit passes. Skill stat mappings use a flag plus a
///   legacy DPS modifier instead.
pub fn run_hand_passes(
    db: &ModDb,
    enemy_db: &ModDb,
    cfg: &CalcConfig,
    passes: &[HandSource],
    input: &MinimalInput,
    double_hits: bool,
) -> HandPassOutput {
    match passes {
        [] => HandPassOutput {
            combined: calculate_minimal_vs_enemy(db, enemy_db, cfg, input),
            main_hand: None,
            off_hand: None,
        },
        [single] => {
            // Single hand: vendor's `not bothWeaponAttack` → every stat takes the OR passthrough (:2453).
            let leg = run_single_pass(db, enemy_db, cfg, single, input);
            let hand = HandOutput::from_minimal(&leg);
            let (main_hand, off_hand) = match single.label {
                HandTag::MainHand | HandTag::Single => (Some(hand), None),
                HandTag::OffHand => (None, Some(hand)),
            };
            HandPassOutput {
                combined: leg,
                main_hand,
                off_hand,
            }
        }
        [first, second, ..] => {
            debug_assert_eq!(passes.len(), 2, "passList has at most two passes, MH/OH");
            let [(_, mh_cfg, mh_input), (_, oh_cfg, oh_input)] =
                dual_hand_scopes(db, cfg, [first, second], input, double_hits);
            let mh_leg = calculate_minimal_vs_enemy(db, enemy_db, &mh_cfg, &mh_input);
            let oh_leg = calculate_minimal_vs_enemy(db, enemy_db, &oh_cfg, &oh_input);
            let combined = combine_legs(
                &mh_leg,
                &oh_leg,
                double_hits,
                mh_cfg.hand_cadence.as_deref(),
            );
            HandPassOutput {
                combined,
                main_hand: Some(HandOutput::from_minimal(&mh_leg)),
                off_hand: Some(HandOutput::from_minimal(&oh_leg)),
            }
        }
    }
}

pub(crate) fn hand_scopes(
    db: &ModDb,
    cfg: &CalcConfig,
    hand_sources: &[HandSource],
    input: &MinimalInput,
    double_hits: bool,
) -> Vec<(HandTag, CalcConfig, MinimalInput)> {
    match hand_sources {
        [] => vec![(HandTag::Single, cfg.clone(), *input)],
        [hand] => {
            let (hand_cfg, hand_input) = hand_scope(db, hand, cfg, input);
            vec![(hand.label, hand_cfg, hand_input)]
        }
        [first, second, ..] => {
            dual_hand_scopes(db, cfg, [first, second], input, double_hits).into()
        }
    }
}

pub(crate) fn dual_hand_scopes(
    db: &ModDb,
    cfg: &CalcConfig,
    hands: [&HandSource; 2],
    input: &MinimalInput,
    double_hits: bool,
) -> [(HandTag, CalcConfig, MinimalInput); 2] {
    let mut scopes = hands.map(|hand| {
        let (hand_cfg, hand_input) = hand_scope(db, hand, cfg, input);
        (hand.label, hand_cfg, hand_input)
    });
    // Trigger source data does not identify a weapon hit. Its event cadence
    // is not the time it would take to use the attack manually.
    if !cfg.constants.poe_1_0_enemy_rules
        || !cfg.is_attack()
        || cfg.skill_types_intersect(SkillTypes::TRIGGERED)
        || cfg
            .skill_type_table
            .from_name("InbuiltTrigger")
            .is_some_and(|kind| cfg.skill_types_intersect(kind))
        || db.flag(cfg, "SkillIsTriggered")
    {
        return scopes;
    }

    let shared_rate = (double_hits || db.flag(cfg, SIMULTANEOUS_DUAL_WIELD_ATTACK)).then(|| {
        // 1.0.0 Player Changes: attacks that hit with both weapons at once use
        // the average attack speed. Average the two speeds in their own weapon
        // scopes before applying added attack time and caps to the one action.
        let speeds = scopes
            .each_ref()
            .map(|(_, cfg, input)| scaled_skill_rate(db, cfg, input));
        shared_action_rate_terms(db, cfg, input, speeds)
    });
    let dps_rate = shared_rate.map_or_else(
        || {
            // One hit from each hand in the time it takes to use both weapons.
            let rates = scopes
                .each_ref()
                .map(|(_, cfg, input)| resolve_action_rate(db, cfg, input));
            round(CombineMode::HarmonicMean.combine(&rates).unwrap()) / 2.0
        },
        |rate| rate.value,
    );
    let cadence = std::sync::Arc::new(HandCadence {
        shared_rate,
        dps_rate,
    });
    for (_, cfg, _) in &mut scopes {
        cfg.hand_cadence = Some(cadence.clone());
        cfg.conditions
            .insert(PassCondition::ScheduledDualWieldHits.as_str().into(), true);
        if let Some(channel) = shared_rate.and_then(|rate| rate.channel) {
            super::flameblast::set_burgeon_channel_time(db, cfg, channel.channel_time);
        }
    }
    scopes
}

/// Runs a single hand: the weapon base is injected into a copy of
/// `MinimalInput` (in exactly the same shape as the current orchestration
/// folding), then the pipeline is run once with per-hand condition flips applied.
fn run_single_pass(
    db: &ModDb,
    enemy_db: &ModDb,
    cfg: &CalcConfig,
    hand: &HandSource,
    input: &MinimalInput,
) -> MinimalOutput {
    let (hand_cfg, hand_input) = hand_scope(db, hand, cfg, input);
    calculate_minimal_vs_enemy(db, enemy_db, &hand_cfg, &hand_input)
}

/// Derives the per-hand calculation scope (weapon base injected into a copy
/// of `MinimalInput` + per-hand condition flips + weapon flag segment
/// replacement). Dual attacks build both of these scopes before working out
/// their actual weapon cadence.
///
/// The scope's stat snapshot carries this hand's Accuracy Rating: a weapon's
/// local accuracy and the hand's conditions make it a value of the hand, and
/// "1% increased Attack Speed per 400 Accuracy Rating" on an attack reads the
/// rating of the weapon it attacks with.
pub(crate) fn hand_scope(
    db: &ModDb,
    hand: &HandSource,
    cfg: &CalcConfig,
    input: &MinimalInput,
) -> (CalcConfig, MinimalInput) {
    let mut hand_input = *input;
    hand_input.base_hit_min += hand.weapon.hit_min;
    hand_input.base_hit_max += hand.weapon.hit_max;
    if let Some(rate) = hand.weapon.attack_rate
        && rate > 0.0
    {
        hand_input.base_action_rate = rate;
    }
    let mut hand_cfg = cfg.clone();
    match hand.label {
        HandTag::MainHand => {
            hand_cfg.conditions.insert("MainHandAttack".into(), true);
            hand_cfg.conditions.insert("OffHandAttack".into(), false);
        }
        HandTag::OffHand => {
            hand_cfg.conditions.insert("MainHandAttack".into(), false);
            hand_cfg.conditions.insert("OffHandAttack".into(), true);
        }
        HandTag::Single => {}
    }
    for (name, enabled) in &hand.cfg_overrides.conditions {
        hand_cfg.conditions.insert(name.clone(), *enabled);
    }
    // Per-hand weapon flags: when non-empty, replaces the cfg's weapon flag
    // segment with that hand's weapon flags (empty = identity, zero behavior
    // change for legacy flag tables / non-weapon-attack sources).
    hand_cfg.flags = hand_cfg.flags.replace_weapon_flags(hand.weapon.flags);
    let accuracy = super::offence::accuracy_terms(db, &hand_cfg, &hand_input).value;
    // Rules state "per N <stat>" as a multiplier of that name.
    hand_cfg.stats.insert(HAND_ACCURACY.into(), accuracy);
    hand_cfg.multipliers.insert(HAND_ACCURACY.into(), accuracy);
    // Re-resolve Burgeon channel duration using this hand's weapon rate, flags,
    // and accuracy (all ChannelCycle and continuous channelled attacks run here).
    super::flameblast::configure_burgeon(db, &mut hand_cfg, &hand_input);
    (hand_cfg, hand_input)
}

/// combineStat: merges the two legs per [`COMBINE_TABLE`] (vendor `:2451-2545` + call sites).
///
/// The defence/resource family (life/mana/resistances) isn't in passList
/// (vendor computes it globally outside the hand pass), so both legs' values
/// are always equal — takes the MH leg's value and debug-asserts they match.
fn combine_legs(
    mh: &MinimalOutput,
    oh: &MinimalOutput,
    double_hits: bool,
    cadence: Option<&HandCadence>,
) -> MinimalOutput {
    debug_assert_eq!(
        mh.life, oh.life,
        "the defence family isn't part of the hand-pass dimension"
    );
    debug_assert_eq!(
        mh.mana, oh.mana,
        "the defence family isn't part of the hand-pass dimension"
    );

    let combine = |stat: &str, mh_v: f64, oh_v: f64| -> f64 {
        let mode = combine_mode_for(stat, double_hits).unwrap_or_else(|| {
            unreachable!("combine_legs is only called for stats inside COMBINE_TABLE")
        });
        mode.combine(&[mh_v, oh_v])
            .expect("every mode in COMBINE_TABLE is self-computing")
    };

    // CritChance is internally a fraction (0..=1), but vendor's CRIT mode
    // formula is defined in percentage terms (the doubleHits cross term
    // divides by 100) -- convert to percentage space, merge, then convert back.
    let crit_chance =
        round(combine("CritChance", mh.crit_chance * 100.0, oh.crit_chance * 100.0) / 100.0);
    let pre_effective_crit_chance = round(
        combine(
            "PreEffectiveCritChance",
            mh.pre_effective_crit_chance * 100.0,
            oh.pre_effective_crit_chance * 100.0,
        ) / 100.0,
    );
    let crit_multiplier = round(combine(
        "CritMultiplier",
        mh.crit_multiplier,
        oh.crit_multiplier,
    ));
    let pre_effective_crit_multiplier = round(combine(
        "PreEffectiveCritMultiplier",
        mh.pre_effective_crit_multiplier,
        oh.pre_effective_crit_multiplier,
    ));
    let total_hit_avg = round(combine("AverageDamage", mh.total_hit_avg, oh.total_hit_avg));
    let hit_chance = round(combine("HitChance", mh.hit_chance, oh.hit_chance));
    let action_rate = cadence.and_then(|rate| rate.shared_rate).map_or_else(
        || round(combine("Speed", mh.action_rate, oh.action_rate)),
        |rate| rate.value,
    );
    let dps = round(if cadence.is_some() {
        mh.dps + oh.dps
    } else {
        combine("TotalDPS", mh.dps, oh.dps)
    });

    let mut hit_calcs = mh.hit_calcs.clone();
    // Chance and expected hits are per Slam, even when both weapons hit.
    // The damage of each hand already includes its own Mace modifier.
    let other = oh.hit_calcs.dps.aftershocks;
    let shocks = &mut hit_calcs.dps.aftershocks;
    shocks.chance = (shocks.chance + other.chance) / 2.0;
    shocks.hits = (shocks.hits + other.hits) / 2.0;
    hit_calcs.dps.hit_rate_multiplier = combine(
        "DpsMultiplier",
        mh.hit_calcs.dps.hit_rate_multiplier,
        oh.hit_calcs.dps.hit_rate_multiplier,
    );
    hit_calcs.dps.dps_multiplier = combine(
        "DpsMultiplier",
        mh.hit_calcs.dps.dps_multiplier,
        oh.hit_calcs.dps.dps_multiplier,
    );
    MinimalOutput {
        hit_calcs,
        // Defence/resource family: pass-independent, takes the MH leg.
        life: mh.life,
        mana: mh.mana,
        fire_resistance: mh.fire_resistance,
        cold_resistance: mh.cold_resistance,
        lightning_resistance: mh.lightning_resistance,
        max_fire_resistance: mh.max_fire_resistance,
        max_cold_resistance: mh.max_cold_resistance,
        max_lightning_resistance: mh.max_lightning_resistance,
        fire_resistance_over_cap: mh.fire_resistance_over_cap,
        cold_resistance_over_cap: mh.cold_resistance_over_cap,
        lightning_resistance_over_cap: mh.lightning_resistance_over_cap,
        fire_resistance_total: mh.fire_resistance_total,
        cold_resistance_total: mh.cold_resistance_total,
        lightning_resistance_total: mh.lightning_resistance_total,
        crit_chance,
        pre_effective_crit_chance,
        crit_multiplier,
        pre_effective_crit_multiplier,
        // Top-level component vector: currently takes the MH leg when dual
        // wielding (per-hand components live in HandOutput; migrating
        // ailment magnitude consumption to the Stored family is a wiring
        // task, and since the orchestration layer never produces a second
        // HandSource yet, there's no consumer exercising this branch).
        damage_components: mh.damage_components.clone(),
        total_hit_avg,
        average_damage: round(combine(
            "AverageDamage",
            mh.average_damage,
            oh.average_damage,
        )),
        accuracy: mh.accuracy,
        accuracy_hit_chance: (mh.accuracy_hit_chance + oh.accuracy_hit_chance) / 2.0,
        accuracy_hit_chance_uncapped: (mh.accuracy_hit_chance_uncapped
            + oh.accuracy_hit_chance_uncapped)
            / 2.0,
        hit_chance,
        action_rate,
        dps,
        // Stored family: CombinedAvg is merged with the DPS mode per damage
        // type as vendor does at :4588; Crit/HitAvg are per-leg diagnostic
        // values (vendor never merges these across hands), so the top level takes the MH leg.
        stored_crit_avg: mh.stored_crit_avg.clone(),
        stored_hit_avg: mh.stored_hit_avg.clone(),
        // min/max family, same as Crit/HitAvg: per-leg diagnostic values
        // (vendor never merges Stored min/max across hands; ailments merge
        // with the DPS CHANCE_AILMENT mode after computing per-hand), so the top level takes the MH leg.
        stored_ranges: mh.stored_ranges.clone(),
        stored_combined_avg: combine_stored_by_type(
            &mh.stored_combined_avg,
            &oh.stored_combined_avg,
            double_hits,
        ),
        mitigated_avg: combine_stored_by_type(&mh.mitigated_avg, &oh.mitigated_avg, double_hits),
        crit_avg: combine_stored_by_type(&mh.crit_avg, &oh.crit_avg, double_hits),
        breakdown: combined_breakdown(
            mh,
            crit_chance,
            crit_multiplier,
            total_hit_avg,
            hit_chance,
            action_rate,
            dps,
        ),
    }
}

/// Merged breakdown: reuses single-pass step names (display/CLI consumers
/// look values up by name); offence-family steps use the merged value, defence-family steps keep the MH leg.
fn combined_breakdown(
    mh: &MinimalOutput,
    crit_chance: f64,
    crit_multiplier: f64,
    total_hit_avg: f64,
    hit_chance: f64,
    action_rate: f64,
    dps: f64,
) -> Vec<BreakdownStep> {
    mh.breakdown
        .iter()
        .map(|step| {
            let value = match step.name {
                "crit_chance" => crit_chance,
                "crit_multiplier" => crit_multiplier,
                "total_hit_avg" => total_hit_avg,
                "hit_chance" => hit_chance,
                "action_rate" => action_rate,
                "dps" => dps,
                _ => step.value,
            };
            BreakdownStep {
                name: step.name,
                value,
            }
        })
        .collect()
}

/// Cross-hand merge for `Stored<Type>CombinedAvg` (vendor `:4588`'s per-damage-type DPS mode).
/// Merges the canonical [`super::damage::DAMAGE_TYPES`] union of types present in either hand;
/// a type missing from one hand is folded in as 0 (vendor's `or 0` semantics).
fn combine_stored_by_type(
    mh: &[(pobr_data::prelude::DamageType, f64)],
    oh: &[(pobr_data::prelude::DamageType, f64)],
    double_hits: bool,
) -> Vec<(pobr_data::prelude::DamageType, f64)> {
    let mode = combine_mode_for("StoredCombinedAvg", double_hits)
        .expect("StoredCombinedAvg is in COMBINE_TABLE");
    super::damage::DAMAGE_TYPES
        .iter()
        .filter_map(|ty| {
            let mh_v = mh.iter().find(|(mh_ty, _)| mh_ty == ty).map(|(_, v)| *v);
            let oh_v = oh.iter().find(|(oh_ty, _)| oh_ty == ty).map(|(_, v)| *v);
            if mh_v.is_none() && oh_v.is_none() {
                return None;
            }
            let combined = mode
                .combine(&[mh_v.unwrap_or(0.0), oh_v.unwrap_or(0.0)])
                .expect("DPS is a self-computing mode");
            Some((*ty, combined))
        })
        .collect()
}

impl HandOutput {
    /// Extracts combineStat's input surface from one leg's `MinimalOutput`.
    pub fn from_minimal(leg: &MinimalOutput) -> Self {
        Self {
            hit_calcs: leg.hit_calcs.clone(),
            accuracy: leg.accuracy,
            hit_chance: leg.hit_chance,
            crit_chance: leg.crit_chance,
            pre_effective_crit_chance: leg.pre_effective_crit_chance,
            crit_multiplier: leg.crit_multiplier,
            pre_effective_crit_multiplier: leg.pre_effective_crit_multiplier,
            speed: leg.action_rate,
            damage_components: leg.damage_components.clone(),
            average_hit: leg.total_hit_avg,
            average_damage: leg.average_damage,
            total_dps: leg.dps,
            //  Stored family (produced by crit_pass; the vendor-view input for ailment magnitude).
            stored_crit_avg: leg.stored_crit_avg.clone(),
            stored_hit_avg: leg.stored_hit_avg.clone(),
            stored_combined_avg: leg.stored_combined_avg.clone(),
            mitigated_avg: leg.mitigated_avg.clone(),
            crit_avg: leg.crit_avg.clone(),
            stored_ranges: leg.stored_ranges.clone(),
        }
    }
}
