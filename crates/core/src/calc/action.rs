//! One use of a direct attack in the selected scenario. No rotation is implied.
mod prepare;
mod report;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::{
    ActorInputs, BuffStats, ConditionKey, DualWieldMode, FlagId, FlaskReport, HandHits, ModView,
    PipelineCtx, Rates, ResolvedBuild, SkillUse, StatSnapshot, Survival, TagMask, TargetSel,
    buffs::BuffInput, skill::Cooldown, stage3_hand_hits, stage4_rates,
};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct AttackSample {
    pub empowered: bool,
    /// Expected primary damage, including misses, before repeats.
    pub first_hit: f64,
    pub expected_repeats: f64,
    /// Direct hit damage only. Each repeat checks mitigation independently.
    pub damage_per_use: f64,
    pub uses_per_second: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BarrageComparison {
    /// Links to the activation's costs and cast time in buff_stats.
    pub buff_id: String,
    pub without_barrage: AttackSample,
    pub with_barrage: AttackSample,
    pub stored_uses: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cooldown_seconds: Option<f64>,
    /// Tick-limited recovery of a single use, independent of stored capacity.
    pub recharge_per_second: f64,
}

enum ActionMode {
    Selected,
    Trace,
    WithoutBarrage,
}

pub(super) struct ActionPass<'a> {
    pub pctx: PipelineCtx<'a>,
    pub actors: &'a ActorInputs,
    pub survival: &'a Survival,
    pub buffs: &'a [BuffInput],
}

pub(super) struct PlayerAction {
    pub usage: SkillUse,
    pub hits: HandHits,
    pub rates: Rates,
    pub rage_left: Option<f64>,
    hands_per_use: f64,
}

impl ActionPass<'_> {
    pub(super) fn evaluate(
        &self,
        resolved: &mut ResolvedBuild,
        snap: &mut StatSnapshot,
        flasks: &mut [FlaskReport],
        skill_use: &mut BTreeMap<String, f64>,
        buff_stats: &mut BuffStats,
        trace_hits: bool,
    ) -> (PlayerAction, Option<BarrageComparison>) {
        // Compare the same socketed setup before Barrage empowers this use. The
        // other sources of EmpoweredAttack and the selected scenario stay intact.
        let build = self.pctx.build;
        let ordinary = if trace_hits
            && self.pctx.barrageable()
            && self.buffs.iter().filter(|b| b.is_barrage()).count() == 1
            && build.can_hit()
            && build.hit_rate_override.is_none()
            && !snap.inhibited
        {
            let mut plain = snap.clone();
            let mut alternate = resolved.clone();
            let action = self.run(
                &mut alternate,
                &mut plain,
                &mut flasks.to_vec(),
                &mut skill_use.clone(),
                ActionMode::WithoutBarrage,
            );
            action.sample(&plain, &alternate)
        } else {
            None
        };
        let action = self.run(
            resolved,
            snap,
            flasks,
            skill_use,
            if trace_hits {
                ActionMode::Trace
            } else {
                ActionMode::Selected
            },
        );
        let player = self.actors.mods.view(TargetSel::Player, snap);
        let comparison = action.settle_timing(player, resolved, self.buffs, buff_stats, ordinary);
        (action, comparison)
    }

    fn run(
        &self,
        resolved: &mut ResolvedBuild,
        snap: &mut StatSnapshot,
        flasks: &mut [FlaskReport],
        skill_use: &mut BTreeMap<String, f64>,
        mode: ActionMode,
    ) -> PlayerAction {
        let Self { pctx, actors, .. } = *self;
        let build = pctx.build;
        let rage_left = self.prepare(
            resolved,
            snap,
            flasks,
            skill_use,
            !matches!(mode, ActionMode::WithoutBarrage),
        );

        let usage = SkillUse::new(
            build,
            resolved,
            actors.mods.view(TargetSel::Player, snap),
            pctx.skill_tags(),
            skill_use.get("ward_cost").copied(),
            self.survival,
        );
        let hits = stage3_hand_hits(
            pctx,
            resolved,
            actors,
            snap,
            &usage,
            matches!(mode, ActionMode::Trace) && build.can_hit(),
            skill_use,
        );
        let player = actors.mods.view(TargetSel::Player, snap);
        let dual_wield_mode = if build.dual_wield_mode == DualWieldMode::Simultaneous
            || (snap.dual_wielding
                && snap.has_cond(ConditionKey::Ambushing)
                && player.flag(FlagId::SimultaneousWhenAmbushing, hits.skill_ctx))
        {
            DualWieldMode::Simultaneous
        } else {
            DualWieldMode::Alternating
        };
        let rates = stage4_rates(
            pctx,
            actors,
            snap,
            &hits,
            dual_wield_mode,
            skill_use,
            resolved,
        );

        // A single use has a known hit even when its trigger frequency is unknown.
        let hands_per_use = match dual_wield_mode {
            DualWieldMode::Alternating => 1.,
            DualWieldMode::Simultaneous => hits.hands.len() as f64,
        };

        PlayerAction {
            usage,
            hits,
            rates,
            rage_left,
            hands_per_use,
        }
    }
}

impl PlayerAction {
    fn settle_timing(
        &self,
        player: ModView<'_>,
        resolved: &ResolvedBuild,
        buffs: &[BuffInput],
        buff_stats: &mut BuffStats,
        ordinary: Option<AttackSample>,
    ) -> Option<BarrageComparison> {
        let mut barrage_comparison = None;
        for buff in buffs {
            let row = buff_stats.get_mut(&buff.id).expect("settled buff");
            let cooldown = buff.timing(player, self.rates.empowered_attack_ms, row);
            if let Some(without) = ordinary
                && buff.is_barrage()
                && player.inhibited_life_cost(row).is_none()
            {
                barrage_comparison =
                    self.barrage(player.snap, resolved, without, &buff.id, cooldown);
            }
        }
        barrage_comparison
    }

    fn sample(&self, snap: &StatSnapshot, resolved: &ResolvedBuild) -> Option<AttackSample> {
        let hits = &self.hits;
        // A periodic pulse, a channel or an external trigger does not give a
        // known number of hits per direct attack. Never multiply by volley size.
        if snap.inhibited
            || resolved
                .coverage_gate
                .unsupported
                .iter()
                .any(|entry| entry.reason == "impossible_projectile_path")
            || hits.hands.is_empty()
            || hits.primary_hits != 1.
            || self.rates.trigger_status.is_some()
            || !hits
                .skill_ctx
                .matches(TagMask::ATTACK, TagMask::SLAM | TagMask::CHANNEL)
        {
            return None;
        }
        let first_hit = self.hands_per_use * hits.mean(|h| h.avg_hit, 0.);
        let damage_per_use = self.hands_per_use
            * hits.hands.iter().map(|h| h.sequence_damage).sum::<f64>()
            / hits.hands.len() as f64;
        let expected_repeats = hits.repeat_count;
        let uses_per_second = self.rates.combined_aps;
        [first_hit, damage_per_use, expected_repeats, uses_per_second]
            .into_iter()
            .all(f64::is_finite)
            .then_some(AttackSample {
                empowered: snap.has_cond(ConditionKey::EmpoweredAttack),
                first_hit,
                expected_repeats,
                damage_per_use,
                uses_per_second,
            })
    }

    fn barrage(
        &self,
        snap: &StatSnapshot,
        resolved: &ResolvedBuild,
        without_barrage: AttackSample,
        id: &str,
        cooldown: Cooldown,
    ) -> Option<BarrageComparison> {
        self.rates.empowered_attack_ms?;
        let with_barrage = self.sample(snap, resolved)?;
        if with_barrage.expected_repeats <= 0.
            || !super::is_pos_finite(cooldown.uses)
            || cooldown.seconds.is_some_and(|s| !super::is_pos_finite(s))
        {
            return None;
        }
        Some(BarrageComparison {
            buff_id: id.to_owned(),
            without_barrage,
            with_barrage,
            stored_uses: cooldown.uses,
            cooldown_seconds: cooldown.seconds,
            recharge_per_second: cooldown.seconds.map_or(0., Cooldown::tick_rate),
        })
    }
}
