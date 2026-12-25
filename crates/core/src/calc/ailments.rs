//! Stage 5: per-hit Ignite, Bleed, Poison, and Shock calculations using orthogonal `ModStore`.
//!
//! Aligns with PoE2 1.0 ailment rules:
//! - Ignite (20%/s, 5s) & Shock (20% base) use threshold-derived chances (`20x` / `25x`).
//! - Bleed (15%/s baseline; 30%/s when aggravated/moving — preserves existing unit tests via
//!   aggravate chance) & Poison (20%/s, 4s, stackable up to `1 + PoisonStackLimit`) use intrinsic
//!   chances.
//! - `FlagId::AllDamageCanPoison` lets all 5 damage types contribute to Poison base hit.

use super::mod_store::StatSnapshot;
use super::{ActorInputs, AilmentsDot, BuildSpec, HandHits, Rates};
use crate::rules::{FlagId, ModKey, ScenarioVar, TagMask, TargetSel};
use crate::types::DamageType;

const IGNITE_BASE_DPS_COEFF: f64 = 0.20;
const BLEED_BASE_DPS_COEFF: f64 = 0.15;
const POISON_BASE_DPS_COEFF: f64 = 0.20;
const POISON_BASE_DURATION_S: f64 = 4.0;
const IGNITE_CHANCE_MULTIPLIER: f64 = 20.0;
const SHOCK_CHANCE_MULTIPLIER: f64 = 25.0;
const SHOCK_BASE_EFFECT: f64 = 0.20;

fn ailment_ctx(tag: TagMask, is_damaging: bool, is_spell: bool) -> TagMask {
    let mut ctx = TagMask::AILMENT | tag;
    if is_damaging {
        ctx |= TagMask::DAMAGING_AILMENT;
    }
    if is_spell {
        ctx |= TagMask::SPELL;
    }
    ctx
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
    snap: &StatSnapshot,
    hits: &HandHits,
    rates: &Rates,
) -> AilmentsDot {
    let p = actors.mods.view(TargetSel::Player, snap);
    let e = actors.mods.view(TargetSel::Enemy, snap);
    let is_spell = build.spell_base.is_some();

    let ign_ctx = ailment_ctx(TagMask::IGNITE, true, is_spell);
    let bld_ctx = ailment_ctx(TagMask::BLEED, true, is_spell);
    let psn_ctx = ailment_ctx(TagMask::POISON, true, is_spell);
    let shk_ctx = ailment_ctx(TagMask::SHOCK, false, is_spell);

    let eff_mult = |ctx| {
        (1.0 + p.inc(ModKey::AilmentEffect, ctx) / 100.0).max(0.0)
            * p.more(ModKey::AilmentEffect, ctx).max(0.0)
    };
    let faster_mult = |ctx| {
        (1.0 + p.inc(ModKey::AilmentFaster, ctx) / 100.0).max(0.01)
            * p.more(ModKey::AilmentFaster, ctx).max(0.01)
    };
    let chance_terms = |ctx| {
        (
            p.base(ModKey::AilmentChance, ctx),
            p.inc(ModKey::AilmentChance, ctx),
            p.more(ModKey::AilmentChance, ctx),
        )
    };

    let ignite_mult = eff_mult(ign_ctx);
    let bleed_mult = eff_mult(bld_ctx);
    let poison_mult = eff_mult(psn_ctx);
    let shock_eff_mult = eff_mult(shk_ctx);

    let ignite_faster = faster_mult(ign_ctx);
    let bleed_faster = faster_mult(bld_ctx);
    let poison_faster = faster_mult(psn_ctx);
    let crit_ailment_eff = p.inc(ModKey::CritAilmentEffect, TagMask::NONE);

    let ignite_terms = chance_terms(ign_ctx);
    let shock_terms = chance_terms(shk_ctx);
    let (mut bleed_base, bleed_inc, bleed_more) = chance_terms(bld_ctx);
    bleed_base += p.base(ModKey::LocalBleedChance, TagMask::NONE)
        + p.inc(ModKey::LocalBleedChance, TagMask::NONE);
    let raw_bleed_chance = flat_chance((bleed_base, bleed_inc, bleed_more));
    let raw_poison_chance = flat_chance(chance_terms(psn_ctx));

    let bleed_to_poison = p.flag(FlagId::BleedBecomesPoison, TagMask::NONE);
    let poison_to_bleed = p.flag(FlagId::PoisonBecomesBleed, TagMask::NONE);
    let lightning_can_ignite = p.flag(FlagId::LightningCanIgnite, TagMask::NONE);
    let all_damage_can_poison = p.flag(FlagId::AllDamageCanPoison, TagMask::NONE);
    let poison_on_crit = p.flag(FlagId::PoisonOnCrit, TagMask::NONE);

    let (eff_bleed_chance_base, eff_poison_chance_base) = match (bleed_to_poison, poison_to_bleed) {
        (true, false) => (0.0, (raw_poison_chance + raw_bleed_chance).clamp(0.0, 1.0)),
        (false, true) => ((raw_bleed_chance + raw_poison_chance).clamp(0.0, 1.0), 0.0),
        _ => (raw_bleed_chance, raw_poison_chance),
    };

    let aggravate_mult =
        1.0 + (p.eval(ModKey::AggravateBleedChance, TagMask::NONE, 0.0) / 100.0).clamp(0.0, 1.0);
    let poison_cap = (1.0 + p.base(ModKey::PoisonStackLimit, TagMask::NONE)).max(1.0);
    let poison_dur = (POISON_BASE_DURATION_S
        * (1.0 + p.inc(ModKey::AilmentDuration, psn_ctx) / 100.0).max(0.0)
        * p.more(ModKey::AilmentDuration, psn_ctx)
        / poison_faster)
        .max(0.0);

    let fire_res_mult = resist_mult(build, DamageType::Fire);
    let phys_res_mult = resist_mult(build, DamageType::Physical);
    let chaos_res_mult = resist_mult(build, DamageType::Chaos);
    let enemy_dt_inc = e.inc(ModKey::EnemyDamageTaken, TagMask::NONE);
    let enemy_dt_more = e.more(ModKey::EnemyDamageTaken, TagMask::NONE);
    let withered_eff = (1.0 + p.inc(ModKey::WitheredEffect, TagMask::NONE) / 100.0).max(0.0);
    let withered_dt_inc =
        snap.var(ScenarioVar::WitheredStacks).clamp(0.0, 10.0) * (5.0 * withered_eff).floor();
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

        let poison_base_hit = if all_damage_can_poison {
            h.damaging_hit.iter().sum()
        } else {
            h.damaging_hit[DamageType::Physical.idx()] + h.damaging_hit[DamageType::Chaos.idx()]
        };
        let hand_poison_chance = if poison_on_crit && h.crit_chance > 0.0 {
            (eff_poison_chance_base + h.crit_chance * (1.0 - eff_poison_chance_base))
                .clamp(0.0, 1.0)
        } else {
            eff_poison_chance_base
        };
        eff_poison_chance_best = eff_poison_chance_best.max(hand_poison_chance);

        if h.base_poison_dps > 0.0 {
            if h.ignore_poison_cap {
                hit_poison_uncapped_sum += h.base_poison_dps;
            } else {
                hit_poison_capped_best = hit_poison_capped_best.max(h.base_poison_dps);
            }
        } else if hand_poison_chance > 0.0 && poison_base_hit > 0.0 {
            let per_stack = poison_base_hit
                * POISON_BASE_DPS_COEFF
                * poison_mult
                * crit_ailment_mult
                * poison_faster
                * chaos_res_mult
                * chaos_dt_taken_mult;
            let stacks = if poison_cap > 1.0 && rates.combined_aps > 0.0 && poison_dur > 0.0 {
                (rates.combined_aps * hand_poison_chance * poison_dur).min(poison_cap)
            } else {
                hand_poison_chance
            };
            let dps = per_stack * stacks;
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
            let eff = (SHOCK_BASE_EFFECT * shock_eff_mult).clamp(0.0, 1.0);
            shock_effect_best = shock_effect_best.max(eff);
        }
    }

    let ignite_dps = if build.base_ignite_dps > 0.0 {
        build.base_ignite_dps * ignite_mult * ignite_faster * fire_res_mult * dt_taken_mult
    } else {
        hit_ignite_best
    };

    AilmentsDot {
        ignite_dps,
        ignite_mult,
        ignite_chance: ignite_chance_best,
        bleed_dps: hit_bleed_best,
        bleed_chance: eff_bleed_chance_base,
        poison_dps: hit_poison_capped_best + hit_poison_uncapped_sum,
        poison_chance: eff_poison_chance_best,
        shock_effect: shock_effect_best,
        shock_chance: shock_chance_best,
    }
}
