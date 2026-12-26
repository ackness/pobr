//! Shared rendering for one-shot commands and built-in help.

use std::io::{self, Write};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::{CliErr, EXIT_BAD_REQUEST, Options};

#[derive(Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OutputFormat {
    #[default]
    Auto,
    Csv,
    Json,
    Compact,
    Text,
}

impl Options<'_> {
    pub fn emit(
        &self,
        report: &impl Serialize,
        text: impl FnOnce() -> String,
    ) -> Result<(), CliErr> {
        if matches!(self.format, OutputFormat::Json | OutputFormat::Compact)
            || !self.fields.is_empty()
        {
            return self.emit_json(report);
        }
        self.write(&text())
    }

    pub fn emit_json(&self, report: &impl Serialize) -> Result<(), CliErr> {
        let mut value =
            serde_json::to_value(report).map_err(|e| CliErr::new(1, "internal", e.to_string()))?;
        if !self.fields.is_empty() {
            value = match value {
                Value::Array(rows) => rows
                    .iter()
                    .map(|r| project_fields(r, &self.fields))
                    .collect(),
                _ => project_fields(&value, &self.fields),
            };
        }
        let rendered = if self.format == OutputFormat::Compact {
            format!("{value}\n")
        } else {
            format!("{value:#}\n")
        };
        self.write(&rendered)
    }

    fn write(&self, rendered: &str) -> Result<(), CliErr> {
        if let Some(limit) = self.max_output_bytes
            && rendered.len() > limit
        {
            return Err(CliErr::new(
                EXIT_BAD_REQUEST,
                "output_limit",
                format!(
                    "output ({} bytes) exceeds --max-output-bytes {limit}. Narrow with --fields, --top, or --compact",
                    rendered.len()
                ),
            ));
        }
        io::stdout().write_all(rendered.as_bytes())?;
        Ok(())
    }
}

fn csv_cell(s: String) -> String {
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s
    }
}

pub fn render_csv<const N: usize>(
    headers: [&str; N],
    rows: impl Iterator<Item = [String; N]>,
) -> String {
    let mut out = headers.join(",") + "\n";
    for row in rows {
        out.push_str(&row.map(csv_cell).join(","));
        out.push('\n');
    }
    out
}

/// Keep the verdict and diagnostics alongside requested fields, including on array rows.
fn project_fields(val: &Value, fields: &[&str]) -> Value {
    let mut out = Map::new();
    for guard in [
        "complete",
        "coverage_gate",
        "baseline_complete",
        "baseline_unsupported_count",
        "passed",
        "status",
    ] {
        if let Some(v) = val.get(guard) {
            out.insert(guard.to_owned(), v.clone());
        }
    }
    for &path in fields {
        let found = path.split('.').try_fold(val, |cur, part| {
            if let Some(rows) = cur.as_array() {
                return rows.get(part.parse::<usize>().ok()?);
            }
            cur.as_object()?
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(part))
                .map(|(_, v)| v)
        });
        if let Some(v) = found {
            out.insert(path.to_owned(), v.clone());
        }
    }
    Value::Object(out)
}
