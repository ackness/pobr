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

fn threshold_chance(
    contributing_hit: f64,
    threshold: Option<f64>,
    mult: f64,
    (base, inc, more): (f64, f64, f64),
) -> f64 {
    let from_hit = threshold
        .filter(|&t| t > 0.0 && contributing_hit > 0.0)
        .map_or(0.0, |t| contributing_hit / t * mult);
    (((from_hit + base) * (1.0 + inc / 100.0).max(0.0) * more.max(0.0)).clamp(0.0, 100.0)) / 100.0
}

fn resist_mult(build: &BuildSpec, dt: DamageType) -> f64 {
    (1.0 - build.scenario.enemy_resists[dt.idx()].clamp(-200.0, 90.0) / 100.0).max(0.0)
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
    let skill_ctx = super::build_skill_ctx(build, hits.hands.first().map(|h| h.slot));
    let dmg_ctx = |t| skill_ctx | TagMask::AILMENT | TagMask::DAMAGING_AILMENT | t;
    let (ign_ctx, bld_ctx, psn_ctx, shk_ctx) = (
        dmg_ctx(TagMask::IGNITE),
        dmg_ctx(TagMask::BLEED),
        dmg_ctx(TagMask::POISON),
        skill_ctx | TagMask::AILMENT | TagMask::SHOCK,
    );
    let eff = |ctx| {
        (1.0 + p.inc(ModKey::AilmentEffect, ctx) / 100.0).max(0.0)
            * p.more(ModKey::AilmentEffect, ctx).max(0.0)
    };
    let faster = |ctx| {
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
    let (ignite_mult, bleed_mult, poison_mult, shock_eff_mult) =
        (eff(ign_ctx), eff(bld_ctx), eff(psn_ctx), eff(shk_ctx));
    let (ignite_faster, bleed_faster, poison_faster) =
        (faster(ign_ctx), faster(bld_ctx), faster(psn_ctx));
    let crit_ailment_eff = p.inc(ModKey::CritAilmentEffect, skill_ctx);
    let (ignite_terms, shock_terms) = (chance_terms(ign_ctx), chance_terms(shk_ctx));
    let (bleed_base, bleed_inc, bleed_more) = chance_terms(bld_ctx);
    let raw_poison = threshold_chance(0.0, None, 0.0, chance_terms(psn_ctx));
    let flag = |f| p.flag(f, skill_ctx);
    let (bleed_to_psn, psn_to_bleed) = (
        flag(FlagId::BleedBecomesPoison),
        flag(FlagId::PoisonBecomesBleed),
    );
    let eff_bp = |local_bld: f64| {
        let rb = threshold_chance(
            0.0,
            None,
            0.0,
            (bleed_base + local_bld, bleed_inc, bleed_more),
        );
        match (bleed_to_psn, psn_to_bleed) {
            (true, false) => (0.0, (raw_poison + rb).clamp(0.0, 1.0)),
            (false, true) => ((rb + raw_poison).clamp(0.0, 1.0), 0.0),
            _ => (rb, raw_poison),
        }
    };
    let (mut eff_bleed_chance_best, mut eff_poison_chance_best) = eff_bp(0.0);
    let (lightning_can_ignite, all_damage_can_poison, poison_on_crit) = (
        flag(FlagId::LightningCanIgnite),
        flag(FlagId::AllDamageCanPoison),
        flag(FlagId::PoisonOnCrit),
    );
    let (no_elem, no_chaos) = (
        flag(FlagId::DealNoElementalDamage),
        flag(FlagId::DealNoChaosDamage),
    );
    let (cannot_ignite, cannot_bleed, cannot_shock) = (
        flag(FlagId::CannotIgnite) || no_elem,
        flag(FlagId::CannotBleed),
        flag(FlagId::CannotShock) || no_elem,
    );
    let aggravate_mult =
        1.0 + (p.eval(ModKey::AggravateBleedChance, bld_ctx, 0.0) / 100.0).clamp(0.0, 1.0);
    let poison_cap = (1.0 + p.base(ModKey::PoisonStackLimit, psn_ctx)).max(1.0);
    let poison_dur = (POISON_BASE_DURATION_S
        * (1.0 + p.inc(ModKey::AilmentDuration, psn_ctx) / 100.0).max(0.0)
        * p.more(ModKey::AilmentDuration, psn_ctx)
        / poison_faster)
        .max(0.0);
    let (fire_res_mult, phys_res_mult, chaos_res_mult) = (
        resist_mult(build, DamageType::Fire),
        resist_mult(build, DamageType::Physical),
        resist_mult(build, DamageType::Chaos),
    );
    let (enemy_dt_inc, enemy_dt_more) = (
        e.inc(ModKey::EnemyDamageTaken, skill_ctx),
        e.more(ModKey::EnemyDamageTaken, skill_ctx),
    );
    let withered_eff = (1.0 + p.inc(ModKey::WitheredEffect, skill_ctx) / 100.0).max(0.0);
    let withered_dt_inc =
        snap.var(ScenarioVar::WitheredStacks).clamp(0.0, 10.0) * (5.0 * withered_eff).floor();
    let dt_taken_mult = (1.0 + enemy_dt_inc / 100.0).max(0.0) * enemy_dt_more;
    let chaos_dt_taken_mult =
        (1.0 + (enemy_dt_inc + withered_dt_inc) / 100.0).max(0.0) * enemy_dt_more;
    let threshold = build.scenario.enemy_ailment_threshold;

    let (mut hit_ignite_best, mut hit_bleed_best) = (0.0_f64, 0.0_f64);
    let (mut hit_poison_capped_best, mut hit_poison_uncapped_sum) = (0.0_f64, 0.0_f64);
    let (mut shock_effect_best, mut ignite_chance_best, mut shock_chance_best) =
        (0.0_f64, 0.0_f64, 0.0_f64);

    for (hi, h) in hits.hands.iter().enumerate() {
        let hand_aps = rates
            .per_hand_aps
            .get(hi)
            .copied()
            .unwrap_or(rates.combined_aps);
        let crit_on_hit = if h.hit_chance > 0.0 {
            (h.crit_chance / h.hit_chance).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let crit_ail = (1.0 + crit_on_hit * (crit_ailment_eff / 100.0)).max(0.0);
        let ignite_base = h.damaging_hit[DamageType::Fire.idx()]
            + if lightning_can_ignite {
                h.damaging_hit[DamageType::Lightning.idx()]
            } else {
                0.0
            };
        if !cannot_ignite && hand_aps > 0.0 && ignite_base > 0.0 {
            let ch = threshold_chance(
                ignite_base,
                threshold,
                IGNITE_CHANCE_MULTIPLIER,
                ignite_terms,
            );
            ignite_chance_best = ignite_chance_best.max(ch);
            hit_ignite_best = hit_ignite_best.max(
                ignite_base
                    * IGNITE_BASE_DPS_COEFF
                    * ignite_mult
                    * crit_ail
                    * ignite_faster
                    * fire_res_mult
                    * dt_taken_mult
                    * ch,
            );
        }

        let (hand_bleed_ch, hand_psn_base) = eff_bp(h.local_bleed_chance);
        eff_bleed_chance_best = eff_bleed_chance_best.max(hand_bleed_ch);
        let bleed_hit = h.damaging_hit[DamageType::Physical.idx()];
        if !cannot_bleed && hand_aps > 0.0 && hand_bleed_ch > 0.0 && bleed_hit > 0.0 {
            hit_bleed_best = hit_bleed_best.max(
                bleed_hit
                    * BLEED_BASE_DPS_COEFF
                    * bleed_mult
                    * crit_ail
                    * bleed_faster
                    * aggravate_mult
                    * phys_res_mult
                    * dt_taken_mult
                    * hand_bleed_ch,
            );
        }

        let poison_hit = if all_damage_can_poison {
            h.damaging_hit.iter().sum()
        } else {
            h.damaging_hit[DamageType::Physical.idx()] + h.damaging_hit[DamageType::Chaos.idx()]
        };
        let hand_psn_ch = if poison_on_crit && crit_on_hit > 0.0 {
            (hand_psn_base + crit_on_hit * (1.0 - hand_psn_base)).clamp(0.0, 1.0)
        } else {
            hand_psn_base
        };
        eff_poison_chance_best = eff_poison_chance_best.max(hand_psn_ch);

        let hand_psn = if no_chaos || hand_aps <= 0.0 {
            0.0
        } else if h.base_poison_dps > 0.0 {
            h.base_poison_dps
        } else if poison_dur > 0.0 && hand_psn_ch > 0.0 && poison_hit > 0.0 {
            let per_stack = poison_hit
                * POISON_BASE_DPS_COEFF
                * poison_mult
                * crit_ail
                * poison_faster
                * chaos_res_mult
                * chaos_dt_taken_mult;
            per_stack * (hand_aps * h.hit_chance * hand_psn_ch * poison_dur).min(poison_cap)
        } else {
            0.0
        };
        if hand_psn > 0.0 {
            if h.ignore_poison_cap {
                hit_poison_uncapped_sum += hand_psn;
            } else {
                hit_poison_capped_best = hit_poison_capped_best.max(hand_psn);
            }
        }

        let shock_base = h.damaging_hit[DamageType::Lightning.idx()];
        if !cannot_shock && hand_aps > 0.0 && shock_base > 0.0 {
            let ch = threshold_chance(shock_base, threshold, SHOCK_CHANCE_MULTIPLIER, shock_terms);
            shock_chance_best = shock_chance_best.max(ch);
            if ch > 0.0 {
                shock_effect_best =
                    shock_effect_best.max((SHOCK_BASE_EFFECT * shock_eff_mult).clamp(0.0, 1.0));
            }
        }
    }

    let ignite_dps = if cannot_ignite {
        0.0
    } else if build.base_ignite_dps > 0.0 {
        build.base_ignite_dps * ignite_mult * ignite_faster * fire_res_mult * dt_taken_mult
    } else {
        hit_ignite_best
    };

    let chaos_dot_dps = if !no_chaos && build.base_chaos_dot_dps > 0.0 {
        let mut dot_ctx = TagMask::CHAOS | TagMask::DOT;
        if build.spell_dmg_applies_to_dot {
            dot_ctx |= TagMask::SPELL;
        }
        (build.base_chaos_dot_dps
            * (1.0 + p.inc(ModKey::Damage, dot_ctx) / 100.0).max(0.0)
            * p.more(ModKey::Damage, dot_ctx)
            * chaos_res_mult
            * chaos_dt_taken_mult)
            .max(0.0)
    } else {
        0.0
    };

    AilmentsDot {
        ignite_dps,
        ignite_mult,
        ignite_chance: ignite_chance_best,
        bleed_dps: hit_bleed_best,
        bleed_chance: if cannot_bleed {
            0.0
        } else {
            eff_bleed_chance_best
        },
        poison_dps: hit_poison_capped_best + hit_poison_uncapped_sum,
        poison_chance: eff_poison_chance_best,
        shock_effect: shock_effect_best,
        shock_chance: shock_chance_best,
        chaos_dot_dps,
    }
}
