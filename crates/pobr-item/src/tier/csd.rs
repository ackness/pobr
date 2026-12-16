//! Shared CSD (Client Stat Description) template tokenization and raw integer
//! interval matching primitives, used by affix tier lookup and Affinity tag
//! reverse lookup.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

use pobr_data::catalog::stat_descriptions::{
    DescriptionBranch, StatCondition, StatDescriptor, StatValueFormat,
};
use pobr_data::catalog::{ModStat, SpawnWeight};

pub type Range = (i64, i64);
pub type BoxRanges = Vec<Range>;
pub const MAX_BOXES: usize = 4096;

/// A template slot: either a numeric capture position (mapped to the `index`-th
/// stat, optionally negated when a literal `-` precedes `{k}`) or a literal
/// constant that must match exactly.
#[derive(Debug, Clone, PartialEq)]
pub enum Slot {
    Value { index: usize, negated: bool },
    Literal(f64),
}

/// Exact rational decimal representation so capture float rounding never
/// supplies raw values.
#[derive(Clone, Copy, Debug)]
pub struct Decimal(i128, i128);

impl Decimal {
    pub fn parse(text: &str) -> Option<Self> {
        let (text, exp) = text
            .split_once(['e', 'E'])
            .map_or(Some((text, 0)), |(a, b)| Some((a, b.parse::<i32>().ok()?)))?;
        let negative = text.starts_with('-');
        let text = text.trim_start_matches(['+', '-']);
        let (whole, frac) = text.split_once('.').unwrap_or((text, ""));
        if whole.is_empty()
            || !whole
                .bytes()
                .chain(frac.bytes())
                .all(|c| c.is_ascii_digit())
        {
            return None;
        }
        let digits = format!("{whole}{frac}").parse::<i128>().ok()?;
        let power = i32::try_from(frac.len()).ok()?.checked_sub(exp)?;
        let (num, den) = if power >= 0 {
            (digits, 10i128.checked_pow(power as u32)?)
        } else {
            (
                digits.checked_mul(10i128.checked_pow(power.unsigned_abs())?)?,
                1,
            )
        };
        Some(Self(if negative { num.checked_neg()? } else { num }, den))
    }

    pub fn checked_cmp(self, other: Self) -> Option<Ordering> {
        Some(
            self.0
                .checked_mul(other.1)?
                .cmp(&other.0.checked_mul(self.1)?),
        )
    }

    pub fn checked_neg(self) -> Option<Self> {
        Some(Self(self.0.checked_neg()?, self.1))
    }
}

pub fn valid_descriptor(d: &StatDescriptor) -> bool {
    !d.member_stats.is_empty()
        && d.member_stats.iter().collect::<BTreeSet<_>>().len() == d.member_stats.len()
        && !d.branches.is_empty()
        && d.branches.iter().all(|b| {
            b.conditions.len() == d.member_stats.len()
                && b.formats.len() == d.member_stats.len()
                && (b.lookups.is_empty() || b.lookups.len() == d.member_stats.len())
                && b.lookups.iter().filter(|l| l.is_some()).count() <= 1
                && b.lookups
                    .iter()
                    .zip(&b.formats)
                    .all(|(l, f)| l.is_none() || *f == Default::default())
                && b.conditions
                    .iter()
                    .all(|c| c.min.zip(c.max).is_none_or(|(a, b)| a <= b))
                && b.formats.iter().all(|f| {
                    f.multiplier != 0 && f.divisor > 0 && f.precision.is_none_or(|p| p <= 12)
                })
        })
}

pub fn condition_allows(c: &StatCondition, value: i64) -> bool {
    c.min.is_none_or(|m| value >= m) && c.max.is_none_or(|m| value <= m) && c.not != Some(value)
}

pub fn image_range(format: &StatValueFormat, capture: Decimal, range: Range) -> Option<Range> {
    // The known affine transforms and decimal format are monotone. Binary search
    // their exact forward image on supplied raw integers, including rounding ties.
    let compare = |raw: i64| -> Option<Ordering> {
        let order = Decimal::parse(&format.display(raw, false)?)?.checked_cmp(capture)?;
        Some(if format.multiplier < 0 {
            order.reverse()
        } else {
            order
        })
    };
    let lower = |strict: bool| -> Option<i128> {
        let mut lo = i128::from(range.0);
        let mut hi = i128::from(range.1) + 1;
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            let order = compare(i64::try_from(mid).ok()?)?;
            if order == Ordering::Less || (strict && order == Ordering::Equal) {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        Some(lo)
    };
    let lo = lower(false)?;
    let hi = lower(true)?.checked_sub(1)?;
    if lo > hi || lo > i128::from(range.1) {
        return None;
    }
    Some((i64::try_from(lo).ok()?, i64::try_from(hi).ok()?))
}

pub fn intersect(a: Range, b: Range) -> Option<Range> {
    let out = (a.0.max(b.0), a.1.min(b.1));
    (out.0 <= out.1).then_some(out)
}

pub fn condition_ranges(c: &StatCondition, range: Range) -> Vec<Range> {
    let Some((lo, hi)) = intersect(
        range,
        (c.min.unwrap_or(i64::MIN), c.max.unwrap_or(i64::MAX)),
    ) else {
        return vec![];
    };
    match c.not {
        Some(n) if lo <= n && n <= hi => {
            let mut out = Vec::new();
            if lo < n {
                out.push((lo, n - 1));
            }
            if n < hi {
                out.push((n + 1, hi));
            }
            out
        }
        _ => vec![(lo, hi)],
    }
}

pub fn product(ranges: &[Vec<Range>]) -> Option<Vec<BoxRanges>> {
    let mut boxes = vec![vec![]];
    for choices in ranges {
        let mut next = Vec::new();
        for b in boxes {
            for &r in choices {
                let mut b = b.clone();
                b.push(r);
                next.push(b);
                if next.len() > MAX_BOXES {
                    return None;
                }
            }
        }
        boxes = next;
    }
    Some(boxes)
}

pub fn subtract(mut b: BoxRanges, cut: &[Range]) -> Vec<BoxRanges> {
    let Some(overlap) = b
        .iter()
        .zip(cut)
        .map(|(&a, &c)| intersect(a, c))
        .collect::<Option<Vec<_>>>()
    else {
        return vec![b];
    };
    let mut out = Vec::new();
    for (i, &(lo, hi)) in overlap.iter().enumerate() {
        if b[i].0 < lo {
            let mut piece = b.clone();
            piece[i].1 = lo - 1;
            out.push(piece);
            b[i].0 = lo;
        }
        if hi < b[i].1 {
            let mut piece = b.clone();
            piece[i].0 = hi + 1;
            out.push(piece);
            b[i].1 = hi;
        }
    }
    out
}

/// Checks whether the Cartesian product of `ranges` retains at least one raw
/// integer point after subtracting every earlier branch's condition region.
pub fn survives_earlier_branches(
    d: &StatDescriptor,
    branch: usize,
    ranges: &[Vec<Range>],
) -> Option<bool> {
    let mut boxes = product(ranges)?;
    for earlier in d.branches.iter().take(branch) {
        let cuts = product(
            &earlier
                .conditions
                .iter()
                .map(|c| condition_ranges(c, (i64::MIN, i64::MAX)))
                .collect::<Vec<_>>(),
        )?;
        for cut in cuts {
            boxes = boxes.into_iter().flat_map(|b| subtract(b, &cut)).collect();
            if boxes.len() > MAX_BOXES {
                return None;
            }
            if boxes.is_empty() {
                return Some(false);
            }
        }
    }
    Some(!boxes.is_empty())
}

/// Bind one already normalized numeric placeholder to a source-owned name.
/// This does not parse source CSD or infer a key from the name.
pub fn literal_template(template: &str, index: usize, literal: &str) -> Option<String> {
    if literal.trim().is_empty() || literal.contains(['{', '}']) {
        return None;
    }
    let mut rest = template;
    let mut out = String::new();
    while let Some((before, after)) = rest.split_once('{') {
        let (token, tail) = after.split_once('}')?;
        let (key, format) = token.split_once(':').unwrap_or((token, ""));
        let key = key.parse::<usize>().ok()?;
        out.push_str(before);
        if key == index {
            if !format.is_empty() {
                return None;
            }
            out.push_str(literal);
        } else {
            out.push('{');
            out.push_str(token);
            out.push('}');
        }
        rest = tail;
    }
    out.push_str(rest);
    Some(out)
}

/// Expands a descriptor branch's lookup placeholder (if any) into concrete
/// `(template, Some((member_index, raw_key)))` pairs using the stat ranges
/// present in `candidate_stats`. Branches without a lookup yield
/// `[(branch.template.clone(), None)]`.
pub fn expand_branch_templates<'a, I>(
    branch: &DescriptionBranch,
    member_stats: &[String],
    lookup_values: &BTreeMap<String, BTreeMap<i64, String>>,
    candidate_stats: impl FnOnce(usize) -> Option<I>,
) -> Vec<(String, Option<(usize, i64)>)>
where
    I: IntoIterator<Item = &'a [ModStat]>,
{
    let lookup = branch
        .lookups
        .iter()
        .enumerate()
        .find_map(|(i, l)| l.as_ref().map(|name| (i, name)));
    let Some((member, handler)) = lookup else {
        return vec![(branch.template.clone(), None)];
    };
    let Some(mapping) = lookup_values.get(handler) else {
        return Vec::new();
    };
    let Some(stats_iter) = candidate_stats(member) else {
        return Vec::new();
    };
    let mut keys = BTreeSet::new();
    for stats in stats_iter {
        if let Some(stat) = stats.iter().find(|s| s.stat_id == member_stats[member]) {
            if stat.min > stat.max {
                continue;
            }
            for (&key, _) in mapping.range(stat.min..=stat.max) {
                if condition_allows(&branch.conditions[member], key) {
                    keys.insert(key);
                }
            }
        }
    }
    keys.into_iter()
        .filter_map(|key| {
            literal_template(&branch.template, member, &mapping[&key])
                .map(|text| (text, Some((member, key))))
        })
        .collect()
}

/// Skeletonizes a line of text: replaces each numeric run
/// (`[+-]?\d+(\.\d+)?`) with `#`, capturing the values in order.
pub fn skeletonize(text: &str) -> (String, Vec<f64>) {
    let (skeleton, tokens) = tokenize(text);
    (
        skeleton,
        tokens.into_iter().filter_map(|s| s.parse().ok()).collect(),
    )
}

pub fn tokenize(text: &str) -> (String, Vec<&str>) {
    let mut skeleton = String::with_capacity(text.len());
    let mut captures = Vec::new();
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        let signed = (c == b'+' || c == b'-') && bytes.get(i + 1).is_some_and(u8::is_ascii_digit);
        if c.is_ascii_digit() || signed {
            let start = i;
            if signed {
                i += 1;
            }
            while bytes.get(i).is_some_and(u8::is_ascii_digit) {
                i += 1;
            }
            if bytes.get(i) == Some(&b'.') && bytes.get(i + 1).is_some_and(u8::is_ascii_digit) {
                i += 1;
                while bytes.get(i).is_some_and(u8::is_ascii_digit) {
                    i += 1;
                }
            }
            if text[start..i].parse::<f64>().is_ok() {
                captures.push(&text[start..i]);
                skeleton.push('#');
                continue;
            }
            // Parse failure: keep the original text (theoretically unreachable).
            skeleton.push_str(&text[start..i]);
            continue;
        }
        // Byte-by-byte advance: multi-byte UTF-8 not starting with a digit is copied wholesale.
        let ch_len = utf8_len(c);
        skeleton.push_str(&text[i..i + ch_len]);
        i += ch_len;
    }
    (skeleton, captures)
}

fn utf8_len(first_byte: u8) -> usize {
    match first_byte {
        b if b >= 0xF0 => 4,
        b if b >= 0xE0 => 3,
        b if b >= 0xC0 => 2,
        _ => 1,
    }
}

/// A single template (rendered at V=1, where the placeholder value is
/// always literal `1`) -> skeleton plus slots.
///
/// A numeric position whose value is 1 is treated as a capture slot (always
/// mapped to stat 0); every other numeric value is a template constant (e.g.
/// the 3 in `per 3 Red Support Gems`) that must match literally. Templates
/// with no numeric positions at all (boolean mods) are also collected.
pub fn single_template_slots(template: &str) -> Option<(String, Vec<Slot>)> {
    let (skeleton, values) = skeletonize(template);
    let mut slots = Vec::with_capacity(values.len());
    let mut has_value_slot = false;
    for v in values {
        if (v - 1.0).abs() < f64::EPSILON {
            slots.push(Slot::Value {
                index: 0,
                negated: false,
            });
            has_value_slot = true;
        } else {
            slots.push(Slot::Literal(v));
        }
    }
    // Has numeric positions but they're all constants -> no capture slot to anchor on, so give up on this template.
    if !slots.is_empty() && !has_value_slot {
        return None;
    }
    Some((skeleton, slots))
}

/// A compound template (`{0}`/`{1}` placeholders plus possible literal constants)
/// -> skeleton plus slots.
///
/// When `handle_negated` is `true`, a literal `-` immediately preceding `{k}`
/// is also absorbed into the numeric capture slot with `negated: true` (matching
/// `tokenize` consuming a leading sign into the capture).
pub fn compound_template_slots(
    template: &str,
    handle_negated: bool,
) -> Option<(String, Vec<Slot>)> {
    // First replace {k} (including the {k:...} format spec) with a
    // placeholder marker, then skeletonize the literal numbers.
    let mut rendered = String::with_capacity(template.len());
    let mut placeholder_order: Vec<(usize, bool)> = Vec::new();
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        let close = rest[open..].find('}')? + open;
        let inner = &rest[open + 1..close];
        let key = inner.split(':').next().unwrap_or(inner);
        let k: usize = key.parse().ok()?;
        // `tokenize` consumes a leading sign as part of a numeric capture.
        let text = &rest[..open];
        let (prefix, negated) = if handle_negated && let Some(stripped) = text.strip_suffix('-') {
            (stripped, true)
        } else if let Some(stripped) = text.strip_suffix('+') {
            (stripped, false)
        } else {
            (text, false)
        };
        rendered.push_str(prefix);
        rendered.push('\u{1}'); // placeholder sentinel (never appears in real game text)
        placeholder_order.push((k, negated));
        rest = &rest[close + 1..];
    }
    rendered.push_str(rest);

    let mut slots = Vec::new();
    let mut ph = placeholder_order.into_iter();
    let mut skeleton = String::with_capacity(rendered.len());
    // Both sentinels and literal numbers become `#`; slots are interleaved back in text order.
    for piece in split_keep_sentinel(&rendered) {
        match piece {
            Piece::Sentinel => {
                let (index, negated) = ph.next()?;
                slots.push(Slot::Value { index, negated });
                skeleton.push('#');
            }
            Piece::Text(t) => {
                let (skel, values) = skeletonize(t);
                skeleton.push_str(&skel);
                slots.extend(values.into_iter().map(Slot::Literal));
            }
        }
    }
    Some((skeleton, slots))
}

enum Piece<'a> {
    Sentinel,
    Text(&'a str),
}

fn split_keep_sentinel(s: &str) -> impl Iterator<Item = Piece<'_>> {
    s.split_inclusive('\u{1}').flat_map(|chunk| {
        if let Some(text) = chunk.strip_suffix('\u{1}') {
            vec![Piece::Text(text), Piece::Sentinel]
        } else {
            vec![Piece::Text(chunk)]
        }
    })
}

/// Binds raw string captures to `slots` using exact [`Decimal`] values.
pub fn bind_decimal_captures(
    stat_count: usize,
    slots: &[Slot],
    captures: &[&str],
) -> Option<Vec<Option<Decimal>>> {
    if captures.len() != slots.len() {
        return None;
    }
    let mut values = vec![None; stat_count];
    for (capture, slot) in captures.iter().zip(slots) {
        let capture = Decimal::parse(capture)?;
        match slot {
            Slot::Literal(v) => {
                if capture.checked_cmp(Decimal::parse(&v.to_string())?)? != Ordering::Equal {
                    return None;
                }
            }
            Slot::Value { index, negated } => {
                let capture = if *negated {
                    capture.checked_neg()?
                } else {
                    capture
                };
                let slot = values.get_mut(*index)?;
                if slot
                    .is_some_and(|prev: Decimal| prev.checked_cmp(capture) != Some(Ordering::Equal))
                {
                    return None;
                }
                *slot = Some(capture);
            }
        }
    }
    Some(values)
}

/// Binds parsed floating-point captures to `slots`: constant positions must
/// match exactly; a capture position reused multiple times must agree each
/// time. Returns `values[k]` = the k-th stat's line value (a boolean template
/// returns an all-`None` binding).
pub fn bind_float_captures(
    stat_count: usize,
    slots: &[Slot],
    captures: &[f64],
) -> Option<Vec<Option<f64>>> {
    if captures.len() != slots.len() {
        return None;
    }
    let mut values: Vec<Option<f64>> = vec![None; stat_count];
    for (&cap, slot) in captures.iter().zip(slots) {
        match slot {
            Slot::Literal(v) => {
                if (cap - v).abs() > 1e-9 {
                    return None;
                }
            }
            Slot::Value { index, negated } => {
                let cap = if *negated { -cap } else { cap };
                match values.get(*index) {
                    Some(None) => values[*index] = Some(cap),
                    Some(Some(prev)) if (prev - cap).abs() < 1e-9 => {}
                    _ => return None,
                }
            }
        }
    }
    Some(values)
}

/// Parses string captures as `f64` and binds them to `slots`.
pub fn bind_float_str_captures(
    stat_count: usize,
    slots: &[Slot],
    captures: &[&str],
) -> Option<Vec<Option<f64>>> {
    if captures.len() != slots.len() {
        return None;
    }
    let parsed = captures
        .iter()
        .map(|c| c.parse::<f64>().ok())
        .collect::<Option<Vec<_>>>()?;
    bind_float_captures(stat_count, slots, &parsed)
}

/// Mirrors PoB2 `Item:GetModSpawnWeight` semantics: takes the first weight
/// entry whose tag matches a base tag, in order; `default` always matches as a fallback.
pub fn spawn_weight_positive(weights: &[SpawnWeight], base_tags: &BTreeSet<&str>) -> bool {
    for w in weights {
        if w.tag == "default" || base_tags.contains(w.tag.as_str()) {
            return w.weight > 0;
        }
    }
    false
}
