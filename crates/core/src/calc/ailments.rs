//! Stage 5: per-hit Ignite, Bleed, Poison, and Shock calculations using orthogonal `ModStore`.
//!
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
        let rules = &self.snap.constants;
        let dps = fire
            * (rules.ignite_hit_damage_percent_per_minute / 6000.)
            * self.mult(ModKey::AilmentEffect, tag)
            * speed
            * self.dot_resist(enemy, build, ctx, DamageType::Fire)
            * enemy.mult(ModKey::EnemyDamageTaken, ctx | TagMask::DOT | TagMask::FIRE);
        (
            dps,
            rules.base_ignite_duration
                * self.mult(ModKey::AilmentDuration, tag)
                * self.snap.debuff_duration
                / speed,
        )
    }

    pub(crate) fn buildup(self, ctx: TagMask, kind: TagMask) -> f64 {
        use {FlagId as F, ModKey as K, TagMask as T};
        let swap = self.flag(F::StunToPin, ctx);
        if self.flag(F::CannotBuild, ctx | kind)
            || kind == T::FREEZE && self.flag(F::CannotFreeze, ctx)
            || kind == T::STUN && swap
        {
            return 0.;
        }
        // One query keeps generic modifiers additive and counts them only once on conversion.
        let tags = if kind == T::PIN && swap {
            kind | T::STUN
        } else {
            kind
        };
        let blunt = tags.matches(T::STUN, T::NONE)
            && self.snap.impact.blunt
            && !ctx.matches(T::MINION, T::NONE);
        let mut amount =
            100. * self.mult_with_inc(K::Buildup, ctx | tags, if blunt { 600. } else { 0. });
        if kind == T::STUN && self.snap.has_cond(crate::ConditionKey::EnemyDazed) {
            amount *= 1. + 0.5 * self.mult(K::BuffEffect, T::DAZE);
        }
        let threshold = if kind == T::STUN { T::STUN } else { T::AILMENT };
        amount / self.mult(K::EnemyThreshold, threshold).max(0.01)
    }

    pub(super) fn contribution(self, ctx: TagMask, kind: TagMask, hit: [f64; 5]) -> f64 {
        use TagMask as T;
        let native = match kind {
            T::FREEZE => T::COLD,
            T::SHOCK => T::LIGHTNING,
            T::IGNITE => T::FIRE,
            T::POISON => T::PHYS | T::CHAOS,
            _ => T::NONE,
        };
        DamageType::ALL
            .into_iter()
            .zip(hit)
            .filter_map(|(dt, amount)| {
                let tag = T::element_req(dt);
                (amount > 0.
                    && (native.matches(tag, T::NONE)
                        || self.flag(FlagId::Contributes, ctx | kind | tag)))
                .then_some(amount)
            })
            .sum()
    }

    /// Damage eligible for buildup before the enemy threshold, not an applied state.
    pub(super) fn controls(
        self,
        ctx: TagMask,
        hit: [f64; 5],
        allow_elemental: bool,
        row: &mut BTreeMap<String, f64>,
    ) -> TagMask {
        use TagMask as T;
        let c = &self.snap.constants;
        let stun = self.mult(ModKey::AilmentDuration, ctx | T::STUN);
        if stun != 1. {
            row.insert("stun_duration_mult".into(), 100. * stun);
        }
        let mut sources = T::NONE;
        for (kind, base, label) in [
            (T::PIN, c.pin_duration, "pin"),
            (
                T::ELECTROCUTE,
                c.electrocute_duration / 1000.,
                "electrocute",
            ),
        ] {
            let damage = self.contribution(ctx, kind, hit);
            if damage <= 0. || !allow_elemental && kind == T::ELECTROCUTE {
                continue;
            }
            sources |= kind;
            let factor = self.buildup(ctx, kind);
            let duration = if kind == T::PIN {
                kind
            } else {
                kind | T::AILMENT | T::NON_DAMAGING_AILMENT
            };
            let seconds = base
                * self.mult(ModKey::AilmentDuration, ctx | duration)
                * self.snap.debuff_duration;
            row.insert(format!("{label}_buildup_mult"), factor);
            row.insert(format!("{label}_buildup_hit"), damage * factor / 100.);
            row.insert(format!("{label}_duration_seconds"), seconds);
        }
        sources
    }
}

/// Mean of the highest k uniform rolls among n overlapping applications. Fractional
/// overlap and the chance of a critical per winning slot are steady-state estimates.
fn strongest(stacks: f64, cap: f64, crit: f64) -> (f64, f64) {
    if stacks <= cap {
        return (0.5, crit);
    }
    let roll = 1. - (cap + 1.) / (2. * (stacks + 1.));
    (roll, 1. - (1. - crit).powf(stacks / cap))
}

fn buildup(hit: f64, threshold: Option<f64>, mult: f64, (base, inc, more): (f64, f64, f64)) -> f64 {
    let from_hit = threshold
        .filter(|&t| t > 0.0 && hit > 0.0)
        .map_or(0.0, |t| hit / t * mult);
    (from_hit + base).max(0.) * (1.0 + inc / 100.0).max(0.0) * more.max(0.0)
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
    let c = &snap.constants;
    let ignite_rate = c.ignite_hit_damage_percent_per_minute / 6000.;
    let poison_rate = c.poison_hit_damage_percent_per_minute / 6000.;
    let skill_ctx = hits.skill_ctx;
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
    let (bleed_base, bleed_inc, bleed_more) =
        ch3(bld_ctx | super::skill_elem_mask(&build.active_skill_types));
    let chance = |v: f64| v.min(100.) / 100.;
    let raw_poison = chance(buildup(0., None, 0., ch3(psn_ctx)));
    let flag = |f| p.flag(f, skill_ctx);
    let [b2p, p2b, psn_crit, no_elem, no_chaos] = [
        FlagId::BleedBecomesPoison,
        FlagId::PoisonBecomesBleed,
        FlagId::PoisonOnCrit,
        FlagId::DealNoElementalDamage,
        FlagId::DealNoChaosDamage,
    ]
    .map(flag);
    let eff_bp = |local_bld: f64| {
        let rb = chance(buildup(
            0.,
            None,
            0.,
            (bleed_base + local_bld, bleed_inc, bleed_more),
        ));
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
    // A hit can aggravate an older bleed. Only an on-infliction roll affects this new one.
    if build.can_hit() {
        let age = snap.var(ScenarioVar::EnemyBleedAge);
        let mut chance = p.chance_on_hit(skill_ctx, TagMask::BLEED);
        if let Some(delay) = p
            .entries(ModKey::AggravateDelay, skill_ctx)
            .map(|m| m.val)
            .reduce(f64::min)
        {
            report.insert("aggravate_after_seconds".into(), delay);
            if age > delay {
                chance = 1.;
            }
        }
        if chance > 0. {
            report.insert("aggravate_on_hit_pct".into(), 100. * chance);
        }
    }
    let aggravated = if snap.has_cond(crate::ConditionKey::EnemyMoving)
        || snap.has_cond(crate::ConditionKey::BleedAggravated)
    {
        1.
    } else {
        (p.base(ModKey::AggravateBleedChance, bld_ctx) / 100.).clamp(0., 1.)
    };
    let bleed_rate = c.bleeding_hit_damage_percent_per_minute / 6000. * (1. + aggravated);
    let poison_cap = (1.0 + p.base(ModKey::PoisonStackLimit, psn_ctx)).max(1.0);
    let duration =
        |base: f64, tags| base * p.mult(ModKey::AilmentDuration, tags) * snap.debuff_duration;
    let poison_base = if flag(FlagId::PoisonUsesSkillDuration) {
        let (_, inc, more, _) = p.agg(ModKey::SkillDuration, psn_ctx);
        c.base_poison_duration * p.mult_with_inc(ModKey::AilmentDuration, psn_ctx, inc) * more
    } else {
        c.base_poison_duration * p.mult(ModKey::AilmentDuration, psn_ctx)
    } / psn_f;
    let poison_dur = poison_base * snap.debuff_duration;
    let bleed_duration = duration(c.base_bleeding_duration, bld_ctx) / bld_f;
    let ignite_duration = duration(c.base_ignite_duration, ign_ctx) / ign_f;
    // Against monsters, chill and shock last 8s. The shorter player durations apply to us.
    let control = |tag| skill_ctx | TagMask::AILMENT | TagMask::NON_DAMAGING_AILMENT | tag;
    let shock_duration = duration(c.base_shock_duration, control(TagMask::SHOCK));
    let freeze_duration = duration(c.freeze_duration, control(TagMask::FREEZE));
    let chill_duration = duration(c.base_chill_duration, control(TagMask::CHILL));
    if ignite_duration != c.base_ignite_duration {
        report.insert("ignite_duration_seconds".into(), ignite_duration);
    }
    if chill_duration != c.base_chill_duration {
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
    let threshold = build
        .scenario
        .enemy_ailment_threshold
        .map(|t| t * p.mult(ModKey::EnemyThreshold, TagMask::AILMENT));
    let contribution = |kind, damage| p.contribution(skill_ctx, kind, damage);
    let [mut hit_ign, mut hit_bld, mut psn_cap_best, mut psn_uncapped] = [0.0_f64; 4];
    let mut poison_per_application: f64 = 0.;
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
        let ignite_base = contribution(TagMask::IGNITE, h.hit.damaging_hit);
        if !cannot_ignite && hand_aps > 0.0 && ignite_base > 0.0 {
            if build.scenario.apply_crit_average && threshold.is_some() {
                // PoE2 1.0 sustained Ignite: cumulative Flammability over BaseFlammabilityDuration
                // (8s), plus strongest-active-Ignite roll selection & over-stacking crit probability
                // over BaseIgniteDuration (5s / faster).
                let ign_min = contribution(TagMask::IGNITE, h.hit.damaging_min);
                let ign_max = contribution(TagMask::IGNITE, h.hit.damaging_max);
                let raw_flam =
                    |hit| buildup(hit, threshold, c.ignite_chance_multiplier, ignite_terms);
                let avg_nc = (ign_min + ign_max) * 0.5;
                let flam_nc = raw_flam(avg_nc);
                let flam_cr = raw_flam(avg_nc * h.hit.crit_mult);
                let avg_flam = flam_nc * (1.0 - crit_on_hit) + flam_cr * crit_on_hit;
                let eff_aps = build.hit_rate_override.unwrap_or(hand_aps);
                let hit_rate = h.hit.hit_chance * eff_aps * hits.shotgun_mult.max(1.0);
                let other_flam = avg_flam
                    * (hit_rate * c.base_flammability_duration * snap.debuff_duration - 1.0)
                        .max(0.0);
                let ch_nc = chance(flam_nc + other_flam);
                let ch_cr = chance(flam_cr + other_flam);
                let ch = ch_nc * (1.0 - crit_on_hit) + ch_cr * crit_on_hit;
                ign_ch = ign_ch.max(ch);
                let ign_stacks = hit_rate * ch * ignite_duration;
                let (roll_frac, ign_crit) = strongest(ign_stacks, 1., crit_on_hit);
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
                            * ignite_rate
                            * ign_m
                            * crit_ail_eff
                            * ign_f
                            * fire_res
                            * dt_m
                            * active_ign,
                    );
                }
            } else {
                let ch = chance(buildup(
                    ignite_base,
                    threshold,
                    c.ignite_chance_multiplier,
                    ignite_terms,
                ));
                ign_ch = ign_ch.max(ch);
                hit_ign = hit_ign.max(
                    ignite_base * ignite_rate * ign_m * crit_ail * ign_f * fire_res * dt_m * ch,
                );
            }
        }
        let (hb_ch, hp_base) = eff_bp(h.local_bleed_chance);
        eff_bleed_ch = eff_bleed_ch.max(hb_ch);
        let bld_hit = h.hit.damaging_hit[0];
        if !cannot_bleed && hand_aps > 0.0 && hb_ch > 0.0 && bld_hit > 0.0 {
            let dps = bld_hit * bleed_rate * bld_m * crit_ail * bld_f * phys_res * dt_m;
            hit_bld = hit_bld.max(dps * hb_ch);
        }
        let psn_hit = contribution(TagMask::POISON, h.hit.damaging_hit);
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
            let scale = poison_rate * psn_m * psn_f;
            poison_per_application = poison_per_application.max(psn_hit * scale * crit_ail);
            let applications = hand_aps * h.hit.hit_chance * hp_ch * poison_dur;
            let source = if build.scenario.apply_crit_average {
                let poison_crit = if psn_crit {
                    crit_on_hit / hp_ch
                } else {
                    crit_on_hit
                };
                let (roll, crit) = strongest(applications, poison_cap, poison_crit);
                let lo = contribution(TagMask::POISON, h.hit.damaging_min);
                let hi = contribution(TagMask::POISON, h.hit.damaging_max);
                let mean = psn_hit / (1. + crit_on_hit * (h.hit.crit_mult - 1.));
                let base = mean + (hi - mean).max(0.) * (2. * roll - 1.);
                let critical = h.hit.crit_mult * (1. + crit_ailment_eff / 100.).max(0.);
                base.clamp(lo, hi) * (1. + crit * (critical - 1.))
            } else {
                psn_hit
            };
            let per_stack = source * scale * chaos_res * dt_m;
            let active = applications.min(poison_cap);
            if per_stack * active > psn_cap_best {
                report.insert("poison_duration_seconds".into(), poison_dur);
                report.insert("poison_active_stacks".into(), active);
                report.insert("poison_dps_per_stack".into(), per_stack);
            }
            per_stack * active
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
        let shk_base = contribution(TagMask::SHOCK, h.hit.damaging_hit);
        if !cannot_shock && hand_aps > 0.0 && shk_base > 0.0 {
            let ch = chance(buildup(
                shk_base,
                threshold,
                c.shock_chance_multiplier,
                shock_terms,
            ));
            shk_ch = shk_ch.max(ch);
            if ch > 0.0 {
                shk_eff = shk_eff.max((c.base_shock_magnitude / 100. * shk_m).clamp(0.0, 1.0));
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
        if skill_ctx.matches(TagMask::ATTACK, TagMask::HERALD | TagMask::SPELL) && build.can_hit() {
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
        poison_per_application,
        poison_duration: poison_base,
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
            // A reflected application has its own recipient, not the enemy's active stack pool.
            if tag == T::POISON && p.flag(FlagId::ReflectPoison, ctx) {
                let immune = p.entries(K::SelfImmunity, ctx).any(|e| {
                    e.req == tag && super::eval_tags(e.val, &e.tags, p.snap).is_some_and(|v| v > 0.)
                });
                let applies = !immune && avoid < 100. && self.ailments.poison_per_application > 0.;
                let taken = self.ailments.poison_per_application
                    * (1. - self.survival.resists[3] / 100.)
                    * p.incoming_mult(ctx | T::CHAOS | T::DOT)
                    * p.mult(K::SelfAilmentEffect, ctx);
                put(
                    name,
                    "reflected_dps_per_stack",
                    if applies { taken } else { 0. },
                    -1.,
                );
                if applies {
                    put(
                        name,
                        "reflected_duration_seconds",
                        self.ailments.poison_duration * p.mult(K::SelfAilmentDuration, ctx),
                        -1.,
                    );
                }
            }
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
