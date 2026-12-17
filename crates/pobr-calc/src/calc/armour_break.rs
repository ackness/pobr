//! Armour Break removes a stated amount of Armour, or all of it when no
//! amount is supplied. "You can Break enemy Armour to below 0" extends the
//! lower bound to the inverse of the target's original Armour.

use pobr_data::prelude::*;

use crate::{CalcConfig, ModDb, Modifier};

use super::Env;

pub(crate) fn apply_armour_break(env: &mut Env) {
    if !env.cfg.mode_effective
        || !env.enemy.mod_db.flag(&env.cfg, "ArmourBreakConfigured")
        || env.enemy.mod_db.flag(&env.cfg, "ArmourBreakImmune")
        || env
            .enemy
            .mod_db
            .named("Armour")
            .any(|modifier| modifier.source.as_deref() == Some("ArmourBreak"))
    {
        return;
    }
    if let Some(age) = configured_age(env)
        && age >= duration(env)
    {
        env.cfg
            .set_pass_condition(super::PassCondition::EnemyArmourBroken, false);
        env.cfg
            .set_pass_condition(super::PassCondition::EnemyArmourFullyBroken, false);
        return;
    }
    let original = enemy_armour(&env.enemy.mod_db, &env.cfg);
    env.unbroken_enemy_armour = Some(original);
    let db = &env.enemy.mod_db;
    let below_zero = env
        .player
        .mod_db
        .flag(&env.cfg, "Condition:CanArmourBreakBelowZero")
        || env.cfg.condition("CanArmourBreakBelowZero");
    let minimum = if below_zero { -original } else { 0.0 };
    let amount = db.sum_by_name(ModType::Base, &env.cfg, &["ArmourBreakAmount"]);
    let remaining = if amount > 0.0 {
        (original - amount).max(minimum)
    } else {
        minimum
    };
    let origin =
        ModifierSource::new(SourceId::new(SourceKind::Buff, "debuff.ArmourBreak")).with_raw_text(
            format!("Armour Break: {} Armour removed", original - remaining),
        );
    env.enemy.mod_db.add_mod(
        Modifier::number("Armour", ModType::Override, remaining)
            .with_source("ArmourBreak")
            .with_origin(origin.clone()),
    );
    for (condition, enabled) in [
        ("ArmourBroken", remaining < original),
        ("ArmourFullyBroken", remaining <= 0.0),
    ] {
        env.cfg
            .conditions
            .insert(format!("Enemy{condition}"), enabled);
        env.enemy.mod_db.add_mod(
            Modifier::new(
                format!("Condition:{condition}"),
                ModType::Flag,
                crate::ModValue::Bool(enabled),
            )
            .with_origin(origin.clone()),
        );
    }
}

pub(super) fn configured_age(env: &Env) -> Option<f64> {
    env.enemy
        .mod_db
        .override_(&env.cfg, "ArmourBreakTime")
        .filter(|age| age.is_finite() && *age >= 0.0)
}

pub(super) fn duration(env: &Env) -> f64 {
    // GameConstants.BaseBrokenArmourDurationMs = 15000 (15s in 1.0, 12s pre-1.0);
    // armour_break_and_sundered_armour_duration_+% modifies that duration.
    let names = ["ArmourBreakDuration"];
    let db = &env.player.mod_db;
    let cfg = &env.cfg;
    let base = if cfg.constants.poe_1_0_enemy_rules {
        15.0
    } else {
        12.0
    };
    base * (1.0 + db.sum_by_name(ModType::Inc, cfg, &names) / 100.0).max(0.0)
        * db.more_by_name(cfg, &names)
}

pub(super) fn player_armour_break(env: &mut Env) {
    let cfg = &env.cfg;
    let db = &env.player.mod_db;
    let Some(amount) = db.override_(cfg, "IncomingArmourBreak") else {
        return;
    };
    if amount <= 0.0 || db.flag(cfg, "ArmourBreakImmune") {
        return;
    }
    // armour_break_taken_+% scales the amount of Armour removed. Apply the
    // loss to the final rating, after Armour scaling and conversions.
    let names = ["ArmourBreakTaken"];
    let taken = (1.0 + db.sum_by_name(ModType::Inc, cfg, &names) / 100.0).max(0.0)
        * db.more_by_name(cfg, &names);
    let out = &mut env.player.output;
    let removed = (amount * taken).min(out.armour);
    out.combat_effects.armour_break_taken = removed;
    out.armour -= removed;
}

/// The enemy's Armour, before a configured break replaces it.
pub(crate) fn enemy_armour(db: &ModDb, cfg: &CalcConfig) -> f64 {
    let names = ["Armour"];
    db.override_(cfg, "Armour")
        .unwrap_or_else(|| {
            db.sum_by_name(ModType::Base, cfg, &names)
                * (1.0 + db.sum_by_name(ModType::Inc, cfg, &names) / 100.0)
                * db.more_by_name(cfg, &names)
        })
        .max(0.0)
}

/// Game Armour Break keyword: non-player targets take increased
/// Physical damage from Hits while Fully Broken (poe2db.tw/us/Keywords).
/// `broken_armour_and_sundered_armour_debuff_effect_+%` scales that effect.
pub(super) fn fully_broken_effect(db: &ModDb, cfg: &CalcConfig) -> f64 {
    let names = ["FullyBrokenArmourEffect"];
    let base = if cfg.constants.poe_1_0_enemy_rules {
        25.0
    } else {
        20.0
    };
    base * (1.0 + db.sum_by_name(ModType::Inc, cfg, &names) / 100.0).max(0.0)
        * db.more_by_name(cfg, &names)
}

pub(crate) fn apply_fully_broken_effect(env: &mut Env) {
    if !env.cfg.mode_effective
        || env.enemy.mod_db.flag(&env.cfg, "ArmourBreakImmune")
        || !(env.cfg.condition("EnemyArmourFullyBroken")
            || env
                .enemy
                .mod_db
                .flag(&env.cfg, "Condition:ArmourFullyBroken"))
        || env
            .enemy
            .mod_db
            .named("PhysicalDamageTaken")
            .any(|m| m.source.as_deref() == Some("FullyBrokenArmour"))
    {
        return;
    }
    let effect = fully_broken_effect(&env.player.mod_db, &env.cfg);
    let all_damage = effect != 0.0
        && env
            .player
            .mod_db
            .flag(&env.cfg, "FullyBrokenArmourIncreasesAllDamageFromHits");
    let all_damage_origin = all_damage
        .then(|| {
            env.player
                .mod_db
                .flag_origin(&env.cfg, "FullyBrokenArmourIncreasesAllDamageFromHits")
        })
        .flatten();
    for (damage_type, extension) in [
        ("Physical", None),
        ("Fire", Some("ArmourBreakFireDamageTaken")),
        ("Cold", Some("ArmourBreakColdDamageTaken")),
        ("Lightning", Some("ArmourBreakLightningDamageTaken")),
        ("Chaos", None),
    ] {
        let mut source = SourceId::new(SourceKind::Buff, "debuff.FullyBrokenArmour");
        if damage_type != "Physical" {
            if effect == 0.0 {
                continue;
            }
            let specific = extension.filter(|flag| env.player.mod_db.flag(&env.cfg, flag));
            if specific.is_none() && !all_damage {
                continue;
            }
            // This extends the inflicted enemy debuff, so other actors hitting
            // that enemy benefit too. It does not transfer the granting flag or
            // borrow a minion's modifiers to the player's Armour Break.
            if let Some(origin) = specific
                .and_then(|flag| env.player.mod_db.flag_origin(&env.cfg, flag))
                .or_else(|| all_damage_origin.clone())
            {
                source = origin;
            }
        }
        env.enemy.mod_db.add_mod(
            Modifier::number(format!("{damage_type}DamageTaken"), ModType::Inc, effect)
                .with_keyword_flags(KeywordFlags::HIT)
                .with_source("FullyBrokenArmour")
                .with_origin(ModifierSource::new(source).with_raw_text(format!(
                    "Fully Broken Armour: {effect}% increased {damage_type} damage taken from Hits"
                ))),
        );
    }
    if env
        .player
        .mod_db
        .flag(&env.cfg, "FullArmourBreakCountsAsFullLife")
        && !env.cfg.condition("EnemyFullLife")
    {
        env.cfg.conditions.insert("EnemyFullLife".into(), true);
        let origin = env
            .player
            .mod_db
            .flag_source(&env.cfg, "FullArmourBreakCountsAsFullLife")
            .cloned();
        env.enemy.mod_db.add_mod(
            Modifier::flag("Condition:FullLife")
                .with_source("FullyBrokenArmour")
                .with_optional_origin(origin),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calc::{Actor, ActorBaseStats};

    #[test]
    fn configured_amount_respects_full_break_and_the_lower_bound() {
        for (amount, below_zero, expected) in [
            (0.0, false, 0.0),
            (250.0, false, 750.0),
            (1500.0, false, 0.0),
            (1500.0, true, -500.0),
            (2500.0, true, -1000.0),
            (0.0, true, -1000.0),
        ] {
            let mut env = Env::new(Actor::new(80, ActorBaseStats::default()));
            env.cfg = env
                .cfg
                .with_mode_effective(true)
                .with_condition("CanArmourBreakBelowZero", below_zero);
            env.enemy.mod_db.add_list([
                Modifier::number("Armour", ModType::Base, 1000.0),
                Modifier::flag("ArmourBreakConfigured"),
                Modifier::number("ArmourBreakAmount", ModType::Base, amount),
            ]);
            apply_armour_break(&mut env);
            assert_eq!(
                env.enemy.mod_db.override_(&env.cfg, "Armour"),
                Some(expected)
            );
            assert_eq!(env.cfg.condition("EnemyArmourFullyBroken"), expected <= 0.0);
            apply_armour_break(&mut env);
            assert_eq!(
                env.enemy.mod_db.override_(&env.cfg, "Armour"),
                Some(expected)
            );
        }
    }
}
