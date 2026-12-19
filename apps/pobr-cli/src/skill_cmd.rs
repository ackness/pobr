//! `pobr skill` subcommands: `list`, `add-group`, `remove-group`,
//! `toggle-group`, `set-main`, `gem` (`add`, `edit`, `remove`), and `compatible`.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::PathBuf;
use std::rc::Rc;

use pobr_build::api::item_ops;
use pobr_build::api::web_data;
use pobr_gamedata::ResolveOptions;
use serde_json::{Value, json};

use crate::error::CliFailure;
use crate::output::{CsvBuilder, OutputFormat};
use crate::runtime::{BuildDoc, RuntimeData, finish_mutation};
use crate::session::{SavedGem, SavedSocketGroup};

fn gem_entry_matches_exact(entry: &Value, needle: &str) -> bool {
    ["skill_id", "name", "name_zh_cn", "name_zh_tw"]
        .into_iter()
        .any(|k| {
            entry
                .get(k)
                .and_then(Value::as_str)
                .is_some_and(|v| v.to_ascii_lowercase() == needle)
        })
}

fn gem_entry_is_support(entry: &Value, rt: &RuntimeData) -> bool {
    if let Some(flag) = entry.get("is_support").and_then(Value::as_bool) {
        return flag;
    }
    entry
        .get("skill_id")
        .and_then(Value::as_str)
        .and_then(|id| rt.data.granted_effects.get(id))
        .is_some_and(|e| e.is_support)
}

fn gem_entry_is_unique_only(entry: &Value) -> bool {
    entry
        .get("is_unique_only")
        .and_then(Value::as_bool)
        .unwrap_or(false)
}

fn gem_entry_matches_family_tier(entry: &Value, needle: &str) -> bool {
    const ROMAN_TIERS: &[&str] = &[" i", " ii", " iii", " iv", " v", " vi"];
    ["name", "name_zh_cn", "name_zh_tw"].into_iter().any(|k| {
        let Some(val) = entry.get(k).and_then(Value::as_str) else {
            return false;
        };
        let lower = val.to_ascii_lowercase();
        lower == needle
            || lower
                .strip_prefix(needle)
                .is_some_and(|suffix| ROMAN_TIERS.contains(&suffix))
    })
}

/// Resolves a gem name or `skill_id` to `(skill_id, display_name)`, preferring exact `skill_id`
/// and non-unique-only gems before falling back to unique-only gems or unique substring hits.
pub(crate) fn resolve_gem_skill_id(
    name_or_id: &str,
    rt: &RuntimeData,
) -> Result<(String, Option<String>), CliFailure> {
    let trimmed = name_or_id.trim();
    if trimmed.is_empty() {
        return Err(CliFailure::bad_request(
            "gem name or skill_id must not be empty",
        ));
    }
    if let Some(def) = rt.data.granted_effects.get(trimmed) {
        return Ok((trimmed.to_string(), def.displayed_name.clone()));
    }
    let raw =
        web_data::localized_gem_catalog_json(&rt.game, &rt.data, &mut rt.web_cache.borrow_mut())?;
    let entries: Vec<Value> = serde_json::from_str(&raw)?;
    let needle = trimmed.to_ascii_lowercase();

    // 1. Exact `skill_id` match (case-insensitive).
    if let Some(entry) = entries.iter().find(|e| {
        e.get("skill_id")
            .and_then(Value::as_str)
            .is_some_and(|id| id.to_ascii_lowercase() == needle)
    }) && let Some(id) = entry.get("skill_id").and_then(Value::as_str)
    {
        let display = entry
            .get("name")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        return Ok((id.to_string(), display));
    }

    // 2. Exact name match: prefer regular (non-unique-only) gems first.
    let exact_regular: Vec<&Value> = entries
        .iter()
        .filter(|e| !gem_entry_is_unique_only(e) && gem_entry_matches_exact(e, &needle))
        .collect();
    if exact_regular.len() == 1 {
        let entry = exact_regular[0];
        let id = entry["skill_id"].as_str().unwrap_or(trimmed).to_string();
        let display = entry
            .get("name")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        return Ok((id, display));
    }
    if exact_regular.len() > 1 {
        let preview: Vec<&str> = exact_regular
            .iter()
            .take(6)
            .filter_map(|e| e.get("skill_id").and_then(Value::as_str))
            .collect();
        return Err(CliFailure::bad_request(format!(
            "ambiguous gem {name_or_id:?}; specify exact skill_id: {}",
            preview.join(", ")
        )));
    }

    // 3. Exact match on unique-only gems if no regular gem matched.
    let exact_unique: Vec<&Value> = entries
        .iter()
        .filter(|e| gem_entry_is_unique_only(e) && gem_entry_matches_exact(e, &needle))
        .collect();
    if exact_unique.len() == 1 {
        let entry = exact_unique[0];
        let id = entry["skill_id"].as_str().unwrap_or(trimmed).to_string();
        let display = entry
            .get("name")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        return Ok((id, display));
    }

    // 4. Fallback: unique substring match on regular English/Chinese name.
    let partials: Vec<(&str, Option<&str>)> = entries
        .iter()
        .filter(|e| {
            !gem_entry_is_unique_only(e)
                && ["name", "name_zh_cn", "name_zh_tw"].into_iter().any(|k| {
                    e.get(k)
                        .and_then(Value::as_str)
                        .is_some_and(|v| v.to_ascii_lowercase().contains(&needle))
                })
        })
        .filter_map(|e| {
            let id = e.get("skill_id").and_then(Value::as_str)?;
            let name = e
                .get("name")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty());
            Some((id, name))
        })
        .collect();
    if partials.len() == 1 {
        return Ok((partials[0].0.to_string(), partials[0].1.map(str::to_string)));
    }
    if partials.len() > 1 {
        let preview: Vec<&str> = partials.into_iter().take(6).map(|(id, _)| id).collect();
        return Err(CliFailure::bad_request(format!(
            "ambiguous gem {name_or_id:?}; matches: {}",
            preview.join(", ")
        )));
    }
    Err(CliFailure::bad_request(format!(
        "unknown gem {name_or_id:?}; run `pobr catalog gems --search <query>` to find valid IDs"
    )))
}

/// Resolves a gem name or `skill_id` to one or more matching `skill_id`s
/// (exact `skill_id` returns that ID; base family names like `"Pin"` or `"Brutality"` expand to
/// their Roman-numeral tiers `I`/`II`/`III` without matching unrelated active skills).
pub(crate) fn resolve_gem_skill_ids(
    name_or_id: &str,
    support_only: bool,
    rt: &RuntimeData,
) -> Result<Vec<String>, CliFailure> {
    let trimmed = name_or_id.trim();
    if trimmed.is_empty() {
        return Err(CliFailure::bad_request(
            "gem name or skill_id must not be empty",
        ));
    }
    if let Some(def) = rt.data.granted_effects.get(trimmed) {
        if support_only && !def.is_support {
            return Err(CliFailure::bad_request(format!(
                "{name_or_id:?} ({trimmed}) is an active skill, not a support gem"
            )));
        }
        return Ok(vec![trimmed.to_string()]);
    }
    let raw =
        web_data::localized_gem_catalog_json(&rt.game, &rt.data, &mut rt.web_cache.borrow_mut())?;
    let entries: Vec<Value> = serde_json::from_str(&raw)?;
    let needle = trimmed.to_ascii_lowercase();

    let eligible = |e: &&Value| !support_only || gem_entry_is_support(e, rt);

    // 1. Exact skill_id match (case-insensitive).
    if let Some(id) = entries
        .iter()
        .filter(eligible)
        .find(|e| {
            e.get("skill_id")
                .and_then(Value::as_str)
                .is_some_and(|id| id.to_ascii_lowercase() == needle)
        })
        .and_then(|e| e.get("skill_id").and_then(Value::as_str))
    {
        return Ok(vec![id.to_string()]);
    }

    // 2. Exact name or Roman-numeral tier family match (prefer non-unique-only).
    let family_regular: Vec<String> = entries
        .iter()
        .filter(eligible)
        .filter(|e| !gem_entry_is_unique_only(e) && gem_entry_matches_family_tier(e, &needle))
        .filter_map(|e| {
            e.get("skill_id")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .collect();
    if !family_regular.is_empty() {
        return Ok(family_regular);
    }

    let exact_unique: Vec<String> = entries
        .iter()
        .filter(eligible)
        .filter(|e| gem_entry_is_unique_only(e) && gem_entry_matches_exact(e, &needle))
        .filter_map(|e| {
            e.get("skill_id")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .collect();
    if !exact_unique.is_empty() {
        return Ok(exact_unique);
    }

    // 3. Substring fallback on regular entries within the allowed kind.
    let matches: Vec<String> = entries
        .iter()
        .filter(eligible)
        .filter(|e| {
            !gem_entry_is_unique_only(e)
                && ["name", "name_zh_cn", "name_zh_tw"].into_iter().any(|k| {
                    e.get(k)
                        .and_then(Value::as_str)
                        .is_some_and(|v| v.to_ascii_lowercase().contains(&needle))
                })
        })
        .filter_map(|e| {
            e.get("skill_id")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .collect();
    if matches.is_empty() {
        let kind_label = if support_only { "support gem" } else { "gem" };
        return Err(CliFailure::bad_request(format!(
            "unknown {kind_label} {name_or_id:?}; run `pobr catalog gems --search <query>` to find valid IDs"
        )));
    }
    Ok(matches)
}

fn default_gem(
    skill_id: String,
    name_spec: Option<String>,
    level: u32,
    quality: u32,
    enabled: bool,
    corrupted: bool,
) -> SavedGem {
    SavedGem {
        enabled,
        count: None,
        enable_global_1: None,
        enable_global_2: None,
        skill_id,
        level,
        quality,
        stat_set_index: None,
        stat_set_indexes: BTreeMap::new(),
        name_spec,
        corrupted,
        minion: None,
        minion_skill: None,
    }
}

fn format_gems_cell(group: &SavedSocketGroup, rt: Option<&RuntimeData>) -> String {
    group
        .gems
        .iter()
        .map(|g| {
            let label = g
                .name_spec
                .as_deref()
                .filter(|s| !s.is_empty())
                .or_else(|| {
                    rt.and_then(|r| r.data.granted_effects.get(&g.skill_id))
                        .and_then(|d| d.displayed_name.as_deref())
                        .filter(|s| !s.is_empty())
                })
                .or_else(|| (!g.skill_id.is_empty()).then_some(g.skill_id.as_str()))
                .unwrap_or("<unresolved>");
            let dis = if g.enabled { "" } else { " [off]" };
            format!("{label}({}/{}){dis}", g.level, g.quality)
        })
        .collect::<Vec<_>>()
        .join(" + ")
}

// ---------------------------------------------------------------------------
// 1. `pobr skill list`
// ---------------------------------------------------------------------------

pub fn skill_list(
    build_source: &str,
    resolve_opts: &ResolveOptions,
    lang: Option<&str>,
    format: OutputFormat,
) -> Result<String, CliFailure> {
    let rt = RuntimeData::load(resolve_opts, lang).ok();
    let session = BuildDoc::load_readonly(build_source, rt.as_ref())?;
    let main_group = session.state.params.main_socket_group;

    if format.is_json() {
        return format.format_json(&json!({
            "main_socket_group": main_group,
            "socket_groups": session.state.socket_groups,
        }));
    }

    match format {
        OutputFormat::Auto | OutputFormat::Csv => {
            let mut csv = CsvBuilder::new(&["group", "slot", "enabled", "main", "gems"]);
            for (idx, group) in session.state.socket_groups.iter().enumerate() {
                let idx_str = idx.to_string();
                let gems = format_gems_cell(group, rt.as_ref());
                csv.row([
                    idx_str.as_str(),
                    group.slot.as_deref().unwrap_or(""),
                    if group.enabled { "true" } else { "false" },
                    if main_group == Some(idx) {
                        "true"
                    } else {
                        "false"
                    },
                    gems.as_str(),
                ]);
            }
            Ok(csv.finish())
        }
        OutputFormat::Text => {
            let mut s = String::new();
            for (idx, group) in session.state.socket_groups.iter().enumerate() {
                let mark = if main_group == Some(idx) { "*" } else { " " };
                let dis = if group.enabled { "" } else { " [disabled]" };
                let slot = group
                    .slot
                    .as_deref()
                    .map(|sl| format!(" ({sl})"))
                    .unwrap_or_default();
                let _ = writeln!(
                    s,
                    "{mark}[{idx}]{slot} {}{dis}",
                    format_gems_cell(group, rt.as_ref())
                );
            }
            Ok(s)
        }
        OutputFormat::JsonPretty | OutputFormat::JsonCompact => unreachable!(),
    }
}

// ---------------------------------------------------------------------------
// 2. `add-group`, `remove-group`, `toggle-group`, `set-main`
// ---------------------------------------------------------------------------

pub struct AddGroupOpts {
    pub build_source: String,
    pub slot: Option<String>,
    pub weapon_set: Option<u8>,
    pub disabled: bool,
    pub full_dps: bool,
    pub gems: Vec<String>,
    pub level: u32,
    pub quality: u32,
    pub out: Option<PathBuf>,
    pub dry_run: bool,
    pub resolve_opts: ResolveOptions,
    pub lang: Option<String>,
}

pub fn skill_add_group(
    opts: &AddGroupOpts,
    format: OutputFormat,
    is_tty: bool,
) -> Result<String, CliFailure> {
    if let Some(ws) = opts.weapon_set
        && !matches!(ws, 1..=3)
    {
        return Err(CliFailure::bad_request(format!(
            "--weapon-set must be 1, 2, or 3, got {ws}"
        )));
    }
    let mut gems = Vec::with_capacity(opts.gems.len());
    if !opts.gems.is_empty() {
        if opts.level == 0 {
            return Err(CliFailure::bad_request("gem level must be >= 1"));
        }
        let rt = RuntimeData::load(&opts.resolve_opts, opts.lang.as_deref())?;
        for name in &opts.gems {
            let (skill_id, display_name) = resolve_gem_skill_id(name, &rt)?;
            gems.push(default_gem(
                skill_id,
                display_name,
                opts.level,
                opts.quality,
                true,
                false,
            ));
        }
    }
    let mut doc = BuildDoc::open_editable(&opts.build_source)?;
    let groups = &mut doc.session_mut()?.state.socket_groups;
    let idx = groups.len();
    groups.push(SavedSocketGroup {
        full_dps_enabled: None,
        include_in_full_dps: opts.full_dps.then_some(true),
        group_count: None,
        weapon_set: opts.weapon_set,
        weapon_set_mask: None,
        slot: opts.slot.clone(),
        enabled: !opts.disabled,
        main_active_skill: None,
        source: None,
        gems,
    });
    finish_mutation(
        &doc,
        "skill-add-group",
        Some(format!("added socket group {idx}")),
        opts.out.as_deref(),
        opts.dry_run,
        format,
        is_tty,
    )
}

pub fn skill_remove_group(
    build_source: &str,
    group_index: usize,
    out: Option<&std::path::Path>,
    dry_run: bool,
    format: OutputFormat,
    is_tty: bool,
) -> Result<String, CliFailure> {
    let mut doc = BuildDoc::open_editable(build_source)?;
    let session = doc.session_mut()?;
    if group_index >= session.state.socket_groups.len() {
        return Err(CliFailure::bad_request(format!(
            "socket group index {group_index} out of range (count={})",
            session.state.socket_groups.len()
        )));
    }
    session.state.socket_groups.remove(group_index);
    if let Some(main) = session.state.params.main_socket_group {
        if main == group_index {
            session.state.params.main_socket_group =
                (!session.state.socket_groups.is_empty()).then_some(0);
        } else if main > group_index {
            session.state.params.main_socket_group = Some(main - 1);
        }
    }
    finish_mutation(
        &doc,
        "skill-remove-group",
        Some(format!("removed socket group {group_index}")),
        out,
        dry_run,
        format,
        is_tty,
    )
}

pub struct ToggleGroupOpts {
    pub build_source: String,
    pub group_index: usize,
    pub enabled: Option<bool>,
    pub full_dps: Option<bool>,
    pub out: Option<PathBuf>,
    pub dry_run: bool,
}

pub fn skill_toggle_group(
    opts: &ToggleGroupOpts,
    format: OutputFormat,
    is_tty: bool,
) -> Result<String, CliFailure> {
    let mut doc = BuildDoc::open_editable(&opts.build_source)?;
    let groups = &mut doc.session_mut()?.state.socket_groups;
    let group_count = groups.len();
    let group = groups.get_mut(opts.group_index).ok_or_else(|| {
        CliFailure::bad_request(format!(
            "socket group index {} out of range (count={group_count})",
            opts.group_index
        ))
    })?;
    if let Some(f) = opts.full_dps {
        group.include_in_full_dps = Some(f);
        if let Some(e) = opts.enabled {
            group.enabled = e;
        }
    } else {
        group.enabled = opts.enabled.unwrap_or(!group.enabled);
    }
    let detail = format!(
        "group {} enabled={} full_dps={}",
        opts.group_index,
        group.enabled,
        group.include_in_full_dps.unwrap_or(false)
    );
    finish_mutation(
        &doc,
        "skill-toggle-group",
        Some(detail),
        opts.out.as_deref(),
        opts.dry_run,
        format,
        is_tty,
    )
}

pub fn skill_set_main(
    build_source: &str,
    group_index: usize,
    part: Option<usize>,
    out: Option<&std::path::Path>,
    dry_run: bool,
    format: OutputFormat,
    is_tty: bool,
) -> Result<String, CliFailure> {
    if part == Some(0) {
        return Err(CliFailure::bad_request("--part must be >= 1"));
    }
    let mut doc = BuildDoc::open_editable(build_source)?;
    let session = doc.session_mut()?;
    if group_index >= session.state.socket_groups.len() {
        return Err(CliFailure::bad_request(format!(
            "socket group index {group_index} out of range (count={})",
            session.state.socket_groups.len()
        )));
    }
    session.state.params.main_socket_group = Some(group_index);
    if let Some(p) = part {
        session.state.socket_groups[group_index].main_active_skill = Some(p);
    }
    finish_mutation(
        &doc,
        "skill-set-main",
        Some(format!("main_socket_group={group_index}")),
        out,
        dry_run,
        format,
        is_tty,
    )
}

// ---------------------------------------------------------------------------
// 3. `pobr skill gem add|edit|remove`
// ---------------------------------------------------------------------------

pub struct GemAddOpts {
    pub build_source: String,
    pub group: usize,
    pub name: String,
    pub level: u32,
    pub quality: u32,
    pub enabled: bool,
    pub corrupted: bool,
    pub out: Option<PathBuf>,
    pub dry_run: bool,
    pub resolve_opts: ResolveOptions,
    pub lang: Option<String>,
}

pub fn skill_gem_add(
    opts: &GemAddOpts,
    format: OutputFormat,
    is_tty: bool,
) -> Result<String, CliFailure> {
    if opts.level == 0 {
        return Err(CliFailure::bad_request("gem --level must be >= 1"));
    }
    let rt = RuntimeData::load(&opts.resolve_opts, opts.lang.as_deref())?;
    let (skill_id, display_name) = resolve_gem_skill_id(&opts.name, &rt)?;
    let mut doc = BuildDoc::open_editable(&opts.build_source)?;
    let groups = &mut doc.session_mut()?.state.socket_groups;
    let group_count = groups.len();
    let group = groups.get_mut(opts.group).ok_or_else(|| {
        CliFailure::bad_request(format!(
            "socket group index {} out of range (count={group_count})",
            opts.group
        ))
    })?;
    group.gems.push(default_gem(
        skill_id.clone(),
        display_name,
        opts.level,
        opts.quality,
        opts.enabled,
        opts.corrupted,
    ));
    let gem_idx = group.gems.len() - 1;
    finish_mutation(
        &doc,
        "skill-gem-add",
        Some(format!(
            "added {skill_id} ({}/{}) at group {} index {gem_idx}",
            opts.level, opts.quality, opts.group
        )),
        opts.out.as_deref(),
        opts.dry_run,
        format,
        is_tty,
    )
}

pub struct GemEditOpts {
    pub build_source: String,
    pub group: usize,
    pub index: usize,
    pub name: Option<String>,
    pub level: Option<u32>,
    pub quality: Option<u32>,
    pub enabled: Option<bool>,
    pub corrupted: Option<bool>,
    pub count: Option<f64>,
    pub out: Option<PathBuf>,
    pub dry_run: bool,
    pub resolve_opts: ResolveOptions,
    pub lang: Option<String>,
}

pub fn skill_gem_edit(
    opts: &GemEditOpts,
    format: OutputFormat,
    is_tty: bool,
) -> Result<String, CliFailure> {
    let resolved = match &opts.name {
        Some(n) => {
            let rt = RuntimeData::load(&opts.resolve_opts, opts.lang.as_deref())?;
            Some(resolve_gem_skill_id(n, &rt)?)
        }
        None => None,
    };
    let mut doc = BuildDoc::open_editable(&opts.build_source)?;
    let groups = &mut doc.session_mut()?.state.socket_groups;
    let group_count = groups.len();
    let group = groups.get_mut(opts.group).ok_or_else(|| {
        CliFailure::bad_request(format!(
            "socket group index {} out of range (count={group_count})",
            opts.group
        ))
    })?;
    let gem_count = group.gems.len();
    let gem = group.gems.get_mut(opts.index).ok_or_else(|| {
        CliFailure::bad_request(format!(
            "gem index {} out of range in group {} (count={gem_count})",
            opts.index, opts.group
        ))
    })?;
    if let Some((id, display_name)) = resolved {
        gem.skill_id = id;
        if display_name.is_some() {
            gem.name_spec = display_name;
        }
    }
    if let Some(lvl) = opts.level {
        if lvl == 0 {
            return Err(CliFailure::bad_request("gem --level must be >= 1"));
        }
        gem.level = lvl;
    }
    if let Some(q) = opts.quality {
        gem.quality = q;
    }
    if let Some(e) = opts.enabled {
        gem.enabled = e;
    }
    if let Some(c) = opts.corrupted {
        gem.corrupted = c;
    }
    if let Some(cnt) = opts.count {
        if !cnt.is_finite() || cnt < 0.0 {
            return Err(CliFailure::bad_request(
                "gem --count must be finite and >= 0",
            ));
        }
        gem.count = Some(cnt);
    }
    let detail = format!(
        "group {} gem {} -> {} ({}/{}, enabled={})",
        opts.group, opts.index, gem.skill_id, gem.level, gem.quality, gem.enabled
    );
    finish_mutation(
        &doc,
        "skill-gem-edit",
        Some(detail),
        opts.out.as_deref(),
        opts.dry_run,
        format,
        is_tty,
    )
}

pub fn skill_gem_remove(
    build_source: &str,
    group_idx: usize,
    gem_idx: usize,
    out: Option<&std::path::Path>,
    dry_run: bool,
    format: OutputFormat,
    is_tty: bool,
) -> Result<String, CliFailure> {
    let mut doc = BuildDoc::open_editable(build_source)?;
    let groups = &mut doc.session_mut()?.state.socket_groups;
    let group_count = groups.len();
    let group = groups.get_mut(group_idx).ok_or_else(|| {
        CliFailure::bad_request(format!(
            "socket group index {group_idx} out of range (count={group_count})"
        ))
    })?;
    if gem_idx >= group.gems.len() {
        return Err(CliFailure::bad_request(format!(
            "gem index {gem_idx} out of range in group {group_idx} (count={})",
            group.gems.len()
        )));
    }
    let removed = group.gems.remove(gem_idx);
    finish_mutation(
        &doc,
        "skill-gem-remove",
        Some(format!(
            "removed {} from group {group_idx}",
            removed.skill_id
        )),
        out,
        dry_run,
        format,
        is_tty,
    )
}

// ---------------------------------------------------------------------------
// 4. `pobr skill compatible` (`supportGroupsCompatibleJson`)
// ---------------------------------------------------------------------------

pub struct SkillCompatibleOpts {
    pub build_source: Option<String>,
    pub group: Option<usize>,
    pub gems: Vec<String>,
    pub resolve_opts: ResolveOptions,
    pub lang: Option<String>,
}

pub fn skill_compatible(
    opts: &SkillCompatibleOpts,
    format: OutputFormat,
) -> Result<String, CliFailure> {
    let rt = RuntimeData::load(&opts.resolve_opts, opts.lang.as_deref())?;

    let (groups_json, labels): (Vec<Value>, Vec<(usize, String)>) = if !opts.gems.is_empty() {
        let mut resolved = Vec::with_capacity(opts.gems.len());
        let mut display_labels = Vec::with_capacity(opts.gems.len());
        for g in &opts.gems {
            let (id, name) = resolve_gem_skill_id(g, &rt)?;
            display_labels.push(name.unwrap_or_else(|| id.clone()));
            resolved.push(id);
        }
        let label = display_labels.join(" + ");
        let g = json!({
            "enabled": true,
            "gems": resolved.iter().map(|id| json!({"skill_id": id, "level": 20, "quality": 0, "enabled": true})).collect::<Vec<_>>(),
        });
        (vec![g], vec![(0, label)])
    } else {
        let Some(src) = opts.build_source.as_deref() else {
            return Err(CliFailure::bad_request(
                "pass a build (`-b <PATH>` or `POBR_BUILD`) or `--gems <gem1,gem2,...>`",
            ));
        };
        let session = BuildDoc::load_readonly(src, Some(&rt))?;
        let mut selected = Vec::new();
        let mut lbls = Vec::new();
        for (idx, group) in session.state.socket_groups.iter().enumerate() {
            if let Some(want) = opts.group
                && idx != want
            {
                continue;
            }
            selected.push(serde_json::to_value(group)?);
            lbls.push((idx, format_gems_cell(group, Some(&rt))));
        }
        if let Some(want) = opts.group
            && selected.is_empty()
        {
            return Err(CliFailure::bad_request(format!(
                "socket group index {want} out of range"
            )));
        }
        (selected, lbls)
    };

    let req = json!({ "groups": groups_json });
    let raw =
        item_ops::support_groups_compatible_json(&req.to_string(), || Ok(Rc::clone(&rt.data)))?;
    let compatible: Vec<bool> = serde_json::from_str(&raw)?;

    if format.is_json() {
        let rows: Vec<Value> = labels
            .iter()
            .zip(&compatible)
            .map(|((idx, gems), &ok)| {
                json!({
                    "group": idx,
                    "compatible": ok,
                    "gems": gems,
                })
            })
            .collect();
        return format.format_json(&json!({
            "compatible": compatible,
            "groups": rows,
        }));
    }

    match format {
        OutputFormat::Auto | OutputFormat::Csv => {
            let mut csv = CsvBuilder::new(&["group", "compatible", "gems"]);
            for ((idx, gems), &ok) in labels.iter().zip(&compatible) {
                let idx_str = idx.to_string();
                csv.row([
                    idx_str.as_str(),
                    if ok { "true" } else { "false" },
                    gems.as_str(),
                ]);
            }
            Ok(csv.finish())
        }
        OutputFormat::Text => {
            let mut s = String::new();
            for ((idx, gems), &ok) in labels.iter().zip(&compatible) {
                let status = if ok { "compatible" } else { "incompatible" };
                let _ = writeln!(s, "[{idx}] {status}: {gems}");
            }
            Ok(s)
        }
        OutputFormat::JsonPretty | OutputFormat::JsonCompact => unreachable!(),
    }
}
