//! `pobr doctor`: comprehensive environment, game data, pinned build, and
//! deployed agent-skill health check.

use std::fmt::Write as _;
use std::fs;

use pobr_build::BuildData;
use pobr_gamedata::{ResolveOptions, resolve_data_location};
use serde::Serialize;

use crate::error::CliFailure;
use crate::io::{active_build_state_path, read_pinned_build};
use crate::output::{CsvBuilder, OutputFormat};
use crate::setup_cmd::{SkillManifest, current_skill_manifest, known_global_skill_dirs};

#[derive(Debug, Clone, Serialize)]
pub struct DoctorCheck {
    pub name: String,
    pub status: &'static str,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct DoctorReport {
    pub ok: bool,
    pub version: String,
    pub offline_flag: bool,
    pub network_feature_enabled: bool,
    pub cookie_policy: &'static str,
    pub agent_interface: &'static str,
    pub checks: Vec<DoctorCheck>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub hints: Vec<String>,
}

pub fn run_doctor(
    resolve_opts: &ResolveOptions,
    offline: bool,
    format: OutputFormat,
) -> Result<String, CliFailure> {
    let mut checks = Vec::new();
    let mut hints = Vec::new();
    let mut all_ok = true;

    let exe = std::env::current_exe()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| "<unknown>".to_string());
    checks.push(DoctorCheck {
        name: "binary".to_string(),
        status: "ok",
        detail: format!("pobr v{} ({exe})", env!("CARGO_PKG_VERSION")),
    });

    // 1. Game data location & integrity
    match resolve_data_location(resolve_opts) {
        Ok(loc) => match loc.load() {
            Ok(game) => match game.manifest() {
                Ok(manifest) => {
                    let locales: Vec<String> = crate::data_cmd::data_locales(resolve_opts)
                        .map(|r| r.locales.into_iter().map(|l| l.code).collect())
                        .unwrap_or_default();
                    let load_status = match BuildData::load(&game) {
                        Ok(bd) => {
                            checks.push(DoctorCheck {
                                name: "game_data".to_string(),
                                status: "ok",
                                detail: format!(
                                    "patch={} tree={} source={:?} path={} locales=[{}] nodes={} gems={} bases={}",
                                    manifest.poe_version,
                                    pobr_gamedata::CURRENT_TREE_VERSION,
                                    loc.source(),
                                    loc.path().display(),
                                    locales.join(","),
                                    bd.passive_nodes.len(),
                                    bd.skill_gems.len(),
                                    bd.base_items.len(),
                                ),
                            });
                            true
                        }
                        Err(err) => {
                            all_ok = false;
                            checks.push(DoctorCheck {
                                name: "game_data".to_string(),
                                status: "error",
                                detail: format!("BuildData load failed: {err}"),
                            });
                            hints.push(
                                "Run `pobr data verify` to inspect corrupt or incomplete data."
                                    .to_string(),
                            );
                            false
                        }
                    };
                    if load_status && locales.is_empty() {
                        hints.push("Only English game text is installed; localized packs (zh-CN/zh-TW) are absent.".to_string());
                    }
                }
                Err(err) => {
                    all_ok = false;
                    checks.push(DoctorCheck {
                        name: "game_data".to_string(),
                        status: "error",
                        detail: format!("manifest error: {err}"),
                    });
                    hints.push("Reinstall or prepare data (`mise run data:prepare` or `pobr.win/install.sh`).".to_string());
                }
            },
            Err(err) => {
                all_ok = false;
                checks.push(DoctorCheck {
                    name: "game_data".to_string(),
                    status: "error",
                    detail: format!("load error: {err}"),
                });
            }
        },
        Err(err) => {
            all_ok = false;
            checks.push(DoctorCheck {
                name: "game_data".to_string(),
                status: "error",
                detail: format!("data not found: {err}"),
            });
            hints.push(
                "Pass `--data-dir <dir>` / `--data-pack <file>`, set `POBR_DATA_ROOT`, or run `mise run data:prepare`."
                    .to_string(),
            );
        }
    }

    // 2. Pinned default build
    let state_file = active_build_state_path()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "<unset>".to_string());
    match read_pinned_build() {
        Some(path) if path.is_file() => checks.push(DoctorCheck {
            name: "pinned_build".to_string(),
            status: "ok",
            detail: format!("{} (state: {state_file})", path.display()),
        }),
        Some(path) => {
            checks.push(DoctorCheck {
                name: "pinned_build".to_string(),
                status: "warn",
                detail: format!("pinned path missing on disk: {}", path.display()),
            });
            hints.push(
                "Run `pobr build unuse` or pin a new build with `pobr build use <path>`."
                    .to_string(),
            );
        }
        None => checks.push(DoctorCheck {
            name: "pinned_build".to_string(),
            status: "info",
            detail: "none pinned (use `pobr build use <path>` or `--use` on import)".to_string(),
        }),
    }

    // 3. Installed host skills drift check
    let expected = current_skill_manifest();
    let mut found_any_skill = false;
    let mut drifted = false;
    for (host, dir) in known_global_skill_dirs() {
        if !dir.exists() {
            continue;
        }
        found_any_skill = true;
        let manifest_path = dir.join(".pobr-skill-manifest.json");
        let parsed: Option<SkillManifest> = fs::read_to_string(&manifest_path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok());
        match parsed {
            Some(m) if m.digest == expected.digest => checks.push(DoctorCheck {
                name: format!("skill:{host}"),
                status: "ok",
                detail: format!("v{} in sync ({})", m.version, dir.display()),
            }),
            Some(m) => {
                drifted = true;
                checks.push(DoctorCheck {
                    name: format!("skill:{host}"),
                    status: "warn",
                    detail: format!(
                        "drifted (installed v{}, current v{}) at {}",
                        m.version,
                        expected.version,
                        dir.display()
                    ),
                });
            }
            None => {
                drifted = true;
                checks.push(DoctorCheck {
                    name: format!("skill:{host}"),
                    status: "warn",
                    detail: format!("missing manifest at {}", dir.display()),
                });
            }
        }
    }
    if !found_any_skill {
        checks.push(DoctorCheck {
            name: "skills".to_string(),
            status: "info",
            detail: "no global host skill installed yet".to_string(),
        });
        hints.push("Install agent skills globally with `pobr setup --global`.".to_string());
    } else if drifted {
        hints.push(
            "Refresh outdated installed skills with `pobr setup --refresh-existing`.".to_string(),
        );
    }

    // 4. Network & security posture
    let net_enabled = cfg!(feature = "debug-net");
    checks.push(DoctorCheck {
        name: "network".to_string(),
        status: "ok",
        detail: format!(
            "debug-net={net_enabled}, offline={offline}, cookies=forbidden (zero-cookie public APIs only)"
        ),
    });

    let report = DoctorReport {
        ok: all_ok,
        version: env!("CARGO_PKG_VERSION").to_string(),
        offline_flag: offline,
        network_feature_enabled: net_enabled,
        cookie_policy: "zero-cookie (POESESSID strictly forbidden)",
        agent_interface: "cli-only (pobr + pobr --skill + pobr setup)",
        checks,
        hints,
    };

    if format.is_json() {
        return format.format_json(&report);
    }

    match format {
        OutputFormat::Auto | OutputFormat::Csv => {
            let mut csv = CsvBuilder::new(&["check", "status", "detail"]);
            for c in &report.checks {
                csv.row([c.name.as_str(), c.status, c.detail.as_str()]);
            }
            for h in &report.hints {
                csv.row(["hint", "info", h.as_str()]);
            }
            Ok(csv.finish())
        }
        OutputFormat::Text => {
            let mut s = String::new();
            let _ = writeln!(
                s,
                "pobr doctor: {} (v{}, interface={}, cookies={})",
                if report.ok { "OK" } else { "ISSUES FOUND" },
                report.version,
                report.agent_interface,
                report.cookie_policy
            );
            for c in &report.checks {
                let _ = writeln!(s, "  [{:<5}] {}: {}", c.status, c.name, c.detail);
            }
            if !report.hints.is_empty() {
                let _ = writeln!(s, "Hints:");
                for h in &report.hints {
                    let _ = writeln!(s, "  - {h}");
                }
            }
            Ok(s)
        }
        OutputFormat::JsonPretty | OutputFormat::JsonCompact => unreachable!(),
    }
}
