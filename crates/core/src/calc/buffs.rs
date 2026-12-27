//! Settle linked support modifiers in the context of their owning skill.
use std::collections::BTreeMap;

use super::{ModStore, StatSnapshot, skill_elem_mask, skill_types_to_mask, survival::Survival};
use crate::StatSlot;
use crate::plugins::companions::CompanionPack;
use crate::resolve::{UnsupLog, has_ci};
use crate::{GamePack, ModKey as K, SkillLevelRecord, SkillStatSetRecord, TagMask, TargetSel};

const BARRAGE_PER_CHARGE: &str = "empower_barrage_number_of_barrage_repeats_per_frenzy_charge";
const OVERKILL: &str = "herald_of_ash_overkill_threshold_%";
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

const SHARE: &str = "support_loyalty_parent_damage_takes_%_from_companion_life";
const RECOUP: &str = "loyalty_%_of_redirected_damage_recouped_as_life_for_owner";

#[derive(Default)]
pub(crate) struct LocalBonuses {
    count: usize,
    mods: ModStore,
    hit_links: Vec<(String, StatSlot)>,
    no_elemental_ailments: bool,
    cooldown: f64,
    added_cooldown: bool,
    cost_multiplier: Option<f64>,
    death_delay: f64,
    share: f64,
    recoup: f64,
    remnant_effect: f64,
    pickup: f64,
    pub curse_inc: f64,
    pub ground: Option<links::Ground>,
    remnant_delay: f64,
    shared: bool,
}

mod hits;
mod links;

pub(crate) struct BuffInput {
    pub(super) id: String,
    hit: Option<hits::Hit>,
    pub(super) pack: Option<CompanionPack>,
    tags: TagMask,
    local: LocalBonuses,
    pub(super) barrage_per_charge: Option<f64>,
    pub(super) charge_interval: Option<f64>,
    grant: Option<TagMask>,
    demon_loss_per_minute: Option<f64>,
    demon_cap: Option<f64>,
    cooldown_after_form: bool,
    radius: Option<f64>,
    area_per_stage: f64,
    knockback_per_stage: f64,
    innate_knockback: bool,
    uses: u16,
    costs: Option<super::skill::SkillCosts>,
    duration: Option<f64>,
    interval: Option<f64>,
    delay: Option<f64>,
    remnants: bool,
    recovery: [f64; 3],
    flames: [f64; 3],
    only_flame: Option<usize>,
    cast_ms: Option<f64>,
    movement: Option<f64>,
    reservation_inc: f64,
    slow: Option<f64>,
    slower_expiry: Option<f64>,
}

impl BuffInput {
    pub fn new(
        set: &SkillStatSetRecord,
        level: &SkillLevelRecord,
        quality: i64,
        stats: &mut BTreeMap<&str, f64>,
        mut local: LocalBonuses,
        pack: &GamePack,
        registry: &crate::BindingRegistry,
    ) -> Option<Self> {
        let companions = CompanionPack::from_grant(set, stats, level.level, pack);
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
        let charge_interval = stats.remove("consume_frenzy_power_and_endurance_charge_every_x_ms");
        let grant = super::charges::grant_kind(set, pack);
        if grant == Some(TagMask::ENDURANCE) {
            stats.remove("igneous_shield_gain_endurance_charge_on_block");
        }
        let demon_loss_per_minute = stats
            .contains_key(crate::resolve::DEMON_DAMAGE)
            .then(|| stats.remove("demon_form_life_loss_per_minute_per_stack"))
            .flatten();
        let cooldown_after_form = demon_loss_per_minute.is_some()
            && level.cooldown_ms > 0
            && stats
                .remove("demon_transformation_cooldown_does_not_tick")
                .is_some();
        let costs = level.has_cost().then(|| {
            let mut costs = level.costs();
            stats.retain(|id, v| !costs.bind(id, *v));
            costs
        });
        let hit = hits::Hit::new(set, level, quality, stats, &mut local, pack, registry);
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
        if companions.is_none()
            && demon_loss_per_minute.is_none()
            && barrage_per_charge.is_none()
            && charge_interval.is_none()
            && grant.is_none()
            && !remnants
            && !level.has_cost()
            && local.is_empty()
            && hit.is_none()
            && reservation_inc == 0.
            && [radius, duration, interval, delay, cast_ms]
                .iter()
                .all(Option::is_none)
        {
            return None;
        }
        Some(Self {
            id: set.effect_id.clone(),
            hit,
            pack: companions,
            tags: skill_types_to_mask(&set.skill_types) | skill_elem_mask(&set.skill_types),
            local,
            barrage_per_charge,
            charge_interval,
            grant,
            demon_loss_per_minute,
            demon_cap: None,
            cooldown_after_form,
            radius,
            area_per_stage: stat("wind_dancer_area_of_effect_+%_final_per_stage")
                .unwrap_or_default(),
            knockback_per_stage: stat("wind_dancer_knockback_+%_final_per_stage")
                .unwrap_or_default(),
            innate_knockback: set.implicit_stats.iter().any(|id| id == "global_knockback"),
            uses: level.stored_uses,
            costs,
            duration,
            interval,
            delay,
            remnants,
            recovery,
            flames,
            only_flame: None,
            cast_ms,
            movement: has_ci(&set.skill_types, "UsableWhileMoving").then(|| {
                stats
                    .get(super::ACTION_MOVEMENT)
                    .copied()
                    .unwrap_or_default()
            }),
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

    // One fraction is shared by the eligible pack. Never add fractions from multiple links.
    pub(super) fn hit_share(
        buffs: &[Self],
        mods: &ModStore,
        snap: &StatSnapshot,
        gate: &mut crate::CoverageGate,
    ) -> (f64, f64) {
        let eligible = || buffs.iter().filter(|b| b.local.share > 0.);
        let Some(buff) = eligible().next() else {
            return (0., 0.);
        };
        if let Some(group) = &buff.pack
            && eligible().nth(1).is_none()
        {
            let view = mods
                .view(TargetSel::Minion, snap)
                .for_skill(&buff.local.mods);
            let missing = snap
                .var(crate::ScenarioVar::MissingCompanionLifePct)
                .clamp(0., 100.);
            let capacity = group.member.max_life(view, CompanionPack::ATTACK)
                * group.size
                * (1. - missing / 100.);
            gate.modeled_slots += 1;
            return (buff.local.share, capacity);
        }
        for b in eligible() {
            gate.unsupported.log(
                &b.id,
                SHARE,
                b.local.share * 100.,
                "ambiguous_companion_redirect",
            );
        }
        (0., 0.)
    }

    pub(super) fn settle(
        &self,
        mods: &ModStore,
        snap: &mut StatSnapshot,
        survival: &mut Survival,
        gate: &mut crate::CoverageGate,
        order: Option<crate::plugins::companions::PackOrder>,
        primary: bool,
    ) -> BTreeMap<String, f64> {
        let tags = self.tags;
        let l = &self.local;
        let mut row = BTreeMap::new();
        let mut put = |name: &str, value| {
            row.insert(name.to_owned(), value);
        };
        if let Some(group) = &self.pack {
            let view = mods.view(TargetSel::Minion, snap);
            let mv = if primary {
                view
            } else {
                view.for_skill(&l.mods)
            };
            let ctx = CompanionPack::ATTACK;
            let attacking = order.is_none_or(|o| o.attacks);
            let bonus = order.map_or(1., |o| o.damage);
            put("pack_size", group.size);
            put("pack_summon_span", group.span);
            put("pack_attackers", if attacking { group.size } else { 0. });
            put("pack_damage_mult", 100. * bonus * mv.mult(K::Damage, ctx));
            put(
                "pack_damage_taken_mult",
                100. * mv.mult(K::DamageTaken, ctx),
            );
            put("minion_max_life", group.member.max_life(mv, ctx));
            put(
                "minion_elem_resist",
                group.member.elemental_resistance(mv, ctx),
            );
            put(
                "minion_aps",
                if attacking {
                    group.member.base_aps * mv.mult(K::Speed, ctx)
                } else {
                    0.
                },
            );
            if group.revival_speed > -100. {
                // One death with an idle revival timer. Subsequent deaths share that timer.
                put(
                    "pack_first_revive",
                    l.death_delay + 8. / (1. + group.revival_speed / 100.),
                );
            }
            if l.share > 0.
                && let Some(n) = survival.companion_hit_taken
            {
                put("companion_hit_taken", n);
                if l.recoup > 0. {
                    put("companion_life_recoup", n * l.recoup);
                    gate.modeled_slots += 1;
                }
            } else if l.recoup > 0. {
                gate.unsupported
                    .log(&self.id, RECOUP, 100. * l.recoup, "missing_companion_hit");
            }
            gate.modeled_slots += 3;
        }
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
        if let Some(costs) = &self.costs {
            let cost = p.costs(
                tags,
                costs,
                l.cost_multiplier.unwrap_or(1.),
                None,
                &self.id,
                gate,
            );
            for (key, value) in cost {
                put(&key, value);
            }
        }
        if self.reservation_inc != 0. {
            put(
                "reservation_efficiency_mult",
                100. * p.mult_with_inc(K::ReservationEfficiency, tags, self.reservation_inc),
            );
        }
        if let Some(change) = self.movement {
            put(
                "opening_movement_speed_pct",
                p.opening_speed(tags, survival.movement_speed, change),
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
        if let Some(tag) = self.grant {
            p.grant_charges(tag, 1., "per_trigger", &mut put);
            gate.modeled_slots += 1;
        }
        if let Some(ms) = self.charge_interval {
            put("charge_drain_seconds", ms / 1000.);
            put("expected_charge_drain", p.charge_drain());
            gate.modeled_slots += 1;
        }
        p.glory(tags, &mut put);
        let exposures = (l.mods.contains(K::ExposureDuration)
            || l.mods.contains(K::BannerExposure))
        .then(|| p.exposures(tags, [0.; 5], &mut put));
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
                put("radius_m", super::area_radius(base, area));
            }
        }
        if self.duration.is_some() || l.mods.contains(K::SkillDuration) {
            let duration = p.duration_mult(tags);
            put("duration_mult", 100.0 * duration);
            if let Some(ms) = self.duration {
                put("duration_seconds", ms * duration / 1000.0);
            }
        }
        let cooldown = p.cooldown(tags, self.interval, self.uses, l.cooldown);
        if cooldown.uses > 0. {
            put("cooldown_uses", cooldown.uses);
        }
        if self.interval.is_some()
            || cooldown.uses > 0.
            || l.cooldown != 0.
            || l.mods.contains(K::CooldownRecovery)
        {
            put("cooldown_recovery_mult", 100. * cooldown.recovery);
        }
        if let Some(seconds) = cooldown.seconds {
            let key = if self.cooldown_after_form {
                "cooldown_after_form_seconds"
            } else {
                "interval_seconds"
            };
            put(key, seconds);
        }
        if let Some(ground) = &l.ground {
            put("curse_zone_limit", ground.limit);
            if let Some((max, seconds)) = ground.spawns {
                put("spawn_limit", max * ground.limit);
                put("spawn_interval_seconds", seconds);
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
        if let Some(exposures) = exposures {
            snap.exposures = exposures;
        }
        snap.charged_repeats += charged_repeats;
        gate.modeled_slots += l.count;
        row
    }
}
