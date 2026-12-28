//! An event has a hit value, independent of how often the skill triggers.
use std::collections::BTreeMap;

use super::{BuffInput, K, LocalBonuses, has_ci, skill_types_to_mask};
use crate::calc::{
    ActorInputs, BuildSpec, FlaskReport, SettledWeapon, StatSnapshot, resolve_5elem_hit,
    weapon_context,
};
use crate::resolve::{BaseRange, UnsupLog, damage_row, is_no_dmg_set};
use crate::{
    BindingRegistry, CoverageGate, GamePack, ScenarioVar, SkillLevelRecord, SkillStatSetRecord,
    SlotKind, TagMask as T, TargetSel,
};

pub(super) struct Hit {
    tags: T,
    source: Source,
}

const BLOOD: &str =
    "skill_herald_bleeding_enemies_explode_for_%_blood_loss_as_unscalable_physical_damage";
const DECAY: &str = "skill_deal_X_chaos_damage_per_decay_consumed";

enum Source {
    Intrinsic(
        [f64; 5],
        [f64; 5],
        f64,
        Option<(&'static str, ScenarioVar, f64)>,
    ),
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
        let raw = damage_row(pack, level, quality);
        let set = raw.set?;
        if raw.effect_only(owner) {
            return None;
        }
        let mut tags = skill_types_to_mask(&owner.skill_types);
        let source = if has("NonWeaponAttack") && has("Herald") {
            let params = &raw.stats;
            if has_ci(&set.implicit_stats, "always_ignite") {
                let fire = *params.get("herald_of_ash_%_overkill_damage_as_fire_attack_damage")?;
                let threshold = stats.remove(super::OVERKILL)?;
                local.count += 2;
                Source::Overkill(threshold, fire)
            } else {
                let consumed = [
                    (BLOOD, ScenarioVar::EnemyBloodLoss),
                    (DECAY, ScenarioVar::ConsumedDecay),
                ]
                .into_iter()
                .find_map(|(id, var)| Some((id, var, *params.get(id)?)))?;
                let base = |end: &str| {
                    crate::DamageType::NAMES.map(|kind| {
                        let key = format!("main_hand_weapon_{end}_{kind}_damage");
                        params.get(key.as_str()).copied().unwrap_or_default()
                    })
                };
                Source::Intrinsic(
                    base("minimum"),
                    base("maximum"),
                    raw.level.intrinsic_crit(),
                    Some(consumed),
                )
            }
        } else if let Some(base) = raw.range {
            tags |= base.source;
            stats.retain(|id, _| BaseRange::channel(id).is_none());
            Source::Intrinsic(base.min, base.max, raw.level.spell_crit_pct(pack), None)
        } else if has("Attack") && !has("NonWeaponAttack") && !is_no_dmg_set(Some(set)) {
            Source::Weapon(
                raw.attack_multiplier?,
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
        Some(Self { tags, source })
    }
}

impl BuffInput {
    pub(in crate::calc) fn settle_hits(
        &mut self,
        build: &BuildSpec,
        actors: &ActorInputs,
        snap: &StatSnapshot,
        flasks: &mut [FlaskReport],
        row: &mut BTreeMap<String, f64>,
        gate: &mut CoverageGate,
    ) -> T {
        let mut sources = T::NONE;
        let local = &self.local.mods;
        // A per-kill reward is known even if the damage of this particular hit is not.
        local
            .view(TargetSel::Player, snap)
            .kill_charges(&self.id, flasks, row);
        let mut applied = false;
        let mut reason = None;
        if let Some(Hit { tags, source }) = self.hit.take() {
            let mut eligible = [0.; 5];
            let view = |actor| actors.mods.view(actor, snap).for_skill(local);
            let p = view(TargetSel::Player);
            let mut project = |hand: &SettledWeapon, mult: f64| {
                let ctx = if tags.matches(T::SECONDARY, T::NONE) {
                    tags
                } else {
                    tags | weapon_context(build, hand.slot)
                };
                let hit = resolve_5elem_hit(build, actors, snap, hand, ctx, mult, Some(local));
                p.on_damage(ctx, hand, &hit.dealt, row);
                let name = if hand.slot == SlotKind::WeaponOff {
                    "off_hand_avg_hit"
                } else {
                    "main_hand_avg_hit"
                };
                row.insert(name.into(), hit.avg_hit);
                for (sum, damage) in eligible.iter_mut().zip(hit.dealt.by_type()) {
                    *sum += damage;
                }
                applied = true;
            };
            match source {
                Source::Overkill(threshold, fire) => {
                    let (dps, duration) = if self.local.no_elemental_ailments {
                        (0., 0.)
                    } else {
                        p.unscaled_ignite(view(TargetSel::Enemy), build, tags, fire)
                    };
                    row.insert("overkill_threshold_pct".into(), threshold);
                    row.insert("ignite_dps_per_100_overkill".into(), dps);
                    row.insert("ignite_duration_seconds".into(), duration);
                    applied = true;
                }
                Source::Intrinsic(base_min, base_max, base_crit_pct, consumed) => {
                    let mut hand = SettledWeapon {
                        slot: if consumed.is_some() {
                            SlotKind::Unknown
                        } else {
                            SlotKind::WeaponMain
                        },
                        base_min,
                        base_max,
                        base_crit_pct,
                        ..Default::default()
                    };
                    if let Some((id, var, factor)) = consumed {
                        if let Some(&n) = snap.vars.get(&var).filter(|&&n| n > 0.) {
                            gate.modeled_slots += 1;
                            let damage = n * factor;
                            if var == ScenarioVar::EnemyBloodLoss {
                                hand.unscalable_phys = damage / 100.;
                            } else {
                                hand.base_min[4] += damage;
                                hand.base_max[4] += damage;
                            }
                        } else {
                            let missing = var.missing();
                            gate.unsupported.log(&self.id, id, factor, &missing);
                            reason = Some(missing);
                        }
                    }
                    if reason.is_none() {
                        project(&hand, 1.);
                    }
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
                let own = local.view(TargetSel::Player, snap);
                sources = p.controls(tags, eligible, !self.local.no_elemental_ailments, row);
                let affects = |key, kind| own.entries(key, tags | kind).next().is_some();
                let allowed = f64::from(!self.local.no_elemental_ailments);
                if affects(K::AilmentDuration, T::FREEZE) {
                    let can_freeze = !p.flag(crate::FlagId::CannotFreeze, tags);
                    row.insert(
                        "freeze_duration_seconds".into(),
                        allowed * f64::from(can_freeze) * p.freeze_duration(tags),
                    );
                }
                if affects(K::Buildup, T::FREEZE) || own.flag(crate::FlagId::CannotFreeze, tags) {
                    row.insert(
                        "freeze_buildup".into(),
                        allowed * p.buildup(tags, T::FREEZE),
                    );
                }
            }
        }
        if applied {
            gate.modeled_slots += self.local.hit_links.len();
        } else {
            for (id, slot) in &self.local.hit_links {
                gate.unsupported.log(
                    id,
                    &slot.stat_id,
                    slot.value,
                    reason.as_deref().unwrap_or("unmodeled_buff_support"),
                );
            }
        }
        sources
    }
}
