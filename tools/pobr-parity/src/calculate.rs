//! `pobr-parity calculate-build`: PoB2 reference comparison, `--reference-basis`
//! evaluation, `beyond_pob2` isolated rule impacts, and PoB2-annotated
//! breakdowns (`pob_key`, `reference`).

use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::PathBuf;

use pobr_build::breakdown::{
    AilmentBreakdown, BREAKDOWN_STATS, BreakdownFormula, BreakdownMod, HitDamageTable,
    HitMitigationRow, MainSkillBreakdown, SkillDotRow, StatBreakdown, main_skill_breakdown,
    minion_stat_breakdown, stat_breakdown,
};
use pobr_build::display_catalog::{display_catalog_ref, display_value};
use pobr_build::usage::{
    LineStatus, LineUsage, ModifierStatus, UsageLine, UsageModifier, UsageRef, UsageValue,
    line_usage,
};
use pobr_build::{
    Build, BuildError, DataOrchestratorOptions, ImportedBuild, calculate_with_data_session,
    diagnose_tree_version, import_build_from_code_with_classes, main_skill_minion,
};
use pobr_calc::calc::{MinimalInput, MinionOutput as CoreMinionOutput};
use pobr_data::monster::EnemyTier;
use pobr_gamedata::{GameData, LoadError};
use pobr_rules::session::CalculationSession;
use serde::Serialize;
use thiserror::Error;

use crate::exporter_impact::{ExporterRuleImpact, exporter_rule_impacts};
use crate::exporter_rules::{ExporterCoverage, ExporterRuleError, ParityData};
use crate::pob_keys::pob_key_for_catalog_id;
use crate::reference_check::{MINION_ROWS, ReferenceRow, compare_build_to_reference};

/// Relative difference above which a stat is listed in [`ReferenceCheck::differing`].
pub const REFERENCE_TOLERANCE: f64 = 0.05;

#[derive(Debug, Error)]
pub enum ParityCalculateError {
    #[error("build error: {0}")]
    Build(#[from] BuildError),
    #[error("game data load error: {0}")]
    GameData(#[from] LoadError),
    #[error("exporter rule error: {0}")]
    ExporterRule(#[from] ExporterRuleError),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
}

#[derive(Debug, Clone)]
pub struct CalculateBuildRequest {
    pub code: String,
    pub data_dir: PathBuf,
    pub enemy_level: u32,
    pub enemy_tier: EnemyTier,
    pub mode_effective: bool,
}

#[derive(Debug, Clone, Default)]
pub struct BuildDetail {
    pub fresh_guard: bool,
    pub full_dps: bool,
    pub breakdown: Vec<String>,
    pub reference_basis: bool,
    pub usage: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct BuildSummary {
    pub level: u32,
    pub class_name: String,
    pub ascendancy_name: String,
    pub allocated_node_count: usize,
    pub equipped_item_count: usize,
    pub socket_group_count: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct CalculateBuildOutput {
    pub archon_duration: f64,
    pub archon_recovery_period: f64,
    pub utility_stats: BTreeMap<String, f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub full_dps: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub full_dot_dps: Option<f64>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub full_dps_skills: Vec<pobr_calc::calc::output::FullDpsSkill>,
    pub life: f64,
    pub mana: f64,
    pub energy_shield: f64,
    pub armour: f64,
    pub evasion: f64,
    pub fire_resistance: f64,
    pub cold_resistance: f64,
    pub lightning_resistance: f64,
    pub crit_chance: f64,
    pub crit_multiplier: f64,
    pub hit_chance: f64,
    pub total_hit_avg: f64,
    pub dps: f64,
    pub bleed_dps: f64,
    pub ignite_dps: f64,
    pub poison_dps: f64,
    pub total_dot_dps: f64,
    pub bleed_active_stacks: f64,
    pub ignite_active_stacks: f64,
    pub poison_active_stacks: f64,
    pub bleed_max_stacks: f64,
    pub ignite_max_stacks: f64,
    pub poison_max_stacks: f64,
    pub action_rate: f64,
    pub firing_rate: f64,
    pub reload_time: f64,
    pub cooldown: f64,
    pub mana_cost: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub energy_trigger: Option<EnergyTriggerOutput>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rain: Option<RainOutput>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ehp: Option<EhpOutput>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub minions: Vec<MinionOutput>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MinionOutput {
    pub minion_id: String,
    pub summoned_by: String,
    pub skill_id: String,
    pub level: u32,
    pub dps: f64,
    pub life: f64,
    pub armour: f64,
    pub evasion: f64,
    pub energy_shield: f64,
    pub stats: BTreeMap<String, f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct EnergyTriggerOutput {
    pub maximum_energy: f64,
    pub source_skill: Option<String>,
    pub energy_per_critical_hit: f64,
    pub terms: Option<pobr_calc::calc::energy::EnergyTriggerTerms>,
    pub triggers_per_second: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RainOutput {
    pub landing_interval: f64,
    pub hit_interval: f64,
    pub arrows_per_hit: f64,
    pub arrows: f64,
    pub hits_per_second: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct EhpOutput {
    pub by_type: BTreeMap<String, EhpTypeOutput>,
    pub damaging_hits: f64,
    pub damage_chance: f64,
    pub mitigated_hits: f64,
    pub not_hit_chance: f64,
    pub enemy_damage_in: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct EhpTypeOutput {
    pub enemy_damage: f64,
    pub taken_hit: f64,
    pub total_hit_pool: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct TreeVersionDiag {
    pub build_tree_version: Option<String>,
    pub unknown_node_count: usize,
    pub unknown_nodes: Vec<u32>,
}

#[derive(Debug, Clone, Serialize)]
pub struct MissingItem {
    pub item_id: u32,
    pub used_in: Vec<String>,
    pub name: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ReferenceDifference {
    pub stat: String,
    pub pob_key: String,
    pub pobr: f64,
    pub reference: f64,
    pub ratio: Option<f64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ReferenceCheck {
    pub tolerance: f64,
    pub at_own_rate_of_use: bool,
    pub rain_hits_whenever_allowed: bool,
    pub periodic_hits_assume_sustained: bool,
    pub sustained_flammability: bool,
    pub fresh_flask_guard: bool,
    pub exporter_absent_rules_omitted: bool,
    pub compared: usize,
    pub agreeing: usize,
    pub differing: Vec<ReferenceDifference>,
}

#[derive(Debug, Clone, Serialize)]
pub struct StatBreakdownEntry {
    pub stat: String,
    pub value: Option<f64>,
    pub pob_key: Option<String>,
    pub reference: Option<f64>,
    pub breakdown: Option<StatBreakdown>,
}

#[derive(Debug, Clone, Serialize)]
pub struct CalculateBuildReport {
    pub data_version: String,
    pub provenance: pobr_build::provenance::CalculationProvenance,
    pub unsupported_modifiers: Vec<String>,
    pub missing_items: Vec<MissingItem>,
    pub build: BuildSummary,
    pub output: CalculateBuildOutput,
    pub reference: Option<ReferenceCheck>,
    pub tree_version: TreeVersionDiag,
    #[serde(skip_serializing_if = "is_false")]
    pub reference_basis: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub breakdowns: Vec<StatBreakdownEntry>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub main_skill: Option<MainSkillBreakdown>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usage: Option<LineUsage>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub beyond_pob2: Vec<ExporterRuleImpact>,
}

fn is_false(value: &bool) -> bool {
    !*value
}

pub fn calculate_build(
    req: &CalculateBuildRequest,
) -> Result<CalculateBuildReport, ParityCalculateError> {
    calculate_build_detailed(req, &BuildDetail::default())
}

pub fn calculate_build_detailed(
    req: &CalculateBuildRequest,
    detail: &BuildDetail,
) -> Result<CalculateBuildReport, ParityCalculateError> {
    let game_data = GameData::new(req.data_dir.clone());
    let parity_data = ParityData::for_comparison(&req.data_dir, detail.fresh_guard)?;
    let full_data = parity_data.full_data();
    let ImportedBuild {
        build,
        report: import,
    } = import_build_from_code_with_classes(&req.code, &full_data.passive_classes)?;
    let ref_data = parity_data.reference_data();

    let base_opts = DataOrchestratorOptions {
        base_input: MinimalInput::default(),
        extra_modifier_texts: Vec::new(),
        inject_character_base: true,
        enemy_level: req.enemy_level,
        enemy_tier: req.enemy_tier,
        mode_effective: req.mode_effective,
        full_dps: detail.full_dps
            || detail
                .breakdown
                .iter()
                .any(|s| matches!(s.as_str(), "FullDPS" | "FullDotDPS")),
        ..Default::default()
    };

    // Usage ledger always comes from a native full-model diagnosis.
    let diagnosis = detail
        .usage
        .then(|| pobr_build::diagnose(&build, full_data, &base_opts))
        .transpose()?;
    let usage = diagnosis
        .as_ref()
        .map(|diagnosis| line_usage(diagnosis, &build, full_data));

    let same_conditions =
        req.mode_effective && req.enemy_level == 0 && req.enemy_tier == EnemyTier::Pinnacle;
    let compares = same_conditions && !import.reference_stats.is_empty();

    let (active_data, active_opts, session, full_rules_session_for_detect) = if detail
        .reference_basis
    {
        let ref_opts = parity_data.reference_options(base_opts.clone());
        let ref_session = calculate_with_data_session(&build, ref_data, &ref_opts)?;
        // To enumerate all non-same rules present on the build (including
        // suppressed absent rules), reuse `diagnosis.session` when available,
        // or run one full-rules session if reference comparison/impact needs it.
        let full_session = match diagnosis {
            Some(diag) => Some(diag.session),
            None if compares => Some(calculate_with_data_session(&build, full_data, &ref_opts)?),
            None => None,
        };
        (ref_data, ref_opts, ref_session, full_session)
    } else {
        let native_session = match diagnosis {
            Some(diag) if !base_opts.full_dps => diag.session,
            _ => calculate_with_data_session(&build, full_data, &base_opts)?,
        };
        (full_data, base_opts.clone(), native_session, None)
    };

    let out = session.output();
    let tree_report = diagnose_tree_version(&build, full_data);
    let summary = build_summary(&build);
    let output = build_output(&session);

    let detected_rules = if compares {
        let detect_session = full_rules_session_for_detect.as_ref().unwrap_or(&session);
        parity_data.detected_exporter_rules(detect_session)
    } else {
        Vec::new()
    };

    let event_rate_unmodelled = session.has_flag(pobr_calc::calc::trigger::EVENT_RATE_UNMODELLED);
    let at_own_rate = compares
        && (event_rate_unmodelled
            || out
                .energy_trigger
                .as_ref()
                .is_some_and(|terms| !terms.at_own_rate));
    let rain_hits_whenever_allowed = compares && output.rain.is_some();
    let periodic_hits_assume_sustained = compares && session.has_periodic_hits();
    let can_build_flammability = compares && session.ailment_stage_terms("IgniteDPS").is_some();
    let fresh_flask_guard = compares
        && detail.fresh_guard
        && !build.config.raw_inputs.values.contains_key("guardAmount")
        && build.utility_slots.iter().any(|(slot, _)| {
            let key = format!("{}GuardOnUse", slot.replace(' ', ""));
            out.utility_stats
                .get(&key)
                .is_some_and(|grant| *grant > 0.0)
        });
    let exporter_absent_rules_omitted = compares
        && detected_rules
            .iter()
            .any(|rule| rule.exporter == ExporterCoverage::Absent);

    let on_basis = (!detail.reference_basis
        && (at_own_rate
            || rain_hits_whenever_allowed
            || periodic_hits_assume_sustained
            || can_build_flammability
            || fresh_flask_guard
            || exporter_absent_rules_omitted))
        .then(|| {
            calculate_with_data_session(
                &build,
                ref_data,
                &parity_data.reference_options(active_opts.clone()),
            )
        })
        .transpose()?;

    let reference = compares.then(|| {
        let (reference_data, reference_out) = match &on_basis {
            Some(ref_session) => (ref_data, ref_session.output()),
            None => (active_data, out),
        };
        let rows = compare_build_to_reference(&build, reference_data, reference_out, &import);
        let differing: Vec<ReferenceDifference> = rows
            .iter()
            .filter(|row| !row.agrees(REFERENCE_TOLERANCE))
            .map(|row| ReferenceDifference {
                stat: row.id.clone(),
                pob_key: row.pob_key.clone(),
                pobr: row.pobr,
                reference: row.reference,
                ratio: row.ratio(),
            })
            .collect();
        ReferenceCheck {
            tolerance: REFERENCE_TOLERANCE,
            at_own_rate_of_use: at_own_rate,
            rain_hits_whenever_allowed,
            periodic_hits_assume_sustained,
            sustained_flammability: reference_out.ailment_terms.iter().any(|(_, terms)| {
                terms
                    .passes
                    .iter()
                    .any(|(_, pass)| pass.prior_flammability > 0.0)
            }),
            exporter_absent_rules_omitted,
            compared: rows.len(),
            agreeing: rows.len() - differing.len(),
            fresh_flask_guard,
            differing,
        }
    });

    let stats = requested_stats(&detail.breakdown);
    let breakdown_rows = if compares {
        compare_build_to_reference(&build, active_data, out, &import)
    } else {
        Vec::new()
    };
    let main_minion = main_skill_minion(&build, active_data, out).and_then(|minion| {
        out.minions
            .iter()
            .position(|other| std::ptr::eq(other, minion))
            .map(|index| (index, minion))
    });
    let breakdowns = breakdown_entries(&session, &stats, &breakdown_rows, main_minion);
    let main_skill = (!stats.is_empty())
        .then(|| main_skill_breakdown(&build, active_data, out))
        .flatten();

    let beyond_pob2 = if detail.usage && compares {
        let full_sess = full_rules_session_for_detect.as_ref().unwrap_or(&session);
        let ref_sess = on_basis.as_ref().unwrap_or(&session);
        exporter_rule_impacts(
            &build,
            &parity_data,
            &base_opts,
            &import,
            full_sess,
            ref_sess,
        )?
    } else {
        Vec::new()
    };

    Ok(CalculateBuildReport {
        data_version: game_data.manifest()?.poe_version,
        provenance: pobr_build::provenance::CalculationProvenance::from_data(
            &game_data,
            env!("CARGO_PKG_VERSION"),
        )?,
        unsupported_modifiers: session.unsupported_modifier_texts().to_vec(),
        missing_items: import
            .missing_items()
            .map(|item| MissingItem {
                item_id: item.item_id,
                used_in: item.used_in.clone(),
                name: item.name.clone(),
                reason: item.reason.clone(),
            })
            .collect(),
        build: summary,
        output,
        reference,
        tree_version: TreeVersionDiag {
            build_tree_version: tree_report.build_tree_version,
            unknown_node_count: tree_report.unknown_nodes.len(),
            unknown_nodes: tree_report.unknown_nodes,
        },
        reference_basis: detail.reference_basis,
        breakdowns,
        main_skill,
        usage,
        beyond_pob2,
    })
}

fn build_summary(build: &Build) -> BuildSummary {
    BuildSummary {
        level: build.character.level,
        class_name: build.character.class_name.clone(),
        ascendancy_name: build.character.ascendancy_name.clone(),
        allocated_node_count: build.tree.allocated_nodes.len(),
        equipped_item_count: build.items.len(),
        socket_group_count: build.socket_groups.len(),
    }
}

fn build_output(session: &CalculationSession) -> CalculateBuildOutput {
    let out = session.output();
    CalculateBuildOutput {
        archon_duration: out.archon_duration,
        archon_recovery_period: out.archon_recovery_period,
        utility_stats: out.utility_stats.clone(),
        full_dps: out.full_dps.as_ref().map(|full| full.dps),
        full_dot_dps: out.full_dps.as_ref().map(|full| full.dot_dps),
        full_dps_skills: out
            .full_dps
            .as_ref()
            .map(|full| full.skills.clone())
            .unwrap_or_default(),
        life: out.life,
        mana: out.mana,
        energy_shield: out.energy_shield,
        armour: out.armour,
        evasion: out.evasion,
        fire_resistance: out.fire_resistance,
        cold_resistance: out.cold_resistance,
        lightning_resistance: out.lightning_resistance,
        crit_chance: out.crit_chance,
        crit_multiplier: out.crit_multiplier,
        hit_chance: out.hit_chance,
        total_hit_avg: out.total_hit_avg,
        dps: out.dps,
        bleed_dps: out.bleed_dps,
        ignite_dps: out.ignite_dps,
        poison_dps: out.poison_dps,
        total_dot_dps: out.total_dot_dps,
        bleed_active_stacks: out.bleed_active_stacks,
        ignite_active_stacks: out.ignite_active_stacks,
        poison_active_stacks: out.poison_active_stacks,
        bleed_max_stacks: out.bleed_max_stacks,
        ignite_max_stacks: out.ignite_max_stacks,
        poison_max_stacks: out.poison_max_stacks,
        action_rate: out.action_rate,
        firing_rate: out.firing_rate,
        reload_time: out.reload_time,
        cooldown: out.cooldown,
        mana_cost: out.mana_cost,
        energy_trigger: (out.energy_trigger_maximum > 0.0).then(|| EnergyTriggerOutput {
            maximum_energy: out.energy_trigger_maximum,
            source_skill: out.energy_trigger_source.clone(),
            energy_per_critical_hit: out.energy_per_trigger_event,
            terms: out.energy_trigger.clone(),
            triggers_per_second: out.skill_trigger_rate,
        }),
        rain: session.rain().map(|rain| RainOutput {
            landing_interval: rain.landing_interval,
            hit_interval: rain.hit_interval,
            arrows_per_hit: rain.arrows_per_hit,
            arrows: rain.arrows,
            hits_per_second: rain.hits_per_second,
        }),
        ehp: session.ehp_terms().map(|terms| EhpOutput {
            by_type: ["Physical", "Fire", "Cold", "Lightning", "Chaos"]
                .iter()
                .enumerate()
                .map(|(i, name)| {
                    let part = EhpTypeOutput {
                        enemy_damage: terms.enemy_damage[i],
                        taken_hit: terms.taken_hit[i],
                        total_hit_pool: terms.total_hit_pool[i],
                    };
                    (name.to_string(), part)
                })
                .collect(),
            damaging_hits: terms.damaging_hits,
            damage_chance: terms.damage_chance,
            mitigated_hits: terms.mitigated_hits,
            not_hit_chance: terms.not_hit_chance,
            enemy_damage_in: terms.enemy_damage_in,
        }),
        minions: out
            .minions
            .iter()
            .map(|minion| MinionOutput {
                minion_id: minion.minion_id.clone(),
                summoned_by: minion.summoned_by.clone(),
                skill_id: minion.skill_id.clone(),
                level: minion.level,
                dps: minion.dps,
                life: minion.life,
                armour: minion.armour,
                evasion: minion.evasion,
                energy_shield: minion.energy_shield,
                stats: minion.stats.clone(),
            })
            .collect(),
    }
}

const MINION_PREFIX: &str = "Minion:";

fn requested_stats(asked: &[String]) -> Vec<String> {
    let mut stats: Vec<String> = Vec::new();
    for name in asked.iter().map(|name| name.trim()) {
        let names: Vec<&str> = if name == "all" {
            BREAKDOWN_STATS.to_vec()
        } else {
            vec![name]
        };
        for name in names {
            if !name.is_empty() && !stats.iter().any(|stat| stat == name) {
                stats.push(name.to_string());
            }
        }
    }
    stats
}

fn minion_value(minion: &CoreMinionOutput, stat: &str) -> Option<f64> {
    match stat {
        "TotalDPS" => Some(minion.dps),
        "Life" => Some(minion.life),
        "Armour" => Some(minion.armour),
        "Evasion" => Some(minion.evasion),
        "EnergyShield" => Some(minion.energy_shield),
        _ => minion.stats.get(stat).copied(),
    }
}

fn breakdown_entries(
    session: &CalculationSession,
    stats: &[String],
    rows: &[ReferenceRow],
    minion: Option<(usize, &CoreMinionOutput)>,
) -> Vec<StatBreakdownEntry> {
    let output = session.output();
    let catalog = display_catalog_ref();
    stats
        .iter()
        .map(|stat| {
            let minion_stat = stat.strip_prefix(MINION_PREFIX).or_else(|| {
                MINION_ROWS
                    .iter()
                    .find_map(|&(id, name)| (stat == id).then_some(name))
            });
            if let Some(name) = minion_stat {
                let pob_key = format!("{MINION_PREFIX}{name}");
                let row = rows.iter().find(|row| row.pob_key == pob_key);
                return StatBreakdownEntry {
                    stat: stat.clone(),
                    value: minion.and_then(|(_, minion)| minion_value(minion, name)),
                    pob_key: Some(pob_key),
                    reference: row.map(|row| row.reference),
                    breakdown: minion
                        .and_then(|(index, _)| minion_stat_breakdown(session, index, name)),
                };
            }
            let def = catalog.iter().find(|def| def.id.as_str() == stat.as_str());
            let row = rows.iter().find(|row| row.id == *stat);
            StatBreakdownEntry {
                stat: stat.clone(),
                value: def.map(|def| display_value(output, def.id.as_str())),
                pob_key: row
                    .map(|row| row.pob_key.clone())
                    .or_else(|| def.and_then(|def| pob_key_for_catalog_id(def.id.as_str()))),
                reference: row.map(|row| row.reference),
                breakdown: stat_breakdown(session, stat),
            }
        })
        .collect()
}

fn num(n: f64) -> String {
    if !n.is_finite() {
        return format!("{n}");
    }
    let text = if n.abs() >= 1000.0 {
        format!("{n:.1}")
    } else {
        format!("{n:.4}")
    };
    let text = if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        text
    };
    if text == "-0" { "0".to_string() } else { text }
}

fn signed(n: f64) -> String {
    if n >= 0.0 {
        format!("+{}", num(n))
    } else {
        num(n)
    }
}

fn type_rank(mod_type: &str) -> u8 {
    match mod_type {
        "BASE" => 0,
        "INC" => 1,
        "MORE" => 2,
        "OVERRIDE" => 3,
        "FLAG" => 4,
        _ => 5,
    }
}

fn origin_text(line: &BreakdownMod) -> String {
    let mut text = match (&line.origin_kind, &line.origin_id) {
        (Some(kind), Some(id)) => format!("{kind}:{id}"),
        (Some(kind), None) => kind.clone(),
        (None, Some(id)) => id.clone(),
        (None, None) => "-".to_string(),
    };
    if let Some(slot) = &line.slot {
        let _ = write!(text, " [{slot}]");
    }
    text
}

fn write_mods(s: &mut String, pad: &str, title: &str, lines: &[BreakdownMod]) {
    if lines.is_empty() {
        return;
    }
    let inactive = lines.iter().filter(|line| !line.active).count();
    let _ = if inactive > 0 {
        writeln!(s, "{pad}{title} ({}, {inactive} inactive):", lines.len())
    } else {
        writeln!(s, "{pad}{title} ({}):", lines.len())
    };
    let mut sorted: Vec<&BreakdownMod> = lines.iter().collect();
    sorted.sort_by(|a, b| {
        type_rank(a.mod_type)
            .cmp(&type_rank(b.mod_type))
            .then_with(|| match (a.value, b.value) {
                (Some(a), Some(b)) => b.partial_cmp(&a).unwrap_or(Ordering::Equal),
                (Some(_), None) => Ordering::Less,
                (None, Some(_)) => Ordering::Greater,
                (None, None) => Ordering::Equal,
            })
            .then_with(|| b.active.cmp(&a.active))
            .then_with(|| origin_text(a).cmp(&origin_text(b)))
    });
    for line in sorted {
        let value = line.value.map_or_else(|| "-".to_string(), signed);
        let state = if line.active { "" } else { "inactive" };
        let text = line.source_text.as_deref().unwrap_or("");
        let _ = writeln!(
            s,
            "{pad}  {:<8} {value:>12} {state:<8} {}  {text}",
            line.mod_type,
            origin_text(line),
        );
    }
}

fn write_formula(s: &mut String, pad: &str, formula: Option<&BreakdownFormula>) {
    let Some(formula) = formula else {
        let _ = writeln!(s, "{pad}steps: not available for this stat");
        return;
    };
    let _ = writeln!(s, "{pad}steps (ending at {}):", num(formula.value));
    for step in &formula.steps {
        let _ = writeln!(
            s,
            "{pad}  {:<22} {:>14}  -> {}",
            step.op,
            num(step.operand),
            num(step.result)
        );
    }
}

fn write_damage(s: &mut String, pad: &str, table: &HitDamageTable) {
    let _ = writeln!(
        s,
        "{pad}hit damage by type (non-critical, before the enemy; damage effect x{}):",
        num(table.damage_effect)
    );
    let deeper = format!("{pad}    ");
    for row in &table.rows {
        let _ = writeln!(
            s,
            "{pad}  {}: base {}-{} · increased {} · more x{} (min x{}, max x{}) -> {}-{} (avg {}, crit avg {})",
            row.damage_type,
            num(row.base_min),
            num(row.base_max),
            signed(row.increased),
            num(row.more),
            num(row.more_min),
            num(row.more_max),
            num(row.min),
            num(row.max),
            num(row.avg),
            num(row.crit_avg)
        );
        write_mods(s, &deeper, "lines of this type", &row.mods);
        write_mods(s, &deeper, "lines of the minimum", &row.min_mods);
        write_mods(s, &deeper, "lines of the maximum", &row.max_mods);
    }
    write_mods(
        s,
        &format!("{pad}  "),
        "lines every type reads",
        &table.shared_mods,
    );
    if table.sources.is_empty() {
        return;
    }
    let _ = writeln!(s, "{pad}where the hit starts (before conversion and gain):");
    for source in &table.sources {
        let _ = writeln!(
            s,
            "{pad}  {}: {}-{} (added {}-{} x effect {})",
            source.damage_type,
            num(source.min),
            num(source.max),
            num(source.added_min),
            num(source.added_max),
            num(source.added_effect)
        );
        write_mods(s, &deeper, "added minimum", &source.added_min_mods);
        write_mods(s, &deeper, "added maximum", &source.added_max_mods);
        write_mods(s, &deeper, "added damage effect", &source.added_effect_mods);
        write_mods(s, &deeper, "conversion", &source.convert_mods);
        write_mods(s, &deeper, "gained as another type", &source.gain_mods);
    }
}

fn write_mitigation(s: &mut String, pad: &str, rows: &[HitMitigationRow]) {
    let _ = writeln!(s, "{pad}against the enemy, by type:");
    let deeper = format!("{pad}    ");
    for row in rows {
        let resist = row
            .resist
            .map_or_else(String::new, |resist| format!("resist {} · ", num(resist)));
        let _ = writeln!(
            s,
            "{pad}  {}: average {} · {resist}reduction {}% · taken x{} -> x{} = {}{}",
            row.damage_type,
            num(row.average),
            num(row.reduction),
            num(row.taken),
            num(row.multiplier),
            num(row.mitigated),
            if row.resist_inverted != 0.0 {
                format!(
                    " ({}% of hits invert the resistance)",
                    num(row.resist_inverted)
                )
            } else {
                String::new()
            }
        );
        write_mods(s, &deeper, "enemy defence lines", &row.defence_mods);
        write_mods(s, &deeper, "enemy damage taken lines", &row.taken_mods);
    }
}

fn write_skill_dot(s: &mut String, pad: &str, rows: &[SkillDotRow]) {
    let _ = writeln!(s, "{pad}the skill's damage over time by type:");
    let deeper = format!("{pad}    ");
    for row in rows {
        let _ = writeln!(
            s,
            "{pad}  {}: base {} · increased {} · more x{} · dot multiplier {} · aura x{} · enemy x{} = {}",
            row.damage_type,
            num(row.base),
            signed(row.increased),
            num(row.more),
            signed(row.dot_multiplier),
            num(row.aura),
            num(row.enemy),
            num(row.total)
        );
        write_mods(s, &deeper, "lines", &row.mods);
    }
}

fn write_ailment(s: &mut String, pad: &str, ailment: &AilmentBreakdown) {
    if let Some(prior) = ailment.prior_flammability {
        let _ = writeln!(
            s,
            "{pad}estimated Flammability from prior hits: {}%",
            num(prior)
        );
    }
    let _ = writeln!(
        s,
        "{pad}applied by a hit of {} (crit {}) at roll {} · {}% of instances from crits · chance {}% · hit chance {}%",
        num(ailment.source_hit),
        num(ailment.source_crit),
        num(ailment.damage_roll),
        num(ailment.crit_share),
        num(ailment.apply_chance),
        num(ailment.hit_chance)
    );
    let _ = writeln!(
        s,
        "{pad}lasts {}s (base {}s, enemy x{}, faster /{}) · {} hits/s · {} instances of at most {}",
        num(ailment.duration),
        num(ailment.base_duration),
        num(ailment.enemy_duration),
        num(ailment.rate),
        num(ailment.hits_per_second),
        num(ailment.stacks),
        num(ailment.max_stacks)
    );
    if !ailment.source.is_empty() {
        let parts: Vec<String> = ailment
            .source
            .iter()
            .map(|row| {
                format!(
                    "{} {} (crit {})",
                    row.damage_type,
                    num(row.hit),
                    num(row.crit)
                )
            })
            .collect();
        let _ = writeln!(s, "{pad}source by type: {}", parts.join(" · "));
    }
    write_mods(s, pad, "chance lines", &ailment.chance_mods);
    write_mods(s, pad, "duration lines", &ailment.duration_mods);
    write_mods(s, pad, "effect lines", &ailment.effect_mods);
    write_mods(s, pad, "rate lines", &ailment.rate_mods);
}

fn write_breakdown(s: &mut String, pad: &str, breakdown: &StatBreakdown) {
    let _ = writeln!(
        s,
        "{pad}totals of the lines that apply: BASE {} · INC {} · MORE x{}",
        num(breakdown.base_total),
        signed(breakdown.inc_total),
        num(breakdown.more_total)
    );
    write_formula(s, pad, breakdown.formula.as_ref());
    if let Some(reload) = &breakdown.reload {
        let bolts = reload.bolts.map_or_else(
            || "no bolt used".to_string(),
            |bolts| format!("{} bolts", num(bolts)),
        );
        let _ = writeln!(
            s,
            "{pad}reload: {}/s while firing · {bolts} · fire {}s + reload {}s -> {}/s",
            num(reload.firing_rate),
            num(reload.firing_time),
            num(reload.reload_time),
            num(reload.rate)
        );
    }
    for slot in &breakdown.slots {
        let _ = writeln!(
            s,
            "{pad}slot {}: base {} · increased {} · more x{} -> +{}",
            slot.slot,
            num(slot.base),
            signed(slot.increased),
            num(slot.more),
            num(slot.extra)
        );
    }
    if let Some(table) = &breakdown.damage {
        write_damage(s, pad, table);
    }
    if let Some(rows) = &breakdown.mitigation {
        write_mitigation(s, pad, rows);
    }
    if let Some(rows) = &breakdown.skill_dot {
        write_skill_dot(s, pad, rows);
    }
    if let Some(ailment) = &breakdown.ailment {
        write_ailment(s, pad, ailment);
    }
    write_mods(s, pad, "modifier lines", &breakdown.mods);
    for hand in &breakdown.hands {
        let _ = writeln!(s, "{pad}-- {} --", hand.hand);
        write_breakdown(s, &format!("{pad}   "), &hand.detail);
    }
}

fn write_usage(s: &mut String, usage: &LineUsage) {
    let n = &usage.summary;
    let _ = writeln!(
        s,
        "== line usage{}",
        usage
            .main_skill
            .as_deref()
            .map(|skill| format!(" (reasons in the context of {skill})"))
            .unwrap_or_default()
    );
    let _ = writeln!(
        s,
        "  {} lines: {} applied, {} partly, {} left out, {} never read, {} read before any modifier is stored, \
         {} with no effect on any output, {} recognised but not modelled, {} not parsed, \
         {} parsed yet storing nothing",
        n.lines,
        n.lines_applied,
        n.lines_partial,
        n.lines_inactive,
        n.lines_unread,
        n.lines_outside,
        n.lines_no_effect,
        n.lines_unmodelled,
        n.lines_unparsed,
        n.lines_no_modifier
    );
    let _ = writeln!(
        s,
        "  {} gem stats rejected, {} without a mapping · {} conditions and {} multipliers nothing provides",
        n.unmapped_gem_stats, n.unknown_gem_stats, n.unset_conditions, n.unprovided_multipliers
    );

    if !usage.unparsed.is_empty() {
        let _ = writeln!(s, "\nnot parsed (no rule reads the line):");
        for line in &usage.unparsed {
            let holders: Vec<String> = line
                .sources
                .iter()
                .map(|source| {
                    let mut holder = source.kind.to_string();
                    if let Some(id) = &source.id {
                        let _ = write!(holder, " {id}");
                    }
                    if let Some(name) = &source.holder {
                        let _ = write!(holder, " ({name})");
                    }
                    holder
                })
                .collect();
            let count = if line.count > 1 {
                format!("{}× ", line.count)
            } else {
                String::new()
            };
            let held = if holders.is_empty() {
                "source not found".to_string()
            } else {
                holders.join(", ")
            };
            let _ = writeln!(s, "  {count}[{held}] {}", line.text);
        }
    }

    for (status, title) in [
        (
            LineStatus::Unmodelled,
            "recognised, not modelled (a rule stores nothing for it)",
        ),
        (
            LineStatus::NoModifier,
            "parsed, yet storing nothing (the ledger does not know why)",
        ),
        (LineStatus::Partial, "partly applied"),
        (LineStatus::Inactive, "left out"),
        (LineStatus::Unread, "never read"),
    ] {
        let lines: Vec<&UsageLine> = usage
            .lines
            .iter()
            .filter(|line| line.status == status)
            .collect();
        if lines.is_empty() {
            continue;
        }
        let _ = writeln!(s, "\n{title}:");
        for line in lines {
            let _ = writeln!(
                s,
                "  [{}] {}",
                line_holder(line),
                line.text.as_deref().unwrap_or("(no line)")
            );
            if let Some(reason) = &line.reason {
                let _ = writeln!(s, "      {reason}");
            }
            for modifier in line.modifiers.iter().filter(|modifier| {
                !matches!(
                    modifier.status,
                    ModifierStatus::Applied | ModifierStatus::Outside
                )
            }) {
                let _ = writeln!(s, "      {}", modifier_text(modifier));
            }
        }
    }

    if !usage.gem_stats.is_empty() {
        let _ = writeln!(s, "\ngem stats:");
        for stat in &usage.gem_stats {
            let _ = writeln!(
                s,
                "  {} · {} · {}{}",
                stat.owner,
                stat.stat,
                stat.status,
                stat.reason
                    .as_deref()
                    .map(|reason| format!(": {reason}"))
                    .unwrap_or_default()
            );
        }
    }
    if !usage.conditions.is_empty() {
        let _ = writeln!(s, "\nconditions modifiers wait for that are not set:");
        for condition in &usage.conditions {
            let set_by = match &condition.config_option {
                Some(option) => format!("config option {option} is off"),
                None => "nothing sets it".to_string(),
            };
            let _ = writeln!(s, "  {} ({set_by})", condition.condition);
            for modifier in &condition.modifiers {
                let _ = writeln!(s, "      {}", reference_text(modifier));
            }
        }
    }
    if !usage.multipliers.is_empty() {
        let _ = writeln!(s, "\nmultipliers nothing provides:");
        for multiplier in &usage.multipliers {
            let _ = writeln!(s, "  {}", multiplier.multiplier);
            for modifier in &multiplier.modifiers {
                let _ = writeln!(s, "      {}", reference_text(modifier));
            }
        }
    }
    let _ = writeln!(
        s,
        "\n(--json lists every line: applied ones with the stats they reach, and \
         those read before any modifier is stored or with no effect, with why)"
    );
}

fn line_holder(line: &UsageLine) -> String {
    let mut holder = line.source_kind.clone().unwrap_or_else(|| "?".to_string());
    if let Some(id) = &line.source_id {
        let _ = write!(holder, " {id}");
    }
    if let Some(name) = &line.holder {
        let _ = write!(holder, " ({name})");
    }
    holder
}

fn modifier_text(modifier: &UsageModifier) -> String {
    let value = match &modifier.value {
        UsageValue::Number(number) => num(*number),
        UsageValue::Bool(flag) => flag.to_string(),
        UsageValue::Text(text) => text.clone(),
    };
    let status = match modifier.status {
        ModifierStatus::Applied => "applied",
        ModifierStatus::Inactive => "left out",
        ModifierStatus::Unread => "never read",
        ModifierStatus::Outside => "used outside the database",
    };
    let mut text = format!("{} {} {value}: {status}", modifier.name, modifier.mod_type);
    if let Some(reason) = &modifier.reason {
        let _ = write!(text, ", {reason}");
    }
    text
}

fn reference_text(modifier: &UsageRef) -> String {
    format!(
        "{} {} {} · {}",
        modifier.name, modifier.mod_type, modifier.value, modifier.source
    )
}

/// Renders breakdowns, `beyond_pob2`, and line usage as human-readable text.
pub fn render_breakdowns(report: &CalculateBuildReport) -> String {
    let mut s = String::new();
    let b = &report.build;
    let _ = writeln!(
        s,
        "build: Lv{} {}/{} · data {}{}",
        b.level,
        b.class_name,
        b.ascendancy_name,
        report.data_version,
        if report.reference_basis {
            " · on the reference's basis"
        } else {
            ""
        }
    );
    if !report.missing_items.is_empty() {
        let _ = writeln!(
            s,
            "{} item(s) could not be read; the result is without them",
            report.missing_items.len()
        );
    }
    if !report.unsupported_modifiers.is_empty() && report.usage.is_none() {
        let _ = writeln!(
            s,
            "{} modifier line(s) not understood (--usage lists them with their sources)",
            report.unsupported_modifiers.len()
        );
    }
    if !report.reference_basis
        && let Some(reference) = &report.reference
        && (reference.at_own_rate_of_use
            || reference.rain_hits_whenever_allowed
            || reference.periodic_hits_assume_sustained
            || reference.sustained_flammability
            || reference.fresh_flask_guard
            || reference.exporter_absent_rules_omitted)
    {
        let _ = writeln!(
            s,
            "the code's reference counts the main skill on its exporter's basis; \
             --reference-basis calculates on it"
        );
    }
    if let Some(main) = &report.main_skill {
        let _ = writeln!(
            s,
            "main skill: {} (socket group index {}, active skill {})",
            main.skill_id, main.group_index, main.active_skill_index
        );
        let parts: Vec<String> = main
            .hit_damage
            .iter()
            .map(|part| {
                format!(
                    "{} {}-{} (avg {})",
                    part.damage_type,
                    num(part.min),
                    num(part.max),
                    num(part.avg)
                )
            })
            .collect();
        if !parts.is_empty() {
            let _ = writeln!(
                s,
                "  hit before the enemy, non-critical: {}",
                parts.join(" · ")
            );
        }
        let _ = writeln!(
            s,
            "  hit DPS {} · damage over time DPS {} · combined DPS {}",
            num(main.hit_dps),
            num(main.dot_dps),
            num(main.combined_dps)
        );
    }
    if let Some(trigger) = &report.output.energy_trigger
        && let Some(terms) = &trigger.terms
    {
        if terms.at_own_rate {
            let _ = writeln!(
                s,
                "energy trigger: using skill's own rate (max energy {}; missing source: {})",
                num(trigger.maximum_energy),
                terms.missing_source.unwrap_or("unknown")
            );
        } else {
            let _ = writeln!(
                s,
                "energy trigger: source {} · {} energy/event · {} triggers/s (max energy {})",
                trigger.source_skill.as_deref().unwrap_or("unknown"),
                num(terms.energy_per_event),
                num(trigger.triggers_per_second),
                num(trigger.maximum_energy)
            );
        }
    }
    for entry in &report.breakdowns {
        let _ = writeln!(s);
        let mut header = format!("== {}", entry.stat);
        match entry.value {
            Some(value) => {
                let _ = write!(header, " = {}", num(value));
            }
            None => header.push_str(" (aggregated under its own name)"),
        }
        if let Some(key) = &entry.pob_key {
            let _ = write!(header, " · PoB2 {key}");
        }
        if let Some(reference) = entry.reference {
            let _ = write!(header, " · code reference {}", num(reference));
            if let Some(value) = entry.value
                && reference != 0.0
            {
                let _ = write!(header, " (ratio {})", num(value / reference));
            }
        }
        let _ = writeln!(s, "{header}");
        match &entry.breakdown {
            Some(breakdown) => write_breakdown(&mut s, "  ", breakdown),
            None => {
                let _ = writeln!(s, "  no modifier lines or steps for this stat");
            }
        }
    }
    let changed_rules: Vec<_> = report
        .beyond_pob2
        .iter()
        .filter(|rule| rule.changed_rows > 0)
        .collect();
    if !changed_rules.is_empty() {
        let _ = writeln!(s);
        let _ = writeln!(s, "== beyond PoB2 ({} active rule(s))", changed_rules.len());
        for rule in changed_rules {
            let _ = writeln!(
                s,
                "  {} ({} reference row(s)) · {}",
                rule.rule_id, rule.changed_rows, rule.game_source
            );
        }
    }
    if let Some(usage) = &report.usage {
        let _ = writeln!(s);
        write_usage(&mut s, usage);
    }
    s
}
