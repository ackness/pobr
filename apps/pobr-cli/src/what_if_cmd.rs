//! Zero-residue in-memory CoW `pobr what-if`, `pobr verify`, and `pobr ablate`.
//!
//! All trial mutations clone the session in memory and recalculate directly in
//! the Rust engine; the on-disk `.pobr.json` is never touched unless `--apply`
//! is explicitly passed on `pobr what-if` (which also records an undo snapshot).

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use pobr_build::ablate::{AblateKind, AblateOptions, ablate_build};
use pobr_build::api::request::SlotItemInput;
use pobr_data::build_config::CustomModifierBlock;
use pobr_gamedata::ResolveOptions;
use serde::Serialize;

use crate::audit_cmd::check_coverage_gate;
use crate::calc_cmd::CalcOverrides;
use crate::error::CliFailure;
use crate::output::{CsvBuilder, OutputFormat};
use crate::planner_fmt::session_to_typed_calc_request;
use crate::runtime::{
    BuildDoc, RuntimeData, canonical_slot_id, fmt_num, fmt_pct, normalize_or_validate_item_text,
    parse_config_value, read_source_input,
};
use crate::session::SavedSession;

#[derive(Debug, Clone, Default)]
pub struct WhatIfOpts {
    pub build_source: String,
    /// `SLOT=FILE_OR_INLINE` entries to equip in memory.
    pub equip: Vec<String>,
    /// Slots to unequip in memory.
    pub unequip: Vec<String>,
    /// Optional reference build to borrow slots from (`--borrow-slot`).
    pub borrow_from: Option<String>,
    /// Slots to borrow from `--borrow-from` (enables per-slot attribution too).
    pub borrow_slots: Vec<String>,
    /// Passive node IDs to allocate.
    pub alloc_nodes: Vec<u32>,
    /// Passive node IDs to deallocate.
    pub dealloc_nodes: Vec<u32>,
    /// Optional character level override.
    pub level: Option<u32>,
    /// Optional active weapon set (`1..=3`).
    pub weapon_set: Option<u8>,
    /// `GROUP:IDX=LEVEL` gem level edits.
    pub gem_levels: Vec<String>,
    /// `GROUP:IDX=QUALITY` gem quality edits.
    pub gem_qualities: Vec<String>,
    /// `GROUP:IDX=BOOL` gem enable/disable edits.
    pub gem_toggles: Vec<String>,
    /// `KEY=VALUE` config input edits.
    pub configs: Vec<String>,
    /// Hypothetical custom modifier lines (stamped `hypothetical: true`).
    pub custom_mods: Vec<String>,
    /// Persist changes atomically to the build file (records undo snapshot).
    pub apply: bool,
    /// Optional output path when `--apply` is used.
    pub out: Option<PathBuf>,
    /// Coverage gate acknowledgement key for `--apply`.
    pub ack_coverage: Option<String>,
    /// Explicit user-authorized bypass of coverage gate for `--apply`.
    pub autonomous: bool,
    pub overrides: CalcOverrides,
    pub resolve_opts: ResolveOptions,
    pub lang: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct MetricDelta {
    pub stat: String,
    pub before: f64,
    pub after: f64,
    pub delta: f64,
    pub delta_pct: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct BorrowPieceAttribution {
    pub slot: String,
    pub dps_delta_pct: f64,
    pub ehp_delta_pct: f64,
    pub life_delta: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct WhatIfReport {
    pub ok: bool,
    pub applied: bool,
    pub hypothetical: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hypothetical_note: Option<&'static str>,
    pub no_op: bool,
    pub changes: Vec<String>,
    pub deltas: Vec<MetricDelta>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub per_piece_borrow: Vec<BorrowPieceAttribution>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

const KEY_STATS: &[&str] = &[
    "CombinedDPS",
    "TotalDPS",
    "TotalEHP",
    "Life",
    "EnergyShield",
    "Mana",
    "SpiritUnreserved",
    "FireResist",
    "ColdResist",
    "LightningResist",
    "ChaosResist",
    "PhysicalMaxHit",
];

fn eval_key_stats(
    session: &SavedSession,
    overrides: &CalcOverrides,
    rt: &RuntimeData,
) -> Result<std::collections::BTreeMap<String, f64>, CliFailure> {
    let mut req = crate::calc_cmd::session_to_calc_request(session, overrides, rt)?;
    if let Some(obj) = req.as_object_mut() {
        obj.insert("breakdowns".into(), serde_json::json!([]));
    }
    let raw = pobr_build::api::calculate::calculate_build_json(
        &req.to_string(),
        || Ok(std::rc::Rc::clone(&rt.data)),
        || Ok(std::rc::Rc::clone(&rt.game)),
        env!("CARGO_PKG_VERSION"),
        |text| rt.localize_input(text),
    )?;
    let val: serde_json::Value = serde_json::from_str(&raw)?;
    let mut map = std::collections::BTreeMap::new();
    if let Some(stats) = val.get("stats").and_then(serde_json::Value::as_array) {
        for st in stats {
            let Some(id) = st.get("id").and_then(serde_json::Value::as_str) else {
                continue;
            };
            if let Some(v) = st.get("value").and_then(serde_json::Value::as_f64)
                && v.is_finite()
            {
                map.insert(id.to_string(), v);
            }
        }
    }
    if let Some(full) = val
        .get("full_dps")
        .and_then(|f| f.get("dps"))
        .and_then(serde_json::Value::as_f64)
        && full.is_finite()
    {
        map.insert("FullDPS".to_string(), full);
    }
    Ok(map)
}

fn parse_gem_selector(spec: &str) -> Result<(usize, usize, &str), CliFailure> {
    let (lhs, val) = spec.split_once('=').ok_or_else(|| {
        CliFailure::bad_request(format!("expected `GROUP:INDEX=VALUE`, got {spec:?}"))
    })?;
    let (g_str, i_str) = lhs.split_once(':').ok_or_else(|| {
        CliFailure::bad_request(format!("expected `GROUP:INDEX=VALUE`, got {spec:?}"))
    })?;
    let g: usize = g_str
        .trim()
        .parse()
        .map_err(|_| CliFailure::bad_request(format!("invalid group index {g_str:?}")))?;
    let i: usize = i_str
        .trim()
        .parse()
        .map_err(|_| CliFailure::bad_request(format!("invalid gem index {i_str:?}")))?;
    Ok((g, i, val.trim()))
}

fn set_slot_item(session: &mut SavedSession, slot: &str, text: String) {
    if let Some(existing) = session
        .state
        .items
        .iter_mut()
        .find(|i| i.slot.eq_ignore_ascii_case(slot))
    {
        existing.text = text;
    } else {
        session.state.items.push(SlotItemInput {
            slot: slot.to_string(),
            text,
        });
    }
}

fn apply_what_if_mutations(
    session: &mut SavedSession,
    opts: &WhatIfOpts,
    rt: &RuntimeData,
    ref_session: Option<&SavedSession>,
) -> Result<Vec<String>, CliFailure> {
    let mut changes = Vec::new();

    for spec in &opts.equip {
        let (raw_slot, src) = spec.split_once('=').ok_or_else(|| {
            CliFailure::bad_request(format!("--equip expects `SLOT=FILE_OR_TEXT`, got {spec:?}"))
        })?;
        let slot = canonical_slot_id(raw_slot)?;
        let (raw_text, _) = read_source_input(src.trim())?;
        let normalized = normalize_or_validate_item_text(&raw_text, rt, Some(&slot))?;
        set_slot_item(session, &slot, normalized);
        changes.push(format!("equip {slot}"));
    }

    for raw_slot in &opts.unequip {
        let slot = canonical_slot_id(raw_slot)?;
        let before = session.state.items.len();
        session
            .state
            .items
            .retain(|i| !i.slot.eq_ignore_ascii_case(&slot));
        if session.state.items.len() != before {
            changes.push(format!("unequip {slot}"));
        }
    }

    if let Some(ref_s) = ref_session {
        for raw_slot in &opts.borrow_slots {
            let slot = canonical_slot_id(raw_slot)?;
            let borrowed = ref_s
                .state
                .items
                .iter()
                .find(|i| i.slot.eq_ignore_ascii_case(&slot))
                .ok_or_else(|| {
                    CliFailure::bad_request(format!(
                        "reference build has no equipped item in slot `{slot}`"
                    ))
                    .with_slot(&slot)
                })?;
            set_slot_item(session, &slot, borrowed.text.clone());
            changes.push(format!("borrow {slot}"));
        }
    }

    for &node in &opts.alloc_nodes {
        if !session.state.allocated_nodes.contains(&node) {
            session.state.allocated_nodes.push(node);
            changes.push(format!("alloc_node {node}"));
        }
    }

    for &node in &opts.dealloc_nodes {
        let before = session.state.allocated_nodes.len();
        session.state.allocated_nodes.retain(|&n| n != node);
        if session.state.allocated_nodes.len() != before {
            changes.push(format!("dealloc_node {node}"));
        }
    }

    if let Some(lvl) = opts.level {
        if !(1..=100).contains(&lvl) {
            return Err(CliFailure::bad_request(format!(
                "--level must be 1..=100, got {lvl}"
            )));
        }
        session.state.character.level = lvl;
        changes.push(format!("level={lvl}"));
    }

    if let Some(ws) = opts.weapon_set {
        if !(1..=3).contains(&ws) {
            return Err(CliFailure::bad_request(format!(
                "--weapon-set must be 1, 2, or 3, got {ws}"
            )));
        }
        session.switch_weapon_set(ws);
        changes.push(format!("weapon_set={ws}"));
    }

    for spec in &opts.gem_levels {
        let (g, i, v) = parse_gem_selector(spec)?;
        let lvl: u32 = v
            .parse()
            .map_err(|_| CliFailure::bad_request(format!("invalid gem level {v:?}")))?;
        let gem = session
            .state
            .socket_groups
            .get_mut(g)
            .and_then(|gr| gr.gems.get_mut(i))
            .ok_or_else(|| CliFailure::bad_request(format!("gem {g}:{i} out of range")))?;
        gem.level = lvl;
        changes.push(format!("gem {g}:{i} level={lvl}"));
    }

    for spec in &opts.gem_qualities {
        let (g, i, v) = parse_gem_selector(spec)?;
        let q: u32 = v
            .parse()
            .map_err(|_| CliFailure::bad_request(format!("invalid gem quality {v:?}")))?;
        let gem = session
            .state
            .socket_groups
            .get_mut(g)
            .and_then(|gr| gr.gems.get_mut(i))
            .ok_or_else(|| CliFailure::bad_request(format!("gem {g}:{i} out of range")))?;
        gem.quality = q;
        changes.push(format!("gem {g}:{i} quality={q}"));
    }

    for spec in &opts.gem_toggles {
        let (g, i, v) = parse_gem_selector(spec)?;
        let enabled = match v.to_ascii_lowercase().as_str() {
            "true" | "1" | "on" | "yes" => true,
            "false" | "0" | "off" | "no" => false,
            _ => {
                return Err(CliFailure::bad_request(format!(
                    "invalid boolean {v:?} in --gem-toggle"
                )));
            }
        };
        let gem = session
            .state
            .socket_groups
            .get_mut(g)
            .and_then(|gr| gr.gems.get_mut(i))
            .ok_or_else(|| CliFailure::bad_request(format!("gem {g}:{i} out of range")))?;
        gem.enabled = enabled;
        changes.push(format!("gem {g}:{i} enabled={enabled}"));
    }

    for kv in &opts.configs {
        let (k, raw_v) = kv.split_once('=').ok_or_else(|| {
            CliFailure::bad_request(format!("--config expects `KEY=VALUE`, got {kv:?}"))
        })?;
        let parsed = parse_config_value(raw_v, None)?;
        session
            .state
            .params
            .config_inputs
            .insert(k.trim().to_string(), parsed);
        changes.push(format!("config {}={}", k.trim(), raw_v.trim()));
    }

    if !opts.custom_mods.is_empty() {
        let blocks = session
            .state
            .params
            .custom_modifier_blocks
            .get_or_insert_with(Vec::new);
        blocks.push(CustomModifierBlock {
            title: "[hypothetical what-if]".to_string(),
            enabled: true,
            text: opts.custom_mods.join("\n"),
        });
        changes.push(format!("custom_mods(+{})", opts.custom_mods.len()));
    }

    Ok(changes)
}

fn pct_change(before: f64, after: f64) -> f64 {
    if before.abs() > 1e-9 {
        ((after - before) / before) * 100.0
    } else if after.abs() > 1e-9 {
        100.0
    } else {
        0.0
    }
}

pub fn run_what_if(opts: &WhatIfOpts, format: OutputFormat) -> Result<String, CliFailure> {
    if !opts.borrow_slots.is_empty() && opts.borrow_from.is_none() {
        return Err(CliFailure::bad_request(
            "`--borrow-slot` requires `--borrow-from <OTHER_BUILD>`",
        ));
    }
    let rt = RuntimeData::load(&opts.resolve_opts, opts.lang.as_deref())?;
    // When `--apply` is active, open and lock the editable build BEFORE reading
    // or simulating so concurrent CLI commands cannot save intervening edits
    // that would later be overwritten.
    let mut editable_doc = if opts.apply {
        Some(BuildDoc::open_editable(&opts.build_source)?)
    } else {
        None
    };
    let base_session = match editable_doc.as_ref() {
        Some(doc) => doc.session()?.clone(),
        None => BuildDoc::load_readonly(&opts.build_source, Some(&rt))?,
    };
    let ref_session = match &opts.borrow_from {
        Some(src) => Some(BuildDoc::load_readonly(src, Some(&rt))?),
        None => None,
    };

    if opts.apply {
        check_coverage_gate(
            &base_session,
            &rt,
            &opts.overrides,
            opts.ack_coverage.as_deref(),
            opts.autonomous,
        )?;
    }

    let before_map = eval_key_stats(&base_session, &opts.overrides, &rt)?;
    let mut trial = base_session.clone();
    let changes = apply_what_if_mutations(&mut trial, opts, &rt, ref_session.as_ref())?;
    if changes.is_empty() {
        return Err(CliFailure::bad_request(
            "no what-if changes were specified (pass --equip, --unequip, --borrow-slot, --alloc-node, --dealloc-node, --level, --weapon-set, --gem-*, --config, or --custom-mod)",
        ));
    }
    trial.validate()?;
    let after_map = eval_key_stats(&trial, &opts.overrides, &rt)?;

    let mut deltas = Vec::new();
    let mut any_changed = false;
    for &stat in KEY_STATS {
        let b = before_map.get(stat).copied().unwrap_or(0.0);
        let a = after_map.get(stat).copied().unwrap_or(0.0);
        let d = a - b;
        if d.abs() > 1e-6 {
            any_changed = true;
        }
        deltas.push(MetricDelta {
            stat: stat.to_string(),
            before: b,
            after: a,
            delta: d,
            delta_pct: pct_change(b, a),
        });
    }

    // Per-slot borrow attribution when borrowing 2+ slots
    let mut per_piece = Vec::new();
    if let Some(ref_s) = ref_session.as_ref()
        && opts.borrow_slots.len() >= 2
    {
        let base_dps = before_map
            .get("CombinedDPS")
            .copied()
            .filter(|&v| v > 0.0)
            .or_else(|| before_map.get("TotalDPS").copied())
            .unwrap_or(0.0);
        let base_ehp = before_map.get("TotalEHP").copied().unwrap_or(0.0);
        let base_life = before_map.get("Life").copied().unwrap_or(0.0);
        for raw_slot in &opts.borrow_slots {
            let slot = canonical_slot_id(raw_slot)?;
            if let Some(borrowed) = ref_s
                .state
                .items
                .iter()
                .find(|i| i.slot.eq_ignore_ascii_case(&slot))
            {
                let mut piece = base_session.clone();
                set_slot_item(&mut piece, &slot, borrowed.text.clone());
                if let Ok(m) = eval_key_stats(&piece, &opts.overrides, &rt) {
                    let dps = m
                        .get("CombinedDPS")
                        .copied()
                        .filter(|&v| v > 0.0)
                        .or_else(|| m.get("TotalDPS").copied())
                        .unwrap_or(0.0);
                    let ehp = m.get("TotalEHP").copied().unwrap_or(0.0);
                    let life = m.get("Life").copied().unwrap_or(0.0);
                    per_piece.push(BorrowPieceAttribution {
                        slot,
                        dps_delta_pct: pct_change(base_dps, dps),
                        ehp_delta_pct: pct_change(base_ehp, ehp),
                        life_delta: life - base_life,
                    });
                }
            }
        }
    }

    let persisted_path = if let Some(editable) = editable_doc.as_mut() {
        *editable.session_mut()? = trial;
        let (dest, _) = editable.persist_with_op(opts.out.as_deref(), false, "what-if")?;
        dest.map(|p| p.display().to_string())
    } else {
        None
    };

    let hypothetical = !opts.custom_mods.is_empty();
    let report = WhatIfReport {
        ok: true,
        applied: opts.apply,
        hypothetical,
        hypothetical_note: hypothetical
            .then_some("[hypothetical custom-mod simulation, not native item/tree calculation]"),
        no_op: !any_changed,
        changes,
        deltas,
        per_piece_borrow: per_piece,
        path: persisted_path,
    };

    if format.is_json() {
        return format.format_json(&report);
    }

    match format {
        OutputFormat::Auto | OutputFormat::Csv => {
            let mut csv = CsvBuilder::new(&["stat", "before", "after", "delta", "delta_pct"]);
            for row in &report.deltas {
                if row.delta.abs() < 1e-6
                    && !matches!(row.stat.as_str(), "CombinedDPS" | "TotalEHP" | "Life")
                {
                    continue;
                }
                csv.row([
                    row.stat.as_str(),
                    &fmt_num(row.before),
                    &fmt_num(row.after),
                    &fmt_num(row.delta),
                    &fmt_pct(row.delta_pct),
                ]);
            }
            Ok(csv.finish())
        }
        OutputFormat::Text => {
            let mut s = String::new();
            let _ = writeln!(
                s,
                "what-if (applied={}, no_op={}, changes=[{}])",
                report.applied,
                report.no_op,
                report.changes.join(", ")
            );
            if let Some(note) = report.hypothetical_note {
                let _ = writeln!(s, "note: {note}");
            }
            for row in &report.deltas {
                if row.delta.abs() < 1e-6
                    && !matches!(row.stat.as_str(), "CombinedDPS" | "TotalEHP" | "Life")
                {
                    continue;
                }
                let _ = writeln!(
                    s,
                    "  {:<18} {} -> {} ({:+} / {})",
                    row.stat,
                    fmt_num(row.before),
                    fmt_num(row.after),
                    row.delta,
                    fmt_pct(row.delta_pct)
                );
            }
            if !report.per_piece_borrow.is_empty() {
                let _ = writeln!(s, "per_piece_borrow:");
                for p in &report.per_piece_borrow {
                    let _ = writeln!(
                        s,
                        "  - {}: dps={} ehp={} life={:+}",
                        p.slot,
                        fmt_pct(p.dps_delta_pct),
                        fmt_pct(p.ehp_delta_pct),
                        p.life_delta
                    );
                }
            }
            Ok(s)
        }
        OutputFormat::JsonPretty | OutputFormat::JsonCompact => unreachable!(),
    }
}

// ---------------------------------------------------------------------------
// `pobr verify` — predict first, then assert against real engine math
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ExpectDirection {
    Up,
    Down,
    Flat,
}

#[derive(Debug, Clone, Serialize)]
pub struct VerifyReport {
    pub ok: bool,
    pub met: bool,
    pub expected: ExpectDirection,
    pub actual: ExpectDirection,
    pub metric: String,
    pub before: f64,
    pub after: f64,
    pub delta: f64,
    pub delta_pct: f64,
    pub tolerance_pct: f64,
    pub changes: Vec<String>,
}

pub fn run_verify(
    mut opts: WhatIfOpts,
    expect: ExpectDirection,
    metric: &str,
    tolerance_pct: f64,
    fail_on_mismatch: bool,
    format: OutputFormat,
) -> Result<String, CliFailure> {
    opts.apply = false;
    let rt = RuntimeData::load(&opts.resolve_opts, opts.lang.as_deref())?;
    let base_session = BuildDoc::load_readonly(&opts.build_source, Some(&rt))?;
    let ref_session = match &opts.borrow_from {
        Some(src) => Some(BuildDoc::load_readonly(src, Some(&rt))?),
        None => None,
    };

    let before_map = eval_key_stats(&base_session, &opts.overrides, &rt)?;
    let mut trial = base_session.clone();
    let changes = apply_what_if_mutations(&mut trial, &opts, &rt, ref_session.as_ref())?;
    if changes.is_empty() {
        return Err(CliFailure::bad_request(
            "no mutation specified for `pobr verify`",
        ));
    }
    trial.validate()?;
    let after_map = eval_key_stats(&trial, &opts.overrides, &rt)?;

    let metric_key = match metric.trim().to_ascii_lowercase().as_str() {
        "" | "dps" => {
            if before_map.get("FullDPS").copied().unwrap_or(0.0) > 0.0 {
                "FullDPS".to_string()
            } else if before_map.get("CombinedDPS").copied().unwrap_or(0.0) > 0.0
                || after_map.get("CombinedDPS").copied().unwrap_or(0.0) > 0.0
            {
                "CombinedDPS".to_string()
            } else {
                "TotalDPS".to_string()
            }
        }
        "ehp" => "TotalEHP".to_string(),
        "life" => "Life".to_string(),
        "es" | "energyshield" => "EnergyShield".to_string(),
        _ => metric.trim().to_string(),
    };

    let before = before_map.get(&metric_key).copied().unwrap_or(0.0);
    let after = after_map.get(&metric_key).copied().unwrap_or(0.0);
    let delta = after - before;
    let delta_pct = pct_change(before, after);
    let actual = if delta_pct.abs() <= tolerance_pct
        && delta.abs() <= 1e-6_f64.max(before.abs() * tolerance_pct / 100.0)
    {
        ExpectDirection::Flat
    } else if delta > 0.0 {
        ExpectDirection::Up
    } else {
        ExpectDirection::Down
    };
    let met = actual == expect;

    if !met && fail_on_mismatch {
        return Err(CliFailure::expectation_mismatch(format!(
            "verify failed for `{metric_key}`: expected {:?}, got {:?} ({} -> {}, {})",
            expect,
            actual,
            fmt_num(before),
            fmt_num(after),
            fmt_pct(delta_pct)
        )));
    }

    let report = VerifyReport {
        ok: true,
        met,
        expected: expect,
        actual,
        metric: metric_key,
        before,
        after,
        delta,
        delta_pct,
        tolerance_pct,
        changes,
    };

    if format.is_json() {
        return format.format_json(&report);
    }

    let mut s = String::new();
    let _ = writeln!(
        s,
        "verify: met={} expected={:?} actual={:?} metric={} {} -> {} ({})",
        report.met,
        report.expected,
        report.actual,
        report.metric,
        fmt_num(report.before),
        fmt_num(report.after),
        fmt_pct(report.delta_pct)
    );
    let _ = writeln!(s, "changes: {}", report.changes.join(", "));
    Ok(s)
}

// ---------------------------------------------------------------------------
// `pobr ablate` — multi-dimensional removal loss + pairwise synergy
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum AblateKindArg {
    All,
    Node,
    Gem,
    Item,
    Affix,
    Config,
}

impl From<AblateKindArg> for AblateKind {
    fn from(v: AblateKindArg) -> Self {
        match v {
            AblateKindArg::All => Self::All,
            AblateKindArg::Node => Self::Node,
            AblateKindArg::Gem => Self::Gem,
            AblateKindArg::Item => Self::Item,
            AblateKindArg::Affix => Self::Affix,
            AblateKindArg::Config => Self::Config,
        }
    }
}

pub struct AblateCmdOpts {
    pub build_source: String,
    pub kind: AblateKindArg,
    pub metric: String,
    pub equip_slot: Option<String>,
    pub top: usize,
    pub pairs: usize,
    pub max_singles: usize,
    pub overrides: CalcOverrides,
    pub resolve_opts: ResolveOptions,
    pub lang: Option<String>,
}

pub fn run_ablate(opts: &AblateCmdOpts, format: OutputFormat) -> Result<String, CliFailure> {
    let rt = RuntimeData::load(&opts.resolve_opts, opts.lang.as_deref())?;
    let session = BuildDoc::load_readonly(&opts.build_source, Some(&rt))?;
    let calc_req = session_to_typed_calc_request(&session, &opts.overrides, &rt)?;
    let slot_filter = opts
        .equip_slot
        .as_deref()
        .map(canonical_slot_id)
        .transpose()?;
    let report = ablate_build(
        &calc_req,
        &rt.data,
        &AblateOptions {
            kind: opts.kind.into(),
            metric: opts.metric.clone(),
            equip_slot: slot_filter,
            top: opts.top,
            pairs: opts.pairs,
            max_singles: opts.max_singles,
        },
        |s| rt.localize_input(s),
    )?;

    if format.is_json() {
        return format.format_json(&report);
    }

    match format {
        OutputFormat::Auto | OutputFormat::Csv => {
            let mut csv = CsvBuilder::new(&[
                "rank", "kind", "id", "label", "loss", "loss_pct", "orphaned",
            ]);
            for (i, e) in report.entries.iter().enumerate() {
                csv.row([
                    &(i + 1).to_string(),
                    e.kind,
                    e.id.as_str(),
                    e.label.as_str(),
                    &fmt_num(e.loss),
                    &fmt_pct(e.loss_pct),
                    &e.orphaned_nodes.map(|n| n.to_string()).unwrap_or_default(),
                ]);
            }
            for p in &report.pairs {
                csv.row([
                    "pair",
                    "synergy",
                    &format!("{}+{}", p.a_id, p.b_id),
                    &format!("{} + {}", p.a_label, p.b_label),
                    &fmt_num(p.interaction),
                    &fmt_pct(p.interaction_pct),
                    "",
                ]);
            }
            Ok(csv.finish())
        }
        OutputFormat::Text => {
            let mut s = String::new();
            let _ = writeln!(
                s,
                "ablate: metric={} baseline={} evaluated={}/{} complete={}",
                report.metric,
                fmt_num(report.baseline),
                report.evaluated_singles,
                report.total_candidates,
                report.complete
            );
            for (i, e) in report.entries.iter().enumerate() {
                let orphan = e
                    .orphaned_nodes
                    .filter(|&n| n > 0)
                    .map(|n| format!(" (+{n} orphaned)"))
                    .unwrap_or_default();
                let _ = writeln!(
                    s,
                    "  #{:<2} [{}] {} -> loss={} ({}){orphan}",
                    i + 1,
                    e.kind,
                    e.label,
                    fmt_num(e.loss),
                    fmt_pct(e.loss_pct)
                );
            }
            if !report.pairs.is_empty() {
                let _ = writeln!(s, "pairwise_synergies:");
                for p in &report.pairs {
                    let _ = writeln!(
                        s,
                        "  - {} + {}: pair_loss={} vs sum={} -> interaction={} ({})",
                        p.a_label,
                        p.b_label,
                        fmt_num(p.pair_loss),
                        fmt_num(p.loss_a + p.loss_b),
                        fmt_num(p.interaction),
                        fmt_pct(p.interaction_pct)
                    );
                }
            }
            Ok(s)
        }
        OutputFormat::JsonPretty | OutputFormat::JsonCompact => unreachable!(),
    }
}

/// Remove an unused mutable warning when `what_if` is invoked on read-only targets.
#[allow(dead_code)]
fn _ensure_path_exists(p: &Path) -> bool {
    p.is_file()
}
