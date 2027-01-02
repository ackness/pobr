//! Skill events are per-use or per-hit values, independent of sustained damage rates.
use std::collections::BTreeMap;

use super::{
    BuildSpec, DamageType, FlagId as F, ModKey as K, ModView, PipelineCtx, TagMask as T,
    put_positive,
};
use crate::{ConditionKey as C, ScenarioVar as V, resolve::has_ci};

impl ModView<'_> {
    pub(super) fn event_rewards(self, pctx: PipelineCtx<'_>, row: &mut BTreeMap<String, f64>) {
        let (ctx, build) = (pctx.ctx, pctx.build);
        let can_hit = build.can_hit() && !self.snap.inhibited;
        let can_damage = !build.deals_no_damage && !self.snap.inhibited;
        self.defiler_use(ctx, can_hit, row);
        self.use_events(pctx, row);
        self.death_events(ctx, can_damage, row);
        self.hit_events(ctx, can_hit, row);
        self.rage_events(ctx, can_hit, row);
        self.rage_loss(row);
        self.curse_and_ground_events(ctx, build, can_damage, row);
        if self.snap.is_sand_disk || has_ci(&build.active_skill_types, "CreatesSandDisk") {
            self.sand_disk_events(ctx, row);
        }
        self.charge_events(ctx, can_hit, row);
    }

    fn defiler_use(self, ctx: T, can_hit: bool, row: &mut BTreeMap<String, f64>) {
        if !ctx.contains(T::BONE) {
            return;
        }
        let gain = self.base(K::StackGain(V::DefilerStacks), T::NONE);
        if gain > 0. && can_hit && self.snap.has_cond(C::EnemyRareOrUnique) {
            row.insert("defiler_on_bone_hit_rare_unique_pct".into(), gain.min(100.));
        }
        let stacks = self.snap.var(V::DefilerStacks);
        if stacks >= 1. && self.flag(F::BoneSpellConsumesDefiler, ctx) {
            row.insert("defiler_consumed_on_use".into(), 1.);
            row.insert("expected_defiler_left".into(), stacks - 1.);
        }
    }

    fn use_events(self, pctx: PipelineCtx<'_>, row: &mut BTreeMap<String, f64>) {
        let (ctx, build) = (pctx.ctx, pctx.build);
        let active_types = &build.active_skill_types;
        for (flag, name) in [
            (F::CannotApplyParried, "cannot_apply_parried"),
            (F::SkillCannotBeStunned, "skill_cannot_be_stunned"),
            (
                F::InfiniteInfusionPickupRange,
                "infinite_infusion_pickup_range",
            ),
        ] {
            if self.flag(flag, ctx) {
                row.insert(name.into(), 1.);
            }
        }
        if !self.snap.inhibited {
            self.settle_on_use_resource_loss(pctx.skill_tags(), |k, v| {
                row.insert(k.into(), v);
            });
        }
        if !ctx.contains(T::TRIGGERED) {
            let chance = self.base(K::OnUseChance, T::MANA).clamp(0., 100.);
            let mana = chance * self.snap.max_mana / 1000.;
            put_positive(row, "expected_mana_on_use", mana);
        }
        let darkness = self.base(K::StealthDarknessGain, ctx);
        let remnant = self.base(K::RemnantReappearTime, ctx);
        let spread = self.base(K::OnConsumeChance, T::MARK).clamp(0., 100.);
        put_positive(row, "stealth_darkness_gained", darkness);
        put_positive(row, "remnant_reappears_once_seconds", remnant);
        put_positive(row, "mark_spread_pct", spread);
        let used = build
            .skill_costs
            .as_ref()
            .and_then(|c| c.infusion)
            .map_or_else(
                || self.base(K::InfusionUse, ctx),
                |tag| f64::from(tag != T::NONE && !self.snap.inhibited),
            );
        if used > 0. {
            let keep = self.base(K::InfusionRetention, ctx).clamp(0., 100.);
            row.insert(
                "expected_infusions_removed".into(),
                used * (1. - keep / 100.),
            );
        }
        if !self.snap.inhibited
            && ctx.matches(T::SPELL, T::INDIRECT)
            && !has_ci(active_types, "Persistent")
            && !has_ci(active_types, "HasReservation")
            && let Some(interval) = self
                .entries(K::FreeSelfSpellInterval, ctx)
                .filter_map(|e| self.entry_value(e))
                .filter(|&s| s > 0.)
                .reduce(f64::min)
        {
            row.insert("free_upfront_spell_interval_seconds".into(), interval);
        }
    }

    fn death_events(self, ctx: T, can_damage: bool, row: &mut BTreeMap<String, f64>) {
        let kills = self.snap.var(V::EnemiesKilledRecently).floor().max(0.);
        // The monster grants these extra charges. Fixed rewards from the killing skill are separate.
        let charges = self.inc(K::EnemyChargesGranted, T::FLASK);
        if charges != 0. {
            row.insert("enemy_flask_charge_bonus_pct".into(), charges);
        }
        let recoup = self.base(K::MinionDeathManaRecoupPct, ctx | T::MINION);
        put_positive(row, "mana_recoup_on_minion_death_pct", recoup);
        let pool = self.leech_pool(T::LIFE);
        for (kind, event) in [
            (K::BloodLossOnKill, "on_kill"),
            (K::BloodLossConsumed, "consumed"),
        ] {
            let pct = self.base(kind, ctx);
            if pct > 0. {
                let resource = if pool == T::ES { "es" } else { "life" };
                row.insert(
                    format!("{resource}_per_100_blood_loss_{event}"),
                    pct * self.leech_mult(pool),
                );
            }
        }
        for (tag, reward) in [(T::ES, "recharge"), (T::ONSLAUGHT, "onslaught")] {
            let pct = self.base(K::OnKillChance, ctx | tag).clamp(0., 100.);
            if pct > 0. {
                row.insert(format!("{reward}_on_kill_pct"), pct);
                if kills > 0. {
                    row.insert(
                        format!("{reward}_recent_proc_pct"),
                        100. * (1. - (1. - pct / 100.).powf(kills)),
                    );
                }
            }
        }
        if can_damage {
            let (explode_pct, explode_life_pct) = self.on_kill_explosions();
            if explode_pct > 0. {
                row.insert("explode_on_kill_pct".into(), explode_pct);
                row.insert("explode_enemy_life_pct".into(), explode_life_pct);
            }
        }
        if ctx.contains(T::WARCRY) {
            let explode = self.base(K::WarcryCorpseExplodePct, ctx);
            put_positive(row, "warcry_corpse_explode_pct", explode);
        }
    }

    pub(super) fn ash_duration(self, ctx: T) -> Option<f64> {
        let base = self.base(K::CoverInAshDuration, ctx);
        (base > 0.).then_some(base * self.snap.debuff_duration)
    }

    fn hit_events(self, ctx: T, can_hit: bool, row: &mut BTreeMap<String, f64>) {
        let knockback = self.base(K::KnockbackLimit, ctx);
        put_positive(row, "knockback_distance_limit_m", knockback);
        let onslaught = self.base(K::WhenHitChance, T::ONSLAUGHT).clamp(0., 100.);
        put_positive(row, "onslaught_when_hit_pct", onslaught);
        let limit = self.base(K::LightningArrowTargets, ctx);
        if limit > 0. {
            row.insert("lightning_arrow_extra_target_limit".into(), limit);
            if let Some(n) = self.snap.count(V::NearbySecondaryEnemies) {
                row.insert("lightning_arrow_extra_targets".into(), n.min(limit));
            }
        }
        for (tag, name, seconds) in [
            (T::DEBILITATE, "debilitate", 1.),
            (T::HINDER, "hinder", 4.),
            (T::DAZE, "daze", 8.),
            (T::CRUSH, "crush", 4.),
            (T::ONSLAUGHT, "onslaught", 4.),
        ] {
            let duration = self.mult(K::BuffDuration, tag);
            let chance = if can_hit {
                self.chance_on_hit(ctx, tag)
            } else {
                0.
            };
            if chance > 0. {
                row.insert(format!("{name}_on_hit_pct"), 100. * chance);
            }
            if chance > 0. || duration != 1. {
                row.insert(format!("{name}_duration_seconds"), seconds * duration);
            }
        }
        let daze = self.mult(K::BuffEffect, T::DAZE);
        if daze != 1. {
            row.insert("daze_stun_bonus_pct".into(), 50. * daze);
        }
        let impale_mag = self.mult(K::ImpaleMagnitude, ctx);
        if impale_mag != 1. {
            row.insert("impale_magnitude_mult".into(), 100. * impale_mag);
        }
        let poise = self.immobilise_threshold();
        if poise < 100. {
            row.insert("immobilise_buildup_threshold_pct".into(), poise);
        }
        if !can_hit {
            return;
        }
        if let Some(duration) = self.ash_duration(ctx) {
            row.insert("cover_in_ash_on_hit_pct".into(), 100.);
            row.insert("cover_in_ash_duration_seconds".into(), duration);
        }
        if self.flag(F::IgnoresProximityShield, ctx) {
            row.insert("ignores_proximity_shield".into(), 1.);
        }
        if self.flag(F::DestroyOnKill, T::NONE) {
            row.insert("destroy_on_kill".into(), 1.);
        }
        let splash = self.base(K::OverkillSplashPct, T::NONE);
        put_positive(row, "overkill_splash_pct", splash);
        let mana = self.eval(K::GainOnHit, ctx | T::MANA, 0.);
        put_positive(row, "mana_gain_on_hit", mana);
        let parry_frenzy = self.base(K::FrenzyOnParryConsume, ctx);
        if parry_frenzy > 0. {
            self.grant_charges(T::FRENZY, parry_frenzy, "on_parry_consume", |k, v| {
                row.insert(k.into(), v);
            });
        }
    }

    pub(super) fn rage_on_hit(self, ctx: T) -> f64 {
        if self.flag(F::CannotGainRageDuringUse, ctx) {
            return 0.;
        }
        self.eval(K::GainOnHit, ctx | T::RAGE, 0.).max(0.)
    }

    fn rage_events(self, ctx: T, can_hit: bool, row: &mut BTreeMap<String, f64>) {
        let blocked = self.flag(F::CannotGainRageDuringUse, ctx);
        if blocked {
            row.insert("cannot_gain_rage_during_use".into(), 1.);
        } else {
            put_positive(row, "rage_when_hit", self.base(K::RageWhenHit, ctx));
            put_positive(row, "rage_per_second", self.base(K::RageRegen, ctx));
        }
        let max_chance = self.base(K::MaxRageOnGain, ctx).clamp(0., 100.) / 100.;
        if max_chance > 0. {
            row.insert("max_rage_on_gain_pct".into(), 100. * max_chance);
        }
        if blocked || !can_hit {
            return;
        }
        // Subtract the raw hit gain before clamping the extra gain on Ignite.
        let gain = self.eval(K::GainOnHit, ctx | T::RAGE, 0.);
        let ignited = self.eval(K::GainOnHit, ctx | T::RAGE | T::IGNITE, 0.);
        put_positive(row, "rage_on_ignite", ignited - gain);
        let rage = self.snap.var(V::Rage);
        let room = self.snap.max_rage - rage;
        if max_chance > 0. && gain > 0. {
            row.insert(
                "expected_rage_gained".into(),
                room * max_chance + gain.min(room) * (1. - max_chance),
            );
        }
        if gain > 0.
            && self.flag(F::LoseRageAtMaximum, T::NONE)
            && self.base(K::UseThreshold, T::RAGE) == 0.
        {
            // Both a maximum roll and a normal gain reaching the cap empty the pool.
            row.insert(
                "expected_rage_after_hit".into(),
                if gain >= room {
                    0.
                } else {
                    (rage + gain) * (1. - max_chance)
                },
            );
        }
    }

    fn rage_loss(self, row: &mut BTreeMap<String, f64>) {
        if self.flag(F::NoInherentRageLoss, T::NONE) {
            row.insert("no_inherent_rage_loss".into(), 1.);
            row.insert("rage_loss_per_second".into(), 0.);
            return;
        }
        let decay = self.mult(K::RageDecay, T::NONE);
        let delay = self.base(K::RageLossDelay, T::NONE);
        let rate = self.mult(K::RageLossDelay, T::NONE);
        if decay != 1. || delay != 0. || rate != 1. || self.snap.var(V::Rage) > 0. {
            let rules = &self.snap.constants;
            let loss = rules.base_rage_loss_per_minute / 60. * decay.max(0.);
            row.insert(
                "rage_loss_per_second".into(),
                if rate > 0. { loss } else { 0. },
            );
            if rate > 0. {
                row.insert(
                    "rage_loss_delay_seconds".into(),
                    (rules.base_rage_loss_delay_ms / 1000. + delay).max(0.) / rate,
                );
            }
        }
    }

    fn sand_disk_events(self, ctx: T, row: &mut BTreeMap<String, f64>) {
        let inc = self.inc(K::SandDiskArea, ctx);
        let more = self.more(K::SandDiskArea, ctx).max(0.);
        let area = if self.snap.is_sand_disk {
            self.mult(K::AreaOfEffect, ctx | T::AREA)
        } else {
            self.mult_with_inc(K::AreaOfEffect, ctx | T::AREA, inc) * more
        };
        if self.snap.is_sand_disk || inc != 0. || more != 1. {
            row.insert("sand_disk_area_mult".into(), 100. * area);
        }
        if self.flag(F::VampiricSandDisks, ctx) {
            row.insert("sand_disk_vampiric_phys_more_pct".into(), 30.);
            row.insert("sand_disk_vampiric_life_leech_pct".into(), 30.);
        }
        let dmg = self.more(K::SandDiskDamage, ctx).max(0.);
        if dmg != 1. {
            row.insert("sand_disk_damage_mult".into(), 100. * dmg);
        }
        let travel = self.mult(K::SandDiskTravel, ctx);
        if travel != 1. {
            row.insert("sand_disk_travel_distance_mult".into(), 100. * travel);
        }
        let armour_break = self.base(K::SandDiskArmourBreak, ctx);
        if armour_break > 0. && !self.flag(F::CannotBreakArmour, ctx) {
            row.insert(
                "sand_disk_armour_break".into(),
                self.armour_break_by_rarity(ctx, armour_break),
            );
        }
    }

    fn curse_and_ground_events(
        self,
        ctx: T,
        build: &BuildSpec,
        can_damage: bool,
        row: &mut BTreeMap<String, f64>,
    ) {
        let infinite_curse = ctx.contains(T::CURSE) && self.flag(F::InfiniteCurseDuration, ctx);
        if ctx.contains(T::CURSE) {
            let is_aura = ctx.contains(T::AURA) || super::actors::is_aura_skill(build, None);
            if infinite_curse {
                row.insert("infinite_duration".into(), 1.);
            } else if !is_aura {
                let eff = self.inc(K::CurseEffect, T::CURSE);
                if eff != 0. {
                    row.insert("curse_effect_bonus_pct".into(), eff);
                }
            }
        }
        let curse_dur =
            (!infinite_curse).then(|| self.base(K::SkillDuration, ctx) * self.duration_mult(ctx));
        let creates_ground = has_ci(&build.active_skill_types, "CreatesGroundEffect");
        self.report_curse_storm_ground(ctx, curse_dur, creates_ground, |k, v| {
            row.insert(k.into(), v);
        });
        if self.snap.is_wind_ground_skill {
            for (dt, key) in [
                (DamageType::Fire, "wind_ignited_ground_boost_pct"),
                (DamageType::Cold, "wind_chilled_ground_boost_pct"),
                (DamageType::Lightning, "wind_shocked_ground_boost_pct"),
            ] {
                let ch = self
                    .base(K::WindGroundBoostChance, T::element_req(dt))
                    .clamp(0., 100.);
                put_positive(row, key, ch);
            }
        }
        let active_types = &build.active_skill_types;
        let chance = self.base(K::JaggedGroundChance, ctx).clamp(0., 100.);
        let creates_jagged = chance > 0.
            && can_damage
            && ctx.contains(T::SLAM)
            && !has_ci(active_types, "CannotCreateJaggedGround");
        if creates_jagged {
            row.insert("jagged_ground_chance_pct".into(), chance);
            row.insert("jagged_ground_slow_pct".into(), self.jagged_ground_slow());
        }
        let duration = if creates_jagged {
            self.mult(K::GroundDuration, ctx | T::JAGGED_GROUND)
        } else {
            self.global().mult(K::GroundDuration, T::JAGGED_GROUND)
        };
        if creates_jagged || duration != 1. {
            // GameConstants.JaggedGroundBaseDurationMs is 4000.
            row.insert("jagged_ground_duration_seconds".into(), 4. * duration);
        }
    }
}
