//! CLI entry point for `pobr-pack`.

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
    /// Fail on forward-mode coverage gaps instead of recording them.
    #[arg(long)]
    strict: bool,
}

#[derive(Subcommand)]
enum Command {
    /// Compile neutral facts + evergreen rules + compat-seed into a PoBR runtime snapshot.
    Build(Box<BuildCmd>),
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
                    println!("pobr-pack: forward coverage issues: {:?}", summary.coverage_issues);
                }
                for (locale, (rt_id, rel_id)) in &summary.web_releases {
                    println!(
                        "pobr-pack: web pack [{locale}] runtime_identity={rt_id} release_id={rel_id}"
                    );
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
