//! `pobr calc` subcommands: `run`, `breakdown`, `descriptors`, `attribution`,
//! `usage`, `skills`, `compare`, and `minimal`.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::rc::Rc;

use pobr_build::api::analysis;
use pobr_build::api::calculate::{self, breakdown_descriptors_json};
use pobr_build::api::catalog::display_catalog_json;
use pobr_build::api::minimal;
use pobr_build::api::planner::{PlanRequest, PlanResponse};
use pobr_build::api::request::{CalculateBuildRequest, orchestrator_options_with};
use pobr_build::api::usage;
use pobr_build::planner::compare::{CompareBuildsRequest, ConfigBasis};
use pobr_gamedata::ResolveOptions;
use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::error::CliFailure;
use crate::output::{CsvBuilder, OutputFormat, render_kv_csv, render_kv_text};
use crate::planner_fmt::{run_plan, session_to_typed_calc_request};
use crate::runtime::{
    BuildDoc, RuntimeData, apply_limit, fmt_num, fmt_pct, humanize_stat_id, matches_search,
    parse_config_value, read_text_or_file,
};
use crate::session::SavedSession;

/// Ephemeral overrides shared by `calc run`, `calc breakdown`, `calc attribution`, `calc usage`, `calc skills`.
#[derive(Debug, Clone, Default)]
pub struct CalcOverrides {
    pub full_dps: bool,
    pub skill: Option<String>,
    pub part: Option<usize>,
    pub config: Vec<String>,
    pub enemy_tier: Option<String>,
    pub enemy_level: Option<u32>,
    pub panel: bool,
    pub config_context: bool,
}

/// Converts a [`SavedSession`] plus ephemeral CLI overrides into a JSON request
/// for `pobr_build::api::calculate::calculate_build_json` and related analysis APIs.
pub fn session_to_calc_request(
    session: &SavedSession,
    overrides: &CalcOverrides,
    rt: &RuntimeData,
) -> Result<Value, CliFailure> {
    // Apply `--skill <index|name>` override and switch weapon set if bound to Set 2/3.
    let mut effective_session = None;
    let skill_group_idx = if let Some(skill_sel) = &overrides.skill {
        let group_idx = resolve_socket_group_selector(session, skill_sel, rt)?;
        let target_set = session.resolve_skill_weapon_set(group_idx);
        if target_set != session.active_weapon_set() {
            let mut switched = session.clone();
            switched.switch_weapon_set(target_set);
            effective_session = Some(switched);
        }
        Some(group_idx)
    } else {
        None
    };

    let mut val = effective_session
        .as_ref()
        .unwrap_or(session)
        .to_encode_request_json();
    let obj = val
        .as_object_mut()
        .expect("to_encode_request_json always returns object");
    obj.remove("base_code");
    obj.remove("notes");

    if overrides.full_dps {
        obj.insert("full_dps".into(), json!(true));
    }
    if overrides.panel {
        obj.insert("mode_effective".into(), json!(false));
    }
    if overrides.config_context {
        obj.insert("config_context".into(), json!(true));
    }
    if let Some(tier) = &overrides.enemy_tier {
        let lower = tier.trim().to_ascii_lowercase();
        if !matches!(lower.as_str(), "none" | "boss" | "pinnacle" | "uber") {
            return Err(CliFailure::bad_request(format!(
                "unknown enemy tier: {tier:?}; expected none, boss, pinnacle, or uber"
            )));
        }
        obj.insert("enemy_tier".into(), json!(lower));
    }

    if let Some(group_idx) = skill_group_idx {
        obj.insert("main_socket_group".into(), json!(group_idx));
    }

    // Apply `--part <index>` (1-based `main_active_skill` on the active main group).
    if let Some(part) = overrides.part {
        if part == 0 {
            return Err(CliFailure::bad_request("--part must be >= 1 (1-based)"));
        }
        let main_idx = obj
            .get("main_socket_group")
            .and_then(Value::as_u64)
            .map(|n| n as usize)
            .unwrap_or(0);
        let Some(groups) = obj.get_mut("socket_groups").and_then(Value::as_array_mut) else {
            return Err(CliFailure::bad_request(
                "build has no socket groups for --part",
            ));
        };
        let Some(group) = groups.get_mut(main_idx).and_then(Value::as_object_mut) else {
            return Err(CliFailure::bad_request(format!(
                "main socket group index {main_idx} out of range (build has {} socket groups)",
                groups.len()
            )));
        };
        group.insert("main_active_skill".into(), json!(part));
    }

    // Apply `--enemy-level` (0 resets override) and `--config k=v` overrides.
    let cfg = obj
        .entry("config_inputs".to_string())
        .or_insert_with(|| Value::Object(Map::new()));
    let cfg_map = cfg.as_object_mut().expect("config_inputs is object");
    if let Some(lvl) = overrides.enemy_level {
        if lvl == 0 {
            cfg_map.remove("enemyLevel");
        } else {
            cfg_map.insert("enemyLevel".to_string(), json!(lvl));
        }
    }
    for kv in &overrides.config {
        let (k, raw_v) = kv.split_once('=').ok_or_else(|| {
            CliFailure::bad_request(format!("invalid --config {kv:?}; expected KEY=VALUE"))
        })?;
        let key = k.trim();
        if key.is_empty() {
            return Err(CliFailure::bad_request("empty key in --config"));
        }
        let parsed = parse_config_value(raw_v, None)?;
        cfg_map.insert(key.to_string(), parsed);
    }

    Ok(val)
}

pub(crate) fn resolve_socket_group_selector(
    session: &SavedSession,
    selector: &str,
    rt: &RuntimeData,
) -> Result<usize, CliFailure> {
    let trimmed = selector.trim();
    if trimmed.is_empty() {
        return Err(CliFailure::bad_request("skill selector must not be empty"));
    }
    if let Ok(idx) = trimmed.parse::<usize>() {
        if idx < session.state.socket_groups.len() {
            return Ok(idx);
        }
        return Err(CliFailure::bad_request(format!(
            "skill group index {idx} out of range (build has {} socket groups)",
            session.state.socket_groups.len()
        )));
    }
    let needle = trimmed.to_ascii_lowercase();
    for (idx, group) in session.state.socket_groups.iter().enumerate() {
        for gem in &group.gems {
            if gem.skill_id.to_ascii_lowercase() == needle
                || gem
                    .name_spec
                    .as_deref()
                    .is_some_and(|n| n.to_ascii_lowercase() == needle)
                || rt.gem_display_name(&gem.skill_id).to_ascii_lowercase() == needle
            {
                return Ok(idx);
            }
            if let Some(effect) = rt.data.granted_effects.get(&gem.skill_id)
                && effect
                    .displayed_name
                    .as_deref()
                    .is_some_and(|n| n.to_ascii_lowercase() == needle)
            {
                return Ok(idx);
            }
        }
    }
    // Partial substring fallback for ergonomics.
    for (idx, group) in session.state.socket_groups.iter().enumerate() {
        for gem in &group.gems {
            if gem.skill_id.to_ascii_lowercase().contains(&needle)
                || gem
                    .name_spec
                    .as_deref()
                    .is_some_and(|n| n.to_ascii_lowercase().contains(&needle))
                || rt
                    .gem_display_name(&gem.skill_id)
                    .to_ascii_lowercase()
                    .contains(&needle)
            {
                return Ok(idx);
            }
            if let Some(effect) = rt.data.granted_effects.get(&gem.skill_id)
                && effect
                    .displayed_name
                    .as_deref()
                    .is_some_and(|n| n.to_ascii_lowercase().contains(&needle))
            {
                return Ok(idx);
            }
        }
    }
    Err(CliFailure::bad_request(format!(
        "no socket group matches skill {selector:?}"
    )))
}

// ---------------------------------------------------------------------------
// 1. `pobr calc run`
// ---------------------------------------------------------------------------

pub struct CalcRunOpts {
    pub build_source: String,
    pub overrides: CalcOverrides,
    pub resolve_opts: ResolveOptions,
    pub lang: Option<String>,
}

pub fn calc_run(opts: &CalcRunOpts, format: OutputFormat) -> Result<String, CliFailure> {
    let rt = RuntimeData::load(&opts.resolve_opts, opts.lang.as_deref())?;
    let session = BuildDoc::load_readonly(&opts.build_source, Some(&rt))?;
    let mut req = session_to_calc_request(&session, &opts.overrides, &rt)?;
    // Skip expensive breakdown work unless full JSON requested.
    if !format.is_json() {
        req.as_object_mut()
            .unwrap()
            .insert("breakdowns".into(), json!([]));
    }
    let raw = calculate::calculate_build_json(
        &req.to_string(),
        || Ok(Rc::clone(&rt.data)),
        || Ok(Rc::clone(&rt.game)),
        env!("CARGO_PKG_VERSION"),
        |text| rt.localize_input(text),
    )?;
    if format.is_json() {
        let val: Value = serde_json::from_str(&raw)?;
        return format.format_json(&val);
    }

    let val: Value = serde_json::from_str(&raw)?;
    if format.is_csv() {
        let mut csv = CsvBuilder::new(&["stat_id", "label", "value"]);
        if let Some(stats) = val.get("stats").and_then(Value::as_array) {
            for st in stats {
                let id = st.get("id").and_then(Value::as_str).unwrap_or("");
                let value = match st.get("value") {
                    Some(v) if v.is_null() => f64::INFINITY,
                    Some(v) => v.as_f64().unwrap_or(0.0),
                    None => 0.0,
                };
                let label = humanize_stat_id(id);
                csv.row([id, label.as_str(), &fmt_num(value)]);
            }
        }
        return Ok(csv.finish());
    }

    Ok(render_calc_summary(
        &session,
        &val,
        &rt,
        opts.overrides.full_dps,
    ))
}

pub(crate) fn stat_val_opt(calc: &Value, id: &str) -> Option<f64> {
    let entry = calc
        .get("stats")
        .and_then(Value::as_array)?
        .iter()
        .find(|s| s.get("id").and_then(Value::as_str) == Some(id))?;
    let val = entry.get("value")?;
    if val.is_null() {
        Some(f64::INFINITY)
    } else {
        val.as_f64()
    }
}

pub(crate) fn stat_val(calc: &Value, id: &str) -> f64 {
    stat_val_opt(calc, id).unwrap_or(0.0)
}

fn format_dps_line(
    combined_dps: f64,
    total_dps: f64,
    minion_dps: f64,
    full_dps: f64,
    show_full_dps: bool,
) -> String {
    let player_dps = combined_dps.max(total_dps);
    let headline = if player_dps > 0.0 {
        player_dps
    } else {
        minion_dps
    };
    let mut parts = vec![format!("hit_dps={}", fmt_num(total_dps))];
    if minion_dps > 0.0 {
        parts.push(format!("minion_dps={}", fmt_num(minion_dps)));
    }
    if show_full_dps && full_dps > 0.0 {
        parts.push(format!("full_dps={}", fmt_num(full_dps)));
    }
    format!("dps: {} ({})", fmt_num(headline), parts.join(" "))
}

/// Compact calculated build summary shared by `build status --calc`,
/// `build import --calc`, and `debug wegame build fetch --calc`.
#[derive(Debug, Clone, Serialize)]
pub struct QuickCalcSummary {
    pub main_skill: String,
    pub dps: f64,
    pub hit_dps: f64,
    pub minion_dps: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub full_dps: Option<f64>,
    pub life: f64,
    pub es: f64,
    pub mana: f64,
    pub spirit: f64,
    pub ehp: f64,
    pub armour: f64,
    pub evasion: f64,
    pub fire_res: f64,
    pub cold_res: f64,
    pub lightning_res: f64,
    pub chaos_res: f64,
    pub unsupported_modifiers: Vec<Value>,
    pub item_errors: Vec<Value>,
}

fn format_main_skill_label(calc: &Value, rt: &RuntimeData) -> String {
    calc.get("main_skill")
        .and_then(Value::as_object)
        .and_then(|m| m.get("skill_id").and_then(Value::as_str))
        .filter(|id| !id.is_empty())
        .map(|id| {
            let name = rt.gem_display_name(id);
            if !name.is_empty() && name != id {
                format!("{name} ({id})")
            } else {
                id.to_string()
            }
        })
        .unwrap_or_else(|| "-".to_string())
}

/// Runs calculation (skipping breakdowns) and extracts a compact [`QuickCalcSummary`].
pub fn compute_quick_calc_summary(
    session: &SavedSession,
    overrides: &CalcOverrides,
    rt: &RuntimeData,
) -> Result<QuickCalcSummary, CliFailure> {
    let mut calc_req = session_to_calc_request(session, overrides, rt)?;
    calc_req
        .as_object_mut()
        .unwrap()
        .insert("breakdowns".into(), json!([]));
    let raw_calc = calculate::calculate_build_json(
        &calc_req.to_string(),
        || Ok(Rc::clone(&rt.data)),
        || Ok(Rc::clone(&rt.game)),
        env!("CARGO_PKG_VERSION"),
        |text| rt.localize_input(text),
    )?;
    let val: Value = serde_json::from_str(&raw_calc)?;
    let combined_dps = stat_val(&val, "CombinedDPS");
    let hit_dps = stat_val(&val, "TotalDPS");
    let minion_dps = stat_val(&val, "MainMinionDPS");
    let player_dps = combined_dps.max(hit_dps);
    let dps = if player_dps > 0.0 {
        player_dps
    } else {
        minion_dps
    };
    let full_dps = overrides
        .full_dps
        .then(|| stat_val(&val, "FullDPS"))
        .filter(|&v| v > 0.0);

    Ok(QuickCalcSummary {
        main_skill: format_main_skill_label(&val, rt),
        dps,
        hit_dps,
        minion_dps,
        full_dps,
        life: stat_val(&val, "Life"),
        es: stat_val(&val, "EnergyShield"),
        mana: stat_val(&val, "Mana"),
        spirit: stat_val(&val, "Spirit"),
        ehp: stat_val(&val, "TotalEHP"),
        armour: stat_val(&val, "Armour"),
        evasion: stat_val(&val, "Evasion"),
        fire_res: stat_val(&val, "FireResist"),
        cold_res: stat_val(&val, "ColdResist"),
        lightning_res: stat_val(&val, "LightningResist"),
        chaos_res: stat_val(&val, "ChaosResist"),
        unsupported_modifiers: val
            .get("unsupported_modifiers")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default(),
        item_errors: val
            .get("item_errors")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default(),
    })
}

/// Appends [`QuickCalcSummary`] fields onto a key-value row list for concise receipts/CSV.
pub fn append_quick_calc_kv(rows: &mut Vec<(&'static str, String)>, c: &QuickCalcSummary) {
    if c.main_skill != "-" {
        rows.push(("main_skill", c.main_skill.clone()));
    }
    rows.push(("dps", fmt_num(c.dps)));
    if c.minion_dps > 0.0 {
        rows.push(("minion_dps", fmt_num(c.minion_dps)));
    }
    if let Some(full) = c.full_dps {
        rows.push(("full_dps", fmt_num(full)));
    }
    rows.push(("life", fmt_num(c.life)));
    rows.push(("es", fmt_num(c.es)));
    rows.push(("ehp", fmt_num(c.ehp)));
    rows.push((
        "resists",
        format!(
            "fire={} cold={} lightning={} chaos={}",
            fmt_pct(c.fire_res),
            fmt_pct(c.cold_res),
            fmt_pct(c.lightning_res),
            fmt_pct(c.chaos_res)
        ),
    ));
    rows.push((
        "unsupported_modifiers",
        c.unsupported_modifiers.len().to_string(),
    ));
    rows.push(("item_errors", c.item_errors.len().to_string()));
}

/// Renders multi-line human-readable calc metrics for `pobr build status --calc`.
pub fn render_quick_calc_lines(c: &QuickCalcSummary) -> String {
    let mut s = String::new();
    let _ = writeln!(s, "main_skill: {}", c.main_skill);
    let _ = writeln!(
        s,
        "{}",
        format_dps_line(
            c.dps,
            c.hit_dps,
            c.minion_dps,
            c.full_dps.unwrap_or(0.0),
            c.full_dps.is_some(),
        )
    );
    let _ = writeln!(
        s,
        "pools: life={} es={} mana={} spirit={}",
        fmt_num(c.life),
        fmt_num(c.es),
        fmt_num(c.mana),
        fmt_num(c.spirit)
    );
    let _ = writeln!(
        s,
        "defence: ehp={} armour={} evasion={}",
        fmt_num(c.ehp),
        fmt_num(c.armour),
        fmt_num(c.evasion)
    );
    let _ = writeln!(
        s,
        "resists: fire={} cold={} lightning={} chaos={}",
        fmt_pct(c.fire_res),
        fmt_pct(c.cold_res),
        fmt_pct(c.lightning_res),
        fmt_pct(c.chaos_res)
    );
    let _ = writeln!(
        s,
        "diagnostics: unsupported_modifiers={} item_errors={}",
        c.unsupported_modifiers.len(),
        c.item_errors.len()
    );
    s
}

pub fn render_calc_summary(
    session: &SavedSession,
    calc: &Value,
    rt: &RuntimeData,
    show_full_dps: bool,
) -> String {
    let ch = &session.state.character;
    let asc = if ch.ascendancy_name.is_empty() {
        "Unascended"
    } else {
        ch.ascendancy_name.as_str()
    };
    let main_skill = format_main_skill_label(calc, rt);

    let combined_dps = stat_val(calc, "CombinedDPS");
    let total_dps = stat_val(calc, "TotalDPS");
    let minion_dps = stat_val(calc, "MainMinionDPS");
    let full_dps = stat_val(calc, "FullDPS");
    let hit_avg = stat_val(calc, "TotalHitAvg");
    let crit_chance = stat_val(calc, "CritChance");
    let crit_mult = stat_val(calc, "CritMultiplier");
    let speed = stat_val(calc, "ActionRate");
    let mana_cost = stat_val(calc, "ManaCost");

    let life = stat_val(calc, "Life");
    let es = stat_val(calc, "EnergyShield");
    let mana = stat_val(calc, "Mana");
    let spirit = stat_val(calc, "Spirit");
    let ehp = stat_val(calc, "TotalEHP");
    let armour = stat_val(calc, "Armour");
    let evasion = stat_val(calc, "Evasion");

    let fire_res = stat_val(calc, "FireResist");
    let cold_res = stat_val(calc, "ColdResist");
    let light_res = stat_val(calc, "LightningResist");
    let chaos_res = stat_val(calc, "ChaosResist");

    let unsupported = calc
        .get("unsupported_modifiers")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    let item_errors = calc
        .get("item_errors")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);

    let mut s = String::new();
    let _ = writeln!(s, "character: Lv{} {} ({asc})", ch.level, ch.class_name);
    let _ = writeln!(s, "main_skill: {main_skill}");
    let _ = writeln!(
        s,
        "{}",
        format_dps_line(combined_dps, total_dps, minion_dps, full_dps, show_full_dps)
    );
    let _ = writeln!(
        s,
        "offence: hit={} crit={}/{}x speed={}/s mana_cost={}",
        fmt_num(hit_avg),
        fmt_pct(crit_chance),
        fmt_num(crit_mult),
        fmt_num(speed),
        fmt_num(mana_cost)
    );
    let _ = writeln!(
        s,
        "pools: life={} es={} mana={} spirit={}",
        fmt_num(life),
        fmt_num(es),
        fmt_num(mana),
        fmt_num(spirit)
    );
    let _ = writeln!(
        s,
        "defence: ehp={} armour={} evasion={}",
        fmt_num(ehp),
        fmt_num(armour),
        fmt_num(evasion)
    );
    let _ = writeln!(
        s,
        "resists: fire={} cold={} lightning={} chaos={}",
        fmt_pct(fire_res),
        fmt_pct(cold_res),
        fmt_pct(light_res),
        fmt_pct(chaos_res)
    );
    let _ = writeln!(
        s,
        "diagnostics: unsupported_modifiers={unsupported} item_errors={item_errors}"
    );
    if let Some(prov) = calc.get("provenance").and_then(Value::as_object) {
        let eng = prov
            .get("engine_version")
            .and_then(Value::as_str)
            .unwrap_or("-");
        let data = prov
            .get("data_version")
            .and_then(Value::as_str)
            .unwrap_or("-");
        let sha = prov
            .get("data_sha256")
            .and_then(Value::as_str)
            .unwrap_or("-");
        let short_sha = &sha[..sha.len().min(12)];
        let _ = writeln!(s, "provenance: engine={eng} data={data} sha256={short_sha}");
    }
    s
}

// ---------------------------------------------------------------------------
// 2. `pobr calc breakdown`
// ---------------------------------------------------------------------------

pub struct CalcBreakdownOpts {
    pub build_source: String,
    pub stat: String,
    pub actor: Option<String>,
    pub overrides: CalcOverrides,
    pub resolve_opts: ResolveOptions,
    pub lang: Option<String>,
}

pub fn calc_breakdown(
    opts: &CalcBreakdownOpts,
    format: OutputFormat,
) -> Result<String, CliFailure> {
    let rt = RuntimeData::load(&opts.resolve_opts, opts.lang.as_deref())?;
    let session = BuildDoc::load_readonly(&opts.build_source, Some(&rt))?;
    let mut req = session_to_calc_request(&session, &opts.overrides, &rt)?;
    let obj = req.as_object_mut().unwrap();
    obj.insert("breakdowns".into(), json!([opts.stat]));

    let mut minion_idx: Option<usize> = None;
    if let Some(actor) = &opts.actor {
        let trimmed = actor.trim();
        if let Some(rest) = trimmed.strip_prefix("minion:") {
            let idx: usize = rest.parse().map_err(|_| {
                CliFailure::bad_request(format!("invalid minion index in --actor {actor:?}"))
            })?;
            minion_idx = Some(idx);
            obj.insert(
                "breakdown_actor".into(),
                json!({ "kind": "minion", "index": idx }),
            );
        } else if !trimmed.eq_ignore_ascii_case("player") {
            return Err(CliFailure::bad_request(format!(
                "unknown --actor {actor:?}; expected `player` or `minion:<index>`"
            )));
        }
    }

    let raw = calculate::calculate_build_json(
        &req.to_string(),
        || Ok(Rc::clone(&rt.data)),
        || Ok(Rc::clone(&rt.game)),
        env!("CARGO_PKG_VERSION"),
        |text| rt.localize_input(text),
    )?;
    let val: Value = serde_json::from_str(&raw)?;
    let detail_opt = if let Some(idx) = minion_idx {
        val.get("minions")
            .and_then(Value::as_array)
            .and_then(|arr| arr.get(idx))
            .and_then(|m| m.get("breakdowns"))
            .and_then(|b| b.get(&opts.stat))
    } else {
        val.get("breakdowns").and_then(|b| b.get(&opts.stat))
    };

    let stat_value = if let Some(idx) = minion_idx {
        val.get("minions")
            .and_then(Value::as_array)
            .and_then(|arr| arr.get(idx))
            .and_then(|m| {
                m.get("stats")
                    .and_then(|s| s.get(&opts.stat))
                    .map(|v| {
                        if v.is_null() {
                            f64::INFINITY
                        } else {
                            v.as_f64().unwrap_or(0.0)
                        }
                    })
                    .or_else(|| match opts.stat.as_str() {
                        "TotalDPS" => m.get("dps").and_then(Value::as_f64),
                        "Life" => m.get("life").and_then(Value::as_f64),
                        "Armour" => m.get("armour").and_then(Value::as_f64),
                        "Evasion" => m.get("evasion").and_then(Value::as_f64),
                        "EnergyShield" => m.get("energy_shield").and_then(Value::as_f64),
                        _ => None,
                    })
            })
    } else {
        stat_val_opt(&val, &opts.stat)
    };

    if format.is_json() {
        let out = json!({
            "stat": opts.stat,
            "value": stat_value.filter(|v| v.is_finite()),
            "breakdown": detail_opt.cloned().unwrap_or(Value::Null),
        });
        return format.format_json(&out);
    }

    let rows = extract_breakdown_rows(detail_opt);
    match format {
        OutputFormat::Auto | OutputFormat::Csv => {
            let mut csv = CsvBuilder::new(&["source", "category", "value", "note"]);
            for (source, category, value, note) in rows {
                csv.row([
                    source.as_str(),
                    category.as_str(),
                    value.as_str(),
                    note.as_str(),
                ]);
            }
            Ok(csv.finish())
        }
        OutputFormat::Text => {
            let mut s = String::new();
            let _ = writeln!(
                s,
                "stat: {} = {}",
                opts.stat,
                fmt_num(stat_value.unwrap_or(0.0))
            );
            for (source, category, value, note) in rows {
                if note.is_empty() {
                    let _ = writeln!(s, "  [{category}] {source}: {value}");
                } else {
                    let _ = writeln!(s, "  [{category}] {source}: {value} ({note})");
                }
            }
            Ok(s)
        }
        OutputFormat::JsonPretty | OutputFormat::JsonCompact => unreachable!(),
    }
}

fn push_formula_and_mods(
    detail: &serde_json::Map<String, Value>,
    prefix: Option<&str>,
    rows: &mut Vec<(String, String, String, String)>,
) {
    if let Some(formula) = detail.get("formula") {
        if let Some(s) = formula.as_str()
            && !s.is_empty()
        {
            let cat = prefix.map_or_else(|| "formula".to_string(), |p| format!("{p}:formula"));
            rows.push(("formula".to_string(), cat, String::new(), s.to_string()));
        } else if let Some(steps) = formula.get("steps").and_then(Value::as_array) {
            let cat = prefix.map_or_else(|| "step".to_string(), |p| format!("{p}:step"));
            for step in steps {
                let op = step.get("op").and_then(Value::as_str).unwrap_or("step");
                let operand = step
                    .get("operand")
                    .and_then(Value::as_f64)
                    .map(fmt_num)
                    .unwrap_or_default();
                let result = step
                    .get("result")
                    .and_then(Value::as_f64)
                    .map(|r| format!("=> {}", fmt_num(r)))
                    .unwrap_or_default();
                rows.push((op.to_string(), cat.clone(), operand, result));
            }
        }
    }

    if let Some(mods) = detail.get("mods").and_then(Value::as_array) {
        for m in mods {
            rows.push(breakdown_mod_row(m, prefix));
        }
    }
}

fn extract_breakdown_rows(detail: Option<&Value>) -> Vec<(String, String, String, String)> {
    let mut rows = Vec::new();
    let Some(detail) = detail.and_then(Value::as_object) else {
        return rows;
    };

    push_formula_and_mods(detail, None, &mut rows);

    if let Some(hands) = detail.get("hands").and_then(Value::as_array) {
        for hand in hands {
            if let Some(hand_obj) = hand.as_object() {
                let label = hand_obj
                    .get("hand")
                    .and_then(Value::as_str)
                    .unwrap_or("hand");
                push_formula_and_mods(hand_obj, Some(label), &mut rows);
            }
        }
    }

    if let Some(sources) = detail.get("sources").and_then(Value::as_array) {
        for group in sources {
            let group_name = group.get("name").and_then(Value::as_str).unwrap_or("");
            if let Some(mods) = group.get("mods").and_then(Value::as_array) {
                for m in mods {
                    rows.push(breakdown_mod_row(m, Some(group_name)));
                }
            }
        }
    }

    if let Some(derived) = detail.get("derived").and_then(Value::as_object) {
        let formula = derived.get("formula").and_then(Value::as_str).unwrap_or("");
        if let Some(inputs) = derived.get("inputs").and_then(Value::as_array) {
            for input in inputs {
                let id = input.get("id").and_then(Value::as_str).unwrap_or("");
                let value = input
                    .get("value")
                    .map(|v| {
                        if v.is_null() {
                            "∞".to_string()
                        } else {
                            v.as_f64().map(fmt_num).unwrap_or_default()
                        }
                    })
                    .unwrap_or_default();
                rows.push((
                    id.to_string(),
                    "derived_input".to_string(),
                    value,
                    formula.to_string(),
                ));
            }
        }
        if let Some(ctx) = derived.get("context").and_then(Value::as_array) {
            for c in ctx {
                let id = c.get("id").and_then(Value::as_str).unwrap_or("");
                let value = c
                    .get("value")
                    .and_then(Value::as_f64)
                    .map(fmt_num)
                    .unwrap_or_default();
                rows.push((id.to_string(), "context".to_string(), value, String::new()));
            }
        }
    }

    rows
}

fn breakdown_mod_row(m: &Value, group_prefix: Option<&str>) -> (String, String, String, String) {
    let slot = m
        .get("slot")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty());
    let origin_kind = m
        .get("origin_kind")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty());
    let origin_id = m
        .get("origin_id")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty());
    let source = if let Some(s) = slot {
        s.to_string()
    } else if let (Some(kind), Some(id)) = (origin_kind, origin_id) {
        format!("{kind}:{id}")
    } else if let Some(id) = origin_id.or(origin_kind) {
        id.to_string()
    } else {
        m.get("source")
            .or_else(|| m.get("source_label"))
            .or_else(|| m.get("source_id"))
            .and_then(Value::as_str)
            .unwrap_or("modifier")
            .to_string()
    };
    let mod_type = m
        .get("mod_type")
        .or_else(|| m.get("type"))
        .and_then(Value::as_str)
        .unwrap_or("mod");
    let inactive = m.get("active").and_then(Value::as_bool) == Some(false);
    let base_cat = match group_prefix {
        Some(prefix) if !prefix.is_empty() => format!("{prefix}:{mod_type}"),
        _ => mod_type.to_string(),
    };
    let category = if inactive {
        format!("{base_cat}:inactive")
    } else {
        base_cat
    };
    let value = m
        .get("value")
        .and_then(Value::as_f64)
        .map(fmt_num)
        .or_else(|| m.get("value").and_then(Value::as_str).map(str::to_string))
        .unwrap_or_default();
    let note = m
        .get("source_text")
        .or_else(|| m.get("line"))
        .or_else(|| m.get("raw_text"))
        .or_else(|| m.get("name"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    (source, category, value, note)
}

// ---------------------------------------------------------------------------
// 3. `pobr calc descriptors` (static, zero game data required)
// ---------------------------------------------------------------------------

pub fn calc_descriptors(
    search: Option<&str>,
    limit: usize,
    format: OutputFormat,
) -> Result<String, CliFailure> {
    let desc_raw = breakdown_descriptors_json()?;
    let catalog_raw = display_catalog_json()?;
    let desc_map: BTreeMap<String, String> = serde_json::from_str(&desc_raw)?;
    let catalog: Vec<Value> = serde_json::from_str(&catalog_raw)?;

    let mut sections: BTreeMap<String, String> = BTreeMap::new();
    for entry in &catalog {
        if let Some(id) = entry.get("id").and_then(Value::as_str) {
            let cat = entry
                .get("category")
                .and_then(Value::as_str)
                .unwrap_or("Misc");
            sections.insert(id.to_string(), cat.to_string());
        }
    }

    let mut rows: Vec<(String, String, String, String)> = desc_map
        .iter()
        .filter_map(|(id, kind)| {
            let section = sections
                .get(id)
                .cloned()
                .unwrap_or_else(|| "Misc".to_string());
            let label = format!("{} ({kind})", humanize_stat_id(id));
            matches_search(search, &[id, &label, &section, kind]).then_some((
                id.clone(),
                label,
                section,
                kind.clone(),
            ))
        })
        .collect();
    rows = apply_limit(rows, limit);

    match format {
        OutputFormat::JsonPretty | OutputFormat::JsonCompact => {
            if search.is_none() && limit == 0 {
                format.format_json(&desc_map)
            } else {
                let filtered: BTreeMap<String, String> =
                    rows.into_iter().map(|(id, _, _, k)| (id, k)).collect();
                format.format_json(&filtered)
            }
        }
        OutputFormat::Auto | OutputFormat::Csv => {
            let mut csv = CsvBuilder::new(&["stat_id", "label", "section"]);
            for (id, label, section, _) in &rows {
                csv.row([id.as_str(), label.as_str(), section.as_str()]);
            }
            Ok(csv.finish())
        }
        OutputFormat::Text => {
            let mut s = String::new();
            for (id, label, section, _) in &rows {
                let _ = writeln!(s, "{id} [{section}] — {label}");
            }
            Ok(s)
        }
    }
}

// ---------------------------------------------------------------------------
// 4. `pobr calc attribution`
// ---------------------------------------------------------------------------

pub struct CalcAttributionOpts {
    pub build_source: String,
    pub fields: Vec<String>,
    pub stat: Option<String>,
    pub overrides: CalcOverrides,
    pub resolve_opts: ResolveOptions,
    pub lang: Option<String>,
}

pub fn calc_attribution(
    opts: &CalcAttributionOpts,
    format: OutputFormat,
) -> Result<String, CliFailure> {
    let rt = RuntimeData::load(&opts.resolve_opts, opts.lang.as_deref())?;
    let session = BuildDoc::load_readonly(&opts.build_source, Some(&rt))?;
    let calc_req = session_to_calc_request(&session, &opts.overrides, &rt)?;
    let mut fields = opts.fields.clone();
    if let Some(st) = &opts.stat
        && !fields.iter().any(|f| f == st)
    {
        fields.insert(0, st.clone());
    }
    let req = json!({
        "request": calc_req,
        "fields": fields,
    });
    let raw = analysis::attribution_json(
        &req.to_string(),
        || Ok(Rc::clone(&rt.data)),
        |text| rt.localize_input(text),
    )?;
    let val: Value = serde_json::from_str(&raw)?;
    if format.is_json() {
        return format.format_json(&val);
    }

    let primary_stat = opts
        .stat
        .as_deref()
        .or_else(|| opts.fields.first().map(String::as_str))
        .unwrap_or("TotalDPS");
    let baseline = val
        .get("baseline")
        .and_then(|b| b.get(primary_stat))
        .and_then(Value::as_f64)
        .unwrap_or(0.0);

    let mut rows: Vec<(String, String, f64, f64)> = val
        .get("entries")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|entry| {
            let source = entry
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let kind = entry
                .get("kind")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let delta = entry
                .get("deltas")
                .and_then(|d| d.get(primary_stat))
                .and_then(Value::as_f64)
                .unwrap_or(0.0);
            let pct = if baseline.abs() > f64::EPSILON {
                (delta / baseline) * 100.0
            } else {
                0.0
            };
            (source, kind, delta, pct)
        })
        .collect();
    rows.sort_by(|a, b| b.2.abs().total_cmp(&a.2.abs()).then(a.0.cmp(&b.0)));

    match format {
        OutputFormat::Auto | OutputFormat::Csv => {
            let mut csv = CsvBuilder::new(&["source", "kind", "delta", "pct"]);
            for (source, kind, delta, pct) in &rows {
                csv.row([
                    source.as_str(),
                    kind.as_str(),
                    &fmt_num(*delta),
                    &fmt_pct(*pct),
                ]);
            }
            Ok(csv.finish())
        }
        OutputFormat::Text => {
            let mut s = String::new();
            let _ = writeln!(
                s,
                "attribution ({primary_stat}, baseline={}):",
                fmt_num(baseline)
            );
            for (source, kind, delta, pct) in &rows {
                let sign = if *delta > 0.0 && delta.is_finite() {
                    "+"
                } else {
                    ""
                };
                let _ = writeln!(
                    s,
                    "  {source} [{kind}]: {sign}{} ({})",
                    fmt_num(*delta),
                    fmt_pct(*pct)
                );
            }
            Ok(s)
        }
        OutputFormat::JsonPretty | OutputFormat::JsonCompact => unreachable!(),
    }
}

// ---------------------------------------------------------------------------
// 5. `pobr calc usage`
// ---------------------------------------------------------------------------

pub struct CalcUsageOpts {
    pub build_source: String,
    pub only_issues: bool,
    pub status_filter: Option<String>,
    pub overrides: CalcOverrides,
    pub resolve_opts: ResolveOptions,
    pub lang: Option<String>,
}

pub fn calc_usage(opts: &CalcUsageOpts, format: OutputFormat) -> Result<String, CliFailure> {
    let rt = RuntimeData::load(&opts.resolve_opts, opts.lang.as_deref())?;
    let session = BuildDoc::load_readonly(&opts.build_source, Some(&rt))?;
    let calc_req = session_to_calc_request(&session, &opts.overrides, &rt)?;
    let raw = usage::line_usage_json(
        &calc_req.to_string(),
        || Ok(Rc::clone(&rt.data)),
        |text| rt.localize_input(text),
    )?;
    let val: Value = serde_json::from_str(&raw)?;
    if format.is_json() {
        return format.format_json(&val);
    }

    let filter = opts
        .status_filter
        .as_deref()
        .map(|s| s.trim().to_ascii_lowercase());
    let mut rows: Vec<(String, String, String, String)> = Vec::new();

    if let Some(lines) = val
        .get("usage")
        .and_then(|u| u.get("lines"))
        .and_then(Value::as_array)
    {
        for line in lines {
            let status = line
                .get("status")
                .and_then(Value::as_str)
                .unwrap_or("unknown");
            if opts.only_issues && matches!(status, "applied" | "outside" | "no_effect") {
                continue;
            }
            if let Some(ref want) = filter
                && status != want.as_str()
            {
                continue;
            }
            let slot = line
                .get("slot")
                .and_then(Value::as_str)
                .or_else(|| line.get("holder").and_then(Value::as_str))
                .or_else(|| line.get("source_id").and_then(Value::as_str))
                .or_else(|| line.get("source_kind").and_then(Value::as_str))
                .unwrap_or("")
                .to_string();
            let text = line
                .get("text")
                .and_then(Value::as_str)
                .map(str::to_string)
                .unwrap_or_else(|| {
                    line.get("modifiers")
                        .and_then(Value::as_array)
                        .map(|mods| {
                            mods.iter()
                                .filter_map(|m| m.get("name").and_then(Value::as_str))
                                .collect::<Vec<_>>()
                                .join("; ")
                        })
                        .unwrap_or_default()
                });
            let detail = line
                .get("reason")
                .and_then(Value::as_str)
                .map(str::to_string)
                .filter(|r| !r.is_empty())
                .unwrap_or_else(|| {
                    let used: Vec<&str> = line
                        .get("used_in")
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str)
                        .collect();
                    if !used.is_empty() {
                        used.join(";")
                    } else {
                        line.get("modifiers")
                            .and_then(Value::as_array)
                            .into_iter()
                            .flatten()
                            .filter_map(|m| m.get("reason").and_then(Value::as_str))
                            .collect::<Vec<_>>()
                            .join("; ")
                    }
                });
            rows.push((slot, text, status.to_string(), detail));
        }
    }

    match format {
        OutputFormat::Auto | OutputFormat::Csv => {
            let mut csv = CsvBuilder::new(&["slot", "line", "status", "detail"]);
            for (slot, line, status, detail) in &rows {
                csv.row([
                    slot.as_str(),
                    line.as_str(),
                    status.as_str(),
                    detail.as_str(),
                ]);
            }
            Ok(csv.finish())
        }
        OutputFormat::Text => {
            let mut s = String::new();
            for (slot, line, status, detail) in &rows {
                if detail.is_empty() {
                    let _ = writeln!(s, "[{status}] ({slot}) {line}");
                } else {
                    let _ = writeln!(s, "[{status}] ({slot}) {line} — {detail}");
                }
            }
            Ok(s)
        }
        OutputFormat::JsonPretty | OutputFormat::JsonCompact => unreachable!(),
    }
}

// ---------------------------------------------------------------------------
// 6. `pobr calc skills`
// ---------------------------------------------------------------------------

pub struct CalcSkillsOpts {
    pub build_source: String,
    pub overrides: CalcOverrides,
    pub resolve_opts: ResolveOptions,
    pub lang: Option<String>,
}

pub fn calc_skills(opts: &CalcSkillsOpts, format: OutputFormat) -> Result<String, CliFailure> {
    let rt = RuntimeData::load(&opts.resolve_opts, opts.lang.as_deref())?;
    let session = BuildDoc::load_readonly(&opts.build_source, Some(&rt))?;

    // Collect every weapon set needed to evaluate enabled socket groups (e.g. Set 2/3 skills),
    // starting from the weapon set used by the base request (accounting for `--skill` overrides).
    let base_set = if let Some(skill_sel) = &opts.overrides.skill {
        let group_idx = resolve_socket_group_selector(&session, skill_sel, &rt)?;
        session.resolve_skill_weapon_set(group_idx)
    } else {
        session.active_weapon_set()
    };
    let mut needed_sets = vec![base_set];
    for (idx, group) in session.state.socket_groups.iter().enumerate() {
        if group.enabled {
            let target = session.resolve_skill_weapon_set(idx);
            if !needed_sets.contains(&target) {
                needed_sets.push(target);
            }
        }
    }
    let mut alt_overrides = opts.overrides.clone();
    alt_overrides.skill = None;
    alt_overrides.part = None;

    if format.is_json() {
        let base_req = session_to_calc_request(&session, &opts.overrides, &rt)?;
        let raw = calculate::skill_metrics_json(
            &base_req.to_string(),
            || Ok(Rc::clone(&rt.data)),
            |text| rt.localize_input(text),
        )?;
        let mut val: Value = serde_json::from_str(&raw)?;
        if needed_sets.len() > 1
            && let Some(skills_arr) = val.get_mut("skills").and_then(Value::as_array_mut)
        {
            for &ws in &needed_sets[1..] {
                let mut alt_session = session.clone();
                alt_session.switch_weapon_set(ws);
                let alt_req = session_to_calc_request(&alt_session, &alt_overrides, &rt)?;
                let alt_raw = calculate::skill_metrics_json(
                    &alt_req.to_string(),
                    || Ok(Rc::clone(&rt.data)),
                    |text| rt.localize_input(text),
                )?;
                let alt_val: Value = serde_json::from_str(&alt_raw)?;
                if let Some(alt_skills) = alt_val.get("skills").and_then(Value::as_array) {
                    for alt_skill in alt_skills {
                        let Some(gidx) = alt_skill.get("group_index").and_then(Value::as_u64)
                        else {
                            continue;
                        };
                        if session.resolve_skill_weapon_set(gidx as usize) != ws {
                            continue;
                        }
                        let aidx = alt_skill.get("active_skill_index").and_then(Value::as_u64);
                        if let Some(existing) = skills_arr.iter_mut().find(|s| {
                            s.get("group_index").and_then(Value::as_u64) == Some(gidx)
                                && s.get("active_skill_index").and_then(Value::as_u64) == aidx
                        }) {
                            *existing = alt_skill.clone();
                        } else {
                            skills_arr.push(alt_skill.clone());
                        }
                    }
                }
            }
            skills_arr.sort_by_key(|s| {
                (
                    s.get("group_index")
                        .and_then(Value::as_u64)
                        .unwrap_or(u64::MAX),
                    s.get("active_skill_index")
                        .and_then(Value::as_u64)
                        .unwrap_or(u64::MAX),
                )
            });
        }
        return format.format_json(&val);
    }

    // Compute per-skill metrics directly so `crit` uses the exact `OutputTable::crit_chance`,
    // merging weapon-set-bound skills from their own active weapon set.
    let localize = |text: &str| rt.localize_input(text);
    let base_req_val = session_to_calc_request(&session, &opts.overrides, &rt)?;
    let base_req: CalculateBuildRequest = serde_json::from_str(&base_req_val.to_string())
        .map_err(|e| CliFailure::bad_request(format!("invalid calc request: {e}")))?;
    let base_build = rt.build_from_request(&base_req)?;
    let base_opts = orchestrator_options_with(&base_req, localize)?;
    let mut report = pobr_build::calculate_skill_metrics(&base_build, &rt.data, &base_opts)
        .map_err(|e| CliFailure::internal(format!("calculate skills: {e}")))?;

    for &ws in &needed_sets[1..] {
        let mut alt_session = session.clone();
        alt_session.switch_weapon_set(ws);
        let alt_req_val = session_to_calc_request(&alt_session, &alt_overrides, &rt)?;
        let alt_req: CalculateBuildRequest = serde_json::from_str(&alt_req_val.to_string())
            .map_err(|e| CliFailure::bad_request(format!("invalid calc request: {e}")))?;
        let alt_build = rt.build_from_request(&alt_req)?;
        let alt_opts = orchestrator_options_with(&alt_req, localize)?;
        let alt_report = pobr_build::calculate_skill_metrics(&alt_build, &rt.data, &alt_opts)
            .map_err(|e| CliFailure::internal(format!("calculate skills: {e}")))?;
        for alt_skill in alt_report.skills {
            if session.resolve_skill_weapon_set(alt_skill.group_index) != ws {
                continue;
            }
            if let Some(existing) = report.skills.iter_mut().find(|s| {
                s.group_index == alt_skill.group_index
                    && s.active_skill_index == alt_skill.active_skill_index
            }) {
                *existing = alt_skill;
            } else {
                report.skills.push(alt_skill);
            }
        }
    }
    report
        .skills
        .sort_by_key(|s| (s.group_index, s.active_skill_index));

    let main_group = base_req.main_socket_group.unwrap_or(0);
    let main_part = session
        .state
        .socket_groups
        .get(main_group)
        .and_then(|g| g.main_active_skill)
        .unwrap_or(1)
        .max(1);

    let mut rows: Vec<[String; 10]> = Vec::new();
    for skill in &report.skills {
        let group = session.state.socket_groups.get(skill.group_index);
        let slot = group
            .and_then(|g| g.slot.as_deref())
            .unwrap_or("")
            .to_string();
        let enabled = group.is_none_or(|g| g.enabled);
        let is_main = skill.group_index == main_group && skill.active_skill_index == main_part;
        let name = rt.gem_display_name(&skill.skill_id);
        let (dps, hit, crit, speed, mana) = match &skill.output {
            Some(o) => {
                let player_dps = o.combined_dps.max(o.dps);
                let effective_dps = if player_dps > 0.0 {
                    player_dps
                } else {
                    skill.minion_dps.unwrap_or(0.0)
                };
                (
                    fmt_num(effective_dps),
                    fmt_num(o.total_hit_avg),
                    fmt_pct(o.crit_chance * 100.0),
                    fmt_num(o.effective_action_rate),
                    fmt_num(o.mana_cost),
                )
            }
            None => (
                skill.minion_dps.map(fmt_num).unwrap_or_default(),
                String::new(),
                String::new(),
                String::new(),
                String::new(),
            ),
        };
        rows.push([
            skill.group_index.to_string(),
            name,
            slot,
            enabled.to_string(),
            is_main.to_string(),
            dps,
            hit,
            crit,
            speed,
            mana,
        ]);
    }

    match format {
        OutputFormat::Auto | OutputFormat::Csv => {
            let mut csv = CsvBuilder::new(&[
                "index",
                "name",
                "slot",
                "enabled",
                "main",
                "dps",
                "hit",
                "crit",
                "speed",
                "mana_cost",
            ]);
            for row in &rows {
                csv.row(row.iter().map(String::as_str));
            }
            Ok(csv.finish())
        }
        OutputFormat::Text => {
            let mut s = String::new();
            for row in &rows {
                let mark = if row[4] == "true" { "*" } else { " " };
                let _ = writeln!(
                    s,
                    "{mark}[{}] {} (dps={} hit={} crit={} speed={}/s mana={})",
                    row[0], row[1], row[5], row[6], row[7], row[8], row[9]
                );
            }
            Ok(s)
        }
        OutputFormat::JsonPretty | OutputFormat::JsonCompact => unreachable!(),
    }
}

// ---------------------------------------------------------------------------
// 7. `pobr calc minimal`
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default)]
pub struct CalcMinimalOpts {
    pub input_source: Option<String>,
    pub base_life: f64,
    pub base_mana: f64,
    pub base_fire_resistance: f64,
    pub base_cold_resistance: f64,
    pub base_lightning_resistance: f64,
    pub base_accuracy: f64,
    pub enemy_evasion: f64,
    pub base_hit_min: f64,
    pub base_hit_max: f64,
    pub base_action_rate: f64,
    pub mods: Vec<String>,
    pub mods_file: Option<String>,
    pub resolve_opts: ResolveOptions,
    pub lang: Option<String>,
}

#[derive(Debug, Serialize)]
struct MinimalInputPayload {
    base_life: f64,
    base_mana: f64,
    base_fire_resistance: f64,
    base_cold_resistance: f64,
    base_lightning_resistance: f64,
    base_accuracy: f64,
    enemy_evasion: f64,
    base_hit_min: f64,
    base_hit_max: f64,
    base_action_rate: f64,
    modifiers: Vec<String>,
}

pub fn calc_minimal(opts: &CalcMinimalOpts, format: OutputFormat) -> Result<String, CliFailure> {
    let explicit_data = opts.resolve_opts.data_dir.is_some()
        || opts.resolve_opts.data_pack.is_some()
        || opts.lang.is_some()
        || std::env::var_os("POBR_DATA_ROOT").is_some();
    let (rt, data_err) = match RuntimeData::load(&opts.resolve_opts, opts.lang.as_deref()) {
        Ok(loaded) => (Some(loaded), None),
        Err(err) if explicit_data => return Err(err),
        Err(err) => (None, Some(err)),
    };
    let input_json = if let Some(src) = &opts.input_source {
        let raw = if src.trim().starts_with('{') {
            src.clone()
        } else {
            read_text_or_file(Some(src.as_str()), None)?
        };
        if let Some(rt) = &rt {
            let mut val: Value = serde_json::from_str(&raw)
                .map_err(|e| CliFailure::bad_request(format!("invalid minimal JSON: {e}")))?;
            if let Some(mods) = val.get_mut("modifiers").and_then(Value::as_array_mut) {
                for m in mods.iter_mut() {
                    if let Some(line) = m.as_str() {
                        *m = Value::String(rt.localize_input(line));
                    }
                }
            }
            serde_json::to_string(&val)?
        } else {
            raw
        }
    } else {
        let mut modifiers = opts.mods.clone();
        if let Some(path) = &opts.mods_file {
            let content = fs::read_to_string(path)
                .map_err(|e| CliFailure::bad_request(format!("read {path}: {e}")))?;
            modifiers.extend(
                content
                    .lines()
                    .map(str::trim)
                    .filter(|l| !l.is_empty())
                    .map(str::to_string),
            );
        }
        if let Some(rt) = &rt {
            modifiers = modifiers
                .into_iter()
                .map(|m| rt.localize_input(&m))
                .collect();
        }
        serde_json::to_string(&MinimalInputPayload {
            base_life: opts.base_life,
            base_mana: opts.base_mana,
            base_fire_resistance: opts.base_fire_resistance,
            base_cold_resistance: opts.base_cold_resistance,
            base_lightning_resistance: opts.base_lightning_resistance,
            base_accuracy: opts.base_accuracy,
            enemy_evasion: opts.enemy_evasion,
            base_hit_min: opts.base_hit_min,
            base_hit_max: opts.base_hit_max,
            base_action_rate: opts.base_action_rate,
            modifiers,
        })?
    };

    let data_res = match &rt {
        Some(r) => Ok(r.data.as_ref()),
        None => Err("game data not initialized"),
    };
    let raw = match minimal::calculate_minimal_json(&input_json, data_res) {
        Ok(raw) => raw,
        Err(msg) => {
            if rt.is_none()
                && msg.contains("game data not initialized")
                && let Some(err) = data_err
            {
                return Err(err);
            }
            return Err(CliFailure::bad_request(msg));
        }
    };
    let val: Value = serde_json::from_str(&raw)?;
    if format.is_json() {
        return format.format_json(&val);
    }

    let kv = vec![
        ("dps", fmt_num(val["dps"].as_f64().unwrap_or(0.0))),
        ("hit", fmt_num(val["total_hit_avg"].as_f64().unwrap_or(0.0))),
        (
            "hit_chance",
            fmt_pct(val["hit_chance"].as_f64().unwrap_or(0.0)),
        ),
        (
            "crit_chance",
            fmt_pct(val["crit_chance"].as_f64().unwrap_or(0.0)),
        ),
        (
            "crit_multiplier",
            fmt_num(val["crit_multiplier"].as_f64().unwrap_or(0.0)),
        ),
        (
            "action_rate",
            fmt_num(val["action_rate"].as_f64().unwrap_or(0.0)),
        ),
        ("life", fmt_num(val["life"].as_f64().unwrap_or(0.0))),
        ("mana", fmt_num(val["mana"].as_f64().unwrap_or(0.0))),
        (
            "fire_resistance",
            fmt_pct(val["fire_resistance"].as_f64().unwrap_or(0.0)),
        ),
        (
            "cold_resistance",
            fmt_pct(val["cold_resistance"].as_f64().unwrap_or(0.0)),
        ),
        (
            "lightning_resistance",
            fmt_pct(val["lightning_resistance"].as_f64().unwrap_or(0.0)),
        ),
        (
            "unsupported",
            val["unsupported_modifiers"]
                .as_array()
                .map_or(0, Vec::len)
                .to_string(),
        ),
    ];
    match format {
        OutputFormat::Csv => Ok(render_kv_csv(kv)),
        OutputFormat::Auto | OutputFormat::Text => Ok(render_kv_text(kv)),
        OutputFormat::JsonPretty | OutputFormat::JsonCompact => unreachable!(),
    }
}

// ---------------------------------------------------------------------------
// 8. `pobr calc compare` (`CompareBuilds`)
// ---------------------------------------------------------------------------

pub struct CalcCompareOpts {
    pub build_a: String,
    pub build_b: String,
    pub basis: String,
    pub all_stats: bool,
    pub include_structural: bool,
    pub resolve_opts: ResolveOptions,
    pub lang: Option<String>,
}

fn format_three_state_stat(v: Option<Option<f64>>) -> String {
    match v {
        None => String::new(),
        Some(None) => "∞".to_string(),
        Some(Some(n)) => fmt_num(n),
    }
}

pub fn calc_compare(opts: &CalcCompareOpts, format: OutputFormat) -> Result<String, CliFailure> {
    let basis = match opts.basis.trim().to_ascii_lowercase().as_str() {
        "own" => ConfigBasis::Own,
        "a" => ConfigBasis::A,
        other => {
            return Err(CliFailure::bad_request(format!(
                "unknown --basis {other:?}; expected `own` or `a`"
            )));
        }
    };
    let rt = RuntimeData::load(&opts.resolve_opts, opts.lang.as_deref())?;
    let session_a = BuildDoc::load_readonly(&opts.build_a, Some(&rt))?;
    let session_b = BuildDoc::load_readonly(&opts.build_b, Some(&rt))?;
    let empty_overrides = CalcOverrides::default();
    let req_a = session_to_typed_calc_request(&session_a, &empty_overrides, &rt)?;
    let req_b = session_to_typed_calc_request(&session_b, &empty_overrides, &rt)?;

    let resp = run_plan(
        &rt,
        &PlanRequest::CompareBuilds(Box::new(CompareBuildsRequest {
            a: req_a,
            b: req_b,
            basis,
            include_structural_diff: opts.include_structural,
        })),
    )?;
    if format.is_json() {
        return format.format_json(&resp);
    }
    let PlanResponse::CompareBuilds(res) = resp else {
        return Err(CliFailure::internal("unexpected plan response kind"));
    };

    let rows: Vec<_> = res
        .stats
        .iter()
        .filter(|s| opts.all_stats || s.changed)
        .collect();

    match format {
        OutputFormat::Auto | OutputFormat::Csv => {
            let mut csv = CsvBuilder::new(&[
                "stat_id",
                "label",
                "build_a",
                "build_b",
                "delta",
                "delta_pct",
            ]);
            for row in &rows {
                let label = humanize_stat_id(&row.id);
                csv.row([
                    row.id.as_str(),
                    label.as_str(),
                    &format_three_state_stat(row.before),
                    &format_three_state_stat(row.after),
                    &row.delta.map(fmt_num).unwrap_or_default(),
                    &row.percent.map(fmt_num).unwrap_or_default(),
                ]);
            }
            Ok(csv.finish())
        }
        OutputFormat::Text => {
            let mut s = String::new();
            let _ = writeln!(
                s,
                "basis: {}",
                match res.basis {
                    ConfigBasis::Own => "own",
                    ConfigBasis::A => "a",
                }
            );
            let skill_label = |m: Option<&pobr_build::breakdown::MainSkillBreakdown>| {
                m.map(|s| rt.gem_display_name(&s.skill_id))
                    .unwrap_or_else(|| "-".to_string())
            };
            let _ = writeln!(
                s,
                "main_skill: {} -> {}",
                skill_label(res.before.main_skill.as_ref()),
                skill_label(res.after.main_skill.as_ref()),
            );
            if let Some(st) = &res.structural {
                let _ = writeln!(
                    s,
                    "structural: items={} weapons={} skills={} config={} tree=(+{} -{} ={})",
                    st.items.len(),
                    st.weapons.len(),
                    st.skills.len(),
                    st.config.len(),
                    st.tree.only_b.len(),
                    st.tree.only_a.len(),
                    st.tree.both.len(),
                );
            }
            for row in &rows {
                let a = format_three_state_stat(row.before);
                let b = format_three_state_stat(row.after);
                let delta = row
                    .delta
                    .map(|d| format!("{d:+.2}"))
                    .unwrap_or_else(|| "-".into());
                let pct = row.percent.map(fmt_pct).unwrap_or_else(|| "-".into());
                let _ = writeln!(s, "  {}: {a} -> {b} (delta={delta}, {pct})", row.id);
            }
            Ok(s)
        }
        OutputFormat::JsonPretty | OutputFormat::JsonCompact => unreachable!(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_dps_line_surfaces_minion_dps_without_changing_player_format() {
        assert_eq!(
            format_dps_line(55301.0, 55301.0, 0.0, 0.0, false),
            "dps: 55301 (hit_dps=55301)"
        );
        assert_eq!(
            format_dps_line(0.0, 0.0, 17251.7, 0.0, false),
            "dps: 17251.7 (hit_dps=0 minion_dps=17251.7)"
        );
        assert_eq!(
            format_dps_line(5000.0, 4200.0, 17251.7, 25000.0, true),
            "dps: 5000 (hit_dps=4200 minion_dps=17251.7 full_dps=25000)"
        );
    }
}
