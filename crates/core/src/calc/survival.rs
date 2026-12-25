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
    pub fire_res: f64,
    pub cold_res: f64,
    pub lightning_res: f64,
    pub chaos_res: f64,
    pub phys_max_hit: f64,
    pub fire_max_hit: f64,
    pub cold_max_hit: f64,
    pub lightning_max_hit: f64,
    pub chaos_max_hit: f64,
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

#[allow(clippy::too_many_arguments)]
fn compute_ehp(
    hit_damage: Option<[f64; 5]>,
    full_pool: f64,
    chaos_pool: f64,
    armour: f64,
    base_pdr: f64,
    overwhelm_pct: f64,
    armour_applies_to_elem: bool,
    elem_armour_mult: [f64; 4],
    resists: [f64; 4],
    dt_mult: f64,
    evade_chance: Option<f64>,
    block_chance: f64,
    deflect_mult: f64,
) -> Option<f64> {
    let dmg = hit_damage?;
    if dmg.iter().any(|v| !v.is_finite() || *v < 0.0) {
        return None;
    }
    let total_raw: f64 = dmg.iter().sum();
    if total_raw <= 0.0 {
        return None;
    }
    let evade_pct = evade_chance?;

    let phys_taken = if dmg[0] > 0.0 {
        let dr = phys_dr_with_overwhelm(
            if armour_applies_to_elem { 0.0 } else { armour },
            dmg[0],
            base_pdr,
            overwhelm_pct,
        );
        dmg[0] * (1.0 - dr) * dt_mult
    } else {
        0.0
    };

    let mut non_phys_taken = [0.0; 4];
    for i in 0..4 {
        let raw = dmg[i + 1];
        if raw > 0.0 {
            let post_res = raw * (1.0 - resists[i] / 100.0).max(0.0);
            let eff_arm = armour * elem_armour_mult[i];
            let arm_mult = if eff_arm > 0.0 {
                1.0 - phys_dr_with_overwhelm(eff_arm, post_res, 0.0, 0.0)
            } else {
                1.0
            };
            non_phys_taken[i] = post_res * arm_mult * dt_mult;
        }
    }
    let elem_taken: f64 = non_phys_taken[..3].iter().sum();
    let chaos_taken = non_phys_taken[3];

    let non_chaos_drain = if full_pool > 0.0 {
        (phys_taken + elem_taken) * deflect_mult / full_pool
    } else if phys_taken + elem_taken > 0.0 {
        return Some(0.0);
    } else {
        0.0
    };
    let chaos_drain = if chaos_pool > 0.0 {
        chaos_taken * deflect_mult / chaos_pool
    } else if chaos_taken > 0.0 {
        return Some(0.0);
    } else {
        0.0
    };
    let total_drain_per_hit = non_chaos_drain + chaos_drain;
    if total_drain_per_hit <= 0.0 {
        return Some(f64::INFINITY);
    }
    let raw_ehp = total_raw / total_drain_per_hit;
    let hit_through_prob = ((1.0 - evade_pct / 100.0) * (1.0 - block_chance / 100.0)).max(1e-9);
    Some(raw_ehp / hit_through_prob)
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
    let mods = &actors.mods;
    let mut snap = StatSnapshot::from_build(build);

    // Populate settled per-slot defences first so `PerStat`/`InvPerStat` mods evaluate naturally.
    let sum_slot_def = |pred: fn(SlotKind, &str) -> bool| -> [f64; 3] {
        let mut tot = [0.0; 3];
        let mut add = |v: [f64; 3]| (0..3).for_each(|i| tot[i] += v[i]);
        if !build.resolved_slot_defences.is_empty() {
            for (s, id, v) in &build.resolved_slot_defences {
                if pred(*s, id) {
                    add(*v);
                }
            }
        } else {
            for (s, id) in &build.equipped_bases {
                if pred(*s, id)
                    && let Some((_, _, v)) = build
                        .item_armour_overrides
                        .iter()
                        .find(|(os, oid, _)| os == s && oid == id)
                {
                    add([v[0], v[1], v[2]]);
                }
            }
        }
        tot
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

    let ev = |k, ctx, s: &StatSnapshot, d| mods.eval(TargetSel::Player, k, ctx, s, d);
    let bs = |k, ctx, s: &StatSnapshot| mods.base_sum(TargetSel::Player, k, ctx, s);
    let inc = |k, ctx, s: &StatSnapshot| mods.inc_sum(TargetSel::Player, k, ctx, s);
    let more = |k, ctx, s: &StatSnapshot| mods.more_mult(TargetSel::Player, k, ctx, s);
    let flag = |f, s: &StatSnapshot| mods.has_flag(TargetSel::Player, f, TagMask::NONE, s);
    let none = TagMask::NONE;

    let has_ci = flag(FlagId::ChaosInoculation, &snap);
    let has_eb = flag(FlagId::EldritchBattery, &snap);
    let has_ir = flag(FlagId::IronReflexes, &snap);
    let has_bm = flag(FlagId::BloodMagic, &snap);
    let has_mom = flag(FlagId::MindOverMatter, &snap);

    let (cls_str, cls_dex, cls_int) = class_base_attributes(&build.class_name);
    let all_attr = ev(ModKey::AllAttributes, none, &snap, 0.0);
    snap.strength = ev(ModKey::Strength, none, &snap, cls_str + all_attr);
    snap.dexterity = ev(ModKey::Dexterity, none, &snap, cls_dex + all_attr);
    snap.intelligence = ev(ModKey::Intelligence, none, &snap, cls_int + all_attr);

    let life_to_es_frac = (ev(ModKey::LifeToEsPct, none, &snap, 0.0) / 100.0).clamp(0.0, 1.0);
    let total_base_life =
        (build.base_life + snap.strength.max(0.0) * 2.0 + bs(ModKey::Life, none, &snap)).max(0.0);
    let converted_life_base = if !has_ci && life_to_es_frac > 0.0 {
        total_base_life * life_to_es_frac
    } else {
        0.0
    };
    let max_life = if has_ci {
        1.0
    } else {
        ((total_base_life - converted_life_base)
            * (1.0 + inc(ModKey::Life, none, &snap) / 100.0)
            * more(ModKey::Life, none, &snap))
        .max(1.0)
    };
    snap.max_life = max_life;

    let slot_pct = |k, mask, s: &StatSnapshot| ev(k, mask, s, 0.0) / 100.0;
    let eff_base_es = build.base_es + converted_life_base;
    let flat_es_mods = bs(ModKey::EnergyShield, none, &snap);
    let slot_es_bonus = (shield_def[2] * slot_pct(ModKey::SlotEsPct, TagMask::SHIELD, &snap)
        + focus_def[2] * slot_pct(ModKey::SlotEsPct, TagMask::FOCUS, &snap))
        * more(ModKey::EnergyShield, none, &snap);
    let raw_es = ev(ModKey::EnergyShield, none, &snap, eff_base_es) + slot_es_bonus;
    let (max_es, eb_mana_base) = if has_eb {
        (0.0, (eff_base_es + flat_es_mods).max(0.0))
    } else {
        (raw_es.max(0.0), 0.0)
    };
    snap.max_es = max_es;

    let max_mana = if has_bm {
        0.0
    } else {
        ev(
            ModKey::Mana,
            none,
            &snap,
            build.base_mana + snap.intelligence.max(0.0) * 2.0 + eb_mana_base,
        )
    };
    snap.max_mana = max_mana;

    // Evasion & Armour (Subterfuge Mask via PerStat(HelmetEs), EvasionWhileEs via StatThresh(MaxEs > 0)).
    let slot_armour_bonus = (body_def[0]
        * slot_pct(ModKey::SlotArmourPct, TagMask::BODY_ARMOUR, &snap)
        + shield_def[0] * slot_pct(ModKey::SlotArmourPct, TagMask::SHIELD, &snap))
        * more(ModKey::Armour, none, &snap);
    let raw_armour =
        (ev(ModKey::Armour, none, &snap, build.base_armour) + slot_armour_bonus).max(0.0);
    let flat_evasion_mods = bs(ModKey::Evasion, none, &snap);
    let slot_eva_bonus = (body_def[1]
        * slot_pct(ModKey::SlotEvasionPct, TagMask::BODY_ARMOUR, &snap)
        + shield_def[1] * slot_pct(ModKey::SlotEvasionPct, TagMask::SHIELD, &snap))
        * more(ModKey::Evasion, none, &snap);
    let raw_evasion =
        (ev(ModKey::Evasion, none, &snap, build.base_evasion) + slot_eva_bonus).max(0.0);
    let (armour, evasion) = if has_ir {
        let ir_base = build.base_armour + (build.base_evasion + flat_evasion_mods).max(0.0);
        (
            (ev(ModKey::Armour, none, &snap, ir_base) + slot_armour_bonus).max(0.0),
            0.0,
        )
    } else {
        (raw_armour, raw_evasion)
    };
    snap.armour = armour;
    snap.evasion = evasion;

    let penalty = build.scenario.base_resistance_penalty;
    let resolve_res = |dt: DamageType, is_elem: bool| -> f64 {
        let ctx = TagMask::damage_ctx(dt);
        let base_r = ev(
            ModKey::Resist,
            ctx,
            &snap,
            if is_elem { penalty } else { 0.0 },
        );
        let base_r = if !is_elem && flag(FlagId::ChaosResistDoubled, &snap) {
            base_r * 2.0
        } else {
            base_r
        };
        let max_bonus = ev(ModKey::MaxResist, ctx, &snap, 0.0);
        base_r.min((75.0 + max_bonus).clamp(0.0, 90.0))
    };
    let fire_res = resolve_res(DamageType::Fire, true);
    let cold_res = resolve_res(DamageType::Cold, true);
    let lightning_res = resolve_res(DamageType::Lightning, true);
    let chaos_res = if has_ci {
        100.0
    } else {
        resolve_res(DamageType::Chaos, false)
    };

    let dt_mult = ((1.0 + inc(ModKey::DamageTaken, none, &snap) / 100.0).max(0.0)
        * more(ModKey::DamageTaken, none, &snap))
    .max(1e-9);
    let base_pdr = ev(ModKey::PhysDamageReduction, none, &snap, 0.0);
    let mom_frac = if has_mom {
        1.0
    } else {
        (ev(ModKey::ManaBeforeLife, none, &snap, 0.0) / 100.0).clamp(0.0, 1.0)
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
    let elem_armour_mult = [
        DamageType::Fire,
        DamageType::Cold,
        DamageType::Lightning,
        DamageType::Chaos,
    ]
    .map(|dt| {
        if armour_for_elem && dt != DamageType::Chaos {
            1.0
        } else {
            (ev(
                ModKey::ArmourAppliesToElem,
                TagMask::damage_ctx(dt),
                &snap,
                0.0,
            ) / 100.0)
                .max(0.0)
        }
    });
    let phys_max_hit = solve_armoured_max_hit(
        full_pool,
        if armour_for_elem { 0.0 } else { armour },
        base_pdr,
        build.scenario.enemy_phys_overwhelm,
        dt_mult,
    );
    let mitigated_max_hit = |pool: f64, res: f64, arm_mult: f64| -> f64 {
        let res_taken = (1.0 - res / 100.0).max(1e-9);
        let eff_arm = armour * arm_mult;
        if eff_arm > 0.0 {
            solve_armoured_max_hit(pool, eff_arm, 0.0, 0.0, dt_mult) / res_taken
        } else {
            pool / (res_taken * dt_mult)
        }
    };
    let fire_max_hit = mitigated_max_hit(full_pool, fire_res, elem_armour_mult[0]);
    let cold_max_hit = mitigated_max_hit(full_pool, cold_res, elem_armour_mult[1]);
    let lightning_max_hit = mitigated_max_hit(full_pool, lightning_res, elem_armour_mult[2]);
    let chaos_max_hit = mitigated_max_hit(chaos_pool, chaos_res, elem_armour_mult[3]);
    let worst_max_hit = phys_max_hit
        .min(fire_max_hit)
        .min(cold_max_hit)
        .min(lightning_max_hit)
        .min(chaos_max_hit);

    let (chaos_es_absorbed, chaos_life_taken) =
        if has_ci || build.scenario.incoming_chaos_hit <= 0.0 {
            (0.0, 0.0)
        } else {
            let incoming = build.scenario.incoming_chaos_hit;
            let absorbed = incoming.min(es_chaos_cap);
            let after_es = (incoming - absorbed).max(0.0);
            let life_taken = if has_mom {
                (after_es - max_mana.max(0.0)).max(0.0)
            } else {
                after_es
            };
            (absorbed, life_taken)
        };

    let life_regen_pct_ps = ev(ModKey::LifeRegenPct, none, &snap, 0.0);
    let life_regen_flat = ev(ModKey::LifeRegen, none, &snap, 0.0);
    let life_regen_rate_mult = (1.0 + inc(ModKey::LifeRegen, none, &snap) / 100.0).max(0.0)
        * more(ModKey::LifeRegen, none, &snap);
    let life_regen =
        (life_regen_flat + max_life * (life_regen_pct_ps / 100.0) * life_regen_rate_mult).max(0.0);

    let mom_regen_mult = if has_mom { 0.5 } else { 1.0 };
    let arcane_surge_mult = if snap.has_cond(ConditionKey::ArcaneSurge) {
        let as_eff = (1.0 + inc(ModKey::BuffEffect, TagMask::ARCANE_SURGE, &snap) / 100.0).max(0.0);
        1.0 + 0.20 * as_eff
    } else {
        1.0
    };
    let mana_regen = (ev(
        ModKey::ManaRegen,
        none,
        &snap,
        max_mana * INHERENT_MANA_REGEN_FRAC_PS,
    ) * mom_regen_mult
        * arcane_surge_mult)
        .max(0.0);

    let evade_chance = compute_evade_chance(evasion, build.scenario.enemy_accuracy);
    let block_chance = ev(ModKey::BlockChance, none, &snap, build.base_block_chance)
        .clamp(0.0, INHERENT_BLOCK_CHANCE_MAX);
    snap.block_chance = block_chance;

    let deflect_pct = ev(ModKey::DeflectionFromEvasion, none, &snap, 0.0).max(0.0);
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
    let ehp = compute_ehp(
        build.scenario.enemy_hit_damage,
        full_pool,
        chaos_pool,
        armour,
        base_pdr,
        build.scenario.enemy_phys_overwhelm,
        armour_for_elem,
        elem_armour_mult,
        [fire_res, cold_res, lightning_res, chaos_res],
        dt_mult,
        evade_chance,
        block_chance,
        deflect_mult,
    );

    (
        Survival {
            max_life,
            max_mana,
            max_es,
            armour,
            evasion,
            fire_res,
            cold_res,
            lightning_res,
            chaos_res,
            phys_max_hit,
            fire_max_hit,
            cold_max_hit,
            lightning_max_hit,
            chaos_max_hit,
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
