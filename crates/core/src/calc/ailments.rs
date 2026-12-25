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

fn threshold_chance(
    hit: f64,
    threshold: Option<f64>,
    mult: f64,
    (base, inc, more): (f64, f64, f64),
) -> f64 {
    let from_hit = threshold
        .filter(|&t| t > 0.0 && hit > 0.0)
        .map_or(0.0, |t| hit / t * mult);
    (((from_hit + base) * (1.0 + inc / 100.0).max(0.0) * more.max(0.0)).clamp(0.0, 100.0)) / 100.0
}

pub(super) fn compute_ailments_dot(
    build: &BuildSpec,
    actors: &ActorInputs,
    snap: &StatSnapshot,
    hits: &HandHits,
    rates: &Rates,
) -> AilmentsDot {
    let (p, e) = (
        actors.mods.view(TargetSel::Player, snap),
        actors.mods.view(TargetSel::Enemy, snap),
    );
    let skill_ctx = super::build_skill_ctx(build, hits.hands.first().map(|h| h.slot));
    let dmg_ctx = |t| skill_ctx | TagMask::AILMENT | TagMask::DAMAGING_AILMENT | t;
    let [ign_ctx, bld_ctx, psn_ctx] =
        [TagMask::IGNITE, TagMask::BLEED, TagMask::POISON].map(dmg_ctx);
    let shk_ctx = skill_ctx | TagMask::AILMENT | TagMask::SHOCK;
    let faster = |c| {
        (1.0 + p.inc(ModKey::AilmentFaster, c) / 100.0).max(0.01)
            * p.more(ModKey::AilmentFaster, c).max(0.01)
    };
    let chance_terms = |ctx| {
        (
            p.base(ModKey::AilmentChance, ctx),
            p.inc(ModKey::AilmentChance, ctx),
            p.more(ModKey::AilmentChance, ctx),
        )
    };
    let [ign_m, bld_m, psn_m, shk_m] =
        [ign_ctx, bld_ctx, psn_ctx, shk_ctx].map(|c| p.mult(ModKey::AilmentEffect, c));
    let [ign_f, bld_f, psn_f] = [ign_ctx, bld_ctx, psn_ctx].map(faster);
    let crit_ailment_eff = p.inc(ModKey::CritAilmentEffect, skill_ctx);
    let (ignite_terms, shock_terms) = (chance_terms(ign_ctx), chance_terms(shk_ctx));
    let (bleed_base, bleed_inc, bleed_more) = chance_terms(bld_ctx);
    let raw_poison = threshold_chance(0.0, None, 0.0, chance_terms(psn_ctx));
    let flag = |f| p.flag(f, skill_ctx);
    let [b2p, p2b, lit_ign, all_psn, psn_crit, no_elem, no_chaos] = [
        FlagId::BleedBecomesPoison,
        FlagId::PoisonBecomesBleed,
        FlagId::LightningCanIgnite,
        FlagId::AllDamageCanPoison,
        FlagId::PoisonOnCrit,
        FlagId::DealNoElementalDamage,
        FlagId::DealNoChaosDamage,
    ]
    .map(flag);
    let eff_bp = |local_bld: f64| {
        let rb = threshold_chance(
            0.0,
            None,
            0.0,
            (bleed_base + local_bld, bleed_inc, bleed_more),
        );
        match (b2p, p2b) {
            (true, false) => (0.0, (raw_poison + rb).clamp(0.0, 1.0)),
            (false, true) => ((rb + raw_poison).clamp(0.0, 1.0), 0.0),
            _ => (rb, raw_poison),
        }
    };
    let (mut eff_bleed_ch, mut eff_poison_ch) = eff_bp(0.0);
    let (cannot_ignite, cannot_bleed, cannot_shock) = (
        flag(FlagId::CannotIgnite) || no_elem,
        flag(FlagId::CannotBleed),
        flag(FlagId::CannotShock) || no_elem,
    );
    let aggravate_mult =
        1.0 + (p.eval(ModKey::AggravateBleedChance, bld_ctx, 0.0) / 100.0).clamp(0.0, 1.0);
    let poison_cap = (1.0 + p.base(ModKey::PoisonStackLimit, psn_ctx)).max(1.0);
    let poison_dur = (4.0 * p.mult(ModKey::AilmentDuration, psn_ctx) / psn_f).max(0.0);
    let res_m = |dt: DamageType| {
        (1.0 - build.scenario.enemy_resists[dt.idx()].clamp(-200.0, 90.0) / 100.0).max(0.0)
    };
    let [fire_res, phys_res, chaos_res] =
        [DamageType::Fire, DamageType::Physical, DamageType::Chaos].map(res_m);
    let (enemy_dt_inc, enemy_dt_more) = (
        e.inc(ModKey::EnemyDamageTaken, skill_ctx),
        e.more(ModKey::EnemyDamageTaken, skill_ctx),
    );
    let withered_eff = (1.0 + p.inc(ModKey::WitheredEffect, skill_ctx) / 100.0).max(0.0);
    let withered_inc =
        snap.var(ScenarioVar::WitheredStacks).clamp(0.0, 10.0) * (5.0 * withered_eff).floor();
    let dt_m = (1.0 + enemy_dt_inc / 100.0).max(0.0) * enemy_dt_more;
    let chaos_dt_m = (1.0 + (enemy_dt_inc + withered_inc) / 100.0).max(0.0) * enemy_dt_more;
    let threshold = build.scenario.enemy_ailment_threshold;
    let [mut hit_ign, mut hit_bld, mut psn_cap_best, mut psn_uncapped] = [0.0_f64; 4];
    let [mut shk_eff, mut ign_ch, mut shk_ch] = [0.0_f64; 3];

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
        let ignite_base = h.damaging_hit[1] + if lit_ign { h.damaging_hit[3] } else { 0.0 };
        if !cannot_ignite && hand_aps > 0.0 && ignite_base > 0.0 {
            let ch = threshold_chance(ignite_base, threshold, 20.0, ignite_terms);
            ign_ch = ign_ch.max(ch);
            hit_ign =
                hit_ign.max(ignite_base * 0.20 * ign_m * crit_ail * ign_f * fire_res * dt_m * ch);
        }
        let (hb_ch, hp_base) = eff_bp(h.local_bleed_chance);
        eff_bleed_ch = eff_bleed_ch.max(hb_ch);
        let bld_hit = h.damaging_hit[0];
        if !cannot_bleed && hand_aps > 0.0 && hb_ch > 0.0 && bld_hit > 0.0 {
            hit_bld = hit_bld.max(
                bld_hit
                    * 0.15
                    * bld_m
                    * crit_ail
                    * bld_f
                    * aggravate_mult
                    * phys_res
                    * dt_m
                    * hb_ch,
            );
        }
        let psn_hit = if all_psn {
            h.damaging_hit.iter().sum()
        } else {
            h.damaging_hit[0] + h.damaging_hit[4]
        };
        let hp_ch = if psn_crit && crit_on_hit > 0.0 {
            (hp_base + crit_on_hit * (1.0 - hp_base)).clamp(0.0, 1.0)
        } else {
            hp_base
        };
        eff_poison_ch = eff_poison_ch.max(hp_ch);
        let hand_psn = if no_chaos || hand_aps <= 0.0 {
            0.0
        } else if h.base_poison_dps > 0.0 {
            h.base_poison_dps
        } else if poison_dur > 0.0 && hp_ch > 0.0 && psn_hit > 0.0 {
            let per_stack = psn_hit * 0.20 * psn_m * crit_ail * psn_f * chaos_res * chaos_dt_m;
            per_stack * (hand_aps * h.hit_chance * hp_ch * poison_dur).min(poison_cap)
        } else {
            0.0
        };
        if hand_psn > 0.0 {
            if h.ignore_poison_cap {
                psn_uncapped += hand_psn;
            } else {
                psn_cap_best = psn_cap_best.max(hand_psn);
            }
        }
        let shk_base = h.damaging_hit[3];
        if !cannot_shock && hand_aps > 0.0 && shk_base > 0.0 {
            let ch = threshold_chance(shk_base, threshold, 25.0, shock_terms);
            shk_ch = shk_ch.max(ch);
            if ch > 0.0 {
                shk_eff = shk_eff.max((0.20 * shk_m).clamp(0.0, 1.0));
            }
        }
    }

    let ignite_dps = if cannot_ignite {
        0.0
    } else if build.base_ignite_dps > 0.0 {
        build.base_ignite_dps * ign_m * ign_f * fire_res * dt_m
    } else {
        hit_ign
    };
    let chaos_dot_dps = if !no_chaos && build.base_chaos_dot_dps > 0.0 {
        let dot_ctx = TagMask::CHAOS
            | TagMask::DOT
            | if build.spell_dmg_applies_to_dot {
                TagMask::SPELL
            } else {
                TagMask::NONE
            };
        (build.base_chaos_dot_dps * p.mult(ModKey::Damage, dot_ctx) * chaos_res * chaos_dt_m)
            .max(0.0)
    } else {
        0.0
    };
    AilmentsDot {
        ignite_dps,
        ignite_mult: ign_m,
        ignite_chance: ign_ch,
        bleed_dps: hit_bld,
        bleed_chance: if cannot_bleed { 0.0 } else { eff_bleed_ch },
        poison_dps: psn_cap_best + psn_uncapped,
        poison_chance: eff_poison_ch,
        shock_effect: shk_eff,
        shock_chance: shk_ch,
        chaos_dot_dps,
    }
}
