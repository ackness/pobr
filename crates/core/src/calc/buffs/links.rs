//! Route a support to its own persistent skill or the member that skill creates.
use super::{LocalBonuses, has_ci};
use crate::resolve::gems::has_any_cost;
use crate::{
    AggMode as M, BindingRegistry, EffectOp, FlagId as F, GamePack, ModKey as K,
    SkillStatSetRecord, StatSlot, TagMask, TargetSel as T,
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
        let Some(ops) = registry
            .single_ops(&slot.stat_id)
            .filter(|ops| !ops.is_empty())
        else {
            return false;
        };
        if !damaging && local.inert_without_hit(set, pack, slot.value, &ops) {
            local.count += 1;
            return true;
        }
        // Free triggers and reservations can ignore cost and efficiency modifiers.
        // Mana conversion and extra costs still require an actual payer.
        let has = |ty| has_ci(&set.skill_types, ty);
        let fixed_cost =
            has("Triggered") && has("InbuiltTrigger") || has("Persistent") && has("HasReservation");
        if !fixed_cost || has_any_cost(pack, set) || !ops.iter().all(is_cost_adjustment) {
            return false;
        }
        if self.hit && !self.direct && !self.cost {
            local.hit_links.push((source.into(), slot.clone(), false));
        } else {
            local.count += 1;
        }
        true
    }
}

fn is_cost_adjustment(op: &EffectOp) -> bool {
    matches!(
        op,
        EffectOp::Mod {
            target: T::SupportedSkill | T::Player,
            key: K::Cost | K::CostEfficiency,
            ..
        }
    )
}

fn is_cost_mod(op: &EffectOp) -> bool {
    is_cost_adjustment(op)
        || matches!(
            op,
            EffectOp::Mod {
                target: T::SupportedSkill | T::Player,
                key: K::ExtraCost | K::ManaCostToLife,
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
        let Some(ops) = registry.single_ops(&slot.stat_id) else {
            return false;
        };
        let is_charged_exposure = matches!(
            ops.as_ref(),
            [EffectOp::Mod {
                key: K::ExposureDuration,
                req: TagMask::SHOCK,
                ..
            } | EffectOp::Mod {
                key: K::ExposureEffect,
                ..
            }]
        );
        is_charged_exposure && self.bind_registered(slot, set, &ops, pack, Some(link))
    }

    pub fn bind_charged_mark_shock_inert(&mut self, slot: &StatSlot) -> bool {
        let ok = self.charged_mark.is_some()
            && slot.stat_id == "support_innervate_chance_to_shock_+%_final";
        self.count += usize::from(ok);
        ok
    }

    fn inert_without_hit(
        &self,
        set: &SkillStatSetRecord,
        pack: &GamePack,
        value: f64,
        ops: &[EffectOp],
    ) -> bool {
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
        ops.iter().all(|op| match op {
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
                    fixed_storm && *req == TagMask::STORM && value.fract() == 0.
                }
                _ => false,
            },
            _ => false,
        })
    }

    pub fn is_cost_only_slots(registry: &BindingRegistry, slots: &[StatSlot]) -> bool {
        let mut rolls = slots.iter().filter(|s| s.value != 0.).peekable();
        rolls.peek().is_some()
            && rolls.all(|s| {
                registry
                    .single_ops(&s.stat_id)
                    .is_some_and(|ops| !ops.is_empty() && ops.iter().all(is_cost_mod))
            })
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
            _ => {
                return registry
                    .single_ops(id)
                    .is_some_and(|ops| self.bind_registered(slot, set, &ops, pack, link));
            }
        }
        self.count += 1;
        true
    }

    fn bind_registered(
        &mut self,
        slot: &StatSlot,
        set: &SkillStatSetRecord,
        ops: &[EffectOp],
        pack: &GamePack,
        link: Option<(&str, bool)>,
    ) -> bool {
        if matches!(ops, [EffectOp::NoCombatEffect]) {
            self.cosmetic += 1;
            return true;
        }
        let distance = link.is_some_and(|(_, known)| known);
        let has_ramp = ops.iter().any(super::scope::requires_distance);
        if !self.bind_ops(set, pack, ops, slot.value, distance, false) {
            // A support roll is covered only when its owner has a real hit source.
            // Defer missing enemy_distance checks on DistanceRamp hit links until settle_hits
            // so non-settling skills still fail closed as unmodeled_buff_support.
            let Some((instance, _)) = link else {
                return false;
            };
            if !has_ci(&set.skill_types, "Hit")
                || !self.bind_ops(set, pack, ops, slot.value, distance || has_ramp, true)
            {
                return false;
            }
            self.hit_links
                .push((instance.into(), slot.clone(), has_ramp));
            return true;
        }
        if let Some((source, _)) = link
            && self.record_deferred_link(source, slot, set, pack, ops)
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
        if ops.iter().all(is_cost_mod) && !has_any_cost(pack, set) {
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
