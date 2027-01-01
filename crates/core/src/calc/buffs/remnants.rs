//! A drop, a pickup and a delayed payout are distinct events.
use super::{BTreeMap, K, LocalBonuses, StatSlot, Survival, TagMask};
use crate::ScenarioVar as V;
use crate::calc::{ModView, StatSnapshot};
use crate::resolve::UnsupLog;
use Unit::*;

const FLAME_SECONDS: f64 = 8.;

impl super::BuffInput {
    pub(in crate::calc) fn has_purple_flame(&self) -> bool {
        self.remnants
            .as_ref()
            .is_some_and(Remnants::has_purple_flame)
    }
}

pub(in crate::calc) fn validate(
    buffs: &[super::BuffInput],
    snap: &mut StatSnapshot,
    issues: &mut Vec<crate::UnsupportedEntry>,
) {
    let clock = V::SecondsSincePurpleFlamePickup;
    let general = V::SecondsSinceRemnantPickup;
    if snap
        .vars
        .get(&general)
        .is_some_and(|t| !t.is_finite() || *t < 0.)
    {
        snap.vars.remove(&general);
        issues.log0(
            "scenario",
            "seconds_since_remnant_pickup",
            "invalid_event_input",
        );
    }
    let age = snap.vars.get(&clock).copied();
    let count = snap.vars.get(&V::PurpleFlames).copied();
    if age.is_none() && count.is_none() {
        return;
    }
    if count.is_some() && snap.count(V::PurpleFlames).is_none() {
        issues.log0("scenario", "purple_flames", "invalid_event_input");
    }
    let Some(source) = buffs.iter().find(|b| b.has_purple_flame()) else {
        if age.is_some() || count.is_some_and(|n| n > 0.) {
            issues.log0("scenario", "purple_flames", "missing_buff_source");
        }
        return;
    };
    if let Some(t) = age {
        if !t.is_finite() || t < 0. {
            snap.vars.remove(&clock);
            issues.log0(
                "scenario",
                "seconds_since_purple_flame_pickup",
                "invalid_event_input",
            );
        } else {
            // A later pickup of another colour cannot refresh this batch.
            let latest = snap.vars.entry(general).or_insert(t);
            *latest = latest.min(t);
            if count.is_none()
                && !source.local.shared
                && (0. ..FLAME_SECONDS).contains(&(t - source.local.remnant_delay))
            {
                issues.log0("scenario", "purple_flames", V::PurpleFlames.missing());
            }
        }
    } else if source.local.remnant_delay > 0.
        && !source.local.shared
        && count.is_some_and(|n| n > 0.)
        && !snap.vars.contains_key(&general)
    {
        issues.log0("scenario", "purple_flames", clock.missing());
    }
}

#[derive(Clone, Copy)]
enum Unit {
    Drop,
    Chance,
    Time,
    Radius,
}

pub(super) struct Remnants {
    recovery: [f64; 3],
    flames: [f64; 3],
    grim_stored_pct: f64,
    grim_max_stored: f64,
    ordnance: Option<(f64, f64, f64)>,
    only_flame: Option<usize>,
    events: Vec<(&'static str, f64, Unit)>,
}

impl Remnants {
    pub(super) fn has_purple_flame(&self) -> bool {
        self.only_flame.is_none_or(|c| c == 2) && self.flames[2] > 0.
    }

    pub fn new(stats: &mut BTreeMap<&str, f64>, local: &mut LocalBonuses) -> Self {
        let n = stats.len();
        let mut take = |id: &str| stats.remove(id).unwrap_or_default();
        let recovery = [
            "life_remnants_gain_per_globe",
            "mana_remnants_mana_gain_per_globe",
            "ward_remnants_gain_per_globe",
        ]
        .map(&mut take);
        let flames = [
            "breach_flame_life_leech_%",
            "breach_flame_mana_leech_%",
            "breach_flame_chaos_addition_%",
        ]
        .map(&mut take);
        let grim_stored_pct = take("grim_remnant_health_stored_in_globe_%");
        let grim_max_stored = take("grim_remnant_max_health_stored");
        let ordnance = stats
            .get("x_scrap_parts_become_1_ordnance")
            .copied()
            .filter(|&parts| parts > 0.)
            .and_then(|parts| {
                let chance = stats.remove(
                    "surpassing_chance_%_to_gain_x_scrap_part_remnants_on_grenade_or_trap_detonation",
                )?;
                stats.remove("x_scrap_parts_become_1_ordnance");
                let extra_max = stats
                    .remove("skill_buff_grants_maximum_ordnance_+")
                    .unwrap_or_default();
                Some((chance.max(0.), parts, extra_max))
            });

        #[rustfmt::skip]
        let sources = [
            ("base_remnant_duration_ms", "remnant_lifetime_seconds", Time),
            ("life_remnants_chance_to_spawn_orb_on_killing_enemy_%", "remnants_per_kill", Drop),
            ("life_remnants_spawn_remnant_on_hit_vs_enemy_every_X_ms", "hit_interval_seconds", Time),
            ("mana_remnants_chance_to_spawn_orb_on_killing_enemy_with_elemental_ailment_%", "remnants_per_ailment_kill", Drop),
            ("mana_remnants_spawn_remnant_on_crit_vs_elemental_ailment_enemy_every_X_ms", "ailment_crit_interval_seconds", Time),
            ("ward_remnants_chance_to_spawn_orb_on_killing_enemy_%", "remnants_per_kill", Drop),
            ("ward_remnants_chance_to_spawn_remnant_on_immobilise_%", "remnants_per_immobilise", Drop),
            ("ward_remnants_spawn_remnant_on_immobilise_cooldown_ms", "immobilise_interval_seconds", Time),
            ("grim_remnant_chance_to_spawn_orb_on_minion_death_in_presence_%", "remnants_per_minion_death", Drop),
            ("breach_flame_spawn_radius", "spawn_radius_m", Radius),
            ("breach_walk_base_visibility_range", "visibility_m", Radius),
            ("breach_flame_spawn_rate_ms", "spawn_interval_seconds", Time),
            ("spiritrealm_infusions_spawn_interval_ms", "spawn_interval_seconds", Time),
            ("infusion_remnants_%_chance_to_spawn_cold_infusion_on_freezing_an_enemy", "cold_per_power_on_freeze_pct", Chance),
            ("infusion_remnants_%_chance_to_spawn_fire_infusion_on_igniting_an_enemy", "fire_on_ignite_pct", Chance),
            ("infusion_remnants_%_chance_to_spawn_lightning_infusion_on_shocking_an_enemy", "lightning_on_shock_pct", Chance),
        ];
        let events = sources
            .into_iter()
            .filter_map(|(id, key, unit)| stats.remove(id).map(|v| (key, v, unit)))
            .collect();
        local.count += n - stats.len();
        Self {
            recovery,
            flames,
            grim_stored_pct,
            grim_max_stored,
            ordnance,
            only_flame: None,
            events,
        }
    }

    pub fn bind_colour(&mut self, slot: &StatSlot) -> bool {
        if self.flames[2] == 0. || slot.value != 1. || self.only_flame.is_some() {
            return false;
        }
        self.only_flame = [
            "can_only_spawn_red_flame_of_chayula_remnants",
            "can_only_spawn_blue_flame_of_chayula_remnants",
            "can_only_spawn_purple_flame_of_chayula_remnants",
        ]
        .iter()
        .position(|&id| id == slot.stat_id);
        self.only_flame.is_some()
    }

    pub fn settle(
        &self,
        p: ModView<'_>,
        l: &LocalBonuses,
        tags: TagMask,
        survival: &mut Survival,
        scenario: &crate::ScenarioInput,
        mut put: impl FnMut(&str, f64),
    ) -> f64 {
        let snap = p.snap;
        let effect = p.mult(K::RemnantEffect, tags);
        put(
            "remnant_pickup_range_mult",
            100.0 * p.mult(K::RemnantPickupRange, tags),
        );
        put("remnant_effect_mult", 100.0 * effect);
        let extra = p.base(K::AdditionalRemnantChance, tags).clamp(0., 100.);
        put("additional_remnant_chance_pct", extra);
        for &(label, value, unit) in &self.events {
            put(
                label,
                match unit {
                    Drop => value.clamp(0., 100.) / 100. * (1. + extra / 100.),
                    Chance => value.clamp(0., 100.),
                    Time => value / 1000.,
                    Radius => value / 10.,
                },
            );
        }
        let dup = p
            .base(K::DuplicateRemnantPickupChance, tags)
            .clamp(0.0, 100.0);
        put("duplicate_pickup_chance_pct", dup);
        // The whole effect is delayed *after* pickup, including the base amount.
        // A derived recent pickup must not pay out a different remnant's reward.
        let valid = |var| {
            scenario
                .vars
                .get(&var)
                .copied()
                .filter(|t| t.is_finite() && *t >= 0.)
        };
        let pickup = valid(V::SecondsSinceRemnantPickup);
        let purple = valid(V::SecondsSincePurpleFlamePickup).or(pickup);
        let elapsed = pickup.map(|t| t - l.remnant_delay);
        if l.remnant_delay > 0. {
            let age = if self.only_flame == Some(2) {
                purple
            } else {
                pickup
            };
            put(
                "remnant_wait_seconds",
                (l.remnant_delay - age.unwrap_or_default()).max(0.),
            );
        }
        let ready = !l.shared && elapsed.map_or(l.remnant_delay == 0., |t| t >= 0.);
        let amount = if ready { effect } else { 0. };
        let [life, mana, ward] = self.recovery;
        if life > 0. {
            put("life_per_remnant", life * amount);
        }
        if mana > 0. {
            put("mana_per_remnant", mana * amount);
        }
        if ward > 0. {
            put("ward_per_remnant", snap.ward_recovery(ward * amount));
        }
        if self.grim_stored_pct > 0. {
            put(
                "grim_remnant_life_stored_pct",
                self.grim_stored_pct * amount,
            );
        }
        if self.grim_max_stored > 0. {
            put("grim_remnant_max_life_stored", self.grim_max_stored);
        }
        if let Some((chance_pct, parts_per_ordnance, extra_max)) = self.ordnance {
            // Surpassing chance overflows >100% into additional Scrap Part remnants;
            // duplicate pickup doubles parts granted on collection (base Ordnance cap is 3).
            let per_detonation = chance_pct / 100. * (1. + extra / 100.);
            let collected_parts = per_detonation * (1. + dup / 100.);
            put("scrap_part_remnants_per_detonation", per_detonation);
            put("scrap_parts_per_ordnance", parts_per_ordnance);
            put(
                "expected_ordnance_per_detonation",
                collected_parts / parts_per_ordnance,
            );
            put("max_ordnance", 3. + extra_max);
            if extra_max != 0. {
                put("extra_max_ordnance", extra_max);
            }
        }
        survival.mana_remnant_gain += mana * amount;
        let flame = |i| self.only_flame.is_none_or(|colour| colour == i) && self.flames[i] > 0.;
        let life = p.leech_pool(TagMask::LIFE);
        let red = if life == TagMask::ES {
            "red_flame_es"
        } else {
            "red_flame_life"
        };
        for (i, key, base, pool) in [
            (0, red, snap.max_life, life),
            (1, "blue_flame_mana", snap.max_mana, TagMask::MANA),
        ] {
            if flame(i) {
                put(
                    key,
                    base * self.flames[i] * amount * p.leech_mult(pool) / 100.,
                );
            }
        }
        if flame(2) {
            let elapsed = purple.map(|t| t - l.remnant_delay);
            if !l.shared {
                put("purple_flame_delay_seconds", l.remnant_delay);
            }
            let active = !l.shared
                && elapsed.map_or(l.remnant_delay == 0., |t| (0. ..FLAME_SECONDS).contains(&t));
            let stacks = if active {
                snap.count(V::PurpleFlames).unwrap_or_default().min(10.)
            } else {
                0.
            };
            let per = if l.shared {
                0.
            } else {
                (self.flames[2] * effect).floor()
            };
            let gain = per * stacks;
            put("purple_flame_stacks", stacks);
            put("purple_flame_per_stack_pct", per);
            if let Some(t) = elapsed {
                put(
                    "purple_flame_remaining_seconds",
                    if stacks > 0. { FLAME_SECONDS - t } else { 0. },
                );
            }
            put("purple_flame_gain_pct", gain);
            return gain;
        }
        0.
    }
}
