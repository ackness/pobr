//! A drop, a pickup and a delayed payout are distinct events.
use super::{BTreeMap, K, LocalBonuses, StatSlot, Survival, TagMask};
use crate::calc::ModView;
use Unit::*;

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
        put(
            "duplicate_pickup_chance_pct",
            p.base(K::DuplicateRemnantPickupChance, tags)
                .clamp(0.0, 100.0),
        );
        // The whole effect is delayed *after* pickup, including the base amount.
        let elapsed = snap
            .vars
            .get(&crate::ScenarioVar::SecondsSinceRemnantPickup)
            .map(|t| t - l.remnant_delay);
        if l.remnant_delay > 0. {
            put(
                "remnant_wait_seconds",
                (-elapsed.unwrap_or(-l.remnant_delay)).max(0.),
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
            let stacks = snap
                .var(crate::ScenarioVar::PurpleFlames)
                .floor()
                .clamp(0., 10.);
            let gain = if elapsed.is_some_and(|t| t >= 8.) {
                0.
            } else {
                (self.flames[2] * amount).floor() * stacks
            };
            put("purple_flame_gain_pct", gain);
            return gain;
        }
        0.
    }
}
