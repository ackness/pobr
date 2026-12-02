//! Lossless RFC 8259 JSON value preserving exact number lexemes and object key order.
//!
//! Matches Python `runtime_pack.py::lossless` / `raw_json` (sorted keys, compact, raw number
//! tokens, trailing `\n`) and `pins.py::runtime_encoded` (insertion order, 2-space indent,
//! raw number tokens, trailing `\n`).

use std::collections::HashSet;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum LosslessValue {
    Null,
    Bool(bool),
    Number(String),
    String(String),
    Array(Vec<LosslessValue>),
    Object(Vec<(String, LosslessValue)>),
}

impl LosslessValue {
    pub(crate) fn parse(bytes: &[u8]) -> Result<Self, String> {
        let text = std::str::from_utf8(bytes).map_err(|e| format!("invalid UTF-8: {e}"))?;
        let mut parser = Parser {
            src: text,
            bytes: text.as_bytes(),
            pos: 0,
        };
        parser.skip_ws();
        let value = parser.parse_value(0)?;
        parser.skip_ws();
        if parser.pos != parser.bytes.len() {
            return Err(format!("trailing characters at byte offset {}", parser.pos));
        }
        Ok(value)
    }

    pub(crate) fn as_object_mut(&mut self) -> Option<&mut Vec<(String, LosslessValue)>> {
        match self {
            Self::Object(entries) => Some(entries),
            _ => None,
        }
    }

    pub(crate) fn as_object(&self) -> Option<&[(String, LosslessValue)]> {
        match self {
            Self::Object(entries) => Some(entries),
            _ => None,
        }
    }

    pub(crate) fn as_array_mut(&mut self) -> Option<&mut Vec<LosslessValue>> {
        match self {
            Self::Array(items) => Some(items),
            _ => None,
        }
    }

    pub(crate) fn as_array(&self) -> Option<&[LosslessValue]> {
        match self {
            Self::Array(items) => Some(items),
            _ => None,
        }
    }

    pub(crate) fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(s) => Some(s.as_str()),
            _ => None,
        }
    }

    pub(crate) fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(b) => Some(*b),
            _ => None,
        }
    }

    pub(crate) fn as_u64(&self) -> Option<u64> {
        match self {
            Self::Number(raw) => {
                if raw.contains(['.', 'e', 'E', '-']) {
                    None
                } else {
                    raw.parse::<u64>().ok()
                }
            }
            _ => None,
        }
    }

    pub(crate) fn get(&self, key: &str) -> Option<&LosslessValue> {
        self.as_object()?
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v)
    }

    pub(crate) fn get_mut(&mut self, key: &str) -> Option<&mut LosslessValue> {
        self.as_object_mut()?
            .iter_mut()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v)
    }

    pub(crate) fn remove_key(&mut self, key: &str) {
        if let Some(entries) = self.as_object_mut() {
            entries.retain(|(k, _)| k != key);
        }
    }

    /// Compact canonical JSON with recursively sorted keys, lossless number tokens, and trailing `\n`.
    /// Matches Python `runtime_pack.py::raw_json`.
    pub(crate) fn to_compact_bytes(&self) -> Vec<u8> {
        let mut out = String::new();
        self.write_compact(&mut out);
        out.push('\n');
        out.into_bytes()
    }

    /// Two-space indented JSON preserving object insertion order, lossless number tokens, and trailing `\n`.
    /// Matches Python `pins.py::runtime_encoded`.
    pub(crate) fn to_pretty_bytes(&self) -> Vec<u8> {
        let mut out = String::new();
        self.write_pretty(&mut out, 0);
        out.push('\n');
        out.into_bytes()
    }

    fn write_compact(&self, out: &mut String) {
        match self {
            Self::Null => out.push_str("null"),
            Self::Bool(true) => out.push_str("true"),
            Self::Bool(false) => out.push_str("false"),
            Self::Number(raw) => out.push_str(raw),
            Self::String(s) => write_json_string(s, out),
            Self::Array(items) => {
                out.push('[');
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    item.write_compact(out);
                }
                out.push(']');
            }
            Self::Object(entries) => {
                let mut sorted: Vec<&(String, LosslessValue)> = entries.iter().collect();
                sorted.sort_by(|a, b| a.0.cmp(&b.0));
                out.push('{');
                for (i, (k, v)) in sorted.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    write_json_string(k, out);
                    out.push(':');
                    v.write_compact(out);
                }
                out.push('}');
            }
        }
    }

    fn write_pretty(&self, out: &mut String, indent: usize) {
        match self {
            Self::Null => out.push_str("null"),
            Self::Bool(true) => out.push_str("true"),
            Self::Bool(false) => out.push_str("false"),
            Self::Number(raw) => out.push_str(raw),
            Self::String(s) => write_json_string(s, out),
            Self::Array(items) => {
                if items.is_empty() {
                    out.push_str("[]");
                    return;
                }
                out.push_str("[\n");
                let child = indent + 2;
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        out.push_str(",\n");
                    }
                    push_spaces(out, child);
                    item.write_pretty(out, child);
                }
                out.push('\n');
                push_spaces(out, indent);
                out.push(']');
            }
            Self::Object(entries) => {
                if entries.is_empty() {
                    out.push_str("{}");
                    return;
                }
                out.push_str("{\n");
                let child = indent + 2;
                for (i, (k, v)) in entries.iter().enumerate() {
                    if i > 0 {
                        out.push_str(",\n");
                    }
                    push_spaces(out, child);
                    write_json_string(k, out);
                    out.push_str(": ");
                    v.write_pretty(out, child);
                }
                out.push('\n');
                push_spaces(out, indent);
                out.push('}');
            }
        }
    }
}

fn push_spaces(out: &mut String, count: usize) {
    for _ in 0..count {
        out.push(' ');
    }
}

/// Encode a JSON string matching Python `json.dumps(s, ensure_ascii=False)` and `serde_json`.
pub(crate) fn write_json_string(s: &str, out: &mut String) {
    let encoded = serde_json::to_string(s).expect("string serialization cannot fail");
    out.push_str(&encoded);
}

const MAX_DEPTH: usize = 128;

struct Parser<'a> {
    src: &'a str,
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Parser<'a> {
    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len()
            && matches!(self.bytes[self.pos], b' ' | b'\t' | b'\r' | b'\n')
        {
            self.pos += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn parse_value(&mut self, depth: usize) -> Result<LosslessValue, String> {
        if depth > MAX_DEPTH {
            return Err("JSON nesting depth exceeded".into());
        }
        self.skip_ws();
        match self.peek() {
            Some(b'n') => self.parse_literal(b"null", LosslessValue::Null),
            Some(b't') => self.parse_literal(b"true", LosslessValue::Bool(true)),
            Some(b'f') => self.parse_literal(b"false", LosslessValue::Bool(false)),
            Some(b'"') => self.parse_string().map(LosslessValue::String),
            Some(b'[') => self.parse_array(depth + 1),
            Some(b'{') => self.parse_object(depth + 1),
            Some(b'-' | b'0'..=b'9') => self.parse_number(),
            Some(other) => Err(format!(
                "unexpected byte 0x{other:02x} at offset {}",
                self.pos
            )),
            None => Err("unexpected end of JSON input".into()),
        }
    }

    fn parse_literal(
        &mut self,
        expected: &[u8],
        value: LosslessValue,
    ) -> Result<LosslessValue, String> {
        if self.bytes[self.pos..].starts_with(expected) {
            self.pos += expected.len();
            Ok(value)
        } else {
            Err(format!("invalid JSON literal at offset {}", self.pos))
        }
    }

    fn parse_string(&mut self) -> Result<String, String> {
        let start = self.pos;
        if self.peek() != Some(b'"') {
            return Err(format!("expected string at offset {}", self.pos));
        }
        self.pos += 1;
        let mut escaped = false;
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            self.pos += 1;
            if escaped {
                escaped = false;
                continue;
            }
            match b {
                b'\\' => escaped = true,
                b'"' => {
                    let slice = &self.src[start..self.pos];
                    return serde_json::from_str::<String>(slice)
                        .map_err(|e| format!("invalid JSON string at offset {start}: {e}"));
                }
                0x00..=0x1F => {
                    return Err(format!(
                        "unescaped control character in string at offset {}",
                        self.pos - 1
                    ));
                }
                _ => {}
            }
        }
        Err(format!(
            "unterminated JSON string starting at offset {start}"
        ))
    }

    fn parse_number(&mut self) -> Result<LosslessValue, String> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        match self.peek() {
            Some(b'0') => {
                self.pos += 1;
            }
            Some(b'1'..=b'9') => {
                self.pos += 1;
                while matches!(self.peek(), Some(b'0'..=b'9')) {
                    self.pos += 1;
                }
            }
            _ => return Err(format!("invalid JSON number at offset {start}")),
        }
        if self.peek() == Some(b'.') {
            self.pos += 1;
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return Err(format!("invalid fractional JSON number at offset {start}"));
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return Err(format!("invalid exponent in JSON number at offset {start}"));
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }
        Ok(LosslessValue::Number(self.src[start..self.pos].to_owned()))
    }

    fn parse_array(&mut self, depth: usize) -> Result<LosslessValue, String> {
        self.pos += 1; // '['
        let mut items = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(LosslessValue::Array(items));
        }
        loop {
            items.push(self.parse_value(depth)?);
            self.skip_ws();
            match self.peek() {
                Some(b',') => {
                    self.pos += 1;
                }
                Some(b']') => {
                    self.pos += 1;
                    return Ok(LosslessValue::Array(items));
                }
                _ => return Err(format!("expected ',' or ']' at offset {}", self.pos)),
            }
        }
    }

    fn parse_object(&mut self, depth: usize) -> Result<LosslessValue, String> {
        self.pos += 1; // '{'
        let mut entries = Vec::new();
        let mut seen = HashSet::new();
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(LosslessValue::Object(entries));
        }
        loop {
            self.skip_ws();
            let key = self.parse_string()?;
            if !seen.insert(key.clone()) {
                return Err(format!("Duplicate JSON key: {key}"));
            }
            self.skip_ws();
            if self.peek() != Some(b':') {
                return Err(format!(
                    "expected ':' after object key at offset {}",
                    self.pos
                ));
            }
            self.pos += 1;
            let value = self.parse_value(depth)?;
            entries.push((key, value));
            self.skip_ws();
            match self.peek() {
                Some(b',') => {
                    self.pos += 1;
                }
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(LosslessValue::Object(entries));
                }
                _ => return Err(format!("expected ',' or '}}' at offset {}", self.pos)),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_number_lexemes_and_sorts_compact_keys() {
        let raw = r#"{"z": 1.0, "a": 1, "b": -0.0, "c": 1e-5, "s": "中文/a\nb"}"#.as_bytes();
        let val = LosslessValue::parse(raw).unwrap();
        let compact = String::from_utf8(val.to_compact_bytes()).unwrap();
        assert_eq!(
            compact,
            "{\"a\":1,\"b\":-0.0,\"c\":1e-5,\"s\":\"中文/a\\nb\",\"z\":1.0}\n"
        );
    }

    #[test]
    fn pretty_preserves_insertion_order() {
        let raw = br#"{"z": 1.0, "a": [1, 2.50]}"#;
        let val = LosslessValue::parse(raw).unwrap();
        let pretty = String::from_utf8(val.to_pretty_bytes()).unwrap();
        assert_eq!(
            pretty,
            "{\n  \"z\": 1.0,\n  \"a\": [\n    1,\n    2.50\n  ]\n}\n"
        );
    }

    #[test]
    fn rejects_duplicate_keys_and_non_json_numbers() {
        assert!(LosslessValue::parse(br#"{"a":1,"a":2}"#).is_err());
        assert!(LosslessValue::parse(br#"{"a":NaN}"#).is_err());
        assert!(LosslessValue::parse(br#"{"a":Infinity}"#).is_err());
    }
}
