//! Charge events are forecasts. Only observed charges affect the current hit.
use super::{ModStore, ModView, ResolvedBuild, StatSnapshot, eval_tags};
use crate::rules::{Charge as Q, ConditionKey as C, FlagId as F, ModKey as K, TagMask as T};
use crate::{GamePack, ScenarioVar as V, SkillStatSetRecord, TargetSel};
use std::collections::BTreeMap;

const KINDS: [(T, &str); 3] = [
    (T::POWER, "power"),
    (T::FRENZY, "frenzy"),
    (T::ENDURANCE, "endurance"),
];

pub(super) fn grant_kind(set: &SkillStatSetRecord, pack: &GamePack) -> Option<T> {
    if !crate::resolve::has_ci(&set.skill_types, "GeneratesCharges") {
        return None;
    }
    if set
        .implicit_stats
        .iter()
        .any(|id| id == "igneous_shield_gain_endurance_charge_on_block")
    {
        Some(T::ENDURANCE)
    } else {
        set.has_stat(pack.skill_level_slice(&set.effect_id, 0).first(), |id| {
            id == "skill_combat_frenzy_x_ms_cooldown"
        })
        .then_some(T::FRENZY)
    }
}

impl StatSnapshot {
    // The cooldown gates the charge only. A separate modifier can still remove all Rage.
    pub(super) fn max_rage_charge(&mut self, mods: &ModStore, reached: bool) {
        let p = mods.view(TargetSel::Player, self);
        let cooldown = p.base(K::Charge(Q::RandomOnMaxRage), T::NONE);
        if cooldown <= 0. {
            return;
        }
        let (prefix, grant) = p.recipient(1.);
        self.skill_use
            .insert("rage_charge_cooldown_seconds".into(), cooldown);
        self.skill_use
            .insert(format!("{prefix}random_charges_per_max_rage"), grant);
        if let Some(&age) = self.vars.get(&V::SecondsSinceMaxRageCharge)
            && age >= 0.
        {
            let left = (cooldown - age).max(0.);
            self.skill_use
                .insert("rage_charge_seconds_left".into(), left);
            if self.vars.contains_key(&V::Rage) {
                self.skill_use.insert(
                    format!("{prefix}random_charges_from_rage"),
                    if reached && left == 0. { grant } else { 0. },
                );
            }
        }
    }

    // Record this use only after secondary skills settle. Retained charges still count.
    pub(super) fn consume_charges(
        &mut self,
        mods: &ModStore,
        types: &[String],
        resolved: &ResolvedBuild,
    ) {
        if mods
            .view(TargetSel::Player, self)
            .flag(F::CannotConsumeCharges, T::NONE)
        {
            return;
        }
        let count = self.var(V::FrenzyCharges).floor();
        if count >= 1.
            && crate::resolve::has_ci(types, "SkillConsumesFrenzyChargesOnUse")
            && resolved
                .active_skill_stats
                .get("active_skill_requires_X_frenzy_charges")
                .is_none_or(|(min, _)| count >= *min)
        {
            self.vars.insert(V::FrenzyChargesOnUse, count);
            self.vars.insert(V::SecondsSinceFrenzyChargeConsumed, 0.);
            self.conditions.insert(C::ConsumedFrenzyChargeRecently);
        }
        if self.var(V::PowerCharges) >= 1.
            && matches!(resolved.action, Some(super::Action::Power(_)))
        {
            self.vars.insert(V::SecondsSincePowerChargeConsumed, 0.);
            self.conditions.insert(C::ConsumedPowerChargeRecently);
        }
    }
}

impl ModView<'_> {
    // Resonance replaces the granted charge once. The original type owns extra rolls.
    fn granted_name(self, tag: T) -> &'static str {
        let result = if self.flag(F::ChargeCycle, T::NONE) {
            match tag {
                T::POWER => T::ENDURANCE,
                T::FRENZY => T::POWER,
                T::ENDURANCE => T::FRENZY,
                _ => unreachable!(),
            }
        } else {
            tag
        };
        KINDS.iter().find(|x| x.0 == result).unwrap().1
    }

    fn recipient(self, base: f64) -> (&'static str, f64) {
        if self.flag(F::Conduit, T::NONE) {
            (
                "ally_",
                if self.snap.has_cond(C::HasAllyInPresence) {
                    base
                } else {
                    0.
                },
            )
        } else {
            ("", base)
        }
    }

    pub(super) fn charge_drain(self) -> f64 {
        KINDS
            .into_iter()
            .map(|(tag, _)| {
                let (n, _, left) = self.charge_use(tag);
                if n > 0. { 1. - left / n } else { 0. }
            })
            .sum()
    }

    /// Keep a random extra charge separate from the grant of a known type.
    pub(crate) fn grant_charges(
        self,
        tag: T,
        base: f64,
        event: &str,
        mut put: impl FnMut(&str, f64),
    ) {
        let (prefix, n) = self.recipient(base);
        let name = self.granted_name(tag);
        let extra = self.base(K::Charge(Q::Extra), tag).clamp(0., 100.) / 100.;
        let random = self.base(K::Charge(Q::ExtraRandom), tag).clamp(0., 100.) / 100.;
        put(&format!("{prefix}{name}_charges_{event}"), n * (1. + extra));
        if random > 0. {
            put(&format!("{prefix}random_charges_{event}"), n * random);
        }
    }

    pub(super) fn charge_events(self, row: &mut BTreeMap<String, f64>) {
        let ally = self.snap.has_cond(C::HasAllyInPresence);
        let conduit = self.flag(F::Conduit, T::NONE);
        if conduit {
            row.insert("conduit_to_allies_pct".into(), 100.);
        }
        let mut add = |k: &str, v: f64| *row.entry(k.into()).or_default() += v;
        for (tag, name) in KINDS {
            let secs = self.mult(K::Charge(Q::Duration), tag);
            if secs != 1. {
                add(&format!("{name}_charge_seconds"), 15. * secs);
            }
            let pct = self.base(K::Charge(Q::AllyOnHit), tag).clamp(0., 100.);
            if pct > 0. {
                add(
                    &format!("ally_{name}_on_hit_pct"),
                    if ally { pct } else { 0. },
                );
            }
            let extra = self.base(K::Charge(Q::Extra), tag).clamp(0., 100.);
            if extra > 0. {
                add(&format!("extra_{name}_charge_pct"), extra);
            }
            let rate: f64 = self
                .entries(K::Charge(Q::Interval), tag)
                .filter_map(|e| eval_tags(e.val, &e.tags, self.snap))
                .filter(|&seconds| seconds > 0.)
                .map(|seconds| 60. / seconds)
                .sum();
            if rate > 0. {
                self.grant_charges(tag, rate, "per_minute", &mut add);
            }
        }
        let power = self.granted_name(T::POWER);
        for (kind, charge, event) in [
            (Q::PowerOnCrit, power, "crit"),
            (Q::PowerOnStun, power, "stun"),
            (Q::PowerOnBlock, power, "block"),
            (Q::RandomOnKill, "random_charge", "kill"),
        ] {
            let pct = self.base(K::Charge(kind), T::NONE).clamp(0., 100.);
            if pct > 0. {
                let (prefix, chance) = self.recipient(pct);
                add(&format!("{prefix}{charge}_on_{event}_pct"), chance);
            }
        }
        let random = self.base(K::Charge(Q::ExtraRandom), T::NONE);
        if random > 0. {
            add("extra_random_charge_pct", random.min(100.));
        }
        if self.base(K::Charge(Q::PowerOnInfusion), T::NONE) > 0. {
            self.grant_charges(T::POWER, 1., "per_infusion", &mut add);
        }
    }
}
