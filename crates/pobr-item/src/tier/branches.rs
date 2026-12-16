//! Raw integer interval matching for branch-aware display templates.
use super::csd::{
    bind_decimal_captures, condition_ranges, image_range, intersect, survives_earlier_branches,
};
use super::*;

pub(super) fn matches(
    stats: &[ModStat],
    entry: &TemplateEntry,
    d: &StatDescriptor,
    branch: usize,
    captures: &[&str],
) -> bool {
    matches_inner(stats, entry, d, branch, captures).unwrap_or(false)
}

fn matches_inner(
    stats: &[ModStat],
    entry: &TemplateEntry,
    d: &StatDescriptor,
    branch: usize,
    captures: &[&str],
) -> Option<bool> {
    if stats.len() != d.member_stats.len() {
        return Some(false);
    }
    let values = bind_decimal_captures(d.member_stats.len(), &entry.slots, captures)?;
    let current = d.branches.get(branch)?;
    let mut ranges = Vec::new();
    for (i, id) in d.member_stats.iter().enumerate() {
        let stat = stats.iter().find(|s| s.stat_id == *id)?;
        let range = if let Some((member, key)) = entry.lookup_key {
            if member == i {
                intersect((stat.min, stat.max), (key, key))?
            } else {
                (stat.min, stat.max)
            }
        } else {
            (stat.min, stat.max)
        };
        let mut parts = Vec::new();
        for range in condition_ranges(&current.conditions[i], range) {
            if let Some(value) = values[i] {
                if let Some(range) = image_range(&current.formats[i], value, range) {
                    parts.push(range);
                }
            } else {
                parts.push(range);
            }
        }
        if parts.is_empty() {
            return Some(false);
        }
        ranges.push(parts);
    }
    survives_earlier_branches(d, branch, &ranges)
}

#[cfg(test)]
mod tests {
    use super::super::csd::{Decimal, valid_descriptor as valid};
    use super::*;
    use pobr_data::catalog::stat_descriptions::{
        DescriptionBranch, StatCondition, StatValueFormat,
    };
    fn descriptor(format: StatValueFormat) -> StatDescriptor {
        StatDescriptor {
            member_stats: vec!["value".into()],
            branches: vec![DescriptionBranch {
                template: "{0} effect".into(),
                conditions: vec![StatCondition::default()],
                lookups: Vec::new(),
                formats: vec![format],
            }],
        }
    }
    fn matches_value(d: &StatDescriptor, branch: usize, min: i64, max: i64, capture: &str) -> bool {
        let entry = TemplateEntry {
            stat_ids: d.member_stats.clone(),
            slots: vec![Slot::Value {
                index: 0,
                negated: false,
            }],
            descriptor: Some((Arc::new(d.clone()), branch)),
            lookup_key: None,
        };
        matches(
            &[ModStat {
                stat_id: "value".into(),
                min,
                max,
            }],
            &entry,
            d,
            branch,
            &[capture],
        )
    }
    #[test]
    fn raw_integer_images_cover_units_offset_negative_rounding_and_exact_decimal_captures() {
        for (format, raw, capture) in [
            (
                StatValueFormat {
                    divisor: 60,
                    precision: Some(1),
                    ..Default::default()
                },
                150,
                "2.5",
            ),
            (
                StatValueFormat {
                    divisor: 1000,
                    ..Default::default()
                },
                1500,
                "1.5",
            ),
            (
                StatValueFormat {
                    offset: 200,
                    ..Default::default()
                },
                25,
                "225",
            ),
            (
                StatValueFormat {
                    multiplier: -1,
                    divisor: 1000,
                    precision: Some(1),
                    ..Default::default()
                },
                -1550,
                "1.6",
            ),
            (
                StatValueFormat {
                    divisor: 1000,
                    precision: Some(1),
                    ..Default::default()
                },
                -1550,
                "-1.6",
            ),
            (
                StatValueFormat {
                    divisor: 1000,
                    precision: Some(0),
                    ..Default::default()
                },
                -1999,
                "-1",
            ),
            (
                StatValueFormat {
                    divisor: 3,
                    ..Default::default()
                },
                1,
                "0.333333",
            ),
        ] {
            let d = descriptor(format);
            assert!(
                matches_value(&d, 0, raw, raw, capture),
                "{d:?}, {raw}, {capture}"
            );
            assert!(!matches_value(&d, 0, raw, raw, "999"));
        }
        let d = descriptor(Default::default());
        assert!(!matches_value(&d, 0, 1, 1, "1.0000000000000000001"));
        assert!(!matches_value(&d, 0, 1, 1, "NaN"));
        assert!(!matches_value(&d, 0, 1, 1, "9".repeat(100).as_str()));
    }
    #[test]
    fn first_matching_branch_excludes_shadowed_raw_rectangles() {
        let mut d = descriptor(Default::default());
        d.branches[0].conditions[0].max = Some(10);
        let mut second = d.branches[0].clone();
        second.conditions[0] = StatCondition::default();
        d.branches.push(second);
        assert!(!matches_value(&d, 1, 1, 20, "5"));
        assert!(matches_value(&d, 1, 1, 20, "15"));
        d.branches[0].conditions[0].not = Some(5);
        assert!(matches_value(&d, 1, 1, 20, "5"));
        d.branches[1].conditions[0].not = Some(15);
        assert!(!matches_value(&d, 1, 1, 20, "15"));
    }
    #[test]
    fn malformed_metadata_and_overflow_are_conservative() {
        for f in [
            StatValueFormat {
                divisor: 0,
                ..Default::default()
            },
            StatValueFormat {
                precision: Some(255),
                ..Default::default()
            },
            StatValueFormat {
                multiplier: 0,
                ..Default::default()
            },
        ] {
            assert!(!valid(&descriptor(f)));
        }
        let d = descriptor(StatValueFormat {
            multiplier: 2,
            ..Default::default()
        });
        assert!(!matches_value(&d, 0, i64::MAX, i64::MAX, "1"));
        assert_eq!(
            image_range(
                &StatValueFormat {
                    divisor: 10,
                    precision: Some(0),
                    ..Default::default()
                },
                Decimal::parse("-1").unwrap(),
                (-30, 0)
            ),
            Some((-19, -10))
        );
    }
}
