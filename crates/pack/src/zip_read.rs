//! Minimal bounds-checked ZIP archive reader (Store + Deflate only).
//! Rejects path traversal, symlinks, duplicate entries, and oversized inflations.

use std::collections::BTreeMap;
use std::io::Read;

use flate2::read::DeflateDecoder;

const EOCD_SIG: u32 = 0x0605_4b50;
const CD_SIG: u32 = 0x0201_4b50;
const LFH_SIG: u32 = 0x0403_4b50;
const MAX_ENTRY_BYTES: usize = 256 * 1024 * 1024;
const MAX_EOCD_SCAN: usize = 65_557;

#[derive(Debug, Clone)]
struct ZipEntry {
    method: u16,
    crc32: u32,
    comp_size: usize,
    uncomp_size: usize,
    local_offset: usize,
}

pub struct SafeZip {
    bytes: Vec<u8>,
    entries: BTreeMap<String, ZipEntry>,
}

impl SafeZip {
    pub fn from_bytes(bytes: Vec<u8>) -> Result<Self, String> {
        let eocd_off = find_eocd(&bytes)?;
        let cd_count = read_u16(&bytes, eocd_off + 10)? as usize;
        let cd_size = read_u32(&bytes, eocd_off + 12)? as usize;
        let cd_off = read_u32(&bytes, eocd_off + 16)? as usize;
        let cd_end = cd_off
            .checked_add(cd_size)
            .filter(|&end| end <= bytes.len())
            .ok_or("zip central directory out of bounds")?;

        let mut entries = BTreeMap::new();
        let mut pos = cd_off;
        for _ in 0..cd_count {
            (pos + 46 <= cd_end).ok_or("truncated zip central directory header")?;
            (read_u32(&bytes, pos)? == CD_SIG).ok_or("invalid zip central directory signature")?;
            let version_made = read_u16(&bytes, pos + 4)?;
            let method = read_u16(&bytes, pos + 10)?;
            let crc32 = read_u32(&bytes, pos + 16)?;
            let comp_size = read_u32(&bytes, pos + 20)? as usize;
            let uncomp_size = read_u32(&bytes, pos + 24)? as usize;
            let name_len = read_u16(&bytes, pos + 28)? as usize;
            let extra_len = read_u16(&bytes, pos + 30)? as usize;
            let comment_len = read_u16(&bytes, pos + 32)? as usize;
            let ext_attr = read_u32(&bytes, pos + 38)?;
            let local_offset = read_u32(&bytes, pos + 42)? as usize;

            let name_start = pos + 46;
            let name_end = name_start + name_len;
            (name_end <= cd_end).ok_or("zip entry name out of bounds")?;
            let name = std::str::from_utf8(&bytes[name_start..name_end])
                .map_err(|_| "zip entry name is not valid UTF-8")?
                .to_owned();

            // Reject Unix symlinks (mode 0o120000).
            if (version_made >> 8) == 3 && ((ext_attr >> 16) & 0o170000) == 0o120000 {
                return Err(format!("zip symlink rejected: {name}"));
            }
            validate_rel_path(&name)?;
            (uncomp_size <= MAX_ENTRY_BYTES)
                .ok_or_else(|| format!("zip entry exceeds size limit: {name}"))?;

            pos = name_end + extra_len + comment_len;
            if !name.ends_with('/') {
                let prev = entries.insert(
                    name.clone(),
                    ZipEntry {
                        method,
                        crc32,
                        comp_size,
                        uncomp_size,
                        local_offset,
                    },
                );
                prev.is_none()
                    .ok_or_else(|| format!("duplicate zip entry rejected: {name}"))?;
            }
        }
        Ok(Self { bytes, entries })
    }

    pub fn read_entry(&self, name: &str) -> Result<Vec<u8>, String> {
        let entry = self
            .entries
            .get(name)
            .ok_or_else(|| format!("missing zip entry: {name}"))?;
        let off = entry.local_offset;
        (off + 30 <= self.bytes.len()).ok_or("zip local header out of bounds")?;
        (read_u32(&self.bytes, off)? == LFH_SIG).ok_or("invalid zip local header signature")?;
        let name_len = read_u16(&self.bytes, off + 26)? as usize;
        let extra_len = read_u16(&self.bytes, off + 28)? as usize;
        let data_start = off + 30 + name_len + extra_len;
        let data_end = data_start
            .checked_add(entry.comp_size)
            .filter(|&end| end <= self.bytes.len())
            .ok_or("zip compressed payload out of bounds")?;
        let payload = &self.bytes[data_start..data_end];

        let out = match entry.method {
            0 => payload.to_vec(),
            8 => {
                let limit = (entry.uncomp_size as u64).min(MAX_ENTRY_BYTES as u64);
                let mut decoder = DeflateDecoder::new(payload).take(limit + 1);
                let mut buf = Vec::with_capacity(entry.uncomp_size);
                decoder
                    .read_to_end(&mut buf)
                    .map_err(|e| format!("zip deflate error in {name}: {e}"))?;
                (buf.len() <= limit as usize)
                    .ok_or_else(|| format!("zip bomb detected in {name}"))?;
                buf
            }
            m => return Err(format!("unsupported zip compression method {m} in {name}")),
        };

        (out.len() == entry.uncomp_size)
            .ok_or_else(|| format!("zip uncompressed length mismatch in {name}"))?;
        let actual_crc = crc32fast::hash(&out);
        (actual_crc == entry.crc32).ok_or_else(|| format!("zip CRC32 mismatch in {name}"))?;
        Ok(out)
    }
}

fn find_eocd(bytes: &[u8]) -> Result<usize, String> {
    (bytes.len() >= 22).ok_or("file too small to be a zip archive")?;
    let start = bytes.len().saturating_sub(MAX_EOCD_SCAN);
    for off in (start..=bytes.len() - 22).rev() {
        if read_u32(bytes, off).is_ok_and(|s| s == EOCD_SIG) {
            let comment_len = read_u16(bytes, off + 20)? as usize;
            if off + 22 + comment_len == bytes.len() {
                return Ok(off);
            }
        }
    }
    Err("zip end-of-central-directory not found".into())
}

fn validate_rel_path(path: &str) -> Result<(), String> {
    (!path.is_empty() && !path.starts_with('/') && !path.contains('\\'))
        .ok_or_else(|| format!("unsafe zip path: {path}"))?;
    for seg in path.split('/') {
        if seg == ".." {
            return Err(format!("zip path traversal rejected: {path}"));
        }
    }
    Ok(())
}

fn read_u16(bytes: &[u8], off: usize) -> Result<u16, String> {
    let arr: &[u8; 2] = bytes
        .get(off..off + 2)
        .and_then(|s| s.as_array::<2>())
        .ok_or("zip u16 read out of bounds")?;
    Ok(u16::from_le_bytes(*arr))
}

fn read_u32(bytes: &[u8], off: usize) -> Result<u32, String> {
    let arr: &[u8; 4] = bytes
        .get(off..off + 4)
        .and_then(|s| s.as_array::<4>())
        .ok_or("zip u32 read out of bounds")?;
    Ok(u32::from_le_bytes(*arr))
}
