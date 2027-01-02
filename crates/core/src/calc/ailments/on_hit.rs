//! Hit eligibility and per-hit ailment effects shared by selected and linked skills.
use std::collections::BTreeMap;

use crate::calc::{
    ConditionKey, DamageType, FlagId as F, ModKey as K, ModView, TagMask as T,
    hit::{DamageTaken, ResolvedHit},
};

impl ModView<'_> {
    // Each replacement reads the original base, including any bleed chance on the hand.
    pub(in crate::calc) fn ailment_base_source(self, ctx: T, kind: T) -> T {
        match kind {
            T::BLEED if self.flag(F::BleedBecomesPoison, ctx) => T::POISON,
            T::POISON if self.flag(F::PoisonBecomesBleed, ctx) => T::BLEED,
            _ => kind,
        }
    }

    pub(in crate::calc) fn can_inflict_ailment(self, ctx: T, kind: T, hit: &ResolvedHit) -> bool {
        if hit.hit_chance <= 0.
            || self.flag(F::CannotBuild, ctx | kind.ailment_ctx())
            || self.contribution(ctx, kind, hit.damaging_hit) <= 0.
        {
            return false;
        }
        let dot = match kind {
            T::IGNITE if self.flag(F::IgniteDealsChaos, ctx) => DamageType::Chaos,
            T::IGNITE => DamageType::Fire,
            T::BLEED => DamageType::Physical,
            T::POISON => DamageType::Chaos,
            _ => return true,
        };
        !self.flag(F::DealNoDot, ctx) && !self.prohibited_damage(ctx).intersects(T::damage_ctx(dot))
    }

    pub(in crate::calc) fn hit_can_ignite(self, ctx: T, hit: &ResolvedHit) -> bool {
        self.can_inflict_ailment(ctx, T::IGNITE, hit)
            && self.mult(K::AilmentChance, ctx | T::IGNITE.ailment_ctx()) > 0.
    }

    pub(in crate::calc) fn builds_freeze(self, ctx: T, hit: &ResolvedHit) -> bool {
        self.contribution(ctx, T::FREEZE, hit.dealt.by_type()) > 0.
            && self.buildup(ctx, T::FREEZE) > 0.
    }

    pub(in crate::calc) fn immobilise_threshold(self) -> f64 {
        self.entries(K::ImmobiliseThreshold, T::NONE)
            .filter_map(|e| self.entry_value(e))
            .filter(|&v| v > 0. && v <= 100.)
            .reduce(f64::min)
            .unwrap_or(100.)
    }

    /// Keep the caller's multiplication order for hit buildup and skill projections.
    pub(in crate::calc) fn scale_ailment_chance(self, kind: T, tags: T, mut value: f64) -> f64 {
        if kind == T::IGNITE {
            if self.flag(F::DoubleFlammability, tags) {
                value *= 2.;
            }
            // Cover in Ash doubles flammability, without changing fire damage taken.
            if self.snap.has_cond(ConditionKey::EnemyCoveredInAsh) {
                value *= 2.;
            }
        } else if kind == T::SHOCK && self.snap.drenched_shock > 0. {
            value *= 1. + self.snap.drenched_shock / 100.;
        }
        value
    }

    /// Average landed hits across hands. Wither duration can be infinite even without a hit.
    pub(in crate::calc) fn report_wither<'a>(
        self,
        skill: T,
        threshold: Option<f64>,
        hands: impl ExactSizeIterator<Item = (T, &'a DamageTaken)>,
        report: &mut BTreeMap<String, f64>,
    ) {
        let tags = skill | T::WITHER;
        let infinite = self.flag(F::WitherNeverExpires, tags);
        if infinite {
            report.insert("wither_infinite_duration".into(), 1.);
        }
        let count = hands.len();
        if count == 0 {
            return;
        }

        let flat = self.base(K::WitherStacksOnHit, skill).max(0.);
        let per_threshold = self.base(K::WitherThresholdChance, skill).max(0.);
        let surpassing = self.flag(F::SurpassingWither, skill);
        let mut chance = 0.;
        let mut expected = 0.;
        for (ctx, dealt) in hands {
            let on_hit = self.base(K::OnHitChance, ctx | T::WITHER).max(0.);
            let mut hand_chance = 0.;
            let mut hand_stacks = 0.;
            for roll in dealt.rolls() {
                let chaos = roll.hit[DamageType::Chaos.idx()];
                let extra = threshold
                    .filter(|&t| t > 0. && chaos > 0.)
                    .map_or(0., |t| chaos / t * per_threshold);
                let raw = (on_hit + extra) / 100.;
                let capped = raw.clamp(0., 1.);
                hand_chance += roll.weight * if flat >= 1. { 1. } else { capped };
                hand_stacks += roll.weight * (flat + if surpassing { raw } else { capped });
            }
            chance += hand_chance;
            expected += hand_stacks;
        }
        chance /= count as f64;
        expected /= count as f64;
        if chance > 0. {
            report.insert("wither_on_hit_pct".into(), 100. * chance);
        }
        if expected > 0. {
            report.insert("expected_wither_per_hit".into(), expected);
        }
        if !infinite {
            let (_, _, _, base, ..) = self.agg(K::BuffDuration, tags);
            if expected > 0. || base.is_some() {
                let duration = base.unwrap_or(4.)
                    * self.mult(K::BuffDuration, tags)
                    * self.snap.debuff_duration;
                report.insert("wither_duration_seconds".into(), duration);
            }
        }
    }
}
