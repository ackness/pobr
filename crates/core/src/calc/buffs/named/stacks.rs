//! Settle stack limits and durations against the current actor snapshot.
use super::{ADAPTATION_SLOTS, AdaptationState, C, F, GLADIATOR_STANCES, K, ModStore, T, TS, V};
use crate::calc::{StatSnapshot, area_radius, buffs::BuffInput, put_positive};

impl StatSnapshot {
    fn clamp_stacks(&mut self, var: V, cap: f64, key: &'static str) {
        let raw = self.var(var);
        let stacks = if raw.is_finite() {
            raw.floor().clamp(0., cap)
        } else {
            0.
        };
        self.vars.insert(var, stacks);
        self.skill_use
            .extend([(key.into(), stacks), (format!("max_{key}"), cap)]);
    }

    fn settle_defiler(&mut self, mods: &ModStore) {
        let p = mods.view(TS::Player, self);
        let interval = p.base(K::StackInterval(V::DefilerStacks), T::NONE);
        let loss = p.base(K::StackLoss(V::DefilerStacks), T::NONE);
        if interval > 0. || p.stack_gain(V::DefilerStacks) > 0. {
            // KeywordPopups gives Defiler a base maximum of 10.
            let cap = p.stack_limit(V::DefilerStacks, 10.);
            let effect = p.mult(K::BuffEffect, T::DEFILER).max(0.);
            self.defiler_effect = effect;
            self.clamp_stacks(V::DefilerStacks, cap, "defiler_stacks");
            if effect != 1. {
                self.skill_use
                    .insert("defiler_effect_mult".into(), 100. * effect);
            }
            if interval > 0. {
                self.skill_use
                    .insert("defiler_corpse_interval_seconds".into(), 3.);
            }
        } else {
            self.vars.remove(&V::DefilerStacks);
            self.defiler_effect = 0.;
        }
        put_positive(&mut self.skill_use, "defiler_lost_on_physical_hit", loss);
    }

    fn settle_gladiator_stances(&mut self, mods: &ModStore, buff_dur: f64) {
        let p = mods.view(TS::Player, self);
        // Read all three durations before removing the conditions that can modify them.
        let durations = GLADIATOR_STANCES
            .map(|(buff, cond, key, _)| (cond, key, p.base(K::NamedBuffDuration(buff), T::NONE)));
        let mut can_combine = false;
        for (cond, key, seconds) in durations {
            if seconds <= 0. {
                self.conditions.remove(&cond);
            } else if cond == C::GladiatorsProwess {
                can_combine = true;
            }
            if seconds > 0. {
                self.skill_use.insert(key.into(), seconds * buff_dur);
            }
        }
        if can_combine
            && self.has_cond(C::BloodthirstyGladiator)
            && self.has_cond(C::SkilledGladiator)
        {
            self.conditions.insert(C::GladiatorsProwess);
        }
        if self.has_cond(C::GladiatorsProwess) {
            self.conditions.remove(&C::BloodthirstyGladiator);
            self.conditions.remove(&C::SkilledGladiator);
        }
    }

    fn settle_adaptation(&mut self, mods: &ModStore) {
        let state = AdaptationState::read(mods, self);
        if !state.has_source {
            return;
        }
        self.skill_use
            .insert("max_adaptations".into(), state.max_stacks);
        self.skill_use
            .insert("adaptation_effect_mult".into(), 100. * state.effect_mult);
        if let Some(dur) = state.duration_s {
            self.skill_use
                .insert("adaptation_duration_seconds".into(), dur);
        }
        if !state.is_valid() {
            return;
        }
        for (&(_, _, key), count) in ADAPTATION_SLOTS.iter().zip(state.counts) {
            put_positive(&mut self.skill_use, key, count);
        }
        for (key, bonus) in [
            "adaptation_fire_damage_pct",
            "adaptation_cold_speed_pct",
            "adaptation_lightning_crit_pct",
        ]
        .into_iter()
        .zip(state.bonuses)
        {
            if bonus != 0. {
                self.skill_use.insert(key.into(), bonus);
            }
        }
    }

    pub(in crate::calc) fn settle_overflowing_chalice(
        &mut self,
        mods: &ModStore,
        buffs: &[BuffInput],
        skill_tags: T,
        main_cooldown_ms: Option<f64>,
    ) {
        let p = mods.view(TS::Player, self);
        if !p.has_active_overflowing_chalice(skill_tags, main_cooldown_ms)
            && !buffs.iter().any(|b| b.has_active_overflowing_chalice(p))
        {
            self.conditions.remove(&C::OverflowingChalice);
        }
    }

    pub(in crate::calc) fn settle_stacks(
        &mut self,
        mods: &ModStore,
        buffs: &[BuffInput],
        has_puppet_consumer: bool,
    ) {
        if !buffs.iter().any(|b| b.blood_harvest.is_some()) {
            self.conditions.remove(&C::BloodHarvest);
        }
        let duration = buffs
            .iter()
            .filter_map(|b| b.attrition.map(|[_, seconds, _]| seconds.max(0.)))
            .reduce(f64::max);
        if duration.is_some() || self.vars.contains_key(&V::AttritionSeconds) {
            let raw = self.var(V::AttritionSeconds);
            let seconds = if raw.is_finite() {
                let seconds = raw.floor();
                duration.map_or_else(|| seconds.max(0.), |cap| seconds.clamp(0., cap))
            } else {
                0.
            };
            self.vars.insert(V::AttritionSeconds, seconds);
        }

        self.settle_rage(mods);
        self.settle_defensive_stacks(mods);
        let buff_dur = mods.view(TS::Player, self).mult(K::BuffDuration, T::NONE);
        self.settle_gladiator_stances(mods, buff_dur);
        self.settle_valour(mods);
        self.settle_dance_and_fear(mods, buff_dur);
        if has_puppet_consumer {
            self.settle_puppet_master(mods, buff_dur);
        }
        if mods.view(TS::Player, self).flag(F::SandsOfTime, T::NONE) {
            let (speed, area) = crate::plugins::sands_of_time(self.var(V::SecondsSinceSandsOfTime));
            self.skill_use.extend([
                ("sands_of_time_skill_speed_pct".into(), speed),
                ("sands_of_time_area_of_effect_pct".into(), area),
            ]);
        }
        self.settle_defiler(mods);
        self.settle_adaptation(mods);
    }

    fn settle_rage(&mut self, mods: &ModStore) {
        self.max_rage = mods
            .view(TS::Player, self)
            .eval(K::MaxRage, T::NONE, self.constants.base_maximum_rage)
            .floor()
            .max(0.);
        if self.has_cond(C::AtMaxRage) {
            self.vars.entry(V::Rage).or_insert(self.max_rage);
        }
        let rage = self.var(V::Rage).floor().clamp(0., self.max_rage);
        let reached = self.max_rage > 0. && rage == self.max_rage;
        if self.vars.contains_key(&V::Rage) {
            let lose = mods
                .view(TS::Player, self)
                .flag(F::LoseRageAtMaximum, T::NONE);
            let lost = if reached && lose { rage } else { 0. };
            if lose {
                self.skill_use.insert("rage_lost_at_max".into(), lost);
            }
            self.vars.insert(V::Rage, rage - lost);
            self.set_condition(C::AtMaxRage, reached && !lose);
        }
    }

    fn settle_defensive_stacks(&mut self, mods: &ModStore) {
        let p = mods.view(TS::Player, self);
        let jade_cap = p.base(K::StackLimit(V::JadeStacks), T::NONE);
        if jade_cap > 0. {
            let jade_interval = p.base(K::StackInterval(V::JadeStacks), T::NONE);
            self.clamp_stacks(V::JadeStacks, jade_cap, "jade_stacks");
            self.skill_use
                .insert("jade_buildup_seconds".into(), jade_interval);
        }

        let p = mods.view(TS::Player, self);
        let cap = p.base(K::StackLimit(V::MountainTeachings), T::NONE);
        if cap > 0. {
            let duration = p.eval(K::BuffDuration, T::TEACHINGS, 0.);
            let age = V::SecondsSinceMountainTeaching;
            let active = self
                .vars
                .get(&V::MountainTeachings)
                .copied()
                .unwrap_or_else(|| f64::from(self.has_cond(C::HasStoneSkin)));
            let stacks = if self.vars.contains_key(&age) && !self.within(age, duration) {
                0.
            } else {
                active.floor().clamp(0., cap)
            };
            let gain = (p.base(K::OnImmobiliseChance, T::TEACHINGS) / 100.).clamp(0., cap - stacks);
            self.set_condition(C::HasStoneSkin, stacks > 0.);
            self.skill_use.extend([
                ("mountain_teachings".into(), stacks),
                ("teachings_per_power".into(), gain),
                ("teaching_expiry_seconds".into(), duration),
                ("max_teachings".into(), cap),
            ]);
        }
    }

    fn settle_valour(&mut self, mods: &ModStore) {
        let p = mods.view(TS::Player, self);
        let valour_gain = p.stack_gain(V::ValourStacks);
        let valour_presence = p.base(K::StackInterval(V::ValourStacks), T::NONE);
        if valour_gain > 0. || valour_presence > 0. {
            let valour_cap = p.stack_limit(V::ValourStacks, 40.);
            let presence_dm = area_radius(40., p.presence_area()) * 10.;
            self.clamp_stacks(V::ValourStacks, valour_cap, "valour_stacks");
            put_positive(&mut self.skill_use, "valour_per_10_glory", valour_gain);
            if valour_presence > 0.
                && self.has_cond(C::EnemyRareOrUnique)
                && self.enemy_distance.is_none_or(|d| d <= presence_dm)
            {
                self.skill_use.insert(
                    "valour_per_second_in_presence".into(),
                    valour_presence / 2.0,
                );
            }
        }
    }

    fn settle_dance_and_fear(&mut self, mods: &ModStore, buff_dur: f64) {
        let p = mods.view(TS::Player, self);
        let dance_gain = p.stack_gain(V::DaressosDanceStacks);
        let dance_loss = p.base(K::StackLoss(V::DaressosDanceStacks), T::NONE);
        if dance_gain > 0. {
            // `BD[3350] daressos_dance` fixed stack limit is 10.
            self.clamp_stacks(V::DaressosDanceStacks, 10., "daressos_dance_stacks");
            self.skill_use
                .insert("daressos_dance_per_frenzy_consumed".into(), dance_gain);
        }
        put_positive(
            &mut self.skill_use,
            "daressos_dance_lost_on_hit_taken",
            dance_loss,
        );

        let p = mods.view(TS::Player, self);
        if p.stack_gain(V::FearIncarnateStacks) > 0. {
            // `BD[3091] fear_incarnate_buff` (`T[627]`, dur=10s) fixed stack limit is 20.
            self.clamp_stacks(V::FearIncarnateStacks, 20., "fear_incarnate_stacks");
            self.skill_use
                .insert("fear_incarnate_duration_seconds".into(), 10. * buff_dur);
        }
    }

    fn settle_puppet_master(&mut self, mods: &ModStore, buff_dur: f64) {
        let p = mods.view(TS::Player, self);
        let pm_chance = p.stack_gain(V::PuppetMasterStacks);
        if pm_chance > 0. {
            // BD[1261] gives Puppet Master a base cap of 5 and 8s per stack.
            let pm_cap = p.stack_limit(V::PuppetMasterStacks, 5.);
            let pm_effect = p.mult(K::PuppetMasterEffect, T::NONE).max(0.);
            let pm_dur = p.mult(K::PuppetMasterDuration, T::NONE).max(0.);
            self.puppet_master_effect = pm_effect;
            self.clamp_stacks(V::PuppetMasterStacks, pm_cap, "puppet_master_stacks");
            if pm_effect != 1. {
                self.skill_use
                    .insert("puppet_master_effect_mult".into(), 100. * pm_effect);
            }
            self.skill_use
                .insert("puppet_master_on_command_pct".into(), pm_chance);
            self.skill_use.insert(
                "puppet_master_duration_seconds".into(),
                8. * pm_dur * buff_dur,
            );
        }
    }
}
