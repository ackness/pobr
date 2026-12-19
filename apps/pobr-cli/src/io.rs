//! Atomic file I/O, advisory file locking, and bounded stdin helpers.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::error::CliFailure;

static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Maximum UTF-8 input accepted from stdin (64 MiB).
pub const MAX_CLI_INPUT_BYTES: u64 = 64 * 1024 * 1024;

/// Acquires an exclusive advisory lock scoped to `path` in a shared temp directory so
/// concurrent read-modify-write commands serialize without polluting target directories.
pub fn acquire_file_lock(path: &Path) -> Option<File> {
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
    let lock_dir = std::env::temp_dir().join("pobr-cli-locks");
    fs::create_dir_all(&lock_dir).ok()?;
    let lock_path = lock_dir.join(format!("{hash:016x}.lock"));
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(lock_path)
        .ok()?;
    file.lock().ok()?;
    Some(file)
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
}
