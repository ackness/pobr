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
}
