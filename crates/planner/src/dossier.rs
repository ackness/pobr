//! Core-driven build inspection, deterministic diagnosis, diffing, and stateless patch simulation.
//! Uses domain identities (`TargetRef`), leaving UI URL/tab/slot formatting to presentation layers.

use std::collections::{BTreeMap, BTreeSet};

use pobr_core::{
    BuildMeta, BuildPatch, BuildSpec, CoverageGate, LocalePack, MetricId, Session, SlotKind,
};
use serde::{Deserialize, Serialize};

use crate::catalog::SkillNameIndex;
use crate::tree::{TreeAction, TreeRequest, TreeResult, TreeRow, TreeScope, plan_tree};
use crate::{AblationRow, MetricDelta, WhatIfReport, ablate, percent_change, what_if};

pub const DEFAULT_INSPECT_METRICS: &[MetricId] = &[
    MetricId::CombinedDps,
    MetricId::MinionDps,
    MetricId::CombinedAps,
    MetricId::MainHandAvgHit,
    MetricId::CritChance,
    MetricId::CritMult,
    MetricId::Ehp,
    MetricId::MaxLife,
    MetricId::MaxEs,
    MetricId::MaxMana,
    MetricId::Spirit,
    MetricId::Armour,
    MetricId::Evasion,
    MetricId::EvadeChance,
    MetricId::BlockChance,
    MetricId::FireRes,
    MetricId::ColdRes,
    MetricId::LightningRes,
    MetricId::ChaosRes,
    MetricId::WorstMaxHit,
    MetricId::PhysMaxHit,
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TargetRef {
    Slot {
        slot: String,
    },
    Passive {
        graph_id: u32,
    },
    JewelSocket {
        graph_id: u32,
    },
    Skill {
        skill_id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        group_id: Option<String>,
    },
    ScenarioField {
        field: String,
    },
    Coverage {
        category: String,
    },
    Source {
        instance_id: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CharacterSummary {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub class_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ascendancy: Option<String>,
    pub level: u8,
    pub active_weapon_set: u8,
    pub meta_present: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillSummary {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub main_skill_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub main_skill_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub main_skill_level: Option<u16>,
    pub main_skill_quality: u16,
    pub linked_supports: Vec<String>,
    pub active_buffs: Vec<(String, u16)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skill_groups: Vec<SkillGroupSummary>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillGroupSummary {
    pub id: String,
    pub label: String,
    pub enabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slot: Option<String>,
    pub gems: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GearEntrySummary {
    pub slot: String,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base_id: Option<String>,
    pub target_ref: TargetRef,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PassiveEntrySummary {
    pub graph_id: u32,
    pub name: String,
    pub kind: String,
    pub target_ref: TargetRef,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PassivesSummary {
    pub total_allocated: usize,
    pub ascendancy_allocated: usize,
    pub jewel_sockets: Vec<PassiveEntrySummary>,
    pub keystones: Vec<PassiveEntrySummary>,
    pub notables: Vec<PassiveEntrySummary>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CoverageSummary {
    pub modeled_slots: usize,
    pub no_combat_slots: usize,
    pub unsupported_count: usize,
    #[serde(default)]
    pub excluded_count: usize,
    #[serde(default)]
    pub inactive_count: usize,
    pub ambiguous_count: usize,
    pub missing_scenario_inputs: Vec<String>,
    pub by_category: BTreeMap<String, usize>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InspectReport {
    pub complete: bool,
    pub character: CharacterSummary,
    pub skills: SkillSummary,
    pub gear: Vec<GearEntrySummary>,
    pub passives: PassivesSummary,
    pub metrics: BTreeMap<MetricId, f64>,
    pub coverage: CoverageSummary,
    pub coverage_gate: CoverageGate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Error,
    Warn,
    Info,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DiagnosticFinding {
    pub severity: Severity,
    pub code: String,
    pub target_ref: TargetRef,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub count: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
}

impl DiagnosticFinding {
    fn new(severity: Severity, code: impl Into<String>, target_ref: TargetRef) -> Self {
        Self {
            severity,
            code: code.into(),
            target_ref,
            value: None,
            target: None,
            count: None,
            field: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DiagnoseReport {
    pub complete: bool,
    pub primary_damage_metric: MetricId,
    pub findings: Vec<DiagnosticFinding>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub top_impacts: Vec<AblationRow>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub refundable_passives: Vec<TreeRow>,
    pub coverage_gate: CoverageGate,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BuildDiffReport {
    pub base_complete: bool,
    pub target_complete: bool,
    pub base_unsupported_count: usize,
    pub target_unsupported_count: usize,
    #[serde(default)]
    pub base_excluded_count: usize,
    #[serde(default)]
    pub base_inactive_count: usize,
    #[serde(default)]
    pub target_excluded_count: usize,
    #[serde(default)]
    pub target_inactive_count: usize,
    pub deltas: Vec<MetricDelta>,
    pub passives_added: Vec<u32>,
    pub passives_removed: Vec<u32>,
    pub bases_added: Vec<(SlotKind, String)>,
    pub bases_removed: Vec<(SlotKind, String)>,
    pub supports_added: Vec<String>,
    pub supports_removed: Vec<String>,
    pub buffs_added: Vec<String>,
    pub buffs_removed: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub main_skill_change: Option<(Option<String>, Option<String>)>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ApplyPatchesReport {
    pub complete: bool,
    pub what_if: WhatIfReport,
    pub build: BuildSpec,
}

fn summarize_coverage(gate: &CoverageGate) -> CoverageSummary {
    let mut by_category = BTreeMap::<String, usize>::new();
    let mut missing = BTreeSet::new();
    for entry in &gate.unsupported {
        let cat = if let Some(field) = entry.reason.strip_prefix("missing_scenario_input:") {
            missing.insert(field.to_owned());
            "missing_scenario_input"
        } else if matches!(
            entry.reason.as_str(),
            "unmatched_item_line" | "ambiguous_item_line"
        ) {
            "parse"
        } else {
            "other"
        };
        *by_category.entry(cat.to_owned()).or_default() += 1;
    }
    for entry in &gate.excluded {
        *by_category.entry(entry.reason.clone()).or_default() += 1;
    }
    CoverageSummary {
        modeled_slots: gate.modeled_slots,
        no_combat_slots: gate.no_combat_slots,
        unsupported_count: gate.unsupported.len(),
        excluded_count: gate.excluded.len(),
        inactive_count: gate.inactive.len(),
        ambiguous_count: gate.ambiguous.len(),
        missing_scenario_inputs: missing.into_iter().collect(),
        by_category,
    }
}

fn slot_kind_str(slot: SlotKind) -> &'static str {
    match slot {
        SlotKind::WeaponMain => "weapon_main",
        SlotKind::WeaponOff => "weapon_off",
        SlotKind::Armour => "armour",
        SlotKind::Shield => "shield",
        SlotKind::Quiver => "quiver",
        SlotKind::Jewellery => "jewellery",
        SlotKind::Flask => "flask",
        SlotKind::Charm => "charm",
        SlotKind::Jewel => "jewel",
        SlotKind::Unknown => "unknown",
    }
}

fn target_ref_for_meta_slot(slot: &str) -> TargetRef {
    if let Some(id_str) = slot
        .strip_prefix("Jewel ")
        .or_else(|| slot.strip_prefix("jewel "))
        && let Ok(graph_id) = id_str.trim().parse::<u32>()
        && graph_id > 0
    {
        return TargetRef::JewelSocket { graph_id };
    }
    TargetRef::Slot {
        slot: slot.to_owned(),
    }
}

fn first_item_title(raw_text: &str) -> String {
    let lines: Vec<_> = raw_text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with("Rarity:") && !l.starts_with("Item Class:"))
        .take(2)
        .collect();
    if lines.is_empty() {
        "Item".into()
    } else {
        lines.join(" · ")
    }
}

fn primary_damage_metric(metrics: &BTreeMap<MetricId, f64>) -> MetricId {
    let combined = metrics.get(&MetricId::CombinedDps).copied().unwrap_or(0.0);
    let minion = metrics.get(&MetricId::MinionDps).copied().unwrap_or(0.0);
    if combined < 1.0 && minion > 0.0 {
        MetricId::MinionDps
    } else {
        MetricId::CombinedDps
    }
}

fn inspect_metrics_for(session: &Session) -> Vec<MetricId> {
    let sc = &session.build().scenario;
    let has_pack = session.pack().is_some();
    let has_acc = has_pack || sc.enemy_accuracy.is_some();
    let has_hit = has_pack
        || sc
            .enemy_hit_damage
            .is_some_and(|dmg| dmg.iter().copied().sum::<f64>() > 0.0);
    DEFAULT_INSPECT_METRICS
        .iter()
        .copied()
        .filter(|m| match m {
            MetricId::EvadeChance => has_acc,
            MetricId::Ehp => has_acc && has_hit,
            _ => true,
        })
        .collect()
}

fn summarize_character(
    build: &BuildSpec,
    pack: Option<&pobr_core::GamePack>,
    meta: Option<&BuildMeta>,
) -> CharacterSummary {
    let ascendancy = meta
        .map(|m| m.ascendancy_name.trim())
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .or_else(|| {
            pack.and_then(|p| {
                build
                    .allocated_passives
                    .iter()
                    .filter_map(|&id| p.passive(id))
                    .find_map(|n| n.ascendancy.clone())
            })
        });
    CharacterSummary {
        name: meta
            .map(|m| m.name.trim())
            .filter(|s| !s.is_empty())
            .map(str::to_owned),
        class_name: build.class_name.clone(),
        ascendancy,
        level: build.level,
        active_weapon_set: meta.map_or(1, |m| m.active_weapon_set.max(1)),
        meta_present: meta.is_some(),
    }
}

fn summarize_skills(
    build: &BuildSpec,
    pack: Option<&pobr_core::GamePack>,
    locale: Option<&LocalePack>,
    meta: Option<&BuildMeta>,
) -> SkillSummary {
    let skill_names = pack.map(SkillNameIndex::build);
    let main_skill_id = build.skill_level.as_ref().map(|(id, _)| id.clone());
    let main_skill_name = main_skill_id
        .as_deref()
        .map(|id| match (pack, &skill_names) {
            (Some(p), Some(idx)) => idx.name(p, locale, id),
            _ => id.to_owned(),
        });
    let skill_groups = meta.map_or_else(Vec::new, |m| {
        m.skill_groups
            .iter()
            .map(|g| SkillGroupSummary {
                id: g.id.clone(),
                label: g.label.clone(),
                enabled: g.enabled,
                slot: g.slot.clone(),
                gems: g.gems.iter().map(|gem| gem.skill_id.clone()).collect(),
            })
            .collect()
    });
    SkillSummary {
        main_skill_id,
        main_skill_name,
        main_skill_level: build.skill_level.as_ref().map(|(_, lv)| *lv),
        main_skill_quality: build.skill_quality,
        linked_supports: build.linked_supports.clone(),
        active_buffs: build.active_buffs.clone(),
        skill_groups,
    }
}

fn summarize_gear(
    build: &BuildSpec,
    pack: Option<&pobr_core::GamePack>,
    locale: Option<&LocalePack>,
    meta: Option<&BuildMeta>,
) -> Vec<GearEntrySummary> {
    if let Some(m) = meta {
        if !m.items.is_empty() {
            return m
                .items
                .iter()
                .map(|(slot, raw)| GearEntrySummary {
                    slot: slot.clone(),
                    label: first_item_title(raw),
                    base_id: None,
                    target_ref: target_ref_for_meta_slot(slot),
                })
                .collect();
        }
        if !m.slot_item_ids.is_empty() {
            return m
                .slot_item_ids
                .iter()
                .map(|(slot, item_id)| {
                    let label = m
                        .vault_items
                        .get(item_id)
                        .map_or_else(|| item_id.clone(), |raw| first_item_title(raw));
                    GearEntrySummary {
                        slot: slot.clone(),
                        label,
                        base_id: None,
                        target_ref: target_ref_for_meta_slot(slot),
                    }
                })
                .collect();
        }
    }
    build
        .equipped_bases
        .iter()
        .enumerate()
        .map(|(idx, (slot, base_id))| {
            let slot_str = slot_kind_str(*slot).to_owned();
            let label = pack
                .and_then(|p| p.base_item(base_id))
                .map(|b| {
                    locale
                        .map_or(b.name.as_str(), |l| l.display_base_item(&b.id, &b.name))
                        .to_owned()
                })
                .unwrap_or_else(|| base_id.clone());
            GearEntrySummary {
                slot: format!("{slot_str}#{idx}"),
                label,
                base_id: Some(base_id.clone()),
                target_ref: TargetRef::Slot { slot: slot_str },
            }
        })
        .collect()
}

fn summarize_passives(
    build: &BuildSpec,
    pack: Option<&pobr_core::GamePack>,
    locale: Option<&LocalePack>,
) -> PassivesSummary {
    let mut ascendancy_allocated = 0;
    let mut jewel_sockets = Vec::new();
    let mut keystones = Vec::new();
    let mut notables = Vec::new();
    for &graph_id in &build.allocated_passives {
        let Some(node) = pack.and_then(|p| p.passive(graph_id)) else {
            continue;
        };
        if node.ascendancy.is_some() {
            ascendancy_allocated += 1;
        }
        let name = locale
            .map_or(node.name.as_str(), |l| {
                l.display_passive(&node.id, &node.name)
            })
            .to_owned();
        let entry = |kind: &str, target_ref| PassiveEntrySummary {
            graph_id,
            name,
            kind: kind.into(),
            target_ref,
        };
        if node.is_jewel_socket {
            jewel_sockets.push(entry("jewel_socket", TargetRef::JewelSocket { graph_id }));
        } else if node.is_keystone {
            keystones.push(entry("keystone", TargetRef::Passive { graph_id }));
        } else if node.is_notable {
            notables.push(entry("notable", TargetRef::Passive { graph_id }));
        }
    }
    PassivesSummary {
        total_allocated: build.allocated_passives.len(),
        ascendancy_allocated,
        jewel_sockets,
        keystones,
        notables,
    }
}

pub fn inspect_build(
    session: &Session,
    meta: Option<&BuildMeta>,
    locale: Option<&LocalePack>,
) -> InspectReport {
    let build = session.build();
    let pack = session.pack().map(|p| p.as_ref());
    let metrics_req = inspect_metrics_for(session);
    let eval = session.eval(&metrics_req);
    let coverage = summarize_coverage(&eval.coverage_gate);
    InspectReport {
        complete: eval.complete,
        character: summarize_character(build, pack, meta),
        skills: summarize_skills(build, pack, locale, meta),
        gear: summarize_gear(build, pack, locale, meta),
        passives: summarize_passives(build, pack, locale),
        metrics: eval.metrics,
        coverage,
        coverage_gate: eval.coverage_gate,
    }
}

fn diagnose_pack_rules(
    build: &BuildSpec,
    pack: &pobr_core::GamePack,
    meta: Option<&BuildMeta>,
    findings: &mut Vec<DiagnosticFinding>,
) {
    // 1. Duplicate support gem families within a skill group.
    let check_group_families =
        |supports: &[&str], group_id: Option<&str>, findings: &mut Vec<DiagnosticFinding>| {
            let mut seen = BTreeMap::<&str, &str>::new();
            let mut reported = BTreeSet::<(&str, &str)>::new();
            for &sid in supports {
                let Some(set) = pack.primary_skill_set(sid).filter(|s| s.is_support) else {
                    continue;
                };
                for fam in &set.gem_families {
                    if let Some(&first) = seen.get(fam.as_str()) {
                        if first != set.effect_id
                            && reported.insert((set.effect_id.as_str(), fam.as_str()))
                        {
                            findings.push(DiagnosticFinding {
                                field: Some(fam.clone()),
                                ..DiagnosticFinding::new(
                                    Severity::Error,
                                    "duplicate_support_family",
                                    TargetRef::Skill {
                                        skill_id: set.effect_id.clone(),
                                        group_id: group_id.map(str::to_owned),
                                    },
                                )
                            });
                        }
                    } else {
                        seen.insert(fam.as_str(), set.effect_id.as_str());
                    }
                }
            }
        };

    if let Some(m) = meta
        && !m.skill_groups.is_empty()
    {
        for group in m.skill_groups.iter().filter(|g| g.enabled) {
            let sups: Vec<&str> = group
                .gems
                .iter()
                .filter(|g| g.enabled)
                .map(|g| g.skill_id.as_str())
                .collect();
            check_group_families(&sups, Some(&group.id), findings);
        }
    } else {
        let main_supports: Vec<&str> = build
            .linked_supports
            .iter()
            .map(String::as_str)
            .chain(build.supports.iter().map(|s| s.id.as_str()))
            .collect();
        check_group_families(&main_supports, None, findings);

        let mut buff_groups = BTreeMap::<&str, Vec<&str>>::new();
        for (bf, sup) in &build.active_buff_supports {
            buff_groups
                .entry(bf.as_str())
                .or_default()
                .push(sup.as_str());
        }
        for sups in buff_groups.values() {
            check_group_families(sups, None, findings);
        }
    }

    // 2. Duplicate Lineage support gems across skill groups (limited to 1 per character).
    let mut lineage_counts = BTreeMap::<&str, (usize, Option<String>)>::new();
    if let Some(m) = meta
        && !m.skill_groups.is_empty()
    {
        for group in m.skill_groups.iter().filter(|g| g.enabled) {
            for gem in group.gems.iter().filter(|g| g.enabled) {
                if let Some(set) = pack
                    .primary_skill_set(&gem.skill_id)
                    .filter(|s| s.is_support && s.is_lineage)
                {
                    let entry = lineage_counts
                        .entry(set.effect_id.as_str())
                        .or_insert((0, Some(group.id.clone())));
                    entry.0 += 1;
                }
            }
        }
    } else if !build.socketed_supports.is_empty() {
        for sid in &build.socketed_supports {
            if let Some(set) = pack
                .primary_skill_set(sid)
                .filter(|s| s.is_support && s.is_lineage)
            {
                lineage_counts
                    .entry(set.effect_id.as_str())
                    .or_insert((0, None))
                    .0 += 1;
            }
        }
    } else {
        let main_id = build.skill_level.as_ref().map(|(id, _)| id.as_str());
        let mut seen_pairs = BTreeSet::<(Option<&str>, &str)>::new();
        for sid in &build.linked_supports {
            if let Some(set) = pack
                .primary_skill_set(sid)
                .filter(|s| s.is_support && s.is_lineage)
                && seen_pairs.insert((main_id, set.effect_id.as_str()))
            {
                lineage_counts
                    .entry(set.effect_id.as_str())
                    .or_insert((0, None))
                    .0 += 1;
            }
        }
        for (bf, sid) in &build.active_buff_supports {
            if let Some(set) = pack
                .primary_skill_set(sid)
                .filter(|s| s.is_support && s.is_lineage)
                && seen_pairs.insert((Some(bf.as_str()), set.effect_id.as_str()))
            {
                lineage_counts
                    .entry(set.effect_id.as_str())
                    .or_insert((0, None))
                    .0 += 1;
            }
        }
    }
    for (effect_id, (count, group_id)) in lineage_counts {
        if count > 1 {
            findings.push(DiagnosticFinding {
                count: Some(count),
                ..DiagnosticFinding::new(
                    Severity::Error,
                    "duplicate_lineage_support",
                    TargetRef::Skill {
                        skill_id: effect_id.to_owned(),
                        group_id,
                    },
                )
            });
        }
    }

    // 3. Unsatisfied passive unlock constraints or conflicting mutually-exclusive choices.
    let allocated: BTreeSet<u32> = build.allocated_passives.iter().copied().collect();
    let active_asc = crate::active_ascendancy(pack, build);
    for &graph_id in &allocated {
        let Some(node) = pack.passive(graph_id) else {
            continue;
        };
        if !crate::unlock_constraint_satisfied(node, active_asc, &allocated) {
            findings.push(DiagnosticFinding::new(
                Severity::Error,
                "unsatisfied_passive_unlock",
                TargetRef::Passive { graph_id },
            ));
        }
        if crate::multiple_choice_conflict(pack, node, &allocated) {
            findings.push(DiagnosticFinding::new(
                Severity::Error,
                "conflicting_passive_choice",
                TargetRef::Passive { graph_id },
            ));
        }
    }

    // 4. Inherent uncraftable item-granted skills whose granting base item is not equipped.
    let equipped: BTreeSet<&str> = build
        .equipped_bases
        .iter()
        .map(|(_, id)| id.as_str())
        .collect();
    let mut checked_skills = BTreeSet::<&str>::new();
    let active_skills = build
        .skill_level
        .iter()
        .map(|(id, _)| id.as_str())
        .chain(build.active_buffs.iter().map(|(id, _)| id.as_str()));
    for skill_id in active_skills {
        if !checked_skills.insert(skill_id) {
            continue;
        }
        let Some(grant) = pack
            .item_granted_skills
            .get(skill_id)
            .filter(|g| !g.base_items.is_empty())
        else {
            continue;
        };
        if !pack
            .primary_skill_set(skill_id)
            .is_some_and(|s| s.uncraftable_gem)
        {
            continue;
        }
        if !grant
            .base_items
            .iter()
            .any(|base| equipped.contains(base.as_str()))
        {
            findings.push(DiagnosticFinding {
                field: grant.base_items.first().cloned(),
                ..DiagnosticFinding::new(
                    Severity::Warn,
                    "missing_skill_granting_base",
                    TargetRef::Skill {
                        skill_id: skill_id.to_owned(),
                        group_id: None,
                    },
                )
            });
        }
    }
}

pub fn diagnose_build(
    session: &Session,
    meta: Option<&BuildMeta>,
    _locale: Option<&LocalePack>,
    deep: bool,
) -> DiagnoseReport {
    let build = session.build();
    let metrics_req = inspect_metrics_for(session);
    let eval = session.eval(&metrics_req);
    let primary = primary_damage_metric(&eval.metrics);
    let mut findings = Vec::new();

    if build.skill_level.is_none() {
        findings.push(DiagnosticFinding::new(
            Severity::Error,
            "missing_main_skill",
            TargetRef::Skill {
                skill_id: String::new(),
                group_id: None,
            },
        ));
    }

    if let Some(pack) = session.pack() {
        diagnose_pack_rules(build, pack, meta, &mut findings);
    }

    for (metric, code, target) in [
        (MetricId::FireRes, "uncapped_fire_res", 75.0),
        (MetricId::ColdRes, "uncapped_cold_res", 75.0),
        (MetricId::LightningRes, "uncapped_lightning_res", 75.0),
        (MetricId::ChaosRes, "negative_chaos_res", 0.0),
    ] {
        if let Some(&value) = eval.metrics.get(&metric)
            && value < target
        {
            findings.push(DiagnosticFinding {
                value: Some(value),
                target: Some(target),
                ..DiagnosticFinding::new(
                    Severity::Warn,
                    code,
                    TargetRef::Slot {
                        slot: "armour".into(),
                    },
                )
            });
        }
    }

    let cov = summarize_coverage(&eval.coverage_gate);
    for field in &cov.missing_scenario_inputs {
        findings.push(DiagnosticFinding {
            field: Some(field.clone()),
            ..DiagnosticFinding::new(
                Severity::Warn,
                "missing_scenario_input",
                TargetRef::ScenarioField {
                    field: field.clone(),
                },
            )
        });
    }

    let non_input_issues = cov.unsupported_count
        - cov
            .by_category
            .get("missing_scenario_input")
            .copied()
            .unwrap_or(0)
        + cov.excluded_count
        + cov.ambiguous_count;
    if non_input_issues > 0 {
        findings.push(DiagnosticFinding {
            count: Some(non_input_issues),
            ..DiagnosticFinding::new(
                Severity::Info,
                "incomplete_coverage",
                TargetRef::Coverage {
                    category: "all".into(),
                },
            )
        });
    }

    let mut top_impacts = Vec::new();
    let mut refundable_passives = Vec::new();
    if deep {
        top_impacts = ablate(session, primary).into_iter().take(5).collect();
        if let Ok(scope) = TreeScope::infer_from_session(session, meta.map(|m| &m.weapon_set_nodes))
            && scope.start_node.is_some()
            && let Ok(TreeResult::Refund { rows }) = plan_tree(
                session,
                TreeRequest {
                    scope,
                    action: TreeAction::Refund { metric: primary },
                },
            )
        {
            refundable_passives = rows
                .into_iter()
                .filter(|row| row.added_unsupported == 0)
                .take(5)
                .collect();
        }
    }

    DiagnoseReport {
        complete: eval.complete,
        primary_damage_metric: primary,
        findings,
        top_impacts,
        refundable_passives,
        coverage_gate: eval.coverage_gate,
    }
}

pub fn diff_builds(
    base: &Session,
    _base_meta: Option<&BuildMeta>,
    target: &Session,
    _target_meta: Option<&BuildMeta>,
    metrics: &[MetricId],
) -> BuildDiffReport {
    let fallback;
    let chosen = if metrics.is_empty() {
        fallback = inspect_metrics_for(base);
        fallback.as_slice()
    } else {
        metrics
    };
    let a = base.eval(chosen);
    let b = target.eval(chosen);
    let deltas = chosen
        .iter()
        .filter_map(|&metric| {
            let before = a.metrics.get(&metric).copied()?;
            let after = b.metrics.get(&metric).copied()?;
            let delta = after - before;
            Some(MetricDelta {
                metric,
                before,
                after,
                delta,
                pct_change: percent_change(delta, before),
            })
        })
        .collect();

    let ba = base.build();
    let bb = target.build();

    let pa: BTreeSet<_> = ba.allocated_passives.iter().copied().collect();
    let pb: BTreeSet<_> = bb.allocated_passives.iter().copied().collect();
    let passives_added: Vec<_> = pb.difference(&pa).copied().collect();
    let passives_removed: Vec<_> = pa.difference(&pb).copied().collect();

    // Remove one matched base at a time so dual rings with identical bases diff accurately.
    let mut bases_removed = ba.equipped_bases.clone();
    let mut bases_added = Vec::new();
    for item in &bb.equipped_bases {
        if let Some(pos) = bases_removed.iter().position(|x| x == item) {
            bases_removed.remove(pos);
        } else {
            bases_added.push(item.clone());
        }
    }

    let sa: BTreeSet<_> = ba.linked_supports.iter().cloned().collect();
    let sb: BTreeSet<_> = bb.linked_supports.iter().cloned().collect();
    let supports_added = sb.difference(&sa).cloned().collect();
    let supports_removed = sa.difference(&sb).cloned().collect();

    let fa: BTreeSet<_> = ba.active_buffs.iter().map(|(id, _)| id.clone()).collect();
    let fb: BTreeSet<_> = bb.active_buffs.iter().map(|(id, _)| id.clone()).collect();
    let buffs_added = fb.difference(&fa).cloned().collect();
    let buffs_removed = fa.difference(&fb).cloned().collect();

    let skill_a = ba.skill_level.as_ref().map(|(id, _)| id.clone());
    let skill_b = bb.skill_level.as_ref().map(|(id, _)| id.clone());
    let main_skill_change = (skill_a != skill_b).then_some((skill_a, skill_b));

    BuildDiffReport {
        base_complete: a.complete,
        target_complete: b.complete,
        base_unsupported_count: a.coverage_gate.unsupported.len(),
        target_unsupported_count: b.coverage_gate.unsupported.len(),
        base_excluded_count: a.coverage_gate.excluded.len(),
        base_inactive_count: a.coverage_gate.inactive.len(),
        target_excluded_count: b.coverage_gate.excluded.len(),
        target_inactive_count: b.coverage_gate.inactive.len(),
        deltas,
        passives_added,
        passives_removed,
        bases_added,
        bases_removed,
        supports_added,
        supports_removed,
        buffs_added,
        buffs_removed,
        main_skill_change,
    }
}

/// Stateless CoW application of `patches`, returning both `what_if` deltas and the resulting `BuildSpec`.
pub fn apply_patches(
    session: &Session,
    patches: &[BuildPatch],
    metrics: &[MetricId],
) -> ApplyPatchesReport {
    let chosen = if metrics.is_empty() {
        &[MetricId::CombinedDps, MetricId::MaxLife][..]
    } else {
        metrics
    };
    let report = what_if(session, patches, chosen);
    let mut cloned = session.clone();
    for patch in patches {
        cloned.apply_patch(patch);
    }
    ApplyPatchesReport {
        complete: report.complete,
        what_if: report,
        build: cloned.build().clone(),
    }
}
