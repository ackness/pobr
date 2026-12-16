//! Config consumption for [`calculate_with_data`](crate::calculate_with_data).
//!
//! [`resolve_config`] is the **single entry point** `calculate_with_data` uses to
//! consume build config:
//! - The interpreter applies PoBR calculation options to `build.config.raw_inputs`,
//!   alongside any compatibility entries loaded from `overlay/config_options.json`.
//! - Imported `BuildConfig` fields provide fallback for options without a loaded definition.
//! - In both paths, explicit booleans for charge use, elemental exposure and elemental
//!   ailments override imported conditions. Absent inputs retain existing fallback behavior.
//!
//! ## Channel semantics
//!
//! - **conditions / multipliers**: imported `build.config` fields overlaid with interpreter
//!   output (including count-type / implyCond / unprefixed entries, see
//!   [`merge_conditions`] / [`merge_multipliers`]).
//! - **enemy condition bridge**: vendor puts `conditionEnemy<X>` into the enemy bucket
//!   as `Condition:<X>` (ConfigOptions.lua:1694/1769/1789/1833 enemyModList:NewMod);
//!   pobr's mod_parser models "against <X> enemies" as the cfg condition `Enemy<X>`,
//!   so this bridges the enemy-bucket FLAG back to the `Enemy<X>` condition.
//! - **quest rewards**: go through the text channel (`global_modifier_texts`) — the
//!   interpreter's declarative quest mods follow vendor spelling (`Life`/`Str`/`ColdResist`),
//!   which hasn't been unified with the parser's namespace (`MaximumLife`/`Strength`/`ColdResistance`)
//!   yet; switching now would split the same stat under two names.
//! - **scalars**: explicit `enemyIsBoss` and `resistancePenalty` use
//!   [`enemy_tier_from_config`] and [`campaign_progress_from_config`].
//!   Omitted inputs preserve the existing tier and campaign fallbacks.

use std::collections::HashMap;

use pobr_calc::model::modifier::Modifier;
use pobr_data::modifier::ModType;
use pobr_gamedata::domains::config_options::owned_config_options_for_rules;
use pobr_gamedata::ruleset::ConfigCatalog;
use pobr_rules::rules::config_interpreter::{ConfigInputValue, ConfigOutcome, interpret};

use crate::build::Build;
use crate::build_config::BuildConfig;
use crate::handlers::{campaign_progress_from_config, enemy_tier_from_config, shared_registry};

/// Explicit raw booleans whose legacy conditions must not defeat a current edit.
/// False charge-use / elemental-ailment inputs emit no interpreter FLAG, so
/// they need an authoritative override after bridging imported conditions.
///
/// Exposure still uses the orchestrator's stage 5b `apply_enemy_exposure`: the
/// interpreter's enemy numeric mod has a `CanApply<X>Exposure` actor tag, but its
/// player-side snapshot is not wired up. Retire the three exposure mappings when
/// that channel is activated, or exposure will be counted twice.
const EXPLICIT_BOOLEAN_CONDITIONS: &[(&str, &str)] = &[
    ("companionInPresence", "CompanionInPresence"),
    ("conditionActiveBlockedRecently", "ActiveBlockedRecently"),
    ("conditionBeenHitRecently", "BeenHitRecently"),
    (
        "conditionHitBySpellDamageRecently",
        "HitBySpellDamageRecently",
    ),
    ("conditionBeenSavageHitRecently", "BeenSavageHitRecently"),
    (
        "conditionTakenFireDamageFromEnemyHitRecently",
        "TakenFireDamageFromEnemyHitRecently",
    ),
    (
        "conditionHitByColdDamageRecently",
        "HitByColdDamageRecently",
    ),
    (
        "conditionHitByFireDamageRecently",
        "HitByFireDamageRecently",
    ),
    (
        "conditionHitByLightningDamageRecently",
        "HitByLightningDamageRecently",
    ),
    ("conditionStunnedRecently", "StunnedRecently"),
    ("conditionMinionsDiedRecently", "MinionsDiedRecently"),
    ("conditionShapeshifted", "Shapeshifted"),
    ("conditionMoving", "Moving"),
    ("conditionFullMana", "FullMana"),
    ("conditionHasColdInfusion", "HasColdInfusion"),
    ("conditionHasFireInfusion", "HasFireInfusion"),
    ("conditionHasLightningInfusion", "HasLightningInfusion"),
    ("arcLightningInfused", "ArcLightningInfused"),
    ("flameWallAddedDamage", "FlameWallAddedDamage"),
    // Buff assembly reads the infusion before the tagged FLAG could be applied.
    ("flameWallInfused", "FlameWallInfused"),
    ("conditionFrozenEnemyRecently", "FrozenEnemyRecently"),
    ("conditionBeiraIgniteActive", "BeiraIgniteActive"),
    ("conditionOnConsecratedGround", "OnConsecratedGround"),
    ("conditionAncestrallyBoosted", "AncestrallyBoosted"),
    ("conditionAncestralCryActive", "AncestralCryActive"),
    ("usePowerCharges", "UsePowerCharges"),
    ("useFrenzyCharges", "UseFrenzyCharges"),
    ("useEnduranceCharges", "UseEnduranceCharges"),
    ("conditionEnemyFireExposure", "EnemyFireExposure"),
    ("conditionEnemyColdExposure", "EnemyColdExposure"),
    ("conditionEnemyLightningExposure", "EnemyLightningExposure"),
    ("conditionEnemyArmourBroken", "EnemyArmourBroken"),
    ("conditionHitsAlwaysHeavyStun", "AlwaysHeavyStunning"),
    ("conditionEnemyIgnited", "EnemyIgnited"),
    ("conditionEnemyHasOpenWeakness", "EnemyHasOpenWeakness"),
    ("conditionEnemyBurning", "EnemyBurning"),
    ("conditionEnemyPoisoned", "EnemyPoisoned"),
    ("conditionEnemyChilled", "EnemyChilled"),
    ("conditionEnemyFrozen", "EnemyFrozen"),
    ("conditionEnemyShocked", "EnemyShocked"),
    ("conditionEnemyElectrocuted", "EnemyElectrocuted"),
    (
        "conditionEnemyParalysedByNeurotoxin",
        "EnemyParalysedByNeurotoxin",
    ),
    (
        "conditionSelectedOfferingCreatedRecently",
        "SelectedOfferingCreatedRecently",
    ),
    ("parryActive", "ParryActive"),
    ("conditionSkillIsBoosted", "Boosted"),
    ("conditionAmbushingSkill", "AmbushingSkill"),
    ("conditionUsedFromReadyStance", "UsedFromReadyStance"),
    ("conditionUsedLifeFlaskRecently", "UsedLifeFlaskRecently"),
    (
        "conditionNextAttackAfterHeavyStunningRareOrUnique",
        "NextAttackAfterHeavyStunningRareOrUnique",
    ),
    (
        "conditionHitOnLowLifePast8Seconds",
        "HitOnLowLifePast8Seconds",
    ),
    (
        "conditionBoostedKillingBlowPast8Seconds",
        "BoostedKillingBlowPast8Seconds",
    ),
    ("conditionJustUsedManaFlask", "JustUsedManaFlask"),
    ("conditionConsumedHeat", "ConsumedHeat"),
    ("conditionHitByThisEnemyRecently", "HitByThisEnemyRecently"),
    ("conditionEnemyInYourStorm", "EnemyInYourStorm"),
    ("conditionEnemyHighAlert", "EnemyHighAlert"),
    (
        "conditionCollectedRemnantRecently",
        "CollectedRemnantRecently",
    ),
    (
        "conditionReachedLowLifePast20Seconds",
        "ReachedLowLifePast20Seconds",
    ),
    ("conditionEmpowered", "Empowered"),
    (
        "conditionUsedReadyStanceSkillRecently",
        "UsedReadyStanceSkillRecently",
    ),
    ("conditionInStealth", "InStealth"),
    (
        "conditionInflictedDamagingAilmentPast8Seconds",
        "InflictedDamagingAilmentPast8Seconds",
    ),
    (
        "conditionExtractedImpalePast8Seconds",
        "ExtractedImpalePast8Seconds",
    ),
    ("conditionStealthBrokenRecently", "StealthBrokenRecently"),
    (
        "conditionImmobilisedThisEnemyRecently",
        "ImmobilisedThisEnemyRecently",
    ),
    ("conditionKillingBlowIsCritical", "KillingBlowIsCritical"),
    ("conditionRageOnHitFilledRage", "RageOnHitFilledRage"),
    ("conditionGainedRageRecently", "GainedRageRecently"),
    (
        "conditionUsedGlorySkillPast20Seconds",
        "UsedGlorySkillPast20Seconds",
    ),
    (
        "conditionNoPowerChargeLossRecently",
        "NoPowerChargeLossRecently",
    ),
    ("conditionCursedEnemyRecently", "CursedEnemyRecently"),
    ("conditionOnCursedGround", "OnCursedGround"),
    (
        "conditionFrozenEnemyPast8Seconds",
        "FrozenEnemyPast8Seconds",
    ),
    ("conditionDeflectedHitRecently", "DeflectedHitRecently"),
    ("conditionCulledEnemyRecently", "CulledEnemyRecently"),
    (
        "conditionSpentFullManaPast8Seconds",
        "SpentFullManaPast8Seconds",
    ),
    (
        "conditionStoppedSprintingAfter4SecondsRecently",
        "StoppedSprintingAfter4SecondsRecently",
    ),
    ("conditionAttacking", "Attacking"),
    (
        "conditionNextSpellIgnoresUpfrontCosts",
        "NextSpellIgnoresUpfrontCosts",
    ),
    (
        "conditionEnemyBecameUnpinnedRecently",
        "EnemyBecameUnpinnedRecently",
    ),
];

/// The enemy conditions for the five PoE2 elemental ailment types.
pub(crate) const ENEMY_ELEMENTAL_AILMENT_CONDITIONS: [&str; 5] = [
    "EnemyIgnited",
    "EnemyChilled",
    "EnemyFrozen",
    "EnemyShocked",
    "EnemyElectrocuted",
];

/// The config consumption view for `calculate_with_data`.
#[derive(Default)]
pub(crate) struct ResolvedConfig {
    /// A copy of [`BuildConfig`] with conditions / multipliers / campaign_progress /
    /// enemy_tier resolved via the primary path (programmatically-set fields are kept
    /// as-is — the primary path only overrides a field when `raw_inputs` has a
    /// corresponding input).
    pub config: BuildConfig,
    /// Player modifiers produced by the interpreter (`SourceKind::Config` attribution;
    /// excludes quest entries, see module doc §3-⑤). Combat-gated entries (the
    /// `Condition:Combat` tag) are naturally inert when `mode_combat=false` (D5).
    pub player_mods: Vec<Modifier>,
    /// Enemy modifiers produced by the interpreter (`SourceKind::EnemyConfig` attribution):
    /// - FLAG: actor-ized enemy condition entries (carrying a `Condition:Effective` tag);
    /// - numeric: BASE values for enemy resistance, block, physical damage reduction,
    ///   SelfCritChance and ailment stack counts.
    pub enemy_mods: Vec<Modifier>,
    /// The build's custom modifiers: one modifier a line, colour codes stripped
    /// by the interpreter. The calculation stores the lines a rule parses whole,
    /// reads gem level and quality bonuses where gem levels are settled, and
    /// records the rest as unsupported (`Config: <line>`).
    /// Empty when the catalog is missing (the legacy path never consumed customMods).
    pub custom_mod_lines: Vec<String>,
}

fn resolve_volatility_inputs(config: &mut BuildConfig) {
    // Explicit Volatility event controls override stale native/imported state,
    // including false, zero and invalid input. Absence preserves native inputs.
    for (input, multiplier) in [
        (
            "volatilityExplosionQuantity",
            pobr_calc::calc::volatility_events::QUANTITY,
        ),
        (
            "volatilityExplosionsPerSecond",
            pobr_calc::calc::volatility_events::RATE,
        ),
    ] {
        if let Some(value) = config.raw_inputs.values.get(input) {
            let number = match value {
                ConfigInputValue::Number(n) => *n,
                ConfigInputValue::Text(text) => text.parse::<f64>().unwrap_or(0.0),
                ConfigInputValue::Bool(_) => 0.0,
            };
            config.multipliers.insert(
                multiplier.into(),
                if number.is_finite() && number >= 0.0 {
                    number
                } else {
                    0.0
                },
            );
        }
    }
}

/// Returns `global_modifier_texts` with lines belonging to 1.0-retired quest
/// inputs filtered out when `poe_1_0` is enabled.
pub(crate) fn effective_global_modifier_texts(
    config: &crate::BuildConfig,
    poe_1_0: bool,
) -> Vec<String> {
    if !poe_1_0 {
        return config.global_modifier_texts.clone();
    }
    let mut retired: Vec<&str> = pobr_gamedata::domains::config_options::RETIRED_1_0_QUEST_VARS
        .iter()
        .filter_map(|var| config.raw_inputs.values.get(*var))
        .filter_map(|value| match value {
            ConfigInputValue::Text(text) => Some(crate::xml_build::quest_reward_lines(text)),
            _ => None,
        })
        .flatten()
        .collect();
    if retired.is_empty() {
        return config.global_modifier_texts.clone();
    }
    config
        .global_modifier_texts
        .iter()
        .filter(|line| {
            if let Some(pos) = retired.iter().position(|r| *r == line.as_str()) {
                retired.swap_remove(pos);
                false
            } else {
                true
            }
        })
        .cloned()
        .collect()
}

/// Resolves the consumption view of build config (see module doc for details).
#[cfg(any(test, feature = "test-real-data"))]
pub(crate) fn resolve_config(build: &Build, catalog: Option<&ConfigCatalog>) -> ResolvedConfig {
    resolve_config_with_rules(build, catalog, false)
}

/// Resolves the consumption view of build config for the active ruleset.
pub(crate) fn resolve_config_with_rules(
    build: &Build,
    catalog: Option<&ConfigCatalog>,
    poe_1_0: bool,
) -> ResolvedConfig {
    let mut config = build.config.clone();
    // Mirror `xml_build::apply_fallback_config_input`: every numeric
    // `multiplier<X>` raw input updates `config.multipliers[X]` so materialized
    // JSON requests (without `pob_code`) and `config_inputs` edits on top of an
    // imported build agree with direct XML calculation.
    for (key, value) in &config.raw_inputs.values {
        if let Some(var) = key.strip_prefix("multiplier")
            && !var.is_empty()
            && var != "CursesOnSelf"
            && let ConfigInputValue::Number(number) = value
        {
            config.multipliers.insert(var.to_string(), *number);
        }
    }
    config.global_modifier_texts = effective_global_modifier_texts(&build.config, poe_1_0);
    apply_remnant_inputs(&mut config);
    resolve_volatility_inputs(&mut config);
    // One arrow selection across native, XML and JSON callers. Explicit off,
    // false or invalid values retire an imported selection; absence preserves it.
    if let Some(value) = config.raw_inputs.values.get("cadiroArrow") {
        let selected = match value {
            ConfigInputValue::Number(n) => *n,
            ConfigInputValue::Text(text) => text.parse::<f64>().unwrap_or(0.0),
            ConfigInputValue::Bool(_) => 0.0,
        };
        config.multipliers.insert(
            pobr_calc::calc::cadiro_arrows::SELECTION.into(),
            if selected.is_finite() && (0.0..=6.0).contains(&selected) && selected.fract() == 0.0 {
                selected
            } else {
                0.0
            },
        );
    }
    // Explicit stage controls feed the same multipliers as the native API.
    // Raw inputs also survive XML export; unset inputs retain engine defaults.
    for (input, multiplier) in [
        ("energyIncomingHitRate", "EnergyIncomingHitRate"),
        ("energyMinionDeathsPerSecond", "EnergyMinionDeathsPerSecond"),
        ("energyMinionPower", "EnergyMinionPower"),
        ("energyDodgeRollsPerSecond", "EnergyDodgeRollsPerSecond"),
        (
            "energyInvocationUsesPerSecond",
            "EnergyInvocationUsesPerSecond",
        ),
        ("enemyKillsPerSecond", "EnemyKillsPerSecond"),
        ("olrothGuard", "OlrothGuard"),
        ("multiplierCursesOnSelf", "CurseOnSelf"),
        // Sacrifice of Blood (keystone_tecrods_brutality) uses the explicit
        // four-second history, including edits that clear an imported count.
        ("multiplierLifeSpentRecently", "LifeSpentRecently"),
        ("skillFlameblastStages", "FlameblastStage"),
        ("skillChannelStages", "ChannelStages"),
        ("skillIncinerateStages", "IncinerateStage"),
    ] {
        if let Some(ConfigInputValue::Number(value)) = config.raw_inputs.values.get(input)
            && value.is_finite()
            && *value >= 0.0
        {
            config.multipliers.insert(multiplier.into(), *value);
        }
    }

    // The enemy attack / cast time for EHPSurvivalTime: only an explicit
    // input, as for the Energy fallback below. The game defines no default
    // enemy attack time; the 700 ms placeholder in exported build codes is the
    // exporter's assumption, so it is not used.
    if let Some(ConfigInputValue::Number(ms)) = config.raw_inputs.values.get("enemySpeed")
        && ms.is_finite()
        && *ms >= 0.0
    {
        config
            .multipliers
            .insert(pobr_calc::calc::ehp::ENEMY_ACTION_TIME.into(), *ms);
    }

    if !config.multipliers.contains_key("EnergyIncomingHitRate")
        && let Some(ConfigInputValue::Number(ms)) = config.raw_inputs.values.get("enemySpeed")
        && ms.is_finite()
        && *ms >= 0.0
    {
        config.multipliers.insert(
            "EnergyIncomingHitRate".into(),
            if *ms > 0.0 { 1000.0 / ms } else { 0.0 },
        );
    }

    // Explicit attack timing is also available to JSON `config_inputs`
    // callers, which write raw inputs rather than the XML-derived fields.
    // Retain invalid numbers so the readiness check rejects them instead of
    // silently reusing a previously imported ready state.
    if let Some(ConfigInputValue::Number(seconds)) = config
        .raw_inputs
        .values
        .get("multiplierAncestralBoostElapsedSeconds")
    {
        config
            .multipliers
            .insert("AncestralBoostElapsedSeconds".into(), *seconds);
    }

    let definitions = match catalog {
        Some(catalog) => catalog.options.as_slice(),
        None => owned_config_options_for_rules(poe_1_0),
    };

    // This default needs skill information, unavailable to the generic
    // interpreter. prepare selects it only when an enabled skill creates a
    // companion. An explicit snapshot (including false) still takes priority.
    let mut inputs = build.config.raw_inputs.clone();
    inputs
        .values
        .entry("companionInPresence".into())
        .or_insert(ConfigInputValue::Bool(false));
    let outcome = interpret(definitions, &inputs, &shared_registry());

    merge_conditions(&mut config.conditions, &outcome);
    merge_multipliers(&mut config.multipliers, &outcome);
    apply_remnant_inputs(&mut config);
    resolve_volatility_inputs(&mut config);
    bridge_enemy_conditions(&mut config.conditions, &outcome);
    bridge_combat_player_conditions(&mut config.conditions, &outcome);
    apply_explicit_boolean_conditions(&mut config.conditions, build);
    reassert_configured_enemy_ailments(&mut config.conditions, &outcome);

    // Scalar wrapping (only overrides on explicit input; omitted = keep the existing
    // fallback chain, see module doc).
    if build.config.raw_inputs.values.contains_key("enemyIsBoss") {
        let tier = enemy_tier_from_config(&outcome);
        if catalog.is_some() || tier.is_some() {
            config.enemy_tier = tier;
        }
    }
    if catalog.is_some()
        && build
            .config
            .raw_inputs
            .values
            .contains_key("resistancePenalty")
    {
        config.campaign_progress = campaign_progress_from_config(&outcome);
    }

    // quest entries still go through the legacy text channel (§3-⑤): excluded from
    // modifier injection to avoid double-counting with `global_modifier_texts`.
    let mut player_mods: Vec<Modifier> = outcome
        .player_mods
        .iter()
        .filter(|m| !is_quest_mod(m))
        .cloned()
        .collect();
    // Minions are assembled later from MinionModifier payloads. Forward every
    // minion config effect through that channel, retaining its attribution.
    player_mods.extend(outcome.minion_mods.iter().map(|modifier| {
        let mut wrapped = Modifier::new(
            "MinionModifier",
            ModType::List,
            pobr_calc::ModValue::NestedMods(vec![modifier.clone()]),
        );
        wrapped.origin = modifier.origin.clone();
        wrapped.source = modifier.source.clone();
        wrapped
    }));
    let enemy_mods = outcome.enemy_mods.clone();

    ResolvedConfig {
        config,
        player_mods,
        enemy_mods,
        custom_mod_lines: outcome.custom_mod_lines.clone(),
    }
}

/// Merges interpreter conditions onto imported `BuildConfig` conditions (including
/// count-type entries' `>0` condition, implyCond expansion, and non-`condition`-prefixed
/// entries).
///
/// implyCond semantics: vendor bakes the calc-side implication **directly into each
/// entry's apply** (e.g. conditionCritRecently also does NewMod
/// SkillCritRecently / CritInPast8Sec, ConfigOptions.lua:1130-1134 — that shape is
/// already carried by the player_mods injection, Combat-gated); the `implyCondList`
/// metadata itself only drives visibility on vendor's config page
/// (ConfigTab.lua:91-109). Writing the imply expansion into cfg.conditions here is
/// pobr's compatibility channel (matching "bare condition goes straight into cfg"
/// semantics, for mod_parser's Condition tag mods to consume); it doesn't override
/// an explicit value (interpreter's `or_insert` semantics).
fn merge_conditions(conditions: &mut HashMap<String, bool>, outcome: &ConfigOutcome) {
    for (var, enabled) in &outcome.conditions {
        conditions.insert(var.clone(), *enabled);
    }
}

/// Merges multipliers (fully, from commit ② on): same semantics as
/// [`merge_conditions`] — the net-new overrides are count entries turned numeric
/// (Multiplier:StationarySeconds etc.; matching vendor
/// ConfigOptions.lua:120-127's conditionStationary
/// `NewMod("Multiplier:StationarySeconds", BASE, val)` shape).
fn merge_multipliers(multipliers: &mut HashMap<String, f64>, outcome: &ConfigOutcome) {
    for (var, value) in &outcome.multipliers {
        multipliers.insert(var.clone(), *value);
    }
}

/// Bridges the enemy-bucket FLAG `Condition:<X>` back to the cfg condition `Enemy<X>`
/// (see module doc). `or_insert` doesn't override an explicit value (an XML
/// `boolean="false"` is simply not active on the interpreter side already).
///
/// Additional **unprefixed** bridge: an enemy-side numeric mod's `Condition` tag looks
/// up the cfg condition by the enemy's own state name (no Enemy prefix) — the same
/// convention as the curse domain (`stat_map_engine::map_curse_stat`'s doc: "var is the
/// enemy's own state, no Enemy prefix"; the vendor equivalent is a mod inside enemyDB
/// whose Condition tag looks up enemyDB's own conditions). Under pobr's single
/// condition namespace we can't blindly strip the prefix from everything
/// (`Condition:Chilled` would pollute the player-side `Chilled`), so only vars that are
/// **actually referenced by an enemy-side numeric mod tag** get the unprefixed condition
/// set as well (the catalog's current reference set is the
/// `ApplyCriticalWeakness`/`OnProfaneGround`/`<Ailment>Config` family, all enemy-exclusive
/// names with no player namespace collision). Example chain (vendor
/// ConfigOptions.lua:1889-1894): `conditionEnemyCriticalWeakness` → enemy FLAG
/// `Condition:ApplyCriticalWeakness`, stacked with `enemyCriticalWeaknessStacks`
/// (placeholder 20) → enemy `SelfCritChance BASE 10` {Condition:ApplyCriticalWeakness}
/// — once the unprefixed condition is set, this mod is picked up in crit aggregation
/// (the enemy-side SelfCritChance feeding into crit chance base material around
/// CalcOffence.lua:3677).
fn bridge_enemy_conditions(conditions: &mut HashMap<String, bool>, outcome: &ConfigOutcome) {
    use pobr_calc::ModTag;
    use std::collections::HashSet;

    // The set of vars referenced by enemy-side numeric mods' Condition tags (same actor; cross-actor tags aren't this semantic).
    let referenced: HashSet<&str> = outcome
        .enemy_mods
        .iter()
        .filter(|m| m.mod_type != ModType::Flag)
        .flat_map(|m| m.tags.iter())
        .filter_map(|tag| match tag {
            ModTag::Condition {
                var, actor: None, ..
            } => Some(var.as_str()),
            _ => None,
        })
        .collect();
    for modifier in &outcome.enemy_mods {
        if modifier.mod_type != ModType::Flag {
            continue;
        }
        let Some(var) = modifier.name.as_str().strip_prefix("Condition:") else {
            continue;
        };
        let enabled = matches!(modifier.value, pobr_calc::ModValue::Bool(true));
        conditions.entry(format!("Enemy{var}")).or_insert(enabled);
        if referenced.contains(var) {
            conditions.entry(var.to_string()).or_insert(enabled);
        }
    }
}

/// Bridges player-bucket **Combat-gated** `Condition:<X>` FLAGs to cfg conditions.
///
/// The interpreter's bare-effect backfill (config_interpreter's `apply_effect`) only
/// accepts entries with **no tags**; main config effects like
/// `Condition:CritRecently`/`Condition:UsingCharm` carry a `{type=condition, var=Combat}`
/// tag (vendor ConfigOptions's Combat-gating shape, where `Condition:Combat` ≡ buffMode
/// "EFFECTIVE" → mode_combat, CalcSetup.lua:583-597 — this orchestration path always
/// sets mode_combat=true). Once these land in player_mods there's no cfg consumer for
/// them (`Modifier::matches`'s Condition tag lookup only checks cfg.conditions), which
/// makes the same-named imply condition (CritInPast8Sec) active while the **main
/// condition itself** (CritRecently) stays inactive. This bridge sets any player FLAG
/// `Condition:<X>` whose tags are entirely `Condition:Combat` (not negated, no actor)
/// into cfg as well (`or_insert` doesn't override an explicit value).
fn bridge_combat_player_conditions(
    conditions: &mut HashMap<String, bool>,
    outcome: &ConfigOutcome,
) {
    use pobr_calc::ModTag;
    for modifier in &outcome.player_mods {
        if modifier.mod_type != ModType::Flag {
            continue;
        }
        let Some(var) = modifier.name.as_str().strip_prefix("Condition:") else {
            continue;
        };
        let combat_gated_only = !modifier.tags.is_empty()
            && modifier.tags.iter().all(|tag| {
                matches!(
                    tag,
                    ModTag::Condition {
                        var,
                        negated: false,
                        actor: None,
                    } if var == "Combat"
                )
            });
        if !combat_gated_only {
            continue;
        }
        let enabled = matches!(modifier.value, pobr_calc::ModValue::Bool(true));
        conditions.entry(var.to_string()).or_insert(enabled);
    }
}

/// Applies the bounded raw boolean authority after interpreter merges and bridges.
/// Checkboxes also accept numeric values in the interpreter. Keep the original
/// raw values intact so resolving a calculation never edits the saved build.
fn apply_explicit_boolean_conditions(conditions: &mut HashMap<String, bool>, build: &Build) {
    // Finality is a checkbox snapshot: explicit off/invalid inputs retire
    // imported state just like false; only the boolean true enables it.
    if let Some(value) = build.config.raw_inputs.values.get("conditionFinality") {
        conditions.insert(
            "Finality".into(),
            matches!(value, ConfigInputValue::Bool(true)),
        );
    }
    for (input_name, cond_var) in EXPLICIT_BOOLEAN_CONDITIONS {
        let enabled = match build.config.raw_inputs.values.get(*input_name) {
            Some(ConfigInputValue::Bool(value)) => *value,
            Some(ConfigInputValue::Number(n)) => *n != 0.0,
            _ => continue,
        };
        conditions.insert((*cond_var).to_string(), enabled);
    }
}

/// An unchecked primary ailment input only retires its own legacy condition. Other
/// enabled options still place the same ailment on the enemy (vendor
/// ConfigOptions.lua: `conditionEnemyChilledByYourHits` and
/// `conditionEnemyOnChilledGround` both add `Condition:Chilled`), so an active enemy
/// FLAG restores the condition the explicit false just cleared.
fn reassert_configured_enemy_ailments(
    conditions: &mut HashMap<String, bool>,
    outcome: &ConfigOutcome,
) {
    for modifier in &outcome.enemy_mods {
        if modifier.mod_type != ModType::Flag
            || !matches!(modifier.value, pobr_calc::ModValue::Bool(true))
        {
            continue;
        }
        let Some(var) = modifier.name.as_str().strip_prefix("Condition:") else {
            continue;
        };
        let condition = format!("Enemy{var}");
        if ENEMY_ELEMENTAL_AILMENT_CONDITIONS.contains(&condition.as_str()) {
            conditions.insert(condition, true);
        }
    }
}

/// Determines whether a mod is a quest entry (attribution id `config.quest…`; vendor's
/// `<Input name>` starts with `quest`).
fn is_quest_mod(modifier: &Modifier) -> bool {
    modifier
        .origin
        .as_ref()
        .is_some_and(|origin| origin.source_id.id.starts_with("config.quest"))
}

// These optional event snapshots are shared by native, XML and JSON callers.
fn apply_remnant_inputs(config: &mut BuildConfig) {
    for (input, multiplier) in pobr_calc::calc::remnant_pickup::CONFIG_INPUTS {
        if let Some(raw) = config.raw_inputs.values.get(*input) {
            let value = match raw {
                ConfigInputValue::Number(n) => *n,
                ConfigInputValue::Text(s) => s.parse::<f64>().unwrap_or(0.0),
                ConfigInputValue::Bool(_) => 0.0,
            };
            config.multipliers.insert(
                (*multiplier).into(),
                if value.is_finite() {
                    value.max(0.0)
                } else {
                    0.0
                },
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pobr_data::monster::EnemyTier;
    use pobr_rules::CampaignProgress;
    use pobr_rules::rules::config_interpreter::RawConfigInputs;

    fn build_with_inputs(inputs: RawConfigInputs) -> Build {
        let mut build = Build::new();
        build.config.raw_inputs = inputs;
        build
    }

    /// Imported fields remain the fallback for compatibility-only options.
    #[test]
    fn missing_catalog_falls_back_to_legacy_config() {
        let mut build = Build::new();
        build.config.conditions.insert("EnemyChilled".into(), true);
        build.config.enemy_tier = Some(EnemyTier::Uber);
        build.config.campaign_progress = Some(CampaignProgress::Act1);
        build.config.raw_inputs = RawConfigInputs::new()
            .with("enemyIsBoss", ConfigInputValue::Text("unknown".into()))
            .with("resistancePenalty", ConfigInputValue::Number(-60.0))
            .with(
                "customMods",
                ConfigInputValue::Text("+5 to Strength".into()),
            );
        let resolved = resolve_config(&build, None);
        assert_eq!(resolved.config.conditions.get("EnemyChilled"), Some(&true));
        assert_eq!(resolved.config.enemy_tier, Some(EnemyTier::Uber));
        assert_eq!(
            resolved.config.campaign_progress,
            Some(CampaignProgress::Act1)
        );
        assert!(resolved.player_mods.is_empty());
        assert!(resolved.enemy_mods.is_empty());
        assert!(resolved.custom_mod_lines.is_empty());
    }

    /// Programmatically-set conditions / multipliers / scalars are kept as-is under the
    /// primary path (raw_inputs is empty → the interpreter produces no overrides).
    #[test]
    fn programmatic_config_preserved_under_catalog() {
        let catalog = ConfigCatalog::default();
        let mut build = Build::new();
        build.config.conditions.insert("UsingShield".into(), true);
        build.config.multipliers.insert("PowerCharge".into(), 3.0);
        build.config.enemy_tier = Some(EnemyTier::None);
        build.config.campaign_progress = Some(CampaignProgress::Act1);
        let resolved = resolve_config(&build, Some(&catalog));
        assert_eq!(resolved.config.conditions.get("UsingShield"), Some(&true));
        assert_eq!(resolved.config.multipliers.get("PowerCharge"), Some(&3.0));
        assert_eq!(resolved.config.enemy_tier, Some(EnemyTier::None));
        assert_eq!(
            resolved.config.campaign_progress,
            Some(CampaignProgress::Act1)
        );
    }

    #[test]
    fn selected_damage_buff_inputs_override_stale_conditions_before_buff_assembly() {
        let catalog = ConfigCatalog::default();
        for (input, condition) in [
            ("flameWallInfused", "FlameWallInfused"),
            ("conditionFrozenEnemyRecently", "FrozenEnemyRecently"),
        ] {
            for catalog in [None, Some(&catalog)] {
                for enabled in [false, true] {
                    let mut build = build_with_inputs(
                        RawConfigInputs::new().with(input, ConfigInputValue::Bool(enabled)),
                    );
                    build.config.conditions.insert(condition.into(), !enabled);
                    let resolved = resolve_config(&build, catalog);
                    assert_eq!(
                        resolved.config.conditions.get(condition),
                        Some(&enabled),
                        "{input}={enabled}"
                    );
                    assert_eq!(
                        resolved.config.raw_inputs.values.get(input),
                        Some(&ConfigInputValue::Bool(enabled))
                    );
                }
            }
        }
    }

    /// Scalar wrapping only overrides on explicit input: enemyIsBoss=None overrides;
    /// when omitted, the programmatic/fallback value is kept.
    #[test]
    fn scalar_wrappers_only_apply_on_explicit_input() {
        let catalog = ConfigCatalog::new(serde_json::from_str(r#"[
            {"var":"enemyIsBoss","input_type":"list","section":"Synthetic","handler_id":"config:enemyIsBoss"},
            {"var":"resistancePenalty","input_type":"list","section":"Synthetic"}
        ]"#).unwrap());
        let build = build_with_inputs(
            RawConfigInputs::new()
                .with("enemyIsBoss", ConfigInputValue::Text("None".into()))
                .with("resistancePenalty", ConfigInputValue::Number(-30.0)),
        );
        let resolved = resolve_config(&build, Some(&catalog));
        assert_eq!(resolved.config.enemy_tier, Some(EnemyTier::None));
        assert_eq!(
            resolved.config.campaign_progress,
            CampaignProgress::from_resistance_penalty(-30.0)
        );
        assert_eq!(
            resolve_config(&build, None).config.enemy_tier,
            Some(EnemyTier::None)
        );

        let omitted = resolve_config(&Build::new(), Some(&catalog));
        assert_eq!(
            omitted.config.enemy_tier, None,
            "when omitted, keeps the existing fallback chain"
        );
        assert_eq!(omitted.config.campaign_progress, None);
    }

    #[test]
    fn multiplier_raw_inputs_populate_and_override_multipliers() {
        let mut build = build_with_inputs(RawConfigInputs::new().with(
            "multiplierPoisonAppliedRecently",
            ConfigInputValue::Number(10.0),
        ));
        let resolved = resolve_config(&build, None);
        assert_eq!(
            resolved.config.multipliers.get("PoisonAppliedRecently"),
            Some(&10.0)
        );

        // Editing raw_inputs on top of an imported multiplier replaces the old value.
        build
            .config
            .multipliers
            .insert("PoisonAppliedRecently".into(), 10.0);
        build.config.raw_inputs.values.insert(
            "multiplierPoisonAppliedRecently".into(),
            ConfigInputValue::Number(4.0),
        );
        let edited = resolve_config(&build, None);
        assert_eq!(
            edited.config.multipliers.get("PoisonAppliedRecently"),
            Some(&4.0)
        );
    }
}

#[cfg(all(feature = "test-real-data", not(test)))]
#[path = "../tests/real_data/config.rs"]
pub mod real_data;
