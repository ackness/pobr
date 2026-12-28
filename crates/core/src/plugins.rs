//! Explicit `<5%` pure-function plugin registry.
//! Every plugin reads ONLY one immutable stage snapshot and returns a bounded
//! typed delta—never mutating `Env` or writing back to earlier stages.

use std::collections::BTreeSet;

use crate::resolve::global_slot;
use crate::rules::PluginId;
use crate::{GamePack, StatSlot};
mod actions;
pub(crate) mod archon;
pub(crate) mod companions;
pub(crate) mod flasks;
mod shades;
pub(crate) use shades::Shade;
pub(crate) mod wildwood;
pub(crate) use actions::{Action, CORPSES, SkillUse, detail, register_actions};

/// Embrace the Night reserves damage independently of the spendable Darkness resource.
pub(crate) struct Nightguard {
    pub maximum: f64,
    pub available: f64,
}

impl Nightguard {
    pub const SECONDS: f64 = 5.;

    pub fn reserved(build: &crate::BuildSpec) -> Result<f64, String> {
        use crate::ScenarioVar as V;
        let vars = &build.scenario.vars;
        let age = vars.get(&V::SecondsSinceNightguardReservation).copied();
        let amount = vars.get(&V::ReservedNightguard).copied();
        if age.is_some_and(|t| !t.is_finite() || t < 0.)
            || amount.is_some_and(|n| !(0. ..=Self::maximum(build)).contains(&n))
        {
            return Err("invalid_event_input".into());
        }
        // A clock describes one reservation. Without it, the amount is the current total.
        match age {
            Some(t) if t >= Self::SECONDS => Ok(0.),
            Some(_) => amount.ok_or_else(|| V::ReservedNightguard.missing()),
            None => Ok(amount.unwrap_or_default()),
        }
    }

    fn maximum(build: &crate::BuildSpec) -> f64 {
        100. + 10. * f64::from(build.level)
    }

    pub fn resolve(build: &crate::BuildSpec) -> Result<Self, String> {
        let maximum = Self::maximum(build);
        Ok(Self {
            maximum,
            available: maximum - Self::reserved(build)?,
        })
    }
}

/// The chosen passive variant owns the grant, even when its attack uses a secondary hit set.
#[derive(Clone, Copy)]
pub(crate) struct Cadigan<'a> {
    pub skill: &'a str,
    pub ward_efficiency: f64,
}

impl<'a> Cadigan<'a> {
    pub const MARKER: &str = "skill_is_infilitrator_stolen_kalguuran_skill";
    pub const STATS: [&str; 2] = [
        "infilitrator_stolen_kalguuran_skill_no_reservation",
        "infilitrator_stolen_kalguuran_skill_ward_cost_efficiency_+%",
    ];

    pub fn grant(pack: &'a GamePack, node: &crate::PassiveNodeRecord) -> Option<Self> {
        let (skill, _) = pack.passive_skills.get(&node.graph_id)?;
        let owner = pack.primary_skill_set(skill)?;
        if !owner.implicit_stats.iter().any(|id| id == Self::MARKER) {
            return None;
        }
        let stat = |key| node.stats.iter().find(|(k, _)| k == key).map(|p| p.1);
        let efficiency = stat(Self::STATS[1])?;
        (stat(Self::STATS[0])? == 1 && efficiency > 0).then_some(Self {
            skill,
            ward_efficiency: f64::from(efficiency),
        })
    }
}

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

/// Resolve only the observed player version of a rare modifier. Its magnitude can
/// differ from the monster version. The CSD gives a fixed 60 seconds, not the flag value.
pub(crate) fn stolen_mods<'a>(
    observed: &'a [(String, f64)],
    pack: &GamePack,
) -> Result<Vec<StatSlot>, (&'a str, &'static str)> {
    let mut active = BTreeSet::new();
    let mut grants = Vec::new();
    for (id, age) in observed {
        if !age.is_finite() || *age < 0. {
            return Err((id, "invalid_elapsed_seconds"));
        }
        if *age >= 60. {
            continue;
        }
        let Some(row) = pack.native_mod(id).filter(|m| m.is_stolen_modifier()) else {
            return Err((id, "unknown_stolen_modifier"));
        };
        if !active.insert(id) {
            return Err((id, "duplicate_stolen_modifier"));
        }
        grants.extend(
            row.stats
                .iter()
                .map(|s| global_slot(&s.stat_id, f64::from(s.min))),
        );
    }
    Ok(grants)
}
