//! Charge events are forecasts. Only the selected starting counts affect the current hit.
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
        let lv = pack.skill_level_slice(&set.effect_id, 0).first();
        set.has_stat(lv, |id| {
            id == "skill_combat_frenzy_x_ms_cooldown" || id == pobr_data_model::skills::SNIPERS_MARK
        })
        .then_some(T::FRENZY)
    }
}

pub(super) fn double_effect_kinds(
    build: &super::BuildSpec,
    resolved: &ResolvedBuild,
    buffs: &[super::buffs::BuffInput],
    is_src: bool,
) -> T {
    // Flame Breath is empowered once, independently of the number of charges.
    let mut kinds = resolved
        .action
        .filter(|a| !matches!(a, super::Action::FlameBreath(_)))
        .map_or(T::NONE, super::Action::charges);
    if crate::resolve::has_ci(&build.active_skill_types, "SkillConsumesFrenzyChargesOnUse")
        && resolved.has_main_frenzy_var_effect()
    {
        kinds |= T::FRENZY;
    }
    if !is_src {
        for b in buffs {
            kinds |= b.charge_kind;
        }
    }
    kinds
}

impl StatSnapshot {
    /// Resolve after routing so the selected counts and the displayed limits
    /// use the same player modifiers, including in sessions without a pack.
    pub(super) fn select_max_charges(&mut self, mods: &ModStore, selected: [bool; 3]) {
        for ((var, (kind, _)), enabled) in V::CHARGES.into_iter().zip(KINDS).zip(selected) {
            if enabled {
                let limit = mods.view(TargetSel::Player, self).max_charges(kind);
                self.vars.insert(var, limit);
            }
        }
    }

    // Record this use only after secondary skills settle. Retained charges still count.
    pub(super) fn consume_charges(
        &mut self,
        mods: &ModStore,
        ctx: T,
        types: &[String],
        resolved: &ResolvedBuild,
        skill_use: &mut BTreeMap<String, f64>,
    ) {
        let p = mods.view(TargetSel::Player, self);
        if p.flag(F::CannotConsumeCharges, T::NONE) {
            return;
        }
        let (count, double, left) = p.charge_use(T::FRENZY);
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
            if resolved.action.map_or(T::NONE, super::Action::charges) == T::NONE {
                self.frenzy_double = double;
                if left > 0. || double > 0. {
                    skill_use.insert("expected_charges_left".into(), left);
                }
            }
        }
        if self.var(V::PowerCharges) >= 1. {
            if let Some(super::Action::FlameBreath([gain, rage])) = resolved.action
                && !self.inhibited
                && crate::resolve::has_ci(types, "SkillConsumesPowerChargesOnUse")
                && ctx.contains(T::CHANNEL | T::ATTACK)
            {
                let (count, _, retained) = mods.view(TargetSel::Player, self).charge_use(T::POWER);
                if count < 1. {
                    return;
                }
                self.flame_breath_gain_pct = gain;
                self.conditions.insert(C::EmpoweredAttack);
                self.vars.insert(V::SecondsSincePowerChargeConsumed, 0.);
                self.conditions.insert(C::ConsumedPowerChargeRecently);
                skill_use.insert(
                    "expected_charges_left".into(),
                    count - 1. + retained / count,
                );
                skill_use.insert("empowered_gain_pct".into(), gain);
                if let Some(cost) = skill_use.get_mut("rage_cost_per_second") {
                    *cost *= 1. + rage / 100.;
                }
            }
            if matches!(resolved.action, Some(super::Action::Power(_))) {
                self.vars.insert(V::SecondsSincePowerChargeConsumed, 0.);
                self.conditions.insert(C::ConsumedPowerChargeRecently);
            }
            let p = mods.view(TargetSel::Player, self);
            if crate::resolve::has_ci(types, "SkillConsumesPowerChargesOnUse")
                && ctx.matches(T::ATTACK | T::QUARTERSTAFF, T::SHAPESHIFT)
                && p.base(K::ExtraChargesConsumed, ctx | T::POWER) > 0.
            {
                let (eff, ..) = p.charge_use_for(ctx, T::POWER);
                if eff > 0. {
                    skill_use.insert("effective_power_charges_consumed".into(), eff);
                }
            }
        }
    }
}

impl ModView<'_> {
    pub(crate) fn max_charges(self, kind: T) -> f64 {
        self.eval(K::MaxCharges, kind, 3.).max(0.)
    }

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

    /// Full armour break can come from the hit, a skill event or a settled ailment.
    pub(super) fn armour_break_charges(self, ctx: T, skill_use: &mut BTreeMap<String, f64>) {
        let break_power =
            self.base(K::Charge(Q::EndurancePerPowerOnFullArmourBreak), T::NONE) / 100.;
        let has_armour_break = || {
            [
                "armour_break_on_hit",
                "main_hand_armour_break_on_hit",
                "off_hand_armour_break_on_hit",
                "armour_break_on_heavy_stun_pct",
                "sand_disk_armour_break",
                "poison_armour_break_per_second",
            ]
            .iter()
            .any(|k| skill_use.get(*k).is_some_and(|&v| v > 0.))
        };
        if break_power > 0. && !self.flag(F::CannotBreakArmour, ctx) && has_armour_break() {
            self.grant_charges(
                T::ENDURANCE,
                break_power,
                "per_power_on_full_armour_break",
                |k, v| *skill_use.entry(k.into()).or_default() += v,
            );
        }
    }

    pub(super) fn charge_events(self, ctx: T, can_hit: bool, row: &mut BTreeMap<String, f64>) {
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
        let cooldown = self.base(K::Charge(Q::RandomOnMaxRage), T::NONE);
        if cooldown > 0. {
            let (prefix, grant) = self.recipient(1.);
            add("rage_charge_cooldown_seconds", cooldown);
            add(&format!("{prefix}random_charges_per_max_rage"), grant);
        }
        // Surpassing rolls grant an expected count per Power, without a 100% cap.
        let per_power = self.base(K::Charge(Q::EndurancePerPowerOnHeavyStun), T::NONE) / 100.;
        if per_power > 0. && can_hit && self.buildup(ctx, T::STUN) > 0. {
            self.grant_charges(T::ENDURANCE, per_power, "per_power_on_heavy_stun", &mut add);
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
