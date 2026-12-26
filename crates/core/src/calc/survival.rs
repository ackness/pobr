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

fn phys_dr_with_overwhelm(armour: f64, hit: f64, base_pdr_pct: f64, ovw_pct: f64) -> f64 {
    let adr = super::hit::phys_pdr(armour, hit);
    let capped = ((base_pdr_pct / 100.0).clamp(0.0, PDR_CAP) + adr).clamp(0.0, PDR_CAP);
    (capped - (ovw_pct / 100.0).clamp(0.0, 1.0)).max(0.0)
}

fn solve_armoured_max_hit(pool: f64, arm: f64, bp_pct: f64, ovw_pct: f64, dt_mult: f64) -> f64 {
    if pool <= 0.0 {
        return 0.0;
    }
    let bp = (bp_pct / 100.0).clamp(0.0, PDR_CAP);
    let ovw = (ovw_pct / 100.0).clamp(0.0, 1.0);
    let pe = pool / dt_mult.max(1e-9);
    if arm <= 0.0 {
        return pe / (1.0 - (bp - ovw).max(0.0));
    }
    let cap_dr = (PDR_CAP - ovw).max(0.0);
    if cap_dr <= 0.0 {
        return pe;
    }
    let h_cap = pe / (1.0 - cap_dr);
    if bp + arm / (arm + 10.0 * h_cap) >= PDR_CAP {
        return h_cap;
    }
    if ovw > bp && bp + arm / (arm + 10.0 * pe) <= ovw {
        return pe;
    }
    let c = (1.0 - bp + ovw).max(1e-9);
    let (qa, qb, qc) = (10.0 * c, arm * (c - 1.0) - 10.0 * pe, -arm * pe);
    ((-qb + (qb * qb - 4.0 * qa * qc).max(0.0).sqrt()) / (2.0 * qa)).max(0.0)
}

fn compute_evade_chance(evasion: f64, enemy_accuracy: Option<f64>) -> Option<f64> {
    if evasion <= 0.0 {
        return Some(0.0);
    }
    let acc = enemy_accuracy.filter(|a| a.is_finite() && *a >= 0.0)?;
    let hit = if acc == 0.0 {
        0.05
    } else {
        (1.0 - 0.95 * evasion / (evasion + 4.0 * acc)).clamp(0.05, 1.0)
    };
    Some(((1.0 - hit) * 100.0).clamp(0.0, 95.0))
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

    let mut defs = [[0.0_f64; 3]; 4];
    let mut accum = |s: SlotKind, id: &str, v: [f64; 3]| {
        let k = match s {
            SlotKind::Armour if id.contains("/BodyArmours/") => 0,
            SlotKind::Armour if id.contains("/Helmets/") => 1,
            SlotKind::Shield | SlotKind::WeaponOff if id.contains("/Shields/") => 2,
            SlotKind::WeaponOff if id.contains("/Foci/") || id.contains("/Focii/") => 3,
            _ => return,
        };
        (0..3).for_each(|i| defs[k][i] += v[i]);
    };
    if !build.resolved_slot_defences.is_empty() {
        build
            .resolved_slot_defences
            .iter()
            .for_each(|(s, id, v)| accum(*s, id, *v));
    } else {
        for (s, id) in &build.equipped_bases {
            if let Some((_, _, v)) = build
                .item_armour_overrides
                .iter()
                .find(|(o, i, _)| o == s && i == id)
            {
                accum(*s, id, [v[0], v[1], v[2]]);
            }
        }
    }
    let [b, h, sh, f] = defs;
    (snap.body_armour, snap.body_evasion) = (b[0], b[1]);
    (snap.helmet_armour, snap.helmet_es) = (h[0], h[2]);
    (snap.shield_armour, snap.shield_evasion, snap.focus_es) = (sh[0], sh[1], f[2]);

    let none = TM::NONE;
    snap.surrounded_offset = mods
        .view(TargetSel::Player, &snap)
        .base(K::SurroundedOffset, none);
    let v0 = mods.view(TargetSel::Player, &snap);
    let [has_ci, has_eb, has_ir, has_bm, has_mom] = [
        F::ChaosInoculation,
        F::EldritchBattery,
        F::IronReflexes,
        F::BloodMagic,
        F::MindOverMatter,
    ]
    .map(|f| v0.flag(f, none));
    let (cls_str, cls_dex, cls_int) = class_base_attributes(&build.class_name);
    let all_attr = v0.eval(K::AllAttributes, none, 0.0);
    (snap.strength, snap.dexterity, snap.intelligence) = (
        v0.eval(K::Strength, none, cls_str + all_attr),
        v0.eval(K::Dexterity, none, cls_dex + all_attr),
        v0.eval(K::Intelligence, none, cls_int + all_attr),
    );

    let v1 = mods.view(TargetSel::Player, &snap);
    let life_to_es_frac = (v1.eval(K::LifeToEsPct, none, 0.0) / 100.0).clamp(0.0, 1.0);
    let total_base_life =
        (build.base_life + snap.strength.max(0.0) * 2.0 + v1.base(K::Life, none)).max(0.0);
    let conv_life = if !has_ci && life_to_es_frac > 0.0 {
        total_base_life * life_to_es_frac
    } else {
        0.0
    };
    let max_life = if has_ci {
        1.0
    } else {
        ((total_base_life - conv_life)
            * (1.0 + v1.inc(K::Life, none) / 100.0)
            * v1.more(K::Life, none))
        .max(1.0)
    };
    snap.max_life = max_life;

    let slot_bonus = |sk, k, pairs: &[(f64, TM)], s: &StatSnapshot| {
        let v = mods.view(TargetSel::Player, s);
        pairs
            .iter()
            .map(|&(base, m)| base * v.eval(sk, m, 0.0) / 100.0)
            .sum::<f64>()
            * v.more(k, none)
    };
    let eff_base_es = build.base_es + conv_life;
    let es_pairs = [
        (b[2], TM::BODY_ARMOUR),
        (sh[2], TM::SHIELD),
        (f[2], TM::FOCUS),
    ];
    let v2 = mods.view(TargetSel::Player, &snap);
    let raw_es = v2.eval(K::EnergyShield, none, eff_base_es)
        + slot_bonus(K::SlotEsPct, K::EnergyShield, &es_pairs, &snap);
    let (max_es, eb_mana) = if has_eb {
        (0.0, (eff_base_es + v2.base(K::EnergyShield, none)).max(0.0))
    } else {
        (raw_es.max(0.0), 0.0)
    };
    snap.max_es = max_es;
    let base_mana = build.base_mana + snap.intelligence.max(0.0) * 2.0 + eb_mana;
    let max_mana = if has_bm {
        0.0
    } else {
        mods.view(TargetSel::Player, &snap)
            .eval(K::Mana, none, base_mana)
    };
    snap.max_mana = max_mana;

    let arm_b = slot_bonus(
        K::SlotArmourPct,
        K::Armour,
        &[(b[0], TM::BODY_ARMOUR), (sh[0], TM::SHIELD)],
        &snap,
    );
    let eva_b = slot_bonus(
        K::SlotEvasionPct,
        K::Evasion,
        &[(b[1], TM::BODY_ARMOUR), (sh[1], TM::SHIELD)],
        &snap,
    );
    let v_def = mods.view(TargetSel::Player, &snap);
    let (armour, evasion) = if has_ir {
        let ir_base =
            build.base_armour + (build.base_evasion + v_def.base(K::Evasion, none)).max(0.0);
        ((v_def.eval(K::Armour, none, ir_base) + arm_b).max(0.0), 0.0)
    } else {
        (
            (v_def.eval(K::Armour, none, build.base_armour) + arm_b).max(0.0),
            (v_def.eval(K::Evasion, none, build.base_evasion) + eva_b).max(0.0),
        )
    };
    (snap.armour, snap.evasion) = (armour, evasion);

    let v = mods.view(TargetSel::Player, &snap);
    const NON_PHYS: [D; 4] = [D::Fire, D::Cold, D::Lightning, D::Chaos];
    let penalty = build.scenario.base_resistance_penalty;
    let resists = NON_PHYS.map(|dt| {
        if dt == D::Chaos && has_ci {
            return 100.0;
        }
        let ctx = TM::damage_ctx(dt);
        let is_elem = dt != D::Chaos;
        let mut r = v.eval(K::Resist, ctx, if is_elem { penalty } else { 0.0 });
        if !is_elem && v.flag(F::ChaosResistDoubled, none) {
            r *= 2.0;
        }
        r.min((75.0 + v.eval(K::MaxResist, ctx, 0.0)).clamp(0.0, 90.0))
    });

    let dt_mult = v.mult(K::DamageTaken, none).max(1e-9);
    let base_pdr = v.eval(K::PhysDamageReduction, none, 0.0);
    let mom_frac = if has_mom {
        1.0
    } else {
        (v.eval(K::ManaBeforeLife, none, 0.0) / 100.0).clamp(0.0, 1.0)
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
            (v.eval(K::ArmourAppliesToElem, TM::damage_ctx(dt), 0.0) / 100.0).max(0.0)
        }
    });
    let mitigated_max_hit = |pool: f64, i: usize| -> f64 {
        let res_taken = (1.0 - resists[i] / 100.0).max(1e-9);
        let eff_arm = armour * elem_armour_mult[i];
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
        NON_PHYS.map(|dt| (v.eval(K::PhysTakenAs, TM::element_req(dt), 0.0) / 100.0).max(0.0));
    let shift_sum: f64 = phys_shift.iter().sum();
    if shift_sum > 1.0 {
        phys_shift.iter_mut().for_each(|s| *s /= shift_sum);
    }
    let phys_rem = (1.0 - shift_sum.min(1.0)).max(0.0);
    let phys_arm = if armour_for_elem { 0.0 } else { armour };
    let ovw = build.scenario.enemy_phys_overwhelm;
    let phys_mit = |raw: f64| {
        if raw <= 0.0 {
            0.0
        } else {
            raw * (1.0 - phys_dr_with_overwhelm(phys_arm, raw, base_pdr, ovw)) * dt_mult
        }
    };
    let split_hit = |dmg: [f64; 5]| {
        let nc = phys_mit(dmg[0] * phys_rem)
            + (0..3)
                .map(|i| elem_mit(dmg[i + 1] + dmg[0] * phys_shift[i], i))
                .sum::<f64>();
        (nc, elem_mit(dmg[4] + dmg[0] * phys_shift[3], 3))
    };
    let drain_ratio = |t: f64, p: f64| {
        if t <= 0.0 {
            0.0
        } else if p > 0.0 {
            t / p
        } else {
            f64::INFINITY
        }
    };
    let phys_max_hit = if shift_sum <= 0.0 {
        solve_armoured_max_hit(full_pool, phys_arm, base_pdr, ovw, dt_mult)
    } else if full_pool <= 0.0 {
        0.0
    } else {
        let drain_h = |h: f64| {
            let (nc, ch) = split_hit([h, 0.0, 0.0, 0.0, 0.0]);
            drain_ratio(nc, full_pool) + drain_ratio(ch, chaos_pool)
        };
        let (mut lo, mut hi) = (0.0_f64, full_pool.max(1.0));
        while drain_h(hi) < 1.0 && hi.is_finite() {
            hi *= 2.0;
        }
        if hi.is_finite() {
            for _ in 0..50 {
                let mid = (lo + hi) * 0.5;
                *(if drain_h(mid) >= 1.0 {
                    &mut hi
                } else {
                    &mut lo
                }) = mid;
            }
        }
        hi
    };
    let max_hits = [
        phys_max_hit,
        mitigated_max_hit(full_pool, 0),
        mitigated_max_hit(full_pool, 1),
        mitigated_max_hit(full_pool, 2),
        mitigated_max_hit(chaos_pool, 3),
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

    let life_regen = (v.eval(K::LifeRegen, none, 0.0)
        + max_life * (v.eval(K::LifeRegenPct, none, 0.0) / 100.0) * v.mult(K::LifeRegen, none))
    .max(0.0);
    let as_mult = if snap.has_cond(ConditionKey::ArcaneSurge) {
        1.0 + 0.20 * (1.0 + v.inc(K::BuffEffect, TM::ARCANE_SURGE) / 100.0).max(0.0)
    } else {
        1.0
    };
    let base_mr = max_mana * INHERENT_MANA_REGEN_FRAC_PS;
    let mom_m = if has_mom { 0.5 } else { 1.0 };
    let mana_regen = (v.eval(K::ManaRegen, none, base_mr) * mom_m * as_mult).max(0.0);

    let evade_chance = compute_evade_chance(evasion, build.scenario.enemy_accuracy);
    let block_chance = v
        .eval(K::BlockChance, none, build.base_block_chance)
        .clamp(0.0, INHERENT_BLOCK_CHANCE_MAX);
    let deflect_pct = v.eval(K::DeflectionFromEvasion, none, 0.0).max(0.0);
    let deflect_red = (0.40 + v.eval(K::DeflectedDamagePct, none, 0.0) / 100.0).clamp(0.0, 0.90);
    snap.block_chance = block_chance;
    let deflect_mult = build
        .scenario
        .enemy_accuracy
        .filter(|a| deflect_pct > 0.0 && evasion > 0.0 && a.is_finite() && *a >= 0.0)
        .map_or(1.0, |acc| {
            let r = evasion * deflect_pct / 100.0;
            let ch = if acc == 0.0 {
                1.0
            } else {
                (r / (r + 4.0 * acc)).clamp(0.0, 1.0)
            };
            1.0 - ch * deflect_red
        });
    let ehp = build
        .scenario
        .enemy_hit_damage
        .filter(|d| d.iter().all(|v| v.is_finite() && *v >= 0.0) && d.iter().sum::<f64>() > 0.0)
        .and_then(|dmg| {
            let evade_pct = evade_chance?;
            let (nc, ch) = split_hit(dmg);
            let total_drain =
                (drain_ratio(nc, full_pool) + drain_ratio(ch, chaos_pool)) * deflect_mult;
            let hit_prob = ((1.0 - evade_pct / 100.0) * (1.0 - block_chance / 100.0)).max(1e-9);
            Some(if total_drain == 0.0 {
                f64::INFINITY
            } else {
                (dmg.iter().sum::<f64>() / total_drain) / hit_prob
            })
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
