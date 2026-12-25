//! Named build checkpoints and 30-step undo/redo history stored cleanly outside
//! `.pobr.json` (preserving 100% lossless round-trip compatibility with `pobr.win`).

use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use pobr_build::planner::compare::{CompareBuildsRequest, ConfigBasis};
use pobr_gamedata::ResolveOptions;
use serde::{Deserialize, Serialize};

use crate::calc_cmd::{CalcOverrides, compute_quick_calc_summary};
use crate::error::CliFailure;
use crate::io::{acquire_file_lock, atomic_write, file_lock_key};
use crate::output::{CsvBuilder, OutputFormat, render_kv_csv, render_kv_text};
use crate::planner_fmt::{run_plan, session_to_typed_calc_request};
use crate::runtime::{BuildDoc, RuntimeData, fmt_num};
use crate::session::SavedSession;

const MAX_HISTORY_STEPS: usize = 30;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub op: String,
    pub timestamp: u64,
    pub sha256: String,
    /// SHA-256 of the file state expected on disk immediately before applying
    /// this history transition (guards against overwriting newer/external edits).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_current_sha256: Option<String>,
    pub content: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct HistoryStack {
    undo: Vec<HistoryEntry>,
    redo: Vec<HistoryEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CheckpointRecord {
    pub name: String,
    pub timestamp: u64,
    pub sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dps: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ehp: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub life: Option<f64>,
    pub content: String,
}

fn history_dir_for(build_path: &Path) -> PathBuf {
    let key = file_lock_key(build_path);
    let base = if let Some(explicit) = std::env::var_os("POBR_HISTORY_DIR")
        && !explicit.is_empty()
    {
        PathBuf::from(explicit)
    } else if let Some(xdg) = std::env::var_os("XDG_CACHE_HOME")
        && !xdg.is_empty()
    {
        PathBuf::from(xdg).join("pobr").join("history")
    } else if let Some(home) = std::env::var_os("HOME")
        && !home.is_empty()
    {
        PathBuf::from(home)
            .join(".cache")
            .join("pobr")
            .join("history")
    } else {
        std::env::temp_dir().join("pobr-history")
    };
    base.join(format!("{key:016x}"))
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn validate_checkpoint_name(name: &str) -> Result<String, CliFailure> {
    let trimmed = name.trim();
    if trimmed.is_empty()
        || trimmed.len() > 64
        || !trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        || trimmed.starts_with('.')
    {
        return Err(CliFailure::bad_request(format!(
            "invalid checkpoint name {name:?}; use 1..=64 ASCII [a-zA-Z0-9._-] not starting with `.`"
        )));
    }
    Ok(trimmed.to_string())
}

fn load_stack(dir: &Path) -> HistoryStack {
    fs::read_to_string(dir.join("stack.json"))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_stack(dir: &Path, stack: &HistoryStack) -> Result<(), CliFailure> {
    let json = serde_json::to_string_pretty(stack)?;
    atomic_write(&dir.join("stack.json"), json.as_bytes())
        .map_err(|e| CliFailure::internal(format!("write history stack: {e}")))
}

fn resolve_editable_file_path(build_source: &str, op_label: &str) -> Result<PathBuf, CliFailure> {
    let path = Path::new(build_source);
    if !path.is_file() {
        return Err(CliFailure::bad_request(format!(
            "{op_label} requires an editable local build file, got {build_source:?}"
        )));
    }
    fs::canonicalize(path).map_err(|e| {
        CliFailure::internal(format!("resolve {} for {op_label}: {e}", path.display()))
    })
}

/// Atomically replaces `build_path` with `after_content`, ensuring the undo
/// transition (`before -> after`) is durably recorded before the build file is
/// modified. Resolves symlinks once so history lookup and `atomic_write` always
/// target the same file (preserving symlinks rather than replacing them). If
/// `build_path` cannot be written afterwards, the previous history stack is
/// restored so history never diverges from disk.
pub fn apply_tracked_file_update(
    build_path: &Path,
    before_content: &str,
    after_content: &str,
    op: &str,
) -> Result<(), CliFailure> {
    let target = fs::canonicalize(build_path)
        .map_err(|e| CliFailure::internal(format!("resolve {}: {e}", build_path.display())))?;
    if before_content == after_content {
        return atomic_write(&target, after_content.as_bytes())
            .map_err(|e| CliFailure::internal(format!("write {}: {e}", target.display())));
    }
    let dir = history_dir_for(&target);
    let prev_stack = load_stack(&dir);
    let mut next_stack = prev_stack.clone();
    let before_sha = pobr_gamedata::sha256_hex(before_content.as_bytes());
    let after_sha = pobr_gamedata::sha256_hex(after_content.as_bytes());
    next_stack.undo.push(HistoryEntry {
        op: op.to_string(),
        timestamp: now_unix(),
        sha256: before_sha,
        expected_current_sha256: Some(after_sha),
        content: before_content.to_string(),
    });
    if next_stack.undo.len() > MAX_HISTORY_STEPS {
        let excess = next_stack.undo.len() - MAX_HISTORY_STEPS;
        next_stack.undo.drain(0..excess);
    }
    next_stack.redo.clear();
    // Persist the undo snapshot FIRST so a read-only/unwritable history root
    // fails cleanly without overwriting the build file on disk.
    save_stack(&dir, &next_stack)?;
    if let Err(err) = atomic_write(&target, after_content.as_bytes()) {
        let _ = save_stack(&dir, &prev_stack);
        return Err(CliFailure::internal(format!(
            "write {}: {err}",
            target.display()
        )));
    }
    Ok(())
}

pub fn run_undo(build_source: &str, format: OutputFormat) -> Result<String, CliFailure> {
    let target = resolve_editable_file_path(build_source, "undo")?;
    let path = target.as_path();
    let _lock = acquire_file_lock(path);
    let dir = history_dir_for(path);
    let prev_stack = load_stack(&dir);
    let mut stack = prev_stack.clone();
    let Some(prev) = stack.undo.pop() else {
        return Err(CliFailure::bad_request(
            "nothing to undo for this build (undo history is empty)",
        ));
    };
    let current_raw = fs::read_to_string(path)?;
    let current_sha = pobr_gamedata::sha256_hex(current_raw.as_bytes());
    if let Some(expected) = prev.expected_current_sha256.as_deref()
        && expected != current_sha
    {
        return Err(CliFailure::bad_request(format!(
            "refusing to undo: {} was modified outside the recorded history (expected {}, found {}); save a checkpoint or re-edit before undoing",
            path.display(),
            &expected[..expected.len().min(12)],
            &current_sha[..current_sha.len().min(12)]
        )));
    }
    let restored_sha = pobr_gamedata::sha256_hex(prev.content.as_bytes());
    stack.redo.push(HistoryEntry {
        op: format!("redo:{}", prev.op),
        timestamp: now_unix(),
        sha256: current_sha,
        expected_current_sha256: Some(restored_sha),
        content: current_raw,
    });
    save_stack(&dir, &stack)?;
    if let Err(e) = atomic_write(path, prev.content.as_bytes()) {
        let _ = save_stack(&dir, &prev_stack);
        return Err(CliFailure::internal(format!(
            "restore {}: {e}",
            path.display()
        )));
    }

    let payload = serde_json::json!({
        "ok": true,
        "action": "undo",
        "path": path.display().to_string(),
        "restored_before_op": prev.op,
        "sha256": prev.sha256,
        "undo_remaining": stack.undo.len(),
        "redo_available": stack.redo.len(),
    });
    if format.is_json() {
        return format.format_json(&payload);
    }
    let rows = vec![
        ("status", "ok".to_string()),
        ("action", "undo".to_string()),
        ("path", path.display().to_string()),
        ("restored_before_op", prev.op),
        ("undo_remaining", stack.undo.len().to_string()),
        ("redo_available", stack.redo.len().to_string()),
    ];
    match format {
        OutputFormat::Csv => Ok(render_kv_csv(rows)),
        OutputFormat::Auto | OutputFormat::Text => Ok(render_kv_text(rows)),
        OutputFormat::JsonPretty | OutputFormat::JsonCompact => unreachable!(),
    }
}

pub fn run_redo(build_source: &str, format: OutputFormat) -> Result<String, CliFailure> {
    let target = resolve_editable_file_path(build_source, "redo")?;
    let path = target.as_path();
    let _lock = acquire_file_lock(path);
    let dir = history_dir_for(path);
    let prev_stack = load_stack(&dir);
    let mut stack = prev_stack.clone();
    let Some(next) = stack.redo.pop() else {
        return Err(CliFailure::bad_request(
            "nothing to redo for this build (redo stack is empty)",
        ));
    };
    let current_raw = fs::read_to_string(path)?;
    let current_sha = pobr_gamedata::sha256_hex(current_raw.as_bytes());
    if let Some(expected) = next.expected_current_sha256.as_deref()
        && expected != current_sha
    {
        stack.redo.clear();
        let _ = save_stack(&dir, &stack);
        return Err(CliFailure::bad_request(format!(
            "refusing to redo: {} diverged since the last undo (expected {}, found {}); stale redo history has been cleared",
            path.display(),
            &expected[..expected.len().min(12)],
            &current_sha[..current_sha.len().min(12)]
        )));
    }
    let replayed_sha = pobr_gamedata::sha256_hex(next.content.as_bytes());
    stack.undo.push(HistoryEntry {
        op: next.op.clone(),
        timestamp: now_unix(),
        sha256: current_sha,
        expected_current_sha256: Some(replayed_sha),
        content: current_raw,
    });
    save_stack(&dir, &stack)?;
    if let Err(e) = atomic_write(path, next.content.as_bytes()) {
        let _ = save_stack(&dir, &prev_stack);
        return Err(CliFailure::internal(format!(
            "redo {}: {e}",
            path.display()
        )));
    }

    let payload = serde_json::json!({
        "ok": true,
        "action": "redo",
        "path": path.display().to_string(),
        "replayed_op": next.op,
        "sha256": next.sha256,
        "undo_remaining": stack.undo.len(),
        "redo_available": stack.redo.len(),
    });
    if format.is_json() {
        return format.format_json(&payload);
    }
    let rows = vec![
        ("status", "ok".to_string()),
        ("action", "redo".to_string()),
        ("path", path.display().to_string()),
        ("replayed_op", next.op),
        ("undo_remaining", stack.undo.len().to_string()),
        ("redo_available", stack.redo.len().to_string()),
    ];
    match format {
        OutputFormat::Csv => Ok(render_kv_csv(rows)),
        OutputFormat::Auto | OutputFormat::Text => Ok(render_kv_text(rows)),
        OutputFormat::JsonPretty | OutputFormat::JsonCompact => unreachable!(),
    }
}

pub fn checkpoint_save(
    build_source: &str,
    name: &str,
    note: Option<String>,
    resolve_opts: &ResolveOptions,
    lang: Option<&str>,
    format: OutputFormat,
) -> Result<String, CliFailure> {
    let clean_name = validate_checkpoint_name(name)?;
    let target = resolve_editable_file_path(build_source, "checkpoint save")?;
    let doc = BuildDoc::open_editable(build_source)?;
    let path = doc.source_path.as_deref().unwrap_or(target.as_path());
    let content = doc.serialize_pretty()?;
    let sha256 = pobr_gamedata::sha256_hex(content.as_bytes());
    let (dps, ehp, life) = if let Ok(rt) = RuntimeData::load(resolve_opts, lang)
        && let Ok(q) = compute_quick_calc_summary(doc.session()?, &CalcOverrides::default(), &rt)
    {
        (Some(q.dps), Some(q.ehp), Some(q.life))
    } else {
        (None, None, None)
    };

    let record = CheckpointRecord {
        name: clean_name.clone(),
        timestamp: now_unix(),
        sha256: sha256.clone(),
        note,
        dps,
        ehp,
        life,
        content,
    };
    let cp_path = history_dir_for(path)
        .join("checkpoints")
        .join(format!("{clean_name}.json"));
    atomic_write(&cp_path, serde_json::to_string_pretty(&record)?.as_bytes())
        .map_err(|e| CliFailure::internal(format!("write checkpoint: {e}")))?;

    let summary = serde_json::json!({
        "ok": true,
        "action": "checkpoint_save",
        "name": record.name,
        "sha256": record.sha256,
        "dps": record.dps,
        "ehp": record.ehp,
        "life": record.life,
        "note": record.note,
    });
    if format.is_json() {
        return format.format_json(&summary);
    }
    let mut rows = vec![
        ("status", "ok".to_string()),
        ("checkpoint", record.name),
        ("sha256", record.sha256[..12].to_string()),
    ];
    if let Some(d) = record.dps {
        rows.push(("dps", fmt_num(d)));
    }
    if let Some(e) = record.ehp {
        rows.push(("ehp", fmt_num(e)));
    }
    if let Some(l) = record.life {
        rows.push(("life", fmt_num(l)));
    }
    match format {
        OutputFormat::Csv => Ok(render_kv_csv(rows)),
        OutputFormat::Auto | OutputFormat::Text => Ok(render_kv_text(rows)),
        OutputFormat::JsonPretty | OutputFormat::JsonCompact => unreachable!(),
    }
}

pub fn checkpoint_list(build_source: &str, format: OutputFormat) -> Result<String, CliFailure> {
    let target = resolve_editable_file_path(build_source, "checkpoint list")?;
    let path = target.as_path();
    let cp_dir = history_dir_for(path).join("checkpoints");
    let mut records: Vec<CheckpointRecord> = Vec::new();
    if let Ok(entries) = fs::read_dir(&cp_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.extension().is_some_and(|e| e == "json")
                && let Ok(raw) = fs::read_to_string(&p)
                && let Ok(rec) = serde_json::from_str::<CheckpointRecord>(&raw)
            {
                records.push(rec);
            }
        }
    }
    records.sort_by(|a, b| {
        b.timestamp
            .cmp(&a.timestamp)
            .then_with(|| a.name.cmp(&b.name))
    });

    if format.is_json() {
        let compact: Vec<serde_json::Value> = records
            .iter()
            .map(|r| {
                serde_json::json!({
                    "name": r.name,
                    "timestamp": r.timestamp,
                    "sha256": r.sha256,
                    "dps": r.dps,
                    "ehp": r.ehp,
                    "life": r.life,
                    "note": r.note,
                })
            })
            .collect();
        return format.format_json(&compact);
    }

    match format {
        OutputFormat::Auto | OutputFormat::Csv => {
            let mut csv =
                CsvBuilder::new(&["name", "timestamp", "sha256", "dps", "ehp", "life", "note"]);
            for r in &records {
                csv.row([
                    r.name.as_str(),
                    &r.timestamp.to_string(),
                    &r.sha256[..r.sha256.len().min(12)],
                    &r.dps.map(fmt_num).unwrap_or_default(),
                    &r.ehp.map(fmt_num).unwrap_or_default(),
                    &r.life.map(fmt_num).unwrap_or_default(),
                    r.note.as_deref().unwrap_or(""),
                ]);
            }
            Ok(csv.finish())
        }
        OutputFormat::Text => {
            let mut s = String::new();
            if records.is_empty() {
                let _ = writeln!(s, "(no checkpoints saved for {})", path.display());
            } else {
                for r in &records {
                    let _ = writeln!(
                        s,
                        "- {} [{}] dps={} ehp={} life={}{}",
                        r.name,
                        &r.sha256[..r.sha256.len().min(12)],
                        r.dps.map(fmt_num).unwrap_or_else(|| "-".into()),
                        r.ehp.map(fmt_num).unwrap_or_else(|| "-".into()),
                        r.life.map(fmt_num).unwrap_or_else(|| "-".into()),
                        r.note
                            .as_deref()
                            .map(|n| format!(" — {n}"))
                            .unwrap_or_default()
                    );
                }
            }
            Ok(s)
        }
        OutputFormat::JsonPretty | OutputFormat::JsonCompact => unreachable!(),
    }
}

pub fn checkpoint_restore(
    build_source: &str,
    name: &str,
    format: OutputFormat,
) -> Result<String, CliFailure> {
    let clean_name = validate_checkpoint_name(name)?;
    let target = resolve_editable_file_path(build_source, "checkpoint restore")?;
    let path = target.as_path();
    let _lock = acquire_file_lock(path);
    let cp_path = history_dir_for(path)
        .join("checkpoints")
        .join(format!("{clean_name}.json"));
    let raw = fs::read_to_string(&cp_path).map_err(|_| {
        CliFailure::bad_request(format!(
            "checkpoint {clean_name:?} not found for {}",
            path.display()
        ))
    })?;
    let rec: CheckpointRecord = serde_json::from_str(&raw)?;

    // Read current build before overwriting; propagate read/UTF-8 errors so
    // an unreadable or damaged non-UTF-8 file is never silently discarded.
    let cur_raw = fs::read_to_string(path).map_err(|e| {
        CliFailure::internal(format!(
            "read {} before checkpoint restore: {e}",
            path.display()
        ))
    })?;

    // Auto-save pre-restore safety backup in a dedicated namespace outside
    // user `checkpoints/` so a user checkpoint named `pre_restore` is never clobbered.
    let ts = now_unix();
    let pre = CheckpointRecord {
        name: format!("pre_restore-{ts}"),
        timestamp: ts,
        sha256: pobr_gamedata::sha256_hex(cur_raw.as_bytes()),
        note: Some(format!("auto-saved before restoring `{clean_name}`")),
        dps: None,
        ehp: None,
        life: None,
        content: cur_raw.clone(),
    };
    let backup_file = history_dir_for(path)
        .join("auto_backups")
        .join(format!("pre_restore-{ts}.json"));
    let json_str = serde_json::to_string_pretty(&pre)?;
    atomic_write(&backup_file, json_str.as_bytes()).map_err(|e| {
        CliFailure::internal(format!(
            "write pre-restore backup {}: {e}",
            backup_file.display()
        ))
    })?;
    let auto_backup_path = backup_file.display().to_string();

    apply_tracked_file_update(
        path,
        &cur_raw,
        &rec.content,
        &format!("checkpoint-restore:{clean_name}"),
    )?;

    let out = serde_json::json!({
        "ok": true,
        "action": "checkpoint_restore",
        "name": clean_name,
        "path": path.display().to_string(),
        "sha256": rec.sha256,
        "pre_restore_saved": true,
        "auto_backup_path": auto_backup_path,
    });
    if format.is_json() {
        return format.format_json(&out);
    }
    let rows = vec![
        ("status", "ok".to_string()),
        ("action", "checkpoint_restore".to_string()),
        ("checkpoint", clean_name),
        ("path", path.display().to_string()),
        ("pre_restore_saved", "true".to_string()),
    ];
    match format {
        OutputFormat::Csv => Ok(render_kv_csv(rows)),
        OutputFormat::Auto | OutputFormat::Text => Ok(render_kv_text(rows)),
        OutputFormat::JsonPretty | OutputFormat::JsonCompact => unreachable!(),
    }
}

pub fn checkpoint_diff(
    build_source: &str,
    name_a: &str,
    name_b: Option<&str>,
    resolve_opts: &ResolveOptions,
    lang: Option<&str>,
    format: OutputFormat,
) -> Result<String, CliFailure> {
    let clean_a = validate_checkpoint_name(name_a)?;
    let target = resolve_editable_file_path(build_source, "checkpoint diff")?;
    let path = target.as_path();
    let cp_dir = history_dir_for(path).join("checkpoints");
    let rec_a: CheckpointRecord = serde_json::from_str(
        &fs::read_to_string(cp_dir.join(format!("{clean_a}.json")))
            .map_err(|_| CliFailure::bad_request(format!("checkpoint {clean_a:?} not found")))?,
    )?;
    let session_a = SavedSession::parse_json(&rec_a.content)?;

    let (label_b, session_b) = if let Some(b) = name_b {
        let clean_b = validate_checkpoint_name(b)?;
        let rec_b: CheckpointRecord = serde_json::from_str(
            &fs::read_to_string(cp_dir.join(format!("{clean_b}.json"))).map_err(|_| {
                CliFailure::bad_request(format!("checkpoint {clean_b:?} not found"))
            })?,
        )?;
        (clean_b, SavedSession::parse_json(&rec_b.content)?)
    } else {
        (
            "current".to_string(),
            BuildDoc::open_editable(build_source)?.session()?.clone(),
        )
    };

    let rt = RuntimeData::load(resolve_opts, lang)?;
    let req_a = session_to_typed_calc_request(&session_a, &CalcOverrides::default(), &rt)?;
    let req_b = session_to_typed_calc_request(&session_b, &CalcOverrides::default(), &rt)?;
    let resp = run_plan(
        &rt,
        &pobr_build::api::planner::PlanRequest::CompareBuilds(Box::new(CompareBuildsRequest {
            a: req_a,
            b: req_b,
            basis: ConfigBasis::Own,
            include_structural_diff: false,
        })),
    )?;
    if format.is_json() {
        return format.format_json(&resp);
    }
    let pobr_build::api::planner::PlanResponse::CompareBuilds(cmp) = resp else {
        return Err(CliFailure::internal("unexpected compare response"));
    };
    let mut csv = CsvBuilder::new(&["stat_id", &clean_a, &label_b, "delta", "delta_pct"]);
    for row in &cmp.stats {
        let Some(delta) = row.delta else {
            continue;
        };
        if delta.abs() < 1e-6 {
            continue;
        }
        csv.row([
            row.id.as_str(),
            &row.before.flatten().map(fmt_num).unwrap_or_default(),
            &row.after.flatten().map(fmt_num).unwrap_or_default(),
            &fmt_num(delta),
            &row.percent
                .map(|p| format!("{}%", fmt_num(p)))
                .unwrap_or_default(),
        ]);
    }
    Ok(csv.finish())
}
