//! `--lang <code>`: mod and item lines in one of the data pack's locales.
//!
//! Input lines written in the locale are turned into the English canonical
//! lines the parser reads ([`LineParser`]); the English lines a report shows
//! are rendered in the locale ([`LineRenderer`]). Both come from the data
//! pack's `i18n/<code>/` files and the fallbacks its `_meta.json` declares.
//! Calculation itself only ever sees English; numbers and ids are unchanged.

use std::collections::BTreeMap;
use std::path::Path;

pub use pobr_build::locale::SOURCE_LANGUAGE;
use pobr_build::locale::{LocaleLoadError, LocaleSession, PreparedLocale};
use pobr_gamedata::GameData;
use pobr_i18n::{LineParser, LineRenderer, LocalePack, TextOrigin};

use crate::{CalculateBuildReport, CalculateResult, CliError, MarginalReport, ParseItemReport};

/// Appended in text output to a line the translation repository's own
/// supplement text renders (a report's `origins`), never to official text.
pub const SUPPLEMENT_MARKER: &str = "†";

/// The line text output ends with when it marked any line.
pub const SUPPLEMENT_FOOTNOTE: &str = "† 非官方译文（本项目补译）";

/// Who wrote each rendered text that is not official, keyed by the text
/// itself rather than by line position: the report's lines sit in several
/// lists (unsupported lines, missing items, breakdown sources, usage), and a
/// stable position would need a JSON path into each. A text appears once per
/// rendering, so the only loss is two different lines rendering to the same
/// text from templates of different origins; [`record`] then keeps the
/// stronger (agent over human), and an official line whose text equals a
/// supplement's is marked too. Both over-mark, so supplement text is never
/// shown as official.
pub(crate) type Origins = BTreeMap<String, TextOrigin>;

// Untranslated report lines are what the user typed already; translated ones
// are mapped back to it ([`TypedInput`]), never re-rendered.

/// The languages `--lang` accepts for the data in `data_dir`: English, then
/// the locales the data pack declares.
pub fn available_languages(data_dir: &Path) -> Vec<String> {
    pobr_build::locale::available_languages(&GameData::new(data_dir))
}

/// One locale's mod-line parser and renderer, each built on first use.
pub struct Locale {
    code: String,
    prepared: PreparedLocale,
}

impl std::fmt::Debug for Locale {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Locale")
            .field("code", &self.code)
            .field("chain", &self.prepared.codes().collect::<Vec<_>>())
            .finish_non_exhaustive()
    }
}

impl Locale {
    /// Loads `code`'s locale from the data in `data_dir`. [`SOURCE_LANGUAGE`]
    /// loads nothing and translates nothing; a code the data pack does not
    /// declare is [`CliError::UnknownLanguage`], listing the ones it does.
    pub fn load(data_dir: &Path, code: &str) -> Result<Self, CliError> {
        Self::load_from_game_data(&GameData::new(data_dir), code)
    }

    /// Loads `code`'s locale from an already-opened [`GameData`] (directory or `--data-pack`).
    pub fn load_from_game_data(game: &GameData, code: &str) -> Result<Self, CliError> {
        let prepared = LocaleSession::load_strict(game, code).map_err(|error| match error {
            LocaleLoadError::Data(error) => CliError::GameData(error),
            LocaleLoadError::Pack(error) => CliError::Locale(error.to_string()),
            LocaleLoadError::UnknownLanguage { code, available } => {
                CliError::UnknownLanguage { code, available }
            }
        })?;
        Ok(Self {
            code: code.to_string(),
            prepared,
        })
    }

    /// A locale over packs the caller loaded: `packs` is the chain (the
    /// locale's own pack first), `bases` the `(base item id, English name)`
    /// pairs its base names are joined through.
    pub fn from_packs(code: &str, packs: Vec<LocalePack>, bases: Vec<(String, String)>) -> Self {
        Self {
            code: code.to_string(),
            prepared: PreparedLocale::from_packs(packs, bases),
        }
    }

    /// The locale code.
    pub fn code(&self) -> &str {
        &self.code
    }

    /// Whether any locale in the chain publishes mod-line templates; without
    /// them no line is translated either way.
    pub fn has_templates(&self) -> bool {
        self.prepared.has_templates()
    }

    fn parser(&self) -> Option<&LineParser> {
        self.prepared.line_parser()
    }

    fn renderer(&self) -> Option<&LineRenderer> {
        self.prepared.line_renderer()
    }

    /// The English canonical form of a line written in the locale; any other
    /// line, and a localized one no template recognizes, comes back as given.
    pub fn parse_line(&self, line: &str) -> String {
        self.parser()
            .and_then(|parser| parser.parse_line(line))
            .unwrap_or_else(|| line.to_string())
    }

    /// [`Self::parse_line`] for each line, remembering what was typed.
    /// Adjacent lines one multi-line template covers are read together; a
    /// line whose text went into the one before it is dropped.
    pub fn parse_lines(&self, lines: &[String]) -> TypedInput {
        let mut typed = TypedInput::default();
        let Some(parser) = self.parser() else {
            typed.lines = lines.to_vec();
            return typed;
        };
        for run in parser.parse_runs(lines) {
            let source = &lines[run.start..run.start + run.len];
            match run.text {
                Some(canonical) => {
                    let joined = source.join("\n");
                    let canonical = typed.read(&joined, canonical);
                    if run.len > 1 && canonical.split('\n').count() == run.len {
                        typed
                            .lines
                            .extend(canonical.split('\n').map(str::to_string));
                    } else {
                        typed.lines.push(canonical);
                    }
                }
                None => typed.lines.extend(source.iter().cloned()),
            }
        }
        typed
    }

    /// [`Self::parse_line`] for each line of `text` (item text), remembering
    /// what was typed; text in which no line changes comes back byte for byte.
    pub fn parse_text(&self, text: &str) -> (String, TypedInput) {
        let mut typed = TypedInput::default();
        let Some(parser) = self.parser() else {
            return (text.to_string(), typed);
        };
        let parsed = pobr_i18n::lines::parse_text_with(
            text,
            |line| parser.span_from(line),
            |line| {
                let canonical = parser.parse_line(line)?;
                Some(typed.read(line, canonical))
            },
        );
        (parsed.into_owned(), typed)
    }

    /// The locale's display form of an English line; a line nothing
    /// recognizes comes back as given.
    pub fn render_line(&self, line: &str) -> String {
        self.render_line_with_origin(line).0
    }

    /// [`Self::render_line`] and who wrote the text when it is not official.
    pub fn render_line_with_origin(&self, line: &str) -> (String, Option<TextOrigin>) {
        self.renderer()
            .and_then(|renderer| renderer.render_line_with_origin(line))
            .unwrap_or_else(|| (line.to_string(), None))
    }

    /// Renders `lines` as one list (adjacent lines one multi-line template
    /// covers are rendered together; see [`LineRenderer::render_lines`]),
    /// recording the rendered texts that are not official in `origins`. A
    /// report row is never left blank: a line whose text went into the one
    /// before it keeps its English text.
    fn render_all<'a>(
        &self,
        lines: impl IntoIterator<Item = &'a mut String>,
        origins: &mut Origins,
    ) {
        let Some(renderer) = self.renderer() else {
            return;
        };
        let mut lines: Vec<&mut String> = lines.into_iter().collect();
        let rendered =
            renderer.render_lines_with_origins(lines.iter().map(|line| line.to_string()));
        for (line, (rendered, origin)) in lines.iter_mut().zip(rendered) {
            if !pobr_i18n::lines::is_continuation(line, &rendered) {
                record(origins, &rendered, origin);
                **line = rendered;
            }
        }
    }

    /// A `calculate` result's unsupported lines as they were typed (`typed`
    /// is the request's lines read through [`Self::parse_lines`]).
    pub fn localize_calculate(&self, result: &mut CalculateResult, typed: &TypedInput) {
        typed.restore(&mut result.unsupported);
    }

    /// A `parse-item` report's base in the locale and its unsupported lines
    /// as they were typed (`typed` from [`Self::parse_text`]).
    pub fn localize_item(&self, report: &mut ParseItemReport, typed: &TypedInput) {
        let mut origins = Origins::new();
        self.render_all(std::iter::once(&mut report.base), &mut origins);
        report.origins.extend(origins);
        typed.restore(&mut report.unsupported);
    }

    /// Renders the mod lines and item names of a `calculate-build` report
    /// (and so of its text form) in the locale.
    pub fn localize_build(&self, report: &mut CalculateBuildReport) {
        let mut origins = Origins::new();
        for group in build_lines(report) {
            self.render_all(group, &mut origins);
        }
        report.origins.extend(origins);
    }

    /// An `explain-mod --build` report: the candidate lines as they were
    /// typed (`typed` from [`Self::parse_lines`]), the build's own lines in
    /// the locale.
    pub fn localize_marginal(&self, report: &mut MarginalReport, typed: &TypedInput) {
        let mut origins = Origins::new();
        self.render_all(&mut report.baseline_unsupported_modifiers, &mut origins);
        for line in &mut report.unsupported_modifiers {
            *line = match typed.typed(line) {
                Some(original) => original.to_string(),
                None => {
                    let (rendered, origin) = self.render_line_with_origin(line);
                    record(&mut origins, &rendered, origin);
                    rendered
                }
            };
        }
        report.origins.extend(origins);
        typed.restore(&mut report.added_mod_texts);
    }
}

/// Records that `text` is `origin`'s; a text two origins rendered keeps the
/// one [`TextOrigin::combine`] gives.
fn record(origins: &mut Origins, text: &str, origin: Option<TextOrigin>) {
    let Some(origin) = origin else {
        return;
    };
    let entry = origins.entry(text.to_string()).or_insert(origin);
    *entry = TextOrigin::combine(Some(*entry), Some(origin)).unwrap_or(origin);
}

/// The rendered lines of a `calculate-build` report, one group per list (a
/// multi-line description is only joined within one).
fn build_lines(report: &mut CalculateBuildReport) -> Vec<Vec<&mut String>> {
    let mut groups: Vec<Vec<&mut String>> = vec![
        report.unsupported_modifiers.iter_mut().collect(),
        report
            .missing_items
            .iter_mut()
            .map(|item| &mut item.name)
            .collect(),
        report
            .breakdowns
            .iter_mut()
            .filter_map(|entry| entry.breakdown.as_mut())
            .flat_map(|breakdown| &mut breakdown.mods)
            .filter_map(|line| line.source_text.as_mut())
            .collect(),
    ];
    if let Some(usage) = report.usage.as_mut() {
        groups.push(
            usage
                .lines
                .iter_mut()
                .filter_map(|line| line.text.as_mut())
                .collect(),
        );
        groups.push(
            usage
                .unparsed
                .iter_mut()
                .map(|line| &mut line.text)
                .collect(),
        );
    }
    groups
}

/// Appends [`SUPPLEMENT_MARKER`] to each line in `lines` that `origins`
/// lists; whether any was.
pub(crate) fn mark<'a>(lines: impl IntoIterator<Item = &'a mut String>, origins: &Origins) -> bool {
    let mut marked = false;
    for line in lines {
        if origins.contains_key(line.as_str()) {
            line.push_str(SUPPLEMENT_MARKER);
            marked = true;
        }
    }
    marked
}

/// Ends text output with [`SUPPLEMENT_FOOTNOTE`].
pub(crate) fn push_supplement_footnote(text: &mut String) {
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str(SUPPLEMENT_FOOTNOTE);
    text.push('\n');
}

/// The text form of a `calculate-build` report ([`crate::render_breakdowns`]),
/// each line shown in a locale's supplement text marked with
/// [`SUPPLEMENT_MARKER`] and explained by a closing [`SUPPLEMENT_FOOTNOTE`].
/// Without supplement text it is [`crate::render_breakdowns`] byte for byte.
pub fn render_build_text(mut report: CalculateBuildReport) -> String {
    let origins = std::mem::take(&mut report.origins);
    let marked = build_lines(&mut report)
        .into_iter()
        .fold(false, |marked, group| mark(group, &origins) | marked);
    let mut text = crate::render_breakdowns(&report);
    if marked {
        push_supplement_footnote(&mut text);
    }
    text
}

/// Input lines as the parser reads them, with the line each translated one
/// was typed as, so a report can show the user's own text back.
#[derive(Debug, Clone, Default)]
pub struct TypedInput {
    /// The lines as the parser reads them ([`Locale::parse_lines`] only).
    pub lines: Vec<String>,
    /// Canonical line (trimmed) -> the line as typed, for lines that changed.
    originals: BTreeMap<String, String>,
}

impl TypedInput {
    /// Records `typed` -> `canonical` and returns the canonical line; lines
    /// read together that kept their line count are recorded line by line.
    fn read(&mut self, typed: &str, canonical: String) -> String {
        let (typed_lines, canonical_lines): (Vec<&str>, Vec<&str>) =
            (typed.split('\n').collect(), canonical.split('\n').collect());
        if typed_lines.len() > 1 && typed_lines.len() == canonical_lines.len() {
            for (typed, canonical) in typed_lines.into_iter().zip(canonical_lines) {
                self.read(typed, canonical.to_string());
            }
            return canonical;
        }
        if canonical != typed {
            self.originals
                .entry(canonical.trim().to_string())
                .or_insert_with(|| typed.trim().to_string());
        }
        canonical
    }

    /// The line `canonical` was typed as, when it was translated. A line the
    /// parser reports with an annotation stripped is matched by the one
    /// translated line that contains it.
    pub fn typed(&self, canonical: &str) -> Option<&str> {
        let canonical = canonical.trim();
        if let Some(original) = self.originals.get(canonical) {
            return Some(original);
        }
        let mut containing = self
            .originals
            .iter()
            .filter(|(line, _)| !canonical.is_empty() && line.contains(canonical));
        match (containing.next(), containing.next()) {
            (Some((_, original)), None) => Some(original),
            _ => None,
        }
    }

    /// Replaces each translated line in `lines` with what was typed; the
    /// others were not translated, so they already are.
    pub fn restore(&self, lines: &mut [String]) {
        for line in lines {
            if let Some(original) = self.typed(line) {
                *line = original.to_string();
            }
        }
    }
}
