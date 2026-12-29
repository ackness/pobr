//! An event has a hit value, independent of how often the skill triggers.
use std::collections::BTreeMap;

use super::{BuffInput, K, LocalBonuses, has_ci};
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
    multiplier: f64,
}

const BLOOD: &str =
    "skill_herald_bleeding_enemies_explode_for_%_blood_loss_as_unscalable_physical_damage";
const DECAY: &str = "skill_deal_X_chaos_damage_per_decay_consumed";

type VariableDamage = (&'static str, ScenarioVar, f64);

enum Source {
    Intrinsic {
        slot: SlotKind,
        base: BaseRange,
        crit: f64,
        consumed: Option<VariableDamage>,
    },
    Weapon(f64),
    Overkill(f64, f64),
}

impl Hit {
    pub(super) fn relevant_var(&self) -> Option<ScenarioVar> {
        match self.source {
            Source::Intrinsic {
                consumed: Some((_, var, _)),
                ..
            } => Some(var),
            Source::Weapon(_) => Some(ScenarioVar::WindDancerStacks),
            _ => None,
        }
    }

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
        let mut tags = raw.hit_tags(owner, pack);
        let mut multiplier = 1.;
        let source = if has_ci(&set.implicit_stats, "always_ignite")
            && let Some(&fire) = raw
                .stats
                .get("herald_of_ash_%_overkill_damage_as_fire_attack_damage")
        {
            let threshold = stats.remove(super::OVERKILL)?;
            local.count += 2;
            Source::Overkill(threshold, fire)
        } else if let Some(base) = raw.range {
            tags |= base.source;
            stats.retain(|id, _| BaseRange::channel(id).is_none());
            Source::Intrinsic {
                slot: SlotKind::WeaponMain,
                base,
                crit: raw.level.spell_crit_pct(pack),
                consumed: None,
            }
        } else if has("Attack") && !is_no_dmg_set(Some(set)) {
            multiplier = raw.attack_multiplier?;
            let consumed = [
                (BLOOD, ScenarioVar::EnemyBloodLoss),
                (DECAY, ScenarioVar::ConsumedDecay),
            ]
            .into_iter()
            .find_map(|(id, var)| Some((id, var, *raw.stats.get(id)?)));
            // Bind the whole attack or none of it. Shield steps use the same local
            // defence snapshot and damage ranges as a selected attack.
            let mut hand = None;
            let mut ranges = Vec::new();
            for (&id, &lo) in &raw.stats {
                let Some((slot, upper, op)) = crate::rules_damage::intrinsic_attack(id) else {
                    continue;
                };
                if hand.replace(slot).is_some_and(|prior| prior != slot) {
                    return None;
                }
                let &hi = raw.stats.get(upper.as_str()).filter(|&&hi| hi >= lo)?;
                ranges.push((id, upper, op, lo, hi));
            }
            if hand.is_some() || consumed.is_some() {
                for (id, upper, op, lo, hi) in ranges {
                    stats.remove(id);
                    stats.remove(upper.as_str());
                    local.mods.add_range(&op, lo, hi, true);
                }
                Source::Intrinsic {
                    slot: hand
                        .filter(|&s| s == SlotKind::Shield)
                        .unwrap_or(SlotKind::Unknown),
                    base: BaseRange::default(),
                    crit: raw.intrinsic_crit(),
                    consumed,
                }
            } else if !has("NonWeaponAttack") {
                Source::Weapon(set.constant("wind_dancer_damage_+%_final_per_stage"))
            } else {
                return None;
            }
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
            tags,
            source,
            multiplier,
        })
    }

    // Use the same hand, input and conversion rules for event eligibility and damage.
    fn project(
        &self,
        build: &BuildSpec,
        actors: &ActorInputs,
        snap: &StatSnapshot,
        local: &super::ModStore,
        mut apply: impl FnMut(&SettledWeapon, T, crate::calc::hit::ResolvedHit),
    ) -> Result<(), VariableDamage> {
        let mut project = |hand: &SettledWeapon, ctx, mult| {
            let hit = resolve_5elem_hit(
                build,
                actors,
                snap,
                hand,
                ctx,
                self.multiplier * mult,
                Some(local),
            );
            apply(hand, ctx, hit);
        };
        match self.source {
            Source::Overkill(..) => {}
            Source::Intrinsic {
                slot,
                base,
                crit,
                consumed,
            } => {
                if slot == SlotKind::Shield && !build.has_shield() {
                    return Ok(());
                }
                let mut hand = SettledWeapon {
                    slot,
                    base_min: base.min,
                    base_max: base.max,
                    base_crit_pct: crit,
                    ..Default::default()
                };
                if let Some(input @ (_, var, factor)) = consumed {
                    let damage = snap.vars.get(&var).filter(|&&n| n > 0.).ok_or(input)? * factor;
                    if var == ScenarioVar::EnemyBloodLoss {
                        hand.unscalable_phys = damage / 100.;
                    } else {
                        hand.base_min[4] += damage;
                        hand.base_max[4] += damage;
                    }
                }
                let mut ctx = self.tags;
                if !ctx.matches(T::SECONDARY, T::NONE) {
                    ctx |= weapon_context(build, slot);
                }
                project(&hand, ctx, 1.);
            }
            Source::Weapon(per_stage) => {
                let stages = snap.var(ScenarioVar::WindDancerStacks).floor().max(0.);
                for hand in &actors.settled_weapons {
                    let weapon = weapon_context(build, hand.slot);
                    if weapon.matches(T::MARTIAL_WEAPON, T::NONE) {
                        project(hand, self.tags | weapon, 1. + per_stage * stages / 100.);
                    }
                }
            }
        }
        Ok(())
    }
}

impl BuffInput {
    // Test the possible events before applying any resistance change from this source.
    // A prior event still requires the corresponding timer in the encounter.
    pub(super) fn exposure_events(
        &self,
        build: &BuildSpec,
        actors: &ActorInputs,
        snap: &StatSnapshot,
        gate: &mut CoverageGate,
    ) -> T {
        let local = &self.local.mods;
        let mut events = T::NONE;
        if local.contains(K::ExposureDuration)
            && let Some(hit) = &self.hit
        {
            let p = actors.mods.view(TargetSel::Player, snap).for_skill(local);
            if let Source::Overkill(_, fire) = hit.source {
                if p.unscaled_ignite(build, hit.tags, fire).0 > 0. {
                    events |= T::IGNITE;
                }
            } else {
                // Missing variable damage is reported once, during final hit settlement.
                let _ = hit.project(build, actors, snap, local, |_, ctx, result| {
                    if result.hit_chance <= 0. {
                        return;
                    }
                    events |= ctx & T::WARCRY;
                    for kind in [T::IGNITE, T::SHOCK, T::FREEZE] {
                        if p.contribution(ctx, kind, result.damaging_hit) > 0.
                            && p.buildup(ctx, kind) > 0.
                        {
                            events |= kind;
                        }
                    }
                });
            }
        }
        let links = &self.local.exposure_links;
        let source = matches!(self.debuff, Some(super::debuff::Debuff::Pulses(_)))
            || links.iter().any(|(tag, ..)| events & *tag != T::NONE);
        for (tag, id, slot) in links {
            if source && events.matches(*tag, T::NONE) {
                gate.modeled_slots += 1;
            } else {
                gate.unsupported
                    .log(id, &slot.stat_id, slot.value, "unmodeled_buff_support");
            }
        }
        events
    }

    pub(in crate::calc) fn settle_hits(
        &self,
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
        if let Some(hit) = &self.hit {
            let tags = hit.tags;
            let mut eligible = [0.; 5];
            let p = actors.mods.view(TargetSel::Player, snap).for_skill(local);
            let result = hit.project(build, actors, snap, local, |hand, ctx, hit| {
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
            });
            if let Err((id, var, factor)) = result {
                let missing = var.missing();
                gate.unsupported.log(&self.id, id, factor, &missing);
                reason = Some(missing);
            } else if let Source::Intrinsic {
                consumed: Some(_), ..
            } = hit.source
            {
                gate.modeled_slots += 1;
            } else if let Source::Overkill(threshold, fire) = hit.source {
                let (dps, duration) = p.unscaled_ignite(build, tags, fire);
                row.insert("overkill_threshold_pct".into(), threshold);
                row.insert("ignite_dps_per_100_overkill".into(), dps);
                row.insert("ignite_duration_seconds".into(), duration);
                applied = true;
            }
            if applied {
                let own = local.view(TargetSel::Player, snap);
                sources = p.controls(tags, eligible, true, row);
                let affects = |key, kind| own.entries(key, tags | kind).next().is_some();
                if affects(K::ArmourBreakAmount, T::NONE)
                    || affects(K::Flag(crate::FlagId::CannotBreakArmour), T::NONE)
                {
                    row.insert(
                        "armour_break_amount".into(),
                        100. * p.armour_break_mult(tags),
                    );
                }
                if affects(K::AilmentDuration, T::FREEZE) {
                    row.insert(
                        "freeze_duration_seconds".into(),
                        p.ailment_duration(tags, T::FREEZE, snap.constants.freeze_duration),
                    );
                }
                if affects(K::Buildup, T::FREEZE)
                    || affects(K::Flag(crate::FlagId::CannotBuild), T::FREEZE)
                {
                    row.insert("freeze_buildup".into(), p.buildup(tags, T::FREEZE));
                }
            }
        }
        if applied {
            gate.modeled_slots += self.local.hit_links.len() + 2 * local.ranges.len();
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
