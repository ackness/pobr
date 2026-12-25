//! Shared passive-jewel state for calculation, tree display and allocation planning.

use crate::{Build, BuildData};
use pobr_data::catalog::{PassiveNodeDef, PassiveNodeKind};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub struct PassiveJewelState {
    #[serde(default)]
    pub class_starts: BTreeMap<String, u32>,
    #[serde(default)]
    pub allocation_grants: Vec<AllocationGrant>,
    #[serde(default)]
    #[cfg_attr(feature = "ts-rs", ts(as = "BTreeMap<String, JewelNodeOverride>"))]
    pub nodes: BTreeMap<u32, JewelNodeOverride>,
    #[serde(default)]
    pub conquered: BTreeSet<u32>,
    #[serde(default)]
    pub unresolved: BTreeSet<u32>,
    #[serde(default)]
    pub rings: Vec<JewelRing>,
    /// One catalog per socket. Unallocated notables can be configured before spending a point.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts-rs", ts(as = "Option<Vec<TimelessJewel>>", optional))]
    pub timeless: Vec<TimelessJewel>,
    #[serde(skip)]
    pub invalid_timeless_choices: Vec<(u32, u32)>,
    #[serde(default)]
    pub warnings: Vec<String>,
    #[serde(skip)]
    pub handled_modifiers: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub struct TimelessJewel {
    pub socket_node: u32,
    pub notables: Vec<u32>,
    pub candidates: Vec<TimelessCandidate>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub struct TimelessCandidate {
    pub id: String,
    pub name: String,
    pub stats: Vec<String>,
}

/// Per-family transformation contract for a Timeless Jewel (`AlternateTreeVersions`
/// and `AlternatePassiveSkills` / `AlternatePassiveAdditions`).
///
/// ## 1.0.0.4.3 `base/jewel_tables.json` integration boundary (after #475 merges)
///
/// The active 1.0.0.2.5 data lock only ships `overlay/passive_jewels.json`, which
/// carries `AlternatePassiveSkills` IDs and rendered lines without `SpawnWeight`,
/// `Stat{1..4}Min/Max`, or `AlternateTreeVersions` flags. Once #475 lands
/// `base/jewel_tables.json` (`schema: "jewel_tables/v1"`, sourced from the 7
/// `passive-tree/supplement` tables: `AlternateTreeVersions`, `AlternatePassiveSkills`,
/// `AlternatePassiveAdditions`, `AlternateTreeExtraAdditionsFromJewelStats`,
/// `AlternateTreeExtraPassiveOverridesFromJewelStats`, `PassiveJewelRadii`, and
/// `PassiveJewelSlots`), replace the overlay fallback inside
/// [`timeless_family_catalog`] so that:
/// 1. `replaces_small_normal` / `replaces_small_attribute` come from
///    `AlternateTreeVersions.{SmallNormalPassiveReplaced, SmallAttributeReplaced}`
///    and small/attribute additions come from `AlternatePassiveAdditions`.
/// 2. `notable_candidates` come from `AlternatePassiveSkills` filtered by
///    `AlternateTreeVersion`, `PassiveType` containing `3` (Notable), and
///    `SpawnWeight > 0` (excluding zero-weight rows such as `abyss_notable_22`),
///    rendering `Stats` with `Stat{1..4}Min..=Max` via `stat_descriptions`.
/// 3. Explicit notable-override jewel stats resolve through
///    `AlternateTreeExtraPassiveOverridesFromJewelStats` -> `PassiveSkills`, and
///    extra additions resolve through `AlternateTreeExtraAdditionsFromJewelStats`.
/// 4. Client data still provides no seed-to-node lookup (`seed_tables = "unavailable"`),
///    so notable outcomes remain explicit user choices and are never inferred from seeds.
#[derive(Debug, Clone)]
struct TimelessFamilyCatalog {
    /// Whether normal (non-attribute) small passives in radius are replaced
    /// (`AlternateTreeVersions.SmallNormalPassiveReplaced`: true for Abyss, false for Kalguuran).
    replaces_small_normal: bool,
    /// Valid alternate notable outcomes for this conquest family.
    notable_candidates: Vec<TimelessCandidate>,
}

fn timeless_family_catalog(data: &BuildData, family: &str) -> TimelessFamilyCatalog {
    let (prefix, replaces_small_normal) = match family {
        "abyss" => ("abyss_notable_", true),
        "kalguur" => ("kalguur_notable", false),
        _ => {
            return TimelessFamilyCatalog {
                replaces_small_normal: true,
                notable_candidates: Vec::new(),
            };
        }
    };
    let notable_candidates = data
        .passive_jewels
        .nodes
        .iter()
        .filter(|(id, _)| {
            id.strip_prefix(prefix)
                .is_some_and(|suffix| suffix.parse::<u32>().is_ok())
        })
        .map(|(id, passive)| TimelessCandidate {
            id: id.clone(),
            name: passive.name.clone(),
            stats: passive.stats.clone(),
        })
        .collect();
    TimelessFamilyCatalog {
        replaces_small_normal,
        notable_candidates,
    }
}

impl PassiveJewelState {
    pub(crate) fn replaces(&self, skill: u32) -> bool {
        self.nodes.get(&skill).is_some_and(|change| change.replace)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-rs", ts(rename = "PassiveAllocationGrant"))]
pub struct AllocationGrant {
    pub source: u32,
    /// These points may be allocated individually, but are not path roots.
    pub nodes: Vec<u32>,
    /// Implicit class starts allow connected paths without spending a start point.
    pub roots: Vec<u32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub struct JewelNodeOverride {
    pub name: String,
    pub stats: Vec<String>,
    pub replace: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub struct JewelRing {
    pub source: u32,
    pub center: u32,
    pub inner: f64,
    pub outer: f64,
}

fn bands<'a>(
    data: &'a BuildData,
    version: Option<&str>,
) -> Option<&'a [pobr_data::catalog::jewel_radii::JewelRadiusBandDef]> {
    fn parse(value: &str) -> Option<Vec<u32>> {
        value
            .split('_')
            .map(str::parse)
            .collect::<Result<_, _>>()
            .ok()
    }
    let target = version.and_then(parse);
    data.jewel_radii
        .tree_versions
        .iter()
        .filter_map(|(key, bands)| parse(key).map(|v| (v, bands)))
        .filter(|(v, _)| target.as_ref().is_none_or(|target| v <= target))
        .max_by(|(a, _), (b, _)| a.cmp(b))
        .map(|(_, v)| v.as_slice())
}

fn in_ring(node: &PassiveNodeDef, center: &PassiveNodeDef, inner: f64, outer: f64) -> bool {
    let (Some(x), Some(y), Some(cx), Some(cy)) = (node.x, node.y, center.x, center.y) else {
        return false;
    };
    let distance = (x - cx).powi(2) + (y - cy).powi(2);
    distance.is_finite() && distance >= inner * inner && distance <= outer * outer
}

fn conqueror(line: &str) -> Option<&str> {
    let (seed, name) = line
        .strip_prefix("remembrancing ")
        .and_then(|s| s.split_once(" songworthy deeds by the line of "))
        .or_else(|| {
            line.strip_prefix("glorifying the defilement of ")
                .and_then(|s| s.split_once(" souls in tribute to "))
        })?;
    seed.parse::<u32>().ok()?;
    Some(name)
}

/// Non-Unique Time-Lost Jewels (`Time-Lost Ruby`, `Time-Lost Emerald`,
/// `Time-Lost Sapphire`) carry radius grants/effects and have non-Unique rarity.
pub(crate) fn is_non_unique_time_lost_jewel(jewel: &crate::build::RadiusJewel) -> bool {
    jewel.rarity != pobr_data::item::ItemRarity::Unique
        && !jewel.tree_texts.iter().any(|line| {
            let lo = line.to_ascii_lowercase();
            lo.starts_with("passives in radius are conquered by ") || conqueror(&lo).is_some()
        })
}

/// Radius multiplier for Non-Unique Time-Lost Jewels from allocated passives
/// such as Baryanic Leylines (`passive:36891`, `"Non-Unique Time-Lost Jewels
/// have 40% increased radius"`).
pub(crate) fn non_unique_time_lost_jewel_radius_scale(build: &Build, data: &BuildData) -> f64 {
    let mut inc = 0.0;
    for id in &build.tree.allocated_nodes {
        let Some(node) = data.passive_nodes.get(&id.0) else {
            continue;
        };
        for stat in &node.stats {
            if !pobr_rules::skill_env::contains_ascii_ci(stat, "time-lost") {
                continue;
            }
            let clean = pobr_rules::skill_env::clean_grant_text(stat);
            let Some(rest) = clean
                .trim()
                .strip_prefix("non-unique time-lost jewels have ")
            else {
                continue;
            };
            let Some((num, tail)) = rest.split_once('%') else {
                continue;
            };
            let Ok(value) = num.trim().parse::<f64>() else {
                continue;
            };
            if !value.is_finite() {
                continue;
            }
            match tail.trim() {
                "increased radius" => inc += value,
                "reduced radius" => inc -= value,
                _ => {}
            }
        }
    }
    (1.0 + inc / 100.0).max(0.0)
}

/// The build must already contain only active socket jewels. Missing geometry or
/// data never borrows a different tree's identities or invents a seed result.
pub fn passive_jewel_state(build: &Build, data: &BuildData) -> PassiveJewelState {
    let mut result = PassiveJewelState::default();
    let nodes = &data.passive_nodes;
    let catalog = &data.passive_jewels;
    // Historical packs without this domain cannot distinguish class starts
    // from ordinary points safely. Existing radius stat grants use their own path.
    if catalog.class_starts.is_empty() {
        return result;
    }
    result.class_starts = data.passive_class_starts().clone();
    let starts: BTreeSet<_> = result.class_starts.values().copied().collect();
    let eligible = |node: &&PassiveNodeDef| {
        !starts.contains(&node.skill)
            && node.ascendancy_id.is_none()
            && matches!(
                node.kind,
                PassiveNodeKind::Normal | PassiveNodeKind::Notable | PassiveNodeKind::Keystone
            )
    };
    let bands = bands(data, build.tree_version.as_deref()).unwrap_or_default();
    let time_lost_scale = non_unique_time_lost_jewel_radius_scale(build, data);
    let mut jewels: Vec<_> = build.radius_jewels.iter().collect();
    jewels.sort_by_key(|jewel| jewel.socket_node);
    for jewel in jewels {
        let lines: Vec<_> = jewel
            .tree_texts
            .iter()
            .map(|s| s.to_ascii_lowercase())
            .collect();
        let mut grant = AllocationGrant {
            source: jewel.socket_node,
            nodes: vec![],
            roots: vec![],
        };
        for (raw, line) in jewel.tree_texts.iter().zip(&lines) {
            if let Some(class) = line
                .strip_prefix("can allocate passive skills from the ")
                .or_else(|| line.strip_prefix("can allocate passives from the "))
                .and_then(|s| s.strip_suffix("'s starting point"))
                && let Some(id) = result.class_starts.get(class)
            {
                grant.roots.push(*id);
                result.handled_modifiers.push(raw.clone());
            }
        }
        let ring_index = lines
            .iter()
            .filter_map(|line| catalog.ring_sizes.get(line))
            .next_back();
        let band = ring_index
            .and_then(|index| index.checked_sub(1))
            .and_then(|index| bands.get(index))
            .or_else(|| {
                ring_index
                    .is_none()
                    .then(|| {
                        let mut matches = bands.iter().filter(|band| {
                            jewel
                                .radius_label
                                .as_ref()
                                .is_some_and(|label| band.label.eq_ignore_ascii_case(label))
                        });
                        let first = matches.next();
                        matches.next().is_none().then_some(first).flatten()
                    })
                    .flatten()
            });
        let free = lines.iter().any(|line| {
            line == "passives in radius can be allocated without being connected to your tree"
        });
        let from_keystones: Vec<_> = lines
            .iter()
            .filter_map(|line| {
                line.strip_prefix("passives in radius of ").and_then(|s| {
                    s.strip_suffix(" can be allocated without being connected to your tree")
                })
            })
            .collect();
        let centers: Vec<_> = if !from_keystones.is_empty() {
            let mut centers: Vec<_> = nodes
                .values()
                .filter(|node| {
                    node.kind == PassiveNodeKind::Keystone
                        && node.name.as_ref().is_some_and(|n| {
                            from_keystones
                                .iter()
                                .any(|name| n.eq_ignore_ascii_case(name))
                        })
                })
                .collect();
            centers.sort_unstable_by_key(|node| node.skill);
            centers
        } else {
            nodes.get(&jewel.socket_node).into_iter().collect()
        };
        let conquest = jewel.tree_texts.iter().zip(&lines).find_map(|(raw, line)| {
            let leader = catalog.conquerors.get(conqueror(line)?)?;
            Some((raw, leader))
        });
        // Explicit conquered-passive additions do not depend on the jewel seed.
        // Keep unknown payloads diagnostic instead of treating every directive
        // as handled merely because its prefix is recognized.
        let additions: Vec<_> = jewel
            .tree_texts
            .iter()
            .zip(&lines)
            .filter_map(|(raw, line)| {
                const SMALL: &str = "conquered small passive skills also grant ";
                const ATTRIBUTE: &str = "conquered attribute passive skills also grant ";
                let (prefix, attribute) = if line.starts_with(SMALL) {
                    (SMALL, false)
                } else if line.starts_with(ATTRIBUTE) {
                    (ATTRIBUTE, true)
                } else {
                    return None;
                };
                let text = &raw[prefix.len()..];
                let parsed = pobr_rules::parse::mod_parser::ParseCtx {
                    engine: data.parser_rules.as_deref(),
                }
                .parse(text)
                .ok()?;
                (parsed.is_complete() && !parsed.mods.is_empty()).then_some((raw, text, attribute))
            })
            .collect();
        let allocation_effect = free || !from_keystones.is_empty() || conquest.is_some();
        let band = band.or_else(|| {
            if ring_index.is_none()
                && (!jewel.grant_lines.is_empty()
                    || jewel.notable_effect_inc != 0
                    || jewel.small_effect_inc != 0
                    || allocation_effect)
            {
                bands.iter().find(|band| band.label == "Large")
            } else {
                None
            }
        });
        if let Some(band) = band {
            let radius_scale = if is_non_unique_time_lost_jewel(jewel) {
                time_lost_scale
            } else {
                1.0
            };
            let inner = f64::from(band.inner) * data.jewel_radii.distance_multiplier * radius_scale;
            let outer = f64::from(band.outer) * data.jewel_radii.distance_multiplier * radius_scale;
            if inner.is_finite() && outer.is_finite() && inner >= 0.0 && outer >= inner {
                for center in centers
                    .into_iter()
                    .filter(|n| n.x.is_some() && n.y.is_some())
                {
                    result.rings.push(JewelRing {
                        source: jewel.socket_node,
                        center: center.skill,
                        inner,
                        outer,
                    });
                    if !allocation_effect {
                        continue;
                    }
                    let mut affected: Vec<_> = nodes
                        .values()
                        .filter(eligible)
                        .filter(|n| n.skill != center.skill && in_ring(n, center, inner, outer))
                        .collect();
                    affected.sort_unstable_by_key(|n| n.skill);
                    if free || !from_keystones.is_empty() {
                        grant.nodes.extend(affected.iter().map(|n| n.skill));
                        for (raw, line) in jewel.tree_texts.iter().zip(&lines) {
                            if catalog.ring_sizes.contains_key(line)
                                || line == "passives in radius can be allocated without being connected to your tree"
                                || from_keystones.iter().any(|name| line == &format!("passives in radius of {name} can be allocated without being connected to your tree")) {
                                result.handled_modifiers.push(raw.clone());
                            }
                        }
                    }
                    if let Some((raw, conquest)) = conquest {
                        // UniqueJewelAlternateTreeInRadiusAbyssal supplies a keystone
                        // choice independently of the seed. Only claim this directive
                        // once the socket and its radius have actually been resolved.
                        result.handled_modifiers.push(raw.clone());
                        let family_catalog = timeless_family_catalog(data, &conquest.family);
                        let mut timeless = TimelessJewel {
                            socket_node: jewel.socket_node,
                            notables: Vec::new(),
                            candidates: family_catalog.notable_candidates,
                        };
                        for node in affected {
                            result.conquered.insert(node.skill);
                            result.nodes.remove(&node.skill);
                            result.unresolved.remove(&node.skill);
                            // AlternateTreeVersions (Abyss and Kalguuran) replaces
                            // the entire notable. Only a player-observed result is
                            // known. Unchosen nodes cannot grant their original stats.
                            if node.kind == PassiveNodeKind::Notable {
                                timeless.notables.push(node.skill);
                                let choice =
                                    jewel.timeless_choices.get(&node.skill).and_then(|id| {
                                        timeless.candidates.iter().find(|c| &c.id == id)
                                    });
                                if choice.is_none() {
                                    result.unresolved.insert(node.skill);
                                }
                                result.nodes.insert(
                                    node.skill,
                                    JewelNodeOverride {
                                        name: choice
                                            .map(|c| c.name.clone())
                                            .or_else(|| node.name.clone())
                                            .unwrap_or_default(),
                                        stats: choice.map(|c| c.stats.clone()).unwrap_or_default(),
                                        replace: true,
                                    },
                                );
                                continue;
                            }
                            // Families with SmallNormalPassiveReplaced = false and no
                            // small/attribute additions (Kalguuran) leave normal nodes unchanged.
                            if node.kind == PassiveNodeKind::Normal
                                && !family_catalog.replaces_small_normal
                            {
                                continue;
                            }
                            let family = catalog.families.get(&conquest.family);
                            // Tree text can contain [Attributes|Attribute] links.
                            let attribute = node.stats.iter().any(|text| {
                                text.to_ascii_lowercase()
                                    .split_once(" to any ")
                                    .is_some_and(|(_, tail)| tail.contains("attribute"))
                            });
                            let replacement = match node.kind {
                                PassiveNodeKind::Keystone => catalog.nodes.get(&conquest.keystone),
                                PassiveNodeKind::Normal if !attribute => family
                                    .and_then(|f| f.small_replacement.as_ref())
                                    .and_then(|id| catalog.nodes.get(id)),
                                _ => None,
                            };
                            if let Some(replacement) = replacement {
                                result.nodes.insert(
                                    node.skill,
                                    JewelNodeOverride {
                                        name: replacement.name.clone(),
                                        stats: replacement.stats.clone(),
                                        replace: true,
                                    },
                                );
                            } else if node.kind == PassiveNodeKind::Normal
                                && attribute
                                && let Some(family) =
                                    family.filter(|f| !f.attribute_additions.is_empty())
                            {
                                result.nodes.insert(
                                    node.skill,
                                    JewelNodeOverride {
                                        name: node.name.clone().unwrap_or_default(),
                                        stats: family.attribute_additions.clone(),
                                        replace: false,
                                    },
                                );
                            } else {
                                result.unresolved.insert(node.skill);
                            }
                            // In the conquest catalogue, attribute passives are
                            // a distinct category from the replaced small nodes.
                            if node.kind == PassiveNodeKind::Normal
                                && let Some(replacement) = result.nodes.get_mut(&node.skill)
                            {
                                for (raw, text, targets_attribute) in &additions {
                                    if attribute == *targets_attribute {
                                        replacement.stats.push((*text).to_owned());
                                        result.handled_modifiers.push((*raw).clone());
                                    }
                                }
                            }
                        }
                        if !timeless.notables.is_empty() {
                            result.timeless.push(timeless);
                        }
                    }
                }
            }
        }
        grant.nodes.sort_unstable();
        grant.nodes.dedup();
        grant.roots.sort_unstable();
        grant.roots.dedup();
        if !grant.nodes.is_empty() || !grant.roots.is_empty() {
            result.allocation_grants.push(grant);
        }
    }
    // Entwined Realities (`passive:32905`): Non-Keystone Passive Skills in
    // <radius> Radius of allocated Keystone Passive Skills can be allocated
    // without being connected to your tree.
    let mut entwined_sources: Vec<(u32, &'static str)> = build
        .tree
        .allocated_nodes
        .iter()
        .map(|id| id.0)
        .filter(|id| !result.replaces(*id))
        .filter_map(|id| {
            let label = nodes.get(&id)?.stats.iter().find_map(|stat| {
                let clean = pobr_rules::skill_env::clean_grant_text(stat);
                let lower = clean.trim().to_ascii_lowercase();
                let rest = lower.strip_prefix("non-keystone passive skills in ")?;
                let band = rest.strip_suffix(
                    " radius of allocated keystone passive skills can be allocated without being connected to your tree",
                )?;
                match band {
                    "small" => Some("Small"),
                    "medium" => Some("Medium"),
                    "large" => Some("Large"),
                    "very large" => Some("Very Large"),
                    _ => None,
                }
            })?;
            Some((id, label))
        })
        .collect();
    entwined_sources.sort_unstable();
    entwined_sources.dedup();
    if let Some(&(source_skill, radius_label)) = entwined_sources.first()
        && let Some(band) = bands
            .iter()
            .find(|band| band.label.eq_ignore_ascii_case(radius_label))
    {
        let inner = f64::from(band.inner) * data.jewel_radii.distance_multiplier;
        let outer = f64::from(band.outer) * data.jewel_radii.distance_multiplier;
        if inner.is_finite() && outer.is_finite() && inner >= 0.0 && outer >= inner {
            let mut keystones: Vec<&PassiveNodeDef> = build
                .tree
                .allocated_nodes
                .iter()
                .filter_map(|id| nodes.get(&id.0))
                .filter(|node| {
                    node.kind == PassiveNodeKind::Keystone && node.x.is_some() && node.y.is_some()
                })
                .collect();
            keystones.sort_unstable_by_key(|node| node.skill);
            keystones.dedup_by_key(|node| node.skill);
            let mut grant = AllocationGrant {
                source: source_skill,
                nodes: Vec::new(),
                roots: Vec::new(),
            };
            for center in keystones {
                result.rings.push(JewelRing {
                    source: source_skill,
                    center: center.skill,
                    inner,
                    outer,
                });
                let mut affected: Vec<u32> = nodes
                    .values()
                    .filter(eligible)
                    .filter(|n| {
                        n.kind != PassiveNodeKind::Keystone
                            && n.skill != center.skill
                            && in_ring(n, center, inner, outer)
                    })
                    .map(|n| n.skill)
                    .collect();
                affected.sort_unstable();
                grant.nodes.extend(affected);
            }
            grant.nodes.sort_unstable();
            grant.nodes.dedup();
            if !grant.nodes.is_empty() {
                result.allocation_grants.push(grant);
            }
        }
    }
    for jewel in &build.radius_jewels {
        for (&node, id) in &jewel.timeless_choices {
            if !result.timeless.iter().any(|group| {
                group.socket_node == jewel.socket_node
                    && group.notables.contains(&node)
                    && group.candidates.iter().any(|c| &c.id == id)
            }) {
                result
                    .invalid_timeless_choices
                    .push((jewel.socket_node, node));
            }
        }
    }
    for node in &build.tree.allocated_nodes {
        if result.unresolved.contains(&node.0) {
            result
                .warnings
                .push(format!("Tree:{}: missing timeless jewel seed data", node.0));
        }
    }
    result.rings.sort_by_key(|ring| (ring.source, ring.center));
    result.handled_modifiers.sort_unstable();
    result.handled_modifiers.dedup();
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::{JewelSocket, RadiusJewel};
    use pobr_data::catalog::jewel_radii::JewelRadiusBandDef;
    use pobr_data::item::ItemRarity;

    #[test]
    fn keystone_radius_centers_are_processed_in_deterministic_skill_order() {
        let mut data = BuildData::empty();
        data.passive_jewels
            .class_starts
            .insert("witch".into(), "start_witch".into());
        data.passive_jewels.ring_sizes.insert("small".into(), 1);
        data.jewel_radii.distance_multiplier = 1.0;
        data.jewel_radii.tree_versions.insert(
            "1_0".into(),
            vec![JewelRadiusBandDef {
                label: "Small".into(),
                inner: 0,
                outer: 100,
                colour: String::new(),
            }],
        );
        let keystone = |skill: u32, x: f64| -> PassiveNodeDef {
            serde_json::from_value(serde_json::json!({
                "skill": skill,
                "id": format!("ks_{skill}"),
                "name": "Shared Keystone",
                "kind": "keystone",
                "x": x,
                "y": 0.0,
            }))
            .unwrap()
        };
        data.passive_nodes.insert(300, keystone(300, 0.0));
        data.passive_nodes.insert(100, keystone(100, 500.0));
        data.passive_nodes.insert(200, keystone(200, 1000.0));

        let mut build = Build::new();
        build.tree_version = Some("1_0".into());
        build.radius_jewels.push(RadiusJewel {
            socket_node: 1,
            radius_label: Some("Small".into()),
            grant_lines: vec![],
            notable_effect_inc: 0,
            small_effect_inc: 0,
            tree_texts: vec![
                "Passives in Radius of Shared Keystone can be Allocated without being connected to your tree".into(),
            ],
            timeless_choices: BTreeMap::new(),
            rarity: ItemRarity::Unique,
            corrupted: false,
            socket: JewelSocket::Node(1),
        });

        let state = passive_jewel_state(&build, &data);
        let center_skills: Vec<u32> = state.rings.iter().map(|r| r.center).collect();
        assert_eq!(center_skills, vec![100, 200, 300]);
    }
}
