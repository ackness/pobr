//! Mod-line translation between English canonical text and a locale.
//!
//! - [`LineParser`]: localized line -> English canonical line, for the
//!   existing English parser (input).
//! - [`LineRenderer`]: English line -> localized display text (output).
//!
//! Both are built from a fallback chain of [`LocalePack`]s (earlier packs
//! win) and the English base-item names (`(id, English name)` pairs from the
//! game data, since the packs key bases by id). Calculation never sees
//! localized text.

use std::borrow::Cow;
use std::collections::HashMap;

use pobr_data::catalog::{StatLineTemplate, TextOrigin};

use crate::pack::{LocalePack, NameKind};

mod engine;

pub use engine::LineTranslator;

/// The crafter can unwrap a sentence, and diagnostics can report a jewel's
/// seed independently. These alternatives are for display only. Do not join
/// separate effects or override an existing one-line translation.
fn display_alternatives(templates: &[StatLineTemplate]) -> Vec<StatLineTemplate> {
    let existing: std::collections::HashSet<_> = templates.iter().map(|t| t.src.as_str()).collect();
    let mut candidates = std::collections::BTreeMap::new();
    for template in templates {
        let Some((head, tail)) = template.src.split_once('\n') else {
            continue;
        };
        let (joined, text) = if head
            .starts_with("Glorifying the defilement of {1} souls in tribute to ")
            && tail
                == "Passives in radius are Conquered by the Abyssals\nDesecration makes this item unstable"
        {
            let Some((localized, rest)) = template.en.split_once('\n') else {
                continue;
            };
            if !localized.contains("{1}") || rest.contains('{') || rest.lines().count() != 2 {
                continue;
            }
            (head.to_string(), localized.to_string())
        } else if !tail.contains('\n')
            && !tail.trim().is_empty()
            && matches!(
                head.split_whitespace().next_back(),
                Some("a" | "an" | "that" | "on" | "other")
            )
        {
            (
                format!("{} {}", head.trim_end(), tail.trim_start()),
                template.en.split_whitespace().collect::<Vec<_>>().join(" "),
            )
        } else {
            continue;
        };
        if existing.contains(joined.as_str()) {
            continue;
        }
        candidates
            .entry(joined.clone())
            .and_modify(|candidate: &mut Option<StatLineTemplate>| {
                if candidate
                    .as_ref()
                    .is_some_and(|prev| prev.en != text || prev.origin != template.origin)
                {
                    *candidate = None;
                }
            })
            .or_insert(Some(StatLineTemplate {
                src: joined,
                en: text,
                origin: template.origin,
            }));
    }
    candidates.into_values().flatten().collect()
}

/// `(id, English name)` pairs in a fixed order, so a localized name shared by
/// several bases resolves to the same English one on every run.
fn sorted_bases<'a>(
    english_bases: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> Vec<(&'a str, &'a str)> {
    let mut bases: Vec<(&str, &str)> = english_bases.into_iter().collect();
    bases.sort_unstable_by(|a, b| a.1.cmp(b.1).then(a.0.cmp(b.0)));
    bases
}

/// Localized line -> English canonical line.
#[derive(Debug, Clone)]
pub struct LineParser {
    has_chinese_templates: bool,
    translator: LineTranslator,
}

impl LineParser {
    /// A parser for the chain `packs`; `None` when no pack has templates.
    ///
    /// Whole-line names: each pack's base names (joined to English through
    /// `english_bases`), Words nouns and passive node names; an earlier pack,
    /// and within a pack base names over Words nouns over passive node names,
    /// wins a localized name more than one uses.
    pub fn new<'a>(
        packs: &[&LocalePack],
        english_bases: impl IntoIterator<Item = (&'a str, &'a str)>,
    ) -> Option<Self> {
        let templates: Vec<StatLineTemplate> = packs
            .iter()
            .flat_map(|pack| pack.stat_lines().iter().cloned())
            .collect();
        if templates.is_empty() {
            return None;
        }
        let bases = sorted_bases(english_bases);
        let mut names: HashMap<String, String> = HashMap::new();
        for pack in packs {
            for &(id, english) in &bases {
                if let Some(localized) = pack.name(NameKind::BaseItem, id) {
                    names
                        .entry(localized.to_string())
                        .or_insert_with(|| english.to_string());
                }
            }
            for (english, localized) in pack.names(NameKind::Word) {
                names
                    .entry(localized.clone())
                    .or_insert_with(|| english.clone());
            }
            for (english, localized) in pack.names(NameKind::PassiveNode) {
                names
                    .entry(localized.clone())
                    .or_insert_with(|| english.clone());
            }
        }
        let mut translator = LineTranslator::new(&templates, names);
        translator.require_translated_captures();
        translator
            .enable_source_detection(packs.iter().any(|pack| pack.meta().shares_english_script));
        translator.enable_mixed_target_matching();
        Some(Self {
            translator,
            has_chinese_templates: packs
                .iter()
                .any(|pack| pack.code() == "zh-CN" && !pack.stat_lines().is_empty()),
        })
    }

    /// Whether `line` is written in the chain's language (see
    /// [`LineTranslator::is_source_text`]).
    pub fn is_localized(&self, line: &str) -> bool {
        self.translator.is_source_text(line)
    }

    /// The English canonical form of a localized line; `None` for a line that
    /// is not localized or that no template recognizes.
    pub fn parse_line(&self, line: &str) -> Option<String> {
        if self.is_localized(line) {
            return self.translate_line(line);
        }
        if self.has_chinese_templates {
            let converted = crate::traditional_to_simplified(line)?;
            return self.translate_exact_or_punctuation(&converted);
        }
        None
    }

    /// Translates any line the templates recognize, without first deciding
    /// whether it is localized (for input known to come from the locale's client).
    /// Retries with common fullwidth/halfwidth punctuation normalization only
    /// when the exact input does not match.
    pub fn translate_line(&self, line: &str) -> Option<String> {
        self.translate_exact_or_punctuation(line).or_else(|| {
            if !self.has_chinese_templates {
                return None;
            }
            self.translate_exact_or_punctuation(&crate::traditional_to_simplified(line)?)
        })
    }

    fn translate_exact_or_punctuation(&self, line: &str) -> Option<String> {
        if let Some(hit) = self.translator.translate_line(line) {
            return Some(hit);
        }
        for variant in punctuation_variants(line) {
            if let Some(hit) = self.translator.translate_line(&variant) {
                return Some(hit);
            }
        }
        None
    }

    /// Validates whether `line` is a complete canonical English numeric
    /// modifier known to the parser's templates, returning its canonical form.
    pub fn matches_english_numeric(&self, line: &str) -> Option<String> {
        self.translator.matches_target_numeric(line)
    }

    /// The most lines a template beginning with `line` spans (see
    /// [`LineTranslator::span_from`]).
    pub fn span_from(&self, line: &str) -> usize {
        let direct = self.translator.span_from(line);
        if self.has_chinese_templates
            && let Some(sc) = crate::traditional_to_simplified(line)
        {
            return direct.max(self.translator.span_from(&sc));
        }
        direct
    }

    /// [`Self::parse_line`] over adjacent lines, joining those that one
    /// multi-line template covers (see [`translate_runs`]).
    pub fn parse_runs<S: AsRef<str>>(&self, lines: &[S]) -> Vec<Run> {
        translate_runs(
            lines,
            |line| self.span_from(line),
            |line| self.parse_line(line),
        )
    }

    /// [`Self::parse_line`] for each line, one output per input (see
    /// [`spread_runs`] for lines a multi-line template joined).
    pub fn parse_lines<S: AsRef<str>>(&self, lines: &[S]) -> Vec<Option<String>> {
        spread_runs(&self.parse_runs(lines), lines.len())
    }

    /// Parses every localized line of `text`; other lines, and localized
    /// lines no template recognizes, are kept. Adjacent lines one multi-line
    /// template covers are parsed together and replaced by its English lines.
    /// Text in which no line changes is returned unchanged, byte for byte
    /// (line endings included).
    pub fn parse_text<'t>(&self, text: &'t str) -> Cow<'t, str> {
        parse_text_with(
            text,
            |line| self.span_from(line),
            |line| self.parse_line(line),
        )
    }
}

/// Whether `text` can hold a line of a locale at all, without loading one:
/// a locale that does not share English's script is recognized only by
/// letters English never uses, and English canonical text uses every ASCII
/// letter, so text with no non-ASCII letter holds no such line. Pass whether
/// any candidate locale declares [`crate::LocaleMeta::shares_english_script`].
pub fn may_contain_localized_text(text: &str, shares_english_script: bool) -> bool {
    shares_english_script || text.chars().any(|c| c.is_alphabetic() && !c.is_ascii())
}

/// Replaces each line `parse` translates, and each run of adjacent lines it
/// translates together (`span` and the runs as in [`translate_runs`]); text
/// in which no line changes is returned unchanged, byte for byte. A changed
/// text is re-joined with `\n`; a joined run is replaced by however many
/// lines its translation has.
pub fn parse_text_with<'t>(
    text: &'t str,
    span: impl FnMut(&str) -> usize,
    parse: impl FnMut(&str) -> Option<String>,
) -> Cow<'t, str> {
    let lines: Vec<&'t str> = text.lines().collect();
    let mut changed = false;
    let mut out: Vec<Cow<'t, str>> = Vec::with_capacity(lines.len());
    for run in translate_runs(&lines, span, parse) {
        let source = &lines[run.start..run.start + run.len];
        match run.text {
            Some(parsed) if parsed != source.join("\n") => {
                changed = true;
                out.push(Cow::Owned(parsed));
            }
            _ => out.extend(source.iter().map(|line| Cow::Borrowed(*line))),
        }
    }
    if changed {
        Cow::Owned(out.join("\n"))
    } else {
        Cow::Borrowed(text)
    }
}

/// A stretch of adjacent input lines translated as one text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Run<T = String> {
    /// The index of its first input line.
    pub start: usize,
    /// How many input lines it covers (more than one only when a multi-line
    /// template recognized them together).
    pub len: usize,
    /// The translation and any accompanying data; `None` when nothing
    /// recognized the line. String translations have their lines joined with `\n`.
    pub text: Option<T>,
}

/// Translates `lines` in order, one [`Run`] per stretch. The game writes
/// some stat descriptions on several lines (`"All Damage is taken from Mana
/// before Life\n50% less Mana Recovery Rate"`), and text reaches a translator
/// one line at a time, so at each line the longest stretch of adjacent lines
/// (2 or more, up to `span` of that line: the most lines a template beginning
/// with it has, 1 when none) that `translate` recognizes joined with `\n`
/// wins, even where the first line alone also has a translation; otherwise
/// the line is translated alone. Only a multi-line template matches a joined
/// text (see [`LineTranslator::translate_line`]), so unrelated neighbours are
/// never joined. A blank line or one that already holds a line break is never
/// joined: an element holding `\n` is translated whole, as given.
pub fn translate_runs<S: AsRef<str>, T>(
    lines: &[S],
    mut span: impl FnMut(&str) -> usize,
    mut translate: impl FnMut(&str) -> Option<T>,
) -> Vec<Run<T>> {
    let mut runs = Vec::new();
    let mut start = 0;
    while start < lines.len() {
        let joinable = |line: &S| {
            let line = line.as_ref();
            !line.trim().is_empty() && !line.contains('\n')
        };
        let reach = if joinable(&lines[start]) {
            let most = span(lines[start].as_ref());
            lines[start..]
                .iter()
                .take(most)
                .take_while(|line| joinable(line))
                .count()
        } else {
            1
        };
        let joined = (2..=reach).rev().find_map(|len| {
            let text = lines[start..start + len]
                .iter()
                .map(|line| line.as_ref().trim())
                .collect::<Vec<_>>()
                .join("\n");
            translate(&text).map(|text| Run {
                start,
                len,
                text: Some(text),
            })
        });
        let run = joined.unwrap_or_else(|| Run {
            start,
            len: 1,
            text: translate(lines[start].as_ref()),
        });
        start += run.len;
        runs.push(run);
    }
    runs
}

/// Whether `translated` is the `""` [`spread_runs`] gives a non-blank
/// `source` line whose text went into the line before it.
pub fn is_continuation(source: &str, translated: &str) -> bool {
    translated.is_empty() && !source.trim().is_empty()
}

/// One output per input line from `runs` over `len` lines: a run of one
/// line gives its translation; a joined run whose translation has as many
/// lines gives one translated line to each of its inputs; otherwise the
/// whole translation goes to its first line and the others get `""` (the
/// text they held is in it). `None` for a line nothing recognized.
pub fn spread_runs(runs: &[Run], len: usize) -> Vec<Option<String>> {
    spread_runs_with(runs, len, String::as_str)
}

fn spread_runs_with<T>(
    runs: &[Run<T>],
    len: usize,
    text: impl Fn(&T) -> &str,
) -> Vec<Option<String>> {
    let mut out = vec![None; len];
    for run in runs {
        let Some(value) = &run.text else {
            continue;
        };
        let text = text(value);
        let parts: Vec<&str> = text.split('\n').collect();
        if run.len > 1 && parts.len() == run.len {
            for (slot, part) in out[run.start..run.start + run.len].iter_mut().zip(parts) {
                *slot = Some(part.to_string());
            }
        } else {
            out[run.start] = Some(text.to_string());
            for slot in &mut out[run.start + 1..run.start + run.len] {
                *slot = Some(String::new());
            }
        }
    }
    out
}

/// English line -> localized display text.
#[derive(Debug, Clone)]
pub struct LineRenderer {
    translator: LineTranslator,
}

impl LineRenderer {
    /// A renderer for the chain `packs`; `None` when no pack has templates.
    ///
    /// Whole-line names: base names (through `english_bases`), Words nouns
    /// and passive node names, the later overriding the earlier within a
    /// pack; affix names and rare-name words compose magic and rare item
    /// names. An earlier pack wins.
    pub fn new<'a>(
        packs: &[&LocalePack],
        english_bases: impl IntoIterator<Item = (&'a str, &'a str)>,
    ) -> Option<Self> {
        let mut templates: Vec<StatLineTemplate> = packs
            .iter()
            .flat_map(|pack| pack.stat_lines().iter())
            .map(|t| StatLineTemplate {
                src: t.en.clone(),
                en: t.src.clone(),
                origin: t.origin,
            })
            .collect();
        if templates.is_empty() {
            return None;
        }
        templates.extend(display_alternatives(&templates));
        let bases = sorted_bases(english_bases);
        let mut names: HashMap<String, String> = HashMap::new();
        let mut affixes: HashMap<String, String> = HashMap::new();
        let mut rare_words: HashMap<String, String> = HashMap::new();
        for pack in packs {
            let mut own: HashMap<String, String> = HashMap::new();
            for &(id, english) in &bases {
                if let Some(localized) = pack.name(NameKind::BaseItem, id) {
                    own.insert(english.to_string(), localized.to_string());
                }
            }
            own.extend(pack.names(NameKind::Word).clone());
            own.extend(pack.names(NameKind::PassiveNode).clone());
            for (english, localized) in own {
                names.entry(english).or_insert(localized);
            }
            for (kind, table) in [
                (NameKind::Affix, &mut affixes),
                (NameKind::RareWord, &mut rare_words),
            ] {
                for (english, localized) in pack.names(kind) {
                    table
                        .entry(english.clone())
                        .or_insert_with(|| localized.clone());
                }
            }
        }
        let mut translator = LineTranslator::new(&templates, names);
        translator.require_translated_captures();
        translator.accept_range_values();
        translator.set_affix_names(affixes);
        translator.set_rare_words(rare_words);
        Some(Self { translator })
    }

    /// The localized form of an English line; `None` when nothing recognizes it.
    pub fn render_line(&self, line: &str) -> Option<String> {
        self.translator.translate_line(line)
    }

    /// [`Self::render_line`] with the origin of the templates it used: `None`
    /// for official text (and for names), otherwise who wrote the
    /// supplement (see [`LineTranslator::translate_line_with_origin`]).
    pub fn render_line_with_origin(&self, line: &str) -> Option<(String, Option<TextOrigin>)> {
        self.translator.translate_line_with_origin(line)
    }

    /// The most lines a template beginning with `line` spans (see
    /// [`LineTranslator::span_from`]).
    pub fn span_from(&self, line: &str) -> usize {
        self.translator.span_from(line)
    }

    /// Renders each line, keeping the English text of a line nothing
    /// recognizes; one output per input, in order. Adjacent lines one
    /// multi-line template covers are rendered together and spread back over
    /// the same lines (see [`spread_runs`]: a line whose text went into the
    /// line before it renders as `""`).
    pub fn render_lines(&self, lines: impl IntoIterator<Item = String>) -> Vec<String> {
        let lines: Vec<String> = lines.into_iter().collect();
        let runs = translate_runs(
            &lines,
            |line| self.span_from(line),
            |line| self.render_line(line),
        );
        spread_runs(&runs, lines.len())
            .into_iter()
            .zip(lines)
            .map(|(rendered, line)| rendered.unwrap_or(line))
            .collect()
    }

    /// [`Self::render_lines`] with each output's origin (see
    /// [`Self::render_line_with_origin`]): the texts are exactly those of
    /// [`Self::render_lines`]. Every line of a run one template rendered has
    /// that template's origin, except a `""` continuation (its text is in the
    /// line before it), which has none, as does a line kept in English.
    pub fn render_lines_with_origins(
        &self,
        lines: impl IntoIterator<Item = String>,
    ) -> Vec<(String, Option<TextOrigin>)> {
        let lines: Vec<String> = lines.into_iter().collect();
        let runs = translate_runs(
            &lines,
            |line| self.span_from(line),
            |line| self.render_line_with_origin(line),
        );
        let mut line_origins = vec![None; lines.len()];
        for run in &runs {
            if let Some((_, origin)) = &run.text {
                line_origins[run.start..run.start + run.len].fill(*origin);
            }
        }
        spread_runs_with(&runs, lines.len(), |(text, _)| text)
            .into_iter()
            .zip(lines)
            .zip(line_origins)
            .map(|((rendered, line), origin)| match rendered {
                Some(text) if !is_continuation(&line, &text) => (text, origin),
                Some(text) => (text, None),
                None => (line, None),
            })
            .collect()
    }
}

/// Generates a small, deterministic list of punctuation-normalized fallback
/// variants for input lines when exact matching fails (fullwidth digits/signs,
/// CJK vs ASCII colon/comma/parentheses, and spacing around colons).
fn punctuation_variants(line: &str) -> Vec<String> {
    let mut base = String::with_capacity(line.len());
    for ch in line.chars() {
        match ch {
            '０'..='９' => base.push((b'0' + (ch as u32 - '０' as u32) as u8) as char),
            '％' => base.push('%'),
            '＋' => base.push('+'),
            '－' | '−' => base.push('-'),
            '\u{3000}' | '\u{00A0}' => base.push(' '),
            other => base.push(other),
        }
    }
    let mut variants = Vec::new();
    let mut push = |candidate: String| {
        if candidate != line && !variants.contains(&candidate) {
            variants.push(candidate);
        }
    };
    push(base.clone());

    if base.contains([':', '：', ',', '，', '(', ')', '（', '）']) {
        let ascii_punct: String = base
            .chars()
            .map(|ch| match ch {
                '：' => ':',
                '，' => ',',
                '（' => '(',
                '）' => ')',
                other => other,
            })
            .collect();
        push(ascii_punct.clone());

        let cjk_punct: String = base
            .chars()
            .map(|ch| match ch {
                ':' => '：',
                ',' => '，',
                '(' => '（',
                ')' => '）',
                other => other,
            })
            .collect();
        push(cjk_punct.clone());

        // CJK templates frequently mix ASCII `:` with CJK `，` (e.g. `获得技能: ...，...`)
        // or fullwidth `：` with/without a following space (e.g. `羁绊： {0:d} ...`).
        if base.contains('：') {
            push(base.replace("： ", "："));
            push(base.replace('：', "： ").replace("：  ", "： "));
            push(base.replace('：', ": ").replace(":  ", ": "));
            push(base.replace('：', ":"));
        }
        if base.contains(':') {
            push(base.replace(": ", "： "));
            push(base.replace(':', "："));
        }
        if ascii_punct.contains(": ") || ascii_punct.contains(':') {
            push(ascii_punct.replace(':', ": ").replace(":  ", ": "));
        }
    }
    variants
}

#[cfg(test)]
mod tests;
