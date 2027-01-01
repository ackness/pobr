//! A target can carry one mark. Activating it grants a separate, timed player buff.
use super::{BTreeMap, BuffInput, K, ModStore, StatSnapshot, TargetSel};
use crate::{ConditionKey as C, DamageType as D, ScenarioVar as V};

pub(super) const GROUND: &str = "support_trigger_shocked_ground_on_mark_activate";
const DURATION: &str = "base_secondary_skill_effect_duration";
const LIMIT: &str = "number_of_marks_allowed_per_type";
use pobr_data_model::skills::{FREEZING_MARK, SNIPERS_MARK, VOLTAIC_MARK, WOLF_MARK as PER_ENEMY};
const CAP: &str = "skill_wolf_mark_damage_taken_+%_cap";
#[rustfmt::skip]
const MARKS: [(&str, &str, D, V); 2] = [
    (FREEZING_MARK, "freezing_mark_hit_damage_freeze_multiplier_+%_final", D::Cold, V::SecondsSinceFreezingMarkActivated),
    (VOLTAIC_MARK, "thaumaturgist_mark_hit_damage_electrocute_multiplier_+%", D::Lightning, V::SecondsSinceVoltaicMarkActivated),
];

#[derive(Default, Debug, Clone, Copy)]
pub(crate) struct Mark {
    pub leech: [f64; 2],
    pub armour_break: f64,
    pub taken: f64,
    pub crit_mult: f64,
    pub freeze: f64,
    pub electrocute: f64,
    retained: bool,
}

impl Mark {
    pub(super) fn bind(&mut self, id: &str, v: f64) -> bool {
        match id {
            "marks_avoid_consumption_when_first_activated" if v == 1. => self.retained = true,
            "marked_enemy_armour_break_taken_+%" => self.armour_break += v,
            "marked_enemies_leech_physical_attack_damage_taken_as_life_to_you_permyriad" => {
                self.leech[0] += v / 100.
            }
            "marked_enemies_leech_physical_attack_damage_taken_as_mana_to_you_permyriad" => {
                self.leech[1] += v / 100.
            }
            _ => return false,
        }
        true
    }
}

enum Effect {
    Elemental {
        clock: V,
        kind: D,
        gain: f64,
        ms: f64,
        buildup: f64,
    },
    Predator {
        per: f64,
        cap: f64,
    },
    Sniper {
        crit_mult: f64,
    },
}

pub(super) struct Activation {
    effect: Effect,
    ground: Option<(f64, f64)>,
}

impl Activation {
    pub(super) fn is_sniper(&self) -> bool {
        matches!(self.effect, Effect::Sniper { .. })
    }

    pub(super) fn has_shocked_ground(&self) -> bool {
        self.ground.is_some()
    }

    pub(super) fn relevant_var(&self) -> Option<V> {
        match self.effect {
            Effect::Elemental { clock, .. } => Some(clock),
            Effect::Predator { .. } => Some(V::MarkedTargetEnemies),
            Effect::Sniper { .. } => None,
        }
    }

    pub(super) fn take(
        stats: &mut BTreeMap<&str, f64>,
        local: &mut super::LocalBonuses,
        pack: &crate::GamePack,
        level: u16,
    ) -> Option<Self> {
        let ground = local.charged_mark.take().and_then(|id| {
            let child = pack.primary_skill_set(&id)?;
            let lv = pack.find_skill_level(&id, 0, level.min(child.socket_level_cap))?;
            let radius = lv.stat("active_skill_base_area_of_effect_radius")?;
            let ms = child.constant("base_skill_effect_duration");
            (child.constant("chance_to_trigger_shocked_ground_on_mark_activated_%") == 100.
                && ms > 0.)
                .then_some((radius, ms))
        });
        if stats.get(LIMIT) != Some(&1.) {
            return None;
        }
        let effect = if let Some([per, cap]) = super::take_stats(stats, [PER_ENEMY, CAP]) {
            for id in [
                "triggerable_in_any_set",
                "secondary_skill_triggered_by_primary_skill_of_gem",
            ] {
                stats.remove(id);
            }
            Effect::Predator { per, cap }
        } else if let Some(&crit_mult) = stats.get(SNIPERS_MARK).filter(|&&v| v > 0.) {
            stats.remove(SNIPERS_MARK);
            Effect::Sniper { crit_mult }
        } else {
            let (gain, buildup, kind, clock) =
                MARKS.into_iter().find(|&(id, ..)| stats.contains_key(id))?;
            if !stats.get(DURATION).is_some_and(|ms| *ms > 0.) {
                return None;
            }
            let [gain, buildup, ms] = super::take_stats(stats, [gain, buildup, DURATION])?;
            Effect::Elemental {
                clock,
                kind,
                gain,
                ms,
                buildup,
            }
        };
        stats.remove(LIMIT);
        if ground.is_some() {
            stats.remove(GROUND);
        }
        Some(Self { ground, effect })
    }
}

impl BuffInput {
    pub(super) fn mark(
        &self,
        active: bool,
        mods: &ModStore,
        snap: &mut StatSnapshot,
        row: &mut BTreeMap<String, f64>,
    ) {
        let Some(m) = &self.activation else { return };
        let p = mods
            .view(TargetSel::Player, snap)
            .for_skill(&self.local.mods);
        let time = p.duration_mult(self.tags) / 1000.;
        if let Some((radius, ms)) = m.ground {
            use crate::TagMask as T;
            let tags = T::AREA | T::SPELL | T::TRIGGERED | T::GROUND;
            row.insert(
                "shocked_ground_radius_m".into(),
                crate::calc::area_radius(radius, p.mult(K::AreaOfEffect, tags)),
            );
            row.insert(
                "shocked_ground_seconds".into(),
                ms * p.duration_mult(tags) / 1000.,
            );
        }
        let mut mark = self.local.mark;
        let scale = p.mult(K::MarkEffect, self.tags);
        row.insert("mark_activations".into(), 1. + f64::from(mark.retained));
        match m.effect {
            Effect::Predator { per, cap } => {
                if active && let Some(n) = snap.count(V::MarkedTargetEnemies) {
                    mark.taken = ((per * n).min(cap) * scale).trunc();
                }
                row.insert("mark_damage_taken_pct".into(), mark.taken);
            }
            Effect::Sniper { crit_mult } => {
                let scaled = (crit_mult * scale).trunc();
                mark.crit_mult = scaled;
                row.insert("mark_crit_mult_pct".into(), scaled);
            }
            Effect::Elemental {
                clock,
                kind,
                gain,
                ms,
                buildup,
            } => {
                let buildup = (buildup * scale).trunc();
                if kind == D::Cold {
                    mark.freeze = buildup;
                } else {
                    mark.electrocute = buildup;
                }
                let duration = ms * time;
                let mark_duration = self.duration.unwrap_or_default() * time;
                // Duration multipliers can put an exact decimal expiry a few ULPs late.
                let live = |age: f64, end: f64| age >= 0. && end - age > end * (4. * f64::EPSILON);
                let remaining = snap
                    .vars
                    .get(&clock)
                    .copied()
                    .filter(|&age| live(age, duration))
                    .filter(|&age| !active || mark.retained && live(age, mark_duration))
                    .map_or(0., |age| duration - age);
                let extra = if remaining > 0. { gain } else { 0. };
                row.insert("mark_buildup_pct".into(), buildup);
                row.insert("mark_buff_seconds".into(), duration);
                if snap.vars.contains_key(&clock) {
                    row.insert("mark_buff_remaining_seconds".into(), remaining);
                }
                row.insert("mark_extra_damage_pct".into(), extra);
                snap.gain_all_as[kind.idx()] += extra;
            }
        }
        if active {
            snap.mark = mark;
        }
    }
}

pub(in crate::calc) fn validate(
    buffs: &[BuffInput],
    sc: &crate::ScenarioInput,
    snap: &mut StatSnapshot,
    issues: &mut Vec<crate::UnsupportedEntry>,
) {
    use crate::resolve::UnsupLog;
    if let Some(id) = &sc.active_mark {
        if let Some(m) = buffs
            .iter()
            .find(|b| b.id == *id)
            .and_then(|b| b.activation.as_ref())
        {
            snap.conditions.insert(C::EnemyMarked);
            if matches!(m.effect, Effect::Predator { .. })
                && snap.count(V::MarkedTargetEnemies).is_none()
            {
                issues.log0("scenario", id, V::MarkedTargetEnemies.missing());
            }
        } else {
            issues.log0("scenario", id, "missing_mark_source");
        }
    }
    let activation = V::SecondsSinceMarkActivation;
    if sc
        .vars
        .get(&activation)
        .is_some_and(|t| !t.is_finite() || *t < 0.)
    {
        snap.vars.remove(&activation);
        issues.log0(
            "scenario",
            "seconds_since_mark_activation",
            "invalid_event_input",
        );
    }
    for (id, _, _, clock) in MARKS {
        let Some(&age) = sc.vars.get(&clock) else {
            continue;
        };
        if !age.is_finite() || age < 0. {
            issues.log0("scenario", id, "invalid_event_input");
        } else if !buffs.iter().any(|b| {
            b.activation.as_ref().is_some_and(
                |m| matches!(m.effect, Effect::Elemental { clock: c, .. } if c == clock),
            )
        }) {
            issues.log0("scenario", id, "missing_mark_source");
        } else {
            // A specific activation also starts generic rewards. Casting a Mark does not.
            let latest = snap.vars.entry(activation).or_insert(age);
            *latest = latest.min(age);
        }
    }
}
