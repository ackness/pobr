//! Settle linked support modifiers in the context of their owning skill.
use std::collections::BTreeMap;

use super::{ModStore, StatSnapshot, skill_elem_mask, skill_types_to_mask, survival::Survival};
use crate::StatSlot;
use crate::plugins::Shade;
use crate::plugins::companions::CompanionPack;
pub(crate) use crate::plugins::companions::{CompanionRedirect, RECOUP, SHARE};
use crate::resolve::{UnsupLog, has_ci};
use crate::{GamePack, ModKey as K, SkillLevelRecord, SkillStatSetRecord, TagMask, TargetSel};

const BARRAGE_PER_CHARGE: &str = "empower_barrage_number_of_barrage_repeats_per_frenzy_charge";
const OVERKILL: &str = "herald_of_ash_overkill_threshold_%";
const SLOW: &str = "base_skill_debuff_action_speed_+%_final_to_inflict";
const MOVE_SLOW: &str = "active_skill_base_slow_debuff_movement_speed_+%_final";
fn variable_attack_time(set: &SkillStatSetRecord) -> bool {
    has_ci(&set.skill_types, "Attack")
        && ![
            "Instant",
            "FixedAttackTime",
            "NoAttackOrCastTime",
            "Triggered",
            "UsedByProxy",
        ]
        .iter()
        .any(|ty| has_ci(&set.skill_types, ty))
}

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

#[derive(Default)]
pub(crate) struct LocalBonuses {
    count: usize,
    cosmetic: usize,
    pub(crate) mods: ModStore,
    hit_links: Vec<(String, StatSlot, bool)>,
    cost_links: Vec<(String, StatSlot, bool)>,
    pub(crate) legion_links: Vec<(String, StatSlot)>,
    exposure_links: Vec<(TagMask, String, StatSlot)>,
    added_cooldown: Option<(f64, u16)>,
    has_cooldown: bool,
    pub(crate) arcane_surge_ms: Option<f64>,
    pub(crate) conflux: Option<f64>,
    chalice_duration: bool,
    cost_multiplier: Option<f64>,
    support_spirit: f64,
    pub(crate) reservation: Option<TagMask>,
    pub(crate) death_delay: f64,
    ally_guard: f64,
    pub(crate) share: f64,
    pub(crate) recoup: f64,
    pub(crate) aura_chill_pct: Option<f64>,
    pub curse_inc: f64,
    pub aura_curse: Option<f64>,
    pub(crate) ignores_curse_limit: bool,
    pub(crate) offering_effect_pct: f64,
    pub ground: Option<links::Ground>,
    remnant_delay: f64,
    shared: bool,
    mark: marks::Mark,
    charged_mark: Option<String>,
    gale_interval_ms: Option<f64>,
    pub(crate) mysticism: Option<(f64, f64)>,
    retain: f64,
    rage: f64,
    details: Vec<(&'static str, f64)>,
}

impl LocalBonuses {
    pub(crate) fn add_modeled(&mut self, n: usize) {
        self.count += n;
    }

    pub(crate) fn set_aura_chill_pct(&mut self, pct: f64) {
        self.aura_chill_pct = Some(pct);
        self.count += 1;
    }

    pub(super) fn can_overflowing_chalice(&self, set: &SkillStatSetRecord) -> bool {
        self.has_cooldown
            && !has_ci(&set.skill_types, "Triggered")
            && !has_ci(&set.skill_types, "UsedByProxy")
    }

    pub(super) fn has_chalice_duration(&self, set: &SkillStatSetRecord) -> bool {
        self.chalice_duration && self.can_overflowing_chalice(set)
    }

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
pub(super) mod hits;
mod links;
pub(crate) use debuff::{debuff, debuff_input};
pub(crate) use links::{SupportBindings, curse_ground};
pub(super) mod marks;
mod named;
pub(super) mod remnants;

pub(super) mod spell;
mod stages;
pub(super) use named::inject_actor_buffs;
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

fn take_attrition(stats: &mut BTreeMap<&str, f64>) -> Option<[f64; 3]> {
    const KEYS: [&str; 3] = [
        "skill_attrition_hit_damage_+%_final_vs_rare_or_unique_enemy_per_second_ever_in_presence_up_to_max",
        "skill_attrition_presence_max_seconds",
        "skill_attrition_culling_strike_at_x_or_more_stacks",
    ];
    if *stats.get(KEYS[0])? <= 0. || *stats.get(KEYS[1])? < 0. {
        return None;
    }
    take_stats(stats, KEYS)
}

fn take_blood_harvest(stats: &mut BTreeMap<&str, f64>) -> Option<f64> {
    const KEYS: [&str; 2] = [
        "skill_grants_gain_blood_tithe_instead_of_recovering_life_from_leech_if_no_blood_harvest",
        "skill_grants_lose_all_blood_tithe_when_at_x_to_gain_blood_harvest",
    ];
    if *stats.get(KEYS[0])? != 1. || *stats.get(KEYS[1])? <= 0. {
        return None;
    }
    take_stats(stats, KEYS).map(|[_, threshold]| threshold)
}

#[derive(Clone, Copy)]
pub(crate) struct Offering {
    base_life: f64,
    effect_pct: f64,
    hit_threshold_pct: f64,
    linger_ms: f64,
    damage_taken_more_pct: f64,
    linger_damage_taken_pct: f64,
}

impl Offering {
    pub(crate) fn variety(effect_id: &str) -> Option<&'static str> {
        match effect_id {
            "PainOfferingPlayer" => Some("Metadata/Monsters/OfferingSpike/PainOfferingSpike"),
            "SoulOfferingPlayer" => Some("Metadata/Monsters/OfferingSpike/PowerOfferingSpike"),
            "BoneOfferingPlayer" => Some("Metadata/Monsters/OfferingSpike/BoneOfferingSpike"),
            _ => None,
        }
    }

    fn take(
        set: &SkillStatSetRecord,
        level: &SkillLevelRecord,
        stats: &mut BTreeMap<&str, f64>,
        effect_pct: f64,
        pack: &GamePack,
    ) -> Option<Self> {
        let variety_id = Self::variety(&set.effect_id)?;
        let variety = crate::resolve::find_minion_variety(pack, variety_id).ok()?;
        let (_, ml) = crate::resolve::minion_level(pack, level.level, 0).ok()?;
        let base_life =
            f64::from(ml.ally_life.max(0)) * (f64::from(variety.life_mult.max(0)) / 100.);
        if stats.get("base_secondary_skill_effect_duration")
            == stats.get("base_skill_effect_duration")
        {
            stats.remove("base_secondary_skill_effect_duration");
        }
        let hit_threshold_pct = stats
            .remove("bone_offering_hit_threshold_%_of_maximum_life")
            .unwrap_or_default();
        let linger_ms = stats
            .remove("bone_offering_after_shield_loss_buff_duration_ms")
            .unwrap_or_default();
        let scaled = |v: f64| (v * effect_pct / 100.).trunc();
        let linger_damage_taken_pct = stats
            .remove("bone_offering_damage_taken_+%_final_after_shield_loss")
            .map_or(0., scaled);
        let damage_taken_more_pct = stats
            .get("bone_offering_damage_taken_+%_final")
            .copied()
            .map_or(0., scaled);
        Some(Self {
            base_life,
            effect_pct,
            hit_threshold_pct,
            linger_ms,
            damage_taken_more_pct,
            linger_damage_taken_pct,
        })
    }
}

pub(crate) struct BuffInput {
    spell: Option<spell::Grant>,
    limit: Option<f64>,
    pub(super) charge_kind: TagMask,
    pub(crate) id: String,
    hit: Option<hits::Hit>,
    debuff: Option<debuff::Debuff>,
    pub(crate) pack: Option<CompanionPack>,
    pub(crate) offering: Option<Offering>,
    pub(super) shade: Option<Shade>,
    pub(super) tags: TagMask,
    pub(super) is_temp_minion: bool,
    pub(crate) local: LocalBonuses,
    barrage: Option<[f64; 3]>,
    barrier: Option<[f64; 3]>,
    darkness_guard: Option<[f64; 2]>,
    pub(super) attrition: Option<[f64; 3]>,
    barkskin_pct: Option<f64>,
    pub(super) blood_harvest: Option<f64>,
    pub(super) charge_interval: Option<f64>,
    grant: Option<TagMask>,
    demon_loss_per_minute: Option<f64>,
    demon_cap: Option<f64>,
    cooldown_after_form: bool,
    radius: Option<f64>,
    secondary_radius: Option<f64>,
    unscalable_radius: Option<f64>,
    area_per_stage: f64,
    knockback_per_stage: f64,
    innate_knockback: bool,
    creates_ground: bool,
    uses: u16,
    manual_use: bool,
    costs: Option<super::skill::SkillCosts>,
    duration: Option<f64>,
    secondary_duration: Option<f64>,
    prey_kill_life_recovery_pct: Option<f64>,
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
    pub(crate) fn is_offering(effect_id: &str) -> bool {
        Offering::variety(effect_id).is_some()
    }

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
        let manual_use = manual
            && !has_ci(&set.skill_types, "Persistent")
            && !has_ci(&set.skill_types, "HasReservation")
            && !has_ci(&set.skill_types, "Triggered");
        let can_pay_cost = manual && (level.has_cost() || manual_use);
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
        let offering = Offering::take(set, level, stats, local.offering_effect_pct, pack);
        // Report the on-kill spread limits without assuming a kill or nearby enemies.
        if has_ci(&set.skill_types, "Herald")
            && let Some([radius, targets, hinder]) = take_stats(
                stats,
                [
                    "herald_of_agony_poison_spread_on_kill_radius_base_magnitude_to_grant",
                    "skill_spreads_each_poison_X_times_across_available_targets_when_spreading_poisons",
                    "hinder_chance_%_on_spreading_poioson",
                ],
            )
        {
            local.details.extend([
                ("poison_spread_base_radius_m", radius / 10.),
                ("poison_spread_targets", targets),
                ("poison_spread_hinder_pct", hinder),
            ]);
        }
        let shade = stats
            .get(Shade::LIFE)
            .and_then(|v| Shade::new(&set.skill_types, *v));
        if shade.is_some() {
            stats.remove(Shade::LIFE);
        }
        let debuff = debuff(set, |id| stats.get(id).copied().unwrap_or_default());
        if let Some(d) = debuff {
            stats.retain(|id, v| {
                if let Some((name, val)) = d.delivery_detail(id, *v) {
                    local.details.push((name, val));
                    return false;
                }
                !d.owns_stat(id)
            });
        }
        // Native skill modifiers (including quality) have the same scope as linked ones.
        stats.retain(|id, v| {
            !local.detail(id, *v, set)
                && !registry.single_ops(id).is_some_and(|ops| {
                    matches!(
                        ops.as_ref(),
                        [crate::EffectOp::Mod {
                            key: K::CooldownRecovery
                                | K::AreaOfEffect
                                | K::SkillDuration
                                | K::DetonationTime
                                | K::Flag(
                                    crate::FlagId::InfiniteInfusionPickupRange
                                        | crate::FlagId::LightRadiusToAreaOfEffect,
                                ),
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
        let darkness_guard = take_stats(
            stats,
            [
                "skill_buff_grants_gain_X_guard_per_darkness_consumed",
                "skill_buff_grants_guard_on_darkness_consumed_duration_ms",
            ],
        )
        .filter(|&[guard, ms]| guard > 0. && ms > 0.);
        let attrition = take_attrition(stats);
        const BARKSKIN: &str = "barkskin_armour_to_gain_as_%_of_energy_shield_lost_to_enemy_hits";
        let barkskin_pct = stats
            .get(BARKSKIN)
            .copied()
            .filter(|&v| v > 0.)
            .inspect(|_| {
                stats.remove(BARKSKIN);
            });
        let blood_harvest = take_blood_harvest(stats);
        let cry = warcry::Warcry::take(stats);
        let activation = marks::Activation::take(stats, &mut local, pack, level.level);
        let duration = stats
            .remove("base_skill_effect_duration")
            .or_else(|| stats.remove("skill_buff_grants_jagged_edge_base_buff_duration_ms"))
            .filter(|&ms| ms > 0.);
        let secondary_duration = stats
            .remove("base_secondary_skill_effect_duration")
            .filter(|&ms| ms > 0.);
        let secondary_radius = stats
            .remove("active_skill_base_secondary_area_of_effect_radius")
            .filter(|&r| r > 0.);
        let unscalable_radius = stats
            .remove("active_skill_unscalable_area_of_effect_radius")
            .filter(|&r| r > 0.);
        if let Some(hits) = stats.remove("bell_hit_limit").filter(|&v| v > 0.) {
            local.details.push(("bell_hit_limit", hits));
        }
        if has_ci(&set.skill_types, "GrantsStealth")
            && let Some(ms) = stats.remove("base_skill_buff_movement_speed_+%_to_apply")
        {
            local.details.push(("stealth_movement_speed_pct", ms));
        }
        let prey_kill_life_recovery_pct = stats
            .remove("bloodstalker_%_maximum_life_recovered_on_marked_kill")
            .filter(|&v| v > 0.);
        if stats.remove("skill_reset_a_cooldown_charge_only_from_empty_on_kill_with_any_skill")
            == Some(1.)
        {
            local
                .details
                .push(("reset_cooldown_from_empty_on_kill", 1.));
        }
        let repeat_ms = [
            stats.remove("base_cooldown_modifiable_repeat_interval_ms"),
            stats.remove("base_secondary_cooldown_modifiable_repeat_interval_ms"),
        ];
        local.count += n - stats.len();
        let stat = |id: &str| stats.get(id).copied().filter(|v| *v > 0.0);
        let radius_id = "active_skill_base_area_of_effect_radius";
        // Herald and Bone Offering explosions store their base radius on the child stat set.
        let radius = stat(radius_id).or_else(|| {
            if has_ci(&set.skill_types, "Herald") {
                let explosion = pack.skill_set(&set.effect_id, 1)?;
                let level = pack.find_skill_level(&set.effect_id, 1, level.level)?;
                let radius =
                    *crate::resolve::skill_stats(explosion, Some(level), quality).get(radius_id)?;
                (radius > 0.).then_some(radius)
            } else if set.effect_id == "BoneOfferingPlayer" {
                let explosion = pack.primary_skill_set("GSBoneOfferingExplosionMinion")?;
                let radius = explosion.constant(radius_id);
                (radius > 0.).then_some(radius)
            } else {
                None
            }
        });
        let native_ms = f64::from(level.cooldown_ms);
        let (ms, uses) = local
            .added_cooldown
            .filter(|&(ms, _)| ms > native_ms)
            .unwrap_or((native_ms, level.stored_uses));
        let cooldown_ms = (ms > 0.).then_some(ms);
        let delay = stat("curse_delay_duration_ms");
        let cast_ms = (manual && can_cast(set) && level.cast_time_ms > 0)
            .then_some(f64::from(level.cast_time_ms));
        if companions.is_none()
            && offering.is_none()
            && demon_loss_per_minute.is_none()
            && barrage.is_none()
            && charge_interval.is_none()
            && grant.is_none()
            && remnants.is_none()
            && darkness_guard.is_none()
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
            offering,
            shade,
            tags: skill_types_to_mask(&set.skill_types) | skill_elem_mask(&set.skill_types),
            is_temp_minion: super::actors::is_temp_minion_set(set),
            barrage,
            barrier,
            darkness_guard,
            attrition,
            barkskin_pct,
            blood_harvest,
            spell,
            limit,
            charge_kind: spell::charge_kind(set),
            charge_interval,
            grant,
            demon_loss_per_minute,
            demon_cap: None,
            cooldown_after_form,
            radius,
            secondary_radius,
            unscalable_radius,
            area_per_stage: stat("wind_dancer_area_of_effect_+%_final_per_stage")
                .unwrap_or_default(),
            knockback_per_stage: stat("wind_dancer_knockback_+%_final_per_stage")
                .unwrap_or_default(),
            innate_knockback: set.implicit_stats.iter().any(|id| id == "global_knockback"),
            creates_ground: has_ci(&set.skill_types, "CreatesGroundEffect"),
            uses,
            manual_use,
            local,
            costs,
            duration,
            secondary_duration,
            prey_kill_life_recovery_pct,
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
        if self.local.conflux.is_some() {
            vars.insert(V::ConfluxElement);
        }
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
        if self.grant.is_some()
            && self
                .activation
                .as_ref()
                .is_some_and(marks::Activation::is_sniper)
        {
            conds.extend([C::EnemyRare, C::EnemyUnique, C::EnemyRareOrUnique]);
        }
        if let Some(hit) = &self.hit
            && let Some(var) = hit.relevant_var()
        {
            vars.insert(var);
        }
        if let Some(debuff) = self.debuff {
            vars.insert(debuff.input_var());
        }
        if let Some(remnants) = &self.remnants {
            let purple = remnants.has_purple_flame();
            if self.local.remnant_delay > 0. || purple {
                vars.insert(V::SecondsSinceRemnantPickup);
            }
            if purple {
                vars.insert(V::PurpleFlames);
                vars.insert(V::SecondsSincePurpleFlamePickup);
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
        if let Some(act) = &self.activation
            && let Some(var) = act.relevant_var()
        {
            vars.insert(var);
        }
        if let Some(cycle) = &self.cycle {
            cycle.relevant_vars(vars);
        }
        if self.attrition.is_some() {
            vars.insert(V::AttritionSeconds);
            conds.insert(C::EnemyRareOrUnique);
        }
        if self.barkskin_pct.is_some() {
            vars.insert(V::EsLostToHitsRecently);
        }
        if self.blood_harvest.is_some() {
            conds.insert(C::BloodHarvest);
        }
        if self.has_overflowing_chalice() {
            conds.insert(C::OverflowingChalice);
        }
        if let Some((_, linger)) = self.local.mysticism {
            conds.insert(C::OnFullEs);
            if linger > 0. {
                vars.insert(V::SecondsSinceLeavingFullEs);
            }
        }
    }

    pub(super) fn has_overflowing_chalice(&self) -> bool {
        self.cooldown_ms.is_some()
            && self.local.mods.contains(K::NamedBuffDuration(
                crate::rules::NamedBuff::OverflowingChalice,
            ))
    }

    pub(super) fn has_active_overflowing_chalice(&self, player: super::ModView<'_>) -> bool {
        self.has_overflowing_chalice()
            && player
                .for_skill(&self.local.mods)
                .has_active_overflowing_chalice(self.tags, self.cooldown_ms)
    }

    pub(super) fn barkskin_armour(&self, snap: &StatSnapshot) -> Option<(f64, f64)> {
        let pct = self.barkskin_pct?;
        let raw = snap.var(crate::ScenarioVar::EsLostToHitsRecently);
        let lost = if raw.is_finite() { raw.max(0.) } else { 0. };
        let cap = snap.equipped_armour.max(0.);
        Some(((lost * pct / 100.).min(cap), cap))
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

    pub(crate) fn is_active_pack(&self, build: &crate::BuildSpec) -> bool {
        self.pack.is_some()
            && build.active_minion.is_some()
            && build
                .skill_level
                .as_ref()
                .is_some_and(|(id, _)| id == &self.id)
    }

    pub(crate) fn pack_minion_view<'a>(
        &'a self,
        mods: &'a ModStore,
        snap: &'a StatSnapshot,
        build: &crate::BuildSpec,
    ) -> super::ModView<'a> {
        let view = mods.view(TargetSel::Minion, snap);
        if self.is_active_pack(build) {
            view
        } else {
            view.for_skill(&self.local.mods)
        }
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
        if let Some(seconds) =
            super::skill::Cooldown::interval(l.gale_interval_ms, cooldown.recovery)
        {
            put("gale_interval_seconds", seconds);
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
            let mv = self.pack_minion_view(mods, snap, build);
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
        self.settle_demon_form(mods, snap, survival, gate, &mut put);
        let p = mods
            .view(TargetSel::Player, snap)
            .for_skill(&self.local.mods);
        self.settle_action_metrics(snap, p, survival.movement_speed, gate, &mut put);
        let exposures =
            (!l.exposure_links.is_empty() || l.mods.contains(K::BannerExposure)).then(|| {
                let events = self.exposure_events(build, actors, snap, gate);
                p.exposures(tags, [0.; 5], Some(events), &mut put)
            });
        self.settle_geometry_and_duration(mods, snap, p, &mut put);
        if let Some(bonus) = l.conflux {
            put("conflux_more_pct", bonus);
        }
        self.settle_persistent_buffs(snap, p, &mut put);
        let mut barrage_repeats = 0.;
        if let Some([per, ..]) = self.barrage {
            let (charges, double, left) = p.charge_use(TagMask::FRENZY);
            barrage_repeats = charges * per * (1. + double);
            put("expected_charges_left", left);
        }
        if let Some(remnants) = &self.remnants {
            snap.gain_all_as[crate::DamageType::Chaos.idx()] +=
                remnants.settle(p, l, tags, survival, &build.scenario, put);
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

    fn settle_demon_form(
        &self,
        mods: &ModStore,
        snap: &mut StatSnapshot,
        survival: &mut Survival,
        gate: &mut crate::CoverageGate,
        put: &mut impl FnMut(&str, f64),
    ) {
        let Some(per_minute) = self.demon_loss_per_minute else {
            return;
        };
        let entry = snap
            .vars
            .entry(crate::ScenarioVar::DemonFlameStacks)
            .or_insert(10.);
        *entry = entry.floor().clamp(0., self.demon_cap.unwrap_or(10.));
        let stacks = *entry;
        let eternal_life = mods
            .view(TargetSel::Player, snap)
            .flag(crate::FlagId::EternalLife, TagMask::NONE);
        let loss = if eternal_life {
            0.
        } else {
            per_minute * stacks / 60.
        };
        put("life_loss_per_second", loss);
        survival.net_life_per_second -= loss;
        put("net_life_per_second", survival.net_life_per_second);
        gate.modeled_slots += 1;
    }

    fn settle_costs_and_use(
        &self,
        p: super::ModView<'_>,
        gate: &mut crate::CoverageGate,
        put: &mut impl FnMut(&str, f64),
    ) {
        let tags = self.tags;
        let l = &self.local;
        let mut paid_cost = false;
        let mut buff_inhibited = false;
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
            let life_cost = cost.get("life_cost").copied().unwrap_or_default();
            let life_ps = cost
                .get("life_cost_per_second")
                .copied()
                .unwrap_or_default();
            if p.flag(crate::FlagId::EternalLife, TagMask::NONE) && (life_cost > 0. || life_ps > 0.)
            {
                buff_inhibited = true;
            }
            for (key, value) in cost {
                put(&key, value);
            }
        }
        for (id, slot, companion) in &l.cost_links {
            if paid_cost || *companion {
                gate.modeled_slots += 1;
            } else {
                gate.unsupported
                    .log(id, &slot.stat_id, slot.value, "unmodeled_buff_support");
            }
        }
        if self.manual_use && !buff_inhibited {
            p.settle_on_use_resource_loss(tags, put);
        }
    }

    fn settle_action_metrics(
        &self,
        snap: &StatSnapshot,
        p: super::ModView<'_>,
        movement_speed: f64,
        gate: &mut crate::CoverageGate,
        put: &mut impl FnMut(&str, f64),
    ) {
        let tags = self.tags;
        let l = &self.local;
        if let Some((capacity, seconds)) = self.barrier(snap) {
            let key = if p.flag(crate::FlagId::BarrierAllHits, TagMask::NONE) {
                "hit_barrier"
            } else {
                "elemental_barrier"
            };
            put(key, capacity);
            put("barrier_recharge_seconds", seconds);
        }
        if let Some([guard, ms]) = self.darkness_guard {
            put("guard_per_darkness_consumed", guard);
            put(
                "guard_on_darkness_consumed_duration_seconds",
                ms * p.duration_mult(tags) / 1000.,
            );
        }
        if l.mods.contains(K::StealthDarknessGain) {
            let gain = p.base(K::StealthDarknessGain, tags);
            if gain > 0. {
                put("stealth_darkness_gained", gain);
            }
        }
        let minion_death_mana = if l
            .mods
            .contains_for(TargetSel::Minion, K::MinionDeathManaRecoupPct)
        {
            p.for_target(TargetSel::Minion)
                .base(K::MinionDeathManaRecoupPct, tags | TagMask::MINION)
        } else if l
            .mods
            .contains_for(TargetSel::Player, K::MinionDeathManaRecoupPct)
        {
            p.base(K::MinionDeathManaRecoupPct, tags | TagMask::MINION)
        } else {
            0.
        };
        if minion_death_mana > 0. {
            put("mana_recoup_on_minion_death_pct", minion_death_mana);
        }
        if l.mods.contains(K::DetonationTime) {
            let time = p.base(K::DetonationTime, tags) * p.mult(K::DetonationTime, tags);
            if time > 0. {
                put("detonation_time_seconds", time);
            }
        }
        if p.flag(crate::FlagId::InfiniteInfusionPickupRange, tags) {
            put("infinite_infusion_pickup_range", 1.);
        }
        if let Some(base) = self.limit {
            put("skill_limit", p.skill_limit(tags, base));
        }
        if let Some(shade) = self.shade {
            shade.report(p, tags, &mut *put);
        }
        if let Some(offering) = self.offering {
            let mv = p.for_target(TargetSel::Minion);
            let spike_life = mv
                .eval(
                    K::Life,
                    TagMask::MINION | TagMask::OFFERING,
                    offering.base_life,
                )
                .max(0.);
            put("offering_max_life", spike_life);
            if offering.effect_pct != 100. {
                put("offering_effect_mult", offering.effect_pct);
            }
            if offering.hit_threshold_pct > 0. {
                put("offering_hit_threshold_pct", offering.hit_threshold_pct);
            }
            if offering.linger_ms > 0. {
                put(
                    "offering_linger_damage_taken_pct",
                    offering.linger_damage_taken_pct,
                );
                put(
                    "offering_linger_seconds",
                    offering.linger_ms * p.duration_mult(tags) / 1000.,
                );
            }
            if offering.damage_taken_more_pct != 0. {
                put(
                    "offering_damage_taken_more_pct",
                    offering.damage_taken_more_pct,
                );
            }
        }
        if tags.matches(TagMask::HERALD | TagMask::ELEM, TagMask::NONE) {
            let hit = l.mods.view(TargetSel::Player, snap);
            put(
                "supported_elemental_hit_mult",
                100. * hit.hit_damage_mult(tags, 0.),
            );
        }
        self.settle_costs_and_use(p, gate, put);
        let has_rearm = l.mods.contains(K::RearmChance)
            || (tags.matches(TagMask::HAZARD, TagMask::NONE)
                || tags.matches(TagMask::TRAP, TagMask::NONE)
                || tags.matches(TagMask::GRENADE, TagMask::NONE))
                && p.base(K::RearmChance, tags) > 0.;
        if has_rearm {
            let raw = p.base(K::RearmChance, tags).max(0.);
            let chance = if tags.matches(TagMask::GRENADE, TagMask::NONE) {
                raw.min(100.)
            } else {
                raw
            };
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
                p.opening_speed(tags, movement_speed, change),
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
            let (base, event) = if self
                .activation
                .as_ref()
                .is_some_and(marks::Activation::is_sniper)
            {
                // Mirror `StatSnapshot::base_cull_threshold`: explicit Rare selects 2,
                // Unique or generic Rare-or-Unique (WeGame default) selects 3, else 1.
                let count = if snap.has_cond(crate::ConditionKey::EnemyRare) {
                    2.
                } else if snap.has_cond(crate::ConditionKey::EnemyRareOrUnique) {
                    3.
                } else {
                    1.
                };
                (count, "on_mark_activate")
            } else {
                (1., "per_trigger")
            };
            p.grant_charges(tag, base, event, &mut *put);
            gate.modeled_slots += 1;
        }
        if let Some(ms) = self.charge_interval {
            put("charge_drain_seconds", ms / 1000.);
            put("expected_charge_drain", p.charge_drain());
            gate.modeled_slots += 1;
        }
        p.glory(tags, &mut *put);
        p.echoes(tags, &mut *put);
        p.spell_repeats(tags, &mut *put);
        let cascades = p.base(K::SpellCascadesPerSide, tags);
        if cascades > 0. {
            put("cascades_per_side", cascades);
            let side_area = p.inc(K::CascadeSideArea, tags);
            if side_area != 0. {
                put("cascade_side_area_pct", side_area);
            }
        }
        if tags.matches(TagMask::WARCRY, TagMask::NONE) {
            let warcry_explode = p.base(K::WarcryCorpseExplodePct, TagMask::WARCRY).max(0.);
            if warcry_explode > 0. {
                put("warcry_corpse_explode_pct", warcry_explode);
            }
            if p.flag(crate::FlagId::WarcryInflictsBlind, tags) {
                put("blind_chance", 1.0);
                let blind_eff = 100. * p.mult(K::BlindEffect, tags | TagMask::BLIND);
                if blind_eff != 100. {
                    put("blind_effect_mult", blind_eff);
                }
            }
        }
    }

    fn settle_geometry_and_duration(
        &self,
        mods: &ModStore,
        snap: &StatSnapshot,
        p: super::ModView<'_>,
        put: &mut impl FnMut(&str, f64),
    ) {
        let tags = self.tags;
        let l = &self.local;
        let stages = snap
            .var(crate::ScenarioVar::WindDancerStacks)
            .floor()
            .max(0.0);
        if l.mods.contains(K::OnHitChance) {
            let warcry_blinds = tags.matches(TagMask::WARCRY, TagMask::NONE)
                && p.flag(crate::FlagId::WarcryInflictsBlind, tags);
            for (name, kind) in [
                ("maim_chance", TagMask::MAIM),
                ("blind_chance", TagMask::BLIND),
                ("knockback_chance", TagMask::KNOCKBACK),
            ] {
                let ch = if kind == TagMask::BLIND && warcry_blinds {
                    1.0
                } else {
                    p.chance_on_hit(tags, kind)
                };
                put(name, ch);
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
        if self.radius.is_some()
            || self.secondary_radius.is_some()
            || l.mods.contains(K::AreaOfEffect)
        {
            let area = if matches!(self.spell, Some(spell::Grant::Tempest(_))) {
                1.
            } else {
                p.mult(K::AreaOfEffect, tags) * (1.0 + stages * self.area_per_stage / 100.0)
            };
            put("area_mult", 100.0 * area);
            if let Some(base) = self.radius {
                put("radius_m", super::area_radius(base, area));
            }
            if let Some(base) = self.secondary_radius {
                put("secondary_radius_m", super::area_radius(base, area));
            }
        }
        if let Some(base) = self.unscalable_radius {
            put("unscalable_radius_m", base / 10.0);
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
            || self.secondary_duration.is_some()
            || l.mods.contains(K::SkillDuration)
            || l.arcane_surge_ms.is_some()
            || self.has_active_overflowing_chalice(p)
        {
            put("duration_mult", 100.0 * duration);
            if let Some(ms) = self.duration {
                let s = ms * duration / 1000.0;
                curse_duration_s = Some(s);
                put("duration_seconds", s);
            }
            if let Some(ms) = self.secondary_duration {
                put("secondary_duration_seconds", ms * duration / 1000.0);
            }
        }
        if let Some(seconds) = self.arcane_surge_seconds(mods, snap) {
            put("arcane_surge_duration_seconds", seconds);
        }
        let finite_curse_dur = (!infinite_curse).then(|| curse_duration_s.unwrap_or_default());
        p.report_curse_storm_ground(tags, finite_curse_dur, self.creates_ground, &mut *put);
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
    }

    fn settle_persistent_buffs(
        &self,
        snap: &StatSnapshot,
        p: super::ModView<'_>,
        put: &mut impl FnMut(&str, f64),
    ) {
        if let Some([per_sec, max_seconds, cull_threshold]) = self.attrition {
            let max_s = max_seconds.max(0.);
            let cull = cull_threshold.max(0.);
            let stacks = snap.var(crate::ScenarioVar::AttritionSeconds);
            let rare = snap.has_cond(crate::ConditionKey::EnemyRareOrUnique);
            put("attrition_stacks", stacks);
            put("attrition_max_stacks", max_s);
            put("attrition_cull_threshold_stacks", cull);
            put(
                "attrition_hit_more_pct",
                if rare { per_sec * stacks } else { 0. },
            );
            put(
                "attrition_culling_active",
                f64::from(rare && stacks >= cull),
            );
        }
        if let Some((gained, cap)) = self.barkskin_armour(snap) {
            put("barkskin_armour_cap", cap);
            put("barkskin_armour_gained", gained);
        }
        if let Some(threshold) = self.blood_harvest {
            let dur_s = self.duration.unwrap_or(10_000.) / 1000. * p.duration_mult(self.tags);
            put("blood_tithe_threshold", threshold);
            put("blood_harvest_duration_seconds", dur_s);
            put(
                "blood_harvest_active",
                f64::from(snap.has_cond(crate::ConditionKey::BloodHarvest)),
            );
        }
        if let Some(pct) = self.prey_kill_life_recovery_pct {
            put("prey_kill_life_recovery_pct", pct);
            put("prey_kill_life_recovered", snap.max_life * pct / 100.);
        }
        if let Some((more_spell, linger_s)) = self.local.mysticism {
            put("mysticism_more_spell_damage_pct", more_spell);
            if linger_s > 0. {
                put("mysticism_linger_seconds", linger_s);
            }
            put(
                "mysticism_active",
                f64::from(
                    snap.has_cond(crate::ConditionKey::OnFullEs)
                        || snap.max_es > 0.
                            && snap.within(crate::ScenarioVar::SecondsSinceLeavingFullEs, linger_s),
                ),
            );
        }
    }

    pub(super) fn arcane_surge_seconds(&self, mods: &ModStore, snap: &StatSnapshot) -> Option<f64> {
        let ms = self.local.arcane_surge_ms?;
        let p = mods
            .view(TargetSel::Player, snap)
            .for_skill(&self.local.mods);
        Some(ms * p.duration_mult(self.tags) / 1000.0)
    }
}
