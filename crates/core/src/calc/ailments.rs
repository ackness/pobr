//! Stage 5: per-hit Ignite, Bleed, Poison, and Shock calculations.
//!
//! Preserves authored E3 `base_ignite_dps` and dual-wield `base_poison_dps`
//! cap competition. Never assumes guaranteed ailment procs: computed per-hit
//! DPS and Shock effect are 0 unless explicit chance modifiers (or crit-based
//! flags such as `PoisonOnCrit`) make the chance positive.

use super::{ActorInputs, AilmentsDot, BuildSpec, HandHits};
use crate::rules::{Scope, StatKey, TargetSel};
use crate::types::DamageType;

/// PoE2 base damaging ailment DPS coefficients (fraction of pre-mitigation hit per second).
const IGNITE_BASE_DPS_COEFF: f64 = 0.20;
const BLEED_BASE_DPS_COEFF: f64 = 0.15;
const POISON_BASE_DPS_COEFF: f64 = 0.20;
/// PoE2 base Shock magnitude (20% increased damage taken).
const SHOCK_BASE_EFFECT: f64 = 0.20;

fn effect_mult(actors: &ActorInputs, scope: Scope, is_damaging: bool, is_spell: bool) -> f64 {
    let mut inc = actors
        .player_mods
        .inc_sum(TargetSel::Player, StatKey::AilmentEffect(Scope::Ailment))
        + actors
            .player_mods
            .inc_sum(TargetSel::Player, StatKey::AilmentEffect(scope));
    let mut more = actors
        .player_mods
        .more_mult(TargetSel::Player, StatKey::AilmentEffect(Scope::Ailment))
        * actors
            .player_mods
            .more_mult(TargetSel::Player, StatKey::AilmentEffect(scope));

    if is_damaging {
        inc += actors.player_mods.inc_sum(
            TargetSel::Player,
            StatKey::AilmentEffect(Scope::DamagingAilment),
        );
        more *= actors.player_mods.more_mult(
            TargetSel::Player,
            StatKey::AilmentEffect(Scope::DamagingAilment),
        );
    }
    if is_spell && matches!(scope, Scope::Ignite | Scope::Shock) {
        inc += actors
            .player_mods
            .inc_sum(TargetSel::Player, StatKey::AilmentEffect(Scope::Spell));
        more *= actors
            .player_mods
            .more_mult(TargetSel::Player, StatKey::AilmentEffect(Scope::Spell));
    }
    ((1.0 + inc / 100.0).max(0.0)) * more.max(0.0)
}

fn resist_mult(build: &BuildSpec, dt: DamageType) -> f64 {
    let res = build.scenario.enemy_resists[dt.idx()].clamp(-200.0, 90.0);
    (1.0 - res / 100.0).max(0.0)
}

pub(super) fn compute_ailments_dot(
    build: &BuildSpec,
    actors: &ActorInputs,
    hits: &HandHits,
) -> AilmentsDot {
    let is_spell = build.spell_base.is_some();

    let ignite_mult = effect_mult(actors, Scope::Ignite, true, is_spell);
    let bleed_mult = effect_mult(actors, Scope::Bleed, true, is_spell);
    let poison_mult = effect_mult(actors, Scope::Poison, true, is_spell);
    let shock_eff_mult = effect_mult(actors, Scope::Shock, false, is_spell);

    let faster_inc = actors
        .player_mods
        .inc_sum(TargetSel::Player, StatKey::AilmentFaster);
    let faster_mult = (1.0 + faster_inc / 100.0).max(0.01);

    let crit_ailment_eff = actors
        .player_mods
        .inc_sum(TargetSel::Player, StatKey::CritAilmentEffect);

    // Explicit chance modifiers (0% unless granted).
    // Some item stats (e.g. `ignite_chance_+%`, `shock_chance_+%`) bind as `AggMode::Inc`
    // while others bind as `AggMode::Base`; sum both as percentage points.
    let chance_pct = |stat: StatKey| -> f64 {
        actors
            .player_mods
            .entries
            .get(&(TargetSel::Player, stat))
            .map_or(0.0, |b| b.base + b.inc)
    };
    let ignite_chance = (chance_pct(StatKey::AilmentChance(Scope::Ignite)) / 100.0).clamp(0.0, 1.0);
    let raw_bleed_chance = (chance_pct(StatKey::AilmentChance(Scope::Bleed))
        + chance_pct(StatKey::LocalBleedChance))
        / 100.0;
    let raw_poison_chance = chance_pct(StatKey::AilmentChance(Scope::Poison)) / 100.0;
    let shock_chance = (chance_pct(StatKey::AilmentChance(Scope::Shock)) / 100.0).clamp(0.0, 1.0);

    let has_flag = |stat: StatKey| -> bool {
        actors
            .player_mods
            .entries
            .get(&(TargetSel::Player, stat))
            .is_some_and(|b| b.flag)
    };
    let bleed_to_poison = has_flag(StatKey::BleedBecomesPoison);
    let poison_to_bleed = has_flag(StatKey::PoisonBecomesBleed);
    let lightning_can_ignite = has_flag(StatKey::LightningCanIgnite);
    let poison_on_crit = has_flag(StatKey::PoisonOnCrit);

    let (eff_bleed_chance_base, eff_poison_chance_base) = match (bleed_to_poison, poison_to_bleed) {
        (true, false) => (0.0, (raw_poison_chance + raw_bleed_chance).clamp(0.0, 1.0)),
        (false, true) => ((raw_bleed_chance + raw_poison_chance).clamp(0.0, 1.0), 0.0),
        _ => (
            raw_bleed_chance.clamp(0.0, 1.0),
            raw_poison_chance.clamp(0.0, 1.0),
        ),
    };

    let aggravate_chance =
        (actors
            .player_mods
            .eval(TargetSel::Player, StatKey::AggravateBleedChance, 0.0)
            / 100.0)
            .clamp(0.0, 1.0);
    // Aggravated bleed deals 2x DPS (weighted by aggravate chance).
    let aggravate_mult = 1.0 + aggravate_chance;

    let fire_res_mult = resist_mult(build, DamageType::Fire);
    let phys_res_mult = resist_mult(build, DamageType::Physical);
    let chaos_res_mult = resist_mult(build, DamageType::Chaos);

    let mut hit_ignite_best = 0.0_f64;
    let mut hit_bleed_best = 0.0_f64;
    let mut hit_poison_capped_best = 0.0_f64;
    let mut hit_poison_uncapped_sum = 0.0_f64;
    let mut shock_effect_best = 0.0_f64;
    let mut eff_poison_chance_best = eff_poison_chance_base;

    for h in &hits.hands {
        let crit_ailment_mult = if h.crit_chance > 0.0 && crit_ailment_eff != 0.0 {
            (1.0 + h.crit_chance * (crit_ailment_eff / 100.0)).max(0.0)
        } else {
            1.0
        };

        let ignite_base = h.damaging_hit[DamageType::Fire.idx()]
            + if lightning_can_ignite {
                h.damaging_hit[DamageType::Lightning.idx()]
            } else {
                0.0
            };
        if ignite_chance > 0.0 && ignite_base > 0.0 {
            let dps = ignite_base
                * IGNITE_BASE_DPS_COEFF
                * ignite_mult
                * crit_ailment_mult
                * faster_mult
                * fire_res_mult
                * ignite_chance;
            hit_ignite_best = hit_ignite_best.max(dps);
        }

        let bleed_base = h.damaging_hit[DamageType::Physical.idx()];
        if eff_bleed_chance_base > 0.0 && bleed_base > 0.0 {
            let dps = bleed_base
                * BLEED_BASE_DPS_COEFF
                * bleed_mult
                * crit_ailment_mult
                * faster_mult
                * aggravate_mult
                * phys_res_mult
                * eff_bleed_chance_base;
            hit_bleed_best = hit_bleed_best.max(dps);
        }

        let hand_poison_chance = if poison_on_crit && h.crit_chance > 0.0 {
            (1.0 - (1.0 - eff_poison_chance_base) * (1.0 - h.crit_chance)).clamp(0.0, 1.0)
        } else {
            eff_poison_chance_base
        };
        eff_poison_chance_best = eff_poison_chance_best.max(hand_poison_chance);

        let poison_base =
            h.damaging_hit[DamageType::Physical.idx()] + h.damaging_hit[DamageType::Chaos.idx()];
        if hand_poison_chance > 0.0 && poison_base > 0.0 {
            let dps = poison_base
                * POISON_BASE_DPS_COEFF
                * poison_mult
                * crit_ailment_mult
                * faster_mult
                * chaos_res_mult
                * hand_poison_chance;
            if h.ignore_poison_cap {
                hit_poison_uncapped_sum += dps;
            } else {
                hit_poison_capped_best = hit_poison_capped_best.max(dps);
            }
        }

        let shock_base = h.damaging_hit[DamageType::Lightning.idx()];
        if shock_chance > 0.0 && shock_base > 0.0 {
            shock_effect_best = shock_effect_best.max(SHOCK_BASE_EFFECT * shock_eff_mult);
        }
    }

    // Preserve authored E3 base ignite DPS and dual-wield poison cap competition.
    let ignite_dps = build.base_ignite_dps * ignite_mult * faster_mult + hit_ignite_best;

    let mut capped_best = 0.0_f64;
    let mut uncapped_sum = 0.0_f64;
    for h in &hits.hands {
        if h.ignore_poison_cap {
            uncapped_sum += h.base_poison_dps;
        } else {
            capped_best = capped_best.max(h.base_poison_dps);
        }
    }
    let poison_dps =
        (capped_best + uncapped_sum) + (hit_poison_capped_best + hit_poison_uncapped_sum);

    AilmentsDot {
        ignite_dps,
        ignite_mult,
        bleed_dps: hit_bleed_best,
        bleed_chance: eff_bleed_chance_base,
        poison_dps,
        poison_chance: eff_poison_chance_best,
        shock_effect: shock_effect_best,
        shock_chance,
        ignite_chance,
    }
}
