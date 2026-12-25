//! The pobr-cli library layer: each subcommand is implemented as a pure
//! function (an input struct -> an output struct plus `Result`), for easy
//! unit testing and reuse. `main.rs` only handles IO glue (arg parsing,
//! reading a file / stdin, printing JSON).
//!
//! Subcommands:
//! - [`calculate`]: builds a [`CalculationSession`] from a base [`MinimalInput`]
//!   plus modifier text, and returns the key fields plus unsupported text after `perform_minimal`.
//! - [`parse_mod`]: the data-driven engine parses a single modifier line, returning a serializable parse report.
//! - [`parse_item`]: calls [`pobr_rules::ingest::item_text::parse_item_text`] plus
//!   [`pobr_rules::ingest::item::ingest_item_with_ctx`] to actually parse raw item
//!   text, outputting JSON (the parsed modifiers / sections / unsupported text).
//! - [`encode_code`] / [`decode_code`]: wrap PoB Build Code encoding/decoding.
//! - [`calculate_build_detailed`]: a full build from its code, with the
//!   breakdowns of the stats asked for ([`render_breakdowns`] prints them).
//! - [`Locale`]: `--lang`, mod and item lines in one of the data pack's
//!   locales on input, and the reports' English lines shown in it.

use std::path::PathBuf;

use pobr_build::{
    Build, BuildData, DataOrchestratorOptions, ImportedBuild, calculate_with_data_session,
    diagnose_tree_version, import_build_from_code_with_classes,
};
use pobr_calc::calc::{MinimalInput, MinimalOutput, OutputTable};
use pobr_calc::{ActorRef, ModTag, ModValue, Modifier};
use pobr_data::item::EquipmentSlot;
use pobr_data::modifier::{KeywordFlags, ModFlags, ModType};
use pobr_data::monster::EnemyTier;
use pobr_gamedata::GameData;
use pobr_rules::ingest::item::ingest_item_with_ctx;
use pobr_rules::ingest::item_text::{ItemTextError, parse_item_text};
use pobr_rules::parse::mod_parser::{CompiledParserRules, ParseCtx, ParseStatus, parse_mod_engine};
use pobr_rules::session::CalculationSession;
use serde::Serialize;
use thiserror::Error;

pub mod audit_cmd;
mod breakdown;
pub mod build_cmd;
pub mod build_edit_cmd;
pub mod calc_cmd;
pub mod catalog_cmd;
pub mod checkpoint_cmd;
pub mod config_cmd;
pub mod craft_cmd;
pub mod data_cmd;
pub mod debug_cmd;
pub mod doctor_cmd;
pub mod econ_cmd;
pub mod error;
pub mod ground_cmd;
pub mod io;
pub mod item_cmd;
pub mod live_net;
mod locale;
pub mod lookup_cmd;
pub mod mod_i18n_cmd;
pub mod ninja_cmd;
pub mod optimize_cmd;
pub mod output;
pub mod plan_cmd;
pub(crate) mod planner_fmt;
pub mod regex_cmd;
pub mod runtime;
pub mod session;
pub mod setup_cmd;
pub mod skill_cmd;
pub mod skills;
pub mod solve_cmd;
pub mod trade_cmd;
pub mod trade_live_cmd;
pub mod tree_cmd;
mod usage;
pub mod what_if_cmd;

use locale::Origins;

pub use breakdown::{BuildDetail, StatBreakdownEntry, render_breakdowns};
pub use locale::{
    Locale, SOURCE_LANGUAGE, SUPPLEMENT_FOOTNOTE, SUPPLEMENT_MARKER, TypedInput,
    available_languages, render_build_text,
};

/// The unified error type for the CLI library layer.
#[derive(Debug, Error)]
pub enum CliError {
    /// Modifier text couldn't be parsed (from `pobr_rules::parse::mod_parser`).
    #[error("modifier parse error: {0}")]
    ModParse(String),
    /// Build Code encoding/decoding failed.
    #[error("build code error: {0}")]
    BuildCode(#[from] pobr_build::BuildCodeError),
    /// JSON serialization failed.
    #[error("json serialization error: {0}")]
    Json(#[from] serde_json::Error),
    /// Structural parsing of raw item text failed (empty input / missing Rarity / missing base).
    #[error("item text parse error: {0}")]
    ItemText(#[from] ItemTextError),
    /// Build parsing / calc orchestration failed (from pobr-build).
    #[error("build error: {0}")]
    Build(#[from] pobr_build::BuildError),
    /// Game data failed to load (missing data dir / JSON deserialization failure).
    #[error("game data load error: {0}")]
    GameData(#[from] pobr_gamedata::LoadError),
    /// `--lang` names a language the data pack does not provide.
    #[error("unknown language {code:?}; available: {}", .available.join(", "))]
    UnknownLanguage {
        /// The code asked for.
        code: String,
        /// English and the locales the data pack declares.
        available: Vec<String>,
    },
    /// A locale package could not be read.
    #[error("locale error: {0}")]
    Locale(String),
}

// calculate

/// Input for the `calculate` subcommand.
#[derive(Debug, Clone)]
pub struct CalculateRequest {
    /// Base attribute input (life / mana / resistances / accuracy / enemy evasion / hit / action rate).
    pub input: MinimalInput,
    /// The modifier text to apply (PoB-compatible English).
    pub modifier_texts: Vec<String>,
}

/// The key output fields from `calculate` (serializable to JSON).
#[derive(Debug, Clone, Serialize)]
pub struct CalculateOutput {
    pub life: f64,
    pub mana: f64,
    pub fire_resistance: f64,
    pub cold_resistance: f64,
    pub lightning_resistance: f64,
    pub crit_chance: f64,
    pub crit_multiplier: f64,
    pub total_hit_avg: f64,
    pub hit_chance: f64,
    pub action_rate: f64,
    pub dps: f64,
}

impl From<&MinimalOutput> for CalculateOutput {
    fn from(o: &MinimalOutput) -> Self {
        Self {
            life: o.life,
            mana: o.mana,
            fire_resistance: o.fire_resistance,
            cold_resistance: o.cold_resistance,
            lightning_resistance: o.lightning_resistance,
            crit_chance: o.crit_chance,
            crit_multiplier: o.crit_multiplier,
            total_hit_avg: o.total_hit_avg,
            hit_chance: o.hit_chance,
            action_rate: o.action_rate,
            dps: o.dps,
        }
    }
}

/// The `calculate` result: output fields plus unsupported modifier text
/// (recognized text the parser refused to aggregate).
#[derive(Debug, Clone, Serialize)]
pub struct CalculateResult {
    pub output: CalculateOutput,
    pub unsupported: Vec<String>,
}

/// Runs the minimal calculation: builds a [`CalculationSession`] (injecting
/// the engine rules and runtime constants from the default data directory),
/// applies the modifier text, then calls `perform_minimal`.
///
/// The engine **never errors** on unrecognized text — it's collected into
/// `unsupported` without blocking the calculation; [`CliError::ModParse`] is
/// only returned when the default data directory is missing or rule
/// compilation fails.
pub fn calculate(req: &CalculateRequest) -> Result<CalculateResult, CliError> {
    perform_minimal_session(minimal_session(req)?)
}

/// [`calculate`] using an explicit [`GameData`] (directory or `--data-pack`).
pub fn calculate_with_game_data(
    req: &CalculateRequest,
    game: &GameData,
) -> Result<CalculateResult, CliError> {
    perform_minimal_session(minimal_session_with_game_data(req, game)?)
}

fn perform_minimal_session(mut session: CalculationSession) -> Result<CalculateResult, CliError> {
    let output = session
        .perform_minimal()
        .map_err(|e| CliError::ModParse(e.to_string()))?;
    let unsupported = session.unsupported_modifier_texts().to_vec();

    Ok(CalculateResult {
        output: CalculateOutput::from(&output),
        unsupported,
    })
}

/// [`calculate`]'s session with the modifier text applied, not yet performed.
fn minimal_session(req: &CalculateRequest) -> Result<CalculationSession, CliError> {
    build_minimal_session(req, default_constants()?, default_rules()?.rules.clone())
}

fn minimal_session_with_game_data(
    req: &CalculateRequest,
    game: &GameData,
) -> Result<CalculationSession, CliError> {
    let constants = std::sync::Arc::new(pobr_build::load_runtime_constants(game)?);
    let rules = ParseModRules::from_game_data(game)?.rules;
    build_minimal_session(req, constants, rules)
}

fn build_minimal_session(
    req: &CalculateRequest,
    constants: std::sync::Arc<pobr_data::catalog::RuntimeConstants>,
    rules: std::sync::Arc<CompiledParserRules>,
) -> Result<CalculationSession, CliError> {
    let mut session = CalculationSession::new(req.input);
    // The imported runtime constants (the monster-level ailment / poise tables
    // have no Rust copy) and the engine rules (the sole parser) — fail-fast if
    // the data is missing, rather than silently computing zero thresholds or
    // treating every mod line as Unsupported.
    session.set_constants(constants);
    session.set_parser_rules(rules);
    // A blank line holds no modifier.
    session
        .add_modifier_texts(
            req.modifier_texts
                .iter()
                .filter(|text| !text.trim().is_empty()),
        )
        .map_err(|e| CliError::ModParse(e.to_string()))?;
    Ok(session)
}

/// Renders a [`CalculateResult`] as a pretty-printed JSON string. With a
/// `locale`, mod lines written in it are read as their English canonical
/// lines, and unsupported lines are reported as they were typed.
pub fn calculate_json(req: &CalculateRequest, locale: Option<&Locale>) -> Result<String, CliError> {
    render_calculate_json(req, locale, calculate)
}

/// [`calculate_json`] using an explicit [`GameData`] (directory or `--data-pack`).
pub fn calculate_json_with_game_data(
    req: &CalculateRequest,
    game: &GameData,
    locale: Option<&Locale>,
) -> Result<String, CliError> {
    render_calculate_json(req, locale, |r| calculate_with_game_data(r, game))
}

fn render_calculate_json(
    req: &CalculateRequest,
    locale: Option<&Locale>,
    run: impl FnOnce(&CalculateRequest) -> Result<CalculateResult, CliError>,
) -> Result<String, CliError> {
    let Some(locale) = locale else {
        return Ok(serde_json::to_string_pretty(&run(req)?)?);
    };
    let typed = locale.parse_lines(&req.modifier_texts);
    let req = CalculateRequest {
        input: req.input,
        modifier_texts: typed.lines.clone(),
    };
    let mut result = run(&req)?;
    locale.localize_calculate(&mut result, &typed);
    Ok(serde_json::to_string_pretty(&result)?)
}

// parse-mod

/// A serializable summary of a single modifier.
#[derive(Debug, Clone, Serialize)]
pub struct ModSummary {
    /// Stable stat name (e.g. `MaximumLife`).
    pub name: String,
    /// Aggregation type (`Base` / `Inc` / `More` / ...).
    pub mod_type: String,
    /// The numeric value (`None` for text-valued modifiers).
    pub value: Option<f64>,
    /// The raw source text.
    pub source: Option<String>,
}

/// The `parse-mod` parse report.
#[derive(Debug, Clone, Serialize)]
pub struct ParseModReport {
    /// `Parsed` or `Unsupported`.
    pub status: String,
    /// The list of parsed modifiers.
    pub mods: Vec<ModSummary>,
    /// The raw text that couldn't be recognized/classified (present only when `Unsupported`).
    pub unparsed: Option<String>,
}

/// The parser rule context, compiled once at startup and reused (the
/// data-driven engine, the sole parser).
///
/// Built from [`GameData`] as `overlay/mod_parser_rules.json` plus special
/// entries (three sources stitched together via [`RuleSet`]), compiled via
/// [`CompiledParserRules::compile_with_special`].
///
/// [`RuleSet`]: pobr_gamedata::ruleset::RuleSet
pub struct ParseModRules {
    rules: std::sync::Arc<CompiledParserRules>,
}

impl ParseModRules {
    /// Compiles the parser rules from game data (the six parse-rule tables plus the special channel).
    ///
    /// Raises [`CliError::ModParse`] if `overlay/mod_parser_rules.json` is
    /// missing (an old data pack) or compilation fails (an invalid pattern /
    /// a duplicate id) — with the legacy parser removed, there's no fallback
    /// path, so failing fast beats silently marking everything Unsupported.
    pub fn from_game_data(data: &GameData) -> Result<Self, CliError> {
        let doc = data.mod_parser_rules()?.ok_or_else(|| {
            CliError::ModParse(
                "data directory is missing overlay/mod_parser_rules.json (parse rule tables)"
                    .into(),
            )
        })?;
        let ruleset = data.load_ruleset()?;
        let (special_primary, special_vendor) = ruleset.special_mod_slices();
        let weapon_types = pobr_data::catalog::WeaponTypeTable(data.weapon_types()?);
        let rules = CompiledParserRules::compile_for_tables_with_vendor(
            &doc,
            special_primary,
            special_vendor,
            &weapon_types,
            data.skill_type_table()?.clone(),
        )
        .map_err(|e| CliError::ModParse(format!("parser rule compilation failed: {e:?}")))?;
        Ok(Self {
            rules: std::sync::Arc::new(rules),
        })
    }

    /// Reuses the parser rules already compiled during [`BuildData::load`].
    fn from_build_data(build_data: &BuildData) -> Result<Self, CliError> {
        build_data
            .parser_rules
            .clone()
            .map(|rules| Self { rules })
            .ok_or_else(|| {
                CliError::ModParse(
                    "data directory is missing overlay/mod_parser_rules.json (parse rule tables)"
                        .into(),
                )
            })
    }

    /// The engine's parse context (consumed by [`ingest_item_with_ctx`], etc).
    fn ctx(&self) -> ParseCtx<'_> {
        ParseCtx::with_engine(&self.rules)
    }
}

/// The default rules, cached in-process (from the repo data directory `pobr_gamedata::try_current_data_dir()`).
///
/// Used by entry points with no `data_dir` parameter ([`parse_mod`] /
/// [`calculate`] / [`parse_item`], etc); a load/compile failure is cached as
/// an error and returned on every call (fail-fast, never silent).
fn default_rules() -> Result<&'static ParseModRules, CliError> {
    use std::sync::LazyLock;
    static RULES: LazyLock<Result<ParseModRules, String>> = LazyLock::new(|| {
        let dir = pobr_gamedata::try_current_data_dir().map_err(|e| e.to_string())?;
        let data = GameData::new(dir);
        ParseModRules::from_game_data(&data).map_err(|e| e.to_string())
    });
    RULES
        .as_ref()
        .map_err(|e| CliError::ModParse(format!("failed to load default parse rules: {e}")))
}

/// The default data directory's runtime constants, loaded once.
fn default_constants() -> Result<std::sync::Arc<pobr_data::catalog::RuntimeConstants>, CliError> {
    use std::sync::LazyLock;
    static CONSTANTS: LazyLock<
        Result<std::sync::Arc<pobr_data::catalog::RuntimeConstants>, String>,
    > = LazyLock::new(|| {
        let dir = pobr_gamedata::try_current_data_dir().map_err(|e| e.to_string())?;
        let data = GameData::new(dir);
        pobr_build::load_runtime_constants(&data)
            .map(std::sync::Arc::new)
            .map_err(|e| e.to_string())
    });
    CONSTANTS
        .as_ref()
        .cloned()
        .map_err(|e| CliError::ModParse(format!("failed to load runtime constants: {e}")))
}

/// Parses a single modifier text (using the default data directory's rules).
///
/// The engine **never errors** on unrecognized text — it returns
/// `status == "Unsupported"` with the raw text in `unparsed`.
/// [`CliError::ModParse`] is only returned when the data directory is
/// missing or rule compilation fails.
pub fn parse_mod(text: &str) -> Result<ParseModReport, CliError> {
    parse_mod_with_data(text, default_rules()?)
}

/// Parses a single modifier text (explicit rules, the production path).
pub fn parse_mod_with_data(text: &str, rules: &ParseModRules) -> Result<ParseModReport, CliError> {
    let outcome = parse_mod_engine(text, &rules.rules);

    let status = match outcome.status {
        ParseStatus::Parsed => "Parsed",
        ParseStatus::Unsupported => "Unsupported",
    };

    let mods = outcome
        .mods
        .iter()
        .map(|m| ModSummary {
            name: m.name.to_string(),
            mod_type: format!("{:?}", m.mod_type),
            value: match &m.value {
                ModValue::Number(n) => Some(*n),
                ModValue::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
                // Text/nested payloads have no scalar value (nested mods are
                // forwarded by the orchestration layer, not expanded in this summary).
                ModValue::Text(_) | ModValue::NestedMods(_) => None,
            },
            source: m.source.clone(),
        })
        .collect();

    Ok(ParseModReport {
        status: status.to_string(),
        mods,
        unparsed: outcome.unparsed,
    })
}

/// Renders a [`ParseModReport`] as a pretty-printed JSON string.
///
/// `data_dir` points at a version data directory; parser rules are compiled
/// from it once. With a `locale`, a line written in it is parsed as its
/// English canonical line.
pub fn parse_mod_json(
    text: &str,
    data_dir: &std::path::Path,
    locale: Option<&Locale>,
) -> Result<String, CliError> {
    parse_mod_json_with_game_data(text, &GameData::new(data_dir), locale)
}

/// [`parse_mod_json`] using an explicit [`GameData`] (directory or `--data-pack`).
pub fn parse_mod_json_with_game_data(
    text: &str,
    data: &GameData,
    locale: Option<&Locale>,
) -> Result<String, CliError> {
    let rules = ParseModRules::from_game_data(data)?;
    let report = parse_mod_with_data(&canonical_line(text, locale), &rules)?;
    Ok(serde_json::to_string_pretty(&report)?)
}

// explain-mod (mod anatomy)
//
// Difference from parse-mod: parse-mod only gives name/type/value/source, and
// **drops flags and tags** — but tags (Condition / Multiplier / PerStat /
// SkillTypes / SlotName, ...) are exactly what makes a mod line "under what
// circumstances does it apply, and how does it scale" (the layer behind
// PoB2's "everything is a tagged Mod"). explain-mod lays these out and
// explains them in plain language, so "how does this mod line actually
// work" is visible right on the command line.

/// A plain-language explanation of a single tag.
#[derive(Debug, Clone, Serialize)]
pub struct TagExplain {
    /// The tag category (`Condition` / `Multiplier` / `PerStat` / ...).
    pub kind: String,
    /// A human-readable explanation of its semantics.
    pub detail: String,
}

/// The "anatomy" of a single modifier — everything [`ModSummary`] has, plus
/// flags / keyword_flags / tags (a mod line's conditions and scaling), and a
/// one-line plain-language summary.
#[derive(Debug, Clone, Serialize)]
pub struct ModAnatomy {
    /// Stable stat name (e.g. `FireDamage`).
    pub name: String,
    /// Aggregation type (`BASE` / `INC` / `MORE` / `FLAG` / `OVERRIDE` / `LIST`).
    pub mod_type: String,
    /// The numeric value (`None` for text / nested payloads).
    pub value: Option<f64>,
    /// The text payload (`ModValue::Text` / a nested-mod hint; `None` for numeric values).
    pub text_value: Option<String>,
    /// The matched [`ModFlags`] names (e.g. `Attack` / `Melee` / `Bow`); empty = no flag constraint.
    pub flags: Vec<String>,
    /// The matched [`KeywordFlags`] names (e.g. `Aura` / `Curse` / `Poison`); empty = none.
    pub keyword_flags: Vec<String>,
    /// The tag explanations (the mod line's conditions and scaling); empty = always applies unconditionally.
    pub tags: Vec<TagExplain>,
    /// The raw source text.
    pub source: Option<String>,
    /// A one-line plain-language summary.
    pub plain: String,
}

/// The `explain-mod` anatomy report.
#[derive(Debug, Clone, Serialize)]
pub struct ExplainModReport {
    /// The raw input modifier text.
    pub input: String,
    /// `Parsed` or `Unsupported`.
    pub status: String,
    /// The anatomy of each parsed modifier.
    pub mods: Vec<ModAnatomy>,
    /// The raw text that couldn't be recognized/classified (present only when `Unsupported`).
    pub unparsed: Option<String>,
}

/// Dissects a single modifier text: after parsing, lays out every field of
/// each [`Modifier`] (including flags / tags), with a plain-language
/// explanation. `rules` is the same as in [`parse_mod_with_data`].
pub fn explain_mod(text: &str, rules: &ParseModRules) -> Result<ExplainModReport, CliError> {
    let outcome = parse_mod_engine(text, &rules.rules);

    let status = match outcome.status {
        ParseStatus::Parsed => "Parsed",
        ParseStatus::Unsupported => "Unsupported",
    };

    let mods = outcome.mods.iter().map(anatomy_of).collect();

    Ok(ExplainModReport {
        input: text.to_string(),
        status: status.to_string(),
        mods,
        unparsed: outcome.unparsed,
    })
}

/// Breaks a [`Modifier`] apart into a serializable [`ModAnatomy`].
fn anatomy_of(m: &Modifier) -> ModAnatomy {
    let (value, text_value) = match &m.value {
        ModValue::Number(n) => (Some(*n), None),
        ModValue::Bool(b) => (Some(if *b { 1.0 } else { 0.0 }), None),
        ModValue::Text(t) => (None, Some(t.clone())),
        ModValue::NestedMods(_) => (None, Some("<nested modifier payload>".to_string())),
    };
    let tags: Vec<TagExplain> = m.tags.iter().map(explain_tag).collect();
    let plain = plain_summary(m, &tags);
    ModAnatomy {
        name: m.name.to_string(),
        mod_type: m.mod_type.as_trace_label().to_string(),
        value,
        text_value,
        flags: mod_flag_names(m.flags),
        keyword_flags: keyword_flag_names(m.keyword_flags),
        tags,
        source: m.source.clone(),
        plain,
    }
}

/// [`ModFlags`] bits -> name list (individual bits only, no masks).
fn mod_flag_names(flags: ModFlags) -> Vec<String> {
    flags.names()
}

/// [`KeywordFlags`] bits -> name list (with the `MatchAll` marker).
fn keyword_flag_names(flags: KeywordFlags) -> Vec<String> {
    let mut names = flags.names();
    if flags.requires_match_all() {
        names.push("MatchAll".to_string());
    }
    names
}

/// The suffix for a cross-actor value lookup (empty string for the same actor).
fn actor_label(actor: Option<ActorRef>) -> &'static str {
    match actor {
        None => "",
        Some(ActorRef::Player) => "player-side ",
        Some(ActorRef::Parent) => "parent-actor-side ",
        Some(ActorRef::Minion) => "minion-side ",
    }
}

/// A single [`ModTag`] -> a plain-language explanation.
fn explain_tag(tag: &ModTag) -> TagExplain {
    match tag {
        ModTag::Condition {
            var,
            negated,
            actor,
        } => TagExplain {
            kind: "Condition".to_string(),
            detail: format!(
                "only in effect when the {}condition `{}` is {}",
                actor_label(*actor),
                var,
                if *negated { "false" } else { "true" }
            ),
        },
        ModTag::ConditionAnyOf { vars, negated } => TagExplain {
            kind: "ConditionAnyOf".to_string(),
            detail: format!(
                "only in effect when {} of the conditions {} {}",
                if *negated { "none" } else { "any" },
                vars.iter()
                    .map(|v| format!("`{v}`"))
                    .collect::<Vec<_>>()
                    .join("/"),
                if *negated { "hold" } else { "holds" }
            ),
        },
        ModTag::Multiplier {
            var,
            div,
            limit,
            actor,
            limit_var,
            limit_actor,
            invert,
            limit_total,
        } => {
            let mut detail = if *div == 1.0 {
                format!("scales per point of {}`{var}`", actor_label(*actor))
            } else {
                format!(
                    "scales per {div} point(s) of {}`{var}`",
                    actor_label(*actor)
                )
            };
            let cap = if *limit_total { "total" } else { "count" };
            if let Some(l) = limit {
                detail.push_str(&format!(", {cap} capped at {l}"));
            } else if let Some(lv) = limit_var {
                detail.push_str(&format!(
                    ", {cap} capped at {}`{lv}`",
                    actor_label(*limit_actor)
                ));
            }
            if *invert {
                detail.push_str(", inverted (1/n)");
            }
            TagExplain {
                kind: "Multiplier".to_string(),
                detail,
            }
        }
        ModTag::PerStat {
            stat,
            div,
            limit,
            limit_var,
            actor,
        } => {
            let mut detail = if *div == 1.0 {
                format!(
                    "scales by the {}computed stat `{stat}`",
                    actor_label(*actor)
                )
            } else {
                format!(
                    "scales by the {}computed stat `{stat}` / {div}",
                    actor_label(*actor)
                )
            };
            if let Some(l) = limit {
                detail.push_str(&format!(", capped at {l}"));
            } else if let Some(lv) = limit_var {
                detail.push_str(&format!(", capped at `{lv}`"));
            }
            TagExplain {
                kind: "PerStat".to_string(),
                detail,
            }
        }
        ModTag::PercentStat { stat, percent } => TagExplain {
            kind: "PercentStat".to_string(),
            detail: match percent {
                Some(p) => {
                    format!("scales by {p}% of the computed stat `{stat}` (result rounded up)")
                }
                None => format!("scales by the computed stat `{stat}` (result rounded up)"),
            },
        },
        ModTag::MultiplierThreshold {
            var,
            threshold,
            upper,
        } => TagExplain {
            kind: "MultiplierThreshold".to_string(),
            detail: format!(
                "only in effect when `{var}` {} {threshold}",
                if *upper { "<=" } else { ">=" }
            ),
        },
        ModTag::StatThreshold {
            stat,
            threshold,
            upper,
        } => TagExplain {
            kind: "StatThreshold".to_string(),
            detail: format!(
                "only in effect when the computed stat `{stat}` {} {threshold}",
                if *upper { "<=" } else { ">=" }
            ),
        },
        ModTag::GlobalLimit { value, key } => TagExplain {
            kind: "GlobalLimit".to_string(),
            detail: format!("global cumulative cap {value} (accounting bucket `{key}`)"),
        },
        ModTag::DamageType(dt) => TagExplain {
            kind: "DamageType".to_string(),
            detail: format!("limited to {dt:?} damage"),
        },
        ModTag::SkillTypes(st) => TagExplain {
            kind: "SkillTypes".to_string(),
            detail: format!("limited to skill types {st:?}"),
        },
        ModTag::SkillTypesNeg(st) => TagExplain {
            kind: "SkillTypesNeg".to_string(),
            detail: format!("excludes skill types {st:?}"),
        },
        ModTag::SkillName { names } => TagExplain {
            kind: "SkillName".to_string(),
            detail: format!(
                "only in effect when the main skill is `{}`",
                names.join("` / `")
            ),
        },
        ModTag::SlotName(slot) => TagExplain {
            kind: "SlotName".to_string(),
            detail: format!("only applies to equipment slot `{slot}`"),
        },
        ModTag::SourceSlot(slot) => TagExplain {
            kind: "SourceSlot".to_string(),
            detail: format!("the item granting the modifier must be in `{}`", slot.id()),
        },
        ModTag::ExposureSource(id) => TagExplain {
            kind: "ExposureSource".to_string(),
            detail: format!("only applies to Exposure from skill source `{id}`"),
        },
        ModTag::DistanceRamp { ramp } => TagExplain {
            kind: "DistanceRamp".to_string(),
            detail: format!(
                "interpolated by distance to enemy ((distance, multiplier) points: {ramp:?})"
            ),
        },
    }
}

/// A one-line plain-language summary: strings the aggregation bucket, value, and conditions into natural language.
fn plain_summary(m: &Modifier, tags: &[TagExplain]) -> String {
    let bucket = match m.mod_type {
        ModType::Base => "base value (BASE) bucket",
        ModType::Inc => "additive increase (INC) bucket",
        ModType::More => "multiplicative more (MORE) bucket",
        ModType::Flag => "flag (FLAG)",
        ModType::Override => "override (OVERRIDE)",
        ModType::List => "list (LIST)",
    };
    let val = match &m.value {
        ModValue::Number(n) => format!("{n:+}"),
        ModValue::Bool(b) => b.to_string(),
        ModValue::Text(t) => t.clone(),
        ModValue::NestedMods(_) => "<nested>".to_string(),
    };
    let cond = if tags.is_empty() {
        String::new()
    } else {
        format!(
            " ({})",
            tags.iter()
                .map(|t| t.detail.clone())
                .collect::<Vec<_>>()
                .join("; ")
        )
    };
    format!("{bucket} of stat `{}`: {val}{cond}", m.name)
}

/// Renders an [`ExplainModReport`] as human-readable text (the CLI's default output).
pub fn render_explain(report: &ExplainModReport) -> String {
    use std::fmt::Write as _;
    let mut s = String::new();
    let _ = writeln!(s, "Raw text: {}", report.input);
    let _ = writeln!(s, "Status:   {}", report.status);
    if let Some(un) = &report.unparsed {
        let _ = writeln!(s, "Unrecognized: {un}");
    }
    if report.mods.is_empty() {
        let _ = writeln!(s, "\n(no modifier was parsed)");
        return s;
    }
    for (i, m) in report.mods.iter().enumerate() {
        let _ = writeln!(s, "\n→ Modifier #{}", i + 1);
        let _ = writeln!(s, "   Name (ModName): {}", m.name);
        match (m.value, &m.text_value) {
            (Some(v), _) => {
                let _ = writeln!(s, "   Type / value:   {} = {v}", m.mod_type);
            }
            (None, Some(t)) => {
                let _ = writeln!(s, "   Type / value:   {} = {t}", m.mod_type);
            }
            (None, None) => {
                let _ = writeln!(s, "   Type:           {}", m.mod_type);
            }
        }
        let flags = if m.flags.is_empty() {
            "(none)".to_string()
        } else {
            m.flags.join(" | ")
        };
        let _ = writeln!(s, "   flags:          {flags}");
        let kw = if m.keyword_flags.is_empty() {
            "(none)".to_string()
        } else {
            m.keyword_flags.join(" | ")
        };
        let _ = writeln!(s, "   keyword:        {kw}");
        if m.tags.is_empty() {
            let _ = writeln!(s, "   tags:           (none -- always in effect)");
        } else {
            let _ = writeln!(s, "   tags (the soul of conditions and scaling):");
            for t in &m.tags {
                let _ = writeln!(s, "     • {:<14} {}", t.kind, t.detail);
            }
        }
        if let Some(src) = &m.source {
            let _ = writeln!(s, "   Source text:    {src}");
        }
        let _ = writeln!(s, "   Plain language: {}", m.plain);
    }
    s
}

/// `text` as the parser reads it: its English canonical line when it is
/// written in `locale`, otherwise as given.
fn canonical_line(text: &str, locale: Option<&Locale>) -> String {
    locale.map_or_else(|| text.to_string(), |locale| locale.parse_line(text))
}

/// [`explain_mod`] of `text` read through `locale`; the report's `input`
/// stays the text as given.
fn explain_mod_localized(
    text: &str,
    rules: &ParseModRules,
    locale: Option<&Locale>,
) -> Result<ExplainModReport, CliError> {
    let mut report = explain_mod(&canonical_line(text, locale), rules)?;
    report.input = text.to_string();
    Ok(report)
}

/// The `explain-mod` JSON output (`--json`): compiles rules from game data once, then dissects.
pub fn explain_mod_json(
    text: &str,
    data_dir: &std::path::Path,
    locale: Option<&Locale>,
) -> Result<String, CliError> {
    explain_mod_json_with_game_data(text, &GameData::new(data_dir), locale)
}

/// [`explain_mod_json`] using an explicit [`GameData`] (directory or `--data-pack`).
pub fn explain_mod_json_with_game_data(
    text: &str,
    data: &GameData,
    locale: Option<&Locale>,
) -> Result<String, CliError> {
    let rules = ParseModRules::from_game_data(data)?;
    let report = explain_mod_localized(text, &rules, locale)?;
    Ok(serde_json::to_string_pretty(&report)?)
}

/// The `explain-mod` human-readable text output (the CLI default): compiles rules from game data once, then dissects.
pub fn explain_mod_text(
    text: &str,
    data_dir: &std::path::Path,
    locale: Option<&Locale>,
) -> Result<String, CliError> {
    explain_mod_text_with_game_data(text, &GameData::new(data_dir), locale)
}

/// [`explain_mod_text`] using an explicit [`GameData`] (directory or `--data-pack`).
pub fn explain_mod_text_with_game_data(
    text: &str,
    data: &GameData,
    locale: Option<&Locale>,
) -> Result<String, CliError> {
    let rules = ParseModRules::from_game_data(data)?;
    let report = explain_mod_localized(text, &rules, locale)?;
    Ok(render_explain(&report))
}

// parse-item

/// Input for the `parse-item` subcommand.
#[derive(Debug, Clone)]
pub struct ParseItemRequest {
    /// The complete raw item text (PoB-style English export).
    pub text: String,
}

/// A serializable summary of one parsed modifier (specific to `parse-item`).
#[derive(Debug, Clone, Serialize)]
pub struct ParsedModEntry {
    /// The section: `implicit` / `explicit` / `enchant`.
    pub section: String,
    /// Stable ModName.
    pub name: String,
    /// Aggregation type (`Base` / `Inc` / `More` / ...).
    pub mod_type: String,
    /// The numeric value (`None` for text-valued modifiers).
    pub value: Option<f64>,
    /// The attribution source ID (equipment slot plus section suffix).
    pub source_id: String,
}

/// The `parse-item` parse report: base metadata plus per-section modifiers plus unsupported mod lines.
#[derive(Debug, Clone, Serialize)]
pub struct ParseItemReport {
    /// The item's base name.
    pub base: String,
    /// Rarity (`Normal` / `Magic` / `Rare` / `Unique`).
    pub rarity: String,
    /// Quality (0-20).
    pub quality: u8,
    /// The parsed modifiers (including implicit / explicit / enchant / quality).
    pub modifiers: Vec<ParsedModEntry>,
    /// Mod line text that `mod_parser` couldn't recognize (kept verbatim, never errors).
    pub unsupported: Vec<String>,
    /// The texts above shown in a `--lang` locale that are not official:
    /// rendered text -> who wrote it (`agent` / `human`, the translation
    /// repository's own supplement). Absent when every shown text is official.
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub origins: Origins,
}

/// Parses raw item text, outputting a structured [`ParseItemReport`].
///
/// Internally calls:
/// 1. [`pobr_rules::ingest::item_text::parse_item_text`] — segments the text
///    (rarity / sections / annotation stripping) into an `Item`;
/// 2. [`pobr_rules::ingest::item::ingest_item_with_ctx`] — turns the `Item`'s mod
///    lines into an attributed `Modifier` list (using the default data
///    directory's engine rules).
///
/// The slot defaults to [`EquipmentSlot::Ring1`] (CLI parse-item isn't tied
/// to a specific slot; the attribution ID is only for debug display and
/// doesn't affect damage calculation).
///
/// Structural errors (empty text / missing Rarity / missing base) return
/// [`CliError::ItemText`]; unsupported mod lines are collected into
/// `unsupported` without erroring.
pub fn parse_item(req: &ParseItemRequest) -> Result<ParseItemReport, CliError> {
    parse_item_with_rules(req, default_rules()?)
}

/// [`parse_item`] using an explicit [`GameData`] (directory or `--data-pack`).
pub fn parse_item_with_game_data(
    req: &ParseItemRequest,
    game: &GameData,
) -> Result<ParseItemReport, CliError> {
    let rules = ParseModRules::from_game_data(game)?;
    parse_item_with_rules(req, &rules)
}

fn parse_item_with_rules(
    req: &ParseItemRequest,
    rules: &ParseModRules,
) -> Result<ParseItemReport, CliError> {
    let item = parse_item_text(&req.text)?;

    // CLI parse-item isn't tied to a specific equipment slot; Ring1 is used as a placeholder slot (the attribution ID is for debugging).
    let slot = EquipmentSlot::Ring1;
    let ingest = ingest_item_with_ctx(slot, &item, rules.ctx())
        .map_err(|e| CliError::ModParse(e.to_string()))?;

    let modifiers = ingest
        .modifiers
        .iter()
        .map(|m| {
            let (section, sid) = if let Some(origin) = &m.origin {
                let id = &origin.source_id.id;
                let section = if id.contains(".implicit") {
                    "implicit"
                } else if id.contains(".enchant") {
                    "enchant"
                } else if id.contains(".quality") {
                    "quality"
                } else {
                    "explicit"
                };
                (section, id.clone())
            } else {
                ("explicit", String::new())
            };
            ParsedModEntry {
                section: section.to_string(),
                name: m.name.to_string(),
                mod_type: format!("{:?}", m.mod_type),
                value: match &m.value {
                    ModValue::Number(n) => Some(*n),
                    ModValue::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
                    // Text/nested payloads have no scalar value (nested mods
                    // are forwarded by the orchestration layer, not expanded in this summary).
                    ModValue::Text(_) | ModValue::NestedMods(_) => None,
                },
                source_id: sid,
            }
        })
        .collect();

    Ok(ParseItemReport {
        base: item.base.to_string(),
        rarity: format!("{:?}", item.rarity),
        quality: item.quality,
        modifiers,
        unsupported: ingest.unsupported,
        origins: Default::default(),
    })
}

/// Renders a [`ParseItemReport`] as a pretty-printed JSON string.
///
/// With a `locale`, the item's lines written in it are read as their English
/// canonical lines; the base is shown in it and unsupported lines as typed.
pub fn parse_item_json(
    req: &ParseItemRequest,
    locale: Option<&Locale>,
) -> Result<String, CliError> {
    render_parse_item_json(req, locale, parse_item)
}

/// [`parse_item_json`] using an explicit [`GameData`] (directory or `--data-pack`).
pub fn parse_item_json_with_game_data(
    req: &ParseItemRequest,
    game: &GameData,
    locale: Option<&Locale>,
) -> Result<String, CliError> {
    render_parse_item_json(req, locale, |r| parse_item_with_game_data(r, game))
}

fn render_parse_item_json(
    req: &ParseItemRequest,
    locale: Option<&Locale>,
    run: impl FnOnce(&ParseItemRequest) -> Result<ParseItemReport, CliError>,
) -> Result<String, CliError> {
    let Some(locale) = locale else {
        return Ok(serde_json::to_string_pretty(&run(req)?)?);
    };
    let (text, typed) = locale.parse_text(&req.text);
    let mut report = run(&ParseItemRequest { text })?;
    locale.localize_item(&mut report, &typed);
    Ok(serde_json::to_string_pretty(&report)?)
}

// decode-code / encode-code

/// Decodes a PoB Build Code -> XML.
pub fn decode_code(code: &str) -> Result<String, CliError> {
    Ok(pobr_build::decode_pob_code(code)?)
}

/// Encodes XML -> a PoB Build Code (URL-safe base64 of zlib-compressed XML).
pub fn encode_code(xml: &str) -> Result<String, CliError> {
    Ok(pobr_build::encode_pob_code(xml)?)
}

// calculate-build (PoB Build Code -> a full Build -> end-to-end attributed calculation)

/// Input for the `calculate-build` subcommand.
#[derive(Debug, Clone)]
pub struct CalculateBuildRequest {
    /// PoB Build Code (URL-safe Base64 + zlib).
    pub code: String,
    /// The game data version directory (containing ingested JSON, e.g. `data/<version>`).
    pub data_dir: PathBuf,
    /// Enemy level (`0` = follows the character level).
    pub enemy_level: u32,
    /// Enemy tier (normal / Boss / Pinnacle / Uber).
    pub enemy_tier: EnemyTier,
    /// Effective-DPS basis (`true` -> accounts for hit chance / enemy damage reduction; `false` -> panel basis).
    pub mode_effective: bool,
}

/// A summary of the parsed Build (character identity plus per-source counts).
#[derive(Debug, Clone, Serialize)]
pub struct BuildSummary {
    pub level: u32,
    pub class_name: String,
    pub ascendancy_name: String,
    pub allocated_node_count: usize,
    pub equipped_item_count: usize,
    pub socket_group_count: usize,
}

/// The key output fields from a `calculate-build` result.
#[derive(Debug, Clone, Serialize)]
pub struct CalculateBuildOutput {
    pub archon_duration: f64,
    pub archon_recovery_period: f64,
    pub utility_stats: std::collections::BTreeMap<String, f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub full_dps: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub full_dot_dps: Option<f64>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub full_dps_skills: Vec<pobr_calc::calc::output::FullDpsSkill>,
    pub life: f64,
    pub mana: f64,
    pub energy_shield: f64,
    pub armour: f64,
    pub evasion: f64,
    pub fire_resistance: f64,
    pub cold_resistance: f64,
    pub lightning_resistance: f64,
    pub crit_chance: f64,
    pub crit_multiplier: f64,
    pub hit_chance: f64,
    pub total_hit_avg: f64,
    pub dps: f64,
    /// Damage-over-time (ailment) DPS: bleed / ignite / poison (PoB2 BleedDPS/IgniteDPS/PoisonDPS).
    pub bleed_dps: f64,
    pub ignite_dps: f64,
    pub poison_dps: f64,
    /// The total of all DoT (PoB2 TotalDotDPS).
    pub total_dot_dps: f64,
    /// Active ailment stack counts (diagnostic: bleed/ignite/poison).
    pub bleed_active_stacks: f64,
    pub ignite_active_stacks: f64,
    pub poison_active_stacks: f64,
    /// Ailment stack caps (diagnostic: bleed/ignite/poison; 1 = can't stack).
    pub bleed_max_stacks: f64,
    pub ignite_max_stacks: f64,
    pub poison_max_stacks: f64,
    /// The main skill's action rate (per second, derived from the gem's per-level cast/attack time).
    pub action_rate: f64,
    /// Crossbow shots per second before reloading, or zero for other skills.
    pub firing_rate: f64,
    /// Seconds to reload the crossbow, or zero when the skill uses no ammunition.
    pub reload_time: f64,
    /// The main skill's cooldown (seconds, derived from its per-level cooldown).
    pub cooldown: f64,
    /// The main skill's mana cost (derived from its per-level cost).
    pub mana_cost: f64,
    /// Present when the main skill sits in a meta gem that fills with Energy
    /// (Cast on Critical): what the gem holds and what fills it. `action_rate`
    /// and the DPS are by `triggers_per_second` when a source is named.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub energy_trigger: Option<EnergyTriggerOutput>,
    /// Present when the main skill is a rain (Rain of Arrows): how its hits
    /// come. `action_rate` and the DPS are by `hits_per_second`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rain: Option<RainOutput>,
    /// What `TotalEHP` and the hits to die were computed with: the enemy's
    /// hit, the damage taken and the pools, per damage type.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ehp: Option<EhpOutput>,
    /// Each minion the calculation created, in the order created: its own
    /// offence and defence. Absent without minions.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub minions: Vec<MinionOutput>,
}

/// One minion's own output.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MinionOutput {
    /// The minion's catalog id.
    pub minion_id: String,
    /// The id of the skill that summoned it.
    pub summoned_by: String,
    /// The id of the skill the minion uses, which its damage is for; empty
    /// when it is not known.
    pub skill_id: String,
    /// The minion's level (a monster level).
    pub level: u32,
    pub dps: f64,
    pub life: f64,
    pub armour: f64,
    pub evasion: f64,
    pub energy_shield: f64,
    /// Resistance values, maximums and over-cap, using player display stat ids.
    pub stats: std::collections::BTreeMap<String, f64>,
}

/// How a meta gem triggers the main skill.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct EnergyTriggerOutput {
    /// Energy the gem needs to trigger its spells.
    pub maximum_energy: f64,
    /// The source skill or external event that fills the gem most often.
    pub source_skill: Option<String>,
    /// Legacy name for Energy per event. Prefer `terms.energy_per_event`.
    pub energy_per_critical_hit: f64,
    /// Generic event terms; the critical-hit field above remains for JSON compatibility.
    pub terms: Option<pobr_calc::calc::energy::EnergyTriggerTerms>,
    pub triggers_per_second: f64,
}

/// How a rain's arrows turn into hits on an enemy.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RainOutput {
    /// Seconds between two arrows landing, after projectile speed.
    pub landing_interval: f64,
    /// Seconds before the enemy can be hit again.
    pub hit_interval: f64,
    /// The enemy is hit by one landing arrow in this many.
    pub arrows_per_hit: f64,
    /// Arrows one use fires.
    pub arrows: f64,
    pub hits_per_second: f64,
}

/// The terms behind `TotalEHP` (`pobr_calc::calc::EhpTerms`).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct EhpOutput {
    /// Per damage type (`Physical`, `Fire`, `Cold`, `Lightning`, `Chaos`).
    pub by_type: std::collections::BTreeMap<String, EhpTypeOutput>,
    /// Hits like the enemy's to die.
    pub damaging_hits: f64,
    /// The percentage of a hit left after block, deflection and avoidance.
    pub damage_chance: f64,
    /// Hits to die with that percentage.
    pub mitigated_hits: f64,
    /// The chance not to be hit at all, in percent.
    pub not_hit_chance: f64,
    /// The enemy's damage before modifiers; `TotalEHP` is the hits to die
    /// over the chance to be hit, in these units.
    pub enemy_damage_in: f64,
}

/// One damage type of the enemy's hit.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct EhpTypeOutput {
    /// The enemy's damage of this type in one hit.
    pub enemy_damage: f64,
    /// The part of it taken.
    pub taken_hit: f64,
    /// The pool this type of damage depletes.
    pub total_hit_pool: f64,
}

/// Passive-tree version reconciliation diagnostics (gap B): the build's
/// recorded `treeVersion` plus allocated nodes that **aren't in the loaded
/// tree** (calc silently skips their contribution — the actual symptom of a
/// tree-version mismatch). The CLI warns to stderr when `unknown_node_count > 0`.
#[derive(Debug, Clone, Serialize)]
pub struct TreeVersionDiag {
    pub build_tree_version: Option<String>,
    pub unknown_node_count: usize,
    pub unknown_nodes: Vec<u32>,
}

/// An item the build uses that the importer could not read. The result is
/// calculated without it.
#[derive(Debug, Clone, Serialize)]
pub struct MissingItem {
    pub item_id: u32,
    /// Equipment slot ids, PoB flask or jewel slot names, or `socket:<node>`.
    pub used_in: Vec<String>,
    pub name: String,
    pub reason: String,
}

/// The `calculate-build` report: Build summary plus calc output plus passive-tree version reconciliation diagnostics.
#[derive(Debug, Clone, Serialize)]
pub struct CalculateBuildReport {
    pub data_version: String,
    pub provenance: pobr_build::provenance::CalculationProvenance,
    /// Rejected modifier text; successful calculation does not imply complete support.
    pub unsupported_modifiers: Vec<String>,
    /// Items the build uses that could not be read. Not empty means the
    /// numbers below are for a character without that gear.
    pub missing_items: Vec<MissingItem>,
    pub build: BuildSummary,
    pub output: CalculateBuildOutput,
    pub tree_version: TreeVersionDiag,
    /// The stats asked for with [`BuildDetail::breakdown`], in that order.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub breakdowns: Vec<StatBreakdownEntry>,
    /// With breakdowns: the main skill the calculation centres on and its
    /// hit by damage type.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub main_skill: Option<pobr_build::breakdown::MainSkillBreakdown>,
    /// With [`BuildDetail::usage`]: what the calculation did with each of the
    /// build's lines.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usage: Option<pobr_build::usage::LineUsage>,
    /// The texts above shown in a `--lang` locale that are not official:
    /// rendered text -> who wrote it (`agent` / `human`, the translation
    /// repository's own supplement). Absent when every shown text is official.
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub origins: Origins,
}

/// Computes end-to-end from a PoB Build Code: decode -> [`import_build_from_code_with_classes`]
/// -> [`BuildData::load`] -> [`calculate_with_data_session`], returning a Build summary plus the key output fields.
pub fn calculate_build(req: &CalculateBuildRequest) -> Result<CalculateBuildReport, CliError> {
    calculate_build_detailed(req, &BuildDetail::default())
}

/// [`calculate_build`] with what `detail` asks for beyond the default
/// output: the breakdowns of some stats and the usage ledger.
pub fn calculate_build_detailed(
    req: &CalculateBuildRequest,
    detail: &BuildDetail,
) -> Result<CalculateBuildReport, CliError> {
    let game_data = GameData::new(req.data_dir.clone());
    calculate_build_detailed_with_game_data(req, detail, &game_data)
}

/// [`calculate_build_detailed`] using an explicit [`GameData`] (directory or `--data-pack`).
pub fn calculate_build_detailed_with_game_data(
    req: &CalculateBuildRequest,
    detail: &BuildDetail,
    game_data: &GameData,
) -> Result<CalculateBuildReport, CliError> {
    let build_data = BuildData::load(game_data)?;
    let ImportedBuild {
        build,
        report: import,
    } = import_build_from_code_with_classes(&req.code, &build_data.passive_classes)?;

    let opts = DataOrchestratorOptions {
        base_input: MinimalInput::default(),
        extra_modifier_texts: Vec::new(),
        inject_character_base: true,
        enemy_level: req.enemy_level,
        enemy_tier: req.enemy_tier,
        mode_effective: req.mode_effective,
        full_dps: detail.full_dps
            || detail
                .breakdown
                .iter()
                .any(|s| matches!(s.as_str(), "FullDPS" | "FullDotDPS")),
        ..Default::default()
    };
    let diagnosis = detail
        .usage
        .then(|| pobr_build::diagnose(&build, &build_data, &opts))
        .transpose()?;
    let usage = diagnosis
        .as_ref()
        .map(|diagnosis| pobr_build::usage::line_usage(diagnosis, &build, &build_data));
    // `diagnose` already evaluates `opts.full_dps` via `calculate_with_prepared_view`,
    // so its session can always be reused instead of running the build calculation twice.
    let session = match diagnosis {
        Some(diagnosis) => diagnosis.session,
        None => calculate_with_data_session(&build, &build_data, &opts)?,
    };
    let out = session.output();
    let tree_report = diagnose_tree_version(&build, &build_data);

    let summary = build_summary(&build);
    let output = CalculateBuildOutput {
        archon_duration: out.archon_duration,
        archon_recovery_period: out.archon_recovery_period,
        utility_stats: out.utility_stats.clone(),
        full_dps: out.full_dps.as_ref().map(|full| full.dps),
        full_dot_dps: out.full_dps.as_ref().map(|full| full.dot_dps),
        full_dps_skills: out
            .full_dps
            .as_ref()
            .map(|full| full.skills.clone())
            .unwrap_or_default(),
        life: out.life,
        mana: out.mana,
        energy_shield: out.energy_shield,
        armour: out.armour,
        evasion: out.evasion,
        fire_resistance: out.fire_resistance,
        cold_resistance: out.cold_resistance,
        lightning_resistance: out.lightning_resistance,
        crit_chance: out.crit_chance,
        crit_multiplier: out.crit_multiplier,
        hit_chance: out.hit_chance,
        total_hit_avg: out.total_hit_avg,
        dps: out.dps,
        bleed_dps: out.bleed_dps,
        ignite_dps: out.ignite_dps,
        poison_dps: out.poison_dps,
        total_dot_dps: out.total_dot_dps,
        bleed_active_stacks: out.bleed_active_stacks,
        ignite_active_stacks: out.ignite_active_stacks,
        poison_active_stacks: out.poison_active_stacks,
        bleed_max_stacks: out.bleed_max_stacks,
        ignite_max_stacks: out.ignite_max_stacks,
        poison_max_stacks: out.poison_max_stacks,
        action_rate: out.action_rate,
        firing_rate: out.firing_rate,
        reload_time: out.reload_time,
        cooldown: out.cooldown,
        mana_cost: out.mana_cost,
        energy_trigger: (out.energy_trigger_maximum > 0.0).then(|| EnergyTriggerOutput {
            maximum_energy: out.energy_trigger_maximum,
            source_skill: out.energy_trigger_source.clone(),
            energy_per_critical_hit: out.energy_per_trigger_event,
            terms: out.energy_trigger.clone(),
            triggers_per_second: out.skill_trigger_rate,
        }),
        rain: session.rain().map(|rain| RainOutput {
            landing_interval: rain.landing_interval,
            hit_interval: rain.hit_interval,
            arrows_per_hit: rain.arrows_per_hit,
            arrows: rain.arrows,
            hits_per_second: rain.hits_per_second,
        }),
        ehp: session.ehp_terms().map(|terms| EhpOutput {
            by_type: ["Physical", "Fire", "Cold", "Lightning", "Chaos"]
                .iter()
                .enumerate()
                .map(|(i, name)| {
                    let part = EhpTypeOutput {
                        enemy_damage: terms.enemy_damage[i],
                        taken_hit: terms.taken_hit[i],
                        total_hit_pool: terms.total_hit_pool[i],
                    };
                    (name.to_string(), part)
                })
                .collect(),
            damaging_hits: terms.damaging_hits,
            damage_chance: terms.damage_chance,
            mitigated_hits: terms.mitigated_hits,
            not_hit_chance: terms.not_hit_chance,
            enemy_damage_in: terms.enemy_damage_in,
        }),
        minions: out
            .minions
            .iter()
            .map(|minion| MinionOutput {
                minion_id: minion.minion_id.clone(),
                summoned_by: minion.summoned_by.clone(),
                skill_id: minion.skill_id.clone(),
                level: minion.level,
                dps: minion.dps,
                life: minion.life,
                armour: minion.armour,
                evasion: minion.evasion,
                energy_shield: minion.energy_shield,
                stats: minion.stats.clone(),
            })
            .collect(),
    };

    let stats = breakdown::requested_stats(&detail.breakdown);
    let main_minion = pobr_build::main_skill_minion(&build, &build_data, out).and_then(|minion| {
        out.minions
            .iter()
            .position(|other| std::ptr::eq(other, minion))
            .map(|index| (index, minion))
    });
    let breakdowns = breakdown::breakdown_entries(&session, &stats, main_minion);
    let main_skill = (!stats.is_empty())
        .then(|| pobr_build::breakdown::main_skill_breakdown(&build, &build_data, out))
        .flatten();

    Ok(CalculateBuildReport {
        data_version: game_data.manifest()?.poe_version,
        provenance: pobr_build::provenance::CalculationProvenance::from_data(
            game_data,
            env!("CARGO_PKG_VERSION"),
        )?,
        unsupported_modifiers: session.unsupported_modifier_texts().to_vec(),
        missing_items: import
            .missing_items()
            .map(|item| MissingItem {
                item_id: item.item_id,
                used_in: item.used_in.clone(),
                name: item.name.clone(),
                reason: item.reason.clone(),
            })
            .collect(),
        build: summary,
        output,
        tree_version: TreeVersionDiag {
            build_tree_version: tree_report.build_tree_version,
            unknown_node_count: tree_report.unknown_nodes.len(),
            unknown_nodes: tree_report.unknown_nodes,
        },
        breakdowns,
        main_skill,
        usage,
        origins: Default::default(),
    })
}

/// Renders a [`CalculateBuildReport`] as a pretty-printed JSON string.
pub fn calculate_build_json(req: &CalculateBuildRequest) -> Result<String, CliError> {
    let report = calculate_build(req)?;
    Ok(serde_json::to_string_pretty(&report)?)
}

/// Parsed [`Build`] -> [`BuildSummary`] (shared by calculate_build and marginal).
fn build_summary(build: &Build) -> BuildSummary {
    BuildSummary {
        level: build.character.level,
        class_name: build.character.class_name.clone(),
        ascendancy_name: build.character.ascendancy_name.clone(),
        allocated_node_count: build.tree.allocated_nodes.len(),
        equipped_item_count: build.items.len(),
        socket_group_count: build.socket_groups.len(),
    }
}

// Marginal contribution (explain-mod --build)
//
// "What happens if I add this mod line to my current build?" The candidate
// mod text is injected into the player-side pipeline as
// extra_modifier_texts, the calculation is rerun, and every field is
// compared against the baseline — reusing calculate_with_data's existing
// mechanism (extra_modifier_texts flows into the player ModDb via
// session.add_modifier_texts).

/// The marginal change in a single output field (before vs. after adding the candidate mod line).
#[derive(Debug, Clone, Serialize)]
pub struct OutputDelta {
    /// The output field's readable name (e.g. `DPS (hit)` / `Life`).
    pub key: String,
    /// The value before adding the mod line.
    pub before: f64,
    /// The value after adding the mod line.
    pub after: f64,
    /// The difference (after - before).
    pub delta: f64,
    /// The relative change as a percentage (`None` if before == 0).
    pub pct: Option<f64>,
}

/// The marginal-contribution request for `explain-mod --build`.
#[derive(Debug, Clone)]
pub struct MarginalRequest {
    /// PoB Build Code (URL-safe Base64 + zlib).
    pub build_code: String,
    /// The game data version directory.
    pub data_dir: PathBuf,
    /// Enemy level (`0` = follows the character level).
    pub enemy_level: u32,
    /// Enemy tier.
    pub enemy_tier: EnemyTier,
    /// Effective-DPS basis (`true`) / panel basis (`false`).
    pub mode_effective: bool,
    /// The candidate mod text to add to the build (usually the one being explained).
    pub mod_texts: Vec<String>,
}

/// The marginal-contribution report: build summary plus the added mod lines
/// plus the output fields that changed.
#[derive(Debug, Clone, Serialize)]
pub struct MarginalReport {
    pub data_version: String,
    pub provenance: pobr_build::provenance::CalculationProvenance,
    pub tree_version: TreeVersionDiag,
    pub baseline_unsupported_modifiers: Vec<String>,
    pub unsupported_modifiers: Vec<String>,
    /// The build summary (character identity plus per-source counts).
    pub build: BuildSummary,
    /// The candidate mod text added to the build.
    pub added_mod_texts: Vec<String>,
    /// The output-field deltas for fields that **changed** (unchanged fields
    /// are omitted; an empty list means the mod line has no visible impact
    /// on the key outputs).
    pub deltas: Vec<OutputDelta>,
    /// The texts above shown in a `--lang` locale that are not official:
    /// rendered text -> who wrote it (`agent` / `human`, the translation
    /// repository's own supplement). Absent when every shown text is official.
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub origins: Origins,
}

/// Computes a candidate mod line's marginal contribution to a build:
/// baseline vs. baseline+mod, diffed field by field.
///
/// The two [`calculate_with_data_session`] calls only differ in
/// `extra_modifier_texts`; every other orchestration option (enemy /
/// basis / character-base injection) is identical, so the delta is caused purely by the candidate mod line.
pub fn marginal_contribution(req: &MarginalRequest) -> Result<MarginalReport, CliError> {
    let game_data = GameData::new(req.data_dir.clone());
    let build_data = BuildData::load(&game_data)?;
    marginal_contribution_with_data(req, &game_data, &build_data)
}

fn marginal_contribution_with_data(
    req: &MarginalRequest,
    game_data: &GameData,
    build_data: &BuildData,
) -> Result<MarginalReport, CliError> {
    let build =
        import_build_from_code_with_classes(&req.build_code, &build_data.passive_classes)?.build;

    let base_opts = DataOrchestratorOptions {
        base_input: MinimalInput::default(),
        extra_modifier_texts: Vec::new(),
        inject_character_base: true,
        enemy_level: req.enemy_level,
        enemy_tier: req.enemy_tier,
        mode_effective: req.mode_effective,
        ..Default::default()
    };
    let before = calculate_with_data_session(&build, build_data, &base_opts)?;

    let with_opts = DataOrchestratorOptions {
        extra_modifier_texts: req.mod_texts.clone(),
        ..base_opts.clone()
    };
    let after = calculate_with_data_session(&build, build_data, &with_opts)?;
    let tree = diagnose_tree_version(&build, build_data);

    Ok(MarginalReport {
        data_version: game_data.manifest()?.poe_version,
        provenance: pobr_build::provenance::CalculationProvenance::from_data(
            game_data,
            env!("CARGO_PKG_VERSION"),
        )?,
        tree_version: TreeVersionDiag {
            build_tree_version: tree.build_tree_version,
            unknown_node_count: tree.unknown_nodes.len(),
            unknown_nodes: tree.unknown_nodes,
        },
        baseline_unsupported_modifiers: before.unsupported_modifier_texts().to_vec(),
        unsupported_modifiers: after.unsupported_modifier_texts().to_vec(),
        build: build_summary(&build),
        added_mod_texts: req.mod_texts.clone(),
        deltas: build_deltas(before.output(), after.output()),
        origins: Default::default(),
    })
}

/// Compares the baseline and post-mod [`OutputTable`] field by field,
/// keeping only fields that **changed** or became non-finite (in a deterministic order).
fn build_deltas(before: &OutputTable, after: &OutputTable) -> Vec<OutputDelta> {
    let pairs: [(&str, f64, f64); 17] = [
        ("DPS (hit)", before.dps, after.dps),
        ("Total DoT DPS", before.total_dot_dps, after.total_dot_dps),
        ("Bleed DPS", before.bleed_dps, after.bleed_dps),
        ("Ignite DPS", before.ignite_dps, after.ignite_dps),
        ("Poison DPS", before.poison_dps, after.poison_dps),
        ("Avg Hit", before.total_hit_avg, after.total_hit_avg),
        ("Hit Chance", before.hit_chance, after.hit_chance),
        ("Crit Chance", before.crit_chance, after.crit_chance),
        (
            "Crit Multiplier",
            before.crit_multiplier,
            after.crit_multiplier,
        ),
        ("Life", before.life, after.life),
        ("Mana", before.mana, after.mana),
        ("Energy Shield", before.energy_shield, after.energy_shield),
        ("Armour", before.armour, after.armour),
        ("Evasion", before.evasion, after.evasion),
        ("Fire Res", before.fire_resistance, after.fire_resistance),
        ("Cold Res", before.cold_resistance, after.cold_resistance),
        (
            "Lightning Res",
            before.lightning_resistance,
            after.lightning_resistance,
        ),
    ];
    pairs
        .iter()
        .filter(|(_, b, a)| !b.is_finite() || !a.is_finite() || (a - b).abs() > 1e-6)
        .map(|(key, b, a)| {
            let delta = a - b;
            let pct = if b.is_finite() && *b != 0.0 && delta.is_finite() {
                let ratio = delta / b * 100.0;
                ratio.is_finite().then_some(ratio)
            } else {
                None
            };
            OutputDelta {
                key: (*key).to_string(),
                before: *b,
                after: *a,
                delta,
                pct,
            }
        })
        .collect()
}

/// Compact numeric formatting: no decimal places when |n|>=100, otherwise 2
/// (avoids a long decimal tail on large numbers like DPS).
fn fmt_num(n: f64) -> String {
    if n.abs() >= 100.0 {
        format!("{n:.0}")
    } else {
        format!("{n:.2}")
    }
}

/// Signed compact numeric formatting for deltas (`+` prefix for positive values).
fn fmt_signed_num(n: f64) -> String {
    if n > 0.0 {
        format!("+{}", fmt_num(n))
    } else {
        fmt_num(n)
    }
}

/// Renders a [`MarginalReport`] as human-readable text (appended after the explain output).
pub fn render_marginal(report: &MarginalReport) -> String {
    use std::fmt::Write as _;
    let mut s = String::new();
    let _ = writeln!(
        s,
        "\n=== Marginal contribution (before/after comparison on the build) ==="
    );
    let b = &report.build;
    let _ = writeln!(
        s,
        "build: Lv{} {}/{} · {} passive node(s) · {} item(s) · {} skill group(s)",
        b.level,
        b.class_name,
        b.ascendancy_name,
        b.allocated_node_count,
        b.equipped_item_count,
        b.socket_group_count
    );
    let _ = writeln!(s, "Data version: {}", report.data_version);
    for text in &report.unsupported_modifiers {
        let _ = writeln!(s, "Unsupported modifier: {text}");
    }
    if report.tree_version.unknown_node_count > 0 {
        let _ = writeln!(
            s,
            "Unknown passive nodes: {:?}",
            report.tree_version.unknown_nodes
        );
    }
    let _ = writeln!(s, "Added mod: {}", report.added_mod_texts.join(" / "));
    if report.deltas.is_empty() {
        let _ = writeln!(
            s,
            "(this mod has no visible impact on the current build's key outputs -- the condition may not be \
             met, it may not apply to the main skill, or the mod text may not be parseable)"
        );
        return s;
    }
    for d in &report.deltas {
        let pct = match d.pct {
            Some(p) if p.is_finite() => format!("{p:+.2}%"),
            _ => "—".to_string(),
        };
        let _ = writeln!(
            s,
            "  {:<16} {} → {}   ({}, {})",
            d.key,
            fmt_num(d.before),
            fmt_num(d.after),
            fmt_signed_num(d.delta),
            pct
        );
    }
    s
}

/// The combined report of mod-line anatomy plus marginal contribution (`explain-mod --build --json`).
#[derive(Debug, Clone, Serialize)]
pub struct ExplainWithMarginal {
    /// The mod-line anatomy.
    pub explain: ExplainModReport,
    /// The marginal contribution on the build.
    pub marginal: MarginalReport,
}

/// Loads game/build data once so `explain-mod --build` reuses `BuildData`'s compiled parser rules.
fn explain_mod_with_marginal_game_data(
    text: &str,
    req: &MarginalRequest,
    game_data: &GameData,
    locale: Option<&Locale>,
) -> Result<ExplainWithMarginal, CliError> {
    let build_data = BuildData::load(game_data)?;
    let rules = ParseModRules::from_build_data(&build_data)?;
    let explain = explain_mod_localized(text, &rules, locale)?;
    let marginal = localized_marginal_with_data(req, game_data, &build_data, locale)?;
    Ok(ExplainWithMarginal { explain, marginal })
}

/// `explain-mod --build` (text): the anatomy plus marginal-contribution output, concatenated.
pub fn explain_mod_with_marginal_text(
    text: &str,
    req: &MarginalRequest,
    locale: Option<&Locale>,
) -> Result<String, CliError> {
    explain_mod_with_marginal_text_with_game_data(
        text,
        req,
        &GameData::new(req.data_dir.clone()),
        locale,
    )
}

/// [`explain_mod_with_marginal_text`] using an explicit [`GameData`] (directory or `--data-pack`).
pub fn explain_mod_with_marginal_text_with_game_data(
    text: &str,
    req: &MarginalRequest,
    game_data: &GameData,
    locale: Option<&Locale>,
) -> Result<String, CliError> {
    let ExplainWithMarginal {
        explain,
        mut marginal,
    } = explain_mod_with_marginal_game_data(text, req, game_data, locale)?;
    let marked = locale::mark(&mut marginal.unsupported_modifiers, &marginal.origins);
    let mut s = render_explain(&explain);
    s.push_str(&render_marginal(&marginal));
    if marked {
        locale::push_supplement_footnote(&mut s);
    }
    Ok(s)
}

/// [`marginal_contribution_with_data`] with the candidate lines read through `locale`:
/// they are reported as typed, the build's own lines in the locale.
fn localized_marginal_with_data(
    req: &MarginalRequest,
    game_data: &GameData,
    build_data: &BuildData,
    locale: Option<&Locale>,
) -> Result<MarginalReport, CliError> {
    let Some(locale) = locale else {
        return marginal_contribution_with_data(req, game_data, build_data);
    };
    let typed = locale.parse_lines(&req.mod_texts);
    let req = MarginalRequest {
        mod_texts: typed.lines.clone(),
        ..req.clone()
    };
    let mut report = marginal_contribution_with_data(&req, game_data, build_data)?;
    locale.localize_marginal(&mut report, &typed);
    Ok(report)
}

/// `explain-mod --build --json`: the anatomy plus marginal contribution, combined into one JSON object.
pub fn explain_mod_with_marginal_json(
    text: &str,
    req: &MarginalRequest,
    locale: Option<&Locale>,
) -> Result<String, CliError> {
    explain_mod_with_marginal_json_with_game_data(
        text,
        req,
        &GameData::new(req.data_dir.clone()),
        locale,
    )
}

/// [`explain_mod_with_marginal_json`] using an explicit [`GameData`] (directory or `--data-pack`).
pub fn explain_mod_with_marginal_json_with_game_data(
    text: &str,
    req: &MarginalRequest,
    game_data: &GameData,
    locale: Option<&Locale>,
) -> Result<String, CliError> {
    let combined = explain_mod_with_marginal_game_data(text, req, game_data, locale)?;
    Ok(serde_json::to_string_pretty(&combined)?)
}

#[cfg(test)]
mod explain_tests {
    use super::*;

    fn rules() -> &'static ParseModRules {
        static RULES: std::sync::LazyLock<ParseModRules> = std::sync::LazyLock::new(|| {
            ParseModRules::from_game_data(&GameData::new(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../fixtures/synthetic-pack"
            )))
            .unwrap()
        });
        &RULES
    }

    /// An unconditional / unscaled flat mod line: no tags, correct value and bucket.
    #[test]
    fn flat_modifier_has_no_tags() {
        let report = explain_mod("+50 to maximum Life", rules()).unwrap();
        assert_eq!(report.status, "Parsed");
        assert_eq!(report.mods.len(), 1);
        let m = &report.mods[0];
        assert_eq!(m.name, "MaximumLife");
        assert_eq!(m.mod_type, "BASE");
        assert_eq!(m.value, Some(50.0));
        assert!(m.tags.is_empty(), "a plain mod should have no tags");
        assert!(m.flags.is_empty());
    }

    /// A mod line with a condition plus a damage type: lays out the
    /// Condition and DamageType tags (parse-mod drops these).
    #[test]
    fn conditional_modifier_surfaces_condition_and_damage_type_tags() {
        let report = explain_mod("25% increased Fire Damage while on Full Life", rules()).unwrap();
        assert_eq!(report.status, "Parsed");
        let m = report
            .mods
            .iter()
            .find(|m| m.name == "FireDamage")
            .expect("should have parsed a FireDamage modifier");
        assert_eq!(m.mod_type, "INC");
        assert!(
            m.tags
                .iter()
                .any(|t| t.kind == "Condition" && t.detail.contains("FullLife")),
            "should have a Condition(FullLife) tag, actual tags = {:?}",
            m.tags
        );
        assert!(
            m.tags.iter().any(|t| t.kind == "DamageType"),
            "should have a DamageType tag"
        );
        // The plain-language summary strings the condition in.
        assert!(m.plain.contains("FullLife"));
    }

    /// A mod line scaled by "per N resource": lays out the Multiplier tag.
    #[test]
    fn per_stat_modifier_surfaces_multiplier_tag() {
        let report = explain_mod("1% increased Attack Damage per 10 Strength", rules()).unwrap();
        assert_eq!(report.status, "Parsed");
        let m = report
            .mods
            .iter()
            .find(|m| m.name == "AttackDamage")
            .expect("should have parsed an AttackDamage modifier");
        assert!(
            m.tags
                .iter()
                .any(|t| t.kind == "Multiplier" && t.detail.contains("Strength")),
            "should have a Multiplier(Strength) tag, actual tags = {:?}",
            m.tags
        );
    }

    /// Flag bit decomposition: named bits are correctly translated back to readable names.
    #[test]
    fn mod_flag_names_decomposes_named_bits() {
        let names = mod_flag_names(ModFlags::ATTACK | ModFlags::MELEE | ModFlags::BOW);
        assert!(names.contains(&"Attack".to_string()));
        assert!(names.contains(&"Melee".to_string()));
        assert!(names.contains(&"Bow".to_string()));
        assert!(mod_flag_names(ModFlags::NONE).is_empty());
    }

    #[test]
    fn keyword_flag_names_covers_all_named_flags_and_match_all() {
        assert!(keyword_flag_names(KeywordFlags::NONE).is_empty());
        // Regression coverage for all 14 flags previously omitted from the hardcoded table.
        let previously_missing = [
            (KeywordFlags::WARCRY, "Warcry"),
            (KeywordFlags::MOVEMENT, "Movement"),
            (KeywordFlags::PHYSICAL, "Physical"),
            (KeywordFlags::FIRE, "Fire"),
            (KeywordFlags::COLD, "Cold"),
            (KeywordFlags::LIGHTNING, "Lightning"),
            (KeywordFlags::CHAOS, "Chaos"),
            (KeywordFlags::VAAL, "Vaal"),
            (KeywordFlags::BOW, "Bow"),
            (KeywordFlags::ARROW, "Arrow"),
            (KeywordFlags::TRAP, "Trap"),
            (KeywordFlags::MINE, "Mine"),
            (KeywordFlags::MINION, "Minion"),
            (KeywordFlags::BRAND, "Brand"),
        ];
        for (flag, expected) in previously_missing {
            assert_eq!(keyword_flag_names(flag), vec![expected.to_string()]);
        }
        assert_eq!(
            keyword_flag_names(KeywordFlags::FIRE | KeywordFlags::BOW | KeywordFlags::MATCH_ALL),
            vec![
                "Fire".to_string(),
                "Bow".to_string(),
                "MatchAll".to_string()
            ]
        );
    }

    /// Smoke test for the text renderer: contains the raw text, status, and tag sections.
    #[test]
    fn source_slot_explains_where_the_item_has_to_be_equipped() {
        let tag = explain_tag(&ModTag::SourceSlot(EquipmentSlot::Ring1));
        assert_eq!(tag.kind, "SourceSlot");
        assert!(tag.detail.contains("ring1"));
    }

    #[test]
    fn render_explain_smoke() {
        let report = explain_mod("25% increased Fire Damage while on Full Life", rules()).unwrap();
        let text = render_explain(&report);
        assert!(text.contains("Raw text:"));
        assert!(text.contains("Parsed"));
        assert!(text.contains("Condition"));
        assert!(text.contains("FullLife"));
    }
}

#[cfg(test)]
mod marginal_tests {
    use super::*;

    /// When the marginal report's deltas are empty, the text renderer emits
    /// a "no visible impact" note (independent of parsing / the build).
    #[test]
    fn render_marginal_reports_no_impact_when_empty() {
        let report = MarginalReport {
            data_version: "test".into(),
            provenance: pobr_build::provenance::CalculationProvenance {
                engine_version: env!("CARGO_PKG_VERSION").into(),
                data_version: Some("test".into()),
                data_sha256: "test".into(),
            },
            tree_version: TreeVersionDiag {
                build_tree_version: None,
                unknown_node_count: 0,
                unknown_nodes: vec![],
            },
            baseline_unsupported_modifiers: vec![],
            unsupported_modifiers: vec![],
            build: BuildSummary {
                level: 92,
                class_name: "Ranger".to_string(),
                ascendancy_name: "Deadeye".to_string(),
                allocated_node_count: 100,
                equipped_item_count: 9,
                socket_group_count: 6,
            },
            added_mod_texts: vec!["+5 to Fishing Line Strength".to_string()],
            deltas: Vec::new(),
            origins: Default::default(),
        };
        let text = render_marginal(&report);
        assert!(text.contains("Marginal contribution"));
        assert!(text.contains("no visible impact"));
    }

    #[test]
    fn build_deltas_surfaces_non_finite_and_nan_regressions() {
        let before = OutputTable {
            life: 1000.0,
            mana: 500.0,
            energy_shield: f64::NAN,
            armour: f64::INFINITY,
            evasion: f64::NEG_INFINITY,
            fire_resistance: 75.0,
            cold_resistance: 75.0,
            ..Default::default()
        };
        let after = OutputTable {
            life: f64::NAN,
            mana: f64::INFINITY,
            energy_shield: f64::NAN,
            armour: f64::INFINITY,
            evasion: 100.0,
            fire_resistance: 75.0,
            cold_resistance: 70.0,
            ..Default::default()
        };
        let deltas = build_deltas(&before, &after);
        let by_key = |key: &str| deltas.iter().find(|d| d.key == key);

        assert!(
            by_key("Fire Res").is_none(),
            "unchanged finite field omitted"
        );
        let life = by_key("Life").expect("finite -> NaN must surface");
        assert!(life.after.is_nan() && life.delta.is_nan() && life.pct.is_none());

        let mana = by_key("Mana").expect("finite -> Inf must surface");
        assert!(mana.after.is_infinite() && mana.delta.is_infinite() && mana.pct.is_none());

        let es = by_key("Energy Shield").expect("NaN -> NaN must surface");
        assert!(es.before.is_nan() && es.after.is_nan() && es.pct.is_none());

        let armour = by_key("Armour").expect("Inf -> Inf must surface");
        assert!(armour.before.is_infinite() && armour.after.is_infinite() && armour.pct.is_none());

        let evasion = by_key("Evasion").expect("-Inf -> finite must surface");
        assert!(
            evasion.before.is_infinite() && evasion.delta.is_infinite() && evasion.pct.is_none()
        );

        let cold = by_key("Cold Res").expect("finite decrease must surface");
        assert_eq!(cold.delta, -5.0);
        assert!(cold.pct.is_some());
    }

    #[test]
    fn render_marginal_signs_positive_negative_and_non_finite_deltas() {
        let report = MarginalReport {
            data_version: "test".into(),
            provenance: pobr_build::provenance::CalculationProvenance {
                engine_version: env!("CARGO_PKG_VERSION").into(),
                data_version: Some("test".into()),
                data_sha256: "test".into(),
            },
            tree_version: TreeVersionDiag {
                build_tree_version: None,
                unknown_node_count: 0,
                unknown_nodes: vec![],
            },
            baseline_unsupported_modifiers: vec![],
            unsupported_modifiers: vec![],
            build: BuildSummary {
                level: 92,
                class_name: "Ranger".to_string(),
                ascendancy_name: "Deadeye".to_string(),
                allocated_node_count: 100,
                equipped_item_count: 9,
                socket_group_count: 6,
            },
            added_mod_texts: vec!["+50 to maximum Life".to_string()],
            deltas: vec![
                OutputDelta {
                    key: "Life".to_string(),
                    before: 1000.0,
                    after: 1050.0,
                    delta: 50.0,
                    pct: Some(5.0),
                },
                OutputDelta {
                    key: "DPS (hit)".to_string(),
                    before: 1000.0,
                    after: 1250.0,
                    delta: 250.0,
                    pct: Some(25.0),
                },
                OutputDelta {
                    key: "Mana".to_string(),
                    before: 200.0,
                    after: 175.0,
                    delta: -25.0,
                    pct: Some(-12.5),
                },
                OutputDelta {
                    key: "Energy Shield".to_string(),
                    before: 100.0,
                    after: f64::NAN,
                    delta: f64::NAN,
                    pct: None,
                },
                OutputDelta {
                    key: "Armour".to_string(),
                    before: 100.0,
                    after: f64::INFINITY,
                    delta: f64::INFINITY,
                    pct: None,
                },
            ],
            origins: Default::default(),
        };
        let text = render_marginal(&report);
        assert!(text.contains("(+50.00, +5.00%)"), "{text}");
        assert!(text.contains("(+250, +25.00%)"), "{text}");
        assert!(text.contains("(-25.00, -12.50%)"), "{text}");
        assert!(text.contains("(NaN, —)"), "{text}");
        assert!(text.contains("(+inf, —)"), "{text}");
    }

    #[test]
    fn explain_mod_with_marginal_reuses_build_data_parser_rules() {
        let dir = PathBuf::from(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/synthetic-pack"
        ));
        let game = GameData::new(dir.clone());
        let build_data = BuildData::load(&game).expect("load synthetic BuildData");
        let reused = ParseModRules::from_build_data(&build_data).expect("reuse parser rules");
        assert!(std::sync::Arc::ptr_eq(
            &reused.rules,
            build_data.parser_rules.as_ref().expect("compiled rules"),
        ));

        let mut missing_rules = build_data.clone();
        missing_rules.parser_rules = None;
        assert!(matches!(
            ParseModRules::from_build_data(&missing_rules),
            Err(CliError::ModParse(_))
        ));

        let xml =
            r#"<PathOfBuilding2><Build level="50" className="Moonkeeper"/></PathOfBuilding2>"#;
        let req = MarginalRequest {
            build_code: encode_code(xml).expect("encode synthetic build"),
            data_dir: dir,
            enemy_level: 50,
            enemy_tier: EnemyTier::Pinnacle,
            mode_effective: true,
            mod_texts: vec!["+50 to maximum Life".to_string()],
        };
        let json_str = explain_mod_with_marginal_json("+50 to maximum Life", &req, None)
            .expect("explain_mod_with_marginal_json succeeds");
        let value: serde_json::Value = serde_json::from_str(&json_str).expect("valid JSON");
        assert_eq!(value["explain"]["status"], "Parsed");
        assert_eq!(value["explain"]["mods"][0]["name"], "MaximumLife");
        let life_delta = value["marginal"]["deltas"]
            .as_array()
            .expect("deltas array")
            .iter()
            .find(|d| d["key"] == "Life")
            .expect("Life delta");
        let delta = life_delta["delta"].as_f64().expect("numeric life delta");
        assert!(delta >= 50.0, "expected >= +50 Life delta, got {delta}");

        let text = explain_mod_with_marginal_text("+50 to maximum Life", &req, None)
            .expect("explain_mod_with_marginal_text succeeds");
        assert!(text.contains("MaximumLife"), "{text}");
        assert!(
            text.contains(&format!("({},", fmt_signed_num(delta))),
            "{text}"
        );
    }
}

#[cfg(test)]
mod shared_build_api_tests {
    use std::collections::BTreeMap;
    use std::path::Path;
    use std::rc::Rc;

    use pobr_build::api::{calculate, decode, encode};
    use pobr_build::xml_write::{XmlInput, write_build_xml};
    use pobr_build::{BuildData, encode_pob_code};
    use pobr_gamedata::GameData;
    use serde_json::{Value, json};

    fn load_synthetic() -> (Rc<GameData>, Rc<BuildData>) {
        let dir = Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/synthetic-pack"
        ));
        let game = Rc::new(GameData::new(dir));
        let data = Rc::new(BuildData::load(&game).expect("load synthetic BuildData"));
        (game, data)
    }

    #[test]
    fn cli_reuses_shared_api_xml_write_and_multiformat_codecs_directly() {
        let (game, data) = load_synthetic();
        let ring = "Rarity: RARE\nMoon Band\nMoonstone Loop\nImplicits: 0\n+25 to maximum Life";
        let tree_version = game.tree_version().expect("synthetic tree version");

        // 1. Direct xml_write -> PoB code -> api::decode::decode_build_json
        let xml = write_build_xml(&XmlInput {
            active_weapon_set: 1,
            weapon_set_nodes: &[Vec::new(), Vec::new(), Vec::new()],
            level: 50,
            class_name: "Moonkeeper",
            ascendancy_name: "",
            tree_version,
            allocated_nodes: &[1, 2, 3],
            attribute_choices: &BTreeMap::new(),
            variant_overrides: &BTreeMap::new(),
            items: vec![("Ring 1".to_string(), ring.to_string())],
            flasks: Vec::new(),
            jewels: Vec::new(),
            socket_groups: Vec::new(),
            main_socket_group: None,
            config_inputs: BTreeMap::new(),
            custom_modifier_blocks: &[],
            notes: Some("cli direct xml_write"),
            party: &Default::default(),
            tattoo_runes: &BTreeMap::new(),
            beast_companion: None,
        });
        let direct_code = encode_pob_code(&xml).expect("encode direct xml");
        let decoded: Value = serde_json::from_str(
            &decode::decode_build_json(&direct_code).expect("decode direct build"),
        )
        .unwrap();
        assert_eq!(decoded["character"]["class_name"], "Moonkeeper");
        assert_eq!(decoded["character"]["level"], 50);
        assert_eq!(decoded["tree"]["allocated_nodes"], json!([1, 2, 3]));
        assert_eq!(decoded["notes"], "cli direct xml_write");

        // 2. api::encode::encode_build_json -> api::calculate::calculate_build_json
        let bare_code = encode::encode_build_json(
            &json!({
                "character": {"level": 50, "class_name": "Moonkeeper"},
            })
            .to_string(),
            || Ok(Rc::clone(&data)),
            || Ok(Rc::clone(&game)),
            str::to_owned,
        )
        .expect("encode bare build via pobr_build::api");
        let request = json!({
            "character": {"level": 50, "class_name": "Moonkeeper"},
            "allocated_nodes": [1, 2, 3],
            "items": [{"slot": "ring1", "text": ring}],
            "notes": "cli direct api",
            "breakdowns": []
        });
        let encoded_code = encode::encode_build_json(
            &request.to_string(),
            || Ok(Rc::clone(&data)),
            || Ok(Rc::clone(&game)),
            str::to_owned,
        )
        .expect("encode build via pobr_build::api");

        let bare_calc: Value = serde_json::from_str(
            &calculate::calculate_build_json(
                &json!({"pob_code": bare_code, "breakdowns": []}).to_string(),
                || Ok(Rc::clone(&data)),
                || Ok(Rc::clone(&game)),
                env!("CARGO_PKG_VERSION"),
                str::to_owned,
            )
            .expect("calculate bare build"),
        )
        .unwrap();
        let geared_calc: Value = serde_json::from_str(
            &calculate::calculate_build_json(
                &json!({"pob_code": encoded_code, "breakdowns": []}).to_string(),
                || Ok(Rc::clone(&data)),
                || Ok(Rc::clone(&game)),
                env!("CARGO_PKG_VERSION"),
                str::to_owned,
            )
            .expect("calculate encoded build"),
        )
        .unwrap();
        let direct_calc: Value = serde_json::from_str(
            &calculate::calculate_build_json(
                &json!({"pob_code": direct_code, "breakdowns": []}).to_string(),
                || Ok(Rc::clone(&data)),
                || Ok(Rc::clone(&game)),
                env!("CARGO_PKG_VERSION"),
                str::to_owned,
            )
            .expect("calculate direct xml build"),
        )
        .unwrap();
        let life_of = |resp: &Value| {
            resp["stats"]
                .as_array()
                .unwrap()
                .iter()
                .find(|row| row["id"] == "Life")
                .unwrap()["value"]
                .as_f64()
                .unwrap()
        };
        assert!(
            life_of(&geared_calc) >= life_of(&bare_calc) + 55.0,
            "node 3 (+30 Life) + ring (+25 Life) must raise Life by at least 55 (bare={}, geared={})",
            life_of(&bare_calc),
            life_of(&geared_calc)
        );
        assert!(
            (life_of(&geared_calc) - life_of(&direct_calc)).abs() < 1e-6,
            "api::encode::encode_build_json must match direct xml_write output"
        );

        // 3. Multi-format .build encode/decode via api::decode::{encode_build_file_json, decode_build_file_json}
        let planner_export: Value = serde_json::from_str(
            &decode::encode_build_file_json(
                &json!({"code": encoded_code, "name": "CLI Planner Roundtrip"}).to_string(),
                || Ok(Rc::clone(&data)),
                || Ok(Rc::clone(&game)),
            )
            .expect("export planner .build"),
        )
        .unwrap();
        let planner_content = planner_export["files"][0]["content"]
            .as_str()
            .expect("planner .build content");
        let planner_decoded: Value = serde_json::from_str(
            &decode::decode_build_file_json(
                planner_content,
                || Ok(Rc::clone(&data)),
                || Ok(Rc::clone(&game)),
                |_| None,
            )
            .expect("decode planner .build"),
        )
        .unwrap();
        assert!(planner_content.contains("CLI Planner Roundtrip"));
        assert_eq!(planner_decoded["tree"]["allocated_nodes"], json!([1, 2, 3]));

        let retired = decode::decode_build_file_json(
            &json!({
                "name": "Legacy Test",
                "passives": [{"id": "synthetic_node_1"}, {"id": "synthetic_node_3"}],
                "items": [],
                "skills": []
            })
            .to_string(),
            || Ok(Rc::clone(&data)),
            || Ok(Rc::clone(&game)),
            |_| None,
        )
        .expect_err("retired equipment documents must not open as empty builds");
        assert_eq!(retired.code, "decode_error");
    }
}

#[cfg(all(feature = "test-real-data", not(test)))]
#[doc(hidden)]
#[path = "../tests/real_data/test_real_data.rs"]
pub mod test_real_data;
