//! Item crafting seed text and lossless item-line editing.
//!
//! Mirrors `web/src/lib/itemCrafting.ts` (`baseDraftText`, `equipmentCategory`,
//! `defaultCraftClass`) and `web/src/lib/itemTextEdit.ts` (`sourceRecords`,
//! `editSourceText`, `isItemModifier`, `cleanAffixText`, `isFracturedLine`,
//! `locateItemLines`, `itemEditRows`, `editedLineBody`, `editedProperty`,
//! `writeItemSource`, `writeItemEdits`).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::api::ApiError;

/// Minimal base descriptor needed for `base_draft_text`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CraftBaseSpec {
    pub name: String,
    #[serde(default)]
    pub level: u32,
    #[serde(default)]
    pub requirement_known: Option<bool>,
    #[serde(default)]
    pub implicits: Vec<String>,
    #[serde(default)]
    pub affix_limit: Option<u32>,
    #[serde(default)]
    pub radius: Option<String>,
}

/// Generates seed PoB item text for a crafted base item.
/// Matches `web/src/lib/itemCrafting.ts::baseDraftText`.
pub fn base_draft_text(
    base: &CraftBaseSpec,
    rarity: &str,
    item_level: i32,
    quality: i32,
) -> Result<String, ApiError> {
    let rarity_upper = rarity.trim().to_ascii_uppercase();
    if !matches!(rarity_upper.as_str(), "NORMAL" | "MAGIC" | "RARE") {
        return Err(ApiError::bad_request("invalid-rarity"));
    }
    if rarity_upper == "RARE" && base.affix_limit == Some(1) {
        return Err(ApiError::bad_request("invalid-rarity"));
    }
    if !(1..=100).contains(&item_level) || !(0..=20).contains(&quality) {
        return Err(ApiError::bad_request("invalid-draft"));
    }
    let mut lines = Vec::with_capacity(7 + base.implicits.len());
    lines.push(format!("Rarity: {rarity_upper}"));
    if rarity_upper == "RARE" {
        lines.push(base.name.clone());
    }
    lines.push(base.name.clone());
    lines.push(format!("Item Level: {item_level}"));
    lines.push(format!("Quality: {quality}"));
    if base.requirement_known != Some(false) {
        lines.push(format!("LevelReq: {}", base.level));
    }
    if let Some(radius) = &base.radius
        && !radius.is_empty()
    {
        lines.push(format!("Radius: {radius}"));
    }
    lines.push(format!("Implicits: {}", base.implicits.len()));
    lines.extend(base.implicits.iter().cloned());
    Ok(lines.join("\n"))
}

/// Maps PoE2 `item_class` to its local equipment category string.
pub fn equipment_category(item_class: &str) -> Option<&'static str> {
    match item_class {
        "One Hand Sword" => Some("weapon.onesword"),
        "Two Hand Sword" => Some("weapon.twosword"),
        "One Hand Axe" => Some("weapon.oneaxe"),
        "Two Hand Axe" => Some("weapon.twoaxe"),
        "Claw" => Some("weapon.claw"),
        "Dagger" => Some("weapon.dagger"),
        "Flail" => Some("weapon.flail"),
        "TrapTool" => Some("weapon.traptool"),
        "Spear" => Some("weapon.spear"),
        "One Hand Mace" => Some("weapon.onemace"),
        "Two Hand Mace" => Some("weapon.twomace"),
        "Crossbow" => Some("weapon.crossbow"),
        "Bow" => Some("weapon.bow"),
        "Quarterstaff" | "Warstaff" => Some("weapon.warstaff"),
        "Wand" => Some("weapon.wand"),
        "Staff" => Some("weapon.staff"),
        "Sceptre" => Some("weapon.sceptre"),
        "Talisman" => Some("weapon.talisman"),
        "Body Armour" => Some("armour.chest"),
        "Gloves" => Some("armour.gloves"),
        "Helmet" => Some("armour.helmet"),
        "Boots" => Some("armour.boots"),
        "Shield" | "Targe" | "Buckler" | "TowerShield" | "CrestShield" => Some("armour.shield"),
        "Focus" => Some("armour.focus"),
        "Quiver" => Some("armour.quiver"),
        "Amulet" => Some("accessory.amulet"),
        "Belt" => Some("accessory.belt"),
        "Ring" => Some("accessory.ring"),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Lossless item-text line editing (ports web/src/lib/itemTextEdit.ts)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceRecord {
    pub body: String,
    pub eol: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClassifiedLineInput {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_lines: Option<[usize; 2]>,
    pub text: String,
    pub kind: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub modifier_sources: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemEditRow {
    pub start: usize,
    pub end: usize,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<ClassifiedLineInput>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemSourceEdit {
    pub end: usize,
    pub lines: Vec<String>,
    #[serde(default)]
    pub keep_tags: bool,
}

/// Splits text into records matching Rust `str::lines()` (split on `\r\n` or `\n`,
/// never on a lone `\r`), preserving each record's trailing separator.
pub fn source_records(text: &str) -> Vec<SourceRecord> {
    let mut records = Vec::new();
    let bytes = text.as_bytes();
    let mut start = 0;
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\n' {
            let (body_end, eol) = if i > start && bytes[i - 1] == b'\r' {
                (i - 1, "\r\n")
            } else {
                (i, "\n")
            };
            records.push(SourceRecord {
                body: text[start..body_end].to_owned(),
                eol: eol.to_owned(),
            });
            i += 1;
            start = i;
        } else {
            i += 1;
        }
    }
    if start < bytes.len() {
        records.push(SourceRecord {
            body: text[start..].to_owned(),
            eol: String::new(),
        });
    }
    records
}

/// Preserves unchanged record line endings when editing raw text through LF-only surfaces.
pub fn edit_source_text(previous: &str, value: &str) -> String {
    let old = source_records(previous);
    let next = source_records(value);
    let default_eol = old
        .iter()
        .find(|row| !row.eol.is_empty())
        .map_or("\n", |row| row.eol.as_str());
    let mut prefix = 0;
    while prefix < old.len() && prefix < next.len() && old[prefix].body == next[prefix].body {
        prefix += 1;
    }
    let mut suffix = 0;
    while suffix < old.len() - prefix
        && suffix < next.len() - prefix
        && old[old.len() - 1 - suffix].body == next[next.len() - 1 - suffix].body
    {
        suffix += 1;
    }
    let mut out = String::with_capacity(value.len() + next.len());
    for (i, row) in next.iter().enumerate() {
        out.push_str(&row.body);
        if !row.eol.is_empty() {
            let prior = if i >= next.len() - suffix {
                old.get(i + old.len() - next.len())
            } else {
                old.get(i)
            };
            let eol = prior
                .filter(|p| !p.eol.is_empty())
                .map_or(default_eol, |p| p.eol.as_str());
            out.push_str(eol);
        }
    }
    out
}

/// Strips `[A|B]` -> `B` and `[A]` -> `A` game display markup (`modifierText.ts::cleanLineText`).
pub fn clean_line_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('[') {
        out.push_str(&rest[..open]);
        let after_open = &rest[open + 1..];
        if let Some(close) = after_open.find(']') {
            let inside = &after_open[..close];
            if let Some((_, display)) = inside.split_once('|') {
                out.push_str(display);
            } else {
                out.push_str(inside);
            }
            rest = &after_open[close + 1..];
        } else {
            out.push('[');
            rest = after_open;
        }
    }
    out.push_str(rest);
    out
}

/// Removes `{...}` annotations from a line.
pub(crate) fn strip_brace_tags(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after_open = &rest[open + 1..];
        if let Some(close) = after_open.find('}') {
            rest = &after_open[close + 1..];
        } else {
            out.push('{');
            rest = after_open;
        }
    }
    out.push_str(rest);
    out
}

const SOURCE_TAG_NAMES: &[&str] = &[
    "implicit",
    "enchant",
    "crafted",
    "fractured",
    "rune",
    "desecrated",
    "mutated",
    "基底",
    "固有",
    "已分裂",
    "分裂",
    "工艺",
    "工藝",
    "已附魔",
    "附魔",
    "符文",
    "亵渎",
    "褻瀆",
    "变异",
    "變異",
];

fn is_source_tag_inner(inner: &str) -> bool {
    SOURCE_TAG_NAMES
        .iter()
        .any(|tag| inner.eq_ignore_ascii_case(tag))
}

fn is_tier_tag_inner(inner: &str) -> bool {
    let Some(rest) = inner
        .strip_prefix("tier:")
        .or_else(|| inner.strip_prefix("Tier:"))
        .or_else(|| inner.strip_prefix("TIER:"))
    else {
        return false;
    };
    let trimmed = rest.trim_start();
    !trimmed.is_empty() && trimmed.bytes().all(|b| b.is_ascii_digit())
}

/// Checks whether `s` starts with a parenthesized source tag (or `(tier: N)` if `allow_tier`),
/// returning the byte length consumed if matched.
fn match_paren_tag(s: &str, allow_tier: bool) -> Option<usize> {
    let (open_len, close_char) = if s.starts_with('(') {
        (1, ')')
    } else if s.starts_with('（') {
        ('（'.len_utf8(), '）')
    } else {
        return None;
    };
    let rest = &s[open_len..];
    // Find either ASCII ')' or fullwidth '）' to match [(（]...[)）].
    let close_pos = rest.find([')', '）'])?;
    let close_len = rest[close_pos..].chars().next()?.len_utf8();
    let _ = close_char;
    let inner = &rest[..close_pos];
    if is_source_tag_inner(inner) || (allow_tier && is_tier_tag_inner(inner)) {
        Some(open_len + close_pos + close_len)
    } else {
        None
    }
}

/// Cleans `{...}`, `[A|B]` markup, and source/tier tags for affix matching.
pub fn clean_affix_text(line: &str) -> String {
    let cleaned = clean_line_text(&strip_brace_tags(line));
    let mut out = String::with_capacity(cleaned.len());
    let mut i = 0;
    while i < cleaned.len() {
        let rest = &cleaned[i..];
        let ws_len = rest
            .find(|c: char| !c.is_whitespace())
            .unwrap_or(rest.len());
        if let Some(tag_len) = match_paren_tag(&rest[ws_len..], true) {
            i += ws_len + tag_len;
            continue;
        }
        let ch = rest.chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out.trim().to_owned()
}

/// Whether a classified line is an editable item modifier (excluding metadata/separators).
pub fn is_item_modifier(line: &ClassifiedLineInput) -> bool {
    if !matches!(
        line.kind.as_str(),
        "implicit" | "explicit" | "enchant" | "rune"
    ) {
        return false;
    }
    let trimmed = line.text.trim();
    if trimmed.is_empty() {
        return false;
    }
    if trimmed.len() >= 3 && trimmed.bytes().all(|b| b == b'-') {
        return false;
    }
    let Some((prefix, _)) = trimmed.split_once(':') else {
        return true;
    };
    let p = prefix.trim();
    const META_KEYS: &[&str] = &[
        "Rarity",
        "Item Class",
        "Item Level",
        "Requirements",
        "Level",
        "LevelReq",
        "Str",
        "Dex",
        "Int",
        "Quality",
        "Armour",
        "Evasion",
        "Evasion Rating",
        "Energy Shield",
        "Spirit",
        "Ward",
        "Sockets",
    ];
    !META_KEYS.iter().any(|k| p.eq_ignore_ascii_case(k))
}

/// Whether a line is fractured via classifier metadata or raw source markers.
pub fn is_fractured_line(line: Option<&ClassifiedLineInput>, source: &str) -> bool {
    if line.is_some_and(|l| l.modifier_sources.iter().any(|s| s == "fractured")) {
        return true;
    }
    if source.to_ascii_lowercase().contains("{fractured}") {
        return true;
    }
    let trimmed = source.trim_end();
    if let Some(close) = trimmed.chars().next_back()
        && matches!(close, ')' | '）')
    {
        let without_close = &trimmed[..trimmed.len() - close.len_utf8()];
        if let Some(open_idx) = without_close.rfind(['(', '（']) {
            let open_char = without_close[open_idx..].chars().next().unwrap();
            let inner = without_close[open_idx + open_char.len_utf8()..].trim();
            if inner.eq_ignore_ascii_case("fractured") || matches!(inner, "已分裂" | "分裂") {
                return true;
            }
        }
    }
    false
}

/// Resolves classified lines to half-open `[start, end)` spans in `source`.
pub fn locate_item_lines(
    source: &[SourceRecord],
    classified: &[ClassifiedLineInput],
) -> Vec<(ClassifiedLineInput, Option<[usize; 2]>)> {
    let mut cursor = 0usize;
    classified
        .iter()
        .map(|line| {
            let mut span = line.source_lines;
            if span.is_none() {
                let expected = clean_affix_text(&line.text);
                if let Some(rel) = source[cursor..]
                    .iter()
                    .position(|record| clean_affix_text(&record.body) == expected)
                {
                    let start = cursor + rel;
                    span = Some([start, start + 1]);
                }
            }
            if let Some([start, end]) = span
                && start < end
                && end <= source.len()
            {
                cursor = end;
                (line.clone(), Some([start, end]))
            } else {
                (line.clone(), None)
            }
        })
        .collect()
}

/// Leading whitespace plus consecutive `{...}` tag prefix length in bytes.
fn leading_tag_prefix_len(s: &str) -> usize {
    let mut i = 0;
    let bytes = s.as_bytes();
    while i < bytes.len() {
        let rest = &s[i..];
        let ws = rest
            .find(|c: char| !c.is_whitespace())
            .unwrap_or(rest.len());
        let after_ws = &rest[ws..];
        if after_ws.starts_with('{')
            && let Some(close) = after_ws.find('}')
        {
            i += ws + close + 1;
            continue;
        }
        i += ws;
        break;
    }
    i
}

/// Finds the byte index where trailing source tags (plus trailing whitespace) begin.
fn trailing_source_tags_start(s: &str) -> usize {
    let trimmed_end = s.trim_end().len();
    let mut cut = trimmed_end;
    loop {
        let prefix = &s[..cut];
        // Walk backwards to find a matching '(' or '（' closing at `cut`.
        let Some(last_ch) = prefix.chars().next_back() else {
            break;
        };
        if last_ch != ')' && last_ch != '）' {
            break;
        }
        let close_start = cut - last_ch.len_utf8();
        let Some(open_pos) = prefix[..close_start].rfind(['(', '（']) else {
            break;
        };
        let candidate = &s[open_pos..cut];
        if match_paren_tag(candidate, false) == Some(candidate.len()) {
            // Also include any whitespace directly preceding this tag.
            let before_ws = s[..open_pos].trim_end().len();
            cut = before_ws;
        } else {
            break;
        }
    }
    if cut < trimmed_end { cut } else { trimmed_end }
}

/// Builds editable rows over `text` using classified line spans.
pub fn item_edit_rows(text: &str, classified: &[ClassifiedLineInput]) -> Vec<ItemEditRow> {
    let source = source_records(text);
    let mut by_start: BTreeMap<usize, Vec<ClassifiedLineInput>> = BTreeMap::new();
    for (mut line, span) in locate_item_lines(&source, classified) {
        let Some(span) = span else {
            continue;
        };
        line.source_lines = Some(span);
        by_start.entry(span[0]).or_default().push(line);
    }
    let mut rows = Vec::new();
    let mut start = 0;
    while start < source.len() {
        let group = by_start.get(&start);
        let end = group
            .and_then(|g| g.first())
            .and_then(|l| l.source_lines)
            .map_or(start + 1, |span| span[1]);
        let body = source[start].body.trim();
        if !body.is_empty() && !body.bytes().all(|b| b == b'-') {
            let text = if let Some(group) = group {
                group
                    .iter()
                    .map(|l| l.text.as_str())
                    .collect::<Vec<_>>()
                    .join("\n")
            } else {
                let prefix = leading_tag_prefix_len(body);
                body[prefix..].to_owned()
            };
            rows.push(ItemEditRow {
                start,
                end,
                text,
                line: group.and_then(|g| g.first().cloned()),
            });
        }
        start = end;
    }
    rows
}

/// Classifies `text` via `pobr_item::classify_display_lines` and builds [`ItemEditRow`]s.
pub fn classify_and_build_edit_rows(text: &str) -> Vec<ItemEditRow> {
    let classified: Vec<ClassifiedLineInput> = pobr_item::classify_display_lines(text)
        .into_iter()
        .map(|line| {
            let kind = match line.kind {
                pobr_item::DisplayLineKind::Name => "name",
                pobr_item::DisplayLineKind::Base => "base",
                pobr_item::DisplayLineKind::Struct => "struct",
                pobr_item::DisplayLineKind::Implicit => "implicit",
                pobr_item::DisplayLineKind::Explicit => "explicit",
                pobr_item::DisplayLineKind::Enchant => "enchant",
                pobr_item::DisplayLineKind::Rune => "rune",
                pobr_item::DisplayLineKind::ClassReq => "class_req",
            };
            let modifier_sources = line
                .modifier_sources
                .into_iter()
                .map(|src| match src {
                    pobr_item::draft::ModifierSource::Crafted => "crafted".to_owned(),
                    pobr_item::draft::ModifierSource::Fractured => "fractured".to_owned(),
                    pobr_item::draft::ModifierSource::Desecrated => "desecrated".to_owned(),
                    pobr_item::draft::ModifierSource::Mutated => "mutated".to_owned(),
                    pobr_item::draft::ModifierSource::Custom => "custom".to_owned(),
                })
                .collect();
            ClassifiedLineInput {
                source_lines: Some([line.source_line, line.source_line + 1]),
                text: line.text,
                kind: kind.to_owned(),
                modifier_sources,
            }
        })
        .collect();
    item_edit_rows(text, &classified)
}

/// Replaces a line's body while retaining leading `{...}` tags and trailing source tags / spaces.
pub fn edited_line_body(original: &str, value: &str) -> String {
    let prefix_len = leading_tag_prefix_len(original);
    let prefix = &original[..prefix_len];
    let rest = &original[prefix_len..];
    let suffix_start = trailing_source_tags_start(rest);
    let suffix = &rest[suffix_start..];
    format!("{prefix}{value}{suffix}")
}

/// Replaces only the value after `Key: ` / `键：` in a property line.
pub fn edited_property(original: &str, value: &str) -> String {
    let trimmed = original.trim_start();
    if let Some(colon) = trimmed.find([':', '：']) {
        let colon_len = trimmed[colon..].chars().next().map_or(1, char::len_utf8);
        let after_colon = &trimmed[colon + colon_len..];
        let ws = after_colon
            .find(|c| c != ' ' && c != '\t')
            .unwrap_or(after_colon.len());
        let key = &trimmed[..colon + colon_len + ws];
        format!("{key}{value}")
    } else {
        value.to_owned()
    }
}

/// Applies line-span replacements and appended lines onto [`SourceRecord`]s while
/// preserving original EOLs.
pub fn write_item_source(
    source: &[SourceRecord],
    edits: &BTreeMap<usize, ItemSourceEdit>,
    added: &[String],
) -> Result<String, ApiError> {
    let eol = source
        .iter()
        .find(|record| !record.eol.is_empty())
        .map_or("\n", |record| record.eol.as_str());
    let mut chunks = Vec::new();
    let mut i = 0;
    while i < source.len() {
        let Some(edit) = edits.get(&i) else {
            chunks.push(format!("{}{}", source[i].body, source[i].eol));
            i += 1;
            continue;
        };
        if edit.end <= i || edit.end > source.len() {
            return Err(ApiError::bad_request("Invalid item source span"));
        }
        let last = &source[edit.end - 1];
        for (offset, value) in edit.lines.iter().enumerate() {
            let original = &source[(i + offset).min(edit.end - 1)];
            let body = if edit.keep_tags {
                edited_line_body(&original.body, value)
            } else {
                value.clone()
            };
            let sep = if offset + 1 == edit.lines.len() {
                last.eol.as_str()
            } else if !original.eol.is_empty() {
                original.eol.as_str()
            } else {
                eol
            };
            chunks.push(format!("{body}{sep}"));
        }
        i = edit.end;
    }
    let result = chunks.concat();
    let additions: Vec<&str> = added
        .iter()
        .map(String::as_str)
        .filter(|value| !value.trim().is_empty())
        .collect();
    if additions.is_empty() {
        return Ok(result);
    }
    let needs_sep = !result.is_empty() && !result.ends_with('\n') && !result.ends_with('\r');
    let trailing = source.last().map_or("", |r| r.eol.as_str());
    Ok(format!(
        "{result}{}{}{trailing}",
        if needs_sep { eol } else { "" },
        additions.join(eol),
    ))
}

/// High-level item line edit matching `web/src/lib/itemTextEdit.ts::writeItemEdits`.
/// `edits` maps a row's `start` line index to `Some(new_text)` (replace) or `None` (delete).
pub fn write_item_edits(
    text: &str,
    rows: &[ItemEditRow],
    edits: &BTreeMap<usize, Option<String>>,
    added: &[String],
) -> Result<String, ApiError> {
    let mut changes = BTreeMap::new();
    for row in rows {
        if let Some(value) = edits.get(&row.start) {
            let lines = match value {
                Some(v) if !v.trim().is_empty() => v
                    .split('\n')
                    .map(|l| l.strip_suffix('\r').unwrap_or(l).to_owned())
                    .collect(),
                _ => Vec::new(),
            };
            changes.insert(
                row.start,
                ItemSourceEdit {
                    end: row.end,
                    lines,
                    keep_tags: true,
                },
            );
        }
    }
    write_item_source(&source_records(text), &changes, added)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base_draft_text_parity() {
        let ring = CraftBaseSpec {
            name: "Ring".into(),
            level: 12,
            requirement_known: None,
            implicits: vec!["+30% to Cold Resistance".into()],
            affix_limit: Some(3),
            radius: None,
        };
        assert_eq!(
            base_draft_text(&ring, "NORMAL", 85, 20).unwrap(),
            "Rarity: NORMAL\nRing\nItem Level: 85\nQuality: 20\nLevelReq: 12\nImplicits: 1\n+30% to Cold Resistance"
        );
        let rare = base_draft_text(&ring, "RARE", 85, 0).unwrap();
        assert!(rare.starts_with("Rarity: RARE\nRing\nRing\nItem Level: 85\nQuality: 0\n"));

        let trap = CraftBaseSpec {
            name: "Masterwork Trap".into(),
            level: 1,
            requirement_known: Some(false),
            implicits: vec!["+1 to Trap Limit".into()],
            affix_limit: Some(3),
            radius: None,
        };
        let trap_draft = base_draft_text(&trap, "RARE", 89, 15).unwrap();
        assert!(trap_draft.contains("Implicits: 1\n+1 to Trap Limit"));
        assert!(!trap_draft.contains("LevelReq:"));

        let magic_only = CraftBaseSpec {
            affix_limit: Some(1),
            ..ring.clone()
        };
        assert_eq!(
            base_draft_text(&magic_only, "RARE", 50, 0)
                .unwrap_err()
                .message,
            "invalid-rarity"
        );
        assert_eq!(
            base_draft_text(&ring, "RARE", 101, 0).unwrap_err().message,
            "invalid-draft"
        );
        assert_eq!(
            base_draft_text(&ring, "RARE", 85, -1).unwrap_err().message,
            "invalid-draft"
        );
    }

    #[test]
    fn write_item_edits_preserves_bytes_tags_and_mixed_eols() {
        let source = "物品類別：珠寶\r\nRarity: RARE\r\n珍宝\nRuby\r\n\r\n  {fractured}+20 to maximum Life  \r\n{custom}Known line\r\n{custom}continued\n未知詞綴\r\n";
        let rows = item_edit_rows(
            source,
            &[
                ClassifiedLineInput {
                    source_lines: Some([5, 6]),
                    text: "+20 to maximum Life".into(),
                    kind: "explicit".into(),
                    modifier_sources: vec!["fractured".into()],
                },
                ClassifiedLineInput {
                    source_lines: Some([6, 8]),
                    text: "Combined effect".into(),
                    kind: "explicit".into(),
                    modifier_sources: Vec::new(),
                },
            ],
        );
        assert_eq!(
            write_item_edits(source, &rows, &BTreeMap::new(), &[]).unwrap(),
            source
        );
        assert_eq!(
            write_item_edits(
                source,
                &rows,
                &BTreeMap::from([(6, Some("效果提高 25%".into()))]),
                &[],
            )
            .unwrap(),
            source.replace(
                "{custom}Known line\r\n{custom}continued",
                "{custom}效果提高 25%"
            )
        );
        assert_eq!(
            write_item_edits(source, &rows, &BTreeMap::from([(6, None)]), &[]).unwrap(),
            source.replace("{custom}Known line\r\n{custom}continued\n", "")
        );
        assert_eq!(
            write_item_edits(source, &rows, &BTreeMap::new(), &["+10 to Strength".into()]).unwrap(),
            format!("{source}+10 to Strength\r\n")
        );
    }

    #[test]
    fn edited_line_body_property_and_clean_affix_parity() {
        assert_eq!(
            edited_line_body("{range:0.5}+20 to Strength (desecrated)", "+30 to Strength"),
            "{range:0.5}+30 to Strength (desecrated)"
        );
        assert_eq!(
            edited_line_body("+20 力量（亵渎）（变异）  ", "+30 力量"),
            "+30 力量（亵渎）（变异）  "
        );
        assert_eq!(
            edited_line_body("+20 to Strength  ", "+30 to Strength"),
            "+30 to Strength  "
        );
        for line in [
            "+20 to Strength (mutated)",
            "{crafted}+20 to Strength (desecrated) (tier: 2)",
            "+20 to Strength（已附魔）",
        ] {
            assert_eq!(clean_affix_text(line), "+20 to Strength");
        }
        assert_eq!(
            edited_property(" Critical Strike Chance:  5%  ", "6%"),
            "Critical Strike Chance:  6%"
        );
        assert_eq!(
            source_records("a\rb\r\nc\nd")
                .into_iter()
                .map(|r| r.body)
                .collect::<Vec<_>>(),
            vec!["a\rb", "c", "d"]
        );
    }
}
