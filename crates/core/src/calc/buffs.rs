//! Settle linked support modifiers in the context of their owning skill.
use std::collections::BTreeMap;

use super::{ModStore, StageOutputs, mod_store::ModEntry, skill_elem_mask, skill_types_to_mask};
use crate::resolve::has_ci;
use crate::{AggMode as M, BindingRegistry, EffectOp, ModTag, StatSlot, ValueExpr};
use crate::{GamePack, ModKey as K, SkillLevelRecord, SkillStatSetRecord, TagMask, TargetSel};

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
    pub remnant_effect: f64,
    pub pickup: f64,
    pub curse_inc: f64,
    pub expired: bool,
}

impl LocalBonuses {
    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    /// A delayed potency roll affects only the remnants from this link.
    pub fn bind_delay(&mut self, slots: &mut Vec<StatSlot>, age_ms: f64) {
        let find = |id| slots.iter().find(|s| s.stat_id == id).map(|s| s.value);
        if let (Some(delay), Some(value)) = (find("remnant_delay_X_ms"), find("remnant_effect_+%"))
            && delay > 0.
        {
            if age_ms >= delay {
                self.remnant_effect += value;
            }
            self.count += 2;
            slots.retain(|s| {
                !matches!(
                    s.stat_id.as_str(),
                    "remnant_delay_X_ms" | "remnant_effect_+%"
                )
            });
        }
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
                    (K::SlowPotency, M::Inc) => {
                        has("AppliesCurse")
                            && pack
                                .skill_level_slice(&set.effect_id, 0)
                                .first()
                                .is_some_and(|lv| lv.level_stats.iter().any(|(id, _)| id == SLOW))
                    }
                    (K::AdditionalRemnantChance | K::DuplicateRemnantPickupChance, M::Base)
                    | (K::RemnantPickupRange, M::Inc | M::More) => has("GeneratesRemnants"),
                    (K::Damage, M::More) => {
                        has("Hit") && has("Herald") && ctx.matches(TagMask::ELEM, TagMask::NONE)
                    }
                    _ => false,
                };
                if !applies
                    || !ctx.matches(*req, *exc)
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
    id: String,
    tags: TagMask,
    local: LocalBonuses,
    radius: Option<f64>,
    area_per_stage: f64,
    glory: Option<f64>,
    uses: u16,
    duration: Option<f64>,
    interval: Option<f64>,
    delay: Option<f64>,
    remnants: bool,
    mana: Option<f64>,
    cast_ms: Option<f64>,
    slow: Option<f64>,
    slower_expiry: Option<f64>,
}

impl BuffInput {
    pub fn new(
        set: &SkillStatSetRecord,
        level: &SkillLevelRecord,
        stats: &BTreeMap<&str, f64>,
        mut local: LocalBonuses,
        pack: &GamePack,
    ) -> Option<Self> {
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
        let remnants = has_ci(&set.skill_types, "GeneratesRemnants");
        let cast_ms =
            (can_cast(set) && level.cast_time_ms > 0).then_some(f64::from(level.cast_time_ms));
        if !remnants
            && local.count == 0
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
            radius,
            area_per_stage: stat("wind_dancer_area_of_effect_+%_final_per_stage")
                .unwrap_or_default(),
            glory: stat("active_skill_requires_X_glory"),
            uses: level.stored_uses,
            duration,
            interval,
            delay,
            remnants,
            mana: stat("mana_remnants_mana_gain_per_globe"),
            cast_ms,
            slow: stats.get(SLOW).map(|v| -*v),
            slower_expiry: stats
                .get("base_temporal_chains_other_buff_time_passed_+%_to_apply")
                .map(|v| -*v),
        })
    }

    pub fn settle(self, out: &mut StageOutputs) {
        let p = out
            .actors
            .mods
            .view(TargetSel::Player, &out.snapshot)
            .for_skill(&self.local.mods);
        let tags = self.tags;
        let l = &self.local;
        let row = out.buff_stats.entry(self.id).or_default();
        let mut put = |name: &str, value| {
            row.insert(name.to_owned(), value);
        };
        if tags.matches(TagMask::HERALD | TagMask::ELEM, TagMask::NONE) {
            let hit = l.mods.view(TargetSel::Player, &out.snapshot);
            put(
                "supported_elemental_hit_mult",
                100.0 * hit.mult(K::Damage, tags),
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
        if self.radius.is_some() || l.mods.contains(K::AreaOfEffect) {
            let stages = out
                .snapshot
                .var(crate::ScenarioVar::WindDancerStacks)
                .floor()
                .max(0.0);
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
                put("interval_seconds", ms / 1000.0 / rate);
            }
        }
        if self.delay.is_some() || l.mods.contains(K::CurseDelay) {
            let delay = p.mult(K::CurseDelay, tags);
            put("curse_delay_mult", 100.0 * delay);
            if let Some(ms) = self.delay {
                put("curse_delay_seconds", ms * delay / 1000.0);
            }
        }
        if self.remnants {
            let effect = if l.expired {
                0.
            } else {
                p.mult_with_inc(K::RemnantEffect, tags, l.remnant_effect)
            };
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
            if let Some(mana) = self.mana {
                put("mana_per_remnant", mana * effect);
                out.survival.mana_remnant_gain +=
                    mana * (effect - out.survival.remnant_effect_mult / 100.0);
            }
        }
        out.resolved.coverage_gate.modeled_slots += l.count;
    }
}
