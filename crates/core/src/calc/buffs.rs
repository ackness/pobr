//! Settle linked support modifiers in the context of their owning skill.
use std::collections::BTreeMap;

use super::{
    ModStore, StatSnapshot, mod_store::ModEntry, skill_elem_mask, skill_types_to_mask,
    survival::Survival,
};
use crate::resolve::has_ci;
use crate::{AggMode as M, BindingRegistry, EffectOp, ModTag, StatSlot, ValueExpr};
use crate::{GamePack, ModKey as K, SkillLevelRecord, SkillStatSetRecord, TagMask, TargetSel};

const BARRAGE_PER_CHARGE: &str = "empower_barrage_number_of_barrage_repeats_per_frenzy_charge";
const SLOW: &str = "base_skill_debuff_action_speed_+%_final_to_inflict";
fn can_cast(set: &SkillStatSetRecord) -> bool {
    has_ci(&set.skill_types, "Spell")
        && ![
            "Instant",
            "FixedCastTime",
            "NoAttackOrCastTime",
            "Triggered",
        ]
        .iter()
        .any(|t| has_ci(&set.skill_types, t))
}

#[derive(Default)]
pub(crate) struct LocalBonuses {
    count: usize,
    mods: ModStore,
    no_elemental_ailments: bool,
    cooldown: f64,
    double_uses: bool,
    glory: Option<f64>,
    remnant_effect: f64,
    pickup: f64,
    pub curse_inc: f64,
    remnant_delay: f64,
    shared: bool,
}

impl LocalBonuses {
    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    pub fn bind(
        &mut self,
        slot: &StatSlot,
        set: &SkillStatSetRecord,
        registry: &BindingRegistry,
        pack: &GamePack,
        distance_known: bool,
    ) -> bool {
        let has = |ty: &str| has_ci(&set.skill_types, ty);
        let id = slot.stat_id.as_str();
        let v = slot.value;
        match id {
            "support_glory_required_+%_final"
                if has("Banner")
                    && set
                        .constant_stats
                        .iter()
                        .any(|(id, v)| id == "active_skill_requires_X_glory" && *v > 0.) =>
            {
                *self.glory.get_or_insert(1.0) *= (1. + v / 100.).max(0.);
            }
            "support_double_number_of_cooldown_uses" if has("Cooldown") && v == 1. => {
                self.double_uses = true
            }
            "remnant_effect_+%" if has("GeneratesRemnants") => self.remnant_effect += v,
            "remnant_delay_X_ms" if has("GeneratesRemnants") && v > 0. => {
                self.remnant_delay += v / 1000.
            }
            // Do not pay a redirected pickup to the player. Ally availability is unresolved.
            "remnants_affect_allies_in_presence_instead" if has("GeneratesRemnants") && v == 1. => {
                self.shared = true;
                return false;
            }
            "cannot_inflict_elemental_ailments" if has("Hit") && v == 1. => {
                self.no_elemental_ailments = true
            }
            _ => {
                let Some(
                    [
                        EffectOp::Mod {
                            target: TargetSel::SupportedSkill | TargetSel::Player,
                            key,
                            mode,
                            unit,
                            req,
                            exc,
                            expr: ValueExpr::Slot(0),
                            tags,
                        },
                    ],
                ) = registry.single_ops(id)
                else {
                    return false;
                };
                let ctx = skill_types_to_mask(&set.skill_types) | skill_elem_mask(&set.skill_types);
                let applies = match (key, mode) {
                    (K::AreaOfEffect, M::Inc | M::More) => has("Area"),
                    (K::SkillDuration, M::Inc | M::More) => has("Duration"),
                    (K::CooldownRecovery, M::Inc | M::More) => {
                        has("Cooldown") || has("AffectedByCooldownRate")
                    }
                    (K::CurseDelay, M::Inc | M::More) => has("AppliesCurse"),
                    (K::Speed, M::Inc | M::More) => can_cast(set),
                    (K::ChargeRetention | K::ChargeDoubleEffect, M::Base) => {
                        set.constant(BARRAGE_PER_CHARGE) > 0.
                    }
                    (K::SlowPotency, M::Inc) => {
                        has("AppliesCurse")
                            && pack
                                .skill_level_slice(&set.effect_id, 0)
                                .first()
                                .is_some_and(|lv| lv.level_stats.iter().any(|(id, _)| id == SLOW))
                    }
                    (K::AdditionalRemnantChance | K::DuplicateRemnantPickupChance, M::Base)
                    | (K::RemnantPickupRange, M::Inc | M::More) => has("GeneratesRemnants"),
                    (K::OnHitChance, M::Base)
                    | (K::KnockbackDistance | K::BlindEffect, M::Inc | M::More) => has("Hit"),
                    (K::Damage, M::More) => {
                        has("Hit") && has("Herald") && ctx.matches(TagMask::ELEM, TagMask::NONE)
                    }
                    _ => false,
                };
                if !applies
                    || !(ctx | TagMask::KNOCKBACK | TagMask::BLIND | TagMask::MAIM)
                        .matches(*req, *exc)
                    || (!distance_known
                        && tags
                            .iter()
                            .any(|t| matches!(t, ModTag::DistanceRamp { .. })))
                {
                    return false;
                }
                self.mods.add(
                    TargetSel::Player,
                    *key,
                    ModEntry {
                        skill_only: true,
                        mode: *mode,
                        val: unit.normalize(v),
                        req: *req,
                        exc: *exc,
                        tags: tags.clone(),
                    },
                );
            }
        }
        self.count += 1;
        true
    }
}

pub(crate) struct BuffInput {
    pub(super) id: String,
    tags: TagMask,
    local: LocalBonuses,
    pub(super) barrage_per_charge: Option<f64>,
    demon_loss_per_minute: Option<f64>,
    demon_cap: Option<f64>,
    cooldown_after_form: bool,
    radius: Option<f64>,
    area_per_stage: f64,
    knockback_per_stage: f64,
    innate_knockback: bool,
    glory: Option<f64>,
    uses: u16,
    duration: Option<f64>,
    interval: Option<f64>,
    delay: Option<f64>,
    remnants: bool,
    recovery: [f64; 3],
    flames: [f64; 3],
    only_flame: Option<usize>,
    cast_ms: Option<f64>,
    reservation_inc: f64,
    slow: Option<f64>,
    slower_expiry: Option<f64>,
}

impl BuffInput {
    pub fn new(
        set: &SkillStatSetRecord,
        level: &SkillLevelRecord,
        stats: &mut BTreeMap<&str, f64>,
        mut local: LocalBonuses,
        pack: &GamePack,
    ) -> Option<Self> {
        let remnants = has_ci(&set.skill_types, "GeneratesRemnants");
        let mut take = |id: &str| {
            if remnants {
                stats.remove(id).unwrap_or_default()
            } else {
                0.
            }
        };
        local.remnant_effect += take("remnant_effect_+%");
        local.pickup += take("remnant_pickup_range_+%");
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
        .map(take);
        let reservation_inc = stats
            .remove("base_reservation_efficiency_+%")
            .unwrap_or_default();
        let barrage_per_charge = stats.remove(BARRAGE_PER_CHARGE);
        let demon_loss_per_minute = stats
            .contains_key(crate::resolve::DEMON_DAMAGE)
            .then(|| stats.remove("demon_form_life_loss_per_minute_per_stack"))
            .flatten();
        let cooldown_after_form = demon_loss_per_minute.is_some()
            && level.cooldown_ms > 0
            && stats
                .remove("demon_transformation_cooldown_does_not_tick")
                .is_some();
        let stat = |id: &str| stats.get(id).copied().filter(|v| *v > 0.0);
        let radius_id = "active_skill_base_area_of_effect_radius";
        // Herald explosions store their base radius on the secondary stat set.
        let radius = stat(radius_id).or_else(|| {
            if !has_ci(&set.skill_types, "Herald") {
                return None;
            }
            pack.skill_set(&set.effect_id, 1)
                .filter(|s| s.set_index == 1)?
                .constant_stats
                .iter()
                .find_map(|(id, v)| (id == radius_id && *v > 0.0).then_some(*v))
        });
        let duration = stat("base_skill_effect_duration");
        let interval = stat("base_cooldown_modifiable_repeat_interval_ms")
            .or_else(|| stat("skill_combat_frenzy_x_ms_cooldown"))
            .or_else(|| (level.cooldown_ms > 0).then_some(f64::from(level.cooldown_ms)));
        local.cooldown += stats
            .get("base_cooldown_speed_+%")
            .copied()
            .unwrap_or_default();
        let delay = stat("curse_delay_duration_ms");
        let cast_ms =
            (can_cast(set) && level.cast_time_ms > 0).then_some(f64::from(level.cast_time_ms));
        if demon_loss_per_minute.is_none()
            && barrage_per_charge.is_none()
            && !remnants
            && local.count == 0
            && reservation_inc == 0.
            && [radius, duration, interval, delay, cast_ms]
                .iter()
                .all(Option::is_none)
        {
            return None;
        }
        Some(Self {
            id: set.effect_id.clone(),
            tags: skill_types_to_mask(&set.skill_types) | skill_elem_mask(&set.skill_types),
            local,
            barrage_per_charge,
            demon_loss_per_minute,
            demon_cap: None,
            cooldown_after_form,
            radius,
            area_per_stage: stat("wind_dancer_area_of_effect_+%_final_per_stage")
                .unwrap_or_default(),
            knockback_per_stage: stat("wind_dancer_knockback_+%_final_per_stage")
                .unwrap_or_default(),
            innate_knockback: set.implicit_stats.iter().any(|id| id == "global_knockback"),
            glory: stat("active_skill_requires_X_glory"),
            uses: level.stored_uses,
            duration,
            interval,
            delay,
            remnants,
            recovery,
            flames,
            only_flame: None,
            cast_ms,
            reservation_inc,
            slow: stats.get(SLOW).map(|v| -*v),
            slower_expiry: stats
                .get("base_temporal_chains_other_buff_time_passed_+%_to_apply")
                .map(|v| -*v),
        })
    }

    pub(super) fn bind_global(&mut self, slot: &StatSlot) -> bool {
        if self.demon_loss_per_minute.is_some() {
            match slot.stat_id.as_str() {
                "max_demon_form_stacks" if slot.value > 0. => {
                    *self.demon_cap.get_or_insert(0.) += slot.value;
                    return true;
                }
                "demon_form_has_no_max_stacks" if slot.value == 1. => {
                    self.demon_cap = Some(f64::INFINITY);
                    return true;
                }
                _ => {}
            }
        }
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

    pub(super) fn settle(
        &self,
        mods: &ModStore,
        snap: &mut StatSnapshot,
        survival: &mut Survival,
        gate: &mut crate::CoverageGate,
    ) -> BTreeMap<String, f64> {
        let tags = self.tags;
        let l = &self.local;
        let mut row = BTreeMap::new();
        let mut put = |name: &str, value| {
            row.insert(name.to_owned(), value);
        };
        if let Some(per_minute) = self.demon_loss_per_minute {
            let stacks = snap
                .vars
                .entry(crate::ScenarioVar::DemonFlameStacks)
                .or_insert(10.);
            *stacks = stacks.floor().clamp(0., self.demon_cap.unwrap_or(10.));
            let loss = per_minute * *stacks / 60.;
            put("life_loss_per_second", loss);
            survival.net_life_per_second -= loss;
            put("net_life_per_second", survival.net_life_per_second);
            gate.modeled_slots += 1;
        }
        let p = mods
            .view(TargetSel::Player, snap)
            .for_skill(&self.local.mods);
        if tags.matches(TagMask::HERALD | TagMask::ELEM, TagMask::NONE) {
            let hit = l.mods.view(TargetSel::Player, snap);
            put(
                "supported_elemental_hit_mult",
                100.0 * hit.mult(K::Damage, tags),
            );
        }
        if self.reservation_inc != 0. {
            put(
                "reservation_efficiency_mult",
                100. * p.mult_with_inc(K::ReservationEfficiency, tags, self.reservation_inc),
            );
        }
        if let Some(ms) = self.cast_ms {
            let speed = p.action_speed(tags, true);
            put("cast_speed_mult", 100. * speed);
            if speed > 0. {
                put("cast_time_seconds", ms / 1000. / speed);
            }
        }
        if let Some(base) = self.slow {
            // Curse and slow magnitude are additive. Enemy-specific resistance is downstream.
            let mult = p.mult_with_inc(K::SlowPotency, tags, l.curse_inc);
            put("slow_magnitude_pct", (base * mult).floor());
        }
        if let Some(base) = self.slower_expiry {
            put(
                "slower_expiry_pct",
                (base * (1. + l.curse_inc / 100.)).floor(),
            );
        }
        if l.no_elemental_ailments {
            put("prevent_elemental_ailments", 1.0);
        }
        if let Some(glory) = self.glory {
            put("required_glory", glory * l.glory.unwrap_or(1.0));
        }
        let stages = snap
            .var(crate::ScenarioVar::WindDancerStacks)
            .floor()
            .max(0.0);
        if l.mods.contains(K::OnHitChance) {
            for (name, kind) in [
                ("maim_chance", TagMask::MAIM),
                ("blind_chance", TagMask::BLIND),
                ("knockback_chance", TagMask::KNOCKBACK),
            ] {
                put(name, p.chance_on_hit(tags, kind));
            }
        }
        if l.mods.contains(K::BlindEffect) {
            put(
                "blind_effect_mult",
                100. * p.mult(K::BlindEffect, tags | TagMask::BLIND),
            );
        }
        if self.innate_knockback || l.mods.contains(K::KnockbackDistance) {
            if self.innate_knockback {
                put("knockback_chance", 1.);
            }
            put(
                "knockback_distance_mult",
                p.mult(K::KnockbackDistance, tags) * (100. + stages * self.knockback_per_stage),
            );
        }
        if self.radius.is_some() || l.mods.contains(K::AreaOfEffect) {
            let area = p.mult(K::AreaOfEffect, tags) * (1.0 + stages * self.area_per_stage / 100.0);
            put("area_mult", 100.0 * area);
            if let Some(base) = self.radius {
                put(
                    "radius_m",
                    (base * (area.sqrt() * 100.0).floor() / 100.0).floor() / 10.0,
                );
            }
        }
        if self.duration.is_some() || l.mods.contains(K::SkillDuration) {
            let duration = p.duration_mult(tags);
            put("duration_mult", 100.0 * duration);
            if let Some(ms) = self.duration {
                put("duration_seconds", ms * duration / 1000.0);
            }
        }
        if self.uses > 0 || l.double_uses {
            put(
                "cooldown_uses",
                f64::from(self.uses.max(1)) * if l.double_uses { 2.0 } else { 1.0 },
            );
        }
        if self.interval.is_some() || l.cooldown != 0.0 || l.mods.contains(K::CooldownRecovery) {
            let rate = p.mult_with_inc(K::CooldownRecovery, tags, l.cooldown);
            put("cooldown_recovery_mult", 100.0 * rate);
            if let Some(ms) = self.interval
                && rate > 0.0
            {
                // Demon Form only starts its cooldown when transformation ends.
                let key = if self.cooldown_after_form {
                    "cooldown_after_form_seconds"
                } else {
                    "interval_seconds"
                };
                put(key, ms / 1000.0 / rate);
            }
        }
        if self.delay.is_some() || l.mods.contains(K::CurseDelay) {
            let delay = p.mult(K::CurseDelay, tags);
            put("curse_delay_mult", 100.0 * delay);
            if let Some(ms) = self.delay {
                put("curse_delay_seconds", ms * delay / 1000.0);
            }
        }
        let mut charged_repeats = 0.;
        if let Some(per) = self.barrage_per_charge {
            let (charges, double, left) = p.charge_use(TagMask::FRENZY);
            charged_repeats = charges * per * (1. + double);
            put("expected_charges_left", left);
        }
        if self.remnants {
            let effect = p.mult_with_inc(K::RemnantEffect, tags, l.remnant_effect);
            put(
                "remnant_pickup_range_mult",
                100.0 * p.mult_with_inc(K::RemnantPickupRange, tags, l.pickup),
            );
            put("remnant_effect_mult", 100.0 * effect);
            put(
                "additional_remnant_chance_pct",
                p.base(K::AdditionalRemnantChance, tags).clamp(0.0, 100.0),
            );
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
            for (resource, base) in ["life_per_remnant", "mana_per_remnant", "ward_per_remnant"]
                .into_iter()
                .zip(self.recovery)
            {
                if base > 0. {
                    put(resource, base * amount);
                }
            }
            survival.mana_remnant_gain += self.recovery[1] * amount;
            let flame = |i| self.only_flame.is_none_or(|colour| colour == i) && self.flames[i] > 0.;
            for (i, key, pool) in [
                (0, "red_flame_life", snap.max_life),
                (1, "blue_flame_mana", snap.max_mana),
            ] {
                if flame(i) {
                    put(key, pool * self.flames[i] * amount / 100.);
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
                snap.gain_all_as[crate::DamageType::Chaos.idx()] += gain;
            }
        }
        snap.charged_repeats += charged_repeats;
        gate.modeled_slots += l.count;
        row
    }
}
