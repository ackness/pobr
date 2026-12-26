//! Public evaluation session, typed metrics, `BuildPatch`, and `eval_batch`.
//! Internal `ModStore` and intermediate stages remain strictly private.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::calc::{BuildSpec, StageOutputs, SupportSpec, evaluate_pipeline};
use crate::pack::GamePack;
use crate::resolve::{UnsupLog, has_unresolved_pack_refs, resolve_build_with_pack};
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
    // Character & skill utility metrics (executed in calc/)
    Spirit,
    MovementSpeed,
    AreaOfEffect,
    SkillDuration,
    ManaCostEfficiency,
    EsRechargeDelay,
    StunThreshold,
    AilmentThreshold,
    MaxRage,
    CritDamageReduction,
    LifeRecoup,
    ManaRecoup,
    LifeLeechAmount,
    StunBuildup,
    FreezeBuildup,
    ArmourBreakAmount,
    SlowPotency,
    MaxWard,
    ThornsDamage,
    ReservationEfficiency,
    FlaskRecoveryMult,
    CharmUtilityMult,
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
    fn init(build: BuildSpec, pack: Option<Arc<GamePack>>) -> Result<Self, String> {
        Ok(Self {
            registry: build_default_registry()?,
            build,
            pack,
        })
    }
    pub fn open(build: BuildSpec) -> Result<Self, String> {
        Self::init(build, None)
    }
    pub fn open_with_pack(build: BuildSpec, pack: Arc<GamePack>) -> Result<Self, String> {
        Self::init(build, Some(pack))
    }

    fn eval_build(&self, build: &BuildSpec) -> StageOutputs {
        let (mut extra, b, sc) = (Vec::new(), build, &build.scenario);
        for (opt, stat) in [
            (b.skill_base_multiplier, "skill_base_multiplier"),
            (
                b.skill_attack_speed_multiplier,
                "skill_attack_speed_multiplier",
            ),
            (b.skill_added_attack_time_ms, "skill_added_attack_time_ms"),
            (Some(sc.enemy_armour), "enemy_armour"),
            (sc.enemy_accuracy, "enemy_accuracy"),
            (sc.enemy_ailment_threshold, "enemy_ailment_threshold"),
        ] {
            if let Some(v) = opt
                && (!v.is_finite() || v < 0.0 || (stat == "enemy_ailment_threshold" && v == 0.0))
            {
                let inst = if stat.starts_with("enemy_") {
                    "scenario"
                } else {
                    "build"
                };
                let r = if stat.ends_with("_multiplier") {
                    "invalid_skill_multiplier".into()
                } else {
                    format!("invalid_{}", stat.strip_suffix("_ms").unwrap_or(stat))
                };
                extra.log(inst, stat, v, r);
            }
        }
        if sc
            .enemy_hit_damage
            .is_some_and(|d| d.iter().any(|v| !v.is_finite() || *v < 0.0))
        {
            extra.log0("scenario", "enemy_hit_damage", "invalid_enemy_hit_damage");
        }
        if self.pack.is_none() && has_unresolved_pack_refs(b) {
            extra.log0("build", "game_pack", "missing_game_pack");
        }
        extra.extend(b.import_unsupported.iter().cloned());
        let mut out = match &self.pack {
            Some(pack) => {
                let (eff, mut pu) = resolve_build_with_pack(b, pack);
                extra.append(&mut pu);
                evaluate_pipeline(&eff, &self.registry)
            }
            None => evaluate_pipeline(b, &self.registry),
        };
        out.resolved.coverage_gate.unsupported.append(&mut extra);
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
            let val = project_metric(&out, m, &self.build)
                .and_then(|v| v.is_finite().then_some(v).ok_or("non_finite_metric"))
                .unwrap_or_else(|r| {
                    let i = if r == "non_finite_metric" {
                        "calc"
                    } else {
                        "scenario"
                    };
                    out.resolved
                        .coverage_gate
                        .unsupported
                        .log0(i, format!("{m:?}"), r);
                    0.0
                });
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
        let (n, m) = (patches.len(), metrics.len());
        let total = n
            .checked_mul(m)
            .filter(|&c| c <= MAX_BATCH_CELLS)
            .ok_or_else(|| format!("eval_batch cell budget exceeded ({n} x {m})"))?;
        let (mut values, mut complete, mut unsupported_counts) = (
            Vec::with_capacity(total),
            Vec::with_capacity(n),
            Vec::with_capacity(n),
        );
        for patch_set in patches {
            let mut cand = self.build.clone();
            patch_set
                .iter()
                .for_each(|p| apply_patch_to_build(&mut cand, p));
            let out = self.eval_build(&cand);
            let mut bad = 0usize;
            for &metric in metrics {
                let raw = project_metric(&out, metric, &cand)
                    .ok()
                    .filter(|v| v.is_finite());
                bad += usize::from(raw.is_none());
                values.push(raw.unwrap_or(0.0));
            }
            complete.push(out.resolved.coverage_gate.is_complete() && bad == 0);
            unsupported_counts.push(out.resolved.coverage_gate.unsupported.len() + bad);
        }
        Ok(BatchEvalResult {
            metric_ids: metrics.to_vec(),
            values,
            complete,
            unsupported_counts,
        })
    }
}

fn equip_base_subslot(slot: crate::types::SlotKind, base_id: &str) -> Option<&'static str> {
    use crate::types::SlotKind as S;
    let pats: &[&str] = match slot {
        S::Armour => &[
            "/BodyArmours/",
            "/Helmets/",
            "/Gloves/",
            "/Boots/",
            "/Foci/",
            "/Focii/",
        ],
        S::Jewellery => &[
            "/Amulets/",
            "/Belts/",
            "/Rings/",
            "/Incursion/Arm",
            "/Incursion/Leg",
        ],
        _ => return None,
    };
    pats.iter()
        .copied()
        .find(|p| base_id.contains(p))
        .map(|p| if p == "/Focii/" { "/Foci/" } else { p })
}

fn apply_patch_to_build(build: &mut BuildSpec, patch: &BuildPatch) {
    use BuildPatch as P;
    match patch {
        P::AddPacket { packet } => build.packets.push(packet.clone()),
        P::RemovePacket { instance_id } => build.packets.retain(|p| &p.instance_id != instance_id),
        P::AddSupport { support } => build.supports.push(support.clone()),
        P::RemoveSupport { id } => build.supports.retain(|s| s.id != *id),
        P::SetCondition { condition, active } => {
            if *active {
                build.scenario.conditions.insert(*condition);
            } else {
                build.scenario.conditions.remove(condition);
            }
        }
        P::SetScenarioVar { var, value } => {
            build.scenario.vars.insert(*var, *value);
        }
        P::AllocatePassive { graph_id } => {
            if !build.allocated_passives.contains(graph_id) {
                build.allocated_passives.push(*graph_id);
            }
        }
        P::DeallocatePassive { graph_id } => build.allocated_passives.retain(|id| id != graph_id),
        P::EquipBase { slot, base_id } => {
            let sub = equip_base_subslot(*slot, base_id);
            let matches: Vec<usize> = build
                .equipped_bases
                .iter()
                .enumerate()
                .filter_map(|(i, (s, id))| {
                    (*s == *slot && (sub.is_none() || equip_base_subslot(*s, id) == sub))
                        .then_some(i)
                })
                .collect();
            match matches.as_slice() {
                [] => build.equipped_bases.push((*slot, base_id.clone())),
                [idx] => build.equipped_bases[*idx].1.clone_from(base_id),
                _ => build.import_unsupported.log0(
                    format!("equip_base:{slot:?}:{base_id}"),
                    base_id,
                    "ambiguous_equip_base_slot",
                ),
            }
        }
        P::UnequipBase { slot } => build.equipped_bases.retain(|(s, _)| s != slot),
    }
}

fn project_metric(
    out: &StageOutputs,
    metric: MetricId,
    build: &BuildSpec,
) -> Result<f64, &'static str> {
    use crate::types::SlotKind as S;
    let hand = |slot| out.hits.hands.iter().find(|h| h.slot == slot);
    let main_hand = || hand(S::WeaponMain).or_else(|| hand(S::Shield));
    let hand_aps = |slot| {
        out.hits
            .hands
            .iter()
            .zip(&out.rates.per_hand_aps)
            .find(|(h, _)| h.slot == slot)
            .map_or(0.0, |(_, &a)| a)
    };
    let val = match metric {
        MetricId::CombinedDps => out.combined_dps,
        MetricId::CombinedAps => out.rates.combined_aps,
        MetricId::MainHandAps => hand_aps(S::WeaponMain),
        MetricId::OffHandAps => hand_aps(S::WeaponOff),
        MetricId::MainHandAvgHit => main_hand().map_or(0.0, |h| h.hit.avg_hit),
        MetricId::OffHandAvgHit => hand(S::WeaponOff).map_or(0.0, |h| h.hit.avg_hit),
        MetricId::ProjectileCount => out.hits.projectile_count,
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
        MetricId::FireRes => out.survival.resists[0],
        MetricId::ColdRes => out.survival.resists[1],
        MetricId::LightningRes => out.survival.resists[2],
        MetricId::ChaosRes => out.survival.resists[3],
        MetricId::PhysMaxHit => out.survival.max_hits[0],
        MetricId::FireMaxHit => out.survival.max_hits[1],
        MetricId::ColdMaxHit => out.survival.max_hits[2],
        MetricId::LightningMaxHit => out.survival.max_hits[3],
        MetricId::ChaosMaxHit => out.survival.max_hits[4],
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
        MetricId::CritChance => main_hand().map_or(0.0, |h| h.hit.crit_chance),
        MetricId::CritMult => main_hand().map_or(2.0, |h| h.hit.crit_mult),
        MetricId::LifeRegen => out.survival.life_regen,
        MetricId::ManaRegen => out.survival.mana_regen,
        MetricId::EvadeChance => out.survival.evade_chance.ok_or("missing_enemy_accuracy")?,
        MetricId::BlockChance => out.survival.block_chance,
        MetricId::ChaosEsAbsorbed => out.survival.chaos_es_absorbed,
        MetricId::ChaosLifeTaken => out.survival.chaos_life_taken,
        MetricId::AllyInPresenceBonusDamage => out.actors.ally_in_presence_bonus_damage,
        MetricId::AllyOutOfPresenceBonusDamage => 0.0,
        MetricId::MinionDps => out.minion.dps,
        MetricId::MinionMaxLife => out.minion.max_life,
        MetricId::MinionAps => out.minion.aps,
        MetricId::MinionElemResist => out.minion.elem_resist,
        MetricId::Spirit => out.survival.spirit,
        MetricId::MovementSpeed => out.survival.movement_speed,
        MetricId::AreaOfEffect => out.hits.area_of_effect,
        MetricId::SkillDuration => out.hits.skill_duration,
        MetricId::ManaCostEfficiency => out.hits.mana_cost_efficiency,
        MetricId::EsRechargeDelay => out.survival.es_recharge_delay,
        MetricId::StunThreshold => out.survival.stun_threshold,
        MetricId::AilmentThreshold => out.survival.ailment_threshold,
        MetricId::MaxRage => out.survival.max_rage,
        MetricId::CritDamageReduction => out.survival.crit_damage_reduction,
        MetricId::LifeRecoup => out.survival.life_recoup,
        MetricId::ManaRecoup => out.survival.mana_recoup,
        MetricId::LifeLeechAmount => out.survival.life_leech_amount,
        MetricId::StunBuildup => out.hits.stun_buildup,
        MetricId::FreezeBuildup => out.hits.freeze_buildup,
        MetricId::ArmourBreakAmount => out.hits.armour_break_amount,
        MetricId::SlowPotency => out.hits.slow_potency,
        MetricId::MaxWard => out.survival.max_ward,
        MetricId::ThornsDamage => out.survival.thorns_damage,
        MetricId::ReservationEfficiency => out.survival.reservation_efficiency,
        MetricId::FlaskRecoveryMult => out.survival.flask_recovery_mult,
        MetricId::CharmUtilityMult => out.survival.charm_utility_mult,
    };
    Ok(val)
}
