//! Stacks have independent capacities, generation periods and observed counts.
use super::{BTreeMap, BuffInput, GamePack, UnsupLog};
use crate::{BuildSpec, ScenarioVar as V};

const STACK_TIME: &str = "base_active_skill_buff_stack_gain_frequency_ms";
const MOTES: [(V, &str); 3] = [
    (V::StrengthMotes, "strength"),
    (V::DexterityMotes, "dexterity"),
    (V::IntelligenceMotes, "intelligence"),
];

pub(super) enum Cycle {
    Motes(f64, [f64; 3]),
    Stages(Option<V>, f64, Option<f64>),
    Shrouds(f64),
    Periodic {
        ms: f64,
        cap: f64,
        peak: &'static str,
    },
    Value(&'static str, f64),
}

impl Cycle {
    pub(super) fn relevant_vars(&self, vars: &mut std::collections::BTreeSet<V>) {
        match *self {
            Self::Motes(..) => vars.extend(MOTES.map(|(v, _)| v)),
            Self::Stages(Some(v), ..) => {
                vars.insert(v);
            }
            _ => {}
        }
    }

    pub(super) fn take(stats: &mut BTreeMap<&str, f64>) -> Option<Self> {
        use V::{ScavengedPlatingStacks, WindDancerStacks};
        #[rustfmt::skip]
        let stages = [
            ("wind_dancer_maximum_number_of_stages", Some(WindDancerStacks), Some("wind_dancer_stages_gained_every_x_ms")),
            ("maximum_number_of_arctic_armour_stationary_stacks", None, Some(STACK_TIME)),
            ("scavenged_plating_maximum_stacks_display", Some(ScavengedPlatingStacks), None),
            ("skill_buff_grants_maximum_jagged_edges_+", Some(V::JaggedEdges), None),
        ];
        for (limit, var, clock) in stages {
            if let Some(&max) = stats.get(limit)
                && max > 0.
            {
                let ms = match clock {
                    Some(id) => Some(stats.remove(id)?),
                    None => None,
                };
                stats.remove(limit);
                return Some(Self::Stages(var, max, ms));
            }
        }
        if stats.keys().any(|id| id.starts_with("gem_barrier_")) {
            return Some(Self::Motes(stats.remove(STACK_TIME)?, [0.; 3]));
        }
        let mut take = |id: &str| match stats.get(id) {
            Some(n) if *n > 0. => stats.remove(id),
            _ => None,
        };
        for (id, field) in [
            ("herald_of_thunder_storm_max_hits", "storm_hits"),
            ("skill_time_of_need_gain_x_life", "life_per_repeat"),
        ] {
            if let Some(value) = take(id) {
                return Some(Self::Value(field, value));
            }
        }
        use crate::calc::{CRITICAL_WEAKNESS_LIMIT, WITHER_LIMIT};
        #[rustfmt::skip]
        let periodic = [
            ("skill_withering_presence_frequency_ms", WITHER_LIMIT, "peak_withered_stacks"),
            ("critical_chance_against_aura_apply_brittle_every_x_ms", CRITICAL_WEAKNESS_LIMIT, "peak_critical_weakness_stacks"),
        ];
        for (id, cap, peak) in periodic {
            if let Some(ms) = take(id) {
                return Some(Self::Periodic { ms, cap, peak });
            }
        }
        take("ghost_dance_max_stacks").map(Self::Shrouds)
    }
}

impl BuffInput {
    pub(crate) fn cap_stages(
        &mut self,
        b: &mut BuildSpec,
        pack: &GamePack,
        log: &mut Vec<crate::UnsupportedEntry>,
    ) {
        if let Some(super::spell::Grant::Sigil(var, [max, ..], _)) = self.spell
            && let Some(n) = b.scenario.vars.get_mut(&var)
            && (n.fract() != 0. || !(0.0..=max).contains(n))
        {
            log.log(
                &self.id,
                "circle_of_power_max_stages",
                *n,
                "invalid_event_input",
            );
            *n = 0.;
        }
        let mut clamp = |var, max: f64| {
            if let Some(n) = b.scenario.vars.get_mut(&var) {
                *n = n.floor().clamp(0., max.max(0.));
            }
        };
        match &mut self.cycle {
            Some(Cycle::Stages(Some(var), max, _)) => clamp(*var, *max),
            Some(Cycle::Motes(_, caps)) => {
                let stat = "base_maximum_number_of_gemling_barrier_stacks";
                let (base, n) = crate::resolve::strip_stat_sum(&mut b.packets, stat);
                if base <= 0. {
                    log.log0(&self.id, stat, "missing_mote_limit");
                } else {
                    b.resolved_slots += n;
                    caps.fill(base);
                }
                for id in &b.socketed_skills {
                    let Some(set) = pack.primary_skill_set(id).filter(|s| !s.is_support) else {
                        log.log0(&self.id, id, "unknown_secondary_skill");
                        continue;
                    };
                    let needs = MOTES.map(|(_, tag)| super::has_ci(&set.gem_tags, tag));
                    let points = 1. + f64::from(needs.iter().filter(|&&v| v).count() == 1);
                    for (n, used) in caps.iter_mut().zip(needs) {
                        *n += points * f64::from(used);
                    }
                }
                for ((var, _), n) in MOTES.into_iter().zip(*caps) {
                    clamp(var, n);
                }
            }
            _ => {}
        }
    }
}

impl Cycle {
    pub(super) fn project(
        &self,
        repeat: Option<f64>,
        duration: f64,
        mut put: impl FnMut(&str, f64),
    ) {
        let mut stages = |max: f64, delay: Option<f64>| {
            put("max_stacks", max);
            if let Some(seconds) = delay {
                if matches!(self, Cycle::Stages(..)) {
                    put("stack_interval_seconds", seconds);
                }
                put("time_to_max_stacks_seconds", max * seconds);
            }
        };
        match *self {
            Cycle::Shrouds(n) => stages(n, repeat),
            Cycle::Stages(_, n, time) => stages(n, time.map(|ms| ms / 1000.)),
            Cycle::Motes(ms, caps) => {
                put("stack_interval_seconds", ms / 1000.);
                for ((_, name), cap) in MOTES.into_iter().zip(caps) {
                    put(&format!("max_{name}_motes"), cap);
                }
            }
            Cycle::Value(field, n) => put(field, n),
            Cycle::Periodic { ms, cap, peak } => {
                put("stack_interval_seconds", ms / 1000.);
                put(peak, (duration / ms).ceil().min(cap));
            }
        }
    }
}
