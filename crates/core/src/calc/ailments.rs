//! Stage 5: per-hit Ignite, Bleed, Poison, and Shock calculations using orthogonal `ModStore`.
//!
use std::collections::BTreeMap;

use super::hit::Roll;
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

    fn dot_taken(self, build: &BuildSpec, skill: TagMask, dt: DamageType) -> f64 {
        let enemy = self.for_target(TargetSel::Enemy);
        let player = self.for_target(TargetSel::Player);
        let ctx = skill | TagMask::DOT;
        let mut r = player.target_resist(enemy, build, ctx, dt);
        if dt == DamageType::Physical {
            r += 100. * self.snap.enemy_pdr(0., 0.);
        }
        (1. - r.clamp(-200., 90.) / 100.)
            * enemy.mult(ModKey::EnemyDamageTaken, ctx | TagMask::damage_ctx(dt))
    }

    /// A fixed fire amount can inflict an Ignite without creating a scalable hit.
    pub(crate) fn unscaled_ignite(self, build: &BuildSpec, ctx: TagMask, fire: f64) -> (f64, f64) {
        let tag = ctx | TagMask::IGNITE.ailment_ctx();
        let ignite_dt = if self.flag(FlagId::IgniteDealsChaos, ctx) {
            DamageType::Chaos
        } else {
            DamageType::Fire
        };
        let blocked_dt = if ignite_dt == DamageType::Chaos {
            FlagId::DealNoChaosDamage
        } else {
            FlagId::DealNoElementalDamage
        };
        if [FlagId::CannotBuild, blocked_dt, FlagId::DealNoDot]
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
            * self.dot_taken(build, ctx, ignite_dt);
        (
            dps,
            self.ailment_duration(ctx, TagMask::IGNITE, rules.base_ignite_duration) / speed,
        )
    }

    pub(crate) fn enemy_threshold_mult(self, kind: TagMask) -> f64 {
        self.for_target(TargetSel::Enemy)
            .mult(ModKey::EnemyThreshold, kind)
    }

    pub(crate) fn buildup(self, ctx: TagMask, kind: TagMask) -> f64 {
        self.buildup_with_inc(ctx, kind, 0.)
    }

    pub(crate) fn buildup_with_inc(self, ctx: TagMask, kind: TagMask, local_inc: f64) -> f64 {
        use {FlagId as F, ModKey as K, TagMask as T};
        let swap = self.flag(F::StunToPin, ctx);
        if self.flag(F::CannotBuild, ctx | kind.ailment_ctx()) || kind == T::STUN && swap {
            return 0.;
        }
        // One query keeps generic modifiers additive and counts them only once on conversion.
        let tags = if kind == T::PIN && swap {
            kind | T::STUN
        } else {
            kind
        };
        let extra = local_inc
            + if kind == T::ELECTROCUTE {
                self.snap.mark.electrocute
            } else {
                0.
            };
        let mut amount = 100. * self.mult_with_inc(K::Buildup, ctx | tags, extra);
        if kind == T::FREEZE {
            amount *= 1. + self.snap.mark.freeze / 100.;
        }
        if kind == T::STUN && self.snap.has_cond(crate::ConditionKey::EnemyDazed) {
            amount *= 1. + 0.5 * self.mult(K::BuffEffect, T::DAZE);
        }
        amount / self.enemy_threshold_mult(kind.ailment_ctx()).max(0.01)
    }

    pub(super) fn ailment_duration(self, ctx: TagMask, kind: TagMask, base: f64) -> f64 {
        let tags = ctx | kind.ailment_ctx();
        if self.flag(FlagId::CannotBuild, tags) {
            return 0.;
        }
        base * self.mult(ModKey::AilmentDuration, tags) * self.snap.debuff_duration
    }

    /// Chill uses damage as an input to magnitude. Immobilisation bonuses only scale Freeze.
    pub(super) fn cold_ailments(
        self,
        ctx: TagMask,
        hit: [f64; 5],
        prefix: &str,
        row: &mut BTreeMap<String, f64>,
    ) {
        use TagMask as T;
        self.chill(ctx, self.contribution(ctx, T::CHILL, hit), prefix, row);
        let freeze = self.contribution(ctx, T::FREEZE, hit);
        if freeze > 0. {
            let amount = freeze * self.buildup(ctx, T::FREEZE) / 100.;
            if amount > 0. {
                row.insert(format!("{prefix}freeze_buildup_hit"), amount);
            }
        }
    }

    pub(super) fn chill(
        self,
        ctx: TagMask,
        cold: f64,
        prefix: &str,
        row: &mut BTreeMap<String, f64>,
    ) {
        let tags = ctx | TagMask::CHILL.ailment_ctx();
        if cold > 0. && !self.flag(FlagId::CannotBuild, tags) {
            row.insert(
                format!("{prefix}chill_magnitude_hit"),
                cold * self.mult(ModKey::ChillDamage, tags),
            );
        }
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
        if allow_elemental {
            self.cold_ailments(ctx, hit, "", row);
        }
        let stun = self.mult(ModKey::AilmentDuration, ctx | T::STUN);
        if stun != 1. {
            row.insert("stun_duration_mult".into(), 100. * stun);
        }
        let chill = ctx | T::CHILL.ailment_ctx();
        let mult = |tags| 100. * self.mult(ModKey::AilmentEffect, tags);
        let normal = mult(chill);
        let critical = mult(chill | T::CRITICAL);
        if normal != 100. || critical != normal {
            let allowed = f64::from(allow_elemental && !self.flag(FlagId::CannotBuild, chill));
            row.insert("chill_effect_mult".into(), normal * allowed);
            if critical != normal {
                row.insert("critical_chill_effect_mult".into(), critical * allowed);
            }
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
            if damage <= 0.
                || !allow_elemental && kind == T::ELECTROCUTE
                || self.flag(FlagId::CannotBuild, ctx | kind.ailment_ctx())
            {
                continue;
            }
            sources |= kind;
            let factor = self.buildup(ctx, kind);
            let seconds = self.ailment_duration(ctx, kind, base);
            row.insert(format!("{label}_buildup_mult"), factor);
            row.insert(format!("{label}_buildup_hit"), damage * factor / 100.);
            row.insert(format!("{label}_duration_seconds"), seconds);
        }
        sources
    }
}

/// Expected applications in the overlap window and the strength of each roll.
#[derive(Clone, Copy)]
struct Applications {
    count: f64,
    lo: f64,
    hi: f64,
}

/// Rank applications on one target. Each hand and repeat has its own count,
/// with a joint distribution of damage and critical outcomes within the group.
fn strongest(k: f64, groups: &[Vec<Applications>]) -> (f64, f64) {
    let rolls = || groups.iter().flatten().filter(|r| r.count > 0.);
    let n: f64 = rolls().map(|r| r.count).sum();
    if n <= 0. {
        return (0., 0.);
    }
    if n <= k {
        let total = rolls().map(|r| r.count * (r.lo + r.hi) * 0.5).sum::<f64>();
        return (total / n, n);
    }
    let mut edges: Vec<_> = rolls().flat_map(|r| [r.lo, r.hi]).collect();
    if let [lo, hi] = edges[..] {
        return (hi - (hi - lo) * (k + 1.) / (2. * (n + 1.)), k);
    }

    // At CDF value f, exactly j rolls exceed the threshold with binomial probability p.
    // The remaining (k - j) slots are below it. Sum their share and its integral in f.
    let below = |f: f64| {
        let (mut share, mut integral) = (0., 0.);
        let mut p = f.powf(n);
        for j in 0..k as usize {
            if p == 0. || !p.is_finite() {
                break;
            }
            let j = j as f64;
            let fraction = (k - j) * p / k;
            share += fraction;
            integral += fraction * f * (k - j + 1.) / (2. * (n - j + 1.));
            p *= (n - j) / (j + 1.) * ((1. - f) / f);
        }
        (share, integral)
    };
    // Between successive endpoints the mixture CDF is linear or constant.
    // Integrating the share above each threshold gives the expected magnitude.
    edges.sort_by(f64::total_cmp);
    let mut mean = edges[0];
    for &[start, end] in edges.array_windows() {
        if start == end {
            continue;
        }
        let cdf = |x: f64| {
            rolls()
                .map(|roll| {
                    let (l, h) = (roll.lo, roll.hi);
                    let fraction = if l == h {
                        f64::from(start >= h)
                    } else {
                        ((x - l) / (h - l)).clamp(0., 1.)
                    };
                    roll.count * fraction
                })
                .sum::<f64>()
                / n
        };
        let (left, right) = (cdf(start), cdf(end));
        let (share, area) = below(left);
        let loss = if right - left <= f64::EPSILON.sqrt() {
            share
        } else {
            (below(right).1 - area) / (right - left)
        };
        // The mixture estimates overlaps, but a group entirely above or below
        // this interval contributes a known number of candidates.
        let mut certain = 0.;
        let mut possible = 0.;
        for group in groups {
            let count: f64 = group.iter().map(|r| r.count).sum();
            if group.iter().all(|r| r.count == 0. || r.lo >= end) {
                certain += count;
            }
            if group.iter().any(|r| r.count > 0. && r.hi > start) {
                possible += count;
            }
        }
        let above = (k * (1. - loss)).clamp(certain, possible).min(k);
        mean += (end - start) * above / k;
    }
    (mean, k)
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
    let p = actors.mods.view(TargetSel::Player, snap);
    let c = &snap.constants;
    let ignite_rate = c.ignite_hit_damage_percent_per_minute / 6000.;
    let skill_ctx = hits.skill_ctx;
    let [ign_ctx, bld_ctx, psn_ctx, shk_ctx] = [
        TagMask::IGNITE,
        TagMask::BLEED,
        TagMask::POISON,
        TagMask::SHOCK,
    ]
    .map(|kind| skill_ctx | kind.ailment_ctx());
    let faster = |c| {
        let (_, inc, more, ..) = p.agg(ModKey::AilmentFaster, c);
        (1.0 + inc / 100.0).max(0.01) * more.max(0.01)
    };
    let ch3 = |c| {
        let (b, i, m, ..) = p.agg(ModKey::AilmentChance, c);
        (b, i, m)
    };
    let [ignite, bleed, poison, shock] = [ign_ctx, bld_ctx, psn_ctx, shk_ctx]
        .map(|ctx| [ctx, ctx | TagMask::CRITICAL].map(|tags| p.mult(ModKey::AilmentEffect, tags)));
    let ign_m = ignite[0];
    let [ign_f, bld_f, psn_f] = [ign_ctx, bld_ctx, psn_ctx].map(faster);
    let poison_rate = c.poison_hit_damage_percent_per_minute / 6000. * psn_f;
    let (mut ignite_terms, shock_terms) = (ch3(ign_ctx), ch3(shk_ctx));
    if p.flag(FlagId::DoubleFlammability, ign_ctx) {
        ignite_terms.2 *= 2.;
    }
    if snap.has_cond(crate::ConditionKey::EnemyCoveredInAsh) {
        // BuffDefinitions::cover_in_ash grants only flammability_magnitude_+%_inflicted_on_self = 100 (no fire damage taken in PoE2 1.0).
        ignite_terms.2 *= 2.;
    }
    let bleed_terms = ch3(bld_ctx | super::skill_elem_mask(&build.active_skill_types));
    let poison_terms = ch3(psn_ctx);
    let chance = |v: f64| v.min(100.) / 100.;
    let flag = |f| p.flag(f, skill_ctx);
    let bleed_from_poison = flag(FlagId::BleedBecomesPoison);
    let poison_from_bleed = flag(FlagId::PoisonBecomesBleed);
    let psn_crit = flag(FlagId::PoisonOnCrit);
    let damage_mask = p.prohibited_damage(skill_ctx);
    let prohibited = |dt| damage_mask & TagMask::damage_ctx(dt) != TagMask::NONE;
    // Both replacements read the original bases. Increases and limits stay with the destination.
    let ailment_chances = |local: f64| {
        let bleed = bleed_terms.0 + local;
        let poison = poison_terms.0;
        let apply = |base, (_, inc, more)| chance(buildup(0., None, 0., (base, inc, more)));
        (
            apply(if bleed_from_poison { poison } else { bleed }, bleed_terms),
            apply(if poison_from_bleed { bleed } else { poison }, poison_terms),
        )
    };
    let (mut eff_bleed_ch, mut eff_poison_ch) = ailment_chances(0.);
    let blocked = |tags| p.flag(FlagId::CannotBuild, tags);
    let ignite_dt = if flag(FlagId::IgniteDealsChaos) {
        DamageType::Chaos
    } else {
        DamageType::Fire
    };
    let cannot_ignite = blocked(ign_ctx) || prohibited(ignite_dt);
    let cannot_bleed = !build.can_hit() || blocked(bld_ctx) || prohibited(DamageType::Physical);
    let cannot_shock = blocked(shk_ctx);
    // A higher limit does not establish how many of our ailments are on the target.
    let chill_ctx = skill_ctx | TagMask::CHILL.ailment_ctx();
    for (tags, key) in [(shk_ctx, "max_shocks"), (chill_ctx, "max_chills")] {
        if !blocked(tags) && p.flag(FlagId::DoubleAilmentLimit, tags) {
            report.insert(key.into(), 2.);
        }
    }
    if !blocked(chill_ctx)
        && let Some(cap) = p.agg(ModKey::MaxAilmentMagnitude, chill_ctx).3
    {
        report.insert("max_chill_magnitude_pct".into(), cap);
    }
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
    let cannot_poison = blocked(psn_ctx);
    let necrotic = flag(FlagId::NecroticPoison);
    // Gas clouds share a single Necrotic Poison, independent of the ordinary limit.
    let gas = build.deals_no_hit_damage
        && crate::resolve::has_ci(&build.active_skill_types, "CreatesGasCloud");
    let no_restack_non_necrotic = !necrotic && !gas && flag(FlagId::NoRestackNonNecroticPoison);
    let limit = if no_restack_non_necrotic {
        1.
    } else {
        (1. + p.base(ModKey::PoisonStackLimit, psn_ctx))
            .floor()
            .max(1.)
    };
    let duration = |kind, base| p.ailment_duration(skill_ctx, kind, base);
    let poison_base = if flag(FlagId::PoisonUsesSkillDuration) {
        let (_, inc, more, ..) = p.agg(ModKey::SkillDuration, psn_ctx);
        c.base_poison_duration * p.mult_with_inc(ModKey::AilmentDuration, psn_ctx, inc) * more
    } else {
        c.base_poison_duration * p.mult(ModKey::AilmentDuration, psn_ctx)
    } / psn_f;
    let poison_dur = poison_base * snap.debuff_duration;
    let bleed_duration = duration(TagMask::BLEED, c.base_bleeding_duration) / bld_f;
    let ignite_duration = duration(TagMask::IGNITE, c.base_ignite_duration) / ign_f;
    // Against monsters, chill and shock last 8s. The shorter player durations apply to us.
    let shock_duration = duration(TagMask::SHOCK, c.base_shock_duration);
    let freeze_duration = duration(TagMask::FREEZE, c.freeze_duration);
    let chill_duration = duration(TagMask::CHILL, c.base_chill_duration);
    if ignite_duration != c.base_ignite_duration {
        report.insert("ignite_duration_seconds".into(), ignite_duration);
    }
    if chill_duration != c.base_chill_duration {
        report.insert("chill_duration_seconds".into(), chill_duration);
    }
    let no_dot = flag(FlagId::DealNoDot);
    let taken = |dt| {
        if no_dot {
            0.
        } else {
            p.dot_taken(build, skill_ctx, dt)
        }
    };
    let [fire, phys, chaos] =
        [DamageType::Fire, DamageType::Physical, DamageType::Chaos].map(taken);
    let ignite_taken = if ignite_dt == DamageType::Chaos {
        chaos
    } else {
        fire
    };
    let threshold = build
        .scenario
        .enemy_ailment_threshold
        .map(|t| t * p.enemy_threshold_mult(TagMask::AILMENT));
    let contribution = |kind, damage| p.contribution(skill_ctx, kind, damage);
    let application = |r: &Roll, kind, count, scale: f64, effect: [f64; 2]| {
        let mean = contribution(kind, r.mean);
        let hi = if build.scenario.apply_crit_average {
            contribution(kind, r.max)
        } else {
            mean
        };
        let strength = scale * r.critical.unwrap_or(1.) * effect[usize::from(r.critical.is_some())];
        Applications {
            count: count * r.weight,
            lo: (2. * mean - hi).max(0.) * strength,
            hi: hi * strength,
        }
    };
    let [mut hit_bld, mut base_capped, mut base_uncapped] = [0.0_f64; 3];
    let can_poison = !cannot_poison && !prohibited(DamageType::Chaos) && !no_dot;
    let [mut capped, mut uncapped]: [Vec<Vec<Applications>>; 2] = [Vec::new(), Vec::new()];
    let mut poison_per_application: f64 = 0.;
    let [mut shk_eff, mut ign_ch, mut shk_ch] = [0.0_f64; 3];

    let hand_aps = rates.hand_hit_rate;
    let impacts = [(1., 1.), (hits.repeat_count, hits.repeat_damage)];
    let sustained = build.scenario.apply_crit_average && threshold.is_some();
    let flammability = |r: &Roll, scale| {
        let hit = contribution(TagMask::IGNITE, r.mean) * scale * r.critical.unwrap_or(1.);
        buildup(hit, threshold, c.ignite_chance_multiplier, ignite_terms)
    };
    let mut burns = Vec::new();
    let mut buildup_per_second = 0.;
    for h in &hits.hands {
        let crit_on_hit = if h.hit.hit_chance > 0.0 {
            (h.hit.crit_chance / h.hit.hit_chance).clamp(0.0, 1.0)
        } else {
            0.0
        };
        // Combine each roll's damage with its own additive magnitude before averaging.
        let q = if build.scenario.apply_crit_average {
            crit_on_hit
        } else {
            0.
        };
        let scales = |[normal, critical]: [f64; 2]| [normal, h.hit.crit_mult * critical];
        let magnitude = |effect, chance: f64| {
            let [normal, critical] = scales(effect);
            (1. - chance) * normal + chance * critical
        };
        let factor = magnitude([1., 1.], q);
        let rolls = || h.hit.dealt.rolls();
        if build.can_hit()
            && !cannot_ignite
            && contribution(TagMask::IGNITE, h.hit.damaging_hit) > 0.
        {
            if sustained {
                let rate = h.hit.hit_chance * hand_aps;
                let mut per_use = 0.;
                for (count, scale) in impacts {
                    if count <= 0. {
                        continue;
                    }
                    let average = rolls()
                        .map(|r| r.weight * flammability(r, scale))
                        .sum::<f64>();
                    burns.push((h, scale, average, rate * ignite_duration * count));
                    per_use += average * count;
                }
                buildup_per_second += per_use * rate;
            } else {
                burns.push((h, 1., 0., f64::from(hand_aps > 0.)));
            }
        }
        let (hb_ch, hp_base) = ailment_chances(h.local_bleed_chance);
        eff_bleed_ch = eff_bleed_ch.max(hb_ch);
        let bld_hit = contribution(TagMask::BLEED, h.hit.damaging_hit);
        if !cannot_bleed && hand_aps > 0.0 && hb_ch > 0.0 && bld_hit > 0.0 {
            let dps = bld_hit / factor * bleed_rate * magnitude(bleed, q) * bld_f * phys;
            hit_bld = hit_bld.max(dps * hb_ch);
        }
        let psn_hit = contribution(TagMask::POISON, h.hit.damaging_hit);
        let hp_ch = if build.deals_no_hit_damage {
            1.
        } else if psn_crit && crit_on_hit > 0.0 {
            (hp_base + crit_on_hit * (1.0 - hp_base)).clamp(0.0, 1.0)
        } else {
            hp_base
        };
        eff_poison_ch = eff_poison_ch.max(hp_ch);
        let bypass = !gas && (necrotic || (h.ignore_poison_cap && !no_restack_non_necrotic));
        if can_poison && h.base_poison_dps > 0. {
            // A supplied rate has no hit count. Keep it independent of cadence and repeats.
            let dps = h.base_poison_dps * poison[0] * psn_f * chaos * f64::from(hand_aps > 0.);
            if bypass {
                base_uncapped += dps;
            } else {
                base_capped = base_capped.max(dps);
            }
        } else if can_poison && poison_dur > 0. && hp_ch > 0. && psn_hit > 0. {
            let poison_crit = if psn_crit { q / hp_ch } else { q };
            let mean = psn_hit / factor;
            poison_per_application =
                poison_per_application.max(mean * poison_rate * magnitude(poison, poison_crit));
            let n = hand_aps.max(0.) * h.hit.hit_chance * poison_dur;
            let groups = if bypass { &mut uncapped } else { &mut capped };
            for (count, damage) in impacts {
                if count == 0. {
                    continue;
                }
                let group = rolls().map(|r| {
                    let ch = if psn_crit && q > 0. && !build.deals_no_hit_damage {
                        if r.critical.is_some() { 1. } else { hp_base }
                    } else {
                        hp_ch
                    };
                    application(r, TagMask::POISON, n * count * ch, damage, poison)
                });
                groups.push(group.collect());
            }
        }
        if build.can_hit() && !cannot_shock {
            // Threshold and cap apply to each mitigated roll, including critical retries.
            let [normal, critical] = h.hit.dealt.chances(|hit| {
                let damage = contribution(TagMask::SHOCK, hit);
                if damage > 0. {
                    chance(buildup(
                        damage,
                        threshold,
                        c.shock_chance_multiplier,
                        shock_terms,
                    ))
                } else {
                    0.
                }
            });
            let ch = normal + critical;
            shk_ch = shk_ch.max(ch);
            if ch > 0. {
                let effect = (normal * shock[0] + critical * shock[1]) / ch;
                shk_eff = shk_eff.max((c.base_shock_magnitude / 100. * effect).clamp(0., 1.));
            }
        }
    }

    if no_restack_non_necrotic {
        let total: f64 = capped.iter().flat_map(|g| g.iter()).map(|r| r.count).sum();
        if total > 1. {
            let scale = 1. / total;
            for g in &mut capped {
                for r in g {
                    r.count *= scale;
                }
            }
        }
    }
    let (best, active) = strongest(if gas { 1. } else { limit }, &capped);
    let (extra, count) = strongest(f64::INFINITY, &uncapped);
    let limited = best * poison_rate * chaos * active;
    let poison_dps = limited.max(base_capped) + extra * poison_rate * chaos * count + base_uncapped;
    let stacks = active + count;
    if poison_dps > 0. && limited >= base_capped && base_uncapped == 0. && stacks > 0. {
        report.insert("poison_duration_seconds".into(), poison_dur);
        report.insert("poison_active_stacks".into(), stacks);
        report.insert("poison_dps_per_stack".into(), poison_dps / stacks);
    }
    let corrosion = p.base(ModKey::CorrosionArmourBreakPct, skill_ctx) / 100.;
    if poison_dps > 0. && corrosion > 0. {
        let rate = poison_dps * corrosion * p.armour_break_mult(skill_ctx);
        if rate > 0. {
            report.insert("poison_armour_break_per_second".into(), rate);
            if poison_dur > 0. {
                report.insert("poison_armour_break_total".into(), rate * poison_dur);
            }
        }
    }
    let wither_ctx = skill_ctx | TagMask::WITHER;
    let wither_never_expires = p.flag(FlagId::WitherNeverExpires, wither_ctx);
    let (_, _, _, wither_base_ov, ..) = p.agg(ModKey::BuffDuration, wither_ctx);
    let wither_dur = wither_base_ov.unwrap_or(4.)
        * p.mult(ModKey::BuffDuration, wither_ctx)
        * snap.debuff_duration;
    if build.can_hit() && !hits.hands.is_empty() {
        let flat_wither = p.base(ModKey::WitherStacksOnHit, skill_ctx).max(0.);
        let thresh_pct = p.base(ModKey::WitherThresholdChance, skill_ctx).max(0.);
        let surpassing = p.flag(FlagId::SurpassingWither, skill_ctx);
        let (mut ch_sum, mut exp_sum) = (0., 0.);
        for h in &hits.hands {
            let on_hit_pct = p.base(ModKey::OnHitChance, h.ctx | TagMask::WITHER).max(0.);
            let (mut h_ch, mut h_exp) = (0., 0.);
            for r in h.hit.dealt.rolls() {
                let chaos_hit = r.hit[DamageType::Chaos.idx()];
                let from_thresh = threshold
                    .filter(|&t| t > 0. && chaos_hit > 0.)
                    .map_or(0., |t| chaos_hit / t * thresh_pct);
                let raw = (on_hit_pct + from_thresh) / 100.;
                let prob = if flat_wither >= 1. {
                    1.
                } else {
                    raw.clamp(0., 1.)
                };
                let stacks = flat_wither + if surpassing { raw } else { raw.clamp(0., 1.) };
                h_ch += r.weight * prob;
                h_exp += r.weight * stacks;
            }
            ch_sum += h_ch;
            exp_sum += h_exp;
        }
        let n_hands = hits.hands.len() as f64;
        let (wither_ch, wither_exp) = (ch_sum / n_hands, exp_sum / n_hands);
        if wither_ch > 0. {
            report.insert("wither_on_hit_pct".into(), 100. * wither_ch);
        }
        if wither_exp > 0. {
            report.insert("expected_wither_per_hit".into(), wither_exp);
        }
        if wither_never_expires {
            report.insert("wither_infinite_duration".into(), 1.);
        } else if wither_exp > 0. || wither_base_ov.is_some() {
            report.insert("wither_duration_seconds".into(), wither_dur);
        }
    } else if wither_never_expires {
        report.insert("wither_infinite_duration".into(), 1.);
    }

    // Flammability belongs to the target. Replace the current hit's average
    // contribution with its actual roll before testing its own Ignite chance.
    let total = buildup_per_second * c.base_flammability_duration * snap.debuff_duration;
    let mut ignites = Vec::new();
    for (h, scale, average, overlap) in burns {
        let other = (total - average).max(0.);
        let mut ch = 0.;
        let group = h.hit.dealt.rolls().map(|r| {
            let p = if h.always_ignite {
                1.
            } else {
                chance(flammability(r, scale) + other)
            };
            ch += r.weight * p;
            application(r, TagMask::IGNITE, overlap * p, scale, ignite)
        });
        ignites.push(group.collect());
        if scale == 1. {
            ign_ch = ign_ch.max(ch);
        }
    }
    let burn = |groups: &[_]| {
        let (best, stacks) = strongest(1., groups);
        best * ignite_rate * ign_f * ignite_taken * stacks
    };
    let mut ignite_dps = if cannot_ignite {
        0.0
    } else if build.base_ignite_dps > 0.0 {
        build.base_ignite_dps * ign_m * ign_f * ignite_taken
    } else if sustained {
        burn(&ignites)
    } else {
        // A single-hit preview cannot accumulate across attacks or hands.
        ignites.chunks(1).map(burn).fold(0., f64::max)
    };
    // Independent rates never borrow attack speed, critical rolls, penetration
    // or an ailment multiplier. Delivery modifiers require an explicit grant.
    let dot = TagMask::DOT | build.skill_dot_tags;
    let mut skill_dot_dps = 0.;
    for (name, kind) in crate::rules_damage::types() {
        let mut base = p.base(ModKey::Damage, TagMask::DOT | TagMask::element_req(kind));
        if kind == DamageType::Chaos {
            base += build.base_chaos_dot_dps;
        }
        if base <= 0. || prohibited(kind) {
            continue;
        }
        let element = TagMask::damage_ctx(kind);
        if kind == DamageType::Chaos {
            base += p.decay_bonus(report);
        }
        let dps = base * p.mult(ModKey::Damage, dot | element) * taken(kind);
        report.insert(format!("{name}_dot_dps"), dps);
        skill_dot_dps += dps.max(0.);
    }
    if actors.mods.contains(ModKey::Decay) {
        let mut per_second = p.eval(ModKey::Decay, dot | TagMask::CHAOS, 0.).max(0.);
        if skill_ctx.matches(TagMask::ATTACK, TagMask::HERALD | TagMask::SPELL) && build.can_hit() {
            let per_hit = p.eval(ModKey::Decay, skill_ctx, 0.);
            if per_hit > 0. {
                report.insert("decay_per_hit".into(), per_hit);
                per_second += rates
                    .damage_per_second(hits.hands.iter().map(|h| per_hit * h.hit.hit_chance))
                    * (1. + hits.repeat_count);
            }
        }
        if per_second > 0. {
            report.insert("decay_per_second".into(), per_second);
        }
    }
    if !cannot_ignite && (!ignites.is_empty() || build.base_ignite_dps > 0.) {
        let spread = p
            .entries(
                ModKey::IgniteSpreadRadius,
                skill_ctx | TagMask::IGNITE.ailment_ctx(),
            )
            .filter_map(|e| p.entry_value(e))
            .fold(0.0_f64, f64::max);
        if spread > 0. {
            let area = p.mult(ModKey::AreaOfEffect, skill_ctx | TagMask::AREA);
            report.insert(
                "ignite_spread_radius_m".into(),
                super::area_radius(spread, area),
            );
        }
    }
    // Ground from equipment never inherits links from the selected skill.
    let mut charm_ignite_dps = 0.;
    if actors.mods.contains(ModKey::GroundIgniteLifePct) {
        let global = p.global();
        let (per_pct, _) = global.unscaled_ignite(build, TagMask::NONE, snap.max_life / 100.);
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
        self_immunities: p.ailment_immunities(),
        ignite_dps,
        ignite_mult: ign_m,
        ignite_chance: ign_ch,
        bleed_dps: hit_bld,
        bleed_chance: if cannot_bleed { 0.0 } else { eff_bleed_ch },
        poison_dps,
        poison_chance: if cannot_poison { 0. } else { eff_poison_ch },
        poison_per_application,
        poison_duration: poison_base,
        shock_effect: shk_eff,
        shock_chance: shk_ch,
        skill_dot_dps,
        bleed_duration,
        shock_duration,
        freeze_duration,
        charm_ignite_dps,
    }
}

impl super::StageOutputs {
    // A chill modifier cannot affect freeze, nor does stun recovery shorten ailments.
    pub(crate) fn self_effects(&self) -> BTreeMap<String, BTreeMap<String, f64>> {
        use {FlagId as F, ModKey as K, TagMask as T};
        let p = self.actors.mods.view(TargetSel::Player, &self.snapshot);
        let avoidance = |key, ctx| p.base(key, ctx).clamp(0., 100.);
        let mut rows = BTreeMap::<String, BTreeMap<String, f64>>::new();
        let mut put = |name: &str, key: &str, value, neutral| {
            if value != neutral {
                rows.entry(name.to_owned())
                    .or_default()
                    .insert(key.to_owned(), value);
            }
        };
        let rating = self.survival.deflection_rating;
        if rating > 0. {
            put("deflection", "deflection_rating", rating, 0.);
            if let Some(chance) = self.survival.deflect_chance {
                put("deflection", "deflect_chance_pct", chance, -1.);
            }
        }
        for (name, tag) in T::AILMENTS {
            let ctx = tag.ailment_ctx();
            let immune = self.ailments.self_immunities.matches(tag, T::NONE);
            let duration = p.mult(K::SelfAilmentDuration, ctx);
            let effect = if p.flag(F::UnaffectedByAilment, ctx) {
                0.
            } else {
                p.mult(K::SelfAilmentEffect, ctx)
            };
            let avoid = avoidance(K::SelfAilmentAvoidance, ctx);
            put(name, "immune", f64::from(immune), 0.);
            put(
                name,
                "deflected_hit_immune",
                f64::from(p.flag(F::DeflectedHitImmune, ctx)),
                0.,
            );
            put(name, "duration_mult", 100. * duration, 100.);
            put(name, "effect_mult", 100. * effect, 100.);
            put(name, "avoidance_pct", avoid, 0.);
            for (event, field) in [
                (T::BANNER, "removed_on_banner_placement"),
                (T::WARCRY, "removed_on_warcry"),
            ] {
                let removed = p.flag(F::RemoveAilment, ctx | event);
                put(name, field, f64::from(removed), 0.);
            }
            // Reflection uses the player's mitigation and duration for one application.
            if tag == T::POISON && p.flag(F::ReflectPoison, ctx) {
                let poison = self.ailments.poison_per_application;
                let taken = if !immune && avoid < 100. && poison > 0. {
                    let seconds = self.ailments.poison_duration * duration;
                    put(name, "reflected_duration_seconds", seconds, -1.);
                    poison
                        * (1. - self.survival.resists[3] / 100.)
                        * p.incoming_mult(ctx | T::CHAOS | T::DOT)
                        * effect
                } else {
                    0.
                };
                put(name, "reflected_dps_per_stack", taken, -1.);
            }
        }
        for (name, tag) in T::OTHER_DEBUFFS {
            put(name, "immune", f64::from(p.immune(tag)), 0.);
            put(
                name,
                "deflected_hit_immune",
                f64::from(p.flag(F::DeflectedHitImmune, tag)),
                0.,
            );
        }
        if p.flag(F::EternalLife, T::NONE) {
            put("eternal_life", "locked_by_es", 1., 0.);
        }
        if p.immune(T::CURSE | T::ELEM) {
            put("curse", "elemental_resistance_penalty_mult", 0., 100.);
        }
        for (name, field, key, tag) in [
            ("stun", "recovery_mult", K::StunRecovery, T::STUN),
            ("block", "recovery_mult", K::StunRecovery, T::SHIELD),
            (
                "stun",
                "heavy_stun_decay_rate_mult",
                K::StunRecovery,
                T::ACTIVE_BLOCK,
            ),
            ("slow", "effect_mult", K::SlowEffectOnSelf, T::NONE),
            ("withered", "effect_mult", K::SelfAilmentEffect, T::WITHER),
            (
                "corrupted_blood",
                "effect_mult",
                K::SelfAilmentEffect,
                T::CORRUPTED_BLOOD,
            ),
            ("recoup", "recovery_mult", K::RecoupSpeed, T::NONE),
            ("armour_break", "effect_mult", K::ArmourBreakTaken, T::NONE),
        ] {
            put(name, field, 100. * p.mult(key, tag), 100.);
        }
        put(
            "corrupted_blood",
            "removed_per_second",
            p.base(K::ResourceLoss, T::CORRUPTED_BLOOD).max(0.),
            0.,
        );
        let cb_on_hit_pct = p
            .base(K::SelfCorruptedBloodOnHitPct, self.hits.skill_ctx)
            .max(0.);
        if cb_on_hit_pct > 0. && !self.hits.hands.is_empty() {
            let gained = if p.immune(T::CORRUPTED_BLOOD) {
                0.
            } else {
                self.snapshot.max_life * cb_on_hit_pct / 100.
            };
            put("corrupted_blood", "gained_on_hit", gained, -1.);
        }
        let enemy = p.for_target(TargetSel::Enemy);
        put(
            "block",
            "knockback_distance_mult",
            100. * enemy.mult(K::KnockbackDistance, T::ACTIVE_BLOCK),
            100.,
        );
        // A prevented amount and the damage that got through have different denominators.
        for (pool, key, tag) in [
            ("life_recoup", K::LifeRecoup, T::LIFE),
            ("mana_recoup", K::ManaRecoup, T::MANA),
            ("es_recoup", K::EsRecoup, T::ES),
        ] {
            let base = p.base(key, T::NONE);
            if tag == T::ES {
                put(pool, "any_taken_pct", base, 0.);
            }
            let deflected = p.base(K::DeflectedRecoup, tag);
            let channel = p.base(key, T::CHANNEL) - base;
            put(pool, "deflected_bonus_pct", deflected, 0.);
            put(pool, "channel_bonus_pct", channel, 0.);
            for (name, dt) in crate::rules_damage::types() {
                let kind = T::damage_ctx(dt);
                for (suffix, value, neutral) in [
                    ("taken", p.base(key, kind), base),
                    ("prevented", p.base(K::PreventedRecoup, kind | tag), 0.),
                ] {
                    if value != neutral {
                        put(pool, &format!("{name}_{suffix}_pct"), value, neutral);
                    }
                }
            }
        }
        let stun_avoidance = avoidance(K::StunAvoidance, T::NONE);
        put("stun", "avoidance_pct", stun_avoidance, 0.);
        let stance = p.flag(F::UnwaveringStance, T::NONE);
        if stance || p.flag(F::CannotBeLightStunned, T::NONE) {
            put("stun", "light_stun_chance_mult", 0., 100.);
        }
        if stance && self.snapshot.has_cond(crate::ConditionKey::Sprinting) {
            put("stun", "heavy_stun_buildup_mult", 35., 100.);
        }
        rows
    }
}
