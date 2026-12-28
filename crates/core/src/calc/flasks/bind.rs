//! Bind each roll to the flask or charm that can actually deliver it.
use super::{CharmEvent, Equipped, SlotKind, StatSlot, T};

// These effects need an actual recovery amount or use count, unlike character multipliers.
pub(in crate::calc) fn bind_use(
    items: &mut [Equipped<'_>],
    slot: &StatSlot,
    targets_corpses: bool,
) -> bool {
    if slot.stat_id == "charms_%_chance_on_use_to_use_another_charm_without_consuming_charges"
        && slot.value > 0.
    {
        if items
            .iter()
            .filter(|f| f.slot == SlotKind::Charm)
            .nth(1)
            .is_none()
        {
            return false;
        }
        for charm in items.iter_mut().filter(|f| f.slot == SlotKind::Charm) {
            charm.rolls.free_charm += slot.value;
        }
        return true;
    }
    if !slot.stat_id.contains("flask") || slot.value < 0. {
        return false;
    }
    let mut used = false;
    for item in items.iter_mut().filter(|f| f.slot == SlotKind::Flask) {
        let r = &mut item.rolls;
        let key = (slot.stat_id.as_str(), item.base.life > 0);
        let dst = match key {
            ("gain_X_life_flask_charges_on_using_corpse", true)
            | ("gain_X_mana_flask_charges_on_using_corpse", false)
                if targets_corpses =>
            {
                &mut r.charges_per_corpse
            }
            ("using_mana_flask_grants_%_recovery_amount_as_guard_for_4s", false)
            | ("gain_%_of_total_life_recovery_as_guard_for_4_seconds_on_life_flask_use", true) => {
                &mut r.guard
            }
            ("life_recovery_from_flasks_also_recovers_mana_%", true)
            | ("mana_recovery_from_flasks_also_recovers_life_%", false) => &mut r.transfer,
            ("life_recovery_from_flasks_also_recovers_ward_%", true) => &mut r.ward,
            ("rage_gained_on_life_flask_use", true) => &mut r.rage,
            ("gain_x_rage_on_life_flask_effect_ended_if_at_least_200_strength", true) => {
                &mut r.rage_on_expiry
            }
            ("recovery_from_flasks_applies_to_allies_in_presence_%", _) => &mut r.share,
            ("flasks_%_chance_to_not_consume_charges", _) if r.retain + slot.value < 100. => {
                &mut r.retain
            }
            _ if slot.value == 1. => {
                let flag = match key {
                    ("remove_bleed_on_life_flask_use", true) => "removes_bleed",
                    ("remove_corrupted_blood_on_life_flask_use", true) => "removes_corrupted_blood",
                    ("remove_poison_on_life_flask_use", true) => "removes_poison",
                    ("remove_chill_on_mana_flask_use", false) => "removes_chill",
                    ("remove_shock_on_mana_flask_use", false) => "removes_shock",
                    ("remove_ignite_on_mana_flask_use", false) => "removes_ignite",
                    ("remove_curse_on_mana_flask_use", false) => "removes_curse",
                    ("life_flask_effects_are_not_removed_at_full_life", true) => {
                        r.on_use.insert("does_not_queue".into(), 1.);
                        "persists_at_full_life"
                    }
                    _ => continue,
                };
                r.on_use.insert(flag.into(), 1.);
                used = true;
                continue;
            }
            _ => continue,
        };
        *dst += slot.value;
        used = true;
    }
    used
}

pub(super) const CROSS_RECOVERY: [&str; 2] = [
    "charm_recover_life_equal_to_x%_of_mana_flask_recovery_amount",
    "charm_recover_mana_equal_to_x%_of_life_flask_recovery_amount",
];

impl Equipped<'_> {
    pub(in crate::calc) fn bind_group(&mut self, slots: &[StatSlot]) -> &'static [&'static str] {
        use crate::plugins::flasks::WardGuard;
        if self.base.life > 0
            && self.rolls.expiry.is_none()
            && let Some(grant) = WardGuard::read(slots)
        {
            self.rolls.expiry = Some(grant);
            self.rolls.count += WardGuard::STATS.len();
            return &WardGuard::STATS;
        }
        &[]
    }

    pub(in crate::calc) fn bind(&mut self, slot: &StatSlot) -> bool {
        let r = &mut self.rolls;
        let v = slot.value;
        let charm = self.slot == SlotKind::Charm;
        match slot.stat_id.as_str() {
            "local_flask_effect_not_removed_at_full_life" if self.base.life > 0 && v == 1. => {
                r.on_use.insert("persists_at_full_life".into(), 1.);
            }
            "local_flask_effect_not_removed_at_full_mana" if self.base.mana > 0 && v == 1. => {
                r.on_use.insert("persists_at_full_mana".into(), 1.);
            }
            "local_flask_cannot_be_used_manually" if !charm && v == 1. => {
                r.on_use.insert("cannot_use_manually".into(), 1.);
            }
            "local_flask_use_on_perfect_timing" if !charm && v == 1. => {
                r.on_use.insert("used_on_perfect_timing".into(), 1.);
            }
            "local_flask_grant_perfect_timing_window_+%_during_flask_effect"
                if !charm && v > 0. =>
            {
                *r.on_use
                    .entry("perfect_timing_window_mult".into())
                    .or_insert(100.) += v;
            }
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
}
