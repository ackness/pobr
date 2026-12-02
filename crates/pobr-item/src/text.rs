//! Shared source lines for the edit, display and calculation projections.

/// A scanned item text block. Both projections use the same source lines;
/// calculation resolves choices and rolls, while editing retains the templates.
/// The original text is available unchanged, including blank lines, separators
/// and annotations that neither projection understands.
#[derive(Debug)]
pub struct ParsedItem<'a> {
    original: &'a str,
    pub(crate) lines: Vec<ItemLine<'a>>,
}

impl<'a> ParsedItem<'a> {
    /// Scans a clipboard or PoB XML item block without requiring a valid header.
    pub fn parse(raw: &'a str) -> Self {
        let lines = raw
            .lines()
            .enumerate()
            .filter_map(|(source_line, line)| {
                let text = line.trim();
                (!text.is_empty()).then_some(ItemLine { text, source_line })
            })
            .collect();
        Self {
            original: raw,
            lines,
        }
    }

    /// The original input, without normalization or serialization.
    pub fn original_text(&self) -> &'a str {
        self.original
    }

    pub(crate) fn sections(&self) -> impl Iterator<Item = &[ItemLine<'a>]> {
        self.lines
            .split(|line| line.is_separator())
            .filter(|section| !section.is_empty())
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct ItemLine<'a> {
    pub(crate) text: &'a str,
    pub(crate) source_line: usize,
}

impl ItemLine<'_> {
    pub(crate) fn is_separator(self) -> bool {
        self.text == "--------"
    }
}

pub(crate) fn rarity_value(line: &str) -> Option<&str> {
    line.strip_prefix("Rarity:")
}

pub(crate) fn has_title(rarity: &str) -> bool {
    ["rare", "unique", "relic"]
        .iter()
        .any(|value| rarity.eq_ignore_ascii_case(value))
}

/// Consumes one serialized modifier position, whether or not that modifier
/// ends up in the implicit bucket (e.g. an enchant or an inactive variant).
pub(crate) fn consume_implicit(remaining: &mut usize) -> bool {
    let implicit = *remaining > 0;
    *remaining = remaining.saturating_sub(1);
    implicit
}

#[derive(Clone, Copy)]
pub(crate) enum StateLine {
    Corrupted,
    TwiceCorrupted,
    Mirrored,
    Sanctified,
}

pub(crate) fn state_line(line: &str) -> Option<StateLine> {
    Some(match line {
        "Corrupted" => StateLine::Corrupted,
        "Twice Corrupted" => StateLine::TwiceCorrupted,
        "Mirrored" => StateLine::Mirrored,
        "Sanctified" => StateLine::Sanctified,
        _ => return None,
    })
}
