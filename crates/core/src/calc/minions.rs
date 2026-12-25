//! Independent Minion / Companion actor evaluation consuming `TargetSel::Minion` modifiers.

use serde::{Deserialize, Serialize};

use super::{ActorInputs, BuildSpec};
use crate::rules::{StatKey, TargetSel};

/// Baseline stats for an active Minion or Companion actor.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MinionSpec {
    pub base_damage: f64,
    pub base_aps: f64,
    pub base_life: f64,
    #[serde(default = "default_minion_crit")]
    pub base_crit_pct: f64,
    #[serde(default)]
    pub base_elem_resist: f64,
}

const fn default_minion_crit() -> f64 {
    5.0
}

/// Evaluated Minion / Companion actor summary (completely isolated from Player offence/defence).
#[derive(Debug, Clone, Default)]
pub(crate) struct MinionSummary {
    pub dps: f64,
    pub max_life: f64,
    pub aps: f64,
    pub elem_resist: f64,
}

pub(super) fn evaluate_minion(build: &BuildSpec, actors: &ActorInputs) -> MinionSummary {
    let Some(m) = &build.minion else {
        return MinionSummary::default();
    };
    let dmg_inc = actors
        .player_mods
        .inc_sum(TargetSel::Minion, StatKey::MinionDamage);
    let dmg_more = actors
        .player_mods
        .more_mult(TargetSel::Minion, StatKey::MinionDamage);
    let raw_hit = (m.base_damage.max(0.0) * (1.0 + dmg_inc / 100.0).max(0.0) * dmg_more).max(0.0);

    let crit_inc = actors
        .player_mods
        .inc_sum(TargetSel::Minion, StatKey::MinionCritChance);
    let crit_chance =
        ((m.base_crit_pct.max(0.0) * (1.0 + crit_inc / 100.0).max(0.0)) / 100.0).clamp(0.0, 1.0);
    let crit_bonus = 100.0
        + actors
            .player_mods
            .eval(TargetSel::Minion, StatKey::MinionCritMult, 0.0);
    let crit_mult = (1.0 + crit_bonus / 100.0).max(1.0);
    let avg_hit = if build.scenario.apply_crit_average && crit_chance > 0.0 {
        raw_hit * (1.0 + crit_chance * (crit_mult - 1.0))
    } else {
        raw_hit
    };

    let spd_inc = actors
        .player_mods
        .inc_sum(TargetSel::Minion, StatKey::MinionSpeed);
    let spd_more = actors
        .player_mods
        .more_mult(TargetSel::Minion, StatKey::MinionSpeed);
    let aps = (m.base_aps.max(0.0) * (1.0 + spd_inc / 100.0).max(0.0) * spd_more).max(0.0);

    let max_life = actors
        .player_mods
        .eval(TargetSel::Minion, StatKey::MinionLife, m.base_life.max(0.0))
        .max(0.0);
    let elem_resist = actors
        .player_mods
        .eval(
            TargetSel::Minion,
            StatKey::MinionElemResist,
            m.base_elem_resist,
        )
        .min(75.0);

    MinionSummary {
        dps: avg_hit * aps,
        max_life,
        aps,
        elem_resist,
    }
}
