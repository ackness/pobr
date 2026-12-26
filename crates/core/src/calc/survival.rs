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
    pub spirit: f64,
    pub movement_speed: f64,
    pub es_recharge_delay: f64,
    pub stun_threshold: f64,
    pub ailment_threshold: f64,
    pub max_rage: f64,
    pub crit_damage_reduction: f64,
    pub life_recoup: f64,
    pub mana_recoup: f64,
    pub life_leech_amount: f64,
    pub max_ward: f64,
    pub thorns_damage: f64,
    pub reservation_efficiency: f64,
    pub flask_recovery_mult: f64,
    pub charm_utility_mult: f64,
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
                .find(|x| x.0 == *s && x.1 == *id)
            {
                accum(*s, id, [v[0], v[1], v[2]]);
            }
        }
    }
    let [b, h, sh, f] = defs;
    (
        snap.body_armour,
        snap.body_evasion,
        snap.body_es,
        snap.helmet_armour,
        snap.helmet_es,
    ) = (b[0], b[1], b[2], h[0], h[2]);
    (snap.shield_armour, snap.shield_evasion, snap.focus_es) = (sh[0], sh[1], f[2]);

    let none = TM::NONE;
    snap.surrounded_offset = mods
        .view(TargetSel::Player, &snap)
        .base(K::SurroundedOffset, none);
    let v0 = mods.view(TargetSel::Player, &snap);
    let [has_ci, has_eb, has_ir, has_bm, has_mom, has_gb, has_us] = [
        F::ChaosInoculation,
        F::EldritchBattery,
        F::IronReflexes,
        F::BloodMagic,
        F::MindOverMatter,
        F::GiantsBlood,
        F::UnwaveringStance,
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
    let (life_base, life_inc, life_more, _) = v1.agg(K::Life, none);
    let life_to_es_frac = (v1.eval(K::LifeToEsPct, none, 0.0) / 100.0).clamp(0.0, 1.0);
    let life_per_str = if has_gb { 1.0 } else { 2.0 };
    let total_base_life =
        (build.base_life + snap.strength.max(0.0) * life_per_str + life_base).max(0.0);
    let conv_life = if !has_ci {
        total_base_life * life_to_es_frac
    } else {
        0.0
    };
    let mut max_life = if has_ci {
        1.0
    } else {
        ((total_base_life - conv_life) * (1.0 + life_inc / 100.0) * life_more).max(1.0)
    };
    let life_to_armour_rate = v1.eval(K::LifeToArmourPerChaosRes, none, 0.0).max(0.0);
    let mut extra_base_armour = 0.0_f64;
    if !has_ci && life_to_armour_rate > 0.0 {
        let ch_ctx = TM::damage_ctx(D::Chaos);
        let mut ch_res = v1.eval(K::Resist, ch_ctx, 0.0);
        if v1.flag(F::ChaosResistDoubled, none) {
            ch_res *= 2.0;
        }
        ch_res = ch_res.min((75.0 + v1.eval(K::MaxResist, ch_ctx, 0.0)).clamp(0.0, 90.0));
        let frac = (life_to_armour_rate * ch_res.max(0.0) / 100.0).clamp(0.0, 0.99);
        let converted = max_life * frac;
        max_life = (max_life - converted).max(1.0);
        extra_base_armour = converted * 2.0;
    }
    snap.max_life = max_life;

    let slot_bonus = |sk, k, idx: usize, s: &StatSnapshot| {
        let v = mods.view(TargetSel::Player, s);
        [
            (b[idx], TM::BODY_ARMOUR),
            (sh[idx], TM::SHIELD),
            (f[idx], TM::FOCUS),
        ]
        .into_iter()
        .filter(|&(base, _)| base > 0.0)
        .map(|(base, m)| base * v.eval(sk, m, 0.0) / 100.0)
        .sum::<f64>()
            * v.more(k, none)
    };
    let eff_base_es = build.base_es + conv_life;
    let v2 = mods.view(TargetSel::Player, &snap);
    let (max_es, eb_mana) = if has_eb {
        (0.0, (eff_base_es + v2.base(K::EnergyShield, none)).max(0.0))
    } else {
        let raw = v2.eval(K::EnergyShield, none, eff_base_es)
            + slot_bonus(K::SlotEsPct, K::EnergyShield, 2, &snap);
        (raw.max(0.0), 0.0)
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
    let (arm_b, eva_b) = (
        slot_bonus(K::SlotArmourPct, K::Armour, 0, &snap),
        slot_bonus(K::SlotEvasionPct, K::Evasion, 1, &snap),
    );
    let v_def = mods.view(TargetSel::Player, &snap);
    let base_arm_total = build.base_armour + extra_base_armour;
    let (armour, evasion) = if has_ir {
        let ir = base_arm_total + (build.base_evasion + v_def.base(K::Evasion, none)).max(0.0);
        ((v_def.eval(K::Armour, none, ir) + arm_b).max(0.0), 0.0)
    } else {
        (
            (v_def.eval(K::Armour, none, base_arm_total) + arm_b).max(0.0),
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
        let mut r = v.eval(K::Resist, ctx, if dt != D::Chaos { penalty } else { 0.0 });
        if dt == D::Chaos && v.flag(F::ChaosResistDoubled, none) {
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
    let elem_armour = NON_PHYS.map(|dt| {
        armour
            * if armour_for_elem && dt != D::Chaos {
                1.0
            } else {
                (v.eval(K::ArmourAppliesToElem, TM::damage_ctx(dt), 0.0) / 100.0).max(0.0)
            }
    });
    let mitigated_max_hit = |pool: f64, i: usize| -> f64 {
        let rt = (1.0 - resists[i] / 100.0).max(1e-9);
        if elem_armour[i] > 0.0 {
            solve_armoured_max_hit(pool, elem_armour[i], 0.0, 0.0, dt_mult) / rt
        } else {
            pool / (rt * dt_mult)
        }
    };
    let elem_mit = |raw: f64, i: usize| {
        if raw <= 0.0 {
            return 0.0;
        }
        let pr = raw * (1.0 - resists[i] / 100.0).max(0.0);
        let am = if elem_armour[i] > 0.0 {
            1.0 - phys_dr_with_overwhelm(elem_armour[i], pr, 0.0, 0.0)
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
    let split_hit = |dmg: [f64; 5]| {
        let p = dmg[0] * phys_rem;
        let pm = if p <= 0.0 {
            0.0
        } else {
            p * (1.0 - phys_dr_with_overwhelm(phys_arm, p, base_pdr, ovw)) * dt_mult
        };
        let em: f64 = (0..3)
            .map(|i| elem_mit(dmg[i + 1] + dmg[0] * phys_shift[i], i))
            .sum();
        (pm + em, elem_mit(dmg[4] + dmg[0] * phys_shift[3], 3))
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
                let m = (lo + hi) * 0.5;
                *(if drain_h(m) >= 1.0 { &mut hi } else { &mut lo }) = m;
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
    let mana_rec_rate = v.mult(K::ManaRecoveryRate, none);
    let mana_regen =
        (v.eval(K::ManaRegen, none, base_mr) * mom_m * as_mult * mana_rec_rate).max(0.0);

    let evade_chance = if has_us {
        Some(0.0)
    } else {
        compute_evade_chance(evasion, build.scenario.enemy_accuracy)
    };
    let block_cap = (INHERENT_BLOCK_CHANCE_MAX + v.base(K::MaxBlock, none)).clamp(0.0, 75.0);
    let block_chance = v
        .eval(K::BlockChance, none, build.base_block_chance)
        .clamp(0.0, block_cap);
    let deflect_pct = v.eval(K::DeflectionFromEvasion, none, 0.0).max(0.0);
    let deflect_red = (0.40 + v.eval(K::DeflectedDamagePct, none, 0.0) / 100.0).clamp(0.0, 0.90);
    snap.block_chance = block_chance;
    let deflect_mult = build
        .scenario
        .enemy_accuracy
        .filter(|a| deflect_pct > 0.0 && evasion > 0.0 && a.is_finite() && *a >= 0.0)
        .map_or(1.0, |acc| {
            let r = evasion * deflect_pct / 100.0;
            let p = if acc == 0.0 {
                1.0
            } else {
                (r / (r + 4.0 * acc)).clamp(0.0, 1.0)
            };
            1.0 - p * deflect_red
        });
    let ehp = build
        .scenario
        .enemy_hit_damage
        .filter(|d| d.iter().all(|v| v.is_finite() && *v >= 0.0) && d.iter().sum::<f64>() > 0.0)
        .and_then(|dmg| {
            let (nc, ch) = split_hit(dmg);
            let drain = (drain_ratio(nc, full_pool) + drain_ratio(ch, chaos_pool)) * deflect_mult;
            let hp = ((1.0 - evade_chance? / 100.0) * (1.0 - block_chance / 100.0)).max(1e-9);
            Some(if drain == 0.0 {
                f64::INFINITY
            } else {
                (dmg.iter().sum::<f64>() / drain) / hp
            })
        });

    let vu = mods.view(TargetSel::Player, &snap);
    let spirit = vu.eval(K::Spirit, none, 0.0).max(0.0);
    let movement_speed = (100.0 + vu.inc(K::Speed, TM::MOVE) + vu.inc(K::MovementSpeed, none))
        .max(0.0)
        * vu.more(K::MovementSpeed, none);
    let es_delay_speed = (1.0 - vu.inc(K::EsRechargeDelay, none) / 100.0).max(0.1);
    let es_recharge_delay = 4.0 / es_delay_speed;
    let stun_threshold =
        vu.eval(K::StunThreshold, none, max_life).max(0.0) * if has_us { 2.0 } else { 1.0 };
    let ailment_threshold = vu.eval(K::AilmentThreshold, none, max_life).max(0.0);
    let max_rage = vu.eval(K::MaxRage, none, 30.0).max(0.0);
    let crit_damage_reduction = vu.eval(K::CritDamageReduction, none, 0.0).clamp(0.0, 100.0);
    let life_recoup = vu.eval(K::LifeRecoup, TM::PHYS, 0.0).max(0.0);
    let mana_recoup = vu.eval(K::ManaRecoup, none, 0.0).max(0.0);
    let life_leech_amount = 100.0 * vu.mult(K::LifeLeechAmount, TM::LIFE);
    let max_ward = vu.eval(K::Ward, none, 0.0).max(0.0);
    let thorns_damage = vu.eval(K::Thorns, TM::THORNS, 0.0).max(0.0);
    let reservation_efficiency = 100.0 * vu.mult(K::ReservationEfficiency, none);
    let flask_recovery_mult = 100.0 * vu.mult(K::FlaskRecovery, TM::FLASK | TM::LIFE);
    let charm_utility_mult = 100.0 * vu.mult(K::CharmUtility, TM::CHARM);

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
            spirit,
            movement_speed,
            es_recharge_delay,
            stun_threshold,
            ailment_threshold,
            max_rage,
            crit_damage_reduction,
            life_recoup,
            mana_recoup,
            life_leech_amount,
            max_ward,
            thorns_damage,
            reservation_efficiency,
            flask_recovery_mult,
            charm_utility_mult,
        },
        snap,
    )
}
