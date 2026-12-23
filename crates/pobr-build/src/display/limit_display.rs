//! Display value extraction and derived detail formulas for [`LimitViews`].

use pobr_calc::calc::ailment_apply::AppliedAilment;
use pobr_calc::calc::limit_display::DEFAULT_FULL_LIFE_PERCENTAGE;
use pobr_calc::calc::{DerivedDetail, Env, OutputTable};

/// Ids whose detail is a derived formula (listed in `DERIVED_STATS`); the
/// others are modifier queries named in `source_names`.
pub(crate) fn has_derived_detail(stat: &str) -> bool {
    matches!(
        stat,
        "LowLifePercentage"
            | "LifeCancellableReservation"
            | "ManaCancellableReservation"
            | "FullLifePercentage"
            | "FullManaPercentage"
            | "DurationMod"
            | "FreezeThreshold"
            | "StrikeTargets"
            | "LowestAttribute"
            | "MaximumChill"
            | "MaximumShock"
            | "CurrentChill"
            | "CurrentShock"
    )
}

pub(crate) fn display_value(out: &OutputTable, stat: &str) -> Option<f64> {
    let v = &out.limit_views;
    Some(match stat {
        "CharmLimit" => v.charm_limit,
        "CharmSlotCap" => v.charm_slot_cap,
        "EnemyCurseLimit" => v.enemy_curse_limit,
        "EnemyMarkLimit" => v.enemy_mark_limit,
        "ActiveHazardLimit" => v.hazard_rune_limit,
        "ActionSpeedMod" => v.action_speed_mod,
        "MovementSpeedMod" => v.movement_speed_mod,
        "LightRadiusMod" => v.light_radius_mod,
        "FreezeThresholdAdded" => v.freeze_threshold_added,
        "FreezeThresholdMod" => v.freeze_threshold_mod,
        "FreezeThreshold" => v.freeze_threshold,
        "LifeRecoveryRateMod" => v.life_recovery_rate_mod,
        "ManaRecoveryRateMod" => v.mana_recovery_rate_mod,
        "EnergyShieldRecoveryRateMod" => v.energy_shield_recovery_rate_mod,
        // The radius in tenths of a metre; `PresenceRadiusMetres` holds the
        // same floored value in metres.
        "PresenceRadius" => (out.presence_radius_metres * 10.0).round(),
        "LowLifePercentage" => v.low_life_percentage,
        "LifeCancellableReservation" => v.life_cancellable_reservation,
        "ManaCancellableReservation" => v.mana_cancellable_reservation,
        "FullLifePercentage" => v.full_life_percentage,
        "FullManaPercentage" => v.full_mana_percentage,
        "DurationMod" => v.duration_mod,
        "StrikeTargets" => v.strike_targets,
        "LowestAttribute" => v.lowest_attribute,
        "GlobalGemAttributeRequirements" => v.global_gem_attribute_requirements,
        "GlobalItemAttributeRequirements" => v.global_item_attribute_requirements,
        "GlobalWeaponAttributeRequirements" => v.global_weapon_attribute_requirements,
        "MaximumChill" => v.applied.chill.maximum,
        "MaximumShock" => v.applied.shock.maximum,
        "CurrentChill" => v.applied.chill.current,
        "CurrentShock" => v.applied.shock.current,
        _ => return None,
    })
}

/// The override replaces the default threshold outright, so the formula is
/// the chosen threshold; the context says which it was.
fn full_pool_detail(pool: &str, value: f64, overridden: Option<f64>) -> DerivedDetail {
    DerivedDetail {
        formula: format!("Full{pool}Threshold"),
        inputs: vec![(format!("Full{pool}Threshold"), value)],
        context: vec![
            (
                format!("DefaultFull{pool}Threshold"),
                DEFAULT_FULL_LIFE_PERCENTAGE,
            ),
            (
                format!("Full{pool}ThresholdOverridden"),
                f64::from(u8::from(overridden.is_some())),
            ),
        ],
    }
}

fn maximum_detail(name: &str, applied: &AppliedAilment) -> DerivedDetail {
    let terms = applied.terms;
    match terms.override_value {
        Some(value) => DerivedDetail {
            formula: format!("{name}MaxOverride"),
            inputs: vec![(format!("{name}MaxOverride"), value)],
            context: Vec::new(),
        },
        None => DerivedDetail {
            formula: format!("GameMaximum + {name}Max"),
            inputs: vec![
                ("GameMaximum".into(), terms.game_maximum),
                (format!("{name}Max"), terms.bonus),
            ],
            context: Vec::new(),
        },
    }
}

fn current_detail(applied: &AppliedAilment) -> DerivedDetail {
    if !applied.applied {
        // No source applies the ailment, or it is already applied.
        return DerivedDetail {
            formula: "NotApplied".into(),
            inputs: vec![("NotApplied".into(), 0.0)],
            context: vec![
                ("EnemyAilmentMagnitude".into(), applied.enemy_value),
                ("MaximumMagnitude".into(), applied.maximum),
            ],
        };
    }
    if applied.stacks > 1.0 {
        return DerivedDetail {
            formula: "floor(min(max(AilmentSourceMagnitude, EnemyAilmentMagnitude), MaximumMagnitude)) * AilmentStacks"
                .into(),
            inputs: vec![
                ("AilmentSourceMagnitude".into(), applied.source),
                ("EnemyAilmentMagnitude".into(), applied.enemy_value),
                ("MaximumMagnitude".into(), applied.maximum),
                ("AilmentStacks".into(), applied.stacks),
            ],
            context: Vec::new(),
        };
    }
    DerivedDetail {
        formula: "floor(min(max(AilmentSourceMagnitude, EnemyAilmentMagnitude), MaximumMagnitude))"
            .into(),
        inputs: vec![
            ("AilmentSourceMagnitude".into(), applied.source),
            ("EnemyAilmentMagnitude".into(), applied.enemy_value),
            ("MaximumMagnitude".into(), applied.maximum),
        ],
        context: Vec::new(),
    }
}

pub(crate) fn detail(env: &Env, stat: &str) -> Option<DerivedDetail> {
    let out = &env.player.output;
    let (formula, inputs): (&str, Vec<(String, f64)>) = match stat {
        "LowLifePercentage" => match out.limit_views.low_life_override {
            Some(value) => (
                "LowLifePercentage",
                vec![("LowLifePercentage".into(), value)],
            ),
            None => (
                "LowPoolThreshold * 100",
                vec![(
                    "LowPoolThreshold".into(),
                    env.cfg.constants.game().low_pool_threshold,
                )],
            ),
        },
        "LifeCancellableReservation" => (
            "max(100 - ExtraLifeReserved, 0)",
            vec![(
                "ExtraLifeReserved".into(),
                out.limit_views.life_permanent_reserved,
            )],
        ),
        "ManaCancellableReservation" => (
            "max(100 - ExtraManaReserved, 0)",
            vec![(
                "ExtraManaReserved".into(),
                out.limit_views.mana_permanent_reserved,
            )],
        ),
        "FullLifePercentage" => {
            let views = &out.limit_views;
            return Some(full_pool_detail(
                "Life",
                views.full_life_percentage,
                views.full_life_override,
            ));
        }
        "FullManaPercentage" => {
            let views = &out.limit_views;
            return Some(full_pool_detail(
                "Mana",
                views.full_mana_percentage,
                views.full_mana_override,
            ));
        }
        "FreezeThreshold" => (
            "(AilmentThreshold + FreezeThresholdAdded) * FreezeThresholdMod",
            vec![
                ("AilmentThreshold".into(), out.ailment_threshold),
                (
                    "FreezeThresholdAdded".into(),
                    out.limit_views.freeze_threshold_added,
                ),
                (
                    "FreezeThresholdMod".into(),
                    out.limit_views.freeze_threshold_mod,
                ),
            ],
        ),
        "DurationMod" => (
            "max((1 + DurationIncreased / 100) * DurationMore, 0)",
            vec![
                (
                    "DurationIncreased".into(),
                    out.limit_views.duration_increased,
                ),
                ("DurationMore".into(), out.limit_views.duration_more),
            ],
        ),
        "StrikeTargets" => (
            "StrikeSkill * (1 + AdditionalStrikeTarget)",
            vec![
                (
                    "StrikeSkill".into(),
                    f64::from(u8::from(out.limit_views.strike_skill)),
                ),
                (
                    "AdditionalStrikeTarget".into(),
                    out.limit_views.additional_strike_targets,
                ),
            ],
        ),
        "LowestAttribute" => (
            "min(Strength, Dexterity, Intelligence)",
            vec![
                ("Strength".into(), out.strength),
                ("Dexterity".into(), out.dexterity),
                ("Intelligence".into(), out.intelligence),
            ],
        ),
        "MaximumChill" => return Some(maximum_detail("Chill", &out.limit_views.applied.chill)),
        "MaximumShock" => return Some(maximum_detail("Shock", &out.limit_views.applied.shock)),
        "CurrentChill" => return Some(current_detail(&out.limit_views.applied.chill)),
        "CurrentShock" => return Some(current_detail(&out.limit_views.applied.shock)),
        _ => return None,
    };
    Some(DerivedDetail {
        formula: formula.into(),
        inputs,
        context: Vec::new(),
    })
}
