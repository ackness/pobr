//! `pobr data` subcommands: `info`, `locales`, `path`, `verify`.

use std::fmt::Write as _;
use std::rc::Rc;

use pobr_build::BuildData;
use pobr_build::api::LocaleInfo;
use pobr_build::locale::{LocaleSession, SOURCE_LANGUAGE, available_languages};
use pobr_gamedata::{
    DataSourceKind, ResolveEnv, ResolveOptions, ResolvedDataLocation,
    resolve_data_location_with_env,
};
use serde::Serialize;

use crate::error::CliFailure;
use crate::output::{CsvBuilder, OutputFormat, render_kv_csv, render_kv_text};

#[derive(Debug, Clone, Serialize)]
pub struct DataInfoReport {
    pub version: String,
    pub patch: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tree_version: Option<String>,
    pub schema_version: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contract_version: Option<u32>,
    pub data_source: DataSourceKind,
    pub path: String,
    pub is_pack: bool,
    pub data_sha256: String,
    pub locales: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct DataLocalesReport {
    pub source_language: String,
    pub available: Vec<String>,
    pub locales: Vec<LocaleInfo>,
    pub data_source: DataSourceKind,
    pub path: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct DataPathReport {
    pub data_source: DataSourceKind,
    pub path: String,
    pub root: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    pub is_pack: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct DataVerifyCounts {
    pub passive_nodes: usize,
    pub classes: usize,
    pub skill_gems: usize,
    pub granted_effects: usize,
    pub base_items: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct DataVerifyReport {
    pub ok: bool,
    pub data_source: DataSourceKind,
    pub path: String,
    pub is_pack: bool,
    pub version: String,
    pub patch: String,
    pub tree_version: String,
    pub schema_version: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contract_version: Option<u32>,
    pub data_sha256: String,
    pub file_count: usize,
    pub locales: Vec<String>,
    pub counts: DataVerifyCounts,
}

pub fn data_info(opts: &ResolveOptions) -> Result<DataInfoReport, CliFailure> {
    data_info_with_env(opts, &ResolveEnv::from_system())
}

pub fn data_info_with_env(
    opts: &ResolveOptions,
    env: &ResolveEnv,
) -> Result<DataInfoReport, CliFailure> {
    let resolved = resolve_data_location_with_env(opts, env)?;
    let game = resolved.load()?;
    let manifest = game.validate_manifest()?;
    let identity = game.identity()?;
    let tree_version = game.tree_version().ok().map(str::to_string);
    let locales = available_languages(&game);
    Ok(DataInfoReport {
        version: manifest.poe_version.clone(),
        patch: manifest.poe_version,
        tree_version,
        schema_version: manifest.schema_version,
        contract_version: manifest.contract_version,
        data_source: resolved.source(),
        path: resolved.path().display().to_string(),
        is_pack: resolved.is_pack(),
        data_sha256: identity.sha256.clone(),
        locales,
    })
}

pub fn data_locales(opts: &ResolveOptions) -> Result<DataLocalesReport, CliFailure> {
    data_locales_with_env(opts, &ResolveEnv::from_system())
}

pub fn data_locales_with_env(
    opts: &ResolveOptions,
    env: &ResolveEnv,
) -> Result<DataLocalesReport, CliFailure> {
    let resolved = resolve_data_location_with_env(opts, env)?;
    let game = resolved.load()?;
    game.validate_manifest()?;
    let available = available_languages(&game);
    let mut session = LocaleSession::new(Rc::new(game), Rc::new(BuildData::empty()));
    let locales: Vec<LocaleInfo> = session
        .available_locales()
        .into_iter()
        .map(LocaleInfo::from)
        .collect();
    Ok(DataLocalesReport {
        source_language: SOURCE_LANGUAGE.to_string(),
        available,
        locales,
        data_source: resolved.source(),
        path: resolved.path().display().to_string(),
    })
}

pub fn data_path(opts: &ResolveOptions) -> Result<DataPathReport, CliFailure> {
    data_path_with_env(opts, &ResolveEnv::from_system())
}

pub fn data_path_with_env(
    opts: &ResolveOptions,
    env: &ResolveEnv,
) -> Result<DataPathReport, CliFailure> {
    let resolved = resolve_data_location_with_env(opts, env)?;
    Ok(DataPathReport {
        data_source: resolved.source(),
        path: resolved.path().display().to_string(),
        root: resolved.root_path().display().to_string(),
        version: resolved.version().map(str::to_string),
        is_pack: resolved.is_pack(),
    })
}

pub fn data_verify(opts: &ResolveOptions) -> Result<DataVerifyReport, CliFailure> {
    data_verify_with_env(opts, &ResolveEnv::from_system())
}

pub fn data_verify_with_env(
    opts: &ResolveOptions,
    env: &ResolveEnv,
) -> Result<DataVerifyReport, CliFailure> {
    let resolved = resolve_data_location_with_env(opts, env)?;
    if let ResolvedDataLocation::Directory {
        root,
        version: Some(active_version),
        ..
    } = &resolved
        && env
            .pobr_data_version
            .as_deref()
            .is_none_or(|v| v.trim().is_empty())
    {
        let current_path = root.join("CURRENT");
        if current_path.is_file() {
            let content = std::fs::read_to_string(&current_path).map_err(|source| {
                pobr_gamedata::LoadError::Io {
                    path: current_path.clone(),
                    source,
                }
            })?;
            let line = content.lines().next().map(str::trim).unwrap_or("");
            if line != active_version {
                return Err(CliFailure::not_initialized(format!(
                    "CURRENT file mismatch: expected {active_version}, found {line:?}"
                )));
            }
        }
    }

    let game = resolved.load()?;
    let manifest = game.validate_manifest()?;
    let tree_version = game.tree_version()?.to_string();
    let identity = game.identity()?.clone();
    let locales = available_languages(&game);
    let build_data = BuildData::load(&game)?;

    let counts = DataVerifyCounts {
        passive_nodes: build_data.passive_nodes.len(),
        classes: build_data.passive_classes.len(),
        skill_gems: build_data.skill_gems.len(),
        granted_effects: build_data.granted_effects.len(),
        base_items: build_data.base_item_names.len(),
    };

    Ok(DataVerifyReport {
        ok: true,
        data_source: resolved.source(),
        path: resolved.path().display().to_string(),
        is_pack: resolved.is_pack(),
        version: manifest.poe_version.clone(),
        patch: manifest.poe_version,
        tree_version,
        schema_version: manifest.schema_version,
        contract_version: manifest.contract_version,
        data_sha256: identity.sha256,
        file_count: manifest.files.len(),
        locales,
        counts,
    })
}

// ---------------------------------------------------------------------------
// Formatters (auto / csv / json / text)
// ---------------------------------------------------------------------------

fn info_kv(report: &DataInfoReport) -> Vec<(&'static str, String)> {
    let mut rows = vec![
        ("version", report.version.clone()),
        ("patch", report.patch.clone()),
    ];
    if let Some(tree) = &report.tree_version {
        rows.push(("tree_version", tree.clone()));
    }
    rows.push(("schema_version", report.schema_version.to_string()));
    if let Some(contract) = report.contract_version {
        rows.push(("contract_version", contract.to_string()));
    }
    rows.push(("data_source", report.data_source.as_str().to_string()));
    rows.push(("path", report.path.clone()));
    rows.push(("data_sha256", report.data_sha256.clone()));
    rows.push(("locales", report.locales.join(", ")));
    rows
}

pub fn format_info(report: &DataInfoReport, format: OutputFormat) -> Result<String, CliFailure> {
    match format {
        OutputFormat::JsonPretty | OutputFormat::JsonCompact => format.format_json(report),
        OutputFormat::Csv => Ok(render_kv_csv(info_kv(report))),
        OutputFormat::Auto | OutputFormat::Text => Ok(render_kv_text(info_kv(report))),
    }
}

pub fn format_locales(
    report: &DataLocalesReport,
    format: OutputFormat,
) -> Result<String, CliFailure> {
    match format {
        OutputFormat::JsonPretty | OutputFormat::JsonCompact => format.format_json(report),
        OutputFormat::Auto | OutputFormat::Csv => {
            let mut csv = CsvBuilder::new(&["code", "role", "templates", "fallback", "chain"]);
            csv.row([
                report.source_language.as_str(),
                "source",
                "false",
                "",
                report.source_language.as_str(),
            ]);
            for loc in &report.locales {
                let fallback = loc.fallback.join(";");
                let chain = loc.chain.join(";");
                csv.row([
                    loc.code.as_str(),
                    "locale",
                    if loc.templates { "true" } else { "false" },
                    fallback.as_str(),
                    chain.as_str(),
                ]);
            }
            Ok(csv.finish())
        }
        OutputFormat::Text => {
            let mut s = String::new();
            let _ = writeln!(s, "{} (source)", report.source_language);
            for loc in &report.locales {
                let tpl = if loc.templates {
                    "templates"
                } else {
                    "names-only"
                };
                let _ = writeln!(s, "{} ({tpl}, chain: {})", loc.code, loc.chain.join(" -> "));
            }
            Ok(s)
        }
    }
}

pub fn format_path(report: &DataPathReport, format: OutputFormat) -> Result<String, CliFailure> {
    match format {
        OutputFormat::JsonPretty | OutputFormat::JsonCompact => format.format_json(report),
        OutputFormat::Csv => {
            let mut csv = CsvBuilder::new(&["data_source", "path", "root", "version", "is_pack"]);
            csv.row([
                report.data_source.as_str(),
                report.path.as_str(),
                report.root.as_str(),
                report.version.as_deref().unwrap_or(""),
                if report.is_pack { "true" } else { "false" },
            ]);
            Ok(csv.finish())
        }
        OutputFormat::Auto | OutputFormat::Text => Ok(report.path.clone()),
    }
}

fn verify_kv(report: &DataVerifyReport) -> Vec<(&'static str, String)> {
    let mut rows = vec![
        ("status", if report.ok { "ok" } else { "error" }.to_string()),
        ("version", report.version.clone()),
        ("patch", report.patch.clone()),
        ("tree_version", report.tree_version.clone()),
        ("schema_version", report.schema_version.to_string()),
    ];
    if let Some(contract) = report.contract_version {
        rows.push(("contract_version", contract.to_string()));
    }
    rows.extend([
        ("data_source", report.data_source.as_str().to_string()),
        ("path", report.path.clone()),
        ("data_sha256", report.data_sha256.clone()),
        ("files", report.file_count.to_string()),
        ("locales", report.locales.join(", ")),
        ("passive_nodes", report.counts.passive_nodes.to_string()),
        ("classes", report.counts.classes.to_string()),
        ("skill_gems", report.counts.skill_gems.to_string()),
        ("granted_effects", report.counts.granted_effects.to_string()),
        ("base_items", report.counts.base_items.to_string()),
    ]);
    rows
}

pub fn format_verify(
    report: &DataVerifyReport,
    format: OutputFormat,
) -> Result<String, CliFailure> {
    match format {
        OutputFormat::JsonPretty | OutputFormat::JsonCompact => format.format_json(report),
        OutputFormat::Csv => Ok(render_kv_csv(verify_kv(report))),
        OutputFormat::Auto | OutputFormat::Text => Ok(render_kv_text(verify_kv(report))),
    }
}
