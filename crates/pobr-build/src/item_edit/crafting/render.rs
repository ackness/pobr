//! Forward rendering of complete item descriptions in source stat units.

use pobr_data::catalog::mods::{ModDef, ModStat};
use pobr_data::catalog::stat_descriptions::{
    DescriptionBranch, ScopeDescriptions, StatCondition, StatDescriptionsDef, StatDescriptor,
};

/// Returns item text at integer midpoint rolls and display text for the full rolls.
/// A complete mod needs every stat bound to exactly one source descriptor.
pub(crate) fn render_mod_lines(
    value: &ModDef,
    descriptions: &StatDescriptionsDef,
) -> Option<(Vec<String>, Vec<String>)> {
    render_lines(value, descriptions, false)
}

/// Manual base drafts start at the upper displayed implicit roll. A hidden
/// weapon property must not swallow a separate, visible stat on the same mod.
pub(super) fn implicit_lines(
    value: &ModDef,
    descriptions: &StatDescriptionsDef,
) -> (Vec<String>, bool) {
    let mut visible = value.clone();
    visible
        .stats
        .retain(|s| !s.stat_id.starts_with("local_weapon_implicit_hidden_"));
    let incomplete = visible.stats.len() != value.stats.len();
    match render_lines(&visible, descriptions, true) {
        Some((lines, _)) => (lines, incomplete),
        None => (Vec::new(), true),
    }
}

fn render_lines(
    value: &ModDef,
    descriptions: &StatDescriptionsDef,
    upper: bool,
) -> Option<(Vec<String>, Vec<String>)> {
    let scope = descriptions.scopes.get("stat_descriptions")?;
    let stats = &value.stats;
    let mut groups = Vec::new();
    let mut covered = vec![false; stats.len()];
    for (i, stat) in stats.iter().enumerate() {
        if stat.min > stat.max || stats[..i].iter().any(|s| s.stat_id == stat.stat_id) {
            return None;
        }
        let Some(descriptor) = scope.descriptors.get(&stat.stat_id) else {
            continue;
        };
        let members = descriptor
            .member_stats
            .iter()
            .map(|id| stats.iter().position(|s| s.stat_id == *id))
            .collect::<Option<Vec<_>>>()?;
        for &member in &members {
            if std::mem::replace(&mut covered[member], true) {
                return None;
            }
        }
        groups.push((*members.iter().min()?, descriptor, members));
    }
    if groups.is_empty() || covered.contains(&false) {
        return None;
    }
    groups.sort_by_key(|(first, _, _)| *first);

    let mut lines = Vec::new();
    let mut roll_lines = Vec::new();
    for (_, descriptor, members) in groups {
        let members: Vec<_> = members.iter().map(|&i| &stats[i]).collect();
        let Some(branch) = covering_branch(descriptor, &members).ok()? else {
            // Some source mods include a zero-valued stat whose CSD has no
            // matching ordinary branch. It contributes no display line.
            continue;
        };
        let (line, roll_line) = render_branch(scope, branch, &members, upper)?;
        for (line, roll_line) in line.lines().zip(roll_line.lines()) {
            if line.trim().is_empty() {
                return None;
            }
            lines.push(line.to_owned());
            roll_lines.push(roll_line.to_owned());
        }
    }
    (!lines.is_empty()).then_some((lines, roll_lines))
}

fn covering_branch<'a>(
    descriptor: &'a StatDescriptor,
    stats: &[&ModStat],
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
                    c.min.is_none_or(|lo| lo <= s.min)
                        && c.max.is_none_or(|hi| s.max <= hi)
                        && c.not.is_none_or(|n| n < s.min || s.max < n)
                })
                .then_some(Some(branch))
                .ok_or(());
        }
    }
    stats
        .iter()
        .all(|stat| stat.min == 0 && stat.max == 0)
        .then_some(None)
        .ok_or(())
}

fn intersects(condition: &StatCondition, stat: &ModStat) -> bool {
    let lo = stat.min.max(condition.min.unwrap_or(i64::MIN));
    let hi = stat.max.min(condition.max.unwrap_or(i64::MAX));
    lo < hi || (lo == hi && condition.not != Some(lo))
}

fn render_branch(
    scope: &ScopeDescriptions,
    branch: &DescriptionBranch,
    stats: &[&ModStat],
    upper: bool,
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
        let stat = stats.get(index)?;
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
            let low = format.display(low, false)?;
            let high = format.display(high, false)?;
            let mid = format.display(mid, positive_sign)?;
            if low == high {
                rolls.push_str(&mid);
            } else {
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
        assert!(covering_branch(&descriptor, &[&stat]).is_err());
        stat.min = 5;
        stat.max = 5;
        assert_eq!(
            covering_branch(&descriptor, &[&stat]).unwrap(),
            Some(&descriptor.branches[1])
        );
    }
}
