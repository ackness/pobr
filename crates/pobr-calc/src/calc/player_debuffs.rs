//! Incoming debuff magnitudes supplied by player configuration.
//!
//! `shocked_effect_on_self_+%` and `chill_effectiveness_on_self_+%`
//! modify the magnitude on the player, not outgoing ailments or duration.
//! No incoming hit or ailment uptime is inferred from the configured state.

use pobr_data::prelude::*;

use crate::{CalcConfig, ModDb, Modifier};

use super::Env;

/// Exact player-side query names, shared with source details. Enemy curses
/// query their own database and never read these player modifiers.
pub fn view_names(stat: &str) -> &'static [&'static str] {
    match stat {
        "ExposureEffectOnSelf" => &["ExposureEffectOnSelf"],
        "WitherEffectOnSelf" => &["WitherEffectOnSelf"],
        "SelfBleedEffect" => &["SelfBleedEffect"],
        "SelfIgniteEffect" => &["SelfIgniteEffect"],
        "SelfChillEffect" => &["SelfChillEffect"],
        "SelfFreezeEffect" => &["SelfFreezeEffect"],
        "SelfPoisonEffect" => &["SelfPoisonEffect"],
        // Blind is a debuff, not an ailment: no game stat changes its
        // duration on the player, so only debuff expiration applies.
        "SelfBlindDuration" => &["SelfBlindDuration"],
        "DebuffExpirationModifier" => &["SelfDebuffExpirationRate"],
        "CurseEffectOnSelf" => &["CurseEffectOnSelf"],
        "SelfBleedDuration" => &["SelfBleedDuration", "SelfAilmentDuration"],
        "SelfPoisonDuration" => &["SelfPoisonDuration", "SelfAilmentDuration"],
        "SelfIgniteDuration" => &[
            "SelfIgniteDuration",
            "SelfAilmentDuration",
            "SelfElementalAilmentDuration",
        ],
        "SelfChillDuration" => &[
            "SelfChillDuration",
            "SelfAilmentDuration",
            "SelfElementalAilmentDuration",
        ],
        "SelfFreezeDuration" => &[
            "SelfFreezeDuration",
            "SelfAilmentDuration",
            "SelfElementalAilmentDuration",
        ],
        "SelfShockDuration" => &[
            "SelfShockDuration",
            "SelfAilmentDuration",
            "SelfElementalAilmentDuration",
        ],
        "CorruptedBloodImmunity" => &["CorruptedBloodImmune"],
        "MaimImmunity" => &["MaimImmune"],
        "FlammabilityImmunity" => &["FlammabilityImmune"],
        "HinderImmunity" => &["HinderImmune"],
        "CurseImmunity" => &["CurseImmune"],
        "ExposureImmunity" => &["ExposureImmune"],
        "BlindImmunity" => &["BlindImmune", "Condition:CannotBeBlinded"],
        "BlockRecovery" => &["BlockRecovery"],
        _ => &[],
    }
}

pub fn is_duration_view(stat: &str) -> bool {
    view_names(stat).contains(&"SelfAilmentDuration") || stat == "SelfBlindDuration"
}

/// These are modifier views, even without a configured incoming debuff.
/// Game debuff_time_passed_+% scales the rate at which duration elapses.
pub(super) fn calculate_views(env: &mut Env) {
    let db = &env.player.mod_db;
    let cfg = &env.cfg;
    let expiration = expiration_factor(db, cfg);
    let percent = |stat| {
        if is_duration_view(stat) {
            duration_percent(db, cfg, stat)
        } else {
            let names = view_names(stat);
            ((100.0 + db.sum_by_name(ModType::Inc, cfg, names)) * db.more_by_name(cfg, names))
                .max(0.0)
        }
    };
    let out = &mut env.player.output;
    out.exposure_effect_on_self = percent("ExposureEffectOnSelf");
    out.wither_effect_on_self = percent("WitherEffectOnSelf");
    out.self_bleed_effect = percent("SelfBleedEffect");
    out.self_ignite_effect = percent("SelfIgniteEffect");
    out.self_chill_effect = percent("SelfChillEffect");
    out.self_freeze_effect = percent("SelfFreezeEffect");
    out.self_poison_effect = percent("SelfPoisonEffect");
    out.self_blind_duration = percent("SelfBlindDuration");
    out.debuff_expiration_modifier = 100.0 * expiration;
    out.curse_effect_on_self = percent("CurseEffectOnSelf");
    out.self_bleed_duration = percent("SelfBleedDuration");
    out.self_poison_duration = percent("SelfPoisonDuration");
    out.self_ignite_duration = percent("SelfIgniteDuration");
    out.self_chill_duration = percent("SelfChillDuration");
    out.self_freeze_duration = percent("SelfFreezeDuration");
    out.self_shock_duration = percent("SelfShockDuration");
    out.corrupted_blood_immunity = db.flag(cfg, "CorruptedBloodImmune");
    out.maim_immunity = db.flag(cfg, "MaimImmune");
    out.flammability_immunity = db.flag(cfg, "FlammabilityImmune");
    out.hinder_immunity = db.flag(cfg, "HinderImmune");
    out.curse_immunity = db.flag(cfg, "CurseImmune");
    out.exposure_immunity = db.flag(cfg, "ExposureImmune");
    // Query both names without short-circuiting so the ledger records reads of
    // both `BlindImmune` and `Condition:CannotBeBlinded` (from "Cannot be Blinded").
    let blind_immune = db.flag(cfg, "BlindImmune");
    let cannot_be_blinded = db.flag(cfg, "Condition:CannotBeBlinded");
    out.blind_immunity = blind_immune || cannot_be_blinded;
}

fn expiration_factor(db: &ModDb, cfg: &CalcConfig) -> f64 {
    let expiration_rate = db.sum_by_name(ModType::Base, cfg, &["SelfDebuffExpirationRate"]);
    let denom = 100.0 + expiration_rate;
    if denom <= 0.0 {
        f64::INFINITY
    } else {
        100.0 / denom
    }
}

fn duration_percent(db: &ModDb, cfg: &CalcConfig, stat: &str) -> f64 {
    let names = view_names(stat);
    let base =
        ((100.0 + db.sum_by_name(ModType::Inc, cfg, names)) * db.more_by_name(cfg, names)).max(0.0);
    if base == 0.0 {
        return 0.0;
    }
    base * expiration_factor(db, cfg)
}

pub(super) fn duration_factor(db: &ModDb, cfg: &CalcConfig, stat: &str) -> f64 {
    duration_percent(db, cfg, stat) / 100.0
}

pub(super) fn effect(db: &ModDb, cfg: &CalcConfig, name: &str) -> f64 {
    let names = [name];
    ((1.0 + db.sum_by_name(ModType::Inc, cfg, &names) / 100.0) * db.more_by_name(cfg, &names))
        .max(0.0)
}

fn apply_self_despair(env: &mut Env) {
    let cfg = &mut env.cfg;
    let db = &mut env.player.mod_db;
    let base = cfg.stat("SelfDespairChaosResistance");
    if base == 0.0
        || !db.flag(cfg, "SelfDespair")
        || db.flag(cfg, "CurseImmune")
        || db.sum_by_name(ModType::Base, &*cfg, &["AvoidCurse"]) >= 100.0
    {
        return;
    }
    cfg.conditions.insert("Cursed".into(), true);
    cfg.conditions.insert("AffectedByDespair".into(), true);
    *cfg.multipliers.entry("CurseOnSelf".into()).or_default() += 1.0;
    let scope = cfg.clone().with_skill_name(Some("despair".into()));
    let reduction = (base * effect(db, &scope, "CurseEffectOnSelf")).round();
    if reduction != 0.0 && !db.flag(cfg, "UnaffectedByCurses") {
        let mut modifier = Modifier::number("ChaosResistance", ModType::Base, reduction);
        modifier.origin = db
            .named("SelfDespair")
            .find(|m| m.matches(cfg))
            .and_then(|m| m.origin.clone());
        db.add_mod(modifier);
    }
}

/// Runs once after item, flask and buff modifiers have reached the player.
pub(super) fn apply(env: &mut Env) {
    apply_self_despair(env);
    if !env.cfg.mode_combat {
        return;
    }
    let db = &mut env.player.mod_db;
    let cfg = &env.cfg;

    // Config already supplies Shock's damage-taken magnitude. Scale that
    // contribution only, retaining its source, conditions and attribution.
    let shocks: Vec<_> = db
        .named("DamageTaken")
        .filter(|modifier| {
            modifier.source.as_deref() == Some("Shock")
                && modifier.mod_type == ModType::Inc
                && modifier.matches(cfg)
        })
        .cloned()
        .collect();
    if !shocks.is_empty() {
        let scale = if db.flag(cfg, "ShockImmune") {
            0.0
        } else {
            effect(db, cfg, "SelfShockEffect")
        };
        for mut modifier in shocks {
            if let Some(value) = modifier.value.as_number() {
                modifier.value = crate::ModValue::Number(value * scale);
                db.replace_mod(modifier);
            }
        }
    }

    // The supplied ChillVal is a magnitude, not an enemy hit from which to
    // derive one. Without an explicit magnitude, leave the slow unresolved.
    if (cfg.condition("Chilled") || db.flag(cfg, "Condition:Chilled"))
        && !db.flag(cfg, "ChillImmune")
        && let Some(magnitude) = db.override_(cfg, "ChillVal")
    {
        let magnitude = magnitude.max(0.0) * effect(db, cfg, "SelfChillEffect");
        let sign = if db.flag(cfg, "SelfChillEffectIsReversed") {
            1.0
        } else {
            -1.0
        };
        db.add_mod(
            Modifier::number("ActionSpeed", ModType::Inc, sign * magnitude)
                .with_source("Chill")
                .with_origin(
                    ModifierSource::new(SourceId::new(SourceKind::Buff, "debuff.Chill.player"))
                        .with_raw_text(format!("Chill: {magnitude}% action speed")),
                ),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duration_percent_clamps_negative_inc_to_zero() {
        let mut db = ModDb::new();
        db.add_mod(Modifier::number("SelfShockDuration", ModType::Inc, -150.0));
        let cfg = CalcConfig::default();
        assert_eq!(duration_percent(&db, &cfg, "SelfShockDuration"), 0.0);
        assert_eq!(duration_factor(&db, &cfg, "SelfShockDuration"), 0.0);
    }

    #[test]
    fn expiration_factor_guards_zero_or_negative_denominator_without_negative_or_nan() {
        let cfg = CalcConfig::default();
        for rate in [-100.0, -150.0] {
            let mut db = ModDb::new();
            db.add_mod(Modifier::number(
                "SelfDebuffExpirationRate",
                ModType::Base,
                rate,
            ));
            assert_eq!(expiration_factor(&db, &cfg), f64::INFINITY, "rate={rate}");
            assert_eq!(
                duration_percent(&db, &cfg, "SelfShockDuration"),
                f64::INFINITY,
                "rate={rate}"
            );
            assert_eq!(
                duration_factor(&db, &cfg, "SelfShockDuration"),
                f64::INFINITY,
                "rate={rate}"
            );

            // Zero base duration multiplied by infinite expiration must stay 0, never NaN.
            db.add_mod(Modifier::number("SelfShockDuration", ModType::Inc, -120.0));
            assert_eq!(duration_percent(&db, &cfg, "SelfShockDuration"), 0.0);
            assert_eq!(duration_factor(&db, &cfg, "SelfShockDuration"), 0.0);
        }
    }
}
