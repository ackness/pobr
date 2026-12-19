//! `pobr config` subcommands: `list`, `get`, `set`, `unset`, `custom-mod`, and `party`.

use std::fmt::Write as _;
use std::path::PathBuf;

use pobr_build::api;
use pobr_build::api::planner::{PlanRequest, PlanResponse};
use pobr_build::api::web_data;
use pobr_build::party::{Party, PartyMember};
use pobr_build::planner::config::{Applicability, ResolveConfigRequest};
use pobr_data::build_config::CustomModifierBlock;
use pobr_gamedata::ResolveOptions;
use serde_json::{Value, json};

use crate::calc_cmd::CalcOverrides;
use crate::error::CliFailure;
use crate::output::{CsvBuilder, OutputFormat, render_kv_csv, render_kv_text};
use crate::planner_fmt::{run_plan, session_to_typed_calc_request};
use crate::runtime::{
    BuildDoc, RuntimeData, apply_limit, finish_mutation, matches_search, parse_config_value,
    read_source_input,
};

fn format_config_val(val: Option<&Value>) -> String {
    match val {
        None | Some(Value::Null) => String::new(),
        Some(Value::Bool(b)) => b.to_string(),
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::String(s)) => s.clone(),
        Some(other) => other.to_string(),
    }
}

// ---------------------------------------------------------------------------
// 1. `pobr config list` / `get` / `set` / `unset`
// ---------------------------------------------------------------------------

fn applicability_label(a: Applicability) -> &'static str {
    match a {
        Applicability::Applicable => "applicable",
        Applicability::NotApplicable => "not_applicable",
        Applicability::Unknown => "unknown",
    }
}

pub struct ConfigListOpts {
    pub build_source: Option<String>,
    pub search: Option<String>,
    pub limit: usize,
    pub only_set: bool,
    pub relevant: bool,
    pub resolve_opts: ResolveOptions,
    pub lang: Option<String>,
}

pub fn config_list(opts: &ConfigListOpts, format: OutputFormat) -> Result<String, CliFailure> {
    let build_source = opts.build_source.as_deref();
    let search = opts.search.as_deref();
    let limit = opts.limit;
    let only_set = opts.only_set;
    let relevant = opts.relevant;
    let resolve_opts = &opts.resolve_opts;
    let lang = opts.lang.as_deref();
    if relevant && build_source.is_none() {
        return Err(CliFailure::bad_request(
            "`--relevant` requires a build target; pass `-b <BUILD>`, a positional `[SOURCE]`, or set POBR_BUILD",
        ));
    }

    struct ConfigRow {
        key: String,
        value: Option<Value>,
        value_text: String,
        default_text: String,
        effective_value: Option<Value>,
        label: String,
        section: String,
        applicable: String,
        visible: bool,
        inherits_enemy_preset: bool,
    }

    let mut rows: Vec<ConfigRow> = Vec::new();

    if let Some(src) = build_source {
        let rt = RuntimeData::load(resolve_opts, lang)?;
        let session = BuildDoc::load_readonly(src, Some(&rt))?;
        let mut current_inputs = session.state.params.config_inputs.clone();
        if !current_inputs.contains_key("enemyIsBoss")
            && let Some(tier) = &session.state.params.enemy_tier
        {
            current_inputs.insert("enemyIsBoss".to_string(), Value::String(tier.clone()));
        }
        let calc_req = session_to_typed_calc_request(&session, &CalcOverrides::default(), &rt)?;
        let resp = run_plan(
            &rt,
            &PlanRequest::ResolveConfig(Box::new(ResolveConfigRequest {
                request: Some(calc_req),
                all_options: !relevant,
                ..Default::default()
            })),
        )?;
        let PlanResponse::ResolveConfig(resolved) = resp else {
            return Err(CliFailure::internal("unexpected plan response kind"));
        };

        let mut seen = std::collections::BTreeSet::new();
        for opt in resolved.options {
            seen.insert(opt.var.clone());
            if relevant && !opt.visible {
                continue;
            }
            let explicit_val = current_inputs.get(&opt.var).cloned();
            if only_set && explicit_val.is_none() && !opt.is_explicit {
                continue;
            }
            let val_str = format_config_val(explicit_val.as_ref());
            let default_str = if opt.inherits_enemy_preset {
                resolved
                    .inherited_enemy_values
                    .get(&opt.var)
                    .map(|v| crate::runtime::fmt_num(*v))
                    .unwrap_or_else(|| format_config_val(opt.default_value.as_ref()))
            } else {
                format_config_val(opt.default_value.as_ref())
            };
            let label = opt.label.unwrap_or_default();
            let section = opt.section.unwrap_or_default();
            let applicable = applicability_label(opt.applicability).to_string();
            if matches_search(search, &[&opt.var, &label, &section, &val_str, &applicable]) {
                rows.push(ConfigRow {
                    key: opt.var,
                    value: explicit_val,
                    value_text: val_str,
                    default_text: default_str,
                    effective_value: opt.effective_value,
                    label,
                    section,
                    applicable,
                    visible: opt.visible,
                    inherits_enemy_preset: opt.inherits_enemy_preset,
                });
            }
        }

        // Preserve any custom/imported config keys set on the build not present in the catalog.
        if !relevant {
            for (key, val) in &current_inputs {
                if seen.contains(key) {
                    continue;
                }
                let val_str = format_config_val(Some(val));
                if matches_search(search, &[key, &val_str, "Custom", "unknown"]) {
                    rows.push(ConfigRow {
                        key: key.clone(),
                        value: Some(val.clone()),
                        value_text: val_str,
                        default_text: String::new(),
                        effective_value: Some(val.clone()),
                        label: String::new(),
                        section: "Custom".to_string(),
                        applicable: "unknown".to_string(),
                        visible: true,
                        inherits_enemy_preset: false,
                    });
                }
            }
        }
    } else {
        let game = RuntimeData::load_game_only(resolve_opts)?;
        let opts_raw = web_data::config_options_json(&game)?;
        let catalog_opts: Vec<Value> = serde_json::from_str(&opts_raw)?;
        for opt in &catalog_opts {
            let key = opt.get("var").and_then(Value::as_str).unwrap_or("");
            if key.is_empty()
                || only_set
                || pobr_build::planner::config::EXCLUDED_GAME_CONFIG_VARS.contains(&key)
            {
                continue;
            }
            let resolved_default = pobr_build::planner::config::config_option_from_value(opt)
                .and_then(|spec| pobr_build::planner::config::config_default_value(&spec));
            let default =
                format_config_val(resolved_default.as_ref().or_else(|| opt.get("default")));
            let label = opt.get("label").and_then(Value::as_str).unwrap_or("");
            let section = opt.get("section").and_then(Value::as_str).unwrap_or("");
            if matches_search(search, &[key, label, section, "unknown"]) {
                rows.push(ConfigRow {
                    key: key.to_string(),
                    value: None,
                    value_text: String::new(),
                    default_text: default,
                    effective_value: None,
                    label: label.to_string(),
                    section: section.to_string(),
                    applicable: "unknown".to_string(),
                    visible: true,
                    inherits_enemy_preset: false,
                });
            }
        }
    }

    rows = apply_limit(rows, limit);

    if format.is_json() {
        let out: Vec<Value> = rows
            .iter()
            .map(|r| {
                json!({
                    "key": r.key,
                    "value": r.value.clone().unwrap_or(Value::Null),
                    "value_text": r.value_text,
                    "default": r.default_text,
                    "effective_value": r.effective_value.clone().unwrap_or(Value::Null),
                    "label": r.label,
                    "section": r.section,
                    "applicable": r.applicable,
                    "visible": r.visible,
                    "inherits_enemy_preset": r.inherits_enemy_preset,
                })
            })
            .collect();
        return format.format_json(&out);
    }

    match format {
        OutputFormat::Auto | OutputFormat::Csv => {
            let mut csv =
                CsvBuilder::new(&["key", "value", "default", "label", "section", "applicable"]);
            for r in &rows {
                csv.row([
                    r.key.as_str(),
                    r.value_text.as_str(),
                    r.default_text.as_str(),
                    r.label.as_str(),
                    r.section.as_str(),
                    r.applicable.as_str(),
                ]);
            }
            Ok(csv.finish())
        }
        OutputFormat::Text => {
            let mut out = String::new();
            for r in &rows {
                let shown = if r.value_text.is_empty() {
                    if r.default_text.is_empty() {
                        "-".to_string()
                    } else {
                        format!("(default={})", r.default_text)
                    }
                } else {
                    r.value_text.clone()
                };
                let _ = writeln!(
                    out,
                    "{} = {shown} [{}] ({}) {}",
                    r.key, r.section, r.applicable, r.label
                );
            }
            Ok(out)
        }
        OutputFormat::JsonPretty | OutputFormat::JsonCompact => unreachable!(),
    }
}

pub fn config_get(
    build_source: &str,
    key: &str,
    resolve_opts: &ResolveOptions,
    format: OutputFormat,
) -> Result<String, CliFailure> {
    let rt = RuntimeData::load(resolve_opts, None).ok();
    let session = BuildDoc::load_readonly(build_source, rt.as_ref())?;
    let val = session
        .state
        .params
        .config_inputs
        .get(key)
        .cloned()
        .or_else(|| {
            (key == "enemyIsBoss")
                .then(|| session.state.params.enemy_tier.clone().map(Value::String))
                .flatten()
        });
    let meta = rt
        .as_ref()
        .map(|r| &*r.game)
        .and_then(|g| web_data::config_options_json(g).ok())
        .or_else(|| {
            RuntimeData::load_game_only(resolve_opts)
                .ok()
                .and_then(|g| web_data::config_options_json(&g).ok())
        })
        .and_then(|raw| serde_json::from_str::<Vec<Value>>(&raw).ok())
        .and_then(|arr| {
            arr.into_iter()
                .find(|o| o.get("var").and_then(Value::as_str) == Some(key))
        });
    let resolved_default = meta
        .as_ref()
        .and_then(pobr_build::planner::config::config_option_from_value)
        .and_then(|spec| pobr_build::planner::config::config_default_value(&spec));

    if format.is_json() {
        return format.format_json(&json!({
            "key": key,
            "set": val.is_some(),
            "value": val.unwrap_or(Value::Null),
            "default": resolved_default.unwrap_or(Value::Null),
            "label": meta.as_ref().and_then(|m| m.get("label")).cloned().unwrap_or(Value::Null),
            "section": meta.as_ref().and_then(|m| m.get("section")).cloned().unwrap_or(Value::Null),
        }));
    }

    let val_str = format_config_val(val.as_ref());
    let def_str = format_config_val(resolved_default.as_ref());
    let label = meta
        .as_ref()
        .and_then(|m| m.get("label"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let kv = vec![
        ("key", key.to_string()),
        ("set", val.is_some().to_string()),
        ("value", val_str),
        ("default", def_str),
        ("label", label.to_string()),
    ];
    match format {
        OutputFormat::Csv => Ok(render_kv_csv(kv)),
        OutputFormat::Auto | OutputFormat::Text => Ok(render_kv_text(kv)),
        OutputFormat::JsonPretty | OutputFormat::JsonCompact => unreachable!(),
    }
}

pub struct ConfigSetOpts {
    pub build_source: String,
    pub key: String,
    pub value: String,
    pub value_type: Option<String>,
    pub out: Option<PathBuf>,
    pub dry_run: bool,
    pub resolve_opts: ResolveOptions,
}

pub fn config_set(
    opts: &ConfigSetOpts,
    format: OutputFormat,
    is_tty: bool,
) -> Result<String, CliFailure> {
    let trimmed_key = opts.key.trim();
    if trimmed_key.is_empty() {
        return Err(CliFailure::bad_request("config key must not be empty"));
    }

    let mut doc = BuildDoc::open_editable(&opts.build_source)?;
    if trimmed_key == "enemyIsBoss" {
        let lower = opts.value.trim().to_ascii_lowercase();
        if !matches!(lower.as_str(), "none" | "boss" | "pinnacle" | "uber") {
            return Err(CliFailure::bad_request(format!(
                "invalid enemyIsBoss value {:?}; expected none, boss, pinnacle, or uber",
                opts.value
            )));
        }
        let params = &mut doc.session_mut()?.state.params;
        params.config_inputs.remove("enemyIsBoss");
        params.enemy_tier = Some(lower.clone());
        return finish_mutation(
            &doc,
            "config-set",
            Some(format!("enemyIsBoss={lower:?}")),
            opts.out.as_deref(),
            opts.dry_run,
            format,
            is_tty,
        );
    }

    if trimmed_key == "customMods" {
        let params = &mut doc.session_mut()?.state.params;
        if params.custom_modifier_blocks.is_some() {
            return Err(CliFailure::bad_request(
                "build uses custom_modifier_blocks; use `pobr config custom-mods` instead of setting `customMods`",
            ));
        }
        params.config_inputs.remove("customMods");
        let lines: Vec<String> = opts
            .value
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(str::to_string)
            .collect();
        params.extra_modifiers = (!lines.is_empty()).then_some(lines);
        return finish_mutation(
            &doc,
            "config-set",
            Some(format!("customMods={:?}", opts.value)),
            opts.out.as_deref(),
            opts.dry_run,
            format,
            is_tty,
        );
    }

    // Validate against config_options metadata when game data is available.
    let explicit_data =
        opts.resolve_opts.data_dir.is_some() || opts.resolve_opts.data_pack.is_some();
    let game = match RuntimeData::load_game_only(&opts.resolve_opts) {
        Ok(g) => Some(g),
        Err(err) if explicit_data => return Err(err),
        Err(_) => None,
    };

    let parsed = if pobr_build::planner::config::ENEMY_PRESET_PARAMETERS.contains(&trimmed_key) {
        parse_config_value(&opts.value, opts.value_type.as_deref().or(Some("number")))?
    } else if let Some(game) = &game {
        let opts_raw = web_data::config_options_json(game)?;
        let catalog_opts: Vec<Value> = serde_json::from_str(&opts_raw)?;
        let spec = catalog_opts
            .iter()
            .filter_map(pobr_build::planner::config::config_option_from_value)
            .find(|o| o.var == trimmed_key)
            .ok_or_else(|| {
                CliFailure::bad_request(format!(
                    "unknown config key {trimmed_key:?}; run `pobr config list` to see valid keys"
                ))
            })?;
        match spec.input_type.as_str() {
            "check" => {
                parse_config_value(&opts.value, opts.value_type.as_deref().or(Some("bool")))?
            }
            "count" | "count_allow_zero" | "countAllowZero" | "integer" | "float" | "number" => {
                parse_config_value(&opts.value, opts.value_type.as_deref().or(Some("number")))?
            }
            "list" if !spec.list_options.is_empty() => {
                let raw_trimmed = opts.value.trim();
                let candidate = parse_config_value(&opts.value, opts.value_type.as_deref())?;
                let matched = spec.list_options.iter().find(|opt| {
                    opt.value == candidate
                        || opt
                            .value
                            .as_str()
                            .is_some_and(|s| s.eq_ignore_ascii_case(raw_trimmed))
                        || opt.number.is_some_and(|n| {
                            candidate.as_f64().is_some_and(|c| (n - c).abs() < 1e-9)
                        })
                        || (!opt.label.is_empty() && opt.label.eq_ignore_ascii_case(raw_trimmed))
                });
                match matched {
                    Some(opt) => match opt.number.filter(|n| n.is_finite()) {
                        Some(num)
                            if num.fract() == 0.0
                                && num >= i64::MIN as f64
                                && num <= i64::MAX as f64 =>
                        {
                            json!(num as i64)
                        }
                        Some(num) => json!(num),
                        None => opt.value.clone(),
                    },
                    None => {
                        let allowed: Vec<String> = spec
                            .list_options
                            .iter()
                            .map(|o| format_config_val(Some(&o.value)))
                            .collect();
                        return Err(CliFailure::bad_request(format!(
                            "invalid value {:?} for list config {trimmed_key:?}; allowed: {}",
                            opts.value,
                            allowed.join(", ")
                        )));
                    }
                }
            }
            _ => parse_config_value(&opts.value, opts.value_type.as_deref())?,
        }
    } else {
        parse_config_value(&opts.value, opts.value_type.as_deref())?
    };

    doc.session_mut()?
        .state
        .params
        .config_inputs
        .insert(trimmed_key.to_string(), parsed.clone());
    finish_mutation(
        &doc,
        "config-set",
        Some(format!("{trimmed_key}={parsed}")),
        opts.out.as_deref(),
        opts.dry_run,
        format,
        is_tty,
    )
}

pub fn config_unset(
    build_source: &str,
    key: &str,
    out: Option<&std::path::Path>,
    dry_run: bool,
    format: OutputFormat,
    is_tty: bool,
) -> Result<String, CliFailure> {
    let mut doc = BuildDoc::open_editable(build_source)?;
    let params = &mut doc.session_mut()?.state.params;
    let mut removed = params.config_inputs.remove(key).is_some();
    if key == "enemyIsBoss" && params.enemy_tier.take().is_some() {
        removed = true;
    }
    if !removed {
        return Err(CliFailure::bad_request(format!(
            "config key {key:?} is not set on this build"
        )));
    }
    finish_mutation(
        &doc,
        "config-unset",
        Some(format!("unset {key}")),
        out,
        dry_run,
        format,
        is_tty,
    )
}

// ---------------------------------------------------------------------------
// 2. `pobr config custom-mod list|add|remove|clear`
// ---------------------------------------------------------------------------

pub enum CustomModOp {
    List,
    Add {
        text: String,
        title: Option<String>,
        disabled: bool,
    },
    Remove {
        index: usize,
    },
    Clear,
}

pub struct CustomModOpts {
    pub build_source: String,
    pub op: CustomModOp,
    pub out: Option<PathBuf>,
    pub dry_run: bool,
    pub resolve_opts: ResolveOptions,
}

pub fn config_custom_mod(
    opts: &CustomModOpts,
    format: OutputFormat,
    is_tty: bool,
) -> Result<String, CliFailure> {
    match &opts.op {
        CustomModOp::List => {
            let rt = RuntimeData::load(&opts.resolve_opts, None).ok();
            let session = BuildDoc::load_readonly(&opts.build_source, rt.as_ref())?;
            let blocks = session
                .state
                .params
                .custom_modifier_blocks
                .clone()
                .unwrap_or_else(|| {
                    let extra = session
                        .state
                        .params
                        .extra_modifiers
                        .as_deref()
                        .unwrap_or(&[]);
                    if extra.is_empty() {
                        Vec::new()
                    } else {
                        vec![CustomModifierBlock {
                            title: "Default".to_string(),
                            enabled: true,
                            text: extra.join("\n"),
                        }]
                    }
                });
            if format.is_json() {
                return format.format_json(&blocks);
            }
            match format {
                OutputFormat::Auto | OutputFormat::Csv => {
                    let mut csv = CsvBuilder::new(&["index", "title", "enabled", "lines"]);
                    for (i, b) in blocks.iter().enumerate() {
                        let idx_str = i.to_string();
                        let joined = b
                            .text
                            .lines()
                            .map(str::trim)
                            .filter(|l| !l.is_empty())
                            .collect::<Vec<_>>()
                            .join("; ");
                        csv.row([
                            idx_str.as_str(),
                            b.title.as_str(),
                            if b.enabled { "true" } else { "false" },
                            joined.as_str(),
                        ]);
                    }
                    Ok(csv.finish())
                }
                OutputFormat::Text => {
                    let mut s = String::new();
                    for (i, b) in blocks.iter().enumerate() {
                        let st = if b.enabled { "on" } else { "off" };
                        let _ = writeln!(
                            s,
                            "[{i}] {} ({st}): {}",
                            b.title,
                            b.text.replace('\n', " | ")
                        );
                    }
                    Ok(s)
                }
                OutputFormat::JsonPretty | OutputFormat::JsonCompact => unreachable!(),
            }
        }
        CustomModOp::Add {
            text,
            title,
            disabled,
        } => {
            let mut doc = BuildDoc::open_editable(&opts.build_source)?;
            let params = &mut doc.session_mut()?.state.params;
            let blocks = params.custom_modifier_blocks.get_or_insert_with(|| {
                let prev = params.extra_modifiers.take().unwrap_or_default();
                if prev.is_empty() {
                    Vec::new()
                } else {
                    vec![CustomModifierBlock {
                        title: "Default".to_string(),
                        enabled: true,
                        text: prev.join("\n"),
                    }]
                }
            });
            params.extra_modifiers = None;
            let block_title = title.clone().unwrap_or_else(|| "Custom".to_string());
            if let Some(existing) = blocks
                .iter_mut()
                .find(|b| title.is_some() && b.title == block_title)
            {
                if !existing.text.is_empty() && !existing.text.ends_with('\n') {
                    existing.text.push('\n');
                }
                existing.text.push_str(text);
            } else {
                blocks.push(CustomModifierBlock {
                    title: block_title.clone(),
                    enabled: !disabled,
                    text: text.clone(),
                });
            }
            finish_mutation(
                &doc,
                "custom-mod-add",
                Some(format!("added custom modifier block {block_title:?}")),
                opts.out.as_deref(),
                opts.dry_run,
                format,
                is_tty,
            )
        }
        CustomModOp::Remove { index } => {
            let mut doc = BuildDoc::open_editable(&opts.build_source)?;
            let params = &mut doc.session_mut()?.state.params;
            if params.custom_modifier_blocks.is_none()
                && params
                    .extra_modifiers
                    .as_ref()
                    .is_some_and(|e| !e.is_empty())
            {
                if *index != 0 {
                    return Err(CliFailure::bad_request(format!(
                        "custom modifier block index {index} out of range (count=1)"
                    )));
                }
                params.extra_modifiers = None;
                return finish_mutation(
                    &doc,
                    "custom-mod-remove",
                    Some("removed custom modifier block [0] \"Default\"".to_string()),
                    opts.out.as_deref(),
                    opts.dry_run,
                    format,
                    is_tty,
                );
            }
            let blocks = params
                .custom_modifier_blocks
                .as_mut()
                .ok_or_else(|| CliFailure::bad_request("build has no custom modifier blocks"))?;
            if *index >= blocks.len() {
                return Err(CliFailure::bad_request(format!(
                    "custom modifier block index {index} out of range (count={})",
                    blocks.len()
                )));
            }
            let removed = blocks.remove(*index);
            finish_mutation(
                &doc,
                "custom-mod-remove",
                Some(format!(
                    "removed custom modifier block [{index}] {:?}",
                    removed.title
                )),
                opts.out.as_deref(),
                opts.dry_run,
                format,
                is_tty,
            )
        }
        CustomModOp::Clear => {
            let mut doc = BuildDoc::open_editable(&opts.build_source)?;
            let params = &mut doc.session_mut()?.state.params;
            params.custom_modifier_blocks = Some(Vec::new());
            params.extra_modifiers = None;
            finish_mutation(
                &doc,
                "custom-mod-clear",
                Some("cleared all custom modifiers".to_string()),
                opts.out.as_deref(),
                opts.dry_run,
                format,
                is_tty,
            )
        }
    }
}

// ---------------------------------------------------------------------------
// 3. `pobr config party list|import|remove`
// ---------------------------------------------------------------------------

pub enum PartyOp {
    List,
    Import {
        code_or_file: String,
        name: Option<String>,
    },
    Remove {
        target: String,
    },
}

pub struct PartyOpts {
    pub build_source: String,
    pub op: PartyOp,
    pub out: Option<PathBuf>,
    pub dry_run: bool,
    pub resolve_opts: ResolveOptions,
}

pub fn config_party(
    opts: &PartyOpts,
    format: OutputFormat,
    is_tty: bool,
) -> Result<String, CliFailure> {
    match &opts.op {
        PartyOp::List => {
            let rt = RuntimeData::load(&opts.resolve_opts, None).ok();
            let session = BuildDoc::load_readonly(&opts.build_source, rt.as_ref())?;
            let party = session.state.params.party.unwrap_or_default();
            if format.is_json() {
                return format.format_json(&party);
            }
            match format {
                OutputFormat::Auto | OutputFormat::Csv => {
                    let mut csv = CsvBuilder::new(&["id", "name", "enabled", "blocks", "warnings"]);
                    for m in &party.members {
                        csv.row([
                            m.id.as_str(),
                            m.name.as_str(),
                            if m.enabled { "true" } else { "false" },
                            &m.blocks.len().to_string(),
                            &m.warnings.len().to_string(),
                        ]);
                    }
                    Ok(csv.finish())
                }
                OutputFormat::Text => {
                    let mut s = String::new();
                    for m in &party.members {
                        let st = if m.enabled { "on" } else { "off" };
                        let _ = writeln!(
                            s,
                            "[{}] {} ({st}, blocks={}, warnings={})",
                            m.id,
                            m.name,
                            m.blocks.len(),
                            m.warnings.len()
                        );
                    }
                    Ok(s)
                }
                OutputFormat::JsonPretty | OutputFormat::JsonCompact => unreachable!(),
            }
        }
        PartyOp::Import { code_or_file, name } => {
            let (raw, _) = read_source_input(code_or_file)?;
            let rt = RuntimeData::load(&opts.resolve_opts, None)?;
            let member_json = api::import_party_member_json(raw.trim(), &rt.data)?;
            let mut member: PartyMember = serde_json::from_str(&member_json)?;
            if let Some(custom_name) = name {
                member.name = custom_name.clone();
            }
            let mut doc = BuildDoc::open_editable(&opts.build_source)?;
            let party = doc
                .session_mut()?
                .state
                .params
                .party
                .get_or_insert_with(Party::default);
            // Ensure unique non-numeric member id that never collides with 0-based indices
            // or previously deleted members.
            if member.id.is_empty()
                || member.id.parse::<usize>().is_ok()
                || party.members.iter().any(|m| m.id == member.id)
            {
                let mut seq = 1usize;
                loop {
                    let candidate = format!("member-{seq}");
                    if !party.members.iter().any(|m| m.id == candidate) {
                        member.id = candidate;
                        break;
                    }
                    seq += 1;
                }
            }
            let detail = format!("imported party member [{}] {}", member.id, member.name);
            party.members.push(member);
            finish_mutation(
                &doc,
                "party-import",
                Some(detail),
                opts.out.as_deref(),
                opts.dry_run,
                format,
                is_tty,
            )
        }
        PartyOp::Remove { target } => {
            let mut doc = BuildDoc::open_editable(&opts.build_source)?;
            let party = doc
                .session_mut()?
                .state
                .params
                .party
                .as_mut()
                .ok_or_else(|| CliFailure::bad_request("build has no party members"))?;
            let pos = party
                .members
                .iter()
                .position(|m| m.id == target.trim() || m.name.eq_ignore_ascii_case(target.trim()))
                .or_else(|| {
                    target
                        .trim()
                        .parse::<usize>()
                        .ok()
                        .filter(|&i| i < party.members.len())
                })
                .ok_or_else(|| {
                    CliFailure::bad_request(format!("party member {target:?} not found"))
                })?;
            let removed = party.members.remove(pos);
            finish_mutation(
                &doc,
                "party-remove",
                Some(format!(
                    "removed party member [{}] {}",
                    removed.id, removed.name
                )),
                opts.out.as_deref(),
                opts.dry_run,
                format,
                is_tty,
            )
        }
    }
}
