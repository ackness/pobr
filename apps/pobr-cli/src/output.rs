//! Shared CLI output formatting helpers: RFC-4180 CSV, concise key-value summaries,
//! and pretty/compact JSON.
//!
//! Designed for both human readability and low-token agent consumption:
//! - Tabular/list commands default (`auto`) to RFC-4180 CSV.
//! - Summary/receipt commands default (`auto`) to concise `key: value` lines.
//! - `--json` / `--compact` always emits full machine-readable JSON.
//! - `--csv` forces RFC-4180 CSV; `--text` forces concise plain text.

use std::fmt::Write as _;

use clap::ValueEnum;
use serde::Serialize;
use serde_json::{Map, Value};

use crate::error::CliFailure;

/// User-selectable `--format <auto|csv|json|text>` value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, ValueEnum)]
pub enum OutputFormatArg {
    #[default]
    Auto,
    Csv,
    Json,
    Text,
}

/// Resolved stdout format after merging `--format`, `--csv`, `--json`, `--compact`, `--text`, and TTY state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputFormat {
    Auto,
    Csv,
    JsonPretty,
    JsonCompact,
    Text,
}

impl OutputFormat {
    pub fn resolve(
        format_arg: Option<OutputFormatArg>,
        csv_flag: bool,
        json_flag: bool,
        compact_flag: bool,
        text_flag: bool,
        is_tty: bool,
    ) -> Self {
        if compact_flag {
            return Self::JsonCompact;
        }
        if json_flag {
            return if is_tty {
                Self::JsonPretty
            } else {
                Self::JsonCompact
            };
        }
        if csv_flag {
            return Self::Csv;
        }
        if text_flag {
            return Self::Text;
        }
        match format_arg.unwrap_or(OutputFormatArg::Auto) {
            OutputFormatArg::Auto => Self::Auto,
            OutputFormatArg::Csv => Self::Csv,
            OutputFormatArg::Json => {
                if is_tty {
                    Self::JsonPretty
                } else {
                    Self::JsonCompact
                }
            }
            OutputFormatArg::Text => Self::Text,
        }
    }

    pub const fn is_json(self) -> bool {
        matches!(self, Self::JsonPretty | Self::JsonCompact)
    }

    pub const fn is_csv(self) -> bool {
        matches!(self, Self::Csv)
    }

    /// Formats a serializable value as pretty or compact JSON.
    pub fn format_json<T: Serialize + ?Sized>(self, value: &T) -> Result<String, CliFailure> {
        match self {
            Self::JsonPretty => Ok(serde_json::to_string_pretty(value)?),
            Self::JsonCompact => Ok(serde_json::to_string(value)?),
            Self::Auto | Self::Csv | Self::Text => Ok(serde_json::to_string_pretty(value)?),
        }
    }

    /// Formats a document payload whose canonical wire format IS JSON (e.g. `.pobr.json`),
    /// respecting `--compact` vs pretty printing based on TTY.
    pub fn format_json_document<T: Serialize + ?Sized>(
        self,
        value: &T,
        is_tty: bool,
    ) -> Result<String, CliFailure> {
        match self {
            Self::JsonCompact => Ok(serde_json::to_string(value)?),
            Self::JsonPretty => Ok(serde_json::to_string_pretty(value)?),
            Self::Auto | Self::Csv | Self::Text => {
                if is_tty {
                    Ok(serde_json::to_string_pretty(value)?)
                } else {
                    Ok(serde_json::to_string(value)?)
                }
            }
        }
    }
}

/// Escapes one field according to RFC-4180 CSV rules.
///
/// Quotes fields containing `,`, `"`, `\n`, or `\r`, doubling embedded quotes.
pub fn escape_csv_field(field: &str) -> String {
    if field.contains([',', '"', '\n', '\r']) {
        let mut out = String::with_capacity(field.len() + 2);
        out.push('"');
        for ch in field.chars() {
            if ch == '"' {
                out.push('"');
            }
            out.push(ch);
        }
        out.push('"');
        out
    } else {
        field.to_string()
    }
}

/// Minimal RFC-4180 CSV builder (`\n` line endings for clean Unix/agent piping).
#[derive(Debug, Default)]
pub struct CsvBuilder {
    buf: String,
}

impl CsvBuilder {
    pub fn new(headers: &[&str]) -> Self {
        let mut b = Self::default();
        b.row(headers.iter().copied());
        b
    }

    pub fn row<I, S>(&mut self, fields: I)
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        for (i, field) in fields.into_iter().enumerate() {
            if i > 0 {
                self.buf.push(',');
            }
            self.buf.push_str(&escape_csv_field(field.as_ref()));
        }
        self.buf.push('\n');
    }

    pub fn finish(self) -> String {
        self.buf
    }
}

/// Renders `(key, value)` pairs as concise `key: value` lines.
pub fn render_kv_text<'a>(pairs: impl IntoIterator<Item = (&'a str, String)>) -> String {
    let mut s = String::new();
    for (k, v) in pairs {
        let _ = writeln!(s, "{k}: {v}");
    }
    s
}

/// Renders `(key, value)` pairs as a two-column RFC-4180 CSV (`key,value`).
pub fn render_kv_csv<'a>(pairs: impl IntoIterator<Item = (&'a str, String)>) -> String {
    let mut csv = CsvBuilder::new(&["key", "value"]);
    for (k, v) in pairs {
        csv.row([k, v.as_str()]);
    }
    csv.finish()
}

/// Top-level keys that must never be silently dropped when projecting audit/intake JSON.
const PRESERVED_GATE_KEYS: &[&str] = &["coverage_gate"];

/// Applies optional `--fields` dot-path projection (JSON) and `--max-output-bytes`
/// hard output budget enforcement to a rendered CLI response.
pub fn apply_output_hygiene(
    raw: String,
    fields: &[String],
    max_output_bytes: Option<usize>,
    pretty_json: bool,
) -> Result<String, CliFailure> {
    let projected = if !fields.is_empty() {
        let value: Value = serde_json::from_str(&raw).map_err(|_| {
            CliFailure::bad_request(
                "`--fields` requires JSON output; pass `--json` or `--compact` alongside `--fields`",
            )
        })?;
        let out = project_json_fields(&value, fields, PRESERVED_GATE_KEYS)?;
        if pretty_json {
            serde_json::to_string_pretty(&out)?
        } else {
            serde_json::to_string(&out)?
        }
    } else {
        raw
    };

    if let Some(budget) = max_output_bytes {
        enforce_max_output_bytes(&projected, budget)?;
    }

    Ok(projected)
}

/// Projects a JSON value by case-insensitive dot paths (e.g. `summary.dps,bottlenecks.severity`).
/// Preserves any top-level key listed in `preserve_top_keys` when present on an object root.
pub fn project_json_fields(
    value: &Value,
    fields: &[String],
    preserve_top_keys: &[&str],
) -> Result<Value, CliFailure> {
    let mut paths: Vec<Vec<String>> = Vec::new();
    for raw in fields {
        for part in raw.split(',') {
            let trimmed = part.trim();
            if trimmed.is_empty() {
                continue;
            }
            let segs: Vec<String> = trimmed.split('.').map(|s| s.trim().to_string()).collect();
            if segs.iter().any(String::is_empty) {
                return Err(CliFailure::bad_request(format!(
                    "invalid --fields path: {trimmed:?}"
                )));
            }
            paths.push(segs);
        }
    }
    if paths.is_empty() {
        return Err(CliFailure::bad_request(
            "`--fields` must specify at least one non-empty path",
        ));
    }

    let mut matched_any = false;
    let mut out = project_value(value, &paths, &mut matched_any);
    if !matched_any {
        let available = top_level_keys(value);
        let hint = if available.is_empty() {
            "Inspect full output with `--json` first to verify field names.".to_string()
        } else {
            format!("Available top-level keys: {}", available.join(", "))
        };
        return Err(CliFailure::bad_request(format!(
            "none of the requested `--fields` paths matched: {}",
            fields.join(", ")
        ))
        .with_hint(hint));
    }

    if let (Value::Object(src_map), Value::Object(dst_map)) = (value, &mut out) {
        for &keep in preserve_top_keys {
            if let Some(v) = src_map.get(keep)
                && !dst_map.contains_key(keep)
            {
                dst_map.insert(keep.to_string(), v.clone());
            }
        }
    }

    Ok(out)
}

fn project_value(value: &Value, paths: &[Vec<String>], matched_any: &mut bool) -> Value {
    match value {
        Value::Array(items) => {
            let projected: Vec<Value> = items
                .iter()
                .map(|item| project_value(item, paths, matched_any))
                .collect();
            Value::Array(projected)
        }
        Value::Object(map) => {
            // Group requested paths by first segment (case-insensitive match against map keys).
            let mut out = Map::new();
            for (k, v) in map {
                let k_lower = k.to_ascii_lowercase();
                let mut exact = false;
                let mut sub_paths: Vec<Vec<String>> = Vec::new();
                for path in paths {
                    if path
                        .first()
                        .is_some_and(|head| head.to_ascii_lowercase() == k_lower)
                    {
                        *matched_any = true;
                        if path.len() == 1 {
                            exact = true;
                        } else {
                            sub_paths.push(path[1..].to_vec());
                        }
                    }
                }
                if exact {
                    out.insert(k.clone(), v.clone());
                } else if !sub_paths.is_empty() {
                    let mut child_matched = false;
                    let sub = project_value(v, &sub_paths, &mut child_matched);
                    if child_matched {
                        out.insert(k.clone(), sub);
                    }
                }
            }
            Value::Object(out)
        }
        other => other.clone(),
    }
}

fn top_level_keys(value: &Value) -> Vec<String> {
    match value {
        Value::Object(map) => map.keys().cloned().collect(),
        Value::Array(arr) => arr
            .first()
            .and_then(Value::as_object)
            .map(|m| m.keys().cloned().collect())
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

/// Refuses output strictly exceeding `max_bytes`, naming available top-level keys
/// (when JSON) so agents can narrow with `--fields` or `--limit`.
pub fn enforce_max_output_bytes(output: &str, max_bytes: usize) -> Result<(), CliFailure> {
    if max_bytes == 0 {
        return Err(CliFailure::bad_request("--max-output-bytes must be >= 1"));
    }
    let actual = output.len();
    if actual <= max_bytes {
        return Ok(());
    }
    let hint = if let Ok(val) = serde_json::from_str::<Value>(output) {
        let keys = top_level_keys(&val);
        if !keys.is_empty() {
            format!(
                "Narrow with `--fields <key1,key2>` or `--compact`; top-level keys: {}",
                keys.join(", ")
            )
        } else {
            "Narrow with `--limit <N>`, `--csv`, or `--compact`.".to_string()
        }
    } else {
        "Narrow with `--limit <N>`, `--csv`, or `--json --fields <paths>`.".to_string()
    };
    Err(CliFailure::output_budget(
        format!("output is {actual} bytes, exceeding `--max-output-bytes {max_bytes}`"),
        hint,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_honors_flag_precedence_and_tty() {
        assert_eq!(
            OutputFormat::resolve(None, false, false, false, false, true),
            OutputFormat::Auto
        );
        assert_eq!(
            OutputFormat::resolve(Some(OutputFormatArg::Csv), false, false, false, false, true),
            OutputFormat::Csv
        );
        assert_eq!(
            OutputFormat::resolve(None, true, false, false, false, false),
            OutputFormat::Csv
        );
        assert_eq!(
            OutputFormat::resolve(None, false, true, false, false, true),
            OutputFormat::JsonPretty
        );
        assert_eq!(
            OutputFormat::resolve(None, false, true, false, false, false),
            OutputFormat::JsonCompact
        );
        assert_eq!(
            OutputFormat::resolve(None, false, false, true, false, true),
            OutputFormat::JsonCompact
        );
        assert_eq!(
            OutputFormat::resolve(None, false, false, false, true, true),
            OutputFormat::Text
        );
    }

    #[test]
    fn csv_builder_escapes_rfc4180_special_chars() {
        let mut csv = CsvBuilder::new(&["id", "note"]);
        csv.row(["a1", "plain"]);
        csv.row(["a2", "has, comma"]);
        csv.row(["a3", "say \"hi\""]);
        csv.row(["a4", "line1\nline2"]);
        assert_eq!(
            csv.finish(),
            "id,note\na1,plain\na2,\"has, comma\"\na3,\"say \"\"hi\"\"\"\na4,\"line1\nline2\"\n"
        );
    }

    #[test]
    fn fields_projection_is_case_insensitive_traverses_arrays_and_keeps_coverage_gate() {
        let doc = serde_json::json!({
            "summary": { "dps": 12345.0, "ehp": 50000.0 },
            "bottlenecks": [
                { "severity": "high", "title": "Fire Resist", "detail": "long" },
                { "severity": "medium", "title": "Spirit", "detail": "long" }
            ],
            "coverage_gate": { "required": true, "gate_key": "abc123" }
        });
        let fields = vec!["SUMMARY.dps".to_string(), "bottlenecks.title".to_string()];
        let out = project_json_fields(&doc, &fields, PRESERVED_GATE_KEYS).unwrap();
        assert_eq!(out["summary"], serde_json::json!({ "dps": 12345.0 }));
        assert_eq!(
            out["bottlenecks"],
            serde_json::json!([{ "title": "Fire Resist" }, { "title": "Spirit" }])
        );
        assert_eq!(out["coverage_gate"]["gate_key"], "abc123");
    }

    #[test]
    fn max_output_bytes_reports_top_level_keys_on_overflow() {
        let json = r#"{"summary":{"dps":1},"items":[1,2,3,4,5,6,7,8,9,10]}"#;
        let err = enforce_max_output_bytes(json, 16).unwrap_err();
        assert_eq!(err.code, "output_budget");
        let hint = err.hint.unwrap();
        assert!(hint.contains("summary"));
        assert!(hint.contains("items"));
    }
}
