//! Authenticate the frozen literal archive and its separate tag interpretation.
use std::collections::BTreeSet;
use std::path::Path;

use serde_json::{Map, Value, json};

use super::{FORMAT, POLICY};
use crate::facts::trust;
use crate::raw_source::sha256_hex;

pub(super) struct Archive {
    pub manifest: Value,
    pub document: Value,
}

/// Open either a `supplement/` directory (`manifest.json` + `inheritance.json`) or a
/// standalone `inheritance.json` file (for unified `facts/<patch>-1` packages).
pub(super) fn open(path: &Path, parent: &Value) -> Result<Archive, String> {
    if path.is_file() {
        let bytes = trust::read_regular(path)?;
        let document = trust::strict_json(&bytes)?;
        verify_document(&document, None)?;
        return Ok(Archive {
            manifest: json!({ "source_identity": parent["source_identity"] }),
            document,
        });
    }
    let manifest_bytes = trust::read_regular(&path.join("manifest.json"))?;
    let manifest = trust::strict_json(&manifest_bytes)?;
    if manifest["format"] != FORMAT
        || manifest["representation"]
            != json!({"payload":"inheritance.json","format":FORMAT,"tag_policy_id":POLICY})
    {
        return Err("unsupported item inheritance manifest/representation".into());
    }
    let identity = &manifest["source_identity"];
    for key in ["game", "game_patch", "realm"] {
        if identity[key] != parent["source_identity"][key] {
            return Err(format!("item inheritance parent identity mismatch: {key}"));
        }
    }
    let fp = &manifest["files"]["inheritance.json"];
    let doc_bytes = trust::read_regular(&path.join("inheritance.json"))?;
    if fp != &json!({"bytes": doc_bytes.len(), "sha256": sha256_hex(&doc_bytes)}) {
        return Err("inheritance payload size/fingerprint mismatch".into());
    }
    let document = trust::strict_json(&doc_bytes)?;
    verify_document(&document, Some(&manifest))?;
    Ok(Archive { manifest, document })
}

fn verify_document(doc: &Value, manifest: Option<&Value>) -> Result<(), String> {
    let policy = &doc["interpretation_policy"];
    if doc["format"] != FORMAT
        || policy["id"] != POLICY
        || policy["authority"] != "community-parser-interpretation"
    {
        return Err("unsupported item tag interpretation".into());
    }
    let files = object(&doc["files"], "inheritance files")?;
    if files.is_empty() {
        return Err("empty item inheritance files".into());
    }
    let raw = manifest
        .map(|m| object(&m["source_identity"]["raw_resources"], "raw resources"))
        .transpose()?;
    if let Some(raw_map) = raw
        && !files.keys().eq(raw_map.keys())
    {
        return Err("item inheritance raw inventory mismatch".into());
    }
    let mut fields = 0;
    let mut tags = 0;
    let mut bytes = 0;
    for (path, file) in files {
        resource(path)?;
        let actual = verify_file(file)?;
        if let Some(raw_map) = raw
            && raw_map[path] != json!({"bytes":actual.len(),"sha256":sha256_hex(&actual)})
        {
            return Err(format!("item metadata raw reconstruction mismatch: {path}"));
        }
        bytes += actual.len();
        let all = array(&file["fields"])?;
        fields += all.len();
        tags += all.iter().filter(|f| is_tag(f)).count();
    }
    let roots = object(&doc["roots"], "inheritance roots")?;
    if roots.is_empty() {
        return Err("empty item inheritance roots".into());
    }
    let mut reachable = BTreeSet::new();
    let mut rejected = 0;
    for (root, row) in roots {
        let mut chain = Vec::new();
        let mut seen = BTreeSet::new();
        let mut path = root.as_str();
        let mut occurrences = Vec::new();
        let mut union = Vec::new();
        let mut members = BTreeSet::new();
        let mut supported = true;
        loop {
            if !seen.insert(path) || chain.len() >= 13 {
                return Err("item inheritance cycle/depth exceeded".into());
            }
            reachable.insert(path);
            chain.push(path);
            let file = files.get(path).ok_or("missing item inheritance parent")?;
            if array(&file["blocks"])?
                .iter()
                .filter(|b| b["scope"] == json!(["Base"]))
                .count()
                > 1
            {
                supported = false;
            }
            for (ordinal, field) in array(&file["fields"])?
                .iter()
                .enumerate()
                .filter(|(_, f)| is_tag(f))
            {
                let mut occurrence = field.clone();
                occurrence["resource"] = json!(path);
                occurrence["field_ordinal"] = json!(ordinal);
                occurrences.push(occurrence);
                if let Some(tag) = field["quoted_literal"]
                    .as_str()
                    .filter(|tag| !tag.is_empty())
                {
                    if members.insert(tag) {
                        union.push(tag);
                    }
                } else {
                    supported = false;
                }
            }
            match file["extends"]["target"].as_str() {
                Some(parent) => path = parent,
                None if file["extends"]["literal"] == "nothing"
                    && file["extends"]["target"].is_null() =>
                {
                    break;
                }
                _ => return Err("invalid item inheritance terminal".into()),
            }
        }
        if row["chain_child_to_parent"] != json!(chain)
            || row["base_tag_occurrences"] != json!(occurrences)
        {
            return Err("item inheritance chain/tag occurrence mismatch".into());
        }
        let interpretation = &row["tag_interpretation"];
        if interpretation["policy_id"] != POLICY
            || interpretation["authority"] != "community-parser-interpretation"
            || interpretation["status"] != if supported { "supported" } else { "rejected" }
            || interpretation["tags"] != if supported { json!(union) } else { Value::Null }
            || array(&interpretation["diagnostics"])?.is_empty() != supported
        {
            return Err("item inherited tag interpretation disagrees with literal fields".into());
        }
        rejected += usize::from(!supported);
    }
    if reachable != files.keys().map(String::as_str).collect() {
        return Err("extra item metadata outside root closure".into());
    }
    if let Some(m) = manifest
        && m["summary"]
            != json!({"files":files.len(),"roots":roots.len(),"fields":fields,
            "literal_base_tags":tags,"raw_bytes":bytes,"rejected_tag_roots":rejected})
    {
        return Err("item inheritance summary mismatch".into());
    }
    Ok(())
}

fn verify_file(file: &Value) -> Result<Vec<u8>, String> {
    let mut raw = vec![0xff, 0xfe];
    let lines = array(&file["lines"])?;
    for (ordinal, line) in lines.iter().enumerate() {
        let start = raw.len();
        raw.extend(
            string(&line["raw_text"])?
                .encode_utf16()
                .flat_map(u16::to_le_bytes),
        );
        if line["line"] != ordinal + 1 || line["byte_span"] != json!([start, raw.len()]) {
            return Err("item metadata line/span mismatch".into());
        }
    }
    let blocks = array(&file["blocks"])?;
    for (ordinal, block) in blocks.iter().enumerate() {
        if block["ordinal"] != ordinal
            || block["raw_slice_sha256"] != sha256_hex(slice(&raw, &block["byte_span"])?)
        {
            return Err("item metadata block/span mismatch".into());
        }
    }
    for (ordinal, field) in array(&file["fields"])?.iter().enumerate() {
        let line = field["line"]
            .as_u64()
            .and_then(|n| n.checked_sub(1))
            .and_then(|n| usize::try_from(n).ok())
            .and_then(|n| lines.get(n))
            .ok_or("invalid item field line")?;
        let block = field["block_ordinal"]
            .as_u64()
            .and_then(|n| usize::try_from(n).ok())
            .and_then(|n| blocks.get(n))
            .ok_or("invalid item field block")?;
        if field["ordinal"] != ordinal
            || field["raw_text"] != line["raw_text"]
            || field["byte_span"] != line["byte_span"]
            || field["scope"] != block["scope"]
            || !array(&block["field_ordinals"])?.contains(&json!(ordinal))
        {
            return Err("item metadata field/span/scope mismatch".into());
        }
        let (key, rhs) = string(&field["raw_text"])?
            .trim()
            .split_once('=')
            .ok_or("invalid item field assignment")?;
        if key.trim() != string(&field["key"])? || rhs.trim() != string(&field["rhs_literal"])? {
            return Err("item metadata field literal mismatch".into());
        }
        if let Some(quoted) = field.get("quoted_literal")
            && rhs
                .trim()
                .strip_prefix('"')
                .and_then(|s| s.strip_suffix('"'))
                != quoted.as_str()
        {
            return Err("item metadata quoted literal mismatch".into());
        }
    }
    let edge = &file["extends"];
    let line = edge["line"]
        .as_u64()
        .and_then(|n| n.checked_sub(1))
        .and_then(|n| usize::try_from(n).ok())
        .and_then(|n| lines.get(n))
        .ok_or("invalid item extends line")?;
    let literal = string(&edge["literal"])?;
    let expected = if literal == "nothing" {
        Value::Null
    } else {
        let path = format!("{literal}.it");
        resource(&path)?;
        json!(path)
    };
    if edge["target"] != expected
        || edge["raw_text"] != line["raw_text"]
        || edge["byte_span"] != line["byte_span"]
        || string(&edge["raw_text"])?.trim() != format!("extends \"{literal}\"")
    {
        return Err("item metadata extends literal/span mismatch".into());
    }
    Ok(raw)
}

pub(super) fn resource(path: &str) -> Result<(), String> {
    if !path.starts_with("Metadata/Items/")
        || !path.ends_with(".it")
        || path.contains('\\')
        || path
            .split('/')
            .any(|s| s.is_empty() || s == "." || s == "..")
    {
        return Err("invalid item metadata resource".into());
    }
    Ok(())
}
fn is_tag(field: &Value) -> bool {
    field["scope"] == json!(["Base"]) && field["key"] == "tag"
}
fn array(value: &Value) -> Result<&[Value], String> {
    value
        .as_array()
        .map(Vec::as_slice)
        .ok_or("item inheritance array required".into())
}
fn object<'a>(value: &'a Value, name: &str) -> Result<&'a Map<String, Value>, String> {
    value
        .as_object()
        .ok_or_else(|| format!("{name}: object required"))
}
fn string(value: &Value) -> Result<&str, String> {
    value
        .as_str()
        .ok_or("item inheritance string required".into())
}
fn slice<'a>(raw: &'a [u8], span: &Value) -> Result<&'a [u8], String> {
    let span: [usize; 2] = serde_json::from_value(span.clone()).map_err(|e| e.to_string())?;
    raw.get(span[0]..span[1])
        .ok_or("invalid item metadata span".into())
}
