//! Public evaluation session, typed metrics, `BuildPatch`, and `eval_batch`.
//! Internal `ModStore` and intermediate stages remain strictly private.

use std::borrow::Cow;
use std::cell::LazyCell;
use std::collections::BTreeMap;
use std::sync::{Arc, LazyLock};

use serde::{Deserialize, Serialize};

use crate::calc::{BuildSpec, StageOutputs, SupportSpec, evaluate_pipeline};
use crate::pack::GamePack;
use crate::resolve::{UnsupLog, has_unresolved_pack_refs, resolve_build_with_pack};
use crate::rules::{BindingRegistry, ConditionKey, CoverageGate, ScenarioVar};
use crate::rules_items::build_default_registry;
use crate::types::{SourceInstanceId, SourcePacket, StatOrigin, StatSlot};

/// Strongly-typed public metric identifiers (replaces 348-field `OutputTable`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MetricId {
    CombinedDps,
    HitDps,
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
    LifeRecoveryRateMult,
    ManaRecoveryRateMult,
    LifeBeforeHit,
    LifeOnReachingLowLife,
    ManaRegen,
    EvadeChance,
    BlockChance,
    ChaosEsAbsorbed,
    ChaosLifeTaken,
    AllyInPresenceBonusDamage,
    AllyOutOfPresenceBonusDamage,
    MinionDps,
    MinionAvgHit,
    MinionMaxLife,
    MinionAps,
    MinionElemResist,
    MinionChaosResist,
    MinionLifeRegen,
    MinionGloryGenMult,
    MinionRageRegen,
    // Character & skill utility metrics (executed in calc/)
    Spirit,
    MovementSpeed,
    AreaOfEffect,
    SkillDuration,
    SkillDurationSec,
    ManaCostEfficiency,
    EsRechargeDelay,
    EsRechargeRateMult,
    DodgeRollSpeedMult,
    HitDamageTakenMult,
    DotDamageTakenMult,
    ChaosDotDamageTakenMult,
    StunThreshold,
    AilmentThreshold,
    FreezeThreshold,
    MaxRage,
    CritDamageReduction,
    LifeRecoup,
    ManaRecoup,
    LifeLeechAmount,
    StunBuildup,
    FreezeBuildup,
    ArmourBreakAmount,
    SlowPotency,
    MaimChance,
    BlindChance,
    KnockbackChance,
    KnockbackDistanceMult,
    CurseDelayMult,
    MaxWard,
    ThornsDamage,
    ReservationEfficiency,
    FlaskRecoveryMult,
    FlaskManaRecoveryMult,
    FlaskLifeRecoveryRateMult,
    FlaskManaRecoveryRateMult,
    FlaskEsRecoveryMult,
    FlaskChargesPerMin,
    LifeFlaskChargesPerMin,
    ManaFlaskChargesPerMin,
    CharmChargesPerMin,
    DodgeRollDistanceBonus,
    LifeFlaskChargesGainedMult,
    LifeFlaskChargesUsedMult,
    ManaFlaskChargesGainedMult,
    ManaFlaskChargesUsedMult,
    CharmChargesGainedMult,
    CharmChargesUsedMult,
    PresenceAreaMult,
    RemnantPickupRangeMult,
    CharmDurationMult,
    FlaskDurationMult,
    FlaskInstantPct,
    FlaskChargeOnKillChance,
    CharmUtilityMult,
    CharmLifeRecovery,
    CharmManaRecovery,
    CharmSpiritDuration,
    CharmIgniteDps,
    GuardPool,
    LifeOnKill,
    ManaOnKill,
    LifeOnBlock,
    ManaOnBlock,
    EsOnBlock,
    LifeGainOnHit,
    WarcryRecoveryPct,
    BannerRecoveryPct,
    EsRegen,
    SelfAilmentDurationMult,
    SelfAilmentAvoidance,
    SelfImmunityCount,
    CurseEffectOnSelf,
    BlindEffect,
    RageOnHit,
    WarcryPowerMult,
    ExertedAttacks,
    GloryGenMult,
    MetaEnergyGenMult,
    ProjectileChains,
    MarkEffectMult,
    RemnantEffectMult,
    ManaRemnantGain,
    ArchonEffectMult,
    ParryDebuffMult,
    FissureChance,
    MaxFrenzyCharges,
    MaxPowerCharges,
    MaxEnduranceCharges,
    ChargeGenChance,
    EnemyUnluckyDamageChance,
    IntimidateChance,
    IntimidateEffectMult,
    ExtraComboChance,
    MaxFireInfusions,
    MaxColdInfusions,
    MaxLightningInfusions,
    InfusionDurationSec,
    InfusionRetentionChance,
    ExtraInfusionChance,
    MeleeRange,
    CooldownUses,
    BleedDuration,
    ShockDuration,
    FreezeDuration,
}

/// Incremental CoW patch applied inside `Session::eval_batch` or `Session::apply_patch`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum BuildPatch {
    SetSkillGroup {
        skill_level: (String, u16),
        skill_parent: Option<String>,
        trigger_group: Option<crate::TriggerGroup>,
        skill_quality: u16,
        #[serde(default)]
        skill_corrupted: bool,
        skill_set_index: u8,
        linked_supports: Vec<String>,
        linked_support_levels: Vec<(String, u16)>,
        active_minion: Option<(String, u16, u8)>,
        has_squire: bool,
    },
    LinkSupport {
        id: String,
        #[serde(default)]
        buffs: Vec<String>,
    },
    RemoveLinkedSupport {
        id: String,
    },
    RemoveBuff {
        id: String,
    },
    RemoveJewel {
        graph_id: u32,
    },
    /// Unlike UnequipBase, remove only one occurrence (e.g. the second ring).
    UnequipBaseAt {
        index: usize,
    },
    RemoveSquireWeapon {
        slot: crate::types::SlotKind,
    },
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
    /// Resolved input slots, only requested by the interactive inspection view.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub source_stats: BTreeMap<String, Vec<StatSlot>>,
    pub active_skill_stats: BTreeMap<String, (f64, StatOrigin)>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub skill_use: BTreeMap<String, f64>,
    pub trigger_rates: BTreeMap<String, f64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub flasks: Vec<crate::FlaskReport>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub buff_stats: BTreeMap<String, BTreeMap<String, f64>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub self_effects: BTreeMap<String, BTreeMap<String, f64>>,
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
    /// New diagnostics compared by source, stat, reason and value, including duplicates.
    pub added_unsupported_counts: Vec<usize>,
}

impl BatchEvalResult {
    pub fn metric(&self, patch_idx: usize, metric_pos: usize) -> f64 {
        self.values[patch_idx * self.metric_ids.len() + metric_pos]
    }
}

/// Stateful build session exposing only the stable public primitives.
#[derive(Debug, Clone)]
pub struct Session {
    registry: &'static BindingRegistry,
    build: BuildSpec,
    pack: Option<Arc<GamePack>>,
}

impl Session {
    fn init(build: BuildSpec, pack: Option<Arc<GamePack>>) -> Result<Self, String> {
        static RULES: LazyLock<Result<BindingRegistry, String>> =
            LazyLock::new(build_default_registry);
        if build
            .base_pool_level
            .is_some_and(|v| !(1..=100).contains(&v))
        {
            return Err("invalid base_pool_level".into());
        }
        Ok(Self {
            registry: RULES.as_ref().map_err(Clone::clone)?,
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

    fn eval_build(&self, build: &mut Cow<'_, BuildSpec>) -> StageOutputs {
        let (mut extra, b, sc) = (Vec::new(), build.as_ref(), &build.scenario);
        for (opt, stat) in [
            (b.skill_base_multiplier, "skill_base_multiplier"),
            (
                b.skill_attack_speed_multiplier,
                "skill_attack_speed_multiplier",
            ),
            (b.skill_added_attack_time_ms, "skill_added_attack_time_ms"),
            (sc.enemy_armour, "enemy_armour"),
            (sc.enemy_distance, "enemy_distance"),
            (sc.enemy_evasion, "enemy_evasion"),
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
        let mut buffs = Vec::new();
        if let Some(pack) = &self.pack {
            extra.extend(resolve_build_with_pack(
                build.to_mut(),
                pack,
                self.registry,
                &mut buffs,
            ));
        }
        if let Err(reason) = build.scenario.remaining_armour() {
            extra.log0("scenario", "enemy_armour_removed", reason);
        }
        let mut out = evaluate_pipeline(build, self.registry, self.pack.as_deref(), buffs);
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
        self.eval_patched(&[], metrics)
    }

    pub fn eval_with_sources(&self, metrics: &[MetricId]) -> EvalReport {
        self.eval_report(&[], metrics, true)
    }

    pub fn eval_patched(&self, patches: &[BuildPatch], metrics: &[MetricId]) -> EvalReport {
        self.eval_report(patches, metrics, false)
    }

    fn eval_report(
        &self,
        patches: &[BuildPatch],
        metrics: &[MetricId],
        include_sources: bool,
    ) -> EvalReport {
        let mut build = Cow::Borrowed(&self.build);
        for patch in patches {
            apply_patch_to_build(build.to_mut(), patch);
        }
        let mut out = self.eval_build(&mut build);
        let mut source_stats = BTreeMap::new();
        if include_sources {
            for p in build
                .packets
                .iter()
                .chain(build.supports.iter().map(|s| &s.packet))
            {
                source_stats.insert(p.instance_id.0.clone(), p.slots.clone());
            }
        }
        let mut map = BTreeMap::new();
        for &m in metrics {
            let val = project_metric(&out, m, &build)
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
            self_effects: out.self_effects(),
            source_stats,
            complete: out.resolved.coverage_gate.is_complete(),
            metrics: map,
            coverage_gate: out.resolved.coverage_gate,
            active_skill_stats: out.resolved.active_skill_stats,
            skill_use: out.skill_use,
            trigger_rates: out.rates.trigger_rates,
            flasks: out.flasks,
            buff_stats: out.buff_stats,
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
        let baseline = LazyCell::new(|| self.eval(metrics).coverage_gate);
        let mut added_unsupported_counts = Vec::with_capacity(n);
        for patch_set in patches {
            let report = self.eval_patched(patch_set, metrics);
            values.extend(metrics.iter().map(|m| report.metrics[m]));
            complete.push(report.complete);
            unsupported_counts.push(report.coverage_gate.issue_count());
            added_unsupported_counts.push(if report.complete {
                0
            } else {
                report.coverage_gate.added_since(&baseline)
            });
        }
        Ok(BatchEvalResult {
            metric_ids: metrics.to_vec(),
            values,
            complete,
            unsupported_counts,
            added_unsupported_counts,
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
        P::SetSkillGroup {
            skill_level,
            skill_parent,
            trigger_group,
            skill_quality,
            skill_corrupted,
            skill_set_index,
            linked_supports,
            linked_support_levels,
            active_minion,
            has_squire,
        } => {
            build.skill_level = Some(skill_level.clone());
            build.skill_parent.clone_from(skill_parent);
            build.trigger_group.clone_from(trigger_group);
            build.skill_quality = *skill_quality;
            build.skill_corrupted = *skill_corrupted;
            build.skill_set_index = *skill_set_index;
            build.linked_supports.clone_from(linked_supports);
            build
                .linked_support_levels
                .clone_from(linked_support_levels);
            build.active_minion.clone_from(active_minion);
            build.has_squire = *has_squire;
        }
        P::LinkSupport { id, buffs } => {
            let mut added = false;
            if buffs.is_empty() && !build.linked_supports.contains(id) {
                build.linked_supports.push(id.clone());
                added = true;
            }
            for buff in buffs {
                let link = (buff.clone(), id.clone());
                if !build.active_buff_supports.contains(&link) {
                    build.active_buff_supports.push(link);
                    added = true;
                }
            }
            if added && !build.socketed_supports.is_empty() {
                build.socketed_supports.push(id.clone());
            }
        }
        P::RemoveLinkedSupport { id } => {
            if build.linked_supports.contains(id)
                && let Some(i) = build.socketed_supports.iter().position(|v| v == id)
            {
                build.socketed_supports.remove(i);
            }
            build.linked_supports.retain(|s| s != id);
            build.linked_support_levels.retain(|(s, _)| s != id);
        }
        P::RemoveBuff { id } => build.remove_buff(id),
        P::RemoveJewel { graph_id } => {
            build.socketed_jewels.retain(|(g, _)| g != graph_id);
            build.socketed_jewel_anoints.retain(|(g, _)| g != graph_id);
            build.radius_jewel_grants.retain(|(g, ..)| g != graph_id);
        }
        P::RemoveSquireWeapon { slot } => build.squire_weapons.retain(|w| w.slot != *slot),
        P::UnequipBaseAt { index } => {
            if *index < build.equipped_bases.len() {
                let base = build.equipped_bases.remove(*index);
                if !build.equipped_bases.contains(&base) {
                    build.flask_quality.remove(&base.1);
                    build
                        .item_armour_overrides
                        .retain(|r| r.0 != base.0 || r.1 != base.1);
                }
                match base.0 {
                    crate::types::SlotKind::WeaponMain => build.weapon_quality[0] = 0.0,
                    crate::types::SlotKind::WeaponOff => build.weapon_quality[1] = 0.0,
                    _ => {}
                }
            }
        }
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
            if let Some(i) = ScenarioVar::CHARGES.iter().position(|v| v == var) {
                build.use_max_charges[i] = false;
            }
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
                [idx] => {
                    let old = &mut build.equipped_bases[*idx].1;
                    if old != base_id {
                        build.flask_quality.remove(old);
                        build
                            .item_armour_overrides
                            .retain(|r| r.0 != *slot || r.1 != *old);
                        old.clone_from(base_id);
                    }
                }
                _ => build.import_unsupported.log0(
                    format!("equip_base:{slot:?}:{base_id}"),
                    base_id,
                    "ambiguous_equip_base_slot",
                ),
            }
        }
        P::UnequipBase { slot } => {
            build.item_armour_overrides.retain(|r| r.0 != *slot);
            build.equipped_bases.retain(|(s, id)| {
                if s == slot {
                    build.flask_quality.remove(id);
                }
                s != slot
            });
        }
    }
}

fn project_metric(
    out: &StageOutputs,
    metric: MetricId,
    build: &BuildSpec,
) -> Result<f64, &'static str> {
    use crate::rules::{ModKey as K, TagMask as T, TargetSel};
    use crate::types::SlotKind as S;
    let player = out.actors.mods.view(TargetSel::Player, &out.snapshot);
    let mult = |key, tags| 100.0 * player.mult(key, tags);
    let skill = out.hits.skill_ctx;
    let amount = |key, tags| player.eval(key, tags, 0.).max(0.);
    let pct = |key, tags| player.eval(key, tags, 0.).clamp(0., 100.);
    let max_charges = |kind| player.eval(K::MaxCharges, kind, 3.).max(0.);
    let max_infusions = |element| player.eval(K::MaxInfusions, element, 3.).max(0.);
    let charm = || {
        if player.flag(crate::FlagId::CannotUseCharms, T::NONE) {
            0.
        } else {
            player.mult(K::CharmUtility, T::CHARM)
        }
    };
    let charms = || {
        out.flasks
            .iter()
            .filter(|f| build.equipped_bases[f.base_index].0 == S::Charm)
    };
    let on_hit = |value| if build.can_hit() { value } else { 0. };
    let chance = |effect| on_hit(player.chance_on_hit(skill, effect));
    let gain = |resource| on_hit(amount(K::GainOnHit, skill | resource));
    let life_flask = T::FLASK | T::LIFE;
    let mana_flask = T::FLASK | T::MANA;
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
        MetricId::HitDps => out.hit_dps,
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
        MetricId::CritChance => out.hits.mean(|h| h.crit_chance, 0.),
        MetricId::CritMult => out.hits.mean(|h| h.crit_mult, 2.),
        MetricId::LifeRegen => out.survival.net_life_per_second.max(0.),
        MetricId::LifeRecoveryRateMult => mult(K::RecoveryRate, T::LIFE),
        MetricId::ManaRecoveryRateMult => mult(K::RecoveryRate, T::MANA),
        MetricId::LifeBeforeHit => out.survival.life_before_hit,
        MetricId::LifeOnReachingLowLife => {
            if out
                .snapshot
                .within(ScenarioVar::SecondsSinceLowLifeRecovery, 30.)
            {
                0.
            } else {
                out.snapshot.max_life * pct(K::LowLifeRecovery, T::NONE) / 100.
            }
        }
        MetricId::ManaRegen => out.survival.mana_regen,
        MetricId::EvadeChance => out.survival.evade_chance.ok_or("missing_enemy_accuracy")?,
        MetricId::BlockChance => out.survival.block_chance,
        MetricId::ChaosEsAbsorbed => out.survival.chaos_es_absorbed,
        MetricId::ChaosLifeTaken => out.survival.chaos_life_taken,
        MetricId::AllyInPresenceBonusDamage => out.actors.ally_in_presence_bonus_damage,
        MetricId::AllyOutOfPresenceBonusDamage => 0.0,
        MetricId::MinionDps => out.minion.avg_hit * out.minion.aps,
        MetricId::MinionAvgHit => out.minion.avg_hit,
        MetricId::MinionMaxLife => out.minion.max_life,
        MetricId::MinionAps => out.minion.aps,
        MetricId::MinionElemResist => out.minion.elem_resist,
        MetricId::MinionChaosResist => out.minion.chaos_resist,
        MetricId::MinionLifeRegen => out.minion.life_regen,
        MetricId::MinionGloryGenMult => out.minion.glory_gen_mult,
        MetricId::MinionRageRegen => out.minion.rage_regen,
        MetricId::Spirit => out.survival.spirit,
        MetricId::MovementSpeed => out.survival.movement_speed,
        MetricId::AreaOfEffect => mult(K::AreaOfEffect, skill),
        MetricId::SkillDuration => 100. * player.duration_mult(skill),
        MetricId::SkillDurationSec if player.flag(crate::FlagId::SunderDuration, skill) => {
            player.eval(K::ArmourBreakDuration, skill, 15.).max(0.)
        }
        MetricId::SkillDurationSec => {
            player.base(K::SkillDuration, skill).max(0.) * player.duration_mult(skill)
        }
        MetricId::ManaCostEfficiency => mult(K::CostEfficiency, skill | T::MANA),
        MetricId::EsRechargeDelay => out.survival.es_recharge_delay,
        MetricId::EsRechargeRateMult => {
            let extra = if player.flag(crate::FlagId::ManaRegenToEsRecharge, T::NONE) {
                player.inc(K::ManaRegen, T::NONE)
            } else {
                0.
            };
            100. * player.mult_with_inc(K::EsRechargeRate, T::NONE, extra)
        }
        MetricId::DodgeRollSpeedMult => mult(K::DodgeRollSpeed, T::NONE),
        MetricId::HitDamageTakenMult => 100. * player.incoming_mult(T::NONE),
        MetricId::DotDamageTakenMult => 100. * player.incoming_mult(T::DOT),
        MetricId::ChaosDotDamageTakenMult => 100. * player.incoming_mult(T::DOT | T::CHAOS),
        MetricId::StunThreshold => out.survival.stun_threshold,
        MetricId::AilmentThreshold => out.survival.ailment_threshold,
        MetricId::FreezeThreshold => out.survival.freeze_threshold,
        MetricId::MaxRage => out.snapshot.max_rage,
        MetricId::CritDamageReduction => {
            if player.flag(crate::FlagId::NoExtraCritDamageTaken, T::NONE) {
                100.
            } else {
                pct(K::CritDamageReduction, T::NONE)
            }
        }
        MetricId::LifeRecoup => amount(K::LifeRecoup, T::PHYS),
        MetricId::ManaRecoup => amount(K::ManaRecoup, T::NONE),
        MetricId::LifeLeechAmount => mult(K::LeechAmount, T::LIFE),
        MetricId::StunBuildup => player.buildup(skill, T::STUN),
        MetricId::FreezeBuildup => out.hits.freeze_buildup,
        MetricId::ArmourBreakAmount if player.flag(crate::FlagId::CannotBreakArmour, skill) => 0.,
        MetricId::ArmourBreakAmount => {
            mult(K::ArmourBreakAmount, skill) * (1. + out.snapshot.mark.armour_break / 100.)
        }
        MetricId::SlowPotency => player.eval(K::SlowPotency, skill, 100.),
        MetricId::MaimChance => chance(T::MAIM),
        MetricId::BlindChance => chance(T::BLIND),
        MetricId::KnockbackChance => chance(T::KNOCKBACK),
        MetricId::KnockbackDistanceMult => mult(K::KnockbackDistance, skill),
        MetricId::CurseDelayMult => mult(K::CurseDelay, skill | T::CURSE),
        MetricId::MaxWard => out.survival.max_ward,
        MetricId::ThornsDamage => amount(K::Thorns, T::THORNS),
        MetricId::ReservationEfficiency => mult(K::ReservationEfficiency, T::NONE),
        MetricId::FlaskRecoveryMult => player.flask_recovery(life_flask) * 100.,
        MetricId::FlaskManaRecoveryMult => player.flask_recovery(mana_flask) * 100.,
        MetricId::FlaskLifeRecoveryRateMult => mult(K::FlaskRecoveryRate, life_flask),
        MetricId::FlaskManaRecoveryRateMult => mult(K::FlaskRecoveryRate, mana_flask),
        MetricId::FlaskEsRecoveryMult => {
            if player.flag(crate::FlagId::LifeFlaskRecoversEs, T::NONE) {
                player.flask_recovery(life_flask) * 100.
            } else {
                0.
            }
        }
        MetricId::FlaskChargesPerMin => amount(K::ChargesPerMinute, T::FLASK),
        MetricId::LifeFlaskChargesPerMin => amount(K::ChargesPerMinute, life_flask),
        MetricId::ManaFlaskChargesPerMin => amount(K::ChargesPerMinute, mana_flask),
        MetricId::CharmChargesPerMin => amount(K::ChargesPerMinute, T::CHARM),
        MetricId::DodgeRollDistanceBonus => player.base(K::DodgeRollDistance, T::NONE),
        MetricId::LifeFlaskChargesGainedMult => mult(K::ChargesPerMinute, life_flask),
        MetricId::LifeFlaskChargesUsedMult => mult(K::ChargesUsed, life_flask),
        MetricId::ManaFlaskChargesGainedMult => mult(K::ChargesPerMinute, mana_flask),
        MetricId::ManaFlaskChargesUsedMult => mult(K::ChargesUsed, mana_flask),
        MetricId::CharmChargesGainedMult => mult(K::ChargesPerMinute, T::CHARM),
        MetricId::CharmChargesUsedMult => mult(K::ChargesUsed, T::CHARM),
        MetricId::PresenceAreaMult => 100. * player.presence_area(),
        MetricId::RemnantPickupRangeMult => mult(K::RemnantPickupRange, T::NONE),
        MetricId::CharmDurationMult => mult(K::ItemDuration, T::CHARM),
        MetricId::FlaskDurationMult => mult(K::ItemDuration, T::FLASK),
        MetricId::FlaskInstantPct => pct(K::FlaskInstantPct, T::FLASK),
        MetricId::FlaskChargeOnKillChance => pct(K::FlaskChargeOnKillChance, T::FLASK),
        MetricId::CharmUtilityMult => 100. * charm(),
        MetricId::CharmLifeRecovery => charms().map(|f| f.life).sum(),
        MetricId::CharmManaRecovery => charms().map(|f| f.mana).sum(),
        MetricId::CharmSpiritDuration => {
            amount(K::CharmSpiritDuration, T::CHARM)
                * charm()
                * player.mult(K::ItemDuration, T::CHARM)
        }
        MetricId::CharmIgniteDps => out.ailments.charm_ignite_dps,
        MetricId::GuardPool => out.survival.guard_pool,
        MetricId::LifeOnKill => (player.eval(K::LifeOnKillFlat, T::LIFE, 0.)
            + out.snapshot.max_life * player.eval(K::LifeOnKillPct, T::LIFE, 0.) / 100.)
            .max(0.),
        MetricId::ManaOnKill => (player.eval(K::ManaOnKillFlat, T::MANA, 0.)
            + out.snapshot.max_mana * player.eval(K::ManaOnKillPct, T::MANA, 0.) / 100.)
            .max(0.),
        MetricId::LifeOnBlock => amount(K::BlockRecovery, T::LIFE),
        MetricId::ManaOnBlock => amount(K::BlockRecovery, T::MANA),
        MetricId::EsOnBlock => amount(K::BlockRecovery, T::ES),
        MetricId::LifeGainOnHit => gain(T::LIFE),
        MetricId::WarcryRecoveryPct => amount(K::WarcryRecoveryPct, T::WARCRY),
        MetricId::BannerRecoveryPct => (player.eval(K::BannerRecoveryPct, T::BANNER | T::LIFE, 0.)
            + player.eval(K::BannerRecoveryPct, T::BANNER | T::MANA, 0.))
        .max(0.),
        MetricId::EsRegen => out.survival.es_regen,
        MetricId::SelfAilmentDurationMult => mult(K::SelfAilmentDuration, T::AILMENT),
        MetricId::SelfAilmentAvoidance => pct(K::SelfAilmentAvoidance, T::AILMENT | T::ELEM),
        MetricId::SelfImmunityCount => player
            .base(
                K::SelfImmunity,
                T::AILMENT
                    | T::CHILL
                    | T::FREEZE
                    | T::IGNITE
                    | T::SHOCK
                    | T::ELECTROCUTE
                    | T::BLEED
                    | T::POISON,
            )
            .max(0.),
        MetricId::CurseEffectOnSelf => out.survival.curse_effect_on_self,
        MetricId::BlindEffect => mult(K::BlindEffect, T::BLIND).max(0.),
        MetricId::RageOnHit => gain(T::RAGE),
        MetricId::WarcryPowerMult => mult(K::WarcryPower, skill | T::WARCRY),
        MetricId::ExertedAttacks => amount(K::ExertedAttacks, skill | T::WARCRY),
        MetricId::GloryGenMult => mult(K::GloryGen, T::BANNER | T::GLORY),
        MetricId::MetaEnergyGenMult => mult(K::MetaEnergyGen, T::TRIGGERED),
        MetricId::ProjectileChains => out.snapshot.impact.chains,
        MetricId::MarkEffectMult => mult(K::MarkEffect, T::MARK),
        MetricId::RemnantEffectMult => out.survival.remnant_effect_mult,
        MetricId::ManaRemnantGain => out.survival.mana_remnant_gain,
        MetricId::ArchonEffectMult => mult(K::BuffEffect, T::ARCHON),
        MetricId::ParryDebuffMult => mult(K::ParryEffect, T::NONE),
        MetricId::FissureChance => amount(K::FissureChance, skill),
        MetricId::MaxFrenzyCharges => max_charges(T::FRENZY),
        MetricId::MaxPowerCharges => max_charges(T::POWER),
        MetricId::MaxEnduranceCharges => max_charges(T::ENDURANCE),
        MetricId::ChargeGenChance => player
            .base(K::Charge(crate::rules::Charge::Extra), T::NONE)
            .clamp(0., 100.),
        MetricId::EnemyUnluckyDamageChance => pct(K::EnemyUnluckyDamageChance, T::CHARM),
        MetricId::IntimidateChance => pct(K::IntimidateChance, skill),
        MetricId::IntimidateEffectMult => mult(K::IntimidateEffect, T::NONE),
        MetricId::ExtraComboChance => pct(K::ExtraComboChance, skill),
        MetricId::MaxFireInfusions => max_infusions(T::FIRE),
        MetricId::MaxColdInfusions => max_infusions(T::COLD),
        MetricId::MaxLightningInfusions => max_infusions(T::LIGHTNING),
        MetricId::InfusionDurationSec => 20. * player.mult(K::InfusionDuration, T::NONE),
        MetricId::InfusionRetentionChance => pct(K::InfusionRetention, skill),
        MetricId::ExtraInfusionChance => pct(K::ExtraInfusionChance, skill),
        MetricId::MeleeRange => out.melee_range,
        MetricId::CooldownUses => out.rates.cooldown.uses.max(1.),
        MetricId::BleedDuration => out.ailments.bleed_duration,
        MetricId::ShockDuration => out.ailments.shock_duration,
        MetricId::FreezeDuration => out.ailments.freeze_duration,
    };
    Ok(val)
}
