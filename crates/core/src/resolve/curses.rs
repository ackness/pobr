//! An equipped curse can still supply local stats when it cannot affect this enemy.
use std::collections::BTreeMap;

use super::{
    LocalBonuses, ResolveCtx, UnsupLog, buff_grants::buff_stat_body, curse_limit, global_slot,
    has_ci, packet_sum,
};
use crate::{
    ConditionKey as C, ScenarioInput, ScenarioVar as V, SkillStatSetRecord as Skill, StatSlot,
};

pub(super) struct Curses {
    effect: f64,
    infinite: bool,
    half_expired: f64,
    limit: usize,
    used: usize,
    active: usize,
}

pub(super) struct Curse {
    applies: bool,
    ignores_limit: bool,
    multiplier: f64,
}

const LEVEL_LIMIT: &str = "skill_curses_cannot_apply_to_targets_above_level";
const EFFECT: &str = "curse_effect_+%";

impl Curses {
    pub(super) fn new(ctx: &mut ResolveCtx<'_>, has_curse: bool) -> Self {
        let infinite = packet_sum(&ctx.out.packets, "curses_never_expire") > 0.;
        let half_expired = packet_sum(
            &ctx.out.packets,
            "while_curse_is_50%_expired_curse_effect_+%",
        );
        let (effect, limit) = if has_curse {
            let effect = ctx.strip_sum(EFFECT);
            let limit = curse_limit(
                packet_sum(&ctx.out.packets, "number_of_additional_curses_allowed"),
                packet_sum(&ctx.out.packets, "keystone_hex_master") > 0.,
            );
            (effect, limit)
        } else {
            // Leave modifiers unclaimed if a missing target could have supplied a curse.
            let active = &ctx.out.active_buffs;
            if ctx
                .out
                .meta_links
                .keys()
                .all(|t| active.iter().any(|(e, _)| e == t))
                && active.iter().all(|(e, _)| ctx.pack.buff_set(e).is_some())
            {
                ctx.strip_sum(EFFECT);
            }
            (0., 1)
        };
        Self {
            effect,
            limit,
            infinite,
            half_expired,
            used: 0,
            active: 0,
        }
    }

    pub(super) fn prepare(
        &self,
        target: &ScenarioInput,
        skill: &Skill,
        local: &mut LocalBonuses,
        stats: &mut BTreeMap<&str, f64>,
        support: f64,
        aura: Option<(f64, f64)>,
    ) -> Curse {
        let limit = stats.remove(LEVEL_LIMIT).unwrap_or_default();
        let outside =
            local.ground.is_some() && target.conditions.contains(&C::EnemyOutsideCursedGround);
        let above_level = limit > 0. && target.enemy_level.is_some_and(|l| f64::from(l) > limit);
        let ignores_limit = local.ignores_curse_limit;
        let applies = (ignores_limit || self.used < self.limit) && !outside && !above_level;

        local.curse_inc = self.effect + support + stats.remove(EFFECT).unwrap_or_default();
        if is_expiring_enemy_curse(target, skill, aura.is_some(), self.infinite, applies) {
            local.curse_inc += self.half_expired;
        }
        if let Some((effect, radius)) = aura {
            local.curse_inc += effect;
            if radius != 0. {
                *stats
                    .entry("active_skill_base_area_of_effect_radius")
                    .or_default() += radius;
            }
        }
        Curse {
            applies,
            ignores_limit,
            multiplier: local.curse_mult(&target.conditions),
        }
    }

    pub(super) fn apply(
        &mut self,
        ctx: &mut ResolveCtx<'_>,
        source: &str,
        curse: Curse,
        stats: BTreeMap<&str, f64>,
        slots: &mut Vec<StatSlot>,
    ) -> bool {
        if !curse.applies {
            return false;
        }
        // Limit-free curses still count as active for per-curse effects.
        self.used += usize::from(!curse.ignores_limit);
        self.active += 1;
        let target = &mut ctx.out.scenario;
        target.conditions.insert(C::EnemyCursedByYou);
        let count = target.vars.entry(V::CursesOnEnemy).or_default();
        *count = count.max(self.active as f64);
        let damage_known = target.enemy_hit().is_some();
        for (id, value) in stats.into_iter().filter(|(_, v)| *v != 0.) {
            let amount = (value * curse.multiplier).round();
            match effect(id) {
                Some(Effect::Resistances(range)) => {
                    for resist in &mut target.enemy_resists[range] {
                        *resist += amount;
                    }
                }
                Some(Effect::Damage) if damage_known => {
                    slots.push(global_slot("enemy_damage_+%_final_from_curse", amount));
                }
                Some(Effect::Expiry) => slots.push(global_slot(id, amount)),
                Some(Effect::Armour) => {
                    target.enemy_armour = target.enemy_armour.map(|a| (a - amount.max(0.)).max(0.));
                }
                Some(Effect::Local) => {}
                _ if id == "active_skill_base_area_of_effect_radius"
                    || id.starts_with("movement_speed_") => {}
                _ => ctx.unsup.unbound(source, id, value, "unmodeled_curse_stat"),
            }
        }
        true
    }
}

fn is_expiring_enemy_curse(
    scenario: &ScenarioInput,
    ss: &Skill,
    has_aura_link: bool,
    has_infinite_curses: bool,
    curse_applies: bool,
) -> bool {
    let expiring = !has_aura_link
        && !has_ci(&ss.skill_types, "Aura")
        && !ss.implicit_stats.iter().any(|s| s == "curse_apply_as_aura")
        && !has_infinite_curses;
    let enemy_cursed = curse_applies
        || scenario.conditions.contains(&C::EnemyCursed)
        || scenario.conditions.contains(&C::EnemyCursedByYou)
        || scenario
            .vars
            .get(&V::CursesOnEnemy)
            .copied()
            .unwrap_or_default()
            >= 1.;
    expiring && enemy_cursed && scenario.conditions.contains(&C::CurseHalfExpired)
}

/// A detached cast retains its own costs and timing while the aura owns these stats.
pub(super) fn owns_stat(id: &str) -> bool {
    matches!(id, EFFECT | LEVEL_LIMIT) || effect(id).is_some()
}

enum Effect {
    Resistances(std::ops::RangeInclusive<usize>),
    Damage,
    Expiry,
    Armour,
    Local,
}

fn effect(id: &str) -> Option<Effect> {
    Some(match buff_stat_body(id) {
        Some("all_elements_resistance_%") => Effect::Resistances(1..=3),
        Some("fire_damage_resistance_%") => Effect::Resistances(1..=1),
        Some("cold_damage_resistance_%") => Effect::Resistances(2..=2),
        Some("lightning_damage_resistance_%") => Effect::Resistances(3..=3),
        Some("chaos_damage_resistance_%") => Effect::Resistances(4..=4),
        Some("damage_+%_final") => Effect::Damage,
        _ => match id {
            "base_temporal_chains_other_buff_time_passed_+%_to_apply" => Effect::Expiry,
            "base_skill_buff_total_armour_-_to_grant" => Effect::Armour,
            "curse_delay_duration_ms"
            | "base_skill_debuff_action_speed_+%_final_to_inflict"
            | "curse_repulsion_applies_X_fragility"
            | "repulsion_curse_when_detonated_prevent_curse_for_X_ms" => Effect::Local,
            _ => return None,
        },
    })
}
