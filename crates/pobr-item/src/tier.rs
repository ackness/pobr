//! Affix tier inference (display-only, best-effort).
//!
//! Goal: label an **already-rolled** item mod line with "which rank within
//! its pool" (T1 = strongest). Game item text itself carries no tier; even
//! PoB2 only computes it on the fly in its Crafting simulator
//! (`ItemsTab.lua:924`: collect the affix pool sharing a `group` -> filter to
//! what's rollable on this base by spawn weight -> sort -> rank position).
//! This module runs the same algorithm in reverse: starting from a mod
//! line's text, look up which mod it belongs to, then rank it within that pool.
//!
//! Matching pipeline: line text -> numeric skeletonization -> reverse lookup
//! against StatDescriptions templates for the stat_id + captured values ->
//! locate the mod within the affix pool by (matching stat set + captured
//! values fall within its roll range + domain/spawn weight applicability) ->
//! rank ascending by level within the (group, generation_type, stat set) pool.
//!
//! Source-owned optional branches match complete raw integer intervals through
//! their shared display formatter, conditions and first-match precedence.
//! Multiple matching mods remain unlabeled. Legacy templates without metadata
//! keep the original matching behavior, including their unit limitations.
//!
//! Whole-item lookup additionally requires complete, noncompeting line groups.
//! Special affixes need caller-validated native IDs; natural spawn tags never
//! change. The original single-line lookup still excludes cross-line hybrids
//! and affixes that cannot spawn naturally on the base.

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use pobr_data::catalog::stat_descriptions::{StatDescriptionsDef, StatDescriptor};

mod branches;
pub mod csd;
mod groups;
use csd::{
    Slot, bind_float_captures, compound_template_slots, expand_branch_templates,
    single_template_slots, spawn_weight_positive, tokenize, valid_descriptor,
};
use pobr_data::catalog::{ModDef, ModStat, SpawnWeight};

/// GGG `Mods.GenerationType`: 1 = prefix, 2 = suffix (other generation types don't participate in tiering).
const GENERATION_PREFIX: u32 = 1;
const GENERATION_SUFFIX: u32 = 2;

/// The tier verdict for one affix line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TierInfo {
    /// Rank, where 1 = strongest in the pool.
    pub tier: u32,
    /// The total number of tiers rollable on this base within the pool.
    pub total: u32,
    /// Whether it's a prefix (false = suffix).
    pub is_prefix: bool,
    /// The affix name (e.g. `of the Brute`; empty for unnamed internal mods).
    pub affix_name: String,
    /// The matched mod's stable ID (e.g. `Strength5`), for debugging/tracing.
    pub mod_id: String,
}

/// The possible native rolls for one displayed modifier line.
pub struct TierLine<'a> {
    pub raw: &'a str,
    pub unscaled: Option<&'a str>,
    /// The import explicitly identifies this line as desecrated.
    pub desecrated: bool,
    /// An untagged catalysed line is usable only as a raw desecrated roll.
    pub require_desecrated: bool,
}

/// A complete affix match, with a tier when a ranking pool is available.
#[derive(Clone)]
pub struct TierMatch {
    pub is_prefix: bool,
    pub tier: Option<TierInfo>,
    pub requires_catalyst: bool,
}

/// One reverse-lookupable description template (single and compound entries
/// are normalized to this common shape).
#[derive(Debug, Clone)]
struct TemplateEntry {
    /// Capture index k -> stat_id. Always 1 entry for single; member order for compound.
    stat_ids: Vec<String>,
    /// Numeric slots, in text order.
    slots: Vec<Slot>,
    descriptor: Option<(Arc<StatDescriptor>, usize)>,
    lookup_key: Option<(usize, i64)>,
}

/// An affix entry participating in tier ranking (the fields needed, pulled from [`ModDef`]).
#[derive(Debug, Clone)]
struct TierMod {
    id: String,
    affix_name: String,
    group: String,
    generation_type: u32,
    domain: u32,
    level: u32,
    stats: Vec<ModStat>,
    spawn_weights: Vec<SpawnWeight>,
    unique_stats: bool,
}

/// The affix-tier reverse-lookup index (built once, queried per line).
#[derive(Debug, Default)]
pub struct TierIndex {
    /// Skeleton text -> candidate templates.
    templates: HashMap<String, Vec<TemplateEntry>>,
    /// First-line skeleton -> multi-line full skeletons (`contains('\n')`) starting with it.
    multiline_by_first_line: HashMap<String, Vec<String>>,
    /// Stat-set key (sorted stat_ids joined by `\n`) -> candidate mod indices.
    pools: HashMap<String, Vec<usize>>,
    mods: Vec<TierMod>,
}

impl TierIndex {
    /// Whether there's no usable data (an old data pack missing group/spawn_weights, or missing StatDescriptions).
    pub fn is_empty(&self) -> bool {
        self.templates.is_empty() || self.mods.is_empty()
    }

    /// Builds the reverse-lookup index from the affix pool plus the StatDescriptions overlay.
    ///
    /// Collects prefix/suffix affixes carrying a group and stats. Natural
    /// lookup still requires positive spawn weight; whole-item lookup can
    /// additionally admit caller-validated native IDs. Templates only use
    /// the root `stat_descriptions` scope (the equipment mod domain).
    pub fn build(mods: &[ModDef], descriptions: &StatDescriptionsDef) -> Self {
        let mut index = TierIndex::default();

        for m in mods {
            let Some(group) = m.group.as_ref() else {
                continue;
            };
            let generation_type = m.generation_type.unwrap_or(0);
            if generation_type != GENERATION_PREFIX && generation_type != GENERATION_SUFFIX {
                continue;
            }
            if m.stats.is_empty() {
                continue;
            }
            let key = stat_key(m.stats.iter().map(|s| s.stat_id.as_str()));
            let unique_stats = m
                .stats
                .iter()
                .enumerate()
                .all(|(i, stat)| !m.stats[..i].iter().any(|prev| prev.stat_id == stat.stat_id));
            let idx = index.mods.len();
            index.mods.push(TierMod {
                id: m.id.clone(),
                affix_name: m.name.clone().unwrap_or_default(),
                group: group.clone(),
                generation_type,
                domain: m.domain,
                level: m.level,
                stats: m.stats.clone(),
                spawn_weights: m.spawn_weights.clone(),
                unique_stats,
            });
            index.pools.entry(key).or_default().push(idx);
        }

        let Some(scope) = descriptions.scopes.get("stat_descriptions") else {
            return index;
        };
        let owned: BTreeSet<_> = scope
            .descriptors
            .values()
            .flat_map(|d| &d.member_stats)
            .collect();
        for descriptor in scope.descriptors.values() {
            if !valid_descriptor(descriptor) {
                continue;
            }
            let descriptor = Arc::new(descriptor.clone());
            let pool = index.pools.get(&stat_key(
                descriptor.member_stats.iter().map(String::as_str),
            ));
            for (branch, b) in descriptor.branches.iter().enumerate() {
                let templates = expand_branch_templates(
                    b,
                    &descriptor.member_stats,
                    &scope.lookup_values,
                    |_| pool.map(|p| p.iter().map(|&i| index.mods[i].stats.as_slice())),
                );
                for (template, lookup_key) in templates {
                    if let Some((skeleton, slots)) = compound_template_slots(&template, false) {
                        if slots.iter().any(|s| {
                            matches!(s, Slot::Value { index, .. } if *index >= descriptor.member_stats.len())
                        }) {
                            continue;
                        }
                        index
                            .templates
                            .entry(skeleton)
                            .or_default()
                            .push(TemplateEntry {
                                stat_ids: descriptor.member_stats.clone(),
                                slots,
                                descriptor: Some((Arc::clone(&descriptor), branch)),
                                lookup_key,
                            });
                    }
                }
            }
        }
        for (stat_id, lines) in &scope.single {
            if owned.contains(stat_id) {
                continue;
            }
            for line in lines {
                if let Some((skeleton, slots)) = single_template_slots(line) {
                    index
                        .templates
                        .entry(skeleton)
                        .or_default()
                        .push(TemplateEntry {
                            stat_ids: vec![stat_id.clone()],
                            slots,
                            descriptor: None,
                            lookup_key: None,
                        });
                }
            }
        }
        for compound in scope.compound.values() {
            if compound.member_stats.iter().any(|s| owned.contains(s)) {
                continue;
            }
            if let Some((skeleton, slots)) = compound_template_slots(&compound.template, false) {
                index
                    .templates
                    .entry(skeleton)
                    .or_default()
                    .push(TemplateEntry {
                        stat_ids: compound.member_stats.clone(),
                        slots,
                        descriptor: None,
                        lookup_key: None,
                    });
            }
        }
        let mut multiline_by_first_line: HashMap<String, Vec<String>> = HashMap::new();
        for skeleton in index.templates.keys() {
            if let Some((first_line, _)) = skeleton.split_once('\n') {
                multiline_by_first_line
                    .entry(first_line.to_string())
                    .or_default()
                    .push(skeleton.clone());
            }
        }
        for skeletons in multiline_by_first_line.values_mut() {
            skeletons.sort_unstable();
        }
        index.multiline_by_first_line = multiline_by_first_line;
        index
    }

    /// Reverse-looks-up a (already annotation-stripped) mod line: on a
    /// match, returns its tier on the given base.
    ///
    /// `base_tags` = the base's `BaseItemDef::tags`; `mod_domain` = the
    /// base's `BaseItemDef::mod_domain` (the affix's domain must match).
    pub fn lookup(&self, line: &str, base_tags: &[String], mod_domain: u32) -> Option<TierInfo> {
        let (skeleton, exact_captures) = tokenize(line);
        let captures = exact_captures
            .iter()
            .map(|s| crate::parse_finite_f64(s))
            .collect::<Option<Vec<_>>>()?;
        let tags: BTreeSet<&str> = base_tags.iter().map(String::as_str).collect();
        let mut best: Option<TierInfo> = None;
        let mut matched = std::collections::BTreeMap::new();
        let mut metadata_match = false;
        let mut lookup_matches = BTreeSet::new();

        for entry in self.templates.get(&skeleton)? {
            let Some(values) = bind_captures(entry, &captures) else {
                continue;
            };
            let key = stat_key(entry.stat_ids.iter().map(String::as_str));
            let Some(pool) = self.pools.get(&key) else {
                continue;
            };
            // Candidates sharing this stat set that are rollable on this
            // base (spans groups / mixes prefix and suffix; split into
            // pools below after matching).
            let spawnable: Vec<usize> = pool
                .iter()
                .copied()
                .filter(|&i| {
                    let m = &self.mods[i];
                    m.domain == mod_domain && spawn_weight_positive(&m.spawn_weights, &tags)
                })
                .collect();
            for &i in &spawnable {
                let m = &self.mods[i];
                if let Some((descriptor, branch)) = &entry.descriptor {
                    if !branches::matches(&m.stats, entry, descriptor, *branch, &exact_captures) {
                        continue;
                    }
                } else if !values_in_range(&m.stats, &entry.stat_ids, &values) {
                    continue;
                }
                // Only mods sharing (group, prefix/suffix) are tiers of each
                // other; rank ascending by level = weakest to strongest.
                let mut ranked: Vec<&TierMod> = spawnable
                    .iter()
                    .map(|&j| &self.mods[j])
                    .filter(|c| c.group == m.group && c.generation_type == m.generation_type)
                    .collect();
                ranked.sort_by_key(|c| (c.level, stat_magnitude(&c.stats)));
                let pos = ranked.iter().position(|c| c.id == m.id)?;
                let info = TierInfo {
                    tier: (ranked.len() - pos) as u32,
                    total: ranked.len() as u32,
                    is_prefix: m.generation_type == GENERATION_PREFIX,
                    affix_name: m.affix_name.clone(),
                    mod_id: m.id.clone(),
                };
                metadata_match |= entry.descriptor.is_some();
                if let Some((member, key)) = entry.lookup_key {
                    lookup_matches.insert((entry.stat_ids.clone(), member, key));
                }
                matched.insert(info.mod_id.clone(), info.clone());
                // Overlapping ranges can produce multiple matches; keep the
                // strongest tier (ponytail: boundary-value ambiguity is rare, picking the best is fine).
                if best.as_ref().is_none_or(|b| info.tier < b.tier) {
                    best = Some(info);
                }
            }
        }
        if metadata_match {
            if matched.len() == 1 && lookup_matches.len() <= 1 {
                matched.into_values().next()
            } else {
                None
            }
        } else {
            best
        }
    }
}

/// A stat-set key: sorted, deduplicated, joined by `\n` (order-independent).
fn stat_key<'a>(ids: impl Iterator<Item = &'a str>) -> String {
    let set: BTreeSet<&str> = ids.collect();
    set.into_iter().collect::<Vec<_>>().join("\n")
}

/// The magnitude used as a ranking tiebreak: the absolute value of the first stat's upper roll bound.
fn stat_magnitude(stats: &[ModStat]) -> u64 {
    stats
        .first()
        .map_or_default(|s| s.max.unsigned_abs().max(s.min.unsigned_abs()))
}

pub enum CatalystRoll {
    Unscaled(String),
    NoIntegralRoll,
    Unsupported,
}

/// Recover integral display values for tier lookup when every captured slot
/// has a known plain scaling rule. Accessory quality truncates positive rolls.
/// The original imported line remains the source for display and calculation.
pub fn unscale_catalyst_line(
    line: &str,
    quality: u32,
    scalability: &pobr_data::catalog::ModScalabilityDef,
) -> CatalystRoll {
    let (skeleton, captures) = tokenize(line);
    if captures.is_empty() {
        return CatalystRoll::Unsupported;
    }
    let replace = |values: &[String]| {
        let mut result = String::new();
        let mut cursor = 0;
        for (capture, value) in captures.iter().zip(values) {
            let position = capture.as_ptr() as usize - line.as_ptr() as usize;
            result.push_str(&line[cursor..position]);
            if capture.starts_with('+') {
                result.push('+');
            }
            result.push_str(value);
            cursor = position + capture.len();
        }
        result.push_str(&line[cursor..]);
        result
    };
    let signed_template = replace(&vec!["#".to_string(); captures.len()]);
    let find = |template: &str| {
        scalability
            .entries
            .binary_search_by(|entry| entry.template.as_str().cmp(template))
    };
    let Ok(index) = find(&signed_template).or_else(|_| find(&skeleton)) else {
        return CatalystRoll::Unsupported;
    };
    let entry = &scalability.entries[index];
    if entry.slots.len() != captures.len()
        || entry
            .slots
            .iter()
            .any(|slot| !slot.is_scalable || !slot.formats.is_empty())
    {
        return CatalystRoll::Unsupported;
    }
    let Some(shown) = captures
        .iter()
        .map(|capture| capture.parse::<u64>().ok())
        .collect::<Option<Vec<_>>>()
    else {
        return CatalystRoll::Unsupported;
    };
    let multiplier = 100 + i128::from(quality);
    let mut values = Vec::with_capacity(shown.len());
    for shown in shown.into_iter().map(i128::from) {
        let unscaled = (shown * 100 + multiplier - 1) / multiplier;
        if unscaled * multiplier / 100 != shown {
            return CatalystRoll::NoIntegralRoll;
        }
        values.push(unscaled.to_string());
    }
    CatalystRoll::Unscaled(replace(&values))
}

fn bind_captures(entry: &TemplateEntry, captures: &[f64]) -> Option<Vec<Option<f64>>> {
    bind_float_captures(entry.stat_ids.len(), &entry.slots, captures)
}

/// Whether every captured value falls within that mod's roll range for its
/// stat (also checking the negated-roll mirror).
fn values_in_range(stats: &[ModStat], stat_ids: &[String], values: &[Option<f64>]) -> bool {
    if stats.len() != stat_ids.len() {
        return false;
    }
    for stat in stats {
        let Some(k) = stat_ids.iter().position(|id| id == &stat.stat_id) else {
            return false;
        };
        let Some(Some(v)) = values.get(k) else {
            // Boolean template: no captured value, matched purely by stat set and pool.
            continue;
        };
        let (min, max) = (stat.min as f64, stat.max as f64);
        let hit = (*v >= min && *v <= max) || (-*v >= min && -*v <= max);
        if !hit {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use pobr_data::catalog::stat_descriptions::ScopeDescriptions;
    use std::collections::BTreeMap;

    fn mod_def(
        id: &str,
        name: &str,
        generation_type: u32,
        level: u32,
        stats: &[(&str, i64, i64)],
        weights: &[(&str, u32)],
        group: &str,
    ) -> ModDef {
        ModDef {
            id: id.into(),
            name: Some(name.into()),
            mod_type: None,
            domain: 1,
            generation_type: Some(generation_type),
            level,
            stats: stats
                .iter()
                .map(|(sid, min, max)| ModStat {
                    stat_id: (*sid).into(),
                    min: *min,
                    max: *max,
                })
                .collect(),
            tags: Vec::new(),
            implicit_tags: Vec::new(),
            group: Some(group.into()),
            families: None,
            spawn_weights: weights
                .iter()
                .map(|(t, w)| SpawnWeight {
                    tag: (*t).into(),
                    weight: *w,
                })
                .collect(),
        }
    }

    fn descriptions() -> StatDescriptionsDef {
        let mut scope = ScopeDescriptions::default();
        scope
            .single
            .insert("additional_strength".into(), vec!["+1 to Strength".into()]);
        scope.compound.insert(
            "local_minimum_added_fire_damage".into(),
            pobr_data::catalog::stat_descriptions::CompoundDescription {
                member_stats: vec![
                    "local_minimum_added_fire_damage".into(),
                    "local_maximum_added_fire_damage".into(),
                ],
                template: "Adds {0} to {1} Fire Damage".into(),
            },
        );
        let mut def = StatDescriptionsDef::default();
        def.scopes.insert("stat_descriptions".into(), scope);
        def
    }

    fn strength_pool() -> Vec<ModDef> {
        vec![
            mod_def(
                "Strength1",
                "of the Brute",
                2,
                1,
                &[("additional_strength", 5, 8)],
                &[("ring", 1), ("belt", 1), ("default", 0)],
                "Strength",
            ),
            mod_def(
                "Strength2",
                "of the Wrestler",
                2,
                15,
                &[("additional_strength", 9, 12)],
                &[("ring", 1), ("belt", 1), ("default", 0)],
                "Strength",
            ),
            mod_def(
                "Strength3",
                "of the Bear",
                2,
                30,
                &[("additional_strength", 13, 17)],
                &[("ring", 1), ("belt", 1), ("default", 0)],
                "Strength",
            ),
            // A higher tier that only rolls on belts: shouldn't enter the ring pool.
            mod_def(
                "Strength4",
                "of the Goliath",
                2,
                44,
                &[("additional_strength", 18, 22)],
                &[("belt", 1), ("default", 0)],
                "Strength",
            ),
        ]
    }

    #[test]
    fn ranks_tier_within_spawnable_group() {
        let index = TierIndex::build(&strength_pool(), &descriptions());
        let ring_tags = vec!["ring".to_string()];
        let info = index.lookup("+10 to Strength", &ring_tags, 1).unwrap();
        assert_eq!(info.mod_id, "Strength2");
        assert_eq!(info.tier, 2); // the ring pool only has tiers 1..3, 10 lands in the middle tier
        assert_eq!(info.total, 3);
        assert!(!info.is_prefix);
        assert_eq!(info.affix_name, "of the Wrestler");

        // The top tier is T1 in the ring pool.
        let top = index.lookup("+16 to Strength", &ring_tags, 1).unwrap();
        assert_eq!(top.tier, 1);

        // The belt pool includes a 4th tier, so the same line is T3/4 on belt.
        let belt = index
            .lookup("+16 to Strength", &["belt".to_string()], 1)
            .unwrap();
        assert_eq!((belt.tier, belt.total), (2, 4));
    }

    #[test]
    fn compound_flat_damage_matches_both_ranges() {
        let mut mods = strength_pool();
        mods.push(mod_def(
            "FireDamage1",
            "Heated",
            1,
            1,
            &[
                ("local_minimum_added_fire_damage", 1, 5),
                ("local_maximum_added_fire_damage", 6, 10),
            ],
            &[("ring", 1), ("default", 0)],
            "FireDamage",
        ));
        mods.push(mod_def(
            "FireDamage2",
            "Smouldering",
            1,
            20,
            &[
                ("local_minimum_added_fire_damage", 6, 12),
                ("local_maximum_added_fire_damage", 13, 22),
            ],
            &[("ring", 1), ("default", 0)],
            "FireDamage",
        ));
        let index = TierIndex::build(&mods, &descriptions());
        let info = index
            .lookup("Adds 8 to 15 Fire Damage", &["ring".to_string()], 1)
            .unwrap();
        assert_eq!(info.mod_id, "FireDamage2");
        assert_eq!((info.tier, info.total), (1, 2));
        assert!(info.is_prefix);
    }

    #[test]
    fn no_match_outside_ranges_or_domain_or_tags() {
        let index = TierIndex::build(&strength_pool(), &descriptions());
        // Value outside every range.
        assert!(
            index
                .lookup("+99 to Strength", &["ring".to_string()], 1)
                .is_none()
        );
        // Domain mismatch (flask=2).
        assert!(
            index
                .lookup("+10 to Strength", &["ring".to_string()], 2)
                .is_none()
        );
        // Base tag not rollable (falls back to the default weight of 0).
        assert!(
            index
                .lookup("+10 to Strength", &["amulet".to_string()], 1)
                .is_none()
        );
        // Completely unrelated text.
        assert!(
            index
                .lookup("Corrupted", &["ring".to_string()], 1)
                .is_none()
        );
    }
    #[test]
    fn source_branches_reverse_scaled_compound_values_and_reject_ambiguous_tiers() {
        use pobr_data::catalog::stat_descriptions::{
            DescriptionBranch, StatCondition, StatDescriptor, StatValueFormat,
        };
        let mut descriptions = StatDescriptionsDef::default();
        let scope = descriptions
            .scopes
            .entry("stat_descriptions".into())
            .or_default();
        scope.descriptors.insert(
            "regen".into(),
            StatDescriptor {
                member_stats: vec!["regen".into()],
                branches: vec![DescriptionBranch {
                    template: "Regenerate {0} Life per second".into(),
                    conditions: vec![StatCondition::default()],
                    lookups: Vec::new(),
                    formats: vec![StatValueFormat {
                        divisor: 60,
                        precision: Some(1),
                        ..Default::default()
                    }],
                }],
            },
        );
        scope
            .single
            .insert("regen".into(), vec!["Regenerate 1 Life per second".into()]);
        scope.descriptors.insert(
            "duration".into(),
            StatDescriptor {
                member_stats: vec!["duration".into(), "chance".into()],
                branches: vec![DescriptionBranch {
                    template: "{1}% chance for {0} seconds".into(),
                    conditions: vec![StatCondition::default(); 2],
                    lookups: Vec::new(),
                    formats: vec![
                        StatValueFormat {
                            divisor: 1000,
                            ..Default::default()
                        },
                        StatValueFormat {
                            offset: 200,
                            ..Default::default()
                        },
                    ],
                }],
            },
        );
        let mut mods = vec![
            mod_def(
                "Regen",
                "",
                1,
                1,
                &[("regen", 150, 150)],
                &[("ring", 1)],
                "Regen",
            ),
            mod_def(
                "Compound",
                "",
                1,
                1,
                &[("chance", 25, 25), ("duration", 1500, 1500)],
                &[("ring", 1)],
                "Compound",
            ),
        ];
        let tags = vec!["ring".into()];
        let index = TierIndex::build(&mods, &descriptions);
        assert_eq!(
            index
                .lookup("Regenerate 2.5 Life per second", &tags, 1)
                .unwrap()
                .mod_id,
            "Regen"
        );
        assert_eq!(
            index
                .lookup("225% chance for 1.5 seconds", &tags, 1)
                .unwrap()
                .mod_id,
            "Compound"
        );
        assert!(
            index
                .lookup("Regenerate 150 Life per second", &tags, 1)
                .is_none()
        );
        // A distinct raw mod maps to the same rounded display. Neither tier is certain.
        mods.push(mod_def(
            "RoundedOther",
            "",
            1,
            2,
            &[("regen", 151, 151)],
            &[("ring", 1)],
            "Regen",
        ));
        assert!(
            TierIndex::build(&mods, &descriptions)
                .lookup("Regenerate 2.5 Life per second", &tags, 1)
                .is_none()
        );
    }
    #[test]
    fn lookup_templates_bind_source_keys_only_in_actual_pools_and_refuse_same_name_ambiguity() {
        use pobr_data::catalog::stat_descriptions::{
            DescriptionBranch, StatCondition, StatDescriptor, StatValueFormat,
        };
        let mut descriptions = StatDescriptionsDef::default();
        let scope = descriptions
            .scopes
            .entry("stat_descriptions".into())
            .or_default();
        scope.lookup_values.insert(
            "passive_hash".into(),
            BTreeMap::from([
                (-32768, "Named passive".into()),
                (-32767, "Other passive".into()),
            ]),
        );
        scope.descriptors.insert(
            "key".into(),
            StatDescriptor {
                member_stats: vec!["key".into()],
                branches: vec![DescriptionBranch {
                    template: "Allocates {0}".into(),
                    conditions: vec![StatCondition::default()],
                    formats: vec![StatValueFormat::default()],
                    lookups: vec![Some("passive_hash".into())],
                }],
            },
        );
        assert!(TierIndex::build(&[], &descriptions).templates.is_empty());
        let mut mods = vec![mod_def(
            "Named",
            "",
            1,
            1,
            &[("key", -32768, -32768)],
            &[("ring", 1)],
            "Named",
        )];
        let tags = vec!["ring".into()];
        assert_eq!(
            TierIndex::build(&mods, &descriptions)
                .lookup("Allocates Named passive", &tags, 1)
                .unwrap()
                .mod_id,
            "Named"
        );
        assert!(
            TierIndex::build(&mods, &descriptions)
                .lookup("Allocates Other passive", &tags, 1)
                .is_none()
        );
        let mut missing = descriptions.clone();
        missing
            .scopes
            .get_mut("stat_descriptions")
            .unwrap()
            .lookup_values
            .clear();
        assert!(TierIndex::build(&mods, &missing).templates.is_empty());
        descriptions
            .scopes
            .get_mut("stat_descriptions")
            .unwrap()
            .lookup_values
            .get_mut("passive_hash")
            .unwrap()
            .insert(-32767, "Named passive".into());
        mods[0].stats[0].max = -32767;
        // One mod permits two raw keys with the same display: key identity is uncertain.
        assert!(
            TierIndex::build(&mods, &descriptions)
                .lookup("Allocates Named passive", &tags, 1)
                .is_none()
        );
        mods.push(mod_def(
            "Other",
            "",
            1,
            2,
            &[("key", -32767, -32767)],
            &[("ring", 1)],
            "Named",
        ));
        assert!(
            TierIndex::build(&mods, &descriptions)
                .lookup("Allocates Named passive", &tags, 1)
                .is_none()
        );
    }
    #[test]
    fn full_signed_raw_limit_does_not_overflow_tier_ranking() {
        use pobr_data::catalog::stat_descriptions::{
            DescriptionBranch, StatCondition, StatDescriptor, StatValueFormat,
        };
        let mut descriptions = StatDescriptionsDef::default();
        descriptions
            .scopes
            .entry("stat_descriptions".into())
            .or_default()
            .descriptors
            .insert(
                "signed".into(),
                StatDescriptor {
                    member_stats: vec!["signed".into()],
                    branches: vec![DescriptionBranch {
                        template: "Signed {0}".into(),
                        conditions: vec![StatCondition::default()],
                        formats: vec![StatValueFormat::default()],
                        lookups: Vec::new(),
                    }],
                },
            );
        let mods = vec![mod_def(
            "Signed",
            "",
            1,
            1,
            &[("signed", i64::MIN, i64::MIN)],
            &[("ring", 1)],
            "Signed",
        )];
        assert_eq!(
            TierIndex::build(&mods, &descriptions)
                .lookup("Signed -9223372036854775808", &["ring".into()], 1)
                .unwrap()
                .mod_id,
            "Signed"
        );
    }
}
