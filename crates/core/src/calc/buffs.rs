//! Settle linked support modifiers in the context of their owning skill.
use std::collections::BTreeMap;

use super::{ModStore, StatSnapshot, skill_elem_mask, skill_types_to_mask, survival::Survival};
use crate::StatSlot;
use crate::plugins::Shade;
use crate::plugins::companions::CompanionPack;
use crate::resolve::{UnsupLog, has_ci};
use crate::{GamePack, ModKey as K, SkillLevelRecord, SkillStatSetRecord, TagMask, TargetSel};

const BARRAGE_PER_CHARGE: &str = "empower_barrage_number_of_barrage_repeats_per_frenzy_charge";
const OVERKILL: &str = "herald_of_ash_overkill_threshold_%";
const SLOW: &str = "base_skill_debuff_action_speed_+%_final_to_inflict";
const MOVE_SLOW: &str = "active_skill_base_slow_debuff_movement_speed_+%_final";
fn can_cast(set: &SkillStatSetRecord) -> bool {
    (has_ci(&set.skill_types, "Spell") || set.empowering_cry() || set.supported_mark())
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
pub(crate) const RECOUP: &str = "loyalty_%_of_redirected_damage_recouped_as_life_for_owner";

#[derive(Default)]
pub(crate) struct LocalBonuses {
    count: usize,
    cosmetic: usize,
    pub(crate) mods: ModStore,
    hit_links: Vec<(String, StatSlot)>,
    cost_links: Vec<(String, StatSlot)>,
    pub(crate) legion_links: Vec<(String, StatSlot)>,
    exposure_links: Vec<(TagMask, String, StatSlot)>,
    added_cooldown: Option<(f64, u16)>,
    pub(crate) arcane_surge_ms: Option<f64>,
    cost_multiplier: Option<f64>,
    support_spirit: f64,
    pub(crate) reservation: Option<TagMask>,
    pub(crate) death_delay: f64,
    ally_guard: f64,
    pub(crate) share: f64,
    pub(crate) recoup: f64,
    pub curse_inc: f64,
    pub aura_curse: Option<f64>,
    pub ground: Option<links::Ground>,
    remnant_delay: f64,
    shared: bool,
    mark: marks::Mark,
    charged_mark: Option<String>,
    retain: f64,
    rage: f64,
    details: Vec<(&'static str, f64)>,
}

impl LocalBonuses {
    pub(crate) fn curse_mult(
        &self,
        conditions: &std::collections::BTreeSet<crate::ConditionKey>,
    ) -> f64 {
        (1. + self.curse_inc / 100.).max(0.)
            * self.aura_curse.unwrap_or(1.)
            * super::enemy_debuff_mult(conditions)
    }
}

pub(super) mod debuff;
mod hits;
mod links;
pub(crate) use debuff::{debuff, debuff_input};
pub(crate) use links::curse_ground;
pub(super) mod marks;
mod remnants;

pub(super) mod spell;
mod stages;
pub(super) mod warcry;
use stages::Cycle;

// Do not consume any member if a linked native stat is missing.
fn take_stats<const N: usize>(
    stats: &mut BTreeMap<&str, f64>,
    keys: [&str; N],
) -> Option<[f64; N]> {
    keys.iter()
        .all(|k| stats.contains_key(k))
        .then(|| keys.map(|k| stats.remove(k).unwrap()))
}

/// Settled companion hit redirect target and link-vs-total split for recoup attribution.
#[derive(Debug, Clone)]
pub(crate) struct CompanionRedirect {
    pub skill_id: String,
    pub total_share: f64,
    pub link_share: f64,
    pub hit_taken: Option<f64>,
}

pub(crate) struct BuffInput {
    spell: Option<spell::Grant>,
    limit: Option<f64>,
    pub(super) charge_kind: TagMask,
    pub(crate) id: String,
    hit: Option<hits::Hit>,
    debuff: Option<debuff::Debuff>,
    pub(super) pack: Option<CompanionPack>,
    pub(super) shade: Option<Shade>,
    tags: TagMask,
    pub(crate) local: LocalBonuses,
    barrage: Option<[f64; 3]>,
    barrier: Option<[f64; 3]>,
    pub(super) charge_interval: Option<f64>,
    grant: Option<TagMask>,
    demon_loss_per_minute: Option<f64>,
    demon_cap: Option<f64>,
    cooldown_after_form: bool,
    radius: Option<f64>,
    area_per_stage: f64,
    knockback_per_stage: f64,
    innate_knockback: bool,
    creates_ground: bool,
    uses: u16,
    costs: Option<super::skill::SkillCosts>,
    duration: Option<f64>,
    cooldown_ms: Option<f64>,
    repeat_ms: [Option<f64>; 2],
    cycle: Option<Cycle>,
    cry: Option<warcry::Warcry>,
    activation: Option<marks::Activation>,
    delay: Option<f64>,
    remnants: Option<remnants::Remnants>,
    cast_ms: Option<f64>,
    movement: Option<f64>,
    reservation_inc: f64,
    slow: Option<f64>,
    slower_expiry: Option<f64>,
}

impl BuffInput {
    pub(super) fn accepts_limit(&self, req: TagMask, exc: TagMask) -> bool {
        (self.limit.is_some() || self.shade.is_some_and(|s| s.limited))
            && self.tags.matches(req, exc)
    }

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
        let remnants = has_ci(&set.skill_types, "GeneratesRemnants")
            .then(|| remnants::Remnants::new(stats, &mut local));
        let reservation_inc = stats
            .remove("base_reservation_efficiency_+%")
            .unwrap_or_default();
        let barrage = take_stats(
            stats,
            [
                BARRAGE_PER_CHARGE,
                "empower_barrage_cooldown_%_of_attack_time",
                "empowered_barrage_maximum_cooldown_ms",
            ],
        );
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
        let manual = local.aura_curse.is_none();
        let can_pay_cost = manual
            && (level.has_cost()
                || !has_ci(&set.skill_types, "Persistent")
                    && !has_ci(&set.skill_types, "HasReservation")
                    && !has_ci(&set.skill_types, "Triggered"));
        let costs = can_pay_cost.then(|| {
            let mut costs = super::SkillCosts::from(level);
            stats.retain(|id, v| !costs.bind(id, *v));
            costs
        });
        let move_slow = stats.remove(MOVE_SLOW).filter(|&v| v < 0.).map(|v| -v);
        let hit = hits::Hit::new(set, level, quality, stats, &mut local, pack, registry);
        if local.charged_mark.is_some() {
            stats.insert(marks::GROUND, 1.);
        }
        let n = stats.len();
        let shade = stats
            .get(Shade::LIFE)
            .and_then(|v| Shade::new(&set.skill_types, *v));
        if shade.is_some() {
            stats.remove(Shade::LIFE);
        }
        let debuff = debuff(set, |id| stats.get(id).copied().unwrap_or_default());
        if let Some(d) = debuff {
            stats.retain(|id, _| !d.params().0.contains(id));
        }
        // Native skill modifiers (including quality) have the same scope as linked ones.
        stats.retain(|id, v| {
            !local.detail(id, *v, set)
                && !registry.single_ops(id).is_some_and(|ops| {
                    matches!(
                        ops.as_ref(),
                        [crate::EffectOp::Mod {
                            key: K::CooldownRecovery | K::AreaOfEffect | K::SkillDuration,
                            ..
                        }]
                    ) && local.bind_ops(set, pack, &ops, *v, false, false)
                })
        });
        let limit =
            crate::resolve::instance_limit(&set.skill_types, stats.iter().map(|(&k, &v)| (k, v)));
        let spell = spell::Grant::take(stats, limit);
        let limit = limit.and_then(|key| stats.remove(key));
        let cycle = Cycle::take(stats);
        let barrier = take_stats(
            stats,
            [
                "aegis_unique_shield_max_value_from_%_armour_evasion",
                "aegis_unique_shield_max_value_unscalable_cap",
                "aegis_recharge_delay_ms",
            ],
        );
        let cry = warcry::Warcry::take(stats);
        let activation = marks::Activation::take(stats, &mut local, pack, level.level);
        let duration = stats
            .remove("base_skill_effect_duration")
            .or_else(|| stats.remove("skill_buff_grants_jagged_edge_base_buff_duration_ms"))
            .filter(|&ms| ms > 0.);
        let repeat_ms = [
            stats.remove("base_cooldown_modifiable_repeat_interval_ms"),
            stats.remove("base_secondary_cooldown_modifiable_repeat_interval_ms"),
        ];
        local.count += n - stats.len();
        let stat = |id: &str| stats.get(id).copied().filter(|v| *v > 0.0);
        let radius_id = "active_skill_base_area_of_effect_radius";
        // Herald explosions store their base radius on the secondary stat set.
        let radius = stat(radius_id).or_else(|| {
            if !has_ci(&set.skill_types, "Herald") {
                return None;
            }
            let explosion = pack.skill_set(&set.effect_id, 1)?;
            let level = pack.find_skill_level(&set.effect_id, 1, level.level)?;
            let radius =
                *crate::resolve::skill_stats(explosion, Some(level), quality).get(radius_id)?;
            (radius > 0.).then_some(radius)
        });
        let cooldown_ms = local
            .added_cooldown
            .map(|(ms, _)| ms)
            .or_else(|| (level.cooldown_ms > 0).then_some(f64::from(level.cooldown_ms)));
        let delay = stat("curse_delay_duration_ms");
        let cast_ms = (manual && can_cast(set) && level.cast_time_ms > 0)
            .then_some(f64::from(level.cast_time_ms));
        if companions.is_none()
            && demon_loss_per_minute.is_none()
            && barrage.is_none()
            && charge_interval.is_none()
            && grant.is_none()
            && remnants.is_none()
            && move_slow.is_none()
            && !level.has_cost()
            && local.is_empty()
            && hit.is_none()
            && reservation_inc == 0.
            && [radius, cooldown_ms, delay, cast_ms]
                .iter()
                .all(Option::is_none)
        {
            return None;
        }
        Some(Self {
            id: set.effect_id.clone(),
            hit,
            debuff,
            pack: companions,
            shade,
            tags: skill_types_to_mask(&set.skill_types) | skill_elem_mask(&set.skill_types),
            barrage,
            barrier,
            spell,
            limit,
            charge_kind: spell::charge_kind(set),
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
            creates_ground: has_ci(&set.skill_types, "CreatesGroundEffect"),
            uses: local.added_cooldown.map_or(level.stored_uses, |(_, n)| n),
            local,
            costs,
            duration,
            cooldown_ms,
            repeat_ms,
            cycle,
            cry,
            activation,
            delay,
            remnants,
            cast_ms,
            movement: (manual && has_ci(&set.skill_types, "UsableWhileMoving")).then(|| {
                stats
                    .get(super::ACTION_MOVEMENT)
                    .copied()
                    .unwrap_or_default()
            }),
            reservation_inc,
            slow: stats.get(SLOW).map(|v| -*v).or(move_slow),
            slower_expiry: stats
                .get("base_temporal_chains_other_buff_time_passed_+%_to_apply")
                .map(|v| -*v),
        })
    }

    pub(super) fn relevant_inputs(
        &self,
        conds: &mut std::collections::BTreeSet<crate::ConditionKey>,
        vars: &mut std::collections::BTreeSet<crate::ScenarioVar>,
    ) {
        use {crate::ConditionKey as C, crate::ScenarioVar as V};
        self.local.mods.collect_relevant(conds, vars);
        if self.local.mods.contains(K::BannerExposure) {
            conds.extend([C::BannerPlanted, C::EnemyInBanner]);
        }
        if self.pack.is_some() && self.local.share > 0. {
            vars.insert(V::MissingCompanionLifePct);
        }
        if self.demon_loss_per_minute.is_some() {
            vars.insert(V::DemonFlameStacks);
        }
        if self.area_per_stage != 0. || self.knockback_per_stage != 0. {
            vars.insert(V::WindDancerStacks);
        }
        if self.local.ally_guard > 0. {
            conds.insert(C::HasAllyInPresence);
        }
        if self.local.ground.is_some() {
            conds.insert(C::EnemyOutsideCursedGround);
        }
        if self.barrage.is_some() {
            vars.insert(V::FrenzyCharges);
        }
        if let Some(hit) = &self.hit
            && let Some(var) = hit.relevant_var()
        {
            vars.insert(var);
        }
        match self.debuff {
            Some(debuff::Debuff::Pulses(_)) => {
                vars.insert(V::FrostBombPulses);
            }
            Some(debuff::Debuff::Rod(_)) => {
                vars.insert(V::SecondsSinceRodAttached);
            }
            None => {}
        }
        if let Some(remnants) = &self.remnants {
            let purple = remnants.has_purple_flame();
            if self.local.remnant_delay > 0. || purple {
                vars.insert(V::SecondsSinceRemnantPickup);
            }
            if purple {
                vars.insert(V::PurpleFlames);
            }
        }
        if let Some(cry) = &self.cry {
            cry.relevant_inputs(conds, vars);
        }
        if let Some(grant) = &self.spell {
            vars.insert(grant.input());
            if matches!(grant, spell::Grant::Pinnacle(_)) {
                vars.insert(V::PowerCharges);
            }
        }
        if let Some(act) = &self.activation {
            vars.insert(act.relevant_var());
        }
        if let Some(cycle) = &self.cycle {
            cycle.relevant_vars(vars);
        }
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
        self.remnants
            .as_mut()
            .is_some_and(|remnants| remnants.bind_colour(slot))
    }

    pub(super) fn shade_life(&self, mods: &ModStore, snap: &StatSnapshot) -> Option<f64> {
        let shade = self.shade?;
        let player = mods
            .view(TargetSel::Player, snap)
            .for_skill(&self.local.mods);
        Some(shade.max_life(player))
    }

    // Use character ratings, before any modifier to how we defend against a specific hit.
    pub(super) fn barrier(&self, snap: &StatSnapshot) -> Option<(f64, f64)> {
        let [pct, cap, delay] = self.barrier?;
        let amount = (snap.armour + snap.evasion) * pct / 100.;
        Some((amount.min(cap).max(0.), delay / 1000.))
    }

    // One fraction is shared by the eligible pack. Never add fractions from multiple links.
    pub(super) fn hit_share(
        buffs: &[Self],
        other_companions: usize,
        mods: &ModStore,
        snap: &StatSnapshot,
        gate: &mut crate::CoverageGate,
    ) -> ((f64, f64), Option<CompanionRedirect>) {
        let passive = mods
            .view(TargetSel::Player, snap)
            .base(K::HitDamageRedirect, TagMask::COMPANION)
            / 100.;
        let pack_capacity = |buff: &Self, group: &CompanionPack| {
            let view = mods
                .view(TargetSel::Minion, snap)
                .for_skill(&buff.local.mods);
            let missing = snap
                .var(crate::ScenarioVar::MissingCompanionLifePct)
                .clamp(0., 100.);
            group.member.max_life(view, CompanionPack::ATTACK) * group.size * (1. - missing / 100.)
        };
        let pack_count = buffs.iter().filter(|b| b.pack.is_some()).count();
        let total_companions = pack_count + other_companions;
        let eligible = || buffs.iter().filter(|b| b.local.share > 0.);
        if let Some(buff) = eligible().next() {
            if let Some(group) = &buff.pack
                && eligible().nth(1).is_none()
            {
                let link_share = buff.local.share;
                let mut total_share = link_share;
                if passive > 0. {
                    if total_companions > 1 {
                        gate.unsupported.log(
                            "defence",
                            "companion_takes_%_damage_before_you",
                            passive * 100.,
                            "ambiguous_companion_redirect",
                        );
                    } else {
                        total_share = (link_share + passive).clamp(0., 1.);
                    }
                }
                gate.modeled_slots += 1;
                return (
                    (total_share, pack_capacity(buff, group)),
                    Some(CompanionRedirect {
                        skill_id: buff.id.clone(),
                        total_share,
                        link_share,
                        hit_taken: None,
                    }),
                );
            }
            for b in eligible() {
                gate.unsupported.log(
                    &b.id,
                    SHARE,
                    b.local.share * 100.,
                    "ambiguous_companion_redirect",
                );
            }
            return ((0., 0.), None);
        }
        if passive > 0. {
            if total_companions == 1
                && other_companions == 0
                && let Some(buff) = buffs.iter().find(|b| b.pack.is_some())
                && let Some(group) = &buff.pack
            {
                let total_share = passive.clamp(0., 1.);
                return (
                    (total_share, pack_capacity(buff, group)),
                    Some(CompanionRedirect {
                        skill_id: buff.id.clone(),
                        total_share,
                        link_share: 0.,
                        hit_taken: None,
                    }),
                );
            }
            let reason = if total_companions == 0 {
                "missing_companion_source"
            } else if total_companions == 1 {
                "unmodeled_companion_redirect"
            } else {
                "ambiguous_companion_redirect"
            };
            gate.unsupported.log(
                "defence",
                "companion_takes_%_damage_before_you",
                passive * 100.,
                reason,
            );
        }
        ((0., 0.), None)
    }

    // Dynamic cooldowns use the empowered action's time before its own recharge or reload cap.
    pub(super) fn timing(
        &self,
        player: super::ModView<'_>,
        attack_ms: Option<f64>,
        row: &mut BTreeMap<String, f64>,
    ) {
        let tags = self.tags;
        let l = &self.local;
        let p = player.for_skill(&l.mods);
        let mut put = |name: &str, value| {
            row.insert(name.to_owned(), value);
        };
        let base_ms = match (self.barrage, attack_ms, self.cooldown_ms) {
            (Some([_, pct, cap]), Some(ms), Some(base)) => Some((base + ms * pct / 100.).min(cap)),
            _ => self.cooldown_ms,
        };
        let cooldown = p.cooldown(tags, base_ms, self.uses);
        if cooldown.uses > 0. {
            put("cooldown_uses", cooldown.uses);
        }
        if base_ms.is_some()
            || self.repeat_ms.iter().any(Option::is_some)
            || cooldown.uses > 0.
            || l.mods.contains(K::CooldownRecovery)
        {
            put("cooldown_recovery_mult", 100. * cooldown.recovery);
        }
        // A use can start a cooldown and also create an independently repeating effect.
        let [repeat, secondary] = self
            .repeat_ms
            .map(|ms| super::skill::Cooldown::interval(ms, cooldown.recovery));
        if let Some(seconds) = repeat {
            put("interval_seconds", seconds);
        }
        if let Some(seconds) = secondary {
            put("secondary_interval_seconds", seconds);
        }
        let timer = if self.cooldown_after_form {
            "cooldown_after_form_seconds"
        } else if repeat.is_some() {
            "cooldown_seconds"
        } else {
            "interval_seconds"
        };
        cooldown.report(timer, &mut put);
        if let Some(cycle) = &self.cycle {
            cycle.project(
                repeat,
                self.duration.unwrap_or_default() * p.duration_mult(tags),
                &mut put,
            );
        }
    }

    pub(super) fn settle(
        &self,
        actors: &super::ActorInputs,
        snap: &mut StatSnapshot,
        survival: &mut Survival,
        gate: &mut crate::CoverageGate,
        order: Option<crate::plugins::companions::PackOrder>,
        build: &crate::BuildSpec,
    ) -> BTreeMap<String, f64> {
        let mods = &actors.mods;
        let tags = self.tags;
        let l = &self.local;
        let mut row: BTreeMap<_, _> = l
            .details
            .iter()
            .map(|&(id, v)| (id.to_owned(), v))
            .collect();
        let mut put = |name: &str, value| {
            row.insert(name.to_owned(), value);
        };
        if let Some(group) = &self.pack {
            let view = mods.view(TargetSel::Minion, snap);
            let mv = if build.active_minion.is_some()
                && build
                    .skill_level
                    .as_ref()
                    .is_some_and(|(id, _)| id == &self.id)
            {
                view
            } else {
                view.for_skill(&l.mods)
            };
            for (name, value) in group.settle(
                self,
                mv,
                build,
                order,
                survival.companion_redirect.as_ref(),
                gate,
            ) {
                put(name, value);
            }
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
        if let Some((capacity, seconds)) = self.barrier(snap) {
            let key = if p.flag(crate::FlagId::BarrierAllHits, TagMask::NONE) {
                "hit_barrier"
            } else {
                "elemental_barrier"
            };
            put(key, capacity);
            put("barrier_recharge_seconds", seconds);
        }
        if let Some(base) = self.limit {
            put("skill_limit", p.skill_limit(tags, base));
        }
        if let Some(shade) = self.shade {
            shade.report(p, tags, &mut put);
        }
        if tags.matches(TagMask::HERALD | TagMask::ELEM, TagMask::NONE) {
            let hit = l.mods.view(TargetSel::Player, snap);
            put(
                "supported_elemental_hit_mult",
                100. * hit.hit_damage_mult(tags, 0.),
            );
        }
        let mut paid_cost = false;
        if let Some(costs) = &self.costs {
            let cost = p.costs(
                tags,
                costs,
                l.cost_multiplier.unwrap_or(1.),
                None,
                &self.id,
                gate,
            );
            paid_cost = !cost.is_empty();
            for (key, value) in cost {
                put(&key, value);
            }
        }
        if paid_cost {
            gate.modeled_slots += l.cost_links.len();
        } else {
            for (id, slot) in &l.cost_links {
                gate.unsupported
                    .log(id, &slot.stat_id, slot.value, "unmodeled_buff_support");
            }
        }
        if l.mods.contains(K::PoolLossOnUsePct) {
            let frac = p.base(K::PoolLossOnUsePct, tags).clamp(0., 100.) / 100.;
            put("life_loss_on_use", survival.max_life * frac);
            put("mana_loss_on_use", survival.max_mana * frac);
            put("es_loss_on_use", survival.max_es * frac);
        }
        if l.mods.contains(K::RearmChance)
            || tags.matches(TagMask::HAZARD, TagMask::NONE) && p.base(K::RearmChance, tags) > 0.
            || tags.matches(TagMask::TRAP, TagMask::NONE) && p.base(K::RearmChance, tags) > 0.
        {
            let chance = p.base(K::RearmChance, tags).max(0.);
            put("rearm_chance_pct", chance);
            put("expected_rearms", chance / 100.);
        }
        if self.reservation_inc != 0. || l.reservation.is_some() {
            let owner = l.reservation.unwrap_or(tags) | TagMask::SPIRIT;
            let efficiency = p.mult_with_inc(K::ReservationEfficiency, owner, self.reservation_inc);
            if self.reservation_inc != 0. || efficiency != 1. {
                put("reservation_efficiency_mult", 100. * efficiency);
            }
            let amount = p.mult(K::ReservationAmount, owner);
            if amount != 1. {
                put("reservation_amount_mult", 100. * amount);
            }
        }
        if let Some(change) = self.movement {
            put(
                "opening_movement_speed_pct",
                p.opening_speed(tags, survival.movement_speed, change),
            );
        }
        if let Some(ms) = self.cast_ms {
            let speed = p.action_speed(tags, tags.matches(TagMask::SPELL, TagMask::NONE));
            put("cast_speed_mult", 100. * speed);
            if speed > 0. {
                put("cast_time_seconds", ms / 1000. / speed);
            }
        }
        if let Some(base) = self.slow {
            // Temporal Chains is both a curse and a slow. Rarity affects each separately.
            let rarity = super::enemy_debuff_mult(&snap.conditions);
            let mult =
                p.mult_with_inc(K::SlowPotency, tags, l.curse_inc) * l.aura_curse.unwrap_or(1.);
            let magnitude = if tags.matches(TagMask::CURSE, TagMask::NONE) {
                (base * mult * rarity).floor() * rarity
            } else {
                base * mult * rarity
            };
            put("slow_magnitude_pct", magnitude);
        }
        if let Some(base) = self.slower_expiry {
            put(
                "slower_expiry_pct",
                (base * l.curse_mult(&snap.conditions))
                    .round()
                    .clamp(0., 75.),
            );
        }
        if self.hit.is_some()
            && p.flag(crate::FlagId::CannotBuild, TagMask::ELEM | TagMask::AILMENT)
        {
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
        p.echoes(tags, &mut put);
        let exposures =
            (!l.exposure_links.is_empty() || l.mods.contains(K::BannerExposure)).then(|| {
                let events = self.exposure_events(build, actors, snap, gate);
                p.exposures(tags, [0.; 5], Some(events), &mut put)
            });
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
            if l.mods.contains(K::KnockbackLimit) {
                put(
                    "knockback_distance_limit_m",
                    p.base(K::KnockbackLimit, tags),
                );
            }
            if self.innate_knockback {
                put("knockback_chance", 1.);
            }
            put(
                "knockback_distance_mult",
                p.mult(K::KnockbackDistance, tags) * (100. + stages * self.knockback_per_stage),
            );
        }
        if self.radius.is_some() || l.mods.contains(K::AreaOfEffect) {
            let area = if matches!(self.spell, Some(spell::Grant::Tempest(_))) {
                1.
            } else {
                p.mult(K::AreaOfEffect, tags) * (1.0 + stages * self.area_per_stage / 100.0)
            };
            put("area_mult", 100.0 * area);
            if let Some(base) = self.radius {
                put("radius_m", super::area_radius(base, area));
            }
        }
        let duration = p.duration_mult(tags);
        if l.ally_guard > 0. {
            let ally = snap.has_cond(crate::ConditionKey::HasAllyInPresence);
            put("ally_guard", if ally { snap.max_life / 10. } else { 0. });
            put("ally_guard_seconds", l.ally_guard * duration);
            put("ally_guard_interval_seconds", 6.);
        }
        let infinite_curse = tags.matches(TagMask::CURSE, TagMask::NONE)
            && p.flag(crate::FlagId::InfiniteCurseDuration, tags);
        let mut curse_duration_s = None;
        if infinite_curse {
            put("infinite_duration", 1.);
        } else if self.duration.is_some()
            || l.mods.contains(K::SkillDuration)
            || l.arcane_surge_ms.is_some()
        {
            put("duration_mult", 100.0 * duration);
            if let Some(ms) = self.duration {
                let s = ms * duration / 1000.0;
                curse_duration_s = Some(s);
                put("duration_seconds", s);
            }
            if let Some(ms) = l.arcane_surge_ms {
                put("arcane_surge_duration_seconds", ms * duration / 1000.0);
            }
        }
        if tags.matches(TagMask::CURSE, TagMask::NONE) {
            let pacify_pct = p.base(K::CursePacifyPct, tags);
            if pacify_pct > 0. {
                put("pacify_final_pct", pacify_pct);
                let seconds = if infinite_curse {
                    0.
                } else {
                    curse_duration_s.unwrap_or_default() * (pacify_pct / 100.).clamp(0., 1.)
                };
                put("pacify_seconds", seconds);
            }
            let immunity = p.base(K::CursePacifyImmunity, tags);
            if immunity > 0. {
                put(
                    "pacify_immunity_seconds",
                    if infinite_curse { 0. } else { immunity },
                );
            }
            let transfer = p.base(K::HexTransferTargets, tags);
            if transfer > 0. {
                put("hex_transfer_targets", transfer);
            }
        }
        let storm_speed = p.base(K::StormBaseSpeed, tags);
        if storm_speed > 0. {
            put(
                "storm_travel_speed_mps",
                storm_speed * p.mult(K::StormSpeed, tags),
            );
        }
        if p.flag(crate::FlagId::StormSpawnsAtCaster, tags) {
            put("storm_spawns_at_caster", 1.);
        }
        if p.flag(crate::FlagId::StormTargetsLocation, tags) {
            put("storm_targets_location", 1.);
        }
        let corpse_radius = p.base(K::CorpseConsumeRadius, tags);
        if corpse_radius > 0. {
            put("corpse_consume_radius_m", corpse_radius);
        }
        let max_corpses = p.base(K::MaxCorpsesPerUse, tags);
        if max_corpses > 0. {
            put("max_corpses_per_use", max_corpses);
        }
        if self.creates_ground {
            let ground_dur = p.mult(K::GroundDuration, tags);
            if ground_dur != 1. {
                put("ground_duration_mult", 100. * ground_dur);
            }
            if p.flag(crate::FlagId::GroundCannotTrigger, tags) {
                put("ground_cannot_trigger", 1.);
            }
            let growth = p.base(K::GroundRadiusGrowthPerSec, tags);
            if growth > 0. {
                put("ground_radius_growth_per_s_pct", growth);
            }
            let cap = p.base(K::GroundRadiusGrowthMax, tags);
            if cap > 0. {
                put("ground_radius_growth_max_pct", cap);
            }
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
        let mut barrage_repeats = 0.;
        if let Some([per, ..]) = self.barrage {
            let (charges, double, left) = p.charge_use(TagMask::FRENZY);
            barrage_repeats = charges * per * (1. + double);
            put("expected_charges_left", left);
        }
        if let Some(remnants) = &self.remnants {
            snap.gain_all_as[crate::DamageType::Chaos.idx()] +=
                remnants.settle(p, l, tags, survival, put);
        }
        if let Some(exposures) = exposures {
            snap.exposures = exposures;
        }
        self.mark(
            build.scenario.active_mark.as_ref() == Some(&self.id),
            mods,
            snap,
            &mut row,
        );
        snap.barrage_repeats += barrage_repeats;
        gate.modeled_slots += l.count;
        gate.no_combat_slots += l.cosmetic;
        row
    }
}
