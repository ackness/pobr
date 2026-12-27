//! A target can carry one mark. Activating it grants a separate, timed player buff.
use super::{BTreeMap, BuffInput, K, ModStore, StatSnapshot, TargetSel};
use crate::{ConditionKey as C, DamageType as D, ScenarioVar as V, SkillStatSetRecord};

pub(super) const GROUND: &str = "support_trigger_shocked_ground_on_mark_activate";
const DURATION: &str = "base_secondary_skill_effect_duration";
const LIMIT: &str = "number_of_marks_allowed_per_type";
#[rustfmt::skip]
const MARKS: [(&str, &str, D, V); 2] = [
    ("freezing_mark_damage_buff_damage_%_to_gain_as_cold", "freezing_mark_hit_damage_freeze_multiplier_+%_final", D::Cold, V::SecondsSinceFreezingMarkActivated),
    ("thaumaturgist_mark_damage_buff_damage_%_to_gain_as_lightning", "thaumaturgist_mark_hit_damage_electrocute_multiplier_+%", D::Lightning, V::SecondsSinceVoltaicMarkActivated),
];

impl SkillStatSetRecord {
    pub(crate) fn elemental_mark(&self) -> bool {
        self.skill_types.iter().any(|t| t == "Mark")
            && MARKS.iter().any(|&(id, ..)| self.constant(id) > 0.)
    }
}

#[derive(Default, Debug, Clone, Copy)]
pub(crate) struct Mark {
    pub leech: [f64; 2],
    pub armour_break: f64,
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

pub(super) struct Activation {
    clock: V,
    kind: D,
    gain: f64,
    ms: f64,
    buildup: f64,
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
        let (gain, buildup, kind, clock) =
            MARKS.into_iter().find(|&(id, ..)| stats.contains_key(id))?;
        let (pct, ms) = (*stats.get(buildup)?, *stats.get(DURATION)?);
        if ms <= 0. || stats.get(LIMIT) != Some(&1.) {
            return None;
        }
        for k in [buildup, DURATION, LIMIT] {
            stats.remove(k);
        }
        if ground.is_some() {
            stats.remove(GROUND);
        }
        Some(Self {
            ground,
            clock,
            kind,
            gain: stats.remove(gain)?,
            ms,
            buildup: pct,
        })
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
        let duration = m.ms * time;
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
        let buildup = (m.buildup * p.mult(K::MarkEffect, self.tags)).trunc();
        if m.kind == D::Cold {
            mark.freeze = buildup;
        } else {
            mark.electrocute = buildup;
        }
        // An older activation cannot belong to a newly applied mark.
        let first = mark.retained && snap.within(m.clock, self.duration.unwrap_or_default() * time);
        let triggered = snap.within(m.clock, duration) && (!active || first);
        row.insert("mark_activations".into(), 1. + f64::from(mark.retained));
        row.insert("mark_buildup_pct".into(), buildup);
        row.insert("mark_buff_seconds".into(), duration);
        row.insert(
            "mark_extra_damage_pct".into(),
            if triggered { m.gain } else { 0. },
        );
        if triggered {
            snap.gain_all_as[m.kind.idx()] += m.gain;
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
        if buffs.iter().any(|b| b.id == *id && b.activation.is_some()) {
            snap.conditions.insert(C::EnemyMarked);
        } else {
            issues.log0("scenario", id, "missing_mark_source");
        }
    }
    for (id, _, _, clock) in MARKS {
        if sc.vars.contains_key(&clock)
            && !buffs
                .iter()
                .any(|b| b.activation.as_ref().is_some_and(|m| m.clock == clock))
        {
            issues.log0("scenario", id, "missing_mark_source");
        }
    }
}
