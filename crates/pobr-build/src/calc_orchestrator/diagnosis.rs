//! What a build said that its result does not reflect.
//!
//! A calculation can lose an input at four places, and each used to be silent
//! in its own way: a line no rule parses, a gem stat the stat map cannot turn
//! into a modifier, a modifier that is stored under a name nothing reads, and
//! a modifier that scales by a variable, or waits for a condition, that
//! nothing sets. [`diagnose`] runs the ordinary calculation and reports all
//! four, so a wrong number starts from a list of what was dropped instead of
//! from a comparison with another tool.
//!
//! The list is a set of leads, not of defects: a modifier can be unread
//! because this skill has no use for it (spell damage on an attack). What a
//! lead cannot be is invisible.

use std::borrow::Cow;

use pobr_calc::calc::survivability::charge_multiplier_use_condition;
use pobr_calc::{Modifier, ReadSnapshot, ReadVariables};
use pobr_rules::session::{CalculationSession, CompletedCalculationSession};

use super::sources::{LineFate, ReceivedLine};
use pobr_data::catalog::value_expr::EffectTarget;
use pobr_data::modifier::ModType;
use pobr_gamedata::ruleset::ConfigCatalog;

use super::context::CalculationContext;
pub use super::skill::resolve::MainSkillSummary;
use super::{DataOrchestratorOptions, StatMapMode};
use crate::build::Build;
use crate::build_data::BuildData;
use crate::error::BuildError;

/// A stored modifier, as a diagnostic names it.
#[derive(Debug, Clone, PartialEq)]
pub struct ModifierRef {
    pub name: String,
    pub mod_type: ModType,
    /// The value as stored: a number, `true`, a text, or `[nested]`.
    pub value: String,
    /// Where it came from: source id, and the line it was parsed from.
    pub source: String,
}

impl ModifierRef {
    fn of(modifier: &Modifier) -> Self {
        let value = match &modifier.value {
            pobr_calc::ModValue::Number(number) => number.to_string(),
            pobr_calc::ModValue::Bool(flag) => flag.to_string(),
            pobr_calc::ModValue::Text(text) => text.clone(),
            pobr_calc::ModValue::NestedMods(_) => "[nested]".to_string(),
        };
        let source = match &modifier.origin {
            Some(origin) => {
                let id = format!("{:?}:{}", origin.source_id.kind, origin.source_id.id);
                match origin.raw_text.as_deref().or(modifier.source.as_deref()) {
                    Some(text) => format!("{id} | {text}"),
                    None => id,
                }
            }
            None => modifier.source.clone().unwrap_or_default(),
        };
        Self {
            name: modifier.name.as_str().to_string(),
            mod_type: modifier.mod_type,
            value,
            source,
        }
    }
}

/// A gem stat the engine could not apply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnmappedStat {
    pub stat: String,
    /// The gem or support it belongs to.
    pub owner: String,
    /// Why the calculation could not use this stat.
    pub reason: String,
}

/// A condition stored player modifiers wait for that the calculation never
/// set, so they never applied.
#[derive(Debug, Clone, PartialEq)]
pub struct UnsetCondition {
    /// The condition (one of the enemy's is `Enemy<X>`).
    pub condition: String,
    /// The config option that sets it, when one does: the build leaves it
    /// off. `None`: nothing in the engine or the config sets it.
    pub config_option: Option<String>,
    /// A stored `Condition:<condition>` flag says it holds, and nothing
    /// copies that flag into the calculation's conditions.
    pub flagged: bool,
    /// The stored player modifiers that apply only while it holds.
    pub modifiers: Vec<ModifierRef>,
}

/// A completed calculation and its dropped inputs. See the module docs.
pub struct Diagnosis {
    pub session: CompletedCalculationSession,
    /// The effect that was calculated and its level; `None` when the build
    /// has no skill that resolves. A wrong skill or level drops no input, so
    /// nothing below would show it.
    pub main_skill: Option<MainSkillSummary>,
    pub main_event: Option<super::MainBuildEvent>,
    /// Every active effect of the enabled groups and the level and quality
    /// it runs at: a gem at another level than the exporting tool's changes
    /// what its buff or aura gives without dropping an input.
    pub skills: Vec<MainSkillSummary>,
    /// Modifier lines no rule parses: items, jewels, allocated passive nodes
    /// (`Tree:<node>: …`) and config text.
    pub unparsed_lines: Vec<String>,
    /// Gem stats with a rejected mapping or a known missing calculation.
    pub unmapped_stats: Vec<UnmappedStat>,
    /// `(owner, stat)`: the gem stats with no stat-map entry at all. Most are
    /// display or animation data, so this is where to look for a missing
    /// mechanic of the skill in use, not a list of gaps.
    pub unknown_stats: Vec<(String, String)>,
    /// Modifiers stored under a name the calculation never read.
    pub unread_modifiers: Vec<ModifierRef>,
    /// The stored names the calculation did read. A name unread here and read
    /// by some other build is one this build's skill had no use for; a name
    /// no build reads has no reader.
    pub read_names: Vec<String>,
    /// `(multiplier, modifier)`: the modifier scales by, or is gated on, a
    /// multiplier nothing set, so it contributed nothing.
    pub unprovided_multipliers: Vec<(String, ModifierRef)>,
    /// The conditions stored player modifiers wait for that neither the
    /// build, its config nor any pass of the engine set, and those a config
    /// option sets that the build leaves off. Each once, those nothing sets
    /// first, by name.
    pub unset_conditions: Vec<UnsetCondition>,
    /// The queries the calculation asked of the stored player modifiers and
    /// the modifiers they counted, taken as it ended (before anything reads
    /// the session for a breakdown). [`crate::usage::line_usage`] reads it.
    pub reads: ReadSnapshot,
    /// The conditions and multipliers the calculation asked for, taken at
    /// the same moment as [`Self::reads`].
    pub variables: ReadVariables,
    /// The build's lines as the calculation received them, in order: each
    /// with the source its modifiers are stored under and what became of it
    /// (handed to the parser, not parsed, or taken and read some other way).
    pub received_lines: Vec<ReceivedLine>,
    /// Base item names of the prepared view's jewels in `jewel.<n>` order
    /// (including activated `granted_socket_jewels`), for `usage::holder_name`.
    pub(crate) jewel_holders: Vec<String>,
}

/// Names consumed outside the character's own calculation, so a missing
/// modifier read in that calculation is expected.
/// Each with the consumer, as a ledger of line use names it.
pub(crate) const READ_OUTSIDE_THE_DATABASE: &[(&str, &str)] = &[
    (
        "AllyManaRegenFromMaximumMana",
        "outgoing Mana regeneration for party allies (party::import_member)",
    ),
    (
        "GemProperty",
        "gem level and quality bonuses (skill_env::gem_property_bonuses)",
    ),
    (
        "ExtraSkill",
        "item-granted skills become socket groups (granted_skills)",
    ),
    (
        "GrantedPassive",
        "anointed notables become allocated nodes (append_granted_passives)",
    ),
    (
        "ExtraPoints",
        "granted passive points (pobr_tree::allocation::AllocationTree::edit)",
    ),
    (
        "PassivePointsToWeaponSetPoints",
        "weapon set passive point budget (pobr_tree::allocation::AllocationTree::spend)",
    ),
    (
        "EldritchEmpowerment",
        "enables the Eldritch Empowerment sacrifice configuration option (config_options)",
    ),
    ("JewelData", "radius, conquest and socket data (jewel_tree)"),
    (
        "MinionModifier",
        "copied to a minion when one is spawned (extract_minion_modifier_entries)",
    ),
    (
        "SocketedIdolsUseBondedModifiers",
        "puts the Bonded lines of an item's Idols in effect (item::bonded)",
    ),
    (
        "SmallPassiveSkillEffect",
        "scales allocated small passive nodes (collect::passive_effect_copies)",
    ),
    (
        "TotemsSummoned",
        "the configured number of summoned totems (prepare::stage_build_cfg)",
    ),
    (
        "SocketRunesOnCharacter",
        "enables Runic Meridians body-tattoo Rune sockets (item::bonded::tattoo_rune_lines_for_build)",
    ),
    (
        "TattooRuneSocketsHelmet",
        "Runic Meridians Helmet tattoo socket capacity (item::bonded::tattoo_rune_lines_for_build)",
    ),
    (
        "TattooRuneSocketsBodyArmour",
        "Runic Meridians Body Armour tattoo socket capacity (item::bonded::tattoo_rune_lines_for_build)",
    ),
    (
        "TattooRuneSocketsGloves",
        "Runic Meridians Gloves tattoo socket capacity (item::bonded::tattoo_rune_lines_for_build)",
    ),
    (
        "TattooRuneSocketsBoots",
        "Runic Meridians Boots tattoo socket capacity (item::bonded::tattoo_rune_lines_for_build)",
    ),
    (
        "GlovesBaseTransformedToFistsOfStone",
        "transforms equipped Gloves base type to Fists of Stone (calc_orchestrator::stage_build_view)",
    ),
    (
        "CanNotUseBody",
        "disables equipped Body Armour unless ignoreItemDisablers is set (calc_orchestrator::disabled_equipment_slots)",
    ),
    (
        "CanNotUseOtherRings",
        "disables other equipped Rings unless ignoreItemDisablers is set (calc_orchestrator::disabled_equipment_slots)",
    ),
    (
        "EntwinedRealities",
        "grants unconnected allocation for Non-Keystone passives in Medium Radius of allocated Keystones (jewel_tree::passive_jewel_state)",
    ),
    (
        "NonUniqueTimeLostJewelRadius",
        "scales radius of Non-Unique Time-Lost Jewels (jewel_tree::non_unique_time_lost_jewel_radius_scale)",
    ),
];

/// A confirmed reader that only runs under a particular state. Every entry
/// needs an off/on ledger regression in `tests/skills/line_usage.rs`; this is
/// not a list of names presumed to be implemented.
#[derive(Debug, Clone, serde::Serialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub struct ReadGate {
    pub state: Cow<'static, str>,
    pub config_option: Option<Cow<'static, str>>,
}

impl ReadGate {
    pub(crate) fn reason(self) -> String {
        match self.config_option {
            Some(option) => format!("needs config: {} ({option})", self.state),
            None => format!("read only while {}", self.state),
        }
    }
}

/// Gated readers, alongside the consumers outside the database. Keep the
/// actual consumer here so a registry entry can be checked against its code.
pub const READ_UNDER_A_STATE: &[(&str, ReadGate)] = &[
    (
        "CrushingPressurePerSecond",
        ReadGate {
            state: Cow::Borrowed("Mountain's Wake estimates triggers from moving time"),
            config_option: Some(Cow::Borrowed("mountainsWakeMovingPercent")),
        },
    ),
    // `calc::armour_break::apply_fully_broken_effect` extends the inflicted debuff.
    (
        "ArmourBreakFireDamageTaken",
        ReadGate {
            state: Cow::Borrowed(
                "an effective, nonimmune enemy has Fully Broken Armour with nonzero effect",
            ),
            config_option: Some(Cow::Borrowed("conditionEnemyArmourBroken")),
        },
    ),
    (
        "ArmourBreakColdDamageTaken",
        ReadGate {
            state: Cow::Borrowed(
                "an effective, nonimmune enemy has Fully Broken Armour with nonzero effect",
            ),
            config_option: Some(Cow::Borrowed("conditionEnemyArmourBroken")),
        },
    ),
    (
        "ArmourBreakLightningDamageTaken",
        ReadGate {
            state: Cow::Borrowed(
                "an effective, nonimmune enemy has Fully Broken Armour with nonzero effect",
            ),
            config_option: Some(Cow::Borrowed("conditionEnemyArmourBroken")),
        },
    ),
    (
        "FullyBrokenArmourIncreasesAllDamageFromHits",
        ReadGate {
            state: Cow::Borrowed(
                "an effective, nonimmune enemy has Fully Broken Armour with nonzero effect",
            ),
            config_option: Some(Cow::Borrowed("conditionEnemyArmourBroken")),
        },
    ),
    // `calc::withered::apply_withered` extends player-inflicted Withered.
    (
        pobr_calc::calc::withered::WITHERED_FIRE_HITS,
        ReadGate {
            state: Cow::Borrowed("an effective enemy has player-inflicted Withered in 1.0"),
            config_option: Some(Cow::Borrowed("multiplierWitheredStackCount")),
        },
    ),
    (
        pobr_calc::calc::withered::WITHERED_CHAOS_HITS,
        ReadGate {
            state: Cow::Borrowed("an effective enemy has player-inflicted Withered in 1.0"),
            config_option: Some(Cow::Borrowed("multiplierWitheredStackCount")),
        },
    ),
    // `calc::taken::armour_defence` uses the enemy hit category and critical hit state.
    (
        "ArmourDefenseAgainstDistantHits",
        ReadGate {
            state: Cow::Borrowed("the attacking enemy is farther than six metres away"),
            config_option: Some(Cow::Borrowed("enemyDistance")),
        },
    ),
    (
        "ArmourDefenseAgainstProjectileAttacks",
        ReadGate {
            state: Cow::Borrowed("the incoming enemy hit is a projectile attack"),
            config_option: Some(Cow::Borrowed("enemyDamageType")),
        },
    ),
    (
        "ArmourDefenseAgainstCriticalHits",
        ReadGate {
            state: Cow::Borrowed("the incoming enemy hit is critical"),
            config_option: Some(Cow::Borrowed("enemyCritChance")),
        },
    ),
    // `calc::perform::damaging_ailment_for_pass` reads rate only for active ailments.
    (
        "BleedFaster",
        ReadGate {
            state: Cow::Borrowed("the selected skill inflicts Bleed"),
            config_option: None,
        },
    ),
    (
        "IgniteFaster",
        ReadGate {
            state: Cow::Borrowed("the selected skill inflicts Ignite"),
            config_option: None,
        },
    ),
    (
        "PoisonFaster",
        ReadGate {
            state: Cow::Borrowed("the selected skill inflicts Poison"),
            config_option: None,
        },
    ),
    // `calc::defence::calc_es_recharge`, after the resource/recharge gates.
    (
        "EnergyShieldRecharge",
        ReadGate {
            state: Cow::Borrowed(
                "you have Energy Shield and recharge is enabled (no Zealot's Oath or recharge prohibition)",
            ),
            config_option: None,
        },
    ),
    (
        "EnergyShieldRechargeFaster",
        ReadGate {
            state: Cow::Borrowed(
                "you have Energy Shield and recharge is enabled (no Zealot's Oath or recharge prohibition)",
            ),
            config_option: None,
        },
    ),
    (
        "EnergyShieldRechargeBase",
        ReadGate {
            state: Cow::Borrowed(
                "you have Energy Shield and recharge is enabled (no Zealot's Oath or recharge prohibition)",
            ),
            config_option: None,
        },
    ),
    // `calc::effect_views::impale_terms` evaluates each weapon separately.
    (
        "ElectrifiedImpales",
        ReadGate {
            state: Cow::Borrowed("the selected attack can inflict Impale with this weapon"),
            config_option: None,
        },
    ),
    // `calc::effect_views`: the curse activation delay view reads its
    // modifiers only when the selected skill applies a Curse.
    (
        "CurseDelay",
        ReadGate {
            state: Cow::Borrowed("the selected skill applies a Curse"),
            config_option: None,
        },
    ),
    (
        "CurseActivation",
        ReadGate {
            state: Cow::Borrowed("the selected skill applies a Curse"),
            config_option: None,
        },
    ),
    // `calc::damage::aggregate_inc_more` and `calc::skill_dot`: only the
    // damage types supplied by the selected skill reach these queries.
    (
        "FireDamage",
        ReadGate {
            state: Cow::Borrowed("the selected skill deals Fire damage"),
            config_option: None,
        },
    ),
    (
        "LightningDamage",
        ReadGate {
            state: Cow::Borrowed("the selected skill deals Lightning damage"),
            config_option: None,
        },
    ),
    // `calc::perform::fill_ailment_stage` calls the magnitude readers in
    // `calc::ailment` only when the skill supplies source damage.
    (
        "AilmentMagnitude",
        ReadGate {
            state: Cow::Borrowed("the selected skill supplies damage for an ailment"),
            config_option: None,
        },
    ),
    // `calc::player_debuffs::apply`; Chill additionally needs ChillVal. The
    // `SelfChillEffect` view is read unconditionally, so it is not listed.
    (
        "SelfShockEffect",
        ReadGate {
            state: Cow::Borrowed("Shocked in combat"),
            config_option: Some(Cow::Borrowed("conditionShocked")),
        },
    ),
    (
        "SelfChillEffectIsReversed",
        ReadGate {
            state: Cow::Borrowed("Chilled in combat with an explicit Chill magnitude"),
            config_option: Some(Cow::Borrowed("conditionChilled")),
        },
    ),
    // `calc::skill_use_time::action_speed_factor`.
    (
        "UnaffectedBySlows",
        ReadGate {
            state: Cow::Borrowed("a slow applies to you"),
            config_option: None,
        },
    ),
    (
        "SlowEffectOnSelf",
        ReadGate {
            state: Cow::Borrowed("a slow applies to you and you are not unaffected by slows"),
            config_option: None,
        },
    ),
    // `calc::buff_pass` and `calc::perform`: source modifiers for recipient buffs.
    (
        "BannerElementalResistance",
        ReadGate {
            state: Cow::Borrowed("an enabled Banner is planted"),
            config_option: Some(Cow::Borrowed("bannerPlanted")),
        },
    ),
    (
        "BannerLifeRegenPercent",
        ReadGate {
            state: Cow::Borrowed("an enabled Banner is planted"),
            config_option: Some(Cow::Borrowed("bannerPlanted")),
        },
    ),
    (
        "AllyLifeRegenFromMaximumLife",
        ReadGate {
            state: Cow::Borrowed("a modelled ally is in your Presence and can receive your auras"),
            config_option: Some(Cow::Borrowed("multiplierMinionsInPresence")),
        },
    ),
    (
        "AllyLifeRegenFromBaseLifeRegen",
        ReadGate {
            state: Cow::Borrowed("a modelled ally is in your Presence and can receive your auras"),
            config_option: Some(Cow::Borrowed("multiplierMinionsInPresence")),
        },
    ),
    (
        "RallyWeaponDamage",
        ReadGate {
            state: Cow::Borrowed("a modelled ally is in your Presence and can receive your auras"),
            config_option: Some(Cow::Borrowed("multiplierMinionsInPresence")),
        },
    ),
    (
        "MinionDamageFromPlayerRage",
        ReadGate {
            state: Cow::Borrowed("the build has an active minion"),
            config_option: None,
        },
    ),
    (
        "MinionAttackSpeedFromPlayerRage",
        ReadGate {
            state: Cow::Borrowed("the build has an active minion"),
            config_option: None,
        },
    ),
    (
        "MinionResistancesEqualYours",
        ReadGate {
            state: Cow::Borrowed("the build has an active minion"),
            config_option: None,
        },
    ),
    (
        "WitheredReducedEnemyDamage",
        ReadGate {
            state: Cow::Borrowed("the enemy has Withered stacks in effective mode"),
            config_option: Some(Cow::Borrowed("multiplierWitheredStackCount")),
        },
    ),
    // `calc::ehp::corrupted_blood::configured_hit` scales consumed Corrupted Blood loss.
    (
        "CorruptedBloodAdditionalLifeLoss",
        ReadGate {
            state: Cow::Borrowed("Corrupted Blood is stored on you for the incoming hit"),
            config_option: Some(Cow::Borrowed("selfCorruptedBloodStored")),
        },
    ),
    // `calc::ehp`: extra deflection mitigation for incoming critical hits.
    (
        "DeflectedCriticalDeflectEffect",
        ReadGate {
            state: Cow::Borrowed("the incoming enemy hit can be critical"),
            config_option: Some(Cow::Borrowed("enemyCritChance")),
        },
    ),
    // `calc::skill_use_time::action_speed_factor`: Totem action speed floor.
    (
        "TotemActionSpeedCannotBeBelowBase",
        ReadGate {
            state: Cow::Borrowed("the selected skill is a Totem"),
            config_option: None,
        },
    ),
    // `calc::archon::expand` (configured snapshot).
    (
        "ArchonMovementSpeed",
        ReadGate {
            state: Cow::Borrowed("Affected by an Archon buff"),
            config_option: Some(Cow::Borrowed("conditionAffectedByArchon")),
        },
    ),
    (
        "ArchonCriticalDamageBonus",
        ReadGate {
            state: Cow::Borrowed("Affected by an Archon buff"),
            config_option: Some(Cow::Borrowed("conditionAffectedByArchon")),
        },
    ),
    (
        "ArchonElementalResistance",
        ReadGate {
            state: Cow::Borrowed("Affected by an Archon buff"),
            config_option: Some(Cow::Borrowed("conditionAffectedByArchon")),
        },
    ),
    (
        "ArchonEffect",
        ReadGate {
            state: Cow::Borrowed("Affected by an Archon buff"),
            config_option: Some(Cow::Borrowed("conditionAffectedByArchon")),
        },
    ),
    // `calc::utility::calculate`: on-kill flask/charm charges need a kill rate.
    (
        "FlaskChargeOnKillChance",
        ReadGate {
            state: Cow::Borrowed("a kill rate is configured for on-kill charge gain"),
            config_option: Some(Cow::Borrowed("enemyKillsPerSecond")),
        },
    ),
    // Utility facts need the matching equipped flask. Constant effects also
    // enter the combat buff merge; no flask is manufactured by these flags.
    (
        "CannotUseLifeFlasks",
        ReadGate {
            state: Cow::Borrowed("a Life Flask is equipped"),
            config_option: None,
        },
    ),
    (
        "NonUniqueLifeFlasksConstant",
        ReadGate {
            state: Cow::Borrowed("a non-Unique Life Flask is equipped in combat"),
            config_option: None,
        },
    ),
    (
        "LifeFlaskCannotBeInstant",
        ReadGate {
            state: Cow::Borrowed("a Life Flask is equipped"),
            config_option: None,
        },
    ),
    (
        "Packleader",
        ReadGate {
            state: Cow::Borrowed("the build models a minion from a Pack Companion skill"),
            config_option: None,
        },
    ),
    (
        "FlaskLifeRecoveryAppliesToCompanions",
        ReadGate {
            state: Cow::Borrowed(
                "a flask that restores Life is equipped and a damageable Companion is modelled",
            ),
            config_option: None,
        },
    ),
    (
        "LifeFlaskRecoveryOnlyToPlayer",
        ReadGate {
            state: Cow::Borrowed("a Life Flask would share recovery with a damageable Companion"),
            config_option: None,
        },
    ),
    (
        "LifeFlaskAppliesToMana",
        ReadGate {
            state: Cow::Borrowed("a Life Flask is equipped"),
            config_option: None,
        },
    ),
    (
        "ManaFlaskAppliesToLife",
        ReadGate {
            state: Cow::Borrowed("a Mana Flask is equipped"),
            config_option: None,
        },
    ),
    (
        "FlaskInstantRecovery",
        ReadGate {
            state: Cow::Borrowed("the equipped flask can apply instant recovery"),
            config_option: None,
        },
    ),
    (
        "LifeFlaskInstantRecovery",
        ReadGate {
            state: Cow::Borrowed("the equipped Life Flask can apply instant recovery"),
            config_option: None,
        },
    ),
    (
        "LifeFlaskRecoveryCanOverflow",
        ReadGate {
            state: Cow::Borrowed("a Life Flask is equipped"),
            config_option: None,
        },
    ),
    (
        "LifeFlaskGuardOnUsePercent",
        ReadGate {
            state: Cow::Borrowed("a Life Flask is equipped"),
            config_option: None,
        },
    ),
    (
        "ManaFlaskGuardOnUsePercent",
        ReadGate {
            state: Cow::Borrowed("a Mana Flask is equipped"),
            config_option: None,
        },
    ),
    (
        "UtilityLifeFromManaFlaskPercent",
        ReadGate {
            state: Cow::Borrowed("exactly one Mana Flask is equipped"),
            config_option: None,
        },
    ),
    (
        "UtilityManaFromLifeFlaskPercent",
        ReadGate {
            state: Cow::Borrowed("exactly one Life Flask is equipped"),
            config_option: None,
        },
    ),
    // `calc::resource_generation`: maximum-Power-Charge transition effects need
    // the configured time since reaching maximum.
    (
        "LosePowerChargesAtMaximum",
        ReadGate {
            state: Cow::Borrowed("the time since reaching maximum Power Charges is configured"),
            config_option: Some(Cow::Borrowed("powerChargeMaximumElapsedSeconds")),
        },
    ),
    (
        "ShockAtMaximumPowerChargesDuration",
        ReadGate {
            state: Cow::Borrowed("the time since reaching maximum Power Charges is configured"),
            config_option: Some(Cow::Borrowed("powerChargeMaximumElapsedSeconds")),
        },
    ),
    // `calc::energy::apply_energy_trigger`: Ritual Cadence pause applies only to Invocations.
    (
        "InvocationPausesEnergy",
        ReadGate {
            state: Cow::Borrowed("the selected skill is triggered by an Invocation"),
            config_option: None,
        },
    ),
    // `calc::combat_effects` & `calc::sidebar`: read while Sprinting.
    (
        "SprintHitHeavyStunBuildup",
        ReadGate {
            state: Cow::Borrowed("the character is Sprinting and not Stun immune"),
            config_option: Some(Cow::Borrowed("conditionSprinting")),
        },
    ),
    (
        "SprintMovementBonus",
        ReadGate {
            state: Cow::Borrowed("the character is Sprinting"),
            config_option: Some(Cow::Borrowed("conditionSprinting")),
        },
    ),
    // `calc::armour_break::player_armour_break`: read when incoming Armour Break is configured.
    (
        "ArmourBreakTaken",
        ReadGate {
            state: Cow::Borrowed("an incoming Armour Break amount is configured"),
            config_option: Some(Cow::Borrowed("incomingArmourBreak")),
        },
    ),
    // `calc::withered::snapshot`: persistent Withered requires a player source of Withered.
    (
        "WitheredInfiniteDuration",
        ReadGate {
            state: Cow::Borrowed("the character can inflict Withered in effective mode"),
            config_option: None,
        },
    ),
    (
        "WitheredPreservedByIgnite",
        ReadGate {
            state: Cow::Borrowed(
                "the character can inflict Withered and the enemy is Ignited by you",
            ),
            config_option: Some(Cow::Borrowed("conditionEnemyIgnitedByYou")),
        },
    ),
    // `calc::combat_effects::enemy_recovery`: Abyssal Wasting infinite duration requires a source.
    (
        "AbyssalWastingInfiniteDuration",
        ReadGate {
            state: Cow::Borrowed("the enemy can be afflicted by Abyssal Wasting in effective mode"),
            config_option: None,
        },
    ),
    // `calc::combat_effects::apply_abyssal_wasting`: active Abyssal Wasting riders.
    (
        "AbyssalWastingFireResistance",
        ReadGate {
            state: Cow::Borrowed("Abyssal Wasting is active on the enemy in effective mode"),
            config_option: Some(Cow::Borrowed("timeSinceAbyssalWasting")),
        },
    ),
    (
        "AbyssalWastingColdResistance",
        ReadGate {
            state: Cow::Borrowed("Abyssal Wasting is active on the enemy in effective mode"),
            config_option: Some(Cow::Borrowed("timeSinceAbyssalWasting")),
        },
    ),
    (
        "AbyssalWastingLightningResistance",
        ReadGate {
            state: Cow::Borrowed("Abyssal Wasting is active on the enemy in effective mode"),
            config_option: Some(Cow::Borrowed("timeSinceAbyssalWasting")),
        },
    ),
    (
        "AbyssalWastingExplodeChance",
        ReadGate {
            state: Cow::Borrowed("Abyssal Wasting is active on the enemy in effective mode"),
            config_option: Some(Cow::Borrowed("timeSinceAbyssalWasting")),
        },
    ),
    (
        "AbyssalWastingPreventsCrits",
        ReadGate {
            state: Cow::Borrowed("Abyssal Wasting is active on the enemy in effective mode"),
            config_option: Some(Cow::Borrowed("timeSinceAbyssalWasting")),
        },
    ),
    (
        "AbyssalWastingHinders",
        ReadGate {
            state: Cow::Borrowed("Abyssal Wasting is active on the enemy in effective mode"),
            config_option: Some(Cow::Borrowed("timeSinceAbyssalWasting")),
        },
    ),
    (
        "AbyssalWastingBlinds",
        ReadGate {
            state: Cow::Borrowed("Abyssal Wasting is active on the enemy in effective mode"),
            config_option: Some(Cow::Borrowed("timeSinceAbyssalWasting")),
        },
    ),
    (
        "AbyssalWastingDebilitates",
        ReadGate {
            state: Cow::Borrowed("Abyssal Wasting is active on the enemy in effective mode"),
            config_option: Some(Cow::Borrowed("timeSinceAbyssalWasting")),
        },
    ),
    (
        "AbyssalWastingDoubleEnemyPower",
        ReadGate {
            state: Cow::Borrowed(
                "Abyssal Wasting is active on an enemy in your Presence in effective mode",
            ),
            config_option: Some(Cow::Borrowed("timeSinceAbyssalWasting")),
        },
    ),
    // `calc::combat_effects::secondary_targets`: weapon Ignite spread requires an igniting weapon attack.
    (
        "WeaponIgniteSpreadDelay",
        ReadGate {
            state: Cow::Borrowed("the selected weapon attack can inflict Ignite in effective mode"),
            config_option: None,
        },
    ),
    (
        "IgniteFasterAffectsSpread",
        ReadGate {
            state: Cow::Borrowed(
                "the weapon grants Ignite spread and the selected attack can Ignite in effective mode",
            ),
            config_option: None,
        },
    ),
    // `calc::combat_effects::crushing_blow_threshold`: only hit skills can Crushing Blow.
    (
        "CrushingBlows",
        ReadGate {
            state: Cow::Borrowed("the selected skill hits"),
            config_option: None,
        },
    ),
    // `calc::combat_effects::apply_maim_on_armour_break`: requires player-inflicted full break within 4s.
    (
        "MaimOnFullArmourBreak",
        ReadGate {
            state: Cow::Borrowed(
                "the player fully broke the enemy's Armour within the 4 second Maim duration",
            ),
            config_option: Some(Cow::Borrowed("timeSinceEnemyArmourBreak")),
        },
    ),
    // `calc::blind::apply_blind`: requires a Shocked enemy in effective mode.
    (
        "BlindOnShock",
        ReadGate {
            state: Cow::Borrowed("the enemy is Shocked in effective mode"),
            config_option: Some(Cow::Borrowed("conditionEnemyShocked")),
        },
    ),
    // `calc::combat_effects::apply_maim_after_unpinned`: requires enemy recently Unpinned in effective mode.
    (
        "MaimAfterUnpinned",
        ReadGate {
            state: Cow::Borrowed("the enemy recently became Unpinned in effective mode"),
            config_option: Some(Cow::Borrowed("conditionEnemyBecameUnpinnedRecently")),
        },
    ),
    // `calc::combat_effects::enemy_recovery`: requires player-inflicted full break within duration.
    (
        "DisableEnemyRegenerationOnFullArmourBreak",
        ReadGate {
            state: Cow::Borrowed("the player fully broke the enemy's Armour"),
            config_option: Some(Cow::Borrowed("timeSinceEnemyArmourBreak")),
        },
    ),
    // `calc::combat_effects::calculate`: requires a Totem skill summoned recently.
    (
        "RecentlySummonedTotemsCannotDie",
        ReadGate {
            state: Cow::Borrowed("a Totem skill is selected and was summoned recently"),
            config_option: Some(Cow::Borrowed("conditionSelectedTotemSummonedRecently")),
        },
    ),
    // `calc::combat_effects::calculate`: Companion-only revival speed requires only Companions active.
    (
        "CompanionOnlyReviveSpeed",
        ReadGate {
            state: Cow::Borrowed(
                "all active minions are Companions and at least one is damageable",
            ),
            config_option: None,
        },
    ),
    // `calc::utility::calculate`: Emergency Aid requires a Life Flask, damageable Companion and Low Life event.
    (
        "CompanionUsesLifeFlaskAtLowLife",
        ReadGate {
            state: Cow::Borrowed(
                "a Life Flask is equipped and a damageable Companion reaches Low Life",
            ),
            config_option: Some(Cow::Borrowed("conditionCompanionReachedLowLife")),
        },
    ),
    // `calc::combat_effects::killing_blow`: weapon-local corpse purification requires a hitting weapon attack.
    (
        "PurifyOnKillingBlowChance",
        ReadGate {
            state: Cow::Borrowed("a hitting weapon attack is evaluated in effective mode"),
            config_option: None,
        },
    ),
    // `calc::combat_effects::calculate`: Offering Life scaling requires an Offering skill.
    (
        "OfferingLife",
        ReadGate {
            state: Cow::Borrowed("an Offering skill is selected"),
            config_option: None,
        },
    ),
    // `calc::combat_effects::calculate`: recently created Offerings cannot be damaged.
    (
        "RecentlyCreatedOfferingsCannotBeDamaged",
        ReadGate {
            state: Cow::Borrowed("an Offering skill is selected and was created recently"),
            config_option: Some(Cow::Borrowed("conditionSelectedOfferingCreatedRecently")),
        },
    ),
    // `calc::combat_effects::calculate`: persistent reviving minion revival time.
    (
        "MinionRevivalSpeed",
        ReadGate {
            state: Cow::Borrowed(
                "a damageable Companion or persistent reviving minion is modelled",
            ),
            config_option: None,
        },
    ),
    // `calc::buff_pass`: scales enabled Buff/Aura skills.
    (
        "BuffEffect",
        ReadGate {
            state: Cow::Borrowed("an enabled Buff or Aura skill is active"),
            config_option: None,
        },
    ),
    // `calc::action_effects::calculate`: Glory and Banner action views require a Glory skill.
    (
        "GloryGeneration",
        ReadGate {
            state: Cow::Borrowed("the selected skill requires Glory"),
            config_option: None,
        },
    ),
    (
        "GloryPerBoostedSkill",
        ReadGate {
            state: Cow::Borrowed("the selected skill requires Glory"),
            config_option: None,
        },
    ),
    (
        "GloryPerWarcry",
        ReadGate {
            state: Cow::Borrowed("the selected skill requires Glory"),
            config_option: None,
        },
    ),
    (
        "ValourPerTenGlory",
        ReadGate {
            state: Cow::Borrowed("the selected skill requires Glory"),
            config_option: None,
        },
    ),
    (
        "BannerLinger",
        ReadGate {
            state: Cow::Borrowed("a Banner skill that requires Glory is selected"),
            config_option: None,
        },
    ),
    (
        "BannerLifeRecoveryPercent",
        ReadGate {
            state: Cow::Borrowed("a Banner skill that requires Glory is selected"),
            config_option: None,
        },
    ),
    (
        "BannerManaRecoveryPercent",
        ReadGate {
            state: Cow::Borrowed("a Banner skill that requires Glory is selected"),
            config_option: None,
        },
    ),
    (
        "BannerRemovesDamagingAilments",
        ReadGate {
            state: Cow::Borrowed("a Banner skill that requires Glory is selected"),
            config_option: None,
        },
    ),
    (
        "BannerGloryRefundPercent",
        ReadGate {
            state: Cow::Borrowed("a Banner skill that requires Glory is selected"),
            config_option: None,
        },
    ),
    // `calc::pool_setup` & `calc::sidebar`: Shade views require a Shade-creating source.
    (
        "ShadeLife",
        ReadGate {
            state: Cow::Borrowed("a Shade-creating skill supplies base Shade Life"),
            config_option: None,
        },
    ),
    (
        "ShadeDuration",
        ReadGate {
            state: Cow::Borrowed("the build has a Shade-creating skill or source"),
            config_option: None,
        },
    ),
    (
        "AdditionalShadeLimit",
        ReadGate {
            state: Cow::Borrowed("the build has a Shade-creating skill or source"),
            config_option: None,
        },
    ),
    // `calc::effect_views::impale_terms` & `calc::combat_effects::apply_neurotoxin`.
    (
        "ImpalesOnHit",
        ReadGate {
            state: Cow::Borrowed("the selected skill hits"),
            config_option: None,
        },
    ),
    (
        "ImpaleEffect",
        ReadGate {
            state: Cow::Borrowed("the selected skill can inflict Impale"),
            config_option: None,
        },
    ),
    (
        "SpectralImpales",
        ReadGate {
            state: Cow::Borrowed("the selected skill can inflict Impale"),
            config_option: None,
        },
    ),
    (
        "ColdCanImpale",
        ReadGate {
            state: Cow::Borrowed("the selected skill can inflict Impale"),
            config_option: None,
        },
    ),
    (
        "AdditionalImpalesExtracted",
        ReadGate {
            state: Cow::Borrowed("the selected skill hits and can extract Impales"),
            config_option: Some(Cow::Borrowed("multiplierImpalesOnEnemy")),
        },
    ),
    (
        "SurpassingAdditionalImpaleExtractionChance",
        ReadGate {
            state: Cow::Borrowed("the selected skill hits and can extract Impales"),
            config_option: Some(Cow::Borrowed("multiplierImpalesOnEnemy")),
        },
    ),
    (
        "ImpaleExplosionsInflictNeurotoxin",
        ReadGate {
            state: Cow::Borrowed(
                "the selected skill inflicts Spectral Impales or the enemy is paralysed by Neurotoxin",
            ),
            config_option: Some(Cow::Borrowed("conditionEnemyParalysedByNeurotoxin")),
        },
    ),
    // `calc::session::preparation`: periodic Ancestral Boost cooldown applies to self-used Strikes.
    (
        "PeriodicStrikeBoostCooldown",
        ReadGate {
            state: Cow::Borrowed("a self-used Strike attack is Ancestrally Boosted"),
            config_option: Some(Cow::Borrowed("conditionAncestrallyBoosted")),
        },
    ),
    // `rules::skill_env::buffs::spirit_reservation_modifiers`: read only for stolen Kalguuran skills.
    (
        "StolenKalguuranSkillNoReservation",
        ReadGate {
            state: Cow::Borrowed("an enabled reserving skill is a stolen Kalguuran skill"),
            config_option: None,
        },
    ),
    // `calc::ailment::cross_type_source_hit` / `stored_source_ranges`: read per present hit damage type.
    (
        "ChaosCanShock",
        ReadGate {
            state: Cow::Borrowed("the selected skill deals Chaos hit damage"),
            config_option: None,
        },
    ),
    (
        "FireCanBleed",
        ReadGate {
            state: Cow::Borrowed("the selected skill deals Fire hit damage"),
            config_option: None,
        },
    ),
    (
        "ColdCanBleed",
        ReadGate {
            state: Cow::Borrowed("the selected skill deals Cold hit damage"),
            config_option: None,
        },
    ),
    (
        "LightningCanBleed",
        ReadGate {
            state: Cow::Borrowed("the selected skill deals Lightning hit damage"),
            config_option: None,
        },
    ),
    // `calc::offence::enemy_mitigation`: read when the selected skill hits with Elemental damage.
    (
        "IgnoreNonNegativeEleRes",
        ReadGate {
            state: Cow::Borrowed("the selected skill hits with Elemental damage"),
            config_option: None,
        },
    ),
    // `calc::effect_views::weapon_hit_chances`: read only when the selected skill lands hits.
    (
        "FreezeOnOpeningBlow",
        ReadGate {
            state: Cow::Borrowed("the selected skill lands hits"),
            config_option: None,
        },
    ),
    // `calc::pool_setup::build_pool_state`: Embrace the Night reserves configured available Nightguard.
    (
        "NightguardProtectsLifeAndES",
        ReadGate {
            state: Cow::Borrowed("available Nightguard is configured"),
            config_option: Some(Cow::Borrowed("availableNightguard")),
        },
    ),
    // `calc::blind::apply_unsight_nearby_blind`: Unsight blinds targets declared near a Marked enemy.
    (
        "EnemiesNearMarkedAreBlinded",
        ReadGate {
            state: Cow::Borrowed("the enemy is declared near another enemy you Marked"),
            config_option: Some(Cow::Borrowed("conditionEnemyNearMarkedEnemy")),
        },
    ),
    // `calc::combat_effects::secondary_targets`: global Ignite spread requires an igniting skill.
    (
        "IgniteSpreadDelay",
        ReadGate {
            state: Cow::Borrowed("the selected skill can inflict Ignite in effective mode"),
            config_option: None,
        },
    ),
    // `calc::ailment_apply::apply_ailment`: Shock stacking applies when the enemy is Shocked.
    (
        "ShockCanStack",
        ReadGate {
            state: Cow::Borrowed("an effective enemy is Shocked"),
            config_option: Some(Cow::Borrowed("conditionEnemyShocked")),
        },
    ),
    (
        "ShockStacksMax",
        ReadGate {
            state: Cow::Borrowed("an effective enemy is Shocked and Shock can stack"),
            config_option: Some(Cow::Borrowed("conditionEnemyShocked")),
        },
    ),
    // `calc::ailment::threshold_application_traced`: read when the selected skill can Ignite.
    (
        "AlwaysIgnite",
        ReadGate {
            state: Cow::Borrowed("the selected skill has Ignite source damage"),
            config_option: None,
        },
    ),
    // `calc::armour_break::apply_fully_broken_effect`: requires Fully Broken Armour on an effective enemy.
    (
        "FullArmourBreakCountsAsFullLife",
        ReadGate {
            state: Cow::Borrowed("an effective, nonimmune enemy has Fully Broken Armour"),
            config_option: Some(Cow::Borrowed("conditionEnemyArmourBroken")),
        },
    ),
    // `calc::skill_mechanics::skill_timings`: Totem and Warcry speeds only
    // apply when the selected skill has a base placement/cast time.
    (
        "TotemPlacementSpeed",
        ReadGate {
            state: Cow::Borrowed("a Totem skill is selected"),
            config_option: None,
        },
    ),
    (
        "WarcrySpeed",
        ReadGate {
            state: Cow::Borrowed("a Warcry skill is selected"),
            config_option: None,
        },
    ),
    // `calc::damage::aggregate_inc_more`: weapon-type damage increases are only
    // queried when the selected skill hits with that weapon class.
    (
        "DaggerDamage",
        ReadGate {
            state: Cow::Borrowed("the selected skill attacks with a Dagger"),
            config_option: None,
        },
    ),
    (
        "QuarterstaffDamage",
        ReadGate {
            state: Cow::Borrowed("the selected skill attacks with a Quarterstaff"),
            config_option: None,
        },
    ),
    (
        "SwordDamage",
        ReadGate {
            state: Cow::Borrowed("the selected skill attacks with a Sword"),
            config_option: None,
        },
    ),
    (
        "AxeDamage",
        ReadGate {
            state: Cow::Borrowed("the selected skill attacks with an Axe"),
            config_option: None,
        },
    ),
    (
        "ClawDamage",
        ReadGate {
            state: Cow::Borrowed("the selected skill attacks with a Claw"),
            config_option: None,
        },
    ),
    (
        "FlailDamage",
        ReadGate {
            state: Cow::Borrowed("the selected skill attacks with a Flail"),
            config_option: None,
        },
    ),
    (
        "MaceDamage",
        ReadGate {
            state: Cow::Borrowed("the selected skill attacks with a Mace"),
            config_option: None,
        },
    ),
    (
        "SpearDamage",
        ReadGate {
            state: Cow::Borrowed("the selected skill attacks with a Spear"),
            config_option: None,
        },
    ),
    (
        "BowDamage",
        ReadGate {
            state: Cow::Borrowed("the selected skill attacks with a Bow"),
            config_option: None,
        },
    ),
    (
        "CrossbowDamage",
        ReadGate {
            state: Cow::Borrowed("the selected skill attacks with a Crossbow"),
            config_option: None,
        },
    ),
    (
        "UnarmedDamage",
        ReadGate {
            state: Cow::Borrowed("the selected skill is an Unarmed attack"),
            config_option: None,
        },
    ),
    // `calc::skill_mechanics::calc_melee_strike_range`: read only for melee attacks.
    (
        "MeleeWeaponRangeMetre",
        ReadGate {
            state: Cow::Borrowed("the selected skill is a weapon Melee attack"),
            config_option: None,
        },
    ),
    (
        "MeleeWeaponRange",
        ReadGate {
            state: Cow::Borrowed("the selected skill is a weapon Melee attack"),
            config_option: None,
        },
    ),
    (
        "UnarmedRangeMetre",
        ReadGate {
            state: Cow::Borrowed("the selected skill is an Unarmed Melee attack"),
            config_option: None,
        },
    ),
    (
        "UnarmedRange",
        ReadGate {
            state: Cow::Borrowed("the selected skill is an Unarmed Melee attack"),
            config_option: None,
        },
    ),
    // `calc::skill_mechanics::projectile_behavior_counts`: read only for
    // projectile skills that can chain from terrain.
    (
        "TerrainChainChance",
        ReadGate {
            state: Cow::Borrowed(
                "the selected skill fires projectiles that can chain from terrain",
            ),
            config_option: None,
        },
    ),
    // `calc::skill_mechanics::calc_detonation_time`: INC/MORE read only when
    // the selected skill has a base detonation fuse time.
    (
        "DetonationTime",
        ReadGate {
            state: Cow::Borrowed("the selected skill has a detonation time"),
            config_option: None,
        },
    ),
    // `calc::action_effects::calculate`: read only when the selected skill has
    // a non-zero BoostedIntimidateChance.
    (
        "BoostedIntimidateEffect",
        ReadGate {
            state: Cow::Borrowed("the selected skill can inflict Boosted Intimidate"),
            config_option: None,
        },
    ),
    // `calc::energy`: read only when a Cast-on-Dodge Meta trigger skill is selected.
    (
        "DodgeRollDistance",
        ReadGate {
            state: Cow::Borrowed("a Cast-on-Dodge Meta trigger skill is selected"),
            config_option: None,
        },
    ),
    // `calc::combat_effects::killing_blow`.
    (
        "OverkillDamageToNearbyPercent",
        ReadGate {
            state: Cow::Borrowed("a non-proxy skill is evaluated in effective mode"),
            config_option: None,
        },
    ),
    (
        "DecayTransferOnKillPercent",
        ReadGate {
            state: Cow::Borrowed("a non-proxy skill is evaluated in effective mode"),
            config_option: None,
        },
    ),
    // `calc::defence::calc_es_recharge` (Waveshaper): read only when ES recharge is active.
    (
        "ManaRegenAppliesToEnergyShieldRecharge",
        ReadGate {
            state: Cow::Borrowed(
                "you have Energy Shield and recharge is enabled (no Zealot's Oath or recharge prohibition)",
            ),
            config_option: None,
        },
    ),
    // `calc::utility::calculate`: read per equipped flask type.
    (
        "ManaRegenAppliesToManaFlaskRecovery",
        ReadGate {
            state: Cow::Borrowed("a Mana Flask is equipped"),
            config_option: None,
        },
    ),
    (
        "FlasksDoNotRecoverLife",
        ReadGate {
            state: Cow::Borrowed("a Life Flask is equipped, or a Mana Flask recovers Life"),
            config_option: None,
        },
    ),
    (
        "LifeFlaskEffectNotRemoved",
        ReadGate {
            state: Cow::Borrowed("a Life Flask is equipped"),
            config_option: None,
        },
    ),
    (
        "BowAttackLifeFlaskConsumePercent",
        ReadGate {
            state: Cow::Borrowed("a Life Flask is equipped"),
            config_option: None,
        },
    ),
    (
        "BowAttackLifeFlaskAddedPhysPercent",
        ReadGate {
            state: Cow::Borrowed("a Life Flask is equipped"),
            config_option: None,
        },
    ),
    // `calc::effect_views::impale_terms` (Dreadfist).
    (
        "CritCannotExtractImpale",
        ReadGate {
            state: Cow::Borrowed("the selected skill hits and can extract Impales"),
            config_option: Some(Cow::Borrowed("multiplierImpalesOnEnemy")),
        },
    ),
    // `calc::perform::apply_facebreaker_unarmed_damage` (Facebreaker).
    (
        "UseFacebreakerItemDamage",
        ReadGate {
            state: Cow::Borrowed("the selected attack is Unarmed"),
            config_option: None,
        },
    ),
    (
        "FacebreakerPhysicalMin",
        ReadGate {
            state: Cow::Borrowed("the selected attack is Unarmed and uses Facebreaker item damage"),
            config_option: None,
        },
    ),
    (
        "FacebreakerPhysicalMax",
        ReadGate {
            state: Cow::Borrowed("the selected attack is Unarmed and uses Facebreaker item damage"),
            config_option: None,
        },
    ),
    (
        "FacebreakerFireMin",
        ReadGate {
            state: Cow::Borrowed("the selected attack is Unarmed and uses Facebreaker item damage"),
            config_option: None,
        },
    ),
    (
        "FacebreakerFireMax",
        ReadGate {
            state: Cow::Borrowed("the selected attack is Unarmed and uses Facebreaker item damage"),
            config_option: None,
        },
    ),
];

pub(crate) fn read_under_a_state(name: &str) -> Option<ReadGate> {
    if let Some(gate) = READ_UNDER_A_STATE
        .iter()
        .find(|(registered, _)| *registered == name)
        .map(|(_, gate)| gate.clone())
    {
        return Some(gate);
    }
    // Flask/charm local modifiers are stored per slot
    // (`LocalUtility:<slot>:<name>`); a gated local reader is registered
    // under its bare name and applies to every slot's copy.
    if let Some(bare) = name
        .strip_prefix("LocalUtility:")
        .and_then(|rest| rest.split(':').next_back())
    {
        return READ_UNDER_A_STATE
            .iter()
            .find(|(registered, _)| *registered == bare)
            .map(|(_, gate)| gate.clone());
    }
    None
}

/// What consumes `name` outside the modifier database, when something does.
pub(crate) fn read_outside_the_database(name: &str) -> Option<&'static str> {
    if matches!(
        name,
        "StrRequirement"
            | "DexRequirement"
            | "IntRequirement"
            | "NoAttributeRequirements"
            | "AttributeRequirementsConverted"
            | "AttributeRequirementsConvertedToStrength"
            | "AttributeRequirementsConvertedToDexterity"
            | "AttributeRequirementsConvertedToIntelligence"
    ) {
        return Some("the item's local attribute requirements (requirement_snapshots)");
    }
    // "increased bonuses gained from Equipped Rings and Amulets": one name
    // per slot.
    if name.starts_with("EffectOfBonusesFrom") {
        return Some(
            "scales the lines of the item in that slot, its gem levels included \
             (item::mirror::slot_bonus_effect_scales)",
        );
    }
    READ_OUTSIDE_THE_DATABASE
        .iter()
        .find(|(outside, _)| *outside == name)
        .map(|(_, consumer)| *consumer)
}

/// These readers inspect passive text, not arbitrary flags of the same name.
pub(crate) fn read_from_build_structure(
    modifier: &Modifier,
    build: &Build,
    data: &BuildData,
) -> Option<&'static str> {
    let (text, reader) = match modifier.name.as_str() {
        "AdditionalRingSlot" => (
            "+1 ring slot",
            "third ring slot availability (skill::resolve::additional_ring_slot_allocated)",
        ),
        "EnableProsperosCoins" => (
            "you can equip up to 2 prospero's coins",
            "Prospero's Coin slots (prospero_coins_unlocked)",
        ),
        "AdditionalWeaponSet" => (
            "gain an additional weapon set",
            "third weapon set availability (additional_weapon_set_unlocked)",
        ),
        "GemlingQuality" => (
            "gem quality grants socketed skills an additional effect",
            "alternate gem quality effects (skill::resolve::gemling_quality_flag)",
        ),
        "LordOfTheWilds" => (
            "you can equip a non-unique sceptre while wielding a talisman",
            "off-hand non-Unique Sceptre alongside a Talisman (lord_of_the_wilds_unlocked)",
        ),
        "ArcaneArchery" => (
            "you can equip a wand while wielding a bow",
            "off-hand Wand alongside a Bow (arcane_archery_unlocked)",
        ),
        _ => return None,
    };
    let origin = modifier.origin.as_ref()?;
    if !matches!(
        origin.source_id.kind,
        pobr_data::source::SourceKind::PassiveNode | pobr_data::source::SourceKind::AscendancyNode
    ) || modifier.mod_type != ModType::Flag
        || modifier.value.as_bool() != Some(true)
        || !modifier.tags.is_empty()
        || !modifier.flags.is_empty()
        || !modifier.keyword_flags.is_empty()
        || !super::skill::resolve::clean_grant_text(origin.raw_text.as_deref()?)
            .trim()
            .eq_ignore_ascii_case(text)
    {
        return None;
    }
    let active = match modifier.name.as_str() {
        "AdditionalRingSlot" => super::skill::resolve::additional_ring_slot_allocated(build, data),
        "EnableProsperosCoins" => super::prospero_coins_unlocked(build, data),
        "AdditionalWeaponSet" => super::additional_weapon_set_unlocked(build, data),
        "GemlingQuality" => super::skill::resolve::gemling_quality_flag(build, data),
        "LordOfTheWilds" => super::lord_of_the_wilds_unlocked(build, data),
        "ArcaneArchery" => super::arcane_archery_unlocked(build, data),
        _ => unreachable!(),
    };
    active.then_some(reader)
}

pobr_calc::define_pass_registry! {
    /// Conditions the orchestration sets from what a build has before the
    /// calculation. One it set for this build is in the calculation's condition
    /// map; one listed here it would have set for another build (another weapon,
    /// a spell instead of an attack), so its absence is not a lead.
    pub enum OrchestrationCondition {
        // `conditions::weapon_type_conditions` and the shield in the off hand.
        UsingMartialWeapon => "UsingMartialWeapon",
        UsingMeleeWeapon => "UsingMeleeWeapon",
        UsingOneHandedMelee => "UsingOneHandedMelee",
        UsingTwoHandedMelee => "UsingTwoHandedMelee",
        DualWielding => "DualWielding",
        UsingShield => "UsingShield",
        UsingFocus => "UsingFocus",
        // `prepare::stage_build_cfg`: empty off hand, main-hand martial grip and
        // the equipped helmet's local defence comparison.
        OffHandIsEmpty => "OffHandIsEmpty",
        UsingOneHandedWeapon => "UsingOneHandedWeapon",
        UsingTwoHandedWeapon => "UsingTwoHandedWeapon",
        HelmetArmourHigherThanEvasion => "HelmetArmourHigherThanEvasion",
        HelmetEvasionHigherThanArmour => "HelmetEvasionHigherThanArmour",
        AllEquippedArmourGrantEnergyShield => "AllEquippedArmourGrantEnergyShield",
        AllEquippedArmourGrantEvasion => "AllEquippedArmourGrantEvasion",
        CrossbowGrenadeSpendsCooldownPerProjectile => "CrossbowGrenadeSpendsCooldownPerProjectile",
        DetonatedByDetonator => "DetonatedByDetonator",
        GroundSurface => "GroundSurface",
        BloodGroundDamage => "BloodGroundDamage",
        // The build config's Heat snapshot is scoped to an eligible selected use.
        ConsumedHeat => "ConsumedHeat",
        // `conditions::combat_conditions`: what using the main skill means.
        HitRecently => "HitRecently",
        HitSpellRecently => "HitSpellRecently",
        AttackedRecently => "AttackedRecently",
        CastSpellRecently => "CastSpellRecently",
        UsedMovementSkillRecently => "UsedMovementSkillRecently",
        UsedMinionSkillRecently => "UsedMinionSkillRecently",
        UsedVaalSkillRecently => "UsedVaalSkillRecently",
        Channelling => "Channelling",
        Shapeshifted => "Shapeshifted",
        BearForm => "BearForm",
        WolfForm => "WolfForm",
        WyvernForm => "WyvernForm",
        HaveTotem => "HaveTotem",
        SummonedTotemRecently => "SummonedTotemRecently",
        // `prepare::stage_build_cfg`: a boss-tier enemy, a Companion skill, a
        // Normal body armour.
        Unique => "Unique",
        RareOrUnique => "RareOrUnique",
        CompanionInPresence => "CompanionInPresence",
        NormalBodyArmourEquipped => "NormalBodyArmourEquipped",
        // `inject::inject_support_gem_counts`: the colour most supports have.
        MostNumerousRedSocketedSupports => "MostNumerousRedSocketedSupports",
        MostNumerousGreenSocketedSupports => "MostNumerousGreenSocketedSupports",
        MostNumerousBlueSocketedSupports => "MostNumerousBlueSocketedSupports",
        MajorityRedSocketedSupports => "MajorityRedSocketedSupports",
        MajorityGreenSocketedSupports => "MajorityGreenSocketedSupports",
        MajorityBlueSocketedSupports => "MajorityBlueSocketedSupports",
        PluralityRedSocketedSupports => "PluralityRedSocketedSupports",
        PluralityGreenSocketedSupports => "PluralityGreenSocketedSupports",
        PluralityBlueSocketedSupports => "PluralityBlueSocketedSupports",
        StolenKalguuranSkill => "StolenKalguuranSkill",
        CreatesBuriedBlades => "CreatesBuriedBlades",
        InvocationSkill => "InvocationSkill",
        GemCorrupted => "GemCorrupted",
        // `inject::inject_skill_debuffs`: any enabled skill inflicts Incision.
        CanInflictIncision => "CanInflictIncision",
        // `inject::inject_enemy`: the config input of the same name.
        DisableEHPGainOnBlock => "DisableEHPGainOnBlock",
    }
}

/// A condition determined from the build or by a calculation pass, rather
/// than a missing input. Share the diagnosis registries with the line ledger.
pub(crate) fn condition_set_from_build(condition: &str, data: &BuildData) -> bool {
    weapon_condition_from_data(condition, data)
        || OrchestrationCondition::contains(condition)
        || pobr_calc::calc::PassCondition::contains(condition)
        // `condition_set_by_a_pass` also recognises the family emitted for
        // enabled buffs/auras, including each Herald's display name.
        || condition.starts_with("AffectedBy")
}

fn weapon_condition_from_data(condition: &str, data: &BuildData) -> bool {
    data.constants
        .weapon_types
        .0
        .iter()
        .any(|row| row.matches_condition(condition))
}

/// The config option that sets `condition`, if one does: its own
/// `condition<condition>` input first, else an option that implies it or
/// whose effect writes `Condition:<X>`. Written on the enemy, that is
/// `Enemy<X>` in the calculation's conditions (and `<X>` as well when the
/// effect has no tags or flags).
pub(crate) fn config_option_setting(catalog: &ConfigCatalog, condition: &str) -> Option<String> {
    let own = format!("condition{condition}");
    if catalog.by_var.contains_key(&own) {
        return Some(own);
    }
    catalog
        .options
        .iter()
        .find(|option| {
            option
                .imply_conditions
                .iter()
                .any(|implied| implied == condition)
                || option
                    .effects
                    .iter()
                    .chain(option.option_effects.values().flatten())
                    .any(|effect| {
                        effect
                            .name
                            .strip_prefix("Condition:")
                            .is_some_and(|written| match effect.target {
                                EffectTarget::Enemy => {
                                    condition.strip_prefix("Enemy") == Some(written)
                                        || (effect.tags.is_empty()
                                            && effect.flags.is_empty()
                                            && written == condition)
                                }
                                EffectTarget::Player | EffectTarget::Minion => written == condition,
                            })
                    })
        })
        .map(|option| option.var.clone())
}

/// The config option that writes `Multiplier:<multiplier>`, or enables the
/// charge count from which it is derived. Direct and per-option effects use
/// the exact multiplier name; derived charge counts share their input mapping
/// with the calculation. Used by the ledger to file zero scaling as config-gated.
pub(crate) fn multiplier_option_setting(
    catalog: &ConfigCatalog,
    multiplier: &str,
) -> Option<String> {
    if matches!(multiplier, "Rage" | "RageEffect") && catalog.by_var.contains_key("multiplierRage")
    {
        return Some("multiplierRage".to_string());
    }
    let wanted = format!("Multiplier:{multiplier}");
    catalog
        .options
        .iter()
        .find(|option| {
            option
                .effects
                .iter()
                .chain(option.option_effects.values().flatten())
                .any(|effect| effect.name == wanted)
        })
        .map(|option| option.var.clone())
        .or_else(|| config_option_setting(catalog, charge_multiplier_use_condition(multiplier)?))
}

/// [`CalculationSession::unset_conditions`] less what the orchestration would
/// have set for another build, each condition once with the modifiers that
/// wait for it and the config option that could set it.
fn group_unset_conditions(session: &CalculationSession, data: &BuildData) -> Vec<UnsetCondition> {
    let mut conditions: Vec<UnsetCondition> = Vec::new();
    for (condition, modifier) in session.unset_conditions() {
        if OrchestrationCondition::contains(condition)
            || weapon_condition_from_data(condition, data)
        {
            continue;
        }
        // Ordered by condition, so its modifiers arrive together.
        if let Some(last) = conditions
            .last_mut()
            .filter(|last| last.condition == condition)
        {
            last.modifiers.push(ModifierRef::of(modifier));
            continue;
        }
        conditions.push(UnsetCondition {
            condition: condition.to_string(),
            config_option: data
                .config_catalog
                .as_deref()
                .and_then(|catalog| config_option_setting(catalog, condition)),
            flagged: session.mod_db().has_name(&format!("Condition:{condition}")),
            modifiers: vec![ModifierRef::of(modifier)],
        });
    }
    // What nothing sets first. The sort is stable: by name within each part.
    conditions.sort_by_key(|entry| entry.config_option.is_some());
    conditions
}

/// Calculates `build` like [`calculate_with_data_session`](super::calculate_with_data_session)
/// and reports its dropped inputs. It tracks every modifier read and records
/// every stat mapping, so it costs more than a plain calculation: use it to
/// investigate a build, not on a hot path.
pub fn diagnose(
    build: &Build,
    data: &BuildData,
    options: &DataOrchestratorOptions,
) -> Result<Diagnosis, BuildError> {
    let options = DataOrchestratorOptions {
        stat_map_mode: StatMapMode::Compare,
        ..options.clone()
    };
    let mut context = CalculationContext::new(data, &options);
    context.track_reads = true;
    let view = super::prepared_build_view(build, data, &options);
    let session = super::calculate_with_prepared_view(build, &view, data, &options, &mut context)?;
    let third_locked = build.weapon_set == crate::build::WeaponSet::Third
        && !super::additional_weapon_set_unlocked(build, data);
    if third_locked {
        for slot in [super::EquipmentSlot::Weapon1, super::EquipmentSlot::Weapon2] {
            if let Some(item) = build.items.get(&slot) {
                ReceivedLine::note_item(
                    &mut context.received_lines,
                    slot.id(),
                    item,
                    LineFate::LeftOut("requires Manifold Master (Gain an additional Weapon Set)"),
                );
            }
        }
    }
    if let Some(item) = build.items.get(&super::EquipmentSlot::Ring3)
        && !view.items.contains_key(&super::EquipmentSlot::Ring3)
    {
        ReceivedLine::note_item(
            &mut context.received_lines,
            super::EquipmentSlot::Ring3.id(),
            item,
            LineFate::LeftOut("requires an additional ring slot (+1 Ring Slot)"),
        );
    }
    // Locked coin slots are removed before source injection. Preserve their
    // imported lines in the ledger even though no modifier reached the parser.
    for slot in [super::EquipmentSlot::Coin1, super::EquipmentSlot::Coin2] {
        if let Some(item) = build.items.get(&slot)
            && !view.items.contains_key(&slot)
        {
            let reason = if super::prospero_coins_unlocked(build, data) {
                "slot requires a Prospero's Coin"
            } else {
                "requires Prospero's Blade"
            };
            ReceivedLine::note_item(
                &mut context.received_lines,
                slot.id(),
                item,
                LineFate::LeftOut(reason),
            );
        }
    }
    if !third_locked
        && let Some(offhand) = build.items.get(&super::EquipmentSlot::Weapon2)
        && !view.items.contains_key(&super::EquipmentSlot::Weapon2)
        && let Some(reason) = super::weapon2_talisman_sceptre_gate(build, data)
            .or_else(|| super::weapon2_bow_wand_gate(build, data))
    {
        ReceivedLine::note_item(
            &mut context.received_lines,
            super::EquipmentSlot::Weapon2.id(),
            offhand,
            LineFate::LeftOut(reason),
        );
    }
    let ring3_unlocked = super::additional_ring_slot_allocated(build, data);
    for (slot, reason) in super::disabled_equipment_slots(build) {
        if slot == super::EquipmentSlot::Ring3 && !ring3_unlocked {
            continue;
        }
        if let Some(item) = build.items.get(&slot)
            && !view.items.contains_key(&slot)
        {
            ReceivedLine::note_item(
                &mut context.received_lines,
                slot.id(),
                item,
                LineFate::LeftOut(reason),
            );
        }
    }
    let reads = session.modifier_reads();
    let variables = session.read_variables();
    let memo = super::SelectionMemo::with_affinity_options(
        data,
        options.affinities,
        &options.affinity_stacks,
    );
    let scope = memo.scoped_to(&view);
    let main_event = super::events::main_event_in_scope(scope, &session);
    scope.resolve_grip(&options)?;
    let skills = super::skill::resolve::skill_summaries(scope);

    let mut unmapped_stats: Vec<UnmappedStat> = context
        .compare_records
        .iter()
        .filter(|record| record.classification == "unsupported")
        .map(|record| UnmappedStat {
            stat: record.stat.clone(),
            owner: record.label.clone(),
            reason: record.detail.trim_prefix("unsupported:").to_string(),
        })
        .collect();
    if session.mod_db().has_name("Packleader") {
        unmapped_stats.push(UnmappedStat {
            stat: "can_have_unlimited_pack_companions".into(),
            owner: "Packleader".into(),
            reason: "Packleader scales damage, but the shared Pack Companion limit is not modelled"
                .into(),
        });
    }
    unmapped_stats.sort_unstable_by(|a, b| {
        (&a.owner, &a.stat, &a.reason).cmp(&(&b.owner, &b.stat, &b.reason))
    });
    unmapped_stats.dedup();
    let mut unknown_stats: Vec<(String, String)> = context
        .compare_records
        .iter()
        .filter(|record| record.classification == "unknown")
        .map(|record| (record.label.clone(), record.stat.clone()))
        .collect();
    unknown_stats.sort_unstable();
    unknown_stats.dedup();

    // A condition or multiplier modifier is consumed through the config's
    // maps, not by a query: it is used when some stored modifier depends on
    // it or a calculation stage asks for it.
    let referenced = session.referenced_variables();
    let depended_on = |name: &str| {
        if let Some(variable) = name.strip_prefix("Condition:") {
            referenced.contains(variable) || variables.conditions.contains(variable)
        } else if let Some(variable) = name.strip_prefix("Multiplier:") {
            referenced.contains(variable) || variables.multipliers.contains(variable)
        } else {
            false
        }
    };
    let unread_modifiers = session
        .unread_modifiers()
        .into_iter()
        .filter(|modifier| read_outside_the_database(modifier.name.as_str()).is_none())
        .filter(|modifier| read_from_build_structure(modifier, build, data).is_none())
        .filter(|modifier| read_under_a_state(modifier.name.as_str()).is_none())
        .filter(|modifier| !depended_on(modifier.name.as_str()))
        .map(ModifierRef::of)
        .collect();
    let unprovided_multipliers = session
        .unprovided_multipliers()
        .into_iter()
        .map(|(variable, modifier)| (variable.to_string(), ModifierRef::of(modifier)))
        .collect();
    let unset_conditions = group_unset_conditions(&session, data);

    Ok(Diagnosis {
        main_skill: super::skill::resolve::main_skill_summary(scope),
        main_event,
        skills,
        read_names: session
            .read_modifier_names()
            .iter()
            .map(|name| name.as_str().to_string())
            .collect(),
        unparsed_lines: session.unsupported_modifier_texts().to_vec(),
        unmapped_stats,
        unknown_stats,
        unread_modifiers,
        unprovided_multipliers,
        unset_conditions,
        reads,
        variables,
        received_lines: std::mem::take(&mut context.received_lines),
        jewel_holders: view
            .jewels
            .iter()
            .map(|(_, item)| item.base.to_string())
            .collect(),
        session,
    })
}

#[cfg(test)]
mod orchestration_condition_tests {
    use std::collections::HashSet;

    use super::OrchestrationCondition;

    #[test]
    fn orchestration_conditions_are_unique_and_round_trip() {
        let mut seen = HashSet::new();
        for &cond in OrchestrationCondition::ALL {
            assert!(
                seen.insert(cond.as_str()),
                "duplicate OrchestrationCondition name: {}",
                cond.as_str()
            );
            assert_eq!(OrchestrationCondition::from_name(cond.as_str()), Some(cond));
            assert!(OrchestrationCondition::contains(cond.as_str()));
        }
        assert_eq!(
            OrchestrationCondition::from_name("UnknownOrchestrationCondition"),
            None
        );
    }
}
