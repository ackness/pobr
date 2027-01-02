//! Skill-local modifiers evaluated for both the selected skill and other linked groups.
use super::{
    ActorInputs, BuildSpec, FlagId as F, ModKey as K, ModView, PipelineCtx, TagMask as T, UnsupLog,
};
use crate::SkillLevelRecord;
use std::collections::BTreeMap;

/// Times and speed modifiers belong to one linked skill, never to the actor's other skills.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SkillCosts {
    /// None for skills without separate infusion parts, NONE for their ordinary part.
    pub(crate) infusion: Option<T>,
    mana: i32,
    other: Vec<(String, i32)>,
    speed: T,
    free: bool,
    rage_delay: f64,
    bound: usize,
}

impl From<&SkillLevelRecord> for SkillCosts {
    fn from(level: &SkillLevelRecord) -> Self {
        Self {
            mana: level.base_mana_cost,
            other: level.other_costs.clone(),
            ..Default::default()
        }
    }
}

impl SkillCosts {
    pub(crate) fn bind(&mut self, id: &str, value: f64) -> bool {
        let ongoing = || self.other.iter().any(|(k, _)| k.ends_with("PerMinute"));
        match id {
            "no_cost" if value == 1. => self.free = true,
            "cast_speed_modifiers_apply_to_over_time_cost" if ongoing() => self.speed = T::SPELL,
            "attack_speed_modifiers_apply_to_over_time_cost" if ongoing() => self.speed = T::ATTACK,
            "channelled_skill_suppress_ongoing_rage_cost_for_first_X_ms"
                if self.other.iter().any(|(k, _)| k == "RagePerMinute") =>
            {
                self.rage_delay += value / 1000.;
            }
            _ => return false,
        }
        self.bound += 1;
        true
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Cooldown {
    pub uses: f64,
    pub recovery: f64,
    pub seconds: Option<f64>,
    life_per_second: f64,
    overflowing_chalice_seconds: Option<f64>,
}

impl Cooldown {
    pub(super) fn interval(ms: Option<f64>, recovery: f64) -> Option<f64> {
        ms.filter(|&ms| ms > 0. && recovery > 0.)
            .map(|ms| ms / 1000. / recovery)
    }

    /// Only rates are tick-limited. Durations and life recovery use the exact timer.
    pub(super) fn tick_rate(seconds: f64) -> f64 {
        let ticks = (seconds / super::SERVER_TICK_S).ceil().max(1.);
        1. / (ticks * super::SERVER_TICK_S)
    }

    pub(super) fn limit(self, rate: f64) -> f64 {
        match self.seconds {
            Some(s) => rate.min(Self::tick_rate(s)),
            None if self.uses > 0. => 0.,
            None => rate,
        }
    }

    pub(super) fn report(self, timer: &str, mut put: impl FnMut(&str, f64)) {
        if let Some(seconds) = self.seconds {
            put(timer, seconds);
            // Repeating buffs have no stored uses and never start a cooldown.
            if self.uses > 0. && self.life_per_second > 0. {
                put("life_on_cooldown", self.life_per_second * seconds);
            }
            if let Some(chalice) = self.overflowing_chalice_seconds {
                put("overflowing_chalice_duration_seconds", chalice);
            }
        }
    }
}

impl BuildSpec {
    fn allows_boost(&self, ctx: T, timer: K) -> bool {
        use crate::resolve::has_ci;
        if ctx.intersects(T::TOTEM | T::TRIGGERED)
            || has_ci(&self.active_skill_types, "UsedByProxy")
        {
            return false;
        }
        match timer {
            K::AncestralInterval => !has_ci(&self.active_skill_types, "CannotSpiritStrike"),
            K::VampiricBoostInterval => ctx.contains(T::STRIKE),
            _ => false,
        }
    }

    pub(super) fn uses_local_strike_timer(&self, ctx: T, timer: K) -> bool {
        self.spell_base.is_none()
            && self.attack_base.is_none()
            && ctx.contains(T::STRIKE)
            && self.allows_boost(ctx, timer)
    }
}

impl super::StatSnapshot {
    fn boost_ready(&self, var: crate::ScenarioVar, interval: f64) -> bool {
        interval > 0. && self.vars.get(&var).is_none_or(|&t| t >= interval)
    }

    pub(super) fn settle_boosts(
        &mut self,
        pctx: PipelineCtx<'_>,
        actors: &ActorInputs,
        out: &mut BTreeMap<String, f64>,
    ) {
        use crate::{ScenarioVar as V, TargetSel};
        let (build, ctx) = (pctx.build, pctx.ctx);
        let local = |timer| match actors.settled_weapons.as_slice() {
            [weapon] if build.uses_local_strike_timer(ctx, timer) => Some(&weapon.lw),
            _ => None,
        };
        let ancestral = local(K::AncestralInterval).map_or(0., |lw| lw.ancestral_interval);
        self.ancestral_boost(pctx, actors, ancestral, out);

        let p = actors.mods.view(TargetSel::Player, self);
        let vampiric = local(K::VampiricBoostInterval).map_or(0., |lw| lw.vampiric_interval);
        let interval = p.base(K::VampiricBoostInterval, ctx).max(vampiric);
        super::put_positive(out, "vampiric_boost_interval_seconds", interval);
        let timed = self.boost_ready(V::SecondsSinceVampiricBoost, interval);
        if (timed || p.flag(F::VampiricBoost, ctx))
            && build.allows_boost(ctx, K::VampiricBoostInterval)
        {
            self.vampiric_boosted = true;
            out.insert("vampiric_boost_active".into(), 1.);
        }
    }

    fn ancestral_boost(
        &mut self,
        pctx: PipelineCtx<'_>,
        actors: &ActorInputs,
        local: f64,
        out: &mut BTreeMap<String, f64>,
    ) {
        use crate::{ConditionKey as C, ScenarioVar as V, TargetSel, resolve::has_ci};
        let (build, ctx) = (pctx.build, pctx.ctx);
        let p = actors.mods.view(TargetSel::Player, self);
        if ctx & (T::NORMAL_STRIKE | T::FINAL_STRIKE) != T::NONE {
            // A second finisher costs a second action. It is not a second hit per use.
            let repeat = p.flag(F::RepeatFinalStrike, ctx);
            out.insert("consecutive_final_strikes".into(), 1. + f64::from(repeat));
        }
        let support_interval = p.base(K::AncestralInterval, ctx);
        let support_timed = support_interval > 0. && p.base(K::AncestralUses, ctx) >= 1.;
        let interval = if support_timed {
            support_interval
        } else {
            local
        };
        super::put_positive(out, "ancestral_interval_seconds", interval);
        let parry = p.base(K::BoostsOnParry, ctx);
        let mut pending = false;
        if parry > 0. {
            let duration = p.base(K::ParryBoostDuration, ctx);
            out.insert("boosts_on_parry".into(), parry);
            out.insert(
                "parry_boost_cooldown_seconds".into(),
                p.base(K::ParryBoostCooldown, ctx),
            );
            out.insert("parry_boost_duration_seconds".into(), duration);
            pending = (ctx & (T::STRIKE | T::SLAM)) != T::NONE
                && self.within(V::SecondsSinceParryConsumed, duration);
        }
        let alternate = p.flag(F::AlternateSlam, ctx) && self.var(V::PriorSlams).floor() % 2. == 1.;
        let ready = self.boost_ready(V::SecondsSinceAncestralBoost, interval);
        if !(ready || alternate || pending || p.flag(F::AncestralReady, ctx))
            || !build.allows_boost(ctx, K::AncestralInterval)
        {
            return;
        }
        let effect = if p.flag(F::DoubleAncestral, ctx) {
            2.
        } else {
            1.
        };
        self.conditions.insert(C::AncestrallyBoosted);
        out.insert("ancestral_effect_mult".into(), effect * 100.);
        if ctx.contains(T::STRIKE) || has_ci(&build.active_skill_types, "SpecialAncestralBoost") {
            out.insert("ancestral_echoes".into(), 2. * effect);
        } else {
            self.ancestral_bonus = effect;
        }
    }
}

impl ModView<'_> {
    pub(super) fn jagged_ground_slow(self) -> f64 {
        // GameConstants.JaggedGroundMagnitude is -40%.
        40. * self.mult(K::JaggedGroundEffect, T::NONE)
            * self.mult(K::SlowPotency, T::NONE)
            * super::enemy_debuff_mult(&self.snap.conditions)
    }

    pub(crate) fn skill_limit(self, ctx: T, base: f64) -> f64 {
        (base + self.base(K::ExtraLimit, ctx)).max(0.)
    }

    pub(super) fn trigger_rate(
        self,
        build: &super::BuildSpec,
        ctx: T,
        scheduled: Option<f64>,
        row: &mut BTreeMap<String, f64>,
        gate: &mut crate::CoverageGate,
    ) -> (f64, super::TriggerStatus) {
        use super::TriggerStatus as Status;
        use crate::ScenarioVar as V;
        let input = |key| {
            self.snap
                .vars
                .get(&key)
                .copied()
                .filter(|v| v.is_finite() && *v >= 0.)
        };
        let rate = input(V::TriggerRate)
            .map(|v| (v, Status::Observed))
            .or_else(|| scheduled.map(|v| (v, Status::Scheduled)));
        let mut missing = || {
            gate.unsupported
                .log0("scenario", "trigger_rate", V::TriggerRate.missing());
            (0., Status::Missing)
        };
        if build.trigger_group.is_none() {
            return rate.unwrap_or_else(missing);
        }
        let Some((cost, max)) = build.trigger_energy else {
            return (0., Status::InvalidGroup);
        };
        let auto_inv =
            ctx.matches(T::INVOCATION | T::SPELL, T::NONE) && self.flag(F::AutoInvocation, ctx);
        let cost = if auto_inv { cost * 0.5 } else { cost };
        if auto_inv {
            row.insert("auto_invocation_interval_seconds".into(), 2.0);
        }
        let maximum = max * self.mult(K::InvocationCapacity, ctx);
        let half = self.base(K::HalfEnergyChance, ctx).clamp(0., 100.) / 100.;
        let refund = self.base(K::EnergyRefundChance, ctx).clamp(0., 100.) / 100.;
        row.insert("max_trigger_energy".into(), maximum);
        row.insert("trigger_energy_cost".into(), cost);
        row.insert(
            "expected_trigger_energy_spent".into(),
            cost * (1. - half / 2.) * (1. - refund / 2.),
        );
        // A host that cannot store enough energy for the spell can never trigger it.
        if maximum <= 0. || maximum + 1e-9 < cost {
            return (0., Status::InsufficientCapacity);
        }
        if let Some(rate) = rate {
            return rate;
        }
        // Automatic hosts discharge at most once per event and discard overflow.
        // Invocations instead spend energy on demand and can fire several times per use.
        if !ctx.matches(T::INVOCATION, T::NONE)
            && let (Some(events), Some(base)) = (
                input(V::TriggerEventsPerSecond),
                input(V::TriggerEnergyPerEvent),
            )
            && (refund == 0. || maximum == cost)
        {
            let gain = base * self.mult(K::MetaEnergyGen, ctx);
            row.insert("trigger_energy_gain".into(), gain);
            if gain <= 0. {
                return (0., Status::Energy);
            }
            let need = |fraction: f64| (maximum * fraction / gain).ceil().max(1.);
            return (
                events / ((1. - refund) * need(1.) + refund * need(0.5)),
                Status::Energy,
            );
        }
        missing()
    }

    /// Repeats and Aftershocks have independent hit counts and damage scales.
    pub(super) fn extra_hits(self, ctx: T, row: &mut BTreeMap<String, f64>) -> (f64, f64) {
        let (count, key) = if ctx.matches(T::SLAM, T::NONE) {
            let area = self.mult(K::AreaOfEffect, ctx | T::AFTERSHOCK);
            if area != self.mult(K::AreaOfEffect, ctx) {
                row.insert("aftershock_area_mult".into(), 100. * area);
            }
            (
                self.base(K::AftershockChance, ctx).max(0.) / 100.,
                K::AftershockDamage,
            )
        } else {
            (self.snap.barrage_repeats, K::BarrageRepeatDamage)
        };
        let damage = self.more(key, ctx).max(0.);
        if count > 0. {
            row.insert("expected_repeats".into(), count);
            row.insert("repeat_damage_mult".into(), 100. * damage);
        }
        (count, damage)
    }

    pub(crate) fn report_cascades(self, ctx: T, mut put: impl FnMut(&str, f64)) {
        let cascades = self.base(K::SpellCascadesPerSide, ctx);
        if cascades > 0. {
            put("cascades_per_side", cascades);
            let area = self.inc(K::CascadeSideArea, ctx);
            if area != 0. {
                put("cascade_side_area_pct", area);
            }
        }
    }

    pub(crate) fn report_rearms(self, ctx: T, linked: bool, mut put: impl FnMut(&str, f64)) {
        if linked || ctx.intersects(T::HAZARD | T::TRAP | T::GRENADE) {
            let mut chance = self.base(K::RearmChance, ctx).max(0.);
            // Grenades can explode twice. Trap and hazard chances roll over above 100%.
            if ctx.contains(T::GRENADE) {
                chance = chance.min(100.);
            }
            if linked || chance > 0. {
                put("rearm_chance_pct", chance);
                put("expected_rearms", chance / 100.);
            }
        }
    }

    pub(super) fn echoes(self, ctx: T, mut put: impl FnMut(&str, f64)) -> f64 {
        let chance = self.base(K::EchoChance, ctx).clamp(0., 100.);
        if chance > 0. {
            put("echo_chance_pct", chance);
        }
        if !ctx.matches(T::SPELL | T::CASCADABLE, T::NONE) {
            return 0.;
        }
        // A chance to echo does not establish an additional echo beyond a fixed count.
        let echoes = self.base(K::SpellEchoes, ctx).max(chance / 100.);
        if echoes > 0. {
            put("spell_echoes", echoes);
            put(
                "echo_area_mult",
                100. * self.mult(K::AreaOfEffect, ctx | T::ECHO),
            );
        }
        echoes
    }

    pub(super) fn spell_repeats(self, ctx: T, mut put: impl FnMut(&str, f64)) -> f64 {
        if !ctx.matches(
            T::SPELL | T::REPEATABLE,
            T::TRIGGERED | T::CHANNEL | T::INSTANT | T::PROXY,
        ) {
            return 0.;
        }
        let chance = self.base(K::SpellRepeatChance, ctx).clamp(0., 100.);
        if chance > 0. {
            put("spell_repeat_chance_pct", chance);
            put("expected_spell_repeats", chance / 100.);
        }
        chance / 100.
    }

    pub(super) fn mana_context(self, ctx: T) -> T {
        if ctx.matches(T::SPELL, T::NONE)
            || (ctx.matches(T::ATTACK, T::NONE) && self.flag(F::ArchmageAttacks, ctx))
        {
            ctx | T::ARCHMAGE
        } else {
            ctx
        }
    }

    pub(super) fn inhibited_life_cost(self, costs: &BTreeMap<String, f64>) -> Option<f64> {
        ["life_cost", "life_cost_per_second"]
            .into_iter()
            .filter_map(|key| costs.get(key).copied())
            .find(|&cost| cost > 0.)
            .filter(|_| self.flag(F::EternalLife, T::NONE))
    }

    pub(super) fn costs(
        self,
        ctx: T,
        native: &SkillCosts,
        support: f64,
        life_override: Option<f64>,
        source: &str,
        gate: &mut crate::CoverageGate,
    ) -> BTreeMap<String, f64> {
        let ctx = self.mana_context(ctx);
        let mut out = BTreeMap::new();
        gate.modeled_slots += native.bound;
        if native.free || support == 0. {
            return out;
        }
        // Keep ongoing amounts in integer units per minute until the final projection.
        let mut amounts = [[0.; 5]; 2];
        amounts[0][0] = f64::from(native.mana);
        for (i, resource) in [T::MANA, T::LIFE, T::ES].into_iter().enumerate() {
            amounts[0][i] += self.base(K::BaseCost, ctx | resource);
        }
        for (id, value) in &native.other {
            let rate = id.strip_suffix("PerMinute");
            let kind = rate.unwrap_or(id);
            let pct = kind.strip_suffix("Percent");
            let (idx, pool) = match pct.unwrap_or(kind) {
                "Mana" => (0, self.snap.max_mana),
                "Life" => (1, self.snap.max_life),
                "ES" => (2, self.snap.max_es),
                "Ward" if pct.is_none() => (3, 0.),
                "Rage" if pct.is_none() => (4, 0.),
                _ => {
                    gate.unsupported
                        .log(source, id, f64::from(*value), "unknown_cost_type");
                    continue;
                }
            };
            amounts[usize::from(rate.is_some())][idx] +=
                f64::from(*value) * if pct.is_some() { pool / 100. } else { 1. };
        }
        if native.rage_delay > 0. {
            out.insert("rage_cost_delay_seconds".into(), native.rage_delay);
        }
        let factor = (support * 10_000. + 1e-8).floor() / 10_000.;
        let to_life = if self.flag(F::BloodMagic, ctx) {
            1.
        } else {
            (self.base(K::ManaCostToLife, ctx) / 100.).clamp(0., 1.)
        };
        let to_es = f64::from(self.flag(F::SpellsCostEs, ctx));
        // The client describes both replacements, but gives no priority for their overlap.
        if to_es > 0. && to_life > 0. && amounts.iter().any(|a| a[0] * factor >= 1.) {
            gate.unsupported
                .log0(source, "mana_cost", "unverified_cost_conversion");
            return out;
        }
        let extra = self.base(K::ExtraCost, ctx | T::LIFE) / 100.;
        let match_mana = self.flag(F::MatchManaCostWithLife, ctx);
        for (i, mut bases) in amounts.into_iter().enumerate() {
            let upfront = i == 0;
            let override_life = life_override.filter(|_| upfront);
            if bases == [0.; 5] && override_life.is_none() {
                continue;
            }
            if match_mana {
                bases[1] += bases[0].max(0.);
            }
            // Conversion and gains read the same base. Neither can feed another gain.
            let [mana, life, es, ward, rage] = bases.map(|v| (v.max(0.) * factor + 1e-8).floor());
            let ward =
                ward + ((life + mana) * self.base(K::ExtraCost, ctx | T::WARD) / 100.).round();
            let life = life + (mana * to_life).round() + (mana * extra).round();
            let es = es + (mana * to_es).round();
            let mana = (mana * (1. - to_life - to_es) + 1e-8).floor();
            let speed = if upfront || native.speed == T::NONE {
                1.
            } else {
                self.action_speed(ctx | native.speed, native.speed == T::SPELL)
            };
            for (resource, name, amount) in [
                (T::MANA, "mana_cost", mana),
                (T::LIFE, "life_cost", life),
                (T::ES, "es_cost", es),
                (T::WARD, "ward_cost", ward),
                (T::RAGE, "rage_cost", rage),
            ] {
                let manual = override_life.filter(|_| resource == T::LIFE);
                let upfront_mana = upfront && resource == T::MANA;
                if amount <= 0. && manual.is_none() && !upfront_mana {
                    continue;
                }
                let mut value = manual
                    .unwrap_or_else(|| {
                        self.adjusted_cost(ctx | resource, amount, source, name, gate)
                    })
                    .max(0.);
                if resource == T::MANA && self.flag(F::EldritchBattery, ctx) {
                    value *= 2.;
                }
                if upfront_mana {
                    if value > 0.
                        && self
                            .entries(K::Flag(F::IgnoreInsufficientMana), ctx)
                            .next()
                            .is_some()
                    {
                        let needed = if self.flag(F::IgnoreInsufficientMana, ctx) {
                            0.
                        } else {
                            value
                        };
                        out.insert("mana_required_to_start".into(), needed);
                    }
                    let refund = self.base(K::ManaCostRefund, ctx);
                    if refund > 0. {
                        out.insert("mana_recovered_on_use".into(), value * refund / 100.);
                    }
                    let taken = self.base(K::SelfHitFromManaCost, ctx);
                    if taken > 0. {
                        out.insert(
                            "physical_damage_from_mana_cost".into(),
                            (value * taken / 100.).floor(),
                        );
                    }
                }
                if upfront {
                    out.insert(name.into(), value);
                } else {
                    out.insert(format!("{name}_per_second"), value * speed / 60.);
                }
            }
        }
        out
    }

    // Increases change whole units. Efficiency divides the remaining cost.
    fn adjusted_cost(
        self,
        tags: T,
        amount: f64,
        source: &str,
        name: &str,
        gate: &mut crate::CoverageGate,
    ) -> f64 {
        if amount <= 0. {
            return 0.;
        }
        let (flat, inc, more, ..) = self.agg(K::Cost, tags);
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
    }

    pub(super) fn settle_on_use_resource_loss(
        self,
        tags: T,
        mut put: impl FnMut(&'static str, f64),
    ) {
        if !tags.matches(T::NONE, T::TRIGGERED | T::PROXY) {
            return;
        }
        let eternal_life = self.flag(F::EternalLife, T::NONE);
        for (tag, key, blocked) in [
            (T::LIFE, "life_lost_on_use", eternal_life),
            (T::MANA, "mana_lost_on_use", false),
            (T::ES, "es_lost_on_use", false),
        ] {
            if blocked {
                continue;
            }
            let loss = self.base(K::OnUseResourceLoss, tags | tag).floor().max(0.);
            if loss > 0. {
                put(key, loss);
            }
        }
    }

    pub(super) fn report_curse_storm_ground(
        self,
        ctx: T,
        curse_duration_s: Option<f64>,
        creates_ground: bool,
        mut put: impl FnMut(&str, f64),
    ) {
        if ctx.matches(T::CURSE, T::NONE) {
            let pacify_pct = self.base(K::CursePacifyPct, ctx);
            if pacify_pct > 0. {
                put("pacify_final_pct", pacify_pct);
                let dur = curse_duration_s.unwrap_or_default() * (pacify_pct / 100.).clamp(0., 1.);
                put("pacify_seconds", dur);
            }
            let immunity = self.base(K::CursePacifyImmunity, ctx);
            if immunity > 0. {
                put(
                    "pacify_immunity_seconds",
                    if curse_duration_s.is_some() {
                        immunity
                    } else {
                        0.
                    },
                );
            }
            let transfer = self.base(K::HexTransferTargets, ctx);
            if transfer > 0. {
                put("hex_transfer_targets", transfer);
            }
        }
        let storm_speed = self.base(K::StormBaseSpeed, ctx);
        if storm_speed > 0. {
            put(
                "storm_travel_speed_mps",
                storm_speed * self.mult(K::StormSpeed, ctx),
            );
        }
        if self.flag(F::StormSpawnsAtCaster, ctx) {
            put("storm_spawns_at_caster", 1.);
        }
        if self.flag(F::StormTargetsLocation, ctx) {
            put("storm_targets_location", 1.);
        }
        if self.flag(F::NovaTargetsLocation, ctx) {
            put("nova_targets_location", 1.);
        }
        let corpse_radius = self.base(K::CorpseConsumeRadius, ctx);
        if corpse_radius > 0. {
            put("corpse_consume_radius_m", corpse_radius);
        }
        let corpse_limit = self.base(K::MaxCorpsesPerUse, ctx);
        if corpse_limit > 0. {
            put("corpse_consume_limit", corpse_limit);
        }
        if creates_ground {
            self.report_ground(ctx, put);
        }
    }

    pub(super) fn report_ground(self, ctx: T, mut put: impl FnMut(&str, f64)) {
        let ground_dur = self.mult(K::GroundDuration, ctx);
        let radius = self.base(K::GroundRadius, ctx | T::FREEZE);
        let seconds = self.base(K::GroundDuration, ctx | T::FREEZE);
        if radius > 0. && seconds > 0. {
            put(
                "chilled_ground_on_freeze_radius_m",
                super::area_radius(
                    radius,
                    self.mult(K::AreaOfEffect, ctx | T::AREA | T::GROUND),
                ),
            );
            put("chilled_ground_on_freeze_seconds", seconds * ground_dur);
        }
        if ground_dur != 1. {
            put("ground_duration_mult", 100. * ground_dur);
        }
        if self.flag(F::GroundCannotTrigger, ctx) {
            put("ground_cannot_trigger", 1.);
        }
        let growth = self.base(K::GroundRadiusGrowthPerSec, ctx);
        if growth > 0. {
            put("ground_radius_growth_per_s_pct", growth);
        }
        let cap = self.base(K::GroundRadiusGrowthMax, ctx);
        if cap > 0. {
            put("ground_radius_growth_max_pct", cap);
        }
    }

    /// Resolve each inflicter with its own links before comparing debuffs on the target.
    pub(super) fn exposures(
        self,
        ctx: T,
        mut values: [f64; 5],
        events: Option<T>,
        mut put: impl FnMut(&str, f64),
    ) -> [f64; 5] {
        use crate::{ConditionKey as C, DamageType as D};
        let mut granted = 0.0_f64;
        for (tag, clock, label) in EXPOSURE_TRIGGERS {
            if events.is_some_and(|sources| sources & tag == T::NONE) {
                continue;
            }
            let time = self.base(K::ExposureDuration, tag);
            if time > 0. {
                put(label, time);
                if self.snap.within(clock, time) {
                    granted = super::EXPOSURE;
                }
            }
        }
        let banner = self.base(K::BannerExposure, ctx);
        if banner > 0. {
            put("banner_exposure_pct", banner);
            if self.snap.has_cond(C::BannerPlanted) && self.snap.has_cond(C::EnemyInBanner) {
                granted = granted.max(banner);
            }
        }
        let rarity = super::enemy_debuff_mult(&self.snap.conditions);
        let global = self.global();
        for element in [D::Fire, D::Cold, D::Lightning] {
            let i = element.idx();
            let tags = ctx | T::damage_ctx(element);
            if granted > 0. {
                values[i] = values[i].min(-granted);
            }
            let scaled = |source: ModView<'_>, value: f64| {
                let (extra, inc, ..) = source.agg(K::ExposureEffect, tags);
                (value - extra) * (1. + inc / 100.).max(0.) * rarity
            };
            if values[i] < 0. {
                values[i] = scaled(self, values[i]);
            }
            if self.snap.global_exposure {
                values[i] = values[i].min(scaled(global, -super::EXPOSURE));
            }
            if self.snap.exposures[i] < 0. {
                values[i] = values[i].min(self.snap.exposures[i]);
            }
        }
        values
    }

    /// One eligible event for this skill only. No sustained hit or kill rate is assumed.
    pub(super) fn glory(self, ctx: T, mut put: impl FnMut(&str, f64)) {
        use crate::rules::Glory as G;
        let required = self.eval(K::Glory(G::Required), ctx, 0.).ceil();
        if required <= 0. {
            return;
        }
        let base = |event| self.base(K::Glory(event), ctx);
        let chance = |event| (base(event) / 100.).clamp(0., 1.);
        let capacity = if base(G::DoubleCapacity) > 0. { 2. } else { 1. };
        put("required_glory", required);
        put("maximum_glory", required * capacity);
        let spent = required * (1. - chance(G::Conserve)) * (1. - 0.4 * chance(G::Retain));
        if spent != required {
            put("expected_glory_spent", spent);
        }
        if base(G::Refund) > 0. {
            put("glory_on_expiry", required * base(G::Refund) / 100.);
        }
        let generation = self.mult(K::GloryGen, ctx);
        for (event, name) in [
            (G::Kill, "glory_per_kill"),
            (G::HitTaken, "glory_per_hit_taken"),
            (G::Boost, "glory_per_boosted_use"),
            (G::Second, "glory_per_second"),
            (G::TwoSeconds, "glory_every_two_seconds"),
        ] {
            let gain = base(event) * generation;
            if gain > 0. {
                put(name, gain);
            }
        }
        let power = generation * self.mult(K::Glory(G::Power), ctx);
        for &(name, event) in crate::rules_items::POWER_EVENTS {
            let pct = base(event) * power;
            if pct > 0. {
                put(&format!("glory_per_{name}_power_pct"), pct);
            }
        }
    }

    // Acceleration and movement lock govern the rest of the animation.
    pub(super) fn opening_speed(self, ctx: T, speed: f64, change: f64) -> f64 {
        let penalty = self.mult(K::MovementPenalty, ctx);
        speed * (1. + change.min(0.) * penalty / 100.).max(0.)
    }

    /// Stored uses permit a burst but do not accelerate the next recharge.
    pub(super) fn cooldown(self, ctx: T, base_ms: Option<f64>, stored: u16) -> Cooldown {
        let bypass = ctx.matches(T::WARCRY, T::NONE) && self.flag(F::FreeWarcry, ctx);
        let (delta_s, inc, more, ..) = self.agg(K::CooldownRecovery, ctx);
        let recovery = (1. + inc / 100.).max(0.) * more.max(0.);
        let seconds = base_ms
            .filter(|&ms| super::is_pos_finite(ms) && !bypass && recovery > 0.)
            .map(|ms| {
                // Flat cooldown modifiers (e.g. Temporalis) apply before recovery, with a 100ms final floor on reductions.
                let raw = (ms + delta_s * 1000.).max(0.) / 1000. / recovery;
                if delta_s < 0. {
                    raw.max((ms / 1000. / recovery).min(0.1))
                } else {
                    raw
                }
            });
        let uses = if bypass || stored == 0 {
            0.
        } else if ctx.matches(T::INSTANT, T::NONE) {
            f64::from(stored.max(1))
        } else {
            self.eval(K::CooldownUses, ctx, f64::from(stored.max(1)))
                .max(1.)
        };
        let chalice_ratio = self.base(
            K::NamedBuffDuration(crate::rules::NamedBuff::OverflowingChalice),
            ctx,
        );
        let overflowing_chalice_seconds = seconds
            .filter(|_| super::is_pos_finite(chalice_ratio))
            .map(|s| s * chalice_ratio * self.duration_mult(ctx))
            .filter(|&d| super::is_pos_finite(d));
        Cooldown {
            uses,
            recovery,
            seconds,
            life_per_second: self.snap.max_life * self.base(K::LifeOnCooldown, ctx) / 100.,
            overflowing_chalice_seconds,
        }
    }

    pub(super) fn has_active_overflowing_chalice(self, ctx: T, base_ms: Option<f64>) -> bool {
        self.cooldown(ctx, base_ms, 1)
            .overflowing_chalice_seconds
            .is_some()
    }
}

pub(super) const EXPOSURE_TRIGGERS: [(T, crate::ScenarioVar, &str); 4] = [
    (
        T::IGNITE,
        crate::ScenarioVar::SecondsSinceSupportedIgnite,
        "exposure_on_ignite_seconds",
    ),
    (
        T::SHOCK,
        crate::ScenarioVar::SecondsSinceSupportedShock,
        "exposure_on_shock_seconds",
    ),
    (
        T::FREEZE,
        crate::ScenarioVar::SecondsSinceSupportedFreeze,
        "exposure_on_freeze_seconds",
    ),
    (
        T::WARCRY,
        crate::ScenarioVar::SecondsSinceWarcryHit,
        "exposure_on_warcry_hit_seconds",
    ),
];
