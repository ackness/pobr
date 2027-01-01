//! Bind each roll to the flask or charm that can actually deliver it.
use super::{CharmEvent, Equipped, SlotKind, StatSlot, T};

// A single use can only remove an ailment listed for its resource. Random removal
// is a different mechanic and must not be interpreted as a guaranteed cleanse.
fn cleanse(id: &str, resource: &str) -> Option<String> {
    let (effect, pool) = id
        .strip_circumfix("remove_", "_flask_use")?
        .rsplit_once("_on_")?;
    let known = matches!(
        (pool, effect),
        ("life", "bleed" | "corrupted_blood" | "poison")
            | ("mana", "chill" | "shock" | "ignite" | "curse")
    );
    (known && pool == resource).then(|| format!("removes_{effect}"))
}

pub(in crate::calc) fn bind_use(
    items: &mut [Equipped<'_>],
    slot: &StatSlot,
    corpses: bool,
) -> bool {
    let (id, value) = (slot.stat_id.as_str(), slot.value);
    if id == "charms_%_chance_on_use_to_use_another_charm_without_consuming_charges" && value > 0. {
        if items.iter().filter(|f| f.slot == SlotKind::Charm).count() < 2 {
            return false;
        }
        for charm in items.iter_mut().filter(|f| f.slot == SlotKind::Charm) {
            charm.rolls.free_charm += value;
        }
        return true;
    }
    if id == "charms_%_chance_to_not_consume_charges" && value >= 0. {
        let mut used = false;
        for charm in items.iter_mut().filter(|f| f.slot == SlotKind::Charm) {
            if charm.rolls.retain + value < 100. {
                charm.rolls.retain += value;
                used = true;
            }
        }
        return used;
    }
    if !id.contains("flask") || value < 0. {
        return false;
    }
    if let Some(guard_resource) = match id {
        "using_mana_flask_grants_%_recovery_amount_as_guard_for_4s" => Some("mana"),
        "gain_%_of_total_life_recovery_as_guard_for_4_seconds_on_life_flask_use" => Some("life"),
        _ => None,
    } {
        for item in items.iter_mut().filter(|f| f.slot == SlotKind::Flask) {
            let resource = if item.base.life > 0 { "life" } else { "mana" };
            if resource == guard_resource {
                item.rolls.guard += value;
                item.rolls.guard_slots += 1;
            }
        }
        // Without a matching equipped flask, no flask use can occur and 0 Guard is granted.
        return true;
    }
    let on_corpse = id.strip_circumfix("gain_X_", "_flask_charges_on_using_corpse");
    let mut used = false;
    for item in items.iter_mut().filter(|f| f.slot == SlotKind::Flask) {
        let resource = if item.base.life > 0 { "life" } else { "mana" };
        let r = &mut item.rolls;
        match (id, resource) {
            _ if corpses && on_corpse == Some(resource) => r.charges_per_corpse += value,
            ("life_recovery_from_flasks_also_recovers_mana_%", "life")
            | ("mana_recovery_from_flasks_also_recovers_life_%", "mana") => r.transfer += value,
            ("life_recovery_from_flasks_also_recovers_ward_%", "life") => r.ward += value,
            ("life_recovery_from_flasks_applies_to_companions", "life") if value == 1. => {
                r.companion_life = true
            }
            ("rage_gained_on_life_flask_use", "life") => r.rage += value,
            ("gain_x_rage_on_life_flask_effect_ended_if_at_least_200_strength", "life") => {
                r.rage_on_expiry += value
            }
            ("recovery_from_flasks_applies_to_allies_in_presence_%", _) => r.share += value,
            ("flasks_%_chance_to_not_consume_charges", _) if r.retain + value < 100. => {
                r.retain += value
            }
            ("life_flask_effects_are_not_removed_at_full_life", "life") if value == 1. => {
                r.on_use.insert("does_not_queue".into(), 1.);
                r.on_use.insert("persists_at_full_life".into(), 1.);
            }
            _ if value == 1.
                && let Some(flag) = cleanse(id, resource) =>
            {
                r.on_use.insert(flag, 1.);
            }
            _ => continue,
        }
        used = true;
    }
    used
}

pub(super) const CROSS_RECOVERY: [&str; 2] = [
    "charm_recover_life_equal_to_x%_of_mana_flask_recovery_amount",
    "charm_recover_mana_equal_to_x%_of_life_flask_recovery_amount",
];

pub(super) const WARD_GUARD_STATS: [&str; 3] = [
    "local_unique_flask_lose_%_of_current_ward_when_flask_effect_ends",
    "local_unique_flask_gain_%_of_lost_ward_as_guard_when_flask_effect_ends",
    "local_unique_flask_lost_ward_gained_as_guard_duration_ms_when_flask_effect_ends",
];

impl Equipped<'_> {
    pub(in crate::calc) fn bind(&mut self, slot: &StatSlot) -> bool {
        let (id, v) = (slot.stat_id.as_str(), slot.value);
        let r = &mut self.rolls;
        let charm = self.slot == SlotKind::Charm;
        let (life, mana) = (self.base.life > 0, self.base.mana > 0);
        let resource = if life { "life" } else { "mana" };
        let local = |prefix: &str| !charm && id.strip_prefix(prefix) == Some(resource);
        match id {
            _ if life
                && v.is_finite()
                && v > 0.
                && let Some(i) = WARD_GUARD_STATS.iter().position(|&s| s == id)
                && r.ward_guard[i].is_none() =>
            {
                r.ward_guard[i] = Some(v);
            }
            _ if v == 1. && local("local_flask_effect_not_removed_at_full_") => {
                r.on_use.insert(format!("persists_at_full_{resource}"), 1.);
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
                if mana && v > 0. =>
            {
                r.bloodwell_seconds = v
            }
            "unique_local_flask_gain_x_charges_for_each_%_of_maximum_life_spent_on_upfront_skill_costs"
                if mana && v > 0. =>
            {
                r.charges_per_life_pct += v
            }
            "local_unique_flask_life_loss_%_per_minute_while_you_have_no_runic_ward_during_flask_effect"
                if mana && v > 0. =>
            {
                r.loss_without_ward += v / 60.
            }
            "local_unique_flask_mana_flask_recovery_can_overcap_mana_during_flask_effect"
                if mana && v == 1. =>
            {
                r.mana_overflow = true
            }
            "unique_local_flask_recovers_no_mana" if mana && v == 1. => r.no_mana = true,
            "unique_local_flask_uses_no_charges" if !charm && v == 1. => r.uses_no_charges = true,
            "local_flask_removes_%_of_life_recovery_from_mana_on_use" if life => r.removed += v,
            "local_flask_removes_%_of_mana_recovery_from_life_on_use" if mana => r.removed += v,
            _ if local("local_flask_amount_to_recover_+%_when_on_low_") => r.low_bonus += v,
            "local_flask_minion_heal_%" if life => r.minion += v,
            "charm_recover_X_life_when_used" if charm => r.restore[0] += v,
            "charm_recover_X_mana_when_used" if charm => r.restore[1] += v,
            "charm_x%_of_chaos_damage_from_hits_prevented_recouped_as_life_and_mana_during_effect"
                if charm && v > 0. =>
            {
                r.chaos_recoup += v
            }
            _ if charm
                && v > 0.
                && let Some(i) = CROSS_RECOVERY.iter().position(|&s| s == id) =>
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
            "local_%_chance_to_gain_flask_charge_on_kill" if v >= 0.0 => {
                r.charge_on_kill += v;
            }
            "local_charm_duration_+%" if charm => r.duration += v,
            "local_flask_duration_+%" if !charm => r.duration += v,
            "local_flask_damage_taken_goes_to_life_over_4_seconds_%_during_effect"
                if !charm && v > 0. =>
            {
                r.life_recoup += v
            }
            "local_flask_gain_x_rage_when_hit_during_effect" if !charm && v > 0. => {
                r.rage_on_hit += v
            }
            "local_flask_no_inherent_rage_loss_during_effect" if !charm && v == 1. => {
                r.on_use.insert("no_inherent_rage_loss".into(), 1.);
            }
            "local_flask_amount_to_recover_+%" if !charm => r.recovery += v,
            "local_flask_life_to_recover_+%" if life => r.recovery += v,
            "local_flask_mana_to_recover_+%" if mana => r.recovery += v,
            "local_flask_life_to_recover_+%_final" if life => {
                r.recovery_more.0 *= (1.0 + v / 100.0).max(0.0);
            }
            "local_flask_always_drinking" if !charm && v == 1.0 => {
                r.always_drinking = true;
            }
            "local_flask_recovery_speed_+%" if !charm => r.rate += v,
            "local_flask_recovery_amount_%_to_recover_instantly" if !charm => r.instant += v,
            "local_flask_recovers_instantly" if !charm && v == 1.0 => r.instant = 100.0,
            _ if charm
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
