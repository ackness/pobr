//! Pure hit-stage arithmetic: `[min, max]` weapon settlement, PoE2 two-phase damage conversion,
//! non-recursive gain-as-extra, Lucky damage expectation, PoE2 accuracy hit chance, and
//! zero-floored resistance penetration.

/// Split conversion and gain-as-extra tables collected for one hit context.
///
/// Phase 1 (`skill`) converts from the original hit base vector.
/// Phase 2 (`global`) converts from the post-skill intermediate vector.
/// Gains apply once from the post-conversion vector (never recursively).
#[derive(Debug, Clone, Default)]
pub(crate) struct ConversionTable {
    pub skill: [[f64; 5]; 5],
    pub global: [[f64; 5]; 5],
    pub gains: [[f64; 5]; 5],
    pub gain_all_as: [f64; 5],
    pub gain_as_cold_instead: bool,
}

/// Output of resolving a single 5-element hit prior to action-rate multiplication.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ResolvedHit {
    pub avg_hit: f64,
    /// Scaled pre-mitigation per-type average damage indexed by `DamageType::idx()`.
    pub damaging_hit: [f64; 5],
    pub crit_chance: f64,
    pub crit_mult: f64,
}

/// Settles one weapon's local base `[min, max]` damage prior to cross-actor snapshots.
///
/// Local flat added physical applies before local `% increased physical damage` and quality.
/// When `no_phys` is set, weapon base physical and local added physical are zeroed while global
/// added attack physical and all non-physical flats remain.
#[allow(clippy::too_many_arguments)]
pub(crate) fn settle_weapon_base(
    base_phys_min: f64,
    base_phys_max: f64,
    local_add_min: [f64; 5],
    local_add_max: [f64; 5],
    local_phys_inc_pct: f64,
    quality_pct: f64,
    no_phys: bool,
    global_add_min: [f64; 5],
    global_add_max: [f64; 5],
) -> (f64, [f64; 5], [f64; 5]) {
    let mult = (1.0 + local_phys_inc_pct / 100.0).max(0.0) * (1.0 + quality_pct.max(0.0) / 100.0);
    let (wp_phys_min, wp_phys_max) = if no_phys {
        (0.0, 0.0)
    } else {
        (
            (base_phys_min + local_add_min[0]).max(0.0) * mult,
            (base_phys_max + local_add_max[0]).max(0.0) * mult,
        )
    };
    let settled_weapon_phys = (wp_phys_min + wp_phys_max) * 0.5;
    let mut min_by_elem = [0.0_f64; 5];
    let mut max_by_elem = [0.0_f64; 5];
    min_by_elem[0] = wp_phys_min + global_add_min[0];
    max_by_elem[0] = wp_phys_max + global_add_max[0];
    for i in 1..5 {
        min_by_elem[i] = local_add_min[i] + global_add_min[i];
        max_by_elem[i] = local_add_max[i] + global_add_max[i];
    }
    (settled_weapon_phys, min_by_elem, max_by_elem)
}

/// Runs a single simultaneous conversion phase reading strictly from `input`
/// (preventing intra-phase chaining and conversion loops).
/// Per-source outgoing conversions exceeding 100% are proportionally normalized.
pub(crate) fn apply_conversion_phase(input: [f64; 5], matrix: &[[f64; 5]; 5]) -> [f64; 5] {
    let mut out = [0.0_f64; 5];
    for (src, &amt) in input.iter().enumerate() {
        if amt <= 0.0 {
            continue;
        }
        let conv_sum: f64 = matrix[src]
            .iter()
            .enumerate()
            .filter(|&(dst, &pct)| dst != src && pct > 0.0)
            .map(|(_, &pct)| pct)
            .sum();
        if conv_sum <= 0.0 {
            out[src] += amt;
            continue;
        }
        let scale = if conv_sum > 100.0 {
            100.0 / conv_sum
        } else {
            1.0
        };
        let mut moved = 0.0_f64;
        for (dst, &pct) in matrix[src].iter().enumerate() {
            if dst != src && pct > 0.0 {
                let delta = amt * (pct * scale / 100.0);
                out[dst] += delta;
                moved += delta;
            }
        }
        out[src] += (amt - moved).max(0.0);
    }
    out
}

/// Applies PoE2 two-phase damage conversion followed by a single non-recursive
/// gain-as-extra pass over the post-conversion vector.
pub(crate) fn apply_conversion_and_gain(base: [f64; 5], table: &ConversionTable) -> [f64; 5] {
    let after_skill = apply_conversion_phase(base, &table.skill);
    let after_conv = apply_conversion_phase(after_skill, &table.global);
    let mut final_base = after_conv;

    for (src, &amt) in after_conv.iter().enumerate() {
        if amt <= 0.0 {
            continue;
        }
        for dst in 0..5 {
            let g_pct = table.gains[src][dst] + table.gain_all_as[dst];
            if g_pct > 0.0 {
                let target_dst = if table.gain_as_cold_instead { 2 } else { dst };
                final_base[target_dst] += amt * (g_pct / 100.0);
            }
        }
    }
    final_base
}

/// Expected roll over `[min, max]`: `(min + max) / 2` normally, `(min + 2 * max) / 3` when Lucky.
pub(crate) fn expected_roll(min: f64, max: f64, lucky: bool) -> f64 {
    let lo = min.min(max).max(0.0);
    let hi = min.max(max).max(0.0);
    if lucky {
        (lo + 2.0 * hi) / 3.0
    } else {
        (lo + hi) * 0.5
    }
}

/// PoE2 offensive-side attack hit chance (`acc * 1.25 / (acc + eva * 0.3)` clamped to `[0.05, 1.0]`).
/// Returns `1.0` when `always_hit` is true or enemy evasion is absent/zero.
pub(crate) fn poe2_hit_chance(accuracy: f64, enemy_evasion: Option<f64>, always_hit: bool) -> f64 {
    if always_hit {
        return 1.0;
    }
    let Some(eva) = enemy_evasion else {
        return 1.0;
    };
    if eva <= 0.0 {
        return 1.0;
    }
    if accuracy <= 0.0 {
        return 0.05;
    }
    let raw = accuracy * 1.25 / (accuracy + eva * 0.3);
    let clamped = raw.clamp(0.05, 1.0);
    if clamped > 0.9999 {
        1.0
    } else {
        (clamped * 100.0).round() / 100.0
    }
}

/// Applies PoE2 resistance penetration with the standard zero floor:
/// enemy resistance is clamped to `[-200, 90]` first; penetration lowers it only
/// when above `0` and never pushes it below `0`.
pub(crate) fn apply_penetration(resist: f64, pen: f64) -> f64 {
    let r = resist.clamp(-200.0, 90.0);
    if r > 0.0 {
        (r - pen.max(0.0)).max(0.0)
    } else {
        r
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calc::{BuildSpec, ScenarioInput, WeaponSpec, evaluate_pipeline};
    use crate::rules_items::build_default_registry;
    use crate::types::{
        Provenance, SlotKind, SourceDomain, SourceInstanceId, SourcePacket, StatSlot,
    };

    fn approx(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-9, "expected {b}, got {a}");
    }

    #[test]
    fn hand_hit_damaging_hit_is_pre_mitigation_and_crit_scaled() {
        let reg = build_default_registry().unwrap();
        let build = BuildSpec {
            weapons: vec![WeaponSpec {
                slot: SlotKind::WeaponMain,
                base_phys_min: 100.0,
                base_phys_max: 100.0,
                base_aps: 1.0,
                base_crit_pct: 50.0,
                ignore_poison_cap: false,
                base_poison_dps: 0.0,
            }],
            packets: vec![SourcePacket {
                instance_id: SourceInstanceId("mods".into()),
                domain: SourceDomain::Passive,
                slots: vec![
                    StatSlot {
                        stat_id: "active_skill_base_physical_damage_%_to_convert_to_fire".into(),
                        value: 40.0,
                        is_local: false,
                    },
                    StatSlot {
                        stat_id: "fire_damage_+%".into(),
                        value: 50.0,
                        is_local: false,
                    },
                ],
                provenance: Provenance::default(),
            }],
            scenario: ScenarioInput {
                enemy_armour: 10_000.0,
                enemy_resists: [0.0, 75.0, 0.0, 0.0, 0.0],
                apply_crit_average: true,
                ..Default::default()
            },
            ..Default::default()
        };

        let out = evaluate_pipeline(&build, &reg);
        let hand = &out.hits.hands[0];
        approx(hand.damaging_hit[0], 90.0);
        approx(hand.damaging_hit[1], 90.0);
        approx(hand.damaging_hit[2], 0.0);
        approx(hand.damaging_hit[3], 0.0);
        approx(hand.damaging_hit[4], 0.0);

        let unmit_sum: f64 = hand.damaging_hit.iter().sum();
        assert!(hand.avg_hit < unmit_sum);
    }

    #[test]
    fn hand_hit_damaging_hit_omits_crit_expectation_when_disabled() {
        let reg = build_default_registry().unwrap();
        let build = BuildSpec {
            weapons: vec![WeaponSpec {
                slot: SlotKind::WeaponMain,
                base_phys_min: 100.0,
                base_phys_max: 100.0,
                base_aps: 1.0,
                base_crit_pct: 50.0,
                ignore_poison_cap: false,
                base_poison_dps: 0.0,
            }],
            scenario: ScenarioInput {
                enemy_armour: 10_000.0,
                apply_crit_average: false,
                ..Default::default()
            },
            ..Default::default()
        };

        let out = evaluate_pipeline(&build, &reg);
        let hand = &out.hits.hands[0];
        approx(hand.damaging_hit[0], 100.0);
        approx(hand.crit_chance, 0.5);
        approx(hand.crit_mult, 2.0);
    }

    #[test]
    fn expected_roll_lucky_and_penetration_floor() {
        approx(expected_roll(10.0, 40.0, false), 25.0);
        approx(expected_roll(10.0, 40.0, true), 30.0);
        approx(apply_penetration(50.0, 20.0), 30.0);
        approx(apply_penetration(50.0, 80.0), 0.0);
        approx(apply_penetration(0.0, 30.0), 0.0);
        approx(apply_penetration(-25.0, 30.0), -25.0);
        approx(apply_penetration(120.0, 20.0), 70.0);
        approx(apply_penetration(50.0, -10.0), 50.0);
    }
}
