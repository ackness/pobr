//! Forward evaluation of the selected build. Only the optional Barrage comparison forks the action.
use std::collections::BTreeMap;

use super::{
    ActorInputs, AilmentsDot, BindingRegistry, BuffStats, BuildSpec, ConditionKey, CoverageGate,
    FlagId, FlaskReport, HandHits, ModKey, ModView, PipelineCtx, ResolvedBuild, RevivalSource,
    ScenarioVar, SlotKind, StageOutputs, StatSnapshot, Survival, TagMask, TargetSel, UnsupLog,
    action::{ActionPass, PlayerAction},
    actors, ailments, buffs, flasks, minions, put_positive, stage1_resolve, survival,
};
use crate::resolve::SkillInputs;

pub(crate) fn evaluate_pipeline(
    build: &BuildSpec,
    registry: &BindingRegistry,
    pack: Option<&crate::GamePack>,
    mut skills: SkillInputs,
    trace_hits: bool,
) -> StageOutputs {
    let (mut flasks, conflicts) = flasks::equipped(build, pack);
    let mut resolved = stage1_resolve(build, registry, pack, &mut flasks, &mut skills.buffs);
    resolved.coverage_gate.unsupported.extend(conflicts);

    let pctx = PipelineCtx::new(build, pack);
    let ctx = pctx.ctx;
    let (actors, initial) = pctx.prepare_actors(&mut resolved, registry, &skills, &flasks);
    let (mut survival, mut snap, mut flasks) = survival::evaluate_survival(
        pctx,
        &actors,
        initial,
        flasks,
        &skills,
        resolved.shade,
        &mut resolved.coverage_gate,
    );

    let mut buff_stats =
        pctx.settle_buffs(&skills, &actors, &mut resolved, &mut snap, &mut survival);
    let mut skill_use =
        pctx.settle_post_survival_bonuses(&mut resolved, &actors, &mut snap, &flasks);

    let pass = ActionPass {
        pctx,
        actors: &actors,
        survival: &survival,
        buffs: &skills.buffs,
    };
    let controls = pass.settle_secondary_hits(
        &mut snap,
        &mut flasks,
        &mut buff_stats,
        &mut resolved.coverage_gate,
    );
    let (action, barrage_comparison) = pass.evaluate(
        &mut resolved,
        &mut snap,
        &mut flasks,
        &mut skill_use,
        &mut buff_stats,
        trace_hits,
    );
    let player = actors.mods.view(TargetSel::Player, &snap);
    let thorns_damage = actors.thorns(build, &snap, ctx, &mut skill_use);
    let freeze_buildup =
        action.settle_controls(pctx, player, controls, &mut resolved, &mut skill_use);

    let PlayerAction {
        hits,
        rates,
        usage,
        rage_left,
        ..
    } = action;
    let ailments =
        ailments::compute_ailments_dot(pctx, &actors, &snap, &hits, &rates, &mut skill_use);
    if build.can_hit() {
        player.armour_break_charges(ctx, &mut skill_use);
    }
    let minion =
        minions::evaluate_minion(build, &actors, &snap, resolved.pack_order, &mut skill_use);

    let hit_dps = rates.damage_per_second(hits.hands.iter().map(|h| h.sequence_damage));
    let scale = usage.attack_scale(build);
    skill_use.extend(usage.report(rates.combined_aps, rage_left));
    let mut put = |name: &str, value| {
        skill_use.insert(name.into(), value);
    };
    rates.cooldown.report("interval_seconds", &mut put);
    player.glory(ctx, put);
    pass.report_movement(player, &resolved, &mut skill_use);
    let melee_range = pass.melee_range(player, &mut skill_use);
    pass.report_melee_splash(player, &hits, &rates, hit_dps, scale, &mut skill_use);
    let combined_dps = finalize_combined_dps(
        build,
        &hits,
        player,
        hit_dps,
        &ailments,
        &mut skill_use,
        &mut resolved.coverage_gate,
    );
    resolved.coverage_gate.partition_excluded();

    StageOutputs {
        reservation_owner: skills.reservation_owner,
        barrage_comparison,
        skill_use,
        freeze_buildup,
        melee_range,
        buff_stats,
        flasks,
        resolved,
        actors,
        snapshot: snap,
        hits,
        can_hit: build.can_hit(),
        rates,
        ailments,
        survival,
        minion,
        hit_dps,
        thorns_damage,
        combined_dps,
    }
}

impl PipelineCtx<'_> {
    fn prepare_actors(
        self,
        resolved: &mut ResolvedBuild,
        registry: &BindingRegistry,
        skills: &SkillInputs,
        flasks: &[flasks::Equipped<'_>],
    ) -> (ActorInputs, StatSnapshot) {
        let Self {
            build, pack, ctx, ..
        } = self;
        let gate = &mut resolved.coverage_gate;
        let mut initial = StatSnapshot::from_build(build, pack);
        if skills.is_detonation_hit
            || (pack.is_none()
                && crate::resolve::has_ci(&build.active_skill_types, "DetonatesAfterTime")
                && build.hit_context(ctx).matches(TagMask::AREA, TagMask::SLAM))
        {
            initial.conditions.insert(ConditionKey::DetonationHit);
        }
        if skills.buffs.iter().filter(|b| b.offering.is_some()).count() >= 2 {
            initial
                .conditions
                .insert(ConditionKey::TwoDifferentActiveOfferings);
        }
        if ctx.matches(TagMask::CHANNEL, TagMask::NONE)
            || initial.var(ScenarioVar::ChannellingSeconds) > 0.
        {
            initial.conditions.insert(ConditionKey::Channelling);
        }
        buffs::marks::validate(
            &skills.buffs,
            &build.scenario,
            &mut initial,
            &mut gate.unsupported,
        );
        buffs::remnants::validate(&skills.buffs, &mut initial, &mut gate.unsupported);
        if initial.vars.contains_key(&ScenarioVar::ConfluxElement)
            && !skills.buffs.iter().any(|b| b.local.conflux.is_some())
        {
            gate.unsupported.log0(
                "scenario",
                crate::resolve::CONFLUX_DAMAGE,
                "missing_buff_source",
            );
        }

        // Reuse validated equipment so flasks and ambiguous charm slots cannot grant life.
        initial.equipped_charms = flasks
            .iter()
            .filter(|f| f.slot == SlotKind::Charm)
            .count()
            .min(6) as f64;
        // A charm still occupies its slot when its rolls cannot be attributed.
        let occupied = build
            .equipped_bases
            .iter()
            .filter(|(slot, id)| {
                *slot == SlotKind::Charm
                    && pack.is_none_or(|p| {
                        p.base_item(id)
                            .is_some_and(|b| crate::resolve::base_fits_slot(*slot, b))
                    })
            })
            .count();
        initial.empty_charm_slots = (resolved.charm_slots.clamp(0., 6.) - occupied as f64).max(0.);

        let actors =
            actors::stage2_actor_inputs(self, resolved, registry, flasks, &initial, skills);
        initial.select_max_charges(&actors.mods, build.use_max_charges);
        if let Some(hand) = actors
            .settled_weapons
            .iter()
            .find(|w| w.slot == SlotKind::WeaponMain)
        {
            initial.main_hand_damage = [hand.base_min, hand.base_max];
        }

        (actors, initial)
    }

    fn settle_buffs(
        self,
        skills: &SkillInputs,
        actors: &ActorInputs,
        resolved: &mut ResolvedBuild,
        snap: &mut StatSnapshot,
        survival: &mut Survival,
    ) -> BuffStats {
        let (build, ctx) = (self.build, self.ctx);
        if let Some((_, recoup)) = skills.active_companion
            && let Some(redirect) = &survival.companion_redirect
            && build
                .skill_level
                .as_ref()
                .is_some_and(|(id, _)| id == &redirect.skill_id)
        {
            resolved
                .buff_vars
                .insert(ScenarioVar::MissingCompanionLifePct);
            redirect.report(recoup, &mut resolved.coverage_gate, |k, v| {
                snap.skill_use.insert(k.into(), v);
            });
        }
        let buffs = &skills.buffs;
        resolved.check_mana_gains(ctx, buffs, snap);
        let gate = &mut resolved.coverage_gate;
        let mut buff_stats = BuffStats::new();
        for buff in buffs {
            let row = buff.settle(actors, snap, survival, gate, resolved.pack_order, build);
            buff_stats.insert(buff.id.clone(), row);
        }
        buffs::debuff::apply(build, buffs, &actors.mods, snap, ctx, gate);
        buffs::spell::apply(buffs, &mut buff_stats, &actors.mods, snap, ctx, gate);

        buff_stats
    }

    fn settle_post_survival_bonuses(
        self,
        resolved: &mut ResolvedBuild,
        actors: &ActorInputs,
        snap: &mut StatSnapshot,
        flasks: &[FlaskReport],
    ) -> BTreeMap<String, f64> {
        let mut skill_use = std::mem::take(&mut snap.skill_use);
        let p = actors.mods.view(TargetSel::Player, snap);
        if !p.flag(FlagId::CannotUseCharms, TagMask::NONE) {
            let mana = p.base(ModKey::CharmRecovery, TagMask::MANA);
            put_positive(&mut skill_use, "mana_on_charm_use", mana);
        }
        let revive = p.base(ModKey::MinionReviveRecovery, TagMask::LIFE);
        put_positive(&mut skill_use, "life_on_minion_revive", revive);
        if !snap.inhibited {
            flasks::apply_ambrosia(
                resolved.ambrosia,
                flasks,
                self.pack,
                snap,
                &mut skill_use,
                &mut resolved.coverage_gate,
            );
        }
        if let Some(delay) = resolved.minion_death_delay {
            skill_use.insert("minion_death_delay_seconds".into(), delay);
        }
        if matches!(resolved.revival, Some(RevivalSource::Active))
            && let Some(seconds) = actors.mods.view(TargetSel::Minion, snap).first_revive()
        {
            skill_use.insert(
                "minion_first_revive".into(),
                seconds + resolved.minion_death_delay.unwrap_or_default(),
            );
        }
        actors
            .mods
            .view(TargetSel::AlliesInPresence, snap)
            .presence_grants(self.build.ally_armour, &mut skill_use);
        snap.exposures = actors.mods.view(TargetSel::Player, snap).exposures(
            self.ctx,
            self.build.scenario.enemy_exposures,
            None,
            |name, v| {
                skill_use.insert(name.into(), v);
            },
        );
        skill_use
    }
}

impl ActionPass<'_> {
    fn settle_secondary_hits(
        &self,
        snap: &mut StatSnapshot,
        flasks: &mut [FlaskReport],
        buff_stats: &mut BuffStats,
        gate: &mut CoverageGate,
    ) -> TagMask {
        let mut controls = TagMask::NONE;
        // All debuffs are settled. Evaluate secondary hits before the main projectile path.
        for buff in self.buffs {
            if let Some(row) = buff_stats.get_mut(&buff.id) {
                controls |= buff.settle_hits(self.pctx.build, self.actors, snap, flasks, row, gate);
            }
        }
        buffs::warcry::empower(
            self.buffs,
            buff_stats,
            &self.actors.mods,
            snap,
            self.pctx.ctx,
            gate,
        );

        controls
    }
}

fn finalize_combined_dps(
    build: &BuildSpec,
    hits: &HandHits,
    player: ModView<'_>,
    hit_dps: f64,
    ailments: &AilmentsDot,
    skill_use: &mut BTreeMap<String, f64>,
    gate: &mut CoverageGate,
) -> f64 {
    let mut raw_dps = hit_dps
        + ailments.ignite_dps
        + ailments.bleed_dps
        + ailments.poison_dps
        + ailments.skill_dot_dps;
    let skill_ctx = hits.skill_ctx;
    let cull = if player.flag(FlagId::CullingStrike, skill_ctx) {
        1.
    } else if player.flag(FlagId::CritCullingStrike, skill_ctx) {
        hits.mean(|h| h.crit_chance, 0.)
    } else {
        0.
    };
    if cull > 0. && build.can_hit() && hit_dps > 0. {
        let threshold = player.cull_threshold(skill_ctx);
        skill_use.insert("cull_threshold_pct".into(), threshold);
        if cull * threshold < 100. {
            raw_dps /= 1. - cull * threshold / 100.;
        } else {
            gate.unsupported
                .log0("calc", "cull_threshold", "invalid_cull_threshold");
        }
    }
    if raw_dps.is_finite() {
        raw_dps
    } else {
        gate.unsupported
            .log0("calc", "combined_dps", "non_finite_metric");
        0.0
    }
}
