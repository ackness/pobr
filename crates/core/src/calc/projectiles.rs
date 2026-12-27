//! A launch can produce several projectiles without hitting one target several times.
use super::{AggMode, ModKey as K, ModView, TagMask as T, eval_tags};

use crate::{CoverageGate, ProjectileStat as P, ScenarioInput, resolve::UnsupLog};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

impl ModView<'_> {
    pub(super) fn projectile_count(self, ctx: T, fallback: f64) -> f64 {
        if !ctx.matches(T::PROJECTILE_NUMBER, T::NONE) {
            return fallback;
        }
        let count = self.base(K::BaseProjectiles, ctx);
        let base = if count > 0. { count } else { fallback };
        if ctx.matches(T::FIXED_PROJECTILES, T::NONE) {
            return base;
        }
        // Surpassing rolls award one per 100%. A chance to fire two is one capped roll.
        let extra = self.base(K::ExtraProjectileChance, ctx).max(0.) / 100.
            + self.base(K::ExtraPairChance, ctx).clamp(0., 100.) / 50.;
        self.eval(K::ExtraProjectiles, ctx, base + extra).max(0.)
    }

    pub(super) fn projectile_speed_inc(self, ctx: T) -> f64 {
        let mut inc = self.inc(K::ProjectileSpeed, ctx);
        let transfer = self.base(K::ProjectileSpeedFromCast, ctx);
        if transfer > 0. {
            let cast: f64 = self
                .entries(K::Speed, ctx)
                .filter(|e| e.mode == AggMode::Inc && e.req.matches(T::SPELL, T::NONE))
                .filter_map(|e| eval_tags(e.val, &e.tags, self.snap))
                .sum();
            inc += cast * transfer / 100.;
        }
        inc
    }

    fn projectile_speed(self, ctx: T) -> f64 {
        (1. + self.projectile_speed_inc(ctx) / 100.).max(0.) * self.more(K::ProjectileSpeed, ctx)
    }
}

/// The hits before the target of interest, in pierce → fork → chain order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ProjectilePath {
    pub pierced: u16,
    pub forked: bool,
    pub chained: u16,
    pub terrain_chain: bool,
    pub arrow: Option<Arrow>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Arrow {
    Crescendo,
    Splinter,
    Reversing,
    Diamond,
    Covetous,
    Blunt,
}

/// Per-impact effects. The number of children never multiplies single-target damage.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Impact {
    pub chains: f64,
    pub diamond: bool,
    pub blunt: bool,
    pub damage: f64,
    pub hit: f64,
}

impl Default for Impact {
    fn default() -> Self {
        Self {
            chains: 0.,
            diamond: false,
            blunt: false,
            damage: 1.,
            hit: 1.,
        }
    }
}

impl ModView<'_> {
    pub(super) fn impact(
        self,
        ctx: T,
        scenario: &ScenarioInput,
        out: &mut BTreeMap<String, f64>,
        gate: &mut CoverageGate,
    ) -> Impact {
        let stat = |s| self.base(K::Projectile(s), ctx);
        let mut impact = Impact::default();
        if ctx.matches(T::PROJECTILE_SPEED, T::NONE) {
            let speed = self.projectile_speed(ctx);
            if speed != 1. {
                out.insert("projectile_speed_mult".into(), 100. * speed);
            }
        }
        let cannot_chain = stat(P::CannotChain) != 0. || ctx.matches(T::NO_CHAIN, T::NONE);
        let chains = |extra| {
            if cannot_chain {
                0.
            } else {
                self.eval(K::ProjectileChains, ctx | T::PROJECTILE, extra)
                    .max(0.)
                    .floor()
            }
        };
        impact.chains = chains(0.);
        let Some(path) = scenario
            .projectile
            .filter(|_| ctx.matches(T::PROJECTILE, T::NONE))
        else {
            return impact;
        };
        let arrow = path.arrow.filter(|_| stat(P::RandomArrow) > 0.);
        let budget = chains(if arrow == Some(Arrow::Crescendo) {
            6.
        } else {
            0.
        });
        let terrain = if cannot_chain || ctx.matches(T::NO_TERRAIN_CHAIN, T::NONE) {
            0.
        } else {
            stat(P::TerrainChance).clamp(0., 100.)
        };
        let chance = |s| (stat(s) / 100.).clamp(0., 1.);
        let pierce_all = stat(P::AlwaysPierce) > 0. || arrow == Some(Arrow::Reversing);
        let pierces = stat(P::Pierces) + stat(P::PierceChance) / 100.;
        let left = pierces - f64::from(path.pierced);
        let fork = (stat(P::Fork) + chance(P::ForkChance)).clamp(0., 1.);
        let after_fork = path.forked && stat(P::PierceAfterFork) > 0.;
        let remaining = budget - f64::from(path.chained);
        let extra = if cannot_chain {
            0.
        } else {
            chance(P::ChainChance)
        };
        if (path.arrow.is_some() && arrow.is_none() && ctx.matches(T::BOW, T::NONE))
            || (!pierce_all && left <= -1.)
            || (path.forked && (pierce_all || left >= 1. || fork == 0.))
            || (path.chained > 0
                && (pierce_all || after_fork || left >= 1. || !path.forked && fork == 1.))
            || remaining + extra <= -1.
            || (path.terrain_chain && terrain == 0.)
        {
            gate.unsupported
                .log0("scenario", "projectile", "impossible_projectile_path");
            return impact;
        }
        impact.chains = budget;
        impact.diamond = arrow == Some(Arrow::Diamond);
        impact.blunt = arrow == Some(Arrow::Blunt);
        if path.forked {
            impact.damage *= self.more(K::Projectile(P::AfterFork), ctx);
        }
        if path.chained > 0 || path.terrain_chain {
            impact.hit *= self.more(K::Projectile(P::AfterChain), ctx);
        }
        if path.pierced > 0 {
            impact.damage *= self.more(K::Projectile(P::AfterPierce), ctx);
        }
        // Conditional chances at this collision, given a valid next target.
        let pierce = if pierce_all || after_fork {
            1.
        } else if path.forked || path.chained > 0 {
            0.
        } else {
            left.clamp(0., 1.)
        };
        let fork = if path.forked || path.chained > 0 {
            0.
        } else {
            (1. - pierce) * fork
        };
        let chain = (1. - pierce - fork) * (remaining + extra).clamp(0., 1.);
        let mut put = |name: &str, value| {
            if value > 0. {
                out.insert(name.into(), value);
            }
        };
        // Splitting on the initial impact precedes all three continuations.
        if arrow != Some(Arrow::Splinter) || path.pierced > 0 || path.forked || path.chained > 0 {
            put("pierce_chance_pct", 100. * pierce);
            put("fork_chance_pct", 100. * fork);
            put("chain_chance_pct", 100. * chain);
        }
        put("terrain_chain_chance_pct", terrain);
        if fork > 0. || path.forked || stat(P::ExtraFork) > 0. {
            put("projectiles_per_fork", 2. + chance(P::ExtraFork));
        }
        match arrow {
            Some(Arrow::Covetous) => put("kill_item_rarity_increase_pct", 600.),
            Some(Arrow::Splinter) => put("split_targets", 6.),
            Some(Arrow::Reversing) => put("projectile_returns", 1.),
            _ => {}
        }
        impact
    }
}
