//! Token-hygienic formatting helpers for AI agents and humans:
//! RFC-4180 CSV, concise `key: value`, compact/pretty JSON, dot-path `--fields`
//! projection (preserving `complete` / `coverage_gate`), and `--max-output-bytes`.

use serde_json::{Map, Value};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputFormat {
    Auto,
    Csv,
    Json,
    CompactJson,
    Text,
}

/// Escapes one RFC-4180 CSV cell.
pub fn csv_cell(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r']) {
        let mut out = String::with_capacity(s.len() + 2);
        out.push('"');
        for c in s.chars() {
            if c == '"' {
                out.push('"');
            }
            out.push(c);
        }
        out.push('"');
        out
    } else {
        s.to_owned()
    }
}

pub fn render_csv(headers: &[&str], rows: &[Vec<String>]) -> String {
    let mut out = headers.join(",");
    out.push('\n');
    for r in rows {
        let line: Vec<String> = r.iter().map(|c| csv_cell(c)).collect();
        out.push_str(&line.join(","));
        out.push('\n');
    }
    out
}

pub fn render_kv<K: AsRef<str>>(pairs: &[(K, String)]) -> String {
    let mut out = String::new();
    for (k, v) in pairs {
        out.push_str(k.as_ref());
        out.push_str(": ");
        out.push_str(v);
        out.push('\n');
    }
    out
}

/// Projects dot-separated field paths on a JSON object while always preserving
/// honesty guards (`complete`, `coverage_gate`) if present at root.
pub fn project_fields(val: &Value, fields: &[String]) -> Value {
    let Some(obj) = val.as_object() else {
        return val.clone();
    };
    let mut out = Map::new();
    for guard in ["complete", "coverage_gate", "baseline_complete"] {
        if let Some(v) = obj.get(guard) {
            out.insert(guard.to_owned(), v.clone());
        }
    }
    for path in fields {
        let parts: Vec<&str> = path.split('.').filter(|p| !p.is_empty()).collect();
        if let Some(found) = lookup_ci(val, &parts) {
            out.insert(path.clone(), found.clone());
        }
    }
    Value::Object(out)
}

fn lookup_ci<'a>(mut cur: &'a Value, parts: &[&str]) -> Option<&'a Value> {
    for part in parts {
        let obj = cur.as_object()?;
        cur = obj
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(part))
            .map(|(_, v)| v)?;
    }
    Some(cur)
}

/// Enforces `--max-output-bytes`, returning a narrowing hint rather than dumping noise.
pub fn check_output_limit(rendered: String, max_bytes: Option<usize>) -> Result<String, String> {
    if let Some(limit) = max_bytes
        && rendered.len() > limit
    {
        return Err(format!(
            "output ({} bytes) exceeds --max-output-bytes {limit}; narrow with --fields, --top, or --csv",
            rendered.len()
        ));
    }
    Ok(rendered)
}
