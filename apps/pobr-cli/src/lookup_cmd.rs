//! `pobr lookup` subcommands:
//! - `mechanism <query>`: cross-catalog EN/ZH bilingual search over passives,
//!   uniques, skills, affixes, runes, and catalysts.
//! - `skill-detail <gem>`: official 1–40 progression table + forward/reverse
//!   support compatibility.
//! - `rank-skills`: rank active skills at level N by multiplier/crit/cost/speed/spirit.

use std::fmt::Write as _;

use pobr_build::encyclopedia::{
    LookupScope, MechanismSearchOptions, SkillRankSort, lookup_skill_detail, rank_skills,
    search_mechanism,
};
use pobr_gamedata::ResolveOptions;

use crate::error::CliFailure;
use crate::output::{CsvBuilder, OutputFormat};
use crate::runtime::{RuntimeData, fmt_num};

pub struct LookupMechanismOpts {
    pub query: String,
    pub scope: String,
    pub limit: usize,
    pub resolve_opts: ResolveOptions,
    pub lang: Option<String>,
}

pub fn run_mechanism(
    opts: &LookupMechanismOpts,
    format: OutputFormat,
) -> Result<String, CliFailure> {
    let rt = RuntimeData::load(&opts.resolve_opts, opts.lang.as_deref())?;
    let scope = LookupScope::parse(&opts.scope)?;
    let report = search_mechanism(
        &rt.data,
        &rt.game,
        &MechanismSearchOptions {
            query: opts.query.clone(),
            scope,
            limit: opts.limit,
        },
    )?;
    if format.is_json() {
        return format.format_json(&report);
    }
    if format.is_csv() {
        let mut csv = CsvBuilder::new(&[
            "domain",
            "id",
            "name",
            "category",
            "scaling_pattern",
            "matched_lines",
        ]);
        for hit in &report.hits {
            csv.row([
                hit.domain,
                hit.id.as_str(),
                hit.name.as_str(),
                hit.category.as_deref().unwrap_or(""),
                hit.scaling_pattern.unwrap_or(""),
                &hit.matched_lines.join(" ; "),
            ]);
        }
        return Ok(csv.finish());
    }
    let mut out = String::new();
    let _ = writeln!(
        out,
        "lookup mechanism {:?} (terms=[{}], total={}):",
        report.query,
        report.expanded_terms.join(", "),
        report.total_hits
    );
    for (dom, count) in &report.counts_by_domain {
        let _ = writeln!(out, "  [{dom}]: {count} matches");
    }
    for hit in &report.hits {
        let pat = hit
            .scaling_pattern
            .map(|p| format!(" <{p}>"))
            .unwrap_or_default();
        let _ = writeln!(
            out,
            "  [{}] {} ({}){} -> {}",
            hit.domain,
            hit.name,
            hit.category.as_deref().unwrap_or(&hit.id),
            pat,
            hit.matched_lines.join(" | ")
        );
    }
    Ok(out)
}

pub struct LookupSkillDetailOpts {
    pub gem: String,
    pub levels: Option<Vec<u32>>,
    pub all_levels: bool,
    pub supported_by: bool,
    pub resolve_opts: ResolveOptions,
    pub lang: Option<String>,
}

pub fn run_skill_detail(
    opts: &LookupSkillDetailOpts,
    format: OutputFormat,
) -> Result<String, CliFailure> {
    let rt = RuntimeData::load(&opts.resolve_opts, opts.lang.as_deref())?;
    let report = lookup_skill_detail(
        &rt.data,
        &rt.game,
        &opts.gem,
        opts.levels.as_deref(),
        opts.all_levels,
        opts.supported_by,
    )?;
    if format.is_json() {
        return format.format_json(&report);
    }
    if format.is_csv() {
        let mut csv = CsvBuilder::new(&[
            "level",
            "req_lvl",
            "dmg_mult_pct",
            "crit_pct",
            "cost",
            "spirit",
            "cooldown_ms",
            "key_stats",
        ]);
        for row in &report.levels {
            let stats_str: Vec<String> = row
                .key_stats
                .iter()
                .map(|(k, v)| format!("{k}={}", fmt_num(*v)))
                .collect();
            csv.row([
                &row.level.to_string(),
                &row.required_player_level
                    .map(|v| v.to_string())
                    .unwrap_or_default(),
                &row.damage_multiplier_pct.map(fmt_num).unwrap_or_default(),
                &row.crit_chance_pct.map(fmt_num).unwrap_or_default(),
                &row.cost_primary.map(|v| v.to_string()).unwrap_or_default(),
                &row.spirit_reservation.map(fmt_num).unwrap_or_default(),
                &row.cooldown_ms.map(|v| v.to_string()).unwrap_or_default(),
                &stats_str.join("; "),
            ]);
        }
        return Ok(csv.finish());
    }
    let mut out = String::new();
    let _ = writeln!(
        out,
        "{} [{}] ({})",
        report.name,
        report.effect_id,
        if report.is_support {
            "Support"
        } else {
            "Active"
        }
    );
    if let Some(desc) = &report.description {
        let _ = writeln!(out, "  desc: {desc}");
    }
    if !report.skill_types.is_empty() {
        let _ = writeln!(out, "  types: {}", report.skill_types.join(", "));
    }
    if !report.quality_stats.is_empty() {
        let _ = writeln!(out, "  quality: {}", report.quality_stats.join("; "));
    }
    for row in &report.levels {
        let _ = writeln!(
            out,
            "  L{:<2} req={:<2} mult={:<6} crit={:<5} cost={:<4} spirit={:<4}",
            row.level,
            row.required_player_level
                .map(|v| v.to_string())
                .unwrap_or_else(|| "-".to_string()),
            row.damage_multiplier_pct
                .map(|m| format!("{}%", fmt_num(m)))
                .unwrap_or_else(|| "-".to_string()),
            row.crit_chance_pct
                .map(|c| format!("{}%", fmt_num(c)))
                .unwrap_or_else(|| "-".to_string()),
            row.cost_primary
                .map(|c| c.to_string())
                .unwrap_or_else(|| "-".to_string()),
            row.spirit_reservation
                .map(fmt_num)
                .unwrap_or_else(|| "-".to_string()),
        );
    }
    if !report.compatible_gems.is_empty() {
        let names: Vec<&str> = report
            .compatible_gems
            .iter()
            .take(40)
            .map(|g| g.name.as_str())
            .collect();
        let _ = writeln!(
            out,
            "  {} ({}): {}",
            report.compatible_relation,
            report.compatible_gems.len(),
            names.join(", ")
        );
    }
    Ok(out)
}

pub struct LookupRankSkillsOpts {
    pub level: u32,
    pub sort_by: String,
    pub tag: Option<String>,
    pub limit: usize,
    pub resolve_opts: ResolveOptions,
    pub lang: Option<String>,
}

pub fn run_rank_skills(
    opts: &LookupRankSkillsOpts,
    format: OutputFormat,
) -> Result<String, CliFailure> {
    let rt = RuntimeData::load(&opts.resolve_opts, opts.lang.as_deref())?;
    let sort_by = SkillRankSort::parse(&opts.sort_by)?;
    let report = rank_skills(
        &rt.data,
        opts.level.clamp(1, 40),
        sort_by,
        opts.tag.as_deref(),
        opts.limit,
    );
    if format.is_json() {
        return format.format_json(&report);
    }
    if format.is_csv() {
        let mut csv = CsvBuilder::new(&[
            "rank",
            "effect_id",
            "name",
            "level",
            "damage_multiplier_pct",
            "crit_chance_pct",
            "cost_primary",
            "cast_time_ms",
            "spirit_reservation",
        ]);
        for s in &report.skills {
            csv.row([
                &s.rank.to_string(),
                s.effect_id.as_str(),
                s.name.as_str(),
                &s.level.to_string(),
                &fmt_num(s.damage_multiplier_pct),
                &fmt_num(s.crit_chance_pct),
                &s.cost_primary.to_string(),
                &s.cast_time_ms.to_string(),
                &fmt_num(s.spirit_reservation),
            ]);
        }
        return Ok(csv.finish());
    }
    let mut out = String::new();
    let _ = writeln!(
        out,
        "rank-skills (L{}, sort={}, tag={}, matched={}):",
        report.level,
        report.sort_by,
        report.tag_filter.as_deref().unwrap_or("*"),
        report.total_matched
    );
    for s in &report.skills {
        let _ = writeln!(
            out,
            "  #{:<2} {:<26} mult={:>6}% crit={:>4}% cost={:>3} cast={}ms spirit={}",
            s.rank,
            s.name,
            fmt_num(s.damage_multiplier_pct),
            fmt_num(s.crit_chance_pct),
            s.cost_primary,
            s.cast_time_ms,
            fmt_num(s.spirit_reservation),
        );
    }
    Ok(out)
}
