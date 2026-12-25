//! Stage 6 survival calculations: resource pools, resistances, armour/overwhelm,
//! PoE2 evasion vs explicit/pack enemy accuracy, block, life/mana regen, and EHP.

use crate::types::{DamageType, SlotKind};

use super::{ActorInputs, BuildSpec, StatKey, TargetSel};

/// Inherent PoE2 mana regeneration rate (`character_inherent_mana_regeneration_rate_per_minute_% = 240`).
const INHERENT_MANA_REGEN_FRAC_PS: f64 = 0.04;
/// Inherent PoE2 maximum block chance (`BaseBlockChanceMax = 50`).
const INHERENT_BLOCK_CHANCE_MAX: f64 = 50.0;
/// PoE2 armour/PDR damage reduction cap before enemy physical overwhelm.
const PDR_CAP: f64 = 0.90;

/// Stage 6 output: resource pools, resistances, defences, recovery, max hits taken, and EHP.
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
    /// `None` when `evasion > 0.0` and `scenario.enemy_accuracy` is absent (never guessed).
    pub evade_chance: Option<f64>,
    pub block_chance: f64,
    /// Expected incoming raw damage to kill under explicit `scenario.enemy_hit_damage`
    /// and known avoidance. `None` when required scenario inputs are absent.
    pub ehp: Option<f64>,
    pub chaos_es_absorbed: f64,
    pub chaos_life_taken: f64,
}

/// Computes effective physical damage reduction fraction against a single hit of `hit_damage`.
/// Total DR (`base_pdr + armour_dr`) is capped at 90% before subtracting enemy overwhelm,
/// and the result is floored at 0% (overwhelm cannot make taken damage exceed 100%).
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

/// Solves PoB2 self-consistent armoured max hit (`ArmourRatio = 10`):
/// `H * (1 - max(0, min(0.90, base_pdr + A/(A + 10*H)) - ovw)) = pool / dt_mult`.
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
        let eff_dr = (base_pdr - ovw).max(0.0);
        return pool_eff / (1.0 - eff_dr);
    }

    // If even the 90% DR cap is completely overwhelmed, effective DR is always 0%.
    let eff_dr_at_cap = (PDR_CAP - ovw).max(0.0);
    if eff_dr_at_cap <= 0.0 {
        return pool_eff;
    }

    // Cap regime: H_cap = pool_eff / (1 - (0.90 - ovw)).
    let h_cap = pool_eff / (1.0 - eff_dr_at_cap);
    if base_pdr + armour / (armour + 10.0 * h_cap) >= PDR_CAP {
        return h_cap;
    }

    // Floor regime: if effective DR is already <= 0 at H = pool_eff, no mitigation applies.
    if ovw > base_pdr && base_pdr + armour / (armour + 10.0 * pool_eff) <= ovw {
        return pool_eff;
    }

    // Interior regime: ovw < base_pdr + A/(A + 10*H) < 0.90.
    // Solve H * (1 - base_pdr - A/(A + 10H) + ovw) = pool_eff:
    // 10*c*H^2 + (A*(c - 1) - 10*pool_eff)*H - A*pool_eff = 0.
    let c = (1.0 - base_pdr + ovw).max(1e-9);
    let qa = 10.0 * c;
    let qb = armour * (c - 1.0) - 10.0 * pool_eff;
    let qc = -armour * pool_eff;
    let disc = (qb * qb - 4.0 * qa * qc).max(0.0);
    ((-qb + disc.sqrt()) / (2.0 * qa)).max(0.0)
}

/// PoE2 defensive-side evade chance (%):
/// `monster_hit_chance = clamp(1 - 0.95 * evasion / (evasion + 4 * accuracy), 0.05, 1.0)`,
/// `evade_chance = (1 - monster_hit_chance) * 100`.
/// Returns `None` if `evasion > 0` and `enemy_accuracy` is absent or invalid.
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
    resists: [f64; 4], // [fire, cold, lightning, chaos]
    dt_mult: f64,
    evade_chance: Option<f64>,
    block_chance: f64,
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

    let mut elem_taken = 0.0;
    for (idx, &res) in resists[..3].iter().enumerate() {
        let raw = dmg[idx + 1];
        if raw > 0.0 {
            let armour_mult = if armour_applies_to_elem {
                1.0 - phys_dr_with_overwhelm(armour, raw, 0.0, 0.0)
            } else {
                1.0
            };
            let res_mult = (1.0 - res / 100.0).max(0.0);
            elem_taken += raw * res_mult * armour_mult * dt_mult;
        }
    }

    let chaos_taken = if dmg[4] > 0.0 {
        let res_mult = (1.0 - resists[3] / 100.0).max(0.0);
        dmg[4] * res_mult * dt_mult
    } else {
        0.0
    };

    let non_chaos_drain = if full_pool > 0.0 {
        (phys_taken + elem_taken) / full_pool
    } else if phys_taken + elem_taken > 0.0 {
        return Some(0.0);
    } else {
        0.0
    };
    let chaos_drain = if chaos_pool > 0.0 {
        chaos_taken / chaos_pool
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

/// PoE2 class base attributes `(str, dex, int)` from `passive_tree_meta.json`.
/// Returns `(0, 0, 0)` when `class_name` is empty/synthetic so unit tests stay exact.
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

pub(super) fn stage6_survival(build: &BuildSpec, actors: &ActorInputs) -> Survival {
    let has_flag = |stat: StatKey| actors.player_mods.has_flag(TargetSel::Player, stat);
    let has_ci = has_flag(StatKey::KeystoneChaosInoculation);
    let has_eb = has_flag(StatKey::KeystoneEldritchBattery);
    let has_ir = has_flag(StatKey::KeystoneIronReflexes);
    let has_bm = has_flag(StatKey::KeystoneBloodMagic);
    let has_mom = has_flag(StatKey::KeystoneMindOverMatter);

    let (cls_str, _cls_dex, cls_int) = class_base_attributes(&build.class_name);
    let all_attr = actors
        .player_mods
        .eval(TargetSel::Player, StatKey::AllAttributes, 0.0);
    let str_total =
        actors
            .player_mods
            .eval(TargetSel::Player, StatKey::Strength, cls_str + all_attr);
    let int_total =
        actors
            .player_mods
            .eval(TargetSel::Player, StatKey::Intelligence, cls_int + all_attr);

    // PoE2 attribute pool grants: +2 Life per Str, +2 Mana per Int.
    // PoE2 stat conversion (`maximum_life_%_to_convert_to_maximum_energy_shield`) splits base+flat
    // Life BEFORE global % increased/more Life vs ES scaling, so converted ES scales with ES mods.
    let life_to_es_frac = (actors
        .player_mods
        .eval(TargetSel::Player, StatKey::LifeToEsPct, 0.0)
        / 100.0)
        .clamp(0.0, 1.0);
    let total_base_life = (build.base_life
        + str_total.max(0.0) * 2.0
        + actors
            .player_mods
            .base_sum(TargetSel::Player, StatKey::MaxLife))
    .max(0.0);
    let converted_life_base = if !has_ci && life_to_es_frac > 0.0 {
        total_base_life * life_to_es_frac
    } else {
        0.0
    };
    let life_inc = actors
        .player_mods
        .inc_sum(TargetSel::Player, StatKey::MaxLife);
    let life_more = actors
        .player_mods
        .more_mult(TargetSel::Player, StatKey::MaxLife);
    let raw_life = (total_base_life - converted_life_base) * (1.0 + life_inc / 100.0) * life_more;
    let max_life = if has_ci { 1.0 } else { raw_life.max(1.0) };

    // Read settled per-slot defences (works uniformly for both header-overridden and base-only items).
    let sum_slot_def = |slot_pred: fn(SlotKind, &str) -> bool| -> [f64; 3] {
        let mut tot = [0.0; 3];
        if !build.resolved_slot_defences.is_empty() {
            for (s, id, v) in &build.resolved_slot_defences {
                if slot_pred(*s, id) {
                    tot[0] += v[0];
                    tot[1] += v[1];
                    tot[2] += v[2];
                }
            }
        } else {
            for (s, id) in &build.equipped_bases {
                if slot_pred(*s, id)
                    && let Some((_, _, v)) = build
                        .item_armour_overrides
                        .iter()
                        .find(|(os, oid, _)| os == s && oid == id)
                {
                    tot[0] += v[0];
                    tot[1] += v[1];
                    tot[2] += v[2];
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

    // Slot-specific defence bonuses (`body_armour_+%` scales Body Armour's Armour only;
    // `body_armour_evasion_rating_+%` scales Body Armour's Evasion only;
    // `energy_shield_from_focus_+%` scales Focus ES; `shield_armour_evasion_energy_shield_+%` scales Shield).
    // Slot `% increased` adds linearly with global `% increased` for that item's contribution,
    // which is equivalent to adding `slot_base * slot_pct * global_more` post-inc.
    let body_arm_pct = actors
        .player_mods
        .eval(TargetSel::Player, StatKey::BodyArmourDefPct, 0.0)
        / 100.0;
    let body_eva_pct =
        actors
            .player_mods
            .eval(TargetSel::Player, StatKey::BodyArmourEvasionPct, 0.0)
            / 100.0;
    let focus_es_pct = actors
        .player_mods
        .eval(TargetSel::Player, StatKey::FocusEsPct, 0.0)
        / 100.0;
    let shield_pct = actors
        .player_mods
        .eval(TargetSel::Player, StatKey::ShieldDefPct, 0.0)
        / 100.0;

    let body_armour_evasion = body_def[1];
    let helmet_es = helmet_def[2];
    let spectral_ward_div =
        actors
            .player_mods
            .eval(TargetSel::Player, StatKey::EsPerXBodyEvasion, 0.0);
    let spectral_ward_es = if spectral_ward_div > 0.0 && body_armour_evasion > 0.0 {
        (body_armour_evasion / spectral_ward_div).floor()
    } else {
        0.0
    };
    let eff_base_es = build.base_es + spectral_ward_es + converted_life_base;
    let flat_es_mods = actors
        .player_mods
        .base_sum(TargetSel::Player, StatKey::MaxEnergyShield);
    let es_more = actors
        .player_mods
        .more_mult(TargetSel::Player, StatKey::MaxEnergyShield);
    let slot_es_bonus = (shield_def[2] * shield_pct + focus_def[2] * focus_es_pct) * es_more;
    let raw_es = actors
        .player_mods
        .eval(TargetSel::Player, StatKey::MaxEnergyShield, eff_base_es)
        + slot_es_bonus;
    let (max_es, eb_mana_base) = if has_eb {
        // PoE2 Eldritch Battery converts base + flat Energy Shield into base Mana.
        (0.0, (eff_base_es + flat_es_mods).max(0.0))
    } else {
        (raw_es.max(0.0), 0.0)
    };
    let max_mana = if has_bm {
        0.0
    } else {
        actors.player_mods.eval(
            TargetSel::Player,
            StatKey::MaxMana,
            build.base_mana + int_total.max(0.0) * 2.0 + eb_mana_base,
        )
    };

    let armour_more = actors
        .player_mods
        .more_mult(TargetSel::Player, StatKey::Armour);
    let slot_armour_bonus = (body_def[0] * body_arm_pct + shield_def[0] * shield_pct) * armour_more;
    let raw_armour =
        (actors
            .player_mods
            .eval(TargetSel::Player, StatKey::Armour, build.base_armour)
            + slot_armour_bonus)
            .max(0.0);
    let subterfuge_rate =
        actors
            .player_mods
            .eval(TargetSel::Player, StatKey::EvasionPerHelmetEs, 0.0);
    // CSD `evasion_rating_+_per_1_helmet_energy_shield`: +value Evasion per 1 ES on Helmet.
    let subterfuge_eva = if subterfuge_rate > 0.0 && helmet_es > 0.0 {
        helmet_es * subterfuge_rate
    } else {
        0.0
    };
    let eff_base_evasion = build.base_evasion + subterfuge_eva;
    let flat_evasion_mods = actors
        .player_mods
        .base_sum(TargetSel::Player, StatKey::Evasion);
    let eva_more = actors
        .player_mods
        .more_mult(TargetSel::Player, StatKey::Evasion);
    let slot_eva_bonus = (body_def[1] * body_eva_pct + shield_def[1] * shield_pct) * eva_more;
    let eva_while_es_inc = if max_es > 0.0 {
        actors
            .player_mods
            .inc_sum(TargetSel::Player, StatKey::EvasionWhileEs)
    } else {
        0.0
    };
    let raw_evasion = if eva_while_es_inc != 0.0 {
        let base_eva_inc = actors
            .player_mods
            .inc_sum(TargetSel::Player, StatKey::Evasion);
        ((eff_base_evasion + flat_evasion_mods)
            * (1.0 + (base_eva_inc + eva_while_es_inc) / 100.0).max(0.0)
            * eva_more
            + slot_eva_bonus)
            .max(0.0)
    } else {
        (actors
            .player_mods
            .eval(TargetSel::Player, StatKey::Evasion, eff_base_evasion)
            + slot_eva_bonus)
            .max(0.0)
    };
    let (armour, evasion) = if has_ir {
        // PoE2 Iron Reflexes converts base + flat Evasion to base Armour (scaled by Armour modifiers).
        let ir_armour = (actors.player_mods.eval(
            TargetSel::Player,
            StatKey::Armour,
            build.base_armour + (eff_base_evasion + flat_evasion_mods).max(0.0),
        ) + slot_armour_bonus)
            .max(0.0);
        (ir_armour, 0.0)
    } else {
        (raw_armour, raw_evasion)
    };

    let penalty = build.scenario.base_resistance_penalty;
    let all_elem_res = actors
        .player_mods
        .eval(TargetSel::Player, StatKey::AllElemResist, 0.0);
    let max_all_elem = actors
        .player_mods
        .eval(TargetSel::Player, StatKey::MaxAllElemResist, 0.0);

    // PoE2 campaign resistance penalty applies to Elemental resistances only; Chaos base is 0%.
    let resolve_res = |dt: DamageType, is_elem: bool| -> f64 {
        let init = if is_elem { penalty } else { 0.0 };
        let base_r = actors
            .player_mods
            .eval(TargetSel::Player, StatKey::Resist(dt), init)
            + if is_elem { all_elem_res } else { 0.0 };
        let base_r = if !is_elem && has_flag(StatKey::ChaosResistDoubled) {
            base_r * 2.0
        } else {
            base_r
        };
        let max_bonus = actors
            .player_mods
            .eval(TargetSel::Player, StatKey::MaxResist(dt), 0.0)
            + if is_elem { max_all_elem } else { 0.0 };
        let cap = (75.0 + max_bonus).clamp(0.0, 90.0);
        base_r.min(cap)
    };
    let fire_res = resolve_res(DamageType::Fire, true);
    let cold_res = resolve_res(DamageType::Cold, true);
    let lightning_res = resolve_res(DamageType::Lightning, true);
    let chaos_res = if has_ci {
        100.0
    } else {
        resolve_res(DamageType::Chaos, false)
    };

    let dt_inc = actors
        .player_mods
        .inc_sum(TargetSel::Player, StatKey::DamageTaken);
    let dt_more = actors
        .player_mods
        .more_mult(TargetSel::Player, StatKey::DamageTaken);
    let dt_mult = ((1.0 + dt_inc / 100.0).max(0.0) * dt_more).max(1e-9);

    let base_pdr = actors
        .player_mods
        .eval(TargetSel::Player, StatKey::PhysDamageReduction, 0.0);
    let mom_pool = if has_mom { max_mana.max(0.0) } else { 0.0 };
    let full_pool = (max_life + max_es + mom_pool).max(0.0);
    let es_chaos_cap = if build.scenario.chaos_no_double_es_loss {
        max_es
    } else {
        max_es * 0.5
    };
    let chaos_pool = (max_life + es_chaos_cap + mom_pool).max(0.0);

    let armour_for_elem = build.scenario.armour_applies_to_elem;
    let phys_max_hit = solve_armoured_max_hit(
        full_pool,
        if armour_for_elem { 0.0 } else { armour },
        base_pdr,
        build.scenario.enemy_phys_overwhelm,
        dt_mult,
    );
    let elem_max_hit = |res: f64| -> f64 {
        if armour_for_elem {
            let eff_dt = dt_mult * (1.0 - res / 100.0).max(1e-9);
            solve_armoured_max_hit(full_pool, armour, 0.0, 0.0, eff_dt)
        } else {
            full_pool / ((1.0 - res / 100.0).max(1e-9) * dt_mult)
        }
    };
    let fire_max_hit = elem_max_hit(fire_res);
    let cold_max_hit = elem_max_hit(cold_res);
    let lightning_max_hit = elem_max_hit(lightning_res);
    let chaos_max_hit = chaos_pool / ((1.0 - chaos_res / 100.0).max(1e-9) * dt_mult);
    let worst_max_hit = phys_max_hit
        .min(fire_max_hit)
        .min(cold_max_hit)
        .min(lightning_max_hit)
        .min(chaos_max_hit);

    // PoE2 default: CI grants chaos immunity; otherwise chaos consumes ES at 2x rate, then MoM mana, then Life.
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

    let life_regen_pct_ps = actors
        .player_mods
        .eval(TargetSel::Player, StatKey::LifeRegenPct, 0.0);
    let life_regen_flat = actors
        .player_mods
        .eval(TargetSel::Player, StatKey::LifeRegen, 0.0);
    let life_regen_inc = actors
        .player_mods
        .inc_sum(TargetSel::Player, StatKey::LifeRegen);
    let life_regen_more = actors
        .player_mods
        .more_mult(TargetSel::Player, StatKey::LifeRegen);
    let life_regen_rate_mult = (1.0 + life_regen_inc / 100.0).max(0.0) * life_regen_more;
    let life_regen =
        (life_regen_flat + max_life * (life_regen_pct_ps / 100.0) * life_regen_rate_mult).max(0.0);

    // Inherent PoE2 mana regen = 4%/s (240%/min); PoE2 Mind over Matter applies 50% less Mana Recovery.
    let mom_regen_mult = if has_mom { 0.5 } else { 1.0 };
    let arcane_surge_mult = if build
        .scenario
        .conditions
        .contains(&crate::rules::ConditionKey::ArcaneSurge)
    {
        let as_eff = (1.0
            + actors
                .player_mods
                .inc_sum(TargetSel::Player, StatKey::ArcaneSurgeEffect)
                / 100.0)
            .max(0.0);
        1.0 + 0.20 * as_eff
    } else {
        1.0
    };
    let mana_regen = (actors.player_mods.eval(
        TargetSel::Player,
        StatKey::ManaRegen,
        max_mana * INHERENT_MANA_REGEN_FRAC_PS,
    ) * mom_regen_mult
        * arcane_surge_mult)
        .max(0.0);

    let evade_chance = compute_evade_chance(evasion, build.scenario.enemy_accuracy);
    let block_chance = actors
        .player_mods
        .eval(
            TargetSel::Player,
            StatKey::BlockChance,
            build.base_block_chance,
        )
        .clamp(0.0, INHERENT_BLOCK_CHANCE_MAX);

    let ehp = compute_ehp(
        build.scenario.enemy_hit_damage,
        full_pool,
        chaos_pool,
        armour,
        base_pdr,
        build.scenario.enemy_phys_overwhelm,
        armour_for_elem,
        [fire_res, cold_res, lightning_res, chaos_res],
        dt_mult,
        evade_chance,
        block_chance,
    );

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
    }
}
