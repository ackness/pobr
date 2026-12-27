//! A target can carry one mark. Activating it grants a separate, timed player buff.
use super::{BTreeMap, BuffInput, K, ModStore, StatSnapshot, TargetSel};
use crate::{ConditionKey as C, DamageType as D, ScenarioVar as V, SkillStatSetRecord};

pub(super) const GROUND: &str = "support_trigger_shocked_ground_on_mark_activate";
const DURATION: &str = "base_secondary_skill_effect_duration";
const LIMIT: &str = "number_of_marks_allowed_per_type";
const PER_ENEMY: &str = "skill_wolf_mark_damage_taken_+%_per_nearby_enemy";
const CAP: &str = "skill_wolf_mark_damage_taken_+%_cap";
#[rustfmt::skip]
const MARKS: [(&str, &str, D, V); 2] = [
    ("freezing_mark_damage_buff_damage_%_to_gain_as_cold", "freezing_mark_hit_damage_freeze_multiplier_+%_final", D::Cold, V::SecondsSinceFreezingMarkActivated),
    ("thaumaturgist_mark_damage_buff_damage_%_to_gain_as_lightning", "thaumaturgist_mark_hit_damage_electrocute_multiplier_+%", D::Lightning, V::SecondsSinceVoltaicMarkActivated),
];

impl SkillStatSetRecord {
    pub(crate) fn supported_mark(&self) -> bool {
        self.skill_types.iter().any(|t| t == "Mark")
            && (self.constant(PER_ENEMY) > 0.
                || MARKS.iter().any(|&(id, ..)| self.constant(id) > 0.))
    }
}

#[derive(Default, Debug, Clone, Copy)]
pub(crate) struct Mark {
    pub leech: [f64; 2],
    pub armour_break: f64,
    pub taken: f64,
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
}

pub(super) struct Activation {
    effect: Effect,
    ground: Option<(f64, f64)>,
}

impl Activation {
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
        let effect = if let (Some(&per), Some(&cap)) = (stats.get(PER_ENEMY), stats.get(CAP)) {
            for id in [
                PER_ENEMY,
                CAP,
                "triggerable_in_any_set",
                "secondary_skill_triggered_by_primary_skill_of_gem",
            ] {
                stats.remove(id);
            }
            Effect::Predator { per, cap }
        } else {
            let (gain, buildup, kind, clock) =
                MARKS.into_iter().find(|&(id, ..)| stats.contains_key(id))?;
            let ms = stats.get(DURATION).copied().filter(|v| *v > 0.)?;
            let buildup = stats.remove(buildup)?;
            stats.remove(DURATION);
            Effect::Elemental {
                clock,
                kind,
                gain: stats.remove(gain)?,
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
            let tags = T::AREA | T::SPELL | T::TRIGGERED;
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
                // A new mark does not establish that an earlier one triggered.
                let first =
                    mark.retained && snap.within(clock, self.duration.unwrap_or_default() * time);
                let triggered = snap.within(clock, ms * time) && (!active || first);
                let extra = if triggered { gain } else { 0. };
                row.insert("mark_buildup_pct".into(), buildup);
                row.insert("mark_buff_seconds".into(), ms * time);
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
    for (id, _, _, clock) in MARKS {
        if sc.vars.contains_key(&clock)
            && !buffs.iter().any(|b| {
                b.activation.as_ref().is_some_and(
                    |m| matches!(m.effect, Effect::Elemental { clock: c, .. } if c == clock),
                )
            })
        {
            issues.log0("scenario", id, "missing_mark_source");
        }
    }
}
