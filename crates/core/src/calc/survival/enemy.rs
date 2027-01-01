//! Effects on the current enemy, evaluated before defences and player hits.
use crate::TargetSel;
use crate::calc::{ModStore, StatSnapshot, area_radius, enemy_debuff_mult};

fn settle_redblade_ferocity(snap: &mut StatSnapshot, mods: &ModStore) {
    use crate::{ConditionKey as C, ModKey as K, ScenarioVar as V, TagMask as T, rules::NamedBuff};
    let (dur, thresh, clear) = {
        let p = mods.view(TargetSel::Player, snap);
        let dur = p.base(K::NamedBuffDuration(NamedBuff::RedbladeFerocity), T::NONE);
        let thresh = p.base(K::RedbladePowerThreshold, T::WARCRY);
        if dur <= 0. || thresh <= 0. {
            snap.conditions.remove(&C::RedbladeFerocity);
            return;
        }
        let clear = snap
            .vars
            .get(&V::WarcryPower)
            .is_some_and(|&raw| p.warcry_power(raw, T::WARCRY) < thresh);
        (dur * p.mult(K::BuffDuration, T::NONE), thresh, clear)
    };
    if clear {
        snap.conditions.remove(&C::RedbladeFerocity);
    }
    snap.skill_use.extend([
        ("redblade_ferocity_power_threshold".into(), thresh),
        ("redblade_ferocity_duration_seconds".into(), dur),
    ]);
}

// A hit grants a debuff for subsequent events. Never assume a first hit has already landed.
pub(super) fn settle(snap: &mut StatSnapshot, mods: &ModStore, can_hit: bool) {
    use crate::{ConditionKey as C, FlagId as F, ModKey as K, ScenarioVar as V, TagMask as T};
    // Slowing a target's timers by 75% quadruples elapsed duration.
    snap.debuff_duration = mods
        .view(TargetSel::Enemy, snap)
        .mult(K::EnemyExpiry, T::NONE)
        .max(0.25)
        .recip();
    let p = mods.view(TargetSel::Player, snap);
    let limit = crate::resolve::curse_limit(
        p.base(K::CurseLimit, T::CURSE),
        p.flag(F::HexMaster, T::NONE),
    );
    if snap.has_cond(C::EnemyArmourBroken) {
        let types = [T::FIRE, T::COLD, T::LIGHTNING, T::CHAOS]
            .into_iter()
            .filter(|&t| p.flag(F::BrokenArmourHits, t))
            .fold(T::PHYS, T::or);
        let effect = p.mult(K::BrokenArmourEffect, T::NONE);
        let sunder = if snap.has_cond(C::EnemyArmourSundered) {
            p.base(K::BrokenArmourEffect, T::NONE).max(25.)
        } else {
            0.
        };
        if !p.flag(F::ArmourOverbreak, T::NONE) {
            snap.enemy_armour = 0.;
        }
        snap.broken_hits = (types, (25. * effect).floor() + (sunder * effect).floor());
    }
    let p = mods.view(TargetSel::Player, snap);
    let collect = p.flag(F::CollectOnStealthBreak, T::NONE);
    let radius = area_radius(40., p.presence_area());
    let wasting = p.flag(F::WastingOnHit, T::NONE);
    let penalty = 50. * p.mult(K::BuffEffect, T::WASTING).max(0.);
    let wasting_time = 6. * snap.debuff_duration;
    let active = wasting && snap.within(V::SecondsSinceHitOnTarget, wasting_time);
    // Undistanced encounters use the in-Presence target. Distance overrides that assumption.
    snap.set_condition(
        C::EnemyInPresence,
        snap.enemy_distance.is_none_or(|d| d <= radius * 10.),
    );
    let enemy_life_reserved = {
        let p = mods.view(TargetSel::Player, snap);
        p.entries(K::EnemyLifeReservedPct, T::NONE)
            .filter_map(|e| p.entry_value(e))
            .fold(0.0_f64, f64::max)
            .clamp(0., 100.)
    };
    if enemy_life_reserved > 0. {
        // Reserved enemy life prevents the enemy from being on Full Life (`BD[2592]`).
        snap.conditions.remove(&C::EnemyFullLife);
        if enemy_life_reserved >= 65. {
            snap.conditions.insert(C::EnemyLowLife);
        }
    }
    settle_redblade_ferocity(snap, mods);
    let p = mods.view(TargetSel::Player, snap);
    let maim_unpin_time = p.base(K::MaimAfterUnpinSeconds, T::PIN) * snap.debuff_duration;
    let counts_as_full = p.flag(F::EnemyCountsAsFullLife, T::NONE);
    if p.flag(F::EnemyMaimed, T::NONE)
        || (maim_unpin_time > 0.
            && !snap.has_cond(C::EnemyPinned)
            && snap.within(V::SecondsSinceEnemyUnpinned, maim_unpin_time))
    {
        snap.conditions.insert(C::EnemyMaimed);
    }
    if counts_as_full {
        snap.conditions.insert(C::EnemyFullLife);
    }
    if active {
        snap.conditions.insert(C::EnemyWasting);
    }
    if snap.var(V::WitheredStacks) == 0.
        && mods
            .view(TargetSel::Player, snap)
            .flag(F::WitherOnEntry, T::NONE)
    {
        snap.vars.insert(V::WitheredStacks, 1.);
    }
    let p = mods.view(TargetSel::Player, snap);
    let blind_duration = 4. * p.mult(K::BuffDuration, T::BLIND);
    let blind = blind_duration * snap.debuff_duration;
    let shock_blinds = p.flag(F::BlindOnShock, T::NONE);
    let aura = p.base(K::PresenceSlow, T::NONE);
    let slow = if snap.has_cond(C::EnemyInPresence) {
        aura * p.mult(K::SlowPotency, T::AURA) * enemy_debuff_mult(&snap.conditions)
    } else {
        0.
    };
    let hinder = if snap.has_cond(C::EnemyHindered) || p.flag(F::EnemyHindered, T::NONE) {
        30.
    } else {
        p.base(K::HinderMagnitude, T::NONE)
    } * p.mult(K::SlowPotency, T::HINDER)
        * enemy_debuff_mult(&snap.conditions);
    let maim = snap
        .has_cond(C::EnemyMaimed)
        .then(|| 30. * p.mult(K::SlowPotency, T::MAIM) * enemy_debuff_mult(&snap.conditions));
    let jagged_eff = p.mult(K::JaggedGroundEffect, T::NONE);
    let jagged_slow = if jagged_eff != 1. {
        p.jagged_ground_slow()
    } else {
        0.
    };
    let guaranteed =
        |tag, seconds| can_hit && snap.after_hit(seconds) && p.chance_on_hit(T::NONE, tag) >= 1.;
    let exposure =
        p.flag(F::NearbyExposure, T::NONE) || guaranteed(T::EXPOSURE, 4. * snap.debuff_duration);
    let blind_clock = V::SecondsSinceBlindingTarget;
    let blind_on_hit = |seconds| {
        snap.within(blind_clock, seconds)
            || !snap.vars.contains_key(&blind_clock) && guaranteed(T::BLIND, seconds)
    };
    // Only Blind inflicted with hits reflects. Enemy expiry never extends it on the player.
    let reflected = p.flag(F::ReflectBlind, T::BLIND) && blind_on_hit(blind_duration);
    let haunted_blind_time = p.base(K::HauntedOnBlindSeconds, T::BLIND) * snap.debuff_duration;
    for (state, granted) in [
        (
            C::EnemyBlinded,
            p.flag(F::EnemyBlinded, T::NONE)
                || blind_on_hit(blind)
                || shock_blinds && snap.within(V::SecondsSinceShockingTarget, blind),
        ),
        (
            C::EnemyHaunted,
            haunted_blind_time > 0.
                && (blind_on_hit(haunted_blind_time)
                    || shock_blinds
                        && snap.within(V::SecondsSinceShockingTarget, haunted_blind_time)),
        ),
        (
            C::EnemyDebilitated,
            guaranteed(T::DEBILITATE, snap.debuff_duration)
                || p.flag(F::WarcryDebilitate, T::NONE)
                    && snap.within(V::SecondsSinceWarcryHit, snap.debuff_duration),
        ),
        (C::EnemyLowLife, p.flag(F::EnemyCountsAsLowLife, T::NONE)),
        (C::EnemyHindered, hinder > 0.),
        (C::EnemyIntimidated, p.flag(F::Intimidate, T::NONE)),
    ] {
        if granted {
            snap.conditions.insert(state);
        }
    }
    snap.global_exposure = exposure;
    let p = mods.view(TargetSel::Player, snap);
    let regen = p.mult_with_inc(
        K::EnemyLifeRegen,
        T::NONE,
        if active { -penalty } else { 0. },
    );
    let crit = p.mult(K::EnemyCritChance, T::NONE);
    let cannot_inflict = p.flag(F::EnemyCannotInflictElementalAilments, T::NONE);
    let no_recharge = p.flag(F::EnemyCannotRechargeEs, T::NONE);
    let cannot_act = p.flag(F::EnemyCannotAct, T::NONE);
    let unlucky_crit = p.flag(F::EnemyCritChanceUnlucky, T::NONE);
    let infinite_curses = p.flag(F::InfiniteCurseDuration, T::CURSE);
    let ignore_hexproof = p.flag(F::CursesIgnoreHexproof, T::CURSE);
    let infinite_exposure = p.flag(F::ExposureNeverExpires, T::EXPOSURE);
    let intimidate = 10. * p.mult(K::IntimidateEffect, T::NONE);
    const BASE_BLIND: f64 = 0.20;
    let blind_effect = p.mult(K::BlindEffect, T::BLIND);
    let blind_penalty = (BASE_BLIND * blind_effect).clamp(0., 0.80);
    // Only the reflected hit scales with Blind Effect. Keep the stronger source.
    let mut self_blind = if reflected { blind_penalty } else { 0. };
    if p.flag(F::SelfBlind, T::BLIND) {
        self_blind = self_blind.max(BASE_BLIND);
    }
    if !p.flag(F::InvertSelfBlind, T::BLIND) {
        self_blind = -self_blind;
    }
    let vol_gain = p.base(K::StackGain(V::VolatilePowerStacks), T::NONE);
    let vol_state = (vol_gain > 0.).then(|| {
        let buff_dur = p.mult(K::BuffDuration, T::NONE);
        let cap = p
            .eval(K::StackLimit(V::VolatilePowerStacks), T::NONE, 200.)
            .floor()
            .max(0.);
        (vol_gain, cap, buff_dur)
    });
    let monster_power = p
        .entries(K::WarcryPower, T::WARCRY)
        .filter(|e| {
            e.mode == crate::AggMode::More
                && e.tags
                    .contains(&crate::ModTag::Cond(C::EnemyInPresence, false))
        })
        .filter_map(|e| p.entry_value(e))
        .fold(1., |acc, v| acc * (1. + v / 100.).max(0.));
    // Every linked producer refers to the same observed stack count on this target.
    let jolt = p
        .entries(K::JoltDamageTaken, T::NONE)
        .filter_map(|e| p.entry_value(e))
        .fold(0., f64::max);
    let blinded_no_ailments = p.flag(F::BlindedEnemiesNoDamagingAilments, T::NONE);
    let stacks = snap.var(V::WitheredStacks);
    if stacks > 0. {
        let hits = [T::CHAOS, T::FIRE]
            .into_iter()
            .filter(|&t| p.flag(F::WitheredHits, t))
            .fold(T::NONE, T::or);
        snap.withered_pct = stacks * (5. * p.mult(K::WitheredEffect, T::NONE)).floor();
        snap.withered_hits = hits;
    }
    snap.jolt_pct = jolt;
    snap.self_blind_effect = self_blind;
    if snap.has_cond(C::EnemyBlinded) {
        snap.blind_penalty = blind_penalty;
        if snap.has_cond(C::EnemyInPresence) && snap.var(V::BlindedEnemiesInPresence) < 1. {
            snap.vars.insert(V::BlindedEnemiesInPresence, 1.);
        }
        if blinded_no_ailments {
            snap.skill_use
                .insert("blinded_enemies_no_damaging_ailments".into(), 1.);
        }
    }
    if snap.var(V::BlindedEnemiesInPresence) >= 1. {
        snap.stolen_sight = blind_effect;
    }
    if snap.has_cond(C::EnemyIntimidated) {
        snap.intimidate_pct = intimidate;
    }
    if let Some((gain, cap, buff_dur)) = vol_state {
        // `BD[2610] instability_fuse` (100 Phys/stack, cap 200) -> `BD[2639] instability_buff`
        // (Volatile Power: 10s, +1% of Damage as Extra Chaos per exploded stack).
        let stacks = snap.var(V::VolatilePowerStacks).floor().clamp(0., cap);
        snap.vars.insert(V::VolatilePowerStacks, stacks);
        snap.gain_all_as[crate::DamageType::Chaos.idx()] += stacks;
        snap.skill_use
            .insert("volatility_on_wasting_kill".into(), gain);
        snap.skill_use
            .insert("volatile_power_stacks".into(), stacks);
        snap.skill_use.insert("max_volatility_stacks".into(), cap);
        snap.skill_use
            .insert("volatile_power_duration_seconds".into(), 10. * buff_dur);
        if stacks > 0. {
            snap.skill_use
                .insert("volatile_power_extra_chaos_pct".into(), stacks);
            snap.skill_use
                .insert("volatility_detonation_phys_damage".into(), 100. * stacks);
        }
    }
    let enemy_haunted = snap.has_cond(C::EnemyHaunted);
    let row = &mut snap.skill_use;
    if cannot_act {
        // Existing effects can still deal damage while the enemy cannot act.
        row.insert("enemy_cannot_act".into(), 1.);
    }
    if let Some(slow) = maim {
        row.insert("maim_movement_slow_pct".into(), slow);
    }
    if limit != 1 || snap.conditions.contains(&C::EnemyCursedByYou) {
        row.insert("curse_limit".into(), limit as f64);
    }
    if infinite_curses {
        row.insert("curses_never_expire".into(), 1.);
    }
    if ignore_hexproof {
        row.insert("curses_ignore_hexproof".into(), 1.);
    }
    if infinite_exposure {
        row.insert("exposure_never_expires".into(), 1.);
    }
    if collect {
        row.insert("stealth_pickup_radius_m".into(), radius);
    }
    if snap.enemy_distance.is_some() || radius != 4. {
        row.insert("presence_radius_m".into(), radius);
    }
    if aura > 0. {
        row.insert("presence_slow_pct".into(), slow);
    }
    if shock_blinds {
        row.insert("blind_on_shock_seconds".into(), blind);
    }
    if hinder > 0. {
        row.insert("hinder_slow_pct".into(), hinder);
    }
    if jagged_slow > 0. {
        row.insert("jagged_ground_slow_pct".into(), jagged_slow);
    }
    if wasting {
        row.insert("abyssal_wasting_seconds".into(), wasting_time);
        row.insert("abyssal_wasting_regen_reduction_pct".into(), penalty);
    }
    if cannot_inflict {
        row.insert("enemy_cannot_inflict_elemental_ailments".into(), 1.);
    }
    if no_recharge {
        row.insert("enemy_es_recharge_mult".into(), 0.);
    }
    if unlucky_crit {
        row.insert("enemy_crit_chance_unlucky".into(), 1.);
    }
    if blind != 4. || snap.vars.contains_key(&V::SecondsSinceBlindingTarget) {
        row.insert("blind_duration_seconds".into(), blind);
    }
    if haunted_blind_time > 0. {
        row.insert("haunted_on_blind_seconds".into(), haunted_blind_time);
    }
    if enemy_life_reserved > 0. {
        row.insert("enemy_life_reserved_pct".into(), enemy_life_reserved);
    }
    if enemy_haunted {
        // `BD[3628] haunted` / `GameConstants::HauntedMoreDamagingAilmentEffectOnSelf = 10`.
        row.insert("enemy_haunted_ailment_more_pct".into(), 10.);
    }
    if maim_unpin_time > 0. {
        row.insert("maim_after_unpin_seconds".into(), maim_unpin_time);
    }
    for (name, multiplier) in [
        ("enemy_monster_power_mult", monster_power),
        ("enemy_life_regen_mult", regen),
        ("enemy_crit_chance_mult", crit),
    ] {
        if multiplier != 1. {
            row.insert(name.into(), 100. * multiplier.max(0.));
        }
    }
}
