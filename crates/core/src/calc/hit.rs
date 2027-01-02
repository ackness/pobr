//! Pure hit-stage arithmetic: `[min, max]` weapon settlement, PoE2 two-phase damage conversion,
//! non-recursive gain-as-extra, Lucky damage expectation, PoE2 accuracy hit chance, and
//! zero-floored resistance penetration.

mod player;

use serde::{Deserialize, Serialize};

use super::{DamageType, FlagId as F, ModKey as K, TagMask as T, TargetSel};

impl super::ActorInputs {
    /// One Thorns hit has its own base and no weapon, skill links or assumed event rate.
    pub(super) fn thorns(
        &self,
        build: &super::BuildSpec,
        snap: &super::StatSnapshot,
        skill: T,
        row: &mut std::collections::BTreeMap<String, f64>,
    ) -> f64 {
        let player = self.mods.view(super::TargetSel::Player, snap);
        let chance = player.chance_on_hit(skill, T::THORNS);
        if chance > 0. && build.can_hit() {
            row.insert("thorns_on_hit_pct".into(), 100. * chance);
        }
        let p = player.global();
        let base = DamageType::ALL.map(|dt| p.base(K::Thorns, T::element_req(dt)));
        if base.iter().all(|&d| d <= 0.)
            && !self.mods.ranges.iter().any(|e| {
                e.actor == TargetSel::Player
                    && e.req == T::THORNS
                    && !e.skill_only
                    && super::eval_tags(e.max, &e.tags, snap).is_some_and(|v| v > 0.)
            })
        {
            return 0.;
        }
        let source = super::SettledWeapon {
            base_min: base,
            base_max: base,
            ..Default::default()
        };
        let hit = p.resolve_hit(build, &source, T::THORNS, 1., None);
        row.insert("thorns_crit_chance".into(), hit.crit_chance);
        p.on_damage(T::THORNS, &source, &hit, row);
        hit.avg_hit
    }
}

/// Keep separate damage vectors until armour and per-hit recovery caps have been applied.
#[derive(Debug, Clone, Default)]
pub(super) struct Roll {
    pub weight: f64,
    pub critical: Option<f64>,
    /// Expected damage and upper bound in this outcome, before the critical multiplier.
    pub mean: [f64; 5],
    pub max: [f64; 5],
    pub(super) hit: [f64; 5],
}

#[derive(Debug, Clone)]
pub(super) struct DamageTaken {
    first: [Roll; 2],
    extra_rolls: Vec<Roll>,
}

pub(super) fn crit_factor(average: bool, chance: f64, multiplier: f64) -> f64 {
    if average {
        1. + chance * (multiplier - 1.)
    } else {
        1.
    }
}

impl DamageTaken {
    pub(super) fn new(chance: f64, mult: f64, loss: f64, average: bool) -> (Self, f64, f64) {
        let roll = |weight, critical| Roll {
            weight,
            critical,
            ..Default::default()
        };
        let mut result = Self {
            first: [roll(1. - chance, None), roll(chance, Some(mult))],
            extra_rolls: Vec::new(),
        };
        let mut stats = (chance, mult);
        if chance > 0. && loss > 0. {
            // Each failure removes another share of the original bonus. The remaining
            // probability still counts as a critical hit after the bonus is exhausted.
            let mut left = 1. - chance;
            let mut bonus = chance * (mult - 1.);
            let mut remaining = 100. - loss;
            while remaining > 0. && left > 0. {
                let extra = (mult - 1.) * remaining / 100.;
                let weight = chance * left;
                if average {
                    result.extra_rolls.push(roll(weight, Some(1. + extra)));
                }
                bonus += weight * extra;
                left -= weight;
                remaining -= loss;
            }
            result.first[0] = roll(left, Some(1.));
            stats = (1., 1. + bonus);
        }
        if !average {
            result.first = [roll(1., None), Roll::default()];
        }
        (result, stats.0, stats.1)
    }

    /// An endpoint roll is independent of critical rolls and other damage types.
    /// Keep both outcomes until all nonlinear caps and mitigation have settled.
    pub(super) fn draw(
        &mut self,
        dt: DamageType,
        min: f64,
        max: f64,
        lucky: f64,
        endpoints: bool,
    ) -> f64 {
        let i = dt.idx();
        let n = self.extra_rolls.len();
        let split = endpoints && min < max;
        if split {
            self.extra_rolls.extend_from_within(..);
            self.extra_rolls.extend_from_slice(&self.first);
        }
        let (normal, upper) = self.extra_rolls.split_at_mut(n);
        let chance = if split { 0.5 + lucky * 0.25 } else { 0. };
        let mean = if split {
            min
        } else {
            expected_roll_prob(min, max, lucky)
        };
        for r in self.first.iter_mut().chain(normal) {
            r.weight *= 1. - chance;
            r.mean[i] = mean;
            r.max[i] = if split { min } else { max };
        }
        for r in upper {
            r.weight *= chance;
            r.mean[i] = max;
            r.max[i] = max;
        }
        mean + (max - mean) * chance
    }

    pub(super) fn mitigate(
        &mut self,
        source: super::ModView<'_>,
        build: &super::BuildSpec,
        skill: T,
        dt: DamageType,
        penetration: f64,
        fixed: f64,
    ) {
        let enemy = source.for_target(TargetSel::Enemy);
        let ctx = skill | T::damage_ctx(dt);
        if dt == DamageType::Physical {
            let base = build.scenario.enemy_resists[0] / 100.;
            let ignore = (source.eval(K::IgnorePhysDrChance, ctx, 0.) / 100.).clamp(0., 1.);
            let bypass = (source.base(K::IgnoreArmourChance, ctx) / 100.).clamp(0., 1.);
            self.settle(dt, enemy, ctx, fixed, |hit, _| {
                // Ignoring armour preserves other physical reduction, including Crush.
                let pdr = source.snap.enemy_pdr(hit, base) * (1. - bypass)
                    + source.snap.enemy_pdr(0., base) * bypass;
                hit * (1. - pdr * (1. - ignore))
            });
        } else {
            let player = source.for_target(TargetSel::Player);
            let res = player.target_resist(enemy, build, skill, dt);
            let (normal, critical) = source.resist_multipliers(ctx, dt, res, penetration);
            self.settle(dt, enemy, ctx, fixed, |hit, crit| {
                hit * if crit { critical } else { normal }
            });
        }
    }

    pub(super) fn settle(
        &mut self,
        dt: DamageType,
        enemy: super::ModView<'_>,
        ctx: T,
        fixed: f64,
        f: impl Fn(f64, bool) -> f64,
    ) {
        let crit = std::cell::LazyCell::new(|| enemy.mult(K::EnemyDamageTaken, ctx | T::CRITICAL));
        let normal = enemy.mult(K::EnemyDamageTaken, ctx);
        for roll in self.first.iter_mut().chain(&mut self.extra_rolls) {
            if roll.weight > 0. {
                let hit = roll.mean[dt.idx()] * roll.critical.unwrap_or(1.) + fixed;
                let critical = roll.critical.is_some();
                let taken = if critical { *crit } else { normal };
                roll.hit[dt.idx()] = (f(hit, critical) * taken).max(0.);
            }
        }
    }

    pub(super) fn rolls(&self) -> impl Iterator<Item = &Roll> {
        self.first
            .iter()
            .chain(&self.extra_rolls)
            .filter(|r| r.weight > 0.)
    }

    pub(super) fn expected(&self, f: impl Fn([f64; 5]) -> f64) -> f64 {
        self.rolls().map(|r| r.weight * f(r.hit)).sum()
    }

    pub(super) fn total(&self) -> f64 {
        self.expected(|v| v.iter().sum())
    }

    pub(super) fn by_type(&self) -> [f64; 5] {
        std::array::from_fn(|i| self.expected(|v| v[i]))
    }

    pub(super) fn chances(&self, f: impl Fn([f64; 5]) -> f64) -> [f64; 2] {
        let mut chances = [0.; 2];
        for roll in self.rolls() {
            chances[usize::from(roll.critical.is_some())] += roll.weight * f(roll.hit);
        }
        chances
    }
}

impl super::ModView<'_> {
    pub(super) fn contribution(self, ctx: T, kind: T, hit: [f64; 5]) -> f64 {
        let native = match kind {
            T::LIFE | T::MANA | T::ES if self.flag(F::ElementalLeech, ctx | kind) => {
                T::FIRE | T::COLD | T::LIGHTNING
            }
            T::LIFE | T::MANA | T::ES | T::BLEED | T::IMPALE => T::PHYS,
            T::FREEZE | T::IGNITE | T::SHOCK
                if self.snap.pinnacle > 0. && !ctx.matches(T::MINION, T::NONE) =>
            {
                T::FIRE | T::COLD | T::LIGHTNING
            }
            T::FREEZE | T::CHILL => T::COLD,
            T::SHOCK => T::LIGHTNING,
            T::ELECTROCUTE if self.snap.rod > 0. => T::LIGHTNING,
            T::IGNITE => T::FIRE,
            T::POISON => T::PHYS | T::CHAOS,
            _ => T::NONE,
        };
        DamageType::ALL
            .into_iter()
            .zip(hit)
            .filter_map(|(dt, amount)| {
                let tags = ctx | kind | T::damage_ctx(dt);
                (amount > 0.
                    && (native.matches(T::element_req(dt), T::NONE)
                        || self.flag(F::Contributes, tags))
                    && !self.flag(F::CannotContribute, tags))
                .then_some(amount)
            })
            .sum()
    }

    pub(super) fn leech_pool(self, pool: T) -> T {
        if pool == T::LIFE && self.flag(F::LeechToEs, T::NONE) {
            T::ES
        } else {
            pool
        }
    }

    pub(super) fn leech_mult(self, pool: T) -> f64 {
        if self.flag(F::CannotLeech, pool) {
            0.
        } else {
            self.mult(K::LeechAmount, pool)
        }
    }

    pub(crate) fn armour_break_mult(self, ctx: T) -> f64 {
        if self.flag(F::CannotBreakArmour, ctx) {
            return 0.;
        }
        self.mult(K::ArmourBreakAmount, ctx) * (1. + self.snap.mark.armour_break / 100.)
    }

    /// Heavy Stun and Sand Disks scale break by rarity before any percentage cap.
    pub(super) fn armour_break_by_rarity(self, ctx: T, amount: f64) -> f64 {
        use super::ConditionKey::{EnemyMagic, EnemyRareOrUnique};
        let rarity = if self.snap.has_cond(EnemyRareOrUnique) {
            1.
        } else if self.snap.has_cond(EnemyMagic) {
            2.
        } else {
            3.
        };
        amount * self.armour_break_mult(ctx) * rarity
    }

    // Break from damage uses the hit the enemy took. It cannot change that same hit.
    pub(super) fn armour_break(
        self,
        ctx: T,
        local: &super::LocalWeaponMods,
        dealt: &DamageTaken,
    ) -> (f64, Option<f64>) {
        let [normal, critical] = [ctx, ctx | T::CRITICAL].map(|tags| self.armour_break_mult(tags));
        let shares = DamageType::ALL.map(|dt| {
            (self.base(K::ArmourBreakFromDamage, ctx | T::damage_ctx(dt)) + local.break_from_damage)
                / 100.
        });
        let [base, bonus] = local.armour_break;
        let flat = |tags| base + self.base(K::ArmourBreakAmount, tags);
        let amounts = [flat(ctx), flat(ctx | T::CRITICAL) + bonus];
        let mut amount = 0.;
        for roll in dealt.rolls() {
            let i = usize::from(roll.critical.is_some());
            let scaled: f64 = roll
                .hit
                .iter()
                .zip(shares)
                .map(|(hit, pct)| hit * pct)
                .sum();
            amount += roll.weight * (amounts[i] + scaled) * [normal, critical][i];
        }
        (amount, (critical != normal).then_some(100. * critical))
    }

    pub(super) fn on_damage(
        self,
        ctx: T,
        hand: &super::SettledWeapon,
        hit: &ResolvedHit,
        row: &mut std::collections::BTreeMap<String, f64>,
    ) {
        let dealt = &hit.dealt;
        let source = if ctx == T::THORNS {
            "thorns_"
        } else if hand.slot == super::SlotKind::WeaponOff {
            "off_hand_"
        } else {
            ""
        };
        let proxy = ctx & (T::TOTEM | T::TRAP | T::MINION) != T::NONE;
        let local_impales = if proxy { 0. } else { hand.lw.impales_on_hit };
        let impales = (self.base(K::ImpalesOnHit, ctx) + local_impales)
            .floor()
            .max(0.);
        if ctx & T::MINION == T::NONE && impales > 0. {
            // PoE2 Impale stores 30% of pre-mitigation eligible hit damage per stack.
            let per_stack = dealt
                .rolls()
                .map(|r| {
                    r.weight * self.contribution(ctx, T::IMPALE, r.mean) * r.critical.unwrap_or(1.)
                })
                .sum::<f64>()
                * 0.30
                * self.mult(K::ImpaleMagnitude, ctx);
            row.insert(format!("{source}impales_on_hit"), impales);
            if per_stack > 0. {
                row.insert(format!("{source}impale_damage_per_stack"), per_stack);
            }
        }
        if ctx & T::MINION == T::NONE {
            let cw = self
                .base(K::CriticalWeaknessOnHit, ctx)
                .floor()
                .clamp(0., super::CRITICAL_WEAKNESS_LIMIT);
            if cw > 0. {
                row.insert(format!("{source}critical_weakness_on_hit"), cw);
            }
        }
        if proxy {
            return;
        }
        let (amount, critical) = self.armour_break(ctx, &hand.lw, dealt);
        if amount > 0. {
            row.insert(format!("{source}armour_break_on_hit"), amount);
        }
        if let Some(mult) = critical {
            row.insert(format!("{source}critical_armour_break_mult"), mult);
        }
        let loss = self.base(K::BloodLossOnHit, ctx);
        if loss > 0. {
            row.insert(
                format!("{source}blood_loss_on_hit"),
                dealt.expected(|v| v[0]) * loss / 100.,
            );
        }
        if ctx.matches(T::ATTACK, T::SPELL | T::SECONDARY) {
            let phys_pct = hand.lw.corrupted_blood_phys_pct.max(0.);
            let all_pct = (hand.lw.corrupted_blood_all_pct
                + self.base(K::CorruptedBloodOnHitPct, ctx))
            .max(0.);
            if phys_pct > 0. || all_pct > 0. {
                let cb = dealt
                    .expected(|v| v[0] * phys_pct / 100. + v.iter().sum::<f64>() * all_pct / 100.);
                if cb > 0. {
                    row.insert(format!("{source}corrupted_blood_inflicted_on_hit"), cb);
                }
            }
        }
        if ctx.matches(T::ATTACK, T::SPELL | T::SECONDARY)
            && hand.lw.stun_buildup_inc != 0.
            && hit.stun_buildup > 0.
        {
            row.insert(format!("{source}stun_buildup_mult"), hit.stun_buildup);
        }
        if hand.lw.always_freeze && !self.flag(F::CannotBuild, ctx | T::FREEZE.ailment_ctx()) {
            row.insert(format!("{source}freeze_on_hit_pct"), 100.);
        }
        if ctx != T::THORNS && ctx.matches(T::ATTACK, T::SPELL) && hand.lw.purify_chance > 0. {
            let purify = hand.lw.purify_chance.clamp(0., 100.);
            row.insert(format!("{source}purify_on_kill_pct"), purify);
            if self.snap.has_cond(crate::ConditionKey::EnemyUndeadOrDemon) {
                // `GameConstants::PurifiedCorpseExplodeLifePercent = 10`.
                row.insert(format!("{source}purify_explode_life_pct"), purify * 0.10);
            }
        }
        for ((src, local), siphon) in [T::LIFE, T::MANA]
            .into_iter()
            .zip(hand.lw.physical_leech)
            .zip(self.snap.mark.leech)
        {
            let siphon = if ctx.matches(T::ATTACK, T::NONE) {
                siphon
            } else {
                0.
            };
            let all = self.base(K::HitLeech, ctx | src);
            let phys = self.base(K::PhysicalLeech, ctx | src) + local;
            if all == 0. && phys == 0. && siphon == 0. {
                continue;
            }
            let pool = self.leech_pool(src);
            let key = match pool {
                T::LIFE => "life",
                T::MANA => "mana",
                _ => "es",
            };
            let (prefix, effectiveness) = match self.snap.leech_resistance {
                Some(r) => {
                    let rare = self.snap.has_cond(crate::ConditionKey::EnemyRareOrUnique);
                    ("", 1. - f64::from(r[usize::from(rare)]) / 10000.)
                }
                None => ("unresisted_", 1.),
            };
            let amount = dealt.expected(|hit| {
                let total: f64 = hit.iter().sum();
                let cap = self.snap.constants.effective_max_damage_for_leech;
                let scale = cap / total.max(cap);
                (total * all + self.contribution(ctx, src, hit) * phys + hit[0] * siphon) * scale
            }) * effectiveness
                * self.leech_mult(pool)
                / 100.;
            row.insert(format!("{prefix}{source}{key}_leech"), amount);
            let speed = self.mult(K::LeechRate, pool);
            if speed > 0. && amount > 0. {
                let timing = if ctx == T::THORNS { source } else { "" };
                row.insert(format!("{timing}{key}_leech_seconds"), 1. / speed);
                if self.flag(F::RetainLeech, pool) {
                    row.insert(format!("{prefix}{source}retained_life_leech"), amount);
                }
                if self.flag(F::OverflowLeech, pool) {
                    row.insert(
                        format!("{prefix}{source}leech_overflow"),
                        amount.min(self.snap.max_life * 0.5),
                    );
                }
            }
        }
    }
}

/// Split conversion and gain-as-extra tables collected for one hit context.
///
/// Inherent gains read the original hit and can be converted by global modifiers.
/// Other gains read the converted base. Neither pass gains from another gain.
#[derive(Debug, Clone, Default)]
pub(crate) struct ConversionTable {
    pub skill: [[f64; 5]; 5],
    pub skill_gains: Vec<(Option<DamageType>, DamageType, f64)>,
    pub global: [[f64; 5]; 5],
    pub gains: [[f64; 5]; 5],
    pub gain_all_as: [f64; 5],
    pub gain_as_cold_instead: bool,
}

/// Output of resolving a single 5-element hit prior to action-rate multiplication.
#[derive(Debug, Clone)]
pub(crate) struct ResolvedHit {
    pub avg_hit: f64,
    pub(super) dealt: DamageTaken,
    /// Scaled pre-mitigation per-type average damage indexed by `DamageType::idx()`.
    pub damaging_hit: [f64; 5],
    pub hit_chance: f64,
    pub crit_chance: f64,
    pub crit_mult: f64,
    pub stun_buildup: f64,
}

impl ResolvedHit {
    /// The stored critical chance includes misses. A landed hit only rolls against this share.
    pub(crate) fn crit_on_hit(&self) -> f64 {
        if self.hit_chance > 0. {
            (self.crit_chance / self.hit_chance).clamp(0., 1.)
        } else {
            0.
        }
    }
}

/// A hidden split applies only to the base. Local physical rolls and quality come later.
pub(super) fn settle_weapon_base(
    w: &super::WeaponSpec,
    local: &super::LocalWeaponMods,
    quality: f64,
) -> ([f64; 5], [f64; 5]) {
    let mult = (1. + local.phys_pct / 100.).max(0.) * (1. + quality.max(0.) / 100.);
    let mut split = local.base_split;
    split[0] = 100. - split.iter().sum::<f64>();
    let settle = |base: f64, mut damage: [f64; 5]| {
        if split[0] == 100. {
            damage[0] += base;
        } else {
            for (value, pct) in damage.iter_mut().zip(split) {
                *value += (base * pct / 100.).floor();
            }
        }
        damage[0] = if local.no_phys {
            0.
        } else {
            damage[0].max(0.) * mult
        };
        damage
    };
    (
        settle(w.base_phys_min, local.add_min),
        settle(w.base_phys_max, local.add_max),
    )
}

/// All destinations read the original hit. Only outgoing conversion normalizes
/// shares above 100%. Incoming shifts can increase the total damage taken.
pub(super) fn redistribute(input: [f64; 5], matrix: &[[f64; 5]; 5], normalize: bool) -> [f64; 5] {
    let mut out = [0.0_f64; 5];
    for (src, &amt) in input.iter().enumerate().filter(|&(_, &a)| a > 0.0) {
        let sum: f64 = matrix[src]
            .iter()
            .enumerate()
            .filter_map(|(d, &p)| (d != src && p > 0.0).then_some(p))
            .sum();
        let scale = if normalize && sum > 100.0 {
            100.0 / sum
        } else {
            1.0
        };
        let mut moved = 0.0;
        for (dst, &pct) in matrix[src].iter().enumerate() {
            if dst != src && pct > 0.0 {
                let delta = amt * (pct * scale / 100.0);
                out[dst] += delta;
                moved += delta;
            }
        }
        out[src] += (amt - moved).max(0.0);
    }
    out
}

/// One end of the first hit's damage range in Physical, Fire, Cold, Lightning, Chaos order.
#[derive(Debug, Default, PartialEq, Clone, Serialize, Deserialize)]
pub struct HitStageBound {
    pub entry: [f64; 5],
    pub after_flat: [f64; 5],
    pub after_skill_conversion: [f64; 5],
    pub after_global_conversion: [f64; 5],
    /// Inherent extra damage after global conversion, added to the converted base.
    pub inherent_gains: [f64; 5],
    /// Extra damage from the converted base, excluding inherent gains.
    pub global_gains: [f64; 5],
    pub after_all_gains: [f64; 5],
    pub after_scaling: [f64; 5],
}

impl HitStageBound {
    fn is_finite(&self) -> bool {
        [
            &self.entry,
            &self.after_flat,
            &self.after_skill_conversion,
            &self.after_global_conversion,
            &self.inherent_gains,
            &self.global_gains,
            &self.after_all_gains,
            &self.after_scaling,
        ]
        .into_iter()
        .flatten()
        .all(|v| v.is_finite())
    }
}

/// Player first-hit arithmetic before critical averaging and enemy mitigation.
#[derive(Debug, Default, PartialEq, Clone, Serialize, Deserialize)]
pub struct HitStageTrace {
    pub min: HitStageBound,
    pub max: HitStageBound,
    /// Expected roll including luck and endpoint selection, before critical scaling.
    pub pre_crit_roll: [f64; 5],
    pub unscalable_phys: f64,
}

impl HitStageTrace {
    pub(super) fn is_finite(&self) -> bool {
        self.min.is_finite()
            && self.max.is_finite()
            && self.pre_crit_roll.iter().all(|v| v.is_finite())
            && self.unscalable_phys.is_finite()
    }
}

/// Prohibitions act on each destination after all conversions and gains.
pub(super) fn damage_channels(blocked: T) -> impl Iterator<Item = (DamageType, T)> {
    DamageType::ALL
        .into_iter()
        .map(|dt| (dt, T::damage_ctx(dt)))
        .filter(move |(_, tags)| !tags.intersects(blocked))
}

/// Keep inherent extras separate until global gains have read their base.
pub(super) fn apply_conversion_and_gain(
    base: [f64; 5],
    table: Option<&ConversionTable>,
    mut trace: Option<&mut HitStageBound>,
) -> [f64; 5] {
    let Some(table) = table else {
        return base;
    };
    let skill = redistribute(base, &table.skill, true);
    let after_conv = redistribute(skill, &table.global, true);
    if let Some(t) = trace.as_deref_mut() {
        t.after_flat = base;
        t.after_skill_conversion = skill;
        t.after_global_conversion = after_conv;
    }
    let mut final_base = after_conv;
    let destination = |dst| {
        if table.gain_as_cold_instead {
            DamageType::Cold.idx()
        } else {
            dst
        }
    };
    if !table.skill_gains.is_empty() {
        let mut extra = [0.; 5];
        for &(from, to, pct) in &table.skill_gains {
            let amount = match from {
                Some(dt) => base[dt.idx()].max(0.),
                None => base.iter().filter(|&&v| v > 0.).sum(),
            };
            extra[destination(to.idx())] += amount * pct / 100.;
        }
        let inherent = redistribute(extra, &table.global, true);
        if let Some(t) = trace.as_deref_mut() {
            t.inherent_gains = inherent;
        }
        for (total, added) in final_base.iter_mut().zip(inherent) {
            *total += added;
        }
    }
    for (src, &amt) in after_conv.iter().enumerate().filter(|&(_, &a)| a > 0.0) {
        for dst in 0..5 {
            let g_pct = table.gains[src][dst] + table.gain_all_as[dst];
            if g_pct > 0.0 {
                let target = destination(dst);
                let added = amt * (g_pct / 100.0);
                final_base[target] += added;
                if let Some(t) = trace.as_deref_mut() {
                    t.global_gains[target] += added;
                }
            }
        }
    }
    if let Some(t) = trace {
        t.after_all_gains = final_base;
    }
    final_base
}

/// Expected roll over `[min, max]` with probability `luck_frac` in `[0, 1]` of rolling twice
/// and taking the higher value (`(min + max)/2` at 0, `(min + 2*max)/3` at 1).
fn expected_roll_prob(min: f64, max: f64, luck_frac: f64) -> f64 {
    let (lo, hi) = (min.min(max).max(0.0), min.max(max).max(0.0));
    (lo + hi) * 0.5 + (hi - lo) / 6.0 * luck_frac.clamp(0.0, 1.0)
}

impl super::ModView<'_> {
    /// A fixed minion hit has no independent upper roll or added weapon range.
    pub(crate) fn converted_hit(
        self,
        ctx: T,
        base: [f64; 5],
    ) -> impl Iterator<Item = (DamageType, T, f64)> {
        let damage = apply_conversion_and_gain(base, self.conversions(ctx, true).as_ref(), None);
        damage_channels(self.prohibited_damage(ctx))
            .map(move |(dt, tags)| (dt, ctx | tags, damage[dt.idx()]))
    }

    /// Apply damage prohibitions to the final type, after any hit conversion.
    pub(crate) fn prohibited_damage(self, ctx: T) -> T {
        let mut blocked = T::NONE;
        if self.flag(F::AvatarOfFire, ctx) {
            blocked |= T::PHYS | T::COLD | T::LIGHTNING | T::CHAOS;
        }
        if self.target == TargetSel::Player && self.snap.elemental_archon && ctx.contains(T::SPELL)
        {
            blocked |= T::PHYS | T::CHAOS;
        }
        if self.flag(F::DealNoElementalDamage, ctx) {
            blocked |= T::ELEM;
        }
        if self.flag(F::DealNoChaosDamage, ctx) {
            blocked |= T::CHAOS;
        }
        blocked
    }

    /// Ailments inherit the attacker's pre-mitigation hit. Independent DoTs use Damage alone.
    pub(crate) fn hit_damage_mult(self, ctx: T, extra_inc: f64) -> f64 {
        let (_, inc, more, ..) = self.agg(K::HitDamage, ctx);
        self.mult_with_inc(K::Damage, ctx, extra_inc + inc) * more.max(0.)
    }

    /// A resistance set by Presence applies to hits, damage over time and allies.
    /// Hit-only penetration and resistance bypass are applied by the caller.
    pub(super) fn target_resist(
        self,
        enemy: Self,
        build: &super::BuildSpec,
        ctx: T,
        dt: DamageType,
    ) -> f64 {
        use DamageType::{Cold, Fire, Lightning};
        let resist = |kind: DamageType| {
            let tag = T::damage_ctx(kind);
            if self.flag(F::EnemyNoResistance, tag) {
                return 0.;
            }
            let base = if kind == Lightning && self.flag(F::EnemyLightningResEqualsYours, tag) {
                self.snap.lightning_resist
            } else {
                build.scenario.enemy_resists[kind.idx()]
            };
            base + enemy.base(K::EnemyResist, ctx | tag) + self.snap.exposures[kind.idx()]
        };
        if matches!(dt, Fire | Cold | Lightning) && self.flag(F::EnemyLowestElemRes, ctx) {
            [Fire, Cold, Lightning]
                .map(resist)
                .into_iter()
                .fold(f64::INFINITY, f64::min)
        } else {
            resist(dt)
        }
    }

    /// Invert before penetration. A penetration floor or critical bypass can affect one roll only.
    fn resist_multipliers(self, ctx: T, kind: DamageType, res: f64, local_pen: f64) -> (f64, f64) {
        if self.flag(F::IgnoreEnemyRes, ctx) {
            return (1., 1.);
        }
        let elem = kind != DamageType::Chaos;
        let pen = self.eval(K::Penetration, ctx, 0.) + local_pen;
        let floor = if elem && self.flag(F::ElemPenBelowZero, ctx) {
            -50.
        } else {
            0.
        };
        let chance = if elem {
            (self.base(K::InvertResChance, ctx) / 100.).clamp(0., 1.)
        } else {
            0.
        };
        let a = apply_penetration_floor(res, pen, floor);
        let b = apply_penetration_floor(-res, pen, floor);
        let damage = |cap: f64| 1. - ((1. - chance) * a.min(cap) + chance * b.min(cap)) / 100.;
        let normal = if elem && self.flag(F::IgnorePositiveElemRes, ctx) {
            damage(0.)
        } else {
            damage(90.)
        };
        let crit = if self.flag(F::CritIgnoreEnemyRes, ctx) {
            1.
        } else if elem && self.flag(F::CritIgnorePositiveElemRes, ctx) {
            damage(0.)
        } else {
            normal
        };
        (normal, crit)
    }

    /// Distance affects the hit check, never the character's rating for other bonuses.
    pub(super) fn accuracy_at_range(self, rating: f64, penalty: f64) -> f64 {
        let t = ((self.snap.enemy_distance.unwrap_or_default() - 20.) / 70.).clamp(0., 1.);
        rating * (1. - 0.9 * penalty * t).max(0.)
    }

    fn accuracy_and_crit(
        self,
        build: &super::BuildSpec,
        hand: &super::LocalWeaponMods,
        ctx: super::TagMask,
        guaranteed: bool,
    ) -> (f64, f64, f64) {
        let s = self.snap;
        let base = (6. * (s.level - 1. + s.dexterity.max(0.)) + hand.accuracy).max(0.);
        let mut rating = self.eval(K::Accuracy, ctx, base);
        if self.flag(F::DoubleAccuracy, ctx) {
            rating *= 2.;
        }
        let (hit, excess_hit_pct) =
            self.attack_hit_and_excess(build, hand, ctx, rating, guaranteed);
        let excess_crit_pct = excess_hit_pct * self.base(K::ExcessHitToCritPct, ctx).max(0.) / 100.;
        let extra: f64 = self
            .entries(K::AccuracyPerCritBonus, ctx)
            .filter_map(|e| super::eval_tags(e.val, &e.tags, s))
            .filter(|&n| n > 0.)
            .map(|n| (rating / n).floor())
            .sum();
        let base = 100. + hand.crit_mult;
        let (flat, inc, more, ..) = self.agg(K::CritMult, ctx);
        let bonus = (base + flat) * (1. + (inc + extra) / 100.) * more + s.mark.crit_mult;
        (hit, excess_crit_pct, 1. + bonus.max(0.) / 100.)
    }

    fn attack_hit_and_excess(
        self,
        build: &super::BuildSpec,
        hand: &super::LocalWeaponMods,
        ctx: super::TagMask,
        rating: f64,
        guaranteed: bool,
    ) -> (f64, f64) {
        if guaranteed {
            return (1., 0.);
        }
        let s = self.snap;
        let at_range = if hand.no_accuracy_penalty || self.flag(F::NoAccuracyPenalty, ctx) {
            rating
        } else {
            self.accuracy_at_range(rating, self.mult(K::AccuracyPenalty, ctx))
        };
        // Maim reduces Evasion only. Blind also affects enemy Accuracy.
        let mut evasion = s.enemy_rating(build.scenario.enemy_evasion);
        if s.has_cond(crate::ConditionKey::EnemyMaimed) {
            evasion = evasion.map(|r| r * 0.85);
        }
        let uncapped_pct = poe2_uncapped_hit_pct(at_range, evasion);
        let cannot_evade = hand.always_hit
            || s.has_cond(crate::ConditionKey::EnemyPinned)
            || self.flag(F::AlwaysHit, ctx);
        let hit = if cannot_evade {
            1.
        } else {
            uncapped_pct.min(100.) / 100.
        };
        (hit, (uncapped_pct - 100.).max(0.))
    }
}

/// Uncapped PoE2 offensive attack hit chance in percentage points (`[5, 125]`), or `100`
/// when enemy evasion is unconfigured.
fn poe2_uncapped_hit_pct(accuracy: f64, enemy_evasion: Option<f64>) -> f64 {
    let Some(eva) = enemy_evasion.filter(|&e| e >= 0. && e.is_finite()) else {
        return 100.;
    };
    if accuracy <= 0. {
        return if eva == 0. { 100. } else { 5. };
    }
    (accuracy * 1.25 / (accuracy + eva * 0.3) * 100.0)
        .round()
        .clamp(5.0, 125.0)
}

/// Armour's contribution before additive reductions and the 90% cap.
pub(crate) fn phys_pdr(armour: f64, hit: f64) -> f64 {
    if armour > 0.0 && hit > 0.0 {
        armour / (armour + 10.0 * hit)
    } else {
        0.0
    }
}

impl super::StatSnapshot {
    /// Crush can push reduction below zero. Only hits get the armour term.
    pub(super) fn enemy_pdr(&self, hit: f64, base_pdr: f64) -> f64 {
        let crush = if self.has_cond(crate::ConditionKey::EnemyCrushed) {
            0.15
        } else {
            0.
        };
        let armour = self.enemy_armour;
        let reduction = phys_pdr(armour.abs(), hit).copysign(armour);
        (base_pdr + reduction - crush).clamp(-2.0, 0.9)
    }
}

/// Applies PoE2 resistance penetration down to `floor` (`0.0` normally, `-50.0` with
/// `elemental_penetration_can_go_down_to_override`).
pub(crate) fn apply_penetration_floor(resist: f64, pen: f64, floor: f64) -> f64 {
    let r = resist.clamp(-200.0, 90.0);
    if r > floor {
        (r - pen.max(0.0)).max(floor)
    } else {
        r
    }
}

/// Applies PoE2 resistance penetration with the standard zero floor (`[-200, 90]`, never below `0`).
pub(crate) fn apply_penetration(resist: f64, pen: f64) -> f64 {
    apply_penetration_floor(resist, pen, 0.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calc::{BuildSpec, ScenarioInput, WeaponSpec, evaluate_pipeline};
    use crate::rules_items::build_default_registry;
    use crate::types::{
        Provenance, SlotKind, SourceDomain, SourceInstanceId, SourcePacket, StatSlot,
    };

    fn approx(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-9, "expected {b}, got {a}");
    }

    #[test]
    fn hand_hit_damaging_hit_pre_mitigation_and_crit_toggle() {
        let reg = build_default_registry().unwrap();
        let w = WeaponSpec {
            slot: SlotKind::WeaponMain,
            base_phys_min: 100.0,
            base_phys_max: 100.0,
            base_aps: 1.0,
            base_crit_pct: 50.0,
            ..Default::default()
        };
        let slot = |id: &str, value| StatSlot {
            stat_id: id.into(),
            value,
            is_local: false,
        };
        let b1 = BuildSpec {
            weapons: vec![w.clone()],
            packets: vec![SourcePacket {
                instance_id: SourceInstanceId("mods".into()),
                domain: SourceDomain::Passive,
                slots: vec![
                    slot(
                        "active_skill_base_physical_damage_%_to_convert_to_fire",
                        40.0,
                    ),
                    slot("fire_damage_+%", 50.0),
                ],
                provenance: Provenance::default(),
            }],
            scenario: ScenarioInput {
                enemy_armour: Some(10_000.0),
                enemy_resists: [0.0, 75.0, 0.0, 0.0, 0.0],
                apply_crit_average: true,
                ..Default::default()
            },
            ..Default::default()
        };
        let h1 = &evaluate_pipeline(&b1, &reg, None, Default::default(), false)
            .hits
            .hands[0]
            .hit;
        approx(h1.damaging_hit[0], 90.0);
        approx(h1.damaging_hit[1], 90.0);
        assert!(h1.avg_hit < h1.damaging_hit.iter().sum::<f64>());
        let b2 = BuildSpec {
            weapons: vec![w],
            scenario: ScenarioInput {
                enemy_armour: Some(10_000.0),
                ..Default::default()
            },
            ..Default::default()
        };
        let h2 = &evaluate_pipeline(&b2, &reg, None, Default::default(), false)
            .hits
            .hands[0]
            .hit;
        approx(h2.damaging_hit[0], 100.0);
        approx(h2.crit_chance, 0.5);
        approx(h2.crit_mult, 2.0);
    }

    #[test]
    fn expected_roll_lucky_and_penetration_floor() {
        approx(expected_roll_prob(10.0, 40.0, 0.), 25.0);
        approx(expected_roll_prob(10.0, 40.0, 1.), 30.0);
        approx(apply_penetration(50.0, 20.0), 30.0);
        approx(apply_penetration(50.0, 80.0), 0.0);
        approx(apply_penetration(0.0, 30.0), 0.0);
        approx(apply_penetration(-25.0, 30.0), -25.0);
        approx(apply_penetration(120.0, 20.0), 70.0);
        approx(apply_penetration(50.0, -10.0), 50.0);
    }
}
