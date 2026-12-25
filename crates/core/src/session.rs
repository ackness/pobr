//! Public evaluation session, typed metrics, `BuildPatch`, and `eval_batch`.
//! Internal `ModStore` and intermediate stages remain strictly private.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::calc::{BuildSpec, StageOutputs, SupportSpec, evaluate_pipeline};
use crate::pack::GamePack;
use crate::resolve::{has_unresolved_pack_refs, resolve_build_with_pack};
use crate::rules::{BindingRegistry, ConditionKey, CoverageGate, ScenarioVar};
use crate::rules_items::build_default_registry;
use crate::types::{SourceInstanceId, SourcePacket, StatOrigin};

/// Strongly-typed public metric identifiers (replaces 348-field `OutputTable`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MetricId {
    CombinedDps,
    CombinedAps,
    MainHandAps,
    OffHandAps,
    MainHandAvgHit,
    OffHandAvgHit,
    ProjectileCount,
    IgniteMult,
    IgniteDps,
    BleedDps,
    PoisonDps,
    ShockEffect,
    IgniteChance,
    BleedChance,
    PoisonChance,
    ShockChance,
    TotalTriggerRate,
    MaxLife,
    MaxMana,
    MaxEs,
    Armour,
    Evasion,
    FireRes,
    ColdRes,
    LightningRes,
    ChaosRes,
    PhysMaxHit,
    FireMaxHit,
    ColdMaxHit,
    LightningMaxHit,
    ChaosMaxHit,
    WorstMaxHit,
    Ehp,
    CritChance,
    CritMult,
    LifeRegen,
    ManaRegen,
    EvadeChance,
    BlockChance,
    ChaosEsAbsorbed,
    ChaosLifeTaken,
    AllyInPresenceBonusDamage,
    AllyOutOfPresenceBonusDamage,
    MinionDps,
    MinionMaxLife,
    MinionAps,
    MinionElemResist,
}

/// Incremental CoW patch applied inside `Session::eval_batch` or `Session::apply_patch`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum BuildPatch {
    AddPacket {
        packet: SourcePacket,
    },
    RemovePacket {
        instance_id: SourceInstanceId,
    },
    AddSupport {
        support: SupportSpec,
    },
    RemoveSupport {
        id: String,
    },
    SetCondition {
        condition: ConditionKey,
        active: bool,
    },
    SetScenarioVar {
        var: ScenarioVar,
        value: f64,
    },
    AllocatePassive {
        graph_id: u32,
    },
    DeallocatePassive {
        graph_id: u32,
    },
    EquipBase {
        slot: crate::types::SlotKind,
        base_id: String,
    },
    UnequipBase {
        slot: crate::types::SlotKind,
    },
}

/// Single evaluation output always carrying honest `coverage_gate`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EvalReport {
    pub complete: bool,
    pub metrics: BTreeMap<MetricId, f64>,
    pub coverage_gate: CoverageGate,
    pub active_skill_stats: BTreeMap<String, (f64, StatOrigin)>,
    pub trigger_rates: BTreeMap<String, f64>,
}

/// Compact batch evaluation output for planners, `what-if`, `verify`, and `ablate`.
/// Propagates per-patch `complete` status so incomplete candidates are never ranked as complete.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BatchEvalResult {
    pub metric_ids: Vec<MetricId>,
    /// Row-major matrix: `patch_idx * metric_ids.len() + metric_idx`.
    pub values: Vec<f64>,
    pub complete: Vec<bool>,
    pub unsupported_counts: Vec<usize>,
}

impl BatchEvalResult {
    pub fn metric(&self, patch_idx: usize, metric_pos: usize) -> f64 {
        self.values[patch_idx * self.metric_ids.len() + metric_pos]
    }
}

/// Stateful build session exposing only the stable public primitives.
#[derive(Debug, Clone)]
pub struct Session {
    registry: BindingRegistry,
    build: BuildSpec,
    pack: Option<Arc<GamePack>>,
}

impl Session {
    pub fn open(build: BuildSpec) -> Result<Self, String> {
        let registry = build_default_registry()?;
        Ok(Self {
            registry,
            build,
            pack: None,
        })
    }

    pub fn open_with_pack(build: BuildSpec, pack: Arc<GamePack>) -> Result<Self, String> {
        let registry = build_default_registry()?;
        Ok(Self {
            registry,
            build,
            pack: Some(pack),
        })
    }

    fn eval_build(&self, build: &BuildSpec) -> StageOutputs {
        let mut extra_unsupported = Vec::new();
        if let Some(v) = build.skill_base_multiplier
            && (!v.is_finite() || v < 0.0)
        {
            extra_unsupported.push(crate::rules::UnsupportedEntry {
                instance_id: SourceInstanceId("build".into()),
                stat_id: "skill_base_multiplier".into(),
                value: v,
                reason: "invalid_skill_multiplier".into(),
            });
        }
        if let Some(v) = build.skill_attack_speed_multiplier
            && (!v.is_finite() || v < 0.0)
        {
            extra_unsupported.push(crate::rules::UnsupportedEntry {
                instance_id: SourceInstanceId("build".into()),
                stat_id: "skill_attack_speed_multiplier".into(),
                value: v,
                reason: "invalid_skill_multiplier".into(),
            });
        }
        if let Some(v) = build.skill_added_attack_time_ms
            && (!v.is_finite() || v < 0.0)
        {
            extra_unsupported.push(crate::rules::UnsupportedEntry {
                instance_id: SourceInstanceId("build".into()),
                stat_id: "skill_added_attack_time_ms".into(),
                value: v,
                reason: "invalid_skill_added_attack_time".into(),
            });
        }
        if !build.scenario.enemy_armour.is_finite() || build.scenario.enemy_armour < 0.0 {
            extra_unsupported.push(crate::rules::UnsupportedEntry {
                instance_id: SourceInstanceId("scenario".into()),
                stat_id: "enemy_armour".into(),
                value: build.scenario.enemy_armour,
                reason: "invalid_enemy_armour".into(),
            });
        }
        if let Some(acc) = build.scenario.enemy_accuracy
            && (!acc.is_finite() || acc < 0.0)
        {
            extra_unsupported.push(crate::rules::UnsupportedEntry {
                instance_id: SourceInstanceId("scenario".into()),
                stat_id: "enemy_accuracy".into(),
                value: acc,
                reason: "invalid_enemy_accuracy".into(),
            });
        }
        if let Some(dmg) = build.scenario.enemy_hit_damage
            && dmg.iter().any(|v| !v.is_finite() || *v < 0.0)
        {
            extra_unsupported.push(crate::rules::UnsupportedEntry {
                instance_id: SourceInstanceId("scenario".into()),
                stat_id: "enemy_hit_damage".into(),
                value: 0.0,
                reason: "invalid_enemy_hit_damage".into(),
            });
        }
        if let Some(thr) = build.scenario.enemy_ailment_threshold
            && (!thr.is_finite() || thr <= 0.0)
        {
            extra_unsupported.push(crate::rules::UnsupportedEntry {
                instance_id: SourceInstanceId("scenario".into()),
                stat_id: "enemy_ailment_threshold".into(),
                value: thr,
                reason: "invalid_enemy_ailment_threshold".into(),
            });
        }

        extra_unsupported.extend(build.import_unsupported.iter().cloned());
        let mut out = if let Some(pack) = &self.pack {
            let (effective, mut pack_unsupported) = resolve_build_with_pack(build, pack);
            extra_unsupported.append(&mut pack_unsupported);
            evaluate_pipeline(&effective, &self.registry)
        } else {
            if has_unresolved_pack_refs(build) {
                extra_unsupported.push(crate::rules::UnsupportedEntry {
                    instance_id: SourceInstanceId("build".into()),
                    stat_id: "game_pack".into(),
                    value: 0.0,
                    reason: "missing_game_pack".into(),
                });
            }
            evaluate_pipeline(build, &self.registry)
        };
        out.resolved
            .coverage_gate
            .unsupported
            .append(&mut extra_unsupported);
        out
    }

    pub fn build(&self) -> &BuildSpec {
        &self.build
    }

    pub fn pack(&self) -> Option<&Arc<GamePack>> {
        self.pack.as_ref()
    }

    pub fn apply_patch(&mut self, patch: &BuildPatch) {
        apply_patch_to_build(&mut self.build, patch);
    }

    pub fn eval(&self, metrics: &[MetricId]) -> EvalReport {
        let mut out = self.eval_build(&self.build);
        let mut map = BTreeMap::new();
        for &m in metrics {
            let val =
                match project_metric(&out, m, &self.build) {
                    Ok(raw) if raw.is_finite() => raw,
                    Ok(_) => {
                        out.resolved.coverage_gate.unsupported.push(
                            crate::rules::UnsupportedEntry {
                                instance_id: SourceInstanceId("calc".into()),
                                stat_id: format!("{m:?}"),
                                value: 0.0,
                                reason: "non_finite_metric".into(),
                            },
                        );
                        0.0
                    }
                    Err(reason) => {
                        out.resolved.coverage_gate.unsupported.push(
                            crate::rules::UnsupportedEntry {
                                instance_id: SourceInstanceId("scenario".into()),
                                stat_id: format!("{m:?}"),
                                value: 0.0,
                                reason: reason.into(),
                            },
                        );
                        0.0
                    }
                };
            map.insert(m, val);
        }
        EvalReport {
            complete: out.resolved.coverage_gate.is_complete(),
            metrics: map,
            coverage_gate: out.resolved.coverage_gate,
            active_skill_stats: out.resolved.active_skill_stats,
            trigger_rates: out.rates.trigger_rates,
        }
    }

    /// Evaluates N independent CoW patches against the baseline session in one call.
    /// Returns `Err` instead of panicking if `patches.len() * metrics.len()` exceeds budget.
    pub fn eval_batch(
        &self,
        patches: &[Vec<BuildPatch>],
        metrics: &[MetricId],
    ) -> Result<BatchEvalResult, String> {
        const MAX_BATCH_CELLS: usize = 1_000_000;
        let n = patches.len();
        let m = metrics.len();
        let total = n
            .checked_mul(m)
            .filter(|&c| c <= MAX_BATCH_CELLS)
            .ok_or_else(|| {
                format!("eval_batch cell budget exceeded ({n} x {m} > {MAX_BATCH_CELLS})")
            })?;
        let mut values = Vec::with_capacity(total);
        let mut complete = Vec::with_capacity(n);
        let mut unsupported_counts = Vec::with_capacity(n);

        for patch_set in patches {
            let mut candidate = self.build.clone();
            for p in patch_set {
                apply_patch_to_build(&mut candidate, p);
            }
            let out = self.eval_build(&candidate);
            let mut non_finite_count = 0usize;
            for &metric in metrics {
                match project_metric(&out, metric, &candidate) {
                    Ok(raw) if raw.is_finite() => values.push(raw),
                    _ => {
                        non_finite_count += 1;
                        values.push(0.0);
                    }
                }
            }
            complete.push(out.resolved.coverage_gate.is_complete() && non_finite_count == 0);
            unsupported_counts
                .push(out.resolved.coverage_gate.unsupported.len() + non_finite_count);
        }

        Ok(BatchEvalResult {
            metric_ids: metrics.to_vec(),
            values,
            complete,
            unsupported_counts,
        })
    }
}

fn apply_patch_to_build(build: &mut BuildSpec, patch: &BuildPatch) {
    match patch {
        BuildPatch::AddPacket { packet } => build.packets.push(packet.clone()),
        BuildPatch::RemovePacket { instance_id } => {
            build.packets.retain(|p| &p.instance_id != instance_id);
        }
        BuildPatch::AddSupport { support } => build.supports.push(support.clone()),
        BuildPatch::RemoveSupport { id } => build.supports.retain(|s| s.id != *id),
        BuildPatch::SetCondition { condition, active } => {
            if *active {
                build.scenario.conditions.insert(*condition);
            } else {
                build.scenario.conditions.remove(condition);
            }
        }
        BuildPatch::SetScenarioVar { var, value } => {
            build.scenario.vars.insert(*var, *value);
        }
        BuildPatch::AllocatePassive { graph_id } => {
            if !build.allocated_passives.contains(graph_id) {
                build.allocated_passives.push(*graph_id);
            }
        }
        BuildPatch::DeallocatePassive { graph_id } => {
            build.allocated_passives.retain(|id| id != graph_id);
        }
        BuildPatch::EquipBase { slot, base_id } => {
            if let Some(existing) = build.equipped_bases.iter_mut().find(|(s, _)| s == slot) {
                existing.1.clone_from(base_id);
            } else {
                build.equipped_bases.push((*slot, base_id.clone()));
            }
        }
        BuildPatch::UnequipBase { slot } => {
            build.equipped_bases.retain(|(s, _)| s != slot);
        }
    }
}

fn project_metric(
    out: &StageOutputs,
    metric: MetricId,
    build: &BuildSpec,
) -> Result<f64, &'static str> {
    let val = match metric {
        MetricId::CombinedDps => out.combined_dps,
        MetricId::CombinedAps => out.rates.combined_aps,
        MetricId::MainHandAps => out
            .hits
            .hands
            .iter()
            .zip(&out.rates.per_hand_aps)
            .find(|(h, _)| h.slot == crate::types::SlotKind::WeaponMain)
            .map_or(0.0, |(_, &aps)| aps),
        MetricId::OffHandAps => out
            .hits
            .hands
            .iter()
            .zip(&out.rates.per_hand_aps)
            .find(|(h, _)| h.slot == crate::types::SlotKind::WeaponOff)
            .map_or(0.0, |(_, &aps)| aps),
        MetricId::MainHandAvgHit => out
            .hits
            .hands
            .iter()
            .find(|h| h.slot == crate::types::SlotKind::WeaponMain)
            .map_or(0.0, |h| h.avg_hit),
        MetricId::OffHandAvgHit => out
            .hits
            .hands
            .iter()
            .find(|h| h.slot == crate::types::SlotKind::WeaponOff)
            .map_or(0.0, |h| h.avg_hit),
        MetricId::ProjectileCount => f64::from(out.hits.projectile_count),
        MetricId::IgniteMult => out.ailments.ignite_mult,
        MetricId::IgniteDps => out.ailments.ignite_dps,
        MetricId::BleedDps => out.ailments.bleed_dps,
        MetricId::PoisonDps => out.ailments.poison_dps,
        MetricId::ShockEffect => out.ailments.shock_effect,
        MetricId::IgniteChance => out.ailments.ignite_chance,
        MetricId::BleedChance => out.ailments.bleed_chance,
        MetricId::PoisonChance => out.ailments.poison_chance,
        MetricId::ShockChance => out.ailments.shock_chance,
        MetricId::TotalTriggerRate => out.rates.total_trigger_rate,
        MetricId::MaxLife => out.survival.max_life,
        MetricId::MaxMana => out.survival.max_mana,
        MetricId::MaxEs => out.survival.max_es,
        MetricId::Armour => out.survival.armour,
        MetricId::Evasion => out.survival.evasion,
        MetricId::FireRes => out.survival.fire_res,
        MetricId::ColdRes => out.survival.cold_res,
        MetricId::LightningRes => out.survival.lightning_res,
        MetricId::ChaosRes => out.survival.chaos_res,
        MetricId::PhysMaxHit => out.survival.phys_max_hit,
        MetricId::FireMaxHit => out.survival.fire_max_hit,
        MetricId::ColdMaxHit => out.survival.cold_max_hit,
        MetricId::LightningMaxHit => out.survival.lightning_max_hit,
        MetricId::ChaosMaxHit => out.survival.chaos_max_hit,
        MetricId::WorstMaxHit => out.survival.worst_max_hit,
        MetricId::Ehp => {
            return out.survival.ehp.ok_or_else(|| {
                if build.scenario.enemy_hit_damage.is_none() {
                    "missing_enemy_hit_damage"
                } else {
                    "missing_enemy_accuracy"
                }
            });
        }
        MetricId::CritChance => out
            .hits
            .hands
            .iter()
            .find(|h| h.slot == crate::types::SlotKind::WeaponMain)
            .map_or(0.0, |h| h.crit_chance),
        MetricId::CritMult => out
            .hits
            .hands
            .iter()
            .find(|h| h.slot == crate::types::SlotKind::WeaponMain)
            .map_or(2.0, |h| h.crit_mult),
        MetricId::LifeRegen => out.survival.life_regen,
        MetricId::ManaRegen => out.survival.mana_regen,
        MetricId::EvadeChance => out.survival.evade_chance.ok_or("missing_enemy_accuracy")?,
        MetricId::BlockChance => out.survival.block_chance,
        MetricId::ChaosEsAbsorbed => out.survival.chaos_es_absorbed,
        MetricId::ChaosLifeTaken => out.survival.chaos_life_taken,
        MetricId::AllyInPresenceBonusDamage => out.actors.ally_in_presence_bonus_damage,
        MetricId::AllyOutOfPresenceBonusDamage => out.actors.ally_out_of_presence_bonus_damage,
        MetricId::MinionDps => out.minion.dps,
        MetricId::MinionMaxLife => out.minion.max_life,
        MetricId::MinionAps => out.minion.aps,
        MetricId::MinionElemResist => out.minion.elem_resist,
    };
    Ok(val)
}
