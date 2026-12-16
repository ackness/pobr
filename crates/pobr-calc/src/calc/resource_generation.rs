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
    if !(0.0..duration).contains(&elapsed)
        || db.flag(cfg, "ShockImmune")
        || db.flag(cfg, "ElementalAilmentImmune")
    {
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
    pub rage_per_second: f64,
    pub max_rage_on_hit_chance: f64,
    pub ally_rage_regen: f64,
    pub power_charge_on_hit_chance: f64,
    pub charge_per_second: [f64; 3],
    pub darkness_regen: f64,
    pub killstreak: u32,
    pub reapers_touch: u32,
}

impl ResourceGeneration {
    pub fn value(&self, id: &str) -> Option<f64> {
        Some(match id {
            "RageOnIgniteHit" => self.rage_on_ignite_hit,
            "RageOnLifeFlaskUse" => self.rage_on_life_flask_use,
            "EventRagePerSecond" => self.rage_per_second,
            "MaxRageOnHitChance" => self.max_rage_on_hit_chance,
            "AllyRageRegen" => self.ally_rage_regen,
            "PowerChargeOnHitChance" => self.power_charge_on_hit_chance,
            "PowerChargesGeneratedPerSecond" => self.charge_per_second[0],
            "FrenzyChargesGeneratedPerSecond" => self.charge_per_second[1],
            "EnduranceChargesGeneratedPerSecond" => self.charge_per_second[2],
            "DarknessRegen" => self.darkness_regen,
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
    (
        "EventRagePerSecond",
        &[
            "RageOnIgniteHit",
            "RageOnLifeFlaskUse",
            "Multiplier:RageIgnitingHitsPerSecond",
            "Multiplier:LifeFlaskUsesPerSecond",
        ],
    ),
    ("MaxRageOnHitChance", &["MaxRageOnHitChance"]),
    (
        "AllyRageRegen",
        &["AllyRageRegen", "Condition:GainedRageRecently"],
    ),
    ("PowerChargeOnHitChance", &["PowerChargeOnHitChance"]),
    (
        "PowerChargesGeneratedPerSecond",
        &[
            "ExtraChargeChance",
            "ExtraPowerChargeChance",
            "PowerChargeOnHitChance",
            "PowerChargesPerSecondWithoutRecentLoss",
            "Condition:NoPowerChargeLossRecently",
            "LosePowerChargesAtMaximum",
            "Multiplier:PowerChargeMaximumElapsedSeconds",
            "Multiplier:PowerChargeHitsPerSecond",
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
    ("DarknessRegen", &["DarknessRegen"]),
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
    let power_charge_on_hit_chance = chance("PowerChargeOnHitChance");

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
    let raw_gains = [
        input("PowerChargeGainsPerSecond")
            + input("PowerChargeHitsPerSecond") * power_charge_on_hit_chance / 100.0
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
        rage_per_second: rage_on_ignite_hit * input("RageIgnitingHitsPerSecond")
            + rage_on_life_flask_use * input("LifeFlaskUsesPerSecond"),
        max_rage_on_hit_chance: chance("MaxRageOnHitChance"),
        ally_rage_regen: base("AllyRageRegen"),
        power_charge_on_hit_chance,
        charge_per_second: gains,
        darkness_regen: base("DarknessRegen"),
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
