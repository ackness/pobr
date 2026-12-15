//! `pobr-parity`: offline PoB2 parity comparison, diagnostics, and L2 snapshot CLI.

use std::fs;
use std::io::Read;
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Args, Parser, Subcommand};
use pobr_data::monster::EnemyTier;
use pobr_parity::calculate::{
    BuildDetail, CalculateBuildRequest, calculate_build_detailed, render_breakdowns,
};
use pobr_parity::snapshot::{SnapshotMode, SnapshotOptions, run_snapshot};

#[derive(Debug, Parser)]
#[command(
    name = "pobr-parity",
    about = "Path of Building in Rust — offline PoB2 parity, diagnostics, and snapshot CLI",
    version
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Run a full build calc with PoB2 reference comparison, --reference-basis,
    /// breakdowns (with PoB2 keys/reference), and --usage (with beyond_pob2).
    CalculateBuild(CalculateBuildArgs),
    /// Show one build's import losses, reference differences, and dropped inputs.
    Diagnose(DiagnoseArgs),
    /// Compare builds against the reference values their build codes carry.
    Accuracy(AccuracyArgs),
    /// Report or record the L2 native output snapshot.
    Snapshot(SnapshotArgs),
    /// Print the offline DisplayStatId -> PoB2 key mapping table.
    PobKeys(PobKeysArgs),
    /// Validate modifier rule overlays and run source-wide parser audits.
    ModAudit(ModAuditArgs),
}

#[derive(Debug, Args)]
struct CalculateBuildArgs {
    /// Compare active charm Guard and initial Guard from selected flasks (PoB2 0.26).
    #[arg(long)]
    fresh_guard: bool,
    /// Evaluate every skill marked for Full DPS.
    #[arg(long)]
    full_dps: bool,
    /// The build code, given inline. Use this or --file; with neither, reads stdin.
    code: Option<String>,
    /// Read the build code from a file.
    #[arg(long)]
    file: Option<String>,
    /// Version data directory. Defaults to `data/CURRENT`.
    #[arg(long)]
    data_dir: Option<String>,
    /// Enemy level. 0 means match the character's level.
    #[arg(long, default_value_t = 0)]
    enemy_level: u32,
    /// Enemy tier: none, boss, pinnacle or uber.
    #[arg(long, default_value = "pinnacle")]
    enemy_tier: String,
    /// Report panel numbers instead of effective DPS.
    #[arg(long, default_value_t = false)]
    panel: bool,
    /// Break these stats down: comma-separated display stat ids, `all`, or modifier names.
    #[arg(long, value_delimiter = ',', value_name = "STATS")]
    breakdown: Vec<String>,
    /// With --breakdown or --usage, print the JSON report instead of text.
    #[arg(long)]
    json: bool,
    /// Calculate on the build code's reference basis (prune exporter-absent rules and
    /// turn off models the reference exporter lacks).
    #[arg(long)]
    reference_basis: bool,
    /// Report line usage and (when comparing against reference stats) beyond_pob2 rule impacts.
    #[arg(long)]
    usage: bool,
}

#[derive(Debug, Args)]
struct DiagnoseArgs {
    /// Build directory, code file, or committed build name fragment.
    target: String,
    /// Version data directory. Defaults to `data/CURRENT`.
    #[arg(long)]
    data_dir: Option<String>,
}

#[derive(Debug, Args)]
struct AccuracyArgs {
    /// Compare active charm Guard and initial Guard from selected flasks (PoB2 0.26).
    #[arg(long)]
    fresh_guard: bool,
    /// Directory of `*/code.txt` builds. Omit for totals across the current corpus.
    dir: Option<PathBuf>,
    /// Version data directory. Defaults to `data/CURRENT`.
    #[arg(long)]
    data_dir: Option<String>,
    /// Skip per-rule beyond_pob2 impact isolation.
    #[arg(long)]
    no_impact: bool,
}

#[derive(Debug, Args)]
struct SnapshotArgs {
    #[command(subcommand)]
    mode: SnapshotSubcommand,
    /// Override committed snapshot path (also honors POBR_OUTPUT_SNAPSHOT).
    #[arg(long, global = true)]
    snapshot: Option<PathBuf>,
    /// Override data lock path (also honors POBR_SNAPSHOT_LOCK).
    #[arg(long, global = true)]
    lock: Option<PathBuf>,
    /// Write `pobr-output-diff/v1` JSON report here (also honors POBR_SNAPSHOT_REPORT).
    #[arg(long, global = true)]
    report: Option<PathBuf>,
    /// Previous data directory for fact-diff root-cause grouping (also honors POBR_SNAPSHOT_BASELINE_DATA).
    #[arg(long, global = true)]
    baseline_data: Option<PathBuf>,
    /// Write candidate snapshot here in report mode (also honors POBR_MIGRATION_SNAPSHOT).
    #[arg(long, global = true)]
    migration_snapshot: Option<PathBuf>,
}

#[derive(Debug, Subcommand)]
enum SnapshotSubcommand {
    /// Compare current native outputs against the committed snapshot.
    Report,
    /// Re-record the committed snapshot with current native outputs.
    Record,
}

#[derive(Debug, Args)]
struct PobKeysArgs {
    /// Emit JSON map (`{ "StatId": "PoBKey", ... }`).
    #[arg(long)]
    json: bool,
    /// Include dynamic utility (Flask/Charm) stats instead of static sidebar catalog only.
    #[arg(long)]
    all: bool,
}

#[derive(Debug, Args)]
struct ModAuditArgs {
    /// Version data directory (e.g. `data/<version>`). Defaults to `data/CURRENT`.
    #[arg(long)]
    data: Option<PathBuf>,
    /// Only validate overlay JSON (deserialize + unknown fields + compile).
    #[arg(long)]
    check: bool,
    /// Run source-wide parser audit and write JSON report here.
    #[arg(long)]
    audit: Option<PathBuf>,
    /// Export source-wide sample lines for the PoB2 oracle.
    #[arg(long)]
    audit_corpus: Option<PathBuf>,
    /// Compare audit samples with run-parsemod.sh JSONL.
    #[arg(long)]
    oracle_results: Option<PathBuf>,
    /// Compare against a prior audit; regressions return nonzero.
    #[arg(long)]
    baseline: Option<PathBuf>,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(cli) {
        Ok(Some(output)) => {
            if output.ends_with('\n') {
                print!("{output}");
            } else {
                println!("{output}");
            }
            ExitCode::SUCCESS
        }
        Ok(None) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("error: {err}");
            ExitCode::FAILURE
        }
    }
}

fn data_dir_or_current(dir: Option<String>) -> PathBuf {
    match dir {
        Some(dir) => PathBuf::from(dir),
        None => pobr_gamedata::current_data_dir(),
    }
}

fn parse_enemy_tier(tier: &str) -> Result<EnemyTier, Box<dyn std::error::Error>> {
    Ok(match tier.to_ascii_lowercase().as_str() {
        "none" => EnemyTier::None,
        "boss" => EnemyTier::Boss,
        "pinnacle" => EnemyTier::Pinnacle,
        "uber" => EnemyTier::Uber,
        other => return Err(format!("unknown enemy tier: {other}").into()),
    })
}

fn read_text_source(
    text: Option<String>,
    file: Option<String>,
) -> Result<String, Box<dyn std::error::Error>> {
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

fn run(cli: Cli) -> Result<Option<String>, Box<dyn std::error::Error>> {
    match cli.command {
        Command::CalculateBuild(args) => {
            let as_text = (!args.breakdown.is_empty() || args.usage) && !args.json;
            let detail = BuildDetail {
                fresh_guard: args.fresh_guard,
                full_dps: args.full_dps,
                breakdown: args.breakdown.clone(),
                reference_basis: args.reference_basis,
                usage: args.usage,
            };
            let req = CalculateBuildRequest {
                code: read_text_source(args.code, args.file)?,
                data_dir: data_dir_or_current(args.data_dir),
                enemy_level: args.enemy_level,
                enemy_tier: parse_enemy_tier(&args.enemy_tier)?,
                mode_effective: !args.panel,
            };
            let report = calculate_build_detailed(&req, &detail)?;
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
                return Ok(Some(render_breakdowns(&report)));
            }
            Ok(Some(serde_json::to_string_pretty(&report)?))
        }
        Command::Diagnose(args) => {
            let data_dir = data_dir_or_current(args.data_dir);
            pobr_parity::diagnose::run_diagnose(&args.target, &data_dir)?;
            Ok(None)
        }
        Command::Accuracy(args) => {
            let data_dir = data_dir_or_current(args.data_dir);
            pobr_parity::accuracy::run_accuracy(
                args.dir.as_deref(),
                &data_dir,
                !args.no_impact,
                args.fresh_guard,
            )?;
            Ok(None)
        }
        Command::Snapshot(args) => {
            let mode = match args.mode {
                SnapshotSubcommand::Report => SnapshotMode::Report,
                SnapshotSubcommand::Record => SnapshotMode::Record,
            };
            let opts = SnapshotOptions {
                snapshot_path: args.snapshot,
                lock_path: args.lock,
                report_path: args.report,
                baseline_data_dir: args.baseline_data,
                migration_snapshot_path: args.migration_snapshot,
            };
            run_snapshot(mode, &opts)?;
            Ok(None)
        }
        Command::PobKeys(args) => {
            if args.json {
                let map: serde_json::Map<String, serde_json::Value> = if args.all {
                    pobr_parity::all_pob_keys()
                        .into_iter()
                        .map(|(k, v)| (k, serde_json::Value::String(v)))
                        .collect()
                } else {
                    pobr_parity::sidebar_catalog_pob_keys()
                        .into_iter()
                        .map(|(k, v)| (k, serde_json::Value::String(v)))
                        .collect()
                };
                Ok(Some(serde_json::to_string_pretty(&map)?))
            } else {
                let pairs: Vec<(String, String)> = if args.all {
                    pobr_parity::all_pob_keys().into_iter().collect()
                } else {
                    pobr_parity::sidebar_catalog_pob_keys()
                };
                let mut out = String::new();
                for (id, key) in pairs {
                    out.push_str(&format!("{id}\t{key}\n"));
                }
                Ok(Some(out))
            }
        }
        Command::ModAudit(args) => {
            if (args.oracle_results.is_some() || args.baseline.is_some()) && args.audit.is_none() {
                return Err("--oracle-results and --baseline require --audit <file>".into());
            }
            if (args.audit.is_some() || args.audit_corpus.is_some()) && args.check {
                return Err("audit mode is separate from --check".into());
            }
            let raw_dir = args.data.unwrap_or_else(pobr_gamedata::current_data_dir);
            let data_dir = raw_dir.canonicalize().unwrap_or(raw_dir);
            if !data_dir.is_dir() {
                return Err(
                    format!("--data directory does not exist: {}", data_dir.display()).into(),
                );
            }
            if let Some(path) = &args.audit_corpus {
                pobr_parity::mod_audit::audit::write_corpus(&data_dir, path)?;
            }
            if let Some(path) = &args.audit {
                pobr_parity::mod_audit::audit::run(
                    &data_dir,
                    path,
                    args.oracle_results.as_deref(),
                    args.baseline.as_deref(),
                )?;
                return Ok(None);
            }
            if args.audit_corpus.is_some() {
                return Ok(None);
            }
            let validation = pobr_parity::mod_audit::check::inspect(&data_dir)?;
            eprintln!(
                "pobr-parity mod-audit: overlay JSON validation passed ({})",
                data_dir.display()
            );
            Ok(Some(serde_json::to_string_pretty(&validation)?))
        }
    }
}
