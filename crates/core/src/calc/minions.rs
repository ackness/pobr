//! Independent Minion / Companion actor evaluation consuming `TargetSel::Minion` modifiers
//! through the shared `ModStore` and immutable `StatSnapshot`.

use serde::{Deserialize, Serialize};

use super::mod_store::StatSnapshot;
use super::{ActorInputs, BuildSpec};
use crate::rules::{ModKey, TagMask, TargetSel};
use crate::types::DamageType;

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

#[derive(Debug, Clone, Default)]
pub(crate) struct MinionSummary {
    pub dps: f64,
    pub max_life: f64,
    pub aps: f64,
    pub elem_resist: f64,
}

pub(super) fn evaluate_minion(
    build: &BuildSpec,
    actors: &ActorInputs,
    snap: &StatSnapshot,
) -> MinionSummary {
    let Some(m) = &build.minion else {
        return MinionSummary::default();
    };
    let mv = actors.mods.view(TargetSel::Minion, snap);
    let ctx = TagMask::MINION;

    let raw_hit = (m.base_damage.max(0.0)
        * (1.0 + mv.inc(ModKey::Damage, ctx) / 100.0).max(0.0)
        * mv.more(ModKey::Damage, ctx))
    .max(0.0);

    let crit_chance = ((m.base_crit_pct.max(0.0)
        * (1.0 + mv.inc(ModKey::CritChance, ctx) / 100.0).max(0.0))
        / 100.0)
        .clamp(0.0, 1.0);
    let crit_mult = (1.0 + (100.0 + mv.eval(ModKey::CritMult, ctx, 0.0)) / 100.0).max(1.0);
    let avg_hit = if build.scenario.apply_crit_average && crit_chance > 0.0 {
        raw_hit * (1.0 + crit_chance * (crit_mult - 1.0))
    } else {
        raw_hit
    };

    let aps = (m.base_aps.max(0.0)
        * (1.0 + mv.inc(ModKey::Speed, ctx) / 100.0).max(0.0)
        * mv.more(ModKey::Speed, ctx))
    .max(0.0);
    let max_life = mv.eval(ModKey::Life, ctx, m.base_life.max(0.0)).max(0.0);
    let elem_resist = mv
        .eval(
            ModKey::Resist,
            ctx | TagMask::damage_ctx(DamageType::Fire),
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
