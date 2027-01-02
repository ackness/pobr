//! Projections from the selected action. These do not affect its hit or use rate.
use std::collections::BTreeMap;

use super::{ActionPass, PlayerAction};
use crate::calc::{
    ACTION_MOVEMENT, DamageType, FlagId, HandHits, ModKey, ModView, PipelineCtx, Rates,
    ResolvedBuild, ScenarioVar, SlotKind, TagMask, ailments, area_radius, build_skill_ctx,
    resolve_5elem_hit,
};

impl PlayerAction {
    pub(in crate::calc) fn settle_controls(
        &self,
        pctx: PipelineCtx<'_>,
        player: ModView<'_>,
        controls: TagMask,
        resolved: &mut ResolvedBuild,
        skill_use: &mut BTreeMap<String, f64>,
    ) -> f64 {
        let (build, ctx) = (pctx.build, pctx.ctx);
        let average = std::array::from_fn(|i| {
            self.hands_per_use * self.hits.mean(|h| h.dealt.expected(|hit| hit[i]), 0.)
        });
        // Chilling fields supply a magnitude without a hit or Freeze buildup.
        player.chill(ctx, build.chill_basis, "", skill_use);
        let main = player.controls(
            ctx,
            average,
            self.hands_per_use * self.hits.mean(|h| player.pin_damage(ctx, &h.dealt), 0.),
            build.can_hit() || build.chill_basis > 0.,
            skill_use,
        );
        let mut freeze_buildup = player.buildup(ctx, TagMask::FREEZE);
        let cold = average[DamageType::Cold.idx()];
        if cold > 0. {
            freeze_buildup *= player.contribution(ctx, TagMask::FREEZE, average) / cold;
        }
        ailments::validate_control_sources(
            &resolved.effects,
            main,
            controls,
            &mut resolved.coverage_gate,
        );

        freeze_buildup
    }
}

impl ActionPass<'_> {
    pub(in crate::calc) fn report_movement(
        &self,
        player: ModView<'_>,
        resolved: &ResolvedBuild,
        skill_use: &mut BTreeMap<String, f64>,
    ) {
        let skill_tags = self.pctx.skill_tags();
        let readied = skill_tags.contains(TagMask::READIED_STANCE);
        let ready_mult = self.actors.readied_stance_penalty_mult();
        if let Some(&(base, _)) = resolved.active_skill_stats.get(ACTION_MOVEMENT) {
            let local_mult = if readied {
                ready_mult.unwrap_or(1.)
            } else {
                1.
            };
            skill_use.insert(
                "opening_movement_speed_pct".into(),
                player.opening_speed(skill_tags, self.survival.movement_speed, base * local_mult),
            );
        }
        if let Some(mult) = ready_mult
            && !readied
            && let Some(stance) = self
                .pctx
                .pack
                .and_then(|p| p.primary_skill_set("ReadiedStancePlayer"))
        {
            skill_use.insert(
                "readied_stance_movement_speed_pct".into(),
                player.opening_speed(
                    TagMask::CHANNEL | TagMask::READIED_STANCE,
                    self.survival.movement_speed,
                    stance.constant(ACTION_MOVEMENT) * mult,
                ),
            );
        }
    }

    pub(in crate::calc) fn melee_range(
        &self,
        player: ModView<'_>,
        skill_use: &mut BTreeMap<String, f64>,
    ) -> f64 {
        let mut melee_range = player.base(ModKey::MeleeRange, self.pctx.ctx).max(0.);
        let hands = self.actors.attack_hands();
        for hand in hands.iter().filter(|w| w.strike_range > 0.) {
            let tags = build_skill_ctx(self.pctx.build, Some(hand.slot)) | TagMask::MELEE;
            let range = (hand.strike_range + player.base(ModKey::MeleeRange, tags)).max(0.);
            melee_range = melee_range.max(range);
            let id = if hand.slot == SlotKind::WeaponMain {
                "main_strike_range_m"
            } else {
                "off_strike_range_m"
            };
            skill_use.insert(id.into(), range / 10.);
        }
        melee_range
    }

    pub(in crate::calc) fn report_melee_splash(
        &self,
        player: ModView<'_>,
        hits: &HandHits,
        rates: &Rates,
        hit_dps: f64,
        scale: f64,
        skill_use: &mut BTreeMap<String, f64>,
    ) {
        let (build, ctx) = (self.pctx.build, self.pctx.ctx);
        if !player.flag(FlagId::MeleeSplash, ctx)
            || build.spell_base.is_some()
            || ctx.intersects(TagMask::BOW | TagMask::CROSSBOW)
            || !build.can_hit()
        {
            return;
        }
        let (actors, snap) = (self.actors, player.snap);
        let targets = snap
            .var(ScenarioVar::NearbySecondaryEnemies)
            .floor()
            .max(0.);
        let area = player.mult(ModKey::AreaOfEffect, ctx | TagMask::AREA);
        skill_use.insert("splash_radius_m".into(), area_radius(15., area));
        skill_use.insert("splash_targets".into(), targets);
        let dps = if targets == 0. || hits.hands.is_empty() {
            0.
        } else if build.hit_context(ctx).matches(TagMask::AREA, TagMask::NONE) {
            hit_dps
        } else {
            rates.damage_per_second(actors.attack_hands().iter().map(|w| {
                let damage =
                    build.hit_context(build_skill_ctx(build, Some(w.slot))) | TagMask::AREA;
                resolve_5elem_hit(build, actors, snap, w, (damage, scale), None, None).avg_hit
            }))
        };
        skill_use.insert("splash_secondary_dps".into(), dps * targets);
    }
}
