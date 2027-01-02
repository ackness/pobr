//! Public evaluation session, typed metrics, `BuildPatch`, and `eval_batch`.
//! Internal `ModStore` and intermediate stages remain strictly private.

mod links;
use links::SkillLinks;

use std::borrow::Cow;
use std::cell::LazyCell;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, LazyLock};

use serde::{Deserialize, Serialize};

use crate::calc::{BuildSpec, StageOutputs, SupportSpec, evaluate_pipeline};
use crate::pack::GamePack;
use crate::resolve::{SourceTrace, UnsupLog, has_unresolved_pack_refs, resolve_build_with_pack};
use crate::rules::{BindingRegistry, ConditionKey, CoverageGate, ScenarioVar};
use crate::rules_items::build_default_registry;
use crate::types::{SourceInstanceId, SourcePacket, StatOrigin, StatSlot};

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
        #[serde(default)]
        skill_detached_from_meta: bool,
        skill_set_index: u8,
        linked_supports: Vec<String>,
        linked_support_levels: Vec<(String, u16)>,
        #[serde(default)]
        linked_group_actives: Vec<String>,
        #[serde(default)]
        linked_group_active_gems: Vec<(String, u8, bool)>,
        /// True when editing the active group's gems in place; false (default) when selecting
        /// another already-socketed skill group (e.g. Full DPS batch switching).
        #[serde(default)]
        edit_active_group: bool,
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

const UI_DERIVED_CONDS: &[ConditionKey] = &[
    ConditionKey::OnFullLife,
    ConditionKey::OnLowLife,
    ConditionKey::OnLowMana,
    ConditionKey::HighMana,
    ConditionKey::OnLowEs,
    ConditionKey::OnConsecratedGround,
    ConditionKey::Onslaught,
    ConditionKey::DuringFlask,
    ConditionKey::WhileLeeching,
    ConditionKey::WhileMoving,
    ConditionKey::Shapeshifted,
    ConditionKey::Bonded,
    ConditionKey::OnLeyline,
    ConditionKey::Channelling,
    ConditionKey::MajorityRedSupports,
    ConditionKey::MajorityGreenSupports,
    ConditionKey::MajorityBlueSupports,
    ConditionKey::WhileSurrounded,
    ConditionKey::WhilePoisoned,
    ConditionKey::EmpoweredAttack,
    ConditionKey::Boosted,
    ConditionKey::BannerPlanted,
    ConditionKey::ArcaneSurge,
    ConditionKey::HasRage,
    ConditionKey::HaveMomentum,
    ConditionKey::ConsumedCorpseRecently,
    ConditionKey::HasAllyInPresence,
    ConditionKey::HitEnemyRecently,
    ConditionKey::CritRecently,
    ConditionKey::KilledRecently,
    ConditionKey::MeleeHitRecently,
    ConditionKey::BeenHitRecently,
    ConditionKey::StunnedRecently,
    ConditionKey::StunnedEnemyRecently,
    ConditionKey::ShockedEnemyRecently,
    ConditionKey::EnemyRareOrUnique,
    ConditionKey::EnemyCursed,
    ConditionKey::EnemyMarked,
    ConditionKey::EnemyBleeding,
    ConditionKey::EnemyIntimidated,
    ConditionKey::EnemyBlinded,
    ConditionKey::EnemyHindered,
    ConditionKey::EnemyArmourBroken,
    ConditionKey::EnemyLowLife,
    ConditionKey::EnemyImmobilised,
    ConditionKey::EnemyDebilitated,
    ConditionKey::EnemyHaunted,
    ConditionKey::EnemyStunned,
    ConditionKey::EnemyElectrocuted,
    ConditionKey::SprintedRecently,
    ConditionKey::EnemyOnIgnitedGround,
    ConditionKey::EnemyCoveredInAsh,
    ConditionKey::BladePillarInPresence,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScenarioSource {
    Explicit,
    Derived,
    Assumed,
    Missing,
}

/// Single evaluation output always carrying honest `coverage_gate`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EvalReport {
    pub complete: bool,
    pub metrics: BTreeMap<MetricId, f64>,
    /// A numeric placeholder in these cells is not a measurement.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub unavailable_metrics: BTreeMap<MetricId, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trigger_status: Option<crate::TriggerStatus>,
    /// Execution context of a hosted action. Check coverage for rejected links.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skill_executor: Option<crate::SkillExecutor>,
    /// The socket owner when the selected action reserves through another skill.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reservation_owner: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub scenario_sources: BTreeMap<ScenarioVar, ScenarioSource>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub condition_sources: BTreeMap<ConditionKey, ScenarioSource>,
    pub coverage_gate: CoverageGate,
    /// Core-normalized linked supports for the active skill group (always serialized so `[]`
    /// remains distinct from older responses omitting this field).
    #[serde(default)]
    pub linked_supports: Vec<String>,
    /// Core-normalized active skill `(effect_id, level)` after multi-active grant host resolution.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skill_level: Option<(String, u16)>,
    /// Underlying active effect ID when the socketed gem is a crossbow ammo or banner reservation wrapper.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_skill_effect: Option<String>,
    /// Resolved input slots, only requested by the interactive inspection view.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub source_stats: BTreeMap<String, Vec<StatSlot>>,
    /// Resolution paths for original inputs, independent of surviving packets.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub source_routes: BTreeMap<String, Vec<crate::SourceRoute>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hit_breakdown: Vec<crate::HitBreakdown>,
    /// Conditional direct attacks, only in detailed evaluations.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub barrage_comparison: Option<crate::BarrageComparison>,
    /// Absent when a legacy build has no active group projection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spirit_budget: Option<crate::SpiritBudget>,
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
    /// Serializable scenario conditions derived automatically from items, skills, passives, or vars.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub derived_conditions: Vec<ConditionKey>,
    /// User-toggleable scenario conditions referenced by the build's active items, skills, or passives.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub relevant_conditions: Vec<ConditionKey>,
    /// Numeric scenario variables referenced by the build's active items, skills, or passives.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub relevant_vars: Vec<ScenarioVar>,
}

/// Compact batch evaluation output for planners, `what-if`, `verify`, and `ablate`.
/// Propagates per-patch `complete` status so incomplete candidates are never ranked as complete.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BatchEvalResult {
    pub metric_ids: Vec<MetricId>,
    /// Row-major matrix: `patch_idx * metric_ids.len() + metric_idx`.
    pub values: Vec<f64>,
    /// Sparse indices into the row-major values array.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unavailable_indices: Vec<usize>,
    pub complete: Vec<bool>,
    pub unsupported_counts: Vec<usize>,
    /// Intentionally excluded / deferred entry counts per patch (e.g. random rolls, complex
    /// combat history, alternate-tree jewels).
    #[serde(default)]
    pub excluded_counts: Vec<usize>,
    #[serde(default)]
    pub inactive_counts: Vec<usize>,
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
    mod_affinity_index: Arc<std::sync::OnceLock<crate::resolve::affinity::ModAffinityIndex>>,
    links: SkillLinks,
}

impl Session {
    fn init(mut build: BuildSpec, pack: Option<Arc<GamePack>>) -> Result<Self, String> {
        static RULES: LazyLock<Result<BindingRegistry, String>> =
            LazyLock::new(build_default_registry);
        if build
            .base_pool_level
            .is_some_and(|v| !(1..=100).contains(&v))
        {
            return Err("invalid base_pool_level".into());
        }
        if build.reservation_sets.is_some_and(|s| !s.valid()) {
            return Err("invalid reservation weapon sets".into());
        }
        if let Some(groups) = &build.reservation_groups
            && (groups.len() > 512 || groups.iter().any(|g| g.gems.len() > 64))
        {
            return Err("too many reservation groups or gems".into());
        }
        let links = SkillLinks::new(&mut build, pack.as_deref());
        Ok(Self {
            registry: RULES.as_ref().map_err(Clone::clone)?,
            build,
            pack,
            mod_affinity_index: Arc::new(std::sync::OnceLock::new()),
            links,
        })
    }
    pub fn open(build: BuildSpec) -> Result<Self, String> {
        Self::init(build, None)
    }
    pub fn open_with_pack(build: BuildSpec, pack: Arc<GamePack>) -> Result<Self, String> {
        Self::init(build, Some(pack))
    }

    fn eval_build(&self, build: &mut Cow<'_, BuildSpec>, trace: &mut SourceTrace) -> StageOutputs {
        let (mut extra, b, sc) = (Vec::new(), build.as_ref(), &build.scenario);
        for (opt, stat) in [
            (b.skill_base_multiplier, "skill_base_multiplier"),
            (
                b.skill_attack_speed_multiplier,
                "skill_attack_speed_multiplier",
            ),
            (b.skill_added_attack_time_ms, "skill_added_attack_time_ms"),
            (b.skill_minimum_use_time_ms, "skill_minimum_use_time_ms"),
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
        extra.extend(b.import_unsupported.iter().cloned());
        if self.pack.is_none() {
            use crate::resolve::equipment;
            if has_unresolved_pack_refs(b) {
                extra.log0("build", "game_pack", "missing_game_pack");
                build
                    .to_mut()
                    .packets
                    .retain(|p| equipment::required_grant(p).is_none());
            }
            if build
                .packets
                .iter()
                .any(|p| p.provenance.counts_corrupted_item)
            {
                equipment::count_corruption(build.to_mut());
            }
            if build
                .packets
                .iter()
                .any(|p| p.slots.is_empty() && p.provenance.augments.is_some())
            {
                build
                    .to_mut()
                    .packets
                    .retain(|p| !(p.slots.is_empty() && p.provenance.augments.is_some()));
            }
        }
        let skills = self.pack.as_deref().map_or_default(|pack| {
            resolve_build_with_pack(
                build.to_mut(),
                pack,
                &self.mod_affinity_index,
                self.registry,
                &mut extra,
                trace,
            )
        });
        if let Err(reason) = build.scenario.remaining_armour() {
            extra.log0("scenario", "enemy_armour_removed", reason);
        }
        let mut out = evaluate_pipeline(
            build,
            self.registry,
            self.pack.as_deref(),
            skills,
            trace.0.is_some(),
        );
        out.resolved.coverage_gate.unsupported.append(&mut extra);
        out.resolved.coverage_gate.partition_excluded();
        out
    }

    pub fn build(&self) -> &BuildSpec {
        &self.build
    }
    pub fn pack(&self) -> Option<&Arc<GamePack>> {
        self.pack.as_ref()
    }
    pub fn apply_patch(&mut self, patch: &BuildPatch) {
        apply_patch_with_pack(
            &mut self.build,
            &mut self.links,
            patch,
            self.pack.as_deref(),
        );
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

    fn eval_core(
        &self,
        build: &mut Cow<'_, BuildSpec>,
        metrics: &[MetricId],
        trace: &mut SourceTrace,
    ) -> (
        StageOutputs,
        BTreeMap<MetricId, f64>,
        BTreeMap<MetricId, String>,
    ) {
        let mut out = self.eval_build(build, trace);
        let mut map = BTreeMap::new();
        let mut unavailable = BTreeMap::new();
        for &m in metrics {
            if let Some(reason) = unavailable_reason(&out, m, build) {
                unavailable.insert(m, reason.into());
            }
            let val = project_metric(&out, m, build)
                .and_then(|v| v.is_finite().then_some(v).ok_or("non_finite_metric"))
                .unwrap_or_else(|r| {
                    unavailable.insert(m, r.into());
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
        (out, map, unavailable)
    }

    fn apply_patches(&self, patches: &[BuildPatch]) -> Cow<'_, BuildSpec> {
        if patches.is_empty() {
            return Cow::Borrowed(&self.build);
        }
        let mut build = Cow::Borrowed(&self.build);
        let mut links = self.links.clone();
        let pack = self.pack.as_deref();
        for patch in patches {
            apply_patch_with_pack(build.to_mut(), &mut links, patch, pack);
        }
        build
    }

    fn eval_report(
        &self,
        patches: &[BuildPatch],
        metrics: &[MetricId],
        include_sources: bool,
    ) -> EvalReport {
        let mut build = self.apply_patches(patches);
        let mut explicit = build.scenario.conditions.clone();
        let mut explicit_vars: BTreeSet<_> = build.scenario.vars.keys().copied().collect();
        // Older imports stored 3 as a placeholder for a selected maximum.
        for (var, selected) in ScenarioVar::CHARGES.into_iter().zip(build.use_max_charges) {
            if selected {
                explicit_vars.remove(&var);
            }
        }
        // Capture normalized active-group supports before `eval_core` drains `projects_buff` links.
        let linked_supports = build.linked_supports.clone();
        let mut trace = SourceTrace(include_sources.then(BTreeMap::new));
        let (out, map, unavailable_metrics) = self.eval_core(&mut build, metrics, &mut trace);
        // A numeric observation supersedes saved threshold toggles, including stale ones.
        let observed_mana = out.snapshot.vars.contains_key(&ScenarioVar::CurrentMana);
        if observed_mana {
            explicit.remove(&ConditionKey::HighMana);
            explicit.remove(&ConditionKey::OnLowMana);
        }
        let skill_level = build.skill_level.clone();
        let active_skill_effect = skill_level.as_ref().and_then(|(eid, _)| {
            let pack = self.pack.as_deref()?;
            let set = pack.primary_skill_set(eid).filter(|s| !s.is_support)?;
            if build.skill_parent.is_some() {
                return None;
            }
            if let Some(shot) = crate::resolve::crossbow_ammo_attack(pack, set) {
                return Some(shot.effect_id.clone());
            }
            pack.buff_set(eid)
                .filter(|(_, ss)| {
                    ss.effect_id != *eid && crate::resolve::has_ci(&ss.skill_types, "Banner")
                })
                .map(|(_, ss)| ss.effect_id.clone())
        });
        let derived_conditions = UI_DERIVED_CONDS
            .iter()
            .copied()
            .filter(|&c| !explicit.contains(&c) && out.snapshot.has_cond(c))
            .collect();
        let (relevant_conditions, relevant_vars, missing) =
            out.relevant_inputs(&build, self.pack.as_deref());
        let trigger_status = out.rates.trigger_status;
        let scenario_sources = relevant_vars
            .iter()
            .map(|&v| {
                let derived_rate = v == ScenarioVar::TriggerRate
                    && matches!(
                        trigger_status,
                        Some(crate::TriggerStatus::Energy | crate::TriggerStatus::Scheduled)
                    );
                let newer_event = matches!(
                    v,
                    ScenarioVar::SecondsSinceMarkActivation
                        | ScenarioVar::SecondsSinceRemnantPickup
                ) && out
                    .snapshot
                    .vars
                    .get(&v)
                    .zip(build.scenario.vars.get(&v))
                    .is_some_and(|(resolved, saved)| resolved < saved);
                let source = if missing.contains(&v) {
                    ScenarioSource::Missing
                } else if explicit_vars.contains(&v) && !newer_event && !derived_rate {
                    ScenarioSource::Explicit
                } else if derived_rate || out.snapshot.vars.contains_key(&v) {
                    ScenarioSource::Derived
                } else {
                    ScenarioSource::Assumed
                };
                (v, source)
            })
            .collect();
        let condition_sources = relevant_conditions
            .iter()
            .map(|&c| {
                let source = if explicit.contains(&c) {
                    ScenarioSource::Explicit
                } else if out.snapshot.has_cond(c)
                    || observed_mana
                        && matches!(c, ConditionKey::HighMana | ConditionKey::OnLowMana)
                {
                    ScenarioSource::Derived
                } else {
                    ScenarioSource::Assumed
                };
                (c, source)
            })
            .collect();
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
        EvalReport {
            self_effects: out.self_effects(),
            derived_conditions,
            relevant_conditions,
            relevant_vars,
            source_stats,
            source_routes: trace.0.unwrap_or_default(),
            hit_breakdown: out.hits.breakdown,
            barrage_comparison: out.barrage_comparison,
            spirit_budget: out.survival.spirit_budget,
            linked_supports,
            skill_level,
            active_skill_effect,
            complete: unavailable_metrics.is_empty() && out.resolved.coverage_gate.is_complete(),
            metrics: map,
            trigger_status,
            skill_executor: build.skill_executor,
            reservation_owner: out.reservation_owner.map(|o| o.id),
            unavailable_metrics,
            scenario_sources,
            condition_sources,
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
        let (mut values, mut complete, mut unsupported_counts, mut excluded_counts) = (
            Vec::with_capacity(total),
            Vec::with_capacity(n),
            Vec::with_capacity(n),
            Vec::with_capacity(n),
        );
        let baseline = LazyCell::new(|| {
            let mut b = Cow::Borrowed(&self.build);
            self.eval_core(&mut b, metrics, &mut SourceTrace::default())
                .0
                .resolved
                .coverage_gate
        });
        let mut inactive_counts = Vec::with_capacity(n);
        let mut added_unsupported_counts = Vec::with_capacity(n);
        let mut unavailable_indices = Vec::new();
        for patch_set in patches {
            let mut build = self.apply_patches(patch_set);
            let (out, map, unavailable) =
                self.eval_core(&mut build, metrics, &mut SourceTrace::default());
            let gate = &out.resolved.coverage_gate;
            let is_complete = unavailable.is_empty() && gate.is_complete();
            for m in metrics {
                if unavailable.contains_key(m) {
                    unavailable_indices.push(values.len());
                }
                values.push(map[m]);
            }
            complete.push(is_complete);
            unsupported_counts.push(gate.unsupported.len() + gate.ambiguous.len());
            excluded_counts.push(gate.excluded.len());
            inactive_counts.push(gate.inactive.len());
            added_unsupported_counts.push(if is_complete {
                0
            } else {
                gate.added_since(&baseline)
            });
        }
        Ok(BatchEvalResult {
            metric_ids: metrics.to_vec(),
            values,
            unavailable_indices,
            complete,
            unsupported_counts,
            excluded_counts,
            inactive_counts,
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
        .find(|p| crate::resolve::equipment::matches_base_path(base_id, p))
        .map(|p| if p == "/Focii/" { "/Foci/" } else { p })
}

fn apply_patch_with_pack(
    build: &mut BuildSpec,
    links: &mut SkillLinks,
    patch: &BuildPatch,
    pack: Option<&GamePack>,
) {
    let grants = pack
        .filter(|_| {
            matches!(
                patch,
                BuildPatch::EquipBase { .. }
                    | BuildPatch::UnequipBase { .. }
                    | BuildPatch::UnequipBaseAt { .. }
            )
        })
        .map(|pack| {
            build
                .reservation_groups
                .iter()
                .flatten()
                .enumerate()
                .filter_map(|(i, g)| {
                    g.waived_item_grant(pack, &build.equipped_bases)
                        .then_some(i)
                })
                .collect::<Vec<_>>()
        });
    apply_patch_to_build(build, patch, links, pack);
    if let (Some(pack), Some(grants)) = (pack, grants)
        && !grants.is_empty()
        && build.drop_lost_grants(pack, grants)
    {
        links.recapture(build, pack);
    }
}

fn clear_off_hand(build: &mut BuildSpec) {
    build.weapon_quality[1] = 0.;
    build
        .weapons
        .retain(|w| w.slot != crate::SlotKind::WeaponOff);
    build
        .packets
        .retain(|p| !crate::resolve::equipment::is_off_hand_packet(p));
}

fn apply_patch_to_build(
    build: &mut BuildSpec,
    patch: &BuildPatch,
    links: &mut SkillLinks,
    pack: Option<&GamePack>,
) {
    use crate::resolve::equipment::{is_off_hand_slot, item_category};
    use BuildPatch as P;
    match patch {
        P::SetSkillGroup { .. } | P::LinkSupport { .. } | P::RemoveLinkedSupport { .. } => {
            links.apply(build, patch, pack)
        }
        P::RemoveBuff { id } => build.remove_buff(id),
        P::RemoveJewel { graph_id } => {
            let before = build.socketed_jewels.len();
            build.socketed_jewels.retain(|(g, _)| g != graph_id);
            build.socketed_jewel_anoints.retain(|(g, _)| g != graph_id);
            build.radius_jewel_grants.retain(|(g, ..)| g != graph_id);
            build.unique_radius_jewel_sockets.remove(graph_id);
            if before != build.socketed_jewels.len() {
                build.refresh_jewel_colours();
            }
        }
        P::RemoveSquireWeapon { slot } => build.squire_weapons.retain(|w| w.slot != *slot),
        P::UnequipBaseAt { index } => {
            if *index < build.equipped_bases.len() {
                let base = build.equipped_bases.remove(*index);
                if !build.equipped_bases.contains(&base) {
                    build.flask_quality.remove(&base.1);
                    build.flask_unique.remove(&base.1);
                    build
                        .item_armour_overrides
                        .retain(|r| r.0 != base.0 || r.1 != base.1);
                }
                if let Some(i) = base.0.weapon_index() {
                    build.weapon_quality[i] = 0.;
                }
            }
        }
        P::AddPacket { packet } => {
            build.packets.push(packet.clone());
            if crate::resolve::is_player_jewel(packet) {
                build.refresh_jewel_colours();
            }
        }
        P::RemovePacket { instance_id } => {
            let mut removed_jewel = false;
            build.packets.retain(|p| {
                let remove = &p.instance_id == instance_id;
                removed_jewel |= remove && crate::resolve::is_player_jewel(p);
                !remove
            });
            if removed_jewel {
                build.refresh_jewel_colours();
            }
        }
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
            match var {
                ScenarioVar::CurrentMana => {
                    build.scenario.vars.remove(&ScenarioVar::MissingManaPct);
                }
                ScenarioVar::MissingManaPct => {
                    build.scenario.vars.remove(&ScenarioVar::CurrentMana);
                }
                _ => {}
            }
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
            let off_hand = is_off_hand_slot(*slot, base_id);
            let sub = equip_base_subslot(*slot, base_id);
            let matches: Vec<usize> = build
                .equipped_bases
                .iter()
                .enumerate()
                .filter_map(|(i, (s, id))| {
                    let same = if off_hand {
                        is_off_hand_slot(*s, id)
                    } else {
                        *s == *slot && (sub.is_none() || equip_base_subslot(*s, id) == sub)
                    };
                    same.then_some(i)
                })
                .collect();
            match matches.as_slice() {
                [] => build.equipped_bases.push((*slot, base_id.clone())),
                [idx] => {
                    let (old_slot, old_id) = &build.equipped_bases[*idx];
                    if old_id == base_id {
                        // The same item's displayed defences follow its slot alias.
                        for row in &mut build.item_armour_overrides {
                            if row.0 == *old_slot && row.1 == *old_id {
                                row.0 = *slot;
                            }
                        }
                        build.equipped_bases[*idx].0 = *slot;
                        return;
                    }
                    build.flask_quality.remove(old_id);
                    build.flask_unique.remove(old_id);
                    build
                        .item_armour_overrides
                        .retain(|r| r.0 != *old_slot || r.1 != *old_id);
                    let old_cat = item_category(old_id);
                    if off_hand
                        && (old_cat != item_category(base_id)
                            || (old_cat.is_none() && *old_slot != *slot))
                    {
                        clear_off_hand(build);
                    }
                    build.equipped_bases[*idx] = (*slot, base_id.clone());
                }
                _ => build.import_unsupported.log0(
                    format!("equip_base:{slot:?}:{base_id}"),
                    base_id,
                    "ambiguous_equip_base_slot",
                ),
            }
        }
        P::UnequipBase { slot } => {
            use crate::types::SlotKind as S;
            let mut clear_off = *slot == S::WeaponOff;
            let matches_entry =
                |s: S, id: &str| s == *slot || (*slot == S::WeaponOff && is_off_hand_slot(s, id));
            build
                .item_armour_overrides
                .retain(|r| !matches_entry(r.0, &r.1));
            build.equipped_bases.retain(|(s, id)| {
                let rm = matches_entry(*s, id);
                if rm {
                    clear_off |= is_off_hand_slot(*s, id);
                    build.flask_quality.remove(id);
                    build.flask_unique.remove(id);
                }
                !rm
            });
            if clear_off {
                clear_off_hand(build);
            } else if let Some(i) = slot.weapon_index() {
                build.weapon_quality[i] = 0.0;
                build.weapons.retain(|w| w.slot != *slot);
            }
        }
    }
}

// Bindings and projections share the invocation's scope. Declaration order sets
// both MetricId's derived ordering and the SDK union generated by sync-metric-ids.ts.
macro_rules! define_metrics {
    (($out:ident, $build:ident), { $($setup:tt)* }, $($name:ident = $value:expr,)+) => {
        /// Strongly-typed public metric identifiers (replaces 348-field `OutputTable`).
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
        #[serde(rename_all = "snake_case")]
        pub enum MetricId {
            $($name,)+
        }

        fn project_metric(
            $out: &StageOutputs,
            metric: MetricId,
            $build: &BuildSpec,
        ) -> Result<f64, &'static str> {
            $($setup)*
            Ok(match metric {
                $(MetricId::$name => $value,)+
            })
        }
    };
}

fn unavailable_reason(
    out: &StageOutputs,
    metric: MetricId,
    build: &BuildSpec,
) -> Option<&'static str> {
    use crate::TriggerStatus;
    use MetricId::*;
    match metric {
        // The player has no hands or use schedule for this action. Their
        // fallback crit, on-hit chances and one default use are placeholders.
        CombinedDps | HitDps | CombinedAps | MainHandAps | OffHandAps | MainHandAvgHit
        | OffHandAvgHit | IgniteDps | BleedDps | PoisonDps | CritChance | CritMult
        | CooldownUses | IgniteChance | BleedChance | PoisonChance | ShockChance | MaimChance
        | BlindChance | KnockbackChance | LifeGainOnHit | RageOnHit
            if build.proxy_skill() =>
        {
            Some("unmodeled_proxy_damage")
        }
        CombinedDps | HitDps | CombinedAps | MainHandAps | OffHandAps | TotalTriggerRate
        | IgniteDps | BleedDps | PoisonDps => match out.rates.trigger_status {
            Some(TriggerStatus::Missing) => Some("missing_scenario_input:trigger_rate"),
            Some(TriggerStatus::InvalidGroup) => Some("invalid_trigger_group"),
            _ => None,
        },
        MinionDps | MinionAvgHit | MinionAps | MinionMaxLife | MinionElemResist
        | MinionChaosResist | MinionLifeRegen | MinionGloryGenMult | MinionRageRegen => {
            if build.active_minion.is_some() && build.minion.is_none() {
                Some("unresolved_minion")
            } else {
                out.minion.unavailable
            }
        }
        _ => None,
    }
}

define_metrics!(
    (out, build),
    {
        use crate::rules::{ModKey as K, TagMask as T, TargetSel};
        use crate::types::SlotKind as S;
        let player = out.actors.mods.view(TargetSel::Player, &out.snapshot);
        let mult = |key, tags| 100.0 * player.mult(key, tags);
        let skill = out.hits.skill_ctx;
        let amount = |key, tags| player.eval(key, tags, 0.).max(0.);
        let pct = |key, tags| player.eval(key, tags, 0.).clamp(0., 100.);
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
    },
    CombinedDps = out.combined_dps,
    HitDps = out.hit_dps,
    CombinedAps = out.rates.combined_aps,
    MainHandAps = main_hand().map_or(0.0, |_| out.rates.hand_aps),
    OffHandAps = hand(S::WeaponOff).map_or(0.0, |_| out.rates.hand_aps),
    MainHandAvgHit = main_hand().map_or(0.0, |h| h.hit.avg_hit),
    OffHandAvgHit = hand(S::WeaponOff).map_or(0.0, |h| h.hit.avg_hit),
    ProjectileCount = out.hits.projectile_count,
    IgniteMult = out.ailments.ignite_mult,
    IgniteDps = out.ailments.ignite_dps,
    BleedDps = out.ailments.bleed_dps,
    PoisonDps = out.ailments.poison_dps,
    ShockEffect = out.ailments.shock_effect,
    IgniteChance = out.ailments.ignite_chance,
    BleedChance = out.ailments.bleed_chance,
    PoisonChance = out.ailments.poison_chance,
    ShockChance = out.ailments.shock_chance,
    TotalTriggerRate = out.rates.total_trigger_rate,
    Strength = out.snapshot.strength,
    Dexterity = out.snapshot.dexterity,
    Intelligence = out.snapshot.intelligence,
    MaxLife = out.survival.max_life,
    MaxMana = out.survival.max_mana,
    MaxEs = out.survival.max_es,
    Armour = out.survival.armour,
    Evasion = out.survival.evasion,
    FireRes = out.survival.resists[0],
    ColdRes = out.survival.resists[1],
    LightningRes = out.survival.resists[2],
    ChaosRes = out.survival.resists[3],
    PhysMaxHit = out.survival.max_hits[0],
    FireMaxHit = out.survival.max_hits[1],
    ColdMaxHit = out.survival.max_hits[2],
    LightningMaxHit = out.survival.max_hits[3],
    ChaosMaxHit = out.survival.max_hits[4],
    WorstMaxHit = out.survival.worst_max_hit,
    Ehp = out.survival.ehp.ok_or_else(|| {
        if build.scenario.enemy_hit_damage.is_none() {
            "missing_enemy_hit_damage"
        } else {
            "missing_enemy_accuracy"
        }
    })?,
    CritChance = out.hits.mean(|h| h.crit_chance, 0.),
    CritMult = out.hits.mean(|h| h.crit_mult, 2.),
    LifeRegen = out.survival.net_life_per_second.max(0.),
    LifeRecoveryRateMult = mult(K::RecoveryRate, T::LIFE),
    ManaRecoveryRateMult = mult(K::RecoveryRate, T::MANA),
    LifeBeforeHit = out.survival.life_before_hit,
    LifeOnReachingLowLife = if out
        .snapshot
        .within(ScenarioVar::SecondsSinceLowLifeRecovery, 30.)
    {
        0.
    } else {
        out.snapshot.max_life * pct(K::LowLifeRecovery, T::NONE) / 100.
    },
    ManaRegen = out.survival.mana_regen,
    EvadeChance = out.survival.evade_chance.ok_or("missing_enemy_accuracy")?,
    BlockChance = out.survival.block_chance,
    ChaosEsAbsorbed = out.survival.chaos_es_absorbed,
    ChaosLifeTaken = out.survival.chaos_life_taken,
    AllyInPresenceBonusDamage = player
        .for_target(TargetSel::AlliesInPresence)
        .granted_damage(T::ATTACK)
        .iter()
        .flatten()
        .sum::<f64>()
        * 0.5,
    AllyOutOfPresenceBonusDamage = 0.0,
    MinionDps = out.minion.avg_hit * out.minion.aps,
    MinionAvgHit = out.minion.avg_hit,
    MinionMaxLife = out.minion.max_life,
    MinionAps = out.minion.aps,
    MinionElemResist = out.minion.elem_resist,
    MinionChaosResist = out.minion.chaos_resist,
    MinionLifeRegen = out.minion.life_regen,
    MinionGloryGenMult = out.minion.glory_gen_mult,
    MinionRageRegen = out.minion.rage_regen,
    // Character & skill utility metrics (executed in calc/)
    Spirit = out.survival.spirit,
    MovementSpeed = out.survival.movement_speed,
    AreaOfEffect = mult(K::AreaOfEffect, skill),
    SkillDuration = 100. * player.duration_mult(skill),
    SkillDurationSec = if player.flag(crate::FlagId::SunderDuration, skill) {
        player.eval(K::ArmourBreakDuration, skill, 15.).max(0.)
    } else {
        player.base(K::SkillDuration, skill).max(0.) * player.duration_mult(skill)
    },
    ManaCostEfficiency = mult(K::CostEfficiency, skill | T::MANA),
    EsRechargeDelay = out.survival.es_recharge_delay,
    EsRechargeRateMult = {
        let mut extra = 0.;
        if player.flag(crate::FlagId::ManaRegenToEsRecharge, T::NONE) {
            extra += player.inc(K::ManaRegen, T::NONE);
        }
        if player.flag(crate::FlagId::MoveSpeedToEsRecharge, T::NONE) {
            extra += player.inc(K::MovementSpeed, T::NONE);
        }
        100. * player.mult_with_inc(K::EsRechargeRate, T::NONE, extra)
    },
    DodgeRollSpeedMult = mult(K::DodgeRollSpeed, T::NONE),
    HitDamageTakenMult = 100. * player.incoming_mult(T::NONE),
    DotDamageTakenMult = 100. * player.incoming_mult(T::DOT),
    ChaosDotDamageTakenMult = 100. * player.incoming_mult(T::DOT | T::CHAOS),
    StunThreshold = out.survival.stun_threshold,
    AilmentThreshold = out.survival.ailment_threshold,
    FreezeThreshold = out.survival.freeze_threshold,
    MaxRage = out.snapshot.max_rage,
    CritDamageReduction = 100. * (1. - player.incoming_crit_bonus_mult()),
    LifeRecoup = amount(K::LifeRecoup, T::NONE),
    ManaRecoup = amount(K::ManaRecoup, T::NONE),
    LifeLeechAmount = mult(K::LeechAmount, T::LIFE),
    StunBuildup = if build.deals_no_damage {
        player.buildup(skill, T::STUN)
    } else {
        out.hits
            .mean(|h| h.stun_buildup, player.buildup(skill, T::STUN))
    },
    FreezeBuildup = out.freeze_buildup,
    ArmourBreakAmount = 100. * player.armour_break_mult(skill),
    SlowPotency = player.eval(K::SlowPotency, skill, 100.),
    MaimChance = chance(T::MAIM),
    BlindChance = if skill.matches(T::WARCRY, T::NONE)
        && player.flag(crate::FlagId::WarcryInflictsBlind, skill)
    {
        1.0
    } else {
        chance(T::BLIND)
    },
    KnockbackChance = on_hit(match out.hits.hands.as_slice() {
        [] => player.chance_on_hit(skill, T::KNOCKBACK),
        hands => {
            hands
                .iter()
                .map(|h| {
                    let base = player.chance_on_hit(h.ctx, T::KNOCKBACK);
                    let crit = player.chance_on_hit(h.ctx | T::CRITICAL, T::KNOCKBACK);
                    let q = if h.hit.hit_chance > 0. {
                        (h.hit.crit_chance / h.hit.hit_chance).clamp(0., 1.)
                    } else {
                        0.
                    };
                    ((1. - q) * base + q * crit).clamp(0., 1.)
                })
                .sum::<f64>()
                / hands.len() as f64
        }
    }),
    KnockbackDistanceMult = mult(K::KnockbackDistance, skill),
    CurseDelayMult = mult(K::CurseDelay, skill | T::CURSE),
    MaxWard = out.survival.max_ward,
    ThornsDamage = out.thorns_damage,
    ReservationEfficiency = if let Some(owner) = &out.reservation_owner {
        100. * player
            .global()
            .mult(K::ReservationEfficiency, owner.tags | T::SPIRIT)
    } else {
        mult(
            K::ReservationEfficiency,
            crate::resolve::reservation::tags(&build.active_skill_types) | T::SPIRIT,
        )
    },
    FlaskRecoveryMult = player.flask_recovery(life_flask) * 100.,
    FlaskManaRecoveryMult = player.flask_recovery(mana_flask) * 100.,
    FlaskLifeRecoveryRateMult = mult(K::FlaskRecoveryRate, life_flask),
    FlaskManaRecoveryRateMult = mult(K::FlaskRecoveryRate, mana_flask),
    FlaskEsRecoveryMult = if player.flag(crate::FlagId::LifeFlaskRecoversEs, T::NONE) {
        player.flask_recovery(life_flask) * 100.
    } else {
        0.
    },
    FlaskChargesPerMin = amount(K::ChargesPerMinute, T::FLASK),
    LifeFlaskChargesPerMin = amount(K::ChargesPerMinute, life_flask),
    ManaFlaskChargesPerMin = amount(K::ChargesPerMinute, mana_flask),
    CharmChargesPerMin = amount(K::ChargesPerMinute, T::CHARM),
    DodgeRollDistanceBonus = player.base(K::DodgeRollDistance, T::NONE),
    LifeFlaskChargesGainedMult = mult(K::ChargesPerMinute, life_flask),
    LifeFlaskChargesUsedMult = mult(K::ChargesUsed, life_flask),
    ManaFlaskChargesGainedMult = mult(K::ChargesPerMinute, mana_flask),
    ManaFlaskChargesUsedMult = mult(K::ChargesUsed, mana_flask),
    CharmChargesGainedMult = mult(K::ChargesPerMinute, T::CHARM),
    CharmChargesUsedMult = mult(K::ChargesUsed, T::CHARM),
    PresenceAreaMult = 100. * player.presence_area(),
    RemnantPickupRangeMult = mult(K::RemnantPickupRange, T::NONE),
    CharmDurationMult = mult(K::ItemDuration, T::CHARM),
    FlaskDurationMult = mult(K::ItemDuration, T::FLASK),
    FlaskInstantPct = pct(K::FlaskInstantPct, T::FLASK),
    FlaskChargeOnKillChance = pct(K::FlaskChargeOnKillChance, T::FLASK),
    CharmUtilityMult = 100. * charm(),
    CharmLifeRecovery = charms().map(|f| f.life).sum(),
    CharmManaRecovery = charms().map(|f| f.mana).sum(),
    CharmSpiritDuration =
        amount(K::CharmSpiritDuration, T::CHARM) * charm() * player.mult(K::ItemDuration, T::CHARM),
    CharmIgniteDps = out.ailments.charm_ignite_dps,
    GuardPool = out.survival.guard_pool,
    LifeOnKill = (player.eval(K::LifeOnKillFlat, T::LIFE, 0.)
        + out.snapshot.max_life * player.eval(K::LifeOnKillPct, T::LIFE, 0.) / 100.)
        .max(0.),
    ManaOnKill = (player.eval(K::ManaOnKillFlat, T::MANA, 0.)
        + out.snapshot.max_mana * player.eval(K::ManaOnKillPct, T::MANA, 0.) / 100.)
        .max(0.),
    LifeOnBlock = amount(K::BlockRecovery, T::LIFE),
    ManaOnBlock = amount(K::BlockRecovery, T::MANA),
    EsOnBlock = amount(K::BlockRecovery, T::ES),
    LifeGainOnHit = gain(T::LIFE),
    WarcryRecoveryPct = amount(K::WarcryRecoveryPct, T::WARCRY),
    BannerRecoveryPct = (player.eval(K::BannerRecoveryPct, T::BANNER | T::LIFE, 0.)
        + player.eval(K::BannerRecoveryPct, T::BANNER | T::MANA, 0.))
    .max(0.),
    EsRegen = out.survival.es_regen,
    SelfAilmentDurationMult = mult(K::SelfAilmentDuration, T::AILMENT),
    SelfAilmentAvoidance = pct(K::SelfAilmentAvoidance, T::AILMENT | T::ELEM),
    SelfImmunityCount = f64::from(out.ailments.self_immunities.count_ones()),
    CurseEffectOnSelf = out.survival.curse_effect_on_self,
    BlindEffect = mult(K::BlindEffect, T::BLIND).max(0.),
    RageOnHit = if player.flag(crate::FlagId::CannotGainRageDuringUse, skill) {
        0.
    } else {
        gain(T::RAGE)
    },
    WarcryPowerMult = mult(K::WarcryPower, skill | T::WARCRY),
    ExertedAttacks = amount(K::ExertedAttacks, skill | T::WARCRY),
    GloryGenMult = mult(K::GloryGen, T::BANNER | T::GLORY),
    MetaEnergyGenMult = mult(K::MetaEnergyGen, T::TRIGGERED),
    ProjectileChains = out.snapshot.impact.chains,
    MarkEffectMult = mult(K::MarkEffect, T::MARK),
    RemnantEffectMult = out.survival.remnant_effect_mult,
    ManaRemnantGain = out.survival.mana_remnant_gain,
    ArchonEffectMult = mult(K::BuffEffect, T::ARCHON),
    ParryDebuffMult = mult(K::ParryEffect, T::NONE),
    FissureChance = amount(K::FissureChance, skill),
    MaxFrenzyCharges = player.max_charges(T::FRENZY),
    MaxPowerCharges = player.max_charges(T::POWER),
    MaxEnduranceCharges = player.max_charges(T::ENDURANCE),
    ChargeGenChance = player
        .base(K::Charge(crate::rules::Charge::Extra), T::NONE)
        .clamp(0., 100.),
    EnemyUnluckyDamageChance = pct(K::EnemyUnluckyDamageChance, T::CHARM),
    IntimidateChance = pct(K::IntimidateChance, skill),
    IntimidateEffectMult = mult(K::IntimidateEffect, T::NONE),
    ExtraComboChance = pct(K::ExtraComboChance, skill),
    MaxFireInfusions = max_infusions(T::FIRE),
    MaxColdInfusions = max_infusions(T::COLD),
    MaxLightningInfusions = max_infusions(T::LIGHTNING),
    InfusionDurationSec = 20. * player.mult(K::InfusionDuration, T::NONE),
    InfusionRetentionChance = pct(K::InfusionRetention, skill),
    ExtraInfusionChance = pct(K::ExtraInfusionChance, skill),
    MeleeRange = out.melee_range,
    CooldownUses = out.rates.cooldown.uses.max(1.),
    BleedDuration = out.ailments.bleed_duration,
    ShockDuration = out.ailments.shock_duration,
    FreezeDuration = out.ailments.freeze_duration,
);
