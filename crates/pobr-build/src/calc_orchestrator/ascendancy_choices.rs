//! Selected multi-choice passive effects (e.g. PoE2 1.0 ascendancy choice
//! notables). `PassiveSkills` stores choices in separate rows whose graph IDs
//! are absent from the allocatable passive graph; `pobr-pack` projects each
//! choice into its parent [`PassiveNodeDef::variant_effects`].
//!
//! Never look up an effect ID as though it were a second allocated node, and
//! never hardcode choice numbers or node IDs here.

use std::collections::HashSet;

use super::collect::{combine_wrapped, engine_ctx};
use super::skill::resolve::parse_gem_property_bonus;
use super::sources::{GEM_PROPERTY_READER, LineFate, SourceWriter};
use crate::{Build, BuildData};
use pobr_data::catalog::{PassiveNodeDef, PassiveVariantEffect};
use pobr_data::passive_tree::NodeId;
use pobr_rules::ingest::passive::{AllocatedNode, node_source};

enum ChoiceResolution<'d> {
    Matched {
        parent_def: &'d PassiveNodeDef,
        effect: &'d PassiveVariantEffect,
    },
    Mismatch {
        ascendancy: bool,
        diagnostic: String,
    },
}

fn ascendancy_name_for_id<'d>(data: &'d BuildData, asc_id: &str) -> Option<&'d str> {
    data.passive_classes
        .iter()
        .flat_map(|class| class.ascendancies.iter())
        .find(|asc| asc.id == asc_id)
        .map(|asc| asc.name.as_str())
}

fn resolve_override<'d>(
    build: &Build,
    data: &'d BuildData,
    parent: u32,
    effect_id: u32,
) -> ChoiceResolution<'d> {
    let Some(parent_def) = data.passive_nodes.get(&parent) else {
        return ChoiceResolution::Mismatch {
            ascendancy: true,
            diagnostic: format!(
                "VariantOverride({parent}={effect_id}): unknown passive node {parent}"
            ),
        };
    };
    let ascendancy = parent_def.ascendancy_id.is_some();
    if let Some(asc_id) = parent_def.ascendancy_id.as_deref() {
        let expected = ascendancy_name_for_id(data, asc_id);
        let actual = build.character.ascendancy_name.as_str();
        if expected != Some(actual) {
            return ChoiceResolution::Mismatch {
                ascendancy: true,
                diagnostic: format!(
                    "VariantOverride({parent}={effect_id}): node belongs to ascendancy {}, but character ascendancy is {}",
                    expected.unwrap_or(asc_id),
                    if actual.is_empty() { "<none>" } else { actual }
                ),
            };
        }
    }
    if parent_def.variant_effects.is_empty() {
        return ChoiceResolution::Mismatch {
            ascendancy,
            diagnostic: format!(
                "VariantOverride({parent}={effect_id}): node {parent} ({}) has no variant_effects in passive tree data",
                parent_def.name.as_deref().unwrap_or(&parent_def.id)
            ),
        };
    }
    match parent_def
        .variant_effects
        .iter()
        .find(|entry| entry.effect == effect_id)
    {
        Some(effect) => ChoiceResolution::Matched { parent_def, effect },
        None => ChoiceResolution::Mismatch {
            ascendancy,
            diagnostic: format!(
                "VariantOverride({parent}={effect_id}): effect {effect_id} not found on node {parent} ({})",
                parent_def.name.as_deref().unwrap_or(&parent_def.id)
            ),
        },
    }
}

fn choice_stat_lines(parent_def: &PassiveNodeDef, effect: &PassiveVariantEffect) -> Vec<String> {
    let parent_lines: HashSet<&str> = parent_def.stats.iter().map(String::as_str).collect();
    effect
        .stats
        .iter()
        .filter(|line| !parent_lines.contains(line.as_str()))
        .map(|line| {
            // Keep wrapped single-stat descriptions on one line so they parse
            // or report cleanly as one modifier line.
            if line.contains('\n') {
                line.lines()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join(" ")
            } else {
                line.clone()
            }
        })
        .collect()
}

fn allocated_overrides(build: &Build) -> Vec<(u32, u32)> {
    if build.tree.variant_overrides.is_empty() {
        return Vec::new();
    }
    let allocated: HashSet<u32> = build.tree.allocated_nodes.iter().map(|id| id.0).collect();
    let mut pairs: Vec<(u32, u32)> = build
        .tree
        .variant_overrides
        .iter()
        .filter(|(node, _)| allocated.contains(&node.0))
        .map(|(node, &effect)| (node.0, effect))
        .collect();
    pairs.sort_unstable();
    pairs
}

/// Gem level/quality lines granted by selected multi-choice passive effects
/// (e.g. Gemling Legionnaire's Implanted Gems). Read before gem level resolution.
pub(super) fn gem_bonus_lines(build: &Build, data: &BuildData) -> Vec<String> {
    let mut lines = Vec::new();
    for (parent, effect_id) in allocated_overrides(build) {
        if let ChoiceResolution::Matched { parent_def, effect } =
            resolve_override(build, data, parent, effect_id)
        {
            for line in choice_stat_lines(parent_def, effect) {
                if parse_gem_property_bonus(&line).is_some() {
                    lines.push(line);
                }
            }
        }
    }
    lines
}

/// Appends parsed choice modifiers from game data into `passive_nodes`, records
/// gem-bonus lines as read by [`GEM_PROPERTY_READER`], forwards unrecognized
/// choice stat lines to `unsupported`, and emits diagnostics whenever an
/// allocated override fails to match passive tree data.
pub(super) fn append_choice_nodes(
    session: &mut SourceWriter,
    build: &Build,
    data: &BuildData,
    passive_nodes: &mut Vec<AllocatedNode>,
    unsupported: &mut Vec<(u32, String)>,
) {
    for (parent, effect_id) in allocated_overrides(build) {
        match resolve_override(build, data, parent, effect_id) {
            ChoiceResolution::Mismatch {
                ascendancy,
                diagnostic,
            } => {
                let source = node_source(parent, ascendancy);
                session.record_unsupported_modifier_text(format!("Tree:{parent}: {diagnostic}"));
                session.note_line(&source, &diagnostic, LineFate::Unparsed);
            }
            ChoiceResolution::Matched { parent_def, effect } => {
                let ascendancy = parent_def.ascendancy_id.is_some();
                let source = node_source(parent, ascendancy);
                let mut to_parse = Vec::new();
                for line in choice_stat_lines(parent_def, effect) {
                    if parse_gem_property_bonus(&line).is_some() {
                        session.note_line(&source, &line, LineFate::ReadBy(GEM_PROPERTY_READER));
                    } else {
                        to_parse.push(line);
                    }
                }
                if !to_parse.is_empty() {
                    let (modifier_texts, dropped) = combine_wrapped(to_parse, engine_ctx(data));
                    unsupported.extend(dropped.into_iter().map(|line| (parent, line)));
                    if !modifier_texts.is_empty() {
                        passive_nodes.push(AllocatedNode {
                            native: None,
                            node_id: NodeId(parent),
                            ascendancy,
                            modifier_texts,
                        });
                    }
                }
            }
        }
    }
}
