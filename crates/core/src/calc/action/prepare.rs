//! Settle the selected use before resolving hands, damage and rates.
use std::collections::BTreeMap;

use super::ActionPass;
use crate::calc::{
    Action, ActorInputs, ConditionKey, CoverageGate, FlagId, FlaskReport, ModKey, PipelineCtx,
    ResolvedBuild, ScenarioVar, SlotKind, StatSnapshot, TagMask, TargetSel, UnsupLog,
    build_skill_ctx, projectiles, put_positive,
};

fn settle_combo_spent(
    actors: &ActorInputs,
    snap: &mut StatSnapshot,
    ctx: TagMask,
    skill_use: &mut BTreeMap<String, f64>,
) {
    if !ctx.matches(TagMask::COMBO, TagMask::NONE) {
        return;
    }
    let p = actors.mods.view(TargetSel::Player, snap);
    let cost = p.base(ModKey::UseThreshold, TagMask::COMBO);
    let cap = p.base(ModKey::ComboLimit, TagMask::COMBO);
    // A successful finisher always pays its requirement. Variable spenders
    // reset only the Combo actually available, up to their own maximum.
    let spent = if cost > 0. {
        cost
    } else {
        snap.var(ScenarioVar::Combo).floor().clamp(0., cap)
    };
    snap.vars.insert(ScenarioVar::Combo, spent);
    if cost > 0. || cap > 0. {
        skill_use.insert("combo_consumed".into(), spent);
    }
}

impl PipelineCtx<'_> {
    pub(super) fn barrageable(self) -> bool {
        let (build, ctx) = (self.build, self.ctx);
        let has = |name| crate::resolve::has_ci(&build.active_skill_types, name);
        has("Barrageable")
            && ctx.matches(TagMask::ATTACK, TagMask::INDIRECT)
            && (ctx.matches(TagMask::BOW, TagMask::NONE) || (has("Spear") && has("Projectile")))
    }
}

fn settle_barrage_and_ash(
    pctx: PipelineCtx<'_>,
    actors: &ActorInputs,
    snap: &mut StatSnapshot,
    apply_barrage: bool,
) {
    let (build, ctx) = (pctx.build, pctx.ctx);
    snap.barrage_repeats = if apply_barrage && pctx.barrageable() {
        let p = actors.mods.view(TargetSel::Player, snap);
        (p.base(ModKey::BarrageRepeats, ctx) + snap.barrage_repeats).max(0.)
    } else {
        0.
    };
    let all_exerted = ctx.matches(TagMask::ATTACK, TagMask::NONE)
        && actors
            .mods
            .view(TargetSel::Player, snap)
            .flag(FlagId::AllAttacksExerted, TagMask::NONE);
    if snap.barrage_repeats > 0. || all_exerted {
        snap.conditions.insert(ConditionKey::EmpoweredAttack);
    }
    if build.can_hit()
        && !snap.inhibited
        && let Some(duration) = actors.mods.view(TargetSel::Player, snap).ash_duration(ctx)
        && snap.after_hit(duration)
    {
        snap.conditions.insert(ConditionKey::EnemyCoveredInAsh);
    }
}

fn settle_impact(
    pctx: PipelineCtx<'_>,
    actors: &ActorInputs,
    snap: &StatSnapshot,
    skill_use: &mut BTreeMap<String, f64>,
    gate: &mut CoverageGate,
) -> projectiles::Impact {
    let (build, ctx) = (pctx.build, pctx.ctx);
    let player = actors.mods.view(TargetSel::Player, snap);
    let hands = actors.attack_hands();
    let has_local_chain = build.spell_base.is_none()
        && build.attack_base.is_none()
        && ctx.matches(TagMask::ATTACK | TagMask::PROJECTILE, TagMask::NONE)
        && hands.iter().any(|w| w.lw.attack_chain_chance != 0.);
    if !has_local_chain {
        return player.impact(ctx, &build.scenario, skill_use, gate);
    }
    let mut primary = None;
    let mut impossible = false;
    for w in hands {
        let hand_ctx = build_skill_ctx(build, Some(w.slot));
        let mut row = BTreeMap::new();
        let mut hand_gate = CoverageGate::default();
        let impact = player
            .with_local_chain_chance(w.lw.attack_chain_chance)
            .impact(hand_ctx, &build.scenario, &mut row, &mut hand_gate);
        impossible |= !hand_gate.unsupported.is_empty();
        if w.slot == SlotKind::WeaponOff && hands.len() > 1 {
            if let Some(chain) = row.get("chain_chance_pct").copied() {
                skill_use.insert("off_hand_chain_chance_pct".into(), chain);
            }
        } else {
            skill_use.extend(row);
            primary = Some(impact);
        }
    }
    if impossible {
        gate.unsupported
            .log0("scenario", "projectile", "impossible_projectile_path");
    }
    primary.unwrap_or_default()
}

impl ActionPass<'_> {
    pub(super) fn prepare(
        &self,
        resolved: &mut ResolvedBuild,
        snap: &mut StatSnapshot,
        flasks: &mut [FlaskReport],
        skill_use: &mut BTreeMap<String, f64>,
        apply_barrage: bool,
    ) -> Option<f64> {
        let (pctx, actors) = (self.pctx, self.actors);
        let (build, ctx) = (pctx.build, pctx.ctx);
        if let Some(Action::Flame(_)) = resolved.action {
            let n = snap.var(ScenarioVar::SacrificialFlames);
            snap.vars.insert(ScenarioVar::SacrificialFlames, n + 1.);
        }
        settle_combo_spent(actors, snap, ctx, skill_use);
        snap.consume_charges(
            &actors.mods,
            ctx,
            &build.active_skill_types,
            resolved,
            skill_use,
        );
        snap.settle_boosts(pctx, actors, skill_use);
        settle_barrage_and_ash(pctx, actors, snap, apply_barrage);

        let player = actors.mods.view(TargetSel::Player, snap);
        player.event_rewards(pctx, skill_use);
        if let Some((id, _)) = &build.skill_level {
            player.kill_charges(id, flasks, skill_use);
        }
        snap.impact = settle_impact(pctx, actors, snap, skill_use, &mut resolved.coverage_gate);

        let stage_limit = match resolved.action {
            Some(Action::StagedProjectile([base, per, _])) => {
                // Only deterministic projectile modifiers change a known stage ceiling.
                let p = actors.mods.view(TargetSel::Player, snap);
                Some(
                    (p.eval(ModKey::ExtraProjectiles, ctx, base / per) * per)
                        .floor()
                        .max(0.),
                )
            }
            Some(Action::Flameblast([max_stages, _])) => Some(max_stages),
            _ => None,
        };
        if let Some(limit) = stage_limit {
            skill_use.insert("channel_stage_limit".into(), limit);
            if let Some(count) = snap.count(ScenarioVar::ChannelStages) {
                let stages = count.min(limit);
                snap.vars.insert(ScenarioVar::ChannelStages, stages);
                skill_use.insert("channel_stages".into(), stages);
            }
        }
        let rage_left = snap.check_requirements(&actors.mods);
        let player = actors.mods.view(TargetSel::Player, snap);
        if let Some(limit) = resolved.limit
            && ctx.matches(TagMask::SLAM | TagMask::FISSURE, TagMask::NONE)
            && let Some(&raw) = snap.vars.get(&ScenarioVar::EarthenPillars)
        {
            let max_pillars = player.skill_limit(pctx.skill_tags(), limit);
            snap.vars.insert(
                ScenarioVar::EarthenPillars,
                raw.floor().clamp(0., max_pillars),
            );
        }
        let player = actors.mods.view(TargetSel::Player, snap);
        let det_base = player.base(ModKey::DetonationTime, ctx);
        if det_base > 0. {
            snap.detonation_time = det_base * player.mult(ModKey::DetonationTime, ctx);
            put_positive(skill_use, "detonation_time_seconds", snap.detonation_time);
        }
        rage_left
    }
}
