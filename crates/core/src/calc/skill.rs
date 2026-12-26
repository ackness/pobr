//! Skill-local modifiers evaluated for both the selected skill and other linked groups.
use super::{FlagId as F, ModKey as K, ModView, TagMask as T, UnsupLog};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy)]
pub(crate) struct Cooldown {
    pub uses: f64,
    pub recovery: f64,
    pub seconds: Option<f64>,
}

impl ModView<'_> {
    pub(super) fn mana_context(self, ctx: T) -> T {
        if ctx.matches(T::SPELL, T::NONE)
            || (ctx.matches(T::ATTACK, T::NONE) && self.flag(F::ArchmageAttacks, ctx))
        {
            ctx | T::ARCHMAGE
        } else {
            ctx
        }
    }

    pub(super) fn costs(
        self,
        ctx: T,
        base_mana: i32,
        support: f64,
        life_override: Option<f64>,
        source: &str,
        gate: &mut crate::CoverageGate,
    ) -> BTreeMap<String, f64> {
        let ctx = self.mana_context(ctx);
        let factor = (support * 10_000. + 1e-8).floor() / 10_000.;
        let base = |resource: T, native: f64| {
            ((native + self.base(K::BaseCost, ctx | resource)) * factor + 1e-8).floor()
        };
        let mana = base(T::MANA, f64::from(base_mana));
        let life = base(T::LIFE, 0.);
        let mut out = BTreeMap::new();
        if mana == 0. && life == 0. && life_override.is_none() {
            return out;
        }
        let fraction = if self.flag(F::BloodMagic, ctx) {
            1.
        } else {
            (self.base(K::ManaCostToLife, ctx) / 100.).clamp(0., 1.)
        };
        let extra = self.base(K::ExtraCost, ctx | T::LIFE) / 100.
            + f64::from(self.flag(F::MatchManaCostWithLife, ctx));
        let life = life + (mana * fraction).round() + (mana * extra).round();
        let ward = (life + mana) * self.base(K::ExtraCost, ctx | T::WARD) / 100.;
        // Increases change whole units. Efficiency divides the remaining cost.
        let mut cost = |resource: T, amount: f64, name: &str| {
            if amount <= 0. {
                return 0.;
            }
            let tags = ctx | resource;
            let (flat, inc, more, _) = self.agg(K::Cost, tags);
            let efficiency = self.mult(K::CostEfficiency, tags);
            if efficiency <= 0. {
                gate.unsupported
                    .log0(source, name, "non_positive_cost_efficiency");
                return 0.;
            }
            let change = |value: f64, pct: f64| {
                let delta = value * pct / 100.;
                (value + (delta + delta.signum() * 1e-8).trunc()).max(0.)
            };
            let adjusted = change(change(amount, inc), (more - 1.) * 100.);
            ((adjusted / efficiency).round() + flat).max(0.)
        };
        let mana = (cost(T::MANA, mana, "mana_cost") * (1. - fraction)).floor();
        let life = life_override
            .unwrap_or_else(|| cost(T::LIFE, life, "life_cost"))
            .max(0.);
        out.insert("mana_cost".into(), mana);
        if life > 0. || life_override.is_some() {
            out.insert("life_cost".into(), life);
        }
        if ward > 0. {
            out.insert("ward_cost".into(), cost(T::WARD, ward.round(), "ward_cost"));
        }
        let taken = self.base(K::SelfHitFromManaCost, ctx);
        if taken > 0. {
            out.insert(
                "physical_damage_from_mana_cost".into(),
                (mana * taken / 100.).floor(),
            );
        }
        out
    }

    // Acceleration and movement lock govern the rest of the animation.
    pub(super) fn opening_speed(self, ctx: T, speed: f64, change: f64) -> f64 {
        let penalty = self.mult(K::MovementPenalty, ctx);
        speed * (1. + change.min(0.) * penalty / 100.).max(0.)
    }

    /// Stored uses permit a burst but do not accelerate the next recharge.
    pub(super) fn cooldown(
        self,
        ctx: T,
        base_ms: Option<f64>,
        stored: u16,
        extra_recovery: f64,
    ) -> Cooldown {
        let added = self.base(K::CooldownTime, ctx);
        let seconds = base_ms.unwrap_or_default() / 1000. + added;
        let recovery = self.mult_with_inc(K::CooldownRecovery, ctx, extra_recovery);
        let uses = if stored == 0 && added == 0. {
            0.
        } else if ctx.matches(T::INSTANT, T::NONE) {
            f64::from(stored.max(1))
        } else {
            self.eval(K::CooldownUses, ctx, f64::from(stored.max(1)))
                .max(1.)
        };
        Cooldown {
            uses,
            recovery,
            seconds: (seconds > 0. && recovery > 0.).then(|| seconds / recovery),
        }
    }
}
