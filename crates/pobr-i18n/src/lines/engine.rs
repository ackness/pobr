//! The template matcher: translates a line written in one language's mod-line
//! templates into the paired template of another.
//!
//! Data = template pairs (`src` -> `en`, e.g. a locale's `stat_lines.json`
//! with either side as the source) plus a whole-name table. Pipeline: the
//! line's skeleton bucket locates candidate templates -> segment-by-segment
//! literal matching extracts the values -> the values are substituted into
//! the paired template. Nothing here knows a language: which side is the
//! locale, and which names apply, is chosen by [`super::LineParser`] /
//! [`super::LineRenderer`].
//!
//! Matching avoids regex: a template is parsed into a segment sequence of
//! "literal / `{N}`, `{N:+d}` placeholder", scanned in order; captured
//! values must be purely numeric-shaped (`[0-9+.-]`), to guard against
//! false matches from skeleton collisions. A display translator also takes a
//! roll range (`(1-2)`, `+(1.5-2)`) wherever it takes a number (see
//! [`LineTranslator::accept_range_values`]).
//!
//! A template may span several lines (`"A\nB"`: one stat description the
//! game writes on two lines). A text matches only templates with as many
//! lines as it has, and the whitespace around each line break does not count
//! (a description writes `"...a total of\n 2000 Mana"`, item text writes the
//! second line trimmed). Joining adjacent input lines to find such a template
//! is the caller's part ([`super::translate_runs`]).

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use pobr_data::catalog::{StatLineTemplate, TextOrigin};

/// Longest line [`LineTranslator`] tries to match. The longest real template
/// is under 400 bytes; this leaves room for captured names and joined
/// multi-line descriptions while bounding the matcher's work.
const MAX_LINE_BYTES: usize = 4096;

/// A template segment.
#[derive(Debug, Clone)]
enum Segment {
    Literal(String),
    /// A placeholder's numeric index (`{0}` / `{0:+d}` -> 0).
    Placeholder {
        index: usize,
        signed: bool,
        formatted: bool,
    },
}

/// A literal plus immediately before a signed placeholder belongs to its sign.
fn plus_before_signed_slot(segments: &[Segment], slot: usize) -> bool {
    slot > 0
        && matches!(
            segments.get(slot),
            Some(Segment::Placeholder { signed: true, .. })
        )
        && matches!(&segments[slot - 1], Segment::Literal(lit) if lit.ends_with('+'))
}

/// Parses template text into a segment sequence; returns `None` for
/// malformed placeholder syntax (the whole line is discarded).
fn parse_template(text: &str) -> Option<Vec<Segment>> {
    let mut segments = Vec::new();
    let mut literal = String::new();
    let mut auto_index = 0usize;
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'{' {
            let end = text[i..].find('}')? + i;
            let inner = &text[i + 1..end];
            // `{0}` / `{0:+d}`: the numeric index precedes the colon;
            // `{:+d}` (no index, which exists in the upstream dictionary) is
            // numbered automatically in the order placeholders appear.
            let (index_part, format) = inner
                .split_once(':')
                .map_or((inner, None), |(i, f)| (i, Some(f)));
            let index: usize = if index_part.is_empty() {
                auto_index
            } else {
                index_part.parse().ok()?
            };
            auto_index += 1;
            if !literal.is_empty() {
                segments.push(Segment::Literal(std::mem::take(&mut literal)));
            }
            segments.push(Segment::Placeholder {
                index,
                signed: format == Some("+d"),
                formatted: format.is_some(),
            });
            i = end + 1;
        } else {
            let ch = text[i..].chars().next()?;
            literal.push(ch);
            i += ch.len_utf8();
        }
    }
    if !literal.is_empty() {
        segments.push(Segment::Literal(literal));
    }
    Some(segments)
}

/// The skeleton: strips numeric-shaped characters and whitespace (the
/// template side also strips placeholders), used as the candidate-bucket
/// key. Digits within literals (e.g. "per 15 Evasion") are stripped by the
/// same rule on both the input and template sides, so alignment still
/// holds. ASCII is uniformly lowercased: the upstream dictionary's English
/// templates have case variants (`increased damage`), and the English ->
/// locale display direction aligns by a lowercased skeleton bucket;
/// non-ASCII characters are unaffected.
fn skeleton(text: &str) -> String {
    text.chars()
        .filter(|c| {
            !c.is_ascii_digit() && !matches!(c, '+' | '-' | '.' | ',') && !c.is_whitespace()
        })
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

fn template_skeleton(segments: &[Segment]) -> String {
    let mut out = String::new();
    for seg in segments {
        if let Segment::Literal(lit) = seg {
            out.push_str(&skeleton(lit));
        }
    }
    out
}

/// Whether a captured value is valid: optional leading `+`/`-`, ASCII digits
/// with at most one decimal point, and at least one ASCII digit.
fn is_numeric_capture(value: &str) -> bool {
    let trimmed = value.trim();
    let unsigned = trimmed.trim_prefix(['+', '-']);
    let mut has_digit = false;
    let mut dots = 0usize;
    for byte in unsigned.bytes() {
        if byte.is_ascii_digit() {
            has_digit = true;
        } else if byte == b'.' {
            dots += 1;
            if dots > 1 {
                return false;
            }
        } else {
            return false;
        }
    }
    has_digit
}

/// The byte length of a number at the start of `text` (`-`? digits, then
/// `.` digits optionally); 0 when it does not start with one.
fn number_len(text: &str) -> usize {
    let bytes = text.as_bytes();
    let mut i = usize::from(bytes.first() == Some(&b'-'));
    let digits = |i: usize| bytes[i..].iter().take_while(|b| b.is_ascii_digit()).count();
    let whole = digits(i);
    if whole == 0 {
        return 0;
    }
    i += whole;
    if bytes.get(i) == Some(&b'.') {
        let fraction = digits(i + 1);
        if fraction > 0 {
            i += 1 + fraction;
        }
    }
    i
}

/// The byte length of a roll range at the start of `text`, the way item text
/// writes one: `(low-high)` with two numbers, either of them negative or
/// decimal (`(1-2)`, `(-10-10)`, `(0.5-1.5)`); `None` when it does not start
/// with one.
fn range_len(text: &str) -> Option<usize> {
    let rest = text.strip_prefix('(')?;
    let low = number_len(rest);
    let rest = rest[low..].strip_prefix('-').filter(|_| low > 0)?;
    let high = number_len(rest);
    (high > 0 && rest[high..].starts_with(')')).then_some(1 + low + 1 + high + 1)
}

/// Whether a captured value is one roll range, signed or not (`(1-2)`,
/// `+(1-2)`, `-(10-5)`): the value a range display holds where the rolled
/// line holds a number.
fn is_range_capture(value: &str) -> bool {
    let value = value.trim();
    let unsigned = value.trim_prefix(['+', '-']);
    range_len(unsigned) == Some(unsigned.len())
}

/// `text` without the parentheses of its roll ranges (`grant (1-2)% more`
/// -> `grant 1-2% more`), so that its skeleton is the rolled line's; `None`
/// when it holds no range.
fn without_range_parentheses(text: &str) -> Option<String> {
    if !text.contains('(') {
        return None;
    }
    let mut out = String::with_capacity(text.len());
    let mut found = false;
    let mut rest = text;
    while let Some(open) = rest.find('(') {
        out.push_str(&rest[..open]);
        rest = &rest[open..];
        match range_len(rest) {
            Some(len) => {
                out.push_str(&rest[1..len - 1]);
                rest = &rest[len..];
                found = true;
            }
            None => {
                out.push('(');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    found.then_some(out)
}

/// Whether a character belongs to a script where one character carries about
/// a word: CJK ideographs (Unified, Extension A), kana and Hangul syllables.
fn is_dense_script(c: char) -> bool {
    ('\u{4E00}'..='\u{9FFF}').contains(&c)
        || ('\u{3400}'..='\u{4DBF}').contains(&c)
        || ('\u{3040}'..='\u{30FF}').contains(&c)
        || ('\u{AC00}'..='\u{D7AF}').contains(&c)
}

/// Whether a literal anchor is "strong enough" — only a strong anchor may
/// gate a string-capture fallback match.
/// Rule: skeleton has >=3 characters, or has >=2 characters one of which is
/// from a dense script (a single ideograph carries a lot of information, e.g. "配置").
fn is_strong_anchor(skel: &str) -> bool {
    let n = skel.chars().count();
    n >= 3 || (n >= 2 && skel.chars().any(is_dense_script))
}

/// Which captured values a match accepts besides numeric-shaped ones.
#[derive(Debug, Clone, Copy)]
struct Captures {
    /// Non-empty strings without newlines (for string-placeholder templates
    /// like "Allocates {0}").
    strings: bool,
    /// One roll range (see [`is_range_capture`]).
    ranges: bool,
}

impl Captures {
    fn accepts_numeric(self, value: &str) -> bool {
        is_numeric_capture(value) || (self.ranges && is_range_capture(value))
    }
}

/// Validates a captured text span: numeric-shaped values are always
/// accepted, the others as `captures` allows. Returns the normalized
/// captured value.
fn accept_capture(capture: &str, captures: Captures) -> Option<String> {
    if captures.accepts_numeric(capture) {
        return Some(capture.trim().to_string());
    }
    if captures.strings {
        let trimmed = capture.trim();
        if !trimmed.is_empty() && !trimmed.contains('\n') {
            return Some(trimmed.to_string());
        }
    }
    None
}

/// Template text without its `{...}` placeholders (format specs such as
/// `{0:+d}` hold letters that are not text).
fn strip_placeholders(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut depth = 0usize;
    for c in text.chars() {
        match c {
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    out
}

/// Text with the whitespace around each line break removed (so `\r\n`
/// reads as `\n`); single-line text is returned as given.
pub(super) fn normalize_line_breaks(text: &str) -> Cow<'_, str> {
    if !text.contains('\n') {
        return Cow::Borrowed(text);
    }
    Cow::Owned(
        text.split('\n')
            .map(str::trim)
            .collect::<Vec<_>>()
            .join("\n"),
    )
}

/// The number of lines in `text`.
pub(super) fn line_count(text: &str) -> usize {
    text.matches('\n').count() + 1
}

/// A set of letters, ASCII lowercased: a bitmap over the Basic Multilingual
/// Plane (one bit per letter, cheap to build from tens of thousands of
/// template literals) and a sorted set above it.
#[derive(Debug, Clone, Default)]
struct LetterSet {
    bmp: Vec<u64>,
    other: std::collections::BTreeSet<char>,
}

impl LetterSet {
    fn insert_letters(&mut self, text: &str) {
        for c in text.chars() {
            if c.is_alphabetic() {
                self.insert(c.to_ascii_lowercase());
            }
        }
    }

    fn insert(&mut self, c: char) {
        let i = c as usize;
        if i < 0x10000 {
            if self.bmp.is_empty() {
                self.bmp = vec![0; 0x10000 / 64];
            }
            self.bmp[i / 64] |= 1 << (i % 64);
        } else {
            self.other.insert(c);
        }
    }

    fn contains(&self, c: char) -> bool {
        let c = c.to_ascii_lowercase();
        let i = c as usize;
        if i < 0x10000 {
            self.bmp
                .get(i / 64)
                .is_some_and(|word| word & (1 << (i % 64)) != 0)
        } else {
            self.other.contains(&c)
        }
    }

    /// The letters in `self` and not in `other`.
    fn difference(&self, other: &LetterSet) -> LetterSet {
        let bmp = self
            .bmp
            .iter()
            .enumerate()
            .map(|(i, word)| word & !other.bmp.get(i).copied().unwrap_or(0))
            .collect();
        LetterSet {
            bmp,
            other: self.other.difference(&other.other).copied().collect(),
        }
    }
}

/// A single compiled template pair.
#[derive(Debug, Clone)]
struct CompiledTemplate {
    src_segments: Vec<Segment>,
    en: String,
    /// The source template's line count: a text matches only templates with
    /// as many lines as it has.
    lines: usize,
    /// Who wrote the pair when it is not official (see [`TextOrigin`]).
    origin: Option<TextOrigin>,
}

/// Target-side indices compiled on demand for intra-line mixed-language input
/// parsing (`LineParser`): validates target-language captures inside a
/// source-language template (e.g. `配置 Arcane Focus`, `羁绊：+60 to maximum Life`)
/// and parses target-language templates holding source-language captures
/// (e.g. `Allocates 秘术专注`, `Bonded: +60 生命上限`).
#[derive(Debug, Clone)]
struct MixedTargetIndex {
    /// Exact known target names from `base_names.values()`.
    exact_names: HashSet<String>,
    /// ASCII-lowercased target name -> unique canonical spelling (`None` on collision).
    ci_names: HashMap<String, Option<String>>,
    /// Compiled target-side segments + line count, aligned with `LineTranslator::templates`.
    en_segments: Vec<Option<(Vec<Segment>, usize)>>,
    /// Target-side skeleton -> template indices for strict numeric-template validation.
    numeric_buckets: HashMap<String, Vec<usize>>,
    anchors: StringAnchors,
    multiline_anchors: StringAnchors,
    /// Maximum line count of any target-side template.
    max_lines: usize,
    /// First-line skeleton -> max target-side span.
    first_lines: HashMap<String, usize>,
    /// Open first-line anchors for multi-line target-side string templates.
    open_first_lines: Vec<OpenFirstLine>,
}

#[derive(Debug, Clone)]
struct OpenFirstLine {
    head: String,
    mid: String,
    tail: String,
    lines: usize,
}

impl OpenFirstLine {
    fn matches(&self, skel: &str) -> bool {
        skel.len() >= self.head.len() + self.tail.len()
            && skel.starts_with(self.head.as_str())
            && skel.ends_with(self.tail.as_str())
            && (self.mid.is_empty()
                || skel[self.head.len()..skel.len() - self.tail.len()].contains(self.mid.as_str()))
    }
}

/// Extracts non-empty skeleton anchors `(head, mid, tail)` for a multi-line
/// template's first line. Returns `None` when the first line has no non-empty
/// literal skeleton anywhere, preventing a wildcard entry that matches every line.
fn open_first_line_key(first: &[Segment]) -> Option<(String, String, String)> {
    let literal_skeleton = |segment: Option<&Segment>| match segment {
        Some(Segment::Literal(lit)) => skeleton(lit),
        _ => String::new(),
    };
    let head = literal_skeleton(first.first());
    let tail = literal_skeleton(first.last());
    let mid = if first.len() >= 3 {
        first[1..first.len() - 1]
            .iter()
            .filter_map(|seg| match seg {
                Segment::Literal(lit) => {
                    let s = skeleton(lit);
                    (!s.is_empty()).then_some(s)
                }
                Segment::Placeholder { .. } => None,
            })
            .max_by(|a, b| a.len().cmp(&b.len()).then_with(|| a.cmp(b)))
            .unwrap_or_default()
    } else {
        String::new()
    };
    if head.is_empty() && mid.is_empty() && tail.is_empty() {
        None
    } else {
        Some((head, mid, tail))
    }
}

/// Look up exact anchors at the byte lengths present in this dictionary. `get` skips
/// lengths which would split a Unicode code point in the input.
#[derive(Debug, Clone, Default)]
struct AnchorIndex {
    lengths: BTreeSet<usize>,
    templates: HashMap<String, Vec<usize>>,
}

impl AnchorIndex {
    fn insert(&mut self, segment: Option<&Segment>, index: usize) -> bool {
        let Some(Segment::Literal(literal)) = segment else {
            return false;
        };
        let key = skeleton(literal);
        if !is_strong_anchor(&key) {
            return false;
        }
        self.lengths.insert(key.len());
        self.templates.entry(key).or_default().push(index);
        true
    }
}

#[derive(Debug, Clone, Default)]
struct StringAnchors {
    prefix: AnchorIndex,
    suffix: AnchorIndex,
}

impl StringAnchors {
    fn insert(&mut self, segments: &[Segment], index: usize) -> bool {
        let prefix = self.prefix.insert(segments.first(), index);
        let suffix = self.suffix.insert(segments.last(), index);
        prefix || suffix
    }

    fn candidates(&self, line: &str, templates: &[CompiledTemplate]) -> Vec<usize> {
        let mut strongest = HashMap::<usize, usize>::new();
        for (index, suffix) in [(&self.prefix, false), (&self.suffix, true)] {
            for &len in index.lengths.range(..=line.len()) {
                let key = if suffix {
                    line.get(line.len() - len..)
                } else {
                    line.get(..len)
                };
                if let Some(key) = key
                    && let Some(matches) = index.templates.get(key)
                {
                    let strength = key.chars().count();
                    for &i in matches {
                        let best = strongest.entry(i).or_default();
                        *best = (*best).max(strength);
                    }
                }
            }
        }
        // Official before supplement, then strongest anchor and original template order.
        let mut ordered: Vec<_> = strongest.into_iter().collect();
        ordered.sort_unstable_by_key(|&(i, strength)| {
            (
                templates[i].origin.is_some(),
                std::cmp::Reverse(strength),
                i,
            )
        });
        ordered.into_iter().map(|(i, _)| i).collect()
    }
}

/// A one-direction line translator over a set of template pairs.
#[derive(Debug, Clone)]
pub struct LineTranslator {
    /// All compiled templates (`buckets`/`*_index` store index references,
    /// avoiding duplicate memory from cloning).
    templates: Vec<CompiledTemplate>,
    /// Skeleton -> candidate template indices (multiple candidates sharing
    /// a skeleton are matched exactly one by one; the primary channel for numeric templates).
    buckets: HashMap<String, Vec<usize>>,
    anchors: StringAnchors,
    multiline_anchors: StringAnchors,
    /// The most lines any source template has (1 when none spans lines).
    max_lines: usize,
    /// Skeleton of a multi-line template's first line -> the most lines a
    /// template beginning with it has (see [`Self::span_from`]).
    first_lines: HashMap<String, usize>,
    /// The first lines a string capture can fill, so that their skeleton is
    /// not fixed: non-empty literal skeleton anchors (prefix, longest interior
    /// literal, suffix) and the most lines a template beginning with one has; sorted.
    open_first_lines: Vec<OpenFirstLine>,
    /// Localized base name -> canonical English name (a direct translation
    /// for an item text's base-type line).
    base_names: HashMap<String, String>,
    /// The affix-name direct-translation table (for magic item name
    /// composition; only injected for the English -> locale display direction, empty by default).
    affix_names: HashMap<String, String>,
    /// The RARE random-name word table (prefix word/suffix word ->
    /// localized word; only injected for the English -> locale display direction).
    rare_words: HashMap<String, String>,
    /// Letters the source side's literals and names use and the target
    /// side's never do (for a CJK locale: its ideographs; for a Latin-script
    /// locale: its accented letters, if any). Punctuation and symbols never
    /// count: English flavour text uses curly quotes and dashes too.
    source_only_letters: LetterSet,
    /// Whether the source side is written in the target side's script, so a
    /// line can be the source's without any letter of its own (see
    /// [`Self::enable_source_detection`]).
    shares_target_script: bool,
    /// Skeletons of the target-side templates (only for a shared script).
    target_skeletons: HashSet<String>,
    /// Target-side whole names (only for a shared script).
    target_names: HashSet<String>,
    /// Whether a string capture holding letters must translate (see
    /// [`Self::require_translated_captures`]).
    translated_captures_only: bool,
    /// Whether a roll range fills a numeric slot (see
    /// [`Self::accept_range_values`]).
    range_values: bool,
    /// Optional target-side index for intra-line mixed-language input parsing.
    mixed: Option<MixedTargetIndex>,
}

impl LineTranslator {
    /// Compiles `templates` (a whole fallback chain, in chain order). Every
    /// official pair (no `origin`) ranks before every supplement, each group
    /// keeping its order: wherever pairs tie (same skeleton, same anchor),
    /// the official one wins, however the file sorts them.
    pub fn new(templates: &[StatLineTemplate], base_names: HashMap<String, String>) -> Self {
        let templates = templates
            .iter()
            .filter(|pair| pair.origin.is_none())
            .chain(templates.iter().filter(|pair| pair.origin.is_some()));
        let mut compiled: Vec<CompiledTemplate> = Vec::new();
        let mut buckets: HashMap<String, Vec<usize>> = HashMap::new();
        let mut anchors = StringAnchors::default();
        let mut multiline_anchors = StringAnchors::default();
        let mut max_lines = 1;
        let mut first_lines: HashMap<String, usize> = HashMap::new();
        let mut open_first_lines: BTreeMap<(String, String, String), usize> = BTreeMap::new();
        for pair in templates {
            let src = normalize_line_breaks(&pair.src);
            let Some(src_segments) = parse_template(&src) else {
                continue;
            };
            let lines = line_count(&src);
            max_lines = max_lines.max(lines);
            let idx = compiled.len();
            buckets
                .entry(template_skeleton(&src_segments))
                .or_default()
                .push(idx);
            // Only templates that have a placeholder AND a strong enough
            // first/last literal anchor enter the anchor index — the
            // fallback channel gates string capture on strong anchors to suppress false matches.
            let has_placeholder = src_segments
                .iter()
                .any(|s| matches!(s, Segment::Placeholder { .. }));
            let index = if lines > 1 {
                &mut multiline_anchors
            } else {
                &mut anchors
            };
            let anchored = has_placeholder
                && !src_segments.iter().any(|s| {
                    matches!(
                        s,
                        Segment::Placeholder {
                            formatted: true,
                            ..
                        }
                    )
                })
                && index.insert(&src_segments, idx);
            if lines > 1
                && let Some(first) = src.split('\n').next().and_then(parse_template)
            {
                let most = first_lines.entry(template_skeleton(&first)).or_default();
                *most = (*most).max(lines);
                if anchored
                    && first
                        .iter()
                        .any(|s| matches!(s, Segment::Placeholder { .. }))
                    && let Some(key) = open_first_line_key(&first)
                {
                    let most = open_first_lines.entry(key).or_default();
                    *most = (*most).max(lines);
                }
            }
            compiled.push(CompiledTemplate {
                src_segments,
                en: normalize_line_breaks(&pair.en).into_owned(),
                lines,
                origin: pair.origin,
            });
        }
        Self {
            templates: compiled,
            buckets,
            anchors,
            multiline_anchors,
            max_lines,
            first_lines,
            open_first_lines: open_first_lines
                .into_iter()
                .map(|((head, mid, tail), lines)| OpenFirstLine {
                    head,
                    mid,
                    tail,
                    lines,
                })
                .collect(),
            base_names,
            affix_names: HashMap::new(),
            rare_words: HashMap::new(),
            source_only_letters: LetterSet::default(),
            shares_target_script: false,
            target_skeletons: HashSet::new(),
            target_names: HashSet::new(),
            translated_captures_only: false,
            range_values: false,
            mixed: None,
        }
    }

    /// Compiles target-side indices for intra-line mixed-language input
    /// matching (enabled only on `LineParser`, never on display renderers).
    ///
    /// Allows two verified mixed-language patterns:
    /// 1. Source-language template embedding a known target-language name or a
    ///    complete target-language numeric modifier (e.g. `配置 Arcane Focus`,
    ///    `羁绊：+60 to maximum Life`).
    /// 2. Target-language string-placeholder template embedding a translatable
    ///    source-language name or numeric modifier (e.g. `Allocates 秘术专注`,
    ///    `Bonded: +60 生命上限`).
    pub fn enable_mixed_target_matching(&mut self) {
        let mut exact_names: HashSet<String> = HashSet::new();
        let mut ci_names: HashMap<String, Option<String>> = HashMap::new();
        for target_name in self.base_names.values() {
            exact_names.insert(target_name.clone());
            let lower = target_name.to_ascii_lowercase();
            ci_names
                .entry(lower)
                .and_modify(|slot| {
                    if slot.as_deref() != Some(target_name.as_str()) {
                        *slot = None;
                    }
                })
                .or_insert_with(|| Some(target_name.clone()));
        }

        let mut en_segments = Vec::with_capacity(self.templates.len());
        let mut numeric_buckets: HashMap<String, Vec<usize>> = HashMap::new();
        let mut anchors = StringAnchors::default();
        let mut multiline_anchors = StringAnchors::default();
        let mut max_lines = 1usize;
        let mut first_lines: HashMap<String, usize> = HashMap::new();
        let mut open_first_lines: BTreeMap<(String, String, String), usize> = BTreeMap::new();

        for (idx, template) in self.templates.iter().enumerate() {
            let Some(segments) = parse_template(&template.en) else {
                en_segments.push(None);
                continue;
            };
            let lines = line_count(&template.en);
            max_lines = max_lines.max(lines);
            numeric_buckets
                .entry(template_skeleton(&segments))
                .or_default()
                .push(idx);

            let index = if lines > 1 {
                &mut multiline_anchors
            } else {
                &mut anchors
            };
            let anchored = segments.iter().any(|s| {
                matches!(
                    s,
                    Segment::Placeholder {
                        formatted: false,
                        ..
                    }
                )
            }) && index.insert(&segments, idx);
            if lines > 1
                && anchored
                && let Some(first) = template.en.split('\n').next().and_then(parse_template)
            {
                let most = first_lines.entry(template_skeleton(&first)).or_default();
                *most = (*most).max(lines);
                if first
                    .iter()
                    .any(|s| matches!(s, Segment::Placeholder { .. }))
                    && let Some(key) = open_first_line_key(&first)
                {
                    let most = open_first_lines.entry(key).or_default();
                    *most = (*most).max(lines);
                }
            }
            en_segments.push(Some((segments, lines)));
        }

        self.mixed = Some(MixedTargetIndex {
            exact_names,
            ci_names,
            en_segments,
            numeric_buckets,
            anchors,
            multiline_anchors,
            max_lines,
            first_lines,
            open_first_lines: open_first_lines
                .into_iter()
                .map(|((head, mid, tail), lines)| OpenFirstLine {
                    head,
                    mid,
                    tail,
                    lines,
                })
                .collect(),
        });
    }

    /// Validates whether `line` is a complete target-language numeric modifier
    /// matching a known template, returning its canonical target form.
    pub fn matches_target_numeric(&self, line: &str) -> Option<String> {
        let mixed = self.mixed.as_ref()?;
        let trimmed = line.trim();
        let skel = skeleton(trimmed);
        let lines = line_count(trimmed);
        self.match_target_numeric_with(mixed, trimmed, &skel, lines)
    }

    fn match_target_numeric_with(
        &self,
        mixed: &MixedTargetIndex,
        text: &str,
        skel: &str,
        lines: usize,
    ) -> Option<String> {
        let candidates = mixed.numeric_buckets.get(skel)?;
        candidates.iter().find_map(|&i| {
            let (segments, en_lines) = mixed.en_segments[i].as_ref()?;
            if *en_lines != lines {
                return None;
            }
            let values = match_segments(text, segments, self.numeric_captures())?;
            Some(render_en(&self.templates[i].en, &values))
        })
    }

    /// Validates a non-numeric capture that is already written in the target
    /// language: accepts only a unique dictionary name or a complete
    /// target-language numeric modifier line.
    fn validate_target_capture(&self, value: &str) -> Option<String> {
        let mixed = self.mixed.as_ref()?;
        let trimmed = value.trim();
        if trimmed.is_empty() {
            return None;
        }
        if mixed.exact_names.contains(trimmed) {
            return Some(trimmed.to_string());
        }
        if let Some(Some(canonical)) = mixed.ci_names.get(&trimmed.to_ascii_lowercase()) {
            return Some(canonical.clone());
        }
        let skel = skeleton(trimmed);
        self.match_target_numeric_with(mixed, trimmed, &skel, 1)
    }

    /// Makes a string capture that holds a letter count only when it
    /// translates itself (a whole name, or a line of its own), so no
    /// source-language word reaches the output. Without it, a template
    /// whose value slot sits at the line's edge (`{0}% less Damage over
    /// Time`, `Has {0} Sockets`) also matches a longer line around it and
    /// carries that line's untranslated words inside its value (`Take 30% less
    /// Damage over time` -> `持续性伤害总降 Take 30%`). A capture without
    /// letters (a roll range such as `(1-20)`) is kept as it is. Both parser
    /// and renderer ask for this: an untranslated line keeps its source text
    /// whole, so a partial match never changes its meaning.
    pub fn require_translated_captures(&mut self) {
        self.translated_captures_only = true;
    }

    /// Lets a roll range fill any slot a number fills, so a range display
    /// (`+(1-2) to Level of all Minion Skills`, as the unique-item catalog
    /// writes it) matches the template its rolled line (`+2 to ...`) does,
    /// at the top level and in a captured line (`... also grant (1-2)%
    /// increased ...`). The range is kept as written, sign included, exactly
    /// as a rolled number is: a `{0:+d}` slot holds the line's own `+`, so
    /// the translation shows `+(1-2)` once. The display direction asks for
    /// this; input text holds rolled values.
    pub fn accept_range_values(&mut self) {
        self.range_values = true;
    }

    /// The captured values a numeric match accepts.
    fn numeric_captures(&self) -> Captures {
        Captures {
            strings: false,
            ranges: self.range_values,
        }
    }

    /// The first template in the skeleton bucket `skel` that `text` (of
    /// `lines` lines) matches with numeric captures, rendered, with its
    /// origin. With [`Self::accept_range_values`], a text holding a roll
    /// range also tries the bucket of its skeleton without the range's
    /// parentheses (the rolled line's). Official templates of both buckets
    /// come before any supplement, as within one bucket; each group tries
    /// the bucket as written first. A literal plus before a signed slot
    /// also permits that slot's rendered range to round-trip through input.
    fn translate_numeric(
        &self,
        text: &str,
        skel: &str,
        lines: usize,
    ) -> Option<(String, Option<TextOrigin>)> {
        let in_bucket = |skel: &str, official: bool, range_lookup: bool| {
            self.buckets.get(skel)?.iter().find_map(|&i| {
                let candidate = &self.templates[i];
                if candidate.lines != lines || candidate.origin.is_none() != official {
                    return None;
                }
                if range_lookup
                    && !self.range_values
                    && !(1..candidate.src_segments.len())
                        .any(|slot| plus_before_signed_slot(&candidate.src_segments, slot))
                {
                    return None;
                }
                let values =
                    match_segments(text, &candidate.src_segments, self.numeric_captures())?;
                Some((render_en(&candidate.en, &values), candidate.origin))
            })
        };
        let rolled = without_range_parentheses(text).map(|rolled| skeleton(&rolled));
        [true, false].into_iter().find_map(|official| {
            in_bucket(skel, official, false)
                .or_else(|| in_bucket(rolled.as_deref()?, official, true))
        })
    }

    /// Prepares [`Self::is_source_text`] (an input-direction translator
    /// needs it; a display one does not). `shares_target_script` declares
    /// that the source side is written in the target side's script (a
    /// Latin-script locale against English): a line is then also the
    /// source's when it is spelled like a source template or name and
    /// unlike every target one.
    pub fn enable_source_detection(&mut self, shares_target_script: bool) {
        let mut source = LetterSet::default();
        let mut target = LetterSet::default();
        for template in &self.templates {
            for segment in &template.src_segments {
                if let Segment::Literal(lit) = segment {
                    source.insert_letters(lit);
                }
            }
            target.insert_letters(&strip_placeholders(&template.en));
        }
        for (source_name, target_name) in &self.base_names {
            source.insert_letters(source_name);
            target.insert_letters(target_name);
        }
        self.source_only_letters = source.difference(&target);
        self.shares_target_script = shares_target_script;
        if shares_target_script {
            self.target_skeletons = self
                .templates
                .iter()
                .filter_map(|t| parse_template(&t.en))
                .map(|segments| template_skeleton(&segments))
                .collect();
            self.target_names = self.base_names.values().cloned().collect();
        }
    }

    /// Whether `line` reads as source-side text, decided by the template
    /// data rather than by a fixed character set: it uses a letter only the
    /// source side uses, or (for a source sharing the target's script) it is
    /// spelled like a source template or name and unlike every target
    /// template and name. A target-side line is never rewritten by an input pass.
    pub fn is_source_text(&self, line: &str) -> bool {
        let line = line.trim();
        if line.chars().any(|c| self.source_only_letters.contains(c)) {
            return true;
        }
        if !self.shares_target_script {
            return false;
        }
        let skel = skeleton(line);
        (self.buckets.contains_key(&skel) || self.base_names.contains_key(line))
            && !self.target_skeletons.contains(&skel)
            && !self.target_names.contains(line)
    }

    /// Injects the affix-name direct-translation table (enables magic item
    /// name composition for the English -> locale display direction).
    pub fn set_affix_names(&mut self, affix_names: HashMap<String, String>) {
        self.affix_names = affix_names;
    }

    /// Injects the RARE random-name word table (enables two-word
    /// composition for the English -> locale display direction).
    pub fn set_rare_words(&mut self, rare_words: HashMap<String, String>) {
        self.rare_words = rare_words;
    }

    /// The most lines a template whose first line `line` could be spans; 1
    /// when no multi-line template can begin with it (or `line` itself holds
    /// a line break). Joining adjacent lines from `line` on is worth trying
    /// only up to this many, so text with no multi-line description costs
    /// one lookup per line (two for a line holding a roll range, whose
    /// rolled skeleton is looked up too).
    pub fn span_from(&self, line: &str) -> usize {
        let line = line.trim();
        let max_lines = self
            .mixed
            .as_ref()
            .map_or(self.max_lines, |mixed| self.max_lines.max(mixed.max_lines));
        if max_lines == 1 || line.contains('\n') {
            return 1;
        }
        // Numeric values and whitespace leave no trace in a skeleton, so a
        // first line filled with numbers has its template's skeleton.
        let skel = skeleton(line);
        let mut span = self.first_lines.get(&skel).copied().unwrap_or(1);
        if self.range_values
            && let Some(rolled) = without_range_parentheses(line)
            && let Some(&most) = self.first_lines.get(&skeleton(&rolled))
        {
            span = span.max(most);
        }
        for entry in &self.open_first_lines {
            if entry.lines > span && entry.matches(&skel) {
                span = entry.lines;
            }
        }
        if let Some(mixed) = &self.mixed {
            if let Some(&most) = mixed.first_lines.get(&skel) {
                span = span.max(most);
            }
            for entry in &mixed.open_first_lines {
                if entry.lines > span && entry.matches(&skel) {
                    span = entry.lines;
                }
            }
        }
        span
    }

    /// Attempts to translate a line: base-name direct translation first,
    /// then exact numeric-template matching, then string-placeholder
    /// template fallback; returns `None` if unrecognized.
    ///
    /// A text spanning several lines matches only a template with as many
    /// lines (its translation spans the paired template's lines, which may
    /// be a different number); names never span lines.
    pub fn translate_line(&self, line: &str) -> Option<String> {
        self.translate_line_with_origin(line).map(|(text, _)| text)
    }

    /// [`Self::translate_line`] with the origin of the template pairs the
    /// translation used (`None` when all are official, and for names; see
    /// [`TextOrigin::combine`] for a captured value translated by another
    /// pair). The text is exactly what [`Self::translate_line`] returns.
    pub fn translate_line_with_origin(&self, line: &str) -> Option<(String, Option<TextOrigin>)> {
        // No template comes close to this; a pasted blob stays verbatim instead
        // of paying the matcher's superlinear cost.
        if line.len() > MAX_LINE_BYTES {
            return None;
        }
        let line = normalize_line_breaks(line.trim());
        let line = line.as_ref();
        let lines = line_count(line);
        let max_lines = self
            .mixed
            .as_ref()
            .map_or(self.max_lines, |mixed| self.max_lines.max(mixed.max_lines));
        if lines > max_lines {
            return None;
        }
        if lines == 1
            && let Some(en) = self.base_names.get(line)
        {
            return Some((en.clone(), None));
        }
        let line_skel = skeleton(line);
        // Primary channel: strict numeric matching against the exact
        // skeleton bucket. Numeric-line behaviour is completely unchanged
        // (a hit returns immediately, never entering the fallback).
        if let Some(out) = self.translate_numeric(line, &line_skel, lines) {
            return Some(out);
        }
        // Fallback: string-placeholder templates. The skeleton bucket
        // misses (the capture contains name characters, so the skeleton no
        // longer aligns), so candidates are instead picked by strong prefix/suffix anchors.
        if let Some(out) = self.translate_string_line(line, &line_skel, lines) {
            return Some(out);
        }
        // Intra-line mixed target fallback: target-language template with
        // source-language captures (e.g. `Allocates 秘术专注`, `Bonded: +60 生命上限`).
        if let Some(out) = self.translate_mixed_target_line(line, &line_skel, lines) {
            return Some(out);
        }
        if lines > 1 {
            return None;
        }
        // Last-resort fallback: magic item names (prefix base of suffix) ->
        // RARE random names (prefix word suffix word).
        if let Some(out) = self.translate_magic_name(line) {
            return Some((out, None));
        }
        self.translate_rare_name(line).map(|out| (out, None))
    }

    /// RARE random-name composition translation: when exactly two words are
    /// present and at least one word hits the word table, joins them with a
    /// space, preserving word order (Storm Bite -> 风暴 慧齿, the zh-CN
    /// client's convention); a word missing from the table keeps its
    /// original English form (Storm Wibble -> 风暴 Wibble). A mod line has
    /// far more than two space-separated words, so it never falls in here
    /// by accident; this function runs as a last-resort fallback, after the
    /// noun table's whole-name match and the mod-line templates have already had their shot.
    fn translate_rare_name(&self, line: &str) -> Option<String> {
        if self.rare_words.is_empty() {
            return None;
        }
        let mut parts = line.split(' ');
        let (first, second) = (parts.next()?, parts.next()?);
        if parts.next().is_some() {
            return None;
        }
        let (a, b) = (self.rare_words.get(first), self.rare_words.get(second));
        if a.is_none() && b.is_none() {
            return None;
        }
        Some(format!(
            "{} {}",
            a.map_or(first, String::as_str),
            b.map_or(second, String::as_str)
        ))
    }

    /// Magic item name composition translation: `[prefix ]base[ of suffix]`
    /// -> "suffix+prefix+base" (the zh-CN client's magic-name order; its
    /// affix names carry their own trailing "...的/...之"). The prefix and
    /// suffix must each hit the affix-name table exactly, and the base must
    /// hit the base-name table exactly, to guard against false positives on mod lines.
    fn translate_magic_name(&self, line: &str) -> Option<String> {
        if self.affix_names.is_empty() {
            return None;
        }
        let try_split = |head: &str, suffix_zh: Option<&str>| -> Option<String> {
            let (prefix_zh, base_zh) = if let Some(zh) = self.base_names.get(head) {
                (None, zh.as_str())
            } else {
                head.match_indices(' ').find_map(|(i, _)| {
                    // Prefix: the affix-name table takes priority, falling back
                    // to the composition word table (base-tier prefixes like
                    // Exceptional/Expert aren't in the Mods table); the base
                    // matching exactly is a strong constraint that suppresses false positives.
                    let prefix = self
                        .affix_names
                        .get(&head[..i])
                        .or_else(|| self.rare_words.get(&head[..i]))?;
                    let base = self.base_names.get(&head[i + 1..])?;
                    Some((Some(prefix.as_str()), base.as_str()))
                })?
            };
            // No affix at all = a pure base name, which should be caught by the
            // noun table's whole-line match instead; don't report here.
            if prefix_zh.is_none() && suffix_zh.is_none() {
                return None;
            }
            Some(format!(
                "{}{}{}",
                suffix_zh.unwrap_or(""),
                prefix_zh.unwrap_or(""),
                base_zh
            ))
        };
        line.rmatch_indices(" of ")
            .find_map(|(i, _)| {
                let suffix_zh = self.affix_names.get(&line[i + 1..])?.as_str();
                try_split(line[..i].trim_end(), Some(suffix_zh))
            })
            .or_else(|| try_split(line, None))
    }

    /// String-placeholder template fallback: picks candidates by strong
    /// prefix/suffix anchors, allows string capture, and on a hit makes a
    /// best-effort second translation pass on the captured name before
    /// substituting it back into the target template.
    fn translate_string_line(
        &self,
        line: &str,
        line_skel: &str,
        lines: usize,
    ) -> Option<(String, Option<TextOrigin>)> {
        let anchors = if lines > 1 {
            &self.multiline_anchors
        } else {
            &self.anchors
        };
        for i in anchors.candidates(line_skel, &self.templates) {
            let candidate = &self.templates[i];
            if candidate.lines != lines {
                continue;
            }
            let captures = Captures {
                strings: true,
                ..self.numeric_captures()
            };
            if let Some(mut values) = match_segments(line, &candidate.src_segments, captures) {
                // A slot written `{0}%` holds a number, never words (in
                // `Bonded: 12% increased Damage`, `{0}% increased Damage` must not take
                // `Bonded: 12`).
                if self.translated_captures_only
                    && percent_slots(&candidate.src_segments).any(|index| {
                        values
                            .get(&index)
                            .is_some_and(|v| v.chars().any(char::is_alphabetic))
                    })
                {
                    continue;
                }
                // Run a second translation pass on each captured name
                // (non-numeric) before substituting it back; one that does
                // not translate is kept, unless it holds a word that only
                // translating it would remove.
                let mut origin = candidate.origin;
                let mut untranslated_word = false;
                for value in values.values_mut() {
                    if captures.accepts_numeric(value) {
                        continue;
                    }
                    match self.translate_value(value) {
                        Some((translated, value_origin)) => {
                            *value = translated;
                            origin = TextOrigin::combine(origin, value_origin);
                        }
                        None => {
                            if let Some(canonical) = self.validate_target_capture(value) {
                                *value = canonical;
                            } else {
                                untranslated_word |= value.chars().any(char::is_alphabetic);
                            }
                        }
                    }
                }
                if untranslated_word && self.translated_captures_only {
                    continue;
                }
                return Some((render_en(&candidate.en, &values), origin));
            }
        }
        None
    }

    /// Intra-line mixed-language fallback for target-language templates holding
    /// source-language captures (e.g. `Allocates 秘术专注`, `Bonded: +60 生命上限`).
    /// Requires at least one capture to translate from the source language, and
    /// every other non-numeric capture to be a unique dictionary name or
    /// complete target-language numeric modifier.
    fn translate_mixed_target_line(
        &self,
        line: &str,
        line_skel: &str,
        lines: usize,
    ) -> Option<(String, Option<TextOrigin>)> {
        let mixed = self.mixed.as_ref()?;
        let anchors = if lines > 1 {
            &mixed.multiline_anchors
        } else {
            &mixed.anchors
        };
        let captures = Captures {
            strings: true,
            ..self.numeric_captures()
        };
        for i in anchors.candidates(line_skel, &self.templates) {
            let candidate = &self.templates[i];
            let Some((en_segments, en_lines)) = mixed.en_segments[i].as_ref() else {
                continue;
            };
            if *en_lines != lines {
                continue;
            }
            let Some(mut values) = match_segments(line, en_segments, captures) else {
                continue;
            };
            if percent_slots(en_segments).any(|index| {
                values
                    .get(&index)
                    .is_some_and(|v| v.chars().any(char::is_alphabetic))
            }) {
                continue;
            }
            if en_segments.iter().any(|segment| matches!(segment,
                Segment::Placeholder { index, formatted: true, .. } if values.get(index).is_some_and(|v| !captures.accepts_numeric(v)))) {
                continue;
            }
            let mut origin = candidate.origin;
            let mut translated_any = false;
            let mut valid = true;
            for value in values.values_mut() {
                if captures.accepts_numeric(value) {
                    continue;
                }
                if let Some((translated, value_origin)) = self.translate_value(value) {
                    *value = translated;
                    origin = TextOrigin::combine(origin, value_origin);
                    translated_any = true;
                } else if let Some(canonical) = self.validate_target_capture(value) {
                    *value = canonical;
                } else {
                    valid = false;
                    break;
                }
            }
            if valid && translated_any {
                return Some((render_en(&candidate.en, &values), origin));
            }
        }
        None
    }

    /// Second-pass translation of a captured value: only tries the
    /// base-name table plus the exact numeric bucket (no recursive
    /// fallback, to rule out infinite recursion), a roll range taken as at
    /// the top level; returns `None` on a miss (the caller keeps the
    /// original English name).
    fn translate_value(&self, value: &str) -> Option<(String, Option<TextOrigin>)> {
        let value = value.trim();
        if let Some(en) = self.base_names.get(value) {
            return Some((en.clone(), None));
        }
        self.translate_numeric(value, &skeleton(value), 1)
    }
}

/// The placeholders directly followed by `%`: a percentage's number.
fn percent_slots(segments: &[Segment]) -> impl Iterator<Item = usize> + '_ {
    segments.array_windows().filter_map(|pair| match pair {
        [Segment::Placeholder { index, .. }, Segment::Literal(lit)] if lit.starts_with('%') => {
            Some(*index)
        }
        _ => None,
    })
}

/// Yields every byte offset in `haystack` where `needle` matches ASCII
/// case-insensitively (`needle` must be non-empty). Byte-level window
/// comparison: non-ASCII bytes require byte-for-byte equality, and UTF-8
/// continuation bytes are never confused with lead bytes, so every yielded
/// offset lands on a character boundary.
fn find_all_ignore_ascii_case<'a>(
    haystack: &'a str,
    needle: &'a str,
) -> impl Iterator<Item = usize> + 'a {
    let needle_bytes = needle.as_bytes();
    haystack
        .as_bytes()
        .windows(needle_bytes.len())
        .enumerate()
        .filter_map(move |(offset, window)| {
            window.eq_ignore_ascii_case(needle_bytes).then_some(offset)
        })
}

/// Memoization key for failed states in [`SegmentMatcher`].
///
/// For templates without repeated placeholders, `repeated` stays empty (zero
/// heap allocation), reducing the key to `(seg_idx, pos)`. For templates with
/// repeated placeholders, currently bound values of those repeated
/// placeholders are included so a failure caused by an earlier binding does
/// not poison another branch.
#[derive(PartialEq, Eq, Hash)]
struct MemoKey {
    seg_idx: usize,
    pos: usize,
    repeated: Vec<(usize, String)>,
}

struct SegmentMatcher<'a> {
    line: &'a str,
    segments: &'a [Segment],
    captures: Captures,
    /// Sorted placeholder indices that appear more than once in `segments`.
    repeated: Vec<usize>,
    failed: HashSet<MemoKey>,
}

impl<'a> SegmentMatcher<'a> {
    fn new(line: &'a str, segments: &'a [Segment], captures: Captures) -> Self {
        let mut repeated = Vec::new();
        for (i, seg) in segments.iter().enumerate() {
            if let Segment::Placeholder { index, .. } = seg
                && segments[i + 1..].iter().any(|later| {
                    matches!(later, Segment::Placeholder { index: other, .. } if other == index)
                })
                && !repeated.contains(index)
            {
                repeated.push(*index);
            }
        }
        repeated.sort_unstable();
        Self {
            line,
            segments,
            captures,
            repeated,
            failed: HashSet::new(),
        }
    }

    fn memo_key(&self, seg_idx: usize, pos: usize, values: &HashMap<usize, String>) -> MemoKey {
        let repeated = if self.repeated.is_empty() {
            Vec::new()
        } else {
            self.repeated
                .iter()
                .filter_map(|index| values.get(index).map(|value| (*index, value.clone())))
                .collect()
        };
        MemoKey {
            seg_idx,
            pos,
            repeated,
        }
    }

    fn try_capture(
        &mut self,
        index: usize,
        capture: &str,
        slot_captures: Captures,
        values: &mut HashMap<usize, String>,
        next: impl FnOnce(&mut Self, &mut HashMap<usize, String>) -> bool,
    ) -> bool {
        let Some(value) = accept_capture(capture, slot_captures) else {
            return false;
        };
        // A repeated placeholder must capture the same text each time (so a
        // template repeating `{0}` on two lines does not join two lines with
        // different values, the second silently replacing the first).
        let inserted = match values.get(&index) {
            Some(previous) if *previous != value => return false,
            Some(_) => false,
            None => {
                values.insert(index, value);
                true
            }
        };
        if next(self, values) {
            true
        } else {
            if inserted {
                values.remove(&index);
            }
            false
        }
    }

    fn step(&mut self, seg_idx: usize, pos: usize, values: &mut HashMap<usize, String>) -> bool {
        let line = self.line;
        let segments = self.segments;
        let Some(seg) = segments.get(seg_idx) else {
            return pos == line.len();
        };
        let key = self.memo_key(seg_idx, pos, values);
        if self.failed.contains(&key) {
            return false;
        }
        let matched = match seg {
            Segment::Literal(raw_lit) => {
                // Let a signed slot own its sign, including when rendering
                // replaced the template's literal plus with a minus.
                let optional_plus = plus_before_signed_slot(segments, seg_idx + 1);
                let lit = if optional_plus {
                    raw_lit.trim_suffix('+')
                } else {
                    raw_lit.as_str()
                };
                if let Some(rest) = pos
                    .checked_add(lit.len())
                    .and_then(|end| line.get(pos..end))
                    && rest.eq_ignore_ascii_case(lit)
                {
                    let mut next_pos = pos + lit.len();
                    // Older output included both the literal and slot's plus.
                    if optional_plus && line[next_pos..].starts_with("++") {
                        next_pos += 1;
                    }
                    self.step(seg_idx + 1, next_pos, values)
                } else {
                    false
                }
            }
            Segment::Placeholder { index, .. } => {
                let literal_plus = plus_before_signed_slot(segments, seg_idx);
                let slot_captures = Captures {
                    ranges: self.captures.ranges || literal_plus,
                    ..self.captures
                };
                match segments.get(seg_idx + 1) {
                    None => {
                        self.try_capture(*index, &line[pos..], slot_captures, values, |_, _| true)
                    }
                    Some(Segment::Placeholder { .. }) => false,
                    Some(Segment::Literal(raw_lit)) => {
                        let optional_plus = plus_before_signed_slot(segments, seg_idx + 2);
                        let lit = if optional_plus {
                            raw_lit.trim_suffix('+')
                        } else {
                            raw_lit.as_str()
                        };
                        let haystack = &line[pos..];
                        if lit.is_empty() {
                            // Stripping the literal `+` left an empty separator
                            // (e.g. `{0}+{1:+d}`): split only where the signed
                            // slot's own `+` or `-` begins.
                            haystack
                                .bytes()
                                .enumerate()
                                .filter(|&(_, byte)| matches!(byte, b'+' | b'-'))
                                .any(|(rel, _)| {
                                    let mut next_pos = pos + rel;
                                    if optional_plus && line[next_pos..].starts_with("++") {
                                        next_pos += 1;
                                    }
                                    self.try_capture(
                                        *index,
                                        &line[pos..pos + rel],
                                        slot_captures,
                                        values,
                                        |this, values| this.step(seg_idx + 2, next_pos, values),
                                    )
                                })
                        } else {
                            find_all_ignore_ascii_case(haystack, lit).any(|rel| {
                                let mut next_pos = pos + rel + lit.len();
                                // Older output included both the literal and slot's plus.
                                if optional_plus && line[next_pos..].starts_with("++") {
                                    next_pos += 1;
                                }
                                self.try_capture(
                                    *index,
                                    &line[pos..pos + rel],
                                    slot_captures,
                                    values,
                                    |this, values| this.step(seg_idx + 2, next_pos, values),
                                )
                            })
                        }
                    }
                }
            }
        };
        if !matched {
            self.failed.insert(key);
        }
        matched
    }
}

/// Matches segments one by one with memoized backtracking across literal
/// occurrences: literals align in order, and the text between placeholders
/// becomes a captured value, which must be numeric-shaped or of a kind
/// `captures` accepts: a roll range (display direction), or, in the fallback
/// channel (where candidates are already gated by strong anchors), a non-empty
/// string without newlines. A placeholder that appears more than once (the
/// same value on two lines of a description) must capture the same text each
/// time. Returns `placeholder index -> captured text` on success.
fn match_segments(
    line: &str,
    segments: &[Segment],
    captures: Captures,
) -> Option<HashMap<usize, String>> {
    // Two adjacent placeholders with no literal separator —
    // shouldn't appear in a template, fail conservatively.
    if segments.array_windows().any(|pair| {
        matches!(
            pair,
            [Segment::Placeholder { .. }, Segment::Placeholder { .. }]
        )
    }) {
        return None;
    }
    let mut values: HashMap<usize, String> = HashMap::new();
    let mut matcher = SegmentMatcher::new(line, segments, captures);
    matcher.step(0, 0, &mut values).then_some(values)
}

/// Substitutes captured values back into the English template (`{N}` /
/// `{N:+d}` replaced by index; a missing value is left as-is). A literal
/// `+` immediately before a signed slot and the value's sign render once;
/// the pack's template bytes stay unchanged.
fn render_en(template: &str, values: &HashMap<usize, String>) -> String {
    let Some(segments) = parse_template(template) else {
        return template.to_string();
    };
    let mut out = String::new();
    for (position, seg) in segments.iter().enumerate() {
        match seg {
            Segment::Literal(lit) => out.push_str(lit),
            Segment::Placeholder { index, .. } => match values.get(index) {
                Some(value) => {
                    if value.starts_with(['+', '-']) && plus_before_signed_slot(&segments, position)
                    {
                        out.pop();
                    }
                    out.push_str(value);
                }
                None => out.push_str(&format!("{{{index}}}")),
            },
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn translator() -> LineTranslator {
        let templates = vec![
            StatLineTemplate {
                src: "{0:+d} 生命上限".into(),
                en: "{0:+d} to maximum Life".into(),
                origin: None,
            },
            StatLineTemplate {
                src: "盾牌上每有 15 点闪避，附加 {0} - {1} 火焰伤害".into(),
                en: "{0} to {1} Added Fire damage per 15 Evasion on Shield".into(),
                origin: None,
            },
            StatLineTemplate {
                src: "能量护盾提高 {0}%".into(),
                en: "{0}% increased maximum Energy Shield".into(),
                origin: None,
            },
            // A string-placeholder template for the EN->ZH direction (swapped: src=English, en=Simplified Chinese).
            StatLineTemplate {
                src: "Allocates {0}".into(),
                en: "配置 {0}".into(),
                origin: None,
            },
            StatLineTemplate {
                src: "Legacy of {0}".into(),
                en: "{0} 继承".into(),
                origin: None,
            },
        ];
        let mut names = HashMap::new();
        names.insert("蓝玉戒指".to_string(), "Sapphire Ring".to_string());
        LineTranslator::new(&templates, names)
    }

    #[test]
    fn translates_simple_line() {
        assert_eq!(
            translator().translate_line("+50 生命上限").as_deref(),
            Some("+50 to maximum Life")
        );
    }

    #[test]
    fn translates_two_placeholders_with_literal_digits() {
        assert_eq!(
            translator()
                .translate_line("盾牌上每有 15 点闪避，附加 10 - 20 火焰伤害")
                .as_deref(),
            Some("10 to 20 Added Fire damage per 15 Evasion on Shield")
        );
    }

    #[test]
    fn translates_base_name_and_suffix_percent() {
        let t = translator();
        assert_eq!(
            t.translate_line("蓝玉戒指").as_deref(),
            Some("Sapphire Ring")
        );
        assert_eq!(
            t.translate_line("能量护盾提高 33%").as_deref(),
            Some("33% increased maximum Energy Shield")
        );
    }

    #[test]
    fn rejects_non_numeric_capture_and_unknown_line() {
        let t = translator();
        assert_eq!(t.translate_line("很多 生命上限"), None);
        assert_eq!(t.translate_line("不认识的词条"), None);
    }

    #[test]
    fn translates_string_placeholder_prefix_template() {
        // The "Allocates" prefix anchor is selected, capturing the passive
        // name (no zh name table -> the original English name is kept).
        assert_eq!(
            translator()
                .translate_line("Allocates Grace of the Ancestors")
                .as_deref(),
            Some("配置 Grace of the Ancestors")
        );
    }

    #[test]
    fn translates_string_placeholder_suffix_template() {
        let out = translator()
            .translate_line("Legacy of Silver")
            .expect("should translate");
        assert!(out.contains("继承"), "got {out:?}");
    }

    #[test]
    fn numeric_lines_unchanged_by_string_fallback() {
        // A numeric line still goes through the primary channel, unchanged (the fallback never kicks in).
        let t = translator();
        assert_eq!(
            t.translate_line("能量护盾提高 33%").as_deref(),
            Some("33% increased maximum Energy Shield")
        );
        assert_eq!(
            t.translate_line("+50 生命上限").as_deref(),
            Some("+50 to maximum Life")
        );
    }

    #[test]
    fn string_fallback_rejects_unanchored_line() {
        // Doesn't touch any strong prefix/suffix anchor — falls through as-is (the consumer falls back to the original English text).
        assert_eq!(translator().translate_line("Zzz Qqq Wibble"), None);
    }

    #[test]
    fn rare_name_joins_with_space_keeping_word_order() {
        let mut t = translator();
        t.set_rare_words(HashMap::from([
            ("Storm".to_string(), "风暴".to_string()),
            ("Bite".to_string(), "慧齿".to_string()),
        ]));
        assert_eq!(t.translate_line("Storm Bite").as_deref(), Some("风暴 慧齿"));
        // A word missing from the table keeps its original English form; the whole line only falls through when both words are missing.
        assert_eq!(
            t.translate_line("Storm Wibble").as_deref(),
            Some("风暴 Wibble")
        );
        assert_eq!(t.translate_line("Zzz Wibble"), None);
    }

    #[test]
    fn open_first_lines_anchors_interior_literal_and_never_wildcards_unrelated_lines() {
        let templates = vec![
            StatLineTemplate {
                src: "{0} grants {1}\nSecond line anchor".into(),
                en: "{0} 赋予 {1}\n第二行".into(),
                origin: None,
            },
            StatLineTemplate {
                src: "{0} {1}\nOnly placeholder first line".into(),
                en: "{0} {1}\n仅占位符".into(),
                origin: None,
            },
        ];
        let mut t = LineTranslator::new(&templates, HashMap::new());
        t.enable_mixed_target_matching();

        // Multi-line `{0}...{1}\n...` with interior literal matches its own first line.
        assert_eq!(t.span_from("Alpha grants Beta"), 2);
        assert_eq!(
            t.translate_line("Alpha grants Beta\nSecond line anchor")
                .as_deref(),
            Some("Alpha 赋予 Beta\n第二行")
        );
        // Unrelated lines must NOT be wildcarded to span 2.
        assert_eq!(t.span_from("+50 to maximum Life"), 1);
        assert_eq!(t.span_from("Random unrelated mod"), 1);
    }

    #[test]
    fn magic_name_handles_base_names_containing_of() {
        let mut t = LineTranslator::new(
            &[],
            HashMap::from([("Fists of Stone".to_string(), "石之拳".to_string())]),
        );
        t.set_affix_names(HashMap::from([
            ("Healthy".to_string(), "健康的".to_string()),
            ("of Absorption".to_string(), "吸收之".to_string()),
        ]));

        // Prefix-only on base name containing " of ".
        assert_eq!(
            t.translate_line("Healthy Fists of Stone").as_deref(),
            Some("健康的石之拳")
        );
        // Suffix-only on base name containing " of ".
        assert_eq!(
            t.translate_line("Fists of Stone of Absorption").as_deref(),
            Some("吸收之石之拳")
        );
        // Prefix + suffix on base name containing " of ".
        assert_eq!(
            t.translate_line("Healthy Fists of Stone of Absorption")
                .as_deref(),
            Some("吸收之健康的石之拳")
        );
    }
}
