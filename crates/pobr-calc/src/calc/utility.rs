//! Equipped flask/charm figures. Local properties never enter the global buff pool.
use std::collections::BTreeMap;

use pobr_data::{catalog::UtilityBaseStats, prelude::*};

use super::{DerivedDetail, Env};
use crate::{CalcConfig, ModDb, Modifier};

#[derive(Debug, Clone)]
pub struct UtilityItemSpec {
    pub slot: String,
    pub base: UtilityBaseStats,
    pub quality: f64,
    pub is_charm: bool,
    pub rarity: ItemRarity,
}

impl UtilityItemSpec {
    /// Reverie's constant effect applies only to equipped non-Unique Life flasks.
    pub(crate) fn has_constant_life_effect(&self, db: &ModDb, cfg: &CalcConfig) -> bool {
        !self.is_charm
            && self.base.life > 0.0
            && self.rarity != ItemRarity::Unique
            && db.flag(cfg, "NonUniqueLifeFlasksConstant")
    }

    fn capacity(&self, db: &ModDb, cfg: &CalcConfig) -> (f64, f64, f64) {
        let names = [local_name(&self.slot, "FlaskCharges")];
        let base = self.base.charges_max + sum(db, cfg, ModType::Base, &names);
        let modifier = factor(db, cfg, &names);
        (base, modifier, (base * modifier).floor().max(0.0))
    }

    fn charge_cost(&self, db: &ModDb, cfg: &CalcConfig, names: &[String]) -> (f64, f64, f64) {
        let local = (self.base.charges_used
            * factor(db, cfg, &[local_name(&self.slot, "FlaskChargesUsed")]))
        .floor();
        let modifier = factor(db, cfg, names);
        (local, modifier, (local * modifier).floor().max(0.0))
    }

    fn can_use(&self, db: &ModDb, cfg: &CalcConfig) -> bool {
        // Oasis overrides the slot limit even on a belt that grants Charm slots.
        !(self.is_charm && db.override_(cfg, "CharmLimit") == Some(0.0))
            && !db.flag(cfg, &local_name(&self.slot, "UtilityCannotBeUsed"))
            && (self.is_charm || self.base.life <= 0.0 || !db.flag(cfg, "CannotUseLifeFlasks"))
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct UtilityTerms {
    pub formula: String,
    pub inputs: Vec<(String, f64)>,
}

pub const GLOBAL_STATS: &[(&str, &[&str])] = &[
    ("FlaskEffect", &["FlaskEffect"]),
    ("FlaskChargeGen", &["FlaskChargesGenerated"]),
    (
        "LifeFlaskChargeGen",
        &["FlaskChargesGenerated", "LifeFlaskChargesGenerated"],
    ),
    (
        "ManaFlaskChargeGen",
        &["FlaskChargesGenerated", "ManaFlaskChargesGenerated"],
    ),
    (
        "UtilityFlaskChargeGen",
        &["FlaskChargesGenerated", "UtilityFlaskChargesGenerated"],
    ),
];
pub const ITEM_STATS: &[&str] = &[
    "Duration",
    "ChargesMax",
    "ChargesUsed",
    "Uses",
    "ChargeGen",
    "ChargesGained",
    "Recovery",
    "InstantRecovery",
    "RecoveryPerSecond",
];

pub const FLASK_STATS: &[&str] = &[
    "GuardAfterEffect",
    "GuardDuration",
    "GuardOnUse",
    "GuardOnUseDuration",
    "CompanionLifeRecoveryOnUse",
    "CompanionLifeRecoveryOnLowLife",
    "CompanionLifeFlaskChargesOnLowLife",
    "LifeRecoveryCanOverflow",
    "EffectNotRemovedAtFullLife",
    "BowAttackLifeFlaskChargesConsumed",
    "BowAttackAddedPhysicalDamage",
    "EnergyShieldRecovery",
    "EnergyShieldInstantRecovery",
    "EnergyShieldRecoveryPerSecond",
    // Additional recovery of the other resource (Azmeri Brew).
    "LifeRecovery",
    "LifeInstantRecovery",
    "LifeRecoveryPerSecond",
    "ManaRecovery",
    "ManaInstantRecovery",
    "ManaRecoveryPerSecond",
    // The other resource a use takes away (game stats
    // local_flask_removes_%_of_life_recovery_from_mana_on_use and
    // local_flask_removes_%_of_mana_recovery_from_life_on_use).
    "ManaRemovedOnUse",
    "LifeRemovedOnUse",
];

pub const CHARM_STATS: &[&str] = &[
    "RageOnUse",
    "FrenzyChargesOnUse",
    "LifeRecoveryOnUse",
    "ManaRecoveryOnUse",
    "ConsecratedGroundDuration",
    "ConsecratedGroundRadiusMetres",
    "IgnitedGroundDuration",
    "IgnitedGroundRadiusMetres",
    "IgnitedGroundSourceDamage",
    "IgnitedGroundIgniteDPS",
    "IgnitedGroundIgniteDuration",
];

/// Slots the build format can preserve, independent of the loaded game's cap.
pub const CHARM_SLOTS: [&str; 6] = [
    "Charm 1", "Charm 2", "Charm 3", "Charm 4", "Charm 5", "Charm 6",
];

/// The loaded pack may support fewer slot addresses than the editor can retain.
pub fn charm_slot_in_pack(slot: &str, cap: f64) -> bool {
    CHARM_SLOTS.iter().take(cap as usize).any(|s| *s == slot)
}

pub fn item_stat(id: &str) -> Option<(&str, &str)> {
    let split = id.find(|c: char| c.is_ascii_digit())? + 1;
    let (slot, field) = id.split_at(split);
    let valid_slot = matches!(
        slot,
        "Flask1" | "Flask2" | "Charm1" | "Charm2" | "Charm3" | "Charm4" | "Charm5" | "Charm6"
    );
    (valid_slot
        && (ITEM_STATS.contains(&field)
            || (slot.starts_with("Charm") && CHARM_STATS.contains(&field))
            || (slot.starts_with("Flask") && FLASK_STATS.contains(&field))))
    .then_some((slot, field))
}

pub fn local_name(slot: &str, name: &str) -> String {
    format!("LocalUtility:{}:{name}", slot.replace(' ', ""))
}

/// Bare property text corresponds to local_* game stats:
/// local_flask_amount_to_recover_+%, local_flask_recovery_speed_+%,
/// local_flask_duration_+%, local_max_charges_+% and local_charges_used_+%. Explicit Flask/Charm
/// text retains its global meaning, including when it appears on a utility item.
pub fn is_local_property(name: &str, text: &str) -> bool {
    if matches!(
        name,
        "UtilityLifeOnUse"
            | "UtilityFrenzyChargesOnUse"
            | "UtilityMaximumRageOnUse"
            | "UtilityManaOnUse"
            | "UtilityLifeFromManaFlaskPercent"
            | "UtilityManaFromLifeFlaskPercent"
            | "UtilityCannotBeUsed"
            | "UtilityWardAsGuardDuration"
            | "UtilityConsecratedGroundDuration"
            | "UtilityConsecratedGroundRadiusMetres"
            | "UtilityIgnitedGroundDuration"
            | "UtilityIgnitedGroundLifePercent"
            | "UtilityLifeRecoveryRemovedFromMana"
            | "UtilityManaRecoveryRemovedFromLife"
    ) {
        return true;
    }
    let text = text.to_ascii_lowercase();
    !text.contains("flask")
        && !text.contains("charm")
        && matches!(
            name,
            "FlaskRecovery"
                | "FlaskRecoveryRate"
                | "FlaskInstantRecovery"
                | "FlaskCharges"
                | "FlaskChargesUsed"
                | "FlaskChargesGenerated"
                | "FlaskChargesGained"
                | "FlaskChargeRecovery"
                | "FlaskChargeOnKillChance"
                | "LocalUtilityDuration"
        )
}

pub fn query_config(cfg: &CalcConfig) -> CalcConfig {
    let mut cfg = cfg.clone();
    cfg.flags = ModFlags::NONE;
    cfg.keyword_flags = KeywordFlags::NONE;
    cfg.skill_types = SkillTypes::NONE;
    cfg.skill_name = None;
    cfg
}

/// Guard is limited by twice the maximum pool, not its recoverable portion.
pub(super) fn guard_cap(db: &ModDb, cfg: &CalcConfig, max_life: f64) -> (&'static str, f64) {
    if db.flag(cfg, "GuardMaximumBasedOnEnergyShield") {
        (
            "GuardEnergyShieldCap",
            2.0 * cfg.stat("MaximumEnergyShield").max(0.0),
        )
    } else {
        ("GuardLifeCap", 2.0 * max_life.max(0.0))
    }
}

/// A snapshot of Guard still present from an earlier Olroth use. Reusing the
/// flask does not remove that buff. The input is remaining Guard, not maximum
/// Ward: neither elapsed time nor intervening damage can be inferred here.
pub fn olroth_guard(db: &ModDb, cfg: &CalcConfig, slot: &str, max_life: f64) -> f64 {
    let duration = db.sum_by_name(
        ModType::Base,
        cfg,
        &[local_name(slot, "UtilityWardAsGuardDuration")],
    );
    if !cfg.mode_combat || duration <= 0.0 {
        return 0.0;
    }
    cfg.multiplier_if_set("OlrothGuard")
        .unwrap_or(0.0)
        .clamp(0.0, guard_cap(db, cfg, max_life).1)
}

/// Runs after Life is resolved; the same snapshot feeds the hit-pool setup.
pub fn calculate_guard_views(env: &mut Env) {
    let cfg = query_config(&env.cfg);
    let (cap_name, cap) = guard_cap(&env.player.mod_db, &cfg, env.player.output.life);
    let mut fresh: f64 = 0.0;
    for item in env.utility_items.iter().filter(|item| !item.is_charm) {
        let slot = item.slot.replace(' ', "");
        if cfg.mode_combat && cfg.condition(&format!("Fresh{slot}Guard")) {
            let grant = env
                .player
                .output
                .utility_stats
                .get(&format!("{slot}GuardOnUse"));
            fresh = fresh.max(grant.copied().unwrap_or_default());
        }
        let duration_name = local_name(&slot, "UtilityWardAsGuardDuration");
        let duration =
            env.player
                .mod_db
                .sum_by_name(ModType::Base, &cfg, &[duration_name.as_str()]);
        let amount = olroth_guard(&env.player.mod_db, &cfg, &slot, env.player.output.life);
        for (field, value, formula, inputs) in [
            (
                "GuardDuration",
                duration,
                "UtilityGuardBaseDuration".to_owned(),
                vec![("UtilityGuardBaseDuration".into(), duration)],
            ),
            (
                "GuardAfterEffect",
                amount,
                format!("UtilityGuardEnabled * min(max(OlrothGuard, 0), {cap_name})"),
                vec![
                    (
                        "UtilityGuardEnabled".into(),
                        if cfg.mode_combat && duration > 0.0 {
                            1.0
                        } else {
                            0.0
                        },
                    ),
                    (
                        "OlrothGuard".into(),
                        cfg.multiplier_if_set("OlrothGuard").unwrap_or(0.0),
                    ),
                    (cap_name.into(), cap),
                ],
            ),
        ] {
            let id = format!("{slot}{field}");
            env.player.output.utility_stats.insert(id.clone(), value);
            env.utility_details
                .insert(id, UtilityTerms { formula, inputs });
        }
    }
    env.cfg.stats.insert("FreshFlaskGuard".into(), fresh);
}

fn sum(db: &ModDb, cfg: &CalcConfig, kind: ModType, names: &[String]) -> f64 {
    db.sum_by_name(kind, cfg, names)
}
fn more(db: &ModDb, cfg: &CalcConfig, names: &[String]) -> f64 {
    db.more_by_name(cfg, names)
}
fn factor(db: &ModDb, cfg: &CalcConfig, names: &[String]) -> f64 {
    (1.0 + sum(db, cfg, ModType::Inc, names) / 100.0).max(0.0) * more(db, cfg, names)
}

fn can_recover(db: &ModDb, cfg: &CalcConfig, resource: &str) -> bool {
    !db.flag(cfg, &format!("CannotGain{resource}"))
        && (resource != "Life" || !db.flag(cfg, "CannotRecoverLifeOutsideLeech"))
}

/// Computes `LifeFlaskChargeConsumed` and `ManaFlaskChargeConsumed` multipliers
/// for supports that consume a percentage of an equipped Life/Mana Flask's
/// maximum charges on skill use (e.g. Concoct I/II, Ambrosia I/II).
pub(crate) fn snapshot_flask_charges_consumed(env: &mut Env) {
    let db = &env.player.mod_db;
    let cfg = &env.cfg;
    let query_cfg = query_config(cfg);
    let mut updates = Vec::new();
    for (pct_mod, mult_key, is_life) in [
        (
            "Multiplier:LifeFlaskMaxChargesPercent",
            "LifeFlaskChargeConsumed",
            true,
        ),
        (
            "Multiplier:ManaFlaskMaxChargesPercent",
            "ManaFlaskChargeConsumed",
            false,
        ),
    ] {
        if cfg.multipliers.contains_key(mult_key) {
            continue;
        }
        let pct = db.sum_by_name(ModType::Base, cfg, &[pct_mod]);
        if pct <= 0.0 {
            continue;
        }
        let max_charges = env
            .utility_items
            .iter()
            .filter(|item| {
                !item.is_charm
                    && if is_life {
                        item.base.life > 0.0
                    } else {
                        item.base.mana > 0.0
                    }
            })
            .map(|item| item.capacity(db, &query_cfg).2)
            .fold(0.0_f64, f64::max);
        let consumed = (max_charges * pct / 100.0).floor().max(0.0);
        if consumed > 0.0 {
            updates.push((mult_key, consumed));
        }
    }
    for (mult_key, consumed) in updates {
        env.cfg.multipliers.insert(mult_key.into(), consumed);
    }
}

/// The Lethal Draw (`BowAttackLifeFlaskAddedPhysPercent`): when the user opts
/// in (`Condition:LethalDrawActive`) on a Bow Attack and an eligible Life Flask
/// can supply recovery, adds flat Physical attack damage equal to the configured
/// percentage of the strongest usable Life Flask's item recovery amount.
pub(crate) fn apply_lethal_draw_bow_damage(env: &mut Env) {
    let cfg = &env.cfg;
    let db = &env.player.mod_db;
    if !cfg.is_attack()
        || !cfg.flags.intersects(ModFlags::BOW)
        || !(cfg.condition("LethalDrawActive") || db.flag(cfg, "Condition:LethalDrawActive"))
    {
        return;
    }
    let query_cfg = query_config(cfg);
    let lethal_draw_pct = db
        .sum_by_name(
            ModType::Base,
            &query_cfg,
            &["BowAttackLifeFlaskAddedPhysPercent"],
        )
        .max(0.0);
    if lethal_draw_pct <= 0.0 || db.flag(&query_cfg, "FlasksDoNotRecoverLife") {
        return;
    }
    let consume_pct = db
        .sum_by_name(
            ModType::Base,
            &query_cfg,
            &["BowAttackLifeFlaskConsumePercent"],
        )
        .max(0.0);
    let best_item_recovery = env
        .utility_items
        .iter()
        .filter(|item| !item.is_charm && item.base.life > 0.0)
        .filter_map(|item| {
            let slot = item.slot.replace(' ', "");
            let local_recovery = factor(db, &query_cfg, &[local_name(&slot, "FlaskRecovery")]);
            let (_, _, charges_max) = item.capacity(db, &query_cfg);
            let charges_needed = charges_max * consume_pct / 100.0;
            let can_use =
                item.can_use(db, &query_cfg) && charges_max > 0.0 && charges_max >= charges_needed;
            if !can_use {
                return None;
            }
            let quality = 1.0 + item.quality / 100.0;
            Some(item.base.life * quality * local_recovery)
        })
        .fold(0.0_f64, f64::max);
    let added = best_item_recovery * lethal_draw_pct / 100.0;
    if added > 0.0 {
        let flags = ModFlags::ATTACK | ModFlags::BOW;
        env.player.mod_db.add_list([
            Modifier::number("PhysicalDamageMin", ModType::Base, added)
                .with_flags(flags)
                .with_source("The Lethal Draw"),
            Modifier::number("PhysicalDamageMax", ModType::Base, added)
                .with_flags(flags)
                .with_source("The Lethal Draw"),
        ]);
    }
}

/// A usable charm is a possible source for explicitly configured combat
/// Rage. Merely equipping one never grants any current Rage.
pub(super) fn rage_charm_source(env: &Env) -> Option<&str> {
    let db = &env.player.mod_db;
    for item in env.utility_items.iter().filter(|item| item.is_charm) {
        let grant = local_name(&item.slot, "UtilityMaximumRageOnUse");
        if !db.has_name(&grant) {
            continue;
        }
        let cfg = &query_config(&env.cfg);
        if item.can_use(db, cfg)
            && charm_slot_in_pack(&item.slot, super::env_finalize::charm_slots(db, cfg))
            && sum(db, cfg, ModType::Base, &[grant]) > 0.0
            && item.capacity(db, cfg).2 >= item.charge_cost(db, cfg, &["CharmChargesUsed".into()]).2
        {
            return Some(&item.slot);
        }
    }
    None
}

pub fn calculate(env: &mut Env) {
    let db = &env.player.mod_db;
    let cfg = &query_config(&env.cfg);
    let mut values = BTreeMap::new();
    let mut details = BTreeMap::new();
    for (id, names) in GLOBAL_STATS {
        let names: Vec<_> = names.iter().map(|n| (*n).to_string()).collect();
        values.insert(
            (*id).to_string(),
            sum(
                db,
                cfg,
                if *id == "FlaskEffect" {
                    ModType::Inc
                } else {
                    ModType::Base
                },
                &names,
            ),
        );
    }
    // A charm's on-use calculation references the equipped flask's item
    // recovery amount. Resolve flasks first regardless of import order.
    let mut flask_recovery = BTreeMap::<&str, Option<f64>>::new();
    for item in env
        .utility_items
        .iter()
        .filter(|item| !item.is_charm)
        .chain(env.utility_items.iter().filter(|item| item.is_charm))
    {
        let slot = item.slot.replace(' ', "");
        let local = |name| vec![local_name(&slot, name)];
        let global = |name: &str| vec![name.to_string()];
        let category = if item.is_charm { "Charm" } else { "Flask" };
        let resource = if item.base.life > 0.0 { "Life" } else { "Mana" };
        let typed_names = |suffix: &str| {
            let mut names = vec![format!("{category}{suffix}")];
            if !item.is_charm {
                names.push(format!("{resource}Flask{suffix}"));
            }
            names
        };
        let mut write = |field: &str, value: f64, formula: &str, inputs: &[(&str, f64)]| {
            let id = format!("{slot}{field}");
            values.insert(id.clone(), value);
            details.insert(
                id,
                UtilityTerms {
                    formula: formula.into(),
                    inputs: inputs.iter().map(|(id, v)| ((*id).into(), *v)).collect(),
                },
            );
        };
        let quality = 1.0 + item.quality / 100.0;
        let duration_local = factor(db, cfg, &local("LocalUtilityDuration"));
        let duration_global = factor(db, cfg, &global(&format!("{category}Duration")));
        let rate_local = if item.is_charm {
            1.0
        } else {
            factor(db, cfg, &local("FlaskRecoveryRate"))
        };
        let rate_global = if item.is_charm {
            1.0
        } else {
            factor(db, cfg, &global("FlaskRecoveryRate"))
                * factor(db, cfg, &global(&format!("Flask{resource}RecoveryRate")))
        };
        let duration_quality = if item.is_charm { quality } else { 1.0 };
        let duration = if rate_local * rate_global > 0.0 {
            (item.base.duration * duration_local * duration_quality / rate_local * 10.0).round()
                / 10.0
                * duration_global
                / rate_global
        } else {
            0.0
        };
        write(
            "Duration",
            duration,
            if rate_local * rate_global > 0.0 {
                "round(UtilityBaseDuration * UtilityLocalDurationMod * UtilityQualityMod / UtilityLocalRateMod, 1) * UtilityDurationMod / UtilityRateMod"
            } else {
                "0 * UtilityBaseDuration"
            },
            &[
                ("UtilityBaseDuration", item.base.duration),
                ("UtilityLocalDurationMod", duration_local),
                ("UtilityQualityMod", duration_quality),
                ("UtilityDurationMod", duration_global),
                ("UtilityLocalRateMod", rate_local),
                ("UtilityRateMod", rate_global),
            ],
        );
        let (charges_base, charges_mod, charges_max) = item.capacity(db, cfg);
        write(
            "ChargesMax",
            charges_max,
            "floor(UtilityBaseCharges * UtilityChargesMod)",
            &[
                ("UtilityBaseCharges", charges_base),
                ("UtilityChargesMod", charges_mod),
            ],
        );
        let (used_local, used_mod, charges_used) =
            item.charge_cost(db, cfg, &typed_names("ChargesUsed"));
        write(
            "ChargesUsed",
            charges_used,
            "floor(UtilityLocalChargesUsed * UtilityChargesUsedMod)",
            &[
                ("UtilityLocalChargesUsed", used_local),
                ("UtilityChargesUsedMod", used_mod),
            ],
        );
        let can_use = item.can_use(db, cfg);
        let uses = if can_use && charges_used > 0.0 {
            (charges_max / charges_used).floor()
        } else {
            0.0
        };
        write(
            "Uses",
            uses,
            if charges_used > 0.0 {
                "UtilityCanBeUsed * floor(UtilityChargesMax / UtilityChargesUsed)"
            } else {
                "0 * UtilityChargesUsed"
            },
            &[
                ("UtilityChargesMax", charges_max),
                ("UtilityChargesUsed", charges_used),
                ("UtilityCanBeUsed", if can_use { 1.0 } else { 0.0 }),
            ],
        );
        let mut gain_names = typed_names("ChargesGained");
        gain_names.extend(local("FlaskChargesGained"));
        let gain_mod =
            factor(db, cfg, &gain_names) * factor(db, cfg, &local("FlaskChargeRecovery"));
        write(
            "ChargesGained",
            gain_mod,
            "UtilityChargeGainMod * UtilityLocalChargeRecoveryMod",
            &[
                ("UtilityChargeGainMod", factor(db, cfg, &gain_names)),
                (
                    "UtilityLocalChargeRecoveryMod",
                    factor(db, cfg, &local("FlaskChargeRecovery")),
                ),
            ],
        );
        let mut gen_names = typed_names("ChargesGenerated");
        gen_names.extend(local("FlaskChargesGenerated"));
        let generated = sum(db, cfg, ModType::Base, &gen_names).max(0.0);
        // On-kill charges: each kill grants 1 charge to this flask/charm
        // (game stat local_%_chance_to_gain_flask_charge_on_kill), so kills/s
        // x chance/100 charges/s, scaled by the slot's charges-gained factor.
        // The chance is read only when a kill rate is configured, so the
        // ledger reports the line as gated rather than unread without input.
        let kills_opt = cfg.multiplier_if_set("EnemyKillsPerSecond");
        let (kills_rate, on_kill_chance) = match kills_opt {
            Some(kills) => (
                kills.max(0.0),
                sum(db, cfg, ModType::Base, &local("FlaskChargeOnKillChance")).max(0.0),
            ),
            None => (0.0, 0.0),
        };
        let on_kill_base = kills_rate * on_kill_chance / 100.0;
        write(
            "ChargeGen",
            (generated + on_kill_base) * gain_mod,
            "(UtilityBaseChargeGen + EnemyKillsPerSecond * UtilityOnKillChance / 100) * UtilityChargeGainMod",
            &[
                ("UtilityBaseChargeGen", generated),
                ("EnemyKillsPerSecond", kills_rate),
                ("UtilityOnKillChance", on_kill_chance),
                ("UtilityChargeGainMod", gain_mod),
            ],
        );
        if item.is_charm {
            // A single use grants charges to the player. This is separate
            // from the charm's own charges and the configured charges held.
            if sum(db, cfg, ModType::Base, &local("UtilityMaximumRageOnUse")) > 0.0 {
                let eligible = f64::from(
                    can_use
                        && charges_max >= charges_used
                        && charm_slot_in_pack(
                            &item.slot,
                            super::env_finalize::charm_slots(db, cfg),
                        ),
                );
                let (current, maximum) = super::rage::rage_amounts(db, cfg);
                write(
                    "RageOnUse",
                    eligible * (maximum - current),
                    "UtilityCanBeUsed * (UtilityMaximumRage - UtilityCurrentRage)",
                    &[
                        ("UtilityCanBeUsed", eligible),
                        ("UtilityMaximumRage", maximum),
                        ("UtilityCurrentRage", current),
                    ],
                );
            }
            let frenzy = sum(db, cfg, ModType::Base, &local("UtilityFrenzyChargesOnUse"));
            if frenzy > 0.0 {
                let eligible = f64::from(
                    can_use
                        && charges_max >= charges_used
                        && charm_slot_in_pack(
                            &item.slot,
                            super::env_finalize::charm_slots(db, cfg),
                        ),
                );
                write(
                    "FrenzyChargesOnUse",
                    eligible * frenzy,
                    "UtilityCanBeUsed * UtilityFrenzyChargesOnUse",
                    &[
                        ("UtilityCanBeUsed", eligible),
                        ("UtilityFrenzyChargesOnUse", frenzy),
                    ],
                );
            }
            for (resource, from, flat_name, percent_name) in [
                (
                    "Life",
                    "Mana",
                    "UtilityLifeOnUse",
                    "UtilityLifeFromManaFlaskPercent",
                ),
                (
                    "Mana",
                    "Life",
                    "UtilityManaOnUse",
                    "UtilityManaFromLifeFlaskPercent",
                ),
            ] {
                let flat = sum(db, cfg, ModType::Base, &local(flat_name)).max(0.0);
                let field = format!("{resource}RecoveryOnUse");
                if let Some(amount) = flask_recovery.get(from).copied().flatten() {
                    let percent = sum(db, cfg, ModType::Base, &local(percent_name)).max(0.0);
                    if percent > 0.0 {
                        let eligible = f64::from(can_recover(db, cfg, resource));
                        write(
                            &field,
                            flat + amount * percent / 100.0 * eligible,
                            "UtilityCharmFlatRecovery + UtilityItemRecovery * UtilityCharmRecoveryPercent / 100 * UtilityCanRecoverResource",
                            &[
                                ("UtilityCharmFlatRecovery", flat),
                                ("UtilityItemRecovery", amount),
                                ("UtilityCharmRecoveryPercent", percent),
                                ("UtilityCanRecoverResource", eligible),
                            ],
                        );
                        continue;
                    }
                }
                write(&field, flat, flat_name, &[(flat_name, flat)]);
            }
            for (field, name) in [
                (
                    "ConsecratedGroundDuration",
                    "UtilityConsecratedGroundDuration",
                ),
                (
                    "ConsecratedGroundRadiusMetres",
                    "UtilityConsecratedGroundRadiusMetres",
                ),
            ] {
                let recovered = sum(db, cfg, ModType::Base, &local(name)).max(0.0);
                write(field, recovered, name, &[(name, recovered)]);
            }
            continue;
        }
        let base_recovery = item.base.life + item.base.mana;
        let is_life = item.base.life > 0.0;
        let flasks_no_life = is_life && db.flag(cfg, "FlasksDoNotRecoverLife");
        let local_recovery = factor(db, cfg, &local("FlaskRecovery"));
        let recovery_mod_names = global(&format!("Flask{resource}Recovery"));
        let recovery_mod = if !is_life && db.flag(cfg, "ManaRegenAppliesToManaFlaskRecovery") {
            let direct: Vec<&crate::Modifier> = db
                .evaluate_names_by_name(cfg, &recovery_mod_names)
                .into_iter()
                .filter(|row| row.active && row.modifier.mod_type == ModType::Inc)
                .map(|row| row.modifier)
                .collect();
            let mut shared_names = recovery_mod_names.clone();
            shared_names.push("ManaRegen".to_string());
            shared_names.push("ManaRegenRate".to_string());
            let inc = db.sum_where(ModType::Inc, cfg, &shared_names, |modifier| {
                !matches!(modifier.name.as_str(), "ManaRegen" | "ManaRegenRate")
                    || !direct.iter().any(|existing| {
                        super::survivability::same_regen_modifier_source(modifier, existing, None)
                    })
            });
            ((1.0 + inc / 100.0) * db.more_by_name(cfg, &recovery_mod_names)).max(0.0)
        } else {
            factor(db, cfg, &recovery_mod_names)
        };
        let effect_mod = factor(db, cfg, &global("FlaskEffect"));
        let item_recovery = base_recovery * quality * local_recovery;
        let recovery = if flasks_no_life {
            0.0
        } else {
            item_recovery * recovery_mod * effect_mod
        };
        let mut instant_names = vec![
            "FlaskInstantRecovery".to_string(),
            format!("{resource}FlaskInstantRecovery"),
        ];
        instant_names.extend(local("FlaskInstantRecovery"));
        // The restriction follows the Life flask, including its Mana/ES copies.
        // Mana flasks that also restore Life keep their own instant fraction.
        let instant_fraction = if is_life && db.flag(cfg, "LifeFlaskCannotBeInstant") {
            0.0
        } else {
            (sum(db, cfg, ModType::Base, &instant_names) / 100.0).clamp(0.0, 1.0)
        };
        let instant = recovery * instant_fraction;
        let resource_rate = factor(db, cfg, &global(&format!("{resource}RecoveryRate")));
        let gradual = recovery * (1.0 - instant_fraction) * duration_global * resource_rate;
        let total = instant + gradual;
        if base_recovery > 0.0 {
            // A malformed import with two flasks of the same kind has no
            // unique reference for the charm. Leave the modifier gated.
            flask_recovery
                .entry(resource)
                .and_modify(|amount| *amount = None)
                .or_insert(Some(if flasks_no_life { 0.0 } else { item_recovery }));
        }
        if is_life {
            let can_overflow = f64::from(db.flag(cfg, "LifeFlaskRecoveryCanOverflow"));
            write(
                "LifeRecoveryCanOverflow",
                can_overflow,
                "LifeFlaskRecoveryCanOverflow",
                &[("LifeFlaskRecoveryCanOverflow", can_overflow)],
            );
            let not_removed = f64::from(
                db.flag(cfg, "LifeFlaskEffectNotRemoved")
                    || local("LifeFlaskEffectNotRemoved")
                        .iter()
                        .any(|name| db.flag(cfg, name)),
            );
            write(
                "EffectNotRemovedAtFullLife",
                not_removed,
                "LifeFlaskEffectNotRemoved",
                &[("LifeFlaskEffectNotRemoved", not_removed)],
            );
            let lethal_draw_pct = db
                .sum_by_name(ModType::Base, cfg, &["BowAttackLifeFlaskAddedPhysPercent"])
                .max(0.0);
            if lethal_draw_pct > 0.0 {
                let consume_pct = db
                    .sum_by_name(ModType::Base, cfg, &["BowAttackLifeFlaskConsumePercent"])
                    .max(0.0);
                let charges_consumed = charges_max * consume_pct / 100.0;
                let effective_item_recovery = if flasks_no_life { 0.0 } else { item_recovery };
                let added_phys = if can_use && charges_max > 0.0 {
                    effective_item_recovery * lethal_draw_pct / 100.0
                } else {
                    0.0
                };
                write(
                    "BowAttackLifeFlaskChargesConsumed",
                    charges_consumed,
                    "UtilityChargesMax * BowAttackLifeFlaskConsumePercent / 100",
                    &[
                        ("UtilityChargesMax", charges_max),
                        ("BowAttackLifeFlaskConsumePercent", consume_pct),
                    ],
                );
                write(
                    "BowAttackAddedPhysicalDamage",
                    added_phys,
                    "UtilityItemRecovery * BowAttackLifeFlaskAddedPhysPercent / 100",
                    &[
                        ("UtilityItemRecovery", effective_item_recovery),
                        ("BowAttackLifeFlaskAddedPhysPercent", lethal_draw_pct),
                    ],
                );
            }
        }
        if is_life
            && (db.flag(cfg, "Condition:CompanionReachedLowLife")
                || cfg.condition("CompanionReachedLowLife"))
            && env
                .minions
                .iter()
                .any(|actor| actor.is_companion && !actor.is_undamageable)
            && db.flag(cfg, "CompanionUsesLifeFlaskAtLowLife")
        {
            // Emergency Aid (keystone_emergency_aid) makes the Companion
            // the user. Reuse this flask's actual charge cost and Life
            // recovery on use; the player and other Companions don't use it.
            let available = db
                .override_(cfg, "CompanionLifeFlaskCharges")
                .unwrap_or(charges_max)
                .clamp(0.0, charges_max);
            let triggered = can_use && available >= charges_used;
            let recovery_from_use = instant + recovery * (1.0 - instant_fraction) * duration_global;
            let eligible =
                triggered && !flasks_no_life && !db.flag(cfg, "LifeFlaskRecoveryOnlyToPlayer");
            write(
                "CompanionLifeRecoveryOnLowLife",
                f64::from(eligible) * recovery_from_use,
                "UtilityCanRecoverCompanion * UtilitySharedLifeRecovery",
                &[
                    ("UtilityCanRecoverCompanion", f64::from(eligible)),
                    ("UtilitySharedLifeRecovery", recovery_from_use),
                ],
            );
            write(
                "CompanionLifeFlaskChargesOnLowLife",
                f64::from(triggered) * charges_used,
                "UtilityCompanionFlaskTriggered * UtilityChargesUsed",
                &[
                    ("UtilityCompanionFlaskTriggered", f64::from(triggered)),
                    ("UtilityChargesUsed", charges_used),
                ],
            );
        }
        let mana_recovers_life = item.base.mana > 0.0
            && db.flag(cfg, "ManaFlaskAppliesToLife")
            && !db.flag(cfg, "FlasksDoNotRecoverLife");
        if (is_life || mana_recovers_life)
            && env
                .minions
                .iter()
                .any(|actor| actor.is_companion && !actor.is_undamageable)
            && db.flag(cfg, "FlaskLifeRecoveryAppliesToCompanions")
        {
            let eligible = f64::from(
                (!is_life || (!flasks_no_life && !db.flag(cfg, "LifeFlaskRecoveryOnlyToPlayer")))
                    && can_use
                    && charges_max >= charges_used,
            );
            // Nurturing Guardian shares the flask's Life recovery. Show the
            // per-recipient amount before any recipient-specific modifiers.
            let shared = instant + recovery * (1.0 - instant_fraction) * duration_global;
            write(
                "CompanionLifeRecoveryOnUse",
                eligible * shared,
                "UtilityCanRecoverCompanion * UtilitySharedLifeRecovery",
                &[
                    ("UtilityCanRecoverCompanion", eligible),
                    ("UtilitySharedLifeRecovery", shared),
                ],
            );
        }
        let guard_source = if is_life {
            "LifeFlaskGuardOnUsePercent"
        } else {
            "ManaFlaskGuardOnUsePercent"
        };
        let guard_percent = if base_recovery > 0.0 {
            // Same-use recovery percentages add. Only the resulting Guard
            // grants compete with each other when resolving the hit pool.
            db.sum_by_name(ModType::Base, cfg, &[guard_source])
        } else {
            0.0
        };
        if guard_percent > 0.0 {
            // Heavy Drinker uses Life recovery applied to the player. The
            // Mana Flask grant references the item's recovery amount on use.
            let applies = !is_life
                || (!flasks_no_life
                    && !db.flag(cfg, "FlasksDoNotApplyToPlayer")
                    && can_recover(db, cfg, "Life"));
            let eligible = f64::from(can_use && charges_max >= charges_used && applies);
            let (cap_name, cap) = guard_cap(db, cfg, env.player.output.life);
            let (amount, amount_name) = if is_life {
                (total, "UtilityRecovery")
            } else {
                (item_recovery, "UtilityItemRecovery")
            };
            write(
                "GuardOnUse",
                eligible * (amount * guard_percent / 100.0).clamp(0.0, cap),
                &format!(
                    "UtilityCanGrantGuard * min(max({amount_name} * UtilityGuardPercent / 100, 0), {cap_name})"
                ),
                &[
                    ("UtilityCanGrantGuard", eligible),
                    (amount_name, amount),
                    ("UtilityGuardPercent", guard_percent),
                    (cap_name, cap),
                ],
            );
            write(
                "GuardOnUseDuration",
                4.0,
                "UtilityGuardBaseDuration",
                &[("UtilityGuardBaseDuration", 4.0)],
            );
        }
        write(
            "Recovery",
            total,
            "UtilityBaseRecovery * UtilityQualityMod * UtilityLocalRecoveryMod * UtilityRecoveryMod * UtilityEffectMod * (UtilityInstantFraction + (1 - UtilityInstantFraction) * UtilityDurationMod * UtilityResourceRecoveryMod)",
            &[
                ("UtilityBaseRecovery", base_recovery),
                ("UtilityQualityMod", quality),
                ("UtilityLocalRecoveryMod", local_recovery),
                ("UtilityRecoveryMod", recovery_mod),
                ("UtilityEffectMod", effect_mod),
                ("UtilityInstantFraction", instant_fraction),
                ("UtilityDurationMod", duration_global),
                ("UtilityResourceRecoveryMod", resource_rate),
            ],
        );
        // "Removes N% of Life Recovered from Mana when used" takes that share
        // of this use's total recovery from the other pool; the figure is per
        // use and assumes no use frequency or pool-overflow model.
        let removal_name = if resource == "Life" {
            "UtilityLifeRecoveryRemovedFromMana"
        } else {
            "UtilityManaRecoveryRemovedFromLife"
        };
        let removed_percent = sum(db, cfg, ModType::Base, &local(removal_name)).max(0.0);
        let removed = total * removed_percent / 100.0;
        let (removed_field, other_field) = if resource == "Life" {
            ("ManaRemovedOnUse", "LifeRemovedOnUse")
        } else {
            ("LifeRemovedOnUse", "ManaRemovedOnUse")
        };
        write(
            removed_field,
            removed,
            if removed_percent > 0.0 {
                "UtilityRecovery * UtilityRemovedPercent / 100"
            } else {
                "0 * UtilityRecovery"
            },
            &[
                ("UtilityRecovery", total),
                ("UtilityRemovedPercent", removed_percent),
            ],
        );
        write(
            other_field,
            0.0,
            "0 * UtilityRecovery",
            &[("UtilityRecovery", total)],
        );
        write(
            "InstantRecovery",
            instant,
            "UtilityRecoveryBeforeDuration * UtilityInstantFraction",
            &[
                ("UtilityRecoveryBeforeDuration", recovery),
                ("UtilityInstantFraction", instant_fraction),
            ],
        );
        let per_second = if duration > 0.0 {
            gradual / duration
        } else {
            0.0
        };
        write(
            "RecoveryPerSecond",
            per_second,
            if duration > 0.0 {
                "UtilityGradualRecovery / UtilityDuration"
            } else {
                "0 * UtilityDuration"
            },
            &[
                ("UtilityGradualRecovery", gradual),
                ("UtilityDuration", duration),
            ],
        );
        // life_mana_flasks_restore_mana_life copies each flask once, before
        // receiver modifiers. The copied result is never a source for another copy.
        for (receiver, applies) in [
            (
                "Mana",
                item.base.life > 0.0 && db.flag(cfg, "LifeFlaskAppliesToMana"),
            ),
            ("Life", mana_recovers_life),
        ] {
            let applies = applies && can_recover(db, cfg, receiver);
            let receiver_rate = if applies {
                factor(db, cfg, &global(&format!("{receiver}RecoveryRate")))
            } else {
                0.0
            };
            let copied_instant = if applies { instant } else { 0.0 };
            let copied_gradual =
                recovery * (1.0 - instant_fraction) * duration_global * receiver_rate;
            write(
                &format!("{receiver}Recovery"),
                copied_instant + copied_gradual,
                "UtilityCopiedInstant + UtilityRecoveryBeforeDuration * (1 - UtilityInstantFraction) * UtilityDurationMod * UtilityReceiverRecoveryMod",
                &[
                    ("UtilityCopiedInstant", copied_instant),
                    ("UtilityRecoveryBeforeDuration", recovery),
                    ("UtilityInstantFraction", instant_fraction),
                    ("UtilityDurationMod", duration_global),
                    ("UtilityReceiverRecoveryMod", receiver_rate),
                ],
            );
            write(
                &format!("{receiver}InstantRecovery"),
                copied_instant,
                "UtilityCopiedInstant",
                &[("UtilityCopiedInstant", copied_instant)],
            );
            write(
                &format!("{receiver}RecoveryPerSecond"),
                if duration > 0.0 {
                    copied_gradual / duration
                } else {
                    0.0
                },
                if duration > 0.0 {
                    "UtilityCopiedGradual / UtilityDuration"
                } else {
                    "0 * UtilityDuration"
                },
                &[
                    ("UtilityCopiedGradual", copied_gradual),
                    ("UtilityDuration", duration),
                ],
            );
        }
        // life_recovery_from_flasks_also_recovers_energy_shield copies the
        // flask's recovery. The destination has its own recovery-rate modifier;
        // LifeRecoveryRate must not be applied a second time to Energy Shield.
        let applies = item.base.life > 0.0
            && db.flag(cfg, "LifeFlaskAppliesToEnergyShield")
            && !db.flag(cfg, "CannotGainEnergyShield");
        let es_rate = if applies {
            factor(db, cfg, &global("EnergyShieldRecoveryRate"))
        } else {
            0.0
        };
        let es_instant = if applies { instant } else { 0.0 };
        let es_gradual = recovery * (1.0 - instant_fraction) * duration_global * es_rate;
        write(
            "EnergyShieldRecovery",
            es_instant + es_gradual,
            "UtilityEnergyShieldInstant + UtilityEnergyShieldGradual",
            &[
                ("UtilityEnergyShieldInstant", es_instant),
                ("UtilityEnergyShieldGradual", es_gradual),
            ],
        );
        write(
            "EnergyShieldInstantRecovery",
            es_instant,
            "UtilityEnergyShieldInstant",
            &[("UtilityEnergyShieldInstant", es_instant)],
        );
        write(
            "EnergyShieldRecoveryPerSecond",
            if duration > 0.0 {
                es_gradual / duration
            } else {
                0.0
            },
            if duration > 0.0 {
                "UtilityEnergyShieldGradual / UtilityDuration"
            } else {
                "0 * UtilityDuration"
            },
            &[
                ("UtilityEnergyShieldGradual", es_gradual),
                ("UtilityDuration", duration),
            ],
        );
    }
    env.player.output.utility_stats = values;
    env.utility_details = details;
}

pub fn derived(terms: &UtilityTerms) -> DerivedDetail {
    DerivedDetail {
        formula: terms.formula.clone(),
        inputs: terms.inputs.clone(),
        context: vec![],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Modifier;
    use crate::calc::{Actor, ActorBaseStats};

    #[test]
    fn frenzy_charges_on_use_respects_charm_slot_limit() {
        let mut env = Env::new(Actor::new(80, ActorBaseStats::default()));
        let base = UtilityBaseStats {
            life: 0.0,
            mana: 0.0,
            duration: 3.0,
            charges_max: 40.0,
            charges_used: 20.0,
        };
        env.utility_items = vec![
            UtilityItemSpec {
                slot: "Charm 1".into(),
                is_charm: true,
                quality: 0.0,
                rarity: ItemRarity::Unique,
                base: base.clone(),
            },
            UtilityItemSpec {
                slot: "Charm 2".into(),
                is_charm: true,
                quality: 0.0,
                rarity: ItemRarity::Unique,
                base,
            },
        ];
        env.player.mod_db.add_list([
            Modifier::number("CharmLimit", ModType::Base, 1.0),
            Modifier::number(
                local_name("Charm1", "UtilityFrenzyChargesOnUse"),
                ModType::Base,
                2.0,
            ),
            Modifier::number(
                local_name("Charm2", "UtilityFrenzyChargesOnUse"),
                ModType::Base,
                3.0,
            ),
        ]);

        calculate(&mut env);
        assert_eq!(
            env.player.output.utility_stats["Charm1FrenzyChargesOnUse"],
            2.0
        );
        assert_eq!(
            env.player.output.utility_stats["Charm2FrenzyChargesOnUse"],
            0.0
        );
    }
}
