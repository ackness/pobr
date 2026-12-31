//! A skill can change the target of later hits without being the selected attack.
use super::{BuffInput, ModStore, StatSnapshot, TagMask as T, TargetSel};
use crate::{
    BuildSpec, ConditionKey as C, CoverageGate, ScenarioVar as V, SkillStatSetRecord,
    resolve::UnsupLog,
};

const PULSE: [&str; 5] = [
    pobr_data_model::skills::FROST_BOMB,
    "active_skill_all_elemental_exposure_compounding_magnitude",
    "active_skill_all_elemental_exposure_compounding_magnitude_cap",
    "frost_bomb_exposure_does_not_apply_to_enemies_of_level_higher_than_X",
    "base_secondary_skill_effect_duration",
];
const ROD: [&str; 2] = [pobr_data_model::skills::ROD, "base_skill_effect_duration"];
const DRENCHED: [&str; 5] = [
    pobr_data_model::skills::DRENCHED,
    "thunderstorm_wet_debuff_shock_chance_on_+%_final",
    "thunderstorm_wet_debuff_cannot_apply_to_targets_above_level",
    "base_secondary_skill_effect_duration",
    "active_skill_drenched_magnitude_+%_final",
];

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Debuff {
    Pulses([f64; 5]),
    Rod([f64; 2]),
    Drenched([f64; 5]),
}

const SOURCES: [(V, &str); 3] = [
    (V::FrostBombPulses, PULSE[0]),
    (V::SecondsSinceRodAttached, ROD[0]),
    (V::SecondsSinceDrenched, DRENCHED[0]),
];

pub(crate) fn debuff_input(set: &SkillStatSetRecord) -> Option<V> {
    let key = set.target_effect()?;
    SOURCES
        .into_iter()
        .find(|&(_, id)| id == key)
        .map(|(var, _)| var)
}

pub(crate) fn debuff(set: &SkillStatSetRecord, get: impl Fn(&str) -> f64) -> Option<Debuff> {
    match debuff_input(set)? {
        V::FrostBombPulses => {
            let v = PULSE.map(get);
            v.iter().all(|x| *x > 0.).then_some(Debuff::Pulses(v))
        }
        V::SecondsSinceRodAttached => {
            let v = ROD.map(get);
            v.iter().all(|x| *x > 0.).then_some(Debuff::Rod(v))
        }
        V::SecondsSinceDrenched => {
            let v = DRENCHED.map(get);
            // Level cap is 0 at gem level 18+ (no level limit); quality bonus is 0 at 0% quality.
            (v[0] > 0. && v[1] > 0. && v[2] >= 0. && v[3] > 0. && v[4] >= 0.)
                .then_some(Debuff::Drenched(v))
        }
        _ => None,
    }
}

impl Debuff {
    // These describe delivery of the secondary skill, independent of the target window.
    pub(super) fn delivery_detail(self, stat: &str, value: f64) -> Option<(&'static str, f64)> {
        match (self, stat) {
            (Self::Rod(_), "base_projectiles_cannot_chain") if value == 1. => {
                Some(("cannot_chain", value))
            }
            (Self::Rod(_), "cannot_pierce") if value == 1. => Some(("cannot_pierce", value)),
            (Self::Drenched(_), "lightning_storm_hit_frequency_ms") if value > 0. => {
                Some(("storm_hit_frequency_seconds", value / 1000.))
            }
            (Self::Drenched(_), "lightning_storm_hit_frequency_variance_ms") if value > 0. => {
                Some(("storm_hit_frequency_variance_seconds", value / 1000.))
            }
            (Self::Drenched(_), "lightning_storm_hit_prevention_duration_ms") if value > 0. => {
                Some(("storm_hit_prevention_duration_seconds", value / 1000.))
            }
            (Self::Drenched(_), "active_skill_base_secondary_area_of_effect_radius")
                if value > 0. =>
            {
                Some(("secondary_area_radius_m", value / 10.))
            }
            _ => None,
        }
    }

    pub(crate) fn owns_stat(self, stat: &str) -> bool {
        self.params().0.contains(&stat)
            || matches!(self, Self::Drenched(_)) && stat == "base_inflicts_drenched"
    }

    pub(crate) fn input_var(self) -> V {
        match self {
            Self::Pulses(_) => V::FrostBombPulses,
            Self::Rod(_) => V::SecondsSinceRodAttached,
            Self::Drenched(_) => V::SecondsSinceDrenched,
        }
    }

    pub(crate) fn params(&self) -> (&'static [&'static str], &[f64]) {
        match self {
            Self::Pulses(v) => (&PULSE, v),
            Self::Rod(v) => (&ROD, v),
            Self::Drenched(v) => (&DRENCHED, v),
        }
    }
}

pub(in crate::calc) fn apply(
    build: &BuildSpec,
    buffs: &[BuffInput],
    mods: &ModStore,
    snap: &mut StatSnapshot,
    ctx: T,
    gate: &mut CoverageGate,
) {
    let main = build.skill_debuff.map(|d| (d, ctx, None));
    let others = buffs
        .iter()
        .filter_map(|b| Some((b.debuff?, b.tags, Some(&b.local.mods))));
    for (var, stat) in SOURCES {
        let Some(&value) = snap.vars.get(&var) else {
            continue;
        };
        if !value.is_finite() || value < 0. {
            gate.unsupported
                .log0("scenario", stat, "invalid_event_input");
            continue;
        }
        let source = main
            .into_iter()
            .chain(others.clone())
            .find(|(d, ..)| d.params().0[0] == stat);
        let Some((effect, tags, local)) = source else {
            gate.unsupported
                .log0("scenario", stat, "missing_debuff_source");
            continue;
        };
        let view = mods.view(TargetSel::Player, snap);
        let p = local.map_or(view, |m| view.for_skill(m));
        let duration = p.duration_mult(tags) / 1000.;
        match effect {
            Debuff::Pulses([base, step, cap, limit, ms]) => {
                let Some(level) = build.scenario.enemy_level else {
                    gate.unsupported.log0(
                        "scenario",
                        PULSE[3],
                        "missing_scenario_input:enemy_level",
                    );
                    continue;
                };
                let Some(n) = snap.count(var) else {
                    gate.unsupported
                        .log0("scenario", PULSE[1], "invalid_effect_cycle");
                    continue;
                };
                if f64::from(level) > limit {
                    gate.unsupported
                        .log("scenario", PULSE[3], limit, "enemy_above_level_limit");
                    continue;
                }
                let amount = (base + n * step).min(cap);
                snap.exposures = p.exposures(
                    tags,
                    [0., -amount, -amount, -amount, 0.],
                    Some(T::NONE),
                    |_, _| {},
                );
                snap.skill_use
                    .insert("pulse_exposure_seconds".into(), ms * duration);
                snap.skill_use.insert("pulse_exposure_pct".into(), amount);
            }
            Debuff::Rod([gain, ms]) => {
                let attached =
                    snap.within(var, ms * duration) && !snap.has_cond(C::EnemyElectrocuted);
                snap.rod = if attached { gain } else { 0. };
                snap.skill_use
                    .insert("rod_duration_seconds".into(), ms * duration);
                snap.skill_use
                    .insert("rod_extra_damage_pct".into(), snap.rod);
            }
            Debuff::Drenched([freeze, shock, limit, ms, quality_more]) => {
                if limit > 0. {
                    let Some(level) = build.scenario.enemy_level else {
                        gate.unsupported.log0(
                            "scenario",
                            DRENCHED[2],
                            "missing_scenario_input:enemy_level",
                        );
                        continue;
                    };
                    if f64::from(level) > limit {
                        gate.unsupported.log(
                            "scenario",
                            DRENCHED[2],
                            limit,
                            "enemy_above_level_limit",
                        );
                        continue;
                    }
                }
                let seconds = ms * duration;
                let active = snap.within(var, seconds);
                let mag = (1. + quality_more / 100.).max(0.);
                let freeze_more = if active { freeze * mag } else { 0. };
                let shock_more = if active { shock * mag } else { 0. };
                snap.drenched_freeze = freeze_more;
                snap.drenched_shock = shock_more;
                snap.skill_use
                    .insert("drenched_duration_seconds".into(), seconds);
                snap.skill_use
                    .insert("drenched_freeze_more_pct".into(), freeze_more);
                snap.skill_use
                    .insert("drenched_shock_more_pct".into(), shock_more);
            }
        }
    }
}
