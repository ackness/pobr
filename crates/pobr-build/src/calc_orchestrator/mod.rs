//! Calculation orchestration: feeds a [`Build`] into a REAL [`CalculationSession`],
//! producing an [`OutputTable`].
//!
//! Provides two paths:
//!
//! 1. [`calculate`] (**text-only, backward compatible**): only feeds item mod text into
//!    [`CalculationSession::add_modifier_texts`], losing source-level attribution.
//!    Passive nodes / skill gems / character base / enemy interaction are **all
//!    unparsed**. This entry point is kept so it doesn't break existing callers and tests.
//!
//! 2. [`calculate_with_data`] (**end-to-end attribution**): given the caller has already
//!    loaded [`BuildData`] (from [`pobr_gamedata::GameData`]), resolves every source of
//!    the Build into attributed modifiers:
//!    - equipment → [`CalculationSession::add_item`] (preserves slot + source-category attribution);
//!    - passive tree → [`pobr_tree::collect_allocated_mods`] →
//!      [`CalculationSession::add_passive_nodes`] (node-level attribution);
//!    - skill gems → classified active/support via [`BuildData`] →
//!      [`CalculationSession::add_skill_gem`] / [`CalculationSession::add_support_gem`]
//!      (gem-level attribution);
//!    - character base (level + class-derived attributes) → [`pobr_calc::CharacterBase`]
//!      → [`CalculationSession::add_modifiers`] (CharacterBase attribution);
//!    - enemy + effective DPS → [`CalculationSession::setup_enemy`] + `mode_effective`.
//!
//! Gem stat injection (already wired through):
//! - **Main skill**: the per-level stat set (base damage + its own `damage_+%`) is
//!   injected via [`skill_base_modifiers`] → [`map_skill_stat`]; cost/cooldown →
//!   `SkillManaCostBase`/`SkillCooldownBase`; use_time → `base_action_rate`.
//! - **Support gems**: the same group's supports' per-level stats (added damage,
//!   `damage_+%[_final]` multipliers) are injected via [`support_modifiers`] →
//!   [`map_skill_stat`] (SupportGem attribution). Currently global scope (correct
//!   semantics with a single main skill); per-skill tag isolation for multiple skills is
//!   pending the flag system.
//! - **Passive node mods**: fully parsed (node `stats` already land alongside the
//!   official tree export), including Mastery selection and JewelSocket gating.
//!
//! Known gaps: weapon damage (attack skills depend on the not-yet-wired weapon base),
//! DoT per-minute, and SkillStatMap mapping for non-damage families like area/speed/crit
//! ([`map_skill_stat`] is filled in incrementally).

use std::borrow::Cow;

use pobr_calc::calc::{MinimalInput, OutputTable};
use pobr_calc::{CalcConfig, CharacterBase, Modifier};
use pobr_data::item::EquipmentSlot;
use pobr_data::modifier::{ModFlags, ModType};
use pobr_data::monster::EnemyTier;
use pobr_data::source::{ModifierSource, SourceId, SourceKind};
use pobr_rules::rules::stat_map_engine::StatMapCatalog;
use pobr_rules::session::{CalculationSession, CompletedCalculationSession};

use crate::build::Build;
use crate::build_data::BuildData;
use crate::error::BuildError;

mod events;
pub(crate) use events::main_event_in_view;
pub use events::{BuildEvent, BuildEventKind, MainBuildEvent};
pub mod full_dps;
mod granted_skills;
pub(crate) mod item;
mod skill;
use granted_skills::*;
pub(crate) use granted_skills::{listed_moonbeam_level, parse_grants_skill};
pub use skill::resolve::{main_skill_selection_in_view, resolve_main_skill_selection};
use skill::{
    minions::spawn_minions,
    resolve::{additional_ring_slot_allocated, apply_gem_quality_bonuses, group_active_effects},
};
pub(crate) mod affinity;
mod ascendancy_choices;
mod collect;
mod conditions;
use collect::*;
mod stat_map;
pub use stat_map::StatMapCompareRecord;
mod prepare;
use prepare::*;
mod context;
use context::CalculationContext;
mod diagnosis;
pub(crate) use collect::engine_ctx;
pub use diagnosis::{
    Diagnosis, MainSkillSummary, ModifierRef, READ_UNDER_A_STATE, ReadGate, UnmappedStat,
    UnsetCondition, diagnose,
};
pub(crate) use diagnosis::{
    condition_set_from_build, config_option_setting, multiplier_option_setting,
    read_from_build_structure, read_outside_the_database, read_under_a_state,
};
mod selection_memo;
use selection_memo::{SelectionMemo, SelectionScope};
mod sources;
use sources::SourceWriter;
pub use sources::{LineFate, ReceivedLine};
mod enemy_config;
pub(crate) mod inject;
mod requirements;
use inject::*;

/// Orchestrator options: allows injecting the base [`MinimalInput`] (character base
/// life/resistances etc., assembled by the caller).
#[derive(Debug, Clone, Default)]
pub struct OrchestratorOptions {
    pub base_input: MinimalInput,
    /// Extra global modifier text (e.g. campaign rewards, debug overrides).
    pub extra_modifier_texts: Vec<String>,
}

/// End-to-end orchestrator options (dedicated to [`calculate_with_data`]).
///
/// Adds enemy configuration and the effective-DPS-semantics toggle on top of [`OrchestratorOptions`].
#[derive(Debug, Clone)]
pub struct DataOrchestratorOptions {
    /// The base [`MinimalInput`] (preconditions like resistance floor / hit range / action rate).
    pub base_input: MinimalInput,
    /// Extra global modifier text (campaign rewards / debug overrides).
    pub extra_modifier_texts: Vec<String>,
    /// Whether to inject character base (level + class-derived attributes → life/mana/accuracy BASE). Defaults to `true`.
    pub inject_character_base: bool,
    /// Enemy level override. `0` uses the build's input/placeholder, then the
    /// tier default: character level for normal/Boss, preset minimum for Pinnacle/Uber.
    pub enemy_level: u32,
    /// Enemy tier (normal / Boss / Pinnacle / Uber).
    pub enemy_tier: EnemyTier,
    /// Effective-DPS-semantics toggle (`true` → accounts for hit / enemy damage
    /// reduction; `false` → panel semantics).
    pub mode_effective: bool,
    /// The statmap mapping channel. Defaults to [`StatMapMode::Data`]; `Compare` is a
    /// pure observation mode (output identical to Data; the outcome record is retrieved
    /// via [`calculate_with_data_report`]).
    pub stat_map_mode: StatMapMode,
    /// The statmap data catalog (`overlay/skill_stat_map.json` loaded and injected via
    /// gamedata). `None` (default) = falls back to [`BuildData::stat_map_catalog`]
    /// (already loaded alongside the data pack by `BuildData::load`); when neither is
    /// present, the data channel treats everything as a miss.
    pub stat_map_catalog: Option<std::sync::Arc<StatMapCatalog>>,
    /// Whether a spell in a meta gem that fills with Energy is used as often
    /// as the gem triggers it. Defaults to `true` (game behaviour); `false`
    /// evaluates the spell at its own rate of use.
    pub energy_triggers: bool,
    /// Keep externally triggered grants at zero rate without a source event.
    /// The reference exporter uses the skill's own speed instead.
    pub require_trigger_events: bool,
    /// Whether a rain or storm hits an enemy with the first arrow or bolt to
    /// land once the enemy can be hit again, so that hits come in steps of the
    /// landing interval. Defaults to `true` (game behaviour); `false` counts a
    /// hit whenever the enemy can be hit again.
    pub rain_landings: bool,
    /// Limit maintained orb/storm uptime by its duration and the use rate.
    /// Defaults to `true`; `false` assumes continuous exposure.
    pub periodic_uptime: bool,
    /// Resolve Ancestral Boost for an explicitly selected attack snapshot.
    /// Defaults to `true`; `false` retains the always-boosted support state.
    pub ancestral_boost_snapshots: bool,
    /// Include additional Slam Aftershocks in expected hits on the target.
    pub slam_aftershocks: bool,
    /// Model continued hits on a single target for the full Flammability window.
    pub sustained_flammability: bool,
    /// Assume selected flasks just granted Guard. No uptime is implied by default.
    pub fresh_flask_guard: bool,
    /// Evaluate Affinity jewel bonuses (`Pale Sovereign's Demand` /
    /// `Grants <Tier> <Name> Affinity`) from equipped item modifier tags.
    /// Defaults to `true` (game behaviour); `false` disables affinities for
    /// reference-exporter comparison.
    pub affinities: bool,
    /// Optional stack-count override for Affinity jewel evaluation (defaults to
    /// `Equipped`, counting matching equipped items normally).
    pub affinity_stacks: affinity::AffinityStacksOverride,
    /// Evaluate all groups marked includeInFullDPS. Defaults to false.
    pub full_dps: bool,
}

impl Default for DataOrchestratorOptions {
    fn default() -> Self {
        Self {
            base_input: MinimalInput::default(),
            extra_modifier_texts: Vec::new(),
            inject_character_base: true,
            enemy_level: 0,
            enemy_tier: EnemyTier::default(),
            mode_effective: false,
            stat_map_mode: StatMapMode::default(),
            stat_map_catalog: None,
            energy_triggers: true,
            require_trigger_events: true,
            rain_landings: true,
            periodic_uptime: true,
            ancestral_boost_snapshots: true,
            slam_aftershocks: true,
            sustained_flammability: false,
            fresh_flask_guard: false,
            affinities: true,
            affinity_stacks: affinity::AffinityStacksOverride::Equipped,
            full_dps: false,
        }
    }
}

impl DataOrchestratorOptions {
    /// Effective DPS against the standard Pinnacle boss enemy, with every
    /// game-mechanics model enabled.
    pub fn against_reference_enemy() -> Self {
        Self {
            enemy_tier: EnemyTier::Pinnacle,
            mode_effective: true,
            ..Self::default()
        }
    }
}

/// The statmap mapping channel selection (a dual-run framework, contract C3; a
/// deliberate decision: Compare is kept as a long-term comparison tool — config /
/// parser dual-runs reuse the same pattern). Re-exported from `pobr-core::skill_env`.
pub use pobr_rules::skill_env::StatMapMode;

/// The default parse rules for the text-only path ([`calculate`]): loaded and compiled
/// once from the repo data directory (`pobr_gamedata::current_data_dir()`), cached
/// process-wide.
///
/// After the legacy parser was removed, there's no built-in fallback parser — a missing
/// data directory / compile failure returns an error (fail-fast, doesn't silently treat
/// everything as Unsupported). The data-carrying primary path
/// ([`calculate_with_data`]) doesn't go through this function (its rules are compiled alongside [`BuildData::load`]).
fn default_parser_rules()
-> Result<std::sync::Arc<pobr_rules::parse::mod_parser::CompiledParserRules>, BuildError> {
    use std::sync::{Arc, LazyLock};
    static RULES: LazyLock<
        Result<Arc<pobr_rules::parse::mod_parser::CompiledParserRules>, String>,
    > = LazyLock::new(|| {
        let data = pobr_gamedata::GameData::new(pobr_gamedata::current_data_dir());
        let doc = data
            .mod_parser_rules()
            .map_err(|e| format!("failed to load mod_parser_rules.json: {e}"))?
            .ok_or_else(|| "data directory is missing overlay/mod_parser_rules.json".to_string())?;
        let ruleset = data
            .load_ruleset()
            .map_err(|e| format!("failed to load ruleset: {e}"))?;
        let (special_primary, special_vendor) = ruleset.special_mod_slices();
        let weapons = pobr_data::catalog::WeaponTypeTable(
            data.weapon_types()
                .map_err(|e| format!("failed to load weapon_types.json: {e}"))?,
        );
        pobr_rules::parse::mod_parser::CompiledParserRules::compile_for_tables_with_vendor(
            &doc,
            special_primary,
            special_vendor,
            &weapons,
            data.skill_type_table().map_err(|e| e.to_string())?.clone(),
        )
        .map(Arc::new)
        .map_err(|e| format!("parser rule compilation failed: {e:?}"))
    });
    RULES.clone().map_err(BuildError::Parse)
}

/// The runtime constants for the text-only path ([`calculate`]): loaded once from the
/// same default data directory as [`default_parser_rules`] (missing = error), so the
/// monster-level tables (ailment / poise thresholds) are the imported ones.
fn default_constants() -> Result<std::sync::Arc<pobr_data::catalog::RuntimeConstants>, BuildError> {
    use std::sync::{Arc, LazyLock};
    static CONSTANTS: LazyLock<Result<Arc<pobr_data::catalog::RuntimeConstants>, String>> =
        LazyLock::new(|| {
            let data = pobr_gamedata::GameData::new(pobr_gamedata::current_data_dir());
            crate::load_runtime_constants(&data)
                .map(Arc::new)
                .map_err(|e| format!("failed to load runtime constants: {e}"))
        });
    CONSTANTS.clone().map_err(BuildError::Parse)
}

/// Runs a minimal calculation on a [`Build`], returning a scalar [`OutputTable`].
///
/// **The text-only path** (backward compatible): item mods are fed in as text, losing
/// attribution; passives / gems / character base / enemy are all unparsed. Mod parsing
/// goes through [`default_parser_rules`] and the constants through
/// [`default_constants`] (the default data directory; missing = error).
/// For end-to-end attribution, use [`calculate_with_data`].
pub fn calculate(build: &Build, options: &OrchestratorOptions) -> Result<OutputTable, BuildError> {
    perform_text_session(text_session(build, options)?)
}

fn perform_text_session(mut session: CalculationSession) -> Result<OutputTable, BuildError> {
    let minimal = session
        .perform_minimal()
        .map_err(|e| BuildError::Calc(e.to_string()))?;
    Ok(OutputTable::from(&minimal))
}

/// The text-only path's session, with every source added and not yet performed.
fn text_session(
    build: &Build,
    options: &OrchestratorOptions,
) -> Result<CalculationSession, BuildError> {
    text_session_with_data(
        build,
        options,
        default_constants()?,
        default_parser_rules()?,
    )
}

fn text_session_with_data(
    build: &Build,
    options: &OrchestratorOptions,
    constants: std::sync::Arc<pobr_data::catalog::RuntimeConstants>,
    rules: std::sync::Arc<pobr_rules::parse::mod_parser::CompiledParserRules>,
) -> Result<CalculationSession, BuildError> {
    let cfg = build
        .config
        .to_calc_config()
        .with_skill_type_table(rules.skill_type_table().clone());
    let mut session = CalculationSession::new(options.base_input).with_config(cfg);
    session.set_constants(constants);
    session.set_parser_rules(rules);

    // Item mods: injected in enchant → implicit → explicit order (matching PoB's source layering).
    let item_texts = collect_item_texts(build);
    session
        .add_modifier_texts(item_texts)
        .map_err(|e| BuildError::Parse(e.to_string()))?;

    if !options.extra_modifier_texts.is_empty() {
        session
            .add_modifier_texts(options.extra_modifier_texts.iter())
            .map_err(|e| BuildError::Parse(e.to_string()))?;
    }
    Ok(session)
}

/// Reports node IDs absent from the current tree.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TreeVersionReport {
    /// The build's `<Spec treeVersion>` annotation (`None` = an old save with no annotation).
    pub build_tree_version: Option<String>,
    /// Allocated node skill ids that are **not in the loaded tree** (in `allocated_nodes`'s original order, deterministic).
    pub unknown_nodes: Vec<u32>,
}

impl TreeVersionReport {
    /// Whether every allocated node is in the loaded tree (no mismatch symptoms).
    pub fn is_clean(&self) -> bool {
        self.unknown_nodes.is_empty()
    }
}

/// Reconciles allocated nodes against the current tree.
pub fn diagnose_tree_version(build: &Build, data: &BuildData) -> TreeVersionReport {
    let nodes = &data.passive_nodes;
    let unknown_nodes = build
        .tree
        .allocated_nodes
        .iter()
        .map(|n| n.0)
        .filter(|id| !nodes.contains_key(id))
        .collect();
    TreeVersionReport {
        build_tree_version: build.tree_version.clone(),
        unknown_nodes,
    }
}

/// An independently calculated active effect, identified by its original group
/// and complete PoB active-effect ordinal. Unavailable is distinct from zero DPS.
#[derive(Debug, Clone)]
pub struct SkillMetrics {
    pub group_index: usize,
    pub active_skill_index: usize,
    pub skill_id: String,
    pub output: Option<OutputTable>,
    pub minion_dps: Option<f64>,
    pub event: Option<BuildEvent>,
    pub unsupported_modifiers: Vec<String>,
    pub error: Option<String>,
}

/// Independent skill metrics, never a sum of mutually exclusive skills.
#[derive(Debug, Clone)]
pub struct SkillMetricsReport {
    pub skills: Vec<SkillMetrics>,
}

/// Calculates every active effect of enabled groups used in the current weapon
/// set, without requiring a primary skill. Each calculation keeps the whole
/// build's aura/support context. Callers evaluating another set must supply its
/// equipment/passive context; group indices always refer to the complete build.
/// Missing effect data and individual calculation failures remain visible rows.
pub fn calculate_skill_metrics(
    build: &Build,
    data: &BuildData,
    options: &DataOrchestratorOptions,
) -> Result<SkillMetricsReport, BuildError> {
    // Share exactly the panel's equipment gates, granted skills, name resolution
    // and quality preparation. Reusing this view avoids applying quality twice.
    let prepared = prepared_build_view(build, data, options);
    let mut scoped = prepared.as_ref().clone();
    // Every effect is calculated from this one build, whose selection alone changes.
    let memo =
        SelectionMemo::with_affinity_options(data, options.affinities, &options.affinity_stacks);
    let primary = skill::resolve::main_skill_selection_in_scope(memo.scoped_to(&prepared));
    // Boosted and Ambushing describe the original group, not every effect
    // temporarily selected to populate the overview. Trigger sources still
    // need the original snapshot when they resolve to that group.
    let snapshot = primary
        .as_ref()
        .map(|(index, _, _)| extract_primary_skill_snapshot(&prepared, *index));
    clear_primary_skill_snapshot_inputs(&mut scoped);
    let mut skills = Vec::new();
    for (group_index, group) in prepared.socket_groups.iter().enumerate() {
        if !group.enabled || !group.active_in_weapon_set(prepared.weapon_set) {
            continue;
        }
        let group_snapshot = snapshot.as_ref().filter(|s| s.group_index == group_index);
        if let Some(snapshot) = group_snapshot {
            apply_primary_skill_snapshot(&mut scoped, snapshot);
        }
        for effect in group_active_effects(data, group) {
            let event = BuildEventKind::for_effect(group, &effect);
            scoped.main_socket_group = Some(group_index + 1);
            scoped.socket_groups[group_index].main_active_skill = Some(effect.active_skill_index);
            let mut row = SkillMetrics {
                group_index,
                active_skill_index: effect.active_skill_index,
                skill_id: effect.skill_id.to_string(),
                output: None,
                minion_dps: None,
                event: None,
                unsupported_modifiers: Vec::new(),
                error: None,
            };
            if event.is_none()
                && (!data.granted_effects.contains_key(effect.skill_id)
                    || data
                        .granted_effect_levels
                        .get(effect.skill_id)
                        .is_none_or(Vec::is_empty))
            {
                row.error = Some(format!(
                    "Cannot resolve effect {} at group {} active skill {} (gem level {}, stat set {:?})",
                    effect.skill_id,
                    group_index + 1,
                    effect.active_skill_index,
                    effect.gem_level,
                    effect.stat_set_index,
                ));
            } else {
                let mut context = CalculationContext::new(data, options);
                context.primary_snapshot = snapshot.clone();
                context.use_primary_effect_inputs =
                    primary.as_ref().is_some_and(|(group, active, _)| {
                        (*group, *active) == (group_index, effect.active_skill_index)
                    });
                match calculate_prepared_in_scope(memo.scoped_to(&scoped), options, &mut context) {
                    Ok(session) => {
                        row.unsupported_modifiers = session.unsupported_modifier_texts().to_vec();
                        if let Some(kind) = event {
                            row.event = Some(kind.measure(&session, group));
                        } else {
                            let output = session.output().clone();
                            row.minion_dps =
                                main_skill_minion_in_view(&scoped, data, &output).map(|m| m.dps);
                            row.output = Some(output);
                        }
                    }
                    Err(error) => row.error = Some(error.to_string()),
                }
            }
            skills.push(row);
        }
        scoped.socket_groups[group_index].main_active_skill = group.main_active_skill;
        if group_snapshot.is_some() {
            clear_primary_skill_snapshot_inputs(&mut scoped);
        }
    }
    Ok(SkillMetricsReport { skills })
}

/// Runs an **end-to-end attribution** calculation on a [`Build`], returning a scalar
/// [`OutputTable`].
///
/// The caller loads [`BuildData`] (node table / gem table / class attributes) via
/// [`pobr_gamedata::GameData`] first, then passes it to this function; this function
/// does zero additional I/O. Each source is injected into [`CalculationSession`]
/// through its own attribution entry point, letting [`pobr_calc::attribute::trace::TraceGraph`]
/// trace outputs back to an equipment slot / passive node / gem / character base /
/// enemy configuration.
///
/// Assembly order (deterministic): character base → equipment → passive tree → skill
/// gems → enemy → extra text.
///
/// # Loading [`BuildData`] (for caller reference)
///
/// ```ignore
/// use pobr_gamedata::GameData;
/// use pobr_build::{BuildData, calculate_with_data, DataOrchestratorOptions};
///
/// let data = GameData::new("data/<version>");
/// let build_data = BuildData::load(&data)?;            // Load once, reuse many times
/// let opts = DataOrchestratorOptions { mode_effective: true, ..Default::default() };
/// let out = calculate_with_data(&build, &build_data, &opts)?;
/// ```
pub fn calculate_with_data(
    build: &Build,
    data: &BuildData,
    options: &DataOrchestratorOptions,
) -> Result<OutputTable, BuildError> {
    calculate_with_data_session(build, data, options).map(|session| session.output().clone())
}

/// Runs the same pipeline as [`calculate_with_data`], but returns the completed
/// [`CompletedCalculationSession`] — for callers that need to read
/// ModDb's per-source contributions (breakdown / attribution panels, e.g. `pobr-wasm`'s
/// JSON contract layer) to keep querying beyond the output, without recomputing.
pub fn calculate_with_data_session(
    build: &Build,
    data: &BuildData,
    options: &DataOrchestratorOptions,
) -> Result<CompletedCalculationSession, BuildError> {
    calculate_with_data_report(build, data, options).map(|report| report.session)
}

/// Calculates once while recording the variables and modifier names read, for
/// configuration visibility, together with the prepared build whose enabled
/// and item-granted skills participated. Ordinary planners keep tracking off.
pub fn calculate_with_data_session_tracked(
    build: &Build,
    data: &BuildData,
    options: &DataOrchestratorOptions,
) -> Result<(CompletedCalculationSession, Build), BuildError> {
    let mut context = CalculationContext::new(data, options);
    context.track_reads = true;
    let prepared = prepared_build_view(build, data, options);
    let mut session = calculate_prepared_with_context(&prepared, data, options, &mut context)?;
    if options.full_dps {
        session = session.with_full_dps(full_dps::calculate_prepared(
            build,
            &prepared,
            data,
            options,
            context.trigger_memo.clone(),
        )?);
    }
    Ok((session, prepared.into_owned()))
}

/// [`calculate_with_data_session`], also returning the build view the calculation
/// read. A caller that needs facts about that view after the calculation (the main
/// skill's selection, the jewel sockets) takes them from it instead of preparing
/// the build again, which costs about as much as the sourcing stages themselves.
pub fn calculate_with_data_session_prepared<'a>(
    build: &'a Build,
    data: &BuildData,
    options: &DataOrchestratorOptions,
) -> Result<(CompletedCalculationSession, Cow<'a, Build>), BuildError> {
    let mut context = CalculationContext::new(data, options);
    let prepared = prepared_build_view(build, data, options);
    let mut session = calculate_prepared_with_context(&prepared, data, options, &mut context)?;
    if options.full_dps {
        session = session.with_full_dps(full_dps::calculate_prepared(
            build,
            &prepared,
            data,
            options,
            context.trigger_memo.clone(),
        )?);
    }
    Ok((session, prepared))
}

/// A completed calculation and its mapping diagnostics, including trigger sources.
/// Each report owns its records; subsequent calculations cannot overwrite them.
pub struct CalculationReport {
    pub session: CompletedCalculationSession,
    pub stat_map_records: Vec<StatMapCompareRecord>,
}

/// Calculates a build and returns the observations requested by `stat_map_mode`.
pub fn calculate_with_data_report(
    build: &Build,
    data: &BuildData,
    options: &DataOrchestratorOptions,
) -> Result<CalculationReport, BuildError> {
    let mut context = CalculationContext::new(data, options);
    let session = calculate_with_context(build, data, options, &mut context)?;
    Ok(CalculationReport {
        session,
        stat_map_records: context.compare_records,
    })
}

pub(crate) fn calculate_with_data_memo(
    build: &Build,
    data: &BuildData,
    options: &DataOrchestratorOptions,
    memo: std::rc::Rc<std::cell::RefCell<crate::calc_cache::TriggerMemo>>,
) -> Result<OutputTable, BuildError> {
    let mut context = CalculationContext::new(data, options);
    context.trigger_memo = Some(memo);
    calculate_with_context(build, data, options, &mut context)
        .map(|session| session.output().clone())
}

fn calculate_with_context(
    build: &Build,
    data: &BuildData,
    options: &DataOrchestratorOptions,
    context: &mut CalculationContext,
) -> Result<CompletedCalculationSession, BuildError> {
    let prepared = prepared_build_view(build, data, options);
    calculate_with_prepared_view(build, &prepared, data, options, context)
}

fn calculate_with_prepared_view(
    build: &Build,
    prepared: &Build,
    data: &BuildData,
    options: &DataOrchestratorOptions,
    context: &mut CalculationContext,
) -> Result<CompletedCalculationSession, BuildError> {
    let mut session = calculate_prepared_with_context(prepared, data, options, context)?;
    if options.full_dps && !context.is_trigger_source {
        session = session.with_full_dps(full_dps::calculate_prepared(
            build,
            prepared,
            data,
            options,
            context.trigger_memo.clone(),
        )?);
    }
    Ok(session)
}

/// Stage 0: the build as a calculation under `options` reads it. Its lines
/// first ([`with_extra_gem_bonuses`]), then the view of them
/// ([`stage_build_view`]: equipment gates → item-granted skills → quality).
pub(crate) fn prepared_build_view<'a>(
    build: &'a Build,
    data: &BuildData,
    options: &DataOrchestratorOptions,
) -> Cow<'a, Build> {
    let view = match with_extra_gem_bonuses(build, options) {
        Cow::Borrowed(build) => {
            stage_build_view(build, data, options.affinities, &options.affinity_stacks)
        }
        Cow::Owned(build) => Cow::Owned(
            stage_build_view(&build, data, options.affinities, &options.affinity_stacks)
                .into_owned(),
        ),
    };
    // A skill an item grants is used at the level the character meets the
    // requirements of, which depends on the attributes its items and passives
    // give it: settled from the view without its skills.
    let view = match scale_granted_skills(&view, data, |set| {
        if set != view.weapon_set {
            attributes_without_skills(
                &skill::resolve::weapon_set_view(&view, set, data),
                data,
                options,
            )
        } else {
            attributes_without_skills(&view, data, options)
        }
    }) {
        Some(scaled) => Cow::Owned(scaled),
        None => view,
    };
    // A group bound to the other weapon set takes that set's weapons' levels.
    match skill::resolve::apply_other_weapon_set_gem_bonuses(
        &view,
        data,
        options.affinities,
        &options.affinity_stacks,
    ) {
        Some(adjusted) => Cow::Owned(adjusted),
        None => view,
    }
}

/// The character's Strength, Dexterity and Intelligence from everything but
/// its skills: its class, equipment, limbs, jewels, configuration, passive
/// tree and extra lines, sourced as [`calculate_prepared_with_context`]
/// sources them. A skill's level is settled before any skill is calculated,
/// so a skill's own effects don't count. A build the calculation can't
/// source has no limit on its attributes.
fn attributes_without_skills(
    build: &Build,
    data: &BuildData,
    options: &DataOrchestratorOptions,
) -> [f64; 3] {
    let Ok(session) = character_sources(build, data, options) else {
        return [f64::INFINITY; 3];
    };
    let class = character_base(build, data).filter(|_| options.inject_character_base);
    let bases = class.map_or([0.0; 3], |c| [c.strength, c.dexterity, c.intelligence]);
    [
        session.attribute_total("Strength", bases[0]),
        session.attribute_total("Dexterity", bases[1]),
        session.attribute_total("Intelligence", bases[2]),
    ]
}

/// Resolve character-only sources before skills need attributes or a
/// conditional grip. This pass never evaluates a supported skill's payload.
fn character_sources(
    build: &Build,
    data: &BuildData,
    options: &DataOrchestratorOptions,
) -> Result<CalculationSession, BuildError> {
    let memo =
        SelectionMemo::with_affinity_options(data, options.affinities, &options.affinity_stacks);
    let scope = memo.scoped_to(build);
    let main = stage_resolve_main_skill(scope);
    let (resolved_config, base_cfg) = stage_resolve_config(build, data, options);
    let (cfg, enemy_tier) = stage_build_cfg(scope, options, &main, &resolved_config, base_cfg);
    let weapons = stage_weapon_bases(build, data, &main, options.base_input);
    let ctx = StageCtx {
        scope,
        options,
        main,
        weapons,
        resolved_config,
        enemy_tier,
    };
    let mut session = stage_create_session(&ctx, cfg);
    inject_character_base(&mut session, build, data, options, &ctx.resolved_config);
    let main_weapon_active = conditions::attacks_with_weapon(&ctx.main.main_skill_types);
    inject_items(
        &mut session,
        scope,
        ctx.weapons.off_hand_weapon.is_some(),
        main_weapon_active,
    )?;
    inject_limbs(&mut session, build, data)?;
    stage_inject_jewels(&mut session, &ctx)?;
    stage_inject_radius_jewels(&mut session, &ctx)?;
    stage_inject_config_mods(&mut session, &ctx)?;
    stage_inject_passives(&mut session, &ctx)?;
    stage_inject_extra_texts(&mut session, &ctx)?;
    let mut session = session.finish_sources();
    if ctx.weapons.requires_giants_blood {
        session.prepare_giants_blood_dual_wielding();
    }
    inject_build_multipliers(&mut session, build, data);
    Ok(session)
}

/// `build` with the gem level and quality bonuses among the extra modifier
/// texts added to its own lines. A gem's level is settled from the build's
/// lines before any modifier is stored, so a bonus given only as an extra text
/// would arrive too late; as a line of the build it counts like the same line
/// on an item. The stages that store lines leave gem bonuses out, so each is
/// read once, where gem levels are settled.
pub(crate) fn with_extra_gem_bonuses<'a>(
    build: &'a Build,
    options: &DataOrchestratorOptions,
) -> Cow<'a, Build> {
    let bonuses: Vec<&String> = options
        .extra_modifier_texts
        .iter()
        .filter(|line| skill::resolve::parse_gem_property_bonus(line).is_some())
        .collect();
    if bonuses.is_empty() {
        return Cow::Borrowed(build);
    }
    let mut build = build.clone();
    build
        .config
        .global_modifier_texts
        .extend(bonuses.into_iter().cloned());
    Cow::Owned(build)
}

/// Calculates a prepared build view in a fresh memo.
fn calculate_prepared_with_context(
    build: &Build,
    data: &BuildData,
    options: &DataOrchestratorOptions,
    context: &mut CalculationContext,
) -> Result<CompletedCalculationSession, BuildError> {
    let memo =
        SelectionMemo::with_affinity_options(data, options.affinities, &options.affinity_stacks);
    calculate_prepared_in_scope(memo.scoped_to(build), options, context)
}

/// Calculates a selection of an already prepared build, without reapplying gem quality.
fn calculate_prepared_in_scope(
    scope: SelectionScope<'_>,
    options: &DataOrchestratorOptions,
    context: &mut CalculationContext,
) -> Result<CompletedCalculationSession, BuildError> {
    let (build, data) = (scope.build, scope.data);
    if let Some(v) = &build.tree_version
        && !pobr_gamedata::supported_build_tree(v)
    {
        return Err(crate::error::XmlError::UnsupportedTree(v.clone()).into());
    }
    scope.resolve_grip(options)?;
    let main = stage_resolve_main_skill(scope);
    let (mut resolved_config, base_cfg) = stage_resolve_config(build, data, options);
    let (mut cfg, enemy_tier) = stage_build_cfg(scope, options, &main, &resolved_config, base_cfg);
    cfg.skip_primary_ancestral_boost_sources = main.is_event || !context.use_primary_effect_inputs;
    if main.is_event || !context.use_primary_effect_inputs {
        cfg = cfg
            .with_condition("UsedFromReadyStance", false)
            .with_condition("Empowered", false);
        // The config interpreter also emits player flags. Do not let a
        // manual snapshot reappear via that path. Barrage is evaluated
        // independently for each eligible attack during the calculation.
        resolved_config.player_mods.retain(|m| {
            !matches!(
                m.name.as_str(),
                "Condition:Empowered" | "Condition:UsedFromReadyStance"
            )
        });
    }
    if !context.use_primary_effect_inputs || !main.can_consume_heat(&cfg) {
        cfg = cfg.with_condition("ConsumedHeat", false);
        resolved_config
            .player_mods
            .retain(|m| m.name.as_str() != "Condition:ConsumedHeat");
    }
    let weapons = stage_weapon_bases(build, data, &main, options.base_input);
    let ctx = StageCtx {
        scope,
        options,
        main,
        weapons,
        resolved_config,
        enemy_tier,
    };

    let mut session = stage_create_session(&ctx, cfg);
    if context.track_reads {
        session.keep_received_lines();
    }
    stage_hand_sources(&mut session, &ctx);
    stage_cooldown_bypass(&mut session, &ctx);

    // 1. Character base (level + class-derived attributes) + elemental resistance penalty (campaign progress tier).
    inject_character_base(&mut session, build, data, options, &ctx.resolved_config);

    // 1b/1b-ii/1c. Main skill base/quality/unselected-set/DoT/corpse-explosion/crossbow/support/trigger + damage multiplier + weapon crit.
    let spiral_volley = matches!(ctx.main.main_skill, Some((_, _, "SpiralVolleyPlayer")));
    if !spiral_volley {
        inject_main_skill_mods(context, &mut session, &ctx, 0.0);
    }
    if data.constants.poe_1_0_enemy_rules
        && let Some((_, group, "MetaMortarCannonPlayer")) = ctx.main.main_skill.as_ref()
    {
        skill::mortar::inherit_grenade_cooldown(context, &mut session, &ctx, group)?;
    }

    // 1d. Item base defence / shield base block / per-item Spirit / Ward → BASE mods.
    inject_defence_base(&mut session, build, data);

    // 2. Equipment: attribution-path injection (per-item filter / Kalandra mirroring / local mod stripping / slot bonus numeric copies).
    let main_weapon_active = conditions::attacks_with_weapon(&ctx.main.main_skill_types);
    inject_items(
        &mut session,
        scope,
        ctx.weapons.off_hand_weapon.is_some(),
        main_weapon_active,
    )?;

    for limit in conditions::weapon_support_limits(build, data) {
        session.record_unsupported_modifier_text(limit);
    }
    if ctx.main.main_skill.is_none() {
        let candidate_group = if let Some(n) = build.main_socket_group {
            n.checked_sub(1)
                .and_then(|idx| build.socket_groups.get(idx))
        } else {
            build
                .enabled_socket_groups()
                .find(|group| group.active_in_weapon_set(build.weapon_set))
        };
        if let Some(group) = candidate_group
            && group.active_in_weapon_set(build.weapon_set)
            && let Some(effect) = skill::resolve::selected_group_effect(data, group)
            && let Some(msg) = skill::resolve::group_effect_incompatibility(scope, group, &effect)
        {
            session.record_unsupported_modifier_text(msg);
        }
    }

    // 2a. Transcendent limbs: their lines are global modifiers.
    inject_limbs(&mut session, build, data)?;

    // 2a'. Runic Meridians body-tattoo Runes (`<RuneSlot>`): global modifiers.
    inject_tattoo_runes(&mut session, build, data, &options.extra_modifier_texts)?;

    // 2b. Jewels (passive tree/abyss sockets): mods injected globally.
    stage_inject_jewels(&mut session, &ctx)?;

    // 2b''. Active flask/charm payload injection (consumed by env_finalize stage 3's merge).
    inject_flasks_charms(&mut session, build, data);

    // 2b'. Radius jewels' grant mods expanded and injected as global modifier text.
    stage_inject_radius_jewels(&mut session, &ctx)?;

    // 2c/2d/2e. Quest reward global text + config interpreter player mods + the customMods line channel.
    stage_inject_config_mods(&mut session, &ctx)?;

    // 3/3a'/3b/3b'/3c. Passive tree nodes + anointed notables + small/Notable effect scaling + keystone mapping.
    let passive_charge_double_chance = stage_inject_passives(&mut session, &ctx)?;
    if spiral_volley {
        inject_main_skill_mods(context, &mut session, &ctx, passive_charge_double_chance);
    }

    // 4. Skill gems: classified active/support, each injected via its own attribution entry point.
    inject_skill_gems(&mut session, build, data)?;

    // 4b/4b'/4b''. Aura·curse BuffSpec + support-granted buffs + herald presence count/conditions.
    inject_buffs_and_heralds(context, &mut session, scope);

    let exposure_sources = inject_skill_debuffs(
        context,
        &mut session,
        scope,
        ctx.main
            .main_skill
            .as_ref()
            .map(|(_, group, skill)| (*group, *skill)),
    );

    // 5/5a/5b. Enemy configuration (setup_enemy) + the config interpreter's enemy bucket + player-applied elemental exposure.
    inject_enemy(
        &mut session,
        build,
        data,
        options,
        ctx.enemy_tier,
        &ctx.resolved_config,
        exposure_sources,
    );

    // 6. Extra global text (campaign rewards / debug overrides).
    stage_inject_extra_texts(&mut session, &ctx)?;

    // Trigger children retain limits in their context for the parent to consume;
    // do not clone strings into an internal session that only supplies source rates.
    if !context.is_trigger_source {
        for limit in std::mem::take(&mut context.support_limits) {
            session.record_unsupported_modifier_text(limit);
        }
    }

    // All source writes are complete. Consuming the writer enables ModDb reads;
    // reservation must see equipment, passives, config, and extra modifier texts.
    context.received_lines = session.received_lines();
    let mut session = session.finish_sources();
    if context.track_reads {
        session.track_modifier_reads();
    }
    if ctx.weapons.requires_giants_blood {
        session.prepare_giants_blood_dual_wielding();
    }
    let blades = session.config().multiplier("BuriedBladesInPresence");
    if blades > 0.0
        && let Some(base_limit) = skill::resolve::buried_blade_base_limit(scope)
    {
        let limit = base_limit + session.base_sum("BuriedBladeLimit");
        session.set_multiplier("BuriedBladesInPresence", blades.min(limit.floor().max(0.0)));
    }
    if session.base_sum("NearestShadeLife") > 0.0 {
        if let Some(life) = skill::resolve::shade_life_before_global_modifiers(scope) {
            session.set_stat("NearestShadeLifeCapBase", life);
        } else {
            session.set_stat("NearestShadeLifeCapBase", 0.0);
            if !context.is_trigger_source && session.base_sum("TakenFromShadeBeforeYou") > 0.0 {
                session.record_unsupported_modifier_text(
                    "NearestShadeLife: no available Shade-creating skill; Shade hit sharing capped at 0"
                        .into(),
                );
            }
        }
    }
    inject_build_multipliers(&mut session, build, data);
    inject_self_despair(&mut session, data);
    inject_trap_cooldown_rounding(&mut session, &ctx);
    inject_spirit_reservation(&mut session, scope);

    // Core owns actor-derived values; build supplies starting attributes and equipment facts.
    let class = options.inject_character_base.then(|| {
        character_base(build, data).unwrap_or(CharacterBase {
            level: build.character.level,
            strength: 0.0,
            dexterity: 0.0,
            intelligence: 0.0,
        })
    });
    session.prepare_player_stats(build.character.level, class);

    // 6c2. Equipped support gems counted by color (matching PoB2
    //      CalcSetup.lua:2015-2044) → Red/Green/BlueSupportGems multipliers (the
    //      denominator for pinned MultiplierThreshold entries like "if you have at
    //      least 10 <color> Support Gems Socketed").
    inject_support_gem_counts(&mut session, build, data);
    inject_connected_support_counts(&mut session, ctx.main.connected_supports);

    session.bridge_player_conditions();

    // Diagnostic dumps (POBR_DBG_UNSUPPORTED / ALLMODS / STAT, for parity investigation).
    stage_debug_dumps(&session);

    // Minion wiring: after every player source is injected, before perform, recognizes
    // summoning gems (a nonempty `effect_minion_list`) and wires them into
    // `Env.minions`. At the end of perform, `perform_minions` runs the same
    // offence/defence pass for every minion, landing results in
    // `OutputTable.minions`. Gate: only wired in when some active skill resolves a
    // nonempty minion_list — a non-summoning build never triggers this, zero behavior
    // impact on the existing 18 builds.
    spawn_minions(&mut session, scope);
    // "for each Minion in your Presence" counts the minions just created, or
    // the configured number.
    session.bridge_minion_presence();

    // perform fills env.player.output entirely (including every fill-stage field of
    // calc_defence — armour/evasion/ES, ailments, EHP, etc.); the full OutputTable is
    // taken, not the MinimalOutput subset (which loses defence etc.).
    session
        .finish()
        .map_err(|e| BuildError::Calc(e.to_string()))
}

/// Fully resolved inputs used by source injection. No field is filled by a later stage.
struct StageCtx<'a> {
    scope: SelectionScope<'a>,
    options: &'a DataOrchestratorOptions,
    main: ResolvedMainSkill<'a>,
    weapons: ResolvedWeapons,
    resolved_config: crate::config_resolve::ResolvedConfig,
    enemy_tier: EnemyTier,
}

/// Lord of the Wilds (`passive_keystone_lord_of_the_wilds`): a non-Unique
/// Sceptre in Weapon2 is only permitted alongside a Talisman in Weapon1 when
/// the keystone is allocated. Returns the `LeftOut` reason when Weapon2 is gated.
fn weapon2_talisman_sceptre_gate(build: &Build, data: &BuildData) -> Option<&'static str> {
    let talisman_in_main_hand = build
        .items
        .get(&EquipmentSlot::Weapon1)
        .and_then(|item| data.base_item(&item.base.to_string()))
        .is_some_and(|base| base.item_class == "Talisman");
    if !talisman_in_main_hand {
        return None;
    }
    let offhand = build.items.get(&EquipmentSlot::Weapon2)?;
    let sceptre_in_off_hand = data
        .base_item(&offhand.base.to_string())
        .is_some_and(|base| base.item_class == "Sceptre");
    if !sceptre_in_off_hand {
        return None;
    }
    if !lord_of_the_wilds_unlocked(build, data) {
        Some("requires Lord of the Wilds to equip a Sceptre alongside a Talisman")
    } else if offhand.rarity == pobr_data::item::ItemRarity::Unique {
        Some("Lord of the Wilds only permits a non-Unique Sceptre alongside a Talisman")
    } else {
        None
    }
}

/// Arcane Archery (node 55208): a Wand in Weapon2 is only permitted alongside
/// a Bow in Weapon1 when the passive is allocated. Returns the `LeftOut` reason
/// when Weapon2 is gated.
fn weapon2_bow_wand_gate(build: &Build, data: &BuildData) -> Option<&'static str> {
    let bow_in_main_hand = build
        .items
        .get(&EquipmentSlot::Weapon1)
        .and_then(|item| data.base_item(&item.base.to_string()))
        .is_some_and(|base| base.item_class == "Bow");
    if !bow_in_main_hand {
        return None;
    }
    let offhand = build.items.get(&EquipmentSlot::Weapon2)?;
    let wand_in_off_hand = data
        .base_item(&offhand.base.to_string())
        .is_some_and(|base| base.item_class == "Wand");
    if !wand_in_off_hand {
        return None;
    }
    (!arcane_archery_unlocked(build, data))
        .then_some("requires Arcane Archery to equip a Wand while wielding a Bow")
}

fn item_has_disabler_line(item: &pobr_data::item::Item, target: &str) -> bool {
    item.implicit_texts
        .iter()
        .chain(&item.modifier_texts)
        .chain(&item.enchant_texts)
        .any(|line| {
            item::weapon::clean_item_text(line)
                .trim()
                .eq_ignore_ascii_case(target)
        })
}

fn ignore_item_disablers(build: &Build) -> bool {
    matches!(
        build.config.raw_inputs.values.get("ignoreItemDisablers"),
        Some(pobr_rules::rules::config_interpreter::ConfigInputValue::Bool(true))
    )
}

/// Equipment slots disabled by another equipped item (e.g. The Bringer of Rain's
/// `"Can't use Body Armour"` or Thief's Torment's `"Can't use other Rings"`),
/// unless the build sets `ignoreItemDisablers`. Deterministic slot order makes
/// mutual disablers cycle-safe (matching PoB2 `CalcSetup.lua`).
pub(crate) fn disabled_equipment_slots(build: &Build) -> Vec<(EquipmentSlot, &'static str)> {
    if ignore_item_disablers(build) {
        return Vec::new();
    }
    let mut disabled: Vec<(EquipmentSlot, &'static str)> = Vec::new();
    let is_disabled = |slot: EquipmentSlot, list: &[(EquipmentSlot, &'static str)]| {
        list.iter().any(|(s, _)| *s == slot)
    };
    if build.items.contains_key(&EquipmentSlot::BodyArmour)
        && build.equipped_items().into_iter().any(|(slot, item)| {
            slot != EquipmentSlot::BodyArmour
                && item_has_disabler_line(item, "can't use body armour")
        })
    {
        disabled.push((
            EquipmentSlot::BodyArmour,
            "disabled by Can't use Body Armour",
        ));
    }
    const RING_SLOTS: [EquipmentSlot; 3] = [
        EquipmentSlot::Ring1,
        EquipmentSlot::Ring2,
        EquipmentSlot::Ring3,
    ];
    for owner in RING_SLOTS {
        if is_disabled(owner, &disabled) {
            continue;
        }
        let Some(item) = build.items.get(&owner) else {
            continue;
        };
        if item_has_disabler_line(item, "can't use other rings") {
            for other in RING_SLOTS {
                if other != owner
                    && build.items.contains_key(&other)
                    && !is_disabled(other, &disabled)
                {
                    disabled.push((other, "disabled by Can't use other Rings"));
                }
            }
            break;
        }
    }
    disabled
}

/// Stage 0: build view transformation (the collapsed form of what was originally a
/// chain of shadow variables) — each step clones only when it actually takes effect
/// (Cow), value-equal to mutating the build in place. Following vendor CalcSetup's
/// item pre-processing, strips inactive items and synthesizes granted skill groups.
/// Gem identities are resolved before applying type-dependent quality bonuses.
fn stage_build_view<'a>(
    build: &'a Build,
    data: &BuildData,
    affinities: bool,
    affinity_stacks: &affinity::AffinityStacksOverride,
) -> Cow<'a, Build> {
    stage_build_view_inner(build, data, Some((affinities, affinity_stacks)))
}

fn stage_build_view_inner<'a>(
    build: &'a Build,
    data: &BuildData,
    gem_quality_affinities: Option<(bool, &affinity::AffinityStacksOverride)>,
) -> Cow<'a, Build> {
    let mut build = Cow::Borrowed(build);

    // Keep disabled slots in the editable build; remove them from the prepared
    // calculation view before any support, reservation, buff or grant is read.
    if build
        .socket_groups
        .iter()
        .any(|group| group.gem_skills.iter().any(|gem| !gem.enabled))
    {
        for group in &mut build.to_mut().socket_groups {
            if group.gem_skills.iter().all(|gem| gem.enabled) {
                continue;
            }
            group.gem_requirement_levels = group
                .gem_requirement_levels
                .iter()
                .enumerate()
                .filter(|(i, _)| group.gem_skills.get(*i).is_some_and(|gem| gem.enabled))
                .map(|(_, level)| *level)
                .collect();
            group.gem_skills.retain(|gem| gem.enabled);
            group.gem_ids = group
                .gem_skills
                .iter()
                .filter_map(|gem| {
                    data.gem_effects
                        .get(&gem.skill_id)
                        .map(|link| link.gem_id.clone())
                })
                .collect();
            let active = group.gem_skills.iter().find(|gem| {
                data.granted_effects
                    .get(&gem.skill_id)
                    .is_some_and(|effect| !effect.is_support)
            });
            group.active_skill_id = active.map(|gem| gem.skill_id.clone());
            group.active_gem_level = active.map(|gem| gem.gem_level);
            group.active_gem_quality = active.map(|gem| gem.quality);
        }
    }

    let third_unlocked = additional_weapon_set_unlocked(&build, data);
    if !third_unlocked {
        if build.weapon_set == crate::build::WeaponSet::Third {
            build = Cow::Owned(build.with_weapon_set(crate::build::WeaponSet::First));
        }
        if build
            .inactive_weapons
            .contains_key(&crate::build::WeaponSet::Third)
            || build
                .inactive_weapon_set_nodes
                .contains_key(&crate::build::WeaponSet::Third)
        {
            let m = build.to_mut();
            m.inactive_weapons.remove(&crate::build::WeaponSet::Third);
            m.inactive_weapon_set_nodes
                .remove(&crate::build::WeaponSet::Third);
        }
    }
    // Disable groups with no enabled & unlocked weapon set in the calculation view so
    // locked Set 3 or all-disabled masks never inject buffs/reservations or inherit Set 1 levels.
    let active_set = build.weapon_set;
    if build.socket_groups.iter().any(|group| {
        group.enabled && effective_group_weapon_set(group, active_set, third_unlocked).is_none()
    }) {
        let m = build.to_mut();
        for group in &mut m.socket_groups {
            if group.enabled
                && effective_group_weapon_set(group, active_set, third_unlocked).is_none()
            {
                group.enabled = false;
            }
        }
    }

    let mut removed_slots: Vec<EquipmentSlot> = Vec::new();
    // Keep imported items for editing. Gate extra slots before reading any
    // grants, gem levels or other item text from this calculation's view.
    if build.items.contains_key(&EquipmentSlot::Ring3)
        && !additional_ring_slot_allocated(&build, data)
    {
        build.to_mut().items.remove(&EquipmentSlot::Ring3);
        removed_slots.push(EquipmentSlot::Ring3);
    }
    for slot in [EquipmentSlot::Coin1, EquipmentSlot::Coin2] {
        if let Some(item) = build.items.get(&slot)
            && (!prospero_coins_unlocked(&build, data)
                || data
                    .base_item(&item.base.to_string())
                    .is_none_or(|base| base.item_class != "AssassinCoin"))
        {
            build.to_mut().items.remove(&slot);
            removed_slots.push(slot);
        }
    }
    if weapon2_talisman_sceptre_gate(&build, data).is_some()
        || weapon2_bow_wand_gate(&build, data).is_some()
    {
        build.to_mut().items.remove(&EquipmentSlot::Weapon2);
        removed_slots.push(EquipmentSlot::Weapon2);
    }
    let disabled = disabled_equipment_slots(&build);
    if !disabled.is_empty() {
        let items = &mut build.to_mut().items;
        for (slot, _) in disabled {
            items.remove(&slot);
            removed_slots.push(slot);
        }
    }
    // Disable imported item-source skill groups owned by removed/disabled
    // slots while preserving group indices and manually socketed gems.
    if !removed_slots.is_empty() {
        let removed_norm: Vec<String> = removed_slots
            .iter()
            .map(|slot| granted_skills::normalized_slot(slot.id()))
            .collect();
        let active_set_num = active_set.number();
        let is_disabled_grant = |group: &crate::build::SocketGroup| {
            group.enabled
                && granted_skills::is_item_skill_source(group.source.as_deref())
                && group.slot.as_deref().is_some_and(|slot| {
                    let norm = granted_skills::normalized_slot(slot);
                    let matches_set = !matches!(norm.as_str(), "weapon1" | "weapon2")
                        || group.weapon_set.unwrap_or(active_set_num) == active_set_num;
                    matches_set && removed_norm.contains(&norm)
                })
        };
        if build.socket_groups.iter().any(is_disabled_grant) {
            for group in &mut build.to_mut().socket_groups {
                if is_disabled_grant(group) {
                    group.enabled = false;
                }
            }
        }
    }

    // Way of the Stonefist (`ascendancy_hand_wraps`, node 39595): transforms
    // equipped Gloves' Base Type to `Fists of Stone` (`ArmourTypes` 0/0/0 plus
    // `Mod[17408] HandWrapsImplicitLocalBaseEvasionAndEnergyShieldPerLevel`:
    // +3 Evasion Rating and +1 maximum Energy Shield per 2 player levels).
    // Imported builds whose Gloves are already `Fists of Stone` or
    // `Runeforged Fists of Stone` stay untouched.
    if way_of_the_stonefist_unlocked(&build, data)
        && let Some(gloves) = build.items.get(&EquipmentSlot::Gloves)
        && !is_fists_of_stone_base(gloves, data)
    {
        let gloves = build
            .to_mut()
            .items
            .get_mut(&EquipmentSlot::Gloves)
            .expect("checked above");
        gloves.base = pobr_data::item::ItemBaseId::from("Fists of Stone");
        gloves.rolled_defence = pobr_data::item::RolledDefence::default();
        if !gloves
            .implicit_texts
            .iter()
            .any(|line| line.to_ascii_lowercase().contains("per 2 player levels"))
        {
            gloves
                .implicit_texts
                .push("Has +3 to Evasion Rating per 2 player levels".to_string());
            gloves
                .implicit_texts
                .push("Has +1 to maximum Energy Shield per 2 player levels".to_string());
        }
    }

    for slot in [
        EquipmentSlot::Belt,
        EquipmentSlot::Ring1,
        EquipmentSlot::Ring2,
        EquipmentSlot::Ring3,
        EquipmentSlot::Amulet,
    ] {
        if let Some(jewellery) = build.items.get(&slot)
            && !jewellery.socketed.is_empty()
        {
            let missing = item::bonded::belt_augments(jewellery, data);
            if !missing.is_empty() {
                build
                    .to_mut()
                    .items
                    .get_mut(&slot)
                    .unwrap()
                    .enchant_texts
                    .extend(missing);
            }
        }
    }

    // Bonded modifiers of socketed Runes and Idols: the ones in effect become
    // ordinary lines of their item and the rest are removed, before anything
    // reads an item's lines.
    if let Some(resolved) = item::bonded::resolve_bonded_modifiers(&build, data) {
        build = Cow::Owned(resolved);
    }

    if let Some(resolved) = collect::resolve_granted_socket_jewels(&build, data) {
        build = Cow::Owned(resolved);
    }

    // Item-granted skills (`Grants Skill: [Level N] X`) → synthesized skill groups
    // (matching vendor CalcSetup.lua:1414-1453, which builds an independent socket
    // group; deduplicated by source, slot, skill and level — zero behavior change when
    // a PoB2-XML-pre-expanded group already exists).
    if let Some(augmented) = augment_item_granted_skills(&build, data) {
        build = Cow::Owned(augmented);
    }

    if let Some(resolved) = granted_skills::resolve_spear_throw_level(&build, data) {
        build = Cow::Owned(resolved);
    }

    // The groups of the skills the passive tree grants, at the level the
    // character's level allows; an ordinary group listing the same skill
    // stands for it.
    if let Some(resolved) = resolve_tree_granted_skills(&build, data) {
        build = Cow::Owned(resolved);
    }

    // The groups that are skills the equipment grants (their level, and the
    // ones granted without reservation), while gem qualities are still the
    // build's own: the next steps add quality to every gem.
    if let Some(marked) = mark_item_granted_skills(&build, data) {
        build = Cow::Owned(marked);
    }

    // Backfill skill_id before weapon-set binding and gem quality distribution.
    if let Some(resolved) = resolve_gem_effect_ids(&build, data) {
        build = Cow::Owned(resolved);
    }

    if let Some(bound) = skill::resolve::bind_required_weapon_sets(&build, data) {
        build = Cow::Owned(bound);
    }

    // Gem quality bonuses: "+N% to Quality of all <X> Skills" (tree small passives/items)
    // is pre-folded into each gem's quality (matching vendor's applyGemMods, which
    // stacks effect.quality onto every gem effect, CalcSetup.lua:410-435), so it applies
    // consistently at every downstream quality consumption point. Resolved skill ids
    // are required to match skill types and gem attribute requirements.
    if let Some((affinities, affinity_stacks)) = gem_quality_affinities
        && let Some(adjusted) = apply_gem_quality_bonuses(&build, data, affinities, affinity_stacks)
    {
        build = Cow::Owned(adjusted);
    }

    build
}

pub use collect::radius_jewel_membership;

/// Resolve the same active item/socket view used by the calculation pipeline.
pub fn passive_jewel_state(
    build: &Build,
    data: &BuildData,
) -> crate::jewel_tree::PassiveJewelState {
    crate::jewel_tree::passive_jewel_state(&stage_build_view_inner(build, data, None), data)
}

/// [`passive_jewel_state`] for the view [`calculate_with_data_session_prepared`]
/// returned, which already is the active item/socket view.
pub fn passive_jewel_state_in_view(
    prepared: &Build,
    data: &BuildData,
) -> crate::jewel_tree::PassiveJewelState {
    crate::jewel_tree::passive_jewel_state(prepared, data)
}

/// Resolves a missing effect id from the base gem's stable id, then its display name.
fn resolve_gem_effect_ids(build: &Build, data: &BuildData) -> Option<Build> {
    use crate::build_data::normalize_gem_name as norm;
    let pending = build
        .socket_groups
        .iter()
        .flat_map(|g| &g.gem_skills)
        .any(|gem| {
            gem.skill_id.is_empty() && (gem.base_gem_id.is_some() || gem.name_spec.is_some())
        });
    if !pending {
        return None;
    }
    let mut out: Option<Build> = None;
    for (group_index, group) in build.socket_groups.iter().enumerate() {
        let mut group_resolved = false;
        for (gem_index, gem) in group.gem_skills.iter().enumerate() {
            if !gem.skill_id.is_empty() {
                continue;
            }
            let id = gem
                .base_gem_id
                .as_deref()
                .and_then(|id| data.skill_gems.get(id))
                .and_then(|base| base.granted_effect_id.as_ref())
                .filter(|id| data.granted_effects.contains_key(*id))
                .or_else(|| {
                    let name = gem.name_spec.as_deref()?;
                    data.effect_id_by_normalized_name().get(&norm(name))
                });
            if let Some(id) = id {
                out.get_or_insert_with(|| build.clone()).socket_groups[group_index].gem_skills
                    [gem_index]
                    .skill_id = id.clone();
                group_resolved = true;
            }
        }
        if group_resolved {
            let updated_group =
                &mut out.as_mut().expect("cloned on resolution").socket_groups[group_index];
            let needs_active_refresh = updated_group
                .active_skill_id
                .as_deref()
                .and_then(|id| data.granted_effects.get(id))
                .is_none_or(|e| e.is_support);
            if needs_active_refresh
                && let Some(active) = updated_group.gem_skills.iter().find(|gem| {
                    gem.enabled
                        && !gem.skill_id.is_empty()
                        && data
                            .granted_effects
                            .get(&gem.skill_id)
                            .is_some_and(|e| !e.is_support)
                })
            {
                updated_group.active_skill_id = Some(active.skill_id.clone());
                updated_group.active_gem_level = Some(active.gem_level);
                updated_group.active_gem_quality = Some(active.quality);
            }
        }
    }
    out
}

const PRIMARY_SKILL_SNAPSHOT_INPUTS: [&str; 2] =
    ["conditionSkillIsBoosted", "conditionAmbushingSkill"];
const PRIMARY_SKILL_SNAPSHOT_CONDITIONS: [&str; 2] = ["Boosted", "AmbushingSkill"];

/// Clears primary-skill-only snapshot controls (`Boosted` and `AmbushingSkill`) when
/// evaluating a secondary Full DPS group or an unrelated trigger source skill, while
/// leaving character-wide `InStealth` and local `AncestrallyBoosted` intact.
pub(super) fn clear_primary_skill_snapshot_inputs(build: &mut Build) {
    for input_name in PRIMARY_SKILL_SNAPSHOT_INPUTS {
        build.config.raw_inputs.values.remove(input_name);
        build.config.raw_inputs.placeholders.remove(input_name);
    }
    for cond_name in PRIMARY_SKILL_SNAPSHOT_CONDITIONS {
        build.config.conditions.remove(cond_name);
    }
}

pub(in crate::calc_orchestrator) fn extract_primary_skill_snapshot(
    build: &Build,
    group_index: usize,
) -> context::PrimarySkillSnapshot {
    let raw_values = PRIMARY_SKILL_SNAPSHOT_INPUTS
        .into_iter()
        .filter_map(|key| {
            build
                .config
                .raw_inputs
                .values
                .get(key)
                .map(|val| (key, val.clone()))
        })
        .collect();
    let raw_placeholders = PRIMARY_SKILL_SNAPSHOT_INPUTS
        .into_iter()
        .filter_map(|key| {
            build
                .config
                .raw_inputs
                .placeholders
                .get(key)
                .map(|val| (key, val.clone()))
        })
        .collect();
    let conditions = PRIMARY_SKILL_SNAPSHOT_CONDITIONS
        .into_iter()
        .filter_map(|key| build.config.conditions.get(key).map(|&val| (key, val)))
        .collect();
    context::PrimarySkillSnapshot {
        group_index,
        raw_values,
        raw_placeholders,
        conditions,
    }
}

pub(in crate::calc_orchestrator) fn apply_primary_skill_snapshot(
    build: &mut Build,
    snapshot: &context::PrimarySkillSnapshot,
) {
    clear_primary_skill_snapshot_inputs(build);
    for (key, val) in &snapshot.raw_values {
        build
            .config
            .raw_inputs
            .values
            .insert((*key).to_owned(), val.clone());
    }
    for (key, val) in &snapshot.raw_placeholders {
        build
            .config
            .raw_inputs
            .placeholders
            .insert((*key).to_owned(), val.clone());
    }
    for &(key, val) in &snapshot.conditions {
        build.config.conditions.insert(key.to_owned(), val);
    }
}

/// Stage 5: session creation + runtime rule-pack injection (constants / special /
/// parser rules, buff definitions / handlers, curse priority, rounding precision).
/// Rule injection must precede any subsequent `add_item` / `add_passive_nodes` /
/// `add_gem` (each injection point's comment notes the basis).
fn stage_create_session(ctx: &StageCtx<'_>, cfg: CalcConfig) -> SourceWriter {
    let data = ctx.scope.data;
    let mut session = CalculationSession::new(ctx.weapons.base_input).with_config(cfg);
    if ctx.main.is_event {
        // Keep the character calculation, with no ordinary skill hit, use
        // rate or derived ailment DPS. The event is measured separately.
        session.add_modifiers([
            Modifier::flag(pobr_calc::calc::trigger::EVENT_RATE_UNMODELLED),
            Modifier::flag("DealNoDamage"),
        ]);
    }
    // The injection pipeline: injects the runtime constants bundle loaded by GameData
    // into calc (must come after with_config — with_config replaces cfg wholesale).
    session.set_constants(data.constants.clone());
    // The selected skill's intrinsic count is already a total. Only skills
    // without that stat need one base projectile; item/support additions must
    // still add to it. Match primary mapping's zero-value skip before sources
    // are combined, so another skill or an additional-count modifier cannot
    // suppress this fallback.
    let has_intrinsic_projectiles = ctx.main.main_skill.as_ref().is_some_and(|(skill, _, _)| {
        skill
            .base_damage
            .iter()
            .any(|stat| stat.stat == "base_number_of_projectiles" && stat.value != 0.0)
    });
    if ctx.main.skill_flags.intersects(ModFlags::PROJECTILE) && !has_intrinsic_projectiles {
        session.add_modifiers(vec![
            Modifier::number("ProjectileCount", ModType::Base, 1.0)
                .with_source("Base projectile count"),
        ]);
    }
    // Injects the data-driven ModParser engine rules (the sole parser, with the special
    // channel already compiled in). Must precede add_item/add_passive_nodes/add_gem
    // below. Missing parser_rules (an old data pack) = not injected — in that case
    // every mod is collected wholesale as Unsupported (has no effect, visible in the
    // unsupported report), with no more legacy fallback.
    if let Some(parser_rules) = &data.parser_rules {
        session.set_parser_rules(parser_rules.clone());
    }
    // Injects the built-in buff definitions + handler registry (the data/decision
    // source for env_finalize stage 6's doActorMisc-equivalent expansion). The whole
    // stage is gated by `cfg.mode_combat` — default false (B4's automatic activation is
    // its own behavior commit), so this injection is a zero behavior change.
    session.set_buff_definitions(data.buff_definitions.clone());
    session.set_buff_handler_registry(crate::handlers::shared_registry());
    // Injects the curse priority data (the data source for env_finalize stage 4
    // buff_pass's curse priority/limit, following the buff_definitions channel's
    // precedent). The whole stage is gated by `cfg.mode_buffs` — default false, so this
    // injection is a zero behavior change; missing overlay file (old data pack) = None,
    // not injected (the consumer falls back to all weights being 0).
    if let Some(curse_priority) = &data.curse_priority {
        session.set_curse_priority(curse_priority.clone());
    }
    // Deduplicated wiring: injects the rounding-precision exception table (consumed by
    // buff_pass / merge_flasks_charms's ScaleAddMod scaling; T1's write primitive uses
    // the same rule set; the overlay data mirrors the earlier hardcoded name family,
    // value-for-value equal across every cataloged entry, verified by ninja_parity).
    session.set_high_precision_rules(data.high_precision.clone());
    SourceWriter::new(session)
}

/// Stage 6: weapon base injected via HandSource — depends on stage 4's converted WeaponBase.
///
/// Weapon base is injected via HandSource (a single-pass direct pass-through — OR mode
/// is value-for-value equal to the old base_input conversion). Dual wielding (Weapon2
/// is a weapon base) assembles a second off-hand HandSource, with per-hand weapon bits
/// following WeaponBase::flags into the hand pass; data channels like
/// doubleHitsWhenDualWielding are always false. A non-weapon attack's (Shield Wall type)
/// source is off-hand (matching PoB2 CalcOffence L2418-2431).
fn stage_hand_sources(session: &mut SourceWriter, ctx: &StageCtx<'_>) {
    if let Some(wb) = ctx.weapons.hand_weapon {
        let is_off_hand_source = ctx
            .main
            .main_skill_types
            .iter()
            .any(|kind| kind == "NonWeaponAttack");
        let sources = if is_off_hand_source {
            vec![pobr_calc::calc::HandSource::off_hand(wb)]
        } else if let Some(ohb) = ctx.weapons.off_hand_weapon {
            vec![
                pobr_calc::calc::HandSource::main_hand(wb),
                pobr_calc::calc::HandSource::off_hand(ohb),
            ]
        } else {
            vec![pobr_calc::calc::HandSource::main_hand(wb)]
        };
        // A skill with its own base critical chance keeps that source. Otherwise
        // each hand uses its own weapon's locally modified base, before global
        // CriticalStrikeChance increases. The main-hand value also serves the
        // preliminary unscoped offence pass; the off-hand pass replaces it.
        let skill_has_own_crit = ctx
            .main
            .main_skill
            .as_ref()
            .is_some_and(|(skill, _, _)| skill.crit_chance.is_some_and(|c| c > 0.0));
        if !skill_has_own_crit {
            for source in &sources {
                let off_hand = source.label == pobr_calc::HandTag::OffHand;
                let slot = if off_hand { "weapon2" } else { "weapon1" };
                let origin =
                    ModifierSource::new(SourceId::new(SourceKind::Item, format!("{slot}.base")))
                        .with_slot(slot)
                        .with_raw_text(format!("weapon base crit {}%", source.weapon.crit_chance));
                session.add_modifiers(vec![
                    Modifier::number(
                        "SkillBaseCritChance",
                        ModType::Base,
                        source.weapon.crit_chance,
                    )
                    .with_tag(pobr_calc::ModTag::condition("OffHandAttack", !off_hand))
                    .with_origin(origin.clone()),
                ]);
                // Weapon-base overrides do not replace an unarmed, shield or
                // skill-defined source, even with a weapon equipped.
                if source.weapon.flags.intersects(ModFlags::WEAPON) {
                    session.add_modifiers(vec![
                        Modifier::flag("UsesWeaponBaseCritChance")
                            .with_tag(pobr_calc::ModTag::condition("OffHandAttack", !off_hand))
                            .with_origin(origin),
                    ]);
                }
            }
        }
        session.set_hand_sources(sources, false);
    }
}

/// Stage 7: cooldown-bypass flag injection (determined in stage 4; `CooldownBypass`'s single source).
fn stage_cooldown_bypass(session: &mut SourceWriter, ctx: &StageCtx<'_>) {
    if ctx.weapons.bypasses_cooldown {
        let origin =
            ModifierSource::new(SourceId::new(SourceKind::SkillGem, "skill.cooldownBypass"))
                .with_raw_text("skill bypasses cooldown (consumes charges on use)");
        let mut modifier = Modifier::flag("CooldownBypass").with_origin(origin);
        if let Some((_, _, skill_id)) = ctx.main.main_skill {
            modifier = modifier.with_tag(pobr_calc::ModTag::SkillName {
                names: vec![skill::resolve::skill_name_from_id(skill_id)],
            });
        }
        session.add_modifiers(vec![modifier]);
    }
}

/// Vendor's `ModStore:ScaleAddMod` numeric scaling semantics (ModStore.lua:70-79):
/// `m_modf(round(v × scale, 2))` — rounds to 2 decimal places first, then truncates.
fn scale_trunc_2dp(value: f64, scale: f64) -> f64 {
    pobr_rules::skill_env::scale_trunc_2dp(value, scale)
}

/// Diagnostic dumps (gated by env vars, for parity investigation; read-only, doesn't mutate session).
fn stage_debug_dumps(session: &CalculationSession) {
    // Diagnostic: POBR_DBG_UNSUPPORTED=1 dumps every unparsed modifier text (for parity investigation).
    if pobr_calc::dbg_env!("POBR_DBG_UNSUPPORTED").is_some() {
        for t in session.unsupported_modifier_texts() {
            eprintln!("[POBR_UNSUP] {t}");
        }
    }
    // Diagnostic: POBR_DBG_ALLMODS=1 dumps the entire player ModDb (for diffing the
    // full mod set between engine and legacy ingest; used to locate fork(a) ingest
    // divergences). Sorted by name prefix to make sort+diff easy.
    if pobr_calc::dbg_env!("POBR_DBG_ALLMODS").is_some() {
        for m in session.all_mods() {
            eprintln!(
                "[POBR_ALLMOD] {:?} {:?} {:?} flags={:?} kw={:?} tags={:?}",
                m.name, m.mod_type, m.value, m.flags, m.keyword_flags, m.tags
            );
        }
    }
    // Diagnostic: POBR_DBG_STAT=<ModName> dumps every modifier for that stat, per source (for parity investigation).
    if let Some(stat) = pobr_calc::dbg_env!("POBR_DBG_STAT") {
        for m in session.mods_named(stat) {
            eprintln!(
                "[POBR_DBG] {stat} {:?} {:?} tags={:?} src={:?} origin={:?}",
                m.mod_type,
                m.value,
                m.tags,
                m.source,
                m.origin.as_ref().map(|o| &o.source_id)
            );
        }
    }
}

/// The minion of the main skill: the monster its gem chose, if it chose one,
/// otherwise the first minion the skill summoned.
pub fn main_skill_minion<'a>(
    build: &Build,
    data: &BuildData,
    output: &'a OutputTable,
) -> Option<&'a pobr_calc::calc::MinionOutput> {
    if output.minions.is_empty() {
        return None;
    }
    let prepared = prepared_build_view(build, data, &Default::default());
    main_skill_minion_in_view(&prepared, data, output)
}

/// [`main_skill_minion`] for the view [`calculate_with_data_session_prepared`]
/// returned: the minion is found in the view the calculation used, so the
/// answer follows the calculation's own options, and the build is not prepared
/// again.
pub fn main_skill_minion_in_view<'a>(
    prepared: &Build,
    data: &BuildData,
    output: &'a OutputTable,
) -> Option<&'a pobr_calc::calc::MinionOutput> {
    if output.minions.is_empty() {
        return None;
    }
    let (group_index, ordinal, skill_id) = main_skill_selection_in_view(prepared, data)?;
    let group = prepared.socket_groups.get(group_index)?;
    if !group.enabled {
        return None;
    }
    let effect = pobr_rules::skill_env::group_active_effects_with_sets(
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
    )
    .nth(ordinal.checked_sub(1)?)?;
    let chosen = group
        .gem_skills
        .get(effect.gem_index)
        .and_then(|gem| gem.minion.as_deref());
    let enabled_group_index = prepared.socket_groups[..group_index]
        .iter()
        .filter(|group| group.enabled)
        .count();
    let origin = (enabled_group_index, effect.gem_index);
    let summoned = |minion: &&pobr_calc::calc::MinionOutput| {
        minion.summoned_by == skill_id && minion.summoner.is_none_or(|summoner| summoner == origin)
    };
    chosen
        .and_then(|id| {
            output
                .minions
                .iter()
                .filter(summoned)
                .find(|minion| minion.minion_id == id)
        })
        .or_else(|| output.minions.iter().find(summoned))
        .or_else(|| {
            group.is_used_by_squire(data, &skill_id).then(|| {
                output.minions.iter().find(|minion| {
                    minion.summoned_by == pobr_rules::skill_env::SQUIRE_SUMMON_ID
                        && minion
                            .summoner
                            .is_some_and(|(g, _)| g == enabled_group_index)
                })
            })?
        })
}

/// Weapon set used to evaluate `group`: the build's active set when `group` is enabled
/// there, otherwise its first enabled (and unlocked) weapon set, or `None` if disabled
/// in every unlocked set.
pub(crate) fn effective_group_weapon_set(
    group: &crate::SocketGroup,
    active: crate::WeaponSet,
    third_unlocked: bool,
) -> Option<crate::WeaponSet> {
    if (active != crate::WeaponSet::Third || third_unlocked) && group.active_in_weapon_set(active) {
        return Some(active);
    }
    let avail = group.weapon_set_availability();
    crate::WeaponSet::ALL
        .into_iter()
        .find(|&set| avail[set.index()] && (set != crate::WeaponSet::Third || third_unlocked))
}

/// enable_third_weapon_set (Manifold Master, base/passive_tree.json node 50042).
/// Only a passive carrying "Gain an additional Weapon Set" unlocks the third
/// weapon set in the calculation view.
pub(crate) fn additional_weapon_set_unlocked(build: &Build, data: &BuildData) -> bool {
    let nodes = &data.passive_nodes;
    build.tree.allocated_nodes.iter().any(|id| {
        nodes.get(&id.0).is_some_and(|node| {
            node.stats.iter().any(|s| {
                skill::resolve::clean_grant_text(s)
                    .trim()
                    .eq_ignore_ascii_case("gain an additional weapon set")
            })
        })
    })
}

/// has_ascendancy_assassin_contracts (Prospero's Blade, base/passive_tree.json).
/// A custom modifier cannot grant the Assassin's equipment slots.
fn prospero_coins_unlocked(build: &Build, data: &BuildData) -> bool {
    build.tree.allocated_nodes.iter().any(|id| {
        data.passive_nodes
            .get(&id.0)
            .is_some_and(|node| node.id == "AscendancyShadow1Notable5")
    })
}

/// Lord of the Wilds (passive_keystone_lord_of_the_wilds, node 61942).
/// Only an allocated passive carrying "You can equip a non-Unique Sceptre
/// while wielding a Talisman" allows a non-Unique Sceptre in Weapon2 alongside
/// a Talisman in Weapon1.
pub(crate) fn lord_of_the_wilds_unlocked(build: &Build, data: &BuildData) -> bool {
    let nodes = &data.passive_nodes;
    build.tree.allocated_nodes.iter().any(|id| {
        nodes.get(&id.0).is_some_and(|node| {
            node.stats.iter().any(|s| {
                skill::resolve::clean_grant_text(s)
                    .trim()
                    .eq_ignore_ascii_case(
                        "you can equip a non-unique sceptre while wielding a talisman",
                    )
            })
        })
    })
}

/// Arcane Archery (node 55208): allows equipping a Wand in Weapon2 alongside a Bow.
pub(crate) fn arcane_archery_unlocked(build: &Build, data: &BuildData) -> bool {
    let nodes = &data.passive_nodes;
    build
        .tree
        .allocated_nodes
        .iter()
        .filter_map(|id| nodes.get(&id.0))
        .chain(collect::granted_passive_defs(build, data))
        .any(|node| {
            node.stats.iter().any(|s| {
                skill::resolve::clean_grant_text(s)
                    .trim()
                    .eq_ignore_ascii_case("you can equip a wand while wielding a bow")
            })
        })
}

/// Way of the Stonefist (`ascendancy_hand_wraps`, node 39595).
pub(crate) fn way_of_the_stonefist_unlocked(build: &Build, data: &BuildData) -> bool {
    let nodes = &data.passive_nodes;
    build
        .tree
        .allocated_nodes
        .iter()
        .filter_map(|id| nodes.get(&id.0))
        .chain(collect::granted_passive_defs(build, data))
        .any(|node| {
            node.stats.iter().any(|s| {
                skill::resolve::clean_grant_text(s)
                    .trim()
                    .eq_ignore_ascii_case(
                        "gloves you equip have their base type transformed to fists of stone while equipped, and",
                    )
            })
        })
}

fn is_fists_of_stone_base(item: &pobr_data::item::Item, data: &BuildData) -> bool {
    let raw = item.base.to_string();
    if raw.to_ascii_lowercase().contains("fists of stone") {
        return true;
    }
    data.base_item(&raw).is_some_and(|base| {
        matches!(
            base.name.as_str(),
            "Fists of Stone" | "Runeforged Fists of Stone"
        )
    })
}

#[cfg(test)]
fn test_context(data: &BuildData) -> CalculationContext {
    CalculationContext::new(data, &DataOrchestratorOptions::default())
}

#[cfg(test)]
mod tests;

#[cfg(all(feature = "test-real-data", not(test)))]
#[doc(hidden)]
#[path = "../../tests/real_data/orchestrator.rs"]
pub mod real_data;

#[cfg(test)]
pub(crate) fn synthetic_calculate(
    build: &Build,
    options: &OrchestratorOptions,
) -> Result<OutputTable, BuildError> {
    let data = crate::synthetic_build_data();
    perform_text_session(text_session_with_data(
        build,
        options,
        data.constants,
        data.parser_rules.unwrap(),
    )?)
}
