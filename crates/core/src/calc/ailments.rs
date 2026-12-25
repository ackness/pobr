//! Stage 5: per-hit Ignite, Bleed, Poison, and Shock calculations.
//!
//! Aligns with PoE2 / legacy PoBR ailment rules:
//! - Ignite & Shock are threshold-derived ailments:
//!   `chance_pct = ((contributing_hit / threshold * mult + base) * (1 + inc/100) * more).clamp(0, 100)`
//!   with `IGNITE_CHANCE_MULTIPLIER = 20.0` and `SHOCK_CHANCE_MULTIPLIER = 25.0`.
//!   When `enemy_ailment_threshold` is absent, only explicit `base` chance contributes (never guessed).
//! - Bleed & Poison are intrinsic-chance ailments:
//!   `chance_pct = (base * (1 + inc/100) * more).clamp(0, 100)` (0 unless granted).
//! - Faster-ailment modifiers are strictly scoped (`faster_burn_%` affects Ignite only,
//!   never Bleed or Poison; `DamagingAilment` affects all damaging ailments).

use super::{ActorInputs, AilmentsDot, BuildSpec, HandHits};
use crate::rules::{Scope, StatKey, TargetSel};
use crate::types::DamageType;

/// PoE2 base damaging ailment DPS coefficients (fraction of pre-mitigation hit per second).
const IGNITE_BASE_DPS_COEFF: f64 = 0.20;
const BLEED_BASE_DPS_COEFF: f64 = 0.15;
const POISON_BASE_DPS_COEFF: f64 = 0.20;
/// PoE2 threshold-derived ailment chance multipliers (percentage points per `hit / threshold`).
const IGNITE_CHANCE_MULTIPLIER: f64 = 20.0;
const SHOCK_CHANCE_MULTIPLIER: f64 = 25.0;
/// PoE2 base Shock magnitude (20% increased damage taken).
const SHOCK_BASE_EFFECT: f64 = 0.20;

fn effect_mult(actors: &ActorInputs, scope: Scope, is_damaging: bool, is_spell: bool) -> f64 {
    let mut inc = actors
        .player_mods
        .inc_sum(TargetSel::Player, StatKey::AilmentEffect(Scope::Ailment))
        + actors
            .player_mods
            .inc_sum(TargetSel::Player, StatKey::AilmentEffect(scope));
    let mut more = actors
        .player_mods
        .more_mult(TargetSel::Player, StatKey::AilmentEffect(Scope::Ailment))
        * actors
            .player_mods
            .more_mult(TargetSel::Player, StatKey::AilmentEffect(scope));

    if is_damaging {
        inc += actors.player_mods.inc_sum(
            TargetSel::Player,
            StatKey::AilmentEffect(Scope::DamagingAilment),
        );
        more *= actors.player_mods.more_mult(
            TargetSel::Player,
            StatKey::AilmentEffect(Scope::DamagingAilment),
        );
    }
    if is_spell && matches!(scope, Scope::Ignite | Scope::Shock) {
        inc += actors
            .player_mods
            .inc_sum(TargetSel::Player, StatKey::AilmentEffect(Scope::Spell));
        more *= actors
            .player_mods
            .more_mult(TargetSel::Player, StatKey::AilmentEffect(Scope::Spell));
    }
    ((1.0 + inc / 100.0).max(0.0)) * more.max(0.0)
}

fn faster_mult(actors: &ActorInputs, scope: Scope) -> f64 {
    let inc = actors.player_mods.inc_sum(
        TargetSel::Player,
        StatKey::AilmentFaster(Scope::DamagingAilment),
    ) + actors
        .player_mods
        .inc_sum(TargetSel::Player, StatKey::AilmentFaster(scope));
    let more = actors.player_mods.more_mult(
        TargetSel::Player,
        StatKey::AilmentFaster(Scope::DamagingAilment),
    ) * actors
        .player_mods
        .more_mult(TargetSel::Player, StatKey::AilmentFaster(scope));
    ((1.0 + inc / 100.0).max(0.01)) * more.max(0.01)
}

fn chance_terms(actors: &ActorInputs, scope: Scope) -> (f64, f64, f64) {
    let own = actors
        .player_mods
        .entries
        .get(&(TargetSel::Player, StatKey::AilmentChance(scope)));
    let all = actors
        .player_mods
        .entries
        .get(&(TargetSel::Player, StatKey::AilmentChance(Scope::All)));
    let base = own.map_or(0.0, |b| b.base) + all.map_or(0.0, |b| b.base);
    let inc = own.map_or(0.0, |b| b.inc) + all.map_or(0.0, |b| b.inc);
    let more = actors
        .player_mods
        .more_mult(TargetSel::Player, StatKey::AilmentChance(scope))
        * actors
            .player_mods
            .more_mult(TargetSel::Player, StatKey::AilmentChance(Scope::All));
    (base, inc, more)
}

fn threshold_chance(
    contributing_hit: f64,
    threshold: Option<f64>,
    mult: f64,
    (base, inc, more): (f64, f64, f64),
) -> f64 {
    let from_hit = match threshold {
        Some(t) if t > 0.0 && contributing_hit > 0.0 => contributing_hit / t * mult,
        _ => 0.0,
    };
    let raw_pct = (from_hit + base) * (1.0 + inc / 100.0).max(0.0) * more.max(0.0);
    (raw_pct.clamp(0.0, 100.0)) / 100.0
}

fn flat_chance((base, inc, more): (f64, f64, f64)) -> f64 {
    let raw_pct = base * (1.0 + inc / 100.0).max(0.0) * more.max(0.0);
    (raw_pct.clamp(0.0, 100.0)) / 100.0
}

fn resist_mult(build: &BuildSpec, dt: DamageType) -> f64 {
    let res = build.scenario.enemy_resists[dt.idx()].clamp(-200.0, 90.0);
    (1.0 - res / 100.0).max(0.0)
}

pub(super) fn compute_ailments_dot(
    build: &BuildSpec,
    actors: &ActorInputs,
    hits: &HandHits,
) -> AilmentsDot {
    let is_spell = build.spell_base.is_some();

    let ignite_mult = effect_mult(actors, Scope::Ignite, true, is_spell);
    let bleed_mult = effect_mult(actors, Scope::Bleed, true, is_spell);
    let poison_mult = effect_mult(actors, Scope::Poison, true, is_spell);
    let shock_eff_mult = effect_mult(actors, Scope::Shock, false, is_spell);

    let ignite_faster = faster_mult(actors, Scope::Ignite);
    let bleed_faster = faster_mult(actors, Scope::Bleed);
    let poison_faster = faster_mult(actors, Scope::Poison);

    let crit_ailment_eff = actors
        .player_mods
        .inc_sum(TargetSel::Player, StatKey::CritAilmentEffect);

    let ignite_terms = chance_terms(actors, Scope::Ignite);
    let shock_terms = chance_terms(actors, Scope::Shock);
    let (mut bleed_base, bleed_inc, bleed_more) = chance_terms(actors, Scope::Bleed);
    bleed_base += actors
        .player_mods
        .entries
        .get(&(TargetSel::Player, StatKey::LocalBleedChance))
        .map_or(0.0, |b| b.base + b.inc);
    let raw_bleed_chance = flat_chance((bleed_base, bleed_inc, bleed_more));
    let raw_poison_chance = flat_chance(chance_terms(actors, Scope::Poison));

    let has_flag = |stat: StatKey| actors.player_mods.has_flag(TargetSel::Player, stat);
    let bleed_to_poison = has_flag(StatKey::BleedBecomesPoison);
    let poison_to_bleed = has_flag(StatKey::PoisonBecomesBleed);
    let lightning_can_ignite = has_flag(StatKey::LightningCanIgnite);
    let poison_on_crit = has_flag(StatKey::PoisonOnCrit);

    let (eff_bleed_chance_base, eff_poison_chance_base) = match (bleed_to_poison, poison_to_bleed) {
        (true, false) => (0.0, (raw_poison_chance + raw_bleed_chance).clamp(0.0, 1.0)),
        (false, true) => ((raw_bleed_chance + raw_poison_chance).clamp(0.0, 1.0), 0.0),
        _ => (raw_bleed_chance, raw_poison_chance),
    };

    let aggravate_chance =
        (actors
            .player_mods
            .eval(TargetSel::Player, StatKey::AggravateBleedChance, 0.0)
            / 100.0)
            .clamp(0.0, 1.0);
    let aggravate_mult = 1.0 + aggravate_chance;

    let fire_res_mult = resist_mult(build, DamageType::Fire);
    let phys_res_mult = resist_mult(build, DamageType::Physical);
    let chaos_res_mult = resist_mult(build, DamageType::Chaos);
    let enemy_dt_inc = actors
        .player_mods
        .inc_sum(TargetSel::Enemy, StatKey::EnemyDamageTaken(Scope::All));
    let enemy_dt_more = actors
        .player_mods
        .more_mult(TargetSel::Enemy, StatKey::EnemyDamageTaken(Scope::All));
    let withered_dt_inc = build
        .scenario
        .vars
        .get(&crate::rules::ScenarioVar::WitheredStacks)
        .copied()
        .unwrap_or(0.0)
        .clamp(0.0, 10.0)
        * (5.0
            * (1.0
                + actors
                    .player_mods
                    .inc_sum(TargetSel::Player, StatKey::WitheredEffect)
                    / 100.0)
                .max(0.0))
        .floor();
    let dt_taken_mult = (1.0 + enemy_dt_inc / 100.0).max(0.0) * enemy_dt_more;
    let chaos_dt_taken_mult =
        (1.0 + (enemy_dt_inc + withered_dt_inc) / 100.0).max(0.0) * enemy_dt_more;
    let threshold = build.scenario.enemy_ailment_threshold;

    let mut hit_ignite_best = 0.0_f64;
    let mut hit_bleed_best = 0.0_f64;
    let mut hit_poison_capped_best = 0.0_f64;
    let mut hit_poison_uncapped_sum = 0.0_f64;
    let mut shock_effect_best = 0.0_f64;
    let mut ignite_chance_best = 0.0_f64;
    let mut shock_chance_best = 0.0_f64;
    let mut eff_poison_chance_best = eff_poison_chance_base;

    for h in &hits.hands {
        let crit_ailment_mult = if h.crit_chance > 0.0 && crit_ailment_eff != 0.0 {
            (1.0 + h.crit_chance * (crit_ailment_eff / 100.0)).max(0.0)
        } else {
            1.0
        };

        let ignite_base = h.damaging_hit[DamageType::Fire.idx()]
            + if lightning_can_ignite {
                h.damaging_hit[DamageType::Lightning.idx()]
            } else {
                0.0
            };
        let hand_ignite_chance = if ignite_base > 0.0 {
            threshold_chance(
                ignite_base,
                threshold,
                IGNITE_CHANCE_MULTIPLIER,
                ignite_terms,
            )
        } else {
            0.0
        };
        ignite_chance_best = ignite_chance_best.max(hand_ignite_chance);
        if hand_ignite_chance > 0.0 && ignite_base > 0.0 {
            let dps = ignite_base
                * IGNITE_BASE_DPS_COEFF
                * ignite_mult
                * crit_ailment_mult
                * ignite_faster
                * fire_res_mult
                * dt_taken_mult
                * hand_ignite_chance;
            hit_ignite_best = hit_ignite_best.max(dps);
        }

        let bleed_base_hit = h.damaging_hit[DamageType::Physical.idx()];
        if eff_bleed_chance_base > 0.0 && bleed_base_hit > 0.0 {
            let dps = bleed_base_hit
                * BLEED_BASE_DPS_COEFF
                * bleed_mult
                * crit_ailment_mult
                * bleed_faster
                * aggravate_mult
                * phys_res_mult
                * dt_taken_mult
                * eff_bleed_chance_base;
            hit_bleed_best = hit_bleed_best.max(dps);
        }

        let hand_poison_chance = if poison_on_crit && h.crit_chance > 0.0 {
            (1.0 - (1.0 - eff_poison_chance_base) * (1.0 - h.crit_chance)).clamp(0.0, 1.0)
        } else {
            eff_poison_chance_base
        };
        eff_poison_chance_best = eff_poison_chance_best.max(hand_poison_chance);

        let poison_base =
            h.damaging_hit[DamageType::Physical.idx()] + h.damaging_hit[DamageType::Chaos.idx()];
        if hand_poison_chance > 0.0 && poison_base > 0.0 {
            let dps = poison_base
                * POISON_BASE_DPS_COEFF
                * poison_mult
                * crit_ailment_mult
                * poison_faster
                * chaos_res_mult
                * chaos_dt_taken_mult
                * hand_poison_chance;
            if h.ignore_poison_cap {
                hit_poison_uncapped_sum += dps;
            } else {
                hit_poison_capped_best = hit_poison_capped_best.max(dps);
            }
        }

        let shock_base = h.damaging_hit[DamageType::Lightning.idx()];
        let hand_shock_chance = if shock_base > 0.0 {
            threshold_chance(shock_base, threshold, SHOCK_CHANCE_MULTIPLIER, shock_terms)
        } else {
            0.0
        };
        shock_chance_best = shock_chance_best.max(hand_shock_chance);
        if hand_shock_chance > 0.0 && shock_base > 0.0 {
            shock_effect_best = shock_effect_best.max(SHOCK_BASE_EFFECT * shock_eff_mult);
        }
    }

    // Preserve authored E3 base ignite DPS and dual-wield poison cap competition.
    let ignite_dps = build.base_ignite_dps * ignite_mult * ignite_faster + hit_ignite_best;

    let mut capped_best = 0.0_f64;
    let mut uncapped_sum = 0.0_f64;
    for h in &hits.hands {
        if h.ignore_poison_cap {
            uncapped_sum += h.base_poison_dps;
        } else {
            capped_best = capped_best.max(h.base_poison_dps);
        }
    }
    let poison_dps =
        (capped_best + uncapped_sum) + (hit_poison_capped_best + hit_poison_uncapped_sum);

    AilmentsDot {
        ignite_dps,
        ignite_mult,
        ignite_chance: ignite_chance_best,
        bleed_dps: hit_bleed_best,
        bleed_chance: eff_bleed_chance_base,
        poison_dps,
        poison_chance: eff_poison_chance_best,
        shock_effect: shock_effect_best,
        shock_chance: shock_chance_best,
    }
}
