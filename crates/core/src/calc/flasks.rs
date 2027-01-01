//! Per-item flask and charm settlement. Local rolls never enter the character's ModStore.
mod bind;
mod constant;

pub(super) use bind::bind_use;
use bind::{CROSS_RECOVERY, WARD_GUARD_STATS};
use constant::LifeEffect;
pub(super) use constant::apply_reverie;
use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::{BuildSpec, StatSnapshot, mod_store::ModView};
use crate::resolve::UnsupLog;
use crate::types::CharmSource;
use crate::{
    ConditionKey, CoverageGate, FlagId, FlaskProps, GamePack, ModKey as K, ScenarioVar as V,
    SlotKind, StatSlot, TagMask as T,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CharmEvent {
    Freeze,
    Bleed,
    Poison,
    Ignite,
    Shock,
    Stun,
    Slow,
    FireHit,
    ColdHit,
    LightningHit,
    ChaosHit,
    RareOrUniqueKill,
    Curse,
}

impl CharmEvent {
    fn from_stat(id: &str) -> Option<Self> {
        if id == "local_charm_trigger_when_cursed" {
            return Some(Self::Curse);
        }
        Some(match id.strip_prefix("local_flask_use_on_")? {
            "affected_by_freeze" => Self::Freeze,
            "affected_by_bleed" => Self::Bleed,
            "affected_by_poison" => Self::Poison,
            "affected_by_ignite" => Self::Ignite,
            "affected_by_shock" => Self::Shock,
            "stunned" => Self::Stun,
            "affected_by_slow" => Self::Slow,
            "fire_damage_taken" => Self::FireHit,
            "cold_damage_taken" => Self::ColdHit,
            "lightning_damage_taken" => Self::LightningHit,
            "chaos_damage_taken" => Self::ChaosHit,
            "killing_rare_or_unique_enemy" => Self::RareOrUniqueKill,
            _ => return None,
        })
    }
}

/// A single use from full charges, or continuous recovery when use is forbidden.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FlaskReport {
    pub base_index: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub charm_slot: Option<u8>,
    pub base_id: String,
    pub max_charges: u32,
    pub charges_used: u32,
    pub uses_from_full: u32,
    pub charges_per_minute: f64,
    pub charge_gain_mult: f64,
    pub duration_seconds: f64,
    pub life: f64,
    pub mana: f64,
    pub instant_pct: f64,
    pub trigger: Option<CharmEvent>,
    pub triggered: bool,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub on_use: BTreeMap<String, f64>,
    /// Immediate and additional four-second grant, by killing skill.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub kill_charges: BTreeMap<String, [f64; 2]>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub continuous: BTreeMap<String, f64>,
}

const GUARD_STATS: [&str; 2] = [
    "gain_%_of_total_life_recovery_as_guard_for_4_seconds_on_life_flask_use",
    "using_mana_flask_grants_%_recovery_amount_as_guard_for_4s",
];

#[derive(Default)]
pub(super) struct Uses {
    pub reports: Vec<FlaskReport>,
    // Primary recovery only, before transfers to other resources.
    recovery: [Vec<f64>; 2],
    pub guard: f64,
    pub potential_guard: f64,
    pub ward_lost: f64,
    pub potential_ward_lost: f64,
    ambiguous_guard: [bool; 2],
    pub bloodwell: f64,
    pub life_loss: f64,
}

impl Uses {
    fn charm_recovery(
        &self,
        (index, id): (usize, &str),
        restore: [f64; 2],
        from_flask: [f64; 2],
        effect: f64,
        gate: &mut CoverageGate,
    ) -> [f64; 2] {
        std::array::from_fn(|i| {
            let base = restore[i] * effect;
            let pct = from_flask[i];
            if pct <= 0. {
                return base;
            }
            if let [amount] = self.recovery[1 - i].as_slice() {
                return base + amount * pct * effect / 100.;
            }
            let reason = if self.recovery[1 - i].is_empty() {
                "missing_flask_source"
            } else {
                "ambiguous_flask_base"
            };
            gate.unsupported
                .log(format!("base:{index}:{id}"), CROSS_RECOVERY[i], pct, reason);
            gate.modeled_slots = gate.modeled_slots.saturating_sub(1);
            base
        })
    }

    fn settle_guard(
        &mut self,
        (index, id, resource_idx): (usize, &str, usize),
        (guard_pct, guard_slots): (f64, usize),
        recovery: f64,
        count: usize,
        (snap, clock): (&StatSnapshot, V),
        gate: &mut CoverageGate,
    ) -> Option<f64> {
        if guard_pct <= 0. {
            return None;
        }
        if count > 1 {
            if !std::mem::replace(&mut self.ambiguous_guard[resource_idx], true) {
                gate.unsupported.log(
                    format!("base:{index}:{id}"),
                    GUARD_STATS[resource_idx],
                    guard_pct,
                    "ambiguous_flask_base",
                );
                gate.modeled_slots = gate.modeled_slots.saturating_sub(guard_slots);
            }
            return None;
        }
        let guard = recovery * guard_pct;
        if guard <= 0. {
            return None;
        }
        if snap.within(clock, 4.) {
            self.guard = self.guard.max(guard);
        } else if !snap.vars.contains_key(&clock) {
            self.potential_guard = self.potential_guard.max(guard);
        }
        Some(guard)
    }

    fn settle_ward_expiry_guard(
        &mut self,
        (index, id): (usize, &str),
        ward_guard: [Option<f64>; 3],
        (usable, count, eff_end): (bool, usize, f64),
        (snap, clock): (&StatSnapshot, V),
        gate: &mut CoverageGate,
    ) -> Option<(f64, f64, f64)> {
        if ward_guard == [None, None, None] {
            return None;
        }
        let [Some(lose_pct), Some(gain_pct), Some(dur_ms)] = ward_guard else {
            for (stat_id, v) in WARD_GUARD_STATS
                .into_iter()
                .zip(ward_guard)
                .filter_map(|(s, v)| Some((s, v?)))
            {
                gate.unsupported.log(
                    format!("base:{index}:{id}"),
                    stat_id,
                    v,
                    "invalid_flask_parameters",
                );
                gate.modeled_slots = gate.modeled_slots.saturating_sub(1);
            }
            return None;
        };
        if !usable {
            return None;
        }
        if count > 1 {
            for (stat_id, v) in WARD_GUARD_STATS
                .into_iter()
                .zip([lose_pct, gain_pct, dur_ms])
            {
                gate.unsupported.log(
                    format!("base:{index}:{id}"),
                    stat_id,
                    v,
                    "ambiguous_flask_base",
                );
            }
            gate.modeled_slots = gate.modeled_slots.saturating_sub(3);
            return None;
        }
        let ward_lost = snap.ward * (lose_pct.clamp(0., 100.) / 100.);
        let guard_gained = ward_lost * (gain_pct / 100.);
        let guard_dur_s = dur_ms / 1000.;
        if guard_gained > 0. {
            match snap.vars.get(&clock) {
                Some(t) if (eff_end..eff_end + guard_dur_s).contains(t) => {
                    self.guard = self.guard.max(guard_gained);
                    self.ward_lost = self.ward_lost.max(ward_lost);
                }
                Some(_) => {}
                None => {
                    self.potential_guard = self.potential_guard.max(guard_gained);
                    self.potential_ward_lost = self.potential_ward_lost.max(ward_lost);
                }
            }
        }
        Some((ward_lost, guard_gained, guard_dur_s))
    }
}

impl ModView<'_> {
    pub(super) fn kill_charges(
        self,
        skill: &str,
        flasks: &mut [FlaskReport],
        row: &mut BTreeMap<String, f64>,
    ) {
        let now = self.base(K::ItemChargesOnKill, T::NONE);
        let later = self.base(K::DelayedItemChargesOnKill, T::NONE);
        if now == 0. && later == 0. {
            return;
        }
        row.insert("base_charges_on_kill".into(), now);
        row.insert("base_charges_after_4s".into(), later);
        // One kill from empty, with no spending between the two grants.
        for item in flasks {
            let gain = (item.charge_gain_mult / 100.).max(0.);
            let cap = f64::from(item.max_charges);
            let initial = (now * gain).min(cap);
            item.kill_charges
                .insert(skill.into(), [initial, (later * gain).min(cap - initial)]);
        }
    }

    pub(crate) fn flask_recovery(self, tags: T) -> f64 {
        let mana = tags == T::FLASK | T::MANA;
        let regen = if mana && self.flag(FlagId::ManaRegenToManaFlask, T::NONE) {
            self.inc(K::ManaRegen, T::NONE).max(0.)
        } else {
            0.
        };
        self.mult_with_inc(K::FlaskRecovery, tags, regen)
    }
}

#[derive(Clone, Copy)]
struct MoreFactor(f64);

impl Default for MoreFactor {
    fn default() -> Self {
        Self(1.0)
    }
}

#[derive(Default)]
struct Rolls {
    count: usize,
    on_use: BTreeMap<String, f64>,
    rage_on_expiry: f64,
    chaos_recoup: f64,
    capacity: f64,
    cost: f64,
    bloodwell_seconds: f64,
    charges_per_life_pct: f64,
    charges_per_corpse: f64,
    charge_on_kill: f64,
    mana_overflow: bool,
    always_drinking: bool,
    low_bonus: f64,
    removed: f64,
    minion: f64,
    companion_life: bool,
    life_recoup: f64,
    rage_on_hit: f64,
    rage: f64,
    charge: T,
    restore: [f64; 2],
    from_flask: [f64; 2],
    no_mana: bool,
    uses_no_charges: bool,
    guard: f64,
    guard_slots: usize,
    ward_guard: [Option<f64>; 3],
    transfer: f64,
    share: f64,
    ward: f64,
    loss_without_ward: f64,
    retain: f64,
    gain: f64,
    generated: f64,
    duration: f64,
    recovery: f64,
    recovery_more: MoreFactor,
    rate: f64,
    instant: f64,
    trigger: Option<CharmEvent>,
}

pub(super) struct Equipped<'a> {
    pub(super) index: usize,
    pub(super) id: &'a str,
    pub(super) slot: SlotKind,
    pub(super) charm: Option<CharmSource>,
    base: FlaskProps,
    quality: u16,
    life_effect: LifeEffect,
    rolls: Rolls,
}

pub(super) fn has_always_drinking(items: &[Equipped<'_>]) -> bool {
    items
        .iter()
        .any(|f| f.rolls.always_drinking && f.life_effect != LifeEffect::Disabled)
}

pub(super) fn settle_all(
    items: Vec<Equipped<'_>>,
    p: ModView<'_>,
    event: Option<CharmEvent>,
    gate: &mut CoverageGate,
) -> Uses {
    let mut resource_counts = [0usize; 2];
    let mut charm_count = 0usize;
    for item in &items {
        if item.slot == SlotKind::Flask {
            resource_counts[usize::from(item.base.mana > 0)] += 1;
        } else if item.slot == SlotKind::Charm {
            charm_count += 1;
        }
    }
    let raw_drain = p.base(K::CharmManaDrainPct, T::CHARM);
    let charm_mana_drain = if super::is_pos_finite(raw_drain) {
        raw_drain
    } else {
        0.
    };
    if charm_mana_drain == 0.
        && p.entries(K::CharmManaDrainPct, T::CHARM)
            .any(|e| p.entry_value(e).is_some())
    {
        gate.unsupported.log(
            "charms",
            "drain_%_max_mana_to_activate_expended_charms",
            raw_drain,
            "invalid_flask_parameters",
        );
    }
    let mut uses = Uses::default();
    for item in items {
        item.settle(
            p,
            event,
            resource_counts,
            charm_count,
            charm_mana_drain,
            gate,
            &mut uses,
        );
    }
    uses.reports.sort_unstable_by_key(|f| f.base_index);
    uses
}

pub(super) fn apply_ambrosia(
    ambrosia: Option<(f64, f64)>,
    flasks: &[FlaskReport],
    pack: Option<&GamePack>,
    snap: &mut StatSnapshot,
    skill_use: &mut BTreeMap<String, f64>,
    gate: &mut CoverageGate,
) {
    let Some((consume_pct, gain_per_charge)) = ambrosia else {
        return;
    };
    let mana_flasks: Vec<_> = flasks
        .iter()
        .filter(|f| {
            f.charm_slot.is_none()
                && pack
                    .and_then(|p| p.base_item(&f.base_id))
                    .and_then(|b| b.flask)
                    .is_some_and(|p| p.mana > 0)
        })
        .collect();
    match mana_flasks.as_slice() {
        [mana] => {
            let consumed = (f64::from(mana.max_charges) * consume_pct / 100.0).floor();
            let extra = consumed * gain_per_charge;
            snap.ambrosia = extra;
            if consumed > 0. {
                skill_use.insert("ambrosia_charges_consumed".into(), consumed);
                skill_use.insert("ambrosia_extra_lightning_pct".into(), extra);
            }
        }
        [] => {}
        _ => {
            gate.unsupported.log0(
                "ambrosia",
                "consume_%_of_maximum_mana_flask_charges_on_skill_use",
                "ambiguous_flask_base",
            );
            gate.modeled_slots = gate.modeled_slots.saturating_sub(2);
        }
    }
}

pub(super) fn equipped<'a>(
    build: &'a BuildSpec,
    pack: Option<&GamePack>,
) -> (Vec<Equipped<'a>>, Vec<crate::UnsupportedEntry>) {
    let mut bases = BTreeMap::<_, (Vec<usize>, BTreeSet<_>)>::new();
    for (i, (slot, id)) in build.equipped_bases.iter().enumerate() {
        if matches!(slot, SlotKind::Flask | SlotKind::Charm) {
            bases.entry((*slot, id.as_str())).or_default().0.push(i);
        }
    }
    let mut occupied = BTreeMap::<_, usize>::new();
    for p in &build.packets {
        let key = (p.domain.slot(), p.provenance.entity_id.as_str());
        if let Some((_, sources)) = bases.get_mut(&key)
            && sources.insert(p.provenance.charm)
            && let Some(c) = p.provenance.charm
        {
            *occupied.entry(c.slot).or_default() += 1;
        }
    }
    let (mut items, mut conflicts) = (Vec::new(), Vec::new());
    for ((slot, id), (indices, mut sources)) in bases {
        let Some(base) = pack.and_then(|p| p.base_item(id)).and_then(|b| b.flask) else {
            continue;
        };
        if (slot == SlotKind::Charm) != (base.life == 0 && base.mana == 0) {
            continue;
        }
        if sources.is_empty() {
            sources.insert(None);
        }
        // Never distribute unlabelled local rolls across identical bases.
        if sources.len() != indices.len()
            || (indices.len() > 1 && sources.contains(&None))
            || sources.iter().flatten().any(|c| {
                slot != SlotKind::Charm || !(1..=6).contains(&c.slot) || occupied[&c.slot] != 1
            })
        {
            conflicts.log0(
                format!("base:{}:{id}", indices[0]),
                id,
                "ambiguous_flask_base",
            );
            continue;
        }
        for (index, charm) in indices.into_iter().zip(sources) {
            let quality = charm
                .map(|c| c.quality)
                .or_else(|| build.flask_quality.get(id).copied())
                .unwrap_or_default();
            items.push(Equipped {
                index,
                id,
                slot,
                base,
                quality,
                charm,
                life_effect: LifeEffect::Normal,
                rolls: Rolls::default(),
            });
        }
    }
    // Resolve flasks before any charms that read their recovery, regardless of slot order.
    items.sort_unstable_by_key(|item| item.slot == SlotKind::Charm);
    (items, conflicts)
}

struct ChargeTimings {
    max_charges: u32,
    charges_used: u32,
    uses_from_full: u32,
    gain: f64,
    charges_per_minute: f64,
    duration: f64,
    seconds: f64,
    quality: f64,
    blocked: bool,
    disabled: bool,
}

impl Equipped<'_> {
    fn charge_timings(&self, p: ModView<'_>, tags: T) -> ChargeTimings {
        let charm = self.slot == SlotKind::Charm;
        let r = &self.rolls;
        let rate = p.mult(K::FlaskRecoveryRate, tags);
        let factor = |pct: f64| (1.0 + pct / 100.0).max(0.0);
        let quality = factor(f64::from(self.quality));
        // Local and character charge costs are rounded at their own stages.
        let charges = |v: f64| {
            if (1.0..=f64::from(u32::MAX)).contains(&v) {
                (v + 1e-9).floor() as u32
            } else {
                0
            }
        };
        let max_charges = charges(f64::from(self.base.max_charges) * factor(r.capacity));
        let local = charges(f64::from(self.base.charges_used) * factor(r.cost));
        let charges_used = if r.bloodwell_seconds > 0. {
            max_charges
        } else if r.uses_no_charges {
            0
        } else {
            charges(f64::from(local) * p.mult(K::ChargesUsed, tags))
        };
        let blocked = self.life_effect != LifeEffect::Normal;
        let disabled = blocked || charm && p.flag(FlagId::CannotUseCharms, T::NONE);
        let uses_from_full = if disabled {
            0
        } else {
            max_charges.checked_div(charges_used).unwrap_or_default()
        };
        let gain = p.mult_with_inc(K::ChargesPerMinute, tags, r.gain);
        let charges_per_minute = (r.generated + p.base(K::ChargesPerMinute, tags)) * gain;
        let time = f64::from(self.base.duration_ms) / 1000.0;
        let local_time = if charm {
            time * quality * factor(r.duration)
        } else {
            time * factor(r.duration) / factor(r.rate)
        };
        let duration = p.mult(K::ItemDuration, tags);
        let seconds = (local_time * 10.0).round() / 10.0 * duration / rate;
        ChargeTimings {
            max_charges,
            charges_used,
            uses_from_full,
            gain,
            charges_per_minute,
            duration,
            seconds,
            quality,
            blocked,
            disabled,
        }
    }

    pub(super) fn is_usable_charm(&self, p: ModView<'_>) -> bool {
        if self.slot != SlotKind::Charm {
            return false;
        }
        let t = self.charge_timings(p, T::CHARM);
        let r = &self.rolls;
        if (!r.uses_no_charges && t.charges_used == 0)
            || t.max_charges == 0
            || !super::is_pos_finite(t.seconds)
            || !(t.gain * 100.0).is_finite()
            || !t.charges_per_minute.is_finite()
        {
            return false;
        }
        !t.disabled && (t.uses_from_full > 0 || (r.uses_no_charges && r.bloodwell_seconds == 0.))
    }

    #[allow(clippy::too_many_arguments)]
    fn settle(
        self,
        p: ModView<'_>,
        event: Option<CharmEvent>,
        resource_counts: [usize; 2],
        charm_count: usize,
        charm_mana_drain: f64,
        gate: &mut CoverageGate,
        uses: &mut Uses,
    ) {
        let snap = p.snap;
        let charm = self.slot == SlotKind::Charm;
        let (tags, low, clock) = if self.base.life > 0 {
            (
                T::FLASK | T::LIFE,
                ConditionKey::OnLowLife,
                V::SecondsSinceLifeFlaskUse,
            )
        } else {
            (
                T::FLASK | T::MANA,
                ConditionKey::OnLowMana,
                V::SecondsSinceManaFlaskUse,
            )
        };
        let tags = if charm { T::CHARM } else { tags };
        let ChargeTimings {
            max_charges,
            charges_used,
            uses_from_full,
            gain,
            charges_per_minute,
            duration,
            seconds,
            quality,
            blocked,
            disabled,
        } = self.charge_timings(p, tags);
        let Self {
            index,
            id,
            slot: _,
            charm: charm_src,
            base,
            quality: _,
            life_effect,
            rolls: r,
        } = self;
        let factor = |pct: f64| (1.0 + pct / 100.0).max(0.0);
        let instant_pct = if blocked {
            0.
        } else {
            (r.instant + p.base(K::FlaskInstantPct, tags)).clamp(0.0, 100.0)
        };
        let instant = instant_pct / 100.0;
        let over_time = duration * p.mult(K::RecoveryRate, tags);
        let amount = quality
            * factor(r.recovery)
            * r.recovery_more.0
            * (instant + (1.0 - instant) * over_time);
        let amount = amount
            * p.flask_recovery(tags)
            * if snap.has_cond(low) {
                factor(r.low_bonus)
            } else {
                1.
            };
        let life = f64::from(base.life) * amount;
        let mana = if r.no_mana {
            0.
        } else {
            f64::from(base.mana) * amount
        };
        if (!r.uses_no_charges && charges_used == 0)
            || max_charges == 0
            || !super::is_pos_finite(seconds)
            || ![life, mana, gain * 100.0, charges_per_minute]
                .into_iter()
                .all(f64::is_finite)
        {
            gate.unsupported
                .log0(format!("base:{index}:{id}"), id, "invalid_flask_parameters");
            gate.modeled_slots = gate.modeled_slots.saturating_sub(r.count);
            return;
        }
        let usable =
            !disabled && (uses_from_full > 0 || (r.uses_no_charges && r.bloodwell_seconds == 0.));
        let eff_end = if instant_pct == 100.0 { 0.0 } else { seconds };
        let ward_expiry = uses.settle_ward_expiry_guard(
            (index, id),
            r.ward_guard,
            (usable && !charm, resource_counts[0], eff_end),
            (snap, clock),
            gate,
        );
        let mut on_use = if usable { r.on_use } else { BTreeMap::new() };
        let mut put = |name: &str, value| {
            *on_use.entry(name.to_owned()).or_default() += value;
        };
        let (mut life, mut mana) = (life, mana);
        if !charm {
            uses.recovery[usize::from(base.mana > 0)].push(life + mana);
        } else if usable {
            if charm_mana_drain > 0. && snap.max_mana > 0. {
                put(
                    "expended_mana_cost",
                    snap.max_mana * (charm_mana_drain / 100.0),
                );
            }
            if charm_count >= 2 {
                let free_charm = p.base(K::FreeCharmChance, T::CHARM).clamp(0., 100.);
                if free_charm > 0. {
                    put("free_charm_chance_pct", free_charm);
                }
            }
            let effect = p.mult(K::CharmUtility, T::CHARM);
            if r.chaos_recoup > 0. {
                put("chaos_recoup_pct", r.chaos_recoup * effect);
            }
            [life, mana] = uses.charm_recovery((index, id), r.restore, r.from_flask, effect, gate);
            for tag in [T::POWER, T::FRENZY] {
                if r.charge.matches(tag, T::NONE) {
                    p.grant_charges(tag, 1., "per_trigger", &mut put);
                }
            }
        }
        if usable {
            if r.uses_no_charges {
                put("uses_no_charges", 1.);
                put("cooldown_seconds", 1.);
            }
            if r.charge_on_kill > 0. {
                put("charge_on_kill_pct", r.charge_on_kill.min(100.));
            }
            let room = (snap.max_rage - snap.var(V::Rage)).max(0.);
            if r.rage > 0. {
                put("rage_on_use", if charm { room } else { room.min(r.rage) });
            }
            if r.rage_on_expiry > 0. && snap.strength >= 200. {
                put("rage_on_expiry", room.min(r.rage_on_expiry));
            }
            if r.retain > 0. && uses_from_full > 0 {
                put(
                    "expected_uses_from_full",
                    f64::from(uses_from_full) / (1. - r.retain / 100.),
                );
            }
        }
        if !charm && usable {
            let recovery = (life + mana) / 100.;
            if r.minion > 0. {
                put("minion_life", recovery * r.minion);
            }
            if r.companion_life && life > 0. {
                put("companion_life", life);
            }
            if r.life_recoup > 0. {
                put("life_recoup_pct", r.life_recoup);
            }
            if r.rage_on_hit > 0. {
                put("rage_when_hit", r.rage_on_hit);
            }
            let resource_idx = usize::from(base.mana > 0);
            if let Some(guard) = uses.settle_guard(
                (index, id, resource_idx),
                (r.guard, r.guard_slots),
                recovery,
                resource_counts[resource_idx],
                (snap, clock),
                gate,
            ) {
                put("guard_4s", guard);
            }
            if let Some((ward_lost, guard_gained, guard_dur_s)) = ward_expiry {
                put("ward_lost_on_expiry", ward_lost);
                put("guard_on_expiry", guard_gained);
                put("guard_duration_seconds", guard_dur_s);
            }
            if r.ward > 0. {
                put("ward_recovered", snap.ward_recovery(life * r.ward / 100.));
            }
            if r.loss_without_ward > 0. {
                let loss = snap.max_life * r.loss_without_ward / 100.;
                put("life_loss_without_ward", loss);
                let active = snap.vars.get(&clock).map_or_else(
                    || snap.has_cond(ConditionKey::DuringManaFlask),
                    |_| snap.within(clock, seconds),
                );
                if snap.ward == 0. && active {
                    uses.life_loss += loss;
                }
            }
            if r.mana_overflow {
                let current = snap
                    .vars
                    .get(&V::CurrentMana)
                    .copied()
                    .unwrap_or(snap.max_mana);
                put(
                    "overflow_mana",
                    ((current + mana) - snap.max_mana).clamp(0., snap.max_mana.max(0.) * 0.5),
                );
            }
            if r.bloodwell_seconds > 0. {
                let bonus = f64::from(charges_used / 10);
                put("bloodwell_gain_pct", bonus);
                if snap.within(clock, r.bloodwell_seconds) {
                    uses.bloodwell = uses.bloodwell.max(bonus);
                }
            }
            if r.charges_per_life_pct > 0. && snap.max_life > 0. {
                let pct = (100. * snap.var(V::SkillLifeCost) / snap.max_life).floor();
                put(
                    "charges_from_skill",
                    (pct * gain * r.charges_per_life_pct).clamp(0., f64::from(max_charges)),
                );
            }
            if r.charges_per_corpse > 0. {
                put(
                    "charges_per_corpse",
                    (r.charges_per_corpse * gain).clamp(0., f64::from(max_charges)),
                );
            }
            let (other, removed) = if base.mana > 0 {
                (&mut life, "life_removed")
            } else {
                (&mut mana, "mana_removed")
            };
            *other += recovery * r.transfer.max(0.);
            if p.flag(FlagId::CrossFlaskRecovery, T::NONE) {
                if base.life > 0 && base.mana == 0 && !r.no_mana {
                    mana += life;
                } else if base.mana > 0 && base.life == 0 {
                    life += mana;
                }
            }
            if r.removed > 0. {
                put(removed, recovery * r.removed);
            }
        }
        if r.share > 0. && usable {
            let share = if snap.has_cond(ConditionKey::HasAllyInPresence) {
                r.share / 100.
            } else {
                0.
            };
            for (key, value) in [("ally_life", life), ("ally_mana", mana)] {
                if value > 0. {
                    put(key, value * share);
                }
            }
        }
        let continuous = if life_effect == LifeEffect::Constant {
            constant::recovery(p, snap, life / seconds, r.transfer, r.ward)
        } else {
            BTreeMap::new()
        };
        uses.reports.push(FlaskReport {
            base_index: index,
            charm_slot: charm_src.map(|c| c.slot),
            base_id: id.to_owned(),
            max_charges,
            charges_used: if blocked { 0 } else { charges_used },
            uses_from_full,
            charge_gain_mult: gain * 100.0,
            charges_per_minute,
            on_use,
            kill_charges: BTreeMap::new(),
            continuous,
            life: if blocked { 0. } else { life },
            mana,
            instant_pct,
            duration_seconds: if blocked {
                0.
            } else if r.bloodwell_seconds > 0. {
                r.bloodwell_seconds
            } else if instant_pct == 100.0 {
                0.0
            } else {
                seconds
            },
            trigger: r.trigger,
            triggered: usable && event.is_some() && event == r.trigger,
        });
    }
}
