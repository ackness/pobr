//! An event has a hit value, independent of how often the skill triggers.
use std::collections::BTreeMap;

use super::{BuffInput, K, LocalBonuses, has_ci, skill_types_to_mask};
use crate::calc::{
    ActorInputs, BuildSpec, SettledWeapon, StatSnapshot, resolve_5elem_hit, weapon_context,
};
use crate::resolve::{UnsupLog, damage_row, is_no_dmg_set};
use crate::{
    BindingRegistry, CoverageGate, GamePack, ScenarioVar, SkillLevelRecord, SkillStatSetRecord,
    SlotKind, TagMask as T, TargetSel,
};

pub(super) struct Hit {
    tags: T,
    source: Source,
}

enum Source {
    Spell([f64; 5], [f64; 5], f64),
    Weapon(f64, f64),
    Overkill(f64, f64),
}

impl Hit {
    pub(super) fn new(
        owner: &SkillStatSetRecord,
        level: &SkillLevelRecord,
        quality: i64,
        stats: &mut BTreeMap<&str, f64>,
        local: &mut LocalBonuses,
        pack: &GamePack,
        registry: &BindingRegistry,
    ) -> Option<Self> {
        let has = |tag| has_ci(&owner.skill_types, tag);
        if !has("Hit") {
            return None;
        }
        let raw = damage_row(pack, level);
        let set = raw.set?;
        let source = if stats.contains_key(super::OVERKILL) {
            let secondary = pack.skill_set(&owner.effect_id, 1)?;
            let lv = pack.find_skill_level(&owner.effect_id, 1, level.level)?;
            let parameters = crate::resolve::buff_stats(secondary, lv, quality);
            let fire = *parameters.get("herald_of_ash_%_overkill_damage_as_fire_attack_damage")?;
            if !has_ci(&secondary.implicit_stats, "always_ignite") {
                return None;
            }
            local.count += 2;
            Source::Overkill(stats.remove(super::OVERKILL)?, fire)
        } else if raw.spell_max.iter().any(|&v| v > 0.) {
            stats.retain(|id, _| crate::resolve::spell_channel(id).is_none());
            Source::Spell(
                raw.spell_min,
                raw.spell_max,
                f64::from(raw.level.spell_crit_chance.unwrap_or(0)) / 100.,
            )
        } else if has("Attack") && !has("NonWeaponAttack") && !is_no_dmg_set(Some(set)) {
            Source::Weapon(
                raw.level.attack_multiplier()?,
                set.constant("wind_dancer_damage_+%_final_per_stage"),
            )
        } else {
            return None;
        };
        let native = set
            .constant_stats
            .iter()
            .map(|(id, v)| (id, *v))
            .chain(set.implicit_stats.iter().map(|id| (id, 1.)));
        for (id, value) in native {
            let Some(ops) = registry.single_ops(id) else {
                continue;
            };
            let value = stats.get(id.as_str()).copied().unwrap_or(value);
            if local.bind_ops(owner, pack, &ops, value, false, true)
                && stats.remove(id.as_str()).is_some()
            {
                local.count += 1;
            }
        }
        Some(Self {
            tags: skill_types_to_mask(&owner.skill_types),
            source,
        })
    }
}

impl BuffInput {
    pub(in crate::calc) fn settle_hits(
        self,
        build: &BuildSpec,
        actors: &ActorInputs,
        snap: &StatSnapshot,
        row: &mut BTreeMap<String, f64>,
        gate: &mut CoverageGate,
    ) -> T {
        let mut sources = T::NONE;
        let local = &self.local.mods;
        let mut applied = false;
        if let Some(Hit { tags, source }) = self.hit {
            let mut eligible = [0.; 5];
            let mut project = |hand: &SettledWeapon, mult: f64| {
                let ctx = tags | weapon_context(build, hand.slot);
                let hit = resolve_5elem_hit(build, actors, snap, hand, ctx, mult, Some(local));
                actors
                    .mods
                    .view(TargetSel::Player, snap)
                    .for_skill(local)
                    .on_damage(ctx, hand, hit.dealt, row);
                let name = if hand.slot == SlotKind::WeaponOff {
                    "off_hand_avg_hit"
                } else {
                    "main_hand_avg_hit"
                };
                row.insert(name.into(), hit.avg_hit);
                for (sum, damage) in eligible.iter_mut().zip(hit.damaging_hit) {
                    *sum += damage;
                }
                applied = true;
            };
            match source {
                Source::Overkill(threshold, fire) => {
                    let view = |actor| actors.mods.view(actor, snap).for_skill(local);
                    let (dps, duration) = if self.local.no_elemental_ailments {
                        (0., 0.)
                    } else {
                        view(TargetSel::Player).unscaled_ignite(
                            view(TargetSel::Enemy),
                            build,
                            tags,
                            fire,
                        )
                    };
                    row.insert("overkill_threshold_pct".into(), threshold);
                    row.insert("ignite_dps_per_100_overkill".into(), dps);
                    row.insert("ignite_duration_seconds".into(), duration);
                    applied = true;
                }
                Source::Spell(base_min, base_max, base_crit_pct) => {
                    let hand = SettledWeapon {
                        slot: SlotKind::WeaponMain,
                        base_min,
                        base_max,
                        base_crit_pct,
                        ..Default::default()
                    };
                    project(&hand, 1.);
                }
                Source::Weapon(mult, per_stage) => {
                    let stages = snap.var(ScenarioVar::WindDancerStacks).floor().max(0.);
                    for hand in &actors.settled_weapons {
                        if weapon_context(build, hand.slot).matches(T::MARTIAL_WEAPON, T::NONE) {
                            project(hand, mult * (1. + per_stage * stages / 100.));
                        }
                    }
                }
            }
            if applied {
                let p = actors.mods.view(TargetSel::Player, snap).for_skill(local);
                let own = local.view(TargetSel::Player, snap);
                sources = p.controls(tags, eligible, !self.local.no_elemental_ailments, row);
                let affects = |key, kind| own.entries(key, tags | kind).next().is_some();
                let allowed = f64::from(!self.local.no_elemental_ailments);
                if affects(K::Buildup, T::FREEZE) || own.flag(crate::FlagId::CannotFreeze, tags) {
                    row.insert(
                        "freeze_buildup".into(),
                        allowed * p.buildup(tags, T::FREEZE),
                    );
                }
                if affects(K::AilmentEffect, T::CHILL) {
                    row.insert(
                        "chill_effect_mult".into(),
                        allowed * 100. * p.mult(K::AilmentEffect, tags | T::CHILL),
                    );
                }
            }
        }
        if applied {
            gate.modeled_slots += self.local.hit_links.len();
        } else {
            for (id, slot) in self.local.hit_links {
                gate.unsupported
                    .log(id, &slot.stat_id, slot.value, "unmodeled_buff_support");
            }
        }
        sources
    }
}
