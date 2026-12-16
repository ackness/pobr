//! Gross resource generation and explicitly stated combat snapshots.

use pobr_data::prelude::*;

use crate::{CalcConfig, ModDb, Modifier};

use super::{Env, PassCondition};

/// Elapsed time since the player last reached maximum Power Charges.
/// Zero represents the instant after the transition.
const POWER_MAXIMUM_ELAPSED: &str = "PowerChargeMaximumElapsedSeconds";

pub(super) fn cleared_power_charges(db: &ModDb, cfg: &CalcConfig) -> bool {
    cfg.mode_combat
        && cfg.multiplier_if_set(POWER_MAXIMUM_ELAPSED) == Some(0.0)
        && db.flag(cfg, "LosePowerChargesAtMaximum")
}

pub(super) fn apply_power_charge_shock(env: &mut Env) {
    let db = &mut env.player.mod_db;
    let cfg = &mut env.cfg;
    let Some(elapsed) = cfg.multiplier_if_set(POWER_MAXIMUM_ELAPSED) else {
        return;
    };
    if !cfg.mode_combat {
        return;
    }
    // Redflare Conduit: shocked_for_4_seconds_on_reaching_maximum_power_charges.
    let duration = db.max_of_by_name(ModType::Base, cfg, &["ShockAtMaximumPowerChargesDuration"]);
    if duration <= 0.0 {
        return;
    }
    let duration = duration * super::player_debuffs::duration_factor(db, cfg, "SelfShockDuration");
    let within_duration =
        elapsed.is_finite() && elapsed >= 0.0 && (duration == f64::INFINITY || elapsed < duration);
    if !within_duration || db.flag(cfg, "ShockImmune") || db.flag(cfg, "ElementalAilmentImmune") {
        return;
    }
    let magnitude = 100.0 * cfg.constants.game().shock_default_effect;
    cfg.set_pass_condition(PassCondition::Shocked, true);

    // One Shock applies at a time. Increase the already configured amount
    // only by the difference when the game's default Shock is stronger.
    let configured = db
        .named("DamageTaken")
        .filter(|m| {
            m.source.as_deref() == Some("Shock") && m.mod_type == ModType::Inc && m.matches(&*cfg)
        })
        .filter_map(|m| m.effective_number(&*cfg))
        .sum::<f64>();
    if magnitude > configured {
        let mut shock = Modifier::number("DamageTaken", ModType::Inc, magnitude - configured)
            .with_source("Shock");
        shock.origin = db
            .evaluate_by_name(&*cfg, "ShockAtMaximumPowerChargesDuration")
            .into_iter()
            .filter(|row| row.active && row.modifier.mod_type == ModType::Base)
            .find_map(|row| row.modifier.origin.clone());
        db.add_mod(shock);
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ResourceGeneration {
    pub rage_on_ignite_hit: f64,
    pub rage_on_life_flask_use: f64,
    pub rage_on_spell_hit: f64,
    pub rage_per_second: f64,
    pub inherent_rage_loss_rate: f64,
    pub inherent_rage_loss_delay: f64,
    pub max_rage_on_hit_chance: f64,
    pub ally_rage_regen: f64,
    pub power_charge_on_hit_chance: f64,
    pub power_charge_on_crit_chance: f64,
    pub power_charge_on_infusion_consumption: f64,
    pub charge_per_second: [f64; 3],
    pub ally_charge_on_hit_chance: [f64; 3],
    pub maximum_darkness: f64,
    pub darkness_regen: f64,
    pub fragile_regrowth_per_second: f64,
    pub killstreak: u32,
    pub reapers_touch: u32,
}

impl ResourceGeneration {
    pub fn value(&self, id: &str) -> Option<f64> {
        Some(match id {
            "RageOnIgniteHit" => self.rage_on_ignite_hit,
            "RageOnLifeFlaskUse" => self.rage_on_life_flask_use,
            "RageOnSpellHit" => self.rage_on_spell_hit,
            "EventRagePerSecond" => self.rage_per_second,
            "InherentRageLossRate" => self.inherent_rage_loss_rate,
            "InherentRageLossDelay" => self.inherent_rage_loss_delay,
            "MaxRageOnHitChance" => self.max_rage_on_hit_chance,
            "AllyRageRegen" => self.ally_rage_regen,
            "PowerChargeOnHitChance" => self.power_charge_on_hit_chance,
            "PowerChargeOnCritChance" => self.power_charge_on_crit_chance,
            "PowerChargeOnInfusionConsumption" => self.power_charge_on_infusion_consumption,
            "PowerChargesGeneratedPerSecond" => self.charge_per_second[0],
            "FrenzyChargesGeneratedPerSecond" => self.charge_per_second[1],
            "EnduranceChargesGeneratedPerSecond" => self.charge_per_second[2],
            "AllyEnduranceChargeOnHitChance" => self.ally_charge_on_hit_chance[0],
            "AllyFrenzyChargeOnHitChance" => self.ally_charge_on_hit_chance[1],
            "AllyPowerChargeOnHitChance" => self.ally_charge_on_hit_chance[2],
            "MaximumDarkness" => self.maximum_darkness,
            "DarknessRegen" => self.darkness_regen,
            "FragileRegrowthPerSecond" => self.fragile_regrowth_per_second,
            "Killstreak" => f64::from(self.killstreak),
            "ReapersTouch" => f64::from(self.reapers_touch),
            _ => return None,
        })
    }

    /// The client KillstreakThresholds table supplies milestones in ascending
    /// order. Every reached row is available to the eventual reward consumer,
    /// including rows that grant a buff without entries in Stats/StatValues.
    pub fn reached_killstreak_rewards<'a, T>(
        &self,
        milestones: &'a [(u32, T)],
    ) -> impl Iterator<Item = &'a T> + use<'a, T> {
        let stacks = self.killstreak;
        milestones
            .iter()
            .take_while(move |(minimum, _)| *minimum <= stacks)
            .map(|(_, reward)| reward)
    }
}

pub const STATS: &[(&str, &[&str])] = &[
    ("RageOnIgniteHit", &["RageOnIgniteHit"]),
    ("RageOnLifeFlaskUse", &["RageOnLifeFlaskUse"]),
    ("RageOnSpellHit", &["RageOnSpellHit"]),
    (
        "EventRagePerSecond",
        &[
            "RageOnIgniteHit",
            "RageOnLifeFlaskUse",
            "Multiplier:RageIgnitingHitsPerSecond",
            "Multiplier:LifeFlaskUsesPerSecond",
        ],
    ),
    (
        "InherentRageLossRate",
        &["InherentRageLoss", "InherentRageLossIsPrevented"],
    ),
    (
        "InherentRageLossDelay",
        &["InherentRageLossDelay", "InherentRageLossIsPrevented"],
    ),
    ("MaxRageOnHitChance", &["MaxRageOnHitChance"]),
    (
        "AllyRageRegen",
        &["AllyRageRegen", "Condition:GainedRageRecently"],
    ),
    ("PowerChargeOnHitChance", &["PowerChargeOnHitChance"]),
    ("PowerChargeOnCritChance", &["PowerChargeOnCritChance"]),
    (
        "PowerChargeOnInfusionConsumption",
        &["PowerChargeOnInfusionConsumption"],
    ),
    (
        "PowerChargesGeneratedPerSecond",
        &[
            "ExtraChargeChance",
            "ExtraPowerChargeChance",
            "PowerChargeOnHitChance",
            "PowerChargeOnCritChance",
            "PowerChargeOnInfusionConsumption",
            "PowerChargesPerSecondWithoutRecentLoss",
            "Condition:NoPowerChargeLossRecently",
            "LosePowerChargesAtMaximum",
            "Multiplier:PowerChargeMaximumElapsedSeconds",
            "Multiplier:PowerChargeHitsPerSecond",
            "Multiplier:InfusionsConsumedPerSecond",
            "Multiplier:PowerChargeGainsPerSecond",
            "GainEnduranceChargesInsteadOfPower",
            "GainPowerChargesInsteadOfFrenzy",
            "GainFrenzyChargesInsteadOfEndurance",
            "ChargesGainedByAllies",
        ],
    ),
    (
        "FrenzyChargesGeneratedPerSecond",
        &[
            "ExtraChargeChance",
            "ExtraFrenzyChargeChance",
            "Multiplier:FrenzyChargeGainsPerSecond",
            "GainEnduranceChargesInsteadOfPower",
            "GainPowerChargesInsteadOfFrenzy",
            "GainFrenzyChargesInsteadOfEndurance",
            "ChargesGainedByAllies",
        ],
    ),
    (
        "EnduranceChargesGeneratedPerSecond",
        &[
            "ExtraChargeChance",
            "ExtraEnduranceChargeChance",
            "Multiplier:EnduranceChargeGainsPerSecond",
            "GainEnduranceChargesInsteadOfPower",
            "GainPowerChargesInsteadOfFrenzy",
            "GainFrenzyChargesInsteadOfEndurance",
            "ChargesGainedByAllies",
        ],
    ),
    (
        "AllyEnduranceChargeOnHitChance",
        &["AllyEnduranceChargeOnHitChance"],
    ),
    (
        "AllyFrenzyChargeOnHitChance",
        &["AllyFrenzyChargeOnHitChance"],
    ),
    (
        "AllyPowerChargeOnHitChance",
        &["AllyPowerChargeOnHitChance"],
    ),
    ("MaximumDarkness", &["Darkness", "PlayerHasDarkness"]),
    ("DarknessRegen", &["DarknessRegen"]),
    ("FragileRegrowthPerSecond", &["FragileRegrowthPerSecond"]),
    (
        "Killstreak",
        &["KillstreakPerSlainPower", "Multiplier:KillstreakStacks"],
    ),
    (
        "ReapersTouch",
        &["ReapersTouchPerSlainPower", "Multiplier:ReapersTouchStacks"],
    ),
];

pub(super) fn calculate(env: &mut Env) {
    let cfg = &env.cfg;
    let db = &env.player.mod_db;
    let base = |name| db.sum_by_name(ModType::Base, cfg, &[name]).max(0.0);
    let input = |name| {
        cfg.multiplier_if_set(name)
            .filter(|value| value.is_finite() && *value >= 0.0)
            .unwrap_or_default()
    };
    let chance = |name| base(name).min(100.0);
    let rage_on_ignite_hit = base("RageOnIgniteHit");
    let rage_on_life_flask_use = base("RageOnLifeFlaskUse");
    let rage_on_spell_hit = base("RageOnSpellHit");
    let max_rage_on_hit_chance = chance("MaxRageOnHitChance");
    let power_charge_on_hit_chance = chance("PowerChargeOnHitChance");
    let power_charge_on_crit_chance = chance("PowerChargeOnCritChance");
    let power_charge_on_infusion_consumption = base("PowerChargeOnInfusionConsumption");
    let fragile_regrowth_per_second = base("FragileRegrowthPerSecond");

    // Inherent Rage loss (rage_decay_speed_+%, rage_loss_delay_ms_+, no_inherent_rage_loss).
    // Base values come from `GameConstants.BaseRageLossPerMinute` (300 / 60 = 5/s)
    // and `GameConstants.BaseRageLossDelayMs` (4000 / 1000 = 4s).
    let game_constants = cfg.constants.game();
    let rage_loss_inc = db.sum_by_name(ModType::Inc, cfg, &["InherentRageLoss"]);
    let rage_loss_more = db.more_by_name(cfg, &["InherentRageLoss"]);
    let rage_loss_delay_added = db.sum_by_name(ModType::Base, cfg, &["InherentRageLossDelay"]);
    let rage_loss_prevented = db.flag(cfg, "InherentRageLossIsPrevented");
    let has_rage_context = db.flag(cfg, "Condition:CanGainRage")
        || cfg.condition("CanGainRage")
        || db.sum_by_name(ModType::Base, cfg, &["RageRegen"]) > 0.0
        || db.sum_by_name(ModType::Base, cfg, &["RageOnLifeFlaskExpiry"]) > 0.0
        || rage_on_ignite_hit > 0.0
        || rage_on_life_flask_use > 0.0
        || rage_on_spell_hit > 0.0
        || max_rage_on_hit_chance > 0.0
        || rage_loss_inc != 0.0
        || rage_loss_more != 1.0
        || rage_loss_delay_added != 0.0;
    let (inherent_rage_loss_rate, inherent_rage_loss_delay) =
        if !rage_loss_prevented && has_rage_context {
            (
                (game_constants.base_rage_loss_per_second
                    * (1.0 + rage_loss_inc / 100.0).max(0.0)
                    * rage_loss_more)
                    .max(0.0),
                (game_constants.base_rage_loss_delay_seconds + rage_loss_delay_added).max(0.0),
            )
        } else {
            (0.0, 0.0)
        };

    // Maximum Darkness (`maximum_darkness` / `maximum_darkness_+%`).
    // Base Maximum Darkness comes from `GameConstants.BaseMaximumDarkness` (30);
    // legacy Acolyte of Chayula sets `PlayerHasDarkness` alongside its explicit
    // `Darkness` BASE (100).
    let has_chayula_darkness = db.flag(cfg, "PlayerHasDarkness");
    let darkness_added = db.sum_by_name(ModType::Base, cfg, &["Darkness"]);
    let darkness_inc = db.sum_by_name(ModType::Inc, cfg, &["Darkness"]);
    let darkness_more = db.more_by_name(cfg, &["Darkness"]);
    let darkness_regen = base("DarknessRegen");
    let maximum_darkness = if has_chayula_darkness
        || darkness_added != 0.0
        || darkness_inc != 0.0
        || darkness_more != 1.0
        || darkness_regen > 0.0
    {
        let base_pool = if has_chayula_darkness {
            0.0
        } else {
            game_constants.base_maximum_darkness
        };
        ((base_pool + darkness_added) * (1.0 + darkness_inc / 100.0).max(0.0) * darkness_more)
            .max(0.0)
            .floor()
    } else {
        0.0
    };

    // gain_power_charge_per_second_if_have_not_lost_power_charge_recently.
    // The modifier carries Condition:NoPowerChargeLossRecently; an explicitly
    // timed maximum-charge wipe within the past four seconds overrides it.
    let periodic_power = base("PowerChargesPerSecondWithoutRecentLoss");
    let lost_at_max_recently = cfg
        .multiplier_if_set(POWER_MAXIMUM_ELAPSED)
        .is_some_and(|elapsed| (0.0..4.0).contains(&elapsed))
        && db.flag(cfg, "LosePowerChargesAtMaximum");
    let periodic_power = if lost_at_max_recently {
        0.0
    } else {
        periodic_power
    };
    let crit_fraction = env.player.output.crit_chance.clamp(0.0, 1.0);
    let raw_gains = [
        input("PowerChargeGainsPerSecond")
            + input("PowerChargeHitsPerSecond")
                * (power_charge_on_hit_chance + crit_fraction * power_charge_on_crit_chance)
                / 100.0
            + input("InfusionsConsumedPerSecond") * power_charge_on_infusion_consumption
            + periodic_power,
        input("FrenzyChargeGainsPerSecond"),
        input("EnduranceChargeGainsPerSecond"),
    ];
    // Resonance redirects each incoming charge once. Conduit grants the
    // resulting charges to allies. These amounts are gross gains before
    // capacity, loss or spending and never alter the configured held counts.
    let destinations = super::survivability::charge_gain_destinations(db, cfg);
    let mut gains = [0.0; 3];
    for (incoming, destination) in raw_gains.into_iter().zip(destinations) {
        gains[destination] += incoming;
    }
    let extra_chance = base("ExtraChargeChance");
    for (gain, stat) in gains.iter_mut().zip([
        "ExtraPowerChargeChance",
        "ExtraFrenzyChargeChance",
        "ExtraEnduranceChargeChance",
    ]) {
        *gain *= 1.0 + (extra_chance + base(stat)).min(100.0) / 100.0;
    }
    if db.flag(cfg, "ChargesGainedByAllies") {
        gains = [0.0; 3];
    }

    // Stats gain_X_killstreak_per_monster_power_on_kill and
    // gain_X_reapers_touch_per_monster_power_of_slain_rare_or_unique_enemies.
    // These are retained counts, after whatever resets or spending occurred.
    let stacks = |source, config| {
        if base(source) > 0.0 {
            input(config).floor() as u32
        } else {
            0
        }
    };
    env.player.output.resource_generation = ResourceGeneration {
        rage_on_ignite_hit,
        rage_on_life_flask_use,
        rage_on_spell_hit,
        rage_per_second: rage_on_ignite_hit * input("RageIgnitingHitsPerSecond")
            + rage_on_life_flask_use * input("LifeFlaskUsesPerSecond"),
        inherent_rage_loss_rate,
        inherent_rage_loss_delay,
        max_rage_on_hit_chance,
        ally_rage_regen: base("AllyRageRegen"),
        power_charge_on_hit_chance,
        power_charge_on_crit_chance,
        power_charge_on_infusion_consumption,
        charge_per_second: gains,
        ally_charge_on_hit_chance: [
            chance("AllyEnduranceChargeOnHitChance"),
            chance("AllyFrenzyChargeOnHitChance"),
            chance("AllyPowerChargeOnHitChance"),
        ],
        maximum_darkness,
        darkness_regen,
        fragile_regrowth_per_second,
        killstreak: stacks("KillstreakPerSlainPower", "KillstreakStacks"),
        reapers_touch: stacks("ReapersTouchPerSlainPower", "ReapersTouchStacks"),
    };
}

pub(super) fn apply_ally_rage_regen(env: &Env, recipient: &mut ModDb) {
    let grants = env
        .player
        .mod_db
        .evaluate_by_name(&env.cfg, "AllyRageRegen")
        .into_iter()
        .filter(|row| row.active && row.modifier.mod_type == ModType::Base)
        .filter_map(|row| {
            let mut grant = row.modifier.clone();
            grant.name = "RageRegen".into();
            grant.value = crate::ModValue::Number(row.value?);
            grant.tags.clear();
            Some(grant)
        });
    recipient.add_list(grants);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calc::{Actor, ActorBaseStats};

    #[test]
    fn apply_power_charge_shock_handles_duration_bounds_infinite_expiration_and_idempotency() {
        let run = |elapsed: f64, extra: Vec<Modifier>| {
            let mut env = Env::new(Actor::new(80, ActorBaseStats::default()));
            env.cfg = CalcConfig::spell().with_mode_combat(true);
            env.cfg
                .multipliers
                .insert(POWER_MAXIMUM_ELAPSED.into(), elapsed);
            env.player.mod_db.add_mod(Modifier::number(
                "ShockAtMaximumPowerChargesDuration",
                ModType::Base,
                4.0,
            ));
            env.player.mod_db.add_list(extra);
            apply_power_charge_shock(&mut env);
            env
        };

        // Within 4s: applies default 20% Shock and sets PassCondition::Shocked.
        let mut active = run(0.0, vec![]);
        assert!(active.cfg.condition("Shocked"));
        assert_eq!(
            active
                .player
                .mod_db
                .sum_by_name(ModType::Inc, &active.cfg, &["DamageTaken"]),
            20.0
        );
        // Repeated call is idempotent.
        apply_power_charge_shock(&mut active);
        assert_eq!(
            active
                .player
                .mod_db
                .sum_by_name(ModType::Inc, &active.cfg, &["DamageTaken"]),
            20.0
        );

        // At/past duration boundary (elapsed == 4.0) or negative/non-finite elapsed: inactive.
        for elapsed in [4.0, -0.1, f64::NAN, f64::INFINITY] {
            let env = run(elapsed, vec![]);
            assert!(!env.cfg.condition("Shocked"), "elapsed={elapsed:?}");
        }

        // SelfShockDuration INC <= -100% yields 0 duration -> never shocks even at elapsed = 0.
        let zero_dur = run(
            0.0,
            vec![Modifier::number("SelfShockDuration", ModType::Inc, -120.0)],
        );
        assert!(!zero_dur.cfg.condition("Shocked"));

        // SelfDebuffExpirationRate <= -100% yields infinite duration -> still shocked at large finite elapsed.
        for rate in [-100.0, -150.0] {
            let infinite = run(
                1000.0,
                vec![Modifier::number(
                    "SelfDebuffExpirationRate",
                    ModType::Base,
                    rate,
                )],
            );
            assert!(
                infinite.cfg.condition("Shocked"),
                "rate={rate}: infinite duration must keep self-shock active"
            );
            assert_eq!(
                infinite
                    .player
                    .mod_db
                    .sum_by_name(ModType::Inc, &infinite.cfg, &["DamageTaken"]),
                20.0
            );
            // Non-finite or negative elapsed still excluded even with infinite duration.
            for bad in [-1.0, f64::NAN, f64::INFINITY] {
                let env = run(
                    bad,
                    vec![Modifier::number(
                        "SelfDebuffExpirationRate",
                        ModType::Base,
                        rate,
                    )],
                );
                assert!(
                    !env.cfg.condition("Shocked"),
                    "rate={rate}, elapsed={bad:?}"
                );
            }
        }

        // Shock immunity suppresses self-shock.
        for immune in ["ShockImmune", "ElementalAilmentImmune"] {
            let env = run(0.0, vec![Modifier::flag(immune)]);
            assert!(!env.cfg.condition("Shocked"), "{immune}");
        }
    }

    #[test]
    fn calculate_resource_generation_covers_rage_darkness_charges_and_allies() {
        let mut env = Env::new(Actor::new(80, ActorBaseStats::default()));
        env.cfg = CalcConfig::attack().with_mode_combat(true);
        env.player.output.crit_chance = 0.5;
        env.cfg
            .multipliers
            .insert("PowerChargeHitsPerSecond".into(), 4.0);
        env.cfg
            .multipliers
            .insert("PowerChargeMaximumElapsedSeconds".into(), 2.0);
        env.cfg.multipliers.insert("KillstreakStacks".into(), 7.9);
        env.player.mod_db.add_list([
            Modifier::flag("Condition:CanGainRage"),
            Modifier::number("InherentRageLoss", ModType::Inc, 20.0),
            Modifier::number("InherentRageLossDelay", ModType::Base, 1.5),
            Modifier::number("Darkness", ModType::Base, 20.0),
            Modifier::number("Darkness", ModType::Inc, 50.0),
            Modifier::number("PowerChargeOnHitChance", ModType::Base, 25.0),
            Modifier::number("PowerChargeOnCritChance", ModType::Base, 50.0),
            Modifier::number("PowerChargesPerSecondWithoutRecentLoss", ModType::Base, 1.0),
            Modifier::flag("LosePowerChargesAtMaximum"),
            Modifier::flag("GainEnduranceChargesInsteadOfPower"),
            Modifier::number("ExtraEnduranceChargeChance", ModType::Base, 50.0),
            Modifier::number("KillstreakPerSlainPower", ModType::Base, 1.0),
        ]);

        calculate(&mut env);
        let rg = &env.player.output.resource_generation;
        // Base rage loss 5/s * 1.2 = 6/s, base delay 4s + 1.5s = 5.5s.
        assert!((rg.inherent_rage_loss_rate - 6.0).abs() < 1e-9);
        assert!((rg.inherent_rage_loss_delay - 5.5).abs() < 1e-9);
        // Base maximum darkness 30 + 20 = 50, * 1.5 = 75.
        assert_eq!(rg.maximum_darkness, 75.0);
        // Periodic power suppressed because elapsed=2 < 4 with LosePowerChargesAtMaximum.
        // Hits: 4 * (25 + 0.5 * 50) / 100 = 2.0/s -> redirected to Endurance, * 1.5 extra = 3.0/s.
        assert_eq!(rg.charge_per_second[0], 0.0);
        assert!((rg.charge_per_second[2] - 3.0).abs() < 1e-9);
        assert_eq!(rg.killstreak, 7);

        // ChargesGainedByAllies zeroes player charge generation; InherentRageLossIsPrevented zeroes loss.
        env.player.mod_db.add_list([
            Modifier::flag("ChargesGainedByAllies"),
            Modifier::flag("InherentRageLossIsPrevented"),
        ]);
        calculate(&mut env);
        let rg = &env.player.output.resource_generation;
        assert_eq!(rg.charge_per_second, [0.0; 3]);
        assert_eq!(rg.inherent_rage_loss_rate, 0.0);
        assert_eq!(rg.inherent_rage_loss_delay, 0.0);
    }
}
