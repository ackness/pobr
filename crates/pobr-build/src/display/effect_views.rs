//! Derived detail formulas for [`pobr_calc::calc::effect_views::EffectTerms`].

use pobr_calc::calc::effect_views::{ArmourBreakTerms, DEBUFFS, INFUSIONS};
use pobr_calc::calc::{DerivedDetail, Env};

/// The views with a derived detail; each detail's inputs reconstruct the value.
pub const DETAIL_STATS: [&str; 16] = [
    "PinBuildupRequired",
    "PinDuration",
    "ArmourBreakPerHit",
    "HitsToFullyBreakArmour",
    "TimeToFullyBreakArmour",
    "DazeUptime",
    "MaimUptime",
    "BlindUptime",
    "CoveredInAshUptime",
    "MaximumFireInfusions",
    "MaximumColdInfusions",
    "MaximumLightningInfusions",
    "ElementalInfusionDuration",
    "SurroundedRadiusMetres",
    "CurseActivationDelay",
    "RemnantsPerUse",
];

pub(crate) fn has_derived_detail(stat: &str) -> bool {
    DETAIL_STATS.contains(&stat)
}

fn armour_break_inputs(t: &ArmourBreakTerms) -> (String, Vec<(String, f64)>) {
    let mut inputs = vec![("ArmourBreakFlat".to_string(), t.flat)];
    let mut damage = String::new();
    if t.heavy_stun_percent != 0.0 {
        inputs.push(("EnemyArmour".into(), t.enemy_armour));
        inputs.push(("ArmourBreakOnHeavyStunPercent".into(), t.heavy_stun_percent));
        damage.push_str(" + EnemyArmour * ArmourBreakOnHeavyStunPercent / 100");
    }
    for (name, dealt, percent) in &t.from_damage {
        let dealt_id = format!("{name}Damage");
        damage.push_str(&format!(" + {dealt_id} * {name} / 100"));
        inputs.push((dealt_id, *dealt));
        inputs.push((name.clone(), *percent));
    }
    let critical = if t.critical_increased != 0.0 {
        inputs.push(("CriticalArmourBreakBase".into(), t.critical_base));
        inputs.push(("CriticalArmourBreak".into(), t.critical_increased));
        " + CriticalArmourBreakBase * CriticalArmourBreak / 100"
    } else {
        ""
    };
    inputs.extend([
        ("ArmourBreakIncreased".into(), t.increased),
        ("ArmourBreakMore".into(), t.more),
        ("ArmourBreakRarityMultiplier".into(), t.rarity_multiplier),
    ]);
    (
        format!(
            "max(((ArmourBreakFlat{damage}) * (1 + ArmourBreakIncreased / 100){critical}) * ArmourBreakMore * ArmourBreakRarityMultiplier, 0)"
        ),
        inputs,
    )
}

pub(super) fn consumption_context(env: &Env, applies: bool) -> Vec<(String, f64)> {
    if applies && env.cfg.constants.poe_1_0_enemy_rules {
        vec![(
            "BaseImmobilisationConsumptions".into(),
            pobr_calc::calc::effect_views::base_immobilisation_consumptions(env).into(),
        )]
    } else {
        Vec::new()
    }
}

pub(crate) fn detail(env: &Env, stat: &str) -> Option<DerivedDetail> {
    let terms = &env.player.output.effect_terms;
    let (formula, inputs): (String, Vec<(String, f64)>) = match stat {
        "PinBuildupRequired" => {
            let t = &terms.pin;
            (
                "CanInflictPin * (100 - PinsPrimedEnemies * (100 - PrimedPinThreshold))".into(),
                vec![
                    ("CanInflictPin".into(), f64::from(u8::from(t.enabled))),
                    ("PinsPrimedEnemies".into(), f64::from(u8::from(t.on_primed))),
                    ("PrimedPinThreshold".into(), t.primed_threshold),
                ],
            )
        }
        "PinDuration" => {
            let t = &terms.pin;
            (
                "CanInflictPin * max(BasePinDuration * (1 + PinDurationIncreased / 100) * PinDurationMore * EnemyDebuffDuration, 0)".into(),
                vec![
                    ("CanInflictPin".into(), f64::from(u8::from(t.enabled))),
                    ("BasePinDuration".into(), t.duration.base),
                    ("PinDurationIncreased".into(), t.duration.increased),
                    ("PinDurationMore".into(), t.duration.more),
                    ("EnemyDebuffDuration".into(), t.enemy_duration),
                ],
            )
        }
        "ArmourBreakPerHit" => armour_break_inputs(&terms.armour_break),
        "HitsToFullyBreakArmour" | "TimeToFullyBreakArmour" => {
            let t = &terms.armour_break;
            let mut inputs = vec![
                ("EnemyArmour".to_string(), t.enemy_armour),
                ("ArmourBreakPerHit".to_string(), t.per_hit()),
            ];
            let mut formula = "ceil(round(EnemyArmour / ArmourBreakPerHit, 9))".to_string();
            if stat == "TimeToFullyBreakArmour" {
                inputs.push(("LandedHitsPerSecond".into(), t.hit_rate));
                formula = format!("{formula} / LandedHitsPerSecond");
            }
            if t.per_hit() <= 0.0
                || t.enemy_armour <= 0.0
                || (stat == "TimeToFullyBreakArmour" && t.hit_rate <= 0.0)
            {
                formula = "0 * ArmourBreakPerHit".into();
            }
            (formula, inputs)
        }
        "DazeUptime" | "MaimUptime" | "BlindUptime" | "CoveredInAshUptime" => {
            let index = DEBUFFS.iter().position(|d| d.0 == stat)?;
            let t = &terms.uptime[index];
            (
                "CanInflictDebuff * 100 * ((HitsPerDuration - floor(HitsPerDuration)) * (1 - pow(1 - DebuffChance / 100, floor(HitsPerDuration) + 1)) + (1 - HitsPerDuration + floor(HitsPerDuration)) * (1 - pow(1 - DebuffChance / 100, floor(HitsPerDuration))))".into(),
                vec![
                    ("CanInflictDebuff".into(), if t.enabled { 1.0 } else { 0.0 }),
                    ("DebuffChance".into(), t.chance.clamp(0.0, 100.0)),
                    ("HitsPerDuration".into(), t.hits_per_duration().max(0.0)),
                    ("LandedHitsPerSecond".into(), t.hit_rate),
                    ("DebuffBaseDuration".into(), t.base_duration),
                    ("DebuffDurationIncreased".into(), t.increased_duration),
                    ("EnemyDebuffDuration".into(), t.enemy_duration),
                ],
            )
        }
        "MaximumFireInfusions" | "MaximumColdInfusions" | "MaximumLightningInfusions" => {
            let index = INFUSIONS.iter().position(|d| d.0 == stat)?;
            let t = &terms.infusions[index];
            (
                "max(BaseMaximumInfusions + AddedMaximumInfusions, 0)".into(),
                vec![
                    ("BaseMaximumInfusions".into(), t.base),
                    ("AddedMaximumInfusions".into(), t.added),
                ],
            )
        }
        "ElementalInfusionDuration" => {
            let t = &terms.infusion_duration;
            (
                "max(BaseInfusionDuration * (1 + InfusionDurationIncreased / 100) * InfusionDurationMore, 0)".into(),
                vec![
                    ("BaseInfusionDuration".into(), t.base + t.added),
                    ("InfusionDurationIncreased".into(), t.increased),
                    ("InfusionDurationMore".into(), t.more),
                ],
            )
        }
        "SurroundedRadiusMetres" => {
            let t = &terms.surrounded;
            (
                "floor(SurroundedBaseRadius * floor(100 * sqrt(max((1 + SurroundedAreaIncreased / 100) * SurroundedAreaMore, 0))) / 100) / 10".into(),
                vec![
                    ("SurroundedBaseRadius".into(), t.base + t.added),
                    ("SurroundedAreaIncreased".into(), t.increased),
                    ("SurroundedAreaMore".into(), t.more),
                ],
            )
        }
        "CurseActivationDelay" => {
            let t = &terms.curse_delay;
            (
                "CanCurse * max(CurseBaseDelay * (1 + CurseDelayIncreased / 100) * CurseDelayMore, 0)"
                    .into(),
                vec![
                    ("CanCurse".into(), if t.enabled { 1.0 } else { 0.0 }),
                    ("CurseBaseDelay".into(), t.base + t.added),
                    ("CurseDelayIncreased".into(), t.increased),
                    ("CurseDelayMore".into(), t.more),
                ],
            )
        }
        "RemnantsPerUse" => {
            let t = &terms.remnants;
            (
                "CreatesRemnants * (1 + AdditionalRemnantChance / 100)".into(),
                vec![
                    ("CreatesRemnants".into(), if t.enabled { 1.0 } else { 0.0 }),
                    ("AdditionalRemnantChance".into(), t.added.max(0.0)),
                ],
            )
        }
        _ => return None,
    };
    Some(DerivedDetail {
        formula,
        inputs,
        context: consumption_context(env, stat == "PinDuration" && terms.pin.duration() > 0.0),
    })
}
