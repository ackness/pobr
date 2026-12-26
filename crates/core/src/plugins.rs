//! Explicit `<5%` pure-function plugin registry.
//! Every plugin reads ONLY one immutable stage snapshot and returns a bounded
//! typed delta—never mutating `Env` or writing back to earlier stages.

use std::collections::BTreeSet;

use crate::rules::PluginId;
mod actions;
pub(crate) use actions::{Action, SkillUse, register_actions};

/// Without a clock, use the least mitigation independently for each threat.
pub(crate) fn runic_influx(seconds: Option<f64>, dot: bool) -> f64 {
    let Some(t) = seconds.filter(|t| *t >= 0.) else {
        return 0.9;
    };
    let phase = (t.rem_euclid(20.) - 10.).abs() * 0.03;
    if dot { 0.6 + phase } else { 0.9 - phase }
}

/// Read-only PostHit snapshot passed to `StageId::PostHit` plugins.
#[derive(Debug, Clone)]
pub struct PostHitInput<'a> {
    pub can_hit: bool,
    pub is_panel_mode: bool,
    pub existing_chaos_dot_types: &'a [String],
    pub explicit_enemy_poisoned: Option<bool>,
    pub skill_can_poison: bool,
}

/// Bounded typed output of a `StageId::PostHit` plugin.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PostHitDelta {
    pub projectile_count_override: Option<u32>,
}

pub(crate) fn run_post_hit_plugin(id: PluginId, input: &PostHitInput<'_>) -> PostHitDelta {
    match id {
        PluginId::DarkEffigyTargetCount => dark_effigy_target_count(input),
        _ => PostHitDelta::default(),
    }
}

/// Dark Effigy: fires 1 projectile per distinct chaos DoT type already active on the enemy.
/// Never bootstraps a target from zero using its own poison chance; explicit false wins;
/// panel mode assumes 1 projectile.
fn dark_effigy_target_count(input: &PostHitInput<'_>) -> PostHitDelta {
    if input.is_panel_mode {
        return PostHitDelta {
            projectile_count_override: Some(1),
        };
    }
    let mut active: BTreeSet<&str> = input
        .existing_chaos_dot_types
        .iter()
        .map(String::as_str)
        .collect();
    match input.explicit_enemy_poisoned {
        Some(false) => {
            active.remove("poison");
        }
        Some(true) => {
            active.insert("poison");
        }
        None => {
            // Never bootstrap from zero using own poison chance.
            if !active.is_empty() && input.can_hit && input.skill_can_poison {
                active.insert("poison");
            }
        }
    }
    PostHitDelta {
        projectile_count_override: Some(active.len() as u32),
    }
}
