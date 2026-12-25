//! `pobr`: Path of Exile 2 build calculator, inspector, editor, and debug CLI.
//!
//! `main` only glues together CLI argument parsing, I/O, formatting, and exit codes.
//! All domain logic lives in the `pobr_cli` library modules for direct unit testing.

use std::fs;
use std::io::{IsTerminal, Read};
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Args, CommandFactory, Parser, Subcommand};
use pobr_calc::calc::MinimalInput;
use pobr_cli::audit_cmd::{self, AuditCmdOpts};
use pobr_cli::build_cmd::{
    BuildExportOpts, BuildImportOpts, BuildNewOpts, BuildNotesOpts, BuildStatusOpts,
    BuildTargetSource, ExportFormat, WorkspaceOp, WorkspaceOpts,
};
use pobr_cli::build_edit_cmd::{
    BuildPatchOpts, LoadoutOp, LoadoutOpts, SetCharacterOpts, build_loadout, build_patch,
    build_set_character,
};
use pobr_cli::calc_cmd::{
    self, CalcAttributionOpts, CalcBreakdownOpts, CalcCompareOpts, CalcMinimalOpts, CalcOverrides,
    CalcRunOpts, CalcSkillsOpts, CalcUsageOpts,
};
use pobr_cli::catalog_cmd::{self, CatalogQuery};
use pobr_cli::checkpoint_cmd;
use pobr_cli::config_cmd::{self, CustomModOp, CustomModOpts, PartyOp, PartyOpts};
use pobr_cli::craft_cmd::{self, CraftInspectOpts, CraftOddsCmdOpts, CraftSweetspotCmdOpts};
use pobr_cli::data_cmd;
use pobr_cli::debug_cmd::wegame::{
    self, WeGameBuildListOpts, WeGameEndpoints, WeGameFetchOpts, WeGameMode, WeGameServer,
};
use pobr_cli::doctor_cmd;
use pobr_cli::econ_cmd;
use pobr_cli::error::{CliFailure, EXIT_BAD_REQUEST};
use pobr_cli::ground_cmd::{self, GroundCmdOpts};
use pobr_cli::item_cmd::{
    self, CraftBaseOpts, EditItemLinesOpts, FlaskOp, FlaskOpts, ItemEquipOpts, ItemFitOpts,
    ReforgeRunesOpts, UniqueDraftOpts,
};
use pobr_cli::live_net::LiveEndpoints;
use pobr_cli::lookup_cmd::{
    self, LookupMechanismOpts, LookupRankSkillsOpts, LookupSkillDetailOpts,
};
use pobr_cli::mod_i18n_cmd::{self, ModExplainOpts};
use pobr_cli::ninja_cmd::{self, NinjaSearchOpts};
use pobr_cli::optimize_cmd::{
    self, OptimizeAffixesOpts, OptimizeEquipmentOpts, OptimizeGemsOpts, OptimizeJewelPassivesOpts,
    OptimizePassivesOpts, OptimizePriorityOpts, OptimizeSupportsOpts, OptimizeVariantsOpts,
};
use pobr_cli::output::{OutputFormat, OutputFormatArg, apply_output_hygiene};
use pobr_cli::plan_cmd;
use pobr_cli::regex_cmd::{self, RegexWaystoneOpts};
use pobr_cli::setup_cmd::{self, SetupHost, SetupOpts};
use pobr_cli::skill_cmd::{self, AddGroupOpts, GemAddOpts, GemEditOpts, SkillCompatibleOpts};
use pobr_cli::solve_cmd::{
    self, SolveFixGapsOpts, SolveInstillOpts, SolveRunesOpts, SolveSpiritOpts,
};
use pobr_cli::trade_cmd::{self, TradeScoreOpts, TradeUrlOpts, TradeWeightsOpts};
use pobr_cli::trade_live_cmd::{
    self, TradeLiveSearchOpts, TradeLiveUpgradesOpts, TradePriceCheckOpts,
};
use pobr_cli::tree_cmd::{
    self, TreeEditOpts, TreeJewelOp, TreeJewelOpts, TreePlanCmdOpts, TreePowerOpts,
    TreePruneCmdOpts, TreeRadiusJewelsCmdOpts, TreeSteinerCmdOpts,
};
use pobr_cli::what_if_cmd::{self, AblateCmdOpts, AblateKindArg, ExpectDirection, WhatIfOpts};
use pobr_cli::{CalculateBuildRequest, CalculateRequest, ParseItemRequest, skills};
use pobr_data::monster::EnemyTier;
use pobr_gamedata::{GameData, ResolveOptions, resolve_data_location};

#[derive(Debug, Parser)]
#[command(
    name = "pobr",
    about = "Path of Building in Rust — PoE2 build calculator, editor, and inspector CLI",
    version
)]
struct Cli {
    /// Print the built-in agent skill guide (`pobr --skill`, `pobr --skill list`,
    /// or `pobr --skill <topic>`). Works with zero game data installed.
    #[arg(long, num_args = 0..=1, default_missing_value = "", value_name = "TOPIC")]
    skill: Option<String>,

    /// Explicit game data root (containing `CURRENT`) or version directory (`manifest.json`).
    #[arg(long, global = true, value_name = "PATH", conflicts_with = "data_pack")]
    data_dir: Option<PathBuf>,

    /// Single-file `pobr-data.json.gz` game data pack (loaded in memory).
    #[arg(long, global = true, value_name = "PATH", conflicts_with = "data_dir")]
    data_pack: Option<PathBuf>,

    /// Read mod and item lines written in this language, and show localized names/lines
    /// where supported (e.g. zh-CN). Numbers, IDs, and calculation are language-independent.
    #[arg(long, global = true, value_name = "LOCALE")]
    lang: Option<String>,

    /// Output format (auto: CSV for tables, concise key-value for summaries; csv, json, or text).
    #[arg(long, value_enum, value_name = "FORMAT")]
    format: Option<OutputFormatArg>,

    /// Emit RFC-4180 CSV output.
    #[arg(long, global = true)]
    csv: bool,

    /// Emit machine-readable JSON output (and structured JSON errors on stderr).
    #[arg(long, global = true)]
    json: bool,

    /// Emit single-line compact JSON output (and structured JSON errors on stderr).
    #[arg(long, global = true)]
    compact: bool,

    /// Emit concise plain-text output.
    #[arg(long = "text")]
    plain_text: bool,

    /// Hard-block any network call (exits with code 5 on commands that require network).
    #[arg(long, global = true)]
    offline: bool,

    /// Build target (`.pobr.json`, workspace file, share code, or `-` for stdin).
    /// Overrides `POBR_BUILD` and the pinned default (`pobr build use`) for this command only.
    #[arg(short = 'b', long, global = true, value_name = "TARGET")]
    build: Option<String>,

    /// Case-insensitive dot-path JSON field projection (requires `--json` or `--compact`).
    /// Always preserves top-level `coverage_gate` when present.
    #[arg(long, global = true, value_delimiter = ',', value_name = "PATHS")]
    fields: Vec<String>,

    /// Hard byte budget for stdout; refuses oversized output with narrowing hints.
    #[arg(long, global = true, value_name = "BYTES")]
    max_output_bytes: Option<usize>,

    #[command(subcommand)]
    command: Option<Command>,
}

/// Output format override flags for new subtrees (non-conflicting with `build export --format`
/// and legacy `parse-item --text` / `encode-code --text`).
#[derive(Debug, Clone, Copy, Default, Args)]
struct SubFormatArgs {
    /// Output format (`auto`, `csv`, `json`, `text`).
    #[arg(long, global = true, value_enum, value_name = "FORMAT")]
    format: Option<OutputFormatArg>,
    /// Emit concise plain-text output.
    #[arg(long = "text", global = true)]
    plain_text: bool,
}

#[derive(Debug, Clone, Copy, Default, Args)]
struct TextFlagArgs {
    /// Emit concise plain-text output.
    #[arg(long = "text")]
    plain_text: bool,
}

/// Common ephemeral calculation override flags.
#[derive(Debug, Clone, Default, Args)]
struct CalcOverrideArgs {
    /// Evaluate every skill marked for Full DPS.
    #[arg(long)]
    full_dps: bool,
    /// Override main socket group by 0-based index or skill name/id.
    #[arg(long, value_name = "INDEX_OR_NAME")]
    skill: Option<String>,
    /// Override active skill part (1-based `main_active_skill`).
    #[arg(long, value_name = "INDEX")]
    part: Option<usize>,
    /// Ephemeral config input override (`KEY=VALUE`). Repeatable.
    #[arg(long = "config", value_name = "KEY=VALUE")]
    config: Vec<String>,
    /// Enemy tier override: none, boss, pinnacle, or uber.
    #[arg(long, value_name = "TIER")]
    enemy_tier: Option<String>,
    /// Enemy level override (0 matches character level).
    #[arg(long, value_name = "LEVEL")]
    enemy_level: Option<u32>,
    /// Use panel numbers (ignoring enemy interaction) instead of effective DPS.
    #[arg(long)]
    panel: bool,
}

impl CalcOverrideArgs {
    fn into_overrides(self, config_context: bool) -> CalcOverrides {
        CalcOverrides {
            full_dps: self.full_dps,
            skill: self.skill,
            part: self.part,
            config: self.config,
            enemy_tier: self.enemy_tier,
            enemy_level: self.enemy_level,
            panel: self.panel,
            config_context,
        }
    }
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Inspect, locate, and verify game data snapshots and `--data-pack` archives.
    Data(DataArgs),
    /// Create, import, export, inspect, patch, and organize `.pobr.json` builds and workspaces.
    Build(BuildArgs),
    /// Calculate builds, inspect stat breakdowns, attribution, line usage, and skill metrics.
    Calc(CalcArgs),
    /// Audit build health: Pinnacle dewatering, LineUsage coverage gate, defense layers, and bottlenecks.
    Audit(AuditArgs),
    /// Zero-residue in-memory CoW what-if simulator (equip, borrow, tree, gem, config; `--apply` to persist).
    WhatIf(WhatIfArgs),
    /// Predict expected metric direction (`--expect up|down|flat`) and assert via CoW recalculation.
    Verify(VerifyArgs),
    /// Rank marginal contribution loss by ablating nodes, gems, items, affixes, or configs (+ `--pairs`).
    Ablate(AblateArgs),
    /// Inspect, search, preview, edit, check connectivity, socket jewels, and rank passive nodes.
    Tree(TreeArgs),
    /// Inspect, equip, unequip, parse, classify, normalize, reforge runes, and import items.
    Item(ItemArgs),
    /// Inspect and edit skill socket groups, gems, and support compatibility.
    Skill(SkillArgs),
    /// Inspect and edit configuration inputs, custom modifier blocks, and party members.
    Config(ConfigArgs),
    /// Plan upgrades for supports, passives, jewels, equipment, gems, affixes, slots, and variants.
    Optimize(OptimizeArgs),
    /// High-value offline solvers: fix-gaps, Spirit budgets, legal rune rankings, and amulet instill.
    Solve(SolveArgs),
    /// Offline trade weights, item scoring, URL generation, plus zero-cookie live Trade2 queries.
    Trade(TradeArgs),
    /// Zero-cookie live PoE2 economy rates, item price lookup, and market scanning (poe2scout).
    Econ(EconArgs),
    /// Zero-cookie public `poe.ninja` PoE2 ladder snapshots, build search, and character lookup.
    Ninja(NinjaArgs),
    /// Search and inspect read-only game data catalogs (CSV by default).
    Catalog(CatalogArgs),
    /// Cross-catalog PoE2 encyclopedia: bilingual mechanism search, 1–40 skill detail, skill ranking.
    Lookup(LookupArgs),
    /// Verified PoE2 1.0 mechanics grounding cards with optional live engine constant `--verify`.
    Ground(GroundArgs),
    /// Pure-Rust PoE2 crafting inspection, conditional affix hit odds, and ilvl sweetspot sweep.
    Craft(CraftArgs),
    /// Compile verified <=50-char PoE2 Waystone, item, and vendor search regexes (`!` outside quotes).
    Regex(RegexArgs),
    /// Parse or dissect individual modifier lines.
    Mod(ModArgs),
    /// Translate mod lines, parse localized lines, or look up localized game names.
    I18n(I18nArgs),
    /// Debugging workflows (e.g. `pobr debug wegame`).
    Debug(DebugArgs),
    /// Install or refresh bundled agent skills in workspace or global host directories.
    Setup(SetupArgs),
    /// Check CLI binary, game data snapshot, pinned build, installed skills, and network posture.
    Doctor(DoctorArgs),
    /// Deterministically route a natural-language PoE2 question to ordered `pobr` commands.
    Plan(PlanArgs),

    // Legacy 7 subcommands (100% backward compatible)
    /// Run a minimal calc from base stats plus mod text, printing the key fields as JSON.
    Calculate(CalculateArgs),
    /// Run a full calc from a PoB build code — gear, tree, gems, character base and
    /// enemy — printing the result as JSON, or with --breakdown how it arrives at
    /// the stats asked for, as text.
    CalculateBuild(CalculateBuildArgs),
    /// Parse one mod line and print what the parser made of it.
    ParseMod(ParseModArgs),
    /// Break one mod line all the way down: name, type and value plus the flags and
    /// tags that decide when it applies and how it scales, each explained in prose.
    ExplainMod(ExplainModArgs),
    /// Parse PoB or in-game clipboard item text from --text, --file or stdin,
    /// printing the parsed item and its modifiers as JSON.
    ParseItem(ParseItemArgs),
    /// Decode a PoB build code into its XML.
    DecodeCode(CodeArgs),
    /// Encode XML from --text, --file or stdin into a PoB build code.
    EncodeCode(TextSourceArgs),
}

// ---------------------------------------------------------------------------
// `pobr data`
// ---------------------------------------------------------------------------

#[derive(Debug, Args)]
struct DataArgs {
    #[command(flatten)]
    fmt: SubFormatArgs,
    #[command(subcommand)]
    command: DataCommand,
}

#[derive(Debug, Subcommand)]
enum DataCommand {
    /// Show active game data version, patch, schema, provenance, path, and locales.
    Info,
    /// List available locales with fallback chains and template availability (CSV by default).
    Locales,
    /// Print the resolved game data path (and provenance with --csv/--json).
    Path,
    /// Verify `CURRENT`, manifest digests, `GameData`, and full `BuildData` load.
    Verify,
}

// ---------------------------------------------------------------------------
// `pobr build`
// ---------------------------------------------------------------------------

#[derive(Debug, Args)]
struct BuildArgs {
    #[command(subcommand)]
    command: BuildCommand,
}

#[derive(Debug, Subcommand)]
enum BuildCommand {
    /// Create a blank `.pobr.json` build file (Web `SavedSession` v1 schema).
    New(BuildNewArgs),
    /// Import a PoB2 share code, `.pobr.json`, `.build`, WeGame JSON, or `-` stdin into `.pobr.json`.
    Import(BuildImportArgs),
    /// Export a `.pobr.json` build to a PoB2 share code, `.pobr.json`, or Build Planner `.build`.
    Export(BuildExportArgs),
    /// Show a structured summary (or `--full` raw `.pobr.json`) of a build.
    Show(BuildShowArgs),
    /// Pin an editable build file as the default target across commands (`pobr build unuse` clears).
    Use(BuildUseArgs),
    /// Clear the pinned default build profile (idempotent).
    Unuse(BuildUnuseArgs),
    /// Show the active build target, pinned default, summary, and optional `--calc` metrics.
    Status(BuildStatusArgs),
    /// Read or update build notes (preserves per-entity annotations).
    Notes(BuildNotesArgs),
    /// Manage multi-build / multi-stage `BuildWorkspace` JSON files.
    Workspace(WorkspaceArgs),
    /// Apply a `BuildPatchInput` JSON patch atomically to a `.pobr.json` build.
    Patch(BuildPatchArgs),
    /// Update character level, class, or ascendancy on a `.pobr.json` build.
    SetCharacter(BuildSetCharacterArgs),
    /// List, switch, copy, rename, or delete PoB2 loadouts embedded in a build.
    Loadout(BuildLoadoutArgs),
    /// Save, list, diff, or restore named build checkpoints (stored outside `.pobr.json`).
    Checkpoint(BuildCheckpointArgs),
    /// Undo the last recorded build mutation (up to 30 steps).
    Undo(BuildHistoryArgs),
    /// Redo the most recently undone build mutation.
    Redo(BuildHistoryArgs),
}

#[derive(Debug, Args)]
struct BuildNewArgs {
    #[command(flatten)]
    fmt: SubFormatArgs,
    /// Character class name (defaults to the first class in game data).
    #[arg(long = "class", value_name = "NAME")]
    class_name: Option<String>,
    /// Ascendancy class name (optional).
    #[arg(long = "ascendancy", value_name = "NAME")]
    ascendancy_name: Option<String>,
    /// Character level (1..=100).
    #[arg(long, default_value_t = 1)]
    level: u32,
    /// Initial free-form build notes.
    #[arg(long)]
    notes: Option<String>,
    /// Write `.pobr.json` atomically to this path instead of printing to stdout.
    #[arg(short = 'o', long = "out", value_name = "PATH")]
    out: Option<PathBuf>,
    /// Pin the saved build file as the default target (requires `-o/--out`; skipped on `--dry-run`).
    #[arg(long = "use")]
    use_pinned: bool,
    /// Validate without writing to disk.
    #[arg(long)]
    dry_run: bool,
}

#[derive(Debug, Args)]
struct BuildImportArgs {
    #[command(flatten)]
    fmt: SubFormatArgs,
    /// Source file path, PoB2 share code, public share URL (`pobb.in`/`pastebin`/`poe2db`/`wegame`), or `-`.
    source: Option<String>,
    /// Auto-discover local desktop PoB2 `Builds/*.xml` files (offline).
    #[arg(long)]
    list_local: bool,
    /// Custom directory to scan when `--list-local` is set.
    #[arg(long, value_name = "DIR")]
    builds_dir: Option<PathBuf>,
    /// Write resulting `.pobr.json` atomically to this path instead of printing to stdout.
    #[arg(short = 'o', long = "out", value_name = "PATH")]
    out: Option<PathBuf>,
    /// Pin the saved `.pobr.json` as the default target (requires `-o/--out`; skipped on `--dry-run`).
    #[arg(long = "use")]
    use_pinned: bool,
    /// Also calculate the imported build and include DPS/Life/ES/EHP/resists & diagnostics (requires `-o/--out`).
    #[arg(long)]
    calc: bool,
    /// Run a full single-shot intake audit (dewatering + LineUsage coverage gate + bottlenecks; requires `-o/--out`).
    #[arg(long)]
    intake: bool,
    /// Validate and decode without writing to disk.
    #[arg(long)]
    dry_run: bool,
}

#[derive(Debug, Args)]
struct BuildUseArgs {
    #[command(flatten)]
    fmt: SubFormatArgs,
    /// Path to an editable build file (`.pobr.json`, `pobr-build`, or `BuildWorkspace`) to pin.
    path: PathBuf,
}

#[derive(Debug, Args)]
struct BuildUnuseArgs {
    #[command(flatten)]
    fmt: SubFormatArgs,
}

#[derive(Debug, Args)]
struct BuildStatusArgs {
    #[command(flatten)]
    fmt: SubFormatArgs,
    /// Optional build target to inspect (one-shot override; does not modify the pinned default).
    source: Option<String>,
    /// Also run calculation and include DPS, defences, resists, and diagnostics.
    #[arg(long)]
    calc: bool,
    #[command(flatten)]
    overrides: CalcOverrideArgs,
}

#[derive(Debug, Args)]
struct BuildExportArgs {
    #[command(flatten)]
    text_flag: TextFlagArgs,
    /// Build file path (optional when `-b/--build` or `POBR_BUILD` is set; `-` for stdin).
    source: Option<String>,
    /// Export target format: `code`, `pobr`, or `build-file`.
    #[arg(long = "format", value_enum, default_value_t = ExportFormat::Code, value_name = "TARGET")]
    export_format: ExportFormat,
    /// Build name embedded in `--format build-file` exports.
    #[arg(long)]
    name: Option<String>,
    /// Export every loadout for `--format build-file`.
    #[arg(long)]
    all_loadouts: bool,
    /// Write exported output atomically to this path (or directory for multi-loadout `.build`).
    #[arg(short = 'o', long = "out", value_name = "PATH")]
    out: Option<PathBuf>,
    /// Compute export without writing to disk.
    #[arg(long)]
    dry_run: bool,
}

#[derive(Debug, Args)]
struct BuildShowArgs {
    #[command(flatten)]
    fmt: SubFormatArgs,
    /// Build file path (optional when `-b/--build` or `POBR_BUILD` is set; `-` for stdin).
    source: Option<String>,
    /// Emit the complete raw `SavedSession` v1 `.pobr.json` state.
    #[arg(long)]
    full: bool,
}

#[derive(Debug, Args)]
struct BuildNotesArgs {
    #[command(flatten)]
    fmt: SubFormatArgs,
    /// Build file path (optional when `-b/--build` or `POBR_BUILD` is set; `-` for stdin).
    source: Option<String>,
    /// Replace notes with this text.
    #[arg(long = "set", value_name = "TEXT", conflicts_with = "file")]
    set_text: Option<String>,
    /// Replace notes with the contents of this file.
    #[arg(long = "file", value_name = "PATH", conflicts_with = "set_text")]
    file: Option<PathBuf>,
    /// Write updated file to this path instead of updating the source file in place.
    #[arg(short = 'o', long = "out", value_name = "PATH")]
    out: Option<PathBuf>,
    /// Preview update without writing to disk.
    #[arg(long)]
    dry_run: bool,
}

#[derive(Debug, Args)]
struct BuildPatchArgs {
    #[command(flatten)]
    fmt: SubFormatArgs,
    /// Inline `BuildPatchInput` JSON string (or pass `--file` / stdin `-`).
    #[arg(conflicts_with = "file")]
    patch: Option<String>,
    /// Read `BuildPatchInput` JSON from a file (or `-` for stdin).
    #[arg(long, value_name = "PATH", conflicts_with = "patch")]
    file: Option<String>,
    /// Write updated `.pobr.json` to this path instead of updating in place.
    #[arg(short = 'o', long = "out", value_name = "PATH")]
    out: Option<PathBuf>,
    /// Validate and preview patch without writing to disk.
    #[arg(long)]
    dry_run: bool,
}

#[derive(Debug, Args)]
struct BuildSetCharacterArgs {
    #[command(flatten)]
    fmt: SubFormatArgs,
    /// Build file path (optional when `-b/--build` or `POBR_BUILD` is set).
    source: Option<String>,
    /// Character level (1..=100).
    #[arg(long)]
    level: Option<u32>,
    /// Character class name.
    #[arg(long = "class", value_name = "NAME")]
    class_name: Option<String>,
    /// Ascendancy name (`none` or `""` clears ascendancy).
    #[arg(long = "ascendancy", value_name = "NAME")]
    ascendancy_name: Option<String>,
    /// Write updated file to this path instead of updating in place.
    #[arg(short = 'o', long = "out", value_name = "PATH")]
    out: Option<PathBuf>,
    /// Preview without writing to disk.
    #[arg(long)]
    dry_run: bool,
}

#[derive(Debug, Args)]
struct BuildLoadoutArgs {
    #[command(flatten)]
    fmt: SubFormatArgs,
    #[command(subcommand)]
    command: LoadoutCommand,
}

#[derive(Debug, Subcommand)]
enum LoadoutCommand {
    /// List loadouts in a build (CSV `index,name,active` by default).
    List {
        /// Build file or share code (optional when `-b/--build` or `POBR_BUILD` is set).
        source: Option<String>,
    },
    /// Switch the active loadout in a `.pobr.json` build.
    Switch {
        /// Loadout index (0-based) or name.
        target: String,
        #[arg(long)]
        tree: Option<usize>,
        #[arg(long)]
        item: Option<usize>,
        #[arg(long)]
        skill: Option<usize>,
        #[arg(long)]
        config: Option<usize>,
        #[arg(short = 'o', long = "out", value_name = "PATH")]
        out: Option<PathBuf>,
        #[arg(long)]
        dry_run: bool,
    },
    /// Copy (duplicate) a loadout under a new name.
    Copy {
        /// Name for the copied loadout.
        name: String,
        /// Source loadout index or name (defaults to active loadout).
        #[arg(long)]
        from: Option<String>,
        /// Operate on a single named set kind (`config` or `skill`).
        #[arg(long)]
        kind: Option<String>,
        #[arg(short = 'o', long = "out", value_name = "PATH")]
        out: Option<PathBuf>,
        #[arg(long)]
        dry_run: bool,
    },
    /// Rename a loadout.
    Rename {
        /// New loadout name.
        name: String,
        /// Target loadout index or name (defaults to active loadout).
        #[arg(long)]
        target: Option<String>,
        /// Operate on a single named set kind (`config` or `skill`).
        #[arg(long)]
        kind: Option<String>,
        #[arg(short = 'o', long = "out", value_name = "PATH")]
        out: Option<PathBuf>,
        #[arg(long)]
        dry_run: bool,
    },
    /// Delete a loadout.
    Delete {
        /// Target loadout index or name (defaults to active loadout).
        target: Option<String>,
        /// Operate on a single named set kind (`config` or `skill`).
        #[arg(long)]
        kind: Option<String>,
        #[arg(short = 'o', long = "out", value_name = "PATH")]
        out: Option<PathBuf>,
        #[arg(long)]
        dry_run: bool,
    },
}

#[derive(Debug, Args)]
struct WorkspaceArgs {
    #[command(flatten)]
    fmt: SubFormatArgs,
    #[command(subcommand)]
    command: WorkspaceCommand,
}

#[derive(Debug, Subcommand)]
enum WorkspaceCommand {
    /// List builds and stages in a workspace file (CSV by default).
    List {
        /// Workspace JSON path (optional when `-b/--build` or `POBR_BUILD` is set).
        workspace: Option<String>,
    },
    /// Select the active build (and optionally active stage).
    Select {
        /// Build ID or unique name.
        target: String,
        /// Optional stage ID or unique name within the build.
        #[arg(long, value_name = "STAGE")]
        stage: Option<String>,
        #[arg(short = 'o', long = "out", value_name = "PATH")]
        out: Option<PathBuf>,
        #[arg(long)]
        dry_run: bool,
    },
    /// Add a new build to the workspace and select it.
    Add {
        #[arg(long, default_value = "")]
        name: String,
        #[arg(long, value_name = "PATH")]
        from: Option<String>,
        #[arg(long = "class", value_name = "NAME")]
        class_name: Option<String>,
        #[arg(long = "ascendancy", value_name = "NAME")]
        ascendancy_name: Option<String>,
        #[arg(long, default_value_t = 1)]
        level: u32,
        #[arg(short = 'o', long = "out", value_name = "PATH")]
        out: Option<PathBuf>,
        #[arg(long)]
        dry_run: bool,
    },
    /// Duplicate a build (or with `--stage`, duplicate the active stage).
    Dup {
        target: Option<String>,
        #[arg(long, value_name = "NAME")]
        name: String,
        #[arg(long)]
        stage: bool,
        #[arg(short = 'o', long = "out", value_name = "PATH")]
        out: Option<PathBuf>,
        #[arg(long)]
        dry_run: bool,
    },
    /// Rename a build (or with `--stage [STAGE]`, rename a stage).
    Rename {
        target: Option<String>,
        #[arg(long, value_name = "NAME")]
        name: String,
        #[arg(long, num_args = 0..=1, default_missing_value = "", value_name = "STAGE")]
        stage: Option<String>,
        #[arg(short = 'o', long = "out", value_name = "PATH")]
        out: Option<PathBuf>,
        #[arg(long)]
        dry_run: bool,
    },
    /// Remove a build (or with `--stage [STAGE]`, remove a stage).
    Rm {
        target: Option<String>,
        #[arg(long, num_args = 0..=1, default_missing_value = "", value_name = "STAGE")]
        stage: Option<String>,
        #[arg(short = 'o', long = "out", value_name = "PATH")]
        out: Option<PathBuf>,
        #[arg(long)]
        dry_run: bool,
    },
}

// ---------------------------------------------------------------------------
// `pobr calc`
// ---------------------------------------------------------------------------

#[derive(Debug, Args)]
struct CalcArgs {
    #[command(flatten)]
    fmt: SubFormatArgs,
    #[command(subcommand)]
    command: CalcCommand,
}

#[derive(Debug, Subcommand)]
enum CalcCommand {
    /// Run a full build calculation (concise summary; `--csv` flat stats; `--json` full response).
    Run {
        /// Build target (optional when `-b/--build` or `POBR_BUILD` is set).
        source: Option<String>,
        #[command(flatten)]
        overrides: CalcOverrideArgs,
        /// Include config visibility context in `--json` output.
        #[arg(long)]
        config_context: bool,
    },
    /// Show detailed source/formula breakdown for one display stat (CSV by default).
    Breakdown {
        /// Build target (optional when `-b/--build` or `POBR_BUILD` is set).
        source: Option<String>,
        /// Display stat ID (e.g. `TotalDPS`, `Life`, `TotalEHP`).
        #[arg(long, value_name = "STAT_ID")]
        stat: String,
        /// Actor (`player` or `minion:<index>`).
        #[arg(long, value_name = "ACTOR")]
        actor: Option<String>,
        #[command(flatten)]
        overrides: CalcOverrideArgs,
    },
    /// List breakdown descriptor kinds for every display stat (CSV by default; needs no game data).
    Descriptors {
        #[arg(long, value_name = "QUERY")]
        search: Option<String>,
        /// Max rows (0 = unlimited).
        #[arg(long, default_value_t = 0)]
        limit: usize,
    },
    /// Compute per-source marginal contribution deltas by removing each item/group/flask (CSV by default).
    Attribution {
        /// Build target (optional when `-b/--build` or `POBR_BUILD` is set).
        source: Option<String>,
        /// Display stat IDs to attribute (comma-separated).
        #[arg(long, value_delimiter = ',', value_name = "STATS")]
        fields: Vec<String>,
        /// Primary stat for CSV `delta,pct` columns (defaults to `TotalDPS`).
        #[arg(long, value_name = "STAT_ID")]
        stat: Option<String>,
        #[command(flatten)]
        overrides: CalcOverrideArgs,
    },
    /// Show line-by-line modifier usage and unsupported diagnostics (CSV by default).
    Usage {
        /// Build target (optional when `-b/--build` or `POBR_BUILD` is set).
        source: Option<String>,
        /// Only show non-applied / problematic lines.
        #[arg(long)]
        only_issues: bool,
        /// Filter by status (`applied`, `partial`, `inactive`, `unread`, `unparsed`, etc.).
        #[arg(long, value_name = "STATUS")]
        status: Option<String>,
        #[command(flatten)]
        overrides: CalcOverrideArgs,
    },
    /// Evaluate every active skill independently (CSV by default).
    Skills {
        /// Build target (optional when `-b/--build` or `POBR_BUILD` is set).
        source: Option<String>,
        #[command(flatten)]
        overrides: CalcOverrideArgs,
    },
    /// Compare two builds side-by-side: stat deltas (CSV by default) and structural diffs.
    Compare {
        /// Baseline build A (`.pobr.json`, workspace, share code, or `-`).
        build_a: String,
        /// Candidate build B (`.pobr.json`, workspace, share code, or `-`).
        build_b: String,
        /// Configuration comparison basis: `own` (each build's config) or `a` (share build A's config).
        #[arg(long, default_value = "own", value_name = "BASIS")]
        basis: String,
        /// Include unchanged stats in CSV/text output (default shows changed stats only).
        #[arg(long)]
        all_stats: bool,
        /// Skip structural item/weapon/skill/config/tree diffs.
        #[arg(long)]
        no_structural: bool,
    },
    /// Minimal direct scalar calculation without a full build.
    Minimal {
        /// Optional JSON input string, file path, or `-` for stdin.
        #[arg(long, value_name = "JSON_OR_PATH")]
        input: Option<String>,
        #[arg(long, default_value_t = 0.0)]
        base_life: f64,
        #[arg(long, default_value_t = 0.0)]
        base_mana: f64,
        #[arg(long, default_value_t = 0.0)]
        base_fire_resistance: f64,
        #[arg(long, default_value_t = 0.0)]
        base_cold_resistance: f64,
        #[arg(long, default_value_t = 0.0)]
        base_lightning_resistance: f64,
        #[arg(long, default_value_t = 0.0)]
        base_accuracy: f64,
        #[arg(long, default_value_t = 0.0)]
        enemy_evasion: f64,
        #[arg(long, default_value_t = 0.0)]
        base_hit_min: f64,
        #[arg(long, default_value_t = 0.0)]
        base_hit_max: f64,
        #[arg(long, default_value_t = 0.0)]
        base_action_rate: f64,
        #[arg(long = "mod", value_name = "TEXT")]
        mods: Vec<String>,
        #[arg(long, value_name = "PATH")]
        mods_file: Option<String>,
    },
}

// ---------------------------------------------------------------------------
// `pobr tree`
// ---------------------------------------------------------------------------

#[derive(Debug, Args)]
struct TreeArgs {
    #[command(flatten)]
    fmt: SubFormatArgs,
    #[command(subcommand)]
    command: TreeCommand,
}

#[derive(Debug, Subcommand)]
enum TreeCommand {
    /// Show passive tree summary (`--csv` lists allocated nodes `id,name,kind`).
    Show { source: Option<String> },
    /// Search passive tree nodes by name, ID, kind, or stat text (CSV by default).
    Search {
        query: String,
        #[arg(long, default_value_t = 25)]
        limit: usize,
        #[arg(long, value_name = "KIND")]
        kind: Option<String>,
        #[arg(long, value_name = "VERSION")]
        tree_version: Option<String>,
    },
    /// Preview passive allocation/refund connectivity and point deltas.
    Preview {
        #[arg(long, value_delimiter = ',', value_name = "IDS")]
        add: Vec<u32>,
        #[arg(long, value_delimiter = ',', value_name = "IDS")]
        remove: Vec<u32>,
        /// Allocation mode: 0 shared, 1/2/3 weapon-set exclusive.
        #[arg(long, default_value_t = 0)]
        mode: u8,
        #[arg(long, default_value_t = 24)]
        quest_points: u32,
    },
    /// Allocate passive node(s) with connectivity validation (or `--force`).
    Allocate {
        #[arg(required = true)]
        ids: Vec<u32>,
        #[arg(long, default_value_t = 0)]
        mode: u8,
        #[arg(long, default_value_t = 24)]
        quest_points: u32,
        /// Skip connectivity/path validation and allocate IDs directly.
        #[arg(long)]
        force: bool,
        #[arg(short = 'o', long = "out", value_name = "PATH")]
        out: Option<PathBuf>,
        #[arg(long)]
        dry_run: bool,
    },
    /// Deallocate (refund) passive node(s) with connectivity validation (or `--force`).
    Deallocate {
        #[arg(required = true)]
        ids: Vec<u32>,
        #[arg(long, default_value_t = 0)]
        mode: u8,
        #[arg(long, default_value_t = 24)]
        quest_points: u32,
        /// Skip connectivity check and remove IDs directly.
        #[arg(long)]
        force: bool,
        #[arg(short = 'o', long = "out", value_name = "PATH")]
        out: Option<PathBuf>,
        #[arg(long)]
        dry_run: bool,
    },
    /// Set an attribute small-node choice (`str`, `dex`, or `int`).
    SetAttr {
        node_id: u32,
        choice: String,
        #[arg(short = 'o', long = "out", value_name = "PATH")]
        out: Option<PathBuf>,
        #[arg(long)]
        dry_run: bool,
    },
    /// Check whether allocated passive nodes are connected to the class start.
    Connectivity { source: Option<String> },
    /// Manage passive tree socket jewels (`list`, `set`, `remove`, `reconcile`).
    Jewel(TreeJewelArgs),
    /// Rank nearby passive nodes by marginal DPS/Life/EHP impact (CSV by default).
    Power {
        source: Option<String>,
        /// Primary ranking metric: `dps`, `life`, `ehp`, or any display stat ID.
        #[arg(long, default_value = "dps")]
        metric: String,
        /// Max BFS depth from allocated frontier (1..=12).
        #[arg(long, default_value_t = 5)]
        depth: u32,
        /// Explicit node IDs to probe instead of BFS frontier (comma-separated, max 16).
        #[arg(long, value_delimiter = ',')]
        nodes: Option<Vec<u32>>,
        #[arg(long, default_value_t = 20)]
        limit: usize,
    },
    /// Rank lowest-loss refundable passive branches while guarding resist/attribute/Spirit floors.
    Prune {
        source: Option<String>,
        /// Objective metric (`balanced`, `dps`, `ehp`, `life`, `spirit`).
        #[arg(long, default_value = "balanced")]
        metric: String,
        /// Maximum branch cluster size in passive points (default 12).
        #[arg(long, default_value_t = 12)]
        max_cluster: usize,
        /// Node IDs to protect from pruning (comma-separated).
        #[arg(long, value_delimiter = ',')]
        protect: Vec<u32>,
        /// Elemental overcap margin to protect (default 0%).
        #[arg(long, default_value_t = 0.0)]
        overcap: f64,
        #[arg(long, default_value_t = 10)]
        limit: usize,
    },
    /// Compute shortest connected Steiner-tree passive route connecting all target nodes.
    Steiner {
        source: Option<String>,
        /// Target passive node IDs to connect (comma-separated).
        #[arg(long, required = true, value_delimiter = ',')]
        targets: Vec<u32>,
        /// Optional starting seed node IDs (defaults to current build allocation).
        #[arg(long, value_delimiter = ',')]
        from: Option<Vec<u32>>,
    },
    /// Scan all main-tree jewel sockets by planar radius (notable density + travel ROI).
    RadiusJewels {
        source: Option<String>,
        /// Jewel radius tier (`small`, `medium`, `large`, `very-large`).
        #[arg(long, default_value = "large")]
        radius: String,
        /// Optional stat substring filter for notables inside radius (e.g. `life`, `crit`).
        #[arg(long = "stat", value_name = "FILTER")]
        stat_filter: Option<String>,
        #[arg(long, default_value_t = 10)]
        limit: usize,
    },
    /// Composite passive tree plan: safe prunes + near/mid/far upgrade notables + jewel socket ROI.
    Plan {
        source: Option<String>,
        /// Objective metric (`balanced`, `dps`, `ehp`, `life`, `spirit`).
        #[arg(long, default_value = "balanced")]
        metric: String,
        /// Maximum point budget for upgrade routes (1..=10, default 5).
        #[arg(long, default_value_t = 5)]
        points: usize,
        #[arg(long, default_value_t = 8)]
        limit: usize,
    },
}

#[derive(Debug, Args)]
struct TreeJewelArgs {
    #[command(subcommand)]
    command: TreeJewelCommand,
}

#[derive(Debug, Subcommand)]
enum TreeJewelCommand {
    /// List tree-socketed jewels (CSV `socket_id,name,base,rarity` by default).
    List { source: Option<String> },
    /// Socket a jewel at `<SOCKET_NODE>` from file, `-` stdin, or `--inline`.
    Set {
        socket_node: u32,
        file_or_dash: Option<String>,
        #[arg(long, value_name = "RAW")]
        inline: Option<String>,
        #[arg(short = 'o', long = "out", value_name = "PATH")]
        out: Option<PathBuf>,
        #[arg(long)]
        dry_run: bool,
    },
    /// Remove the jewel socketed at `<SOCKET_NODE>`.
    Remove {
        socket_node: u32,
        /// Reconcile passive allocations whose jewel grant disappeared.
        #[arg(long)]
        reconcile: bool,
        #[arg(short = 'o', long = "out", value_name = "PATH")]
        out: Option<PathBuf>,
        #[arg(long)]
        dry_run: bool,
    },
    /// Reconcile passive allocations against current jewel grants.
    Reconcile {
        #[arg(short = 'o', long = "out", value_name = "PATH")]
        out: Option<PathBuf>,
        #[arg(long)]
        dry_run: bool,
    },
}

// ---------------------------------------------------------------------------
// `pobr item`
// ---------------------------------------------------------------------------

#[derive(Debug, Args)]
struct ItemArgs {
    #[command(flatten)]
    fmt: SubFormatArgs,
    #[command(subcommand)]
    command: ItemCommand,
}

#[derive(Debug, Subcommand)]
enum ItemCommand {
    /// List equipped items in a build (CSV `slot,rarity,name,base,ilvl,runes` by default).
    List { source: Option<String> },
    /// Inspect one equipped item slot in detail.
    Get {
        slot: String,
        source: Option<String>,
    },
    /// Equip an item from file, `-` stdin, or `--inline` into `<SLOT>`.
    Equip {
        slot: String,
        file_or_dash: Option<String>,
        #[arg(long, value_name = "RAW")]
        inline: Option<String>,
        /// Weapon set (1, 2, or 3) for weapon slots.
        #[arg(long = "set")]
        weapon_set: Option<u8>,
        /// Skip draft normalization and store text verbatim.
        #[arg(long)]
        raw: bool,
        #[arg(short = 'o', long = "out", value_name = "PATH")]
        out: Option<PathBuf>,
        #[arg(long)]
        dry_run: bool,
    },
    /// Unequip `<SLOT>` from the build.
    Unequip {
        slot: String,
        #[arg(long = "set")]
        weapon_set: Option<u8>,
        #[arg(short = 'o', long = "out", value_name = "PATH")]
        out: Option<PathBuf>,
        #[arg(long)]
        dry_run: bool,
    },
    /// Manage flasks and charms (`list`, `toggle`, `equip`, `unequip`).
    Flask(ItemFlaskArgs),
    /// Parse raw item text and report parsed sections and modifiers.
    Parse {
        file_or_dash: Option<String>,
        #[arg(long, value_name = "RAW")]
        inline: Option<String>,
    },
    /// Classify item lines into name/base/implicit/explicit/rune/affix tiers (CSV by default).
    Classify {
        file_or_dash: Option<String>,
        #[arg(long, value_name = "RAW")]
        inline: Option<String>,
    },
    /// Validate and normalize raw item text into canonical PoBR format.
    Normalize {
        file_or_dash: Option<String>,
        #[arg(long, value_name = "RAW")]
        inline: Option<String>,
    },
    /// Inspect rune/augment socket capacity and applicable options for a slot or item file.
    AugmentInfo {
        slot_or_file: Option<String>,
        #[arg(long, value_name = "RAW")]
        inline: Option<String>,
    },
    /// List runes and soul cores, optionally scoped to an item (CSV by default).
    Runes {
        /// Optional equipped slot name or item file path to compute applicable effect lines.
        #[arg(long, value_name = "SLOT_OR_FILE")]
        item: Option<String>,
        #[arg(long, value_name = "QUERY")]
        search: Option<String>,
        #[arg(long, default_value_t = 30)]
        limit: usize,
    },
    /// Re-socket runes on an equipped item slot and save atomically.
    ReforgeRunes {
        slot: String,
        runes: Vec<String>,
        #[arg(long)]
        sockets: Option<u32>,
        #[arg(short = 'o', long = "out", value_name = "PATH")]
        out: Option<PathBuf>,
        #[arg(long)]
        dry_run: bool,
    },
    /// Browse unique items and generate frozen unique item drafts (`list`, `draft`).
    Unique(ItemUniqueArgs),
    /// Offline: convert pasted/piped trade JSON items into canonical PoBR item texts.
    ImportTrade {
        file_or_dash: Option<String>,
        #[arg(long, value_name = "JSON")]
        inline: Option<String>,
    },
    /// Check valid slots, augment/weapon-pair limits, and DPS/EHP deltas for a candidate item (CSV).
    Fit {
        /// Candidate item file path or `-` for stdin.
        file_or_dash: Option<String>,
        /// Inline raw item text.
        #[arg(long, value_name = "RAW")]
        inline: Option<String>,
        /// Restrict candidate slots (comma-separated; defaults to all build slots).
        #[arg(long, value_delimiter = ',', value_name = "SLOTS")]
        slots: Vec<String>,
        #[command(flatten)]
        overrides: CalcOverrideArgs,
    },
    /// Generate canonical seed PoB item text for a base item type.
    CraftBase {
        /// Base item name (e.g. `"Iron Ring"`, `"Gemini Bow"`).
        base_type: String,
        /// Rarity: `NORMAL`, `MAGIC`, or `RARE`.
        #[arg(long, default_value = "RARE")]
        rarity: String,
        /// Item level (1..=100).
        #[arg(long, default_value_t = 82)]
        ilvl: i32,
        /// Item quality (0..=20).
        #[arg(long, default_value_t = 0)]
        quality: i32,
    },
    /// Inspect or losslessly edit item lines while preserving `{tags}` and EOLs (saves atomically for build slots).
    EditLines {
        /// Equipped slot name (with `-b <BUILD>`), item file path, or `-` for stdin.
        slot_or_file: Option<String>,
        /// Inline item text instead of slot/file.
        #[arg(long, value_name = "RAW")]
        inline: Option<String>,
        /// Replace row at 0-based `<INDEX>` with `<TEXT>` (`INDEX=TEXT`). Repeatable.
        #[arg(long = "set", value_name = "INDEX=TEXT")]
        sets: Vec<String>,
        /// Delete row at 0-based `<INDEX>`. Repeatable.
        #[arg(long = "delete", value_name = "INDEX")]
        deletes: Vec<usize>,
        /// Append a modifier line at the end of the item. Repeatable.
        #[arg(long = "add", value_name = "LINE")]
        adds: Vec<String>,
        /// JSON object `{"edits":{"5":"+70 to maximum Life","6":null},"added":[...]}`.
        #[arg(long, value_name = "JSON")]
        edits_json: Option<String>,
        /// Write updated `.pobr.json` or item text atomically to this path.
        #[arg(short = 'o', long = "out", value_name = "PATH")]
        out: Option<PathBuf>,
        /// Preview edits without writing to disk.
        #[arg(long)]
        dry_run: bool,
    },
}

#[derive(Debug, Args)]
struct ItemFlaskArgs {
    #[command(subcommand)]
    command: ItemFlaskCommand,
}

#[derive(Debug, Subcommand)]
enum ItemFlaskCommand {
    /// List equipped flasks and charms (CSV `index,active,name,base` by default).
    List { source: Option<String> },
    /// Toggle or set active state on a flask/charm by 1-based index or slot name.
    Toggle {
        target: String,
        #[arg(long)]
        active: Option<bool>,
        #[arg(short = 'o', long = "out", value_name = "PATH")]
        out: Option<PathBuf>,
        #[arg(long)]
        dry_run: bool,
    },
    /// Equip a flask or charm (`Flask 1..2`, `Charm 1..6`).
    Equip {
        slot: String,
        file_or_dash: Option<String>,
        #[arg(long, value_name = "RAW")]
        inline: Option<String>,
        #[arg(long)]
        inactive: bool,
        #[arg(short = 'o', long = "out", value_name = "PATH")]
        out: Option<PathBuf>,
        #[arg(long)]
        dry_run: bool,
    },
    /// Unequip a flask or charm by 1-based index or slot name.
    Unequip {
        target: String,
        #[arg(short = 'o', long = "out", value_name = "PATH")]
        out: Option<PathBuf>,
        #[arg(long)]
        dry_run: bool,
    },
}

#[derive(Debug, Args)]
struct ItemUniqueArgs {
    #[command(subcommand)]
    command: ItemUniqueCommand,
}

#[derive(Debug, Subcommand)]
enum ItemUniqueCommand {
    /// List unique items (CSV `name,base,category` by default).
    List {
        #[arg(long, value_name = "QUERY")]
        search: Option<String>,
        #[arg(long, default_value_t = 30)]
        limit: usize,
    },
    /// Generate a canonical PoB item draft for a unique item by name or catalog ID.
    Draft {
        name: String,
        #[arg(long)]
        variant: Option<u32>,
        #[arg(long)]
        version: Option<u32>,
        #[arg(long = "alt")]
        alts: Vec<u32>,
        #[arg(long = "roll", value_name = "LINE=0..1")]
        rolls: Vec<String>,
    },
}

// ---------------------------------------------------------------------------
// `pobr skill`
// ---------------------------------------------------------------------------

#[derive(Debug, Args)]
struct SkillArgs {
    #[command(flatten)]
    fmt: SubFormatArgs,
    #[command(subcommand)]
    command: SkillCommand,
}

#[derive(Debug, Subcommand)]
enum SkillCommand {
    /// List skill socket groups (CSV `group,slot,enabled,main,gems` by default).
    List { source: Option<String> },
    /// Append a new skill socket group.
    AddGroup {
        #[arg(long)]
        slot: Option<String>,
        #[arg(long)]
        weapon_set: Option<u8>,
        #[arg(long)]
        disabled: bool,
        #[arg(long)]
        full_dps: bool,
        /// Initial gem name(s) or `skill_id`(s). Repeatable.
        #[arg(long = "gem", value_name = "NAME_OR_ID")]
        gems: Vec<String>,
        #[arg(long, default_value_t = 20)]
        level: u32,
        #[arg(long, default_value_t = 0)]
        quality: u32,
        #[arg(short = 'o', long = "out", value_name = "PATH")]
        out: Option<PathBuf>,
        #[arg(long)]
        dry_run: bool,
    },
    /// Remove socket group at 0-based `<GROUP>`.
    RemoveGroup {
        group: usize,
        #[arg(short = 'o', long = "out", value_name = "PATH")]
        out: Option<PathBuf>,
        #[arg(long)]
        dry_run: bool,
    },
    /// Toggle or set enabled / Full DPS flags on socket group `<GROUP>`.
    ToggleGroup {
        group: usize,
        #[arg(long)]
        enabled: Option<bool>,
        #[arg(long)]
        full_dps: Option<bool>,
        #[arg(short = 'o', long = "out", value_name = "PATH")]
        out: Option<PathBuf>,
        #[arg(long)]
        dry_run: bool,
    },
    /// Set the main socket group (0-based) and optional active skill part (1-based).
    SetMain {
        group: usize,
        #[arg(long)]
        part: Option<usize>,
        #[arg(short = 'o', long = "out", value_name = "PATH")]
        out: Option<PathBuf>,
        #[arg(long)]
        dry_run: bool,
    },
    /// Add, edit, or remove individual gems inside a socket group.
    Gem(SkillGemArgs),
    /// Check support gem compatibility for build groups or an explicit `--gems` list (CSV by default).
    Compatible {
        source: Option<String>,
        #[arg(long)]
        group: Option<usize>,
        /// Comma-separated gem names or `skill_id`s to test without a build.
        #[arg(long, value_delimiter = ',')]
        gems: Vec<String>,
    },
}

#[derive(Debug, Args)]
struct SkillGemArgs {
    #[command(subcommand)]
    command: SkillGemCommand,
}

#[derive(Debug, Subcommand)]
enum SkillGemCommand {
    /// Add a gem to socket group `--group`.
    Add {
        #[arg(long)]
        group: usize,
        #[arg(long)]
        name: String,
        #[arg(long, default_value_t = 20)]
        level: u32,
        #[arg(long, default_value_t = 0)]
        quality: u32,
        #[arg(long, default_value_t = true, action = clap::ArgAction::Set)]
        enabled: bool,
        #[arg(long)]
        corrupted: bool,
        #[arg(short = 'o', long = "out", value_name = "PATH")]
        out: Option<PathBuf>,
        #[arg(long)]
        dry_run: bool,
    },
    /// Edit a gem at `--group` and `--index`.
    Edit {
        #[arg(long)]
        group: usize,
        #[arg(long)]
        index: usize,
        #[arg(long)]
        name: Option<String>,
        #[arg(long)]
        level: Option<u32>,
        #[arg(long)]
        quality: Option<u32>,
        #[arg(long)]
        enabled: Option<bool>,
        #[arg(long)]
        corrupted: Option<bool>,
        #[arg(long)]
        count: Option<f64>,
        #[arg(short = 'o', long = "out", value_name = "PATH")]
        out: Option<PathBuf>,
        #[arg(long)]
        dry_run: bool,
    },
    /// Remove a gem at `--group` and `--index`.
    Remove {
        #[arg(long)]
        group: usize,
        #[arg(long)]
        index: usize,
        #[arg(short = 'o', long = "out", value_name = "PATH")]
        out: Option<PathBuf>,
        #[arg(long)]
        dry_run: bool,
    },
}

// ---------------------------------------------------------------------------
// `pobr config`
// ---------------------------------------------------------------------------

#[derive(Debug, Args)]
struct ConfigArgs {
    #[command(flatten)]
    fmt: SubFormatArgs,
    #[command(subcommand)]
    command: ConfigCommand,
}

#[derive(Debug, Subcommand)]
enum ConfigCommand {
    /// List configuration options and current build values (CSV `key,value,default,label,section,applicable`).
    List {
        source: Option<String>,
        #[arg(long, value_name = "QUERY")]
        search: Option<String>,
        /// Max rows (0 = unlimited).
        #[arg(long, default_value_t = 0)]
        limit: usize,
        /// Show only keys explicitly set on the build.
        #[arg(long)]
        only_set: bool,
        /// Show only options applicable/visible for the target build (uses `resolve_config`).
        #[arg(long)]
        relevant: bool,
    },
    /// Get one config key's value and metadata.
    Get { key: String, source: Option<String> },
    /// Set a config input `<KEY> <VALUE>` and save atomically.
    Set {
        key: String,
        value: String,
        /// Force value type (`bool`, `number`, or `string`).
        #[arg(long = "type", value_name = "TYPE")]
        value_type: Option<String>,
        #[arg(short = 'o', long = "out", value_name = "PATH")]
        out: Option<PathBuf>,
        #[arg(long)]
        dry_run: bool,
    },
    /// Unset (remove) a config input `<KEY>` and save atomically.
    Unset {
        key: String,
        #[arg(short = 'o', long = "out", value_name = "PATH")]
        out: Option<PathBuf>,
        #[arg(long)]
        dry_run: bool,
    },
    /// Manage custom modifier blocks (`list`, `add`, `remove`, `clear`).
    CustomMod(CustomModArgs),
    /// Manage party aura/buff members (`list`, `import`, `remove`).
    Party(PartyArgs),
}

#[derive(Debug, Args)]
struct CustomModArgs {
    #[command(subcommand)]
    command: CustomModCommand,
}

#[derive(Debug, Subcommand)]
enum CustomModCommand {
    /// List custom modifier blocks (CSV by default).
    List { source: Option<String> },
    /// Add custom modifier text (or append to a block with `--title`).
    Add {
        text: String,
        #[arg(long)]
        title: Option<String>,
        #[arg(long)]
        disabled: bool,
        #[arg(short = 'o', long = "out", value_name = "PATH")]
        out: Option<PathBuf>,
        #[arg(long)]
        dry_run: bool,
    },
    /// Remove custom modifier block at `<INDEX>`.
    Remove {
        index: usize,
        #[arg(short = 'o', long = "out", value_name = "PATH")]
        out: Option<PathBuf>,
        #[arg(long)]
        dry_run: bool,
    },
    /// Clear all custom modifier blocks.
    Clear {
        #[arg(short = 'o', long = "out", value_name = "PATH")]
        out: Option<PathBuf>,
        #[arg(long)]
        dry_run: bool,
    },
}

#[derive(Debug, Args)]
struct PartyArgs {
    #[command(subcommand)]
    command: PartyCommand,
}

#[derive(Debug, Subcommand)]
enum PartyCommand {
    /// List party members on the build (CSV by default).
    List { source: Option<String> },
    /// Import a party member's outgoing buffs from a PoB2 share code or file.
    Import {
        code_or_file: String,
        #[arg(long)]
        name: Option<String>,
        #[arg(short = 'o', long = "out", value_name = "PATH")]
        out: Option<PathBuf>,
        #[arg(long)]
        dry_run: bool,
    },
    /// Remove a party member by ID, name, or 0-based index.
    Remove {
        target: String,
        #[arg(short = 'o', long = "out", value_name = "PATH")]
        out: Option<PathBuf>,
        #[arg(long)]
        dry_run: bool,
    },
}

// ---------------------------------------------------------------------------
// `pobr optimize`
// ---------------------------------------------------------------------------

#[derive(Debug, Args)]
struct OptimizeArgs {
    #[command(flatten)]
    fmt: SubFormatArgs,
    #[command(subcommand)]
    command: OptimizeCommand,
}

#[derive(Debug, Subcommand)]
enum OptimizeCommand {
    /// Evaluate and rank candidate build variants (CSV `rank,label,dps,dps_pct,ehp,ehp_pct,life,es`).
    Variants {
        source: Option<String>,
        /// Variant specification JSON file (or `-` for stdin).
        #[arg(long, value_name = "PATH")]
        file: Option<String>,
        /// Inline variant specification JSON.
        #[arg(long, value_name = "JSON")]
        spec: Option<String>,
        /// Quick candidate extra modifier line. Repeatable.
        #[arg(long = "mod", value_name = "TEXT")]
        mods: Vec<String>,
        /// Quick candidate passive node ID to trial-allocate. Repeatable.
        #[arg(long = "node", value_name = "NODE_ID")]
        nodes: Vec<u32>,
        /// Sort key: `dps`, `ehp`, `life`, or `es`.
        #[arg(long, default_value = "dps")]
        sort: String,
        /// Max ranked rows (0 = unlimited).
        #[arg(long, default_value_t = 0)]
        limit: usize,
        #[command(flatten)]
        overrides: CalcOverrideArgs,
    },
    /// Optimize support gem combinations (or `--compare` specific supports) for a skill group (CSV).
    Supports {
        source: Option<String>,
        /// Target socket group (0-based index or skill name/id; defaults to main group).
        #[arg(long, value_name = "GROUP")]
        group: Option<String>,
        /// Maximum support gems in group (default 5).
        #[arg(long)]
        capacity: Option<usize>,
        /// Objective preset (`dps`, `balanced`, `dpsPerMana`, `life`, `ehp`), stat ID, or JSON.
        #[arg(long, value_name = "OBJ")]
        objective: Option<String>,
        /// Max ranked rows (default 15; `0` = unlimited).
        #[arg(long, default_value_t = 15)]
        limit: usize,
        /// Exclude support gem names or `skill_id`s (comma-separated or repeatable).
        #[arg(long, value_delimiter = ',', value_name = "GEMS")]
        exclude: Vec<String>,
        /// Exclude lineage support gems from beam search.
        #[arg(long)]
        no_lineage: bool,
        /// Compare specific candidate support gems instead of full beam search (comma-separated).
        #[arg(long, value_delimiter = ',', value_name = "GEMS")]
        compare: Vec<String>,
        /// Damage stat ID for `--compare` (defaults to `TotalDPS`).
        #[arg(long, value_name = "STAT_ID")]
        damage_stat: Option<String>,
        #[command(flatten)]
        overrides: CalcOverrideArgs,
    },
    /// Plan connected passive tree allocations or reallocations within a point budget (CSV).
    Passives {
        source: Option<String>,
        /// Point budget (1..=8, default 3).
        #[arg(long, default_value_t = 3)]
        points: usize,
        /// Refund and reallocate existing branches instead of spending fresh points.
        #[arg(long)]
        refund: bool,
        /// Objective preset (`dps`, `balanced`, `dpsPerMana`, `life`, `ehp`), stat ID, or JSON.
        #[arg(long, value_name = "OBJ")]
        objective: Option<String>,
        /// Max ranked rows (default 15; `0` = unlimited).
        #[arg(long, default_value_t = 15)]
        limit: usize,
        #[command(flatten)]
        overrides: CalcOverrideArgs,
    },
    /// Plan joint jewel socket + passive tree upgrades from candidate jewels (CSV).
    JewelPassives {
        source: Option<String>,
        /// Candidate jewels file (JSON or raw text) or `-` for stdin.
        #[arg(long, value_name = "PATH")]
        file: Option<String>,
        /// Inline candidate jewel text or JSON. Repeatable.
        #[arg(long = "inline", value_name = "TEXT")]
        inline: Vec<String>,
        /// Default jewel socket passive node ID when raw jewel text is provided.
        #[arg(long, value_name = "NODE_ID")]
        socket: Option<u32>,
        /// Passive point budget (1..=8, default 3).
        #[arg(long, default_value_t = 3)]
        points: usize,
        /// Refund and reallocate existing branches instead of spending fresh points.
        #[arg(long)]
        refund: bool,
        /// Objective preset (`dps`, `balanced`, `dpsPerMana`, `life`, `ehp`), stat ID, or JSON.
        #[arg(long, value_name = "OBJ")]
        objective: Option<String>,
        /// Max ranked rows (default 15; `0` = unlimited).
        #[arg(long, default_value_t = 15)]
        limit: usize,
        #[command(flatten)]
        overrides: CalcOverrideArgs,
    },
    /// Plan optimal multi-slot equipment upgrades from candidate items (CSV).
    Equipment {
        source: Option<String>,
        /// Candidate items file (JSON or raw text) or `-` for stdin.
        #[arg(long, value_name = "PATH")]
        file: Option<String>,
        /// Inline candidate item text or JSON. Repeatable.
        #[arg(long = "inline", value_name = "TEXT")]
        inline: Vec<String>,
        /// Default target slot when passing raw item text candidates.
        #[arg(long, value_name = "SLOT")]
        slot: Option<String>,
        /// Maximum simultaneous slot replacements.
        #[arg(long)]
        max_replacements: Option<usize>,
        /// Objective preset (`dps`, `balanced`, `dpsPerMana`, `life`, `ehp`), stat ID, or JSON.
        #[arg(long, value_name = "OBJ")]
        objective: Option<String>,
        /// Max ranked rows (default 15; `0` = unlimited).
        #[arg(long, default_value_t = 15)]
        limit: usize,
        #[command(flatten)]
        overrides: CalcOverrideArgs,
    },
    /// Plan gem level, quality, and support replacement upgrades for a skill group (CSV).
    Gems {
        source: Option<String>,
        /// Target socket group (0-based index or skill name/id; defaults to main group).
        #[arg(long, value_name = "GROUP")]
        group: Option<String>,
        /// Objective preset (`dps`, `balanced`, `dpsPerMana`, `life`, `ehp`), stat ID, or JSON.
        #[arg(long, value_name = "OBJ")]
        objective: Option<String>,
        /// Max ranked rows (default 15; `0` = unlimited).
        #[arg(long, default_value_t = 15)]
        limit: usize,
        #[command(flatten)]
        overrides: CalcOverrideArgs,
    },
    /// Search optimal multi-affix combinations for one equipment slot (CSV).
    Affixes {
        source: Option<String>,
        /// Equipment/jewel/utility slot (e.g. `ring1`, `weapon1`, `Jewel@12345`).
        #[arg(long, value_name = "SLOT")]
        slot: String,
        /// Optional trade item category override.
        #[arg(long, value_name = "CATEGORY")]
        category: Option<String>,
        /// Optional item level override.
        #[arg(long, value_name = "ILVL")]
        item_level: Option<u32>,
        /// Objective preset (`dps`, `balanced`, `dpsPerMana`, `life`, `ehp`), stat ID, or JSON.
        #[arg(long, value_name = "OBJ")]
        objective: Option<String>,
        /// Max variant evaluations.
        #[arg(long)]
        max_evaluations: Option<usize>,
        /// Beam width for affix combinations.
        #[arg(long)]
        beam_width: Option<usize>,
        /// Skip beam combination search (evaluate single affixes only).
        #[arg(long)]
        no_combinations: bool,
        /// Max ranked rows (default 15; `0` = unlimited).
        #[arg(long, default_value_t = 15)]
        limit: usize,
        #[command(flatten)]
        overrides: CalcOverrideArgs,
    },
    /// Rank equipment slots and gems by marginal upgrade priority (CSV).
    Priority {
        source: Option<String>,
        /// Comma-separated slots to evaluate (defaults to equipped doll slots + `gems`).
        #[arg(long, value_delimiter = ',', value_name = "SLOTS")]
        slots: Vec<String>,
        /// Objective preset (`dps`, `balanced`, `dpsPerMana`, `life`, `ehp`), stat ID, or JSON.
        #[arg(long, value_name = "OBJ")]
        objective: Option<String>,
        /// Max variant evaluations per slot (default 256).
        #[arg(long)]
        max_evaluations_per_slot: Option<usize>,
        /// Max ranked rows (default 15; `0` = unlimited).
        #[arg(long, default_value_t = 15)]
        limit: usize,
        #[command(flatten)]
        overrides: CalcOverrideArgs,
    },
}

// ---------------------------------------------------------------------------
// `pobr trade` (100% pure offline)
// ---------------------------------------------------------------------------

#[derive(Debug, Args)]
struct TradeArgs {
    #[command(flatten)]
    fmt: SubFormatArgs,
    #[command(subcommand)]
    command: TradeCommand,
}

#[derive(Debug, Subcommand)]
enum TradeCommand {
    /// Offline: compute marginal affix trade weights for one equipment slot (CSV).
    Weights {
        source: Option<String>,
        /// Target equipment/jewel/utility slot (e.g. `ring1`, `weapon1`, `helmet`).
        #[arg(long, value_name = "SLOT")]
        slot: String,
        /// Optional trade item category override.
        #[arg(long, value_name = "CATEGORY")]
        category: Option<String>,
        /// Optional item level override.
        #[arg(long, value_name = "ILVL")]
        item_level: Option<u32>,
        /// Objective preset (`dps`, `balanced`, `dpsPerMana`, `life`, `ehp`), stat ID, or JSON.
        #[arg(long, value_name = "OBJ")]
        objective: Option<String>,
        /// Max variant evaluations.
        #[arg(long)]
        max_evaluations: Option<usize>,
        /// Max ranked rows (default 25; `0` = unlimited).
        #[arg(long, default_value_t = 25)]
        limit: usize,
        #[command(flatten)]
        overrides: CalcOverrideArgs,
    },
    /// Offline: score pasted/piped candidate items against slot trade weights (CSV).
    Score {
        /// File path or `-` for stdin holding raw item text(s) or JSON item texts.
        items_file_or_dash: String,
        /// Target slot (required when computing weights from `-b <BUILD>`).
        #[arg(long, value_name = "SLOT")]
        slot: Option<String>,
        /// Optional precomputed weights JSON file (from `pobr trade weights --json`).
        #[arg(long, value_name = "PATH")]
        weights: Option<String>,
        /// Optional trade item category override.
        #[arg(long, value_name = "CATEGORY")]
        category: Option<String>,
        /// Optional item level override.
        #[arg(long, value_name = "ILVL")]
        item_level: Option<u32>,
        /// Objective preset (`dps`, `balanced`, `dpsPerMana`, `life`, `ehp`), stat ID, or JSON.
        #[arg(long, value_name = "OBJ")]
        objective: Option<String>,
        /// Max ranked rows (default 25; `0` = unlimited).
        #[arg(long, default_value_t = 25)]
        limit: usize,
        #[command(flatten)]
        overrides: CalcOverrideArgs,
    },
    /// Offline: generate a PoE2 trade search URL (and query JSON with `--json`) for a slot or gem.
    Url {
        /// Target equipment/jewel/utility slot (conflicts with `--gem`).
        #[arg(long, value_name = "SLOT", conflicts_with = "gem")]
        slot: Option<String>,
        /// Generate a gem trade search URL for `<NAME>` (conflicts with `--slot`).
        #[arg(long, value_name = "NAME", conflicts_with = "slot")]
        gem: Option<String>,
        /// Minimum gem level for `--gem` (default 20).
        #[arg(long, default_value_t = 20)]
        level: u32,
        /// Minimum gem quality for `--gem` (default 20).
        #[arg(long, default_value_t = 20)]
        quality: u32,
        /// Trade site realm: `intl` (pathofexile.com), `tw` (pathofexile.tw), or `cn` (poe.game.qq.com).
        #[arg(long, default_value = "intl", value_name = "REALM")]
        realm: String,
        /// Listing availability status: `securable` (instant buyout, default), `online`, or `any`.
        #[arg(long, value_name = "STATUS")]
        status: Option<String>,
        /// League name override (defaults to active league for `--realm`).
        #[arg(long, value_name = "LEAGUE")]
        league: Option<String>,
        /// Optional precomputed weights JSON file (from `pobr trade weights --json`).
        #[arg(long, value_name = "PATH")]
        weights: Option<String>,
        /// Optional trade item category override.
        #[arg(long, value_name = "CATEGORY")]
        category: Option<String>,
        /// Optional item level override.
        #[arg(long, value_name = "ILVL")]
        item_level: Option<u32>,
        /// Minimum weighted sum threshold.
        #[arg(long)]
        min_weight: Option<f64>,
        /// Maximum required character level filter.
        #[arg(long)]
        max_level: Option<u32>,
        /// Maximum buyout price filter.
        #[arg(long)]
        max_price: Option<f64>,
        /// Buyout currency (e.g. `exalted`, `divine`).
        #[arg(long)]
        currency: Option<String>,
        /// Include unique items in equipment search results.
        #[arg(long)]
        include_unique: bool,
        /// Objective preset (`dps`, `balanced`, `dpsPerMana`, `life`, `ehp`), stat ID, or JSON.
        #[arg(long, value_name = "OBJ")]
        objective: Option<String>,
        #[command(flatten)]
        overrides: CalcOverrideArgs,
    },
    /// Live (zero-cookie): run a PoE2 Trade2 search JSON (`securable` instant buyout only).
    LiveSearch {
        /// Trade2 query JSON file path or `-` for stdin.
        query_file_or_dash: String,
        #[arg(long, default_value = "Standard")]
        league: String,
        /// Listing status (locked to `securable` instant buyout).
        #[arg(long, default_value = "securable")]
        status: String,
        /// Max listings to fetch (1..=10).
        #[arg(long, default_value_t = 10)]
        top: usize,
        #[arg(long)]
        no_cache: bool,
    },
    /// Live (zero-cookie): search `securable` listings for a slot and rank them inside PoBR's Rust engine.
    LiveUpgrades {
        source: Option<String>,
        /// Target equipment slot (e.g. `ring1`, `weapon1`, `boots`, `bodyarmour`).
        #[arg(long, value_name = "SLOT")]
        slot: String,
        #[arg(long, default_value = "Standard")]
        league: String,
        /// Listing status (locked to `securable` instant buyout).
        #[arg(long, default_value = "securable")]
        status: String,
        #[arg(long)]
        max_price: Option<f64>,
        #[arg(long, default_value = "exalted")]
        currency: String,
        #[arg(long, value_name = "OBJ")]
        objective: Option<String>,
        /// Max listings to fetch and evaluate in-engine (1..=10).
        #[arg(long, default_value_t = 5)]
        top: usize,
        #[arg(long)]
        no_cache: bool,
        #[command(flatten)]
        overrides: CalcOverrideArgs,
    },
    /// Live (zero-cookie): price-check a pasted item against comparable `securable` Trade2 listings.
    PriceCheck {
        file_or_dash: Option<String>,
        #[arg(long, value_name = "RAW")]
        inline: Option<String>,
        #[arg(long, default_value = "Standard")]
        league: String,
        /// Listing status (locked to `securable` instant buyout).
        #[arg(long, default_value = "securable")]
        status: String,
        #[arg(long, default_value_t = 10)]
        top: usize,
        #[arg(long)]
        no_cache: bool,
    },
}

#[derive(Debug, Args)]
struct EconArgs {
    #[command(flatten)]
    fmt: SubFormatArgs,
    #[command(subcommand)]
    command: EconCommand,
}

#[derive(Debug, Subcommand)]
enum EconCommand {
    /// Live (zero-cookie): fetch PoE2 currency exchange rates normalized to Exalted Orb.
    Rates {
        #[arg(long, default_value = "Standard")]
        league: String,
        #[arg(long, default_value_t = 30)]
        limit: usize,
        #[arg(long)]
        no_cache: bool,
    },
    /// Live (zero-cookie): look up market price of a currency, rune, soul core, or unique.
    Price {
        query: String,
        #[arg(long, default_value = "Standard")]
        league: String,
        /// Market category (`all`, `currency`, `rune`, `soulcore`, `unique`).
        #[arg(long, default_value = "all")]
        category: String,
        #[arg(long, default_value_t = 20)]
        limit: usize,
        #[arg(long)]
        no_cache: bool,
    },
    /// Live (zero-cookie): scan items within an Exalted Orb price band.
    Scan {
        #[arg(long, default_value = "Standard")]
        league: String,
        #[arg(long, default_value = "currency")]
        category: String,
        #[arg(long)]
        min_ex: Option<f64>,
        #[arg(long)]
        max_ex: Option<f64>,
        #[arg(long, default_value_t = 25)]
        limit: usize,
        #[arg(long)]
        no_cache: bool,
    },
}

#[derive(Debug, Args)]
struct NinjaArgs {
    #[command(flatten)]
    fmt: SubFormatArgs,
    #[command(subcommand)]
    command: NinjaCommand,
}

#[derive(Debug, Subcommand)]
enum NinjaCommand {
    /// Live (zero-cookie): list active `poe.ninja` PoE2 ladder build snapshots.
    Snapshots {
        #[arg(long)]
        no_cache: bool,
    },
    /// Live (zero-cookie): search public `poe.ninja` PoE2 ladder builds by class/skill/item.
    Search {
        #[arg(long, default_value = "Standard")]
        league: String,
        #[arg(long = "class")]
        class_filter: Option<String>,
        #[arg(long = "skill")]
        skill_filter: Option<String>,
        #[arg(long = "item")]
        item_filter: Option<String>,
        #[arg(long, default_value_t = 20)]
        limit: usize,
        #[arg(long)]
        no_cache: bool,
    },
    /// Live (zero-cookie): fetch one public `poe.ninja` PoE2 character summary.
    Character {
        account: String,
        character: String,
        #[arg(long, default_value = "Standard")]
        league: String,
        #[arg(long)]
        no_cache: bool,
    },
}

// ---------------------------------------------------------------------------
// `pobr catalog`
// ---------------------------------------------------------------------------

#[derive(Debug, Args)]
struct CatalogArgs {
    #[command(flatten)]
    fmt: SubFormatArgs,
    #[command(subcommand)]
    command: CatalogCommand,
}

#[derive(Debug, Clone, Args)]
struct CatalogFilterArgs {
    /// Case-insensitive substring filter.
    #[arg(long, value_name = "QUERY")]
    search: Option<String>,
    /// Max rows (default 50; `0` = all).
    #[arg(long, default_value_t = 50)]
    limit: usize,
}

#[derive(Debug, Subcommand)]
enum CatalogCommand {
    /// List active and support skill gems (CSV by default).
    Gems {
        #[command(flatten)]
        filter: CatalogFilterArgs,
        #[arg(long)]
        support: bool,
        #[arg(long)]
        active: bool,
    },
    /// List unique items (CSV by default).
    Uniques {
        #[command(flatten)]
        filter: CatalogFilterArgs,
    },
    /// List runes, soul cores, and idols (CSV by default).
    Runes {
        #[command(flatten)]
        filter: CatalogFilterArgs,
    },
    /// List equipment/jewel base items (CSV by default).
    Bases {
        #[command(flatten)]
        filter: CatalogFilterArgs,
        /// List only Jewel base items (`jewelBasesJson`).
        #[arg(long)]
        jewels: bool,
        #[arg(long = "class", value_name = "ITEM_CLASS")]
        item_class: Option<String>,
    },
    /// List item crafting mods or bases (CSV by default).
    Crafting {
        #[command(flatten)]
        filter: CatalogFilterArgs,
        /// Table to emit: `mods` or `bases`.
        #[arg(long, default_value = "mods")]
        kind: String,
    },
    /// List minion monsters and summoner skills (CSV by default).
    Minions {
        #[command(flatten)]
        filter: CatalogFilterArgs,
    },
    /// List static display stat definitions (CSV by default; needs no game data).
    DisplayStats {
        #[command(flatten)]
        filter: CatalogFilterArgs,
    },
    /// List classes and ascendancies with localized names (CSV by default).
    Classes {
        #[command(flatten)]
        filter: CatalogFilterArgs,
    },
    /// List enemy tier presets (CSV by default).
    Enemies {
        #[command(flatten)]
        filter: CatalogFilterArgs,
    },
    /// List gem descriptions index (CSV by default).
    GemDescriptions {
        #[command(flatten)]
        filter: CatalogFilterArgs,
    },
    /// List staged trade catalog mods/bases/gems/search-mods (CSV by default).
    Trade {
        #[command(flatten)]
        filter: CatalogFilterArgs,
        /// Section: `mods`, `bases`, `gems`, or `search-mods`.
        #[arg(long, default_value = "mods")]
        section: String,
    },
}

// ---------------------------------------------------------------------------
// `pobr mod` & `pobr i18n`
// ---------------------------------------------------------------------------

#[derive(Debug, Args)]
struct ModArgs {
    #[command(flatten)]
    fmt: SubFormatArgs,
    #[command(subcommand)]
    command: ModCommand,
}

#[derive(Debug, Subcommand)]
enum ModCommand {
    /// Parse one or more modifier lines (CSV by default).
    Parse {
        text: Option<String>,
        #[arg(long, value_name = "PATH")]
        file: Option<String>,
    },
    /// Explain modifier anatomy (flags, tags, plain summary) and optional marginal build impact.
    Explain {
        text: String,
        #[arg(long, value_name = "PATH")]
        build_file: Option<String>,
        #[arg(long, default_value_t = 0)]
        enemy_level: u32,
        #[arg(long, default_value = "pinnacle")]
        enemy_tier: String,
        #[arg(long)]
        panel: bool,
    },
}

#[derive(Debug, Args)]
struct I18nArgs {
    #[command(flatten)]
    fmt: SubFormatArgs,
    #[command(subcommand)]
    command: I18nCommand,
}

#[derive(Debug, Subcommand)]
enum I18nCommand {
    /// Translate canonical English mod lines into a target locale (default `zh-CN` or `--lang`).
    Translate {
        lines: Vec<String>,
        #[arg(long, value_name = "PATH")]
        file: Option<String>,
        #[arg(long, value_name = "LOCALE")]
        to: Option<String>,
        /// Use full Web display localizer with native display texts and mention origins.
        #[arg(long)]
        detailed: bool,
    },
    /// Parse localized mod lines back into canonical English lines.
    Parse {
        lines: Vec<String>,
        #[arg(long, value_name = "PATH")]
        file: Option<String>,
        #[arg(long, value_name = "LOCALE")]
        from: Option<String>,
    },
    /// Look up one localized game name (`base_item`, `passive_node`, `word`, `affix`, `passive`, `base`, `itemClass`, `monster`).
    Name {
        kind: String,
        id: String,
        /// Optional English fallback name for detailed lookup.
        #[arg(long)]
        name: Option<String>,
        #[arg(long)]
        detailed: bool,
    },
}

// ---------------------------------------------------------------------------
// `pobr debug`
// ---------------------------------------------------------------------------

#[derive(Debug, Args)]
struct DebugArgs {
    #[command(flatten)]
    fmt: SubFormatArgs,
    #[command(subcommand)]
    command: DebugCommand,
}

#[derive(Debug, Subcommand)]
enum DebugCommand {
    /// Debug WeGame PoE2 leagues, ladder builds, and share import/calculation.
    Wegame(DebugWegameArgs),
}

#[derive(Debug, Args)]
struct DebugWegameArgs {
    #[command(subcommand)]
    command: DebugWegameCommand,
}

#[derive(Debug, Subcommand)]
enum DebugWegameCommand {
    /// List WeGame PoE2 leagues (CSV `league_id,name_zh,name_en,server,mode` by default).
    Leagues {
        #[arg(long, value_enum)]
        server: Option<WeGameServer>,
        #[arg(long, value_enum)]
        mode: Option<WeGameMode>,
    },
    /// Inspect and fetch public WeGame PoE2 builds (`list`, `fetch`).
    Build(DebugWegameBuildArgs),
}

#[derive(Debug, Args)]
struct DebugWegameBuildArgs {
    #[command(subcommand)]
    command: DebugWegameBuildCommand,
}

#[derive(Debug, Subcommand)]
enum DebugWegameBuildCommand {
    /// List top ladder builds from WeGame (strictly stripped of PII; CSV by default).
    List {
        /// League ID or `auto` (resolves first matching `--server` + `--mode`).
        #[arg(long, default_value = "auto")]
        league: String,
        #[arg(long, value_enum)]
        server: Option<WeGameServer>,
        #[arg(long, value_enum)]
        mode: Option<WeGameMode>,
        #[arg(long = "class", value_name = "BASE_CLASS")]
        base_class: Option<String>,
        #[arg(long, value_name = "ASCENDANCY")]
        ascendancy: Option<String>,
        /// Max rows (default 20, hard cap 100).
        #[arg(long, default_value_t = 20)]
        limit: usize,
        #[arg(long, default_value_t = 0)]
        offset: usize,
    },
    /// Fetch, privacy-strip, decode, and optionally calculate a WeGame PoE2 share.
    Fetch {
        /// WeGame share URL (`https://www.wegame.com.cn/helper/poe2/#/share/<code>`) or bare share code.
        url_or_share_code: String,
        /// Write decoded `.pobr.json` atomically to this path.
        #[arg(short = 'o', long = "out", value_name = "PATH")]
        out: Option<PathBuf>,
        /// Pin the saved `.pobr.json` as the default target (requires `-o/--out`).
        #[arg(long = "use")]
        use_pinned: bool,
        /// Write privacy-stripped WeGame JSON atomically to this path.
        #[arg(long, value_name = "PATH")]
        raw: Option<PathBuf>,
        /// Also calculate the decoded build and include DPS/Life/ES/EHP/resists & diagnostics.
        #[arg(long)]
        calc: bool,
    },
}

// ---------------------------------------------------------------------------
// Legacy 7 subcommands (100% backward compatible)
// ---------------------------------------------------------------------------

#[derive(Debug, Args)]
struct CalculateArgs {
    #[arg(long, default_value_t = 0.0)]
    base_life: f64,
    #[arg(long, default_value_t = 0.0)]
    base_mana: f64,
    #[arg(long, default_value_t = 0.0)]
    base_fire_resistance: f64,
    #[arg(long, default_value_t = 0.0)]
    base_cold_resistance: f64,
    #[arg(long, default_value_t = 0.0)]
    base_lightning_resistance: f64,
    #[arg(long, default_value_t = 0.0)]
    base_accuracy: f64,
    #[arg(long, default_value_t = 0.0)]
    enemy_evasion: f64,
    #[arg(long, default_value_t = 0.0)]
    base_hit_min: f64,
    #[arg(long, default_value_t = 0.0)]
    base_hit_max: f64,
    #[arg(long, default_value_t = 0.0)]
    base_action_rate: f64,
    #[arg(long = "mod", value_name = "TEXT")]
    mods: Vec<String>,
    #[arg(long)]
    mods_file: Option<String>,
}

#[derive(Debug, Args)]
struct CalculateBuildArgs {
    #[arg(long)]
    full_dps: bool,
    code: Option<String>,
    #[arg(long)]
    file: Option<String>,
    #[arg(long, default_value_t = 0)]
    enemy_level: u32,
    #[arg(long, default_value = "pinnacle")]
    enemy_tier: String,
    #[arg(long, default_value_t = false)]
    panel: bool,
    #[arg(long, value_delimiter = ',', value_name = "STATS")]
    breakdown: Vec<String>,
    #[arg(long)]
    usage: bool,
}

#[derive(Debug, Args)]
struct ParseModArgs {
    text: String,
}

#[derive(Debug, Args)]
struct ExplainModArgs {
    text: String,
    #[arg(long)]
    build_file: Option<String>,
    #[arg(long, default_value_t = 0)]
    enemy_level: u32,
    #[arg(long, default_value = "pinnacle")]
    enemy_tier: String,
    #[arg(long, default_value_t = false)]
    panel: bool,
}

#[derive(Debug, Args)]
struct ParseItemArgs {
    #[arg(long)]
    text: Option<String>,
    #[arg(long)]
    file: Option<String>,
}

#[derive(Debug, Args)]
struct CodeArgs {
    code: String,
}

#[derive(Debug, Args)]
struct TextSourceArgs {
    #[arg(long)]
    text: Option<String>,
    #[arg(long)]
    file: Option<String>,
}

#[derive(Debug, Args)]
struct BuildCheckpointArgs {
    #[command(flatten)]
    fmt: SubFormatArgs,
    #[command(subcommand)]
    command: BuildCheckpointCommand,
}

#[derive(Debug, Subcommand)]
enum BuildCheckpointCommand {
    /// Save a named checkpoint snapshot with current stat summary.
    Save {
        name: String,
        #[arg(long)]
        note: Option<String>,
        build: Option<String>,
    },
    /// List saved checkpoints for the active build.
    List { build: Option<String> },
    /// Diff two checkpoints (or a checkpoint against current build).
    Diff {
        name_a: String,
        name_b: Option<String>,
        #[arg(long = "target")]
        target_build: Option<String>,
    },
    /// Restore a saved checkpoint (auto-saves `pre_restore` and records undo history).
    Restore { name: String, build: Option<String> },
}

#[derive(Debug, Args)]
struct BuildHistoryArgs {
    #[command(flatten)]
    fmt: SubFormatArgs,
    build: Option<String>,
}

#[derive(Debug, Args)]
struct WhatIfMutationArgs {
    /// Optional build target override.
    build: Option<String>,
    /// Equip an item in memory (`SLOT=FILE_OR_INLINE`). Repeatable.
    #[arg(long = "equip", value_name = "SLOT=SOURCE")]
    equip: Vec<String>,
    /// Unequip a slot in memory. Repeatable.
    #[arg(long = "unequip", value_name = "SLOT")]
    unequip: Vec<String>,
    /// Reference build to borrow gear from (paired with `--borrow-slot`).
    #[arg(long, value_name = "BUILD")]
    borrow_from: Option<String>,
    /// Borrow slot(s) from `--borrow-from` (2+ slots also emit per-piece attribution). Repeatable.
    #[arg(long = "borrow-slot", value_name = "SLOT")]
    borrow_slots: Vec<String>,
    /// Allocate passive node ID(s) in memory. Repeatable.
    #[arg(long = "alloc-node", value_name = "NODE_ID")]
    alloc_nodes: Vec<u32>,
    /// Deallocate passive node ID(s) in memory. Repeatable.
    #[arg(long = "dealloc-node", value_name = "NODE_ID")]
    dealloc_nodes: Vec<u32>,
    /// Override character level (1..=100).
    #[arg(long)]
    level: Option<u32>,
    /// Switch active weapon set (`1`, `2`, or `3`).
    #[arg(long)]
    weapon_set: Option<u8>,
    /// Edit gem level (`GROUP:IDX=LEVEL`). Repeatable.
    #[arg(long = "gem-level", value_name = "G:I=LVL")]
    gem_levels: Vec<String>,
    /// Edit gem quality (`GROUP:IDX=QUALITY`). Repeatable.
    #[arg(long = "gem-quality", value_name = "G:I=QUAL")]
    gem_qualities: Vec<String>,
    /// Enable/disable a gem (`GROUP:IDX=true|false`). Repeatable.
    #[arg(long = "gem-toggle", value_name = "G:I=BOOL")]
    gem_toggles: Vec<String>,
    /// Set a combat config input (`KEY=VALUE`). Repeatable.
    #[arg(long = "set-config", value_name = "KEY=VALUE")]
    set_configs: Vec<String>,
    /// Add a hypothetical custom modifier line (marked `hypothetical: true`). Repeatable.
    #[arg(long = "custom-mod", value_name = "LINE")]
    custom_mods: Vec<String>,
    #[command(flatten)]
    overrides: CalcOverrideArgs,
}

#[derive(Debug, Args)]
struct WhatIfArgs {
    #[command(flatten)]
    fmt: SubFormatArgs,
    #[command(flatten)]
    mutation: WhatIfMutationArgs,
    /// Persist trial changes atomically to `.pobr.json` (records undo snapshot).
    #[arg(long)]
    apply: bool,
    /// Optional output path when `--apply` is used.
    #[arg(short = 'o', long = "out", value_name = "PATH")]
    out: Option<PathBuf>,
    /// Acknowledge coverage gate key when committing with `--apply`.
    #[arg(long, value_name = "GATE_KEY")]
    ack_coverage: Option<String>,
    /// Explicitly bypass coverage gate when committing with `--apply`.
    #[arg(long)]
    autonomous: bool,
}

#[derive(Debug, Args)]
struct VerifyArgs {
    #[command(flatten)]
    fmt: SubFormatArgs,
    #[command(flatten)]
    mutation: WhatIfMutationArgs,
    /// Expected direction of metric movement (`up`, `down`, or `flat`).
    #[arg(long, value_enum)]
    expect: ExpectDirection,
    /// Target metric (`dps`, `ehp`, `life`, `es`, or canonical display stat ID).
    #[arg(long, default_value = "dps")]
    metric: String,
    /// Percentage tolerance for `flat` (default `0.05`%).
    #[arg(long, default_value_t = 0.05)]
    tolerance: f64,
    /// Exit with code 2 (`expectation_mismatch`) if expectation is not met.
    #[arg(long)]
    fail_on_mismatch: bool,
}

#[derive(Debug, Args)]
struct AblateArgs {
    #[command(flatten)]
    fmt: SubFormatArgs,
    /// Optional build target override.
    build: Option<String>,
    /// Component class to ablate (`all`, `node`, `gem`, `item`, `affix`, `config`).
    #[arg(long, value_enum, default_value_t = AblateKindArg::All)]
    kind: AblateKindArg,
    /// Target metric (`dps`, `ehp`, `life`, `es`, or canonical display stat ID).
    #[arg(long, default_value = "dps")]
    metric: String,
    /// Optional equipment slot filter when `--kind affix`.
    #[arg(long = "slot", value_name = "SLOT")]
    equip_slot: Option<String>,
    /// Maximum ranked rows (default 15; `0` = all).
    #[arg(long, default_value_t = 15)]
    top: usize,
    /// Pairwise synergy pool size (e.g. `4` evaluates top-4 choose 2 = 6 pairs).
    #[arg(long, default_value_t = 0)]
    pairs: usize,
    /// Max single-candidate evaluations (default 60; `0` = unlimited).
    #[arg(long, default_value_t = 60)]
    max_singles: usize,
    #[command(flatten)]
    overrides: CalcOverrideArgs,
}

#[derive(Debug, Args)]
struct AuditArgs {
    #[command(flatten)]
    fmt: SubFormatArgs,
    /// Optional build target override (`.pobr.json`, share code, or `-`).
    build: Option<String>,
    /// Required elemental resistance overcap above cap (default 15%; PoE2 Exposure is -30%).
    #[arg(long, default_value_t = 15.0)]
    overcap: f64,
    /// Minimum target Chaos resistance when not Chaos-immune (default 0%; HC defaults to 60%).
    #[arg(long, default_value_t = 0.0)]
    chaos_floor: f64,
    /// Enable Hardcore / Pinnacle one-shot Max Hit and ES-bypass audit checks.
    #[arg(long)]
    hc: bool,
    /// Include all unmodelled/unparsed lines in `coverage_gate.core_suspects` without truncation.
    #[arg(long)]
    all_unmodelled: bool,
    #[command(flatten)]
    overrides: CalcOverrideArgs,
}

#[derive(Debug, Args)]
struct SetupArgs {
    #[command(flatten)]
    fmt: SubFormatArgs,
    /// Target workspace root directory (defaults to current working directory).
    #[arg(long, value_name = "DIR")]
    workspace: Option<PathBuf>,
    /// Install into global user home skill directories (`~/.agents`, `~/.claude`, `~/.cursor`, `~/.dsh`, ...).
    #[arg(long)]
    global: bool,
    /// Install into both workspace and global skill directories.
    #[arg(long)]
    all: bool,
    /// Refresh only already-installed global skill directories without creating new ones.
    #[arg(long)]
    refresh_existing: bool,
    /// Target agent host(s) (`all`, `agents`, `claude`, `codex`, `cursor`, `antigravity`, `opencode`, `dsh`).
    #[arg(long = "client", value_enum, value_delimiter = ',')]
    clients: Vec<SetupHost>,
    /// Preview planned installs/updates/backups without writing files.
    #[arg(long)]
    dry_run: bool,
}

#[derive(Debug, Args)]
struct DoctorArgs {
    #[command(flatten)]
    fmt: SubFormatArgs,
}

#[derive(Debug, Args)]
struct SolveArgs {
    #[command(flatten)]
    fmt: SubFormatArgs,
    #[command(subcommand)]
    command: SolveCommand,
}

#[derive(Debug, Subcommand)]
enum SolveCommand {
    /// Zero-buy solver for elemental overcap (never equalizing), chaos floor, and attribute deficits.
    FixGaps {
        /// Optional build target override.
        source: Option<String>,
        /// Required elemental resistance overcap above cap (default 15%).
        #[arg(long, default_value_t = 15.0)]
        overcap: f64,
        /// Target Chaos resistance floor when not Chaos-immune (default 0%).
        #[arg(long, default_value_t = 0.0)]
        chaos_floor: f64,
        /// Maximum passive points allowed in stage 3 (default 3).
        #[arg(long, default_value_t = 3)]
        max_points: usize,
        /// Persist resolved edits to the `.pobr.json` file (creates undo snapshot; checks coverage gate).
        #[arg(long)]
        apply: bool,
        /// Acknowledge unmodelled-mod coverage gate when persisting with `--apply`.
        #[arg(long, value_name = "GATE_KEY")]
        ack_coverage_gate: Option<String>,
        #[arg(short = 'o', long = "out", value_name = "PATH")]
        out: Option<PathBuf>,
        #[arg(long)]
        dry_run: bool,
    },
    /// Audit Spirit budget across weapon sets and rank valid persistent Spirit gem combinations.
    Spirit {
        /// Optional build target override.
        source: Option<String>,
        /// Evaluate under weapon set 1, 2, or 3.
        #[arg(long)]
        weapon_set: Option<u8>,
        /// Hypothetical extra Spirit to model (e.g. `+30` from a planned amulet/chest).
        #[arg(long, default_value_t = 0.0)]
        extra_spirit: f64,
        /// Ranking objective (`balanced`, `dps`, `ehp`, `life`, `spirit`).
        #[arg(long, default_value = "balanced")]
        objective: String,
        #[arg(long, default_value_t = 10)]
        limit: usize,
    },
    /// Rank legal runes, soul cores, and idols for a slot (enforces limit=1, socket_bound, and Shaman Bonded).
    Runes {
        /// Optional build target override.
        source: Option<String>,
        /// Equipment slot name (e.g. `"Weapon 1"`, `"Body Armour"`, `"Boots"`).
        #[arg(long, value_name = "SLOT")]
        slot: String,
        /// Ranking objective (`balanced`, `dps`, `ehp`, `life`, `spirit`).
        #[arg(long, default_value = "balanced")]
        objective: String,
        #[arg(long, default_value_t = 15)]
        limit: usize,
    },
    /// Rank unallocated main-tree Notables for amulet Instill (`Allocates <Notable>`) via real-engine calc.
    Instill {
        /// Optional build target override.
        source: Option<String>,
        /// Ranking objective (`balanced`, `dps`, `ehp`, `life`, `spirit`).
        #[arg(long, default_value = "balanced")]
        objective: String,
        /// Maximum candidate notables evaluated in engine (`0` = all unallocated notables).
        #[arg(long, default_value_t = 90)]
        pool: usize,
        #[arg(long, default_value_t = 15)]
        limit: usize,
    },
}

#[derive(Debug, Args)]
struct LookupArgs {
    #[command(flatten)]
    fmt: SubFormatArgs,
    #[command(subcommand)]
    command: LookupCommand,
}

#[derive(Debug, Subcommand)]
enum LookupCommand {
    /// Cross-catalog EN/ZH mechanism search across passives, uniques, skills, affixes, runes, catalysts.
    Mechanism {
        /// Search term (English or Chinese, e.g. `spirit`, `精魂`, `deflect`, `bleed`).
        query: String,
        /// Domain filter (`all`, `passives`, `uniques`, `skills`, `affixes`, `runes`, `catalysts`).
        #[arg(long, default_value = "all")]
        scope: String,
        /// Max results returned (default 25; `0` = unlimited).
        #[arg(long, default_value_t = 25)]
        limit: usize,
    },
    /// Official 1–40 skill progression table + forward/reverse support compatibility.
    SkillDetail {
        /// Gem name or granted-effect ID (e.g. `"Ice Shot"`, `FireballPlayer`, `SupportBrutality`).
        gem: String,
        /// Explicit comma-separated gem levels (e.g. `1,10,20,30,40`).
        #[arg(long, value_delimiter = ',')]
        levels: Option<Vec<u32>>,
        /// Emit every available level row (1..=40).
        #[arg(long)]
        all_levels: bool,
        /// Include compatible support gems (for active skills) or compatible active skills (for supports).
        #[arg(long)]
        supported_by: bool,
    },
    /// Rank official active skills at level N by multiplier, crit, cost, speed, or Spirit reservation.
    RankSkills {
        /// Gem level to evaluate (1..=40, default 20).
        #[arg(long, default_value_t = 20)]
        level: u32,
        /// Sort key (`multiplier`, `crit`, `cost`, `speed`, `spirit`).
        #[arg(long, default_value = "multiplier")]
        sort: String,
        /// Optional skill type filter (e.g. `Attack`, `Spell`, `Projectile`, `Melee`, `Fire`).
        #[arg(long)]
        tag: Option<String>,
        /// Max rows (default 25).
        #[arg(long, default_value_t = 25)]
        limit: usize,
    },
}

#[derive(Debug, Args)]
struct GroundArgs {
    #[command(flatten)]
    fmt: SubFormatArgs,
    /// Repeatable query terms (1..10 terms, English or Chinese, e.g. `-q armour -q 暴击`).
    #[arg(short = 'q', long = "query", value_name = "TERM")]
    queries: Vec<String>,
    /// Optional category filter (`damage`, `defense`, `skills`, `items`, `crafting`, `tree`, `utility`, `custom`).
    #[arg(long)]
    category: Option<String>,
    /// Probe live `BuildData.runtime_constants` to verify numeric facts against the loaded snapshot.
    #[arg(long)]
    verify: bool,
    /// Exit with code 2 if any `--verify` probe drifts from loaded game constants.
    #[arg(long)]
    strict: bool,
    /// Optional user markdown rules file (defaults to `~/.config/pobr/poe2-logic.md` if present).
    #[arg(long, value_name = "PATH")]
    logic: Option<PathBuf>,
}

#[derive(Debug, Args)]
struct CraftArgs {
    #[command(flatten)]
    fmt: SubFormatArgs,
    #[command(subcommand)]
    command: CraftCommand,
}

#[derive(Debug, Subcommand)]
enum CraftCommand {
    /// Inspect an item's rarity, ilvl, quality, open prefixes/suffixes, and blocked affix families.
    Inspect {
        /// Item file path or `-` for stdin.
        file_or_dash: Option<String>,
        /// Raw inline item text (<=4 KB).
        #[arg(long, value_name = "RAW")]
        inline: Option<String>,
    },
    /// Compute exact conditional affix hit probability and expected tries from official mod weights.
    Odds {
        /// Base item name (e.g. `"Expert Dualstring Bow"`, `"Amber Amulet"`).
        #[arg(long)]
        base: Option<String>,
        /// Existing item file or `-` (inherits base/ilvl and blocks existing affix families).
        #[arg(long = "item", value_name = "FILE_OR_DASH")]
        item: Option<String>,
        /// Item level (default 82, or read from `--item` when omitted).
        #[arg(long, default_value_t = 82)]
        ilvl: u32,
        /// Target affix line/group substring to hit (e.g. `"Physical Damage"`, `"Movement Speed"`).
        #[arg(long)]
        want: String,
        /// Exclude affix family/substring from the pool (repeatable).
        #[arg(long = "exclude")]
        exclude: Vec<String>,
        /// Slot side filter (`any`, `prefix`, `suffix`).
        #[arg(long, default_value = "any")]
        kind: String,
        /// Tiered PoE2 currency lever (`normal`, `greater`, `perfect`).
        #[arg(long, default_value = "normal")]
        lever: String,
        /// Override minimum mod-level floor explicitly.
        #[arg(long)]
        min_mod_level: Option<u32>,
        /// Minimum mod level required on the target `--want` tier (e.g. `75` for T1 only).
        #[arg(long, default_value_t = 0)]
        min_want_level: u32,
        /// Include desecrated modifiers in pool weights.
        #[arg(long)]
        include_desecrated: bool,
    },
    /// Sweep ilvl range to find peak hit probability before higher-ilvl dilution.
    Sweetspot {
        /// Base item name.
        #[arg(long)]
        base: String,
        /// Target affix line/group substring to hit.
        #[arg(long)]
        want: String,
        /// Exclude affix family/substring from pool (repeatable).
        #[arg(long = "exclude")]
        exclude: Vec<String>,
        /// Slot side filter (`any`, `prefix`, `suffix`).
        #[arg(long, default_value = "any")]
        kind: String,
        /// Tiered PoE2 currency lever (`normal`, `greater`, `perfect`).
        #[arg(long, default_value = "normal")]
        lever: String,
        /// Override minimum mod-level floor explicitly.
        #[arg(long)]
        min_mod_level: Option<u32>,
        /// Minimum mod level required on target `--want` tier.
        #[arg(long, default_value_t = 0)]
        min_want_level: u32,
        #[arg(long, default_value_t = 1)]
        min_ilvl: u32,
        #[arg(long, default_value_t = 84)]
        max_ilvl: u32,
        #[arg(long)]
        include_desecrated: bool,
    },
}

#[derive(Debug, Args)]
struct RegexArgs {
    #[command(flatten)]
    fmt: SubFormatArgs,
    #[command(subcommand)]
    command: RegexCommand,
}

#[derive(Debug, Subcommand)]
enum RegexCommand {
    /// Compile a verified <=50-char PoE2 Waystone filter (`!` outside quotes; optional `--from-build`).
    Waystone {
        /// Hazard ID or substring to avoid (repeatable, e.g. `--avoid ele_pen --avoid minus_max_res`).
        #[arg(long = "avoid", value_delimiter = ',')]
        avoid: Vec<String>,
        /// Positive mod term to require (repeatable).
        #[arg(long = "want", value_delimiter = ',')]
        want: Vec<String>,
        /// Auto-select hazards from the pinned or specified build's defense audit.
        #[arg(long)]
        from_build: bool,
        /// Optional build source when `--from-build` is set.
        source: Option<String>,
        /// Max characters per regex pass (PoE2 in-game limit is 50).
        #[arg(long, default_value_t = 50)]
        max_chars: usize,
        /// List all built-in Waystone hazard IDs and tokens.
        #[arg(long)]
        list_hazards: bool,
    },
    /// Compile a PoE2 stash/item search regex (`"include"` + `!"exclude"`).
    Item {
        #[arg(long = "include", value_delimiter = ',')]
        include: Vec<String>,
        #[arg(long = "exclude", value_delimiter = ',')]
        exclude: Vec<String>,
        #[arg(long, default_value_t = 50)]
        max_chars: usize,
    },
    /// Compile a PoE2 vendor shopping regex (`"include"` + `!"exclude"`).
    Vendor {
        #[arg(long = "include", value_delimiter = ',')]
        include: Vec<String>,
        #[arg(long = "exclude", value_delimiter = ',')]
        exclude: Vec<String>,
        #[arg(long, default_value_t = 50)]
        max_chars: usize,
    },
}

#[derive(Debug, Args)]
struct PlanArgs {
    #[command(flatten)]
    fmt: SubFormatArgs,
    /// Natural-language English or Chinese PoE2 question to route into `pobr` commands.
    #[arg(required = true, num_args = 1..)]
    question: Vec<String>,
}

fn is_structured_subcommand(name: &str) -> bool {
    matches!(
        name,
        "data"
            | "build"
            | "calc"
            | "audit"
            | "what-if"
            | "verify"
            | "ablate"
            | "tree"
            | "solve"
            | "item"
            | "skill"
            | "config"
            | "optimize"
            | "trade"
            | "econ"
            | "ninja"
            | "catalog"
            | "lookup"
            | "ground"
            | "craft"
            | "regex"
            | "mod"
            | "i18n"
            | "debug"
            | "setup"
            | "doctor"
            | "plan"
    )
}

fn check_forbidden_cookie_args() -> Result<(), CliFailure> {
    const FORBIDDEN: &[&str] = &[
        "--cookie",
        "--poesessid",
        "--cn-poesessid",
        "--session-cookie",
    ];
    for raw in std::env::args().skip(1) {
        let flag = raw.split('=').next().unwrap_or(&raw).to_ascii_lowercase();
        if FORBIDDEN.contains(&flag.as_str()) {
            return Err(CliFailure::cookie_rejected(format!(
                "refusing forbidden credential flag `{flag}`"
            )));
        }
    }
    Ok(())
}

fn raw_args_want_json_error() -> bool {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args
        .iter()
        .any(|a| a == "--json" || a == "--compact" || a == "--format=json")
    {
        return true;
    }
    for pair in args.windows(2) {
        if pair[0] == "--format" && pair[1] == "json" {
            return true;
        }
    }
    let mut skip_next = false;
    for arg in &args {
        if skip_next {
            skip_next = false;
            continue;
        }
        if matches!(
            arg.as_str(),
            "--data-dir"
                | "--data-pack"
                | "--lang"
                | "--format"
                | "-b"
                | "--build"
                | "--fields"
                | "--max-output-bytes"
        ) {
            skip_next = true;
            continue;
        }
        if arg.starts_with('-') {
            continue;
        }
        return is_structured_subcommand(arg);
    }
    false
}

fn main() -> ExitCode {
    if let Err(failure) = check_forbidden_cookie_args() {
        eprintln!("{}", failure.to_json_string());
        return failure.exit_code();
    }

    let cli = match Cli::try_parse() {
        Ok(cli) => cli,
        Err(err) => {
            if !err.use_stderr() {
                let _ = err.print();
                return ExitCode::SUCCESS;
            }
            if raw_args_want_json_error() {
                let failure = CliFailure::bad_request(err.render().to_string().trim());
                eprintln!("{}", failure.to_json_string());
            } else {
                let _ = err.print();
            }
            return ExitCode::from(EXIT_BAD_REQUEST);
        }
    };

    // Zero data dependency: `--skill [topic]` runs before touching any data path.
    if let Some(topic) = cli.skill.as_deref() {
        return match skills::render_skill(Some(topic)) {
            Ok(doc) => {
                print_output(&doc);
                ExitCode::SUCCESS
            }
            Err(failure) => {
                eprintln!("{}", failure.to_json_string());
                failure.exit_code()
            }
        };
    }

    let Some(command) = cli.command else {
        if cli.json || cli.compact || matches!(cli.format, Some(OutputFormatArg::Json)) {
            let failure =
                CliFailure::bad_request("missing subcommand (run `pobr --help` or `pobr --skill`)");
            eprintln!("{}", failure.to_json_string());
        } else {
            let _ = Cli::command().print_help();
            println!();
        }
        return ExitCode::from(EXIT_BAD_REQUEST);
    };

    let json_errors = !matches!(
        command,
        Command::Calculate(_)
            | Command::CalculateBuild(_)
            | Command::ParseMod(_)
            | Command::ExplainMod(_)
            | Command::ParseItem(_)
            | Command::DecodeCode(_)
            | Command::EncodeCode(_)
    ) || cli.json
        || cli.compact
        || matches!(cli.format, Some(OutputFormatArg::Json));

    let is_tty = std::io::stdout().is_terminal();
    let fields = cli.fields;
    let max_output_bytes = cli.max_output_bytes;
    let pretty_json = is_tty && !cli.compact;
    match run(
        command,
        GlobalOpts {
            resolve: ResolveOptions {
                data_dir: cli.data_dir,
                data_pack: cli.data_pack,
            },
            lang: cli.lang,
            format: cli.format,
            csv: cli.csv,
            json: cli.json,
            compact: cli.compact,
            text: cli.plain_text,
            offline: cli.offline,
            build: cli.build,
            is_tty,
        },
    )
    .and_then(|out| apply_output_hygiene(out, &fields, max_output_bytes, pretty_json))
    {
        Ok(output) => {
            print_output(&output);
            ExitCode::SUCCESS
        }
        Err(failure) => {
            if json_errors {
                eprintln!("{}", failure.to_json_string());
                failure.exit_code()
            } else {
                eprintln!("error: {failure}");
                ExitCode::FAILURE
            }
        }
    }
}

fn print_output(output: &str) {
    use std::io::Write;
    if output.is_empty() {
        return;
    }
    let mut stdout = std::io::stdout().lock();
    let res = stdout.write_all(output.as_bytes()).and_then(|()| {
        if output.ends_with('\n') {
            Ok(())
        } else {
            stdout.write_all(b"\n")
        }
    });
    if let Err(err) = res
        && err.kind() != std::io::ErrorKind::BrokenPipe
    {
        eprintln!("write stdout: {err}");
    }
}

struct GlobalOpts {
    resolve: ResolveOptions,
    lang: Option<String>,
    format: Option<OutputFormatArg>,
    csv: bool,
    json: bool,
    compact: bool,
    text: bool,
    offline: bool,
    build: Option<String>,
    is_tty: bool,
}

impl GlobalOpts {
    fn output_format(&self, sub_format: Option<OutputFormatArg>, sub_text: bool) -> OutputFormat {
        OutputFormat::resolve(
            sub_format.or(self.format),
            self.csv,
            self.json,
            self.compact,
            self.text || sub_text,
            self.is_tty,
        )
    }

    fn explicit_build_target(
        &self,
        positional: Option<String>,
    ) -> Option<(String, BuildTargetSource)> {
        if let Some(pos) = positional {
            return Some((pos, BuildTargetSource::Arg));
        }
        if let Some(flag) = &self.build {
            return Some((flag.clone(), BuildTargetSource::Flag));
        }
        std::env::var("POBR_BUILD")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .map(|v| (v, BuildTargetSource::Env))
    }

    fn optional_build_target(&self, positional: Option<String>) -> Option<String> {
        if let Some((target, _)) = self.explicit_build_target(positional) {
            return Some(target);
        }
        pobr_cli::io::read_pinned_build()
            .filter(|p| p.is_file())
            .map(|p| p.to_string_lossy().into_owned())
    }

    fn resolve_build_target(&self, positional: Option<String>) -> Result<String, CliFailure> {
        if let Some((target, _)) = self.explicit_build_target(positional) {
            return Ok(target);
        }
        if let Some(pinned) = pobr_cli::io::read_pinned_build() {
            if pinned.is_file() {
                return Ok(pinned.to_string_lossy().into_owned());
            }
            return Err(CliFailure::bad_request(format!(
                "pinned build file no longer exists: {}; run `pobr build unuse` to clear or `pobr build use <PATH>` to switch",
                pinned.display()
            )));
        }
        Err(CliFailure::bad_request(
            "missing build target; pass a path, `-b/--build <TARGET>`, `-` for stdin, set POBR_BUILD, or pin one with `pobr build use <PATH>`",
        ))
    }

    fn load_game_data(&self) -> Result<(GameData, PathBuf), CliFailure> {
        let resolved = resolve_data_location(&self.resolve)?;
        let path = resolved.path().to_path_buf();
        let game = resolved.load()?;
        Ok((game, path))
    }

    fn catalog_query(&self, filter: CatalogFilterArgs) -> CatalogQuery {
        CatalogQuery {
            search: filter.search,
            limit: filter.limit,
            resolve_opts: self.resolve.clone(),
            lang: self.lang.clone(),
        }
    }
}

fn load_locale_from_game(
    lang: Option<&str>,
    game: &GameData,
) -> Result<Option<pobr_cli::Locale>, CliFailure> {
    let Some(code) = lang else {
        return Ok(None);
    };
    let locale = pobr_cli::Locale::load_from_game_data(game, code)?;
    if code != pobr_cli::SOURCE_LANGUAGE && !locale.has_templates() {
        eprintln!(
            "warning: the data pack has no mod-line templates for {code}; mod lines stay in English"
        );
    }
    Ok(Some(locale))
}

fn normalize_optional_stage(stage: Option<String>) -> Option<Option<String>> {
    stage.map(|s| {
        let trimmed = s.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_string())
    })
}

fn run(command: Command, globals: GlobalOpts) -> Result<String, CliFailure> {
    let lang = globals.lang.as_deref();
    match command {
        // -------------------------------------------------------------------
        // `pobr data`
        // -------------------------------------------------------------------
        Command::Data(args) => {
            let fmt = globals.output_format(args.fmt.format, args.fmt.plain_text);
            match args.command {
                DataCommand::Info => {
                    let report = data_cmd::data_info(&globals.resolve)?;
                    data_cmd::format_info(&report, fmt)
                }
                DataCommand::Locales => {
                    let report = data_cmd::data_locales(&globals.resolve)?;
                    data_cmd::format_locales(&report, fmt)
                }
                DataCommand::Path => {
                    let report = data_cmd::data_path(&globals.resolve)?;
                    data_cmd::format_path(&report, fmt)
                }
                DataCommand::Verify => {
                    let report = data_cmd::data_verify(&globals.resolve)?;
                    data_cmd::format_verify(&report, fmt)
                }
            }
        }
        // -------------------------------------------------------------------
        // `pobr build`
        // -------------------------------------------------------------------
        Command::Build(args) => match args.command {
            BuildCommand::New(a) => {
                let fmt = globals.output_format(a.fmt.format, a.fmt.plain_text);
                pobr_cli::build_cmd::build_new(
                    &BuildNewOpts {
                        class_name: a.class_name,
                        ascendancy_name: a.ascendancy_name,
                        level: a.level,
                        notes: a.notes,
                        out: a.out,
                        pin: a.use_pinned,
                        dry_run: a.dry_run,
                        resolve_opts: globals.resolve,
                    },
                    fmt,
                    globals.is_tty,
                )
            }
            BuildCommand::Import(a) => {
                let fmt = globals.output_format(a.fmt.format, a.fmt.plain_text);
                if a.list_local {
                    return pobr_cli::build_cmd::build_import_list_local(
                        a.builds_dir.as_deref(),
                        fmt,
                    );
                }
                let source = match a.source.or_else(|| globals.build.clone()) {
                    Some(src) => src,
                    None if !std::io::stdin().is_terminal() => "-".to_string(),
                    None => {
                        return Err(CliFailure::bad_request(
                            "missing build source; pass a file path, share code, public share URL, or `-` for stdin",
                        ));
                    }
                };
                pobr_cli::build_cmd::build_import(
                    &BuildImportOpts {
                        source,
                        out: a.out,
                        pin: a.use_pinned,
                        calc: a.calc,
                        intake: a.intake,
                        offline: globals.offline,
                        dry_run: a.dry_run,
                        resolve_opts: globals.resolve,
                        lang: globals.lang,
                    },
                    fmt,
                    globals.is_tty,
                )
            }
            BuildCommand::Export(a) => {
                let fmt = globals.output_format(None, a.text_flag.plain_text);
                let build_source = globals.resolve_build_target(a.source)?;
                pobr_cli::build_cmd::build_export(
                    &BuildExportOpts {
                        build_source,
                        export_format: a.export_format,
                        name: a.name,
                        all_loadouts: a.all_loadouts,
                        out: a.out,
                        dry_run: a.dry_run,
                        resolve_opts: globals.resolve,
                        lang: globals.lang,
                    },
                    fmt,
                    globals.is_tty,
                )
            }
            BuildCommand::Show(a) => {
                let fmt = globals.output_format(a.fmt.format, a.fmt.plain_text);
                let build_source = globals.resolve_build_target(a.source)?;
                pobr_cli::build_cmd::build_show(&build_source, a.full, fmt, globals.is_tty)
            }
            BuildCommand::Use(a) => {
                let fmt = globals.output_format(a.fmt.format, a.fmt.plain_text);
                pobr_cli::build_cmd::build_use(&a.path, fmt)
            }
            BuildCommand::Unuse(a) => {
                let fmt = globals.output_format(a.fmt.format, a.fmt.plain_text);
                pobr_cli::build_cmd::build_unuse(fmt)
            }
            BuildCommand::Status(a) => {
                let fmt = globals.output_format(a.fmt.format, a.fmt.plain_text);
                let explicit_source = globals.explicit_build_target(a.source);
                pobr_cli::build_cmd::build_status(
                    &BuildStatusOpts {
                        explicit_source,
                        calc: a.calc,
                        overrides: a.overrides.into_overrides(false),
                        resolve_opts: globals.resolve,
                        lang: globals.lang,
                    },
                    fmt,
                )
            }
            BuildCommand::Notes(a) => {
                let fmt = globals.output_format(a.fmt.format, a.fmt.plain_text);
                let build_source = globals.resolve_build_target(a.source)?;
                pobr_cli::build_cmd::build_notes(
                    &BuildNotesOpts {
                        build_source,
                        set_text: a.set_text,
                        set_file: a.file,
                        out: a.out,
                        dry_run: a.dry_run,
                    },
                    fmt,
                    globals.is_tty,
                )
            }
            BuildCommand::Patch(a) => {
                let fmt = globals.output_format(a.fmt.format, a.fmt.plain_text);
                let build_source = globals.resolve_build_target(None)?;
                build_patch(
                    &BuildPatchOpts {
                        build_source,
                        patch_inline: a.patch,
                        patch_file: a.file,
                        out: a.out,
                        dry_run: a.dry_run,
                        resolve_opts: globals.resolve,
                        lang: globals.lang,
                    },
                    fmt,
                    globals.is_tty,
                )
            }
            BuildCommand::SetCharacter(a) => {
                let fmt = globals.output_format(a.fmt.format, a.fmt.plain_text);
                let build_source = globals.resolve_build_target(a.source)?;
                build_set_character(
                    &SetCharacterOpts {
                        build_source,
                        level: a.level,
                        class_name: a.class_name,
                        ascendancy_name: a.ascendancy_name,
                        out: a.out,
                        dry_run: a.dry_run,
                        resolve_opts: globals.resolve,
                    },
                    fmt,
                    globals.is_tty,
                )
            }
            BuildCommand::Loadout(l) => {
                let fmt = globals.output_format(l.fmt.format, l.fmt.plain_text);
                let (build_source, op, out, dry_run) = match l.command {
                    LoadoutCommand::List { source } => (
                        globals.resolve_build_target(source)?,
                        LoadoutOp::List,
                        None,
                        false,
                    ),
                    LoadoutCommand::Switch {
                        target,
                        tree,
                        item,
                        skill,
                        config,
                        out,
                        dry_run,
                    } => (
                        globals.resolve_build_target(None)?,
                        LoadoutOp::Switch {
                            target,
                            tree,
                            item,
                            skill,
                            config,
                        },
                        out,
                        dry_run,
                    ),
                    LoadoutCommand::Copy {
                        name,
                        from,
                        kind,
                        out,
                        dry_run,
                    } => (
                        globals.resolve_build_target(None)?,
                        LoadoutOp::Copy { name, from, kind },
                        out,
                        dry_run,
                    ),
                    LoadoutCommand::Rename {
                        name,
                        target,
                        kind,
                        out,
                        dry_run,
                    } => (
                        globals.resolve_build_target(None)?,
                        LoadoutOp::Rename { name, target, kind },
                        out,
                        dry_run,
                    ),
                    LoadoutCommand::Delete {
                        target,
                        kind,
                        out,
                        dry_run,
                    } => (
                        globals.resolve_build_target(None)?,
                        LoadoutOp::Delete { target, kind },
                        out,
                        dry_run,
                    ),
                };
                build_loadout(
                    &LoadoutOpts {
                        build_source,
                        op,
                        out,
                        dry_run,
                        resolve_opts: globals.resolve,
                        lang: globals.lang,
                    },
                    fmt,
                    globals.is_tty,
                )
            }
            BuildCommand::Checkpoint(c) => {
                let fmt = globals.output_format(c.fmt.format, c.fmt.plain_text);
                match c.command {
                    BuildCheckpointCommand::Save { name, note, build } => {
                        let target = globals.resolve_build_target(build)?;
                        checkpoint_cmd::checkpoint_save(
                            &target,
                            &name,
                            note,
                            &globals.resolve,
                            globals.lang.as_deref(),
                            fmt,
                        )
                    }
                    BuildCheckpointCommand::List { build } => {
                        let target = globals.resolve_build_target(build)?;
                        checkpoint_cmd::checkpoint_list(&target, fmt)
                    }
                    BuildCheckpointCommand::Diff {
                        name_a,
                        name_b,
                        target_build,
                    } => {
                        let target = globals.resolve_build_target(target_build)?;
                        checkpoint_cmd::checkpoint_diff(
                            &target,
                            &name_a,
                            name_b.as_deref(),
                            &globals.resolve,
                            globals.lang.as_deref(),
                            fmt,
                        )
                    }
                    BuildCheckpointCommand::Restore { name, build } => {
                        let target = globals.resolve_build_target(build)?;
                        checkpoint_cmd::checkpoint_restore(&target, &name, fmt)
                    }
                }
            }
            BuildCommand::Undo(h) => {
                let fmt = globals.output_format(h.fmt.format, h.fmt.plain_text);
                let target = globals.resolve_build_target(h.build)?;
                checkpoint_cmd::run_undo(&target, fmt)
            }
            BuildCommand::Redo(h) => {
                let fmt = globals.output_format(h.fmt.format, h.fmt.plain_text);
                let target = globals.resolve_build_target(h.build)?;
                checkpoint_cmd::run_redo(&target, fmt)
            }
            BuildCommand::Workspace(w) => {
                let fmt = globals.output_format(w.fmt.format, w.fmt.plain_text);
                let (workspace_source, op, out, dry_run) = match w.command {
                    WorkspaceCommand::List { workspace } => (
                        globals.resolve_build_target(workspace)?,
                        WorkspaceOp::List,
                        None,
                        false,
                    ),
                    WorkspaceCommand::Select {
                        target,
                        stage,
                        out,
                        dry_run,
                    } => (
                        globals.resolve_build_target(None)?,
                        WorkspaceOp::Select {
                            build: target,
                            stage,
                        },
                        out,
                        dry_run,
                    ),
                    WorkspaceCommand::Add {
                        name,
                        from,
                        class_name,
                        ascendancy_name,
                        level,
                        out,
                        dry_run,
                    } => (
                        globals.resolve_build_target(None)?,
                        WorkspaceOp::Add {
                            name,
                            from,
                            class_name,
                            ascendancy_name,
                            level,
                            resolve_opts: globals.resolve.clone(),
                        },
                        out,
                        dry_run,
                    ),
                    WorkspaceCommand::Dup {
                        target,
                        name,
                        stage,
                        out,
                        dry_run,
                    } => (
                        globals.resolve_build_target(None)?,
                        WorkspaceOp::Dup {
                            target,
                            name,
                            stage,
                        },
                        out,
                        dry_run,
                    ),
                    WorkspaceCommand::Rename {
                        target,
                        name,
                        stage,
                        out,
                        dry_run,
                    } => (
                        globals.resolve_build_target(None)?,
                        WorkspaceOp::Rename {
                            target,
                            name,
                            stage: normalize_optional_stage(stage),
                        },
                        out,
                        dry_run,
                    ),
                    WorkspaceCommand::Rm {
                        target,
                        stage,
                        out,
                        dry_run,
                    } => (
                        globals.resolve_build_target(None)?,
                        WorkspaceOp::Rm {
                            target,
                            stage: normalize_optional_stage(stage),
                        },
                        out,
                        dry_run,
                    ),
                };
                pobr_cli::build_cmd::build_workspace(
                    &WorkspaceOpts {
                        workspace_source,
                        op,
                        out,
                        dry_run,
                    },
                    fmt,
                    globals.is_tty,
                )
            }
        },
        // -------------------------------------------------------------------
        // `pobr calc`
        // -------------------------------------------------------------------
        Command::Calc(args) => {
            let fmt = globals.output_format(args.fmt.format, args.fmt.plain_text);
            match args.command {
                CalcCommand::Run {
                    source,
                    overrides,
                    config_context,
                } => {
                    let build_source = globals.resolve_build_target(source)?;
                    calc_cmd::calc_run(
                        &CalcRunOpts {
                            build_source,
                            overrides: overrides.into_overrides(config_context),
                            resolve_opts: globals.resolve,
                            lang: globals.lang,
                        },
                        fmt,
                    )
                }
                CalcCommand::Breakdown {
                    source,
                    stat,
                    actor,
                    overrides,
                } => {
                    let build_source = globals.resolve_build_target(source)?;
                    calc_cmd::calc_breakdown(
                        &CalcBreakdownOpts {
                            build_source,
                            stat,
                            actor,
                            overrides: overrides.into_overrides(false),
                            resolve_opts: globals.resolve,
                            lang: globals.lang,
                        },
                        fmt,
                    )
                }
                CalcCommand::Descriptors { search, limit } => {
                    calc_cmd::calc_descriptors(search.as_deref(), limit, fmt)
                }
                CalcCommand::Attribution {
                    source,
                    fields,
                    stat,
                    overrides,
                } => {
                    let build_source = globals.resolve_build_target(source)?;
                    calc_cmd::calc_attribution(
                        &CalcAttributionOpts {
                            build_source,
                            fields,
                            stat,
                            overrides: overrides.into_overrides(false),
                            resolve_opts: globals.resolve,
                            lang: globals.lang,
                        },
                        fmt,
                    )
                }
                CalcCommand::Usage {
                    source,
                    only_issues,
                    status,
                    overrides,
                } => {
                    let build_source = globals.resolve_build_target(source)?;
                    calc_cmd::calc_usage(
                        &CalcUsageOpts {
                            build_source,
                            only_issues,
                            status_filter: status,
                            overrides: overrides.into_overrides(false),
                            resolve_opts: globals.resolve,
                            lang: globals.lang,
                        },
                        fmt,
                    )
                }
                CalcCommand::Skills { source, overrides } => {
                    let build_source = globals.resolve_build_target(source)?;
                    calc_cmd::calc_skills(
                        &CalcSkillsOpts {
                            build_source,
                            overrides: overrides.into_overrides(false),
                            resolve_opts: globals.resolve,
                            lang: globals.lang,
                        },
                        fmt,
                    )
                }
                CalcCommand::Compare {
                    build_a,
                    build_b,
                    basis,
                    all_stats,
                    no_structural,
                } => calc_cmd::calc_compare(
                    &CalcCompareOpts {
                        build_a,
                        build_b,
                        basis,
                        all_stats,
                        include_structural: !no_structural,
                        resolve_opts: globals.resolve,
                        lang: globals.lang,
                    },
                    fmt,
                ),
                CalcCommand::Minimal {
                    input,
                    base_life,
                    base_mana,
                    base_fire_resistance,
                    base_cold_resistance,
                    base_lightning_resistance,
                    base_accuracy,
                    enemy_evasion,
                    base_hit_min,
                    base_hit_max,
                    base_action_rate,
                    mods,
                    mods_file,
                } => calc_cmd::calc_minimal(
                    &CalcMinimalOpts {
                        input_source: input,
                        base_life,
                        base_mana,
                        base_fire_resistance,
                        base_cold_resistance,
                        base_lightning_resistance,
                        base_accuracy,
                        enemy_evasion,
                        base_hit_min,
                        base_hit_max,
                        base_action_rate,
                        mods,
                        mods_file,
                        resolve_opts: globals.resolve,
                        lang: globals.lang,
                    },
                    fmt,
                ),
            }
        }
        // -------------------------------------------------------------------
        // `pobr tree`
        // -------------------------------------------------------------------
        Command::Tree(args) => {
            let fmt = globals.output_format(args.fmt.format, args.fmt.plain_text);
            match args.command {
                TreeCommand::Show { source } => {
                    let build_source = globals.resolve_build_target(source)?;
                    tree_cmd::tree_show(&build_source, &globals.resolve, lang, fmt)
                }
                TreeCommand::Search {
                    query,
                    limit,
                    kind,
                    tree_version,
                } => tree_cmd::tree_search(
                    &query,
                    limit,
                    kind.as_deref(),
                    tree_version.as_deref(),
                    &globals.resolve,
                    lang,
                    fmt,
                ),
                TreeCommand::Preview {
                    add,
                    remove,
                    mode,
                    quest_points,
                } => {
                    let build_source = globals.resolve_build_target(None)?;
                    tree_cmd::tree_preview(
                        &TreeEditOpts {
                            build_source,
                            add,
                            remove,
                            mode,
                            quest_points,
                            force: false,
                            out: None,
                            dry_run: true,
                            resolve_opts: globals.resolve,
                            lang: globals.lang,
                        },
                        fmt,
                    )
                }
                TreeCommand::Allocate {
                    ids,
                    mode,
                    quest_points,
                    force,
                    out,
                    dry_run,
                } => {
                    let build_source = globals.resolve_build_target(None)?;
                    tree_cmd::tree_allocate(
                        &TreeEditOpts {
                            build_source,
                            add: ids,
                            remove: Vec::new(),
                            mode,
                            quest_points,
                            force,
                            out,
                            dry_run,
                            resolve_opts: globals.resolve,
                            lang: globals.lang,
                        },
                        fmt,
                        globals.is_tty,
                    )
                }
                TreeCommand::Deallocate {
                    ids,
                    mode,
                    quest_points,
                    force,
                    out,
                    dry_run,
                } => {
                    let build_source = globals.resolve_build_target(None)?;
                    tree_cmd::tree_deallocate(
                        &TreeEditOpts {
                            build_source,
                            add: Vec::new(),
                            remove: ids,
                            mode,
                            quest_points,
                            force,
                            out,
                            dry_run,
                            resolve_opts: globals.resolve,
                            lang: globals.lang,
                        },
                        fmt,
                        globals.is_tty,
                    )
                }
                TreeCommand::SetAttr {
                    node_id,
                    choice,
                    out,
                    dry_run,
                } => {
                    let build_source = globals.resolve_build_target(None)?;
                    tree_cmd::tree_set_attr(
                        &tree_cmd::SetAttrOpts {
                            build_source,
                            node_id,
                            choice,
                            out,
                            dry_run,
                            resolve_opts: globals.resolve,
                        },
                        fmt,
                        globals.is_tty,
                    )
                }
                TreeCommand::Connectivity { source } => {
                    let build_source = globals.resolve_build_target(source)?;
                    tree_cmd::tree_connectivity(&build_source, &globals.resolve, lang, fmt)
                }
                TreeCommand::Jewel(j) => {
                    let (build_source, op, out, dry_run) = match j.command {
                        TreeJewelCommand::List { source } => (
                            globals.resolve_build_target(source)?,
                            TreeJewelOp::List,
                            None,
                            false,
                        ),
                        TreeJewelCommand::Set {
                            socket_node,
                            file_or_dash,
                            inline,
                            out,
                            dry_run,
                        } => (
                            globals.resolve_build_target(None)?,
                            TreeJewelOp::Set {
                                socket_node,
                                file_or_dash,
                                text: inline,
                            },
                            out,
                            dry_run,
                        ),
                        TreeJewelCommand::Remove {
                            socket_node,
                            reconcile,
                            out,
                            dry_run,
                        } => (
                            globals.resolve_build_target(None)?,
                            TreeJewelOp::Remove {
                                socket_node,
                                reconcile,
                            },
                            out,
                            dry_run,
                        ),
                        TreeJewelCommand::Reconcile { out, dry_run } => (
                            globals.resolve_build_target(None)?,
                            TreeJewelOp::Reconcile,
                            out,
                            dry_run,
                        ),
                    };
                    tree_cmd::tree_jewel(
                        &TreeJewelOpts {
                            build_source,
                            op,
                            out,
                            dry_run,
                            resolve_opts: globals.resolve,
                            lang: globals.lang,
                        },
                        fmt,
                        globals.is_tty,
                    )
                }
                TreeCommand::Power {
                    source,
                    metric,
                    depth,
                    nodes,
                    limit,
                } => {
                    let build_source = globals.resolve_build_target(source)?;
                    tree_cmd::tree_power(
                        &TreePowerOpts {
                            build_source,
                            metric,
                            max_depth: depth,
                            nodes,
                            limit,
                            resolve_opts: globals.resolve,
                            lang: globals.lang,
                        },
                        fmt,
                    )
                }
                TreeCommand::Prune {
                    source,
                    metric,
                    max_cluster,
                    protect,
                    overcap,
                    limit,
                } => {
                    let build_source = globals.resolve_build_target(source)?;
                    tree_cmd::tree_prune_cmd(
                        &TreePruneCmdOpts {
                            build_source,
                            metric,
                            max_cluster,
                            protect,
                            overcap,
                            limit,
                            resolve_opts: globals.resolve,
                            lang: globals.lang,
                        },
                        fmt,
                    )
                }
                TreeCommand::Steiner {
                    source,
                    targets,
                    from,
                } => {
                    let build_source = globals.resolve_build_target(source)?;
                    tree_cmd::tree_steiner_cmd(
                        &TreeSteinerCmdOpts {
                            build_source,
                            targets,
                            from,
                            resolve_opts: globals.resolve,
                            lang: globals.lang,
                        },
                        fmt,
                    )
                }
                TreeCommand::RadiusJewels {
                    source,
                    radius,
                    stat_filter,
                    limit,
                } => {
                    let build_source = globals.resolve_build_target(source)?;
                    tree_cmd::tree_radius_jewels_cmd(
                        &TreeRadiusJewelsCmdOpts {
                            build_source,
                            radius,
                            stat_filter,
                            limit,
                            resolve_opts: globals.resolve,
                            lang: globals.lang,
                        },
                        fmt,
                    )
                }
                TreeCommand::Plan {
                    source,
                    metric,
                    points,
                    limit,
                } => {
                    let build_source = globals.resolve_build_target(source)?;
                    tree_cmd::tree_plan_cmd(
                        &TreePlanCmdOpts {
                            build_source,
                            metric,
                            points,
                            limit,
                            resolve_opts: globals.resolve,
                            lang: globals.lang,
                        },
                        fmt,
                    )
                }
            }
        }
        // -------------------------------------------------------------------
        // `pobr solve`
        // -------------------------------------------------------------------
        Command::Solve(args) => {
            let fmt = globals.output_format(args.fmt.format, args.fmt.plain_text);
            match args.command {
                SolveCommand::FixGaps {
                    source,
                    overcap,
                    chaos_floor,
                    max_points,
                    apply,
                    ack_coverage_gate,
                    out,
                    dry_run,
                } => {
                    let build_source = globals.resolve_build_target(source)?;
                    solve_cmd::run_fix_gaps(
                        &SolveFixGapsOpts {
                            build_source,
                            overcap,
                            chaos_floor,
                            max_points,
                            apply,
                            ack_coverage_gate,
                            out,
                            dry_run,
                            resolve_opts: globals.resolve,
                            lang: globals.lang,
                        },
                        fmt,
                        globals.is_tty,
                    )
                }
                SolveCommand::Spirit {
                    source,
                    weapon_set,
                    extra_spirit,
                    objective,
                    limit,
                } => {
                    let build_source = globals.resolve_build_target(source)?;
                    solve_cmd::run_spirit(
                        &SolveSpiritOpts {
                            build_source,
                            weapon_set,
                            extra_spirit,
                            objective,
                            limit,
                            resolve_opts: globals.resolve,
                            lang: globals.lang,
                        },
                        fmt,
                    )
                }
                SolveCommand::Runes {
                    source,
                    slot,
                    objective,
                    limit,
                } => {
                    let build_source = globals.resolve_build_target(source)?;
                    solve_cmd::run_runes(
                        &SolveRunesOpts {
                            build_source,
                            slot,
                            objective,
                            limit,
                            resolve_opts: globals.resolve,
                            lang: globals.lang,
                        },
                        fmt,
                    )
                }
                SolveCommand::Instill {
                    source,
                    objective,
                    pool,
                    limit,
                } => {
                    let build_source = globals.resolve_build_target(source)?;
                    solve_cmd::run_instill(
                        &SolveInstillOpts {
                            build_source,
                            objective,
                            limit,
                            pool,
                            resolve_opts: globals.resolve,
                            lang: globals.lang,
                        },
                        fmt,
                    )
                }
            }
        }
        // -------------------------------------------------------------------
        // `pobr item`
        // -------------------------------------------------------------------
        Command::Item(args) => {
            let fmt = globals.output_format(args.fmt.format, args.fmt.plain_text);
            match args.command {
                ItemCommand::List { source } => {
                    let build_source = globals.resolve_build_target(source)?;
                    item_cmd::item_list(&build_source, &globals.resolve, lang, fmt)
                }
                ItemCommand::Get { slot, source } => {
                    let build_source = globals.resolve_build_target(source)?;
                    item_cmd::item_get(&build_source, &slot, &globals.resolve, lang, fmt)
                }
                ItemCommand::Equip {
                    slot,
                    file_or_dash,
                    inline,
                    weapon_set,
                    raw,
                    out,
                    dry_run,
                } => {
                    let build_source = globals.resolve_build_target(None)?;
                    item_cmd::item_equip(
                        &ItemEquipOpts {
                            build_source,
                            slot,
                            file_or_dash,
                            text: inline,
                            weapon_set,
                            raw_skip_normalize: raw,
                            out,
                            dry_run,
                            resolve_opts: globals.resolve,
                            lang: globals.lang,
                        },
                        fmt,
                        globals.is_tty,
                    )
                }
                ItemCommand::Unequip {
                    slot,
                    weapon_set,
                    out,
                    dry_run,
                } => {
                    let build_source = globals.resolve_build_target(None)?;
                    item_cmd::item_unequip(
                        &build_source,
                        &slot,
                        weapon_set,
                        out.as_deref(),
                        dry_run,
                        fmt,
                        globals.is_tty,
                    )
                }
                ItemCommand::Flask(f) => {
                    let (build_source, op, out, dry_run) = match f.command {
                        ItemFlaskCommand::List { source } => (
                            globals.resolve_build_target(source)?,
                            FlaskOp::List,
                            None,
                            false,
                        ),
                        ItemFlaskCommand::Toggle {
                            target,
                            active,
                            out,
                            dry_run,
                        } => (
                            globals.resolve_build_target(None)?,
                            FlaskOp::Toggle { target, active },
                            out,
                            dry_run,
                        ),
                        ItemFlaskCommand::Equip {
                            slot,
                            file_or_dash,
                            inline,
                            inactive,
                            out,
                            dry_run,
                        } => (
                            globals.resolve_build_target(None)?,
                            FlaskOp::Equip {
                                slot,
                                file_or_dash,
                                text: inline,
                                inactive,
                            },
                            out,
                            dry_run,
                        ),
                        ItemFlaskCommand::Unequip {
                            target,
                            out,
                            dry_run,
                        } => (
                            globals.resolve_build_target(None)?,
                            FlaskOp::Unequip { target },
                            out,
                            dry_run,
                        ),
                    };
                    item_cmd::item_flask(
                        &FlaskOpts {
                            build_source,
                            op,
                            out,
                            dry_run,
                            resolve_opts: globals.resolve,
                            lang: globals.lang,
                        },
                        fmt,
                        globals.is_tty,
                    )
                }
                ItemCommand::Parse {
                    file_or_dash,
                    inline,
                } => item_cmd::item_parse(
                    file_or_dash.as_deref(),
                    inline.as_deref(),
                    &globals.resolve,
                    lang,
                    fmt,
                ),
                ItemCommand::Classify {
                    file_or_dash,
                    inline,
                } => item_cmd::item_classify(
                    file_or_dash.as_deref(),
                    inline.as_deref(),
                    &globals.resolve,
                    lang,
                    fmt,
                ),
                ItemCommand::Normalize {
                    file_or_dash,
                    inline,
                } => item_cmd::item_normalize(
                    file_or_dash.as_deref(),
                    inline.as_deref(),
                    &globals.resolve,
                    lang,
                    fmt,
                ),
                ItemCommand::AugmentInfo {
                    slot_or_file,
                    inline,
                } => {
                    let build_target = globals.optional_build_target(None);
                    item_cmd::item_augment_info(
                        slot_or_file.as_deref(),
                        inline.as_deref(),
                        build_target.as_deref(),
                        &globals.resolve,
                        lang,
                        fmt,
                    )
                }
                ItemCommand::Runes {
                    item,
                    search,
                    limit,
                } => {
                    let build_target = globals.optional_build_target(None);
                    item_cmd::item_runes(
                        item.as_deref(),
                        build_target.as_deref(),
                        search.as_deref(),
                        limit,
                        &globals.resolve,
                        lang,
                        fmt,
                    )
                }
                ItemCommand::ReforgeRunes {
                    slot,
                    runes,
                    sockets,
                    out,
                    dry_run,
                } => {
                    let build_source = globals.resolve_build_target(None)?;
                    item_cmd::item_reforge_runes(
                        &ReforgeRunesOpts {
                            build_source,
                            slot,
                            runes,
                            sockets,
                            out,
                            dry_run,
                            resolve_opts: globals.resolve,
                            lang: globals.lang,
                        },
                        fmt,
                        globals.is_tty,
                    )
                }
                ItemCommand::Unique(u) => match u.command {
                    ItemUniqueCommand::List { search, limit } => {
                        item_cmd::item_unique_list(search.as_deref(), limit, &globals.resolve, fmt)
                    }
                    ItemUniqueCommand::Draft {
                        name,
                        variant,
                        version,
                        alts,
                        rolls,
                    } => item_cmd::item_unique_draft(
                        &UniqueDraftOpts {
                            name_or_id: name,
                            variant,
                            version,
                            alts,
                            rolls,
                            resolve_opts: globals.resolve,
                        },
                        fmt,
                    ),
                },
                ItemCommand::ImportTrade {
                    file_or_dash,
                    inline,
                } => item_cmd::item_import_trade(
                    file_or_dash.as_deref(),
                    inline.as_deref(),
                    &globals.resolve,
                    lang,
                    fmt,
                ),
                ItemCommand::Fit {
                    file_or_dash,
                    inline,
                    slots,
                    overrides,
                } => {
                    let build_source = globals.resolve_build_target(None)?;
                    item_cmd::item_fit(
                        &ItemFitOpts {
                            build_source,
                            file_or_dash,
                            inline_text: inline,
                            slots,
                            overrides: overrides.into_overrides(false),
                            resolve_opts: globals.resolve,
                            lang: globals.lang,
                        },
                        fmt,
                    )
                }
                ItemCommand::CraftBase {
                    base_type,
                    rarity,
                    ilvl,
                    quality,
                } => item_cmd::item_craft_base(
                    &CraftBaseOpts {
                        base_type,
                        rarity,
                        item_level: ilvl,
                        quality,
                        resolve_opts: globals.resolve,
                        lang: globals.lang,
                    },
                    fmt,
                ),
                ItemCommand::EditLines {
                    slot_or_file,
                    inline,
                    sets,
                    deletes,
                    adds,
                    edits_json,
                    out,
                    dry_run,
                } => {
                    let build_source = globals.optional_build_target(None);
                    item_cmd::item_edit_lines(
                        &EditItemLinesOpts {
                            slot_or_file,
                            inline_text: inline,
                            build_source,
                            sets,
                            deletes,
                            adds,
                            edits_json,
                            out,
                            dry_run,
                            resolve_opts: globals.resolve,
                            lang: globals.lang,
                        },
                        fmt,
                        globals.is_tty,
                    )
                }
            }
        }
        // -------------------------------------------------------------------
        // `pobr skill`
        // -------------------------------------------------------------------
        Command::Skill(args) => {
            let fmt = globals.output_format(args.fmt.format, args.fmt.plain_text);
            match args.command {
                SkillCommand::List { source } => {
                    let build_source = globals.resolve_build_target(source)?;
                    skill_cmd::skill_list(&build_source, &globals.resolve, lang, fmt)
                }
                SkillCommand::AddGroup {
                    slot,
                    weapon_set,
                    disabled,
                    full_dps,
                    gems,
                    level,
                    quality,
                    out,
                    dry_run,
                } => {
                    let build_source = globals.resolve_build_target(None)?;
                    skill_cmd::skill_add_group(
                        &AddGroupOpts {
                            build_source,
                            slot,
                            weapon_set,
                            disabled,
                            full_dps,
                            gems,
                            level,
                            quality,
                            out,
                            dry_run,
                            resolve_opts: globals.resolve,
                            lang: globals.lang,
                        },
                        fmt,
                        globals.is_tty,
                    )
                }
                SkillCommand::RemoveGroup {
                    group,
                    out,
                    dry_run,
                } => {
                    let build_source = globals.resolve_build_target(None)?;
                    skill_cmd::skill_remove_group(
                        &build_source,
                        group,
                        out.as_deref(),
                        dry_run,
                        fmt,
                        globals.is_tty,
                    )
                }
                SkillCommand::ToggleGroup {
                    group,
                    enabled,
                    full_dps,
                    out,
                    dry_run,
                } => {
                    let build_source = globals.resolve_build_target(None)?;
                    skill_cmd::skill_toggle_group(
                        &skill_cmd::ToggleGroupOpts {
                            build_source,
                            group_index: group,
                            enabled,
                            full_dps,
                            out,
                            dry_run,
                        },
                        fmt,
                        globals.is_tty,
                    )
                }
                SkillCommand::SetMain {
                    group,
                    part,
                    out,
                    dry_run,
                } => {
                    let build_source = globals.resolve_build_target(None)?;
                    skill_cmd::skill_set_main(
                        &build_source,
                        group,
                        part,
                        out.as_deref(),
                        dry_run,
                        fmt,
                        globals.is_tty,
                    )
                }
                SkillCommand::Gem(g) => match g.command {
                    SkillGemCommand::Add {
                        group,
                        name,
                        level,
                        quality,
                        enabled,
                        corrupted,
                        out,
                        dry_run,
                    } => {
                        let build_source = globals.resolve_build_target(None)?;
                        skill_cmd::skill_gem_add(
                            &GemAddOpts {
                                build_source,
                                group,
                                name,
                                level,
                                quality,
                                enabled,
                                corrupted,
                                out,
                                dry_run,
                                resolve_opts: globals.resolve,
                                lang: globals.lang,
                            },
                            fmt,
                            globals.is_tty,
                        )
                    }
                    SkillGemCommand::Edit {
                        group,
                        index,
                        name,
                        level,
                        quality,
                        enabled,
                        corrupted,
                        count,
                        out,
                        dry_run,
                    } => {
                        let build_source = globals.resolve_build_target(None)?;
                        skill_cmd::skill_gem_edit(
                            &GemEditOpts {
                                build_source,
                                group,
                                index,
                                name,
                                level,
                                quality,
                                enabled,
                                corrupted,
                                count,
                                out,
                                dry_run,
                                resolve_opts: globals.resolve,
                                lang: globals.lang,
                            },
                            fmt,
                            globals.is_tty,
                        )
                    }
                    SkillGemCommand::Remove {
                        group,
                        index,
                        out,
                        dry_run,
                    } => {
                        let build_source = globals.resolve_build_target(None)?;
                        skill_cmd::skill_gem_remove(
                            &build_source,
                            group,
                            index,
                            out.as_deref(),
                            dry_run,
                            fmt,
                            globals.is_tty,
                        )
                    }
                },
                SkillCommand::Compatible {
                    source,
                    group,
                    gems,
                } => {
                    let build_source = globals.optional_build_target(source);
                    skill_cmd::skill_compatible(
                        &SkillCompatibleOpts {
                            build_source,
                            group,
                            gems,
                            resolve_opts: globals.resolve,
                            lang: globals.lang,
                        },
                        fmt,
                    )
                }
            }
        }
        // -------------------------------------------------------------------
        // `pobr config`
        // -------------------------------------------------------------------
        Command::Config(args) => {
            let fmt = globals.output_format(args.fmt.format, args.fmt.plain_text);
            match args.command {
                ConfigCommand::List {
                    source,
                    search,
                    limit,
                    only_set,
                    relevant,
                } => {
                    let build_source = if relevant {
                        Some(globals.resolve_build_target(source)?)
                    } else {
                        globals.optional_build_target(source)
                    };
                    config_cmd::config_list(
                        &config_cmd::ConfigListOpts {
                            build_source,
                            search,
                            limit,
                            only_set,
                            relevant,
                            resolve_opts: globals.resolve,
                            lang: globals.lang,
                        },
                        fmt,
                    )
                }
                ConfigCommand::Get { key, source } => {
                    let build_source = globals.resolve_build_target(source)?;
                    config_cmd::config_get(&build_source, &key, &globals.resolve, fmt)
                }
                ConfigCommand::Set {
                    key,
                    value,
                    value_type,
                    out,
                    dry_run,
                } => {
                    let build_source = globals.resolve_build_target(None)?;
                    config_cmd::config_set(
                        &config_cmd::ConfigSetOpts {
                            build_source,
                            key,
                            value,
                            value_type,
                            out,
                            dry_run,
                            resolve_opts: globals.resolve,
                        },
                        fmt,
                        globals.is_tty,
                    )
                }
                ConfigCommand::Unset { key, out, dry_run } => {
                    let build_source = globals.resolve_build_target(None)?;
                    config_cmd::config_unset(
                        &build_source,
                        &key,
                        out.as_deref(),
                        dry_run,
                        fmt,
                        globals.is_tty,
                    )
                }
                ConfigCommand::CustomMod(cm) => {
                    let (build_source, op, out, dry_run) = match cm.command {
                        CustomModCommand::List { source } => (
                            globals.resolve_build_target(source)?,
                            CustomModOp::List,
                            None,
                            false,
                        ),
                        CustomModCommand::Add {
                            text,
                            title,
                            disabled,
                            out,
                            dry_run,
                        } => (
                            globals.resolve_build_target(None)?,
                            CustomModOp::Add {
                                text,
                                title,
                                disabled,
                            },
                            out,
                            dry_run,
                        ),
                        CustomModCommand::Remove {
                            index,
                            out,
                            dry_run,
                        } => (
                            globals.resolve_build_target(None)?,
                            CustomModOp::Remove { index },
                            out,
                            dry_run,
                        ),
                        CustomModCommand::Clear { out, dry_run } => (
                            globals.resolve_build_target(None)?,
                            CustomModOp::Clear,
                            out,
                            dry_run,
                        ),
                    };
                    config_cmd::config_custom_mod(
                        &CustomModOpts {
                            build_source,
                            op,
                            out,
                            dry_run,
                            resolve_opts: globals.resolve,
                        },
                        fmt,
                        globals.is_tty,
                    )
                }
                ConfigCommand::Party(p) => {
                    let (build_source, op, out, dry_run) = match p.command {
                        PartyCommand::List { source } => (
                            globals.resolve_build_target(source)?,
                            PartyOp::List,
                            None,
                            false,
                        ),
                        PartyCommand::Import {
                            code_or_file,
                            name,
                            out,
                            dry_run,
                        } => (
                            globals.resolve_build_target(None)?,
                            PartyOp::Import { code_or_file, name },
                            out,
                            dry_run,
                        ),
                        PartyCommand::Remove {
                            target,
                            out,
                            dry_run,
                        } => (
                            globals.resolve_build_target(None)?,
                            PartyOp::Remove { target },
                            out,
                            dry_run,
                        ),
                    };
                    config_cmd::config_party(
                        &PartyOpts {
                            build_source,
                            op,
                            out,
                            dry_run,
                            resolve_opts: globals.resolve,
                        },
                        fmt,
                        globals.is_tty,
                    )
                }
            }
        }
        // -------------------------------------------------------------------
        // `pobr optimize`
        // -------------------------------------------------------------------
        Command::Optimize(args) => {
            let fmt = globals.output_format(args.fmt.format, args.fmt.plain_text);
            match args.command {
                OptimizeCommand::Variants {
                    source,
                    file,
                    spec,
                    mods,
                    nodes,
                    sort,
                    limit,
                    overrides,
                } => {
                    let build_source = globals.optional_build_target(source);
                    optimize_cmd::optimize_variants(
                        &OptimizeVariantsOpts {
                            build_source,
                            spec_file: file,
                            spec_inline: spec,
                            mods,
                            nodes,
                            sort_by: sort,
                            limit,
                            overrides: overrides.into_overrides(false),
                            resolve_opts: globals.resolve,
                            lang: globals.lang,
                        },
                        fmt,
                    )
                }
                OptimizeCommand::Supports {
                    source,
                    group,
                    capacity,
                    objective,
                    limit,
                    exclude,
                    no_lineage,
                    compare,
                    damage_stat,
                    overrides,
                } => {
                    let build_source = globals.resolve_build_target(source)?;
                    optimize_cmd::optimize_supports(
                        &OptimizeSupportsOpts {
                            build_source,
                            group,
                            capacity,
                            objective,
                            limit,
                            exclude,
                            include_lineage: !no_lineage,
                            compare,
                            damage_stat,
                            overrides: overrides.into_overrides(false),
                            resolve_opts: globals.resolve,
                            lang: globals.lang,
                        },
                        fmt,
                    )
                }
                OptimizeCommand::Passives {
                    source,
                    points,
                    refund,
                    objective,
                    limit,
                    overrides,
                } => {
                    let build_source = globals.resolve_build_target(source)?;
                    optimize_cmd::optimize_passives(
                        &OptimizePassivesOpts {
                            build_source,
                            points,
                            refund,
                            objective,
                            limit,
                            overrides: overrides.into_overrides(false),
                            resolve_opts: globals.resolve,
                            lang: globals.lang,
                        },
                        fmt,
                    )
                }
                OptimizeCommand::JewelPassives {
                    source,
                    file,
                    inline,
                    socket,
                    points,
                    refund,
                    objective,
                    limit,
                    overrides,
                } => {
                    let build_source = globals.resolve_build_target(source)?;
                    optimize_cmd::optimize_jewel_passives(
                        &OptimizeJewelPassivesOpts {
                            build_source,
                            candidates_file: file,
                            inline_candidates: inline,
                            socket,
                            points,
                            refund,
                            objective,
                            limit,
                            overrides: overrides.into_overrides(false),
                            resolve_opts: globals.resolve,
                            lang: globals.lang,
                        },
                        fmt,
                    )
                }
                OptimizeCommand::Equipment {
                    source,
                    file,
                    inline,
                    slot,
                    max_replacements,
                    objective,
                    limit,
                    overrides,
                } => {
                    let build_source = globals.resolve_build_target(source)?;
                    optimize_cmd::optimize_equipment(
                        &OptimizeEquipmentOpts {
                            build_source,
                            candidates_file: file,
                            inline_candidates: inline,
                            default_slot: slot,
                            max_replacements,
                            objective,
                            limit,
                            overrides: overrides.into_overrides(false),
                            resolve_opts: globals.resolve,
                            lang: globals.lang,
                        },
                        fmt,
                    )
                }
                OptimizeCommand::Gems {
                    source,
                    group,
                    objective,
                    limit,
                    overrides,
                } => {
                    let build_source = globals.resolve_build_target(source)?;
                    optimize_cmd::optimize_gems(
                        &OptimizeGemsOpts {
                            build_source,
                            group,
                            objective,
                            limit,
                            overrides: overrides.into_overrides(false),
                            resolve_opts: globals.resolve,
                            lang: globals.lang,
                        },
                        fmt,
                    )
                }
                OptimizeCommand::Affixes {
                    source,
                    slot,
                    category,
                    item_level,
                    objective,
                    max_evaluations,
                    beam_width,
                    no_combinations,
                    limit,
                    overrides,
                } => {
                    let build_source = globals.resolve_build_target(source)?;
                    optimize_cmd::optimize_affixes(
                        &OptimizeAffixesOpts {
                            build_source,
                            slot,
                            category,
                            item_level,
                            objective,
                            max_evaluations,
                            beam_width,
                            combinations: !no_combinations,
                            limit,
                            overrides: overrides.into_overrides(false),
                            resolve_opts: globals.resolve,
                            lang: globals.lang,
                        },
                        fmt,
                    )
                }
                OptimizeCommand::Priority {
                    source,
                    slots,
                    objective,
                    max_evaluations_per_slot,
                    limit,
                    overrides,
                } => {
                    let build_source = globals.resolve_build_target(source)?;
                    optimize_cmd::optimize_priority(
                        &OptimizePriorityOpts {
                            build_source,
                            slots,
                            objective,
                            max_evaluations_per_slot,
                            limit,
                            overrides: overrides.into_overrides(false),
                            resolve_opts: globals.resolve,
                            lang: globals.lang,
                        },
                        fmt,
                    )
                }
            }
        }
        // -------------------------------------------------------------------
        // `pobr trade` (100% pure offline)
        // -------------------------------------------------------------------
        Command::Trade(args) => {
            let fmt = globals.output_format(args.fmt.format, args.fmt.plain_text);
            match args.command {
                TradeCommand::Weights {
                    source,
                    slot,
                    category,
                    item_level,
                    objective,
                    max_evaluations,
                    limit,
                    overrides,
                } => {
                    let build_source = globals.resolve_build_target(source)?;
                    trade_cmd::trade_weights(
                        &TradeWeightsOpts {
                            build_source,
                            slot,
                            category,
                            item_level,
                            objective,
                            max_evaluations,
                            limit,
                            overrides: overrides.into_overrides(false),
                            resolve_opts: globals.resolve,
                            lang: globals.lang,
                        },
                        fmt,
                    )
                }
                TradeCommand::Score {
                    items_file_or_dash,
                    slot,
                    weights,
                    category,
                    item_level,
                    objective,
                    limit,
                    overrides,
                } => {
                    let build_source = globals.optional_build_target(None);
                    trade_cmd::trade_score(
                        &TradeScoreOpts {
                            build_source,
                            slot,
                            items_file_or_dash,
                            weights_file: weights,
                            category,
                            item_level,
                            objective,
                            limit,
                            overrides: overrides.into_overrides(false),
                            resolve_opts: globals.resolve,
                            lang: globals.lang,
                        },
                        fmt,
                    )
                }
                TradeCommand::Url {
                    slot,
                    gem,
                    level,
                    quality,
                    realm,
                    status,
                    league,
                    weights,
                    category,
                    item_level,
                    min_weight,
                    max_level,
                    max_price,
                    currency,
                    include_unique,
                    objective,
                    overrides,
                } => {
                    let build_source = globals.optional_build_target(None);
                    trade_cmd::trade_url(
                        &TradeUrlOpts {
                            build_source,
                            slot,
                            gem,
                            gem_level: level,
                            gem_quality: quality,
                            realm,
                            league,
                            weights_file: weights,
                            category,
                            item_level,
                            min_weight,
                            max_level,
                            max_price,
                            currency,
                            status,
                            include_unique,
                            objective,
                            overrides: overrides.into_overrides(false),
                            resolve_opts: globals.resolve,
                            lang: globals.lang,
                        },
                        fmt,
                    )
                }
                TradeCommand::LiveSearch {
                    query_file_or_dash,
                    league,
                    status,
                    top,
                    no_cache,
                } => trade_live_cmd::run_trade_live_search(
                    &TradeLiveSearchOpts {
                        query_file_or_dash,
                        league,
                        status,
                        top,
                        offline: globals.offline,
                        no_cache,
                        endpoints: LiveEndpoints::default(),
                    },
                    fmt,
                ),
                TradeCommand::LiveUpgrades {
                    source,
                    slot,
                    league,
                    status,
                    max_price,
                    currency,
                    objective,
                    top,
                    no_cache,
                    overrides,
                } => {
                    let build_source = globals.resolve_build_target(source)?;
                    trade_live_cmd::run_trade_live_upgrades(
                        &TradeLiveUpgradesOpts {
                            build_source,
                            slot,
                            league,
                            status,
                            max_price,
                            currency,
                            objective,
                            top,
                            offline: globals.offline,
                            no_cache,
                            endpoints: LiveEndpoints::default(),
                            overrides: overrides.into_overrides(false),
                            resolve_opts: globals.resolve,
                            lang: globals.lang,
                        },
                        fmt,
                    )
                }
                TradeCommand::PriceCheck {
                    file_or_dash,
                    inline,
                    league,
                    status,
                    top,
                    no_cache,
                } => trade_live_cmd::run_trade_price_check(
                    &TradePriceCheckOpts {
                        file_or_dash,
                        inline,
                        league,
                        status,
                        top,
                        offline: globals.offline,
                        no_cache,
                        endpoints: LiveEndpoints::default(),
                    },
                    fmt,
                ),
            }
        }
        // -------------------------------------------------------------------
        // `pobr econ`, `pobr ninja` (zero-cookie public live endpoints)
        // -------------------------------------------------------------------
        Command::Econ(args) => {
            let fmt = globals.output_format(args.fmt.format, args.fmt.plain_text);
            let ep = LiveEndpoints::default();
            match args.command {
                EconCommand::Rates {
                    league,
                    limit,
                    no_cache,
                } => econ_cmd::run_econ_rates(&league, limit, globals.offline, no_cache, &ep, fmt),
                EconCommand::Price {
                    query,
                    league,
                    category,
                    limit,
                    no_cache,
                } => econ_cmd::run_econ_price(
                    &query,
                    &league,
                    &category,
                    limit,
                    globals.offline,
                    no_cache,
                    &ep,
                    fmt,
                ),
                EconCommand::Scan {
                    league,
                    category,
                    min_ex,
                    max_ex,
                    limit,
                    no_cache,
                } => econ_cmd::run_econ_scan(
                    &league,
                    &category,
                    min_ex,
                    max_ex,
                    limit,
                    globals.offline,
                    no_cache,
                    &ep,
                    fmt,
                ),
            }
        }
        Command::Ninja(args) => {
            let fmt = globals.output_format(args.fmt.format, args.fmt.plain_text);
            let ep = LiveEndpoints::default();
            match args.command {
                NinjaCommand::Snapshots { no_cache } => {
                    ninja_cmd::run_ninja_snapshots(globals.offline, no_cache, &ep, fmt)
                }
                NinjaCommand::Search {
                    league,
                    class_filter,
                    skill_filter,
                    item_filter,
                    limit,
                    no_cache,
                } => ninja_cmd::run_ninja_search(
                    &NinjaSearchOpts {
                        league,
                        class_filter,
                        skill_filter,
                        item_filter,
                        limit,
                        offline: globals.offline,
                        no_cache,
                        endpoints: ep,
                    },
                    fmt,
                ),
                NinjaCommand::Character {
                    account,
                    character,
                    league,
                    no_cache,
                } => ninja_cmd::run_ninja_character(
                    &account,
                    &character,
                    &league,
                    globals.offline,
                    no_cache,
                    &ep,
                    fmt,
                ),
            }
        }
        // -------------------------------------------------------------------
        // `pobr lookup`, `pobr ground`, `pobr craft`, `pobr regex`
        // -------------------------------------------------------------------
        Command::Lookup(args) => {
            let fmt = globals.output_format(args.fmt.format, args.fmt.plain_text);
            match args.command {
                LookupCommand::Mechanism {
                    query,
                    scope,
                    limit,
                } => lookup_cmd::run_mechanism(
                    &LookupMechanismOpts {
                        query,
                        scope,
                        limit,
                        resolve_opts: globals.resolve,
                        lang: globals.lang,
                    },
                    fmt,
                ),
                LookupCommand::SkillDetail {
                    gem,
                    levels,
                    all_levels,
                    supported_by,
                } => lookup_cmd::run_skill_detail(
                    &LookupSkillDetailOpts {
                        gem,
                        levels,
                        all_levels,
                        supported_by,
                        resolve_opts: globals.resolve,
                        lang: globals.lang,
                    },
                    fmt,
                ),
                LookupCommand::RankSkills {
                    level,
                    sort,
                    tag,
                    limit,
                } => lookup_cmd::run_rank_skills(
                    &LookupRankSkillsOpts {
                        level,
                        sort_by: sort,
                        tag,
                        limit,
                        resolve_opts: globals.resolve,
                        lang: globals.lang,
                    },
                    fmt,
                ),
            }
        }
        Command::Ground(args) => {
            let fmt = globals.output_format(args.fmt.format, args.fmt.plain_text);
            ground_cmd::run_ground(
                &GroundCmdOpts {
                    queries: args.queries,
                    category: args.category,
                    verify: args.verify,
                    strict: args.strict,
                    logic_path: args.logic,
                    resolve_opts: globals.resolve,
                    lang: globals.lang,
                },
                fmt,
            )
        }
        Command::Craft(args) => {
            let fmt = globals.output_format(args.fmt.format, args.fmt.plain_text);
            match args.command {
                CraftCommand::Inspect {
                    file_or_dash,
                    inline,
                } => craft_cmd::run_craft_inspect(
                    &CraftInspectOpts {
                        file_or_dash,
                        inline,
                        resolve_opts: globals.resolve,
                        lang: globals.lang,
                    },
                    fmt,
                ),
                CraftCommand::Odds {
                    base,
                    item,
                    ilvl,
                    want,
                    exclude,
                    kind,
                    lever,
                    min_mod_level,
                    min_want_level,
                    include_desecrated,
                } => {
                    let effective_ilvl = if item.is_some() && ilvl == 82 {
                        0
                    } else {
                        ilvl
                    };
                    craft_cmd::run_craft_odds(
                        &CraftOddsCmdOpts {
                            base,
                            item_file_or_dash: item,
                            ilvl: effective_ilvl,
                            want,
                            exclude,
                            kind,
                            lever,
                            min_mod_level,
                            min_want_level,
                            include_desecrated,
                            resolve_opts: globals.resolve,
                            lang: globals.lang,
                        },
                        fmt,
                    )
                }
                CraftCommand::Sweetspot {
                    base,
                    want,
                    exclude,
                    kind,
                    lever,
                    min_mod_level,
                    min_want_level,
                    min_ilvl,
                    max_ilvl,
                    include_desecrated,
                } => craft_cmd::run_craft_sweetspot(
                    &CraftSweetspotCmdOpts {
                        base,
                        want,
                        exclude,
                        kind,
                        lever,
                        min_mod_level,
                        min_want_level,
                        min_ilvl,
                        max_ilvl,
                        include_desecrated,
                        resolve_opts: globals.resolve,
                        lang: globals.lang,
                    },
                    fmt,
                ),
            }
        }
        Command::Regex(args) => {
            let fmt = globals.output_format(args.fmt.format, args.fmt.plain_text);
            match args.command {
                RegexCommand::Waystone {
                    avoid,
                    want,
                    from_build,
                    source,
                    max_chars,
                    list_hazards,
                } => {
                    let resolved_build = if from_build {
                        Some(globals.resolve_build_target(source)?)
                    } else {
                        None
                    };
                    regex_cmd::run_regex_waystone(
                        &RegexWaystoneOpts {
                            avoid,
                            want,
                            from_build: resolved_build,
                            max_chars,
                            list_hazards,
                            resolve_opts: globals.resolve,
                            lang: globals.lang,
                        },
                        fmt,
                    )
                }
                RegexCommand::Item {
                    include,
                    exclude,
                    max_chars,
                } => regex_cmd::run_regex_general("item", &include, &exclude, max_chars, fmt),
                RegexCommand::Vendor {
                    include,
                    exclude,
                    max_chars,
                } => regex_cmd::run_regex_general("vendor", &include, &exclude, max_chars, fmt),
            }
        }
        // -------------------------------------------------------------------
        // `pobr catalog`
        // -------------------------------------------------------------------
        Command::Catalog(args) => {
            let fmt = globals.output_format(args.fmt.format, args.fmt.plain_text);
            match args.command {
                CatalogCommand::Gems {
                    filter,
                    support,
                    active,
                } => {
                    catalog_cmd::catalog_gems(&globals.catalog_query(filter), support, active, fmt)
                }
                CatalogCommand::Uniques { filter } => {
                    catalog_cmd::catalog_uniques(&globals.catalog_query(filter), fmt)
                }
                CatalogCommand::Runes { filter } => {
                    catalog_cmd::catalog_runes(&globals.catalog_query(filter), fmt)
                }
                CatalogCommand::Bases {
                    filter,
                    jewels,
                    item_class,
                } => catalog_cmd::catalog_bases(
                    &globals.catalog_query(filter),
                    jewels,
                    item_class.as_deref(),
                    fmt,
                ),
                CatalogCommand::Crafting { filter, kind } => {
                    catalog_cmd::catalog_crafting(&globals.catalog_query(filter), &kind, fmt)
                }
                CatalogCommand::Minions { filter } => {
                    catalog_cmd::catalog_minions(&globals.catalog_query(filter), fmt)
                }
                CatalogCommand::DisplayStats { filter } => {
                    catalog_cmd::catalog_display_stats(filter.search.as_deref(), filter.limit, fmt)
                }
                CatalogCommand::Classes { filter } => {
                    catalog_cmd::catalog_classes(&globals.catalog_query(filter), fmt)
                }
                CatalogCommand::Enemies { filter } => {
                    catalog_cmd::catalog_enemies(&globals.catalog_query(filter), fmt)
                }
                CatalogCommand::GemDescriptions { filter } => {
                    catalog_cmd::catalog_gem_descriptions(&globals.catalog_query(filter), fmt)
                }
                CatalogCommand::Trade { filter, section } => {
                    catalog_cmd::catalog_trade(&globals.catalog_query(filter), &section, fmt)
                }
            }
        }
        // -------------------------------------------------------------------
        // `pobr mod` & `pobr i18n`
        // -------------------------------------------------------------------
        Command::Mod(args) => {
            let fmt = globals.output_format(args.fmt.format, args.fmt.plain_text);
            match args.command {
                ModCommand::Parse { text, file } => mod_i18n_cmd::mod_parse(
                    text.as_deref(),
                    file.as_deref(),
                    &globals.resolve,
                    lang,
                    fmt,
                ),
                ModCommand::Explain {
                    text,
                    build_file,
                    enemy_level,
                    enemy_tier,
                    panel,
                } => {
                    let build_source = build_file.or_else(|| globals.optional_build_target(None));
                    mod_i18n_cmd::mod_explain(
                        &ModExplainOpts {
                            text,
                            build_source,
                            enemy_level,
                            enemy_tier: parse_enemy_tier(&enemy_tier)?,
                            panel,
                            resolve_opts: globals.resolve,
                            lang: globals.lang,
                        },
                        fmt,
                    )
                }
            }
        }
        Command::I18n(args) => {
            let fmt = globals.output_format(args.fmt.format, args.fmt.plain_text);
            match args.command {
                I18nCommand::Translate {
                    lines,
                    file,
                    to,
                    detailed,
                } => {
                    let target = to.as_deref().or(lang).unwrap_or("zh-CN");
                    mod_i18n_cmd::i18n_translate(
                        &lines,
                        file.as_deref(),
                        target,
                        detailed,
                        &globals.resolve,
                        fmt,
                    )
                }
                I18nCommand::Parse { lines, file, from } => {
                    let source_lang = from.as_deref().or(lang).unwrap_or("zh-CN");
                    mod_i18n_cmd::i18n_parse(
                        &lines,
                        file.as_deref(),
                        source_lang,
                        &globals.resolve,
                        fmt,
                    )
                }
                I18nCommand::Name {
                    kind,
                    id,
                    name,
                    detailed,
                } => {
                    let target = lang.unwrap_or("zh-CN");
                    mod_i18n_cmd::i18n_name(
                        &kind,
                        &id,
                        name.as_deref(),
                        target,
                        detailed,
                        &globals.resolve,
                        fmt,
                    )
                }
            }
        }
        // -------------------------------------------------------------------
        // `pobr debug`
        // -------------------------------------------------------------------
        Command::Debug(args) => {
            let fmt = globals.output_format(args.fmt.format, args.fmt.plain_text);
            let endpoints = WeGameEndpoints::default();
            match args.command {
                DebugCommand::Wegame(wg) => match wg.command {
                    DebugWegameCommand::Leagues { server, mode } => {
                        wegame::debug_wegame_leagues(server, mode, globals.offline, &endpoints, fmt)
                    }
                    DebugWegameCommand::Build(b) => match b.command {
                        DebugWegameBuildCommand::List {
                            league,
                            server,
                            mode,
                            base_class,
                            ascendancy,
                            limit,
                            offset,
                        } => wegame::debug_wegame_build_list(
                            &WeGameBuildListOpts {
                                league: Some(league),
                                server,
                                mode,
                                base_class,
                                ascendancy,
                                limit,
                                offset,
                                offline: globals.offline,
                            },
                            &endpoints,
                            fmt,
                        ),
                        DebugWegameBuildCommand::Fetch {
                            url_or_share_code,
                            out,
                            use_pinned,
                            raw,
                            calc,
                        } => wegame::debug_wegame_build_fetch(
                            &WeGameFetchOpts {
                                url_or_code: url_or_share_code,
                                out,
                                raw_out: raw,
                                calc,
                                pin: use_pinned,
                                offline: globals.offline,
                                resolve_opts: globals.resolve,
                                lang: globals.lang,
                            },
                            &endpoints,
                            fmt,
                        ),
                    },
                },
            }
        }
        Command::Audit(args) => {
            let fmt = globals.output_format(args.fmt.format, args.fmt.plain_text);
            let build_source = globals.resolve_build_target(args.build)?;
            audit_cmd::run_audit(
                &AuditCmdOpts {
                    build_source,
                    overcap: args.overcap,
                    chaos_floor: args.chaos_floor,
                    hc: args.hc,
                    all_unmodelled: args.all_unmodelled,
                    overrides: args.overrides.into_overrides(false),
                    resolve_opts: globals.resolve,
                    lang: globals.lang,
                },
                fmt,
            )
        }
        Command::WhatIf(args) => {
            let fmt = globals.output_format(args.fmt.format, args.fmt.plain_text);
            let build_source = globals.resolve_build_target(args.mutation.build)?;
            what_if_cmd::run_what_if(
                &WhatIfOpts {
                    build_source,
                    equip: args.mutation.equip,
                    unequip: args.mutation.unequip,
                    borrow_from: args.mutation.borrow_from,
                    borrow_slots: args.mutation.borrow_slots,
                    alloc_nodes: args.mutation.alloc_nodes,
                    dealloc_nodes: args.mutation.dealloc_nodes,
                    level: args.mutation.level,
                    weapon_set: args.mutation.weapon_set,
                    gem_levels: args.mutation.gem_levels,
                    gem_qualities: args.mutation.gem_qualities,
                    gem_toggles: args.mutation.gem_toggles,
                    configs: args.mutation.set_configs,
                    custom_mods: args.mutation.custom_mods,
                    apply: args.apply,
                    out: args.out,
                    ack_coverage: args.ack_coverage,
                    autonomous: args.autonomous,
                    overrides: args.mutation.overrides.into_overrides(false),
                    resolve_opts: globals.resolve,
                    lang: globals.lang,
                },
                fmt,
            )
        }
        Command::Verify(args) => {
            let fmt = globals.output_format(args.fmt.format, args.fmt.plain_text);
            let build_source = globals.resolve_build_target(args.mutation.build)?;
            what_if_cmd::run_verify(
                WhatIfOpts {
                    build_source,
                    equip: args.mutation.equip,
                    unequip: args.mutation.unequip,
                    borrow_from: args.mutation.borrow_from,
                    borrow_slots: args.mutation.borrow_slots,
                    alloc_nodes: args.mutation.alloc_nodes,
                    dealloc_nodes: args.mutation.dealloc_nodes,
                    level: args.mutation.level,
                    weapon_set: args.mutation.weapon_set,
                    gem_levels: args.mutation.gem_levels,
                    gem_qualities: args.mutation.gem_qualities,
                    gem_toggles: args.mutation.gem_toggles,
                    configs: args.mutation.set_configs,
                    custom_mods: args.mutation.custom_mods,
                    apply: false,
                    out: None,
                    ack_coverage: None,
                    autonomous: true,
                    overrides: args.mutation.overrides.into_overrides(false),
                    resolve_opts: globals.resolve,
                    lang: globals.lang,
                },
                args.expect,
                &args.metric,
                args.tolerance,
                args.fail_on_mismatch,
                fmt,
            )
        }
        Command::Ablate(args) => {
            let fmt = globals.output_format(args.fmt.format, args.fmt.plain_text);
            let build_source = globals.resolve_build_target(args.build)?;
            what_if_cmd::run_ablate(
                &AblateCmdOpts {
                    build_source,
                    kind: args.kind,
                    metric: args.metric,
                    equip_slot: args.equip_slot,
                    top: args.top,
                    pairs: args.pairs,
                    max_singles: args.max_singles,
                    overrides: args.overrides.into_overrides(false),
                    resolve_opts: globals.resolve,
                    lang: globals.lang,
                },
                fmt,
            )
        }
        Command::Setup(args) => {
            let fmt = globals.output_format(args.fmt.format, args.fmt.plain_text);
            setup_cmd::run_setup(
                &SetupOpts {
                    workspace: args.workspace,
                    global: args.global,
                    all: args.all,
                    refresh_existing: args.refresh_existing,
                    hosts: args.clients,
                    dry_run: args.dry_run,
                },
                fmt,
            )
        }
        Command::Doctor(args) => {
            let fmt = globals.output_format(args.fmt.format, args.fmt.plain_text);
            doctor_cmd::run_doctor(&globals.resolve, globals.offline, fmt)
        }
        Command::Plan(args) => {
            let fmt = globals.output_format(args.fmt.format, args.fmt.plain_text);
            let question = args.question.join(" ");
            plan_cmd::run_plan_cmd(&question, fmt)
        }
        // -------------------------------------------------------------------
        // Legacy 7 subcommands (behavior preserved)
        // -------------------------------------------------------------------
        Command::Calculate(args) => {
            let (game, _) = globals.load_game_data()?;
            let locale = load_locale_from_game(lang, &game)?;
            let req = build_calculate_request(args)?;
            let out = pobr_cli::calculate_json_with_game_data(&req, &game, locale.as_ref())?;
            format_legacy_json(out, globals.compact)
        }
        Command::CalculateBuild(args) => {
            let as_text = (!args.breakdown.is_empty() || args.usage) && !globals.json;
            let detail = pobr_cli::BuildDetail {
                full_dps: args.full_dps,
                breakdown: args.breakdown.clone(),
                usage: args.usage,
            };
            let (game, data_path) = globals.load_game_data()?;
            let req = build_calc_build_request(args, data_path)?;
            let locale = load_locale_from_game(lang, &game)?;
            let mut report =
                pobr_cli::calculate_build_detailed_with_game_data(&req, &detail, &game)?;
            if let Some(locale) = &locale {
                locale.localize_build(&mut report);
            }
            let diag = &report.tree_version;
            if diag.unknown_node_count > 0 {
                eprintln!(
                    "warning: {} allocated passive node(s) not in the loaded tree (build treeVersion={}), \
                     their contribution was silently skipped: {:?}",
                    diag.unknown_node_count,
                    diag.build_tree_version.as_deref().unwrap_or("?"),
                    diag.unknown_nodes,
                );
            }
            for item in &report.missing_items {
                eprintln!(
                    "warning: could not read the item in {:?} ({}): {}; the result is calculated without it",
                    item.used_in, item.name, item.reason,
                );
            }
            if as_text {
                return Ok(pobr_cli::render_build_text(report));
            }
            if globals.compact {
                Ok(serde_json::to_string(&report)?)
            } else {
                Ok(serde_json::to_string_pretty(&report)?)
            }
        }
        Command::ParseMod(args) => {
            let (game, _) = globals.load_game_data()?;
            let locale = load_locale_from_game(lang, &game)?;
            let out = pobr_cli::parse_mod_json_with_game_data(&args.text, &game, locale.as_ref())?;
            format_legacy_json(out, globals.compact)
        }
        Command::ExplainMod(args) => {
            let (game, data_dir) = globals.load_game_data()?;
            let locale = load_locale_from_game(lang, &game)?;
            let locale = locale.as_ref();
            let has_build = globals.build.is_some() || args.build_file.is_some();
            if !has_build {
                return if globals.json || globals.compact {
                    let out = pobr_cli::explain_mod_json_with_game_data(&args.text, &game, locale)?;
                    format_legacy_json(out, globals.compact)
                } else {
                    Ok(pobr_cli::explain_mod_text_with_game_data(
                        &args.text, &game, locale,
                    )?)
                };
            }
            let build_code = read_text_source(globals.build, args.build_file)?;
            let req = pobr_cli::MarginalRequest {
                build_code,
                data_dir,
                enemy_level: args.enemy_level,
                enemy_tier: parse_enemy_tier(&args.enemy_tier)?,
                mode_effective: !args.panel,
                mod_texts: vec![args.text.clone()],
            };
            if globals.json || globals.compact {
                let out = pobr_cli::explain_mod_with_marginal_json_with_game_data(
                    &args.text, &req, &game, locale,
                )?;
                format_legacy_json(out, globals.compact)
            } else {
                Ok(pobr_cli::explain_mod_with_marginal_text_with_game_data(
                    &args.text, &req, &game, locale,
                )?)
            }
        }
        Command::ParseItem(args) => {
            let text = read_text_source(args.text, args.file)?;
            let out = if lang.is_none()
                && globals.resolve.data_dir.is_none()
                && globals.resolve.data_pack.is_none()
            {
                let _ = pobr_rules::ingest::item_text::parse_item_text(&text)
                    .map_err(pobr_cli::CliError::ItemText)?;
                let (game, _) = globals.load_game_data()?;
                pobr_cli::parse_item_json_with_game_data(&ParseItemRequest { text }, &game, None)?
            } else {
                let (game, _) = globals.load_game_data()?;
                let locale = load_locale_from_game(lang, &game)?;
                pobr_cli::parse_item_json_with_game_data(
                    &ParseItemRequest { text },
                    &game,
                    locale.as_ref(),
                )?
            };
            format_legacy_json(out, globals.compact)
        }
        Command::DecodeCode(args) => Ok(pobr_cli::decode_code(&args.code)?),
        Command::EncodeCode(args) => {
            let xml = read_text_source(args.text, args.file)?;
            Ok(pobr_cli::encode_code(&xml)?)
        }
    }
}

fn format_legacy_json(pretty: String, compact: bool) -> Result<String, CliFailure> {
    if !compact {
        return Ok(pretty);
    }
    let val: serde_json::Value = serde_json::from_str(&pretty)?;
    Ok(serde_json::to_string(&val)?)
}

fn build_calculate_request(args: CalculateArgs) -> Result<CalculateRequest, CliFailure> {
    let input = MinimalInput {
        base_life: args.base_life,
        base_mana: args.base_mana,
        base_fire_resistance: args.base_fire_resistance,
        base_cold_resistance: args.base_cold_resistance,
        base_lightning_resistance: args.base_lightning_resistance,
        base_accuracy: args.base_accuracy,
        enemy_evasion: args.enemy_evasion,
        base_hit_min: args.base_hit_min,
        base_hit_max: args.base_hit_max,
        base_action_rate: args.base_action_rate,
    };

    let mut modifier_texts = args.mods;
    if let Some(path) = args.mods_file {
        let contents = fs::read_to_string(&path)?;
        modifier_texts.extend(
            contents
                .lines()
                .map(str::trim)
                .filter(|line| !line.is_empty())
                .map(str::to_string),
        );
    }

    Ok(CalculateRequest {
        input,
        modifier_texts,
    })
}

fn build_calc_build_request(
    args: CalculateBuildArgs,
    data_dir: PathBuf,
) -> Result<CalculateBuildRequest, CliFailure> {
    let code = read_text_source(args.code, args.file)?;

    Ok(CalculateBuildRequest {
        code,
        data_dir,
        enemy_level: args.enemy_level,
        enemy_tier: parse_enemy_tier(&args.enemy_tier)?,
        mode_effective: !args.panel,
    })
}

fn parse_enemy_tier(tier: &str) -> Result<EnemyTier, CliFailure> {
    Ok(match tier.to_ascii_lowercase().as_str() {
        "none" => EnemyTier::None,
        "boss" => EnemyTier::Boss,
        "pinnacle" => EnemyTier::Pinnacle,
        "uber" => EnemyTier::Uber,
        other => {
            return Err(CliFailure::bad_request(format!(
                "unknown enemy tier: {other}"
            )));
        }
    })
}

fn read_text_source(text: Option<String>, file: Option<String>) -> Result<String, CliFailure> {
    if let Some(text) = text {
        return Ok(text);
    }
    if let Some(path) = file {
        return Ok(fs::read_to_string(&path)?);
    }
    let mut buf = String::new();
    std::io::stdin().read_to_string(&mut buf)?;
    Ok(buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clap_command_tree_has_no_conflicts() {
        Cli::command().debug_assert();
    }

    #[test]
    fn ordinary_commands_keep_their_existing_inputs() {
        for args in [
            vec!["pobr", "calculate"],
            vec!["pobr", "calculate-build"],
            vec!["pobr", "parse-mod", "+50 to maximum Life"],
            vec!["pobr", "explain-mod", "+50 to maximum Life"],
            vec!["pobr", "parse-item", "--text", "Rarity: Normal\nIron Ring"],
            vec!["pobr", "decode-code", "eJwPoBBuildCode"],
            vec!["pobr", "encode-code", "--text", "<PathOfBuilding/>"],
        ] {
            assert!(Cli::try_parse_from(&args).is_ok(), "{args:?}");
        }
        let cli = Cli::try_parse_from([
            "pobr",
            "calculate-build",
            "--file",
            "code.txt",
            "--full-dps",
            "--enemy-level",
            "80",
            "--data-dir",
            "/tmp/data",
            "--json",
        ])
        .expect("ordinary build compatibility options still parse");
        let Some(Command::CalculateBuild(args)) = cli.command else {
            panic!("calculate-build must keep its own command");
        };
        assert!(args.full_dps);
        assert_eq!(args.enemy_level, 80);
        assert_eq!(args.enemy_tier, "pinnacle");
        assert_eq!(args.file.as_deref(), Some("code.txt"));
        assert_eq!(
            cli.data_dir.as_deref(),
            Some(std::path::Path::new("/tmp/data"))
        );
        assert!(cli.json);
    }

    #[test]
    fn new_command_groups_and_global_flags_parse_cleanly() {
        for args in [
            vec!["pobr", "--lang", "zh-CN", "parse-mod", "+50 生命上限"],
            vec!["pobr", "--data-pack", "pack.json.gz", "data", "verify"],
            vec!["pobr", "--offline", "debug", "wegame", "leagues"],
            vec!["pobr", "debug", "wegame", "build", "list", "--offline"],
            vec![
                "pobr",
                "debug",
                "wegame",
                "build",
                "fetch",
                "AbCdEfGh12345678",
                "--calc",
                "-o",
                "out.pobr.json",
                "--raw",
                "raw.json",
            ],
            vec![
                "pobr",
                "build",
                "patch",
                "-b",
                "a.pobr.json",
                r#"{"op":"config_input","key":"enemyIsBoss","value":"Pinnacle"}"#,
                "--dry-run",
            ],
            vec![
                "pobr",
                "build",
                "set-character",
                "-b",
                "a.pobr.json",
                "--level",
                "95",
                "--class",
                "Ranger",
                "--ascendancy",
                "Deadeye",
            ],
            vec!["pobr", "build", "loadout", "list", "-b", "a.pobr.json"],
            vec![
                "pobr",
                "calc",
                "run",
                "-b",
                "a.pobr.json",
                "--full-dps",
                "--skill",
                "0",
                "--part",
                "1",
                "--config",
                "usePowerCharges=true",
            ],
            vec![
                "pobr",
                "calc",
                "breakdown",
                "-b",
                "a.pobr.json",
                "--stat",
                "TotalDPS",
            ],
            vec!["pobr", "calc", "descriptors", "--search", "DPS"],
            vec!["pobr", "calc", "attribution", "-b", "a.pobr.json"],
            vec![
                "pobr",
                "calc",
                "usage",
                "-b",
                "a.pobr.json",
                "--only-issues",
            ],
            vec!["pobr", "calc", "skills", "-b", "a.pobr.json"],
            vec!["pobr", "calc", "minimal", "--base-life", "1000"],
            vec!["pobr", "tree", "show", "-b", "a.pobr.json", "--csv"],
            vec!["pobr", "tree", "search", "Lightning", "--limit", "10"],
            vec![
                "pobr",
                "tree",
                "preview",
                "-b",
                "a.pobr.json",
                "--add",
                "10,20",
            ],
            vec![
                "pobr",
                "tree",
                "allocate",
                "-b",
                "a.pobr.json",
                "10",
                "--force",
            ],
            vec!["pobr", "tree", "deallocate", "-b", "a.pobr.json", "10"],
            vec!["pobr", "tree", "set-attr", "-b", "a.pobr.json", "10", "dex"],
            vec!["pobr", "tree", "connectivity", "-b", "a.pobr.json"],
            vec!["pobr", "tree", "jewel", "list", "-b", "a.pobr.json"],
            vec![
                "pobr",
                "tree",
                "power",
                "-b",
                "a.pobr.json",
                "--metric",
                "dps",
            ],
            vec!["pobr", "item", "list", "-b", "a.pobr.json"],
            vec!["pobr", "item", "get", "weapon1", "-b", "a.pobr.json"],
            vec!["pobr", "item", "equip", "ring1", "-", "-b", "a.pobr.json"],
            vec!["pobr", "item", "unequip", "ring1", "-b", "a.pobr.json"],
            vec!["pobr", "item", "flask", "list", "-b", "a.pobr.json"],
            vec!["pobr", "item", "parse", "-"],
            vec!["pobr", "item", "classify", "-"],
            vec!["pobr", "item", "normalize", "-"],
            vec![
                "pobr",
                "item",
                "augment-info",
                "weapon1",
                "-b",
                "a.pobr.json",
            ],
            vec!["pobr", "item", "runes", "--search", "Iron"],
            vec![
                "pobr",
                "item",
                "reforge-runes",
                "weapon1",
                "Iron Rune",
                "-b",
                "a.pobr.json",
            ],
            vec!["pobr", "item", "unique", "list", "--search", "Headhunter"],
            vec!["pobr", "item", "unique", "draft", "Headhunter"],
            vec!["pobr", "item", "import-trade", "-"],
            vec!["pobr", "skill", "list", "-b", "a.pobr.json"],
            vec![
                "pobr",
                "skill",
                "add-group",
                "-b",
                "a.pobr.json",
                "--gem",
                "Ice Shot",
            ],
            vec![
                "pobr",
                "skill",
                "gem",
                "add",
                "-b",
                "a.pobr.json",
                "--group",
                "0",
                "--name",
                "Ice Shot",
            ],
            vec!["pobr", "skill", "compatible", "--gems", "IceShotPlayer"],
            vec!["pobr", "config", "list", "--search", "Charge"],
            vec![
                "pobr",
                "config",
                "set",
                "-b",
                "a.pobr.json",
                "usePowerCharges",
                "true",
            ],
            vec!["pobr", "config", "custom-mod", "list", "-b", "a.pobr.json"],
            vec!["pobr", "config", "party", "list", "-b", "a.pobr.json"],
            vec![
                "pobr",
                "optimize",
                "variants",
                "-b",
                "a.pobr.json",
                "--mod",
                "+50 to maximum Life",
            ],
            vec![
                "pobr",
                "optimize",
                "supports",
                "-b",
                "a.pobr.json",
                "--objective",
                "dps",
                "--limit",
                "10",
            ],
            vec![
                "pobr",
                "optimize",
                "supports",
                "-b",
                "a.pobr.json",
                "--compare",
                "Admixture",
            ],
            vec![
                "pobr",
                "optimize",
                "passives",
                "-b",
                "a.pobr.json",
                "--points",
                "3",
                "--refund",
            ],
            vec![
                "pobr",
                "optimize",
                "jewel-passives",
                "-b",
                "a.pobr.json",
                "--file",
                "jewels.json",
                "--points",
                "3",
            ],
            vec![
                "pobr",
                "optimize",
                "equipment",
                "-b",
                "a.pobr.json",
                "--file",
                "items.json",
                "--limit",
                "10",
            ],
            vec![
                "pobr",
                "optimize",
                "gems",
                "-b",
                "a.pobr.json",
                "--objective",
                "dps",
            ],
            vec![
                "pobr",
                "optimize",
                "affixes",
                "-b",
                "a.pobr.json",
                "--slot",
                "ring1",
            ],
            vec![
                "pobr",
                "optimize",
                "priority",
                "-b",
                "a.pobr.json",
                "--objective",
                "balanced",
            ],
            vec![
                "pobr",
                "trade",
                "weights",
                "-b",
                "a.pobr.json",
                "--slot",
                "ring1",
            ],
            vec![
                "pobr",
                "trade",
                "score",
                "-b",
                "a.pobr.json",
                "--slot",
                "ring1",
                "items.txt",
            ],
            vec![
                "pobr",
                "trade",
                "url",
                "-b",
                "a.pobr.json",
                "--slot",
                "ring1",
                "--realm",
                "intl",
            ],
            vec![
                "pobr",
                "trade",
                "url",
                "--gem",
                "Ice Shot",
                "--level",
                "20",
                "--quality",
                "20",
                "--realm",
                "cn",
            ],
            vec!["pobr", "item", "fit", "ring.txt", "-b", "a.pobr.json"],
            vec![
                "pobr",
                "item",
                "craft-base",
                "Iron Ring",
                "--rarity",
                "RARE",
                "--ilvl",
                "82",
            ],
            vec![
                "pobr",
                "item",
                "edit-lines",
                "ring1",
                "-b",
                "a.pobr.json",
                "--set",
                "5=+80 to maximum Life",
                "--dry-run",
            ],
            vec![
                "pobr",
                "calc",
                "compare",
                "a.pobr.json",
                "b.pobr.json",
                "--basis",
                "a",
            ],
            vec!["pobr", "config", "list", "-b", "a.pobr.json", "--relevant"],
            vec![
                "pobr", "catalog", "gems", "--search", "Ice", "--limit", "10",
            ],
            vec!["pobr", "catalog", "uniques", "--limit", "5"],
            vec!["pobr", "catalog", "runes", "--limit", "5"],
            vec!["pobr", "catalog", "bases", "--jewels"],
            vec!["pobr", "catalog", "crafting", "--kind", "bases"],
            vec!["pobr", "catalog", "minions"],
            vec!["pobr", "catalog", "display-stats"],
            vec!["pobr", "catalog", "classes"],
            vec!["pobr", "catalog", "enemies"],
            vec!["pobr", "catalog", "gem-descriptions"],
            vec!["pobr", "catalog", "trade", "--section", "mods"],
            vec!["pobr", "mod", "parse", "+50 to maximum Life"],
            vec!["pobr", "mod", "explain", "+50 to maximum Life"],
            vec!["pobr", "i18n", "translate", "+50 to maximum Life"],
            vec!["pobr", "i18n", "parse", "+50 生命上限"],
            vec![
                "pobr",
                "i18n",
                "name",
                "base_item",
                "Metadata/Items/Rings/Ring1",
            ],
        ] {
            assert!(
                Cli::try_parse_from(&args).is_ok(),
                "failed to parse {args:?}: {:?}",
                Cli::try_parse_from(&args).err()
            );
        }
    }

    #[test]
    fn help_text_never_mentions_mcp_or_pobr_cli() {
        fn check_cmd(cmd: &clap::Command, path: &str) {
            let mut copy = cmd.clone();
            let help = copy.render_long_help().to_string();
            assert!(
                !help.contains("pobr-cli"),
                "help for `{path}` must say `pobr`, never `pobr-cli`:\n{help}"
            );
            assert!(
                !help.to_ascii_lowercase().contains("mcp"),
                "help for `{path}` must never mention MCP:\n{help}"
            );
            for sub in cmd.get_subcommands() {
                check_cmd(sub, &format!("{path} {}", sub.get_name()));
            }
        }
        check_cmd(&Cli::command(), "pobr");
    }

    /// Splits a single shell command snippet (no redirections) into argv tokens.
    fn split_shell_words(cmd: &str) -> Vec<String> {
        let mut out = Vec::new();
        let mut cur = String::new();
        let mut quote: Option<char> = None;
        let mut chars = cmd.chars().peekable();
        while let Some(ch) = chars.next() {
            match quote {
                Some(q) if ch == q => quote = None,
                Some('\\') => unreachable!(),
                Some(_) => {
                    if ch == '\\'
                        && let Some(&nxt) = chars.peek()
                    {
                        cur.push(nxt);
                        chars.next();
                    } else {
                        cur.push(ch);
                    }
                }
                None if ch == '\'' || ch == '"' => quote = Some(ch),
                None if ch.is_whitespace() => {
                    if !cur.is_empty() {
                        out.push(std::mem::take(&mut cur));
                    }
                }
                None if ch == '#' && cur.is_empty() => break,
                None if ch == '>' && cur.is_empty() => break,
                None => cur.push(ch),
            }
        }
        if !cur.is_empty() {
            out.push(cur);
        }
        out
    }

    #[test]
    fn every_pobr_command_example_in_skill_docs_parses_with_clap() {
        let mut docs: Vec<(&str, String)> = vec![("overview", skills::render_skill(None).unwrap())];
        for topic in skills::TOPICS {
            docs.push((topic.name, topic.content.to_string()));
        }

        let mut checked = 0usize;
        for (doc_name, content) in docs {
            let mut in_sh = false;
            let mut continued = String::new();
            for raw_line in content.lines() {
                let line = raw_line.trim();
                if line.starts_with("```") {
                    if line == "```sh" || line == "```bash" {
                        in_sh = true;
                        continued.clear();
                    } else {
                        in_sh = false;
                        continued.clear();
                    }
                    continue;
                }
                if !in_sh || line.is_empty() || line.starts_with('#') {
                    continue;
                }
                if let Some(prefix) = line.strip_suffix('\\') {
                    continued.push_str(prefix.trim_end());
                    continued.push(' ');
                    continue;
                }
                let full_line = if continued.is_empty() {
                    line.to_string()
                } else {
                    continued.push_str(line);
                    std::mem::take(&mut continued)
                };

                // Split pipeline segments (`|`) and test every segment starting with `pobr `.
                for segment in full_line.split('|') {
                    let seg = segment.trim();
                    if !seg.starts_with("pobr ") && seg != "pobr" {
                        continue;
                    }
                    let tokens = split_shell_words(seg);
                    if tokens.first().map(String::as_str) != Some("pobr") {
                        continue;
                    }
                    let res = Cli::try_parse_from(&tokens);
                    assert!(
                        res.is_ok(),
                        "skill doc `{doc_name}` contains unparseable command `{seg}` -> tokens {tokens:?}: {:?}",
                        res.err()
                    );
                    checked += 1;
                }
            }
        }
        assert!(
            checked >= 40,
            "expected at least 40 skill command examples verified, found {checked}"
        );
    }
}
