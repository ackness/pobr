//! `pobr`: Path of Exile 2 build calculator, inspector, and workspace CLI.
//!
//! `main` only glues together CLI argument parsing, I/O, formatting, and exit codes.
//! All domain logic lives in the `pobr_cli` library modules for direct unit testing.

use std::fs;
use std::io::{IsTerminal, Read};
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Args, CommandFactory, Parser, Subcommand};
use pobr_calc::calc::MinimalInput;
use pobr_cli::build_cmd::{
    BuildExportOpts, BuildImportOpts, BuildNewOpts, BuildNotesOpts, ExportFormat, WorkspaceOp,
    WorkspaceOpts,
};
use pobr_cli::data_cmd;
use pobr_cli::error::{CliFailure, EXIT_BAD_REQUEST};
use pobr_cli::output::{OutputFormat, OutputFormatArg};
use pobr_cli::{CalculateBuildRequest, CalculateRequest, ParseItemRequest, skills};
use pobr_data::monster::EnemyTier;
use pobr_gamedata::{GameData, ResolveOptions, resolve_data_location};

#[derive(Debug, Parser)]
#[command(
    name = "pobr",
    about = "Path of Building in Rust — PoE2 build calculator CLI",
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

    /// Read mod and item lines written in this language, and show the output's
    /// mod lines and item names in it (e.g. zh-CN). One of the data pack's
    /// locales, or en-US. Numbers, ids and calculation are the same in every language.
    #[arg(long, global = true, value_name = "LOCALE")]
    lang: Option<String>,

    /// Output format for `data` and `build` commands (auto: CSV for tables, concise
    /// key-value for summaries; csv, json, or text to override).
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

    /// Emit concise plain-text output on `data` and `build` commands.
    #[arg(long)]
    text: bool,

    /// Build target (`.pobr.json`, workspace file, share code, or `-` for stdin).
    /// Falls back to the `POBR_BUILD` environment variable on `build` commands.
    #[arg(short = 'b', long, global = true, value_name = "TARGET")]
    build: Option<String>,

    #[command(subcommand)]
    command: Option<Command>,
}

/// Output format override flags for `data` and non-export `build` subcommands.
/// Defined per-subtree so legacy `parse-item --text <STR>` / `encode-code --text <XML>`
/// and `build export --format <code|pobr|build-file>` keep their exact flags without conflict.
#[derive(Debug, Clone, Copy, Default, Args)]
struct SubFormatArgs {
    /// Output format (`auto`, `csv`, `json`, `text`).
    #[arg(long, global = true, value_enum, value_name = "FORMAT")]
    format: Option<OutputFormatArg>,
    /// Emit concise plain-text summary output.
    #[arg(long, global = true)]
    text: bool,
}

#[derive(Debug, Clone, Copy, Default, Args)]
struct TextFlagArgs {
    /// Emit concise plain-text output.
    #[arg(long)]
    text: bool,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Inspect, locate, and verify game data snapshots and `--data-pack` archives.
    Data(DataArgs),
    /// Create, import, export, inspect, and organize `.pobr.json` builds and workspaces.
    Build(BuildArgs),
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
    /// Read or update build notes (preserves per-entity annotations).
    Notes(BuildNotesArgs),
    /// Manage multi-build / multi-stage `BuildWorkspace` JSON files.
    Workspace(WorkspaceArgs),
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
    /// Validate without writing to disk.
    #[arg(long)]
    dry_run: bool,
}

#[derive(Debug, Args)]
struct BuildImportArgs {
    #[command(flatten)]
    fmt: SubFormatArgs,
    /// Source file path, inline PoB2 share code, inline JSON, or `-` for stdin.
    source: Option<String>,
    /// Write resulting `.pobr.json` atomically to this path instead of printing to stdout.
    #[arg(short = 'o', long = "out", value_name = "PATH")]
    out: Option<PathBuf>,
    /// Validate and decode without writing to disk.
    #[arg(long)]
    dry_run: bool,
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
        /// Write updated workspace to this path instead of updating in place.
        #[arg(short = 'o', long = "out", value_name = "PATH")]
        out: Option<PathBuf>,
        /// Preview without writing to disk.
        #[arg(long)]
        dry_run: bool,
    },
    /// Add a new build to the workspace and select it.
    Add {
        /// Name for the new build.
        #[arg(long, default_value = "")]
        name: String,
        /// Optional `.pobr.json` file to import into the new build.
        #[arg(long, value_name = "PATH")]
        from: Option<String>,
        /// Class name when creating a blank build (defaults to active build's class).
        #[arg(long = "class", value_name = "NAME")]
        class_name: Option<String>,
        /// Ascendancy name when creating a blank build.
        #[arg(long = "ascendancy", value_name = "NAME")]
        ascendancy_name: Option<String>,
        /// Level when creating a blank build.
        #[arg(long, default_value_t = 1)]
        level: u32,
        /// Write updated workspace to this path instead of updating in place.
        #[arg(short = 'o', long = "out", value_name = "PATH")]
        out: Option<PathBuf>,
        /// Preview without writing to disk.
        #[arg(long)]
        dry_run: bool,
    },
    /// Duplicate a build (or with `--stage`, duplicate the active stage).
    Dup {
        /// Build ID or name to duplicate (defaults to active build).
        target: Option<String>,
        /// Name for the duplicated build or stage.
        #[arg(long, value_name = "NAME")]
        name: String,
        /// Duplicate the active stage of the target build instead of the whole build.
        #[arg(long)]
        stage: bool,
        /// Write updated workspace to this path instead of updating in place.
        #[arg(short = 'o', long = "out", value_name = "PATH")]
        out: Option<PathBuf>,
        /// Preview without writing to disk.
        #[arg(long)]
        dry_run: bool,
    },
    /// Rename a build (or with `--stage [STAGE]`, rename a stage).
    Rename {
        /// Build ID or name (defaults to active build).
        target: Option<String>,
        /// New name.
        #[arg(long, value_name = "NAME")]
        name: String,
        /// Rename a stage instead of a build (omit value for the active stage).
        #[arg(long, num_args = 0..=1, default_missing_value = "", value_name = "STAGE")]
        stage: Option<String>,
        /// Write updated workspace to this path instead of updating in place.
        #[arg(short = 'o', long = "out", value_name = "PATH")]
        out: Option<PathBuf>,
        /// Preview without writing to disk.
        #[arg(long)]
        dry_run: bool,
    },
    /// Remove a build (or with `--stage [STAGE]`, remove a stage).
    Rm {
        /// Build ID or name (defaults to active build).
        target: Option<String>,
        /// Remove a stage instead of a build (omit value for the active stage).
        #[arg(long, num_args = 0..=1, default_missing_value = "", value_name = "STAGE")]
        stage: Option<String>,
        /// Write updated workspace to this path instead of updating in place.
        #[arg(short = 'o', long = "out", value_name = "PATH")]
        out: Option<PathBuf>,
        /// Preview without writing to disk.
        #[arg(long)]
        dry_run: bool,
    },
}

// ---------------------------------------------------------------------------
// Legacy 7 subcommands (100% backward compatible)
// ---------------------------------------------------------------------------

#[derive(Debug, Args)]
struct CalculateArgs {
    /// Base life.
    #[arg(long, default_value_t = 0.0)]
    base_life: f64,
    /// Base mana.
    #[arg(long, default_value_t = 0.0)]
    base_mana: f64,
    /// Base fire resistance.
    #[arg(long, default_value_t = 0.0)]
    base_fire_resistance: f64,
    /// Base cold resistance.
    #[arg(long, default_value_t = 0.0)]
    base_cold_resistance: f64,
    /// Base lightning resistance.
    #[arg(long, default_value_t = 0.0)]
    base_lightning_resistance: f64,
    /// Base accuracy.
    #[arg(long, default_value_t = 0.0)]
    base_accuracy: f64,
    /// The enemy's evasion.
    #[arg(long, default_value_t = 0.0)]
    enemy_evasion: f64,
    /// Minimum base hit damage.
    #[arg(long, default_value_t = 0.0)]
    base_hit_min: f64,
    /// Maximum base hit damage.
    #[arg(long, default_value_t = 0.0)]
    base_hit_max: f64,
    /// Base action rate, in actions per second.
    #[arg(long, default_value_t = 0.0)]
    base_action_rate: f64,
    /// A mod line, given inline. Repeatable.
    #[arg(long = "mod", value_name = "TEXT")]
    mods: Vec<String>,
    /// Read mod lines from a file, one per line. Merged with any --mod values.
    #[arg(long)]
    mods_file: Option<String>,
}

#[derive(Debug, Args)]
struct CalculateBuildArgs {
    /// Evaluate every skill marked for Full DPS (additional calculation work).
    #[arg(long)]
    full_dps: bool,
    /// The build code, given inline. Use this or --file; with neither, reads stdin.
    code: Option<String>,
    /// Read the build code from a file.
    #[arg(long)]
    file: Option<String>,
    /// Enemy level. 0 means match the character's level.
    #[arg(long, default_value_t = 0)]
    enemy_level: u32,
    /// Enemy tier: none, boss, pinnacle or uber.
    #[arg(long, default_value = "pinnacle")]
    enemy_tier: String,
    /// Report panel numbers, which ignore enemy interaction. Defaults to effective DPS.
    #[arg(long, default_value_t = false)]
    panel: bool,
    /// Break these stats down: comma-separated display stat ids (TotalDPS,Life),
    /// `all` for the panel's set, or modifier names. Prints the steps of each and
    /// the modifier lines it reads as text, unless --json is given.
    #[arg(long, value_delimiter = ',', value_name = "STATS")]
    breakdown: Vec<String>,
    /// Report what the calculation did with each of the build's lines: applied
    /// (and the stats each reaches), left out and why, never read, or not
    /// parsed, with the item, node or config holding it. As text, the lines not
    /// fully used; with --json, every line.
    #[arg(long)]
    usage: bool,
}

#[derive(Debug, Args)]
struct ParseModArgs {
    /// The mod line to parse.
    text: String,
}

#[derive(Debug, Args)]
struct ExplainModArgs {
    /// The mod line to break down.
    text: String,
    /// Read the build code from a file instead of --build.
    #[arg(long)]
    build_file: Option<String>,
    /// Enemy level for the marginal calc. 0 means match the character's level.
    #[arg(long, default_value_t = 0)]
    enemy_level: u32,
    /// Enemy tier for the marginal calc: none, boss, pinnacle or uber.
    #[arg(long, default_value = "pinnacle")]
    enemy_tier: String,
    /// Use panel numbers for the marginal calc. Defaults to effective DPS.
    #[arg(long, default_value_t = false)]
    panel: bool,
}

#[derive(Debug, Args)]
struct ParseItemArgs {
    /// The raw item text, given inline.
    #[arg(long)]
    text: Option<String>,
    /// Read the raw item text from a file.
    #[arg(long)]
    file: Option<String>,
}

#[derive(Debug, Args)]
struct CodeArgs {
    /// The build code to decode.
    code: String,
}

#[derive(Debug, Args)]
struct TextSourceArgs {
    /// The text, given inline.
    #[arg(long)]
    text: Option<String>,
    /// Read the text from a file.
    #[arg(long)]
    file: Option<String>,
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
            "--data-dir" | "--data-pack" | "--lang" | "--format" | "-b" | "--build"
        ) {
            skip_next = true;
            continue;
        }
        if arg.starts_with('-') {
            continue;
        }
        return matches!(arg.as_str(), "data" | "build");
    }
    false
}

fn main() -> ExitCode {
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
        if cli.json || cli.compact {
            let failure =
                CliFailure::bad_request("missing subcommand (run `pobr --help` or `pobr --skill`)");
            eprintln!("{}", failure.to_json_string());
        } else {
            let _ = Cli::command().print_help();
            println!();
        }
        return ExitCode::from(EXIT_BAD_REQUEST);
    };

    let json_errors = matches!(command, Command::Data(_) | Command::Build(_))
        || cli.json
        || cli.compact
        || matches!(cli.format, Some(OutputFormatArg::Json));

    let is_tty = std::io::stdout().is_terminal();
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
            text: cli.text,
            build: cli.build,
            is_tty,
        },
    ) {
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
    if output.is_empty() {
        return;
    }
    if output.ends_with('\n') {
        print!("{output}");
    } else {
        println!("{output}");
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

    fn resolve_build_target(&self, positional: Option<String>) -> Result<String, CliFailure> {
        if let Some(pos) = positional {
            return Ok(pos);
        }
        if let Some(flag) = &self.build {
            return Ok(flag.clone());
        }
        if let Ok(env_val) = std::env::var("POBR_BUILD")
            && !env_val.trim().is_empty()
        {
            return Ok(env_val);
        }
        Err(CliFailure::bad_request(
            "missing build target; pass a path, `-b/--build <TARGET>`, `-` for stdin, or set POBR_BUILD",
        ))
    }

    fn load_game_data(&self) -> Result<(GameData, PathBuf), CliFailure> {
        let resolved = resolve_data_location(&self.resolve)?;
        let path = resolved.path().to_path_buf();
        let game = resolved.load()?;
        Ok((game, path))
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
        Command::Data(args) => {
            let fmt = globals.output_format(args.fmt.format, args.fmt.text);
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
        Command::Build(args) => match args.command {
            BuildCommand::New(a) => {
                let fmt = globals.output_format(a.fmt.format, a.fmt.text);
                pobr_cli::build_cmd::build_new(
                    &BuildNewOpts {
                        class_name: a.class_name,
                        ascendancy_name: a.ascendancy_name,
                        level: a.level,
                        notes: a.notes,
                        out: a.out,
                        dry_run: a.dry_run,
                        resolve_opts: globals.resolve,
                    },
                    fmt,
                    globals.is_tty,
                )
            }
            BuildCommand::Import(a) => {
                let fmt = globals.output_format(a.fmt.format, a.fmt.text);
                let source = match a.source.or_else(|| globals.build.clone()) {
                    Some(src) => src,
                    None if !std::io::stdin().is_terminal() => "-".to_string(),
                    None => {
                        return Err(CliFailure::bad_request(
                            "missing build source; pass a file path, share code, or `-` for stdin",
                        ));
                    }
                };
                pobr_cli::build_cmd::build_import(
                    &BuildImportOpts {
                        source,
                        out: a.out,
                        dry_run: a.dry_run,
                        resolve_opts: globals.resolve,
                        lang: globals.lang,
                    },
                    fmt,
                    globals.is_tty,
                )
            }
            BuildCommand::Export(a) => {
                let fmt = globals.output_format(None, a.text_flag.text);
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
                let fmt = globals.output_format(a.fmt.format, a.fmt.text);
                let build_source = globals.resolve_build_target(a.source)?;
                pobr_cli::build_cmd::build_show(&build_source, a.full, fmt, globals.is_tty)
            }
            BuildCommand::Notes(a) => {
                let fmt = globals.output_format(a.fmt.format, a.fmt.text);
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
            BuildCommand::Workspace(w) => {
                let fmt = globals.output_format(w.fmt.format, w.fmt.text);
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
                // Preserve structural validation before touching game data.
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
    fn lang_and_global_flags_parse_before_and_after_subcommands() {
        for args in [
            vec!["pobr", "--lang", "zh-CN", "parse-mod", "+50 生命上限"],
            vec!["pobr", "parse-mod", "+50 生命上限", "--lang", "zh-CN"],
            vec![
                "pobr",
                "calculate-build",
                "--file",
                "code.txt",
                "--lang",
                "zh-CN",
            ],
            vec!["pobr", "--data-pack", "pack.json.gz", "data", "verify"],
            vec!["pobr", "data", "verify", "--data-pack", "pack.json.gz"],
            vec!["pobr", "--format", "csv", "data", "locales"],
            vec!["pobr", "data", "locales", "--format", "csv"],
            vec!["pobr", "data", "locales", "--csv"],
            vec!["pobr", "data", "info", "--json"],
            vec!["pobr", "--text", "data", "info"],
            vec!["pobr", "data", "info", "--text"],
            vec![
                "pobr",
                "build",
                "export",
                "-b",
                "a.pobr.json",
                "--format",
                "code",
            ],
            vec![
                "pobr",
                "--json",
                "build",
                "export",
                "-b",
                "a.pobr.json",
                "--format",
                "code",
            ],
            vec![
                "pobr",
                "build",
                "export",
                "-b",
                "a.pobr.json",
                "--format",
                "build-file",
                "--json",
            ],
            vec![
                "pobr",
                "build",
                "workspace",
                "list",
                "-b",
                "ws.json",
                "--csv",
            ],
            vec![
                "pobr",
                "build",
                "workspace",
                "select",
                "-b",
                "ws.json",
                "Starter",
            ],
            vec![
                "pobr",
                "build",
                "workspace",
                "rename",
                "-b",
                "ws.json",
                "--stage",
                "--name",
                "Act 10",
            ],
            vec![
                "pobr",
                "build",
                "workspace",
                "rm",
                "-b",
                "ws.json",
                "b1",
                "--stage",
                "s1",
            ],
        ] {
            assert!(
                Cli::try_parse_from(&args).is_ok(),
                "failed to parse {args:?}"
            );
        }

        // --data-dir and --data-pack conflict cleanly
        assert!(
            Cli::try_parse_from([
                "pobr",
                "--data-dir",
                "a",
                "--data-pack",
                "b",
                "data",
                "info"
            ])
            .is_err()
        );
    }

    #[test]
    fn skill_flag_parses_with_and_without_topic_including_subcommand_names() {
        let bare = Cli::try_parse_from(["pobr", "--skill"]).unwrap();
        assert_eq!(bare.skill.as_deref(), Some(""));
        assert!(bare.command.is_none());

        for topic in ["list", "data", "build", "calc", "schemas"] {
            let cli = Cli::try_parse_from(["pobr", "--skill", topic]).unwrap();
            assert_eq!(cli.skill.as_deref(), Some(topic));
            assert!(cli.command.is_none());

            let eq = Cli::try_parse_from(["pobr", &format!("--skill={topic}")]).unwrap();
            assert_eq!(eq.skill.as_deref(), Some(topic));
            assert!(eq.command.is_none());
        }
    }
}
