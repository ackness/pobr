//! Quick-import recognition: figures out the input type from pasted content and routes
//! it to the right importer.
//!
//! Covers the input types PoB desktop's "Import" dialog accepts:
//! - **Build Code**: URL-safe Base64 + zlib compressed Build XML (PoB share code).
//! - **Build XML**: uncompressed `<PathOfBuilding...>` text (XML pasted directly).
//! - **pobb.in / pastebin links**: share service URLs that need fetching before they can
//!   be decoded (this crate does no network I/O — it only recognizes the link and
//!   extracts the paste key for the caller to fetch).
//! - **Raw Item Text**: a single item's text as copied from the game (`Item Class:` /
//!   `Rarity:` header).
//!
//! Pure functions + heuristics, no network requests. Checks run strongest-signal-first
//! to avoid misclassification.

/// The recognized import type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportKind {
    /// PoB Build Code (compressed + Base64).
    BuildCode,
    /// Uncompressed Build XML.
    BuildXml,
    /// A share link (pobb.in / pastebin / etc.), carrying the extracted paste key.
    ShareLink { service: ShareService, key: String },
    /// Item text copied from the game.
    RawItem,
}

/// Known share services.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShareService {
    /// pobb.in (dedicated Path of Building share host).
    PobbIn,
    /// pastebin.com.
    Pastebin,
}

/// Detects the import type from the input content. Returns `None` if it can't be recognized.
pub fn detect_import(input: &str) -> Option<ImportKind> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return None;
    }
    // Structured JSON documents are not an import format. Item/XML markers inside
    // a JSON string must not redirect the document into compatibility import.
    if trimmed.starts_with('{') {
        return None;
    }

    // 1) Share link: URL shape is the easiest to recognize, so check it first.
    if let Some(link) = detect_share_link(trimmed) {
        return Some(link);
    }

    // 2) Uncompressed Build XML: starts with `<?xml` or `<PathOfBuilding`.
    if is_build_xml(trimmed) {
        return Some(ImportKind::BuildXml);
    }

    // 3) Raw item text: contains an in-game item header marker.
    if is_raw_item(trimmed) {
        return Some(ImportKind::RawItem);
    }

    // 4) Build Code: whatever's left is treated as a build code if it looks like
    //    Base64 that could decode to a zlib header.
    if looks_like_build_code(trimmed) {
        return Some(ImportKind::BuildCode);
    }

    None
}

fn strip_http_scheme(input: &str) -> Option<&str> {
    let bytes = input.as_bytes();
    if bytes.len() >= 8 && bytes[..8].eq_ignore_ascii_case(b"https://") {
        Some(&input[8..])
    } else if bytes.len() >= 7 && bytes[..7].eq_ignore_ascii_case(b"http://") {
        Some(&input[7..])
    } else {
        None
    }
}

fn detect_share_link(input: &str) -> Option<ImportKind> {
    if input.bytes().any(|b| b.is_ascii_whitespace()) {
        return None;
    }
    let rest = if let Some(after) = strip_http_scheme(input) {
        after
    } else if input.contains("://") {
        return None;
    } else {
        input
    };
    let (authority, path_and_tail) = rest.split_once('/')?;
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    let host = match authority.split_once(':') {
        Some((h, port)) if !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) => h,
        Some(_) => return None,
        None => authority,
    };
    let service =
        if host.eq_ignore_ascii_case("pobb.in") || host.eq_ignore_ascii_case("www.pobb.in") {
            ShareService::PobbIn
        } else if host.eq_ignore_ascii_case("pastebin.com")
            || host.eq_ignore_ascii_case("www.pastebin.com")
        {
            ShareService::Pastebin
        } else {
            return None;
        };
    let key = extract_path_key(path_and_tail)?;
    Some(ImportKind::ShareLink { service, key })
}

/// Extracts the first path segment from the URL path (strips query string /
/// anchor / trailing slashes / `raw/` prefix).
fn extract_path_key(path_and_tail: &str) -> Option<String> {
    // Strip query string and anchor.
    let path = path_and_tail.split(['?', '#']).next().unwrap_or("");
    // Common pastebin raw/ prefix.
    let path = path.trim_start_matches('/').trim_prefix("raw/");
    let key = path.trim_matches('/').split('/').next().unwrap_or("");
    if key.is_empty() {
        None
    } else {
        Some(key.to_string())
    }
}

fn is_build_xml(input: &str) -> bool {
    let head = input.trim_start();
    head.starts_with("<?xml") || head.starts_with("<PathOfBuilding")
}

/// In-game item text signature: `Item Class:` / `Rarity:` header, or the classic
/// `--------` separator plus a name block.
fn is_raw_item(input: &str) -> bool {
    let head: String = input.lines().take(4).collect::<Vec<_>>().join("\n");
    head.contains("Item Class:")
        || head.contains("Rarity:")
        || (input.contains("--------") && input.contains("Rarity"))
}

/// Build Code heuristic: after stripping whitespace, the whole string falls within the
/// Base64 alphabet and is long enough.
///
/// Doesn't actually decompress here (kept as a cheap heuristic with no allocation
/// beyond string filtering); whether it's actually valid is decided by
/// [`crate::build_code::decode_pob_code`].
fn looks_like_build_code(input: &str) -> bool {
    let cleaned: String = input.chars().filter(|c| !c.is_ascii_whitespace()).collect();
    if cleaned.len() < 16 {
        return false;
    }
    cleaned
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '/' | '-' | '_' | '='))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_build_xml() {
        assert_eq!(
            detect_import("<?xml version=\"1.0\"?><PathOfBuilding2/>"),
            Some(ImportKind::BuildXml)
        );
        assert_eq!(
            detect_import("<PathOfBuilding><Build/></PathOfBuilding>"),
            Some(ImportKind::BuildXml)
        );
    }

    #[test]
    fn detects_pobbin_link() {
        assert_eq!(
            detect_import("https://pobb.in/abcDEF123"),
            Some(ImportKind::ShareLink {
                service: ShareService::PobbIn,
                key: "abcDEF123".to_string()
            })
        );
        assert_eq!(
            detect_import("pobb.in/xyz?foo=1"),
            Some(ImportKind::ShareLink {
                service: ShareService::PobbIn,
                key: "xyz".to_string()
            })
        );
    }

    #[test]
    fn detects_pastebin_link_with_raw() {
        assert_eq!(
            detect_import("https://pastebin.com/raw/AbC123"),
            Some(ImportKind::ShareLink {
                service: ShareService::Pastebin,
                key: "AbC123".to_string()
            })
        );
    }

    #[test]
    fn detects_raw_item() {
        let item = "Item Class: Bows\nRarity: Rare\nDeath Song\nSpine Bow";
        assert_eq!(detect_import(item), Some(ImportKind::RawItem));
    }

    #[test]
    fn detects_build_code() {
        assert_eq!(
            detect_import("eNrtfWtznLjS8OedX0G56jxf4iRISFzy"),
            Some(ImportKind::BuildCode)
        );
    }

    #[test]
    fn rejects_garbage() {
        assert_eq!(detect_import(""), None);
        assert_eq!(detect_import("   "), None);
        assert_eq!(detect_import("!!! @@@ ###"), None);
    }

    #[test]
    fn rejects_spoofed_share_hosts_and_accepts_exact_hosts() {
        for spoofed in [
            "https://evil.example/pobb.in/abc123",
            "https://notpobb.in/abc123",
            "https://pobb.in.evil.example/abc123",
            "https://pobb.in@evil.example/abc123",
            "https://evil.example/?redirect=https://pobb.in/abc123",
            "https://evil.example/pastebin.com/raw/abc123",
            "https://fakepastebin.com/abc123",
            "ftp://pobb.in/abc123",
            "https://pobb.in:badport/abc123",
            "https://pobb.in/",
        ] {
            assert_eq!(
                detect_import(spoofed),
                None,
                "spoofed/invalid URL must not match share service: {spoofed}"
            );
        }

        assert_eq!(
            detect_import("HTTPS://WWW.POBB.IN:443/abcDEF123/"),
            Some(ImportKind::ShareLink {
                service: ShareService::PobbIn,
                key: "abcDEF123".to_string(),
            })
        );
        assert_eq!(
            detect_import("http://www.pastebin.com/raw/AbC123#frag"),
            Some(ImportKind::ShareLink {
                service: ShareService::Pastebin,
                key: "AbC123".to_string(),
            })
        );
    }
}
