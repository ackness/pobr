//! `pobr craft` subcommands: `inspect`, `odds`, and `sweetspot` over PoBR's
//! official `TradeCatalog` (`overlay/trade_catalog.json`). 100% pure Rust, offline.

use std::fmt::Write as _;

use pobr_build::craft_odds::{
    AffixSlotFilter, CraftLever, CraftOddsOptions, compute_craft_odds, compute_craft_sweetspot,
    craft_inspect, craft_odds_from_item_and_catalog,
};
use pobr_build::planner::load_trade_catalog;
use pobr_gamedata::ResolveOptions;

use crate::error::CliFailure;
use crate::output::{CsvBuilder, OutputFormat};
use crate::runtime::{RuntimeData, fmt_num, read_text_or_file};

pub struct CraftInspectOpts {
    pub file_or_dash: Option<String>,
    pub inline: Option<String>,
    pub resolve_opts: ResolveOptions,
    pub lang: Option<String>,
}

pub fn run_craft_inspect(
    opts: &CraftInspectOpts,
    format: OutputFormat,
) -> Result<String, CliFailure> {
    let rt = RuntimeData::load(&opts.resolve_opts, opts.lang.as_deref())?;
    let raw = read_text_or_file(opts.file_or_dash.as_deref(), opts.inline.as_deref())?;
    let localized = rt.localize_input(&raw);
    let report = craft_inspect(&localized, &rt.data, &rt.game)?;
    if format.is_json() {
        return format.format_json(&report);
    }
    if format.is_csv() {
        let mut csv =
            CsvBuilder::new(&["bucket", "affix_kind", "matched_group", "min_ilvl", "text"]);
        for m in &report.mods {
            csv.row([
                m.bucket,
                m.affix_kind.unwrap_or(""),
                m.matched_group.as_deref().unwrap_or(""),
                &m.min_ilvl.map(|v| v.to_string()).unwrap_or_default(),
                m.text.as_str(),
            ]);
        }
        return Ok(csv.finish());
    }
    let mut out = String::new();
    let _ = writeln!(
        out,
        "craft inspect: {} [{}] ilvl={} quality={} craftable={}",
        report.base_name,
        report.rarity,
        report
            .item_level
            .map(|v| v.to_string())
            .unwrap_or_else(|| "?".to_string()),
        report
            .quality
            .map(|v| format!("{v}%"))
            .unwrap_or_else(|| "0%".to_string()),
        report.craftable
    );
    let _ = writeln!(
        out,
        "  affixes: prefixes={}/{} (open~{})  suffixes={}/{} (open~{})  explicits={}",
        report.matched_prefixes,
        report.max_prefixes,
        report.open_prefixes_est,
        report.matched_suffixes,
        report.max_suffixes,
        report.open_suffixes_est,
        report.explicit_count
    );
    if !report.blocked_groups.is_empty() {
        let _ = writeln!(
            out,
            "  blocked groups: {}",
            report.blocked_groups.join(", ")
        );
    }
    for w in &report.warnings {
        let _ = writeln!(out, "  WARNING: {w}");
    }
    for m in &report.mods {
        let _ = writeln!(
            out,
            "  [{}]{} {}",
            m.bucket,
            m.affix_kind.map(|k| format!("({k})")).unwrap_or_default(),
            m.text
        );
    }
    Ok(out)
}

pub struct CraftOddsCmdOpts {
    pub base: Option<String>,
    pub item_file_or_dash: Option<String>,
    pub ilvl: u32,
    pub want: String,
    pub exclude: Vec<String>,
    pub kind: String,
    pub lever: String,
    pub min_mod_level: Option<u32>,
    pub min_want_level: u32,
    pub include_desecrated: bool,
    pub resolve_opts: ResolveOptions,
    pub lang: Option<String>,
}

pub fn run_craft_odds(opts: &CraftOddsCmdOpts, format: OutputFormat) -> Result<String, CliFailure> {
    let rt = RuntimeData::load(&opts.resolve_opts, opts.lang.as_deref())?;
    let lever = CraftLever::parse(&opts.lever)?;
    let kind = AffixSlotFilter::parse(&opts.kind)?;
    let core_opts = CraftOddsOptions {
        base_name: opts.base.clone().unwrap_or_default(),
        ilvl: opts.ilvl,
        want: opts.want.clone(),
        exclude: opts.exclude.clone(),
        blocked_groups: Vec::new(),
        kind,
        lever,
        min_mod_level_override: opts.min_mod_level,
        include_desecrated: opts.include_desecrated,
        min_want_level: opts.min_want_level,
    };

    let report = if let Some(item_src) = opts.item_file_or_dash.as_deref() {
        let raw = read_text_or_file(Some(item_src), None)?;
        let localized = rt.localize_input(&raw);
        let (_, odds) =
            craft_odds_from_item_and_catalog(&localized, &rt.data, &rt.game, core_opts)?;
        odds
    } else {
        if core_opts.base_name.is_empty() {
            return Err(CliFailure::bad_request(
                "provide `--base <BASE_ITEM>` or `--item <FILE_OR_DASH>`",
            ));
        }
        let catalog = load_trade_catalog(&rt.data, Some(&rt.game), None)?;
        compute_craft_odds(&catalog, &core_opts)?
    };

    if format.is_json() {
        return format.format_json(&report);
    }
    if format.is_csv() {
        let mut csv = CsvBuilder::new(&[
            "id", "group", "kind", "level", "weight", "prob_pct", "lines",
        ]);
        for t in &report.matching_tiers {
            csv.row([
                t.id.as_str(),
                t.group.as_str(),
                t.kind,
                &t.level.to_string(),
                &t.weight.to_string(),
                &fmt_num(t.probability_pct),
                &t.lines.join(" ; "),
            ]);
        }
        return Ok(csv.finish());
    }
    let mut out = String::new();
    let _ = writeln!(
        out,
        "craft odds: {} (ilvl={}, lever={} [min_lvl={}], want={:?}):",
        report.base_name, report.ilvl, report.lever, report.lever_min_mod_level, report.want
    );
    let _ = writeln!(
        out,
        "  hit_chance={}%  expected_tries={}  weight={}/{}  pool={}",
        fmt_num(report.hit_probability_pct),
        report
            .expected_tries
            .map(fmt_num)
            .unwrap_or_else(|| "inf".to_string()),
        report.matching_weight,
        report.total_weight,
        report.eligible_affix_count
    );
    for t in &report.matching_tiers {
        let _ = writeln!(
            out,
            "  - [{} L{:>2}] w={:<5} ({:>5}%) {} | {}",
            t.kind,
            t.level,
            t.weight,
            fmt_num(t.probability_pct),
            t.id,
            t.lines.join("; ")
        );
    }
    Ok(out)
}

pub struct CraftSweetspotCmdOpts {
    pub base: String,
    pub want: String,
    pub exclude: Vec<String>,
    pub kind: String,
    pub lever: String,
    pub min_mod_level: Option<u32>,
    pub min_want_level: u32,
    pub min_ilvl: u32,
    pub max_ilvl: u32,
    pub include_desecrated: bool,
    pub resolve_opts: ResolveOptions,
    pub lang: Option<String>,
}

pub fn run_craft_sweetspot(
    opts: &CraftSweetspotCmdOpts,
    format: OutputFormat,
) -> Result<String, CliFailure> {
    let rt = RuntimeData::load(&opts.resolve_opts, opts.lang.as_deref())?;
    let catalog = load_trade_catalog(&rt.data, Some(&rt.game), None)?;
    let lever = CraftLever::parse(&opts.lever)?;
    let kind = AffixSlotFilter::parse(&opts.kind)?;
    let core_opts = CraftOddsOptions {
        base_name: opts.base.clone(),
        ilvl: opts.max_ilvl,
        want: opts.want.clone(),
        exclude: opts.exclude.clone(),
        blocked_groups: Vec::new(),
        kind,
        lever,
        min_mod_level_override: opts.min_mod_level,
        include_desecrated: opts.include_desecrated,
        min_want_level: opts.min_want_level,
    };
    let report = compute_craft_sweetspot(&catalog, &core_opts, opts.min_ilvl, opts.max_ilvl)?;
    if format.is_json() {
        return format.format_json(&report);
    }
    if format.is_csv() {
        let mut csv = CsvBuilder::new(&[
            "ilvl",
            "hit_probability_pct",
            "expected_tries",
            "matching_weight",
            "total_weight",
            "matching_tiers",
        ]);
        for bp in &report.breakpoints {
            csv.row([
                &bp.ilvl.to_string(),
                &fmt_num(bp.hit_probability_pct),
                &bp.expected_tries.map(fmt_num).unwrap_or_default(),
                &bp.matching_weight.to_string(),
                &bp.total_weight.to_string(),
                &bp.matching_tiers.to_string(),
            ]);
        }
        return Ok(csv.finish());
    }
    let mut out = String::new();
    let _ = writeln!(
        out,
        "craft sweetspot: {} want={:?} lever={} ilvl={}..{}:",
        report.base_name, report.want, report.lever, report.min_ilvl, report.max_ilvl
    );
    let _ = writeln!(
        out,
        "  best_ilvl={}  peak_hit_chance={}%  expected_tries={}",
        report
            .best_ilvl
            .map(|v| v.to_string())
            .unwrap_or_else(|| "none".to_string()),
        fmt_num(report.best_hit_probability_pct),
        report
            .best_expected_tries
            .map(fmt_num)
            .unwrap_or_else(|| "inf".to_string()),
    );
    for bp in &report.breakpoints {
        let _ = writeln!(
            out,
            "  ilvl {:>2}: {:>6}% (tries={}, w={}/{}, tiers={})",
            bp.ilvl,
            fmt_num(bp.hit_probability_pct),
            bp.expected_tries
                .map(fmt_num)
                .unwrap_or_else(|| "inf".to_string()),
            bp.matching_weight,
            bp.total_weight,
            bp.matching_tiers
        );
    }
    Ok(out)
}
