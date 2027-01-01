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
    detonates: bool,
    variable_attack_time: bool,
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
    IgnitedGround {
        min: f64,
        max: f64,
        spread_radius: f64,
    },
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
        let fire_idx = crate::DamageType::Fire.idx();
        let ignited_ground = super::links::is_ignited_ground_set(owner)
            && raw.range.is_some_and(super::links::is_ignited_ground_range);
        if raw.effect_only(owner) && !ignited_ground {
            return None;
        }
        let mut tags = raw.hit_tags(owner, pack);
        let mut multiplier = 1.;
        let source = if ignited_ground {
            let base = raw.range?;
            tags |= base.source;
            stats.retain(|id, _| BaseRange::channel(id).is_none());
            local.count += 2;
            let spread_radius = stats
                .remove("flamewalker_ignite_proliferation_radius")
                .unwrap_or_else(|| owner.constant("flamewalker_ignite_proliferation_radius"));
            if spread_radius > 0. {
                local.count += 1;
            }
            Source::IgnitedGround {
                min: base.min[fire_idx],
                max: base.max[fire_idx],
                spread_radius,
            }
        } else if has_ci(&set.implicit_stats, "always_ignite")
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
                    local
                        .mods
                        .add_range(crate::TargetSel::Player, &op, lo, hi, true);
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
            .map(|(id, v)| (id, Some(*v)))
            .chain(set.implicit_stats.iter().map(|id| (id, Some(1.))))
            .chain(set.quality_stats.iter().map(|(id, _)| (id, None)));
        for (id, fallback) in native {
            let Some(value) = stats.get(id.as_str()).copied().or(fallback) else {
                continue;
            };
            let Some(ops) = registry.single_ops(id) else {
                continue;
            };
            if local.bind_ops(owner, pack, &ops, value, false, true)
                && stats.remove(id.as_str()).is_some()
            {
                local.count += 1;
            }
        }
        Some(Self {
            detonates: raw.detonates(owner, pack),
            variable_attack_time: super::variable_attack_time(owner),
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
        let mut emit = |hand: &SettledWeapon, ctx, mult| {
            let hit = resolve_5elem_hit(
                build,
                actors,
                snap,
                hand,
                (ctx, self.multiplier * mult),
                Some(local),
                None,
            );
            apply(hand, ctx, hit);
        };
        match self.source {
            Source::Overkill(..) | Source::IgnitedGround { .. } => {}
            Source::Intrinsic {
                slot,
                base,
                crit,
                consumed,
            } => {
                if let Some((hand, ctx)) =
                    self.intrinsic_hand(build, snap, slot, base, crit, consumed)?
                {
                    emit(&hand, ctx, 1.);
                }
            }
            Source::Weapon(per_stage) => {
                self.project_weapon_hands(build, actors, snap, per_stage, &mut emit);
            }
        }
        Ok(())
    }

    fn intrinsic_hand(
        &self,
        build: &BuildSpec,
        snap: &StatSnapshot,
        slot: SlotKind,
        base: BaseRange,
        crit: f64,
        consumed: Option<VariableDamage>,
    ) -> Result<Option<(SettledWeapon, T)>, VariableDamage> {
        if slot == SlotKind::Shield && !build.has_shield() {
            return Ok(None);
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
        Ok(Some((hand, ctx)))
    }

    fn project_weapon_hands(
        &self,
        build: &BuildSpec,
        actors: &ActorInputs,
        snap: &StatSnapshot,
        per_stage: f64,
        emit: &mut impl FnMut(&SettledWeapon, T, f64),
    ) {
        let stages = snap.var(ScenarioVar::WindDancerStacks).floor().max(0.);
        let mult = 1. + per_stage * stages / 100.;
        for hand in &actors.settled_weapons {
            let weapon = weapon_context(build, hand.slot);
            if weapon.matches(T::MARTIAL_WEAPON, T::NONE) {
                emit(hand, self.tags | weapon, mult);
            }
        }
    }

    fn exposure_events(
        &self,
        build: &BuildSpec,
        actors: &ActorInputs,
        snap: &StatSnapshot,
        local: &super::ModStore,
    ) -> T {
        let p = actors.mods.view(TargetSel::Player, snap).for_skill(local);
        if let Source::Overkill(_, fire) = self.source {
            return if p.unscaled_ignite(build, self.tags, fire).0 > 0. {
                T::IGNITE
            } else {
                T::NONE
            };
        }
        if let Source::IgnitedGround { min, max, .. } = self.source {
            let fire = (min + max)
                * 0.5
                * p.mult(
                    K::Damage,
                    self.tags | T::damage_ctx(crate::DamageType::Fire),
                );
            return if p.unscaled_ignite(build, self.tags, fire).0 > 0. {
                T::IGNITE
            } else {
                T::NONE
            };
        }
        let mut events = T::NONE;
        // Missing variable damage is reported once, during final hit settlement.
        let _ = self.project(build, actors, snap, local, |_, ctx, result| {
            events |= hit_ailment_events(p, ctx, &result);
        });
        events
    }
}

struct ProjectedHand {
    ctx: T,
    local_bleed: f64,
    local_ignite_spread_dm: f64,
    hit: crate::calc::hit::ResolvedHit,
}

pub(in crate::calc) fn can_inflict_ailment(
    p: crate::calc::ModView<'_>,
    ctx: T,
    kind: T,
    hit: &crate::calc::hit::ResolvedHit,
) -> bool {
    if hit.hit_chance <= 0.
        || p.flag(crate::FlagId::CannotBuild, ctx | kind.ailment_ctx())
        || p.contribution(ctx, kind, hit.damaging_hit) <= 0.
    {
        return false;
    }
    let dot_dt = match kind {
        T::IGNITE if p.flag(crate::FlagId::IgniteDealsChaos, ctx) => Some(crate::DamageType::Chaos),
        T::IGNITE => Some(crate::DamageType::Fire),
        T::BLEED => Some(crate::DamageType::Physical),
        T::POISON => Some(crate::DamageType::Chaos),
        _ => None,
    };
    dot_dt.is_none_or(|dt| {
        !p.flag(crate::FlagId::DealNoDot, ctx)
            && !p.prohibited_damage(ctx).intersects(T::damage_ctx(dt))
    })
}

fn ailment_mult(p: crate::calc::ModView<'_>, snap: &StatSnapshot, ctx: T, kind: T) -> f64 {
    let kind_ctx = ctx | kind.ailment_ctx();
    let mut mult = p.mult(K::AilmentChance, kind_ctx);
    if kind == T::IGNITE && p.flag(crate::FlagId::DoubleFlammability, kind_ctx) {
        mult *= 2.;
    }
    if kind == T::IGNITE && snap.has_cond(crate::ConditionKey::EnemyCoveredInAsh) {
        mult *= 2.;
    }
    if kind == T::SHOCK && snap.drenched_shock > 0. {
        mult *= 1. + snap.drenched_shock / 100.;
    }
    mult
}

fn hand_ailment_base(p: crate::calc::ModView<'_>, h: &ProjectedHand, kind: T) -> f64 {
    let bleed_ctx = h.ctx | T::BLEED.ailment_ctx();
    let poison_ctx = h.ctx | T::POISON.ailment_ctx();
    match kind {
        T::BLEED if p.flag(crate::FlagId::BleedBecomesPoison, h.ctx) => {
            p.base(K::AilmentChance, poison_ctx)
        }
        T::BLEED => p.base(K::AilmentChance, bleed_ctx) + h.local_bleed,
        T::POISON if p.flag(crate::FlagId::PoisonBecomesBleed, h.ctx) => {
            p.base(K::AilmentChance, bleed_ctx) + h.local_bleed
        }
        T::POISON => p.base(K::AilmentChance, poison_ctx),
        _ => p.base(K::AilmentChance, h.ctx | kind.ailment_ctx()),
    }
}

fn hand_ailment_pct(
    p: crate::calc::ModView<'_>,
    snap: &StatSnapshot,
    h: &ProjectedHand,
    kind: T,
) -> f64 {
    if !can_inflict_ailment(p, h.ctx, kind, &h.hit) {
        return 0.;
    }
    let base = hand_ailment_base(p, h, kind).max(0.);
    let pct = (base * ailment_mult(p, snap, h.ctx, kind)).clamp(0., 100.);
    if kind == T::POISON && p.flag(crate::FlagId::PoisonOnCrit, h.ctx) && h.hit.hit_chance > 0. {
        let crit = (h.hit.crit_chance / h.hit.hit_chance).clamp(0., 1.);
        (pct + crit * (100. - pct)).clamp(0., 100.)
    } else {
        pct
    }
}

fn has_explicit_ailment_base(
    p: crate::calc::ModView<'_>,
    own: crate::calc::ModView<'_>,
    tags: T,
    kind: T,
    hands: &[ProjectedHand],
) -> bool {
    own.base(K::AilmentChance, tags | kind.ailment_ctx()) > 0.
        || hands.iter().any(|h| hand_ailment_base(p, h, kind) > 0.)
}

fn hit_ailment_events(
    p: crate::calc::ModView<'_>,
    ctx: T,
    result: &crate::calc::hit::ResolvedHit,
) -> T {
    if result.hit_chance <= 0. {
        return T::NONE;
    }
    let mut events = ctx & T::WARCRY;
    for kind in [T::IGNITE, T::SHOCK, T::FREEZE] {
        let kind_ctx = ctx | kind.ailment_ctx();
        let chance_ok = kind == T::FREEZE || p.mult(K::AilmentChance, kind_ctx) > 0.;
        if chance_ok && can_inflict_ailment(p, ctx, kind, result) && p.buildup(ctx, kind) > 0. {
            events |= kind;
        }
    }
    events
}

impl BuffInput {
    pub(in crate::calc) fn has_ignite_duration(&self) -> bool {
        self.hit.as_ref().is_some_and(|hit| {
            matches!(
                hit.source,
                Source::Overkill(..) | Source::IgnitedGround { .. }
            )
        })
    }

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
        let mut events = if local.contains(K::ExposureDuration)
            && let Some(hit) = &self.hit
        {
            hit.exposure_events(build, actors, snap, local)
        } else {
            T::NONE
        };
        if local.contains(K::ExposureDuration)
            && self
                .activation
                .as_ref()
                .is_some_and(|a| a.has_shocked_ground())
        {
            events |= T::SHOCK;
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

    pub(in crate::calc) fn hit_matches(&self, req: T, exc: T) -> bool {
        self.hit
            .as_ref()
            .is_some_and(|hit| hit.tags.matches(req, exc))
    }

    pub(in crate::calc) fn can_ignite(
        &self,
        build: &BuildSpec,
        actors: &ActorInputs,
        snap: &StatSnapshot,
    ) -> bool {
        let Some(hit) = &self.hit else {
            return false;
        };
        let p = actors
            .mods
            .view(TargetSel::Player, snap)
            .for_skill(&self.local.mods);
        let tags = hit.tags;
        match hit.source {
            Source::Overkill(_, fire) => p.unscaled_ignite(build, tags, fire).0 > 0.,
            Source::IgnitedGround { min, max, .. } => {
                let fire = (min + max)
                    * 0.5
                    * p.mult(K::Damage, tags | T::damage_ctx(crate::DamageType::Fire));
                p.unscaled_ignite(build, tags, fire).0 > 0.
            }
            Source::Intrinsic { .. } | Source::Weapon(_) => {
                let mut ok = false;
                let _ = hit.project(build, actors, snap, &self.local.mods, |_hand, ctx, h| {
                    let ign_ctx = ctx | T::IGNITE.ailment_ctx();
                    if can_inflict_ailment(p, ctx, T::IGNITE, &h)
                        && p.mult(K::AilmentChance, ign_ctx) > 0.
                    {
                        ok = true;
                    }
                });
                ok
            }
        }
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
        let local = &self.local.mods;
        // A per-kill reward is known even if the damage of this particular hit is not.
        local
            .view(TargetSel::Player, snap)
            .kill_charges(&self.id, flasks, row);
        let Some(hit) = &self.hit else {
            self.record_hit_links(false, false, false, false, None, gate);
            return T::NONE;
        };
        // Both costs and detonation bonuses belong to the hit being settled.
        let life_cost = row.get("life_cost").copied().unwrap_or_default();
        let detonation = crate::ConditionKey::DetonationHit;
        let mut own;
        let snap = if snap.var(ScenarioVar::SkillLifeCost) != life_cost
            || snap.has_cond(detonation) != hit.detonates
        {
            own = snap.clone();
            own.vars.insert(ScenarioVar::SkillLifeCost, life_cost);
            own.set_condition(detonation, hit.detonates);
            &own
        } else {
            snap
        };
        let tags = hit.tags;
        let variable_attack_time = hit.variable_attack_time;
        let mut eligible = [0.; 5];
        let mut hands = Vec::new();
        let mut applied = false;
        let mut can_ignite = false;
        let mut reason = None;
        let p = actors.mods.view(TargetSel::Player, snap).for_skill(local);
        let result = hit.project(build, actors, snap, local, |hand, ctx, hit| {
            p.on_damage(ctx, hand, &hit, row);
            let name = if hand.slot == SlotKind::WeaponOff {
                "off_hand_avg_hit"
            } else {
                "main_hand_avg_hit"
            };
            row.insert(name.into(), hit.avg_hit);
            if variable_attack_time && ctx.intersects(T::ATTACK) {
                let key = if hand.slot == SlotKind::WeaponOff {
                    "off_hand_attack_speed_mult"
                } else {
                    "attack_speed_mult"
                };
                row.insert(key.into(), 100. * p.action_speed(ctx, false));
            }
            for (sum, damage) in eligible.iter_mut().zip(hit.dealt.by_type()) {
                *sum += damage;
            }
            let ign_ctx = ctx | T::IGNITE.ailment_ctx();
            let hand_can_ignite = can_inflict_ailment(p, ctx, T::IGNITE, &hit)
                && p.mult(K::AilmentChance, ign_ctx) > 0.;
            can_ignite |= hand_can_ignite;
            hands.push(ProjectedHand {
                ctx,
                local_bleed: hand.lw.bleed_chance,
                local_ignite_spread_dm: if hand_can_ignite {
                    hand.lw.ignite_spread_dm
                } else {
                    0.
                },
                hit,
            });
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
            can_ignite = dps > 0.;
            applied = true;
        } else if let Source::IgnitedGround {
            min,
            max,
            spread_radius,
        } = hit.source
        {
            // `Stats.datc64` marks `secondary_{minimum,maximum}_base_fire_damage` `IsScalable = true`,
            // and `SS[9804]` (`FlamewalkerPlayer`) carries `Area`, `Fire`, `Hit`, `is_area_damage`,
            // and `display_skill_deals_secondary_damage`. Scale the virtual Fire hit basis by
            // applicable non-hit-only Damage modifiers (Fire/Elemental/Area/generic), then settle
            // Ignite via `unscaled_ignite` (Magnitude, Faster, Duration, enemy Fire/Chaos res & DoT taken).
            let fire = (min + max)
                * 0.5
                * p.mult(K::Damage, tags | T::damage_ctx(crate::DamageType::Fire));
            let (dps, duration) = p.unscaled_ignite(build, tags, fire);
            row.insert("ground_ignite_dps".into(), dps);
            row.insert("ignite_duration_seconds".into(), duration);
            can_ignite = dps > 0.;
            if can_ignite && spread_radius > 0. {
                let area = p.mult(K::AreaOfEffect, tags | T::AREA);
                row.insert(
                    "ignite_spread_radius_m".into(),
                    crate::calc::area_radius(spread_radius, area),
                );
                if let Some(delay) = p.ignite_spread_delay(tags) {
                    row.insert("ignite_spread_delay_seconds".into(), delay);
                }
            }
            applied = true;
        }
        let (sources, reject_spread, missing_wither_threshold) = if applied {
            let own = local.view(TargetSel::Player, snap);
            let pin_damage = hands
                .iter()
                .map(|hand| p.pin_damage(hand.ctx, &hand.hit.dealt))
                .sum();
            let sources = p.controls(tags, eligible, pin_damage, true, row);
            if let Some(aura_pct) = self.local.aura_chill_pct {
                // `skill_chill_magnitude_is_aura_magnitude` replaces player Chill Magnitude
                // with Aura Magnitude while preserving skill-local `More` chill scaling (e.g. quality).
                let chill = tags | T::CHILL.ailment_ctx();
                let allowed = f64::from(!p.flag(crate::FlagId::CannotBuild, chill));
                let normal = aura_pct * own.more(K::AilmentEffect, chill) * allowed;
                let critical = aura_pct * own.more(K::AilmentEffect, chill | T::CRITICAL) * allowed;
                row.insert("chill_effect_mult".into(), normal);
                if critical != normal {
                    row.insert("critical_chill_effect_mult".into(), critical);
                } else {
                    row.remove("critical_chill_effect_mult");
                }
            }
            let (reject_spread, missing_wither_threshold) =
                report_settled_buff_hit(build, p, own, snap, tags, &hands, can_ignite, row);
            (sources, reject_spread, missing_wither_threshold)
        } else {
            (T::NONE, false, false)
        };
        self.record_hit_links(
            applied,
            reject_spread,
            missing_wither_threshold,
            build.scenario.enemy_distance.is_none(),
            reason.as_deref(),
            gate,
        );
        sources
    }

    fn record_hit_links(
        &self,
        applied: bool,
        reject_spread: bool,
        missing_wither_threshold: bool,
        missing_distance: bool,
        reason: Option<&str>,
        gate: &mut CoverageGate,
    ) {
        if !applied {
            let fallback = reason.unwrap_or("unmodeled_buff_support");
            for (id, slot, _) in &self.local.hit_links {
                gate.unsupported
                    .log(id, &slot.stat_id, slot.value, fallback);
            }
            return;
        }
        gate.modeled_slots += 2 * self.local.mods.ranges.len();
        for (id, slot, needs_distance) in &self.local.hit_links {
            if reject_spread && slot.stat_id == "support_ignite_proliferation_radius" {
                gate.unsupported
                    .log(id, &slot.stat_id, slot.value, "unmodeled_buff_support");
            } else if *needs_distance && missing_distance {
                gate.unsupported.log(
                    id,
                    &slot.stat_id,
                    slot.value,
                    "missing_scenario_input:enemy_distance",
                );
            } else if missing_wither_threshold
                && slot.stat_id
                    == "withered_on_hit_chance_%_for_every_100%_target_ailment_threshold_dealt_as_chaos_damage"
            {
                gate.unsupported.log(
                    id,
                    &slot.stat_id,
                    slot.value,
                    "missing_scenario_input:enemy_ailment_threshold",
                );
            } else {
                gate.modeled_slots += 1;
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn report_settled_buff_hit(
    build: &BuildSpec,
    p: crate::calc::ModView<'_>,
    own: crate::calc::ModView<'_>,
    snap: &StatSnapshot,
    tags: T,
    hands: &[ProjectedHand],
    can_ignite: bool,
    row: &mut BTreeMap<String, f64>,
) -> (bool, bool) {
    let affects = |key, kind| own.entries(key, tags | kind).next().is_some();
    let local_spread_dm = hands
        .iter()
        .map(|h| h.local_ignite_spread_dm)
        .fold(0.0_f64, f64::max);
    let reject_spread = if can_ignite
        && let Some(radius) = p.ignite_spread_radius_with_local(tags, local_spread_dm)
    {
        row.entry("ignite_spread_radius_m".into())
            .and_modify(|r| *r = r.max(radius))
            .or_insert(radius);
        if let Some(delay) = p.ignite_spread_delay(tags) {
            row.insert("ignite_spread_delay_seconds".into(), delay);
        }
        false
    } else {
        affects(K::IgniteSpreadRadius, T::IGNITE.ailment_ctx())
    };
    if can_ignite
        && affects(K::ArchonOnIgniteChance, T::IGNITE)
        && let pct = p
            .base(K::ArchonOnIgniteChance, tags | T::IGNITE)
            .clamp(0., 100.)
        && pct > 0.
    {
        row.insert("archon_on_ignite_chance_pct".into(), pct);
    }
    if p.flag(crate::FlagId::ChillingGroundOnFreeze, T::NONE)
        && hands.iter().any(|h| {
            p.contribution(h.ctx, T::FREEZE, h.hit.dealt.by_type()) > 0.
                && p.buildup(h.ctx, T::FREEZE) > 0.
        })
    {
        row.insert("creates_chilling_ground_on_freeze".into(), 1.);
    }
    if hands.is_empty() {
        return (reject_spread, false);
    }
    if affects(K::AilmentFaster, T::IGNITE.ailment_ctx()) {
        let mult = if can_ignite {
            100. * p.mult(K::AilmentFaster, tags | T::IGNITE.ailment_ctx())
        } else {
            0.
        };
        row.insert("ignite_faster_mult".into(), mult);
    }
    let has_wither_thresh = affects(K::WitherThresholdChance, T::NONE);
    let raw_threshold = build.scenario.enemy_ailment_threshold.filter(|&t| t > 0.);
    let missing_wither_threshold = has_wither_thresh && raw_threshold.is_none();
    let threshold = raw_threshold.map(|t| t * p.enemy_threshold_mult(T::AILMENT));
    if has_wither_thresh
        || affects(K::Flag(crate::FlagId::SurpassingWither), T::NONE)
        || affects(K::BuffDuration, T::WITHER)
    {
        let wither_ctx = tags | T::WITHER;
        let wither_never_expires = p.flag(crate::FlagId::WitherNeverExpires, wither_ctx);
        let (_, _, _, wither_base_ov, ..) = p.agg(K::BuffDuration, wither_ctx);
        let wither_dur = wither_base_ov.unwrap_or(4.)
            * p.mult(K::BuffDuration, wither_ctx)
            * snap.debuff_duration;
        if !missing_wither_threshold {
            let flat_wither = p.base(K::WitherStacksOnHit, tags).max(0.);
            let thresh_pct = p.base(K::WitherThresholdChance, tags).max(0.);
            let surpassing = p.flag(crate::FlagId::SurpassingWither, tags);
            let (ch_sum, exp_sum) = hands.iter().fold((0., 0.), |(cs, es), h| {
                let (hc, he) = crate::calc::ailments::hit_wither(
                    p,
                    h.ctx,
                    &h.hit.dealt,
                    threshold,
                    flat_wither,
                    thresh_pct,
                    surpassing,
                );
                (cs + hc, es + he)
            });
            let n = hands.len() as f64;
            let (wither_ch, wither_exp) = (ch_sum / n, exp_sum / n);
            if wither_ch > 0. {
                row.insert("wither_on_hit_pct".into(), 100. * wither_ch);
            }
            if wither_exp > 0. {
                row.insert("expected_wither_per_hit".into(), wither_exp);
            }
            if wither_never_expires {
                row.insert("wither_infinite_duration".into(), 1.);
            } else if wither_exp > 0. || wither_base_ov.is_some() {
                row.insert("wither_duration_seconds".into(), wither_dur);
            }
        } else if wither_never_expires {
            row.insert("wither_infinite_duration".into(), 1.);
        }
    }
    if affects(K::ArmourBreakAmount, T::NONE)
        || affects(K::Flag(crate::FlagId::CannotBreakArmour), T::NONE)
    {
        row.insert(
            "armour_break_amount".into(),
            100. * p.armour_break_mult(tags),
        );
    }
    if affects(K::GainOnHit, T::RAGE)
        && let gain = p.rage_on_hit(tags)
        && gain > 0.
    {
        row.insert("rage_on_hit".into(), gain);
    }
    if affects(K::AilmentDuration, T::FREEZE) {
        row.insert(
            "freeze_duration_seconds".into(),
            p.ailment_duration(tags, T::FREEZE, snap.constants.freeze_duration),
        );
    }
    if affects(K::Buildup, T::FREEZE) || affects(K::Flag(crate::FlagId::CannotBuild), T::FREEZE) {
        row.insert("freeze_buildup".into(), p.buildup(tags, T::FREEZE));
    }
    if affects(K::Buildup, T::STUN) {
        let stun = hands.iter().map(|h| h.hit.stun_buildup).fold(0., f64::max);
        row.insert("stun_buildup_mult".into(), stun);
    }
    let swapped_source = |kind: T| match kind {
        T::BLEED
            if hands
                .iter()
                .any(|h| p.flag(crate::FlagId::BleedBecomesPoison, h.ctx)) =>
        {
            Some(T::POISON)
        }
        T::POISON
            if hands
                .iter()
                .any(|h| p.flag(crate::FlagId::PoisonBecomesBleed, h.ctx)) =>
        {
            Some(T::BLEED)
        }
        _ => None,
    };
    for (name, kind) in [
        ("ignite", T::IGNITE),
        ("shock", T::SHOCK),
        ("bleed", T::BLEED),
        ("poison", T::POISON),
    ] {
        let kind_ctx = kind.ailment_ctx();
        let affected = affects(K::AilmentChance, kind_ctx)
            || swapped_source(kind).is_some_and(|src| affects(K::AilmentChance, src.ailment_ctx()));
        let explicit = has_explicit_ailment_base(p, own, tags, kind, hands);
        if !affected && !explicit {
            continue;
        }
        if explicit {
            let pct = hands
                .iter()
                .map(|h| hand_ailment_pct(p, snap, h, kind))
                .fold(0., f64::max);
            row.insert(format!("{name}_chance_pct"), pct);
        } else {
            let mult = hands
                .iter()
                .filter(|h| can_inflict_ailment(p, h.ctx, kind, &h.hit))
                .map(|h| 100. * ailment_mult(p, snap, h.ctx, kind))
                .fold(0., f64::max);
            row.insert(format!("{name}_chance_mult"), mult);
        }
    }
    if affects(K::Flag(crate::FlagId::CullingStrike), T::NONE) || affects(K::CullThreshold, T::NONE)
    {
        let threshold = if p.flag(crate::FlagId::CullingStrike, tags) {
            (snap.base_cull_threshold() * p.mult(K::CullThreshold, tags)).clamp(0., 100.)
        } else {
            0.
        };
        row.insert("cull_threshold_pct".into(), threshold);
    }
    if affects(K::ImpaleMagnitude, T::NONE) {
        row.insert(
            "impale_magnitude_mult".into(),
            100. * p.mult(K::ImpaleMagnitude, tags),
        );
    }
    if affects(K::CriticalWeaknessOnHit, T::NONE) && !row.contains_key("critical_weakness_on_hit") {
        row.insert("critical_weakness_on_hit".into(), 0.);
    }
    (reject_spread, missing_wither_threshold)
}
