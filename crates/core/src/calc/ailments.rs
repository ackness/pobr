//! Stage 5: per-hit Ignite, Bleed, Poison, Shock, Wither, and skill DoT calculations
//! using the orthogonal `ModStore`.

use std::collections::BTreeMap;

use super::hit::Roll;
use super::mod_store::{ModView, StatSnapshot};
use super::{
    ActorInputs, AilmentsDot, BuildSpec, HandHit, HandHits, PKT_MINION, PKT_PLAYER, PKT_REJECTED,
    PKT_SKILL_SRC, Rates,
};
use crate::rules::{
    BoundEffect, CoverageGate, EffectOp, FlagId, ModKey, ScenarioVar, TagMask, TargetSel,
};
use crate::types::{DamageType, SlotKind};

impl ModView<'_> {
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

    fn ailment_dot_taken(self, build: &BuildSpec, skill: TagMask, dt: DamageType) -> f64 {
        let mult = if self.snap.has_cond(crate::ConditionKey::EnemyHaunted) {
            1.1
        } else {
            1.
        };
        self.dot_taken(build, skill, dt) * mult
    }

    /// Computes the area-scaled Ignite spread radius in metres, combining global/support and
    /// weapon-local spread sources (`max` wins without summing).
    pub(crate) fn ignite_spread_radius_with_local(
        self,
        ctx: TagMask,
        local_dm: f64,
    ) -> Option<f64> {
        let spread = self
            .entries(
                ModKey::IgniteSpreadRadius,
                ctx | TagMask::IGNITE.ailment_ctx(),
            )
            .filter_map(|e| self.entry_value(e))
            .fold(local_dm, f64::max);
        if spread <= 0. {
            return None;
        }
        let area = self.mult(ModKey::AreaOfEffect, ctx | TagMask::AREA);
        Some(super::area_radius(spread, area))
    }

    /// Computes the effective Ignite proliferation delay in seconds when faster burn applies to spread.
    pub(crate) fn ignite_spread_delay(self, ctx: TagMask) -> Option<f64> {
        let tag = ctx | TagMask::IGNITE.ailment_ctx();
        if !self.flag(FlagId::FasterBurnAppliesToSpread, tag) {
            return None;
        }
        let speed = self.mult(ModKey::AilmentFaster, tag).max(0.01);
        Some(0.5 / speed)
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
            * self.ailment_dot_taken(build, ctx, ignite_dt);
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
            if self.snap.drenched_freeze > 0. {
                amount *= 1. + self.snap.drenched_freeze / 100.;
            }
        }
        if kind == T::STUN && self.snap.has_cond(crate::ConditionKey::EnemyDazed) {
            amount *= 1. + 0.5 * self.mult(K::BuffEffect, T::DAZE);
        }
        let poise = if self.target == TargetSel::Player
            && matches!(kind, T::FREEZE | T::PIN | T::STUN | T::ELECTROCUTE)
        {
            self.entries(K::ImmobiliseThreshold, T::NONE)
                .filter_map(|e| self.entry_value(e))
                .filter(|&v| v > 0. && v <= 100.)
                .reduce(f64::min)
                .unwrap_or(100.)
        } else {
            100.
        };
        amount / (self.enemy_threshold_mult(kind.ailment_ctx()) * (poise / 100.)).max(0.01)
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
            // Slow magnitude changes the resulting slow, not the damage used for its threshold.
            row.insert(
                format!("{prefix}chill_slow_mult"),
                100. * self.mult(ModKey::SlowPotency, tags),
            );
        }
    }

    // Evaluate each mitigated roll once even if both ordinary and critical hits can Pin.
    pub(super) fn pin_damage(self, ctx: TagMask, dealt: &super::hit::DamageTaken) -> f64 {
        dealt
            .rolls()
            .map(|roll| {
                let tags = if roll.critical.is_some() {
                    ctx | TagMask::CRITICAL
                } else {
                    ctx
                };
                roll.weight * self.contribution(tags, TagMask::PIN, roll.hit)
            })
            .sum()
    }

    /// Damage eligible for buildup before the enemy threshold, not an applied state.
    pub(super) fn controls(
        self,
        ctx: TagMask,
        hit: [f64; 5],
        pin_damage: f64,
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
            let damage = if kind == T::PIN {
                pin_damage
            } else {
                self.contribution(ctx, kind, hit)
            };
            if damage <= 0.
                || (!allow_elemental && kind == T::ELECTROCUTE)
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

/// Global control bonuses can be inactive. A linked bonus still needs its own hit.
pub(super) fn validate_control_sources(
    effects: &[(SlotKind, u8, usize, BoundEffect)],
    main: TagMask,
    controls: TagMask,
    gate: &mut CoverageGate,
) {
    // A buildup bonus cannot enable a damage type by itself. A link needs its own hit.
    let mut rejected = None;
    for (_, flags, group, effect) in effects {
        let EffectOp::Mod {
            key: ModKey::Buildup | ModKey::AilmentDuration,
            target: TargetSel::Player | TargetSel::SupportedSkill,
            req: kind @ (TagMask::PIN | TagMask::ELECTROCUTE),
            ..
        } = effect.op
        else {
            continue;
        };
        if flags & (PKT_PLAYER | PKT_MINION | PKT_REJECTED) != PKT_PLAYER {
            continue;
        }
        let sources = if flags & PKT_SKILL_SRC != 0 {
            main
        } else {
            main | controls
        };
        if sources & kind != TagMask::NONE {
            continue;
        }
        let source = (&effect.instance_id, group);
        if rejected == Some(source) {
            continue;
        }
        if flags & super::PKT_GLOBAL_ROLL != 0 && effect.op.modifies(TargetSel::Player) {
            gate.deactivate(effect, "no_control_hit");
        } else {
            gate.reject(effect, "missing_control_source");
        }
        rejected = Some(source);
    }
}

/// Expected applications in the overlap window and the strength of each roll.
#[derive(Clone, Copy)]
struct Applications {
    count: f64,
    lo: f64,
    hi: f64,
}

fn below_cdf_integral(f: f64, n: f64, k: f64) -> (f64, f64) {
    // At CDF value f, exactly j rolls exceed the threshold with binomial probability p.
    // The remaining (k - j) slots are below it. Sum their share and its integral in f.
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
}

fn mixture_cdf(groups: &[Vec<Applications>], start: f64, x: f64, n: f64) -> f64 {
    groups
        .iter()
        .flatten()
        .filter(|r| r.count > 0.)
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
}

fn interval_group_bounds(groups: &[Vec<Applications>], start: f64, end: f64) -> (f64, f64) {
    let (mut certain, mut possible) = (0., 0.);
    for group in groups {
        let count: f64 = group.iter().map(|r| r.count).sum();
        if group.iter().all(|r| r.count == 0. || r.lo >= end) {
            certain += count;
        }
        if group.iter().any(|r| r.count > 0. && r.hi > start) {
            possible += count;
        }
    }
    (certain, possible)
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

    // Between successive endpoints the mixture CDF is linear or constant.
    // Integrating the share above each threshold gives the expected magnitude.
    edges.sort_by(f64::total_cmp);
    let mut mean = edges[0];
    for &[start, end] in edges.array_windows() {
        if start == end {
            continue;
        }
        let left = mixture_cdf(groups, start, start, n);
        let right = mixture_cdf(groups, start, end, n);
        let (share, area) = below_cdf_integral(left, n, k);
        let loss = if right - left <= f64::EPSILON.sqrt() {
            share
        } else {
            (below_cdf_integral(right, n, k).1 - area) / (right - left)
        };
        // The mixture estimates overlaps, but a group entirely above or below
        // this interval contributes a known number of candidates.
        let (certain, possible) = interval_group_bounds(groups, start, end);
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

fn chance_frac(pct: f64) -> f64 {
    pct.min(100.) / 100.
}

fn hand_magnitude(effect: [f64; 2], crit_mult: f64, chance: f64) -> f64 {
    let [normal, critical] = [effect[0], crit_mult * effect[1]];
    (1. - chance) * normal + chance * critical
}

struct AilmentCtx<'a> {
    build: &'a BuildSpec,
    actors: &'a ActorInputs,
    snap: &'a StatSnapshot,
    hits: &'a HandHits,
    rates: &'a Rates,
    p: ModView<'a>,
    skill_ctx: TagMask,
    damage_mask: TagMask,
    no_dot: bool,
    threshold: Option<f64>,
    sustained: bool,
    impacts: [(f64, f64); 2],
}

impl<'a> AilmentCtx<'a> {
    fn new(
        build: &'a BuildSpec,
        actors: &'a ActorInputs,
        snap: &'a StatSnapshot,
        hits: &'a HandHits,
        rates: &'a Rates,
    ) -> Self {
        let p = actors.mods.view(TargetSel::Player, snap);
        let skill_ctx = hits.skill_ctx;
        let threshold = build
            .scenario
            .enemy_ailment_threshold
            .map(|t| t * p.enemy_threshold_mult(TagMask::AILMENT));
        Self {
            build,
            actors,
            snap,
            hits,
            rates,
            p,
            skill_ctx,
            damage_mask: p.prohibited_damage(skill_ctx),
            no_dot: p.flag(FlagId::DealNoDot, skill_ctx),
            threshold,
            sustained: build.scenario.apply_crit_average && threshold.is_some(),
            impacts: [(1., 1.), (hits.repeat_count, hits.repeat_damage)],
        }
    }

    fn flag(&self, f: FlagId) -> bool {
        self.p.flag(f, self.skill_ctx)
    }

    fn blocked(&self, tags: TagMask) -> bool {
        self.p.flag(FlagId::CannotBuild, tags)
    }

    fn prohibited(&self, dt: DamageType) -> bool {
        self.damage_mask & TagMask::damage_ctx(dt) != TagMask::NONE
    }

    fn faster(&self, ctx: TagMask) -> f64 {
        let (_, inc, more, ..) = self.p.agg(ModKey::AilmentFaster, ctx);
        (1.0 + inc / 100.0).max(0.01) * more.max(0.01)
    }

    fn chance_terms(&self, ctx: TagMask) -> (f64, f64, f64) {
        let (b, i, m, ..) = self.p.agg(ModKey::AilmentChance, ctx);
        (b, i, m)
    }

    fn effect_pair(&self, ctx: TagMask) -> [f64; 2] {
        [ctx, ctx | TagMask::CRITICAL].map(|tags| self.p.mult(ModKey::AilmentEffect, tags))
    }

    fn duration(&self, kind: TagMask, base: f64) -> f64 {
        self.p.ailment_duration(self.skill_ctx, kind, base)
    }

    fn dot_taken(&self, dt: DamageType) -> f64 {
        if self.no_dot {
            0.
        } else {
            self.p.dot_taken(self.build, self.skill_ctx, dt)
        }
    }

    fn ailment_dot_taken(&self, dt: DamageType) -> f64 {
        if self.no_dot {
            0.
        } else {
            self.p.ailment_dot_taken(self.build, self.skill_ctx, dt)
        }
    }

    fn contribution(&self, kind: TagMask, damage: [f64; 5]) -> f64 {
        self.p.contribution(self.skill_ctx, kind, damage)
    }

    fn application(
        &self,
        r: &Roll,
        kind: TagMask,
        count: f64,
        scale: f64,
        effect: [f64; 2],
    ) -> Applications {
        let mean = self.contribution(kind, r.mean);
        let hi = if self.build.scenario.apply_crit_average {
            self.contribution(kind, r.max)
        } else {
            mean
        };
        let strength = scale * r.critical.unwrap_or(1.) * effect[usize::from(r.critical.is_some())];
        Applications {
            count: count * r.weight,
            lo: (2. * mean - hi).max(0.) * strength,
            hi: hi * strength,
        }
    }

    fn hand_crit_factors(&self, h: &HandHit) -> (f64, f64, f64) {
        let crit_on_hit = if h.hit.hit_chance > 0.0 {
            (h.hit.crit_chance / h.hit.hit_chance).clamp(0.0, 1.0)
        } else {
            0.0
        };
        // Combine each roll's damage with its own additive magnitude before averaging.
        let q = if self.build.scenario.apply_crit_average {
            crit_on_hit
        } else {
            0.
        };
        let factor = hand_magnitude([1., 1.], h.hit.crit_mult, q);
        (crit_on_hit, q, factor)
    }
}

#[derive(Clone, Copy)]
struct BleedPoisonChances {
    bleed_terms: (f64, f64, f64),
    poison_terms: (f64, f64, f64),
    bleed_from_poison: bool,
    poison_from_bleed: bool,
}

impl BleedPoisonChances {
    fn new(acx: &AilmentCtx<'_>, bld_ctx: TagMask, psn_ctx: TagMask) -> Self {
        Self {
            bleed_terms: acx
                .chance_terms(bld_ctx | super::skill_elem_mask(&acx.build.active_skill_types)),
            poison_terms: acx.chance_terms(psn_ctx),
            bleed_from_poison: acx.flag(FlagId::BleedBecomesPoison),
            poison_from_bleed: acx.flag(FlagId::PoisonBecomesBleed),
        }
    }

    // Both replacements read the original bases. Increases and limits stay with the destination.
    fn for_local(self, local_bleed: f64) -> (f64, f64) {
        let bleed = self.bleed_terms.0 + local_bleed;
        let poison = self.poison_terms.0;
        let apply = |base, (_, inc, more)| chance_frac(buildup(0., None, 0., (base, inc, more)));
        (
            apply(
                if self.bleed_from_poison {
                    poison
                } else {
                    bleed
                },
                self.bleed_terms,
            ),
            apply(
                if self.poison_from_bleed {
                    bleed
                } else {
                    poison
                },
                self.poison_terms,
            ),
        )
    }
}

fn report_cold_and_shock_caps(
    acx: &AilmentCtx<'_>,
    shk_ctx: TagMask,
    report: &mut BTreeMap<String, f64>,
) {
    let chill_ctx = acx.skill_ctx | TagMask::CHILL.ailment_ctx();
    // A higher limit does not establish how many of our ailments are on the target.
    for (tags, key) in [(shk_ctx, "max_shocks"), (chill_ctx, "max_chills")] {
        if !acx.blocked(tags) && acx.p.flag(FlagId::DoubleAilmentLimit, tags) {
            report.insert(key.into(), 2.);
        }
    }
    if !acx.blocked(chill_ctx)
        && let Some(cap) = acx.p.agg(ModKey::MaxAilmentMagnitude, chill_ctx).3
    {
        report.insert("max_chill_magnitude_pct".into(), cap);
    }
    let chill_duration = acx.duration(TagMask::CHILL, acx.snap.constants.base_chill_duration);
    if chill_duration != acx.snap.constants.base_chill_duration {
        report.insert("chill_duration_seconds".into(), chill_duration);
    }
}

fn settle_bleed(
    acx: &AilmentCtx<'_>,
    bld_ctx: TagMask,
    bp: BleedPoisonChances,
    report: &mut BTreeMap<String, f64>,
) -> (f64, f64, f64) {
    let c = &acx.snap.constants;
    let bleed = acx.effect_pair(bld_ctx);
    let bld_f = acx.faster(bld_ctx);
    let cannot_bleed =
        !acx.build.can_hit() || acx.blocked(bld_ctx) || acx.prohibited(DamageType::Physical);
    // A hit can aggravate an older bleed. Only an on-infliction roll affects this new one.
    if acx.build.can_hit() {
        let age = acx.snap.var(ScenarioVar::EnemyBleedAge);
        let mut chance = acx.p.chance_on_hit(acx.skill_ctx, TagMask::BLEED);
        if let Some(delay) = acx
            .p
            .entries(ModKey::AggravateDelay, acx.skill_ctx)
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
    let aggravated = if acx.snap.has_cond(crate::ConditionKey::EnemyMoving)
        || acx.snap.has_cond(crate::ConditionKey::BleedAggravated)
    {
        1.
    } else {
        (acx.p.base(ModKey::AggravateBleedChance, bld_ctx) / 100.).clamp(0., 1.)
    };
    let bleed_rate = c.bleeding_hit_damage_percent_per_minute / 6000. * (1. + aggravated);
    let base_duration = acx
        .p
        .agg(ModKey::AilmentDuration, bld_ctx)
        .3
        .unwrap_or(c.base_bleeding_duration);
    let bleed_duration = acx.duration(TagMask::BLEED, base_duration) / bld_f;
    let phys = acx.ailment_dot_taken(DamageType::Physical);
    let hand_aps = acx.rates.hand_hit_rate;

    let mut eff_bleed_ch = bp.for_local(0.).0;
    let mut hit_bld = 0.0_f64;
    for h in &acx.hits.hands {
        let hb_ch = bp.for_local(h.local_bleed_chance).0;
        eff_bleed_ch = eff_bleed_ch.max(hb_ch);
        let bld_hit = acx.contribution(TagMask::BLEED, h.hit.damaging_hit);
        if cannot_bleed || hand_aps <= 0.0 || hb_ch <= 0.0 || bld_hit <= 0.0 {
            continue;
        }
        let (_, q, factor) = acx.hand_crit_factors(h);
        let dps = bld_hit / factor
            * bleed_rate
            * hand_magnitude(bleed, h.hit.crit_mult, q)
            * bld_f
            * phys;
        hit_bld = hit_bld.max(dps * hb_ch);
    }
    (
        hit_bld,
        if cannot_bleed { 0.0 } else { eff_bleed_ch },
        bleed_duration,
    )
}

struct PoisonOutcome {
    dps: f64,
    chance: f64,
    per_application: f64,
    duration: f64,
}

fn settle_poison(
    acx: &AilmentCtx<'_>,
    psn_ctx: TagMask,
    bp: BleedPoisonChances,
    report: &mut BTreeMap<String, f64>,
) -> PoisonOutcome {
    let c = &acx.snap.constants;
    let poison = acx.effect_pair(psn_ctx);
    let psn_f = acx.faster(psn_ctx);
    let poison_rate = c.poison_hit_damage_percent_per_minute / 6000. * psn_f;
    let cannot_poison = acx.blocked(psn_ctx);
    let can_poison = !cannot_poison && !acx.prohibited(DamageType::Chaos) && !acx.no_dot;
    let psn_crit = acx.flag(FlagId::PoisonOnCrit);
    let necrotic = acx.flag(FlagId::NecroticPoison);
    // Gas clouds share a single Necrotic Poison, independent of the ordinary limit.
    let gas = acx.build.deals_no_hit_damage
        && crate::resolve::has_ci(&acx.build.active_skill_types, "CreatesGasCloud");
    let no_restack_non_necrotic = !necrotic && !gas && acx.flag(FlagId::NoRestackNonNecroticPoison);
    let limit = if no_restack_non_necrotic {
        1.
    } else {
        let ordinary = (1. + acx.p.base(ModKey::PoisonStackLimit, psn_ctx))
            .floor()
            .max(1.);
        if acx.p.flag(FlagId::DoubleAilmentLimit, psn_ctx) {
            ordinary * 2.
        } else {
            ordinary
        }
    };
    let poison_base = if acx.flag(FlagId::PoisonUsesSkillDuration) {
        let (_, inc, more, ..) = acx.p.agg(ModKey::SkillDuration, psn_ctx);
        c.base_poison_duration * acx.p.mult_with_inc(ModKey::AilmentDuration, psn_ctx, inc) * more
    } else {
        c.base_poison_duration * acx.p.mult(ModKey::AilmentDuration, psn_ctx)
    } / psn_f;
    let poison_dur = poison_base * acx.snap.debuff_duration;
    let chaos = acx.ailment_dot_taken(DamageType::Chaos);
    let hand_aps = acx.rates.hand_hit_rate;

    let mut eff_chance = bp.for_local(0.).1;
    let (mut base_capped, mut base_uncapped, mut per_application) = (0.0_f64, 0.0_f64, 0.0_f64);
    let (mut capped, mut uncapped): (Vec<Vec<Applications>>, Vec<Vec<Applications>>) =
        (Vec::new(), Vec::new());
    for h in &acx.hits.hands {
        let (crit_on_hit, q, factor) = acx.hand_crit_factors(h);
        let hp_base = bp.for_local(h.local_bleed_chance).1;
        let hp_ch = if acx.build.deals_no_hit_damage {
            1.
        } else if psn_crit && crit_on_hit > 0.0 {
            (hp_base + crit_on_hit * (1.0 - hp_base)).clamp(0.0, 1.0)
        } else {
            hp_base
        };
        eff_chance = eff_chance.max(hp_ch);
        if !can_poison {
            continue;
        }
        let bypass = !gas && (necrotic || (h.ignore_poison_cap && !no_restack_non_necrotic));
        if h.base_poison_dps > 0. {
            // A supplied rate has no hit count. Keep it independent of cadence and repeats.
            let dps = h.base_poison_dps * poison[0] * psn_f * chaos * f64::from(hand_aps > 0.);
            if bypass {
                base_uncapped += dps;
            } else {
                base_capped = base_capped.max(dps);
            }
            continue;
        }
        let psn_hit = acx.contribution(TagMask::POISON, h.hit.damaging_hit);
        if poison_dur <= 0. || hp_ch <= 0. || psn_hit <= 0. {
            continue;
        }
        let poison_crit = if psn_crit { q / hp_ch } else { q };
        per_application = per_application.max(
            psn_hit / factor * poison_rate * hand_magnitude(poison, h.hit.crit_mult, poison_crit),
        );
        let n = hand_aps.max(0.) * h.hit.hit_chance * poison_dur;
        let split_crit = psn_crit && q > 0. && !acx.build.deals_no_hit_damage;
        let roll_ch = |crit: bool| {
            if !split_crit {
                hp_ch
            } else if crit {
                1.
            } else {
                hp_base
            }
        };
        let groups = if bypass { &mut uncapped } else { &mut capped };
        for (count, damage) in acx.impacts {
            if count == 0. {
                continue;
            }
            let group = h.hit.dealt.rolls().map(|r| {
                let ch = roll_ch(r.critical.is_some());
                acx.application(r, TagMask::POISON, n * count * ch, damage, poison)
            });
            groups.push(group.collect());
        }
    }

    let reapply_p = (acx.p.base(ModKey::PoisonReapplyChance, psn_ctx) / 100.).clamp(0., 1.);
    let non_necrotic_total = if !necrotic && !gas && (no_restack_non_necrotic || reapply_p > 0.) {
        capped.iter().flatten().map(|r| r.count).sum::<f64>()
    } else {
        0.
    };
    if no_restack_non_necrotic && non_necrotic_total > 0. {
        // Renewal duty cycle `D / (D + 1/R) = (R*D) / (1 + R*D)` shares one expiry rate with
        // necrotic reapplication and preserves single-draw roll weights (`active < 1 = limit`).
        let scale = 1.0 + non_necrotic_total;
        for r in capped.iter_mut().flatten() {
            r.count /= scale;
        }
    }
    let (best, active) = strongest(if gas { 1. } else { limit }, &capped);
    let (extra, count) = strongest(f64::INFINITY, &uncapped);
    // `GameConstants::AssasinNecroticPoisonDurationOverrideMs = 16000` (16s unscalable duration).
    const NECROTIC_REAPPLY_DURATION_S: f64 = 16.0;
    let nec_stacks =
        if !necrotic && !gas && reapply_p > 0. && non_necrotic_total > 0. && poison_dur > 0. {
            let rate = non_necrotic_total / poison_dur;
            let expiry_rate = (active / poison_dur).min(rate);
            reapply_p * expiry_rate * NECROTIC_REAPPLY_DURATION_S
        } else {
            0.
        };
    let limited = best * poison_rate * chaos * active;
    let poison_dps = limited.max(base_capped)
        + (extra * count + best * nec_stacks) * poison_rate * chaos
        + base_uncapped;
    let stacks = active + count + nec_stacks;
    if poison_dps > 0. && limited >= base_capped && base_uncapped == 0. && stacks > 0. {
        report.insert("poison_duration_seconds".into(), poison_dur);
        report.insert("poison_active_stacks".into(), stacks);
        report.insert("poison_dps_per_stack".into(), poison_dps / stacks);
    }
    let corrosion = acx.p.base(ModKey::CorrosionArmourBreakPct, acx.skill_ctx) / 100.;
    if poison_dps > 0. && corrosion > 0. {
        let rate = poison_dps * corrosion * acx.p.armour_break_mult(acx.skill_ctx);
        if rate > 0. {
            report.insert("poison_armour_break_per_second".into(), rate);
            if poison_dur > 0. {
                report.insert("poison_armour_break_total".into(), rate * poison_dur);
            }
        }
    }
    PoisonOutcome {
        dps: poison_dps,
        chance: if cannot_poison { 0.0 } else { eff_chance },
        per_application,
        duration: poison_base,
    }
}

fn settle_shock(acx: &AilmentCtx<'_>, shk_ctx: TagMask) -> (f64, f64, f64) {
    let c = &acx.snap.constants;
    let shock = acx.effect_pair(shk_ctx);
    let mut shock_terms = acx.chance_terms(shk_ctx);
    if acx.snap.drenched_shock > 0. {
        shock_terms.2 *= 1. + acx.snap.drenched_shock / 100.;
    }
    let cannot_shock = acx.blocked(shk_ctx);
    // Against monsters, chill and shock last 8s. The shorter player durations apply to us.
    let shock_duration = acx.duration(TagMask::SHOCK, c.base_shock_duration);
    if !acx.build.can_hit() || cannot_shock {
        return (0.0, 0.0, shock_duration);
    }
    let (mut shk_eff, mut shk_ch) = (0.0_f64, 0.0_f64);
    for h in &acx.hits.hands {
        // Threshold and cap apply to each mitigated roll, including critical retries.
        let [normal, critical] = h.hit.dealt.chances(|hit| {
            let damage = acx.contribution(TagMask::SHOCK, hit);
            if damage > 0. {
                chance_frac(buildup(
                    damage,
                    acx.threshold,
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
    (shk_eff, shk_ch, shock_duration)
}

pub(super) fn hit_wither(
    p: ModView<'_>,
    ctx: TagMask,
    dealt: &super::hit::DamageTaken,
    threshold: Option<f64>,
    flat_wither: f64,
    thresh_pct: f64,
    surpassing: bool,
) -> (f64, f64) {
    let on_hit_pct = p.base(ModKey::OnHitChance, ctx | TagMask::WITHER).max(0.);
    let (mut h_ch, mut h_exp) = (0., 0.);
    for r in dealt.rolls() {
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
    (h_ch, h_exp)
}

fn hand_wither(
    acx: &AilmentCtx<'_>,
    h: &HandHit,
    flat_wither: f64,
    thresh_pct: f64,
    surpassing: bool,
) -> (f64, f64) {
    hit_wither(
        acx.p,
        h.ctx,
        &h.hit.dealt,
        acx.threshold,
        flat_wither,
        thresh_pct,
        surpassing,
    )
}

fn settle_wither(acx: &AilmentCtx<'_>, report: &mut BTreeMap<String, f64>) {
    let wither_ctx = acx.skill_ctx | TagMask::WITHER;
    let wither_never_expires = acx.p.flag(FlagId::WitherNeverExpires, wither_ctx);
    let (_, _, _, wither_base_ov, ..) = acx.p.agg(ModKey::BuffDuration, wither_ctx);
    let wither_dur = wither_base_ov.unwrap_or(4.)
        * acx.p.mult(ModKey::BuffDuration, wither_ctx)
        * acx.snap.debuff_duration;
    if !acx.build.can_hit() || acx.hits.hands.is_empty() {
        if wither_never_expires {
            report.insert("wither_infinite_duration".into(), 1.);
        }
        return;
    }
    let flat_wither = acx.p.base(ModKey::WitherStacksOnHit, acx.skill_ctx).max(0.);
    let thresh_pct = acx
        .p
        .base(ModKey::WitherThresholdChance, acx.skill_ctx)
        .max(0.);
    let surpassing = acx.p.flag(FlagId::SurpassingWither, acx.skill_ctx);
    let (ch_sum, exp_sum) = acx.hits.hands.iter().fold((0., 0.), |(cs, es), h| {
        let (hc, he) = hand_wither(acx, h, flat_wither, thresh_pct, surpassing);
        (cs + hc, es + he)
    });
    let n_hands = acx.hits.hands.len() as f64;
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
}

struct IgniteOutcome {
    application: (DamageType, f64, f64),
    dps: f64,
    mult: f64,
    chance: f64,
    charm_ignite_dps: f64,
}

fn settle_ignite(
    acx: &AilmentCtx<'_>,
    ign_ctx: TagMask,
    report: &mut BTreeMap<String, f64>,
) -> IgniteOutcome {
    let c = &acx.snap.constants;
    let ignite_rate = c.ignite_hit_damage_percent_per_minute / 6000.;
    let ignite = acx.effect_pair(ign_ctx);
    let ign_m = ignite[0];
    let ign_f = acx.faster(ign_ctx);
    let mut ignite_terms = acx.chance_terms(ign_ctx);
    if acx.p.flag(FlagId::DoubleFlammability, ign_ctx) {
        ignite_terms.2 *= 2.;
    }
    if acx.snap.has_cond(crate::ConditionKey::EnemyCoveredInAsh) {
        // BuffDefinitions::cover_in_ash grants only flammability_magnitude_+%_inflicted_on_self = 100 (no fire damage taken in PoE2 1.0).
        ignite_terms.2 *= 2.;
    }
    let ignite_dt = if acx.flag(FlagId::IgniteDealsChaos) {
        DamageType::Chaos
    } else {
        DamageType::Fire
    };
    let cannot_ignite = acx.blocked(ign_ctx) || acx.prohibited(ignite_dt);
    let duration = if acx.blocked(ign_ctx) {
        0.
    } else {
        c.base_ignite_duration * acx.p.mult(ModKey::AilmentDuration, ign_ctx) / ign_f
    };
    let ignite_duration = duration * acx.snap.debuff_duration;
    if ignite_duration != c.base_ignite_duration {
        report.insert("ignite_duration_seconds".into(), ignite_duration);
    }
    let ignite_taken = acx.ailment_dot_taken(ignite_dt);

    let flammability = |r: &Roll, scale: f64| {
        let hit = acx.contribution(TagMask::IGNITE, r.mean) * scale * r.critical.unwrap_or(1.);
        buildup(hit, acx.threshold, c.ignite_chance_multiplier, ignite_terms)
    };
    let hand_aps = acx.rates.hand_hit_rate;
    let mut burns = Vec::new();
    let mut buildup_per_second = 0.;
    for h in &acx.hits.hands {
        if !acx.build.can_hit()
            || cannot_ignite
            || acx.contribution(TagMask::IGNITE, h.hit.damaging_hit) <= 0.
        {
            continue;
        }
        if !acx.sustained {
            burns.push((h, 1., 0., f64::from(hand_aps > 0.)));
            continue;
        }
        let rate = h.hit.hit_chance * hand_aps;
        let mut per_use = 0.;
        for (count, scale) in acx.impacts {
            if count <= 0. {
                continue;
            }
            let average = h
                .hit
                .dealt
                .rolls()
                .map(|r| r.weight * flammability(r, scale))
                .sum::<f64>();
            burns.push((h, scale, average, rate * ignite_duration * count));
            per_use += average * count;
        }
        buildup_per_second += per_use * rate;
    }

    // Flammability belongs to the target. Replace the current hit's average
    // contribution with its actual roll before testing its own Ignite chance.
    let total = buildup_per_second * c.base_flammability_duration * acx.snap.debuff_duration;
    let mut ign_ch = 0.0_f64;
    let mut ignites = Vec::new();
    let mut per_application = 0.0_f64;
    let mut local_spread_dm = 0.0_f64;
    for (h, scale, average, overlap) in burns {
        local_spread_dm = local_spread_dm.max(h.local_ignite_spread_dm);
        let other = (total - average).max(0.);
        let mut ch = 0.;
        let mut strength = 0.;
        let group = h.hit.dealt.rolls().map(|r| {
            let prob = if h.always_ignite {
                1.
            } else {
                chance_frac(flammability(r, scale) + other)
            };
            ch += r.weight * prob;
            let roll = acx.application(r, TagMask::IGNITE, overlap * prob, scale, ignite);
            strength += r.weight * prob * (roll.lo + roll.hi) * 0.5;
            roll
        });
        ignites.push(group.collect());
        // Condition on an actual application, before enemy mitigation or overlap.
        if ch > 0. && !acx.no_dot {
            per_application = per_application.max(strength / ch * ignite_rate * ign_f);
        }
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
    } else if acx.build.base_ignite_dps > 0.0 {
        acx.build.base_ignite_dps * ign_m * ign_f * ignite_taken
    } else if acx.sustained {
        burn(&ignites)
    } else {
        // A single-hit preview cannot accumulate across attacks or hands.
        ignites.chunks(1).map(burn).fold(0., f64::max)
    };

    if !cannot_ignite
        && (!ignites.is_empty() || acx.build.base_ignite_dps > 0.)
        && let Some(radius) = acx
            .p
            .ignite_spread_radius_with_local(acx.skill_ctx, local_spread_dm)
    {
        report.insert("ignite_spread_radius_m".into(), radius);
        if acx.p.flag(FlagId::FasterBurnAppliesToSpread, ign_ctx) {
            report.insert("ignite_spread_delay_seconds".into(), 0.5 / ign_f);
        }
    }

    // Ground from equipment never inherits links from the selected skill.
    let mut charm_ignite_dps = 0.;
    if acx.actors.mods.contains(ModKey::GroundIgniteLifePct) {
        let global = acx.p.global();
        let (per_pct, _) =
            global.unscaled_ignite(acx.build, TagMask::NONE, acx.snap.max_life / 100.);
        let ground = |kind| (per_pct * global.base(ModKey::GroundIgniteLifePct, kind)).max(0.);
        if !global.flag(FlagId::CannotUseCharms, TagMask::NONE) {
            charm_ignite_dps = ground(TagMask::CHARM);
        }
        let trail = ground(TagMask::MOVE);
        if trail > 0. {
            report.insert("ground_ignite_dps".into(), trail);
            if acx
                .snap
                .within(ScenarioVar::SecondsSinceIgnitedGroundDropped, 8.)
            {
                ignite_dps = ignite_dps.max(trail);
            }
        }
    }
    if !cannot_ignite && !acx.no_dot && acx.build.base_ignite_dps > 0. {
        per_application = acx.build.base_ignite_dps * ign_m * ign_f;
    }
    IgniteOutcome {
        application: (ignite_dt, per_application, duration),
        dps: ignite_dps,
        mult: ign_m,
        chance: ign_ch,
        charm_ignite_dps,
    }
}

fn settle_skill_dots_and_decay(acx: &AilmentCtx<'_>, report: &mut BTreeMap<String, f64>) -> f64 {
    // Independent rates never borrow attack speed, critical rolls, penetration
    // or an ailment multiplier. Delivery modifiers require an explicit grant.
    let dot = TagMask::DOT | acx.build.skill_dot_tags;
    let mut skill_dot_dps = 0.;
    for (name, kind) in crate::rules_damage::types() {
        let mut base = acx
            .p
            .base(ModKey::Damage, TagMask::DOT | TagMask::element_req(kind));
        if kind == DamageType::Chaos {
            base += acx.build.base_chaos_dot_dps;
        }
        if base <= 0. || acx.prohibited(kind) {
            continue;
        }
        let element = TagMask::damage_ctx(kind);
        if kind == DamageType::Chaos {
            base += acx.p.decay_bonus(report);
        }
        let extra_inc = if kind == DamageType::Physical
            && dot.contains(TagMask::BLOOD_GROUND)
            && acx.p.flag(FlagId::BleedEffectToBloodGround, TagMask::NONE)
        {
            acx.p
                .inc(ModKey::AilmentEffect, dot | TagMask::BLEED.ailment_ctx())
        } else {
            0.
        };
        let dps = base
            * acx
                .p
                .mult_with_inc(ModKey::Damage, dot | element, extra_inc)
            * acx.dot_taken(kind);
        report.insert(format!("{name}_dot_dps"), dps);
        skill_dot_dps += dps.max(0.);
    }
    if !acx.actors.mods.contains(ModKey::Decay) {
        return skill_dot_dps;
    }
    let mut per_second = acx.p.eval(ModKey::Decay, dot | TagMask::CHAOS, 0.).max(0.);
    if acx
        .skill_ctx
        .matches(TagMask::ATTACK, TagMask::HERALD | TagMask::SPELL)
        && acx.build.can_hit()
    {
        let per_hit = acx.p.eval(ModKey::Decay, acx.skill_ctx, 0.);
        if per_hit > 0. {
            report.insert("decay_per_hit".into(), per_hit);
            per_second += acx
                .rates
                .damage_per_second(acx.hits.hands.iter().map(|h| per_hit * h.hit.hit_chance))
                * (1. + acx.hits.repeat_count);
        }
    }
    if per_second > 0. {
        report.insert("decay_per_second".into(), per_second);
    }
    skill_dot_dps
}

pub(super) fn compute_ailments_dot(
    build: &BuildSpec,
    actors: &ActorInputs,
    snap: &StatSnapshot,
    hits: &HandHits,
    rates: &Rates,
    report: &mut BTreeMap<String, f64>,
) -> AilmentsDot {
    let acx = AilmentCtx::new(build, actors, snap, hits, rates);
    let [ign_ctx, bld_ctx, psn_ctx, shk_ctx] = [
        TagMask::IGNITE,
        TagMask::BLEED,
        TagMask::POISON,
        TagMask::SHOCK,
    ]
    .map(|kind| acx.skill_ctx | kind.ailment_ctx());
    let bp = BleedPoisonChances::new(&acx, bld_ctx, psn_ctx);

    report_cold_and_shock_caps(&acx, shk_ctx, report);
    let (bleed_dps, bleed_chance, bleed_duration) = settle_bleed(&acx, bld_ctx, bp, report);
    let poison = settle_poison(&acx, psn_ctx, bp, report);
    let (shock_effect, shock_chance, shock_duration) = settle_shock(&acx, shk_ctx);
    let freeze_duration = acx.duration(TagMask::FREEZE, snap.constants.freeze_duration);
    settle_wither(&acx, report);
    let ignite = settle_ignite(&acx, ign_ctx, report);
    let skill_dot_dps = if build.proxy_skill() {
        0.
    } else {
        settle_skill_dots_and_decay(&acx, report)
    };

    AilmentsDot {
        self_immunities: acx.p.ailment_immunities(),
        ignite_dps: ignite.dps,
        ignite_mult: ignite.mult,
        ignite_chance: ignite.chance,
        ignite_application: ignite.application,
        bleed_dps,
        bleed_chance,
        poison_dps: poison.dps,
        poison_chance: poison.chance,
        poison_per_application: poison.per_application,
        poison_duration: poison.duration,
        shock_effect,
        shock_chance,
        skill_dot_dps,
        bleed_duration,
        shock_duration,
        freeze_duration,
        charm_ignite_dps: ignite.charm_ignite_dps,
    }
}

fn record_self_ailments(
    p: ModView<'_>,
    ailments: &AilmentsDot,
    resists: [f64; 4],
    put: &mut impl FnMut(&str, &str, f64, f64),
) {
    use {FlagId as F, ModKey as K, TagMask as T};
    for (name, tag) in T::AILMENTS {
        let ctx = tag.ailment_ctx();
        let immune = ailments.self_immunities.matches(tag, T::NONE);
        let duration = p.mult(K::SelfAilmentDuration, ctx);
        let effect = if p.flag(F::UnaffectedByAilment, ctx) {
            0.
        } else {
            p.mult(K::SelfAilmentEffect, ctx)
        };
        let avoid = p.base(K::SelfAilmentAvoidance, ctx).clamp(0., 100.);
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
        let (element, damage, seconds) = match tag {
            T::POISON if p.flag(F::ReflectPoison, ctx) => (
                DamageType::Chaos,
                ailments.poison_per_application,
                ailments.poison_duration,
            ),
            T::IGNITE if p.flag(F::ReflectIgnite, ctx) => ailments.ignite_application,
            _ => continue,
        };
        let taken = if !immune && avoid < 100. && damage > 0. {
            put(name, "reflected_duration_seconds", seconds * duration, -1.);
            let resist = resists[element.idx() - 1];
            damage
                * (1. - resist / 100.)
                * p.incoming_mult(ctx | T::damage_ctx(element) | T::DOT)
                * effect
        } else {
            0.
        };
        put(name, "reflected_dps_per_stack", taken, -1.);
    }
}

fn record_recoup(p: ModView<'_>, put: &mut impl FnMut(&str, &str, f64, f64)) {
    use {FlagId as F, ModKey as K, TagMask as T};
    let life_to_es = p.flag(F::LifeRecoupAlsoAppliesToEs, T::NONE);
    // A prevented amount and the damage that got through have different denominators.
    for (pool, key, tag) in [
        ("life_recoup", K::LifeRecoup, T::LIFE),
        ("mana_recoup", K::ManaRecoup, T::MANA),
        ("es_recoup", K::EsRecoup, T::ES),
    ] {
        let extra_life = tag == T::ES && life_to_es;
        let life_base = if extra_life {
            p.base(K::LifeRecoup, T::NONE)
        } else {
            0.
        };
        let base = p.base(key, T::NONE) + life_base;
        if tag == T::ES {
            put(pool, "any_taken_pct", base, 0.);
        }
        put(
            pool,
            "deflected_bonus_pct",
            p.base(K::DeflectedRecoup, tag)
                + if extra_life {
                    p.base(K::DeflectedRecoup, T::LIFE)
                } else {
                    0.
                },
            0.,
        );
        put(
            pool,
            "channel_bonus_pct",
            (p.base(key, T::CHANNEL) - p.base(key, T::NONE))
                + if extra_life {
                    p.base(K::LifeRecoup, T::CHANNEL) - life_base
                } else {
                    0.
                },
            0.,
        );
        for (name, dt) in crate::rules_damage::types() {
            let kind = T::damage_ctx(dt);
            let taken = p.base(key, kind)
                + if extra_life {
                    p.base(K::LifeRecoup, kind)
                } else {
                    0.
                };
            if taken != base {
                put(pool, &format!("{name}_taken_pct"), taken, base);
            }
            // Sacrosanctum applies only to damage taken recouped as Life, not prevented damage recoup.
            let prevented = p.base(K::PreventedRecoup, kind | tag);
            if prevented != 0. {
                put(pool, &format!("{name}_prevented_pct"), prevented, 0.);
            }
        }
    }
}

impl super::StageOutputs {
    // A chill modifier cannot affect freeze, nor does stun recovery shorten ailments.
    pub(crate) fn self_effects(&self) -> BTreeMap<String, BTreeMap<String, f64>> {
        use {FlagId as F, ModKey as K, TagMask as T};
        let p = self.actors.mods.view(TargetSel::Player, &self.snapshot);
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
        record_self_ailments(p, &self.ailments, self.survival.resists, &mut put);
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
        if cb_on_hit_pct > 0. && self.can_hit && !self.hits.hands.is_empty() {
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
        record_recoup(p, &mut put);
        let stun_avoidance = p.base(K::StunAvoidance, T::NONE).clamp(0., 100.);
        put("stun", "avoidance_pct", stun_avoidance, 0.);
        let stance = p.flag(F::UnwaveringStance, T::NONE);
        if stance || p.flag(F::CannotBeLightStunned, T::NONE) {
            put("stun", "light_stun_chance_mult", 0., 100.);
        } else if p.flag(F::CannotBeLightStunnedByDeflected, T::NONE) {
            put("stun", "deflected_light_stun_immune", 1., 0.);
        }
        if p.flag(F::CannotBeHeavyStunned, T::NONE) {
            put("stun", "heavy_stun_immune", 1., 0.);
        } else if stance && self.snapshot.has_cond(crate::ConditionKey::Sprinting) {
            put("stun", "heavy_stun_buildup_mult", 35., 100.);
        }
        rows
    }
}
