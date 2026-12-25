//! `pobr build` subcommands: `new`, `import`, `export`, `show`, `notes`, `workspace`.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use pobr_build::BuildData;
use pobr_build::api::{decode, encode};
use pobr_build::locale::LocaleSession;
use pobr_gamedata::{CURRENT_TREE_VERSION, GameData, ResolveOptions, resolve_data_location};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::calc_cmd::{
    CalcOverrides, QuickCalcSummary, append_quick_calc_kv, compute_quick_calc_summary,
    render_quick_calc_lines,
};
use crate::error::CliFailure;
use crate::io::{
    active_build_state_path, atomic_write, clear_pinned_build, read_pinned_build,
    write_pinned_build,
};
use crate::output::{CsvBuilder, OutputFormat, render_kv_csv, render_kv_text};
use crate::runtime::{BuildDoc, RuntimeData, is_pobr_document_json, read_source_input};
use crate::session::{BuildWorkspace, CharacterState, SavedSession, WorkspaceFile};

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum ExportFormat {
    Code,
    Pobr,
    BuildFile,
}

#[derive(Debug, Clone, Serialize)]
pub struct BuildShowCounts {
    pub allocated_nodes: usize,
    pub items: usize,
    pub flasks: usize,
    pub limbs: usize,
    pub squire_items: usize,
    pub jewels: usize,
    pub equipment_jewels: usize,
    pub socket_groups: usize,
    pub tattoo_runes: usize,
    pub config_inputs: usize,
    pub custom_modifier_blocks: usize,
    pub annotations: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct BuildShowSkill {
    pub index: usize,
    pub enabled: bool,
    pub main: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slot: Option<String>,
    pub gems: Vec<String>,
    pub gem_count: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct BuildShowSummary {
    pub version: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data_version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tree_version: Option<String>,
    pub has_pob_code: bool,
    pub character: CharacterState,
    pub counts: BuildShowCounts,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub main_socket_group: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enemy_tier: Option<String>,
    pub active_weapon_set: u8,
    pub equipped_slots: Vec<String>,
    pub skills: Vec<BuildShowSkill>,
    pub notes_preview: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BuildTargetSource {
    Arg,
    Flag,
    Env,
    Pinned,
    None,
}

impl BuildTargetSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Arg => "arg",
            Self::Flag => "flag",
            Self::Env => "env",
            Self::Pinned => "pinned",
            Self::None => "none",
        }
    }
}

fn is_false(b: &bool) -> bool {
    !*b
}

#[derive(Debug, Clone, Serialize)]
pub struct BuildWriteReceipt {
    pub ok: bool,
    pub dry_run: bool,
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_format: Option<String>,
    #[serde(skip_serializing_if = "is_false")]
    pub pinned: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pinned_path: Option<String>,
    pub summary: BuildShowSummary,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub import_warnings: Vec<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub calc: Option<QuickCalcSummary>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audit: Option<pobr_build::audit::AuditReport>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BuildUseReceipt {
    pub ok: bool,
    pub action: &'static str,
    pub path: String,
    pub state_file: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub env_override: Option<String>,
    pub summary: BuildShowSummary,
}

#[derive(Debug, Clone, Serialize)]
pub struct BuildUnuseReceipt {
    pub ok: bool,
    pub action: &'static str,
    pub cleared: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub previous_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state_file: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BuildStatusReport {
    pub active: bool,
    pub source: BuildTargetSource,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pinned_path: Option<String>,
    pub pinned_exists: bool,
    pub overridden: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state_file: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_build: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_stage: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<BuildShowSummary>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub calc: Option<QuickCalcSummary>,
}

#[derive(Debug, Clone, Serialize)]
pub struct NotesReadOutput {
    pub notes: String,
    pub annotations: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct NotesWriteReceipt {
    pub ok: bool,
    pub dry_run: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    pub notes: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlannerExportFile {
    pub filename: String,
    pub content: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlannerExportPayload {
    pub files: Vec<PlannerExportFile>,
    #[serde(default)]
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct WorkspaceStageSummary {
    pub id: String,
    pub name: String,
    pub active: bool,
    pub character: CharacterState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data_version: Option<String>,
    pub draft_count: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct WorkspaceBuildSummary {
    pub id: String,
    pub name: String,
    pub active: bool,
    pub active_stage: String,
    pub has_baseline: bool,
    pub stages: Vec<WorkspaceStageSummary>,
}

#[derive(Debug, Clone, Serialize)]
pub struct WorkspaceListReport {
    pub version: u32,
    pub active_build: String,
    pub builds: Vec<WorkspaceBuildSummary>,
}

#[derive(Debug, Clone, Serialize)]
pub struct WorkspaceMutationReceipt {
    pub ok: bool,
    pub op: &'static str,
    pub dry_run: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    pub active_build: String,
    pub active_stage: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_build: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_stage: Option<String>,
    pub build_count: usize,
}

// ---------------------------------------------------------------------------
// Input resolution helpers
// ---------------------------------------------------------------------------

fn read_session_input(source: &str) -> Result<(SavedSession, Option<PathBuf>), CliFailure> {
    let (raw, path) = read_source_input(source)?;
    let session = SavedSession::parse_json(&raw)?;
    Ok((session, path))
}

fn resolve_class_and_ascendancy(
    game: &GameData,
    requested_class: Option<&str>,
    requested_asc: Option<&str>,
) -> Result<(String, String), CliFailure> {
    let meta = game.passive_tree_meta()?;
    let chosen_class = match requested_class.map(str::trim).filter(|s| !s.is_empty()) {
        Some(requested) => meta
            .classes
            .iter()
            .find(|c| c.name.eq_ignore_ascii_case(requested))
            .ok_or_else(|| {
                let valid: Vec<&str> = meta.classes.iter().map(|c| c.name.as_str()).collect();
                CliFailure::bad_request(format!(
                    "unknown class {requested:?}; available: {}",
                    valid.join(", ")
                ))
            })?,
        None => meta.classes.first().ok_or_else(|| {
            CliFailure::not_initialized("passive_tree_meta has no character classes")
        })?,
    };
    let chosen_asc = match requested_asc.map(str::trim) {
        None | Some("") => String::new(),
        Some(req) if req.eq_ignore_ascii_case("none") => String::new(),
        Some(requested) => chosen_class
            .ascendancies
            .iter()
            .find(|a| {
                a.name.eq_ignore_ascii_case(requested) || a.id.eq_ignore_ascii_case(requested)
            })
            .map(|a| a.name.clone())
            .ok_or_else(|| {
                let valid: Vec<&str> = chosen_class
                    .ascendancies
                    .iter()
                    .map(|a| a.name.as_str())
                    .collect();
                CliFailure::bad_request(format!(
                    "unknown ascendancy {requested:?} for class {}; available: {}",
                    chosen_class.name,
                    valid.join(", ")
                ))
            })?,
    };
    Ok((chosen_class.name.clone(), chosen_asc))
}

fn load_game_data_optional(resolve_opts: &ResolveOptions) -> Result<Option<GameData>, CliFailure> {
    let explicit = resolve_opts.data_dir.is_some() || resolve_opts.data_pack.is_some();
    match resolve_data_location(resolve_opts) {
        Ok(resolved) => Ok(Some(resolved.load()?)),
        Err(err) if explicit => Err(err.into()),
        Err(_) => Ok(None),
    }
}

fn load_game_and_build(
    resolve_opts: &ResolveOptions,
) -> Result<(Rc<GameData>, Rc<BuildData>), CliFailure> {
    let resolved = resolve_data_location(resolve_opts)?;
    let game = Rc::new(resolved.load()?);
    let data = Rc::new(BuildData::load(&game)?);
    Ok((game, data))
}

fn format_pretty_file<T: Serialize>(value: &T) -> Result<String, CliFailure> {
    let mut s = serde_json::to_string_pretty(value)?;
    s.push('\n');
    Ok(s)
}

// ---------------------------------------------------------------------------
// Summary helpers
// ---------------------------------------------------------------------------

pub fn summarize_session(session: &SavedSession) -> BuildShowSummary {
    let st = &session.state;
    let equipped_slots = st.items.iter().map(|i| i.slot.clone()).collect();
    let skills = st
        .socket_groups
        .iter()
        .enumerate()
        .map(|(idx, g)| BuildShowSkill {
            index: idx,
            enabled: g.enabled,
            main: st.params.main_socket_group == Some(idx),
            slot: g.slot.clone(),
            gems: g
                .gems
                .iter()
                .map(|gem| {
                    if gem.skill_id.is_empty() {
                        gem.name_spec
                            .clone()
                            .unwrap_or_else(|| "<unresolved>".to_string())
                    } else {
                        gem.skill_id.clone()
                    }
                })
                .collect(),
            gem_count: g.gems.len(),
        })
        .collect();
    let preview: String = session
        .notes
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .take(2)
        .collect::<Vec<_>>()
        .join(" | ");

    BuildShowSummary {
        version: session.version,
        data_version: session.data_version.clone(),
        tree_version: st.tree_version.clone(),
        has_pob_code: st.pob_code.is_some(),
        character: st.character.clone(),
        counts: BuildShowCounts {
            allocated_nodes: st.allocated_nodes.len(),
            items: st.items.len(),
            flasks: st.flasks.len(),
            limbs: st.limbs.len(),
            squire_items: st.squire_items.as_ref().map_or(0, Vec::len),
            jewels: st.jewels.len(),
            equipment_jewels: st.equipment_jewels.as_ref().map_or(0, Vec::len),
            socket_groups: st.socket_groups.len(),
            tattoo_runes: st.tattoo_runes.as_ref().map_or(0, BTreeMap::len),
            config_inputs: st.params.config_inputs.len(),
            custom_modifier_blocks: st
                .params
                .custom_modifier_blocks
                .as_ref()
                .map_or(0, Vec::len),
            annotations: st.annotations.len(),
        },
        main_socket_group: st.params.main_socket_group,
        enemy_tier: st.params.enemy_tier.clone(),
        active_weapon_set: st.weapon_swap.as_ref().map_or(1, |s| s.active),
        equipped_slots,
        skills,
        notes_preview: preview,
    }
}

fn show_kv(summary: &BuildShowSummary) -> Vec<(&'static str, String)> {
    let mut rows = vec![
        ("class", summary.character.class_name.clone()),
        ("ascendancy", summary.character.ascendancy_name.clone()),
        ("level", summary.character.level.to_string()),
        (
            "data_version",
            summary.data_version.clone().unwrap_or_default(),
        ),
        (
            "tree_version",
            summary.tree_version.clone().unwrap_or_default(),
        ),
        ("weapon_set", summary.active_weapon_set.to_string()),
        ("has_pob_code", summary.has_pob_code.to_string()),
        ("nodes", summary.counts.allocated_nodes.to_string()),
        ("items", summary.counts.items.to_string()),
        ("flasks", summary.counts.flasks.to_string()),
        ("jewels", summary.counts.jewels.to_string()),
        ("socket_groups", summary.counts.socket_groups.to_string()),
        ("config_inputs", summary.counts.config_inputs.to_string()),
    ];
    if let Some(tier) = &summary.enemy_tier {
        rows.push(("enemy_tier", tier.clone()));
    }
    if let Some(main) = summary.main_socket_group {
        rows.push(("main_socket_group", main.to_string()));
    }
    if !summary.equipped_slots.is_empty() {
        rows.push(("equipped_slots", summary.equipped_slots.join(";")));
    }
    if !summary.notes_preview.is_empty() {
        rows.push(("notes", summary.notes_preview.clone()));
    }
    rows
}

fn format_counts_line(c: &BuildShowCounts) -> String {
    let mut s = format!(
        "nodes={} items={} flasks={} jewels={} skills={} config={}",
        c.allocated_nodes, c.items, c.flasks, c.jewels, c.socket_groups, c.config_inputs
    );
    if c.squire_items > 0 {
        let _ = write!(s, " squire={}", c.squire_items);
    }
    if c.limbs > 0 {
        let _ = write!(s, " limbs={}", c.limbs);
    }
    if c.equipment_jewels > 0 {
        let _ = write!(s, " eq_jewels={}", c.equipment_jewels);
    }
    s
}

pub fn render_show_summary_text(summary: &BuildShowSummary) -> String {
    let mut s = String::new();
    let asc = if summary.character.ascendancy_name.is_empty() {
        "Unascended"
    } else {
        summary.character.ascendancy_name.as_str()
    };
    let _ = writeln!(
        s,
        "character: Lv{} {} ({asc})",
        summary.character.level, summary.character.class_name
    );
    let _ = writeln!(
        s,
        "data_version: {} · tree_version: {} · weapon_set: {}",
        summary.data_version.as_deref().unwrap_or("-"),
        summary.tree_version.as_deref().unwrap_or("-"),
        summary.active_weapon_set,
    );
    let _ = writeln!(s, "counts: {}", format_counts_line(&summary.counts));
    if !summary.equipped_slots.is_empty() {
        let _ = writeln!(s, "slots: {}", summary.equipped_slots.join(", "));
    }
    if !summary.skills.is_empty() {
        let _ = writeln!(s, "skills:");
        for skill in &summary.skills {
            let marker = if skill.main { "*" } else { " " };
            let state = if skill.enabled { "" } else { " [disabled]" };
            let _ = writeln!(
                s,
                " {marker}[{}] {}{state}",
                skill.index,
                skill.gems.join(" + ")
            );
        }
    }
    if !summary.notes_preview.is_empty() {
        let _ = writeln!(s, "notes: {}", summary.notes_preview);
    }
    s
}

// ---------------------------------------------------------------------------
// 1. `pobr build new`
// ---------------------------------------------------------------------------

pub struct BuildNewOpts {
    pub class_name: Option<String>,
    pub ascendancy_name: Option<String>,
    pub level: u32,
    pub notes: Option<String>,
    pub out: Option<PathBuf>,
    pub pin: bool,
    pub dry_run: bool,
    pub resolve_opts: ResolveOptions,
}

pub fn build_new(
    opts: &BuildNewOpts,
    format: OutputFormat,
    is_tty: bool,
) -> Result<String, CliFailure> {
    if opts.pin && opts.out.is_none() {
        return Err(CliFailure::bad_request(
            "`--use` requires `-o/--out <PATH>` so the new build can be pinned to a file",
        ));
    }
    if !(1..=100).contains(&opts.level) {
        return Err(CliFailure::bad_request(format!(
            "character level must be between 1 and 100, got {}",
            opts.level
        )));
    }

    let game = load_game_data_optional(&opts.resolve_opts)?;
    let (class_name, ascendancy_name, tree_version, data_version) = if let Some(game) = &game {
        let data_ver = game.manifest().ok().map(|m| m.poe_version);
        let tree_ver = game
            .tree_version()
            .ok()
            .map(str::to_string)
            .or_else(|| Some(CURRENT_TREE_VERSION.to_string()));

        let (chosen_class, chosen_asc) = resolve_class_and_ascendancy(
            game,
            opts.class_name.as_deref(),
            opts.ascendancy_name.as_deref(),
        )?;
        (chosen_class, chosen_asc, tree_ver, data_ver)
    } else {
        let Some(class_name) = opts
            .class_name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            resolve_data_location(&opts.resolve_opts)?;
            unreachable!();
        };
        let asc = opts
            .ascendancy_name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("None"))
            .unwrap_or("")
            .to_string();
        (
            class_name.to_string(),
            asc,
            Some(CURRENT_TREE_VERSION.to_string()),
            None,
        )
    };

    let session = SavedSession::new_blank(
        class_name,
        ascendancy_name,
        opts.level,
        tree_version,
        data_version,
        opts.notes.as_deref().unwrap_or(""),
    )?;

    emit_or_write_session(
        &session,
        opts.out.as_deref(),
        opts.pin,
        opts.dry_run,
        None,
        Vec::new(),
        None,
        None,
        format,
        is_tty,
    )
}

// ---------------------------------------------------------------------------
// 2. `pobr build import`
// ---------------------------------------------------------------------------

pub struct BuildImportOpts {
    pub source: String,
    pub out: Option<PathBuf>,
    pub pin: bool,
    pub calc: bool,
    pub intake: bool,
    pub offline: bool,
    pub dry_run: bool,
    pub resolve_opts: ResolveOptions,
    pub lang: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct LocalPobBuildEntry {
    pub name: String,
    pub path: String,
    pub bytes: u64,
    pub modified_unix: u64,
}

/// Auto-discovers local PoB2 XML/JSON build files in `--builds-dir` or standard
/// desktop PoB2 `Builds/` folders (100% offline).
pub fn build_import_list_local(
    builds_dir: Option<&Path>,
    format: OutputFormat,
) -> Result<String, CliFailure> {
    let mut dirs = Vec::new();
    if let Some(d) = builds_dir {
        dirs.push(d.to_path_buf());
    } else if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        dirs.push(home.join("Documents/Path of Building (PoE2)/Builds"));
        dirs.push(home.join(".local/share/Path of Building (PoE2)/Builds"));
        dirs.push(home.join("Path of Building (PoE2)/Builds"));
    }

    let mut entries = Vec::new();
    let mut stack: Vec<PathBuf> = dirs.into_iter().filter(|d| d.is_dir()).collect();
    while let Some(dir) = stack.pop() {
        let Ok(rd) = fs::read_dir(&dir) else {
            continue;
        };
        for item in rd.flatten() {
            let p = item.path();
            if p.is_dir() {
                stack.push(p);
                continue;
            }
            let ext = p
                .extension()
                .and_then(|e| e.to_str())
                .map(|s| s.to_ascii_lowercase());
            if !matches!(ext.as_deref(), Some("xml" | "json" | "build")) {
                continue;
            }
            let meta = item.metadata().ok();
            let bytes = meta.as_ref().map(|m| m.len()).unwrap_or(0);
            let modified_unix = meta
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let name = p
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_string();
            entries.push(LocalPobBuildEntry {
                name,
                path: p.display().to_string(),
                bytes,
                modified_unix,
            });
        }
    }
    entries.sort_by(|a, b| {
        b.modified_unix
            .cmp(&a.modified_unix)
            .then_with(|| a.path.cmp(&b.path))
    });

    if format.is_json() {
        return format.format_json(&entries);
    }
    if format.is_csv() {
        let mut csv = CsvBuilder::new(&["name", "path", "bytes", "modified_unix"]);
        for e in &entries {
            csv.row([
                e.name.as_str(),
                e.path.as_str(),
                &e.bytes.to_string(),
                &e.modified_unix.to_string(),
            ]);
        }
        return Ok(csv.finish());
    }
    let mut out = String::new();
    let _ = writeln!(out, "local builds discovered: {}", entries.len());
    for e in &entries {
        let _ = writeln!(out, "  {} ({} B) -> {}", e.name, e.bytes, e.path);
    }
    Ok(out)
}

pub fn build_import(
    opts: &BuildImportOpts,
    format: OutputFormat,
    is_tty: bool,
) -> Result<String, CliFailure> {
    if opts.pin && opts.out.is_none() {
        return Err(CliFailure::bad_request(
            "`--use` requires `-o/--out <PATH>` so the imported build can be pinned to a file",
        ));
    }
    if (opts.calc || opts.intake) && opts.out.is_none() {
        return Err(CliFailure::bad_request(
            "`--calc` / `--intake` requires `-o/--out <PATH>` (without `-o`, stdout emits the raw `.pobr.json` document)",
        ));
    }
    let raw = if opts.source.trim().starts_with("https://")
        || opts.source.trim().starts_with("http://")
    {
        crate::live_net::fetch_public_share_url(
            opts.source.trim(),
            opts.offline,
            &crate::live_net::LiveEndpoints::default(),
        )?
    } else {
        read_source_input(&opts.source)?.0
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(CliFailure::decode_error("build input is empty"));
    }

    let (session, source_format, import_warnings) = if trimmed.starts_with('{') {
        let value: Value = serde_json::from_str(trimmed)
            .map_err(|e| CliFailure::decode_error(format!("invalid JSON build input: {e}")))?;
        let obj = value
            .as_object()
            .ok_or_else(|| CliFailure::decode_error("JSON build input must be a JSON object"))?;

        let is_saved_or_ws = is_pobr_document_json(&value);

        if is_saved_or_ws {
            let mut session = SavedSession::from_json_value(&value)?;
            if session.data_version.is_none()
                && let Some(game) = load_game_data_optional(&opts.resolve_opts)?
            {
                session.data_version = game.manifest().ok().map(|m| m.poe_version);
            }
            (session, "pobr", Vec::new())
        } else {
            let fmt = if obj.get("format").and_then(Value::as_str) == Some("wegame") {
                "wegame"
            } else {
                "build-file"
            };
            let (game, data) = load_game_and_build(&opts.resolve_opts)?;
            let data_version = game.manifest().ok().map(|m| m.poe_version);
            let locale = match opts.lang.as_deref() {
                Some(code) => Some(crate::Locale::load_from_game_data(&game, code)?),
                None => None,
            };
            let locale_session =
                std::cell::RefCell::new(LocaleSession::new(Rc::clone(&game), Rc::clone(&data)));
            let decoded = decode::decode_build_file_json(
                trimmed,
                || Ok(Rc::clone(&data)),
                || Ok(Rc::clone(&game)),
                |line| {
                    if let Some(loc) = &locale {
                        let parsed = loc.parse_line(line);
                        if parsed != line {
                            return Some(parsed);
                        }
                    }
                    let normalized = locale_session.borrow_mut().normalize_input(line).text;
                    (normalized != line).then_some(normalized)
                },
            )?;
            let (session, warnings) =
                SavedSession::from_decoded_json(&decoded, None, data_version)?;
            (session, fmt, warnings)
        }
    } else {
        let game = load_game_data_optional(&opts.resolve_opts)?;
        let classes = match &game {
            Some(g) => g.passive_tree_meta().map(|m| m.classes).unwrap_or_default(),
            None => Vec::new(),
        };
        let data_version = game
            .as_ref()
            .and_then(|g| g.manifest().ok())
            .map(|m| m.poe_version);
        let decoded = decode::decode_build_json_with_classes(trimmed, &classes)?;
        let (session, warnings) =
            SavedSession::from_decoded_json(&decoded, Some(trimmed.to_string()), data_version)?;
        (session, "code", warnings)
    };

    let (calc_summary, audit_report) = if opts.calc || opts.intake {
        let rt = RuntimeData::load(&opts.resolve_opts, opts.lang.as_deref())?;
        let calc = if opts.calc {
            Some(compute_quick_calc_summary(
                &session,
                &CalcOverrides::default(),
                &rt,
            )?)
        } else {
            None
        };
        let audit = if opts.intake {
            Some(crate::audit_cmd::run_audit_for_session(
                &session,
                &rt,
                &crate::audit_cmd::AuditCmdOpts {
                    build_source: String::new(),
                    overcap: 15.0,
                    chaos_floor: 0.0,
                    hc: false,
                    all_unmodelled: false,
                    overrides: CalcOverrides::default(),
                    resolve_opts: opts.resolve_opts.clone(),
                    lang: opts.lang.clone(),
                },
            )?)
        } else {
            None
        };
        (calc, audit)
    } else {
        (None, None)
    };

    emit_or_write_session(
        &session,
        opts.out.as_deref(),
        opts.pin,
        opts.dry_run,
        Some(source_format.to_string()),
        import_warnings,
        calc_summary,
        audit_report,
        format,
        is_tty,
    )
}

#[allow(clippy::too_many_arguments)]
fn emit_or_write_session(
    session: &SavedSession,
    out: Option<&Path>,
    pin: bool,
    dry_run: bool,
    source_format: Option<String>,
    import_warnings: Vec<Value>,
    calc: Option<QuickCalcSummary>,
    audit: Option<pobr_build::audit::AuditReport>,
    format: OutputFormat,
    is_tty: bool,
) -> Result<String, CliFailure> {
    let summary = summarize_session(session);
    if let Some(out_path) = out {
        let content = format_pretty_file(session)?;
        if !dry_run {
            atomic_write(out_path, content.as_bytes())
                .map_err(|e| CliFailure::internal(format!("write {}: {e}", out_path.display())))?;
        }
        let (pinned, pinned_path) = if pin && !dry_run {
            let (canon, _) = write_pinned_build(out_path)?;
            (true, Some(canon.display().to_string()))
        } else {
            (false, None)
        };
        let receipt = BuildWriteReceipt {
            ok: true,
            dry_run,
            path: out_path.display().to_string(),
            source_format,
            pinned,
            pinned_path,
            summary,
            import_warnings,
            calc,
            audit,
        };
        return format_write_receipt(&receipt, format);
    }

    // Without -o, stdout IS the `.pobr.json` SavedSession v1 payload.
    format.format_json_document(session, is_tty)
}

fn write_receipt_kv(receipt: &BuildWriteReceipt) -> Vec<(&'static str, String)> {
    let mut rows = vec![
        ("status", "ok".to_string()),
        (
            "action",
            if receipt.dry_run { "dry_run" } else { "wrote" }.to_string(),
        ),
        ("path", receipt.path.clone()),
    ];
    if let Some(pinned) = &receipt.pinned_path {
        rows.push(("pinned", pinned.clone()));
    }
    if let Some(src) = &receipt.source_format {
        rows.push(("source_format", src.clone()));
    }
    rows.push(("class", receipt.summary.character.class_name.clone()));
    if !receipt.summary.character.ascendancy_name.is_empty() {
        rows.push((
            "ascendancy",
            receipt.summary.character.ascendancy_name.clone(),
        ));
    }
    rows.push(("level", receipt.summary.character.level.to_string()));
    if let Some(ver) = &receipt.summary.data_version {
        rows.push(("data_version", ver.clone()));
    }
    if !receipt.import_warnings.is_empty() {
        rows.push(("import_warnings", receipt.import_warnings.len().to_string()));
    }
    if let Some(c) = &receipt.calc {
        append_quick_calc_kv(&mut rows, c);
    }
    rows
}

fn format_write_receipt(
    receipt: &BuildWriteReceipt,
    format: OutputFormat,
) -> Result<String, CliFailure> {
    match format {
        OutputFormat::JsonPretty | OutputFormat::JsonCompact => format.format_json(receipt),
        OutputFormat::Csv => Ok(render_kv_csv(write_receipt_kv(receipt))),
        OutputFormat::Auto | OutputFormat::Text => {
            let mut out = render_kv_text(write_receipt_kv(receipt));
            if let Some(audit) = &receipt.audit {
                out.push_str("\n--- intake audit ---\n");
                out.push_str(&crate::audit_cmd::format_audit_report(
                    audit,
                    OutputFormat::Text,
                )?);
            }
            Ok(out)
        }
    }
}

// ---------------------------------------------------------------------------
// 3. `pobr build export`
// ---------------------------------------------------------------------------

pub struct BuildExportOpts {
    pub build_source: String,
    pub export_format: ExportFormat,
    pub name: Option<String>,
    pub all_loadouts: bool,
    pub out: Option<PathBuf>,
    pub dry_run: bool,
    pub resolve_opts: ResolveOptions,
    pub lang: Option<String>,
}

pub fn build_export(
    opts: &BuildExportOpts,
    format: OutputFormat,
    is_tty: bool,
) -> Result<String, CliFailure> {
    let (session, source_path) = read_session_input(&opts.build_source)?;

    match opts.export_format {
        ExportFormat::Pobr => {
            if let Some(out_path) = &opts.out {
                let content = format_pretty_file(&session)?;
                if !opts.dry_run {
                    atomic_write(out_path, content.as_bytes()).map_err(|e| {
                        CliFailure::internal(format!("write {}: {e}", out_path.display()))
                    })?;
                }
                let receipt = json!({
                    "ok": true,
                    "format": "pobr",
                    "dry_run": opts.dry_run,
                    "path": out_path.display().to_string(),
                    "bytes": content.len(),
                });
                return format_simple_export_receipt(
                    "pobr",
                    out_path,
                    content.len(),
                    opts.dry_run,
                    &receipt,
                    format,
                );
            }
            format.format_json_document(&session, is_tty)
        }
        ExportFormat::Code => {
            let code = encode_session_to_code(&session, &opts.resolve_opts, opts.lang.as_deref())?;
            if let Some(out_path) = &opts.out {
                let mut payload = code.clone();
                payload.push('\n');
                if !opts.dry_run {
                    atomic_write(out_path, payload.as_bytes()).map_err(|e| {
                        CliFailure::internal(format!("write {}: {e}", out_path.display()))
                    })?;
                }
                let receipt = json!({
                    "ok": true,
                    "format": "code",
                    "dry_run": opts.dry_run,
                    "path": out_path.display().to_string(),
                    "bytes": payload.len(),
                });
                return format_simple_export_receipt(
                    "code",
                    out_path,
                    payload.len(),
                    opts.dry_run,
                    &receipt,
                    format,
                );
            }
            match format {
                OutputFormat::JsonPretty | OutputFormat::JsonCompact => {
                    format.format_json(&json!({ "format": "code", "code": code }))
                }
                OutputFormat::Csv => {
                    let mut csv = CsvBuilder::new(&["format", "code"]);
                    csv.row(["code", code.as_str()]);
                    Ok(csv.finish())
                }
                OutputFormat::Auto | OutputFormat::Text => Ok(code),
            }
        }
        ExportFormat::BuildFile => {
            let (game, data) = load_game_and_build(&opts.resolve_opts)?;
            let locale = match opts.lang.as_deref() {
                Some(code) => Some(crate::Locale::load_from_game_data(&game, code)?),
                None => None,
            };
            let code = encode_session_with_loaded(&session, &game, &data, locale.as_ref())?;
            let export_name = opts
                .name
                .clone()
                .or_else(|| {
                    source_path
                        .as_deref()
                        .and_then(|p| p.file_stem())
                        .and_then(|s| s.to_str())
                        .map(|s| s.trim_end_matches(".pobr").to_string())
                        .filter(|s| !s.is_empty())
                })
                .unwrap_or_else(|| session.state.character.class_name.clone());

            let req = json!({
                "code": code,
                "name": export_name,
                "all_loadouts": opts.all_loadouts,
                "source": session.state.planner_source,
            });
            let raw_export = decode::encode_build_file_json(
                &req.to_string(),
                || Ok(Rc::clone(&data)),
                || Ok(Rc::clone(&game)),
            )?;
            let payload: PlannerExportPayload = serde_json::from_str(&raw_export)?;

            if let Some(out_path) = &opts.out {
                let mut written = Vec::new();
                if payload.files.len() == 1 && !out_path.is_dir() {
                    let file = &payload.files[0];
                    if !opts.dry_run {
                        atomic_write(out_path, file.content.as_bytes()).map_err(|e| {
                            CliFailure::internal(format!("write {}: {e}", out_path.display()))
                        })?;
                    }
                    written.push((
                        file.filename.clone(),
                        out_path.display().to_string(),
                        file.content.len(),
                    ));
                } else {
                    if out_path.is_file() {
                        return Err(CliFailure::bad_request(
                            "--all-loadouts produced multiple .build files; pass a directory to --out",
                        ));
                    }
                    for file in &payload.files {
                        if file.filename.contains(['/', '\\', '\0']) || file.filename == ".." {
                            return Err(CliFailure::internal(format!(
                                "unsafe export filename: {:?}",
                                file.filename
                            )));
                        }
                        let dest = out_path.join(&file.filename);
                        if !opts.dry_run {
                            atomic_write(&dest, file.content.as_bytes()).map_err(|e| {
                                CliFailure::internal(format!("write {}: {e}", dest.display()))
                            })?;
                        }
                        written.push((
                            file.filename.clone(),
                            dest.display().to_string(),
                            file.content.len(),
                        ));
                    }
                }
                let json_files: Vec<Value> = written
                    .iter()
                    .map(|(filename, path, bytes)| {
                        json!({ "filename": filename, "path": path, "bytes": bytes })
                    })
                    .collect();
                let receipt = json!({
                    "ok": true,
                    "format": "build-file",
                    "dry_run": opts.dry_run,
                    "files": json_files,
                    "warnings": payload.warnings,
                });
                return match format {
                    OutputFormat::JsonPretty | OutputFormat::JsonCompact => {
                        format.format_json(&receipt)
                    }
                    OutputFormat::Csv => {
                        let mut csv = CsvBuilder::new(&["filename", "path", "bytes", "dry_run"]);
                        for (filename, path, bytes) in &written {
                            csv.row([
                                filename.as_str(),
                                path.as_str(),
                                &bytes.to_string(),
                                if opts.dry_run { "true" } else { "false" },
                            ]);
                        }
                        Ok(csv.finish())
                    }
                    OutputFormat::Auto | OutputFormat::Text => {
                        let mut rows = vec![
                            ("status", "ok".to_string()),
                            ("format", "build-file".to_string()),
                            (
                                "action",
                                if opts.dry_run { "dry_run" } else { "wrote" }.to_string(),
                            ),
                            ("files", written.len().to_string()),
                        ];
                        if let Some((_, path, _)) = written.first()
                            && written.len() == 1
                        {
                            rows.push(("path", path.clone()));
                        }
                        if !payload.warnings.is_empty() {
                            rows.push(("warnings", payload.warnings.len().to_string()));
                        }
                        Ok(render_kv_text(rows))
                    }
                };
            }

            match format {
                OutputFormat::JsonPretty | OutputFormat::JsonCompact => {
                    format.format_json(&json!({
                        "format": "build-file",
                        "files": payload.files,
                        "warnings": payload.warnings,
                    }))
                }
                OutputFormat::Csv => {
                    let mut csv = CsvBuilder::new(&["filename", "bytes"]);
                    for f in &payload.files {
                        csv.row([f.filename.as_str(), &f.content.len().to_string()]);
                    }
                    Ok(csv.finish())
                }
                OutputFormat::Auto | OutputFormat::Text => Ok(payload
                    .files
                    .first()
                    .map(|f| f.content.clone())
                    .unwrap_or_default()),
            }
        }
    }
}

fn format_simple_export_receipt(
    kind: &str,
    path: &Path,
    bytes: usize,
    dry_run: bool,
    json_val: &Value,
    format: OutputFormat,
) -> Result<String, CliFailure> {
    let rows = vec![
        ("status", "ok".to_string()),
        ("format", kind.to_string()),
        (
            "action",
            if dry_run { "dry_run" } else { "wrote" }.to_string(),
        ),
        ("path", path.display().to_string()),
        ("bytes", bytes.to_string()),
    ];
    match format {
        OutputFormat::JsonPretty | OutputFormat::JsonCompact => format.format_json(json_val),
        OutputFormat::Csv => Ok(render_kv_csv(rows)),
        OutputFormat::Auto | OutputFormat::Text => Ok(render_kv_text(rows)),
    }
}

fn encode_session_to_code(
    session: &SavedSession,
    resolve_opts: &ResolveOptions,
    lang: Option<&str>,
) -> Result<String, CliFailure> {
    let (game, data) = load_game_and_build(resolve_opts)?;
    let locale = match lang {
        Some(code) => Some(crate::Locale::load_from_game_data(&game, code)?),
        None => None,
    };
    encode_session_with_loaded(session, &game, &data, locale.as_ref())
}

fn encode_session_with_loaded(
    session: &SavedSession,
    game: &Rc<GameData>,
    data: &Rc<BuildData>,
    locale: Option<&crate::Locale>,
) -> Result<String, CliFailure> {
    let req_json = session.to_encode_request_json().to_string();
    let code = encode::encode_build_json(
        &req_json,
        || Ok(Rc::clone(data)),
        || Ok(Rc::clone(game)),
        |text| match locale {
            Some(loc) => loc.parse_text(text).0,
            None => text.to_string(),
        },
    )?;
    Ok(code)
}

// ---------------------------------------------------------------------------
// 4. `pobr build show`
// ---------------------------------------------------------------------------

pub fn build_show(
    build_source: &str,
    full: bool,
    format: OutputFormat,
    is_tty: bool,
) -> Result<String, CliFailure> {
    let (session, _) = read_session_input(build_source)?;
    if full {
        return format.format_json_document(&session, is_tty);
    }
    let summary = summarize_session(&session);
    match format {
        OutputFormat::JsonPretty | OutputFormat::JsonCompact => format.format_json(&summary),
        OutputFormat::Csv => Ok(render_kv_csv(show_kv(&summary))),
        OutputFormat::Auto | OutputFormat::Text => Ok(render_show_summary_text(&summary)),
    }
}

// ---------------------------------------------------------------------------
// 4b. `pobr build use`, `pobr build unuse`, `pobr build status`
// ---------------------------------------------------------------------------

pub fn build_use(path: &Path, format: OutputFormat) -> Result<String, CliFailure> {
    if path.is_dir() {
        return Err(CliFailure::bad_request(format!(
            "{} is a directory; pass an editable build file (`.pobr.json`, `pobr-build`, or `BuildWorkspace`)",
            path.display()
        )));
    }
    if !path.is_file() {
        return Err(CliFailure::bad_request(format!(
            "build file not found: {}",
            path.display()
        )));
    }
    let canonical = fs::canonicalize(path)
        .map_err(|e| CliFailure::bad_request(format!("cannot resolve {}: {e}", path.display())))?;
    let canon_str = canonical.to_str().ok_or_else(|| {
        CliFailure::bad_request(format!(
            "cannot pin non-UTF-8 build path: {}",
            canonical.display()
        ))
    })?;
    let doc = BuildDoc::open_editable(canon_str)?;
    let summary = summarize_session(doc.session()?);
    let (pinned_canon, state_file) = write_pinned_build(&canonical)?;
    let env_override = std::env::var("POBR_BUILD")
        .ok()
        .filter(|v| !v.trim().is_empty());

    let receipt = BuildUseReceipt {
        ok: true,
        action: "pinned",
        path: pinned_canon.display().to_string(),
        state_file: state_file.display().to_string(),
        env_override,
        summary,
    };
    if format.is_json() {
        return format.format_json(&receipt);
    }
    let asc = if receipt.summary.character.ascendancy_name.is_empty() {
        "Unascended"
    } else {
        receipt.summary.character.ascendancy_name.as_str()
    };
    let mut rows = vec![
        ("status", "ok".to_string()),
        ("action", "pinned".to_string()),
        ("path", receipt.path.clone()),
        ("state_file", receipt.state_file.clone()),
        (
            "character",
            format!(
                "Lv{} {} ({asc})",
                receipt.summary.character.level, receipt.summary.character.class_name
            ),
        ),
        ("counts", format_counts_line(&receipt.summary.counts)),
    ];
    if let Some(env_val) = &receipt.env_override {
        rows.push((
            "note",
            format!("POBR_BUILD={env_val} is set in this shell and takes precedence over the pinned default"),
        ));
    }
    match format {
        OutputFormat::Csv => Ok(render_kv_csv(rows)),
        OutputFormat::Auto | OutputFormat::Text => Ok(render_kv_text(rows)),
        OutputFormat::JsonPretty | OutputFormat::JsonCompact => unreachable!(),
    }
}

pub fn build_unuse(format: OutputFormat) -> Result<String, CliFailure> {
    let (cleared, previous_path, state_file) = clear_pinned_build()?;
    let receipt = BuildUnuseReceipt {
        ok: true,
        action: if cleared { "unpinned" } else { "already_unset" },
        cleared,
        previous_path: previous_path.map(|p| p.display().to_string()),
        state_file: state_file.map(|p| p.display().to_string()),
    };
    if format.is_json() {
        return format.format_json(&receipt);
    }
    let mut rows = vec![
        ("status", "ok".to_string()),
        ("action", receipt.action.to_string()),
    ];
    if let Some(prev) = &receipt.previous_path {
        rows.push(("previous_path", prev.clone()));
    }
    if let Some(sf) = &receipt.state_file {
        rows.push(("state_file", sf.clone()));
    }
    match format {
        OutputFormat::Csv => Ok(render_kv_csv(rows)),
        OutputFormat::Auto | OutputFormat::Text => Ok(render_kv_text(rows)),
        OutputFormat::JsonPretty | OutputFormat::JsonCompact => unreachable!(),
    }
}

pub struct BuildStatusOpts {
    pub explicit_source: Option<(String, BuildTargetSource)>,
    pub calc: bool,
    pub overrides: CalcOverrides,
    pub resolve_opts: ResolveOptions,
    pub lang: Option<String>,
}

fn extract_workspace_selection_readonly(target: &str) -> (Option<String>, Option<String>) {
    if target == "-" || !Path::new(target).is_file() {
        return (None, None);
    }
    let Ok(raw) = fs::read_to_string(target) else {
        return (None, None);
    };
    let Ok(val) = serde_json::from_str::<Value>(&raw) else {
        return (None, None);
    };
    let is_ws = val.as_object().is_some_and(|o| {
        o.contains_key("workspace") || (o.contains_key("builds") && o.contains_key("activeBuild"))
    });
    if !is_ws {
        return (None, None);
    }
    let Ok(ws) = WorkspaceFile::from_json_value(&val) else {
        return (None, None);
    };
    let build_name = ws.workspace.active_build().ok().map(|b| {
        if b.name.trim().is_empty() {
            b.id.clone()
        } else {
            b.name.clone()
        }
    });
    let stage_name = ws.workspace.active_stage().ok().map(|s| {
        if s.name.trim().is_empty() {
            s.id.clone()
        } else {
            s.name.clone()
        }
    });
    (build_name, stage_name)
}

pub fn build_status(opts: &BuildStatusOpts, format: OutputFormat) -> Result<String, CliFailure> {
    let state_file = active_build_state_path().map(|p| p.display().to_string());
    let pinned_pb = read_pinned_build();
    let pinned_exists = pinned_pb.as_ref().is_some_and(|p| p.is_file());
    let pinned_path = pinned_pb.as_ref().map(|p| p.display().to_string());

    let (target, source) = match &opts.explicit_source {
        Some((t, src)) => (Some(t.clone()), *src),
        None => match &pinned_path {
            Some(p) => (Some(p.clone()), BuildTargetSource::Pinned),
            None => (None, BuildTargetSource::None),
        },
    };
    let overridden = source != BuildTargetSource::Pinned
        && source != BuildTargetSource::None
        && pinned_path.is_some();

    let Some(target_str) = target else {
        if opts.calc {
            return Err(CliFailure::bad_request(
                "no active build to calculate; pass a build path, `-b <PATH>`, or pin one with `pobr build use <PATH>`",
            ));
        }
        let report = BuildStatusReport {
            active: false,
            source: BuildTargetSource::None,
            target: None,
            pinned_path: None,
            pinned_exists: false,
            overridden: false,
            state_file: state_file.clone(),
            workspace_build: None,
            workspace_stage: None,
            summary: None,
            calc: None,
        };
        if format.is_json() {
            return format.format_json(&report);
        }
        let mut rows = vec![("active", "none".to_string())];
        if let Some(sf) = state_file {
            rows.push(("state_file", sf));
        }
        if format.is_csv() {
            rows.push(("source", "none".to_string()));
            return Ok(render_kv_csv(rows));
        }
        rows.push((
            "hint",
            "pin a build with `pobr build use <path>` (or pass `-b <path>` / set POBR_BUILD)"
                .to_string(),
        ));
        return Ok(render_kv_text(rows));
    };

    if source == BuildTargetSource::Pinned && !pinned_exists {
        if opts.calc {
            return Err(CliFailure::bad_request(format!(
                "pinned build file no longer exists: {target_str}; run `pobr build unuse` to clear or `pobr build use <PATH>` to switch"
            )));
        }
        let report = BuildStatusReport {
            active: false,
            source: BuildTargetSource::Pinned,
            target: Some(target_str.clone()),
            pinned_path: Some(target_str.clone()),
            pinned_exists: false,
            overridden: false,
            state_file: state_file.clone(),
            workspace_build: None,
            workspace_stage: None,
            summary: None,
            calc: None,
        };
        if format.is_json() {
            return format.format_json(&report);
        }
        let mut rows = vec![
            ("active", "missing".to_string()),
            ("source", "pinned".to_string()),
            ("path", target_str),
            ("exists", "false".to_string()),
        ];
        if let Some(sf) = state_file {
            rows.push(("state_file", sf));
        }
        if format.is_csv() {
            return Ok(render_kv_csv(rows));
        }
        rows.push((
            "hint",
            "pinned file no longer exists; run `pobr build unuse` or `pobr build use <path>`"
                .to_string(),
        ));
        return Ok(render_kv_text(rows));
    }

    let (session, calc_summary) = if opts.calc {
        let rt = RuntimeData::load(&opts.resolve_opts, opts.lang.as_deref())?;
        let session = BuildDoc::load_readonly(&target_str, Some(&rt))?;
        let calc = compute_quick_calc_summary(&session, &opts.overrides, &rt)?;
        (session, Some(calc))
    } else {
        let session = match BuildDoc::load_readonly(&target_str, None) {
            Ok(s) => s,
            Err(_) => {
                let rt = RuntimeData::load(&opts.resolve_opts, opts.lang.as_deref())?;
                BuildDoc::load_readonly(&target_str, Some(&rt))?
            }
        };
        (session, None)
    };
    let (workspace_build, workspace_stage) = extract_workspace_selection_readonly(&target_str);
    let summary = summarize_session(&session);

    let report = BuildStatusReport {
        active: true,
        source,
        target: Some(target_str.clone()),
        pinned_path: pinned_path.clone(),
        pinned_exists,
        overridden,
        state_file: state_file.clone(),
        workspace_build: workspace_build.clone(),
        workspace_stage: workspace_stage.clone(),
        summary: Some(summary.clone()),
        calc: calc_summary.clone(),
    };
    if format.is_json() {
        return format.format_json(&report);
    }

    if format.is_csv() {
        let mut rows = vec![
            ("active", "true".to_string()),
            ("source", source.as_str().to_string()),
            ("target", target_str),
        ];
        if let Some(pinned) = &pinned_path {
            rows.push(("pinned_path", pinned.clone()));
            rows.push(("overridden", overridden.to_string()));
        }
        if let (Some(wb), Some(ws)) = (&workspace_build, &workspace_stage) {
            rows.push(("workspace", format!("{wb} / {ws}")));
        }
        rows.extend(show_kv(&summary));
        if let Some(c) = &calc_summary {
            append_quick_calc_kv(&mut rows, c);
        }
        return Ok(render_kv_csv(rows));
    }

    let mut out = String::new();
    let _ = writeln!(out, "active: {target_str} (source: {})", source.as_str());
    if overridden && let Some(pinned) = &pinned_path {
        let state = if pinned_exists {
            "unchanged"
        } else {
            "missing"
        };
        let _ = writeln!(out, "pinned: {pinned} ({state})");
    }
    if let (Some(wb), Some(ws)) = (&workspace_build, &workspace_stage) {
        let _ = writeln!(out, "workspace: {wb} / {ws}");
    }
    let asc = if summary.character.ascendancy_name.is_empty() {
        "Unascended"
    } else {
        summary.character.ascendancy_name.as_str()
    };
    let _ = writeln!(
        out,
        "character: Lv{} {} ({asc})",
        summary.character.level, summary.character.class_name
    );
    let _ = writeln!(
        out,
        "data_version: {} · tree_version: {} · weapon_set: {} · enemy_tier: {}",
        summary.data_version.as_deref().unwrap_or("-"),
        summary.tree_version.as_deref().unwrap_or("-"),
        summary.active_weapon_set,
        summary.enemy_tier.as_deref().unwrap_or("pinnacle"),
    );
    let _ = writeln!(out, "counts: {}", format_counts_line(&summary.counts));
    if calc_summary.is_none()
        && let Some(main_skill) = summary
            .skills
            .iter()
            .find(|s| s.main)
            .or_else(|| summary.skills.first())
    {
        let state = if main_skill.enabled {
            ""
        } else {
            " [disabled]"
        };
        let _ = writeln!(
            out,
            "main_skill: [{}] {}{state}",
            main_skill.index,
            main_skill.gems.join(" + ")
        );
    }
    if !summary.notes_preview.is_empty() {
        let _ = writeln!(out, "notes: {}", summary.notes_preview);
    }
    if let Some(c) = &calc_summary {
        out.push_str(&render_quick_calc_lines(c));
        if c.dps == 0.0 && summary.counts.socket_groups > 1 {
            let _ = writeln!(
                out,
                "hint: main skill has 0 DPS; run `pobr calc skills` and `pobr skill set-main <group>`"
            );
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// 5. `pobr build notes`
// ---------------------------------------------------------------------------

pub struct BuildNotesOpts {
    pub build_source: String,
    pub set_text: Option<String>,
    pub set_file: Option<PathBuf>,
    pub out: Option<PathBuf>,
    pub dry_run: bool,
}

pub fn build_notes(
    opts: &BuildNotesOpts,
    format: OutputFormat,
    is_tty: bool,
) -> Result<String, CliFailure> {
    let new_notes = match (&opts.set_text, &opts.set_file) {
        (Some(text), None) => Some(text.clone()),
        (None, Some(path)) => Some(
            fs::read_to_string(path)
                .map_err(|e| CliFailure::bad_request(format!("read {}: {e}", path.display())))?,
        ),
        (None, None) => None,
        (Some(_), Some(_)) => {
            return Err(CliFailure::bad_request(
                "specify at most one of --set and --file",
            ));
        }
    };

    let Some(updated_notes) = new_notes else {
        let (raw, _) = read_source_input(&opts.build_source)?;
        let session = SavedSession::parse_json(&raw)?;
        return match format {
            OutputFormat::JsonPretty | OutputFormat::JsonCompact => {
                format.format_json(&NotesReadOutput {
                    notes: session.notes,
                    annotations: session.state.annotations,
                })
            }
            OutputFormat::Csv => {
                let mut csv = CsvBuilder::new(&["kind", "key", "text"]);
                csv.row(["overview", "", session.notes.as_str()]);
                for (k, v) in &session.state.annotations {
                    csv.row(["annotation", k.as_str(), v.as_str()]);
                }
                Ok(csv.finish())
            }
            OutputFormat::Auto | OutputFormat::Text => Ok(session.notes),
        };
    };

    let mut doc = BuildDoc::open_editable(&opts.build_source)?;
    doc.session_mut()?.notes = updated_notes.clone();
    let (dest, serialized) = doc.persist(opts.out.as_deref(), opts.dry_run)?;

    if let Some(path) = dest {
        let receipt = NotesWriteReceipt {
            ok: true,
            dry_run: opts.dry_run,
            path: Some(path.display().to_string()),
            notes: updated_notes,
        };
        let rows = vec![
            ("status", "ok".to_string()),
            (
                "action",
                if opts.dry_run { "dry_run" } else { "updated" }.to_string(),
            ),
            ("path", path.display().to_string()),
            ("bytes", receipt.notes.len().to_string()),
        ];
        return match format {
            OutputFormat::JsonPretty | OutputFormat::JsonCompact => format.format_json(&receipt),
            OutputFormat::Csv => Ok(render_kv_csv(rows)),
            OutputFormat::Auto | OutputFormat::Text => Ok(render_kv_text(rows)),
        };
    }

    let val: Value = serde_json::from_str(&serialized)?;
    format.format_json_document(&val, is_tty)
}

// ---------------------------------------------------------------------------
// 6. `pobr build workspace`
// ---------------------------------------------------------------------------

pub enum WorkspaceOp {
    List,
    Select {
        build: String,
        stage: Option<String>,
    },
    Add {
        name: String,
        from: Option<String>,
        class_name: Option<String>,
        ascendancy_name: Option<String>,
        level: u32,
        resolve_opts: ResolveOptions,
    },
    Dup {
        target: Option<String>,
        name: String,
        stage: bool,
    },
    Rename {
        target: Option<String>,
        name: String,
        stage: Option<Option<String>>,
    },
    Rm {
        target: Option<String>,
        stage: Option<Option<String>>,
    },
}

pub struct WorkspaceOpts {
    pub workspace_source: String,
    pub op: WorkspaceOp,
    pub out: Option<PathBuf>,
    pub dry_run: bool,
}

pub fn summarize_workspace(ws: &BuildWorkspace) -> WorkspaceListReport {
    let builds = ws
        .builds
        .iter()
        .map(|b| {
            let is_active_build = b.id == ws.active_build;
            let stages = b
                .stages
                .iter()
                .map(|s| WorkspaceStageSummary {
                    id: s.id.clone(),
                    name: s.name.clone(),
                    active: s.id == b.active_stage,
                    character: s.saved.state.character.clone(),
                    data_version: s.saved.data_version.clone(),
                    draft_count: s.drafts.len(),
                })
                .collect();
            WorkspaceBuildSummary {
                id: b.id.clone(),
                name: b.name.clone(),
                active: is_active_build,
                active_stage: b.active_stage.clone(),
                has_baseline: b.baseline.is_some(),
                stages,
            }
        })
        .collect();
    WorkspaceListReport {
        version: ws.version,
        active_build: ws.active_build.clone(),
        builds,
    }
}

pub fn format_workspace_list(
    report: &WorkspaceListReport,
    format: OutputFormat,
) -> Result<String, CliFailure> {
    match format {
        OutputFormat::JsonPretty | OutputFormat::JsonCompact => format.format_json(report),
        OutputFormat::Auto | OutputFormat::Csv => {
            let mut csv = CsvBuilder::new(&[
                "build_id",
                "build_name",
                "active_build",
                "stage_id",
                "stage_name",
                "active_stage",
                "level",
                "class",
                "ascendancy",
                "data_version",
                "drafts",
            ]);
            for b in &report.builds {
                for st in &b.stages {
                    csv.row([
                        b.id.as_str(),
                        b.name.as_str(),
                        if b.active { "true" } else { "false" },
                        st.id.as_str(),
                        st.name.as_str(),
                        if st.active { "true" } else { "false" },
                        &st.character.level.to_string(),
                        st.character.class_name.as_str(),
                        st.character.ascendancy_name.as_str(),
                        st.data_version.as_deref().unwrap_or(""),
                        &st.draft_count.to_string(),
                    ]);
                }
            }
            Ok(csv.finish())
        }
        OutputFormat::Text => {
            let mut s = String::new();
            for b in &report.builds {
                let bm = if b.active { "*" } else { " " };
                let bname = if b.name.is_empty() {
                    "(unnamed)"
                } else {
                    b.name.as_str()
                };
                let _ = writeln!(s, "{bm} {} [{}]", bname, b.id);
                for st in &b.stages {
                    let sm = if b.active && st.active {
                        "*"
                    } else if st.active {
                        "+"
                    } else {
                        " "
                    };
                    let sname = if st.name.is_empty() {
                        "default"
                    } else {
                        st.name.as_str()
                    };
                    let _ = writeln!(
                        s,
                        "  {sm} {} [{}] · Lv{} {}",
                        sname, st.id, st.character.level, st.character.class_name
                    );
                }
            }
            Ok(s)
        }
    }
}

pub fn build_workspace(
    opts: &WorkspaceOpts,
    format: OutputFormat,
    is_tty: bool,
) -> Result<String, CliFailure> {
    let (raw, source_path) = read_source_input(&opts.workspace_source)?;
    let mut ws_file = WorkspaceFile::parse_json(&raw)?;

    let dest = opts.out.as_deref().or(source_path.as_deref());
    let mutation = match &opts.op {
        WorkspaceOp::List => {
            let report = summarize_workspace(&ws_file.workspace);
            return format_workspace_list(&report, format);
        }
        WorkspaceOp::Select { build, stage } => {
            let (bid, sid) = ws_file.workspace.select(build, stage.as_deref())?;
            WorkspaceMutation {
                op: "select",
                target_build: Some(bid),
                target_stage: Some(sid),
            }
        }
        WorkspaceOp::Add {
            name,
            from,
            class_name,
            ascendancy_name,
            level,
            resolve_opts,
        } => {
            let saved = if let Some(src) = from {
                read_session_input(src)?.0
            } else {
                let fallback_class = ws_file
                    .workspace
                    .active_stage()
                    .map(|s| s.saved.state.character.class_name.clone())
                    .unwrap_or_else(|_| "Warrior".to_string());
                let game = load_game_data_optional(resolve_opts)?;
                let (chosen_class, chosen_asc) = if let Some(g) = &game {
                    let cls_req = class_name.as_deref().or(Some(fallback_class.as_str()));
                    resolve_class_and_ascendancy(g, cls_req, ascendancy_name.as_deref())?
                } else {
                    let asc = ascendancy_name
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("none"))
                        .unwrap_or("")
                        .to_string();
                    (class_name.clone().unwrap_or(fallback_class), asc)
                };
                let data_ver = game
                    .as_ref()
                    .and_then(|g| g.manifest().ok())
                    .map(|m| m.poe_version);
                let tree_ver = game
                    .as_ref()
                    .and_then(|g| g.tree_version().ok())
                    .map(str::to_string);
                SavedSession::new_blank(chosen_class, chosen_asc, *level, tree_ver, data_ver, "")?
            };
            let (bid, sid) = ws_file.workspace.add_build(name, saved)?;
            WorkspaceMutation {
                op: "add",
                target_build: Some(bid),
                target_stage: Some(sid),
            }
        }
        WorkspaceOp::Dup {
            target,
            name,
            stage,
        } => {
            let (target_build, target_stage) = if *stage {
                let (bid, sid) = ws_file.workspace.duplicate_stage(target.as_deref(), name)?;
                (Some(bid), Some(sid))
            } else {
                let bid = ws_file.workspace.duplicate_build(target.as_deref(), name)?;
                (Some(bid), None)
            };
            WorkspaceMutation {
                op: "dup",
                target_build,
                target_stage,
            }
        }
        WorkspaceOp::Rename {
            target,
            name,
            stage,
        } => {
            let (target_build, target_stage) = match stage {
                Some(stage_sel) => {
                    let (bid, sid) = ws_file.workspace.rename_stage(
                        target.as_deref(),
                        stage_sel.as_deref(),
                        name,
                    )?;
                    (Some(bid), Some(sid))
                }
                None => {
                    let bid = ws_file.workspace.rename_build(target.as_deref(), name)?;
                    (Some(bid), None)
                }
            };
            WorkspaceMutation {
                op: "rename",
                target_build,
                target_stage,
            }
        }
        WorkspaceOp::Rm { target, stage } => {
            let (target_build, target_stage) = match stage {
                Some(stage_sel) => {
                    let (bid, removed_stage, _) = ws_file
                        .workspace
                        .remove_stage(target.as_deref(), stage_sel.as_deref())?;
                    (Some(bid), Some(removed_stage))
                }
                None => {
                    let (removed_build, _) = ws_file.workspace.remove_build(target.as_deref())?;
                    (Some(removed_build), None)
                }
            };
            WorkspaceMutation {
                op: "rm",
                target_build,
                target_stage,
            }
        }
    };

    write_workspace_mutation(&ws_file, mutation, dest, opts.dry_run, format, is_tty)
}

struct WorkspaceMutation {
    op: &'static str,
    target_build: Option<String>,
    target_stage: Option<String>,
}

fn write_workspace_mutation(
    ws_file: &WorkspaceFile,
    mutation: WorkspaceMutation,
    dest: Option<&Path>,
    dry_run: bool,
    format: OutputFormat,
    is_tty: bool,
) -> Result<String, CliFailure> {
    let serialized = ws_file.to_pretty_json()?;
    if let Some(path) = dest {
        if !dry_run {
            atomic_write(path, serialized.as_bytes())
                .map_err(|e| CliFailure::internal(format!("write {}: {e}", path.display())))?;
        }
        let active_build = ws_file.workspace.active_build.clone();
        let active_stage = ws_file.workspace.active_stage()?.id.clone();
        let receipt = WorkspaceMutationReceipt {
            ok: true,
            op: mutation.op,
            dry_run,
            path: Some(path.display().to_string()),
            active_build,
            active_stage,
            target_build: mutation.target_build,
            target_stage: mutation.target_stage,
            build_count: ws_file.workspace.builds.len(),
        };
        let mut rows = vec![
            ("status", "ok".to_string()),
            ("op", mutation.op.to_string()),
            (
                "action",
                if dry_run { "dry_run" } else { "updated" }.to_string(),
            ),
            ("path", path.display().to_string()),
            ("active_build", receipt.active_build.clone()),
            ("active_stage", receipt.active_stage.clone()),
            ("builds", receipt.build_count.to_string()),
        ];
        if let Some(tb) = &receipt.target_build {
            rows.push(("target_build", tb.clone()));
        }
        if let Some(ts) = &receipt.target_stage {
            rows.push(("target_stage", ts.clone()));
        }
        return match format {
            OutputFormat::JsonPretty | OutputFormat::JsonCompact => format.format_json(&receipt),
            OutputFormat::Csv => Ok(render_kv_csv(rows)),
            OutputFormat::Auto | OutputFormat::Text => Ok(render_kv_text(rows)),
        };
    }

    let val = ws_file.to_json_value()?;
    format.format_json_document(&val, is_tty)
}
