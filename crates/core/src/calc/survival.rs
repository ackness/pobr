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
    pub flask_mana_recovery_mult: f64,
    pub flask_life_recovery_rate_mult: f64,
    pub flask_mana_recovery_rate_mult: f64,
    pub flask_es_recovery_mult: f64,
    pub flask_instant_pct: f64,
    pub flask_charge_on_kill_chance: f64,
    pub charm_utility_mult: f64,
    pub charm_life_recovery: f64,
    pub charm_mana_recovery: f64,
    pub charm_spirit_duration: f64,
    pub guard_pool: f64,
    pub life_on_kill: f64,
    pub mana_on_kill: f64,
    pub life_on_block: f64,
    pub mana_on_block: f64,
    pub es_on_block: f64,
    pub life_gain_on_hit: f64,
    pub warcry_recovery_pct: f64,
    pub banner_recovery_pct: f64,
    pub es_regen: f64,
    pub freeze_threshold: f64,
    pub self_ailment_duration_mult: f64,
    pub self_ailment_avoidance: f64,
    pub self_immunity_count: f64,
    pub curse_effect_on_self: f64,
    pub blind_effect: f64,
    pub rage_on_hit: f64,
    pub glory_gen_mult: f64,
    pub meta_energy_gen_mult: f64,
    pub remnant_effect_mult: f64,
    pub mana_remnant_gain: f64,
    pub archon_effect_mult: f64,
    pub parry_debuff_mult: f64,
    pub max_frenzy_charges: f64,
    pub max_power_charges: f64,
    pub max_endurance_charges: f64,
    pub charge_gen_chance: f64,
    pub enemy_unlucky_damage_chance: f64,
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

    let mut defs = [[0.0_f64; 3]; 6];
    let mut accum = |s: SlotKind, id: &str, v: [f64; 3]| {
        let k = match s {
            SlotKind::Armour if id.contains("/BodyArmours/") => 0,
            SlotKind::Armour if id.contains("/Helmets/") => 1,
            SlotKind::Shield | SlotKind::WeaponOff if id.contains("/Shields/") => 2,
            SlotKind::WeaponOff if id.contains("/Foci/") || id.contains("/Focii/") => 3,
            SlotKind::Armour if id.contains("/Boots/") => 4,
            SlotKind::Armour if id.contains("/Gloves/") => 5,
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
    let [b, h, sh, f, bt, gl] = defs;
    (
        snap.body_armour,
        snap.body_evasion,
        snap.body_es,
        snap.helmet_armour,
        snap.helmet_evasion,
        snap.helmet_es,
        snap.boots_armour,
        snap.boots_evasion,
        snap.boots_es,
        snap.gloves_armour,
    ) = (
        b[0], b[1], b[2], h[0], h[1], h[2], bt[0], bt[1], bt[2], gl[0],
    );
    (snap.shield_armour, snap.shield_evasion, snap.focus_es) = (sh[0], sh[1], f[2]);

    let none = TM::NONE;
    snap.surrounded_offset = mods
        .view(TargetSel::Player, &snap)
        .base(K::SurroundedOffset, none);
    let (all_ll, flk_alw, ci_flag, fm_ll) = {
        let vf = mods.view(TargetSel::Player, &snap);
        (
            vf.flag(F::AlwaysLowLife, none),
            vf.flag(F::FlaskAlwaysActive, none),
            vf.flag(F::ChaosInoculation, none),
            vf.flag(F::FullManaOnLowMana, none),
        )
    };
    snap.always_low_life = all_ll;
    snap.flask_always_active = flk_alw;
    snap.full_mana_on_low_mana = fm_ll;
    if ci_flag {
        snap.conditions.insert(ConditionKey::OnFullLife);
    }
    let v0 = mods.view(TargetSel::Player, &snap);
    let [
        has_ci,
        has_eb,
        has_ir,
        has_bm,
        has_mom,
        has_gb,
        has_us,
        has_iw,
    ] = [
        F::ChaosInoculation,
        F::EldritchBattery,
        F::IronReflexes,
        F::BloodMagic,
        F::MindOverMatter,
        F::GiantsBlood,
        F::UnwaveringStance,
        F::IndomitableWill,
    ]
    .map(|f| v0.flag(f, none));
    let (cls_str, cls_dex, cls_int) = class_base_attributes(&build.class_name);
    let all_attr = v0.eval(K::AllAttributes, none, 0.0);
    (snap.strength, snap.dexterity, snap.intelligence) = (
        v0.eval(K::Strength, none, cls_str + all_attr),
        v0.eval(K::Dexterity, none, cls_dex + all_attr),
        v0.eval(K::Intelligence, none, cls_int + all_attr),
    );
    snap.indomitable_will = has_iw;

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
            (h[idx], TM::HELMET),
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
    let spirit = {
        let vs = mods.view(TargetSel::Player, &snap);
        if vs.flag(F::SpiritDoesNotExist, none) {
            0.0
        } else {
            vs.eval(K::Spirit, none, 0.0).max(0.0)
        }
    };
    snap.spirit = spirit;
    let (arm_b, eva_b) = (
        slot_bonus(K::SlotArmourPct, K::Armour, 0, &snap),
        slot_bonus(K::SlotEvasionPct, K::Evasion, 1, &snap),
    );
    let v_def = mods.view(TargetSel::Player, &snap);
    let base_arm_total = build.base_armour + extra_base_armour;
    let (armour_raw, evasion) = if has_ir {
        let ir = base_arm_total + (build.base_evasion + v_def.base(K::Evasion, none)).max(0.0);
        ((v_def.eval(K::Armour, none, ir) + arm_b).max(0.0), 0.0)
    } else {
        (
            (v_def.eval(K::Armour, none, base_arm_total) + arm_b).max(0.0),
            (v_def.eval(K::Evasion, none, build.base_evasion) + eva_b).max(0.0),
        )
    };
    let no_charms = v_def.flag(F::CannotUseCharms, none);
    let dbl_arm = !no_charms && v_def.flag(F::DefendWithDoubleArmour, none);
    let defend_arm_pct = v_def.agg(K::ArmourDefendPct, none).3.unwrap_or(0.0);
    let armour = {
        let a = if dbl_arm {
            armour_raw * 2.0
        } else {
            armour_raw
        };
        if defend_arm_pct > 0.0 {
            a * (defend_arm_pct / 100.0)
        } else {
            a
        }
    };
    (snap.armour, snap.evasion) = (armour, evasion);

    // Intimidate is one enemy state even if several sources overlap.
    let p = mods.view(TargetSel::Player, &snap);
    if snap.has_cond(ConditionKey::EnemyIntimidated) || p.flag(F::Intimidate, none) {
        snap.intimidate_pct = 10. * p.mult(K::IntimidateEffect, none);
    }
    let v = mods.view(TargetSel::Player, &snap);
    const NON_PHYS: [D; 4] = [D::Fire, D::Cold, D::Lightning, D::Chaos];
    let penalty = build.scenario.base_resistance_penalty;
    let no_lit_res = v.flag(F::NoLightningResForLightning, none);
    let mut resists = NON_PHYS.map(|dt| {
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
    let raw_lit_res = resists[2];
    if no_lit_res {
        resists[2] = 0.0;
    }

    let dt_mult = v.mult(K::DamageTaken, none).max(1e-9);
    let flat_phys_taken = v.base(K::DamageTaken, TM::PHYS);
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
    let es_bypass = (v.eval(K::EsBypassPct, none, 0.0) / 100.0).clamp(0.0, 1.0);
    let eff_es = max_es * (1.0 - es_bypass);
    let guard_pool = v.eval(K::GuardPool, none, 0.0).max(0.0);
    let active_guard = if snap.has_cond(ConditionKey::GuardActive) {
        guard_pool
    } else {
        0.0
    };
    let full_pool = (max_life + eff_es + mom_pool + active_guard).max(0.0);
    let es_chaos_cap = if build.scenario.chaos_no_double_es_loss {
        eff_es
    } else {
        eff_es * 0.5
    };
    let chaos_pool = (max_life + es_chaos_cap + mom_pool + active_guard).max(0.0);

    let armour_for_elem = build.scenario.armour_applies_to_elem;
    let low_res_cnt = resists[..3].iter().filter(|&&r| r < 50.0).count() as f64;
    let per_low_res_pct = v.eval(K::ArmourToElemPerLowRes, none, 0.0).max(0.0) * low_res_cnt;
    let ev_dr_armour = |dt: D| {
        evasion
            * v.eval(K::ChaosDrFromEvasion, TM::damage_ctx(dt), 0.0)
                .max(0.0)
            / 100.0
    };
    let chaos_from_armour = if v.flag(F::ArmourAppliesToChaos, none) {
        armour
    } else {
        0.0
    };
    let elem_armour = NON_PHYS.map(|dt| {
        if dt == D::Chaos {
            ev_dr_armour(dt) + chaos_from_armour
        } else {
            let pct = if armour_for_elem {
                100.0
            } else {
                v.eval(K::ArmourAppliesToElem, TM::damage_ctx(dt), 0.0)
                    .max(0.0)
                    + per_low_res_pct
            };
            armour * pct / 100.0 + ev_dr_armour(dt)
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
            (p * (1.0 - phys_dr_with_overwhelm(phys_arm, p, base_pdr, ovw)) * dt_mult
                + flat_phys_taken)
                .max(0.0)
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
        solve_armoured_max_hit(
            (full_pool - flat_phys_taken).max(0.0),
            phys_arm,
            base_pdr,
            ovw,
            dt_mult,
        )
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

    let rage_degen_pct = v.eval(K::RageLifeDegenPct, none, 0.0).max(0.0);
    let cur_rage = snap.var(crate::rules::ScenarioVar::Rage).max(0.0);
    let as_mult = if snap.has_cond(ConditionKey::ArcaneSurge) {
        1.0 + 0.20 * (1.0 + v.inc(K::BuffEffect, TM::ARCANE_SURGE) / 100.0).max(0.0)
    } else {
        1.0
    };
    let as_to_life = v.flag(F::ArcaneSurgeToLifeRegen, none);
    let life_as_mult = if as_to_life { as_mult } else { 1.0 };
    let mana_as_mult = if as_to_life { 1.0 } else { as_mult };
    let life_regen = ((v.eval(K::LifeRegen, none, 0.0)
        + max_life * (v.eval(K::LifeRegenPct, none, 0.0) / 100.0) * v.mult(K::LifeRegen, none))
        * life_as_mult
        - max_life * (rage_degen_pct * cur_rage / 100.0))
        .max(0.0);
    let base_mr = if v.flag(F::NoInherentManaRegen, none) {
        0.0
    } else {
        max_mana * INHERENT_MANA_REGEN_FRAC_PS
    };
    let mom_m = if has_mom { 0.5 } else { 1.0 };
    let mana_rec_rate = v.mult(K::ManaRecoveryRate, none);
    let mana_degen = max_mana * (v.eval(K::ManaDegenPct, none, 0.0).max(0.0) / 100.0);
    let mana_regen = (v.eval(K::ManaRegen, none, base_mr) * mom_m * mana_as_mult * mana_rec_rate
        - mana_degen)
        .max(0.0);

    let blind_effect = (100.0 + v.inc(K::BlindEffect, TM::BLIND)).max(0.0);
    let enemy_blinded = snap.has_cond(ConditionKey::EnemyBlinded) || v.flag(F::BlindOnHit, none);
    let eff_enemy_acc = build.scenario.enemy_accuracy.map(|a| {
        if enemy_blinded {
            a * (1.0 - (0.20 * blind_effect / 100.0).clamp(0.0, 0.80))
        } else {
            a
        }
    });
    let evade_chance = if has_us {
        Some(0.0)
    } else {
        compute_evade_chance(evasion, eff_enemy_acc)
    };
    let (max_blk_base, _, _, max_blk_ov) = v.agg(K::MaxBlock, none);
    let block_cap = max_blk_ov
        .unwrap_or(INHERENT_BLOCK_CHANCE_MAX + max_blk_base)
        .clamp(0.0, 75.0);
    let raw_block = v
        .eval(K::BlockChance, none, build.base_block_chance)
        .clamp(0.0, block_cap);
    let blk_luck = v.base(K::BlockChanceLuck, none);
    let block_chance = if blk_luck > 0.0 {
        let p = raw_block / 100.0;
        (1.0 - (1.0 - p) * (1.0 - p)) * 100.0
    } else if blk_luck < 0.0 {
        let p = raw_block / 100.0;
        (p * p) * 100.0
    } else {
        raw_block
    };
    let deflect_ev_pct = v.eval(K::DeflectionFromEvasion, none, 0.0).max(0.0);
    let deflect_arm_pct = v.eval(K::DeflectionFromArmour, none, 0.0).max(0.0);
    let deflect_rating = evasion * deflect_ev_pct / 100.0 + armour * deflect_arm_pct / 100.0;
    let deflect_red = (0.40 + v.eval(K::DeflectedDamagePct, none, 0.0) / 100.0).clamp(0.0, 0.90);
    let block_dmg_taken = (v.eval(K::BlockDamageTakenPct, none, 0.0) / 100.0).clamp(0.0, 1.0);
    snap.block_chance = block_chance;
    snap.lightning_resist = raw_lit_res;
    let deflect_mult = eff_enemy_acc
        .filter(|a| deflect_rating > 0.0 && a.is_finite() && *a >= 0.0)
        .map_or(1.0, |acc| {
            let p = if acc == 0.0 {
                1.0
            } else {
                (deflect_rating / (deflect_rating + 4.0 * acc)).clamp(0.0, 1.0)
            };
            1.0 - p * deflect_red
        });
    let ehp = build.scenario.enemy_hit().and_then(|dmg| {
        let dealt = mods.view(TargetSel::Enemy, &snap).mult(K::Damage, none);
        let (nc, ch) = split_hit(dmg.map(|v| v * dealt));
        let drain = (drain_ratio(nc, full_pool) + drain_ratio(ch, chaos_pool)) * deflect_mult;
        let eff_block = (block_chance / 100.0) * (1.0 - block_dmg_taken);
        let hp = ((1.0 - evade_chance? / 100.0) * (1.0 - eff_block)).max(1e-9);
        Some(if drain == 0.0 {
            f64::INFINITY
        } else {
            (dmg.iter().sum::<f64>() / drain) / hp
        })
    });

    let vu = mods.view(TargetSel::Player, &snap);
    let move_only_speed = vu.inc(K::Speed, TM::MOVE) - vu.inc(K::Speed, none);
    let movement_speed = (100.0 + move_only_speed + vu.inc(K::MovementSpeed, none)).max(0.0)
        * vu.more(K::MovementSpeed, none);
    let es_delay_speed = (1.0 - vu.inc(K::EsRechargeDelay, none) / 100.0).max(0.1);
    let es_recharge_delay = if !no_charms
        && snap.has_cond(ConditionKey::CharmActive)
        && vu.flag(F::CharmStartsEsRecharge, none)
    {
        0.0
    } else {
        4.0 / es_delay_speed
    };
    let arm_to_stun = armour * vu.eval(K::ArmourToStunThreshold, none, 0.0).max(0.0) / 100.0;
    let stun_threshold = vu
        .eval(K::StunThreshold, none, max_life + arm_to_stun)
        .max(0.0)
        * if has_us { 2.0 } else { 1.0 };
    let ev_to_ailment = evasion * vu.eval(K::EvasionToAilmentThreshold, none, 0.0).max(0.0) / 100.0;
    let ailment_threshold = vu
        .eval(K::AilmentThreshold, none, max_life + ev_to_ailment)
        .max(0.0);
    let freeze_threshold = vu
        .eval(K::FreezeThreshold, TM::FREEZE, ailment_threshold)
        .max(0.0);
    let max_rage = vu.eval(K::MaxRage, none, 30.0).max(0.0);
    let crit_damage_reduction = if vu.flag(F::NoExtraCritDamageTaken, none) {
        100.0
    } else {
        vu.eval(K::CritDamageReduction, none, 0.0).clamp(0.0, 100.0)
    };
    let life_recoup = vu.eval(K::LifeRecoup, TM::PHYS, 0.0).max(0.0);
    let mana_recoup = vu.eval(K::ManaRecoup, none, 0.0).max(0.0);
    let life_leech_amount = 100.0 * vu.mult(K::LifeLeechAmount, TM::LIFE);
    let body_ward = ((snap.body_armour + snap.body_evasion) / 5.0).floor()
        * vu.base(K::WardFromBodyDef, TM::BODY_ARMOUR).max(0.0)
        + (snap.body_es / 5.0).floor() * vu.base(K::WardFromBodyDef, TM::ES).max(0.0);
    let max_ward = vu.eval(K::Ward, none, body_ward).max(0.0);
    let thorns_damage = vu.eval(K::Thorns, TM::THORNS, 0.0).max(0.0);
    let reservation_efficiency = 100.0 * vu.mult(K::ReservationEfficiency, none);
    let mana_reg_to_flask = if vu.flag(F::ManaRegenToManaFlask, none) {
        vu.inc(K::ManaRegen, none).max(0.0)
    } else {
        0.0
    };
    let flask_recovery_mult = (100.0 + vu.inc(K::FlaskRecovery, TM::FLASK | TM::LIFE)).max(0.0)
        * vu.more(K::FlaskRecovery, TM::FLASK | TM::LIFE);
    let flask_mana_recovery_mult = if vu.flag(F::FlaskNoManaRecovery, none) {
        0.0
    } else {
        (100.0 + vu.inc(K::FlaskRecovery, TM::FLASK | TM::MANA) + mana_reg_to_flask).max(0.0)
            * vu.more(K::FlaskRecovery, TM::FLASK | TM::MANA)
    };
    let flask_es_recovery_mult = if vu.flag(F::LifeFlaskRecoversEs, none) {
        flask_recovery_mult
    } else {
        0.0
    };
    let flask_instant_pct = vu
        .eval(K::FlaskInstantPct, TM::FLASK, 0.0)
        .clamp(0.0, 100.0);
    let flask_charge_on_kill_chance = vu
        .eval(K::FlaskChargeOnKillChance, TM::FLASK, 0.0)
        .clamp(0.0, 100.0);
    let charm_utility_mult = if no_charms {
        0.0
    } else {
        100.0 * vu.mult(K::CharmUtility, TM::CHARM)
    };
    let charm_scale = charm_utility_mult / 100.0;
    let charm_life_recovery = vu
        .eval(K::CharmRecovery, TM::CHARM | TM::LIFE, 0.0)
        .max(0.0)
        * charm_scale;
    let charm_mana_recovery = vu
        .eval(K::CharmRecovery, TM::CHARM | TM::MANA, 0.0)
        .max(0.0)
        * charm_scale;
    let charm_spirit_duration = vu.eval(K::CharmSpiritDuration, TM::CHARM, 0.0).max(0.0)
        * charm_scale
        * vu.mult(K::ItemDuration, TM::CHARM);
    let life_on_kill = (vu.eval(K::LifeOnKillFlat, TM::LIFE, 0.0)
        + max_life * vu.eval(K::LifeOnKillPct, TM::LIFE, 0.0) / 100.0)
        .max(0.0);
    let mana_on_kill = (vu.eval(K::ManaOnKillFlat, TM::MANA, 0.0)
        + max_mana * vu.eval(K::ManaOnKillPct, TM::MANA, 0.0) / 100.0)
        .max(0.0);
    let life_on_block = vu.eval(K::BlockRecovery, TM::LIFE, 0.0).max(0.0);
    let mana_on_block = vu.eval(K::BlockRecovery, TM::MANA, 0.0).max(0.0);
    let es_on_block = vu.eval(K::BlockRecovery, TM::ES, 0.0).max(0.0);
    let life_gain_on_hit = vu.eval(K::LifeGainOnHit, TM::LIFE, 0.0).max(0.0);
    let warcry_recovery_pct = vu.eval(K::WarcryRecoveryPct, TM::WARCRY, 0.0).max(0.0);
    let banner_recovery_pct = (vu.eval(K::BannerRecoveryPct, TM::BANNER | TM::LIFE, 0.0)
        + vu.eval(K::BannerRecoveryPct, TM::BANNER | TM::MANA, 0.0))
    .max(0.0);
    let es_regen = (if snap.has_cond(ConditionKey::BeenHitRecently) {
        (evasion * vu.eval(K::EsRegenFromEvasion, TM::ES, 0.0) / 100.0).max(0.0)
    } else {
        0.0
    }) + if vu.flag(F::ZealotsOath, none) {
        life_regen
    } else {
        0.0
    };
    let self_ail_ctx =
        TM::AILMENT | TM::CHILL | TM::FREEZE | TM::IGNITE | TM::SHOCK | TM::BLEED | TM::POISON;
    let self_ailment_duration_mult = 100.0 * vu.mult(K::SelfAilmentDuration, TM::AILMENT);
    let self_ailment_avoidance = vu
        .eval(K::SelfAilmentAvoidance, TM::AILMENT | TM::ELEM, 0.0)
        .clamp(0.0, 100.0);
    let self_immunity_count = vu.base(K::SelfImmunity, self_ail_ctx).max(0.0);
    let curse_effect_on_self = (100.0 + vu.inc(K::CurseEffectOnSelf, none)).max(0.0);
    let rage_on_hit = vu.eval(K::RageOnHit, TM::MELEE, 0.0).max(0.0);
    let glory_gen_mult = 100.0 * vu.mult(K::GloryGen, TM::BANNER | TM::GLORY);
    let meta_energy_gen_mult = 100.0 * vu.mult(K::MetaEnergyGen, TM::TRIGGERED);
    let remnant_effect_mult = 100.0 * vu.mult(K::RemnantEffect, none);
    let mana_remnant_gain =
        vu.eval(K::ManaRemnantGain, TM::MANA, 0.0).max(0.0) * (remnant_effect_mult / 100.0);
    let archon_effect_mult = 100.0 * vu.mult(K::ArchonEffect, TM::ARCHON);
    let parry_debuff_mult = 100.0 * vu.mult(K::ParryEffect, none);
    let max_frenzy_charges = vu.eval(K::MaxCharges, TM::FRENZY, 3.0).max(0.0);
    let max_power_charges = vu.eval(K::MaxCharges, TM::POWER, 3.0).max(0.0);
    let max_endurance_charges = vu.eval(K::MaxCharges, TM::ENDURANCE, 3.0).max(0.0);
    let charge_gen_chance = vu.eval(K::ChargeGenChance, none, 0.0).max(0.0);
    let enemy_unlucky_damage_chance = vu
        .eval(K::EnemyUnluckyDamageChance, TM::CHARM, 0.0)
        .clamp(0.0, 100.0);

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
            flask_mana_recovery_mult,
            flask_life_recovery_rate_mult: 100.0
                * vu.mult(K::FlaskRecoveryRate, TM::FLASK | TM::LIFE),
            flask_mana_recovery_rate_mult: 100.0
                * vu.mult(K::FlaskRecoveryRate, TM::FLASK | TM::MANA),
            flask_es_recovery_mult,
            flask_instant_pct,
            flask_charge_on_kill_chance,
            charm_utility_mult,
            charm_life_recovery,
            charm_mana_recovery,
            charm_spirit_duration,
            guard_pool,
            life_on_kill,
            mana_on_kill,
            life_on_block,
            mana_on_block,
            es_on_block,
            life_gain_on_hit,
            warcry_recovery_pct,
            banner_recovery_pct,
            es_regen,
            freeze_threshold,
            self_ailment_duration_mult,
            self_ailment_avoidance,
            self_immunity_count,
            curse_effect_on_self,
            blind_effect,
            rage_on_hit,
            glory_gen_mult,
            meta_energy_gen_mult,
            remnant_effect_mult,
            mana_remnant_gain,
            archon_effect_mult,
            parry_debuff_mult,
            max_frenzy_charges,
            max_power_charges,
            max_endurance_charges,
            charge_gen_chance,
            enemy_unlucky_damage_chance,
        },
        snap,
    )
}
