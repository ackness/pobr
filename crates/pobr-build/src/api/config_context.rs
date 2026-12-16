//! Display-only visibility facts from the completed calculation. A missing fact
//! is unknown, never a reason to hide a user's saved configuration.

use std::collections::{BTreeMap, BTreeSet};

use pobr_calc::ModTag;
use pobr_calc::calc::withered::{CAN_WITHER, MINION_SKILLS_CAN_WITHER};
use pobr_rules::session::CalculationSession;
use serde::Serialize;

use crate::{Build, BuildData};

#[derive(Debug, Serialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub struct ConfigContext {
    pub main_skill: Option<String>,
    pub skill_types: Vec<String>,
    /// Predicate family -> catalog argument -> true/false/unknown.
    pub predicates: BTreeMap<String, BTreeMap<String, Option<bool>>>,
}

pub fn collect(build: &Build, data: &BuildData, session: &CalculationSession) -> ConfigContext {
    let cfg = session.config();
    // Capture reads before breakdown queries add unrelated display-only reads.
    let reads = session.read_variables();
    let referenced = session.referenced_variables();
    let mods: BTreeSet<_> = session
        .read_modifier_names()
        .into_iter()
        .chain(session.enemy_mod_db().read_names())
        .map(|n| n.to_string())
        .collect();
    let mut skills = BTreeSet::new();
    let base_names = &data.base_item_names;
    let mut gem_names: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for gem in data.skill_gems.values() {
        if let (Some(effect), Some(name)) = (
            gem.granted_effect_id.as_deref(),
            base_names.get(gem.id.as_str()),
        ) {
            gem_names.entry(effect).or_default().insert(name.as_str());
        }
    }
    let mut types: BTreeSet<String> = cfg
        .skill_type_table
        .names(&cfg.skill_types)
        .into_iter()
        .map(str::to_owned)
        .collect();
    for group in &build.socket_groups {
        if !group.enabled || !group.active_in_weapon_set(build.weapon_set) {
            continue;
        }
        for gem in &group.gem_skills {
            skills.insert(gem.skill_id.to_lowercase());
            skills.extend(gem.name_spec.iter().map(|name| name.to_lowercase()));
            if let Some(names) = gem_names.get(gem.skill_id.as_str()) {
                skills.extend(names.iter().map(|name| name.to_lowercase()));
            }
        }
        for active in pobr_rules::skill_env::group_active_effects_with_sets(
            group.gem_skills.iter().map(|gem| {
                (
                    gem.skill_id.as_str(),
                    gem.gem_level,
                    gem.quality,
                    gem.stat_set_index,
                    Some(&gem.stat_set_indexes),
                )
            }),
            data,
        ) {
            let Some(effect) = data.granted_effects.get(active.skill_id) else {
                continue;
            };
            skills.insert(effect.id.to_lowercase());
            if let Some(name) = &effect.displayed_name {
                skills.insert(name.to_lowercase());
            }
            types.extend(effect.skill_types.iter().cloned());
        }
    }
    skills.extend(cfg.skill_name.iter().cloned());
    let mut stats = BTreeSet::new();
    for modifier in session.mod_db().iter_mods() {
        for tag in &modifier.tags {
            match tag {
                ModTag::PerStat { stat, .. }
                | ModTag::StatThreshold { stat, .. }
                | ModTag::PercentStat { stat, .. } => {
                    stats.extend(stat.split('|').map(str::to_owned));
                }
                _ => {}
            }
        }
    }
    let mut predicates: BTreeMap<String, BTreeMap<String, Option<bool>>> = BTreeMap::new();
    // A conditional culling grant must expose the rarity control that can
    // activate it. Compatibility was already resolved when preparing the
    // selected skill; this visibility fact does not enable the modifier.
    let has_culling_grant = session.mods_named("CanCull").iter().any(|modifier| {
        modifier.mod_type == pobr_data::prelude::ModType::Flag
            && modifier.value.as_bool() == Some(true)
    });
    for option in data
        .config_catalog
        .iter()
        .flat_map(|catalog| &catalog.options)
    {
        let visibility = serde_json::to_value(&option.visibility).expect("visibility serializes");
        for (family, values) in visibility.as_object().expect("visibility object") {
            for value in values
                .as_array()
                .expect("visibility list")
                .iter()
                .filter_map(|v| v.as_str())
            {
                let result = match family.as_str() {
                    "if_skill" => Some(skills.contains(&value.to_lowercase())),
                    "if_skill_type" => Some(types.contains(value)),
                    "if_cond" => {
                        Some(reads.conditions.contains(value) || referenced.contains(value))
                    }
                    "if_enemy_cond" => {
                        let normalized = format!("Enemy{value}");
                        Some(
                            reads.conditions.contains(&normalized)
                                || referenced.contains(normalized.as_str())
                                || reads.conditions.contains(value)
                                || referenced.contains(value),
                        )
                    }
                    "if_mult" => {
                        Some(reads.multipliers.contains(value) || referenced.contains(value))
                    }
                    "if_stat" => Some(stats.contains(value) || reads.multipliers.contains(value)),
                    "if_mod" => Some(
                        mods.contains(value)
                            || (crate::calc_orchestrator::read_under_a_state(value)
                                .is_some_and(|gate| gate.config_option.is_some())
                                && (session.mod_db().has_name(value)
                                    || session.enemy_mod_db().has_name(value))),
                    ),
                    "if_flag" | "if_player_flag" => {
                        // Lowercase catalog skill flags are a separate vocabulary.
                        // Only map flags with a corresponding engine skill type;
                        // unmodeled flags stay unknown instead of disappearing.
                        let skill_type = match value {
                            "attack" => Some("Attack"),
                            "spell" => Some("Spell"),
                            "projectile" => Some("Projectile"),
                            "melee" => Some("Melee"),
                            "area" => Some("Area"),
                            "minion" => Some("Minion"),
                            "totem" => Some("SummonsTotem"),
                            _ => None,
                        };
                        if session.has_flag(value)
                            || (value == "CanCull" && has_culling_grant)
                            // Shattering Blow grants a way to break Armour.
                            // Sunder needs the state but does not grant it.
                            || (value == "Condition:CanArmourBreak"
                                && (!session.mods_named("ArmourBreakOnHeavyStunPercent").is_empty()
                                    || !session.mods_named("SunderArmourChance").is_empty()
                                    || !session.mods_named("ArmourBreakDuration").is_empty()
                                    || !session.mods_named("MaimOnFullArmourBreak").is_empty()
                                    || !session
                                        .mods_named("DisableEnemyRegenerationOnFullArmourBreak")
                                        .is_empty()))
                            || (family == "if_flag"
                                && value == CAN_WITHER
                                && session.has_flag(MINION_SKILLS_CAN_WITHER))
                        {
                            Some(true)
                        } else if let Some(name) = skill_type {
                            Some(cfg.skill_type_table.names(&cfg.skill_types).contains(&name))
                        } else if value.starts_with(|c: char| c.is_uppercase())
                            && (family == "if_player_flag"
                                || session.minion_mod_dbs().all(|db| !db.has_name(value)))
                        {
                            Some(false)
                        } else {
                            None
                        }
                    }
                    // Actor-specific reads, dynamic skill data, gem families and
                    // granted keystones need their own complete context first.
                    _ => None,
                };
                predicates
                    .entry(family.clone())
                    .or_default()
                    .insert(value.to_owned(), result);
            }
        }
    }
    ConfigContext {
        main_skill: cfg.skill_name.clone(),
        skill_types: cfg
            .skill_type_table
            .names(&cfg.skill_types)
            .into_iter()
            .map(str::to_owned)
            .collect(),
        predicates,
    }
}
