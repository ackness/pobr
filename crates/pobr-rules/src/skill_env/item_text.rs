//! Item-local defence calculation and compatibility exports for item text helpers.

use pobr_data::{catalog::ArmourBaseStats, item::Item};

use super::lookup::ArmourBaseLookup;

pub use pobr_item::local::{
    clean_item_text, contains_ascii_ci, first_kept_char, is_local_spirit_mod, is_weapon_local_mod,
    item_local_ward_flat, item_local_ward_inc, item_per_level_defence,
    item_per_level_defence_at_level, parse_adds_physical, parse_adds_with_suffix,
    parse_has_per_level_defence, parse_has_per_level_defence_step, parse_local_block_chance,
    parse_local_defence_flat, parse_local_defence_inc, parse_local_reload_speed,
    parse_local_ward_flat, parse_local_ward_inc, parse_weapon_local_crit,
    weapon_has_no_physical_damage, weapon_local_attack_speed, weapon_local_phys_adds,
    weapon_local_phys_inc, weapon_local_reload_speed, weapon_mod_texts,
};

/// An item's local `[armour, evasion, energy_shield]`, before global modifiers.
/// Known bases are recomputed from base + local flat, then local increases and
/// quality, rounded to whole points. Displayed values are a fallback for unknown
/// bases. Per-level defence is scaled locally and added at the player's `level`.
/// Returns `None` when the item has no base, displayed or per-level defences.
pub fn item_local_defences(
    item: &Item,
    data: &dyn ArmourBaseLookup,
    level: u32,
) -> Option<[f64; 3]> {
    item_local_defences_from_base(item, data.armour_base_for_item(item), level)
}

/// Computes local defences for an individual base candidate.
pub fn item_local_defences_from_base(
    item: &Item,
    base_default: Option<&ArmourBaseStats>,
    level: u32,
) -> Option<[f64; 3]> {
    let rolled = &item.rolled_defence;
    // Per-level modifiers can give an item defences even without a known base
    // or a displayed value (e.g. Pain Caress, Fists of Stone).
    let mut per_level_rate = [0.0; 3];
    let mut per_level_at_level = [0.0; 3];
    let mut local_pct = [0.0; 3];
    let mut local_flat = [0.0; 3];
    for text in weapon_mod_texts(item) {
        let clean = clean_item_text(text);
        if let Some((per, step)) = parse_has_per_level_defence_step(&clean) {
            let denom = f64::from(step);
            let steps = f64::from(level / step);
            for i in 0..3 {
                per_level_rate[i] += per[i] / denom;
                per_level_at_level[i] += per[i] * steps;
            }
        }
        if let Some(inc) = parse_local_defence_inc(&clean) {
            for i in 0..3 {
                local_pct[i] += inc[i];
            }
        }
        if let Some(flat) = parse_local_defence_flat(&clean) {
            for i in 0..3 {
                local_flat[i] += flat[i];
            }
        }
    }
    let has_per_level = per_level_rate.iter().any(|&v| v > 0.0);
    if base_default.is_none()
        && rolled.armour.is_none()
        && rolled.evasion.is_none()
        && rolled.energy_shield.is_none()
        && !has_per_level
    {
        return None;
    }
    let quality_pct = f64::from(item.quality);
    let entries = [
        (rolled.armour, base_default.map(|a| a.armour)),
        (rolled.evasion, base_default.map(|a| a.evasion)),
        (rolled.energy_shield, base_default.map(|a| a.energy_shield)),
    ];
    let mut out = [0.0; 3];
    for (idx, (rolled_val, default_val)) in entries.into_iter().enumerate() {
        let base = f64::from(default_val.unwrap_or(0)) + local_flat[idx];
        let recompute = if base <= 0.0 {
            0.0
        } else {
            base * (1.0 + local_pct[idx] / 100.0) * (1.0 + quality_pct / 100.0)
        };
        // Displayed values can predate the current base data or rune edits.
        // Recompute and round known bases; retain the display for unknown bases.
        out[idx] = if default_val.is_some() {
            recompute.round()
        } else {
            rolled_val.unwrap_or(recompute)
        };
        // Per-level defence shares the item's local increases and quality.
        if per_level_at_level[idx] > 0.0 {
            out[idx] += per_level_at_level[idx]
                * (1.0 + local_pct[idx] / 100.0)
                * (1.0 + quality_pct / 100.0);
        }
    }
    Some(out)
}

/// A shield's local block chance (`floor((base + added) * (1 + inc / 100))`),
/// or `None` when the item's base has no positive block chance or the result is 0.
pub fn item_local_block_chance(item: &Item, data: &dyn ArmourBaseLookup) -> Option<f64> {
    let base_block = data
        .armour_base_for_item(item)
        .and_then(|a| a.block_chance)
        .filter(|&b| b > 0.0)?;
    let (mut added, mut inc) = (0.0, 0.0);
    for text in weapon_mod_texts(item) {
        match parse_local_block_chance(&clean_item_text(text)) {
            Some((pobr_data::modifier::ModType::Base, v)) => added += v,
            Some((_, v)) => inc += v,
            None => {}
        }
    }
    let block = ((base_block + added) * (1.0 + inc / 100.0)).floor();
    (block > 0.0).then_some(block)
}
