//! Route a support to its own persistent skill or the member that skill creates.
use super::{
    CompanionPack, LocalBonuses, SLOW, can_cast, has_ci, skill_elem_mask, skill_types_to_mask,
};
use crate::calc::mod_store::ModEntry;
use crate::{
    AggMode as M, BindingRegistry, EffectOp, FlagId as F, GamePack, ModKey as K, ModTag,
    SkillStatSetRecord, StatSlot, TagMask, TargetSel as T, ValueExpr,
};

const GROUND: &str = "curse_apply_as_curse_zone";
const ZONES: &str = "maximum_curse_zones_allowed";

const SPAWN: &str = "spawn_doedre_toads_on_cursed_ground";
const PER_ZONE: &str = "max_toads_per_doedre_cursed_ground";
const INTERVAL: &str = "doedre_cursed_ground_toad_spawn_interval_ms";

pub(crate) struct Ground {
    pub limit: f64,
    pub spawns: Option<(f64, f64)>,
}

impl Ground {
    pub fn spawn_rate(&self) -> Option<f64> {
        Some(self.limit / self.spawns?.1)
    }
}

pub(crate) fn curse_ground(set: &SkillStatSetRecord) -> Option<Ground> {
    let flag = |stat| set.implicit_stats.iter().any(|id| id == stat);
    let limit = set.constant(ZONES);
    if limit < 1. || limit.fract() != 0. || !flag(GROUND) {
        return None;
    }
    let max = set.constant(PER_ZONE);
    let seconds = set.constant(INTERVAL) / 1000.;
    let spawns = (flag(SPAWN) && max > 0. && seconds > 0.).then_some((max, seconds));
    Some(Ground { limit, spawns })
}

const CHALICE_DURATION: &str =
    "support_uhtreds_chalice_buff_on_skill_use_duration_ms_per_1000_ms_cooldown";

/// Track a support separately on its host and its granted skill. A hit-only
/// companion roll must wait for the same hit before it counts as covered.
#[derive(Default)]
pub(crate) struct SupportBindings {
    pub direct: bool,
    hit: bool,
    cost: bool,
}

impl SupportBindings {
    pub fn bind_pairs(
        &mut self,
        local: &mut LocalBonuses,
        target: &SkillStatSetRecord,
        support: &SkillStatSetRecord,
        slots: &mut Vec<StatSlot>,
    ) {
        let before = slots.len();
        local.bind_pairs(target, support, slots);
        self.direct |= slots.len() < before;
    }

    pub fn bound(&self) -> bool {
        self.direct || self.hit || self.cost
    }

    pub fn bind(
        &mut self,
        local: &mut LocalBonuses,
        slot: &StatSlot,
        set: &SkillStatSetRecord,
        registry: &BindingRegistry,
        pack: &GamePack,
        link: (&str, bool),
    ) -> bool {
        let hits = local.hit_links.len();
        let costs = local.cost_links.len();
        let cosmetic = local.cosmetic;
        if !local.bind(slot, set, registry, pack, Some(link)) {
            return false;
        }
        if local.hit_links.len() > hits {
            self.hit = true;
        } else if local.cost_links.len() > costs {
            self.cost = true;
        } else if local.cosmetic == cosmetic {
            self.direct = true;
        }
        true
    }

    pub fn finish_costs(&self, local: &mut LocalBonuses, source: &str) {
        if self.cost && (self.direct || self.hit) {
            for (_, _, paired) in local
                .cost_links
                .iter_mut()
                .rev()
                .take_while(|(id, ..)| id == source)
            {
                *paired = true;
            }
        }
    }

    pub fn bind_companion(
        &self,
        local: &mut LocalBonuses,
        slot: &StatSlot,
        set: &SkillStatSetRecord,
        registry: &BindingRegistry,
        pack: &GamePack,
        (source, damaging): (&str, bool),
    ) -> bool {
        if !self.bound() {
            return false;
        }
        if !damaging && local.bind_companion_inert(slot, set, registry, pack) {
            return true;
        }
        let hit_only = self.hit && !self.direct && !self.cost;
        local.bind_zero_cost_companion_inert(slot, set, registry, pack, hit_only.then_some(source))
    }
}

fn has_distance_ramp(ops: &[EffectOp]) -> bool {
    ops.iter().any(|op| match op {
        EffectOp::Mod { tags, .. } | EffectOp::ConvertOrGain { tags, .. } => tags
            .iter()
            .any(|t| matches!(t, ModTag::DistanceRamp { .. })),
        _ => false,
    })
}

fn is_cost_mod(op: &EffectOp) -> bool {
    matches!(
        op,
        EffectOp::Mod {
            target: T::SupportedSkill | T::Player,
            key: K::Cost | K::CostEfficiency | K::ExtraCost | K::ManaCostToLife,
            ..
        }
    )
}

pub(super) fn is_ignited_ground_set(set: &SkillStatSetRecord) -> bool {
    has_ci(&set.skill_types, "Hit")
        && has_ci(&set.skill_types, "Persistent")
        && has_ci(&set.skill_types, "DamageOverTime")
        && has_ci(&set.skill_types, "Fire")
        && (has_ci(&set.skill_types, "CreatesGroundEffect")
            || has_ci(&set.implicit_stats, "display_skill_deals_secondary_damage"))
}

pub(super) fn is_ignited_ground_range(range: crate::resolve::BaseRange) -> bool {
    let fire_idx = crate::DamageType::Fire.idx();
    range.source == TagMask::SECONDARY
        && range.min[fire_idx] > 0.
        && range.max[fire_idx] >= range.min[fire_idx]
        && range
            .min
            .iter()
            .zip(range.max)
            .enumerate()
            .all(|(i, (&lo, hi))| i == fire_idx || (lo == 0. && hi == 0.))
}

pub(super) fn is_ignited_ground(set: &SkillStatSetRecord, pack: &GamePack) -> bool {
    is_ignited_ground_set(set)
        && pack
            .skill_level_slice(&set.effect_id, set.set_index)
            .first()
            .and_then(|lv| crate::resolve::damage_row(pack, lv, 0).range)
            .is_some_and(is_ignited_ground_range)
}

impl LocalBonuses {
    pub fn linked(
        sets: &[&SkillStatSetRecord],
        eligible: &[bool],
        base_has_cooldown: bool,
        pack: &GamePack,
    ) -> Self {
        let mut cost_multiplier = 1.;
        let mut support_spirit = 0.;
        let mut added_cooldown: Option<(f64, u16)> = None;
        let mut arcane_surge_ms = None;
        let mut chalice_duration = false;
        for (s, &ok) in sets.iter().zip(eligible) {
            if ok && let Some(lv) = pack.skill_level_slice(&s.effect_id, 0).first() {
                cost_multiplier *= lv.cost_factor();
                support_spirit += f64::from(lv.spirit_reservation);
                if let Some(cd) = lv.granted_cooldown(s)
                    && added_cooldown.is_none_or(|current| cd.0 > current.0)
                {
                    added_cooldown = Some(cd);
                }
            }
            if ok && has_ci(&s.added_skill_types, "Duration") {
                let ms = s.constant("support_arcane_surge_base_duration_ms");
                if ms > 0. {
                    arcane_surge_ms = Some(arcane_surge_ms.map_or(ms, |prev: f64| prev.max(ms)));
                }
                if s.constant(CHALICE_DURATION) > 0. {
                    chalice_duration = true;
                }
            }
        }
        let has_cooldown = added_cooldown.is_some() || base_has_cooldown;
        let mut local = Self {
            added_cooldown,
            has_cooldown,
            arcane_surge_ms,
            chalice_duration,
            cost_multiplier: Some(cost_multiplier),
            support_spirit,
            ..Self::default()
        };
        // A connected support can count even when it cannot modify this particular child.
        local.mods.connected = SkillStatSetRecord::support_counts(sets.iter().copied());
        local
    }

    pub fn waive_base_reservation(&mut self) {
        self.details.push(("base_spirit_reservation", 0.));
        self.details
            .push(("support_spirit_reservation", self.support_spirit));
        self.count += 1;
    }

    pub fn is_empty(&self) -> bool {
        self.count == 0
            && self.cosmetic == 0
            && self.mysticism.is_none()
            && self.conflux.is_none()
            && self.hit_links.is_empty()
            && self.cost_links.is_empty()
            && self.legion_links.is_empty()
            && self.exposure_links.is_empty()
    }

    fn bind_pairs(
        &mut self,
        owner: &SkillStatSetRecord,
        support: &SkillStatSetRecord,
        slots: &mut Vec<StatSlot>,
    ) {
        if has_ci(&owner.skill_types, "AppliesCurse")
            && self.ground.is_none()
            && let Some(g) = curse_ground(support)
        {
            let n = slots.len();
            slots.retain(|s| match s.stat_id.as_str() {
                GROUND | ZONES => false,
                SPAWN | PER_ZONE | INTERVAL => g.spawns.is_none(),
                _ => true,
            });
            self.count += n - slots.len();
            self.ground = Some(g);
        }
        const GALE: &str = "support_lundaras_gale_base_repeat_interval_ms";
        const RECOVERY: &str =
            "support_lundaras_gale_cooldown_recovery_modifiers_also_apply_to_repeat_interval";
        if has_ci(&owner.skill_types, "Storm")
            && self.gale_interval_ms.is_none()
            && let Some(interval) = slots.iter().find(|s| s.stat_id == GALE && s.value > 0.)
            && slots.iter().any(|s| s.stat_id == RECOVERY && s.value == 1.)
        {
            self.gale_interval_ms = Some(interval.value);
            self.count += 2;
            slots.retain(|s| !matches!(s.stat_id.as_str(), GALE | RECOVERY));
        }
        if owner.supported_mark()
            && let [grant] = support.additional_granted_effects.as_slice()
            && let [s] = slots.as_slice()
            && s.stat_id == super::marks::GROUND
            && s.value == 1.
        {
            self.charged_mark = Some(grant.clone());
            slots.clear();
        }
        if owner.constant(super::OVERKILL) > 0. || is_ignited_ground_set(owner) {
            let swift =
                support.constant("support_swift_affliction_damaging_ailment_effect_+%_final") > 0.;
            let scouring = support.constant("support_scouring_flame_ignite_effect_+%_final") > 0.;
            let faster = support.constant("faster_burn_%") > 0.;
            if swift || scouring || faster {
                let n = slots.len();
                slots.retain(|s| match s.stat_id.as_str() {
                    "support_rapid_decay_damage_over_time_+%_final" => !swift,
                    "base_skill_ward_cost_as_%_of_life_and_mana_cost" => !scouring,
                    "support_ignition_chance_to_ignite_+%_final" => !faster,
                    _ => true,
                });
                self.count += n - slots.len();
            }
        }
        const MYSTIC_GRANT: &str = "you_have_mysticism_while_on_full_energy_shield";
        const MYSTIC_EFF: &str = "skill_mysticism_effect_+%";
        const MYSTIC_LINGER: &str = "skill_mysticism_lingers_x_ms";
        if has_ci(&owner.skill_types, "Persistent")
            && has_ci(&owner.skill_types, "Buff")
            && slots
                .iter()
                .any(|s| s.stat_id == MYSTIC_GRANT && s.value == 1.)
        {
            let eff = slots
                .iter()
                .find(|s| s.stat_id == MYSTIC_EFF)
                .map_or(0., |s| s.value);
            let linger_ms = slots
                .iter()
                .find(|s| s.stat_id == MYSTIC_LINGER)
                .map_or(0., |s| s.value);
            if eff.is_finite() && linger_ms.is_finite() && linger_ms >= 0. {
                // `GameConstants::MysticismBuffMoreSpellDamage = 15`, `BD[3358] mysticism`.
                let more_spell = 15. * (1. + eff / 100.).max(0.);
                let linger_s = linger_ms / 1000.;
                let prev = self.mysticism.unwrap_or((0., 0.));
                self.mysticism = Some((prev.0.max(more_spell), prev.1.max(linger_s)));
                let n = slots.len();
                slots.retain(|s| {
                    !matches!(
                        s.stat_id.as_str(),
                        MYSTIC_GRANT | MYSTIC_EFF | MYSTIC_LINGER
                    )
                });
                self.count += n - slots.len();
            }
        }
        if owner.pack_member.is_none() {
            return;
        }
        Self::extract_companion_share(&mut self.share, &mut self.recoup, support, slots);
    }

    pub(crate) fn extract_companion_share(
        share: &mut f64,
        recoup: &mut f64,
        support: &SkillStatSetRecord,
        slots: &mut Vec<StatSlot>,
    ) -> bool {
        use super::{RECOUP, SHARE};
        let fraction = support.constant(SHARE);
        let recoup_pct = support.constant(RECOUP);
        if *share == 0. && fraction > 0. && fraction < 100. && recoup_pct >= 0. {
            *share = fraction / 100.;
            *recoup = recoup_pct / 100.;
            let before = slots.len();
            slots.retain(|s| s.stat_id != SHARE && s.stat_id != RECOUP);
            return slots.len() < before;
        }
        false
    }

    pub(super) fn bind_ops(
        &mut self,
        set: &SkillStatSetRecord,
        pack: &GamePack,
        ops: &[EffectOp],
        v: f64,
        distance: bool,
        hit: bool,
    ) -> bool {
        if ops.is_empty() {
            return false;
        }
        let ignited_ground = is_ignited_ground(set, pack);
        let non_hit_ignite = set.constant(super::OVERKILL) > 0. || ignited_ground;
        let gain_ctx = if set.pack_member.is_some() {
            skill_types_to_mask(&set.minion_skill_types) | TagMask::MINION | TagMask::COMPANION
        } else {
            skill_types_to_mask(&set.skill_types) | skill_elem_mask(&set.skill_types)
        };
        if (hit && !non_hit_ignite || !hit && set.pack_member.is_some())
            && ops.iter().all(|op| {
                matches!(
                    op,
                    EffectOp::ConvertOrGain {
                        target: T::Player | T::Minion | T::SupportedSkill,
                        req,
                        exc,
                        expr: ValueExpr::Slot(0),
                        window_ms: None,
                        tags,
                        ..
                    } if gain_ctx.matches(*req, *exc)
                        && (distance
                            || !tags.iter().any(|t| matches!(t, ModTag::DistanceRamp { .. })))
                )
            })
        {
            let dst = if set.pack_member.is_some() {
                T::Minion
            } else {
                T::Player
            };
            for op in ops {
                self.mods.add_conversion(dst, op, v, true);
            }
            return true;
        }
        // Some native stats produce coupled bonuses. Only commit a complete set.
        let map = |op| local_mod(op, set, pack, v, distance, self, hit, ignited_ground);
        // Skill duration and ailment duration may share a roll on a hit with no skill duration.
        let is = |op: &EffectOp, k| matches!(op, EffectOp::Mod { key, .. } if *key == k);
        let only_ailment = hit
            && non_hit_ignite
            && !has_ci(&set.skill_types, "Duration")
            && ops.iter().any(|op| is(op, K::AilmentDuration));
        let active = ops
            .iter()
            .filter(|op| !only_ailment || !is(op, K::SkillDuration));
        let Some(entries) = active.map(map).collect::<Option<Vec<_>>>() else {
            return false;
        };
        for (target, key, entry) in entries {
            self.mods.add(target, key, entry);
        }
        true
    }

    pub(super) fn detail(&mut self, id: &str, value: f64, set: &SkillStatSetRecord) -> bool {
        // Buff links have no selected infusion part.
        let Some((name, unit)) = crate::plugins::detail(id, value, false) else {
            return false;
        };
        if name == "cooldown_bypass_rage"
            && !has_ci(&set.skill_types, "SkillConsumesEnduranceChargesOnUse")
        {
            return false;
        }
        self.details.push((name, unit.normalize(value)));
        true
    }

    pub(crate) fn detect_charged_mark<'a>(
        &mut self,
        owner: &SkillStatSetRecord,
        sets: &[&'a SkillStatSetRecord],
        eligible: &[bool],
        pack: &'a GamePack,
    ) -> Option<&'a SkillStatSetRecord> {
        if !owner.supported_mark() {
            return None;
        }
        let grant = sets.iter().zip(eligible).find_map(|(s, ok)| {
            (*ok && has_ci(&s.implicit_stats, super::marks::GROUND))
                .then(|| crate::resolve::single_grant(pack, s))
                .flatten()
                .filter(|cm| {
                    cm.constant("chance_to_trigger_shocked_ground_on_mark_activated_%") == 100.
                        && cm.constant("base_skill_effect_duration") > 0.
                })
        })?;
        self.charged_mark = Some(grant.effect_id.clone());
        Some(grant)
    }

    pub fn bind_charged_mark_exposure(
        &mut self,
        slot: &StatSlot,
        set: &SkillStatSetRecord,
        registry: &BindingRegistry,
        pack: &GamePack,
        link: (&str, bool),
    ) -> bool {
        if self.charged_mark.is_none() {
            return false;
        }
        let is_charged_exposure = matches!(
            registry.single_ops(&slot.stat_id).as_deref(),
            Some([EffectOp::Mod {
                key: K::ExposureDuration,
                req: TagMask::SHOCK,
                ..
            } | EffectOp::Mod {
                key: K::ExposureEffect,
                ..
            }])
        );
        is_charged_exposure && self.bind_registered(slot, set, registry, pack, Some(link))
    }

    pub fn bind_charged_mark_shock_inert(&mut self, slot: &StatSlot) -> bool {
        let ok = self.charged_mark.is_some()
            && slot.stat_id == "support_innervate_chance_to_shock_+%_final";
        self.count += usize::from(ok);
        ok
    }

    fn bind_companion_inert(
        &mut self,
        slot: &StatSlot,
        set: &SkillStatSetRecord,
        registry: &BindingRegistry,
        pack: &GamePack,
    ) -> bool {
        let Some(ops) = registry.single_ops(&slot.stat_id) else {
            return false;
        };
        if ops.is_empty() {
            return false;
        }
        let has = |ty: &str| has_ci(&set.skill_types, ty);
        let no_dmg = crate::resolve::is_strictly_non_damaging_set(set);
        let no_duration = !has("Duration")
            && !has("DamageOverTime")
            && set.constant(super::OVERKILL) == 0.
            && self.arcane_surge_ms.is_none()
            && !self.has_chalice_duration(set);
        let fixed_area = has_ci(&set.implicit_stats, "do_not_apply_area_modifiers");
        let fixed_storm = has("Storm")
            && !has("Limit")
            && has_ci(
                &set.implicit_stats,
                "display_this_skill_cooldown_does_not_recover_during_buff",
            )
            && {
                let lv = pack.skill_level_slice(&set.effect_id, 0).first();
                let base = crate::resolve::base_values(Some(set), lv);
                crate::resolve::instance_limit(&["Limit".into()], base).is_none()
            };
        let inert = ops.iter().all(|op| match op {
            EffectOp::Mod {
                target: T::SupportedSkill | T::Player,
                key,
                mode,
                req,
                ..
            } => match (*key, *mode) {
                (K::Damage | K::HitDamage, M::Inc | M::More) => no_dmg,
                (K::SkillDuration, M::Inc | M::More) => no_duration && *req == TagMask::NONE,
                (K::AreaOfEffect, M::Inc | M::More) => fixed_area,
                (K::ExtraLimit, M::Base) => {
                    fixed_storm && *req == TagMask::STORM && slot.value.fract() == 0.
                }
                _ => false,
            },
            _ => false,
        });
        self.count += usize::from(inert);
        inert
    }

    pub fn is_cost_only_slots(registry: &BindingRegistry, slots: &[StatSlot]) -> bool {
        let mut any = false;
        for slot in slots {
            if slot.value == 0.0 {
                continue;
            }
            let Some(ops) = registry.single_ops(&slot.stat_id) else {
                return false;
            };
            if ops.is_empty() || !ops.iter().all(is_cost_mod) {
                return false;
            }
            any = true;
        }
        any
    }

    fn bind_zero_cost_companion_inert(
        &mut self,
        slot: &StatSlot,
        set: &SkillStatSetRecord,
        registry: &BindingRegistry,
        pack: &GamePack,
        hit_link: Option<&str>,
    ) -> bool {
        let zero_cost_kind = (has_ci(&set.skill_types, "Triggered")
            && has_ci(&set.skill_types, "InbuiltTrigger"))
            || (has_ci(&set.skill_types, "Persistent")
                && has_ci(&set.skill_types, "HasReservation"));
        if !zero_cost_kind
            || pack
                .skill_level_slice(&set.effect_id, 0)
                .iter()
                .any(crate::SkillLevelRecord::has_cost)
        {
            return false;
        }
        let Some(ops) = registry.single_ops(&slot.stat_id) else {
            return false;
        };
        let inert = !ops.is_empty()
            && ops.iter().all(|op| {
                matches!(
                    op,
                    EffectOp::Mod {
                        target: T::SupportedSkill | T::Player,
                        key: K::Cost | K::CostEfficiency,
                        ..
                    }
                )
            });
        if inert {
            if let Some(source) = hit_link {
                self.hit_links.push((source.into(), slot.clone(), false));
            } else {
                self.count += 1;
            }
        }
        inert
    }

    pub fn bind(
        &mut self,
        slot: &StatSlot,
        set: &SkillStatSetRecord,
        registry: &BindingRegistry,
        pack: &GamePack,
        link: Option<(&str, bool)>,
    ) -> bool {
        let has = |ty: &str| has_ci(&set.skill_types, ty);
        let id = slot.stat_id.as_str();
        let v = slot.value;
        match id {
            "chance_for_exerted_attacks_to_not_reduce_count_%"
                if set.empowering_cry() && v > 0. && self.retain + v / 100. < 1. =>
            {
                self.retain += v / 100.
            }
            "warcry_grant_X_rage_per_5_power" if set.empowering_cry() => self.rage += v,
            _ if set.supported_mark() && self.mark.bind(id, v) => {}
            _ if self.detail(id, v, set) => {}
            "support_mothers_ward_base_duration_ms"
                if has("Persistent") && has("Buff") && v > 0. =>
            {
                self.ally_guard = v / 1000.
            }
            "support_last_gasp_duration_ms" if set.pack_member.is_some() && v > 0. => {
                self.death_delay = v / 1000.
            }
            "remnant_delay_X_ms" if has("GeneratesRemnants") && v > 0. => {
                self.remnant_delay += v / 1000.
            }
            // Do not pay a redirected pickup to the player. Ally availability is unresolved.
            "remnants_affect_allies_in_presence_instead" if has("GeneratesRemnants") && v == 1. => {
                self.shared = true;
                return false;
            }
            _ => return self.bind_registered(slot, set, registry, pack, link),
        }
        self.count += 1;
        true
    }

    fn bind_registered(
        &mut self,
        slot: &StatSlot,
        set: &SkillStatSetRecord,
        registry: &BindingRegistry,
        pack: &GamePack,
        link: Option<(&str, bool)>,
    ) -> bool {
        let Some(ops) = registry.single_ops(&slot.stat_id) else {
            return false;
        };
        if matches!(ops.as_ref(), [EffectOp::NoCombatEffect]) {
            self.cosmetic += 1;
            return true;
        }
        let distance = link.is_some_and(|(_, known)| known);
        let has_ramp = has_distance_ramp(&ops);
        if !self.bind_ops(set, pack, &ops, slot.value, distance, false) {
            // A support roll is covered only when its owner has a real hit source.
            // Defer missing enemy_distance checks on DistanceRamp hit links until settle_hits
            // so non-settling skills still fail closed as unmodeled_buff_support.
            let Some((instance, _)) = link else {
                return false;
            };
            if !has_ci(&set.skill_types, "Hit")
                || !self.bind_ops(set, pack, &ops, slot.value, distance || has_ramp, true)
            {
                return false;
            }
            self.hit_links
                .push((instance.into(), slot.clone(), has_ramp));
            return true;
        }
        if let Some((source, _)) = link
            && self.record_deferred_link(source, slot, set, pack, &ops)
        {
            return true;
        }
        self.count += 1;
        true
    }

    fn record_deferred_link(
        &mut self,
        source: &str,
        slot: &StatSlot,
        set: &SkillStatSetRecord,
        pack: &GamePack,
        ops: &[EffectOp],
    ) -> bool {
        if let [
            EffectOp::Mod {
                key: K::ExposureDuration | K::ExposureEffect,
                req,
                ..
            },
        ] = ops
        {
            self.exposure_links
                .push((*req, source.into(), slot.clone()));
            return true;
        }
        let is_cost = ops.iter().all(is_cost_mod);
        if is_cost
            && !pack
                .skill_level_slice(&set.effect_id, 0)
                .iter()
                .any(crate::SkillLevelRecord::has_cost)
        {
            self.cost_links.push((source.into(), slot.clone(), false));
            return true;
        }
        let is_legion_ailment = set.pack_member.is_some()
            && ops.iter().all(|op| {
                matches!(
                    op,
                    EffectOp::Mod {
                        key: K::AilmentEffect | K::AilmentFaster | K::Flag(F::CannotBuild),
                        ..
                    }
                )
            });
        if is_legion_ailment {
            self.legion_links.push((source.into(), slot.clone()));
            return true;
        }
        false
    }
}

#[allow(clippy::too_many_arguments)]
fn local_mod(
    op: &EffectOp,
    set: &SkillStatSetRecord,
    pack: &GamePack,
    roll: f64,
    distance_known: bool,
    local: &LocalBonuses,
    hit: bool,
    ignited_ground: bool,
) -> Option<(T, K, ModEntry)> {
    let EffectOp::Mod {
        target,
        key,
        mode,
        unit,
        req,
        exc,
        expr,
        tags,
    } = op
    else {
        return None;
    };
    let value = match expr {
        ValueExpr::Slot(0) => roll,
        ValueExpr::Const(c) if roll == 1. => *c,
        _ => return None,
    };
    if !distance_known
        && tags
            .iter()
            .any(|t| matches!(t, ModTag::DistanceRamp { .. }))
    {
        return None;
    }
    let dst = match *target {
        T::Shade => local_mod_shade(set, pack, *key, *mode, *req)?,
        T::Minion
            if has_ci(&set.skill_types, "Offering")
                && *key == K::Life
                && matches!(*mode, M::Inc | M::More)
                && (TagMask::MINION | TagMask::OFFERING).matches(*req, *exc) =>
        {
            T::Minion
        }
        T::Player | T::Minion | T::SupportedSkill if set.pack_member.is_some() => {
            local_mod_pack(*key, *mode, *req, *exc, value)?
        }
        T::Player | T::SupportedSkill if hit && set.constant(super::OVERKILL) > 0. => {
            local_mod_overkill(set, *target, *key, *mode, *req, *exc)?
        }
        T::Player | T::SupportedSkill if hit && ignited_ground => {
            local_mod_ignited_ground(set, *key, *mode, *req, *exc, value)?
        }
        T::Player | T::SupportedSkill if hit => local_mod_hit(set, *key, *mode, *req, *exc, value)?,
        T::Player | T::SupportedSkill => local_mod_player(
            set,
            pack,
            local,
            *key,
            *mode,
            *req,
            *exc,
            value,
            ignited_ground,
        )?,
        _ => return None,
    };
    // A linked detonation must never borrow the main skill's current part.
    let mut tags = tags.clone();
    let detonation = ModTag::from(crate::ConditionKey::DetonationHit);
    if tags.contains(&detonation) {
        if !hit
            || !has_ci(&set.skill_types, "DetonatesAfterTime")
            || pack.skill_set(&set.effect_id, 1).is_some()
        {
            return None;
        }
        tags.retain(|tag| *tag != detonation);
    }
    let entry = ModEntry {
        skill_only: true,
        mode: *mode,
        val: unit.normalize(value),
        req: *req,
        exc: *exc,
        tags,
    };
    Some((dst, *key, entry))
}

fn local_mod_shade(
    set: &SkillStatSetRecord,
    pack: &GamePack,
    key: K,
    mode: M,
    req: TagMask,
) -> Option<T> {
    (super::Shade::source(set, pack) && key.is_executed_on(T::Shade, mode, req)).then_some(T::Shade)
}

fn local_mod_pack(key: K, mode: M, req: TagMask, exc: TagMask, value: f64) -> Option<T> {
    CompanionPack::accepts_local_mod(key, mode, req, exc, value).then_some(T::Minion)
}

fn local_mod_overkill(
    set: &SkillStatSetRecord,
    target: T,
    key: K,
    mode: M,
    req: TagMask,
    exc: TagMask,
) -> Option<T> {
    // The linked hit multiplier and the fixed overkill Ignite have separate scopes.
    let scope = match key {
        K::HitDamage if target == T::SupportedSkill && mode == M::More => {
            skill_elem_mask(&set.skill_types)
        }
        K::AilmentEffect
        | K::AilmentDuration
        | K::AilmentFaster
        | K::IgniteSpreadRadius
        | K::ArchonOnIgniteChance
        | K::Flag(F::CannotBuild) => TagMask::IGNITE.ailment_ctx(),
        _ => return None,
    };
    (skill_types_to_mask(&set.skill_types) | scope)
        .matches(req, exc)
        .then_some(T::Player)
}

fn local_mod_ignited_ground(
    set: &SkillStatSetRecord,
    key: K,
    mode: M,
    req: TagMask,
    exc: TagMask,
    value: f64,
) -> Option<T> {
    // Ignited ground scales a virtual Fire basis by non-hit Damage and settles Ignite directly.
    let base = skill_types_to_mask(&set.skill_types) | TagMask::SECONDARY;
    let fire_ctx = base | TagMask::damage_ctx(crate::DamageType::Fire);
    let ignite_ctx = base | TagMask::IGNITE.ailment_ctx();
    let applies = match (key, mode) {
        (K::Damage, M::Inc | M::More) => fire_ctx.matches(req, exc),
        (K::AilmentEffect | K::AilmentDuration | K::AilmentFaster, M::Inc | M::More) => {
            ignite_ctx.matches(req, exc)
        }
        (K::IgniteSpreadRadius | K::ArchonOnIgniteChance, M::Base) => {
            value > 0. && ignite_ctx.matches(req, exc)
        }
        (K::Flag(F::CannotBuild), M::Flag) => value == 1. && ignite_ctx.matches(req, exc),
        _ => false,
    };
    applies.then_some(T::Player)
}

fn local_mod_hit(
    set: &SkillStatSetRecord,
    key: K,
    mode: M,
    req: TagMask,
    exc: TagMask,
    value: f64,
) -> Option<T> {
    let ctx = skill_types_to_mask(&set.skill_types);
    let applies = match (key, mode) {
        (
            K::Flag(
                F::GainAllAsColdInstead
                | F::MinOrMaxDamage
                | F::AlwaysHit
                | F::CannotCrit
                | F::IgnoreEnemyRes
                | F::IgnorePositiveElemRes
                | F::CritIgnorePositiveElemRes
                | F::CritIgnoreEnemyRes
                | F::StunToPin
                | F::CannotBreakArmour
                | F::DealNoElementalDamage
                | F::DealNoChaosDamage
                | F::CullingStrike
                | F::SurpassingWither,
            ),
            M::Flag,
        ) => value == 1.,
        (K::Flag(F::Contributes | F::CannotContribute | F::CannotBuild), M::Flag) => {
            value == 1.
                && [
                    TagMask::PIN,
                    TagMask::ELECTROCUTE,
                    TagMask::IGNITE,
                    TagMask::SHOCK,
                    TagMask::CHILL,
                    TagMask::FREEZE,
                    TagMask::BLEED,
                    TagMask::POISON,
                ]
                .into_iter()
                .any(|kind| {
                    req.matches(kind, TagMask::NONE)
                        || key == K::Flag(F::CannotBuild) && kind.ailment_ctx().matches(req, exc)
                })
        }
        (K::PhysicalLeech | K::HitLeech, M::Base) => {
            (ctx | TagMask::LIFE | TagMask::MANA).matches(req, exc)
        }
        (K::Flag(F::RetainLeech | F::ElementalLeech), M::Flag) => {
            value == 1. && ctx.matches(TagMask::ATTACK, TagMask::NONE)
        }
        (K::SlowPotency, M::Inc | M::More) => {
            has_ci(&set.skill_types, "Cold") && ctx.matches(req, exc)
        }
        (K::Speed, M::Inc | M::More) => {
            req == TagMask::ATTACK && ctx.matches(req, exc) && super::variable_attack_time(set)
        }
        (K::AilmentEffect | K::ChillDamage, M::Inc | M::More) => req == TagMask::CHILL,
        (K::AilmentFaster, M::Inc | M::More) => TagMask::IGNITE.ailment_ctx().matches(req, exc),
        (K::WitherThresholdChance, M::Base) => value > 0. && ctx.matches(req, exc),
        (K::BuffDuration, M::Override) => value > 0. && req == TagMask::WITHER,
        (K::Buildup, M::Inc | M::More) => {
            matches!(
                req,
                TagMask::PIN | TagMask::ELECTROCUTE | TagMask::FREEZE | TagMask::STUN
            )
        }
        (K::AilmentDuration, M::Inc | M::More) => {
            matches!(req, TagMask::PIN | TagMask::ELECTROCUTE | TagMask::FREEZE)
        }
        (K::CritChance | K::CritMult | K::CullThreshold, M::Inc | M::More)
        | (K::BaseCritChance | K::CritMult, M::Base)
        | (K::ImpalesOnHit | K::CriticalWeaknessOnHit, M::Base)
        | (K::ImpaleMagnitude, M::Inc | M::More) => ctx.matches(req, exc),
        (K::IgniteSpreadRadius | K::ArchonOnIgniteChance, M::Base) => {
            TagMask::IGNITE.ailment_ctx().matches(req, exc) && value > 0.
        }
        (K::GainOnHit, M::Base) => {
            value > 0.
                && (req == TagMask::RAGE || req == (TagMask::MELEE | TagMask::RAGE))
                && (ctx | TagMask::RAGE).matches(req, exc)
        }
        (K::AilmentChance, M::Base | M::Inc | M::More) => [
            TagMask::IGNITE,
            TagMask::SHOCK,
            TagMask::BLEED,
            TagMask::POISON,
        ]
        .into_iter()
        .any(|kind| (ctx | kind.ailment_ctx()).matches(req, exc)),
        (K::Damage | K::HitDamage | K::ArmourBreakAmount, M::Inc | M::More)
        | (K::ArmourBreakAmount | K::ArmourBreakFromDamage, M::Base)
        | (K::DamageMax, M::More)
        | (K::Penetration | K::InvertResChance, M::Base) => crate::DamageType::ALL
            .into_iter()
            .any(|d| (ctx | TagMask::damage_ctx(d)).matches(req, exc)),
        _ => false,
    };
    applies.then_some(T::Player)
}

#[allow(clippy::too_many_arguments)]
fn local_mod_player(
    set: &SkillStatSetRecord,
    pack: &GamePack,
    local: &LocalBonuses,
    key: K,
    mode: M,
    req: TagMask,
    exc: TagMask,
    value: f64,
    ignited_ground: bool,
) -> Option<T> {
    let has = |ty: &str| has_ci(&set.skill_types, ty);
    let real_hit = has("Hit") && !ignited_ground;
    let added_cooldown = local.added_cooldown.is_some();
    let manual = local.aura_curse.is_none();
    let ctx = skill_types_to_mask(&set.skill_types) | skill_elem_mask(&set.skill_types);
    let allowed = match (key, mode) {
        (K::Cost | K::CostEfficiency | K::ExtraCost | K::ManaCostToLife, _) => {
            manual
                && (pack
                    .skill_level_slice(&set.effect_id, 0)
                    .iter()
                    .any(crate::SkillLevelRecord::has_cost)
                    || !has("Persistent") && !has("HasReservation") && !has("Triggered"))
        }
        (K::OnUseResourceLoss, M::Base) => {
            manual
                && !has("Persistent")
                && !has("HasReservation")
                && !has("Triggered")
                && value > 0.
        }
        (K::RearmChance, M::Base) => (has("Hazard") || has("Trap") || has("Grenade")) && value > 0.,
        (K::DetonationTime, M::Base | M::Inc | M::More) => {
            has("DetonatesAfterTime")
                && set.constant("base_skill_detonation_time") > 0.
                && ctx.matches(req, exc)
        }
        (K::Flag(F::InfiniteInfusionPickupRange), M::Flag) => {
            has("GeneratesInfusion") && value == 1.
        }
        (K::Flag(F::LightRadiusToAreaOfEffect), M::Flag) => {
            set.effect_id == "RadiancePlayer" && has("Area") && value == 1.
        }
        (K::StealthDarknessGain, M::Base) => has("GrantsStealth") && value > 0.,
        (K::MinionDeathManaRecoupPct, M::Base) => {
            value > 0.
                && (set.pack_member.is_some()
                    || (has("Persistent")
                        && has("CreatesMinion")
                        && has_ci(&set.implicit_stats, "is_resummoning_minion")))
        }
        (K::ExtraLimit, M::Base) => {
            let level = pack.skill_level_slice(&set.effect_id, 0).first();
            let base = crate::resolve::base_values(Some(set), level);
            value.fract() == 0.
                && req != TagMask::MINION
                && ctx.matches(req, exc)
                && (crate::resolve::instance_limit(&set.skill_types, base).is_some()
                    || has("Limit") && super::Shade::source(set, pack))
        }
        (K::BannerExposure, M::Base) => has("Banner"),
        (K::ItemChargesOnKill | K::DelayedItemChargesOnKill, M::Base) => real_hit && value > 0.,
        (K::WarcryPower, M::More | M::Inc) => set.empowering_cry(),
        (K::ExposureDuration, M::Base) => {
            real_hit
                || (ignited_ground && req == TagMask::IGNITE)
                || (req == TagMask::SHOCK && local.charged_mark.is_some())
        }
        (K::ExposureEffect, M::Inc) => has("Hit") || local.charged_mark.is_some(),
        (K::Charge(crate::rules::Charge::Extra | crate::rules::Charge::ExtraRandom), M::Base) => {
            super::super::charges::grant_kind(set, pack).is_some()
        }
        (K::Glory(_), _) => set.constant("active_skill_requires_X_glory") > 0.,
        (K::SpellEchoes | K::EchoChance, M::Base) => has("Cascadable"),
        (K::SpellRepeatChance, M::Base) => has("Spell") && has("Unleashable"),
        (K::SpellCascadesPerSide, M::Base) | (K::CascadeSideArea, M::Inc) => {
            has("Spell") && has("Cascadable")
        }
        (K::AreaOfEffect, M::Inc | M::More) => has("Area"),
        (K::NamedBuffDuration(crate::rules::NamedBuff::OverflowingChalice), M::Base) => {
            local.can_overflowing_chalice(set) && crate::calc::is_pos_finite(value)
        }
        (K::SkillDuration, M::Inc | M::More) => {
            has("Duration") || local.arcane_surge_ms.is_some() || local.has_chalice_duration(set)
        }
        (K::StormBaseSpeed, M::Base) => has("Storm") && value > 0.,
        (K::StormSpeed, M::Inc | M::More) => has("Storm"),
        (K::Flag(F::StormSpawnsAtCaster | F::StormTargetsLocation), M::Flag) if value == 1. => {
            has("Storm")
        }
        (K::Flag(F::NovaTargetsLocation), M::Flag) if value == 1. => has("Nova"),
        (K::CorpseConsumeRadius | K::MaxCorpsesPerUse, M::Base) => {
            manual
                && !has("Aura")
                && !has("UsedByProxy")
                && !has("Persistent")
                && !has("Triggered")
                && value > 0.
        }
        (K::GroundDuration, M::Inc | M::More) => has("CreatesGroundEffect"),
        (K::GroundRadiusGrowthPerSec | K::GroundRadiusGrowthMax, M::Base) => {
            has("CreatesGroundEffect") && value > 0.
        }
        (K::Flag(F::GroundCannotTrigger), M::Flag) if value == 1. => has("CreatesGroundEffect"),
        (K::CursePacifyPct | K::CursePacifyImmunity, M::Base) => {
            manual
                && has("AppliesCurse")
                && !has("Aura")
                && !set
                    .implicit_stats
                    .iter()
                    .any(|s| s == "curse_apply_as_aura")
                && value > 0.
        }
        (K::HexTransferTargets, M::Base) => has("AppliesCurse") && value > 0.,
        // The type checker also considers cooldowns added by sibling supports.
        // A repeating buff alone has no stored uses.
        (K::CooldownUses, M::Base | M::More) | (K::LifeOnCooldown, M::Base) => {
            !has("Instant") && (has("Cooldown") || added_cooldown)
        }
        (K::CooldownRecovery, M::Inc | M::More) => {
            has("Cooldown") || has("AffectedByCooldownRate") || added_cooldown
        }
        (K::CurseDelay, M::Inc | M::More) => has("AppliesCurse"),
        (K::MovementPenalty, M::Inc | M::More) => manual && has("UsableWhileMoving"),
        (K::Speed, M::Inc | M::More) => can_cast(set),
        (K::Flag(F::CannotConsumeCharges), M::Flag) if value == 1. => {
            super::spell::charge_kind(set) != TagMask::NONE
        }
        (K::ChargeRetention | K::ChargeDoubleEffect, M::Base) => {
            super::spell::charge_kind(set) != TagMask::NONE
        }
        (K::SlowPotency, M::Inc | M::More) => {
            has("AppliesCurse")
                && pack
                    .skill_level_slice(&set.effect_id, 0)
                    .first()
                    .is_some_and(|lv| lv.level_stats.iter().any(|(id, _)| id == SLOW))
                || set.constant(super::MOVE_SLOW) < 0.
        }
        (K::AdditionalRemnantChance | K::DuplicateRemnantPickupChance, M::Base)
        | (K::RemnantPickupRange | K::RemnantEffect, M::Inc | M::More) => has("GeneratesRemnants"),
        (K::OnHitChance | K::KnockbackLimit, M::Base)
        | (K::KnockbackDistance | K::BlindEffect, M::Inc | M::More) => real_hit,
        // This preview describes the links. It never scales a fixed overkill amount.
        (K::Damage, M::More) => {
            has("Hit") && has("Herald") && ctx.matches(TagMask::ELEM, TagMask::NONE)
        }
        _ => false,
    };
    let scope = ctx
        | super::spell::charge_kind(set)
        | TagMask::ECHO
        | TagMask::IGNITE
        | TagMask::FREEZE
        | TagMask::SHOCK
        | TagMask::KNOCKBACK
        | TagMask::BLIND
        | TagMask::MAIM
        | TagMask::MANA
        | TagMask::LIFE
        | TagMask::ES
        | TagMask::WARD
        | TagMask::HAZARD
        | TagMask::TRAP;
    (allowed && scope.matches(req, exc)).then_some(T::Player)
}
