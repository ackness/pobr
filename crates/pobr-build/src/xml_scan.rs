//! Quote-aware XML start-tag and attribute scanning helpers shared by
//! `xml_merge` and `loadout`.
//!
//! XML 1.0 permits unescaped `>` inside quoted attribute values (`"..."` or
//! `'...'`), and attribute names like `guid` / `subtitle` share suffixes with
//! `id` / `title`. Scanning with quote awareness and strict ASCII-whitespace
//! attribute boundaries prevents corrupting valid documents.

use std::ops::Range;

/// One parsed attribute inside an XML start/empty tag.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AttrSpan {
    pub name: String,
    pub value: String,
    /// Delimiter byte (`b'"'` or `b'\''`) surrounding `value`.
    pub quote: u8,
    /// Byte range covering leading whitespace + `name="value"` inside the open tag.
    pub span_with_ws: Range<usize>,
    /// Byte range covering the raw attribute value inside its quotes.
    pub value_span: Range<usize>,
}

/// Finds the byte offset of the closing `>` for a start/empty tag beginning at
/// byte 0 of `xml`, skipping `>` characters inside `"..."` or `'...'` quotes.
pub(crate) fn start_tag_end(xml: &str) -> Option<usize> {
    let mut quote: Option<u8> = None;
    for (i, &b) in xml.as_bytes().iter().enumerate() {
        match quote {
            Some(q) if b == q => quote = None,
            Some(_) => {}
            None if b == b'"' || b == b'\'' => quote = Some(b),
            None if b == b'>' => return Some(i),
            None => {}
        }
    }
    None
}

/// If `xml[pos..]` starts an XML comment (`<!--...-->`), CDATA section
/// (`<![CDATA[...]]>`), or processing instruction (`<?...?>`), returns
/// `Some(Some(next_pos))` when properly closed or `Some(None)` when unclosed
/// (extending to EOF). Returns `None` for any other `<` construct.
fn skip_non_tag_markup(xml: &str, pos: usize) -> Option<Option<usize>> {
    let rest = &xml[pos..];
    for (open, close) in [("<!--", "-->"), ("<![CDATA[", "]]>"), ("<?", "?>")] {
        if let Some(after) = rest.strip_prefix(open) {
            return Some(
                after
                    .find(close)
                    .map(|rel| pos + open.len() + rel + close.len()),
            );
        }
    }
    None
}

/// Advances past a non-matching tag at `pos` (including its quoted attributes)
/// so tag-like text inside attributes cannot produce false matches.
fn advance_past_tag(xml: &str, pos: usize) -> usize {
    let looks_like_tag = xml.as_bytes().get(pos + 1).is_some_and(|&b| {
        b == b'/' || b == b'!' || b.is_ascii_alphabetic() || b == b'_' || b == b':' || b >= 0x80
    });
    if looks_like_tag && let Some(rel_end) = start_tag_end(&xml[pos..]) {
        pos + rel_end + 1
    } else {
        pos + 1
    }
}

/// Finds the byte offset of the first `<tag` start/empty tag at or after `from`,
/// ensuring `<tag` is followed by whitespace, `>`, or `/` (so `<Spec` never
/// matches `<SpecFoo`), and skipping XML comments, CDATA sections, processing
/// instructions, and quoted attributes of other tags.
pub(crate) fn find_start_tag_from(xml: &str, tag: &str, from: usize) -> Option<usize> {
    let tag = tag.strip_prefix('<').unwrap_or(tag);
    let mut cursor = from;
    while cursor < xml.len() {
        let rel = xml.get(cursor..)?.find('<')?;
        let pos = cursor + rel;
        if let Some(after) = skip_non_tag_markup(xml, pos) {
            cursor = after?;
            continue;
        }
        if let Some(after_tag) = xml[pos + 1..].strip_prefix(tag)
            && after_tag.starts_with([' ', '\t', '\r', '\n', '>', '/'])
        {
            return Some(pos);
        }
        cursor = advance_past_tag(xml, pos);
    }
    None
}

/// Finds the byte range of the first `</tag>` end tag (allowing optional ASCII
/// whitespace before `>`) at or after `from`, skipping XML comments, CDATA
/// sections, processing instructions, and quoted attributes of other tags.
pub(crate) fn find_end_tag_from(xml: &str, tag: &str, from: usize) -> Option<Range<usize>> {
    let tag = tag.strip_prefix("</").unwrap_or(tag);
    let mut cursor = from;
    while cursor < xml.len() {
        let rel = xml.get(cursor..)?.find('<')?;
        let pos = cursor + rel;
        if let Some(after) = skip_non_tag_markup(xml, pos) {
            cursor = after?;
            continue;
        }
        if let Some(after_close) = xml[pos + 1..].strip_prefix('/')
            && let Some(after_tag) = after_close.strip_prefix(tag)
        {
            let ws = after_tag
                .bytes()
                .take_while(|b| matches!(b, b' ' | b'\t' | b'\r' | b'\n'))
                .count();
            if after_tag.as_bytes().get(ws) == Some(&b'>') {
                let end = pos + 2 + tag.len() + ws + 1;
                return Some(pos..end);
            }
        }
        cursor = advance_past_tag(xml, pos);
    }
    None
}

/// Finds the byte offset of the last end tag whose name starts with `prefix`
/// (e.g. `</PathOfBuilding` matching `</PathOfBuilding>` or `</PathOfBuilding2>`),
/// skipping XML comments, CDATA sections, processing instructions, and quoted
/// attributes of other tags.
pub(crate) fn find_last_end_tag_with_prefix(xml: &str, prefix: &str) -> Option<usize> {
    let prefix = prefix.strip_prefix("</").unwrap_or(prefix);
    let mut cursor = 0;
    let mut last = None;
    while cursor < xml.len() {
        let Some(rel) = xml.get(cursor..).and_then(|s| s.find('<')) else {
            break;
        };
        let pos = cursor + rel;
        if let Some(after) = skip_non_tag_markup(xml, pos) {
            let Some(next) = after else { break };
            cursor = next;
            continue;
        }
        if let Some(after_close) = xml[pos + 1..].strip_prefix('/')
            && after_close.starts_with(prefix)
            && let Some(rel_end) = start_tag_end(&xml[pos..])
        {
            last = Some(pos);
            cursor = pos + rel_end + 1;
            continue;
        }
        cursor = advance_past_tag(xml, pos);
    }
    last
}

/// Parses every attribute in `open_tag` (the slice `&element[..tag_end]`,
/// starting at `<` and excluding the closing `>`), requiring ASCII whitespace
/// before each attribute name.
pub(crate) fn parse_tag_attrs(open_tag: &str) -> Vec<AttrSpan> {
    let bytes = open_tag.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    if bytes.first() != Some(&b'<') {
        return out;
    }
    i += 1;
    // Skip element name.
    while i < bytes.len() && !matches!(bytes[i], b' ' | b'\t' | b'\r' | b'\n' | b'/' | b'>') {
        i += 1;
    }
    while i < bytes.len() {
        let ws_start = i;
        while i < bytes.len() && matches!(bytes[i], b' ' | b'\t' | b'\r' | b'\n') {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] == b'/' {
            break;
        }
        // Require ASCII whitespace between tag name / prior attribute and this name.
        if i == ws_start {
            break;
        }
        let name_start = i;
        while i < bytes.len()
            && !matches!(
                bytes[i],
                b' ' | b'\t' | b'\r' | b'\n' | b'=' | b'/' | b'>' | b'"' | b'\''
            )
        {
            i += 1;
        }
        let name_end = i;
        if name_end == name_start {
            break;
        }
        while i < bytes.len() && matches!(bytes[i], b' ' | b'\t' | b'\r' | b'\n') {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] != b'=' {
            break;
        }
        i += 1;
        while i < bytes.len() && matches!(bytes[i], b' ' | b'\t' | b'\r' | b'\n') {
            i += 1;
        }
        if i >= bytes.len() || !matches!(bytes[i], b'"' | b'\'') {
            break;
        }
        let quote = bytes[i];
        i += 1;
        let val_start = i;
        while i < bytes.len() && bytes[i] != quote {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let val_end = i;
        i += 1;
        out.push(AttrSpan {
            name: open_tag[name_start..name_end].to_owned(),
            value: open_tag[val_start..val_end].to_owned(),
            quote,
            span_with_ws: ws_start..i,
            value_span: val_start..val_end,
        });
    }
    out
}

/// Splits a start tag's attributes into `(name, raw_value)` pairs.
pub(crate) fn attrs(open_tag: &str) -> Vec<(String, String)> {
    parse_tag_attrs(open_tag)
        .into_iter()
        .map(|attr| (attr.name, attr.value))
        .collect()
}

/// Reads the raw value of attribute `name` from an element's start tag.
pub(crate) fn read_attr(open_tag: &str, name: &str) -> Option<String> {
    parse_tag_attrs(open_tag)
        .into_iter()
        .find(|attr| attr.name == name)
        .map(|attr| attr.value)
}

/// Sets `name="value"` on an element starting at byte 0. When absent, inserts
/// immediately after `<tag` if `insert_first` is true, or just before `/>`/`>`.
pub(crate) fn set_attr_in_element(
    element: &str,
    tag: &str,
    name: &str,
    value: &str,
    insert_first: bool,
) -> String {
    let Some(end) = start_tag_end(element) else {
        return element.to_string();
    };
    let open = &element[..end];
    if let Some(attr) = parse_tag_attrs(open)
        .into_iter()
        .find(|attr| attr.name == name)
    {
        let safe = if attr.quote == b'\'' {
            value.replace('\'', "&apos;")
        } else {
            value.replace('"', "&quot;")
        };
        return format!(
            "{}{safe}{}",
            &element[..attr.value_span.start],
            &element[attr.value_span.end..]
        );
    }
    let safe = value.replace('"', "&quot;");
    let tag = tag.strip_prefix('<').unwrap_or(tag);
    let insert_at = if insert_first {
        let after_name = 1 + tag.len();
        if open.starts_with('<') && open.get(1..after_name).is_some_and(|prefix| prefix == tag) {
            after_name
        } else {
            end
        }
    } else {
        open.trim_end().strip_suffix('/').map_or(end, str::len)
    };
    format!(
        "{} {name}=\"{safe}\"{}",
        &element[..insert_at],
        &element[insert_at..]
    )
}

/// Removes every attribute whose exact name is in `names` from an element's
/// start tag, leaving child elements and other attributes untouched.
pub(crate) fn remove_attrs_in_open_tag(element: &str, names: &[&str]) -> String {
    let Some(end) = start_tag_end(element) else {
        return element.to_string();
    };
    let spans: Vec<Range<usize>> = parse_tag_attrs(&element[..end])
        .into_iter()
        .filter(|attr| names.contains(&attr.name.as_str()))
        .map(|attr| attr.span_with_ws)
        .collect();
    if spans.is_empty() {
        return element.to_string();
    }
    let mut out = element.to_string();
    for span in spans.into_iter().rev() {
        out.replace_range(span, "");
    }
    out
}
