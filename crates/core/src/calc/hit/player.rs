//! Player hits, including linked skills and thorns, use the caller's modifier view.
use super::{DamageTaken, HitStageTrace, ResolvedHit, apply_conversion_and_gain, crit_factor};
use crate::calc::{
    BuildSpec, DamageType, FlagId as F, ModKey as K, ModView, ScenarioVar as V, SettledWeapon,
    TagMask as T,
};

impl ModView<'_> {
    /// Apply flat damage in source order before converting either endpoint.
    fn converted_range(
        self,
        build: &BuildSpec,
        hand: &SettledWeapon,
        ctx: T,
        attack: bool,
        trace: Option<&mut HitStageTrace>,
    ) -> [[f64; 5]; 2] {
        let main = self.uses_main_skill();
        let snap = self.snap;
        let mut range = [hand.base_min, hand.base_max];
        self.add_ranges(ctx, &mut range);
        let [mut base_min, mut base_max] = range;
        for dt in DamageType::ALL {
            let tags = ctx | T::element_req(dt);
            let flat = self.base(K::Damage, tags);
            base_min[dt.idx()] += flat;
            base_max[dt.idx()] += flat + self.base(K::DamageMax, tags);
        }
        // Amazon Penetrate adds flat Physical damage from the attacking weapon's own Accuracy Rating.
        if attack && hand.lw.accuracy > 0.0 && ctx.contains(T::WEAPON) {
            let added =
                hand.lw.accuracy * self.base(K::WeaponItemAccuracyToPhysPct, ctx).max(0.0) / 100.0;
            base_min[0] += added;
            base_max[0] += added;
        }

        let mut conv = self
            .conversions(self.mana_context(ctx), !main || build.can_hit())
            .unwrap_or_default();
        conv.gain_as_cold_instead = self.flag(F::GainAllAsColdInstead, ctx);
        for (pct, extra) in conv.gain_all_as.iter_mut().zip(snap.gain_all_as) {
            *pct += extra;
        }

        if main && snap.flame_breath_gain_pct > 0. {
            conv.skill_gains
                .push((None, DamageType::Lightning, snap.flame_breath_gain_pct));
        }
        let life_cost = snap.var(V::SkillLifeCost);
        if main && life_cost > 0. {
            let added = life_cost * self.base(K::LifeCostDamagePct, ctx).max(0.0) / 100.0;
            base_min[0] += added;
            base_max[0] += added;
            let gain = (life_cost / 20.0).floor() * self.inc(K::LifeCostDamagePct, ctx).max(0.0);
            if gain > 0.0 {
                conv.gain_all_as[0] += gain.min(40.0);
            }
        }

        let (lo, hi) = if let Some(t) = trace {
            t.min.entry = hand.base_min;
            t.max.entry = hand.base_max;
            (Some(&mut t.min), Some(&mut t.max))
        } else {
            (None, None)
        };
        [
            apply_conversion_and_gain(base_min, &conv, lo),
            apply_conversion_and_gain(base_max, &conv, hi),
        ]
    }

    fn critical_rolls(
        self,
        hand: &SettledWeapon,
        ctx: T,
        excess: f64,
        mult: f64,
        average: bool,
    ) -> (DamageTaken, f64, f64) {
        let pre_crit = if self.flag(F::CannotCrit, ctx) {
            0.0
        } else if self.flag(F::AlwaysCrit, ctx) {
            1.0
        } else {
            let (flat, _, _, override_pct, ..) = self.agg(K::BaseCritChance, ctx);
            let base = override_pct.unwrap_or(hand.base_crit_pct) + flat + excess;
            let weakness = self.snap.var(V::CriticalWeaknessStacks);
            ((base * self.mult(K::CritChance, ctx) + weakness) / 100.0).clamp(0., 1.)
        };
        let loss = if self.flag(F::CannotRerollCrit, ctx) {
            0.
        } else {
            self.entries(K::RerollCritLoss, ctx)
                .map(|m| m.val)
                .reduce(f64::min)
                .unwrap_or_default()
        };

        DamageTaken::new(pre_crit, mult, loss, average)
    }

    pub(in crate::calc) fn resolve_hit(
        self,
        build: &BuildSpec,
        hand: &SettledWeapon,
        ctx: T,
        skill_base_mult: f64,
        mut trace: Option<&mut HitStageTrace>,
    ) -> ResolvedHit {
        let snap = self.snap;
        let main = self.uses_main_skill();
        let attack = ctx.matches(T::ATTACK, T::SPELL | T::SECONDARY);
        let [post_min, post_max] =
            self.converted_range(build, hand, ctx, attack, trace.as_deref_mut());
        let blocked = self.prohibited_damage(ctx);

        let rage_more = if attack {
            1.0 + snap.var(V::Rage) * self.mult(K::BuffEffect, T::RAGE) / 100.0
        } else {
            1.0
        };
        let (projectile_inc, projectile_more) = self.projectile_damage(ctx);
        // A shockwave can inherit Warcry damage without becoming a Warcry.
        let damage_tags = if main {
            ctx | (build.skill_hit_tags.unwrap_or_default() & T::WARCRY)
        } else {
            ctx
        };

        // A non-hitting poison cloud borrows attack damage without an accuracy check.
        let no_hit = main && build.deals_no_hit_damage;
        let (hit_chance, excess_crit_pct, crit_mult) =
            self.accuracy_and_crit(build, &hand.lw, ctx, !attack || no_hit);

        let average = build.scenario.apply_crit_average;
        let (mut dealt, crit_chance, crit_mult) =
            self.critical_rolls(hand, ctx, excess_crit_pct, crit_mult, average);
        let critical = crit_factor(average, crit_chance, crit_mult);
        let lucky_weapon = attack
            && hand.lw.lucky_damage
            && !ctx.intersects(T::TOTEM | T::TRAP | T::MINION | T::TRIGGERED);
        let mut damaging_hit = [0.; 5];
        for dt in DamageType::ALL {
            let i = dt.idx();
            let tags = T::damage_ctx(dt);
            let fixed = if dt == DamageType::Physical {
                hand.unscalable_phys
            } else {
                0.
            };
            if tags.intersects(blocked) || post_min[i] <= 0. && post_max[i] <= 0. && fixed <= 0. {
                continue;
            }
            let dt_ctx = ctx | tags;
            let luck_frac = if lucky_weapon || self.flag(F::LuckyDamage, dt_ctx) {
                1.0
            } else {
                (self.eval(K::ExtraDamageRollChance, dt_ctx, 0.0) / 100.0).clamp(0.0, 1.0)
            };
            let common = self.hit_damage_mult(damage_tags | tags, projectile_inc)
                * rage_more
                * skill_base_mult
                * projectile_more;
            let min = (post_min[i] * common).max(0.);
            let max = (post_max[i] * common * self.more(K::DamageMax, dt_ctx)).max(min);
            let endpoints = hand.lw.min_or_max[i] || self.flag(F::MinOrMaxDamage, dt_ctx);
            if let Some(t) = trace.as_deref_mut() {
                t.min.after_scaling[i] = min;
                t.max.after_scaling[i] = max;
            }
            damaging_hit[i] = dealt.draw(dt, min, max, luck_frac, endpoints);

            if !no_hit {
                dealt.mitigate(self, build, ctx, dt, hand.lw.pen[i], fixed);
            }
        }

        if let Some(t) = &mut trace {
            t.pre_crit_roll = damaging_hit;
        }
        damaging_hit.iter_mut().for_each(|v| *v *= critical);
        if !blocked.intersects(T::PHYS) {
            damaging_hit[0] += hand.unscalable_phys;
            if let Some(t) = trace {
                t.unscalable_phys = hand.unscalable_phys;
            }
        }
        let local_stun_inc = if attack { hand.lw.stun_buildup_inc } else { 0. };
        let normal_stun = self.buildup_with_inc(ctx, T::STUN, local_stun_inc);
        let crit_stun = self.buildup_with_inc(ctx | T::CRITICAL, T::STUN, local_stun_inc);
        let stun_buildup = (1. - crit_chance) * normal_stun + crit_chance * crit_stun;
        ResolvedHit {
            avg_hit: dealt.expected(|v| v.iter().sum()) * hit_chance,
            dealt,
            damaging_hit,
            hit_chance,
            crit_chance: crit_chance * hit_chance,
            crit_mult,
            stun_buildup,
        }
    }
}
