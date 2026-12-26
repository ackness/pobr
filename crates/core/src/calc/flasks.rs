//! Per-item flask and charm settlement. Local rolls never enter the character's ModStore.
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::{BuildSpec, Survival, mod_store::ModView};
use crate::resolve::UnsupLog;
use crate::{
    CoverageGate, FlagId, FlaskProps, GamePack, ModKey as K, SlotKind, StatSlot, TagMask as T,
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
}

#[derive(Default)]
struct Rolls {
    count: usize,
    capacity: f64,
    cost: f64,
    consumes_all: bool,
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
    base: FlaskProps,
    quality: u16,
    rolls: Rolls,
}

pub(super) fn equipped<'a>(build: &'a BuildSpec, pack: Option<&GamePack>) -> Vec<Equipped<'a>> {
    let mut items = BTreeMap::new();
    for (index, (slot, id)) in build.equipped_bases.iter().enumerate() {
        if !matches!(slot, SlotKind::Flask | SlotKind::Charm) {
            continue;
        }
        let Some(base) = pack.and_then(|p| p.base_item(id)).and_then(|b| b.flask) else {
            continue;
        };
        if (*slot == SlotKind::Charm) != (base.life == 0 && base.mana == 0) {
            continue;
        }
        // A duplicated base ID cannot identify either copy. Resolution reports the conflict.
        items
            .entry(id)
            .and_modify(|item| *item = None)
            .or_insert_with(|| {
                Some(Equipped {
                    index,
                    id,
                    slot: *slot,
                    base,
                    quality: build.flask_quality.get(id).copied().unwrap_or_default(),
                    rolls: Rolls::default(),
                })
            });
    }
    let mut unique: Vec<_> = items.into_values().flatten().collect();
    unique.sort_unstable_by_key(|item| item.index);
    unique
}

impl Equipped<'_> {
    pub(super) fn bind(&mut self, slot: &StatSlot) -> bool {
        let r = &mut self.rolls;
        let v = slot.value;
        let charm = self.slot == SlotKind::Charm;
        match slot.stat_id.as_str() {
            // The charge cost is known, but Bloodwell's combat effect is still unsupported.
            "unique_local_flask_consumes_all_charges_on_use_to_grant_bloodwell_for_x_seconds"
                if !charm && v > 0.0 =>
            {
                r.consumes_all = true;
                return false;
            }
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
        s: &Survival,
        event: Option<CharmEvent>,
        gate: &mut CoverageGate,
    ) -> Option<FlaskReport> {
        let base = self.base;
        let r = self.rolls;
        let charm = self.slot == SlotKind::Charm;
        let (tags, rate) = if charm {
            (T::CHARM, 100.0)
        } else if base.life > 0 {
            (T::FLASK | T::LIFE, s.flask_life_recovery_rate_mult)
        } else {
            (T::FLASK | T::MANA, s.flask_mana_recovery_rate_mult)
        };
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
        let charges_used = if r.consumes_all {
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
        let seconds = (local_time * 10.0).round() / 10.0 * duration * 100.0 / rate;
        let instant_pct = (r.instant + p.base(K::FlaskInstantPct, tags)).clamp(0.0, 100.0);
        let instant = instant_pct / 100.0;
        let amount = quality * factor(r.recovery) * (instant + (1.0 - instant) * duration);
        let life = f64::from(base.life) * amount * s.flask_recovery_mult / 100.0;
        let mana = f64::from(base.mana) * amount * s.flask_mana_recovery_mult / 100.0;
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
            return None;
        }
        Some(FlaskReport {
            base_index: self.index,
            base_id: self.id.to_owned(),
            max_charges,
            charges_used,
            uses_from_full,
            charge_gain_mult: gain * 100.0,
            charges_per_minute,
            life,
            mana,
            instant_pct,
            duration_seconds: if instant_pct == 100.0 { 0.0 } else { seconds },
            trigger: r.trigger,
            triggered: uses_from_full > 0 && event.is_some() && event == r.trigger,
        })
    }
}
