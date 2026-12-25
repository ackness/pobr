//! Stage 6 survival calculations: resource pools, resistances, armour/overwhelm,
//! PoE2 evasion vs explicit/pack enemy accuracy, block, life/mana regen, and EHP.

use crate::types::DamageType;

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

pub(super) fn stage6_survival(build: &BuildSpec, actors: &ActorInputs) -> Survival {
    let all_attr = actors
        .player_mods
        .eval(TargetSel::Player, StatKey::AllAttributes, 0.0);
    let str_bonus = actors
        .player_mods
        .eval(TargetSel::Player, StatKey::Strength, 0.0)
        + all_attr;
    let int_bonus = actors
        .player_mods
        .eval(TargetSel::Player, StatKey::Intelligence, 0.0)
        + all_attr;

    // PoE2 attribute pool grants: +2 Life per Str, +2 Mana per Int.
    let max_life = actors.player_mods.eval(
        TargetSel::Player,
        StatKey::MaxLife,
        build.base_life + str_bonus.max(0.0) * 2.0,
    );
    let max_mana = actors.player_mods.eval(
        TargetSel::Player,
        StatKey::MaxMana,
        build.base_mana + int_bonus.max(0.0) * 2.0,
    );
    let max_es =
        actors
            .player_mods
            .eval(TargetSel::Player, StatKey::MaxEnergyShield, build.base_es);
    let armour = actors
        .player_mods
        .eval(TargetSel::Player, StatKey::Armour, build.base_armour)
        .max(0.0);
    let evasion = actors
        .player_mods
        .eval(TargetSel::Player, StatKey::Evasion, build.base_evasion)
        .max(0.0);

    let penalty = build.scenario.base_resistance_penalty;
    let all_elem_res = actors
        .player_mods
        .eval(TargetSel::Player, StatKey::AllElemResist, 0.0);
    let max_all_elem = actors
        .player_mods
        .eval(TargetSel::Player, StatKey::MaxAllElemResist, 0.0);

    let resolve_res = |dt: DamageType, is_elem: bool| -> f64 {
        let base_r = actors
            .player_mods
            .eval(TargetSel::Player, StatKey::Resist(dt), penalty)
            + if is_elem { all_elem_res } else { 0.0 };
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
    let chaos_res = resolve_res(DamageType::Chaos, false);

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
    let full_pool = (max_life + max_es).max(0.0);
    let es_chaos_cap = if build.scenario.chaos_no_double_es_loss {
        max_es
    } else {
        max_es * 0.5
    };
    let chaos_pool = (max_life + es_chaos_cap).max(0.0);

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

    // PoE2 default: chaos damage consumes Energy Shield at 2x rate (100 ES absorbs 50 chaos).
    let incoming = build.scenario.incoming_chaos_hit.max(0.0);
    let chaos_es_absorbed = incoming.min(es_chaos_cap);
    let chaos_life_taken = (incoming - chaos_es_absorbed).max(0.0);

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

    // Inherent PoE2 mana regen = 4%/s (240%/min), plus flat base mana regen, scaled by rate mods.
    let mana_regen = actors
        .player_mods
        .eval(
            TargetSel::Player,
            StatKey::ManaRegen,
            max_mana * INHERENT_MANA_REGEN_FRAC_PS,
        )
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
