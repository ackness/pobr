use std::borrow::Cow;
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

use serde::{Deserialize, Serialize};

use super::{
    AggMode, ConditionKey, ModKey, ModTag, PluginId, ScenarioVar, TagMask, TargetSel, UnitKind,
    ValueExpr,
};
use crate::resolve::UnsupLog;
use crate::types::{DamageType, SourceInstanceId, SourcePacket, StatSlot};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StageId {
    PostHit,
    PostPools,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BuffWindow {
    pub events: Vec<ScenarioVar>,
    pub duration_slot: usize,
    pub more: Option<(ConditionKey, usize)>,
    pub fallback: Option<ConditionKey>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum EffectOp {
    Mod {
        target: TargetSel,
        key: ModKey,
        mode: AggMode,
        unit: UnitKind,
        #[serde(default)]
        req: TagMask,
        #[serde(default)]
        exc: TagMask,
        expr: ValueExpr,
        #[serde(default)]
        tags: Vec<ModTag>,
    },
    AddDamageRange {
        target: TargetSel,
        #[serde(default)]
        req: TagMask,
        #[serde(default)]
        exc: TagMask,
        element: DamageType,
        min_slot: usize,
        max_slot: usize,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        window_ms: Option<BuffWindow>,
        #[serde(default)]
        tags: Vec<ModTag>,
    },
    ConvertOrGain {
        target: TargetSel,
        #[serde(default)]
        req: TagMask,
        #[serde(default)]
        exc: TagMask,
        from: Option<DamageType>,
        to: DamageType,
        expr: ValueExpr,
        is_gain: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        window_ms: Option<BuffWindow>,
        #[serde(default)]
        tags: Vec<ModTag>,
    },
    Plugin {
        id: PluginId,
        stage: StageId,
    },
    /// Resolved against the socket group before selecting level and quality rows.
    GemBonus(String),
    /// Explicitly audited non-combat / display-only stat (S0).
    NoCombatEffect,
}

impl EffectOp {
    pub(crate) fn modifies(&self, actor: TargetSel) -> bool {
        matches!(self,
            Self::Mod { target, .. } | Self::ConvertOrGain { target, .. }
            | Self::AddDamageRange { target, .. } if *target == actor
        )
    }
}

/// Bound effect ready for the immutable calc stages, retaining source provenance.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BoundEffect {
    pub instance_id: SourceInstanceId,
    pub op: EffectOp,
    pub slot_values: Vec<StatSlot>,
}

/// Explicit unmodeled / unconsumed slot surfaced through `CoverageGate`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UnsupportedEntry {
    pub instance_id: SourceInstanceId,
    pub stat_id: String,
    pub value: f64,
    pub reason: String,
}

impl UnsupportedEntry {
    pub fn new(
        inst: impl Into<String>,
        stat_id: impl Into<String>,
        value: f64,
        reason: impl Into<String>,
    ) -> Self {
        Self {
            instance_id: SourceInstanceId(inst.into()),
            stat_id: stat_id.into(),
            value,
            reason: reason.into(),
        }
    }
}

/// Intentional exclusions routed to `CoverageGate::excluded` instead of `unsupported`.
/// Extend this single list to classify additional out-of-scope or deferred categories.
pub const EXCLUDED_REASONS: &[&str] = &[
    "in_game_random_effect",
    "complex_mechanic",
    "unmodeled_alternate_tree",
];

/// Returns `true` when `reason` is an intentional exclusion / deferred category.
pub fn is_excluded_reason(reason: &str) -> bool {
    EXCLUDED_REASONS.contains(&reason)
}

/// Honest coverage report propagated through core, WASM, planner, and CLI.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CoverageGate {
    pub modeled_slots: usize,
    pub no_combat_slots: usize,
    pub unsupported: Vec<UnsupportedEntry>,
    /// Intentionally excluded / deferred entries (unknown live rolls, deferred combat history,
    /// alternate-tree jewel rewrites, etc.) kept distinct from engine gaps while keeping
    /// `complete` false.
    #[serde(default)]
    pub excluded: Vec<UnsupportedEntry>,
    /// Known modifiers without an eligible target in this evaluation. Non-blocking.
    #[serde(default)]
    pub inactive: Vec<UnsupportedEntry>,
    pub ambiguous: Vec<String>,
}

impl CoverageGate {
    pub(crate) fn deactivate(&mut self, bound: &BoundEffect, reason: &str) {
        self.modeled_slots = self.modeled_slots.saturating_sub(bound.slot_values.len());
        for slot in &bound.slot_values {
            self.inactive.log(
                bound.instance_id.0.clone(),
                &slot.stat_id,
                slot.value,
                reason,
            );
        }
    }

    pub(crate) fn reject(&mut self, bound: &BoundEffect, reason: &str) {
        self.modeled_slots = self.modeled_slots.saturating_sub(bound.slot_values.len());
        for s in &bound.slot_values {
            let source = bound.instance_id.0.clone();
            if reason == "unexecuted_mod_key" {
                self.unsupported
                    .unbound(source, &s.stat_id, s.value, "unexecuted_mod_key");
            } else {
                self.unsupported.log(source, &s.stat_id, s.value, reason);
            }
        }
        self.partition_excluded();
    }

    /// Move any intentionally excluded entries from `unsupported` into `excluded`, preserving order.
    pub(crate) fn partition_excluded(&mut self) {
        if !self
            .unsupported
            .iter()
            .any(|e| is_excluded_reason(&e.reason))
        {
            return;
        }
        let mut keep = Vec::with_capacity(self.unsupported.len());
        for entry in self.unsupported.drain(..) {
            if is_excluded_reason(&entry.reason) {
                self.excluded.push(entry);
            } else {
                keep.push(entry);
            }
        }
        self.unsupported = keep;
    }

    /// Iterate all coverage-blocking entries (`unsupported` followed by `excluded`).
    pub fn all_entries(&self) -> impl Iterator<Item = &UnsupportedEntry> {
        self.unsupported.iter().chain(self.excluded.iter())
    }

    pub fn is_complete(&self) -> bool {
        self.unsupported.is_empty() && self.excluded.is_empty() && self.ambiguous.is_empty()
    }

    pub fn issue_count(&self) -> usize {
        self.unsupported.len() + self.excluded.len() + self.ambiguous.len()
    }

    /// Count new occurrences across `unsupported`, `excluded`, and `ambiguous`, even if an
    /// equal number of unrelated issues disappeared.
    pub fn added_since(&self, before: &Self) -> usize {
        fn issues(g: &CoverageGate) -> impl Iterator<Item = (&str, Option<(&str, &str, u64)>)> {
            g.all_entries()
                .map(|u| {
                    (
                        u.instance_id.0.as_str(),
                        Some((u.stat_id.as_str(), u.reason.as_str(), u.value.to_bits())),
                    )
                })
                .chain(g.ambiguous.iter().map(|id| (id.as_str(), None)))
        }
        let mut remaining = BTreeMap::new();
        for issue in issues(before) {
            *remaining.entry(issue).or_insert(0usize) += 1;
        }
        let mut added = 0;
        for issue in issues(self) {
            match remaining.get_mut(&issue) {
                Some(n) if *n > 0 => *n -= 1,
                _ => added += 1,
            }
        }
        added
    }

    pub fn merge(&mut self, other: Self) {
        self.modeled_slots += other.modeled_slots;
        self.no_combat_slots += other.no_combat_slots;
        self.unsupported.extend(other.unsupported);
        self.excluded.extend(other.excluded);
        self.inactive.extend(other.inactive);
        self.ambiguous.extend(other.ambiguous);
    }
}

/// Compile-time validated exact binding index (single slots + ordered multi-slot tuples).
#[derive(Debug, Clone, Default)]
pub struct BindingRegistry {
    single: BTreeMap<String, Vec<EffectOp>>,
    multi: BTreeMap<(Reverse<usize>, Vec<String>), Vec<EffectOp>>,
    coupled: BTreeSet<String>,
    owner_grants: BTreeSet<String>,
    required: BTreeMap<String, ScenarioVar>,
}

impl BindingRegistry {
    pub fn new() -> Self {
        Self::default()
    }
    pub(crate) fn single_ops(&self, id: &str) -> Option<Cow<'_, [EffectOp]>> {
        match self.single.get(id) {
            Some(ops) => Some(Cow::Borrowed(ops)),
            None => crate::rules_patterns::resolve_pattern_stat(id, &self.single).map(Cow::Owned),
        }
    }

    pub(crate) fn gem_selector(&self, id: &str) -> Option<&str> {
        if id.contains("_skill_gem_")
            && let [EffectOp::GemBonus(kind)] = self.single.get(id)?.as_slice()
        {
            Some(kind)
        } else {
            None
        }
    }

    pub(crate) fn grants_player_buff(&self, id: &str) -> bool {
        self.owner_grants.contains(id)
    }

    pub(crate) fn coupled(&self, id: &str) -> bool {
        self.coupled.contains(id)
    }

    fn index_owner_grants(&mut self, ids: &[String], ops: &[EffectOp]) {
        if ops.iter().all(|op| op.modifies(TargetSel::BuffOwner)) {
            self.owner_grants.extend(ids.iter().cloned());
        }
    }

    pub fn single_count(&self) -> usize {
        self.single.len()
    }
    pub fn multi_count(&self) -> usize {
        self.multi.len()
    }
    pub fn register_single(
        &mut self,
        stat_id: impl Into<String>,
        ops: Vec<EffectOp>,
    ) -> Result<(), String> {
        let k = stat_id.into();
        (!ops.is_empty()).ok_or_else(|| format!("empty effect list for `{k}`"))?;
        if self.single.contains_key(&k) {
            return Err(format!("duplicate single binding for `{k}`"));
        }
        self.index_owner_grants(std::slice::from_ref(&k), &ops);
        self.single.insert(k, ops);
        Ok(())
    }
    pub(crate) fn register_input(
        &mut self,
        id: &str,
        var: ScenarioVar,
        op: EffectOp,
    ) -> Result<(), String> {
        self.register_single(id, vec![op])?;
        self.require_input(id, var);
        Ok(())
    }

    pub(crate) fn require_input(&mut self, id: &str, var: ScenarioVar) {
        self.required.insert(id.to_owned(), var);
    }

    pub(crate) fn required_var(&self, stat_id: &str) -> Option<ScenarioVar> {
        self.required.get(stat_id).copied()
    }

    pub fn register_multi(
        &mut self,
        stat_ids: Vec<String>,
        ops: Vec<EffectOp>,
    ) -> Result<(), String> {
        (stat_ids.len() >= 2).ok_or("multi binding requires at least 2 stat ids")?;
        (!ops.is_empty()).ok_or_else(|| format!("empty effect list for `{stat_ids:?}`"))?;
        // A more specific tuple (e.g. a support tier with a refund) binds first.
        let key = (Reverse(stat_ids.len()), stat_ids);
        let ids = &key.1;
        if self.multi.contains_key(&key) || ids.iter().collect::<BTreeSet<_>>().len() != ids.len() {
            return Err(format!("duplicate multi binding or slot in `{ids:?}`"));
        }
        self.index_owner_grants(ids, &ops);
        self.coupled.extend(ids.iter().cloned());
        self.multi.insert(key, ops);
        Ok(())
    }

    /// Binds a `SourcePacket`: matches coupled multi-slot tuples first (non-overlapping),
    /// then single slots. Any unconsumed slot lands in `CoverageGate::unsupported`.
    pub fn bind_packet(&self, packet: &SourcePacket) -> (Vec<BoundEffect>, CoverageGate) {
        let (effects, gate) = self.bind_with_local(packet, |_| false, |_| false);
        (effects.into_iter().map(|(_, _, op)| op).collect(), gate)
    }

    pub(crate) fn bind_with_local(
        &self,
        packet: &SourcePacket,
        has_input: impl Fn(&ScenarioVar) -> bool,
        mut bind: impl FnMut(&StatSlot) -> bool,
    ) -> (Vec<(usize, bool, BoundEffect)>, CoverageGate) {
        let mut available = Vec::with_capacity(packet.slots.len());
        let mut paired = BTreeMap::<&str, VecDeque<usize>>::new();
        let (mut effects, mut gate) = (Vec::new(), CoverageGate::default());
        let id = &packet.instance_id;
        let skill = matches!(packet.domain, crate::SourceDomain::Skill { .. });
        let u = &mut gate.unsupported;
        if packet.slots.is_empty() {
            u.log0(id.0.clone(), "", "empty_packet");
            return (effects, gate);
        }
        for slot in &packet.slots {
            if !slot.value.is_finite() {
                u.log0(id.0.clone(), &slot.stat_id, "non_finite_value");
            } else if bind(slot) {
                gate.modeled_slots += 1;
            } else {
                if self.coupled.contains(&slot.stat_id)
                    || skill && slot.stat_id.contains("_maximum_")
                {
                    paired
                        .entry(&slot.stat_id)
                        .or_default()
                        .push_back(available.len());
                }
                available.push(Some(slot));
            }
        }
        let mut emit = |ops: &[EffectOp], sv: Vec<StatSlot>, u: &mut Vec<UnsupportedEntry>| {
            // A missing input blocks the entire tuple, including its dependent grants.
            if let Some(var) = sv
                .iter()
                .filter_map(|s| self.required.get(&s.stat_id))
                .find(|v| !has_input(v))
            {
                let reason = if var == &ScenarioVar::RandomGainElement {
                    "in_game_random_effect".into()
                } else {
                    var.missing()
                };
                for s in sv {
                    u.log(id.0.clone(), s.stat_id, s.value, &reason);
                }
                return;
            }
            if ops.len() == 1 && matches!(ops[0], EffectOp::NoCombatEffect) {
                gate.no_combat_slots += sv.len();
                return;
            }
            gate.modeled_slots += sv.len();
            // Consecutive operations emitted for one tuple share its first effect index.
            let group = effects.len();
            let independent = ops.len() == 1 && matches!(sv.as_slice(), [slot] if !slot.is_local);
            let mut values = sv;
            for (i, op) in ops.iter().enumerate() {
                let slot_values = if i + 1 == ops.len() {
                    std::mem::take(&mut values)
                } else {
                    values.clone()
                };
                let effect = BoundEffect {
                    instance_id: id.clone(),
                    op: op.clone(),
                    slot_values,
                };
                effects.push((group, independent, effect));
            }
        };
        // Consume complete tuples in occurrence order, leaving unmatched rolls for single bindings.
        if paired.len() >= 2 {
            for ((_, pattern), ops) in &self.multi {
                while pattern
                    .iter()
                    .all(|k| paired.get(k.as_str()).is_some_and(|q| !q.is_empty()))
                {
                    let slots = pattern
                        .iter()
                        .map(|k| {
                            let i = paired.get_mut(k.as_str()).unwrap().pop_front().unwrap();
                            available[i].take().unwrap().clone()
                        })
                        .collect();
                    emit(ops, slots, u);
                }
            }
        }
        // Native skill ranges can add whole steps of the shield's local defences.
        // Leave incomplete or reversed pairs visible to the ordinary diagnostics.
        if skill && !paired.is_empty() {
            for i in 0..available.len() {
                if let Some(lo) = available[i]
                    && let Some((_, upper, op)) = crate::rules_damage::intrinsic_attack(&lo.stat_id)
                    && let Some(j) = paired.get_mut(upper.as_str()).and_then(VecDeque::pop_front)
                    && available[j].is_some_and(|hi| hi.value >= lo.value)
                {
                    let pair = [i, j].map(|idx| available[idx].take().unwrap().clone());
                    emit(&[op], pair.into(), u);
                }
            }
        }
        for slot in available.into_iter().flatten() {
            if let Some(ops) = self.single_ops(&slot.stat_id) {
                emit(&ops, vec![slot.clone()], u);
            } else {
                u.unbound(id.0.clone(), &slot.stat_id, slot.value, "unmapped_stat_id");
            }
        }
        gate.partition_excluded();
        (effects, gate)
    }
}
