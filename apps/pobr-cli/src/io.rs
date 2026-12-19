//! Atomic file I/O, advisory file locking, and bounded stdin helpers.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::error::CliFailure;

static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Maximum UTF-8 input accepted from stdin (64 MiB).
pub const MAX_CLI_INPUT_BYTES: u64 = 64 * 1024 * 1024;

/// Returns a deterministic key for the canonicalized target path so lock acquisition
/// treats equivalent relative, absolute, and symlink paths identically.
pub fn file_lock_key(path: &Path) -> u64 {
    let canonical = fs::canonicalize(path).unwrap_or_else(|_| {
        let abs = if path.is_absolute() {
            path.to_path_buf()
        } else {
            std::env::current_dir()
                .map(|cwd| cwd.join(path))
                .unwrap_or_else(|_| path.to_path_buf())
        };
        if let (Some(parent), Some(name)) = (abs.parent(), abs.file_name()) {
            fs::canonicalize(parent)
                .map(|p| p.join(name))
                .unwrap_or(abs)
        } else {
            abs
        }
    });
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in canonical.as_os_str().as_encoded_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

fn lock_dir_path() -> PathBuf {
    if let Some(runtime_dir) = std::env::var_os("XDG_RUNTIME_DIR")
        && !runtime_dir.is_empty()
    {
        let dir = PathBuf::from(runtime_dir);
        if dir.is_dir() {
            return dir.join("pobr-locks");
        }
    }
    if let Some(cache_dir) = std::env::var_os("XDG_CACHE_HOME")
        && !cache_dir.is_empty()
    {
        return PathBuf::from(cache_dir).join("pobr").join("locks");
    }
    if let Some(home) = std::env::var_os("HOME")
        && !home.is_empty()
    {
        return PathBuf::from(home)
            .join(".cache")
            .join("pobr")
            .join("locks");
    }
    #[cfg(windows)]
    if let Some(local_app_data) = std::env::var_os("LOCALAPPDATA")
        && !local_app_data.is_empty()
    {
        return PathBuf::from(local_app_data).join("pobr").join("locks");
    }
    let user = std::env::var("USER")
        .or_else(|_| std::env::var("LOGNAME"))
        .or_else(|_| std::env::var("USERNAME"))
        .unwrap_or_default();
    let sanitized: String = user
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(32)
        .collect();
    let suffix = if sanitized.is_empty() {
        "default"
    } else {
        sanitized.as_str()
    };
    std::env::temp_dir().join(format!("pobr-locks-{suffix}"))
}

#[cfg(unix)]
fn current_unix_uid() -> Option<u32> {
    use std::os::unix::fs::MetadataExt;
    if let Ok(meta) = fs::metadata("/proc/self") {
        return Some(meta.uid());
    }
    // Fallback for non-procfs Unix (e.g. macOS): probe UID via a newly created private temp file.
    let probe = std::env::temp_dir().join(format!(
        ".pobr-uid-probe.{}.{}",
        std::process::id(),
        TMP_COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
        .ok()?;
    let uid = file.metadata().ok().map(|m| m.uid());
    drop(file);
    let _ = fs::remove_file(&probe);
    uid
}

#[cfg(unix)]
fn is_trusted_lock_dir(lock_dir: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let Ok(meta) = fs::symlink_metadata(lock_dir) else {
        return false;
    };
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return false;
    }
    if (meta.mode() & 0o077) != 0 {
        return false;
    }
    match current_unix_uid() {
        Some(uid) => meta.uid() == uid,
        None => false,
    }
}

#[cfg(not(unix))]
fn is_trusted_lock_dir(lock_dir: &Path) -> bool {
    fs::symlink_metadata(lock_dir).is_ok_and(|meta| !meta.file_type().is_symlink() && meta.is_dir())
}

fn create_lock_dir(lock_dir: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(lock_dir)
}

fn acquire_file_lock_in(path: &Path, lock_dir: &Path) -> Option<(u64, File)> {
    let hash = file_lock_key(path);
    create_lock_dir(lock_dir).ok()?;
    if !is_trusted_lock_dir(lock_dir) {
        return None;
    }
    let lock_path = lock_dir.join(format!("{hash:016x}.lock"));
    if fs::symlink_metadata(&lock_path)
        .is_ok_and(|meta| meta.file_type().is_symlink() || !meta.is_file())
    {
        return None;
    }
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(lock_path)
        .ok()?;
    file.lock().ok()?;
    Some((hash, file))
}

/// Acquires an exclusive advisory lock scoped to `path` in a private per-user runtime/cache
/// directory so concurrent read-modify-write commands serialize without polluting target
/// directories or trusting attacker-controlled directories in shared temp roots.
pub fn acquire_file_lock(path: &Path) -> Option<(u64, File)> {
    let lock_dir = lock_dir_path();
    acquire_file_lock_in(path, &lock_dir)
}

/// Atomically writes `bytes` to `path` via a sibling temp file and rename.
pub fn atomic_write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }

    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));

    let mut tmp_path: Option<PathBuf> = None;
    let mut file = None;
    for _ in 0..32 {
        let seq = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let candidate = parent.join(format!(".pobr.tmp.{}.{seq}", std::process::id()));
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(opened) => {
                tmp_path = Some(candidate);
                file = Some(opened);
                break;
            }
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(err),
        }
    }
    let Some(tmp_path) = tmp_path else {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "failed to allocate temporary file for atomic write",
        ));
    };
    let mut file = file.expect("opened alongside tmp_path");

    let write_res = (|| -> io::Result<()> {
        file.write_all(bytes)?;
        file.flush()?;
        file.sync_all()?;
        Ok(())
    })();
    drop(file);

    if let Err(err) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }

    if let Err(err) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }
    Ok(())
}

/// Reads UTF-8 text from stdin up to [`MAX_CLI_INPUT_BYTES`].
pub fn read_stdin() -> Result<String, CliFailure> {
    let mut bytes = Vec::new();
    io::stdin()
        .take(MAX_CLI_INPUT_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| CliFailure::internal(format!("read stdin: {e}")))?;
    if bytes.len() as u64 > MAX_CLI_INPUT_BYTES {
        return Err(CliFailure::bad_request(format!(
            "stdin input exceeds maximum allowed size ({} MiB)",
            MAX_CLI_INPUT_BYTES / (1024 * 1024)
        )));
    }
    String::from_utf8(bytes)
        .map_err(|e| CliFailure::decode_error(format!("stdin is not valid UTF-8: {e}")))
}

/// Returns the persistent state file path storing the pinned default build path:
/// `POBR_ACTIVE_BUILD_FILE` -> `${XDG_CONFIG_HOME}/pobr/active-build` ->
/// `%APPDATA%/pobr/active-build` (Windows) -> `${HOME}/.config/pobr/active-build`.
pub fn active_build_state_path() -> Option<PathBuf> {
    if let Some(explicit) = std::env::var_os("POBR_ACTIVE_BUILD_FILE")
        && !explicit.is_empty()
    {
        return Some(PathBuf::from(explicit));
    }
    if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME")
        && !xdg.is_empty()
    {
        return Some(PathBuf::from(xdg).join("pobr").join("active-build"));
    }
    #[cfg(windows)]
    if let Some(appdata) = std::env::var_os("APPDATA")
        && !appdata.is_empty()
    {
        return Some(PathBuf::from(appdata).join("pobr").join("active-build"));
    }
    std::env::var_os("HOME").filter(|h| !h.is_empty()).map(|h| {
        PathBuf::from(h)
            .join(".config")
            .join("pobr")
            .join("active-build")
    })
}

/// Reads the pinned default build path if configured and non-empty.
pub fn read_pinned_build() -> Option<PathBuf> {
    let state_path = active_build_state_path()?;
    let raw = fs::read_to_string(state_path).ok()?;
    let trimmed = raw.lines().next().unwrap_or("").trim();
    (!trimmed.is_empty()).then(|| PathBuf::from(trimmed))
}

/// Canonicalizes `build_path` and writes it atomically to [`active_build_state_path`].
/// Returns `(canonical_build_path, state_file_path)`.
pub fn write_pinned_build(build_path: &Path) -> Result<(PathBuf, PathBuf), CliFailure> {
    let canonical = fs::canonicalize(build_path).map_err(|e| {
        CliFailure::bad_request(format!(
            "cannot resolve build path {}: {e}",
            build_path.display()
        ))
    })?;
    let canon_str = canonical.to_str().ok_or_else(|| {
        CliFailure::bad_request(format!(
            "cannot pin non-UTF-8 build path: {}",
            canonical.display()
        ))
    })?;
    if canon_str.contains(['\n', '\r']) {
        return Err(CliFailure::bad_request(
            "cannot pin build path containing newline characters",
        ));
    }
    let state_path = active_build_state_path().ok_or_else(|| {
        CliFailure::bad_request(
            "cannot locate config directory for pinned build (HOME / XDG_CONFIG_HOME is not set)",
        )
    })?;
    let mut payload = canon_str.to_string();
    payload.push('\n');
    atomic_write(&state_path, payload.as_bytes()).map_err(|e| {
        CliFailure::internal(format!("write pinned build {}: {e}", state_path.display()))
    })?;
    Ok((canonical, state_path))
}

/// Clears the pinned default build file (idempotent).
/// Returns `(was_cleared, previous_path, state_file_path)`.
pub fn clear_pinned_build() -> Result<(bool, Option<PathBuf>, Option<PathBuf>), CliFailure> {
    let Some(state_path) = active_build_state_path() else {
        return Ok((false, None, None));
    };
    let previous = fs::read_to_string(&state_path).ok().and_then(|raw| {
        let trimmed = raw.lines().next().unwrap_or("").trim();
        (!trimmed.is_empty()).then(|| PathBuf::from(trimmed))
    });
    match fs::remove_file(&state_path) {
        Ok(()) => {
            if let Some(parent) = state_path.parent()
                && parent.file_name().is_some_and(|n| n == "pobr")
            {
                let _ = fs::remove_dir(parent);
            }
            Ok((true, previous, Some(state_path)))
        }
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok((false, None, Some(state_path))),
        Err(err) => Err(CliFailure::internal(format!(
            "remove pinned build {}: {err}",
            state_path.display()
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atomic_write_creates_and_replaces_file_cleanly() {
        let dir = std::env::temp_dir().join(format!("pobr-cli-atomic-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let target = dir.join("nested/build.pobr.json");
        atomic_write(&target, b"first\n").unwrap();
        assert_eq!(fs::read_to_string(&target).unwrap(), "first\n");
        atomic_write(&target, b"second\n").unwrap();
        assert_eq!(fs::read_to_string(&target).unwrap(), "second\n");
        let leftovers: Vec<_> = fs::read_dir(target.parent().unwrap())
            .unwrap()
            .filter_map(|e| e.ok())
            .collect();
        assert_eq!(leftovers.len(), 1);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn file_lock_key_matches_equivalent_path_spellings() {
        let dir = std::env::temp_dir().join(format!("pobr-cli-lockkey-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let sub = dir.join("sub");
        fs::create_dir_all(&sub).unwrap();
        let file = dir.join("hero.pobr.json");
        fs::write(&file, "{}\n").unwrap();

        let non_canonical = sub.join("../hero.pobr.json");
        let canonical = fs::canonicalize(&file).unwrap();
        assert_eq!(file_lock_key(&non_canonical), file_lock_key(&canonical));

        #[cfg(unix)]
        {
            let link = dir.join("alias.pobr.json");
            std::os::unix::fs::symlink(&file, &link).unwrap();
            assert_eq!(file_lock_key(&link), file_lock_key(&canonical));
        }

        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn acquire_file_lock_in_rejects_symlink_and_group_writable_lock_dirs() {
        use std::os::unix::fs::PermissionsExt;

        let dir = std::env::temp_dir().join(format!("pobr-cli-locksec-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let target = dir.join("hero.pobr.json");
        fs::write(&target, "{}\n").unwrap();

        // Private 0700 directory owned by current user succeeds.
        let good_dir = dir.join("good-locks");
        assert!(acquire_file_lock_in(&target, &good_dir).is_some());

        // Group/world-writable directory is rejected.
        let open_dir = dir.join("open-locks");
        fs::create_dir_all(&open_dir).unwrap();
        fs::set_permissions(&open_dir, fs::Permissions::from_mode(0o777)).unwrap();
        assert!(acquire_file_lock_in(&target, &open_dir).is_none());

        // Symlinked lock directory is rejected.
        let sym_dir = dir.join("sym-locks");
        std::os::unix::fs::symlink(&good_dir, &sym_dir).unwrap();
        assert!(acquire_file_lock_in(&target, &sym_dir).is_none());

        let _ = fs::remove_dir_all(&dir);
    }
}
