//! Forward rendering of complete item descriptions in source stat units.

use std::collections::HashMap;

use pobr_data::catalog::mods::{ModDef, ModStat};
use pobr_data::catalog::stat_descriptions::{
    DescriptionBranch, ScopeDescriptions, StatCondition, StatDescriptionsDef, StatDescriptor,
};

#[derive(Default)]
pub(super) struct Rendered {
    pub text: Vec<String>,
    pub ranges: Vec<String>,
    pub steps: Vec<Vec<String>>,
}

pub(super) struct Renderer<'a> {
    scope: &'a ScopeDescriptions,
    owners: HashMap<&'a str, Option<&'a StatDescriptor>>,
}

impl<'a> Renderer<'a> {
    pub(super) fn new(descriptions: &'a StatDescriptionsDef) -> Option<Self> {
        let scope = descriptions.scopes.get("stat_descriptions")?;
        let mut owners: HashMap<&'a str, Option<&'a StatDescriptor>> = HashMap::new();
        for descriptor in scope.descriptors.values() {
            for member in &descriptor.member_stats {
                owners
                    .entry(member.as_str())
                    .and_modify(|slot| *slot = None)
                    .or_insert(Some(descriptor));
            }
        }
        Some(Self { scope, owners })
    }

    /// Manual base drafts start at the upper displayed implicit roll. A hidden
    /// weapon property must not swallow a separate, visible stat on the same mod.
    pub(super) fn implicit_lines(&self, value: &ModDef) -> (Vec<String>, bool) {
        let mut visible = value.clone();
        visible
            .stats
            .retain(|s| !s.stat_id.starts_with("local_weapon_implicit_hidden_"));
        let incomplete = visible.stats.len() != value.stats.len();
        match self.render_lines(&visible, true) {
            Some(lines) => (lines.text, incomplete),
            None => (Vec::new(), true),
        }
    }

    pub(super) fn render_lines(&self, value: &ModDef, upper: bool) -> Option<Rendered> {
        let stats = &value.stats;
        for (i, stat) in stats.iter().enumerate() {
            if stat.min > stat.max || stats[..i].iter().any(|s| s.stat_id == stat.stat_id) {
                return None;
            }
        }
        let mut groups = Vec::new();
        let mut covered = vec![false; stats.len()];
        for (i, stat) in stats.iter().enumerate() {
            if covered[i] {
                continue;
            }
            let Some(descriptor) = self.owners.get(stat.stat_id.as_str()).copied().flatten() else {
                continue;
            };
            if descriptor
                .member_stats
                .iter()
                .any(|id| self.owners.get(id.as_str()).copied().flatten().is_none())
            {
                return None;
            }
            let members: Vec<Option<usize>> = descriptor
                .member_stats
                .iter()
                .map(|id| stats.iter().position(|s| s.stat_id == *id))
                .collect();
            let mut first = None;
            for member in members.iter().flatten().copied() {
                if std::mem::replace(&mut covered[member], true) {
                    return None;
                }
                first = Some(first.map_or(member, |cur: usize| cur.min(member)));
            }
            groups.push((first?, descriptor, members));
        }
        if groups.is_empty() || covered.contains(&false) {
            return None;
        }
        groups.sort_unstable_by_key(|(first, _, _)| *first);

        let mut lines = Rendered::default();
        for (_, descriptor, members) in groups {
            let members: Vec<Option<&ModStat>> =
                members.iter().map(|idx| idx.map(|i| &stats[i])).collect();
            let Some(branch) = covering_branch(descriptor, &members).ok()? else {
                // Some source mods include a zero-valued stat whose CSD has no
                // matching ordinary branch. It contributes no display line.
                continue;
            };
            let (line, roll_line) =
                render_branch(self.scope, branch, &members, upper, &mut lines.steps)?;
            for (line, roll_line) in line.lines().zip(roll_line.lines()) {
                if line.trim().is_empty() {
                    return None;
                }
                lines.text.push(line.to_owned());
                lines.ranges.push(roll_line.to_owned());
            }
        }
        (!lines.text.is_empty()).then_some(lines)
    }
}

fn stat_bounds(stat: Option<&ModStat>) -> (i64, i64) {
    stat.map_or((0, 0), |s| (s.min, s.max))
}

// A displayed range such as 0.1–0.2 may come from integer sixtieths.
// Choose in source units before formatting. The UI offers 101 positions,
// so large source intervals never require unbounded allocation.
fn slider_steps(
    low: i64,
    high: i64,
    format: &pobr_data::catalog::stat_descriptions::StatValueFormat,
) -> Option<Vec<String>> {
    if format.divisor == 1 && format.multiplier.unsigned_abs() == 1 {
        return Some(Vec::new());
    }
    let count = low.abs_diff(high).min(100);
    if count == 0 {
        return Some(Vec::new());
    }
    let delta = i128::from(high) - i128::from(low);
    (0..=count)
        .map(|pos| {
            let offset = (delta.unsigned_abs() * u128::from(pos) + u128::from(count / 2))
                / u128::from(count);
            let raw = i128::from(low) + delta.signum() * i128::try_from(offset).ok()?;
            format.display(i64::try_from(raw).ok()?, false)
        })
        .collect()
}

fn covering_branch<'a>(
    descriptor: &'a StatDescriptor,
    stats: &[Option<&ModStat>],
) -> Result<Option<&'a DescriptionBranch>, ()> {
    if descriptor.branches.is_empty() {
        return Err(());
    }
    for branch in &descriptor.branches {
        if branch.conditions.len() != stats.len() {
            return Err(());
        }
        let conditions = branch.conditions.iter().zip(stats.iter().copied());
        if conditions.clone().all(|(c, s)| intersects(c, s)) {
            // Branches are first-match. An earlier partial match changes the
            // displayed text inside this mod's range, which a single line cannot express.
            return conditions
                .clone()
                .all(|(c, s)| {
                    let (min, max) = stat_bounds(s);
                    c.min.is_none_or(|lo| lo <= min)
                        && c.max.is_none_or(|hi| max <= hi)
                        && c.not.is_none_or(|n| n < min || max < n)
                })
                .then_some(Some(branch))
                .ok_or(());
        }
    }
    stats
        .iter()
        .all(|stat| stat_bounds(*stat) == (0, 0))
        .then_some(None)
        .ok_or(())
}

fn intersects(condition: &StatCondition, stat: Option<&ModStat>) -> bool {
    let (min, max) = stat_bounds(stat);
    let lo = min.max(condition.min.unwrap_or(i64::MIN));
    let hi = max.min(condition.max.unwrap_or(i64::MAX));
    lo < hi || (lo == hi && condition.not != Some(lo))
}

fn render_branch(
    scope: &ScopeDescriptions,
    branch: &DescriptionBranch,
    stats: &[Option<&ModStat>],
    upper: bool,
    steps: &mut Vec<Vec<String>>,
) -> Option<(String, String)> {
    if branch.formats.len() != stats.len()
        || (!branch.lookups.is_empty() && branch.lookups.len() != stats.len())
    {
        return None;
    }
    let template = item_template(&branch.template);
    let mut text = String::new();
    let mut rolls = String::new();
    let mut rest = template.as_str();
    while let Some((before, after)) = rest.split_once('{') {
        let (token, tail) = after.split_once('}')?;
        let (index, spec) = token.split_once(':').unwrap_or((token, ""));
        let index = index.parse::<usize>().ok()?;
        let positive_sign = match spec {
            "" | "d" | "-d" => false,
            "+d" => true,
            _ => return None,
        };
        if before.contains('}') {
            return None;
        }
        text.push_str(before);
        rolls.push_str(before);
        // Omitted compound members default to zero for branch selection,
        // but formatting an absent member would fabricate a placeholder value.
        let stat = (*stats.get(index)?)?;
        let format = branch.formats.get(index)?;
        if let Some(handler) = branch.lookups.get(index).and_then(Option::as_ref) {
            if stat.min != stat.max || positive_sign || *format != Default::default() {
                return None;
            }
            let name = scope.lookup_values.get(handler)?.get(&stat.min)?;
            if name.trim().is_empty() || name.contains(['{', '}', '\r', '\n']) {
                return None;
            }
            text.push_str(name);
            rolls.push_str(name);
        } else {
            let (low, high) = if format.multiplier < 0 {
                (stat.max, stat.min)
            } else {
                (stat.min, stat.max)
            };
            let mid = if upper {
                high
            } else {
                stat.min.midpoint(stat.max)
            };
            let (raw_low, raw_high) = (low, high);
            let low = format.display(raw_low, false)?;
            let high = format.display(raw_high, false)?;
            let mid = format.display(mid, positive_sign)?;
            if low == high {
                rolls.push_str(&mid);
            } else {
                if !upper {
                    steps.push(slider_steps(raw_low, raw_high, format)?);
                }
                if positive_sign && !low.starts_with('-') {
                    rolls.push('+');
                }
                rolls.push_str(&format!("({low}-{high})"));
            }
            text.push_str(&mid);
        }
        rest = tail;
    }
    if rest.contains('}') {
        return None;
    }
    text.push_str(rest);
    rolls.push_str(rest);
    Some((text, rolls))
}

// A description may wrap a sentence for the in-game tooltip. Writing such
// a wrap as two affixes would also corrupt the draft's Implicits count.
// Keep independent clauses, including a separate signed bonus, on their
// own lines (Spectral Spirits, for example).
fn item_template(text: &str) -> String {
    let expanded = text.replace("\\n", "\n");
    if !expanded.contains('\n') {
        return expanded;
    }
    let mut result = String::new();
    for line in expanded.lines() {
        if !result.is_empty() {
            let continuation = line
                .trim_start()
                .starts_with(|c: char| c.is_ascii_lowercase())
                || result.ends_with(" on")
                || result.ends_with(" to");
            result.push(if continuation { ' ' } else { '\n' });
        }
        result.push_str(line.trim());
    }
    result
}

#[cfg(test)]
mod tests {
    #[test]
    fn slider_uses_legal_source_steps_before_display_conversion() {
        use pobr_data::catalog::stat_descriptions::StatValueFormat;
        let mut f = StatValueFormat {
            multiplier: 2,
            ..Default::default()
        };
        assert_eq!(super::slider_steps(1, 3, &f).unwrap(), ["2", "4", "6"]);
        f.multiplier = -1;
        f.divisor = 60;
        f.precision = Some(2);
        assert_eq!(
            super::slider_steps(-6, -8, &f).unwrap(),
            ["0.1", "0.12", "0.13"]
        );
        assert_eq!(super::slider_steps(0, 1000000, &f).unwrap().len(), 101);
    }
    #[test]
    fn tooltip_wraps_do_not_split_an_item_modifier() {
        assert_eq!(
            super::item_template("Bleeding on\\nHit\n+3 to Life"),
            "Bleeding on Hit\n+3 to Life"
        );
        assert_eq!(
            super::item_template("Enemies that\n stay nearby"),
            "Enemies that stay nearby"
        );
    }

    use super::*;

    #[test]
    fn crafting_range_rejects_an_earlier_branch_that_excludes_an_interior_value() {
        let descriptor = StatDescriptor {
            member_stats: vec!["value".into()],
            branches: vec![
                DescriptionBranch {
                    conditions: vec![StatCondition {
                        not: Some(5),
                        ..StatCondition::default()
                    }],
                    template: "{0} effect".into(),
                    ..DescriptionBranch::default()
                },
                DescriptionBranch {
                    conditions: vec![StatCondition::default()],
                    template: "Special effect".into(),
                    ..DescriptionBranch::default()
                },
            ],
        };
        let mut stat = ModStat {
            stat_id: "value".into(),
            min: 1,
            max: 9,
        };
        assert!(covering_branch(&descriptor, &[Some(&stat)]).is_err());
        stat.min = 5;
        stat.max = 5;
        assert_eq!(
            covering_branch(&descriptor, &[Some(&stat)]).unwrap(),
            Some(&descriptor.branches[1])
        );
    }

    fn scope_with(descriptors: Vec<(&str, StatDescriptor)>) -> StatDescriptionsDef {
        let mut scope = ScopeDescriptions::default();
        for (key, descriptor) in descriptors {
            scope.descriptors.insert(key.into(), descriptor);
        }
        let mut descriptions = StatDescriptionsDef::default();
        descriptions
            .scopes
            .insert("stat_descriptions".into(), scope);
        descriptions
    }

    fn mod_with(stats: Vec<(&str, i64, i64)>) -> ModDef {
        ModDef {
            id: "TestMod".into(),
            name: None,
            mod_type: None,
            domain: 1,
            generation_type: Some(1),
            level: 1,
            stats: stats
                .into_iter()
                .map(|(stat_id, min, max)| ModStat {
                    stat_id: stat_id.into(),
                    min,
                    max,
                })
                .collect(),
            tags: Vec::new(),
            implicit_tags: Vec::new(),
            group: Some("TestGroup".into()),
            families: None,
            spawn_weights: Vec::new(),
        }
    }

    #[test]
    fn compound_descriptor_defaults_omitted_companion_members_to_zero() {
        let descriptions = scope_with(vec![(
            "local_physical_damage_+%",
            StatDescriptor {
                member_stats: vec![
                    "local_physical_damage_+%".into(),
                    "local_weapon_no_physical_damage".into(),
                ],
                branches: vec![
                    DescriptionBranch {
                        conditions: vec![
                            StatCondition::default(),
                            StatCondition {
                                min: Some(1),
                                ..StatCondition::default()
                            },
                        ],
                        formats: vec![Default::default(), Default::default()],
                        template: "No Physical Damage".into(),
                        ..DescriptionBranch::default()
                    },
                    DescriptionBranch {
                        conditions: vec![
                            StatCondition {
                                min: Some(1),
                                ..StatCondition::default()
                            },
                            StatCondition {
                                min: Some(0),
                                max: Some(0),
                                ..StatCondition::default()
                            },
                        ],
                        formats: vec![Default::default(), Default::default()],
                        template: "{0}% increased Physical Damage".into(),
                        ..DescriptionBranch::default()
                    },
                ],
            },
        )]);
        let renderer = Renderer::new(&descriptions).unwrap();
        let rendered = renderer
            .render_lines(&mod_with(vec![("local_physical_damage_+%", 40, 49)]), false)
            .unwrap();
        assert_eq!(rendered.text, ["44% increased Physical Damage"]);
        assert_eq!(rendered.ranges, ["(40-49)% increased Physical Damage"]);
    }

    #[test]
    fn compound_descriptor_renders_when_only_a_non_first_member_is_present() {
        let descriptions = scope_with(vec![(
            "bleed_on_hit_with_attacks_%",
            StatDescriptor {
                member_stats: vec![
                    "bleed_on_hit_with_attacks_%".into(),
                    "cannot_cause_bleeding".into(),
                ],
                branches: vec![
                    DescriptionBranch {
                        conditions: vec![
                            StatCondition::default(),
                            StatCondition {
                                not: Some(0),
                                ..StatCondition::default()
                            },
                        ],
                        formats: vec![Default::default(), Default::default()],
                        template: "Attacks cannot inflict Bleeding".into(),
                        ..DescriptionBranch::default()
                    },
                    DescriptionBranch {
                        conditions: vec![
                            StatCondition {
                                min: Some(1),
                                ..StatCondition::default()
                            },
                            StatCondition {
                                min: Some(0),
                                max: Some(0),
                                ..StatCondition::default()
                            },
                        ],
                        formats: vec![Default::default(), Default::default()],
                        template: "Attacks have {0}% chance to inflict Bleeding".into(),
                        ..DescriptionBranch::default()
                    },
                ],
            },
        )]);
        let renderer = Renderer::new(&descriptions).unwrap();
        let rendered = renderer
            .render_lines(&mod_with(vec![("cannot_cause_bleeding", 1, 1)]), false)
            .unwrap();
        assert_eq!(rendered.text, ["Attacks cannot inflict Bleeding"]);
        assert_eq!(rendered.ranges, ["Attacks cannot inflict Bleeding"]);
    }

    #[test]
    fn compound_descriptor_rejects_formatting_an_omitted_member_placeholder() {
        let descriptions = scope_with(vec![(
            "min_phys",
            StatDescriptor {
                member_stats: vec!["min_phys".into(), "max_phys".into()],
                branches: vec![DescriptionBranch {
                    conditions: vec![
                        StatCondition {
                            min: Some(1),
                            ..StatCondition::default()
                        },
                        StatCondition::default(),
                    ],
                    formats: vec![Default::default(), Default::default()],
                    template: "Adds {0} to {1} Physical Damage".into(),
                    ..DescriptionBranch::default()
                }],
            },
        )]);
        let renderer = Renderer::new(&descriptions).unwrap();
        assert!(
            renderer
                .render_lines(&mod_with(vec![("min_phys", 5, 10)]), false)
                .is_none()
        );
    }

    #[test]
    fn compound_descriptor_rejects_ambiguous_shared_member_ownership() {
        let descriptions = scope_with(vec![
            (
                "stat_a",
                StatDescriptor {
                    member_stats: vec!["stat_a".into(), "shared".into()],
                    branches: vec![DescriptionBranch {
                        conditions: vec![StatCondition::default(), StatCondition::default()],
                        formats: vec![Default::default(), Default::default()],
                        template: "{0} A".into(),
                        ..DescriptionBranch::default()
                    }],
                },
            ),
            (
                "stat_c",
                StatDescriptor {
                    member_stats: vec!["stat_c".into(), "shared".into()],
                    branches: vec![DescriptionBranch {
                        conditions: vec![StatCondition::default(), StatCondition::default()],
                        formats: vec![Default::default(), Default::default()],
                        template: "{0} C".into(),
                        ..DescriptionBranch::default()
                    }],
                },
            ),
        ]);
        let renderer = Renderer::new(&descriptions).unwrap();
        assert!(
            renderer
                .render_lines(&mod_with(vec![("stat_a", 5, 5), ("shared", 1, 1)]), false)
                .is_none()
        );
    }
}
