//! Per-item flask and charm settlement. Local rolls never enter the character's ModStore.
use crate::types::CharmSource;
use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::{BuildSpec, StatSnapshot, mod_store::ModView};
use crate::resolve::UnsupLog;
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
        Some(match id {
            "local_flask_use_on_affected_by_freeze" => Self::Freeze,
            "local_flask_use_on_affected_by_bleed" => Self::Bleed,
            "local_flask_use_on_affected_by_poison" => Self::Poison,
            "local_flask_use_on_affected_by_ignite" => Self::Ignite,
            "local_flask_use_on_affected_by_shock" => Self::Shock,
            "local_flask_use_on_stunned" => Self::Stun,
            "local_flask_use_on_affected_by_slow" => Self::Slow,
            "local_flask_use_on_fire_damage_taken" => Self::FireHit,
            "local_flask_use_on_cold_damage_taken" => Self::ColdHit,
            "local_flask_use_on_lightning_damage_taken" => Self::LightningHit,
            "local_flask_use_on_chaos_damage_taken" => Self::ChaosHit,
            "local_flask_use_on_killing_rare_or_unique_enemy" => Self::RareOrUniqueKill,
            "local_charm_trigger_when_cursed" => Self::Curse,
            _ => return None,
        })
    }
}

/// A single use, starting full. This does not assume any uptime in the damage calculation.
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
}

#[derive(Default)]
pub(super) struct Uses {
    pub reports: Vec<FlaskReport>,
    // Primary recovery only, before transfers to other resources.
    recovery: [Vec<f64>; 2],
    pub guard: f64,
    pub bloodwell: f64,
    pub life_loss: f64,
}

impl ModView<'_> {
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

#[derive(Default)]
struct Rolls {
    count: usize,
    capacity: f64,
    cost: f64,
    bloodwell_seconds: f64,
    charges_per_life_pct: f64,
    mana_overflow: bool,
    low_bonus: f64,
    removed: f64,
    minion: f64,
    rage: f64,
    charge: T,
    restore: [f64; 2],
    from_flask: [f64; 2],
    no_mana: bool,
    guard: f64,
    transfer: f64,
    share: f64,
    ward: f64,
    loss_without_ward: f64,
    retain: f64,
    gain: f64,
    generated: f64,
    duration: f64,
    recovery: f64,
    rate: f64,
    instant: f64,
    trigger: Option<CharmEvent>,
}

pub(super) struct Equipped<'a> {
    index: usize,
    pub(super) id: &'a str,
    pub(super) slot: SlotKind,
    pub(super) charm: Option<CharmSource>,
    base: FlaskProps,
    quality: u16,
    rolls: Rolls,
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
                rolls: Rolls::default(),
            });
        }
    }
    // Resolve flasks before any charms that read their recovery, regardless of slot order.
    items.sort_unstable_by_key(|item| item.slot == SlotKind::Charm);
    (items, conflicts)
}

// These effects need an actual recovery amount or use count, unlike character multipliers.
pub(super) fn bind_use(items: &mut [Equipped<'_>], slot: &StatSlot) -> bool {
    if !slot.stat_id.contains("flask") || slot.value < 0. {
        return false;
    }
    let mut used = false;
    for item in items.iter_mut().filter(|f| f.slot == SlotKind::Flask) {
        let r = &mut item.rolls;
        let dst = match (slot.stat_id.as_str(), item.base.life > 0) {
            ("using_mana_flask_grants_%_recovery_amount_as_guard_for_4s", false)
            | ("gain_%_of_total_life_recovery_as_guard_for_4_seconds_on_life_flask_use", true) => {
                &mut r.guard
            }
            ("life_recovery_from_flasks_also_recovers_mana_%", true)
            | ("mana_recovery_from_flasks_also_recovers_life_%", false) => &mut r.transfer,
            ("life_recovery_from_flasks_also_recovers_ward_%", true) => &mut r.ward,
            ("rage_gained_on_life_flask_use", true) => &mut r.rage,
            ("recovery_from_flasks_applies_to_allies_in_presence_%", _) => &mut r.share,
            ("flasks_%_chance_to_not_consume_charges", _) if r.retain + slot.value < 100. => {
                &mut r.retain
            }
            _ => continue,
        };
        *dst += slot.value;
        used = true;
    }
    used
}

const CROSS_RECOVERY: [&str; 2] = [
    "charm_recover_life_equal_to_x%_of_mana_flask_recovery_amount",
    "charm_recover_mana_equal_to_x%_of_life_flask_recovery_amount",
];

impl Equipped<'_> {
    pub(super) fn bind(&mut self, slot: &StatSlot) -> bool {
        let r = &mut self.rolls;
        let v = slot.value;
        let charm = self.slot == SlotKind::Charm;
        match slot.stat_id.as_str() {
            "unique_local_flask_consumes_all_charges_on_use_to_grant_bloodwell_for_x_seconds"
                if self.base.mana > 0 && v > 0. =>
            {
                r.bloodwell_seconds = v
            }
            "unique_local_flask_gain_x_charges_for_each_%_of_maximum_life_spent_on_upfront_skill_costs"
                if self.base.mana > 0 && v > 0. =>
            {
                r.charges_per_life_pct += v
            }
            "local_unique_flask_life_loss_%_per_minute_while_you_have_no_runic_ward_during_flask_effect"
                if self.base.mana > 0 && v > 0. =>
            {
                r.loss_without_ward += v / 60.
            }
            "local_unique_flask_mana_flask_recovery_can_overcap_mana_during_flask_effect"
                if self.base.mana > 0 && v == 1. =>
            {
                r.mana_overflow = true
            }
            "unique_local_flask_recovers_no_mana" if self.base.mana > 0 && v == 1. => {
                r.no_mana = true
            }
            "local_flask_removes_%_of_life_recovery_from_mana_on_use" if self.base.life > 0 => {
                r.removed += v
            }
            "local_flask_removes_%_of_mana_recovery_from_life_on_use" if self.base.mana > 0 => {
                r.removed += v
            }
            "local_flask_amount_to_recover_+%_when_on_low_life" if self.base.life > 0 => {
                r.low_bonus += v
            }
            "local_flask_amount_to_recover_+%_when_on_low_mana" if self.base.mana > 0 => {
                r.low_bonus += v
            }
            "local_flask_minion_heal_%" if self.base.life > 0 => r.minion += v,
            "charm_recover_X_life_when_used" if charm => r.restore[0] += v,
            "charm_recover_X_mana_when_used" if charm => r.restore[1] += v,
            id if charm
                && let Some(i) = CROSS_RECOVERY.iter().position(|&s| s == id)
                && v > 0. =>
            {
                r.from_flask[i] += v
            }
            "charm_grants_up_to_your_maximum_rage_when_used" if charm && v == 1. => r.rage = v,
            "charm_grants_frenzy_charge_when_used" if charm && v == 1. => r.charge |= T::FRENZY,
            "charm_grants_power_charge_when_used" if charm && v == 1. => r.charge |= T::POWER,
            "local_max_charges_+%" => r.capacity += v,
            "local_charges_used_+%" => r.cost += v,
            "local_charges_added_+%" => r.gain += v,
            "local_flask_gain_X_charges_every_minute" if v >= 0.0 => r.generated += v,
            "local_charm_duration_+%" if charm => r.duration += v,
            "local_flask_amount_to_recover_+%" if !charm => r.recovery += v,
            "local_flask_recovery_speed_+%" if !charm => r.rate += v,
            "local_flask_recovery_amount_%_to_recover_instantly" if !charm => r.instant += v,
            "local_flask_recovers_instantly" if !charm && v == 1.0 => r.instant = 100.0,
            id if charm
                && v == 1.0
                && let Some(event) = CharmEvent::from_stat(id) =>
            {
                if r.trigger.is_some_and(|prev| prev != event) {
                    return false;
                }
                r.trigger = Some(event);
            }
            _ => return false,
        }
        r.count += 1;
        true
    }

    pub(super) fn settle(
        self,
        p: ModView<'_>,
        snap: &StatSnapshot,
        event: Option<CharmEvent>,
        gate: &mut CoverageGate,
        uses: &mut Uses,
    ) {
        let base = self.base;
        let r = self.rolls;
        let charm = self.slot == SlotKind::Charm;
        let (tags, low, clock) = if base.life > 0 {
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
        let max_charges = charges(f64::from(base.max_charges) * factor(r.capacity));
        let local = charges(f64::from(base.charges_used) * factor(r.cost));
        let charges_used = if r.bloodwell_seconds > 0. {
            max_charges
        } else {
            charges(f64::from(local) * p.mult(K::ChargesUsed, tags))
        };
        let disabled = charm && p.flag(FlagId::CannotUseCharms, T::NONE);
        let uses_from_full = if disabled {
            0
        } else {
            max_charges.checked_div(charges_used).unwrap_or_default()
        };
        let gain = p.mult_with_inc(K::ChargesPerMinute, tags, r.gain);
        let charges_per_minute = (r.generated + p.base(K::ChargesPerMinute, tags)) * gain;
        let time = f64::from(base.duration_ms) / 1000.0;
        let local_time = if charm {
            time * quality * factor(r.duration)
        } else {
            time / factor(r.rate)
        };
        let duration = p.mult(K::ItemDuration, tags);
        let seconds = (local_time * 10.0).round() / 10.0 * duration / rate;
        let instant_pct = (r.instant + p.base(K::FlaskInstantPct, tags)).clamp(0.0, 100.0);
        let instant = instant_pct / 100.0;
        let over_time = duration * p.mult(K::RecoveryRate, tags);
        let amount = quality * factor(r.recovery) * (instant + (1.0 - instant) * over_time);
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
        if charges_used == 0
            || max_charges == 0
            || !seconds.is_finite()
            || seconds <= 0.0
            || ![life, mana, gain * 100.0, charges_per_minute]
                .into_iter()
                .all(f64::is_finite)
        {
            gate.unsupported.log0(
                format!("base:{}:{}", self.index, self.id),
                self.id,
                "invalid_flask_parameters",
            );
            gate.modeled_slots = gate.modeled_slots.saturating_sub(r.count);
            return;
        }
        let mut on_use = BTreeMap::new();
        let mut put = |name: &str, value| {
            *on_use.entry(name.to_owned()).or_default() += value;
        };
        let (mut life, mut mana) = (life, mana);
        if !charm {
            uses.recovery[usize::from(base.mana > 0)].push(life + mana);
        } else if uses_from_full > 0 {
            let effect = p.mult(K::CharmUtility, T::CHARM);
            for (i, dst) in [&mut life, &mut mana].into_iter().enumerate() {
                *dst = r.restore[i] * effect;
                let pct = r.from_flask[i];
                if pct <= 0. {
                    continue;
                }
                let reason = match uses.recovery[1 - i].as_slice() {
                    [amount] => {
                        *dst += amount * pct * effect / 100.;
                        continue;
                    }
                    [] => "missing_flask_source",
                    _ => "ambiguous_flask_base",
                };
                let source = format!("base:{}:{}", self.index, self.id);
                gate.unsupported.log(source, CROSS_RECOVERY[i], pct, reason);
                gate.modeled_slots = gate.modeled_slots.saturating_sub(1);
            }
            for tag in [T::POWER, T::FRENZY] {
                if r.charge.matches(tag, T::NONE) {
                    p.grant_charges(tag, 1., "per_trigger", &mut put);
                }
            }
        }
        if uses_from_full > 0 && r.rage > 0. {
            let room = snap.max_rage - snap.var(V::Rage);
            put("rage_on_use", if charm { room } else { room.min(r.rage) });
        }
        if !charm && uses_from_full > 0 {
            let recovery = (life + mana) / 100.;
            if r.minion > 0. {
                put("minion_life", recovery * r.minion);
            }
            let guard = recovery * r.guard.max(0.);
            if guard > 0. {
                put("guard_4s", guard);
                if snap.within(clock, 4.) {
                    uses.guard = uses.guard.max(guard);
                }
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
                let current = snap.max_mana * (1. - snap.var(V::MissingManaPct) / 100.);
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
            if r.retain > 0. {
                put(
                    "expected_uses_from_full",
                    f64::from(uses_from_full) / (1. - r.retain / 100.),
                );
            }
            let (other, removed) = if base.mana > 0 {
                (&mut life, "life_removed")
            } else {
                (&mut mana, "mana_removed")
            };
            *other += recovery * r.transfer.max(0.);
            if r.removed > 0. {
                put(removed, recovery * r.removed);
            }
        }
        if r.share > 0. && uses_from_full > 0 {
            let present = snap.has_cond(ConditionKey::HasAllyInPresence);
            for (key, value) in [("ally_life", life), ("ally_mana", mana)] {
                if value > 0. {
                    put(key, if present { value * r.share / 100. } else { 0. });
                }
            }
        }
        uses.reports.push(FlaskReport {
            base_index: self.index,
            charm_slot: self.charm.map(|c| c.slot),
            base_id: self.id.to_owned(),
            max_charges,
            charges_used,
            uses_from_full,
            charge_gain_mult: gain * 100.0,
            charges_per_minute,
            on_use,
            life,
            mana,
            instant_pct,
            duration_seconds: if r.bloodwell_seconds > 0. {
                r.bloodwell_seconds
            } else if instant_pct == 100.0 {
                0.0
            } else {
                seconds
            },
            trigger: r.trigger,
            triggered: uses_from_full > 0 && event.is_some() && event == r.trigger,
        });
    }
}
