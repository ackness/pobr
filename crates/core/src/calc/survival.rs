//! Stage 2 survival & defence calculations (runs BEFORE offence so `StatSnapshot` feeds
//! `PerStat` / `InvPerStat` / `StatThresh` offence & exposure scaling in one immutable pass).

use crate::rules::{ConditionKey, FlagId, ModKey, TagMask, TargetSel};
use crate::types::{DamageType, SlotKind};

use super::mod_store::StatSnapshot;
use super::{ActorInputs, BuildSpec};

const INHERENT_MANA_REGEN_FRAC_PS: f64 = 0.04;
const INHERENT_BLOCK_CHANCE_MAX: f64 = 50.0;
const PDR_CAP: f64 = 0.90;

/// Settled defence, resource pool, recovery, max-hit, and EHP outputs.
#[derive(Debug, Clone)]
pub(crate) struct Survival {
    pub max_life: f64,
    pub max_mana: f64,
    pub max_es: f64,
    pub armour: f64,
    pub evasion: f64,
    /// `[fire, cold, lightning, chaos]`
    pub resists: [f64; 4],
    /// `[phys, fire, cold, lightning, chaos]`
    pub max_hits: [f64; 5],
    pub worst_max_hit: f64,
    pub life_regen: f64,
    pub mana_regen: f64,
    pub evade_chance: Option<f64>,
    pub block_chance: f64,
    pub ehp: Option<f64>,
    pub chaos_es_absorbed: f64,
    pub chaos_life_taken: f64,
}

fn phys_dr_with_overwhelm(
    armour: f64,
    hit_damage: f64,
    base_pdr_pct: f64,
    overwhelm_pct: f64,
) -> f64 {
    let armour_dr = if armour > 0.0 && hit_damage > 0.0 {
        armour / (armour + 10.0 * hit_damage)
    } else {
        0.0
    };
    let base_pdr = (base_pdr_pct / 100.0).clamp(0.0, PDR_CAP);
    let capped_dr = (base_pdr + armour_dr).clamp(0.0, PDR_CAP);
    let ovw = (overwhelm_pct / 100.0).clamp(0.0, 1.0);
    (capped_dr - ovw).max(0.0)
}

fn solve_armoured_max_hit(
    pool: f64,
    armour: f64,
    base_pdr_pct: f64,
    overwhelm_pct: f64,
    dt_mult: f64,
) -> f64 {
    if pool <= 0.0 {
        return 0.0;
    }
    let dt = dt_mult.max(1e-9);
    let base_pdr = (base_pdr_pct / 100.0).clamp(0.0, PDR_CAP);
    let ovw = (overwhelm_pct / 100.0).clamp(0.0, 1.0);
    let pool_eff = pool / dt;

    if armour <= 0.0 {
        return pool_eff / (1.0 - (base_pdr - ovw).max(0.0));
    }
    let eff_dr_at_cap = (PDR_CAP - ovw).max(0.0);
    if eff_dr_at_cap <= 0.0 {
        return pool_eff;
    }
    let h_cap = pool_eff / (1.0 - eff_dr_at_cap);
    if base_pdr + armour / (armour + 10.0 * h_cap) >= PDR_CAP {
        return h_cap;
    }
    if ovw > base_pdr && base_pdr + armour / (armour + 10.0 * pool_eff) <= ovw {
        return pool_eff;
    }
    let c = (1.0 - base_pdr + ovw).max(1e-9);
    let qa = 10.0 * c;
    let qb = armour * (c - 1.0) - 10.0 * pool_eff;
    let qc = -armour * pool_eff;
    let disc = (qb * qb - 4.0 * qa * qc).max(0.0);
    ((-qb + disc.sqrt()) / (2.0 * qa)).max(0.0)
}

fn compute_evade_chance(evasion: f64, enemy_accuracy: Option<f64>) -> Option<f64> {
    if evasion <= 0.0 {
        return Some(0.0);
    }
    let acc = enemy_accuracy?;
    if !acc.is_finite() || acc < 0.0 {
        return None;
    }
    if acc == 0.0 {
        return Some(95.0);
    }
    let hit_chance = (1.0 - 0.95 * evasion / (evasion + 4.0 * acc)).clamp(0.05, 1.0);
    Some(((1.0 - hit_chance) * 100.0).clamp(0.0, 95.0))
}

fn class_base_attributes(class_name: &str) -> (f64, f64, f64) {
    match class_name {
        "Warrior" | "Marauder" => (15.0, 7.0, 7.0),
        "Ranger" | "Huntress" => (7.0, 15.0, 7.0),
        "Witch" | "Sorceress" => (7.0, 7.0, 15.0),
        "Duelist" | "Mercenary" => (11.0, 11.0, 7.0),
        "Monk" | "Shadow" => (7.0, 11.0, 11.0),
        "Druid" | "Templar" => (11.0, 7.0, 11.0),
        _ => (0.0, 0.0, 0.0),
    }
}

pub(super) fn evaluate_survival(
    build: &BuildSpec,
    actors: &ActorInputs,
) -> (Survival, StatSnapshot) {
    use {DamageType as D, FlagId as F, ModKey as K, TagMask as TM};
    let mods = &actors.mods;
    let mut snap = StatSnapshot::from_build(build);

    // Populate settled per-slot defences first so `PerStat`/`InvPerStat` mods evaluate naturally.
    let slot_defs: Vec<(SlotKind, &str, [f64; 3])> = if !build.resolved_slot_defences.is_empty() {
        build
            .resolved_slot_defences
            .iter()
            .map(|(s, id, v)| (*s, id.as_str(), *v))
            .collect()
    } else {
        build
            .equipped_bases
            .iter()
            .filter_map(|(s, id)| {
                build
                    .item_armour_overrides
                    .iter()
                    .find(|(os, oid, _)| os == s && oid == id)
                    .map(|(_, _, v)| (*s, id.as_str(), [v[0], v[1], v[2]]))
            })
            .collect()
    };
    let sum_slot_def = |pred: fn(SlotKind, &str) -> bool| -> [f64; 3] {
        slot_defs
            .iter()
            .filter(|&&(s, id, _)| pred(s, id))
            .fold([0.0; 3], |mut a, &(_, _, v)| {
                (0..3).for_each(|i| a[i] += v[i]);
                a
            })
    };
    let body_def = sum_slot_def(|s, id| s == SlotKind::Armour && id.contains("/BodyArmours/"));
    let helmet_def = sum_slot_def(|s, id| s == SlotKind::Armour && id.contains("/Helmets/"));
    let shield_def = sum_slot_def(|s, id| {
        matches!(s, SlotKind::Shield | SlotKind::WeaponOff) && id.contains("/Shields/")
    });
    let focus_def = sum_slot_def(|s, id| {
        s == SlotKind::WeaponOff && (id.contains("/Foci/") || id.contains("/Focii/"))
    });
    (snap.body_armour, snap.body_evasion) = (body_def[0], body_def[1]);
    (snap.helmet_armour, snap.helmet_es) = (helmet_def[0], helmet_def[2]);
    (snap.shield_armour, snap.shield_evasion, snap.focus_es) =
        (shield_def[0], shield_def[1], focus_def[2]);

    let ev = |k, ctx, s: &StatSnapshot, d| mods.view(TargetSel::Player, s).eval(k, ctx, d);
    let bs = |k, ctx, s: &StatSnapshot| mods.view(TargetSel::Player, s).base(k, ctx);
    let inc = |k, ctx, s: &StatSnapshot| mods.view(TargetSel::Player, s).inc(k, ctx);
    let more = |k, ctx, s: &StatSnapshot| mods.view(TargetSel::Player, s).more(k, ctx);
    let flag = |f, s: &StatSnapshot| mods.has_flag(TargetSel::Player, f, TM::NONE, s);
    let none = TM::NONE;
    snap.surrounded_offset = bs(K::SurroundedOffset, none, &snap);
    let (has_ci, has_eb, has_ir, has_bm, has_mom) = (
        flag(F::ChaosInoculation, &snap),
        flag(F::EldritchBattery, &snap),
        flag(F::IronReflexes, &snap),
        flag(F::BloodMagic, &snap),
        flag(F::MindOverMatter, &snap),
    );
    let (cls_str, cls_dex, cls_int) = class_base_attributes(&build.class_name);
    let all_attr = ev(K::AllAttributes, none, &snap, 0.0);
    snap.strength = ev(K::Strength, none, &snap, cls_str + all_attr);
    snap.dexterity = ev(K::Dexterity, none, &snap, cls_dex + all_attr);
    snap.intelligence = ev(K::Intelligence, none, &snap, cls_int + all_attr);

    let life_to_es_frac = (ev(K::LifeToEsPct, none, &snap, 0.0) / 100.0).clamp(0.0, 1.0);
    let total_base_life =
        (build.base_life + snap.strength.max(0.0) * 2.0 + bs(K::Life, none, &snap)).max(0.0);
    let conv_life = if !has_ci && life_to_es_frac > 0.0 {
        total_base_life * life_to_es_frac
    } else {
        0.0
    };
    let max_life = if has_ci {
        1.0
    } else {
        ((total_base_life - conv_life)
            * (1.0 + inc(K::Life, none, &snap) / 100.0)
            * more(K::Life, none, &snap))
        .max(1.0)
    };
    snap.max_life = max_life;

    let slot_pct = |k, mask, s: &StatSnapshot| ev(k, mask, s, 0.0) / 100.0;
    let eff_base_es = build.base_es + conv_life;
    let flat_es = bs(K::EnergyShield, none, &snap);
    let slot_es_bonus = (body_def[2] * slot_pct(K::SlotEsPct, TM::BODY_ARMOUR, &snap)
        + shield_def[2] * slot_pct(K::SlotEsPct, TM::SHIELD, &snap)
        + focus_def[2] * slot_pct(K::SlotEsPct, TM::FOCUS, &snap))
        * more(K::EnergyShield, none, &snap);
    let raw_es = ev(K::EnergyShield, none, &snap, eff_base_es) + slot_es_bonus;
    let (max_es, eb_mana) = if has_eb {
        (0.0, (eff_base_es + flat_es).max(0.0))
    } else {
        (raw_es.max(0.0), 0.0)
    };
    snap.max_es = max_es;
    let max_mana = if has_bm {
        0.0
    } else {
        ev(
            K::Mana,
            none,
            &snap,
            build.base_mana + snap.intelligence.max(0.0) * 2.0 + eb_mana,
        )
    };
    snap.max_mana = max_mana;

    // Evasion & Armour (Subterfuge Mask via PerStat(HelmetEs), EvasionWhileEs via StatThresh(MaxEs > 0)).
    let slot_armour_bonus = (body_def[0] * slot_pct(K::SlotArmourPct, TM::BODY_ARMOUR, &snap)
        + shield_def[0] * slot_pct(K::SlotArmourPct, TM::SHIELD, &snap))
        * more(K::Armour, none, &snap);
    let raw_armour = (ev(K::Armour, none, &snap, build.base_armour) + slot_armour_bonus).max(0.0);
    let flat_eva = bs(K::Evasion, none, &snap);
    let slot_eva_bonus = (body_def[1] * slot_pct(K::SlotEvasionPct, TM::BODY_ARMOUR, &snap)
        + shield_def[1] * slot_pct(K::SlotEvasionPct, TM::SHIELD, &snap))
        * more(K::Evasion, none, &snap);
    let raw_evasion = (ev(K::Evasion, none, &snap, build.base_evasion) + slot_eva_bonus).max(0.0);
    let (armour, evasion) = if has_ir {
        let ir_base = build.base_armour + (build.base_evasion + flat_eva).max(0.0);
        (
            (ev(K::Armour, none, &snap, ir_base) + slot_armour_bonus).max(0.0),
            0.0,
        )
    } else {
        (raw_armour, raw_evasion)
    };
    (snap.armour, snap.evasion) = (armour, evasion);

    const NON_PHYS: [D; 4] = [D::Fire, D::Cold, D::Lightning, D::Chaos];
    let penalty = build.scenario.base_resistance_penalty;
    let resists = NON_PHYS.map(|dt| {
        if dt == D::Chaos && has_ci {
            return 100.0;
        }
        let ctx = TM::damage_ctx(dt);
        let is_elem = dt != D::Chaos;
        let mut r = ev(K::Resist, ctx, &snap, if is_elem { penalty } else { 0.0 });
        if !is_elem && flag(F::ChaosResistDoubled, &snap) {
            r *= 2.0;
        }
        r.min((75.0 + ev(K::MaxResist, ctx, &snap, 0.0)).clamp(0.0, 90.0))
    });

    let dt_mult = ((1.0 + inc(K::DamageTaken, none, &snap) / 100.0).max(0.0)
        * more(K::DamageTaken, none, &snap))
    .max(1e-9);
    let base_pdr = ev(K::PhysDamageReduction, none, &snap, 0.0);
    let mom_frac = if has_mom {
        1.0
    } else {
        (ev(K::ManaBeforeLife, none, &snap, 0.0) / 100.0).clamp(0.0, 1.0)
    };
    let mom_pool = if mom_frac >= 1.0 {
        max_mana.max(0.0)
    } else if mom_frac > 0.0 {
        (max_life * mom_frac / (1.0 - mom_frac)).min(max_mana.max(0.0))
    } else {
        0.0
    };
    let full_pool = (max_life + max_es + mom_pool).max(0.0);
    let es_chaos_cap = if build.scenario.chaos_no_double_es_loss {
        max_es
    } else {
        max_es * 0.5
    };
    let chaos_pool = (max_life + es_chaos_cap + mom_pool).max(0.0);

    let armour_for_elem = build.scenario.armour_applies_to_elem;
    let elem_armour_mult = NON_PHYS.map(|dt| {
        if armour_for_elem && dt != D::Chaos {
            1.0
        } else {
            (ev(K::ArmourAppliesToElem, TM::damage_ctx(dt), &snap, 0.0) / 100.0).max(0.0)
        }
    });
    let mitigated_max_hit = |pool: f64, res: f64, arm_mult: f64| -> f64 {
        let res_taken = (1.0 - res / 100.0).max(1e-9);
        let eff_arm = armour * arm_mult;
        if eff_arm > 0.0 {
            solve_armoured_max_hit(pool, eff_arm, 0.0, 0.0, dt_mult) / res_taken
        } else {
            pool / (res_taken * dt_mult)
        }
    };
    let elem_mit = |raw: f64, i: usize| {
        if raw <= 0.0 {
            return 0.0;
        }
        let pr = raw * (1.0 - resists[i] / 100.0).max(0.0);
        let ea = armour * elem_armour_mult[i];
        let am = if ea > 0.0 {
            1.0 - phys_dr_with_overwhelm(ea, pr, 0.0, 0.0)
        } else {
            1.0
        };
        pr * am * dt_mult
    };
    let mut phys_shift =
        NON_PHYS.map(|dt| (ev(K::PhysTakenAs, TM::element_req(dt), &snap, 0.0) / 100.0).max(0.0));
    let shift_sum: f64 = phys_shift.iter().sum();
    if shift_sum > 1.0 {
        phys_shift.iter_mut().for_each(|s| *s /= shift_sum);
    }
    let phys_rem = (1.0 - shift_sum.min(1.0)).max(0.0);
    let phys_arm = if armour_for_elem { 0.0 } else { armour };
    let phys_mit = |raw: f64| {
        if raw <= 0.0 {
            return 0.0;
        }
        let dr =
            phys_dr_with_overwhelm(phys_arm, raw, base_pdr, build.scenario.enemy_phys_overwhelm);
        raw * (1.0 - dr) * dt_mult
    };
    let phys_max_hit = if shift_sum <= 0.0 {
        solve_armoured_max_hit(
            full_pool,
            phys_arm,
            base_pdr,
            build.scenario.enemy_phys_overwhelm,
            dt_mult,
        )
    } else if full_pool <= 0.0 {
        0.0
    } else {
        let drain_h = |h: f64| {
            let nc = phys_mit(h * phys_rem)
                + (0..3).map(|i| elem_mit(h * phys_shift[i], i)).sum::<f64>();
            let ch = elem_mit(h * phys_shift[3], 3);
            nc / full_pool
                + if ch <= 0.0 {
                    0.0
                } else if chaos_pool > 0.0 {
                    ch / chaos_pool
                } else {
                    f64::INFINITY
                }
        };
        let (mut lo, mut hi) = (0.0_f64, full_pool.max(1.0));
        while drain_h(hi) < 1.0 && hi.is_finite() {
            hi *= 2.0;
        }
        if hi.is_finite() {
            for _ in 0..50 {
                let mid = (lo + hi) * 0.5;
                if drain_h(mid) >= 1.0 {
                    hi = mid;
                } else {
                    lo = mid;
                }
            }
            hi
        } else {
            f64::INFINITY
        }
    };
    let max_hits = [
        phys_max_hit,
        mitigated_max_hit(full_pool, resists[0], elem_armour_mult[0]),
        mitigated_max_hit(full_pool, resists[1], elem_armour_mult[1]),
        mitigated_max_hit(full_pool, resists[2], elem_armour_mult[2]),
        mitigated_max_hit(chaos_pool, resists[3], elem_armour_mult[3]),
    ];
    let worst_max_hit = max_hits.into_iter().fold(f64::INFINITY, f64::min);

    let (chaos_es_absorbed, chaos_life_taken) =
        if has_ci || build.scenario.incoming_chaos_hit <= 0.0 {
            (0.0, 0.0)
        } else {
            let inc_ch = build.scenario.incoming_chaos_hit;
            let absorbed = inc_ch.min(es_chaos_cap);
            let after_es = (inc_ch - absorbed).max(0.0);
            let mana_taken = (after_es * mom_frac).min(max_mana.max(0.0));
            (absorbed, (after_es - mana_taken).max(0.0))
        };

    let life_regen_rate =
        (1.0 + inc(K::LifeRegen, none, &snap) / 100.0).max(0.0) * more(K::LifeRegen, none, &snap);
    let life_regen = (ev(K::LifeRegen, none, &snap, 0.0)
        + max_life * (ev(K::LifeRegenPct, none, &snap, 0.0) / 100.0) * life_regen_rate)
        .max(0.0);
    let mom_regen = if has_mom { 0.5 } else { 1.0 };
    let as_mult = if snap.has_cond(ConditionKey::ArcaneSurge) {
        1.0 + 0.20 * (1.0 + inc(K::BuffEffect, TM::ARCANE_SURGE, &snap) / 100.0).max(0.0)
    } else {
        1.0
    };
    let mana_regen = (ev(
        K::ManaRegen,
        none,
        &snap,
        max_mana * INHERENT_MANA_REGEN_FRAC_PS,
    ) * mom_regen
        * as_mult)
        .max(0.0);

    let evade_chance = compute_evade_chance(evasion, build.scenario.enemy_accuracy);
    let block_chance = ev(K::BlockChance, none, &snap, build.base_block_chance)
        .clamp(0.0, INHERENT_BLOCK_CHANCE_MAX);
    snap.block_chance = block_chance;

    let deflect_pct = ev(K::DeflectionFromEvasion, none, &snap, 0.0).max(0.0);
    let deflect_mult = if deflect_pct > 0.0
        && evasion > 0.0
        && let Some(acc) = build
            .scenario
            .enemy_accuracy
            .filter(|a| a.is_finite() && *a >= 0.0)
    {
        let rating = evasion * deflect_pct / 100.0;
        let chance = if acc == 0.0 {
            1.0
        } else {
            (rating / (rating + 4.0 * acc)).clamp(0.0, 1.0)
        };
        let reduc =
            (0.40 + ev(ModKey::DeflectedDamagePct, none, &snap, 0.0) / 100.0).clamp(0.0, 0.90);
        1.0 - chance * reduc
    } else {
        1.0
    };
    let ehp = build
        .scenario
        .enemy_hit_damage
        .filter(|d| !d.iter().any(|v| !v.is_finite() || *v < 0.0) && d.iter().sum::<f64>() > 0.0)
        .and_then(|dmg| {
            let evade_pct = evade_chance?;
            let total_raw: f64 = dmg.iter().sum();
            let nc_taken = phys_mit(dmg[0] * phys_rem)
                + (0..3)
                    .map(|i| elem_mit(dmg[i + 1] + dmg[0] * phys_shift[i], i))
                    .sum::<f64>();
            let ch_taken = elem_mit(dmg[4] + dmg[0] * phys_shift[3], 3);
            let drain = |taken: f64, pool: f64| {
                if pool > 0.0 {
                    Some(taken * deflect_mult / pool)
                } else if taken > 0.0 {
                    None
                } else {
                    Some(0.0)
                }
            };
            let (Some(nc_d), Some(c_d)) = (drain(nc_taken, full_pool), drain(ch_taken, chaos_pool))
            else {
                return Some(0.0);
            };
            let total_drain = nc_d + c_d;
            if total_drain <= 0.0 {
                return Some(f64::INFINITY);
            }
            let hit_prob = ((1.0 - evade_pct / 100.0) * (1.0 - block_chance / 100.0)).max(1e-9);
            Some((total_raw / total_drain) / hit_prob)
        });

    (
        Survival {
            max_life,
            max_mana,
            max_es,
            armour,
            evasion,
            resists,
            max_hits,
            worst_max_hit,
            life_regen,
            mana_regen,
            evade_chance,
            block_chance,
            ehp,
            chaos_es_absorbed,
            chaos_life_taken,
        },
        snap,
    )
}
