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
        let extra =
            self.base(K::ExtraProjectileChance, ctx).max(0.) / 100. + self.snap.impact.extra_volley;
        let fired = self.eval(K::ExtraProjectiles, ctx, base + extra).max(0.);
        let double_chance = self.base(K::DoubleProjectilesChance, ctx).clamp(0., 100.) / 100.;
        fired * (1. + double_chance)
    }

    fn projectile_speed_inc(self, ctx: T) -> f64 {
        let mut inc = self.inc(K::ProjectileSpeed, ctx);
        let transfer = self.base(K::ProjectileSpeedFromCast, ctx);
        if transfer > 0. {
            let cast: f64 = self
                .entries(K::Speed, ctx)
                .filter(|e| e.mode == AggMode::Inc && e.req.matches(T::SPELL, T::NONE))
                .filter_map(|e| eval_tags(e.val, &e.tags, self.snap))
                .sum();
            inc += (cast + self.surge_speed()) * transfer / 100.;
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
    /// Stored for round trips only. A random prefix never selects a damage path.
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
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Impact {
    pub chains: f64,
    extra_volley: f64,
    pub path: Option<ProjectilePath>,
}

impl ModView<'_> {
    pub(super) fn projectile_damage(self, ctx: T, primary: bool) -> (f64, f64) {
        use crate::FlagId as F;
        let mut inc = if ctx.matches(T::PROJECTILE, T::NONE) && self.flag(F::ProjSpeedToDamage, ctx)
            || ctx.matches(T::ATTACK | T::BOW, T::NONE) && self.flag(F::ArrowSpeedToBowDamage, ctx)
        {
            self.projectile_speed_inc(ctx)
        } else {
            0.
        };
        let mut more = 1.;
        // Linked secondary hits do not travel along the main projectile's path.
        if let Some(path) = self.snap.impact.path.filter(|_| primary) {
            for (event, occurred) in [
                (P::AfterPierce, path.pierced > 0),
                (P::AfterFork, path.forked),
                (P::AfterChain, path.chained > 0 || path.terrain_chain),
            ] {
                if occurred {
                    let (_, add, factor, ..) = self.agg(K::Projectile(event), ctx);
                    inc += add;
                    more *= factor.max(0.);
                }
            }
        }
        (inc, more)
    }

    pub(super) fn impact(
        self,
        ctx: T,
        scenario: &ScenarioInput,
        out: &mut BTreeMap<String, f64>,
        gate: &mut CoverageGate,
    ) -> Impact {
        let stat = |s| self.base(K::Projectile(s), ctx);
        let mut impact = Impact::default();
        if ctx.matches(T::PROJECTILE, T::NONE) && self.flag(crate::FlagId::ProjectileNova, ctx) {
            out.insert("projectiles_fire_in_nova".into(), 1.);
        }
        if ctx.matches(T::PROJECTILE_SPEED, T::NONE) {
            let speed = self.projectile_speed(ctx);
            if speed != 1. {
                out.insert("projectile_speed_mult".into(), 100. * speed);
            }
        }
        if ctx.matches(T::PROJECTILE_NUMBER, T::FIXED_PROJECTILES) {
            let chance = |n| self.base(K::ExtraVolleyChance(n), ctx).clamp(0., 100.) / 100.;
            let nova = chance(8);
            impact.extra_volley = 2. * chance(2) + 8. * nova;
            if nova > 0. {
                out.insert("nova_chance_pct".into(), 100. * nova);
            }
            let gained = self.base(K::WildshardsPerCast, ctx);
            if gained > 0. {
                out.insert("wildshards_per_cast".into(), gained);
                if let Some(n) = self.snap.vars.get(&crate::ScenarioVar::Wildshards) {
                    out.insert("wildshards_spent".into(), n.floor().max(0.) * nova);
                }
            }
        }
        let lightning = self.flag(crate::FlagId::ChainingLightning, ctx);
        let bonus = if lightning && !ctx.matches(T::PROJECTILE, T::NONE) {
            self.base(K::NonProjectileLightningChains, ctx)
        } else {
            0.
        };
        let cannot_chain = stat(P::CannotChain) != 0. || ctx.matches(T::NO_CHAIN, T::NONE);
        if !cannot_chain {
            impact.chains = self
                .eval(K::ProjectileChains, ctx | T::PROJECTILE, bonus)
                .max(0.)
                .floor();
        }
        if lightning && impact.chains > 0. {
            out.insert("lightning_rod_chain_budget".into(), impact.chains);
        }
        if !ctx.matches(T::PROJECTILE, T::NONE) {
            return impact;
        }
        self.settle_collision(
            ctx,
            scenario.projectile,
            cannot_chain,
            &mut impact,
            out,
            gate,
        );
        impact
    }

    fn settle_collision(
        self,
        ctx: T,
        path: Option<ProjectilePath>,
        cannot_chain: bool,
        impact: &mut Impact,
        out: &mut BTreeMap<String, f64>,
        gate: &mut CoverageGate,
    ) {
        let stat = |s| self.base(K::Projectile(s), ctx);
        let chance = |s| (stat(s) / 100.).clamp(0., 1.);
        let terrain = if cannot_chain || ctx.matches(T::NO_TERRAIN_CHAIN, T::NONE) {
            0.
        } else {
            stat(P::TerrainChance).clamp(0., 100.)
        };
        let can_pierce = stat(P::CannotPierce) == 0.;
        let can_fork = stat(P::CannotFork) == 0.;
        let pierce_all = can_pierce && stat(P::AlwaysPierce) > 0.;
        let pierces = f64::from(can_pierce) * (stat(P::Pierces) + stat(P::PierceChance) / 100.);
        let base_fork = (stat(P::Fork) + chance(P::ForkChance)).clamp(0., f64::from(can_fork));
        let extra_fork = stat(P::ExtraFork);
        let extra_chain = if cannot_chain {
            0.
        } else {
            chance(P::ChainChance)
        };
        let pierce_after_fork = can_pierce && stat(P::PierceAfterFork) > 0.;
        let emit_common = |out: &mut BTreeMap<String, f64>| {
            put_positive(out, "terrain_chain_chance_pct", terrain);
            if pierce_all {
                out.insert("always_pierce".into(), 1.);
            } else if can_pierce {
                put_positive(out, "pierce_targets", stat(P::Pierces));
            }
            if pierce_after_fork && can_fork {
                out.insert("pierce_after_fork".into(), 1.);
            }
        };

        let Some(path) = path else {
            emit_common(out);
            if !pierce_all && can_pierce {
                // PoE2 pierce chance is [Surpassing]: >100% overflows into extra pierces.
                put_positive(out, "pierce_chance_pct", stat(P::PierceChance));
            }
            if can_fork && (base_fork > 0. || extra_fork > 0.) {
                put_positive(out, "fork_chance_pct", 100. * base_fork);
                put_positive(out, "projectiles_per_fork", 2. + chance(P::ExtraFork));
            }
            put_positive(out, "chain_chance_pct", 100. * extra_chain);
            return;
        };

        let left = pierces - f64::from(path.pierced);
        let after_fork = pierce_after_fork && path.forked;
        let remaining = impact.chains - f64::from(path.chained);
        if (!pierce_all && left <= -1.)
            || (path.forked && (pierce_all || left >= 1. || base_fork == 0.))
            || (path.chained > 0
                && (pierce_all || after_fork || left >= 1. || !path.forked && base_fork == 1.))
            || remaining + extra_chain <= -1.
            || (path.terrain_chain && terrain == 0.)
        {
            gate.unsupported
                .log0("scenario", "projectile", "impossible_projectile_path");
            return;
        }
        impact.path = Some(path);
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
            (1. - pierce) * base_fork
        };
        let chain = (1. - pierce - fork) * (remaining + extra_chain).clamp(0., 1.);
        emit_common(out);
        put_positive(out, "pierce_chance_pct", 100. * pierce);
        put_positive(out, "fork_chance_pct", 100. * fork);
        put_positive(out, "chain_chance_pct", 100. * chain);
        if can_fork && (fork > 0. || path.forked || extra_fork > 0.) {
            put_positive(out, "projectiles_per_fork", 2. + chance(P::ExtraFork));
        }
    }
}

fn put_positive(out: &mut BTreeMap<String, f64>, name: &str, value: f64) {
    if value > 0. {
        out.insert(name.into(), value);
    }
}
