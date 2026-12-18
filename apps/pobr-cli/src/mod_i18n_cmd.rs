//! `pobr mod` (`parse`, `explain`) and `pobr i18n` (`translate`, `parse`, `name`).

use std::fmt::Write as _;
use std::rc::Rc;

use pobr_build::api::catalog;
use pobr_build::api::encode;
use pobr_build::api::web_data;
use pobr_data::monster::EnemyTier;
use pobr_gamedata::ResolveOptions;
use serde_json::{Value, json};

use crate::error::CliFailure;
use crate::output::{CsvBuilder, OutputFormat, render_kv_text};
use crate::runtime::{BuildDoc, RuntimeData, read_source_input, read_text_or_file};

// ---------------------------------------------------------------------------
// 1. `pobr mod parse` & `pobr mod explain`
// ---------------------------------------------------------------------------

pub fn mod_parse(
    text: Option<&str>,
    file: Option<&str>,
    resolve_opts: &ResolveOptions,
    lang: Option<&str>,
    format: OutputFormat,
) -> Result<String, CliFailure> {
    let raw = match (text, file) {
        (Some(t), None) => t.to_string(),
        (None, Some(f)) => read_text_or_file(Some(f), None)?,
        (None, None) => read_text_or_file(None, None)?,
        (Some(_), Some(_)) => {
            return Err(CliFailure::bad_request(
                "specify either inline text or --file, not both",
            ));
        }
    };
    let lines: Vec<&str> = raw
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    if lines.is_empty() {
        return Err(CliFailure::bad_request("modifier input is empty"));
    }

    let rt = RuntimeData::load(resolve_opts, lang)?;
    let rules = crate::ParseModRules::from_game_data(&rt.game)?;
    let mut reports = Vec::with_capacity(lines.len());
    for line in &lines {
        let canonical = match &rt.locale {
            Some(loc) => loc.parse_line(line),
            None => line.to_string(),
        };
        reports.push(crate::parse_mod_with_data(&canonical, &rules)?);
    }

    if format.is_json() {
        return if reports.len() == 1 {
            format.format_json(&reports[0])
        } else {
            format.format_json(&reports)
        };
    }

    match format {
        OutputFormat::Auto | OutputFormat::Csv => {
            let mut csv = CsvBuilder::new(&["status", "name", "mod_type", "value", "source"]);
            for rep in &reports {
                if rep.mods.is_empty() {
                    csv.row([
                        rep.status.as_str(),
                        "",
                        "",
                        "",
                        rep.unparsed.as_deref().unwrap_or(""),
                    ]);
                } else {
                    for m in &rep.mods {
                        let val = m.value.map(crate::runtime::fmt_num).unwrap_or_default();
                        csv.row([
                            rep.status.as_str(),
                            m.name.as_str(),
                            m.mod_type.as_str(),
                            val.as_str(),
                            m.source.as_deref().unwrap_or(""),
                        ]);
                    }
                }
            }
            Ok(csv.finish())
        }
        OutputFormat::Text => {
            let mut s = String::new();
            for (line, rep) in lines.iter().zip(&reports) {
                let _ = writeln!(s, "[{}] {line}", rep.status);
                for m in &rep.mods {
                    let val = m.value.map(crate::runtime::fmt_num).unwrap_or_default();
                    let _ = writeln!(s, "  {} {} = {val}", m.mod_type, m.name);
                }
            }
            Ok(s)
        }
        OutputFormat::JsonPretty | OutputFormat::JsonCompact => unreachable!(),
    }
}

pub struct ModExplainOpts {
    pub text: String,
    pub build_source: Option<String>,
    pub enemy_level: u32,
    pub enemy_tier: EnemyTier,
    pub panel: bool,
    pub resolve_opts: ResolveOptions,
    pub lang: Option<String>,
}

pub fn mod_explain(opts: &ModExplainOpts, format: OutputFormat) -> Result<String, CliFailure> {
    let resolved = pobr_gamedata::resolve_data_location(&opts.resolve_opts)?;
    let data_dir = resolved.path().to_path_buf();
    let rt = RuntimeData::load(&opts.resolve_opts, opts.lang.as_deref())?;

    if let Some(build_src) = &opts.build_source {
        let session = BuildDoc::load_readonly(build_src, Some(&rt))?;
        let build_code = if let Some(code) = session
            .state
            .pob_code
            .as_deref()
            .map(str::trim)
            .filter(|c| !c.is_empty())
        {
            code.to_string()
        } else {
            let req_json = session.to_encode_request_json().to_string();
            encode::encode_build_json(
                &req_json,
                || Ok(Rc::clone(&rt.data)),
                || Ok(Rc::clone(&rt.game)),
                |t| rt.localize_input(t),
            )?
        };
        let req = crate::MarginalRequest {
            build_code,
            data_dir,
            enemy_level: opts.enemy_level,
            enemy_tier: opts.enemy_tier,
            mode_effective: !opts.panel,
            mod_texts: vec![opts.text.clone()],
        };
        if format.is_json() {
            let out = crate::explain_mod_with_marginal_json_with_game_data(
                &opts.text,
                &req,
                &rt.game,
                rt.locale.as_ref(),
            )?;
            let val: Value = serde_json::from_str(&out)?;
            return format.format_json(&val);
        }
        return Ok(crate::explain_mod_with_marginal_text_with_game_data(
            &opts.text,
            &req,
            &rt.game,
            rt.locale.as_ref(),
        )?);
    }

    if format.is_json() {
        let out = crate::explain_mod_json_with_game_data(&opts.text, &rt.game, rt.locale.as_ref())?;
        let val: Value = serde_json::from_str(&out)?;
        return format.format_json(&val);
    }
    if format.is_csv() {
        let rules = crate::ParseModRules::from_game_data(&rt.game)?;
        let canonical = match &rt.locale {
            Some(loc) => loc.parse_line(&opts.text),
            None => opts.text.clone(),
        };
        let report = crate::explain_mod(&canonical, &rules)?;
        let mut csv = CsvBuilder::new(&["name", "mod_type", "value", "flags", "tags", "plain"]);
        for m in &report.mods {
            let val = m
                .value
                .map(crate::runtime::fmt_num)
                .or_else(|| m.text_value.clone())
                .unwrap_or_default();
            let flags = m.flags.join("|");
            let tags = m
                .tags
                .iter()
                .map(|t| format!("{}:{}", t.kind, t.detail))
                .collect::<Vec<_>>()
                .join("; ");
            csv.row([
                m.name.as_str(),
                m.mod_type.as_str(),
                val.as_str(),
                flags.as_str(),
                tags.as_str(),
                m.plain.as_str(),
            ]);
        }
        return Ok(csv.finish());
    }
    Ok(crate::explain_mod_text_with_game_data(
        &opts.text,
        &rt.game,
        rt.locale.as_ref(),
    )?)
}

// ---------------------------------------------------------------------------
// 2. `pobr i18n translate` / `parse` / `name`
// ---------------------------------------------------------------------------

fn collect_lines(inline: &[String], file: Option<&str>) -> Result<Vec<String>, CliFailure> {
    let mut lines = inline.to_vec();
    if let Some(f) = file {
        let (raw, _) = read_source_input(f)?;
        lines.extend(raw.lines().map(str::to_string));
    }
    if lines.is_empty() {
        let raw = read_text_or_file(None, None)?;
        lines.extend(raw.lines().map(str::to_string));
    }
    if lines.is_empty() {
        return Err(CliFailure::bad_request("no input lines provided"));
    }
    Ok(lines)
}

pub fn i18n_translate(
    inline: &[String],
    file: Option<&str>,
    target_lang: &str,
    detailed: bool,
    resolve_opts: &ResolveOptions,
    format: OutputFormat,
) -> Result<String, CliFailure> {
    let lines = collect_lines(inline, file)?;
    let lines_json = serde_json::to_string(&lines)?;
    let rt = RuntimeData::load(resolve_opts, None)?;

    if detailed {
        let raw = web_data::localize_lines_detailed_json(
            target_lang,
            &lines_json,
            || Ok(Rc::clone(&rt.game)),
            || Ok(Rc::clone(&rt.data)),
            &mut rt.web_cache.borrow_mut(),
            |f| Some(f(&mut rt.locale_session.borrow_mut())),
        )?;
        let items: Vec<Value> = serde_json::from_str(&raw)?;
        if format.is_json() {
            return format.format_json(&items);
        }
        return match format {
            OutputFormat::Auto | OutputFormat::Csv => {
                let mut csv = CsvBuilder::new(&["input", "translated", "origin"]);
                for (inp, out) in lines.iter().zip(&items) {
                    let translated = out.get("text").and_then(Value::as_str).unwrap_or("");
                    let origin = out.get("origin").and_then(Value::as_str).unwrap_or("");
                    csv.row([inp.as_str(), translated, origin]);
                }
                Ok(csv.finish())
            }
            OutputFormat::Text => {
                let mut s = String::new();
                for out in &items {
                    let _ = writeln!(
                        s,
                        "{}",
                        out.get("text").and_then(Value::as_str).unwrap_or("")
                    );
                }
                Ok(s)
            }
            OutputFormat::JsonPretty | OutputFormat::JsonCompact => unreachable!(),
        };
    }

    let raw = catalog::translate_lines_detailed_json(&lines_json, || {
        rt.locale_session.borrow_mut().line_renderer(target_lang)
    })?;
    let items: Vec<Value> = serde_json::from_str(&raw)?;
    if format.is_json() {
        let simple: Vec<String> = items
            .iter()
            .map(|o| {
                o.get("text")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string()
            })
            .collect();
        return format.format_json(&simple);
    }
    match format {
        OutputFormat::Auto | OutputFormat::Csv => {
            let mut csv = CsvBuilder::new(&["input", "translated", "origin"]);
            for (inp, out) in lines.iter().zip(&items) {
                let translated = out.get("text").and_then(Value::as_str).unwrap_or("");
                let origin = out.get("origin").and_then(Value::as_str).unwrap_or("");
                csv.row([inp.as_str(), translated, origin]);
            }
            Ok(csv.finish())
        }
        OutputFormat::Text => {
            let mut s = String::new();
            for out in &items {
                let _ = writeln!(
                    s,
                    "{}",
                    out.get("text").and_then(Value::as_str).unwrap_or("")
                );
            }
            Ok(s)
        }
        OutputFormat::JsonPretty | OutputFormat::JsonCompact => unreachable!(),
    }
}

pub fn i18n_parse(
    inline: &[String],
    file: Option<&str>,
    source_lang: &str,
    resolve_opts: &ResolveOptions,
    format: OutputFormat,
) -> Result<String, CliFailure> {
    let lines = collect_lines(inline, file)?;
    let lines_json = serde_json::to_string(&lines)?;
    let rt = RuntimeData::load(resolve_opts, None)?;
    let raw = catalog::parse_localized_lines_json(&lines_json, || {
        rt.locale_session.borrow_mut().line_parser(source_lang)
    })?;
    let parsed: Vec<String> = serde_json::from_str(&raw)?;
    if format.is_json() {
        return format.format_json(&parsed);
    }
    match format {
        OutputFormat::Auto | OutputFormat::Csv => {
            let mut csv = CsvBuilder::new(&["input", "english"]);
            for (inp, eng) in lines.iter().zip(&parsed) {
                csv.row([inp.as_str(), eng.as_str()]);
            }
            Ok(csv.finish())
        }
        OutputFormat::Text => {
            let mut s = String::new();
            for eng in &parsed {
                let _ = writeln!(s, "{eng}");
            }
            Ok(s)
        }
        OutputFormat::JsonPretty | OutputFormat::JsonCompact => unreachable!(),
    }
}

pub fn i18n_name(
    kind: &str,
    id: &str,
    name_fallback: Option<&str>,
    target_lang: &str,
    detailed: bool,
    resolve_opts: &ResolveOptions,
    format: OutputFormat,
) -> Result<String, CliFailure> {
    let rt = RuntimeData::load(resolve_opts, None)?;
    if detailed || matches!(kind, "passive" | "base" | "itemClass" | "monster") {
        let req_item = match kind {
            "passive" => {
                json!({ "kind": "passive", "id": id, "name": name_fallback.unwrap_or(id) })
            }
            "base" => json!({ "kind": "base", "id": id, "name": name_fallback.unwrap_or(id) }),
            "itemClass" => {
                json!({ "kind": "itemClass", "id": id, "name": name_fallback.unwrap_or(id) })
            }
            "monster" => {
                json!({ "kind": "monster", "id": id, "name": name_fallback.unwrap_or(id) })
            }
            other => {
                return Err(CliFailure::bad_request(format!(
                    "unknown detailed name kind {other:?}; expected passive, base, itemClass, or monster"
                )));
            }
        };
        let raw = web_data::localize_names_detailed_json(
            target_lang,
            &serde_json::to_string(&vec![req_item])?,
            || Ok(Rc::clone(&rt.game)),
            || Ok(Rc::clone(&rt.data)),
            &mut rt.web_cache.borrow_mut(),
            |f| Some(f(&mut rt.locale_session.borrow_mut())),
        )?;
        let items: Vec<Value> = serde_json::from_str(&raw)?;
        let first = items.into_iter().next().unwrap_or(Value::Null);
        if format.is_json() {
            return format.format_json(&first);
        }
        let text = first.get("text").and_then(Value::as_str).unwrap_or("");
        return match format {
            OutputFormat::Csv => {
                let mut csv = CsvBuilder::new(&["kind", "id", "lang", "name"]);
                csv.row([kind, id, target_lang, text]);
                Ok(csv.finish())
            }
            OutputFormat::Auto | OutputFormat::Text => Ok(text.to_string()),
            OutputFormat::JsonPretty | OutputFormat::JsonCompact => unreachable!(),
        };
    }

    let found = catalog::game_name(kind, |k| {
        rt.locale_session.borrow_mut().game_name(target_lang, k, id)
    })?;
    if format.is_json() {
        return format.format_json(&json!({
            "kind": kind,
            "id": id,
            "lang": target_lang,
            "name": found,
        }));
    }
    let name_str = found.unwrap_or_default();
    match format {
        OutputFormat::Csv => {
            let mut csv = CsvBuilder::new(&["kind", "id", "lang", "name"]);
            csv.row([kind, id, target_lang, name_str.as_str()]);
            Ok(csv.finish())
        }
        OutputFormat::Auto | OutputFormat::Text => {
            if name_str.is_empty() {
                Ok(render_kv_text(vec![
                    ("kind", kind.to_string()),
                    ("id", id.to_string()),
                    ("lang", target_lang.to_string()),
                    ("name", "-".to_string()),
                ]))
            } else {
                Ok(name_str)
            }
        }
        OutputFormat::JsonPretty | OutputFormat::JsonCompact => unreachable!(),
    }
}
