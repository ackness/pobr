//! `pobr config` subcommands: `list`, `get`, `set`, `unset`, `custom-mod`, and `party`.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::PathBuf;

use pobr_build::api;
use pobr_build::api::web_data;
use pobr_build::party::{Party, PartyMember};
use pobr_data::build_config::CustomModifierBlock;
use pobr_gamedata::ResolveOptions;
use serde_json::{Value, json};

use crate::error::CliFailure;
use crate::output::{CsvBuilder, OutputFormat, render_kv_csv, render_kv_text};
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

pub fn config_list(
    build_source: Option<&str>,
    search: Option<&str>,
    limit: usize,
    only_set: bool,
    resolve_opts: &ResolveOptions,
    format: OutputFormat,
) -> Result<String, CliFailure> {
    let game = RuntimeData::load_game_only(resolve_opts)?;
    let opts_raw = web_data::config_options_json(&game)?;
    let catalog_opts: Vec<Value> = serde_json::from_str(&opts_raw)?;

    let current_inputs: BTreeMap<String, Value> = match build_source {
        Some(src) => {
            let session = BuildDoc::load_readonly(src, None)?;
            let mut map = session.state.params.config_inputs;
            if !map.contains_key("enemyIsBoss")
                && let Some(tier) = session.state.params.enemy_tier
            {
                map.insert("enemyIsBoss".to_string(), Value::String(tier));
            }
            map
        }
        None => BTreeMap::new(),
    };

    let mut seen = std::collections::BTreeSet::new();
    let mut rows: Vec<(String, String, String, String, String)> = Vec::new();

    for opt in &catalog_opts {
        let key = opt.get("var").and_then(Value::as_str).unwrap_or("");
        if key.is_empty() {
            continue;
        }
        seen.insert(key.to_string());
        let val = current_inputs.get(key);
        if only_set && val.is_none() {
            continue;
        }
        let default = format_config_val(opt.get("default"));
        let label = opt.get("label").and_then(Value::as_str).unwrap_or("");
        let section = opt.get("section").and_then(Value::as_str).unwrap_or("");
        let val_str = format_config_val(val);
        if matches_search(search, &[key, label, section, &val_str]) {
            rows.push((
                key.to_string(),
                val_str,
                default,
                label.to_string(),
                section.to_string(),
            ));
        }
    }

    // Include any custom/imported config keys set on the build that are not in the catalog.
    for (key, val) in &current_inputs {
        if seen.contains(key) {
            continue;
        }
        let val_str = format_config_val(Some(val));
        if matches_search(search, &[key, &val_str, "Custom"]) {
            rows.push((
                key.clone(),
                val_str,
                String::new(),
                String::new(),
                "Custom".to_string(),
            ));
        }
    }

    rows = apply_limit(rows, limit);

    if format.is_json() {
        let out: Vec<Value> = rows
            .iter()
            .map(|(k, v, d, l, s)| {
                json!({
                    "key": k,
                    "value": current_inputs.get(k).cloned().unwrap_or(Value::Null),
                    "value_text": v,
                    "default": d,
                    "label": l,
                    "section": s,
                })
            })
            .collect();
        return format.format_json(&out);
    }

    match format {
        OutputFormat::Auto | OutputFormat::Csv => {
            let mut csv = CsvBuilder::new(&["key", "value", "default", "label", "section"]);
            for (k, v, d, l, s) in &rows {
                csv.row([k.as_str(), v.as_str(), d.as_str(), l.as_str(), s.as_str()]);
            }
            Ok(csv.finish())
        }
        OutputFormat::Text => {
            let mut out = String::new();
            for (k, v, d, l, s) in &rows {
                let shown = if v.is_empty() {
                    if d.is_empty() {
                        "-".to_string()
                    } else {
                        format!("(default={d})")
                    }
                } else {
                    v.clone()
                };
                let _ = writeln!(out, "{k} = {shown} [{s}] {l}");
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
    let session = BuildDoc::load_readonly(build_source, None)?;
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
    let meta = RuntimeData::load_game_only(resolve_opts)
        .ok()
        .and_then(|g| web_data::config_options_json(&g).ok())
        .and_then(|raw| serde_json::from_str::<Vec<Value>>(&raw).ok())
        .and_then(|arr| {
            arr.into_iter()
                .find(|o| o.get("var").and_then(Value::as_str) == Some(key))
        });

    if format.is_json() {
        return format.format_json(&json!({
            "key": key,
            "set": val.is_some(),
            "value": val.unwrap_or(Value::Null),
            "default": meta.as_ref().and_then(|m| m.get("default")).cloned().unwrap_or(Value::Null),
            "label": meta.as_ref().and_then(|m| m.get("label")).cloned().unwrap_or(Value::Null),
            "section": meta.as_ref().and_then(|m| m.get("section")).cloned().unwrap_or(Value::Null),
        }));
    }

    let val_str = format_config_val(val.as_ref());
    let def_str = format_config_val(meta.as_ref().and_then(|m| m.get("default")));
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
    let parsed = parse_config_value(&opts.value, opts.value_type.as_deref())?;
    let mut doc = BuildDoc::open_editable(&opts.build_source)?;
    let params = &mut doc.session_mut()?.state.params;
    if trimmed_key == "enemyIsBoss"
        && let Value::String(s) = &parsed
        && matches!(
            s.to_ascii_lowercase().as_str(),
            "none" | "boss" | "pinnacle" | "uber"
        )
    {
        params.config_inputs.remove("enemyIsBoss");
        params.enemy_tier = Some(s.to_ascii_lowercase());
    } else {
        params
            .config_inputs
            .insert(trimmed_key.to_string(), parsed.clone());
    }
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
}

pub fn config_custom_mod(
    opts: &CustomModOpts,
    format: OutputFormat,
    is_tty: bool,
) -> Result<String, CliFailure> {
    match &opts.op {
        CustomModOp::List => {
            let session = BuildDoc::load_readonly(&opts.build_source, None)?;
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
            let blocks = doc
                .session_mut()?
                .state
                .params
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
            let session = BuildDoc::load_readonly(&opts.build_source, None)?;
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
            // Ensure unique member id.
            let next_id = (party.members.len() + 1).to_string();
            if member.id.is_empty() || party.members.iter().any(|m| m.id == member.id) {
                member.id = next_id;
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
