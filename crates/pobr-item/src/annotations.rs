//! **Fidelity-preserving** parsing and reconstruction of per-line mod
//! annotations (`{key:value}` / `{key}` prefixes).
//!
//! The edit view keeps annotation values for BuildRaw, while the calculation
//! view strips or resolves them. Annotation order and naming follow PoB2
//! `Classes/Item.lua` `writeModLine` (1345-1389): `{range}` -> `{corruptedRange}`
//! -> `{rune}` -> `{enchant}` -> `{custom}` -> `{fractured}` -> `{desecrated}`
//! -> `{mutated}` -> `{crafted}` -> `{unscalable}` -> `{variant:...}` ->
//! `{tags:...}` -> the text itself.

/// The annotation set for one mod line, plus the clean text with annotations stripped.
///
/// Field order matches the BuildRaw output order
/// ([`ModLineAnnotations::render_prefix`]). The boolean flags follow PoB2's
/// `writeModLine` write-out order; `range`/`corrupted_range`/`variants`/`tags`
/// are the value-carrying annotations.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ModLineAnnotations {
    /// `{range:x}` (PoB2 only writes this when the line contains a
    /// `(min-max)` template; this module keeps the raw value without doing
    /// that template check).
    pub range: Option<f64>,
    /// `{corruptedRange:x}`.
    pub corrupted_range: Option<f64>,
    pub rune: bool,
    pub enchant: bool,
    pub custom: bool,
    pub fractured: bool,
    pub desecrated: bool,
    pub mutated: bool,
    pub crafted: bool,
    pub unscalable: bool,
    /// `{variant:1,2,3}` — the per-line variant gating set (CheckModLineVariant).
    pub variants: Option<Vec<u32>>,
    /// `{version:1,2}` — the per-line version gating set.
    pub versions: Option<Vec<u32>>,
    /// `{base:1,2}` — the per-line base-variant gating set.
    pub bases: Option<Vec<u32>>,
    /// `{group:1,2}` — the per-line variant-group gating set.
    pub groups: Option<Vec<u32>>,
    /// `{tags:a,b}` — unmodeled annotations, kept verbatim.
    pub tags: Vec<String>,
    /// Unknown `{key:value}` contents, retained as their own annotations.
    pub unknown_valued: Vec<String>,
}

impl ModLineAnnotations {
    /// Whether there are no annotations at all (used to omit the prefix when building BuildRaw).
    pub fn is_empty(&self) -> bool {
        self.range.is_none()
            && self.corrupted_range.is_none()
            && !self.rune
            && !self.enchant
            && !self.custom
            && !self.fractured
            && !self.desecrated
            && !self.mutated
            && !self.crafted
            && !self.unscalable
            && self.variants.is_none()
            && self.versions.is_none()
            && self.bases.is_none()
            && self.groups.is_none()
            && self.tags.is_empty()
            && self.unknown_valued.is_empty()
    }

    /// Rebuilds the annotation prefix string (without the body text), in PoB2 `writeModLine` order.
    ///
    /// The rounding semantics for numeric annotations mirror vendor:
    /// `{range}`/`{corruptedRange}` use [`round_to`] (3 digits for range, 2
    /// for corruptedRange), and integral values drop the decimal point.
    pub fn render_prefix(&self) -> String {
        let mut out = String::new();
        if let Some(r) = self.range {
            out.push_str(&format!("{{range:{}}}", fmt_round(r, 3)));
        }
        if let Some(r) = self.corrupted_range {
            out.push_str(&format!("{{corruptedRange:{}}}", fmt_round(r, 2)));
        }
        if self.rune {
            out.push_str("{rune}");
        }
        if self.enchant {
            out.push_str("{enchant}");
        }
        if self.custom {
            out.push_str("{custom}");
        }
        if self.fractured {
            out.push_str("{fractured}");
        }
        if self.desecrated {
            out.push_str("{desecrated}");
        }
        if self.mutated {
            out.push_str("{mutated}");
        }
        if self.crafted {
            out.push_str("{crafted}");
        }
        if self.unscalable {
            out.push_str("{unscalable}");
        }
        for (key, ids) in [
            ("variant", &self.variants),
            ("version", &self.versions),
            ("base", &self.bases),
            ("group", &self.groups),
        ] {
            if let Some(ids) = ids {
                let spec: Vec<String> = ids.iter().map(u32::to_string).collect();
                out.push_str(&format!("{{{key}:{}}}", spec.join(",")));
            }
        }
        if !self.tags.is_empty() {
            out.push_str(&format!("{{tags:{}}}", self.tags.join(",")));
        }
        for annotation in &self.unknown_valued {
            out.push('{');
            out.push_str(annotation);
            out.push('}');
        }
        out
    }
}

fn parse_u32_list(value: Option<&str>) -> Vec<u32> {
    value
        .unwrap_or("")
        .split(',')
        .filter_map(|s| s.trim().parse::<u32>().ok())
        .collect()
}

/// Yields each complete leading annotation and the remaining line after it.
/// Both views stop at the first unpaired `{` or the first non-annotation.
pub(crate) fn leading_annotations(line: &str) -> impl Iterator<Item = (&str, &str)> {
    let mut rest = line;
    std::iter::from_fn(move || {
        let (inner, after) = rest.trim_start().strip_prefix('{')?.split_once('}')?;
        rest = after;
        Some((inner, after))
    })
}

/// Parses leading annotations for editing. Unknown flag annotations retain
/// their legacy `tags` representation; unknown valued annotations remain
/// separate because a future reader may need the value as well as the key.
pub fn parse_mod_line(line: &str) -> (ModLineAnnotations, String) {
    let mut ann = ModLineAnnotations::default();
    let mut rest = line;
    for (inner, after) in leading_annotations(line) {
        let (key, value) = match inner.split_once(':') {
            Some((k, v)) => (k, Some(v)),
            None => (inner, None),
        };

        match key {
            "range" => ann.range = value.and_then(|v| crate::parse_finite_f64(v.trim())),
            "corruptedRange" => {
                ann.corrupted_range = value.and_then(|v| crate::parse_finite_f64(v.trim()));
            }
            "rune" => ann.rune = true,
            "enchant" => ann.enchant = true,
            "custom" => ann.custom = true,
            "fractured" => ann.fractured = true,
            "desecrated" => ann.desecrated = true,
            "mutated" => ann.mutated = true,
            "crafted" => ann.crafted = true,
            "unscalable" => ann.unscalable = true,
            "variant" => ann.variants = Some(parse_u32_list(value)),
            "version" => ann.versions = Some(parse_u32_list(value)),
            "base" => ann.bases = Some(parse_u32_list(value)),
            "group" => ann.groups = Some(parse_u32_list(value)),
            "tags" => {
                ann.tags.extend(
                    value
                        .unwrap_or("")
                        .split(',')
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty()),
                );
            }
            _ if value.is_some() => ann.unknown_valued.push(inner.to_string()),
            other => ann.tags.push(other.to_string()),
        }
        rest = after;
    }

    (ann, rest.trim().to_string())
}

/// Rounds a value to `digits` decimal places; integral results drop the
/// decimal point (mirrors PoB2 `round(v, n)` plus its string formatting).
fn fmt_round(value: f64, digits: u32) -> String {
    let r = round_to(value, digits);
    if r.is_finite() && (r.fract()).abs() < f64::EPSILON && r.abs() < (i64::MAX as f64) {
        format!("{}", r as i64)
    } else {
        // Strip trailing zeros (matches PoB2's Lua tostring behaviour: 0.500 -> 0.5).
        let mut s = format!("{r:.*}", digits as usize);
        while s.contains('.') && s.ends_with('0') {
            s.pop();
        }
        if s.ends_with('.') {
            s.pop();
        }
        s
    }
}

/// Rounds to `digits` decimal places (mirrors PoB2 `round`).
pub fn round_to(value: f64, digits: u32) -> f64 {
    let f = 10f64.powi(digits as i32);
    (value * f).round() / f
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_no_annotation_line() {
        let (ann, text) = parse_mod_line("+40 to maximum Life");
        assert!(ann.is_empty());
        assert_eq!(text, "+40 to maximum Life");
    }

    #[test]
    fn parses_enchant_rune_compound_prefix() {
        let (ann, text) = parse_mod_line("{enchant}{rune}+30 to maximum Runic Ward");
        assert!(ann.enchant);
        assert!(ann.rune);
        assert_eq!(text, "+30 to maximum Runic Ward");
    }

    #[test]
    fn parses_range_and_variant() {
        let (ann, text) = parse_mod_line("{range:0.5}{variant:1,3}+(40-50) to maximum Life");
        assert_eq!(ann.range, Some(0.5));
        assert_eq!(ann.variants, Some(vec![1, 3]));
        assert_eq!(text, "+(40-50) to maximum Life");
    }

    #[test]
    fn parses_and_renders_version_base_and_group() {
        let (ann, text) =
            parse_mod_line("{version:1,2}{base:1}{group:2}{variant:3}+10 to Dexterity");
        assert!(!ann.is_empty());
        assert_eq!(ann.variants, Some(vec![3]));
        assert_eq!(ann.versions, Some(vec![1, 2]));
        assert_eq!(ann.bases, Some(vec![1]));
        assert_eq!(ann.groups, Some(vec![2]));
        assert!(ann.tags.is_empty());
        assert_eq!(text, "+10 to Dexterity");
        assert_eq!(
            ann.render_prefix(),
            "{variant:3}{version:1,2}{base:1}{group:2}"
        );
        let (reparsed, _) = parse_mod_line(&format!("{}{text}", ann.render_prefix()));
        assert_eq!(reparsed, ann);
    }

    #[test]
    fn merges_multiple_tags_and_unknown_annotations() {
        let (ann, text) = parse_mod_line("{exotic}{tags:life,defense}{tags:attack}+20 to Life");
        assert_eq!(
            ann.tags,
            vec![
                "exotic".to_string(),
                "life".to_string(),
                "defense".to_string(),
                "attack".to_string(),
            ]
        );
        assert_eq!(text, "+20 to Life");
        assert_eq!(ann.render_prefix(), "{tags:exotic,life,defense,attack}");
    }

    #[test]
    fn round_trips_prefix() {
        let (ann, _) = parse_mod_line("{crafted}{fractured}34% increased Critical Damage Bonus");
        assert_eq!(ann.render_prefix(), "{fractured}{crafted}");
    }

    #[test]
    fn unknown_key_preserved_in_tags() {
        let (ann, text) = parse_mod_line("{exotic}some future modifier");
        assert_eq!(ann.tags, vec!["exotic".to_string()]);
        assert_eq!(text, "some future modifier");
    }

    #[test]
    fn fmt_round_strips_trailing_zeros() {
        assert_eq!(fmt_round(0.5, 3), "0.5");
        assert_eq!(fmt_round(1.0, 3), "1");
        assert_eq!(fmt_round(0.333333, 3), "0.333");
    }

    #[test]
    fn parse_mod_line_rejects_non_finite_ranges_and_fmt_round_avoids_i64_saturation() {
        let (ann, text) = parse_mod_line("{range:NaN}{corruptedRange:inf}+10 to Life");
        assert_eq!(ann.range, None);
        assert_eq!(ann.corrupted_range, None);
        assert_eq!(text, "+10 to Life");

        let huge = 1e20;
        assert_ne!(fmt_round(huge, 3), format!("{}", i64::MAX));
        assert_eq!(fmt_round(huge, 0), "100000000000000000000");
    }
}
