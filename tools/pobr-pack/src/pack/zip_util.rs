//! Safe, minimal ZIP extractor (Stored + Deflate) with RAII temp-dir management.
//!
//! Uses only `flate2` and `crc32fast` (already in the workspace lockfile) and
//! rejects path traversal, symlinks, duplicate entries, CRC mismatches, and zip bombs.

use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crc32fast::Hasher as Crc32;
use flate2::read::DeflateDecoder;

use crate::facts::trust::{read_regular, require, validate_relative_path};

const MAX_ENTRY_BYTES: u64 = 512 * 1024 * 1024;
const MAX_TOTAL_BYTES: u64 = 2 * 1024 * 1024 * 1024;
const EOCD_SIG: [u8; 4] = [0x50, 0x4b, 0x05, 0x06];
const CD_SIG: [u8; 4] = [0x50, 0x4b, 0x01, 0x02];
const LFH_SIG: [u8; 4] = [0x50, 0x4b, 0x03, 0x04];

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Either a borrowed existing directory or an extracted ZIP in a dedicated temp dir
/// cleaned up automatically on drop.
pub(crate) struct InputDir {
    path: PathBuf,
    owned_temp: Option<PathBuf>,
}

impl InputDir {
    /// Open either an existing directory or extract a `.zip` archive into a fresh empty directory.
    pub(crate) fn open(source: &Path, label: &str) -> Result<Self, String> {
        let meta = fs::symlink_metadata(source)
            .map_err(|e| format!("{label} ({}): {e}", source.display()))?;
        require(
            !meta.file_type().is_symlink(),
            &format!("{label} ({}): symlink input forbidden", source.display()),
        )?;
        if meta.is_dir() {
            return Ok(Self {
                path: source.to_path_buf(),
                owned_temp: None,
            });
        }
        let zip_bytes = read_regular(source)?;
        let temp_dir = fresh_temp_dir(label)?;
        if let Err(err) = extract_zip_bytes(&zip_bytes, &temp_dir) {
            let _ = fs::remove_dir_all(&temp_dir);
            return Err(format!("{label} ({}): {err}", source.display()));
        }
        Ok(Self {
            path: temp_dir.clone(),
            owned_temp: Some(temp_dir),
        })
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for InputDir {
    fn drop(&mut self) {
        if let Some(dir) = &self.owned_temp {
            let _ = fs::remove_dir_all(dir);
        }
    }
}

fn fresh_temp_dir(label: &str) -> Result<PathBuf, String> {
    let base = std::env::temp_dir();
    let pid = std::process::id();
    let clean_label: String = label
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    for _ in 0..1000 {
        let seq = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let candidate = base.join(format!("pobr-pack-{clean_label}-{pid}-{seq}"));
        match fs::create_dir(&candidate) {
            Ok(()) => return Ok(candidate),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => {
                return Err(format!(
                    "failed to create temp dir {}: {e}",
                    candidate.display()
                ));
            }
        }
    }
    Err("failed to allocate unique temp directory".into())
}

fn u16_le(bytes: &[u8], offset: usize) -> Result<u16, String> {
    let slice: [u8; 2] = bytes
        .get(offset..offset + 2)
        .ok_or("truncated ZIP header")?
        .try_into()
        .map_err(|_| "truncated ZIP header")?;
    Ok(u16::from_le_bytes(slice))
}

fn u32_le(bytes: &[u8], offset: usize) -> Result<u32, String> {
    let slice: [u8; 4] = bytes
        .get(offset..offset + 4)
        .ok_or("truncated ZIP header")?
        .try_into()
        .map_err(|_| "truncated ZIP header")?;
    Ok(u32::from_le_bytes(slice))
}

/// Extract a ZIP archive safely into an empty directory.
pub(crate) fn extract_zip_bytes(data: &[u8], dest: &Path) -> Result<(), String> {
    require(data.len() >= 22, "ZIP file too short")?;
    let search_start = data.len().saturating_sub(22 + 65535);
    let mut eocd_pos = None;
    for pos in (search_start..=data.len() - 22).rev() {
        if data[pos..pos + 4] == EOCD_SIG {
            let comment_len = u16_le(data, pos + 20)? as usize;
            if pos + 22 + comment_len == data.len() {
                eocd_pos = Some(pos);
                break;
            }
        }
    }
    let eocd = eocd_pos.ok_or("ZIP End-of-Central-Directory record not found")?;
    let disk_no = u16_le(data, eocd + 4)?;
    let cd_disk = u16_le(data, eocd + 6)?;
    require(
        disk_no == 0 && cd_disk == 0,
        "multi-disk ZIP archives are unsupported",
    )?;

    let entry_count = u16_le(data, eocd + 10)? as usize;
    let cd_size = u32_le(data, eocd + 12)? as usize;
    let cd_offset = u32_le(data, eocd + 16)? as usize;
    require(
        entry_count != 0xFFFF && cd_size != 0xFFFF_FFFF && cd_offset != 0xFFFF_FFFF,
        "ZIP64 archives are unsupported",
    )?;
    let cd_end = cd_offset
        .checked_add(cd_size)
        .filter(|&end| end <= data.len())
        .ok_or("ZIP central directory out of bounds")?;

    let mut pos = cd_offset;
    let mut seen = HashSet::new();
    let mut total_bytes: u64 = 0;

    for _ in 0..entry_count {
        require(
            pos + 46 <= cd_end && data[pos..pos + 4] == CD_SIG,
            "invalid ZIP central directory entry",
        )?;
        let method = u16_le(data, pos + 10)?;
        let expected_crc = u32_le(data, pos + 16)?;
        let comp_size = u32_le(data, pos + 20)? as usize;
        let uncomp_size = u32_le(data, pos + 24)? as u64;
        let name_len = u16_le(data, pos + 28)? as usize;
        let extra_len = u16_le(data, pos + 30)? as usize;
        let comment_len = u16_le(data, pos + 32)? as usize;
        let external_attr = u32_le(data, pos + 38)?;
        let lfh_offset = u32_le(data, pos + 42)? as usize;

        let name_start = pos + 46;
        let name_end = name_start + name_len;
        let next_pos = name_end + extra_len + comment_len;
        require(next_pos <= cd_end, "truncated ZIP central directory entry")?;
        let raw_name = std::str::from_utf8(&data[name_start..name_end])
            .map_err(|_| "non-UTF8 ZIP entry name")?;
        pos = next_pos;

        let unix_mode = (external_attr >> 16) & 0o170000;
        require(
            unix_mode != 0o120000,
            &format!("symlink entry forbidden in ZIP: {raw_name}"),
        )?;

        if raw_name.ends_with('/') {
            let trimmed = raw_name.trim_end_matches('/');
            if !trimmed.is_empty() {
                validate_relative_path(trimmed)?;
                fs::create_dir_all(dest.join(trimmed))
                    .map_err(|e| format!("create dir {trimmed}: {e}"))?;
            }
            continue;
        }

        validate_relative_path(raw_name)?;
        require(
            seen.insert(raw_name.to_owned()),
            &format!("duplicate ZIP entry: {raw_name}"),
        )?;
        require(
            uncomp_size <= MAX_ENTRY_BYTES,
            &format!("ZIP entry exceeds size limit: {raw_name}"),
        )?;
        total_bytes = total_bytes
            .checked_add(uncomp_size)
            .filter(|&t| t <= MAX_TOTAL_BYTES)
            .ok_or("ZIP archive exceeds total extracted size limit")?;

        require(
            lfh_offset + 30 <= data.len() && data[lfh_offset..lfh_offset + 4] == LFH_SIG,
            &format!("invalid local file header for {raw_name}"),
        )?;
        let lfh_name_len = u16_le(data, lfh_offset + 26)? as usize;
        let lfh_extra_len = u16_le(data, lfh_offset + 28)? as usize;
        let payload_start = lfh_offset + 30 + lfh_name_len + lfh_extra_len;
        let payload_end = payload_start
            .checked_add(comp_size)
            .filter(|&end| end <= data.len())
            .ok_or_else(|| format!("truncated payload for {raw_name}"))?;
        let compressed = &data[payload_start..payload_end];

        let target = dest.join(raw_name);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("create parent for {raw_name}: {e}"))?;
        }
        let mut out = File::create(&target).map_err(|e| format!("create {raw_name}: {e}"))?;
        let mut crc = Crc32::new();
        let mut written: u64 = 0;

        match method {
            0 => {
                require(
                    comp_size as u64 == uncomp_size,
                    &format!("stored ZIP entry size mismatch: {raw_name}"),
                )?;
                crc.update(compressed);
                out.write_all(compressed)
                    .map_err(|e| format!("write {raw_name}: {e}"))?;
                written = compressed.len() as u64;
            }
            8 => {
                let mut decoder = DeflateDecoder::new(compressed).take(uncomp_size + 1);
                let mut buf = [0u8; 64 * 1024];
                loop {
                    let n = decoder
                        .read(&mut buf)
                        .map_err(|e| format!("inflate {raw_name}: {e}"))?;
                    if n == 0 {
                        break;
                    }
                    written += n as u64;
                    require(
                        written <= uncomp_size,
                        &format!("inflated ZIP entry exceeded declared size: {raw_name}"),
                    )?;
                    crc.update(&buf[..n]);
                    out.write_all(&buf[..n])
                        .map_err(|e| format!("write {raw_name}: {e}"))?;
                }
            }
            other => {
                return Err(format!(
                    "unsupported ZIP compression method {other} for {raw_name}"
                ));
            }
        }
        require(
            written == uncomp_size,
            &format!("ZIP entry byte count mismatch: {raw_name}"),
        )?;
        require(
            crc.finalize() == expected_crc,
            &format!("ZIP entry CRC32 mismatch: {raw_name}"),
        )?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_dir_accepts_regular_directory() {
        let dir = fresh_temp_dir("input-regular").unwrap();
        let opened = InputDir::open(&dir, "facts").unwrap();
        assert_eq!(opened.path(), dir.as_path());
        drop(opened);
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn input_dir_rejects_directory_and_file_symlinks() {
        use std::os::unix::fs::symlink;

        let holder = fresh_temp_dir("input-symlink").unwrap();
        let target_dir = holder.join("real-dir");
        fs::create_dir(&target_dir).unwrap();
        let dir_link = holder.join("dir-link");
        symlink(&target_dir, &dir_link).unwrap();

        let err = InputDir::open(&dir_link, "facts")
            .err()
            .expect("must reject directory symlink");
        assert!(
            err.contains("symlink input forbidden"),
            "unexpected error: {err}"
        );

        let target_file = holder.join("real.zip");
        fs::write(&target_file, b"not-a-zip").unwrap();
        let file_link = holder.join("file-link.zip");
        symlink(&target_file, &file_link).unwrap();
        let err = InputDir::open(&file_link, "facts")
            .err()
            .expect("must reject file symlink");
        assert!(
            err.contains("symlink input forbidden"),
            "unexpected error: {err}"
        );

        let _ = fs::remove_dir_all(&holder);
    }
}
