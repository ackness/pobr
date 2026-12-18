//! Standalone game-data discovery with explicit provenance.
//!
//! Priority order (first match wins):
//! 1. Explicit `--data-pack <pobr-data.json.gz>` (`Pack`) or `--data-dir <path>` (`Flag`)
//! 2. `POBR_DATA_ROOT` environment variable (`Env`)
//! 3. `<current_exe_dir>/../share/pobr/data` portable install layout (`Portable`)
//! 4. `${XDG_DATA_HOME:-$HOME/.local/share}/pobr/data` on Unix / `%LOCALAPPDATA%\pobr\data` on Windows (`Xdg`)
//! 5. Dev repo checkout `CARGO_MANIFEST_DIR/../../data` only if `CURRENT` exists (`Repo`)

use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::{GameData, LoadError};

const DEFAULT_PACK_FILENAME: &str = "pobr-data.json.gz";

/// Where the active game data came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DataSourceKind {
    Flag,
    Env,
    Portable,
    Xdg,
    Repo,
    Pack,
}

impl DataSourceKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Flag => "flag",
            Self::Env => "env",
            Self::Portable => "portable",
            Self::Xdg => "xdg",
            Self::Repo => "repo",
            Self::Pack => "pack",
        }
    }
}

impl fmt::Display for DataSourceKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// CLI/caller overrides for data discovery.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ResolveOptions {
    pub data_dir: Option<PathBuf>,
    pub data_pack: Option<PathBuf>,
}

/// Process environment inputs for standalone discovery (injectable in tests).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ResolveEnv {
    pub pobr_data_root: Option<PathBuf>,
    pub pobr_data_version: Option<String>,
    pub current_exe: Option<PathBuf>,
    pub xdg_data_home: Option<PathBuf>,
    pub home: Option<PathBuf>,
    pub local_app_data: Option<PathBuf>,
    pub repo_data_root: Option<PathBuf>,
    pub is_windows: bool,
}

impl ResolveEnv {
    /// Captures inputs from the live process environment.
    pub fn from_system() -> Self {
        let non_empty_path = |key: &str| {
            std::env::var_os(key)
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
        };
        let pobr_data_version = std::env::var("POBR_DATA_VERSION")
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty());
        let raw_repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        let repo_data_root = Some(raw_repo.canonicalize().unwrap_or(raw_repo));

        Self {
            pobr_data_root: non_empty_path("POBR_DATA_ROOT"),
            pobr_data_version,
            current_exe: std::env::current_exe().ok(),
            xdg_data_home: non_empty_path("XDG_DATA_HOME"),
            home: non_empty_path("HOME"),
            local_app_data: non_empty_path("LOCALAPPDATA"),
            repo_data_root,
            is_windows: cfg!(windows),
        }
    }
}

/// A resolved game-data location with its provenance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolvedDataLocation {
    /// An unpacked version directory on disk.
    Directory {
        source: DataSourceKind,
        /// The root data directory (containing `CURRENT`) or the explicit version directory.
        root: PathBuf,
        /// The concrete version directory containing `manifest.json` and domain layers.
        version_dir: PathBuf,
        /// Active data version resolved from `CURRENT` / `POBR_DATA_VERSION`, if applicable.
        version: Option<String>,
    },
    /// A single-file `pobr-data.json.gz` archive on disk.
    Pack {
        source: DataSourceKind,
        path: PathBuf,
    },
}

impl ResolvedDataLocation {
    pub const fn source(&self) -> DataSourceKind {
        match self {
            Self::Directory { source, .. } | Self::Pack { source, .. } => *source,
        }
    }

    /// The primary path that [`Self::load`] reads (`version_dir` for directories, file path for packs).
    pub fn path(&self) -> &Path {
        match self {
            Self::Directory { version_dir, .. } => version_dir,
            Self::Pack { path, .. } => path,
        }
    }

    /// The data root directory (for directories) or pack file path (for packs).
    pub fn root_path(&self) -> &Path {
        match self {
            Self::Directory { root, .. } => root,
            Self::Pack { path, .. } => path,
        }
    }

    pub fn version(&self) -> Option<&str> {
        match self {
            Self::Directory { version, .. } => version.as_deref(),
            Self::Pack { .. } => None,
        }
    }

    pub const fn is_pack(&self) -> bool {
        matches!(self, Self::Pack { .. })
    }

    /// Opens the resolved location as a [`GameData`] loader.
    pub fn load(&self) -> Result<GameData, LoadError> {
        match self {
            Self::Directory { version_dir, .. } => {
                if !version_dir.is_dir() {
                    return Err(LoadError::Io {
                        path: version_dir.clone(),
                        source: std::io::Error::new(
                            std::io::ErrorKind::NotFound,
                            "data version directory does not exist",
                        ),
                    });
                }
                Ok(GameData::new(version_dir.clone()))
            }
            Self::Pack { path, .. } => GameData::from_pack_file(path),
        }
    }
}

/// Resolves game data from explicit options and the live process environment.
pub fn resolve_data_location(opts: &ResolveOptions) -> Result<ResolvedDataLocation, LoadError> {
    resolve_data_location_with_env(opts, &ResolveEnv::from_system())
}

/// Pure, testable standalone data-location resolver using explicit [`ResolveEnv`].
pub fn resolve_data_location_with_env(
    opts: &ResolveOptions,
    env: &ResolveEnv,
) -> Result<ResolvedDataLocation, LoadError> {
    let version_override = env
        .pobr_data_version
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty());

    // 0. Explicit --data-pack
    if let Some(pack_path) = &opts.data_pack {
        if !pack_path.is_file() {
            return Err(LoadError::Io {
                path: pack_path.clone(),
                source: std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    "data pack file not found",
                ),
            });
        }
        return Ok(ResolvedDataLocation::Pack {
            source: DataSourceKind::Pack,
            path: pack_path.clone(),
        });
    }

    // 1. Explicit --data-dir (strict: never falls through to lower-priority sources)
    if let Some(dir) = &opts.data_dir {
        return resolve_explicit_dir(dir, DataSourceKind::Flag, version_override);
    }

    // 2. POBR_DATA_ROOT env var (strict: never falls through when explicitly set)
    if let Some(dir) = &env.pobr_data_root {
        return resolve_explicit_dir(dir, DataSourceKind::Env, version_override);
    }

    let mut searched = Vec::new();

    // 3. Portable install layout: <current_exe_dir>/../share/pobr/data
    if let Some(exe) = &env.current_exe
        && let Some(exe_dir) = exe.parent()
    {
        let portable_dir = exe_dir
            .parent()
            .map_or_else(|| exe_dir.join(".."), Path::to_path_buf)
            .join("share")
            .join("pobr")
            .join("data");
        searched.push(format!("portable:{}", portable_dir.display()));
        if let Some(found) =
            try_discovered_root(&portable_dir, DataSourceKind::Portable, version_override)?
        {
            return Ok(found);
        }
    }

    // 4. User data dir: ${XDG_DATA_HOME:-$HOME/.local/share}/pobr/data (or %LOCALAPPDATA%\pobr\data on Windows)
    if let Some(xdg_dir) = xdg_data_root(env) {
        searched.push(format!("xdg:{}", xdg_dir.display()));
        if let Some(found) = try_discovered_root(&xdg_dir, DataSourceKind::Xdg, version_override)? {
            return Ok(found);
        }
    }

    // 5. Dev repo checkout: CARGO_MANIFEST_DIR/../../data only if CURRENT exists
    if let Some(repo_dir) = &env.repo_data_root {
        searched.push(format!("repo:{}", repo_dir.display()));
        if repo_dir.join("CURRENT").is_file() {
            let version = resolve_version_in_root(repo_dir, version_override)?;
            return Ok(ResolvedDataLocation::Directory {
                source: DataSourceKind::Repo,
                root: repo_dir.clone(),
                version_dir: repo_dir.join(&version),
                version: Some(version),
            });
        }
    }

    let detail = if searched.is_empty() {
        "no candidate data directories available".to_string()
    } else {
        format!("searched {}", searched.join(", "))
    };
    Err(LoadError::Io {
        path: PathBuf::from("data"),
        source: std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!(
                "game data not found ({detail}); pass --data-dir, --data-pack, or set POBR_DATA_ROOT"
            ),
        ),
    })
}

fn xdg_data_root(env: &ResolveEnv) -> Option<PathBuf> {
    if env.is_windows {
        return env
            .local_app_data
            .as_ref()
            .map(|dir| dir.join("pobr").join("data"));
    }
    if let Some(xdg) = &env.xdg_data_home {
        return Some(xdg.join("pobr").join("data"));
    }
    env.home
        .as_ref()
        .map(|home| home.join(".local").join("share").join("pobr").join("data"))
}

/// Resolves an explicitly requested `--data-dir` or `POBR_DATA_ROOT`.
///
/// Accepts either a data root directory (containing `CURRENT`, a `POBR_DATA_VERSION`
/// subdirectory, or `pobr-data.json.gz`) or a direct version directory (containing
/// `manifest.json` or `base/`).
fn resolve_explicit_dir(
    dir: &Path,
    source: DataSourceKind,
    version_override: Option<&str>,
) -> Result<ResolvedDataLocation, LoadError> {
    if !dir.exists() {
        return Err(LoadError::Io {
            path: dir.to_path_buf(),
            source: std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "data directory does not exist",
            ),
        });
    }
    if dir.join("CURRENT").is_file() {
        let version = resolve_version_in_root(dir, version_override)?;
        return Ok(ResolvedDataLocation::Directory {
            source,
            root: dir.to_path_buf(),
            version_dir: dir.join(&version),
            version: Some(version),
        });
    }
    if dir.join("manifest.json").is_file() || dir.join("base").is_dir() {
        return Ok(ResolvedDataLocation::Directory {
            source,
            root: dir.to_path_buf(),
            version_dir: dir.to_path_buf(),
            version: None,
        });
    }
    if let Some(ver) = version_override {
        validate_version_segment(ver, dir)?;
        let candidate = dir.join(ver);
        if candidate.is_dir() {
            return Ok(ResolvedDataLocation::Directory {
                source,
                root: dir.to_path_buf(),
                version_dir: candidate,
                version: Some(ver.to_string()),
            });
        }
    }
    let pack = dir.join(DEFAULT_PACK_FILENAME);
    if pack.is_file() {
        return Ok(ResolvedDataLocation::Pack { source, path: pack });
    }
    Err(LoadError::Io {
        path: dir.join("CURRENT"),
        source: std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "data directory has neither CURRENT nor manifest.json",
        ),
    })
}

/// Checks an auto-discovered candidate root (`portable` or `xdg`).
/// Returns `Ok(None)` when no data is installed at `dir`.
fn try_discovered_root(
    dir: &Path,
    source: DataSourceKind,
    version_override: Option<&str>,
) -> Result<Option<ResolvedDataLocation>, LoadError> {
    if !dir.is_dir() {
        return Ok(None);
    }
    if dir.join("CURRENT").is_file() {
        let version = resolve_version_in_root(dir, version_override)?;
        return Ok(Some(ResolvedDataLocation::Directory {
            source,
            root: dir.to_path_buf(),
            version_dir: dir.join(&version),
            version: Some(version),
        }));
    }
    if let Some(ver) = version_override {
        validate_version_segment(ver, dir)?;
        let candidate = dir.join(ver);
        if candidate.is_dir() {
            return Ok(Some(ResolvedDataLocation::Directory {
                source,
                root: dir.to_path_buf(),
                version_dir: candidate,
                version: Some(ver.to_string()),
            }));
        }
    }
    let pack = dir.join(DEFAULT_PACK_FILENAME);
    if pack.is_file() {
        return Ok(Some(ResolvedDataLocation::Pack { source, path: pack }));
    }
    Ok(None)
}

fn validate_version_segment(version: &str, base: &Path) -> Result<(), LoadError> {
    if !crate::is_safe_path_segment(version) {
        return Err(LoadError::Integrity {
            path: base.join("CURRENT"),
            message: format!("unsafe data version segment: {version:?}"),
        });
    }
    Ok(())
}

/// Reads the active version for a data root: `POBR_DATA_VERSION` if set, else `<root>/CURRENT`.
pub(crate) fn resolve_version_in_root(
    root: &Path,
    version_override: Option<&str>,
) -> Result<String, LoadError> {
    if let Some(ver) = version_override {
        validate_version_segment(ver, root)?;
        return Ok(ver.to_string());
    }
    let current_path = root.join("CURRENT");
    let content = fs::read_to_string(&current_path).map_err(|source| LoadError::Io {
        path: current_path.clone(),
        source,
    })?;
    if let Some(line) = content.lines().next() {
        let trimmed = line.trim();
        if !trimmed.is_empty() {
            validate_version_segment(trimmed, root)?;
            return Ok(trimmed.to_string());
        }
    }
    Err(LoadError::Io {
        path: current_path,
        source: std::io::Error::new(std::io::ErrorKind::InvalidData, "CURRENT file is empty"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    fn temp_root(tag: &str) -> PathBuf {
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "pobr-gamedata-resolve-{tag}-{}-{id}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn seed_data_root(root: &Path, version: &str) {
        fs::create_dir_all(root.join(version)).unwrap();
        fs::write(root.join("CURRENT"), format!("{version}\n")).unwrap();
        fs::write(
            root.join(version).join("manifest.json"),
            format!(
                r#"{{"schema_version":2,"poe_version":"{version}","languages":[],"domains":{{"base":[]}}}}"#
            ),
        )
        .unwrap();
    }

    #[test]
    fn resolution_priority_order_flag_env_portable_xdg_repo() {
        let base = temp_root("priority");
        let flag_dir = base.join("flag-data");
        let env_dir = base.join("env-data");
        let portable_exe = base.join("portable/bin/pobr");
        let portable_data = base.join("portable/share/pobr/data");
        let xdg_home = base.join("xdg");
        let xdg_data = xdg_home.join("pobr/data");
        let repo_data = base.join("repo-data");

        seed_data_root(&flag_dir, "1.0.0.1");
        seed_data_root(&env_dir, "1.0.0.2");
        fs::create_dir_all(portable_exe.parent().unwrap()).unwrap();
        seed_data_root(&portable_data, "1.0.0.3");
        seed_data_root(&xdg_data, "1.0.0.4");
        seed_data_root(&repo_data, "1.0.0.5");

        let full_env = ResolveEnv {
            pobr_data_root: Some(env_dir.clone()),
            pobr_data_version: None,
            current_exe: Some(portable_exe.clone()),
            xdg_data_home: Some(xdg_home.clone()),
            home: Some(base.join("home")),
            local_app_data: None,
            repo_data_root: Some(repo_data.clone()),
            is_windows: false,
        };

        // 1. --data-dir beats everything else
        let r = resolve_data_location_with_env(
            &ResolveOptions {
                data_dir: Some(flag_dir.clone()),
                data_pack: None,
            },
            &full_env,
        )
        .unwrap();
        assert_eq!(r.source(), DataSourceKind::Flag);
        assert_eq!(r.version(), Some("1.0.0.1"));

        // 2. POBR_DATA_ROOT beats portable, xdg, repo
        let r = resolve_data_location_with_env(&ResolveOptions::default(), &full_env).unwrap();
        assert_eq!(r.source(), DataSourceKind::Env);
        assert_eq!(r.version(), Some("1.0.0.2"));

        // 3. Portable beats xdg and repo
        let mut env = full_env.clone();
        env.pobr_data_root = None;
        let r = resolve_data_location_with_env(&ResolveOptions::default(), &env).unwrap();
        assert_eq!(r.source(), DataSourceKind::Portable);
        assert_eq!(r.version(), Some("1.0.0.3"));

        // 4. XDG beats repo (XDG_DATA_HOME)
        env.current_exe = Some(base.join("nowhere/bin/pobr"));
        let r = resolve_data_location_with_env(&ResolveOptions::default(), &env).unwrap();
        assert_eq!(r.source(), DataSourceKind::Xdg);
        assert_eq!(r.version(), Some("1.0.0.4"));

        // 4b. XDG falls back to $HOME/.local/share/pobr/data
        let home_data = base.join("home/.local/share/pobr/data");
        seed_data_root(&home_data, "1.0.0.41");
        env.xdg_data_home = None;
        let r = resolve_data_location_with_env(&ResolveOptions::default(), &env).unwrap();
        assert_eq!(r.source(), DataSourceKind::Xdg);
        assert_eq!(r.version(), Some("1.0.0.41"));

        // 4c. Windows uses %LOCALAPPDATA%\pobr\data
        let win_app = base.join("localappdata");
        seed_data_root(&win_app.join("pobr/data"), "1.0.0.42");
        let win_env = ResolveEnv {
            local_app_data: Some(win_app),
            repo_data_root: Some(repo_data.clone()),
            is_windows: true,
            ..Default::default()
        };
        let r = resolve_data_location_with_env(&ResolveOptions::default(), &win_env).unwrap();
        assert_eq!(r.source(), DataSourceKind::Xdg);
        assert_eq!(r.version(), Some("1.0.0.42"));

        // 5. Dev repo checkout only when CURRENT exists
        env.home = Some(base.join("empty-home"));
        let r = resolve_data_location_with_env(&ResolveOptions::default(), &env).unwrap();
        assert_eq!(r.source(), DataSourceKind::Repo);
        assert_eq!(r.version(), Some("1.0.0.5"));

        // Removing repo CURRENT causes NotFound
        fs::remove_file(repo_data.join("CURRENT")).unwrap();
        let err = resolve_data_location_with_env(&ResolveOptions::default(), &env).unwrap_err();
        std::assert_matches!(
            err,
            LoadError::Io { source, .. } if source.kind() == std::io::ErrorKind::NotFound
        );

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn explicit_env_or_flag_does_not_fall_back_when_missing() {
        let base = temp_root("strict-explicit");
        let repo_data = base.join("repo-data");
        seed_data_root(&repo_data, "1.0.0.5");

        let env = ResolveEnv {
            pobr_data_root: Some(base.join("does-not-exist")),
            repo_data_root: Some(repo_data.clone()),
            ..Default::default()
        };
        let err = resolve_data_location_with_env(&ResolveOptions::default(), &env).unwrap_err();
        std::assert_matches!(
            err,
            LoadError::Io { source, .. } if source.kind() == std::io::ErrorKind::NotFound
        );

        let flag_err = resolve_data_location_with_env(
            &ResolveOptions {
                data_dir: Some(base.join("missing-flag")),
                data_pack: None,
            },
            &ResolveEnv {
                repo_data_root: Some(repo_data),
                ..Default::default()
            },
        )
        .unwrap_err();
        std::assert_matches!(
            flag_err,
            LoadError::Io { source, .. } if source.kind() == std::io::ErrorKind::NotFound
        );

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn explicit_flag_accepts_direct_version_dir_and_data_pack() {
        let base = temp_root("direct-and-pack");
        let version_dir = base.join("synthetic");
        fs::create_dir_all(version_dir.join("base")).unwrap();
        fs::write(
            version_dir.join("manifest.json"),
            r#"{"schema_version":2,"poe_version":"test","languages":[],"domains":{"base":[]}}"#,
        )
        .unwrap();

        let r = resolve_data_location_with_env(
            &ResolveOptions {
                data_dir: Some(version_dir.clone()),
                data_pack: None,
            },
            &ResolveEnv::default(),
        )
        .unwrap();
        assert_eq!(r.source(), DataSourceKind::Flag);
        assert_eq!(r.path(), version_dir);
        assert!(r.load().is_ok());

        let pack_file = base.join("pobr-data.json.gz");
        fs::write(&pack_file, b"placeholder").unwrap();
        let r = resolve_data_location_with_env(
            &ResolveOptions {
                data_dir: None,
                data_pack: Some(pack_file.clone()),
            },
            &ResolveEnv::default(),
        )
        .unwrap();
        assert_eq!(r.source(), DataSourceKind::Pack);
        assert!(r.is_pack());
        assert_eq!(r.path(), pack_file);

        let _ = fs::remove_dir_all(&base);
    }
}
