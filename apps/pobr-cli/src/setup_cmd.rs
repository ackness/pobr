//! `pobr setup`: deploy PoBR's bundled AI agent skill package (`SKILL.md` +
//! `references/*.md`) to workspace and/or global host skill directories.
//!
//! PoBR is strictly CLI-only (never provides a server protocol wrapper):
//! agents drive `pobr` directly via shell commands guided by the installed skill.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use clap::ValueEnum;
use serde::{Deserialize, Serialize};

use crate::error::CliFailure;
use crate::io::atomic_write;
use crate::output::{CsvBuilder, OutputFormat};
use crate::skills;

/// Supported AI coding-agent skill hosts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, ValueEnum, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum SetupHost {
    All,
    Agents,
    Claude,
    Codex,
    Cursor,
    Antigravity,
    Opencode,
    Dsh,
}

#[derive(Debug, Clone)]
pub struct SetupOpts {
    pub workspace: Option<PathBuf>,
    pub global: bool,
    pub all: bool,
    pub refresh_existing: bool,
    pub hosts: Vec<SetupHost>,
    pub dry_run: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillManifest {
    pub version: String,
    pub files: Vec<String>,
    pub digest: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct SetupTargetOutcome {
    pub host: String,
    pub scope: &'static str,
    pub path: String,
    pub action: &'static str,
    pub files_written: usize,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub backed_up: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SetupReport {
    pub ok: bool,
    pub version: String,
    pub dry_run: bool,
    pub targets: Vec<SetupTargetOutcome>,
}

/// Embedded PoE2 build-logic guide bundled alongside CLI reference topics.
pub const POE2_BUILD_LOGIC_MD: &str = r#"# PoE2 Build Logic & Anti-Hallucination Rules (PoBR)

1. **PoE2 only — never import PoE1 assumptions.**
   - Base passive Block cap is 50%, not 75%.
   - Resistances should target cap + overcap (Exposure is -30%); never equalize elemental resistances.
   - Item quality caps at 50%; `T1` is the highest affix tier; no Scouring/Alteration/Crafting Bench/Homogenising Omens.
   - Regular support gems are unique per `gemFamily` within one socket group and reusable across groups; build-wide `limit = 1` applies to Lineage Supports and `Legacy` socketables.
   - `Bonded` augment effects apply only to the Shaman ascendancy.
2. **Engine truth first — never guess DPS/EHP or hidden interactions.**
   - Start with `pobr audit` (or `pobr build import <src> --intake --use`).
   - Always check `coverage_gate` (`unparsed`, `unmodelled`, `inactive_by_config`, `unset_conditions`). When `coverage_gate.required == true`, inspect and confirm core mechanics with the user before recommending cuts or swaps.
   - Test every proposed change with `pobr what-if` or `pobr verify --expect up|down|flat` before committing.
3. **Broad multi-pattern search prevents misses.**
   - When searching mechanics with `pobr lookup mechanism`, use concrete modifier words (`per`, `gain`, `as extra`, `converted`, `increased`, `more`, `while`, `on`) rather than vague paraphrases; keep queries to 1-2 terms and run multiple angles if needed.
4. **Zero-cookie network discipline.**
   - Never ask for, read, pass, or echo `POESESSID` or any account cookie.
   - Prefer `securable` (instant buyout) for trade URLs and public live checks.
"#;

/// Canonical skill file set (`relative_path -> content`) deployed by `pobr setup`.
pub fn bundled_skill_files() -> Vec<(String, String)> {
    let mut files: Vec<(String, String)> = Vec::new();
    let mut skill_md = String::new();
    skill_md.push_str("---\n");
    skill_md.push_str("name: pobr\n");
    skill_md.push_str(
        "description: \"Path of Exile 2 (PoE2) build calculator, dewatered audit, coverage gate, CoW what-if/verify/ablate, offline solvers, cross-catalog encyclopedia, craft odds, regex, and zero-cookie public trade/econ/ninja CLI (`pobr`).\"\n",
    );
    skill_md.push_str("---\n\n");
    skill_md.push_str(
        "> Strictly CLI-driven: run `pobr` subcommands directly. Keep outputs concise (CSV by default; use `--json --fields <paths>` and `--max-output-bytes <N>` for bounded JSON).\n\n",
    );
    skill_md.push_str(&skills::render_skill(None).unwrap_or_default());
    skill_md.push_str("\n\n## Installed References\n\n");
    skill_md.push_str(
        "- `references/poe2-build-logic.md` — PoE2 mechanics guardrails & anti-hallucination rules\n",
    );
    for topic in skills::TOPICS {
        let _ = writeln!(
            skill_md,
            "- `references/{}.md` — {}",
            topic.name, topic.summary
        );
    }
    files.push(("SKILL.md".to_string(), skill_md));
    files.push((
        "references/poe2-build-logic.md".to_string(),
        POE2_BUILD_LOGIC_MD.to_string(),
    ));
    for topic in skills::TOPICS {
        files.push((
            format!("references/{}.md", topic.name),
            topic.content.to_string(),
        ));
    }
    files
}

/// Computes the deterministic manifest for the current binary's bundled skill bundle.
pub fn current_skill_manifest() -> SkillManifest {
    let files = bundled_skill_files();
    let mut hasher_input = String::new();
    let mut names = Vec::with_capacity(files.len());
    for (name, body) in &files {
        names.push(name.clone());
        hasher_input.push_str(name);
        hasher_input.push('\0');
        hasher_input.push_str(body);
        hasher_input.push('\n');
    }
    SkillManifest {
        version: env!("CARGO_PKG_VERSION").to_string(),
        files: names,
        digest: pobr_gamedata::sha256_hex(hasher_input.as_bytes()),
    }
}

fn home_dir() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")
        .filter(|h| !h.is_empty())
        .map(PathBuf::from);
    #[cfg(windows)]
    {
        home.or_else(|| {
            std::env::var_os("USERPROFILE")
                .filter(|h| !h.is_empty())
                .map(PathBuf::from)
        })
    }
    #[cfg(not(windows))]
    {
        home
    }
}

fn backup_root_dir() -> PathBuf {
    if let Some(xdg) = std::env::var_os("XDG_CACHE_HOME")
        && !xdg.is_empty()
    {
        return PathBuf::from(xdg)
            .join("pobr")
            .join("backups")
            .join("skills");
    }
    if let Some(home) = home_dir() {
        return home
            .join(".cache")
            .join("pobr")
            .join("backups")
            .join("skills");
    }
    std::env::temp_dir().join("pobr-skill-backups")
}

/// Known global skill directories inspected by `--refresh-existing` and `pobr doctor`.
pub fn known_global_skill_dirs() -> Vec<(&'static str, PathBuf)> {
    let Some(home) = home_dir() else {
        return Vec::new();
    };
    vec![
        ("agents", home.join(".agents").join("skills").join("pobr")),
        ("claude", home.join(".claude").join("skills").join("pobr")),
        ("codex", home.join(".codex").join("skills").join("pobr")),
        ("cursor", home.join(".cursor").join("skills").join("pobr")),
        (
            "antigravity",
            home.join(".gemini")
                .join("antigravity")
                .join("skills")
                .join("pobr"),
        ),
        ("dsh", home.join(".dsh").join("skills").join("pobr")),
    ]
}

fn expand_hosts(hosts: &[SetupHost]) -> BTreeSet<SetupHost> {
    if hosts.is_empty() || hosts.contains(&SetupHost::All) {
        return [
            SetupHost::Agents,
            SetupHost::Claude,
            SetupHost::Cursor,
            SetupHost::Dsh,
        ]
        .into_iter()
        .collect();
    }
    let mut set = BTreeSet::new();
    for &h in hosts {
        match h {
            SetupHost::All => {
                set.extend([
                    SetupHost::Agents,
                    SetupHost::Claude,
                    SetupHost::Cursor,
                    SetupHost::Dsh,
                ]);
            }
            SetupHost::Opencode => {
                set.insert(SetupHost::Agents);
            }
            other => {
                set.insert(other);
            }
        }
    }
    set
}

fn host_target_dir(host: SetupHost, root: &Path, global: bool) -> (&'static str, PathBuf) {
    match host {
        SetupHost::Agents | SetupHost::Opencode | SetupHost::All => {
            ("agents", root.join(".agents").join("skills").join("pobr"))
        }
        SetupHost::Claude => ("claude", root.join(".claude").join("skills").join("pobr")),
        SetupHost::Codex => {
            if global {
                ("codex", root.join(".codex").join("skills").join("pobr"))
            } else {
                ("agents", root.join(".agents").join("skills").join("pobr"))
            }
        }
        SetupHost::Cursor => ("cursor", root.join(".cursor").join("skills").join("pobr")),
        SetupHost::Antigravity => {
            if global {
                (
                    "antigravity",
                    root.join(".gemini")
                        .join("antigravity")
                        .join("skills")
                        .join("pobr"),
                )
            } else {
                ("agents", root.join(".agents").join("skills").join("pobr"))
            }
        }
        SetupHost::Dsh => ("dsh", root.join(".dsh").join("skills").join("pobr")),
    }
}

fn is_symlink_path(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink())
}

fn is_pobr_source_repo(dir: &Path) -> bool {
    dir.join("apps")
        .join("pobr-cli")
        .join("src")
        .join("skills")
        .join("overview.md")
        .is_file()
}

pub fn run_setup(opts: &SetupOpts, format: OutputFormat) -> Result<String, CliFailure> {
    let manifest = current_skill_manifest();
    let mut bundle = bundled_skill_files();
    let manifest_json = format!("{}\n", serde_json::to_string_pretty(&manifest)?);
    bundle.push((".pobr-skill-manifest.json".to_string(), manifest_json));

    let mut targets_to_visit: Vec<(&'static str, &'static str, PathBuf)> = Vec::new();
    let mut seen_paths: BTreeSet<PathBuf> = BTreeSet::new();

    if opts.refresh_existing {
        for (host, path) in known_global_skill_dirs() {
            if path.exists() && seen_paths.insert(path.clone()) {
                targets_to_visit.push((host, "global", path));
            }
        }
    } else {
        let hosts = expand_hosts(&opts.hosts);
        let want_global = opts.global || opts.all;
        let want_workspace = !opts.global || opts.all || opts.workspace.is_some();

        if want_workspace {
            let ws_root = match &opts.workspace {
                Some(p) => p.clone(),
                None => std::env::current_dir()
                    .map_err(|e| CliFailure::internal(format!("resolve current directory: {e}")))?,
            };
            for &h in &hosts {
                let (label, dir) = host_target_dir(h, &ws_root, false);
                if seen_paths.insert(dir.clone()) {
                    targets_to_visit.push((label, "workspace", dir));
                }
            }
        }

        if want_global {
            let home = home_dir().ok_or_else(|| {
                CliFailure::bad_request(
                    "cannot resolve user home directory (HOME / USERPROFILE not set)",
                )
            })?;
            for &h in &hosts {
                let (label, dir) = host_target_dir(h, &home, true);
                if seen_paths.insert(dir.clone()) {
                    targets_to_visit.push((label, "global", dir));
                }
            }
        }
    }

    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let backup_base = backup_root_dir().join(format!("{ts}"));

    let mut outcomes = Vec::with_capacity(targets_to_visit.len());
    for (host, scope, dest_dir) in targets_to_visit {
        // Safety: skip symlinked roots or symlinked skill dirs.
        if is_symlink_path(&dest_dir)
            || dest_dir.parent().is_some_and(is_symlink_path)
            || dest_dir
                .parent()
                .and_then(Path::parent)
                .is_some_and(is_symlink_path)
        {
            outcomes.push(SetupTargetOutcome {
                host: host.to_string(),
                scope,
                path: dest_dir.display().to_string(),
                action: "skipped_symlink",
                files_written: 0,
                backed_up: Vec::new(),
                note: Some("refused to write through symlinked skill path".to_string()),
            });
            continue;
        }
        // Safety: if targeting workspace inside the PoBR source repo itself, skip `.claude/skills` symlink etc.
        if scope == "workspace"
            && dest_dir.ancestors().nth(3).is_some_and(is_pobr_source_repo)
            && !opts.workspace.is_some()
        {
            outcomes.push(SetupTargetOutcome {
                host: host.to_string(),
                scope,
                path: dest_dir.display().to_string(),
                action: "skipped_source_repo",
                files_written: 0,
                backed_up: Vec::new(),
                note: Some(
                    "running inside PoBR source repo; pass `--global` or `--workspace <dir>` explicitly"
                        .to_string(),
                ),
            });
            continue;
        }

        let existing_manifest: Option<SkillManifest> =
            fs::read_to_string(dest_dir.join(".pobr-skill-manifest.json"))
                .ok()
                .and_then(|raw| serde_json::from_str(&raw).ok());

        let up_to_date = existing_manifest
            .as_ref()
            .is_some_and(|m| m.digest == manifest.digest)
            && bundle.iter().all(|(rel, expected)| {
                fs::read_to_string(dest_dir.join(rel))
                    .ok()
                    .is_some_and(|actual| actual == *expected)
            });

        if up_to_date {
            outcomes.push(SetupTargetOutcome {
                host: host.to_string(),
                scope,
                path: dest_dir.display().to_string(),
                action: "up_to_date",
                files_written: 0,
                backed_up: Vec::new(),
                note: None,
            });
            continue;
        }

        let existed = dest_dir.exists();
        let mut backed_up = Vec::new();
        let mut written = 0usize;

        for (rel, content) in &bundle {
            let target_file = dest_dir.join(rel);
            if target_file.is_file()
                && rel != ".pobr-skill-manifest.json"
                && let Ok(old) = fs::read_to_string(&target_file)
                && old != *content
            {
                let backup_file = backup_base.join(host).join(rel);
                if !opts.dry_run {
                    atomic_write(&backup_file, old.as_bytes()).map_err(|e| {
                        CliFailure::internal(format!(
                            "backup {} -> {}: {e}",
                            target_file.display(),
                            backup_file.display()
                        ))
                    })?;
                }
                backed_up.push(backup_file.display().to_string());
            }
            if !opts.dry_run {
                atomic_write(&target_file, content.as_bytes()).map_err(|e| {
                    CliFailure::internal(format!("write {}: {e}", target_file.display()))
                })?;
            }
            written += 1;
        }

        outcomes.push(SetupTargetOutcome {
            host: host.to_string(),
            scope,
            path: dest_dir.display().to_string(),
            action: if opts.dry_run {
                if existed {
                    "would_update"
                } else {
                    "would_install"
                }
            } else if existed {
                "updated"
            } else {
                "installed"
            },
            files_written: written,
            backed_up,
            note: None,
        });
    }

    let report = SetupReport {
        ok: true,
        version: manifest.version,
        dry_run: opts.dry_run,
        targets: outcomes,
    };

    if format.is_json() {
        return format.format_json(&report);
    }

    match format {
        OutputFormat::Auto | OutputFormat::Csv => {
            let mut csv = CsvBuilder::new(&["host", "scope", "action", "files", "path", "note"]);
            for t in &report.targets {
                let files = t.files_written.to_string();
                csv.row([
                    t.host.as_str(),
                    t.scope,
                    t.action,
                    files.as_str(),
                    t.path.as_str(),
                    t.note.as_deref().unwrap_or(""),
                ]);
            }
            Ok(csv.finish())
        }
        OutputFormat::Text => {
            let mut s = String::new();
            let _ = writeln!(
                s,
                "pobr setup (v{}, dry_run={}):",
                report.version, report.dry_run
            );
            for t in &report.targets {
                let _ = writeln!(
                    s,
                    "  [{}/{}] {}: {} ({} files){}",
                    t.scope,
                    t.host,
                    t.action,
                    t.path,
                    t.files_written,
                    t.note
                        .as_deref()
                        .map(|n| format!(" — {n}"))
                        .unwrap_or_default()
                );
                for b in &t.backed_up {
                    let _ = writeln!(s, "    backup: {b}");
                }
            }
            Ok(s)
        }
        OutputFormat::JsonPretty | OutputFormat::JsonCompact => unreachable!(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn setup_installs_updates_and_backs_up_modified_skill_in_temp_workspace() {
        let dir = std::env::temp_dir().join(format!("pobr-setup-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let opts = SetupOpts {
            workspace: Some(dir.clone()),
            global: false,
            all: false,
            refresh_existing: false,
            hosts: vec![SetupHost::Agents, SetupHost::Claude],
            dry_run: false,
        };
        let out = run_setup(&opts, OutputFormat::JsonCompact).unwrap();
        let v: serde_json::Value = serde_json::from_str(&out).unwrap();
        assert_eq!(v["ok"], true);
        assert_eq!(v["targets"].as_array().unwrap().len(), 2);
        assert!(dir.join(".agents/skills/pobr/SKILL.md").is_file());
        assert!(
            dir.join(".claude/skills/pobr/references/poe2-build-logic.md")
                .is_file()
        );

        // Second run is idempotent (`up_to_date`).
        let second = run_setup(&opts, OutputFormat::JsonCompact).unwrap();
        let v2: serde_json::Value = serde_json::from_str(&second).unwrap();
        for t in v2["targets"].as_array().unwrap() {
            assert_eq!(t["action"], "up_to_date");
        }

        // Modifying a file triggers backup + update.
        fs::write(
            dir.join(".agents/skills/pobr/SKILL.md"),
            "custom user note\n",
        )
        .unwrap();
        let third = run_setup(&opts, OutputFormat::JsonCompact).unwrap();
        let v3: serde_json::Value = serde_json::from_str(&third).unwrap();
        let agents_entry = v3["targets"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["host"] == "agents")
            .unwrap();
        assert_eq!(agents_entry["action"], "updated");
        assert!(!agents_entry["backed_up"].as_array().unwrap().is_empty());

        let _ = fs::remove_dir_all(&dir);
    }
}
