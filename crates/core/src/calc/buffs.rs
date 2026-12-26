//! Settle linked support modifiers in the context of their owning skill.
use std::collections::BTreeMap;

use super::{ModStore, StageOutputs, mod_store::ModEntry, skill_elem_mask, skill_types_to_mask};
use crate::resolve::has_ci;
use crate::{AggMode as M, BindingRegistry, EffectOp, ModTag, StatSlot, ValueExpr};
use crate::{GamePack, ModKey as K, SkillLevelRecord, SkillStatSetRecord, TagMask, TargetSel};

#[derive(Default)]
pub(crate) struct LocalBonuses {
    count: usize,
    area: f64,
    area_more: Option<f64>,
    hit: ModStore,
    no_elemental_ailments: bool,
    duration: Option<f64>,
    cooldown: f64,
    cooldown_more: Option<f64>,
    double_uses: bool,
    glory: Option<f64>,
    delay: Option<f64>,
    pub pickup: f64,
    pub remnant_effect: f64,
    additional: f64,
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
        distance_known: bool,
    ) -> bool {
        let has = |ty: &str| has_ci(&set.skill_types, ty);
        let id = slot.stat_id.as_str();
        let v = slot.value;
        let more = (1.0 + v / 100.0).max(0.0);
        match id {
            "base_skill_area_of_effect_+%" if has("Area") => self.area += v,
            "curse_area_of_effect_+%" if has("AppliesCurse") && has("Area") => self.area += v,
            "support_concentrated_effect_skill_area_of_effect_+%_final" if has("Area") => {
                *self.area_more.get_or_insert(1.0) *= more;
            }
            "support_ritual_curse_curse_delay_+%_final" if has("AppliesCurse") => {
                *self.delay.get_or_insert(1.0) *= more;
            }
            "support_more_duration_skill_effect_duration_+%_final"
            | "support_reduced_duration_skill_effect_duration_+%_final"
                if has("Duration") =>
            {
                *self.duration.get_or_insert(1.0) *= more;
            }
            "support_glory_required_+%_final"
                if has("Banner")
                    && set
                        .constant_stats
                        .iter()
                        .any(|(id, v)| id == "active_skill_requires_X_glory" && *v > 0.) =>
            {
                *self.glory.get_or_insert(1.0) *= more;
            }
            "base_cooldown_speed_+%_final" if has("Cooldown") || has("AffectedByCooldownRate") => {
                *self.cooldown_more.get_or_insert(1.0) *= more;
            }
            "support_double_number_of_cooldown_uses" if has("Cooldown") && v == 1.0 => {
                self.double_uses = true
            }
            "support_cooldown_reduction_cooldown_recovery_+%"
                if has("AffectedByCooldownRate") || has("Cooldown") =>
            {
                self.cooldown += v
            }
            "remnant_pickup_range_+%" if has("GeneratesRemnants") => self.pickup += v,
            "remnant_effect_+%" if has("GeneratesRemnants") => self.remnant_effect += v,
            "chance_%_to_create_additional_remnant" if has("GeneratesRemnants") => {
                self.additional += v
            }
            "cannot_inflict_elemental_ailments" if has("Hit") && v == 1.0 => {
                self.no_elemental_ailments = true
            }
            _ if has("Herald") && has("Hit") => {
                // Use the same single-slot rule and scenario predicates as an active hit.
                let Some(
                    [
                        EffectOp::Mod {
                            target: TargetSel::SupportedSkill,
                            key: K::Damage,
                            mode: M::More,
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
                if !ctx.matches(TagMask::ELEM | *req, *exc)
                    || (!distance_known
                        && tags
                            .iter()
                            .any(|t| matches!(t, ModTag::DistanceRamp { .. })))
                {
                    return false;
                }
                self.hit.add(
                    TargetSel::SupportedSkill,
                    K::Damage,
                    ModEntry {
                        skill_only: true,
                        mode: M::More,
                        val: unit.normalize(v),
                        req: *req,
                        exc: *exc,
                        tags: tags.clone(),
                    },
                );
            }
            _ => return false,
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
        if !remnants
            && local.count == 0
            && [radius, duration, interval, delay]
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
        })
    }

    pub fn settle(self, out: &mut StageOutputs) {
        let p = out
            .actors
            .mods
            .view(TargetSel::Player, &out.snapshot)
            .global();
        let tags = self.tags;
        let l = self.local;
        let row = out.buff_stats.entry(self.id).or_default();
        let mut put = |name: &str, value| {
            row.insert(name.to_owned(), value);
        };
        if tags.matches(TagMask::HERALD | TagMask::ELEM, TagMask::NONE) {
            let hit = l.hit.view(TargetSel::SupportedSkill, &out.snapshot);
            put(
                "supported_elemental_hit_mult",
                100.0 * hit.mult(K::Damage, tags),
            );
        }
        if l.no_elemental_ailments {
            put("prevent_elemental_ailments", 1.0);
        }
        if let Some(glory) = self.glory {
            put("required_glory", glory * l.glory.unwrap_or(1.0));
        }
        if self.radius.is_some() || l.area != 0.0 || l.area_more.is_some() {
            let stages = out
                .snapshot
                .var(crate::ScenarioVar::WindDancerStacks)
                .floor()
                .max(0.0);
            let area = p.mult_with_inc(K::AreaOfEffect, tags, l.area)
                * l.area_more.unwrap_or(1.0)
                * (1.0 + stages * self.area_per_stage / 100.0);
            put("area_mult", 100.0 * area);
            if let Some(base) = self.radius {
                put(
                    "radius_m",
                    (base * (area.sqrt() * 100.0).floor() / 100.0).floor() / 10.0,
                );
            }
        }
        if self.duration.is_some() || l.duration.is_some() {
            let duration = p.duration_mult(tags) * l.duration.unwrap_or(1.0);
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
        if self.interval.is_some() || l.cooldown != 0.0 || l.cooldown_more.is_some() {
            let rate = p.mult_with_inc(K::CooldownRecovery, tags, l.cooldown)
                * l.cooldown_more.unwrap_or(1.0);
            put("cooldown_recovery_mult", 100.0 * rate);
            if let Some(ms) = self.interval
                && rate > 0.0
            {
                put("interval_seconds", ms / 1000.0 / rate);
            }
        }
        if self.delay.is_some() || l.delay.is_some() {
            let delay = p.mult(K::CurseDelay, tags) * l.delay.unwrap_or(1.0);
            put("curse_delay_mult", 100.0 * delay);
            if let Some(ms) = self.delay {
                put("curse_delay_seconds", ms * delay / 1000.0);
            }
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
                (l.additional + p.base(K::AdditionalRemnantChance, tags)).clamp(0.0, 100.0),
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
