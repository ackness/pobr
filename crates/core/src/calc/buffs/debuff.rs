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

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Debuff {
    Pulses([f64; 5]),
    Rod([f64; 2]),
}

const SOURCES: [(V, &str); 2] = [
    (V::FrostBombPulses, PULSE[0]),
    (V::SecondsSinceRodAttached, ROD[0]),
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
        V::FrostBombPulses => Some(Debuff::Pulses(PULSE.map(get))),
        V::SecondsSinceRodAttached => Some(Debuff::Rod(ROD.map(get))),
        _ => None,
    }
    .filter(|d| d.params().1.iter().all(|v| *v > 0.))
}

impl Debuff {
    // These describe delivery of the secondary skill, independent of the target window.
    pub(super) fn delivery_detail(self, stat: &str, value: f64) -> Option<&'static str> {
        match (self, stat) {
            (Self::Rod(_), "base_projectiles_cannot_chain") if value == 1. => Some("cannot_chain"),
            (Self::Rod(_), "cannot_pierce") if value == 1. => Some("cannot_pierce"),
            _ => None,
        }
    }

    pub(crate) fn params(&self) -> (&'static [&'static str], &[f64]) {
        match self {
            Self::Pulses(v) => (&PULSE, v),
            Self::Rod(v) => (&ROD, v),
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
        }
    }
}
