//! Shared planner dispatch, objective parsing, slot resolution, and CSV/text
//! formatting helpers used across `optimize`, `trade`, `item`, `calc`, and `config`.

use std::collections::{BTreeMap, BTreeSet};

use pobr_build::api::planner::{PlanRequest, PlanResponse, plan_with_game};
use pobr_build::api::request::CalculateBuildRequest;
use pobr_build::planner::equipment::{
    DOLL_SLOTS, LIMB_SLOTS, UTILITY_SLOTS, coin_slots_for, squire_slots_for,
};
use pobr_build::planner::objective::{Objective, objective_preset};
use pobr_data::catalog::PassiveNodeKind;

use crate::calc_cmd::{CalcOverrides, session_to_calc_request};
use crate::error::CliFailure;
use crate::runtime::{RuntimeData, canonical_slot_id};
use crate::session::SavedSession;

/// Executes a typed [`PlanRequest`] against loaded [`RuntimeData`] (`BuildData` + `GameData`).
pub(crate) fn run_plan(rt: &RuntimeData, req: &PlanRequest) -> Result<PlanResponse, CliFailure> {
    plan_with_game(&rt.data, Some(&rt.game), req, |text| {
        rt.localize_input(text)
    })
    .map_err(CliFailure::from)
}

/// Converts a [`SavedSession`] plus ephemeral CLI overrides into a typed [`CalculateBuildRequest`].
pub(crate) fn session_to_typed_calc_request(
    session: &SavedSession,
    overrides: &CalcOverrides,
    rt: &RuntimeData,
) -> Result<CalculateBuildRequest, CliFailure> {
    let val = session_to_calc_request(session, overrides, rt)?;
    serde_json::from_value(val)
        .map_err(|e| CliFailure::bad_request(format!("build calc request: {e}")))
}

fn validate_display_stat_id(id: &str) -> Result<(), CliFailure> {
    let valid = id == pobr_build::api::request::MAIN_MINION_DPS
        || pobr_build::display_catalog_ref()
            .iter()
            .any(|d| d.id.as_str() == id);
    if valid {
        Ok(())
    } else {
        Err(CliFailure::bad_request(format!(
            "unknown display stat ID {id:?} in --objective; run `pobr catalog display-stats` to see valid IDs"
        )))
    }
}

fn validate_objective(obj: &Objective) -> Result<(), CliFailure> {
    validate_display_stat_id(&obj.stat)?;
    if let Some(per) = &obj.per {
        validate_display_stat_id(per)?;
    }
    if let Some(sec) = &obj.secondary_stat {
        validate_display_stat_id(sec)?;
    }
    for c in &obj.constraints {
        validate_display_stat_id(&c.stat)?;
    }
    for s in &obj.soft_minimums {
        validate_display_stat_id(&s.stat)?;
    }
    Ok(())
}

/// Parses `--objective`:
/// - `None` -> default (`TotalDPS`)
/// - JSON object `{...}` -> full [`Objective`] with custom `per`/`secondary_stat`/`constraints`/`soft_minimums`
/// - Named preset (`dps`, `balanced`, `dpsPerMana`/`dps-per-mana`, `life`, `ehp`)
/// - Arbitrary display stat ID (e.g. `CombinedDPS`, `EnergyShield`, `Armour`)
pub(crate) fn parse_objective(raw: Option<&str>) -> Result<Objective, CliFailure> {
    let Some(text) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(Objective::default());
    };
    if text.starts_with('{') {
        let obj = serde_json::from_str::<Objective>(text)
            .map_err(|e| CliFailure::bad_request(format!("invalid --objective JSON: {e}")))?;
        validate_objective(&obj)?;
        return Ok(obj);
    }
    let normalized = text.replace(['-', '_'], "");
    if let Some(preset) = objective_preset(&normalized).or_else(|| objective_preset(text)) {
        return Ok(preset);
    }
    let obj = Objective {
        stat: text.to_string(),
        ..Default::default()
    };
    validate_objective(&obj)?;
    Ok(obj)
}

/// Percentage delta `(after - before) / before * 100`, returning `0.0` when `before` is zero/non-finite.
pub(crate) fn pct_delta(after: f64, before: f64) -> f64 {
    if before.is_finite() && after.is_finite() && before.abs() > f64::EPSILON {
        ((after - before) / before) * 100.0
    } else {
        0.0
    }
}

pub(crate) fn objective_dps_key<'a>(
    baseline: &BTreeMap<String, f64>,
    objective: &'a Objective,
) -> &'a str {
    if pobr_build::api::request::is_full_dps_stat(&objective.stat) {
        &objective.stat
    } else {
        dps_stat_key(baseline)
    }
}

/// Selects the primary DPS stat key (`MainMinionDPS` for summoner builds when `TotalDPS` is zero).
pub(crate) fn dps_stat_key(baseline: &BTreeMap<String, f64>) -> &'static str {
    let total = baseline.get("TotalDPS").copied().unwrap_or(0.0);
    let minion = baseline.get("MainMinionDPS").copied().unwrap_or(0.0);
    if total <= 0.0 && minion > 0.0 {
        "MainMinionDPS"
    } else {
        "TotalDPS"
    }
}

pub(crate) fn stat_or_zero(stats: &BTreeMap<String, f64>, key: &str) -> f64 {
    stats.get(key).copied().unwrap_or(0.0)
}

/// Formats passive node IDs concisely as `id:Name; id2:Name2` (no commas, clean CSV cell).
pub(crate) fn format_node_list(ids: &[u32], rt: &RuntimeData) -> String {
    ids.iter()
        .map(|&id| {
            rt.data
                .passive_nodes
                .get(&id)
                .and_then(|n| n.name.as_deref())
                .filter(|name| !name.is_empty())
                .map_or_else(|| id.to_string(), |name| format!("{id}:{name}"))
        })
        .collect::<Vec<_>>()
        .join("; ")
}

/// Normalizes equipment/utility/jewel planner/trade slot names (`Jewel@<node>`, `Flask 1..2`,
/// `Charm 1..6`, and all standard/limb/squire equipment slot IDs). Rejects `"gems"`; use
/// [`canonical_priority_slot`] for `pobr optimize priority`.
pub(crate) fn canonical_planner_slot(raw: &str) -> Result<String, CliFailure> {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed
        .strip_prefix("Jewel@")
        .or_else(|| trimmed.strip_prefix("jewel@"))
    {
        let node_id: u32 = rest.parse().map_err(|_| {
            CliFailure::bad_request(format!("invalid jewel socket slot: {raw}")).with_slot(trimmed)
        })?;
        return Ok(format!("Jewel@{node_id}"));
    }
    let lower = trimmed.to_ascii_lowercase().replace(['_', '-'], " ");
    match lower.as_str() {
        "flask 1" | "flask1" => return Ok("Flask 1".to_string()),
        "flask 2" | "flask2" => return Ok("Flask 2".to_string()),
        "charm 1" | "charm1" => return Ok("Charm 1".to_string()),
        "charm 2" | "charm2" => return Ok("Charm 2".to_string()),
        "charm 3" | "charm3" => return Ok("Charm 3".to_string()),
        "charm 4" | "charm4" => return Ok("Charm 4".to_string()),
        "charm 5" | "charm5" => return Ok("Charm 5".to_string()),
        "charm 6" | "charm6" => return Ok("Charm 6".to_string()),
        _ => {}
    }
    canonical_slot_id(trimmed)
}

/// Normalizes slot selectors for `pobr optimize priority`, which additionally accepts `"gems"`.
pub(crate) fn canonical_priority_slot(raw: &str) -> Result<String, CliFailure> {
    if raw.trim().eq_ignore_ascii_case("gems") {
        return Ok("gems".to_string());
    }
    canonical_planner_slot(raw)
}

/// Derives all candidate equipment/utility/jewel/limb slots for `pobr item fit`
/// when `--slots` is omitted.
pub(crate) fn default_fit_slots(
    session: &SavedSession,
    calc_req: &CalculateBuildRequest,
    rt: &RuntimeData,
) -> Vec<String> {
    let mut slots: Vec<String> = Vec::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut push = |slot: String| {
        if seen.insert(slot.clone()) {
            slots.push(slot);
        }
    };

    for &s in DOLL_SLOTS {
        push(s.to_string());
    }
    for item in &session.state.items {
        push(item.slot.clone());
    }

    let stored_item_slots: Vec<&str> = session
        .state
        .items
        .iter()
        .map(|i| i.slot.as_str())
        .collect();
    for &s in &coin_slots_for(&session.state.allocated_nodes, &stored_item_slots) {
        push(s.to_string());
    }
    for &s in UTILITY_SLOTS {
        push(s.to_string());
    }
    for &s in &squire_slots_for(
        &session.state.allocated_nodes,
        calc_req.socket_groups.as_deref().unwrap_or(&[]),
        session.state.squire_items.as_deref().unwrap_or(&[]),
    ) {
        push(s.to_string());
    }
    for &node_id in &session.state.allocated_nodes {
        if rt
            .data
            .passive_nodes
            .get(&node_id)
            .is_some_and(|n| n.kind == PassiveNodeKind::JewelSocket)
        {
            push(format!("Jewel@{node_id}"));
        }
    }
    for j in &session.state.jewels {
        push(format!("Jewel@{}", j.socket_node));
    }
    for &s in LIMB_SLOTS {
        push(s.to_string());
    }
    slots
}

/// Derives default priority slots for `pobr optimize priority` when `--slots` is omitted:
/// every equipped doll slot (or all `DOLL_SLOTS` if naked) plus `"gems"`.
pub(crate) fn default_priority_slots(session: &SavedSession) -> Vec<String> {
    let mut slots: Vec<String> = Vec::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    for item in &session.state.items {
        if DOLL_SLOTS.contains(&item.slot.as_str()) && seen.insert(item.slot.clone()) {
            slots.push(item.slot.clone());
        }
    }
    if slots.is_empty() {
        for &s in DOLL_SLOTS {
            slots.push(s.to_string());
        }
    }
    if !session.state.socket_groups.is_empty() {
        slots.push("gems".to_string());
    }
    slots
}

fn is_item_class_header(trimmed: &str) -> bool {
    const PREFIXES: &[&str] = &[
        "Item Class:",
        "物品类别:",
        "物品类别：",
        "物品類別:",
        "物品類別：",
        "物品種類:",
        "物品種類：",
    ];
    PREFIXES.iter().any(|p| trimmed.starts_with(p))
}

fn is_item_rarity_header(trimmed: &str) -> bool {
    const PREFIXES: &[&str] = &["Rarity:", "稀有度:", "稀有度："];
    PREFIXES.iter().any(|p| trimmed.starts_with(p))
}

/// Splits raw text containing one or more PoB items separated by `===` lines
/// or consecutive pasted `Item Class:` / `Rarity:` (EN or ZH) headers.
pub(crate) fn split_raw_items(raw: &str) -> Vec<String> {
    let mut items = Vec::new();
    let mut current: Vec<&str> = Vec::new();
    let mut seen_rarity = false;
    let flush = |items: &mut Vec<String>, current: &mut Vec<&str>, seen_rarity: &mut bool| {
        let chunk = current.join("\n").trim().to_string();
        if !chunk.is_empty() {
            items.push(chunk);
        }
        current.clear();
        *seen_rarity = false;
    };
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed == "===" {
            flush(&mut items, &mut current, &mut seen_rarity);
            continue;
        }
        let is_header = is_item_class_header(trimmed) || is_item_rarity_header(trimmed);
        if is_header && seen_rarity {
            flush(&mut items, &mut current, &mut seen_rarity);
        }
        if is_item_rarity_header(trimmed) {
            seen_rarity = true;
        }
        current.push(line);
    }
    flush(&mut items, &mut current, &mut seen_rarity);
    items
}

/// Classifies an [`Objective`] as pure-DPS, pure-EHP, or other (used to avoid mislabeling
/// non-DPS/non-EHP `gain_percent` values in `dps_pct`/`ehp_pct` CSV columns).
pub(crate) fn single_affix_gain_columns(
    objective: &Objective,
    gain_percent: f64,
) -> (String, String) {
    if objective.secondary_stat.is_some() || objective.per.is_some() {
        return (String::new(), String::new());
    }
    match objective.stat.as_str() {
        "TotalDPS" | "CombinedDPS" | "MainMinionDPS" | "FullDPS" => {
            (crate::runtime::fmt_num(gain_percent), String::new())
        }
        "TotalEHP" => (String::new(), crate::runtime::fmt_num(gain_percent)),
        _ => (String::new(), String::new()),
    }
}
