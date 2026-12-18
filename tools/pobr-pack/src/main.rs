//! CLI entry point for `pobr-pack`.

use std::fs;
use std::io::{self, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Args, Parser, Subcommand};

#[derive(Parser)]
#[command(
    name = "pobr-pack",
    about = "Compile neutral RePoE facts and evergreen PoBR rules into runtime snapshots"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Args)]
struct BuildCmd {
    /// Path to `repoe-native-facts/v4` directory or archive (or legacy `ordinary` package).
    #[arg(long)]
    facts: PathBuf,
    /// Path to PoBR evergreen `rules/` directory.
    #[arg(long, default_value = "rules")]
    rules: PathBuf,
    /// Path to immutable historical compatibility seed (`legacy-0.5.5.4.2.zip` or extracted dir).
    #[arg(long)]
    compat_seed: PathBuf,
    /// Optional separate crafting facts directory or zip (when not bundled inside --facts).
    #[arg(long)]
    crafting: Option<PathBuf>,
    /// Optional locale directory or zip (`i18n/<lang>/*.json`).
    #[arg(long)]
    locale: Option<PathBuf>,
    /// Optional override path to `official-tree-bd87e651.json`.
    #[arg(long)]
    tree_reference: Option<PathBuf>,
    /// Optional override path to passive-tree `descriptions.json`.
    #[arg(long)]
    tree_descriptions: Option<PathBuf>,
    /// Optional override path to item `descriptions.json`.
    #[arg(long)]
    item_descriptions: Option<PathBuf>,
    /// Output data root directory (writes `<out>/<patch>/`, `<out>/overlay-common/`, `<out>/CURRENT`).
    #[arg(long)]
    out: PathBuf,
    /// Optional output directory for compact 3-block Web runtime pack (`manifest.json` + `blocks/*.json`).
    #[arg(long)]
    web_pack_out: Option<PathBuf>,
    /// Locale(s) to emit into `--web-pack-out` (defaults to `zh-CN` if present, else all locales).
    #[arg(long = "web-locale")]
    web_locales: Vec<String>,
    /// Optional output path for `web/src/lib/configGameRelevance.json`.
    #[arg(long)]
    config_relevance_out: Option<PathBuf>,
    /// Optional directory of PoBR-owned `*_config_options.json` files merged into config relevance.
    #[arg(long)]
    owned_config_options: Option<PathBuf>,
    /// Optional output path for structured forward coverage report JSON.
    #[arg(long)]
    coverage_report_out: Option<PathBuf>,
    /// Fail on forward-mode coverage gaps instead of recording them.
    #[arg(long)]
    strict: bool,
}

#[derive(Args)]
struct ConfigRelevanceCmd {
    /// Compiled snapshot directory (`data/<patch>/`).
    #[arg(long)]
    data_dir: PathBuf,
    /// Optional directory of PoBR-owned `*_config_options.json` (and `poe_1_0.json`) files.
    #[arg(long)]
    owned_config_options: Option<PathBuf>,
    /// Optional output path (writes JSON to stdout when omitted).
    #[arg(long)]
    out: Option<PathBuf>,
    /// Output format: `manifest`, `all`, or `catalog`.
    #[arg(long, value_enum, default_value_t = pobr_pack::ConfigRelevanceMode::Manifest)]
    mode: pobr_pack::ConfigRelevanceMode,
    /// Read a JSON array of config option objects from stdin instead of loading the catalog.
    #[arg(long)]
    options_stdin: bool,
}

#[derive(Subcommand)]
enum Command {
    /// Compile neutral facts + evergreen rules + compat-seed into a PoBR runtime snapshot.
    Build(Box<BuildCmd>),
    /// Classify config options against a compiled runtime snapshot (`configGameRelevance.json`).
    ConfigRelevance(ConfigRelevanceCmd),
    /// Verify evergreen `rules/` invariants (no patch stamps, no local paths, valid policies).
    VerifyRules {
        /// Path to PoBR evergreen `rules/` directory.
        #[arg(long, default_value = "rules")]
        rules: PathBuf,
    },
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let result = match cli.command {
        Command::Build(cmd) => {
            let BuildCmd {
                facts,
                rules,
                compat_seed,
                crafting,
                locale,
                tree_reference,
                tree_descriptions,
                item_descriptions,
                out,
                web_pack_out,
                web_locales,
                config_relevance_out,
                owned_config_options,
                coverage_report_out,
                strict,
            } = *cmd;
            let args = pobr_pack::BuildArgs {
                facts,
                rules,
                compat_seed,
                crafting,
                locale,
                tree_reference,
                tree_descriptions,
                item_descriptions,
                out_data: out,
                web_pack_out,
                web_locales,
                config_relevance_out,
                owned_config_options,
                coverage_report_out,
                strict,
            };
            pobr_pack::run_build(&args).map(|summary| {
                println!(
                    "pobr-pack: built {} ({}) -> {} snapshot files, {} common files, locales={:?}",
                    summary.version,
                    summary.realm,
                    summary.snapshot_files,
                    summary.common_files,
                    summary.locales
                );
                if !summary.coverage_issues.is_empty() {
                    println!(
                        "pobr-pack: forward coverage issues: {:?}",
                        summary.coverage_issues
                    );
                    for issue in &summary.coverage_issue_details {
                        println!(
                            "pobr-pack: coverage issue [{}] {} {} ({}): {}",
                            issue.domain(),
                            issue.action().name(),
                            issue.kind(),
                            issue.entity(),
                            issue.message(),
                        );
                    }
                }
                for (locale, (rt_id, rel_id)) in &summary.web_releases {
                    println!(
                        "pobr-pack: web pack [{locale}] runtime_identity={rt_id} release_id={rel_id}"
                    );
                }
            })
        }
        Command::ConfigRelevance(cmd) => {
            let args = pobr_pack::ConfigRelevanceArgs {
                data_dir: cmd.data_dir,
                owned_config_options: cmd.owned_config_options,
                mode: cmd.mode,
                options_stdin: cmd.options_stdin,
            };
            pobr_pack::run_config_relevance(&args).and_then(|bytes| {
                if let Some(out) = cmd.out {
                    if let Some(parent) = out.parent()
                        && !parent.as_os_str().is_empty()
                    {
                        fs::create_dir_all(parent)
                            .map_err(|e| format!("create {}: {e}", parent.display()))?;
                    }
                    fs::write(&out, &bytes).map_err(|e| format!("write {}: {e}", out.display()))
                } else {
                    io::stdout()
                        .write_all(&bytes)
                        .map_err(|e| format!("write stdout: {e}"))
                }
            })
        }
        Command::VerifyRules { rules } => pobr_pack::run_verify_rules(&rules).map(|msg| {
            println!("pobr-pack: {msg}");
        }),
    };

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("pobr-pack error: {err}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_cli_accepts_optional_coverage_report_out() {
        let cli = Cli::try_parse_from([
            "pobr-pack",
            "build",
            "--facts",
            "facts.zip",
            "--compat-seed",
            "seed.zip",
            "--out",
            "out-data",
            "--coverage-report-out",
            "out/coverage-report.json",
        ])
        .expect("build CLI should accept --coverage-report-out");
        match cli.command {
            Command::Build(cmd) => {
                assert_eq!(
                    cmd.coverage_report_out.as_deref(),
                    Some(std::path::Path::new("out/coverage-report.json"))
                );
            }
            _ => panic!("expected Build subcommand"),
        }
    }
}
