//! Shared rendering for one-shot commands and built-in help.

use std::io::{self, Write};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::{CliErr, EXIT_BAD_REQUEST, Options, bad_request};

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

impl OutputFormat {
    pub fn merge(self, other: Self) -> Result<Self, CliErr> {
        use OutputFormat::*;
        match (self, other) {
            (Auto, f) | (f, Auto) => Ok(f),
            (Json, Compact) | (Compact, Json) => Ok(Compact),
            (a, b) if a == b => Ok(a),
            _ => Err(bad_request("conflicting output formats")),
        }
    }
}

impl Options<'_> {
    pub fn emit(
        &self,
        report: &impl Serialize,
        render: impl FnOnce() -> String,
    ) -> Result<(), CliErr> {
        match self.format {
            OutputFormat::Json | OutputFormat::Compact => self.emit_json(report),
            OutputFormat::Auto | OutputFormat::Csv | OutputFormat::Text => self.write(&render()),
        }
    }

    pub fn emit_json(&self, report: &impl Serialize) -> Result<(), CliErr> {
        let mut value =
            serde_json::to_value(report).map_err(|e| CliErr::new(1, "internal", e.to_string()))?;
        if !self.fields.is_empty() {
            let rows = match &mut value {
                Value::Array(rows) => rows.as_mut_slice(),
                row => std::slice::from_mut(row),
            };
            let mut matched = rows.is_empty();
            for row in rows {
                matched |= project_fields(row, &self.fields);
            }
            if !matched {
                return Err(bad_request(format!(
                    "no matching --fields: {}",
                    self.fields.join(",")
                )));
            }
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

fn project_fields(val: &mut Value, fields: &[&str]) -> bool {
    let mut out = Map::new();
    for &path in fields {
        let found = path.split('.').try_fold(&*val, |cur, part| match cur {
            Value::Array(rows) => rows.get(part.parse::<usize>().ok()?),
            Value::Object(obj) => obj
                .iter()
                .find_map(|(k, v)| k.eq_ignore_ascii_case(part).then_some(v)),
            _ => None,
        });
        if let Some(v) = found {
            out.insert(path.to_owned(), v.clone());
        }
    }

    // Move diagnostics only after resolving nested paths. They don't count as matches.
    let matched = !out.is_empty();
    for guard in [
        "complete",
        "coverage_gate",
        "import_unsupported",
        "baseline_complete",
        "baseline_unsupported_count",
        "base_complete",
        "target_complete",
        "base_unsupported_count",
        "target_unsupported_count",
        "passed",
        "status",
    ] {
        if let Some(v) = val.get_mut(guard) {
            out.entry(guard).or_insert_with(|| v.take());
        }
    }
    *val = Value::Object(out);
    matched
}
