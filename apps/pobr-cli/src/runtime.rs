//! Shared runtime helpers for `pobr` subcommands: lazy game/build data
//! loading, `.pobr.json` / workspace document loading & atomic persistence,
//! slot normalization, and formatting utilities.

use std::cell::{OnceCell, RefCell};
use std::collections::BTreeMap;
use std::fs;
use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use pobr_build::BuildData;
use pobr_build::api::decode;
use pobr_build::api::request::{CalculateBuildRequest, apply_request_overrides_with};
use pobr_build::api::web_data::{self, WebDataCache};
use pobr_build::locale::LocaleSession;
use pobr_data::catalog::SkillGemDef;
use pobr_data::item::{EquipmentSlot, LimbSlot, SquireSlot};
use pobr_gamedata::{GameData, ResolveOptions, resolve_data_location};
use serde::Serialize;
use serde_json::Value;

use crate::Locale;
use crate::error::CliFailure;
use crate::io::{acquire_file_lock, atomic_write, file_lock_key, read_stdin};
use crate::output::{OutputFormat, render_kv_csv, render_kv_text};
use crate::session::{LocalBuildFile, SavedSession, WorkspaceFile};

/// Loaded game + build data alongside locale and Web catalog caches.
pub struct RuntimeData {
    pub game: Rc<GameData>,
    pub data: Rc<BuildData>,
    pub locale_session: RefCell<LocaleSession>,
    pub web_cache: RefCell<WebDataCache>,
    pub locale: Option<Locale>,
    pub lang: Option<String>,
    gem_display_names: OnceCell<BTreeMap<String, String>>,
}

impl RuntimeData {
    pub fn load(resolve_opts: &ResolveOptions, lang: Option<&str>) -> Result<Self, CliFailure> {
        let resolved = resolve_data_location(resolve_opts)?;
        let game = Rc::new(resolved.load()?);
        let data = Rc::new(BuildData::load(&game)?);
        let locale = match lang {
            Some(code) => Some(Locale::load_from_game_data(&game, code)?),
            None => None,
        };
        let locale_session = RefCell::new(LocaleSession::new(Rc::clone(&game), Rc::clone(&data)));
        Ok(Self {
            game,
            data,
            locale_session,
            web_cache: RefCell::new(WebDataCache::default()),
            locale,
            lang: lang.map(str::to_string),
            gem_display_names: OnceCell::new(),
        })
    }

    pub fn load_game_only(resolve_opts: &ResolveOptions) -> Result<Rc<GameData>, CliFailure> {
        let resolved = resolve_data_location(resolve_opts)?;
        Ok(Rc::new(resolved.load()?))
    }

    /// Normalizes localized/clipboard item or modifier text into canonical English.
    pub fn localize_input(&self, text: &str) -> String {
        if let Some(loc) = &self.locale {
            let parsed = loc.parse_text(text).0;
            if parsed != text {
                return parsed;
            }
        }
        let mut session = self.locale_session.borrow_mut();
        pobr_build::api::localize_input_text_with_session(&mut session, text)
    }

    /// Translates one WeGame (`zh-CN`) modifier line into canonical English.
    pub fn translate_wegame_line(&self, line: &str) -> Option<String> {
        if let Some(loc) = &self.locale {
            let parsed = loc.parse_line(line);
            if parsed != line {
                return Some(parsed);
            }
        }
        self.locale_session
            .borrow_mut()
            .translate_line(pobr_build::wegame::WEGAME_LOCALE, line)
    }

    pub fn data_version(&self) -> Option<String> {
        self.game.manifest().ok().map(|m| m.poe_version)
    }

    /// Resolves a human-readable gem display name via `skill_gems` -> `base_item_names`
    /// (and the localized gem catalog in `web_cache` when `--lang` requests `zh-CN`/`zh-TW`),
    /// falling back to `granted_effects.displayed_name` and finally `skill_id`.
    pub fn gem_display_name(&self, skill_id: &str) -> String {
        let names = self
            .gem_display_names
            .get_or_init(|| self.build_gem_display_names());
        if let Some(name) = names.get(skill_id) {
            return name.clone();
        }
        self.data
            .granted_effects
            .get(skill_id)
            .and_then(|e| e.displayed_name.as_deref())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(skill_id)
            .to_string()
    }

    fn build_gem_display_names(&self) -> BTreeMap<String, String> {
        let is_valid = |name: &str| {
            let trimmed = name.trim();
            !trimmed.is_empty() && trimmed != "Coming Soon" && !trimmed.starts_with("Metadata/")
        };
        let has_display_name = |id: &str| {
            self.data
                .base_item_names
                .get(id)
                .is_some_and(|name| is_valid(name))
        };
        // Mirror `gem_catalog_entries` tie-breaking: prefer public named gems with attribute
        // requirements over unique/ascendancy/internal copies.
        let rank = |gem: &SkillGemDef| {
            let has_attributes = gem.str_pct + gem.dex_pct + gem.int_pct > 0;
            match (has_display_name(&gem.id), has_attributes) {
                (true, true) => 0,
                (true, false) => 1,
                (false, _) => 2,
            }
        };
        let mut by_skill: BTreeMap<&str, &SkillGemDef> = BTreeMap::new();
        for gem in self.data.skill_gems.values() {
            let Some(skill_id) = gem.granted_effect_id.as_deref() else {
                continue;
            };
            by_skill
                .entry(skill_id)
                .and_modify(|current| {
                    if (rank(gem), gem.min_level_req, &gem.id)
                        < (rank(current), current.min_level_req, &current.id)
                    {
                        *current = gem;
                    }
                })
                .or_insert(gem);
        }

        let mut names = BTreeMap::new();
        for (skill_id, gem) in by_skill {
            if let Some(name) = self
                .data
                .base_item_names
                .get(gem.id.as_str())
                .filter(|n| is_valid(n))
            {
                names.insert(skill_id.to_string(), name.clone());
            }
        }

        let locale_field = match self.lang.as_deref().map(str::to_ascii_lowercase).as_deref() {
            Some("zh-cn" | "zh_cn" | "zh-hans") => Some("name_zh_cn"),
            Some("zh-tw" | "zh_tw" | "zh-hant") => Some("name_zh_tw"),
            _ => None,
        };
        if let Some(field) = locale_field
            && let Ok(raw) = web_data::localized_gem_catalog_json(
                &self.game,
                &self.data,
                &mut self.web_cache.borrow_mut(),
            )
            && let Ok(entries) = serde_json::from_str::<Vec<Value>>(&raw)
        {
            for entry in entries {
                if let (Some(id), Some(loc_name)) = (
                    entry.get("skill_id").and_then(Value::as_str),
                    entry
                        .get(field)
                        .and_then(Value::as_str)
                        .filter(|n| is_valid(n)),
                ) {
                    names.insert(id.to_string(), loc_name.to_string());
                }
            }
        }
        names
    }

    /// Materializes a [`pobr_build::Build`] from a [`CalculateBuildRequest`] using
    /// public `pobr-build` entry points.
    pub fn build_from_request(
        &self,
        req: &CalculateBuildRequest,
    ) -> Result<pobr_build::Build, CliFailure> {
        let mut build = if !req.pob_code.trim().is_empty() {
            pobr_build::import_build_from_code_with_classes(
                req.pob_code.trim(),
                &self.data.passive_classes,
            )
            .map_err(|e| CliFailure::decode_error(e.to_string()))?
            .build
        } else {
            pobr_build::Build::default()
        };
        let _ = apply_request_overrides_with(&mut build, req, &self.data, |text| {
            self.localize_input(text)
        })?;
        Ok(build)
    }
}

/// Maximum size (bytes) allowed for `--inline` item/mod arguments.
pub const MAX_INLINE_ARG_BYTES: usize = 4096;

/// Maximum size (bytes) allowed for a bare inline build source argument (allows
/// real PoB2 share codes up to 64 KiB while refusing oversized raw JSON/XML dumps).
pub const MAX_INLINE_SOURCE_BYTES: usize = 64 * 1024;

/// Reads raw text from `"-"` (stdin), `"@<path>"`, an existing file path, or a
/// bounded inline argument (`<= MAX_INLINE_ARG_BYTES`).
pub fn read_source_input(source: &str) -> Result<(String, Option<PathBuf>), CliFailure> {
    if source == "-" {
        return Ok((read_stdin()?, None));
    }
    if let Some(at_path) = source.strip_prefix('@') {
        let trimmed = at_path.trim();
        if trimmed.is_empty() {
            return Err(CliFailure::bad_request(
                "missing file path after `@` (expected `@<path>`)",
            ));
        }
        let path = Path::new(trimmed);
        if path.is_dir() {
            return Err(CliFailure::bad_request(format!(
                "{} is a directory, expected a file",
                path.display()
            )));
        }
        let content = fs::read_to_string(path)
            .map_err(|e| CliFailure::bad_request(format!("read {}: {e}", path.display())))?;
        return Ok((content, Some(path.to_path_buf())));
    }
    let path = Path::new(source);
    if path.is_file() {
        let content = fs::read_to_string(path)
            .map_err(|e| CliFailure::bad_request(format!("read {}: {e}", path.display())))?;
        return Ok((content, Some(path.to_path_buf())));
    }
    if path.is_dir() {
        return Err(CliFailure::bad_request(format!(
            "{} is a directory, expected a file or inline input",
            path.display()
        )));
    }
    if source.len() > MAX_INLINE_SOURCE_BYTES {
        return Err(CliFailure::input_too_large(
            format!(
                "inline input is {} bytes (limit: {} bytes); refusing to echo raw payload",
                source.len(),
                MAX_INLINE_SOURCE_BYTES
            ),
            "Save the code/XML/item text to a local file and pass `<path>` or `@<path>`, or pipe via `-` (stdin).",
        ));
    }
    let trimmed = source.trim();
    let looks_like_path = !trimmed.starts_with('{')
        && !trimmed.starts_with('[')
        && (trimmed.contains('/')
            || trimmed.contains('\\')
            || trimmed.ends_with(".json")
            || trimmed.ends_with(".build")
            || trimmed.ends_with(".txt")
            || trimmed.ends_with(".xml"));
    if looks_like_path {
        return Err(CliFailure::bad_request(format!(
            "file not found: {}",
            path.display()
        )));
    }
    Ok((source.to_string(), None))
}

/// Reads item/JSON text from `--inline`, a positional `<file_or_dash>` (including `@<path>`),
/// or piped stdin.
pub fn read_text_or_file(
    file_or_dash: Option<&str>,
    inline_text: Option<&str>,
) -> Result<String, CliFailure> {
    if let Some(text) = inline_text {
        if text.len() > MAX_INLINE_ARG_BYTES {
            return Err(CliFailure::input_too_large(
                format!(
                    "`--inline` payload is {} bytes (limit: {} bytes)",
                    text.len(),
                    MAX_INLINE_ARG_BYTES
                ),
                "Pass a file path, `@<path>`, or `-` (stdin) instead of `--inline`.",
            ));
        }
        return Ok(text.to_string());
    }
    if let Some(src) = file_or_dash {
        if src == "-" {
            return read_stdin();
        }
        let effective = src.strip_prefix('@').unwrap_or(src);
        let path = Path::new(effective);
        if path.is_file() {
            return fs::read_to_string(path)
                .map_err(|e| CliFailure::bad_request(format!("read {}: {e}", path.display())));
        }
        if path.is_dir() {
            return Err(CliFailure::bad_request(format!(
                "{} is a directory, expected a file",
                path.display()
            )));
        }
        return Err(CliFailure::bad_request(format!(
            "file not found: {}",
            path.display()
        )));
    }
    if !std::io::stdin().is_terminal() {
        return read_stdin();
    }
    Err(CliFailure::bad_request(
        "missing input; pass a file path, `@<path>`, `-` for stdin, or `--inline`",
    ))
}

/// Returns `true` when `val` carries top-level keys of a PoBR session, workspace, or
/// `pobr-build` export file (regardless of `version`), so validation errors are never masked by
/// falling back to PoB2 / WeGame file decoding.
pub fn is_pobr_document_json(val: &Value) -> bool {
    val.as_object().is_some_and(|o| {
        o.contains_key("state")
            || o.contains_key("workspace")
            || (o.contains_key("builds") && o.contains_key("activeBuild"))
            || o.get("format").and_then(Value::as_str) == Some("pobr-build")
    })
}

/// Editable build document preserving standalone `.pobr.json`, `pobr-build`, and
/// `BuildWorkspace` wrapper shapes on atomic saves.
pub struct BuildDoc {
    pub source_path: Option<PathBuf>,
    kind: BuildDocKind,
    lock_key: Option<u64>,
    _lock: Option<fs::File>,
}

enum BuildDocKind {
    Session(Box<SavedSession>),
    LocalBuild(Box<LocalBuildFile>),
    Workspace(Box<WorkspaceFile>),
}

impl BuildDoc {
    /// Opens an editable `.pobr.json`, `pobr-build`, or `BuildWorkspace` JSON target.
    pub fn open_editable(target: &str) -> Result<Self, CliFailure> {
        let resolved_file = if target == "-" {
            None
        } else {
            let raw_p = target.strip_prefix('@').map(str::trim).unwrap_or(target);
            let p = Path::new(raw_p);
            if p.is_file() {
                Some(fs::canonicalize(p).map_err(|e| {
                    CliFailure::bad_request(format!("resolve {}: {e}", p.display()))
                })?)
            } else {
                None
            }
        };
        let (lock_key, lock) = match resolved_file.as_deref() {
            Some(path) => match acquire_file_lock(path) {
                Some((key, file)) => (Some(key), Some(file)),
                None => (None, None),
            },
            None => (None, None),
        };
        let (raw, source_path) = match resolved_file {
            Some(path) => {
                let content = fs::read_to_string(&path).map_err(|e| {
                    CliFailure::bad_request(format!("read {}: {e}", path.display()))
                })?;
                (content, Some(path))
            }
            None => read_source_input(target)?,
        };
        let val: Value = serde_json::from_str(&raw)
            .map_err(|e| CliFailure::decode_error(format!("invalid JSON build file: {e}")))?;
        let obj = val.as_object();
        let is_workspace = obj.is_some_and(|o| {
            o.contains_key("workspace")
                || (o.contains_key("builds") && o.contains_key("activeBuild"))
        });
        let is_local_build =
            obj.is_some_and(|o| o.get("format").and_then(Value::as_str) == Some("pobr-build"));
        let kind = if is_workspace {
            BuildDocKind::Workspace(Box::new(WorkspaceFile::from_json_value(&val)?))
        } else if is_local_build {
            BuildDocKind::LocalBuild(Box::new(LocalBuildFile::from_json_value(&val)?))
        } else {
            BuildDocKind::Session(Box::new(SavedSession::from_json_value(&val)?))
        };
        Ok(Self {
            source_path,
            kind,
            lock_key,
            _lock: lock,
        })
    }

    /// Loads any read-only build target: `.pobr.json`, `pobr-build`, `BuildWorkspace`,
    /// PoB2 share code, WeGame JSON, or Build Planner `.build`.
    pub fn load_readonly(
        target: &str,
        rt: Option<&RuntimeData>,
    ) -> Result<SavedSession, CliFailure> {
        let (raw, _) = read_source_input(target)?;
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(CliFailure::decode_error("build input is empty"));
        }
        if trimmed.starts_with('{') {
            let val: Value = serde_json::from_str(trimmed)
                .map_err(|e| CliFailure::decode_error(format!("invalid JSON build input: {e}")))?;
            if is_pobr_document_json(&val) {
                return SavedSession::from_json_value(&val);
            }
            if let Ok(session) = SavedSession::from_json_value(&val) {
                return Ok(session);
            }
            let Some(rt) = rt else {
                return Err(CliFailure::decode_error(
                    "input JSON is not a .pobr.json session",
                ));
            };
            let decoded = decode::decode_build_file_json(
                trimmed,
                || Ok(Rc::clone(&rt.data)),
                || Ok(Rc::clone(&rt.game)),
                |line| rt.translate_wegame_line(line),
            )?;
            let (session, _) = SavedSession::from_decoded_json(&decoded, None, rt.data_version())?;
            return Ok(session);
        }
        let classes = rt.map(|r| r.data.passive_classes.as_slice()).unwrap_or(&[]);
        let data_version = rt.and_then(RuntimeData::data_version);
        let decoded = decode::decode_build_json_with_classes(trimmed, classes)?;
        let (session, _) =
            SavedSession::from_decoded_json(&decoded, Some(trimmed.to_string()), data_version)?;
        Ok(session)
    }

    pub fn session(&self) -> Result<&SavedSession, CliFailure> {
        match &self.kind {
            BuildDocKind::Session(s) => Ok(s),
            BuildDocKind::LocalBuild(b) => Ok(&b.active_stage()?.saved),
            BuildDocKind::Workspace(w) => Ok(&w.workspace.active_stage()?.saved),
        }
    }

    pub fn session_mut(&mut self) -> Result<&mut SavedSession, CliFailure> {
        match &mut self.kind {
            BuildDocKind::Session(s) => Ok(s),
            BuildDocKind::LocalBuild(b) => Ok(&mut b.active_stage_mut()?.saved),
            BuildDocKind::Workspace(w) => Ok(&mut w.workspace.active_stage_mut()?.saved),
        }
    }

    pub fn serialize_pretty(&self) -> Result<String, CliFailure> {
        match &self.kind {
            BuildDocKind::Session(s) => {
                s.validate()?;
                let mut out = serde_json::to_string_pretty(s)?;
                out.push('\n');
                Ok(out)
            }
            BuildDocKind::LocalBuild(b) => b.to_pretty_json(),
            BuildDocKind::Workspace(w) => {
                w.workspace.validate()?;
                w.to_pretty_json()
            }
        }
    }

    /// Saves atomically to `out.or(self.source_path)` unless `dry_run` is true,
    /// recording an undo-history transition and clearing stale redo history
    /// whenever an existing file on disk is updated.
    pub fn persist(
        &self,
        out: Option<&Path>,
        dry_run: bool,
    ) -> Result<(Option<PathBuf>, String), CliFailure> {
        self.persist_with_op(out, dry_run, "edit")
    }

    /// Saves atomically to `out.or(self.source_path)` with an explicit history
    /// operation label for the per-build undo stack.
    pub fn persist_with_op(
        &self,
        out: Option<&Path>,
        dry_run: bool,
        op: &str,
    ) -> Result<(Option<PathBuf>, String), CliFailure> {
        let serialized = self.serialize_pretty()?;
        let mut dest = out
            .map(Path::to_path_buf)
            .or_else(|| self.source_path.clone());
        if let Some(out_path) = out
            && fs::symlink_metadata(out_path).is_ok_and(|m| m.file_type().is_symlink())
            && out_path.is_file()
        {
            let resolved_out = fs::canonicalize(out_path).map_err(|e| {
                CliFailure::internal(format!("resolve {}: {e}", out_path.display()))
            })?;
            if self.source_path.as_deref() == Some(resolved_out.as_path()) {
                return Err(CliFailure::bad_request(format!(
                    "refusing to write --out {}: symlink resolves to the input build {}",
                    out_path.display(),
                    resolved_out.display()
                ))
                .with_hint(
                    "Pass a distinct output path to save a separate file, or omit --out to edit the build in place.",
                ));
            }
        }
        if let Some(path) = dest.clone()
            && !dry_run
        {
            // Resolve symlinks on existing destinations once so locking, snapshot
            // read, history lookup, and atomic replacement all refer to the same
            // canonical file (preserving symlinks instead of replacing them).
            let target = if path.is_file() {
                fs::canonicalize(&path)
                    .map_err(|e| CliFailure::internal(format!("resolve {}: {e}", path.display())))?
            } else {
                path
            };
            let _out_lock = if self.lock_key != Some(file_lock_key(&target)) {
                acquire_file_lock(&target)
            } else {
                None
            };
            if target.is_file() {
                let prev = fs::read_to_string(&target).map_err(|e| {
                    CliFailure::internal(format!("read {} before overwrite: {e}", target.display()))
                })?;
                crate::checkpoint_cmd::apply_tracked_file_update(&target, &prev, &serialized, op)?;
            } else {
                atomic_write(&target, serialized.as_bytes()).map_err(|e| {
                    CliFailure::internal(format!("write {}: {e}", target.display()))
                })?;
            }
            dest = Some(target);
        }
        Ok((dest, serialized))
    }
}

/// Formats a standard mutation receipt (or emits updated JSON document if there was no file path).
#[derive(Debug, Clone, Serialize)]
pub struct MutationReceipt {
    pub ok: bool,
    pub op: String,
    pub dry_run: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

pub fn finish_mutation(
    doc: &BuildDoc,
    op: &str,
    detail: Option<String>,
    out: Option<&Path>,
    dry_run: bool,
    format: OutputFormat,
    is_tty: bool,
) -> Result<String, CliFailure> {
    let (dest, serialized) = doc.persist_with_op(out, dry_run, op)?;
    if let Some(path) = dest {
        let receipt = MutationReceipt {
            ok: true,
            op: op.to_string(),
            dry_run,
            path: Some(path.display().to_string()),
            detail: detail.clone(),
        };
        let mut rows = vec![
            ("status", "ok".to_string()),
            ("op", op.to_string()),
            (
                "action",
                if dry_run { "dry_run" } else { "updated" }.to_string(),
            ),
            ("path", path.display().to_string()),
        ];
        if let Some(d) = detail {
            rows.push(("detail", d));
        }
        return match format {
            OutputFormat::JsonPretty | OutputFormat::JsonCompact => format.format_json(&receipt),
            OutputFormat::Csv => Ok(render_kv_csv(rows)),
            OutputFormat::Auto | OutputFormat::Text => Ok(render_kv_text(rows)),
        };
    }
    let val: Value = serde_json::from_str(&serialized)?;
    format.format_json_document(&val, is_tty)
}

/// Parses a CLI string value into a JSON `bool`, finite `number`, or `string` for config inputs.
pub fn parse_config_value(raw: &str, kind: Option<&str>) -> Result<Value, CliFailure> {
    match kind.map(|k| k.to_ascii_lowercase()).as_deref() {
        Some("bool" | "boolean") => match raw.trim().to_ascii_lowercase().as_str() {
            "true" | "1" | "yes" | "on" => Ok(Value::Bool(true)),
            "false" | "0" | "no" | "off" => Ok(Value::Bool(false)),
            _ => Err(CliFailure::bad_request(format!(
                "invalid boolean value: {raw:?}"
            ))),
        },
        Some("number" | "num" | "float" | "int") => {
            let trimmed = raw.trim();
            if let Ok(i) = trimmed.parse::<i64>() {
                return Ok(Value::from(i));
            }
            let n: f64 = trimmed
                .parse()
                .map_err(|_| CliFailure::bad_request(format!("invalid number value: {raw:?}")))?;
            if !n.is_finite() {
                return Err(CliFailure::bad_request(format!(
                    "config number must be finite: {raw:?}"
                )));
            }
            if n.fract() == 0.0 && n >= i64::MIN as f64 && n < i64::MAX as f64 {
                Ok(Value::from(n as i64))
            } else {
                Ok(Value::from(n))
            }
        }
        Some("string" | "str" | "text") => Ok(Value::String(raw.to_string())),
        Some(other) => Err(CliFailure::bad_request(format!(
            "unknown config value type {other:?}; expected bool, number, or string"
        ))),
        None => {
            let trimmed = raw.trim();
            if trimmed.eq_ignore_ascii_case("true") {
                return Ok(Value::Bool(true));
            }
            if trimmed.eq_ignore_ascii_case("false") {
                return Ok(Value::Bool(false));
            }
            if let Ok(i) = trimmed.parse::<i64>() {
                return Ok(Value::from(i));
            }
            if let Ok(f) = trimmed.parse::<f64>()
                && f.is_finite()
            {
                return Ok(Value::from(f));
            }
            Ok(Value::String(raw.to_string()))
        }
    }
}

/// Normalizes user-provided slot names (`weapon1`, `"Weapon 1"`, `"Body Armour"`, `bodyarmour`,
/// `arm1`, `squire_weapon1`, etc.) to their canonical stable PoBR slot id.
pub fn canonical_slot_id(raw: &str) -> Result<String, CliFailure> {
    let trimmed = raw.trim();
    if pobr_build::api::slot_from_id(trimmed).is_ok()
        || pobr_build::api::limb_slot_from_id(trimmed).is_ok()
        || pobr_build::api::squire_slot_from_id(trimmed).is_ok()
    {
        return Ok(trimmed.to_string());
    }
    let collapsed: String = trimmed
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
        .map(|c| c.to_ascii_lowercase())
        .collect();
    for slot in EquipmentSlot::ALL {
        let id = slot.id();
        let pob = pobr_build::api::encode::pob_slot_name(slot)
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .map(|c| c.to_ascii_lowercase())
            .collect::<String>();
        if collapsed == id || collapsed == pob {
            return Ok(id.to_string());
        }
    }
    for limb in [
        LimbSlot::Arm1,
        LimbSlot::Arm2,
        LimbSlot::Leg1,
        LimbSlot::Leg2,
    ] {
        if collapsed == limb.id() {
            return Ok(limb.id().to_string());
        }
    }
    for squire in [
        SquireSlot::Weapon1,
        SquireSlot::Weapon2,
        SquireSlot::Helmet,
        SquireSlot::BodyArmour,
        SquireSlot::Gloves,
        SquireSlot::Boots,
    ] {
        if collapsed == squire.id() || collapsed == squire.id().replace('_', "") {
            return Ok(squire.id().to_string());
        }
    }
    Err(CliFailure::bad_request(format!("unknown equipment slot: {raw}")).with_slot(trimmed))
}

/// Converts a camelCase / PascalCase stat id (`TotalDPS`, `FireResist`) into a spaced label.
pub fn humanize_stat_id(id: &str) -> String {
    let chars: Vec<char> = id.chars().collect();
    let mut out = String::with_capacity(id.len() + 8);
    for (i, &ch) in chars.iter().enumerate() {
        if i > 0 && ch.is_ascii_uppercase() {
            let prev = chars[i - 1];
            let next_lower = chars.get(i + 1).is_some_and(|c| c.is_ascii_lowercase());
            if prev.is_ascii_lowercase()
                || prev.is_ascii_digit()
                || (prev.is_ascii_uppercase() && next_lower)
            {
                out.push(' ');
            }
        }
        out.push(ch);
    }
    out
}

/// Case-insensitive substring matcher across multiple candidate fields.
pub fn matches_search(query: Option<&str>, haystacks: &[&str]) -> bool {
    let Some(q) = query.map(str::trim).filter(|s| !s.is_empty()) else {
        return true;
    };
    let needle = q.to_ascii_lowercase();
    haystacks
        .iter()
        .any(|h| h.to_ascii_lowercase().contains(&needle))
}

/// Applies `--limit` (`0` means unlimited).
pub fn apply_limit<T>(mut items: Vec<T>, limit: usize) -> Vec<T> {
    if limit > 0 && items.len() > limit {
        items.truncate(limit);
    }
    items
}

/// Formats a floating point number concisely (no trailing `.0` noise for whole numbers).
pub fn fmt_num(v: f64) -> String {
    if v.is_nan() {
        return "NaN".to_string();
    }
    if v.is_infinite() {
        return if v.is_sign_positive() {
            "∞".to_string()
        } else {
            "-∞".to_string()
        };
    }
    let rounded = if v.abs() >= 1000.0 {
        format!("{v:.1}")
    } else {
        format!("{v:.2}")
    };
    let trimmed = rounded.trim_end_matches('0').trim_end_matches('.');
    if trimmed == "-0" || trimmed.is_empty() {
        "0".to_string()
    } else {
        trimmed.to_string()
    }
}

/// Formats a percentage value concisely (e.g. `12.34%`).
pub fn fmt_pct(v: f64) -> String {
    if v.is_nan() {
        return "NaN".to_string();
    }
    if v.is_infinite() {
        return if v.is_sign_positive() {
            "∞%".to_string()
        } else {
            "-∞%".to_string()
        };
    }
    format!("{}%", fmt_num(v))
}

/// Extracts `(rarity, name, base, ilvl, rune_count)` from raw PoB/game item text.
pub fn summarize_item_text(raw: &str) -> (String, String, String, String, usize) {
    let mut rarity = String::new();
    let mut header_lines: Vec<&str> = Vec::new();
    let mut ilvl = String::new();
    let mut rune_headers = 0usize;
    let mut rune_mod_lines = 0usize;
    let mut in_header = true;

    for line in raw.lines().map(str::trim) {
        if line.is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix("Rarity:") {
            rarity = rest.trim().to_string();
            continue;
        }
        if line.starts_with("Item Class:") {
            continue;
        }
        if line.starts_with("--------") {
            in_header = false;
            continue;
        }
        if in_header {
            if line.contains(':')
                && (line.starts_with("Item Level:")
                    || line.starts_with("Quality:")
                    || line.starts_with("Sockets:")
                    || line.starts_with("Rune:")
                    || line.starts_with("LevelReq:")
                    || line.starts_with("Implicits:")
                    || line.starts_with("Unique ID:")
                    || line.starts_with("Armour:")
                    || line.starts_with("Evasion:")
                    || line.starts_with("Energy Shield:")
                    || line.starts_with("Physical Damage:")
                    || line.starts_with("Elemental Damage:")
                    || line.starts_with("Critical Strike")
                    || line.starts_with("Attacks per Second:")
                    || line.starts_with("ArmourBase")
                    || line.starts_with("EvasionBase")
                    || line.starts_with("EnergyShieldBase")
                    || line.starts_with("Crafted:")
                    || line.starts_with("Prefix:")
                    || line.starts_with("Suffix:")
                    || line.starts_with("Variant:")
                    || line.starts_with("Selected Variant:"))
            {
                in_header = false;
            } else {
                header_lines.push(line);
                continue;
            }
        }
        if let Some(rest) = line.strip_prefix("Item Level:") {
            ilvl = rest.trim().to_string();
        }
        if let Some(rest) = line.strip_prefix("Rune:")
            && !rest.trim().is_empty()
        {
            rune_headers += 1;
        }
        if line.contains("{rune}") || line.ends_with("(rune)") {
            rune_mod_lines += 1;
        }
    }

    let runes = if rune_headers > 0 {
        rune_headers
    } else {
        rune_mod_lines
    };
    let (name, base) = match header_lines.as_slice() {
        [] => (String::new(), String::new()),
        [only] => (String::new(), (*only).to_string()),
        [first, second, ..] => ((*first).to_string(), (*second).to_string()),
    };
    (rarity, name, base, ilvl, runes)
}

/// Normalizes a PoB item draft via `normalize_item_draft_json`, or falls back to
/// accepting raw in-game clipboard item text after verifying `parse_item_text`.
pub fn normalize_or_validate_item_text(
    raw: &str,
    rt: &RuntimeData,
    slot_ctx: Option<&str>,
) -> Result<String, CliFailure> {
    match pobr_build::api::item_ops::normalize_item_draft_json(
        raw,
        |t| rt.localize_input(t),
        || Ok(Rc::clone(&rt.data)),
    ) {
        Ok(norm_json) => {
            let val: Value = serde_json::from_str(&norm_json)?;
            Ok(val
                .get("text")
                .and_then(Value::as_str)
                .unwrap_or(raw)
                .to_string())
        }
        Err(norm_err) => {
            let localized = rt.localize_input(raw);
            pobr_rules::ingest::item_text::parse_item_text(&localized).map_err(|parse_err| {
                let err = CliFailure::bad_request(format!(
                    "invalid item text ({}; {})",
                    norm_err.message, parse_err
                ));
                match slot_ctx {
                    Some(slot) => err.with_slot(slot),
                    None => err,
                }
            })?;
            Ok(raw.to_string())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summarize_item_text_counts_rune_headers_over_multi_line_rune_mods() {
        let with_headers = "\
Rarity: UNIQUE
Geofri's Sanctuary
Revered Vestments
--------
Item Level: 62
Sockets: S S
Rune: Greater Robust Rune
Rune: Greater Robust Rune
--------
{rune}+24 to Strength
{rune}Bonded: +40 to maximum Life
{rune}Bonded: +40 to maximum Mana
";
        let (rarity, name, base, ilvl, runes) = summarize_item_text(with_headers);
        assert_eq!(rarity, "UNIQUE");
        assert_eq!(name, "Geofri's Sanctuary");
        assert_eq!(base, "Revered Vestments");
        assert_eq!(ilvl, "62");
        assert_eq!(runes, 2);

        let clipboard_without_headers = "\
Rarity: Rare
Storm Band
Iron Ring
--------
Item Level: 75
--------
+20 to Strength (rune)
";
        let (_, _, _, _, fallback_runes) = summarize_item_text(clipboard_without_headers);
        assert_eq!(fallback_runes, 1);
    }
}
