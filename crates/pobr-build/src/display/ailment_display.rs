//! Calcs views of the inputs already resolved by the ailment stage.
use pobr_data::prelude::{AilmentType, DamageType};

use pobr_calc::calc::{AilmentStageTerms, DerivedDetail, Env, OutputTable, ailment};

fn split_stat(stat: &str) -> Option<(AilmentType, &str)> {
    for (prefix, kind) in [
        ("Ignite", AilmentType::Ignite),
        ("Bleed", AilmentType::Bleed),
        ("Poison", AilmentType::Poison),
    ] {
        if let Some(suffix) = stat.strip_prefix(prefix) {
            let scalar = matches!(
                suffix,
                "Duration"
                    | "EffMult"
                    | "MagnitudeEffect"
                    | "RollAverage"
                    | "StacksMax"
                    | "StackPotentialPercent"
            ) || (kind == AilmentType::Ignite && suffix == "ChancePerHit")
                || (kind != AilmentType::Ignite && suffix == "Chance");
            let range = match kind {
                AilmentType::Ignite => matches!(
                    suffix,
                    "FireMin" | "FireMax" | "ColdMin" | "ColdMax" | "LightningMin" | "LightningMax"
                ),
                AilmentType::Bleed => matches!(suffix, "PhysicalMin" | "PhysicalMax"),
                AilmentType::Poison => matches!(
                    suffix,
                    "PhysicalMin" | "PhysicalMax" | "ChaosMin" | "ChaosMax"
                ),
                _ => false,
            };
            return (scalar || range).then_some((kind, suffix));
        }
    }
    None
}

pub(crate) fn is_display_stat(stat: &str) -> bool {
    stat == "ShockChance" || is_non_damaging_view(stat) || split_stat(stat).is_some()
}

/// Views of the Shock / Chill / Freeze / Electrocute terms the ailment stage retains.
fn is_non_damaging_view(stat: &str) -> bool {
    matches!(
        stat,
        "ShockDuration"
            | "ChillDuration"
            | "FreezeDuration"
            | "ElectrocuteDuration"
            | "ChillEffectMod"
            | "FreezeBuildupAvg"
    )
}

fn non_damaging_detail(env: &Env, stat: &str) -> DerivedDetail {
    let none = |gate: &str| DerivedDetail {
        formula: format!("0 * {gate}"),
        inputs: vec![(gate.to_string(), 0.0)],
        context: Vec::new(),
    };
    if stat == "FreezeBuildupAvg" {
        return match env.freeze_buildup_terms {
            Some(t) if t.enabled => DerivedDetail {
                formula:
                    "FreezeSourceHitAverage * FreezeBuildupPerDamage * EnemyFreezeBuildupMultiplier"
                        .into(),
                inputs: vec![
                    ("FreezeSourceHitAverage".into(), t.source),
                    ("FreezeBuildupPerDamage".into(), t.buildup_pct),
                    ("EnemyFreezeBuildupMultiplier".into(), t.enemy_multiplier),
                ],
                context: Vec::new(),
            },
            _ => none("CanFreeze"),
        };
    }
    let (kind, gate) = match stat {
        "ShockDuration" => (AilmentType::Shock, "CanShock"),
        "FreezeDuration" => (AilmentType::Freeze, "CanFreeze"),
        "ElectrocuteDuration" => (AilmentType::Electrocute, "CanElectrocute"),
        _ => (AilmentType::Chill, "CanChill"),
    };
    let Some((_, t)) = env.non_damaging_terms.iter().find(|(k, _)| *k == kind) else {
        return none(gate);
    };
    if stat == "ChillEffectMod" {
        return DerivedDetail {
            formula: "AttackerChillMagnitude * TargetChillMagnitude".into(),
            inputs: vec![
                ("AttackerChillMagnitude".into(), t.attacker_effect),
                ("TargetChillMagnitude".into(), t.defender_effect),
            ],
            context: Vec::new(),
        };
    }
    DerivedDetail {
        formula: "BaseAilmentDuration * (1 + AilmentDurationIncreased / 100) * AilmentDurationMore * EnemyDebuffDuration".into(),
        inputs: vec![
            ("BaseAilmentDuration".into(), t.duration.base),
            ("AilmentDurationIncreased".into(), t.duration.increased),
            ("AilmentDurationMore".into(), t.duration.more),
            ("EnemyDebuffDuration".into(), t.enemy_duration),
        ],
        context: super::effect_views::consumption_context(env, kind == AilmentType::Freeze && env.player.output.freeze_duration > 0.0),
    }
}

fn stage(out: &OutputTable, kind: AilmentType) -> Option<&AilmentStageTerms> {
    out.ailment_terms
        .iter()
        .find(|(k, _)| *k == kind)
        .map(|(_, t)| t)
}

fn source_range(stage: &AilmentStageTerms, suffix: &str) -> f64 {
    let (prefix, maximum) = if let Some(prefix) = suffix.strip_suffix("Max") {
        (prefix, true)
    } else {
        (suffix.trim_end_matches("Min"), false)
    };
    let damage_type = match prefix {
        "Physical" => DamageType::Physical,
        "Fire" => DamageType::Fire,
        "Cold" => DamageType::Cold,
        "Lightning" => DamageType::Lightning,
        "Chaos" => DamageType::Chaos,
        _ => return 0.0,
    };
    stage
        .sources
        .first()
        .into_iter()
        .flatten()
        .filter(|part| part.damage_type == damage_type)
        .map(|part| if maximum { part.hit_max } else { part.hit_min })
        .sum()
}

fn merged_max_stacks(out: &OutputTable, kind: AilmentType) -> f64 {
    match kind {
        AilmentType::Bleed => out.bleed_max_stacks,
        AilmentType::Ignite => out.ignite_max_stacks,
        AilmentType::Poison => out.poison_max_stacks,
        _ => 0.0,
    }
}

pub(crate) fn display_value(out: &OutputTable, stat: &str) -> Option<f64> {
    if stat == "ShockChance" {
        return Some(out.shock_chance * 100.0);
    }
    let (kind, suffix) = split_stat(stat)?;
    if suffix == "StacksMax" {
        return Some(merged_max_stacks(out, kind));
    }
    let Some(stage) = stage(out, kind) else {
        return Some(0.0);
    };
    let Some((_, t)) = stage.passes.first() else {
        return Some(0.0);
    };
    Some(match suffix {
        // The application chance is measured before over-stacking changes the roll.
        "ChancePerHit" => t.apply_chance * 100.0,
        "Chance" => {
            stage
                .passes
                .iter()
                .map(|(_, p)| p.apply_chance_rolled)
                .sum::<f64>()
                / stage.pass_count.max(1) as f64
                * 100.0
        }
        "Duration" => t.duration,
        "EffMult" => t.enemy,
        "MagnitudeEffect" => (1.0 + t.magnitude_inc / 100.0) * t.magnitude_more,
        "RollAverage" => t.damage_roll,
        "StackPotentialPercent" => t.stack_potential * 100.0,
        _ => source_range(stage, suffix),
    })
}

pub(crate) fn detail(env: &Env, stat: &str) -> Option<DerivedDetail> {
    if is_non_damaging_view(stat) {
        return Some(non_damaging_detail(env, stat));
    }
    let out = &env.player.output;
    let mut context = Vec::new();
    let one = |id: &str, value| (id.to_string(), vec![(id.to_string(), value)]);
    let (formula, inputs) = if stat == "ShockChance" {
        (
            "ShockApplicationChance * 100".into(),
            vec![("ShockApplicationChance".into(), out.shock_chance)],
        )
    } else {
        let (kind, suffix) = split_stat(stat)?;
        if suffix == "StacksMax" {
            return Some(DerivedDetail {
                formula: "MaximumAilmentStacks".into(),
                inputs: vec![("MaximumAilmentStacks".into(), merged_max_stacks(out, kind))],
                context,
            });
        }
        let Some(stage) = stage(out, kind) else {
            return Some(DerivedDetail {
                formula: "0 * AilmentInstances".into(),
                inputs: vec![("AilmentInstances".into(), 0.0)],
                context,
            });
        };
        let (_, t) = stage.passes.first()?;
        match suffix {
            "ChancePerHit" => (
                "AilmentApplicationChance * 100".into(),
                vec![("AilmentApplicationChance".into(), t.apply_chance)],
            ),
            "Chance" => {
                let mut rows: Vec<_> = stage
                    .passes
                    .iter()
                    .enumerate()
                    .map(|(index, (_, t))| {
                        (
                            format!("AilmentPass{}Chance", index + 1),
                            t.apply_chance_rolled,
                        )
                    })
                    .collect();
                let formula = format!(
                    "({}) / AilmentPassCount * 100",
                    rows.iter()
                        .map(|(id, _)| id.as_str())
                        .collect::<Vec<_>>()
                        .join(" + ")
                );
                rows.push(("AilmentPassCount".into(), stage.pass_count.max(1) as f64));
                (formula, rows)
            }
            "Duration" => {
                context.push(("BaseAilmentDuration".into(), t.base_duration));
                (
                    "AilmentDurationBeforeRate * EnemyDebuffDuration / AilmentDamageRate".into(),
                    vec![
                        ("AilmentDurationBeforeRate".into(), t.duration_before_rate),
                        ("EnemyDebuffDuration".into(), t.enemy_duration),
                        (
                            "AilmentDamageRate".into(),
                            if t.rate > 0.0 { t.rate } else { 1.0 },
                        ),
                    ],
                )
            }
            "EffMult" => {
                let damage_type = match kind {
                    AilmentType::Ignite => {
                        ailment::ignite_damage_type(&env.player.mod_db, &env.cfg)
                    }
                    AilmentType::Poison => DamageType::Chaos,
                    _ => DamageType::Physical,
                };
                let (resist, inc, more) = ailment::effmult_terms(
                    &env.enemy.mod_db,
                    &ailment::ailment_scoped_cfg(&env.cfg, kind),
                    damage_type,
                    env.cfg.mode_effective,
                );
                ("round((1 - AilmentEnemyResistance / 100) * (1 + AilmentDamageTakenIncreased / 100) * AilmentDamageTakenMore, 9)".into(), vec![
                    ("AilmentEnemyResistance".into(), resist), ("AilmentDamageTakenIncreased".into(), inc), ("AilmentDamageTakenMore".into(), more),
                ])
            }
            "MagnitudeEffect" => (
                "(1 + AilmentMagnitudeIncreased / 100) * AilmentMagnitudeMore".into(),
                vec![
                    ("AilmentMagnitudeIncreased".into(), t.magnitude_inc),
                    ("AilmentMagnitudeMore".into(), t.magnitude_more),
                ],
            ),
            "StackPotentialPercent" | "RollAverage" => {
                let active = if t.stacks > 0.0 {
                    t.stacks
                } else {
                    t.max_stacks.max(1.0)
                };
                context.extend([
                    ("AilmentHitChance".into(), t.hit_chance),
                    ("AilmentApplicationChance".into(), t.apply_chance),
                    ("AilmentDuration".into(), t.duration),
                    ("AilmentHitsPerSecond".into(), t.hits_per_second),
                ]);
                let formula = if suffix == "StackPotentialPercent" {
                    if t.max_stacks == 0.0 {
                        "0 * EstimatedAilmentStacks"
                    } else {
                        "EstimatedAilmentStacks / MaximumAilmentStacks * 100"
                    }
                } else if t.max_stacks > 0.0 && active > t.max_stacks {
                    "min(100, max(0, (EstimatedAilmentStacks - (MaximumAilmentStacks - 1) / 2) / (EstimatedAilmentStacks + 1) * 100))"
                } else {
                    "50 + 0 * EstimatedAilmentStacks"
                };
                (
                    formula.into(),
                    vec![
                        ("EstimatedAilmentStacks".into(), active),
                        ("MaximumAilmentStacks".into(), t.max_stacks),
                    ],
                )
            }
            _ => one(
                if suffix.ends_with("Max") {
                    "AilmentSourceMaximum"
                } else {
                    "AilmentSourceMinimum"
                },
                source_range(stage, suffix),
            ),
        }
    };
    Some(DerivedDetail {
        formula,
        inputs,
        context,
    })
}
