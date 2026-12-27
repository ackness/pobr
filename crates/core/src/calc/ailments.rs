//! Stage 5: per-hit Ignite, Bleed, Poison, and Shock calculations using orthogonal `ModStore`.
//!
//! Aligns with PoE2 1.0 ailment rules:
//! - Ignite (20%/s, 5s) & Shock (20% base) use threshold-derived chances (`20x` / `25x`).
//! - Bleed (15%/s baseline; 30%/s when aggravated/moving — preserves existing unit tests via
//!   aggravate chance) & Poison (20%/s, 4s, stackable up to `1 + PoisonStackLimit`) use intrinsic
//!   chances.
//! - `FlagId::AllDamageCanPoison` lets all 5 damage types contribute to Poison base hit.

use std::collections::BTreeMap;

use super::mod_store::StatSnapshot;
use super::{ActorInputs, AilmentsDot, BuildSpec, HandHits, Rates};
use crate::rules::{FlagId, ModKey, ScenarioVar, TagMask, TargetSel};
use crate::types::DamageType;

impl super::ModView<'_> {
    /// One sustained consumer on one target. Other skills supply an observed rate.
    fn decay_bonus(self, report: &mut BTreeMap<String, f64>) -> f64 {
        let drain = self.base(ModKey::DecayConsumption, TagMask::DOT);
        if drain <= 0. {
            return 0.;
        }
        let uptime = if self.snap.has_cond(crate::ConditionKey::EnemyAlwaysDecayed) {
            1.
        } else {
            (self.snap.var(ScenarioVar::ExternalDecayPerSecond) / drain).clamp(0., 1.)
        };
        report.insert("decay_consumption_per_second".into(), drain);
        report.insert("decay_uptime_pct".into(), 100. * uptime);
        self.base(ModKey::DecayBonusDps, TagMask::DOT) * uptime
    }

    fn dot_resist(self, e: Self, build: &BuildSpec, skill_ctx: TagMask, dt: DamageType) -> f64 {
        let mut r = build.scenario.enemy_resists[dt.idx()]
            + e.base(ModKey::EnemyResist, skill_ctx | TagMask::damage_ctx(dt));
        if dt == DamageType::Physical {
            r += 100. * self.snap.enemy_pdr(0.);
        }
        if matches!(
            dt,
            DamageType::Fire | DamageType::Cold | DamageType::Lightning
        ) && self.flag(
            FlagId::EnemyLowestElemRes,
            skill_ctx | TagMask::damage_ctx(dt),
        ) {
            r = build.scenario.enemy_resists[1..=3]
                .iter()
                .copied()
                .fold(f64::INFINITY, f64::min);
        }
        (1.0 - (r + self.snap.exposures[dt.idx()]).clamp(-200.0, 90.0) / 100.0).max(0.0)
    }

    /// A fixed fire amount can inflict an Ignite without creating a scalable hit.
    pub(super) fn unscaled_ignite(
        self,
        enemy: Self,
        build: &BuildSpec,
        ctx: TagMask,
        fire: f64,
    ) -> (f64, f64) {
        let tag = ctx | TagMask::IGNITE | TagMask::AILMENT | TagMask::DAMAGING_AILMENT;
        if [
            FlagId::CannotIgnite,
            FlagId::DealNoElementalDamage,
            FlagId::DealNoDot,
        ]
        .into_iter()
        .any(|f| self.flag(f, tag))
        {
            return (0., 0.);
        }
        let speed = self.mult(ModKey::AilmentFaster, tag).max(0.01);
        let dps = fire
            * 0.2
            * self.mult(ModKey::AilmentEffect, tag)
            * speed
            * self.dot_resist(enemy, build, ctx, DamageType::Fire)
            * enemy.mult(ModKey::EnemyDamageTaken, ctx | TagMask::DOT | TagMask::FIRE);
        (dps, 5. * self.mult(ModKey::AilmentDuration, tag) / speed)
    }

    pub(super) fn freeze_buildup(self, ctx: TagMask) -> f64 {
        if self.flag(FlagId::CannotFreeze, ctx) {
            return 0.;
        }
        100. * self.mult(ModKey::FreezeBuildup, ctx)
            * self.mult(ModKey::AilmentEffect, ctx | TagMask::FREEZE)
    }
}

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
    report: &mut BTreeMap<String, f64>,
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
        let (_, inc, more, _) = p.agg(ModKey::AilmentFaster, c);
        (1.0 + inc / 100.0).max(0.01) * more.max(0.01)
    };
    let ch3 = |c| {
        let (b, i, m, _) = p.agg(ModKey::AilmentChance, c);
        (b, i, m)
    };
    let [ign_m, bld_m, psn_m, shk_m] =
        [ign_ctx, bld_ctx, psn_ctx, shk_ctx].map(|c| p.mult(ModKey::AilmentEffect, c));
    let [ign_f, bld_f, psn_f] = [ign_ctx, bld_ctx, psn_ctx].map(faster);
    let crit_ailment_eff = p.inc(ModKey::CritAilmentEffect, skill_ctx);
    let (ignite_terms, shock_terms) = (ch3(ign_ctx), ch3(shk_ctx));
    let (bleed_base, bleed_inc, bleed_more) = ch3(bld_ctx);
    let raw_poison = threshold_chance(0.0, None, 0.0, ch3(psn_ctx));
    let flag = |f| p.flag(f, skill_ctx);
    let [
        b2p,
        p2b,
        lit_ign,
        chaos_shk,
        all_psn,
        psn_crit,
        no_elem,
        no_chaos,
    ] = [
        FlagId::BleedBecomesPoison,
        FlagId::PoisonBecomesBleed,
        FlagId::LightningCanIgnite,
        FlagId::ChaosCanShock,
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
    let duration = |base: f64, tags| (base * p.mult(ModKey::AilmentDuration, tags)).max(0.);
    let poison_dur = duration(4., psn_ctx) / psn_f;
    let bleed_duration = duration(5., bld_ctx) / bld_f;
    let ignite_duration = duration(5., ign_ctx) / ign_f;
    // Against monsters, chill and shock last 8s. The shorter player durations apply to us.
    let control = |tag| skill_ctx | TagMask::AILMENT | TagMask::NON_DAMAGING_AILMENT | tag;
    let shock_duration = duration(8., control(TagMask::SHOCK));
    let freeze_duration = duration(4., control(TagMask::FREEZE));
    let chill_duration = duration(8., control(TagMask::CHILL));
    if ignite_duration != 5. {
        report.insert("ignite_duration_seconds".into(), ignite_duration);
    }
    if chill_duration != 8. {
        report.insert("chill_duration_seconds".into(), chill_duration);
    }
    let [fire_res, phys_res, chaos_res] =
        [DamageType::Fire, DamageType::Physical, DamageType::Chaos]
            .map(|dt| p.dot_resist(e, build, skill_ctx, dt));
    let no_dot = flag(FlagId::DealNoDot);
    let dt_m = if no_dot {
        0.
    } else {
        e.mult(ModKey::EnemyDamageTaken, skill_ctx | TagMask::DOT)
    };
    let threshold = build.scenario.enemy_ailment_threshold;
    let [mut hit_ign, mut hit_bld, mut psn_cap_best, mut psn_uncapped] = [0.0_f64; 4];
    let [mut shk_eff, mut ign_ch, mut shk_ch] = [0.0_f64; 3];

    for (hi, h) in hits.hands.iter().enumerate() {
        let hand_aps = rates
            .per_hand_aps
            .get(hi)
            .copied()
            .unwrap_or(rates.combined_aps);
        let crit_on_hit = if h.hit.hit_chance > 0.0 {
            (h.hit.crit_chance / h.hit.hit_chance).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let crit_ail = (1.0 + crit_on_hit * (crit_ailment_eff / 100.0)).max(0.0);
        let ignite_base = h.hit.damaging_hit[1] + if lit_ign { h.hit.damaging_hit[3] } else { 0.0 };
        if !cannot_ignite && hand_aps > 0.0 && ignite_base > 0.0 {
            if build.scenario.apply_crit_average && threshold.is_some() {
                // PoE2 1.0 sustained Ignite: cumulative Flammability over BaseFlammabilityDuration
                // (8s), plus strongest-active-Ignite roll selection & over-stacking crit probability
                // over BaseIgniteDuration (5s / faster).
                let ign_min =
                    h.hit.damaging_min[1] + if lit_ign { h.hit.damaging_min[3] } else { 0.0 };
                let ign_max =
                    h.hit.damaging_max[1] + if lit_ign { h.hit.damaging_max[3] } else { 0.0 };
                let raw_flam = |hit: f64| -> f64 {
                    let from_hit = threshold
                        .filter(|&t| t > 0.0 && hit > 0.0)
                        .map_or(0.0, |t| hit / t * 20.0);
                    let (b, i, m) = ignite_terms;
                    ((from_hit + b) * (1.0 + i / 100.0).max(0.0) * m.max(0.0)).max(0.0)
                };
                let avg_nc = (ign_min + ign_max) * 0.5;
                let flam_nc = raw_flam(avg_nc);
                let flam_cr = raw_flam(avg_nc * h.hit.crit_mult);
                let avg_flam = flam_nc * (1.0 - crit_on_hit) + flam_cr * crit_on_hit;
                let eff_aps = build.hit_rate_override.unwrap_or(hand_aps);
                let hit_rate = h.hit.hit_chance * eff_aps * hits.shotgun_mult.max(1.0);
                let other_flam = avg_flam * (hit_rate * 8.0 - 1.0).max(0.0);
                let ch_nc = ((flam_nc + other_flam).clamp(0.0, 100.0)) / 100.0;
                let ch_cr = ((flam_cr + other_flam).clamp(0.0, 100.0)) / 100.0;
                let ch = ch_nc * (1.0 - crit_on_hit) + ch_cr * crit_on_hit;
                ign_ch = ign_ch.max(ch);
                let ign_stacks = hit_rate * ch * ignite_duration;
                let roll_frac = if ign_stacks > 1.0 {
                    ign_stacks / (ign_stacks + 1.0)
                } else {
                    0.5
                };
                let ign_crit = if crit_on_hit > 0.0 {
                    1.0 - (1.0 - crit_on_hit).powf(ign_stacks.max(1.0))
                } else {
                    0.0
                };
                let hit_roll = ign_min + (ign_max - ign_min) * roll_frac;
                let crit_roll = hit_roll * h.hit.crit_mult;
                let w_nc = ch_nc * (1.0 - ign_crit);
                let w_cr = ch_cr * ign_crit;
                let w_sum = w_nc + w_cr;
                if w_sum > 0.0 {
                    let base_val = (hit_roll * w_nc + crit_roll * w_cr) / w_sum;
                    let crit_ail_eff = (1.0 + (w_cr / w_sum) * (crit_ailment_eff / 100.0)).max(0.0);
                    let active_ign = ign_stacks.min(1.0);
                    hit_ign = hit_ign.max(
                        base_val
                            * 0.20
                            * ign_m
                            * crit_ail_eff
                            * ign_f
                            * fire_res
                            * dt_m
                            * active_ign,
                    );
                }
            } else {
                let ch = threshold_chance(ignite_base, threshold, 20.0, ignite_terms);
                ign_ch = ign_ch.max(ch);
                hit_ign = hit_ign
                    .max(ignite_base * 0.20 * ign_m * crit_ail * ign_f * fire_res * dt_m * ch);
            }
        }
        let (hb_ch, hp_base) = eff_bp(h.local_bleed_chance);
        eff_bleed_ch = eff_bleed_ch.max(hb_ch);
        let bld_hit = h.hit.damaging_hit[0];
        if !cannot_bleed && hand_aps > 0.0 && hb_ch > 0.0 && bld_hit > 0.0 {
            let dps = bld_hit * 0.15 * bld_m * crit_ail * bld_f * aggravate_mult * phys_res * dt_m;
            hit_bld = hit_bld.max(dps * hb_ch);
        }
        let psn_hit = if all_psn {
            h.hit.damaging_hit.iter().sum()
        } else {
            h.hit.damaging_hit[0] + h.hit.damaging_hit[4]
        };
        let hp_ch = if psn_crit && crit_on_hit > 0.0 {
            (hp_base + crit_on_hit * (1.0 - hp_base)).clamp(0.0, 1.0)
        } else {
            hp_base
        };
        eff_poison_ch = eff_poison_ch.max(hp_ch);
        let hand_psn = if no_chaos || no_dot || hand_aps <= 0.0 {
            0.0
        } else if h.base_poison_dps > 0.0 {
            h.base_poison_dps
        } else if poison_dur > 0.0 && hp_ch > 0.0 && psn_hit > 0.0 {
            let per_stack = psn_hit * 0.20 * psn_m * crit_ail * psn_f * chaos_res * dt_m;
            per_stack * (hand_aps * h.hit.hit_chance * hp_ch * poison_dur).min(poison_cap)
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
        let shk_base = h.hit.damaging_hit[3]
            + if chaos_shk {
                h.hit.damaging_hit[4]
            } else {
                0.0
            };
        if !cannot_shock && hand_aps > 0.0 && shk_base > 0.0 {
            let ch = threshold_chance(shk_base, threshold, 25.0, shock_terms);
            shk_ch = shk_ch.max(ch);
            if ch > 0.0 {
                shk_eff = shk_eff.max((0.20 * shk_m).clamp(0.0, 1.0));
            }
        }
    }

    let mut ignite_dps = if cannot_ignite {
        0.0
    } else if build.base_ignite_dps > 0.0 {
        build.base_ignite_dps * ign_m * ign_f * fire_res * dt_m
    } else {
        hit_ign
    };
    let mut dot = TagMask::DOT | TagMask::CHAOS;
    if build.spell_dmg_applies_to_dot {
        dot |= TagMask::SPELL;
    }
    let base = build.base_chaos_dot_dps + p.base(ModKey::Damage, TagMask::DOT | TagMask::CHAOS);
    let chaos_dot_dps = if !no_chaos
        && base > 0.
        && !(snap.elemental_archon && skill_ctx.matches(TagMask::SPELL, TagMask::NONE))
    {
        let dps = (base + p.decay_bonus(report)) * p.mult(ModKey::Damage, dot) * chaos_res * dt_m;
        report.insert("chaos_dot_dps".into(), dps);
        dps.max(0.)
    } else {
        0.
    };
    if actors.mods.contains(ModKey::Decay) {
        let mut per_second = p.eval(ModKey::Decay, dot, 0.).max(0.);
        if skill_ctx.matches(TagMask::ATTACK, TagMask::HERALD | TagMask::SPELL)
            && !build.deals_no_hit_damage
            && !build.deals_no_damage
        {
            let per_hit = p.eval(ModKey::Decay, skill_ctx, 0.);
            if per_hit > 0. {
                report.insert("decay_per_hit".into(), per_hit);
                per_second += rates.damage_per_second(
                    build,
                    hits.hands.iter().map(|h| per_hit * h.hit.hit_chance),
                ) * hits.shotgun_mult;
            }
        }
        if per_second > 0. {
            report.insert("decay_per_second".into(), per_second);
        }
    }
    // Ground from equipment never inherits links from the selected skill.
    let mut charm_ignite_dps = 0.;
    if actors.mods.contains(ModKey::GroundIgniteLifePct) {
        let local = super::ModStore::default();
        let global = p.for_skill(&local);
        let (per_pct, _) = global.unscaled_ignite(
            e.for_skill(&local),
            build,
            TagMask::NONE,
            snap.max_life / 100.,
        );
        let ground = |kind| (per_pct * global.base(ModKey::GroundIgniteLifePct, kind)).max(0.);
        if !global.flag(FlagId::CannotUseCharms, TagMask::NONE) {
            charm_ignite_dps = ground(TagMask::CHARM);
        }
        let trail = ground(TagMask::MOVE);
        if trail > 0. {
            report.insert("ground_ignite_dps".into(), trail);
            if snap.within(ScenarioVar::SecondsSinceIgnitedGroundDropped, 8.) {
                ignite_dps = ignite_dps.max(trail);
            }
        }
    }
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
        bleed_duration,
        shock_duration,
        freeze_duration,
        charm_ignite_dps,
    }
}

impl super::StageOutputs {
    // A chill modifier cannot affect freeze, nor does stun recovery shorten ailments.
    pub(crate) fn self_effects(&self) -> BTreeMap<String, BTreeMap<String, f64>> {
        use {ModKey as K, TagMask as T};
        let p = self.actors.mods.view(TargetSel::Player, &self.snapshot);
        let mut rows = BTreeMap::<String, BTreeMap<String, f64>>::new();
        let mut put = |name: &str, key: &str, value, neutral| {
            if value != neutral {
                rows.entry(name.to_owned())
                    .or_default()
                    .insert(key.to_owned(), value);
            }
        };
        for (name, tag) in T::AILMENTS {
            let category = match tag {
                T::BLEED | T::POISON => T::DAMAGING_AILMENT,
                T::IGNITE => T::DAMAGING_AILMENT | T::ELEM,
                _ => T::NON_DAMAGING_AILMENT | T::ELEM,
            };
            let ctx = tag | category | T::AILMENT;
            let mult = |k| 100. * p.mult(k, ctx);
            put(name, "duration_mult", mult(K::SelfAilmentDuration), 100.);
            put(name, "effect_mult", mult(K::SelfAilmentEffect), 100.);
            let avoid = p.base(K::SelfAilmentAvoidance, ctx).clamp(0., 100.);
            put(name, "avoidance_pct", avoid, 0.);
        }
        let mult = |k| 100. * p.mult(k, T::NONE);
        put("stun", "recovery_mult", mult(K::StunRecovery), 100.);
        put("slow", "effect_mult", mult(K::SlowEffectOnSelf), 100.);
        put(
            "withered",
            "effect_mult",
            100. * p.mult(K::SelfAilmentEffect, T::WITHER),
            100.,
        );
        rows
    }
}
