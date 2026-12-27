//! Timed spell buffs use the source's own level and supports, and the recipient's paid cost.
use super::{BTreeMap, BuffInput, K, ModStore, StatSnapshot, TagMask as T, TargetSel, UnsupLog};
use crate::{CoverageGate, FlagId, ScenarioVar as V, SkillStatSetRecord};

const TEMPEST: &str = "mana_tempest_effects_linger_X_ms";
const POWER: &str = "elemental_power_buff_base_duration_ms";
const SIGIL: &str = "circle_of_power_max_stages";
const SOURCES: [(V, &str); 4] = [
    (V::SecondsSinceInsideManaTempest, TEMPEST),
    (V::SecondsSincePinnacleOfPower, POWER),
    (V::SigilStages, SIGIL),
    (V::RestorationStages, SIGIL),
];

impl SkillStatSetRecord {
    pub(crate) fn spell_buff(&self) -> bool {
        self.constant_stats
            .iter()
            .any(|(id, v)| *v > 0. && matches!(id.as_str(), TEMPEST | POWER | SIGIL))
    }

    pub(super) fn charge_kind(&self) -> T {
        if self.constant(POWER) > 0. {
            T::POWER
        } else if self.constant(super::BARRAGE_PER_CHARGE) > 0. {
            T::FRENZY
        } else {
            T::NONE
        }
    }
}

pub(super) enum Grant {
    Tempest([f64; 4]),
    Pinnacle([f64; 2]),
    Sigil(V, [f64; 3], f64),
}

impl Grant {
    pub(super) fn take(stats: &mut BTreeMap<&str, f64>) -> Option<Self> {
        use super::take_stats;
        const STORM: [&str; 4] = [
            TEMPEST,
            "non_skill_base_all_damage_%_to_gain_as_lightning_with_spells_from_buff",
            "mana_tempest_empowered_spells_split_to_X_additional_targets",
            "mana_tempest_mana_cost_%_to_add_to_cost_per_second",
        ];
        const CHARGES: [&str; 2] = [
            POWER,
            "elemental_power_elemental_damage_+%_final_per_power_charge",
        ];
        const PHASES: [&str; 3] = [
            SIGIL,
            "base_circle_of_power_mana_%_spend_per_upgrade",
            "base_number_of_sigil_of_power_allowed",
        ];
        if let Some(v) = take_stats(stats, STORM) {
            stats.remove("do_not_apply_area_modifiers");
            return Some(Self::Tempest(v));
        }
        if let Some(v) = take_stats(stats, CHARGES) {
            stats.remove("base_skill_is_instant");
            return Some(Self::Pinnacle(v));
        }
        let var = if stats.contains_key("circle_of_power_spell_damage_+%_final_per_stage") {
            V::SigilStages
        } else if stats
            .contains_key("sacred_ground_life_regeneration_for_allies_per_minute_per_stage")
        {
            V::RestorationStages
        } else {
            return None;
        };
        let params = take_stats(stats, PHASES)?;
        // Both sigils have a one-second minimum. Only the life sigil stores it explicitly.
        let delay = stats
            .remove("circle_of_power_minimum_time_between_stage_increases_ms")
            .unwrap_or(1000.);
        Some(Self::Sigil(var, params, delay))
    }

    fn input(&self) -> V {
        match self {
            Self::Tempest(_) => V::SecondsSinceInsideManaTempest,
            Self::Pinnacle(_) => V::SecondsSincePinnacleOfPower,
            Self::Sigil(var, ..) => *var,
        }
    }
}

pub(in crate::calc) fn apply(
    buffs: &[BuffInput],
    reports: &mut BTreeMap<String, BTreeMap<String, f64>>,
    mods: &ModStore,
    snap: &mut StatSnapshot,
    ctx: T,
    gate: &mut CoverageGate,
) {
    for (var, stat) in SOURCES {
        let value = snap.vars.get(&var).copied();
        let Some((b, grant)) = buffs.iter().find_map(|b| {
            let g = b.spell.as_ref()?;
            (g.input() == var).then_some((b, g))
        }) else {
            if value.is_some() {
                gate.unsupported
                    .log0("scenario", stat, "missing_buff_source");
            }
            continue;
        };
        let row = reports.get_mut(&b.id).expect("settled buff");
        let p = mods.view(TargetSel::Player, snap).for_skill(&b.local.mods);
        if value.is_some_and(|v| v < 0. || !v.is_finite()) {
            gate.unsupported.log0(&b.id, stat, "invalid_event_input");
            continue;
        }
        match *grant {
            Grant::Tempest([ms, gain, split, drain]) => {
                let cost = |key: &str| snap.skill_use.get(key).copied().unwrap_or_default();
                let paid = cost("mana_cost") > 0. || cost("mana_cost_per_second") > 0.;
                let eligible = ctx.matches(T::SPELL, T::NONE)
                    || ctx.matches(T::ATTACK, T::NONE) && p.flag(FlagId::TempestAttacks, ctx);
                let active = snap.within(var, ms / 1000.) && paid && eligible;
                let extra = if value == Some(0.) {
                    (cost("mana_cost") + cost("life_cost")) * drain / 100.
                } else {
                    0.
                };
                snap.tempest = if active { gain } else { 0. };
                row.insert("linger_seconds".into(), ms / 1000.);
                row.insert("tempest_gain_pct".into(), snap.tempest);
                row.insert("split_targets".into(), if active { split } else { 0. });
                row.insert("added_drain_per_use".into(), extra);
            }
            Grant::Pinnacle([ms, per]) => {
                let seconds = ms / 1000. * p.duration_mult(b.tags);
                row.insert("duration_seconds".into(), seconds);
                if !snap.within(var, seconds) {
                    continue;
                }
                let (n, double, left) = p.charge_use(T::POWER);
                if n == 0.
                    || n != p.eval(K::MaxCharges, T::POWER, 3.)
                    || snap.count(V::PowerCharges) != Some(n)
                {
                    gate.unsupported
                        .log0(&b.id, stat, "requires_max_power_charges");
                    continue;
                }
                snap.pinnacle = per * n * (1. + double);
                row.insert("expected_charges_left".into(), left);
                row.insert("more_elemental_pct".into(), snap.pinnacle);
            }
            Grant::Sigil(_, [max, spend, limit], ms) => {
                row.insert(
                    "stage_mana_threshold".into(),
                    (snap.max_mana * spend / 100.).ceil(),
                );
                row.insert("max_stacks".into(), max);
                row.insert("skill_limit".into(), limit);
                row.insert("stack_interval_seconds".into(), ms / 1000.);
            }
        }
    }
}
