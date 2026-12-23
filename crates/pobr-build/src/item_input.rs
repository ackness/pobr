//! Unified multi-language and mixed-language item/modifier input normalization.
//!
//! Converts localized or mixed-language (Simplified Chinese, Traditional Chinese,
//! English, or any declared locale pack) item blocks and modifier lines into
//! canonical English text at the input boundary, while tracking each canonical
//! output line back to its exact 0-based line span `[start, end)` in the
//! original input.
//!
//! Unrecognized lines (including unknown Traditional Chinese lines) are kept
//! verbatim so diagnostics and lossless editing never lose user input.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use pobr_gamedata::GameData;
use pobr_i18n::LineParser;
use pobr_i18n::lines::{may_contain_localized_text, translate_runs};

use crate::BuildData;
use pobr_i18n::traditional_to_simplified;

/// 0-based inclusive..exclusive line range in the caller's original text
/// (`raw.lines()`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NormalizedSpan {
    pub start: usize,
    pub end: usize,
}

/// Canonicalized text plus a 1:1 mapping from each output line index to its
/// source line span in the original input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NormalizedText {
    pub text: String,
    pub line_spans: Vec<NormalizedSpan>,
}

/// Cached cross-locale name lookup tables built lazily per [`crate::locale::LocaleSession`].
#[derive(Debug, Default)]
pub struct InputNameIndex {
    /// Canonical English base item names.
    english_bases: HashSet<String>,
    /// English base names sorted by descending length, then lexicographically,
    /// for extracting decorated magic item base names.
    english_bases_desc: Vec<String>,
    /// Localized base name (any declared locale, including zh-TW and zh-CN) -> canonical English base name.
    base_by_localized: HashMap<String, String>,
    /// `(localized_alias, canonical_english)` sorted deterministically by
    /// descending alias length, then alias, then English name.
    localized_bases_desc: Vec<(String, String)>,
    /// Characters occurring in English base names (used to tell unspaced scripts apart).
    english_base_chars: HashSet<char>,
    /// Localized skill display name -> canonical English skill display name.
    skill_by_localized: HashMap<String, String>,
    /// Canonical English skill display names (exact + unique ASCII-lowercase).
    english_skills: HashSet<String>,
    english_skills_ci: HashMap<String, Option<String>>,
    /// Canonical Affinity IDs from `BuildData.affinities` (e.g. `"Greater Molten Affinity"`).
    english_affinities: HashSet<String>,
    /// Localized Affinity grant line (exact and whitespace-collapsed) -> canonical
    /// `"Grants <AffinityId>"`. Colliding aliases map to `None`.
    affinity_by_localized: HashMap<String, Option<String>>,
}

fn insert_unique_alias(map: &mut HashMap<String, Option<String>>, alias: String, canonical: &str) {
    map.entry(alias)
        .and_modify(|slot| {
            if slot.as_deref() != Some(canonical) {
                *slot = None;
            }
        })
        .or_insert_with(|| Some(canonical.to_string()));
}

fn strip_whitespace(text: &str) -> String {
    text.chars().filter(|ch| !ch.is_whitespace()).collect()
}

impl InputNameIndex {
    /// Builds the cross-locale base and skill lookup tables deterministically
    /// from the active snapshot.
    pub fn build(game: &GameData, build: &BuildData, locales: &[String]) -> Self {
        let mut bases: Vec<(&str, &str)> = build
            .base_items
            .values()
            .map(|base| (base.id.as_str(), base.name.as_str()))
            .collect();
        bases.sort_unstable_by(|a, b| a.1.cmp(b.1).then(a.0.cmp(b.0)));

        let english_bases: HashSet<String> =
            bases.iter().map(|&(_, name)| name.to_string()).collect();
        let english_base_chars: HashSet<char> =
            english_bases.iter().flat_map(|name| name.chars()).collect();
        let mut english_bases_desc: Vec<String> = english_bases.iter().cloned().collect();
        english_bases_desc.sort_unstable_by(|a, b| b.len().cmp(&a.len()).then_with(|| a.cmp(b)));

        let english_affinities: HashSet<String> = build.affinities.keys().cloned().collect();
        let mut affinity_by_localized: HashMap<String, Option<String>> = HashMap::new();
        let mut base_by_localized: HashMap<String, String> = HashMap::new();
        for code in locales {
            if let Ok(table) = game.base_item_names(code) {
                for &(id, english) in &bases {
                    if let Some(localized) = table.get(id) {
                        let trimmed = localized.trim();
                        if !trimmed.is_empty() {
                            base_by_localized
                                .entry(trimmed.to_string())
                                .or_insert_with(|| english.to_string());
                        }
                    }
                }
            }
            let need_bases = code != "zh-TW";
            let need_affinities = !english_affinities.is_empty();
            if !need_bases && !need_affinities {
                continue;
            }
            if let Ok(Some(raw)) = game.locale_file::<serde_json::Value>(code, "display_texts.json")
            {
                // The international fallback is display-only for bases: distinct
                // bases can share one Traditional label, so never import zh-TW bases.
                if need_bases
                    && let Some(scope) = raw
                        .get("scopes")
                        .and_then(|s| s.get("BaseItemTypes.Name"))
                        .and_then(|v| v.as_object())
                {
                    for &(id, english) in &bases {
                        if let Some(pair) = scope.get(id).and_then(|v| v.as_array())
                            && pair.first().and_then(|v| v.as_str()) == Some(english)
                            && let Some(localized) = pair.get(1).and_then(|v| v.as_str())
                        {
                            let trimmed = localized.trim();
                            if !trimmed.is_empty() {
                                base_by_localized
                                    .entry(trimmed.to_string())
                                    .or_insert_with(|| english.to_string());
                            }
                        }
                    }
                }
                // Strictly scope display_texts reverse lookup to `BuildData.affinities`
                // (`Grants <AffinityId>`), never arbitrary display-only entries.
                if need_affinities
                    && let Some(entries) = raw.get("entries").and_then(|v| v.as_object())
                {
                    for id in build.affinities.keys() {
                        let canonical = format!("Grants {id}");
                        if let Some(localized) = entries.get(&canonical).and_then(|v| v.as_str()) {
                            let trimmed = localized.trim();
                            if !trimmed.is_empty() && trimmed != canonical {
                                insert_unique_alias(
                                    &mut affinity_by_localized,
                                    trimmed.to_string(),
                                    &canonical,
                                );
                                let compact = strip_whitespace(trimmed);
                                if compact != trimmed && !compact.is_empty() {
                                    insert_unique_alias(
                                        &mut affinity_by_localized,
                                        compact,
                                        &canonical,
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }

        let mut localized_bases_desc: Vec<(String, String)> = base_by_localized
            .iter()
            .map(|(alias, english)| (alias.clone(), english.clone()))
            .collect();
        localized_bases_desc.sort_by(|a, b| {
            b.0.len()
                .cmp(&a.0.len())
                .then_with(|| a.0.cmp(&b.0))
                .then_with(|| a.1.cmp(&b.1))
        });

        // Build localized skill name -> canonical English displayed name index.
        let mut effects: Vec<(&str, Option<&str>, &str)> = build
            .granted_effects
            .values()
            .filter_map(|effect| {
                let displayed = effect.displayed_name.as_deref()?.trim();
                (!displayed.is_empty()).then_some((
                    effect.id.as_str(),
                    effect.active_skill.as_deref(),
                    displayed,
                ))
            })
            .collect();
        effects.sort_unstable_by(|a, b| a.2.cmp(b.2).then(a.0.cmp(b.0)));

        let mut english_skills = HashSet::new();
        let mut english_skills_ci: HashMap<String, Option<String>> = HashMap::new();
        for &(_, _, displayed) in &effects {
            english_skills.insert(displayed.to_string());
            let lower = displayed.to_ascii_lowercase();
            english_skills_ci
                .entry(lower)
                .and_modify(|slot| {
                    if slot.as_deref() != Some(displayed) {
                        *slot = None;
                    }
                })
                .or_insert_with(|| Some(displayed.to_string()));
        }

        let mut skill_by_localized: HashMap<String, String> = HashMap::new();
        for code in locales {
            if let Ok(Some(table)) =
                game.locale_file::<HashMap<String, String>>(code, "skills.json")
            {
                for &(effect_id, active_skill, displayed) in &effects {
                    let localized = active_skill
                        .and_then(|key| table.get(key))
                        .or_else(|| table.get(effect_id));
                    if let Some(localized) = localized {
                        let trimmed = localized.trim();
                        if !trimmed.is_empty() {
                            skill_by_localized
                                .entry(trimmed.to_string())
                                .or_insert_with(|| displayed.to_string());
                        }
                    }
                }
            }
        }

        Self {
            english_bases,
            english_bases_desc,
            base_by_localized,
            localized_bases_desc,
            english_base_chars,
            skill_by_localized,
            english_skills,
            english_skills_ci,
            english_affinities,
            affinity_by_localized,
        }
    }

    /// Resolves an exact or (for magic items) decorated base name across all
    /// declared locales, trying official names first and TC->SC fallback second.
    pub fn resolve_base(&self, raw: &str, allow_affixed: bool) -> Option<String> {
        let name = raw.trim();
        if name.is_empty() {
            return None;
        }
        if self.english_bases.contains(name) {
            return Some(name.to_string());
        }
        if let Some(english) = self.base_by_localized.get(name) {
            return Some(english.clone());
        }
        if let Some(sc) = traditional_to_simplified(name)
            && let Some(english) = self.base_by_localized.get(&sc)
        {
            return Some(english.clone());
        }
        if !allow_affixed {
            return None;
        }
        if let Some(english) = self.resolve_affixed_base(name) {
            return Some(english);
        }
        if let Some(sc) = traditional_to_simplified(name) {
            return self.resolve_affixed_base(&sc);
        }
        None
    }

    fn resolve_affixed_base(&self, name: &str) -> Option<String> {
        let mut best: Option<(usize, &str)> = None;
        let matches = |alias: &str| {
            pobr_item::augments::matches_base_alias(name, alias, |found| {
                found.chars().any(|c| !self.english_base_chars.contains(&c))
            })
        };
        for english in &self.english_bases_desc {
            if matches(english) {
                best = Some((english.len(), english.as_str()));
                break;
            }
        }
        for (alias, english) in &self.localized_bases_desc {
            if let Some((best_len, _)) = best
                && alias.len() <= best_len
            {
                break;
            }
            if matches(alias) {
                best = Some((alias.len(), english.as_str()));
                break;
            }
        }
        best.map(|(_, english)| english.to_string())
    }

    /// Resolves a localized or English skill display name to its canonical English form.
    pub fn resolve_skill(&self, raw: &str) -> Option<String> {
        let name = raw.trim();
        if name.is_empty() {
            return None;
        }
        if self.english_skills.contains(name) {
            return Some(name.to_string());
        }
        if let Some(Some(canonical)) = self.english_skills_ci.get(&name.to_ascii_lowercase()) {
            return Some(canonical.clone());
        }
        if let Some(english) = self.skill_by_localized.get(name) {
            return Some(english.clone());
        }
        if let Some(sc) = traditional_to_simplified(name)
            && let Some(english) = self.skill_by_localized.get(&sc)
        {
            return Some(english.clone());
        }
        None
    }

    /// Resolves a localized `Pale Sovereign's Demand` Affinity grant line
    /// (`获得 高阶熔火亲和`, `获得高阶熔火亲和`, `獲得高階熔火親和`, or hybrid
    /// `获得 Greater Molten Affinity`) into canonical `"Grants <AffinityId>"`.
    pub fn resolve_affinity(&self, raw: &str) -> Option<String> {
        let trimmed = raw.trim();
        if trimmed.is_empty() || self.english_affinities.is_empty() {
            return None;
        }
        if let Some(rest) = trimmed
            .strip_prefix("获得")
            .or_else(|| trimmed.strip_prefix("獲得"))
            .map(str::trim)
            && self.english_affinities.contains(rest)
        {
            return Some(format!("Grants {rest}"));
        }
        let lookup = |candidate: &str| {
            self.affinity_by_localized
                .get(candidate)
                .and_then(Option::as_deref)
        };
        if let Some(canonical) = lookup(trimmed) {
            return Some(canonical.to_string());
        }
        let compact = strip_whitespace(trimmed);
        if compact != trimmed
            && let Some(canonical) = lookup(&compact)
        {
            return Some(canonical.to_string());
        }
        if let Some(sc) = traditional_to_simplified(trimmed) {
            if let Some(canonical) = lookup(&sc) {
                return Some(canonical.to_string());
            }
            let sc_compact = strip_whitespace(&sc);
            if sc_compact != sc
                && let Some(canonical) = lookup(&sc_compact)
            {
                return Some(canonical.to_string());
            }
        }
        None
    }
}

/// Keep canonical lines and their source positions in lockstep as the parser emits them.
struct OutputLines {
    lines: Vec<String>,
    spans: Vec<NormalizedSpan>,
}

impl OutputLines {
    fn push(&mut self, text: String, start: usize, end: usize) {
        self.lines.push(text);
        self.spans.push(NormalizedSpan { start, end });
    }
}

/// Whether `raw` is already canonical input that [`normalize_input_text`]
/// returns unchanged without consulting any locale table: no localized
/// letters, no leading `Item Class:` clipboard preamble and no fullwidth
/// punctuation, digits or spaces to fold.
pub fn is_canonical_input(raw: &str, shares_english_script: bool) -> bool {
    let has_leading_item_class = raw
        .lines()
        .find(|line| !line.trim().is_empty())
        .is_some_and(|line| is_item_class_line(line.trim()));
    !has_leading_item_class
        && !may_contain_localized_text(raw, shares_english_script)
        && !raw.contains(|ch: char| {
            matches!(
                ch,
                '：' | '（'
                    | '）'
                    | '，'
                    | '％'
                    | '＋'
                    | '－'
                    | '−'
                    | '\u{3000}'
                    | '\u{00A0}'
                    | '０'..='９'
            )
        })
}

/// Normalizes multi-language / mixed-language item text or modifier text into
/// canonical English while preserving an exact mapping from every output line
/// to its 0-based source line range `[start, end)`.
pub fn normalize_input_text<'a>(
    raw: &str,
    parsers: &[Rc<LineParser>],
    names: &impl Fn() -> &'a InputNameIndex,
    shares_english_script: bool,
) -> NormalizedText {
    let raw_lines: Vec<&str> = raw.lines().collect();
    if raw_lines.is_empty() {
        return NormalizedText {
            text: String::new(),
            line_spans: Vec::new(),
        };
    }

    // Fast path: canonical text needs no rewriting.
    if is_canonical_input(raw, shares_english_script) {
        return NormalizedText {
            text: raw.to_string(),
            line_spans: (0..raw_lines.len())
                .map(|i| NormalizedSpan {
                    start: i,
                    end: i + 1,
                })
                .collect(),
        };
    }

    // Drop clipboard preamble lines before `Rarity:` (e.g. `Item Class: Rings`
    // or `物品类别: 戒指`) so `ItemDraft` / `ParsedItem` see `Rarity:` first,
    // while keeping original 0-based source line indices intact in `line_spans`.
    let start_idx = find_item_start(&raw_lines);

    let mut out = OutputLines {
        lines: Vec::with_capacity(raw_lines.len()),
        spans: Vec::with_capacity(raw_lines.len()),
    };

    #[derive(Clone, Copy)]
    enum HeaderState {
        None,
        /// Waiting for title + base (RARE/UNIQUE/RELIC): remaining header name lines.
        Titled(u8),
        /// Waiting for single base line (NORMAL/MAGIC), plus optional duplicate base line.
        Simple {
            magic: bool,
            seen_base: bool,
        },
    }
    let mut header = HeaderState::None;
    let mut in_requirements = false;

    // Buffer of adjacent candidate modifier lines that share identical
    // annotation prefix and trailing tag, so multi-line templates can join them.
    struct PendingMod {
        source_line: usize,
        raw_line: String,
        body: String,
    }
    let mut pending_key: Option<(String, Option<&'static str>)> = None;
    let mut pending_mods: Vec<PendingMod> = Vec::new();

    let flush_mods = |pending_key: &mut Option<(String, Option<&'static str>)>,
                      pending_mods: &mut Vec<PendingMod>,
                      out: &mut OutputLines| {
        let Some((prefix, suffix)) = pending_key.take() else {
            return;
        };
        if pending_mods.is_empty() {
            return;
        }
        let bodies: Vec<&str> = pending_mods.iter().map(|m| m.body.as_str()).collect();
        let span_fn = |line: &str| parsers.iter().map(|p| p.span_from(line)).max().unwrap_or(1);
        let runs = translate_runs(&bodies, span_fn, |joined| {
            translate_mod_body(joined, parsers, names)
        });
        for run in runs {
            let src_start = pending_mods[run.start].source_line;
            let src_end = pending_mods[run.start + run.len - 1].source_line + 1;
            match run.text {
                Some(translated) => {
                    for part in translated.split('\n') {
                        out.push(format_mod_line(&prefix, part, suffix), src_start, src_end);
                    }
                }
                None => {
                    for item in &pending_mods[run.start..run.start + run.len] {
                        // Preserve unknown lines verbatim, only normalizing a
                        // known trailing localized suffix (e.g. `（基底）`) when present.
                        let changed_tag = (suffix.is_some()
                            && !item.raw_line.ends_with(" (implicit)"))
                            || (!prefix.is_empty()
                                && !item.raw_line.trim_start().starts_with(&prefix));
                        let line = if changed_tag {
                            format_mod_line(&prefix, &item.body, suffix)
                        } else {
                            item.raw_line.clone()
                        };
                        out.push(line, item.source_line, item.source_line + 1);
                    }
                }
            }
        }
        pending_mods.clear();
    };

    for (idx, &raw_line) in raw_lines.iter().enumerate().skip(start_idx) {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed == "--------" {
            flush_mods(&mut pending_key, &mut pending_mods, &mut out);
            if trimmed == "--------" {
                header = HeaderState::None;
                in_requirements = false;
            }
            out.push(raw_line.to_string(), idx, idx + 1);
            continue;
        }

        // 1. Rarity line resets header parsing.
        if let Some(rarity) = parse_rarity_line(trimmed) {
            flush_mods(&mut pending_key, &mut pending_mods, &mut out);
            in_requirements = false;
            header = match rarity {
                "RARE" | "UNIQUE" | "RELIC" => HeaderState::Titled(2),
                "MAGIC" => HeaderState::Simple {
                    magic: true,
                    seen_base: false,
                },
                _ => HeaderState::Simple {
                    magic: false,
                    seen_base: false,
                },
            };
            // An English rarity is already valid PoB input, regardless of value casing.
            let line = if trimmed
                .strip_prefix("Rarity:")
                .is_some_and(|value| value.trim().eq_ignore_ascii_case(rarity))
            {
                raw_line.to_string()
            } else {
                format!("Rarity: {rarity}")
            };
            out.push(line, idx, idx + 1);
            continue;
        }

        // 2. State line (`Corrupted` / `已腐化` / `已汙染` / ...).
        if let Some(state) = normalize_state_line(trimmed) {
            flush_mods(&mut pending_key, &mut pending_mods, &mut out);
            header = HeaderState::None;
            in_requirements = false;
            out.push(state.to_string(), idx, idx + 1);
            continue;
        }

        // 3. Structural `Key: Value` line (never starts with `{` mod annotations).
        if !trimmed.starts_with('{')
            && let Some(struct_line) =
                normalize_struct_line(trimmed, in_requirements, parsers, names)
        {
            flush_mods(&mut pending_key, &mut pending_mods, &mut out);
            header = HeaderState::None;
            in_requirements = struct_line == "Requirements:"
                || (in_requirements
                    && (struct_line.starts_with("Level:")
                        || struct_line.starts_with("Str:")
                        || struct_line.starts_with("Dex:")
                        || struct_line.starts_with("Int:")));
            out.push(struct_line, idx, idx + 1);
            continue;
        }

        // 4. Item header name / base lines directly following `Rarity:`.
        match header {
            HeaderState::Titled(2) => {
                // Item fragments can omit the title, or even both name lines. Only
                // reserve a title when the following nonblank line is a known base;
                // otherwise leave adjacent modifiers together for multi-line parsing.
                if raw_lines[idx + 1..]
                    .iter()
                    .map(|line| line.trim())
                    .find(|line| !line.is_empty())
                    .is_some_and(|next| names().resolve_base(next, false).is_some())
                {
                    header = HeaderState::Titled(1);
                    out.push(raw_line.to_string(), idx, idx + 1);
                    continue;
                }
                header = HeaderState::None;
                if let Some(base) = names().resolve_base(trimmed, false) {
                    out.push(
                        if base == trimmed {
                            raw_line.to_string()
                        } else {
                            base
                        },
                        idx,
                        idx + 1,
                    );
                    continue;
                }
            }
            HeaderState::Titled(1) => {
                // Base item line of RARE/UNIQUE/RELIC item.
                header = HeaderState::None;
                let resolved = names()
                    .resolve_base(trimmed, false)
                    .unwrap_or_else(|| trimmed.to_string());
                out.push(resolved, idx, idx + 1);
                continue;
            }
            HeaderState::Simple {
                magic,
                seen_base: false,
            } => {
                let resolved = names()
                    .resolve_base(trimmed, magic)
                    .unwrap_or_else(|| trimmed.to_string());
                header = HeaderState::Simple {
                    magic,
                    seen_base: true,
                };
                out.push(resolved, idx, idx + 1);
                continue;
            }
            HeaderState::Simple {
                magic: _,
                seen_base: true,
            } => {
                // Magic clipboard items can carry an affixed name followed by a
                // second standalone base line; fold that second base line into
                // the previous line's span so it is not parsed as a modifier.
                header = HeaderState::None;
                if let Some(resolved) = names().resolve_base(trimmed, false)
                    && let Some(prev) = out.lines.last_mut()
                {
                    *prev = resolved;
                    if let Some(span) = out.spans.last_mut() {
                        span.end = idx + 1;
                    }
                    continue;
                }
            }
            HeaderState::None | HeaderState::Titled(_) => {}
        }

        in_requirements = false;

        // 5. Modifier line (possibly carrying `{...}` prefixes and/or trailing tags).
        let (prefix, body, suffix) = split_mod_decorations(trimmed);
        let key = (prefix, suffix);
        if pending_key.as_ref() != Some(&key) {
            flush_mods(&mut pending_key, &mut pending_mods, &mut out);
            pending_key = Some(key);
        }
        pending_mods.push(PendingMod {
            source_line: idx,
            raw_line: raw_line.to_string(),
            body,
        });
    }

    flush_mods(&mut pending_key, &mut pending_mods, &mut out);

    NormalizedText {
        text: if raw.lines().eq(out.lines.iter().map(String::as_str)) {
            raw.to_owned()
        } else {
            out.lines.join("\n")
        },
        line_spans: out.spans,
    }
}

fn find_item_start(lines: &[&str]) -> usize {
    let Some(rarity_idx) = lines
        .iter()
        .position(|line| parse_rarity_line(line.trim()).is_some())
    else {
        return 0;
    };
    if rarity_idx == 0 {
        return 0;
    }
    let only_preamble = lines[..rarity_idx].iter().all(|line| {
        let trimmed = line.trim();
        trimmed.is_empty() || is_item_class_line(trimmed)
    });
    if only_preamble { rarity_idx } else { 0 }
}

fn is_item_class_line(trimmed: &str) -> bool {
    let Some((key, _)) = trimmed.split_once([':', '：']) else {
        return false;
    };
    let key = key.trim();
    key.eq_ignore_ascii_case("Item Class")
        || matches!(key, "物品类别" | "物品類別" | "物品种类" | "物品種類")
}

fn parse_rarity_line(trimmed: &str) -> Option<&'static str> {
    let (key, value) = trimmed.split_once([':', '：'])?;
    let key = key.trim();
    let is_rarity_key = key.eq_ignore_ascii_case("Rarity") || key == "稀有度";
    if !is_rarity_key {
        return None;
    }
    let val = value.trim();
    if val.eq_ignore_ascii_case("NORMAL") || val == "普通" {
        Some("NORMAL")
    } else if val.eq_ignore_ascii_case("MAGIC") || val == "魔法" {
        Some("MAGIC")
    } else if val.eq_ignore_ascii_case("RARE") || val == "稀有" {
        Some("RARE")
    } else if val.eq_ignore_ascii_case("UNIQUE") || matches!(val, "传奇" | "傳奇" | "独特" | "獨特")
    {
        Some("UNIQUE")
    } else if val.eq_ignore_ascii_case("RELIC") || matches!(val, "遗物" | "遺物") {
        Some("RELIC")
    } else {
        None
    }
}

fn normalize_state_line(trimmed: &str) -> Option<&'static str> {
    match trimmed {
        "Corrupted" | "已腐化" | "已汙染" | "已污染" => Some("Corrupted"),
        "Twice Corrupted" | "二次腐化" | "二次汙染" | "二次污染" => {
            Some("Twice Corrupted")
        }
        "Mirrored" | "已镜像" | "已鏡像" | "已複製" | "已复制" => Some("Mirrored"),
        "Sanctified" | "已圣化" | "已聖化" => Some("Sanctified"),
        "Unidentified" | "未鉴定" | "未鑑定" => Some("Unidentified"),
        "Split" | "已分割" => Some("Split"),
        _ => None,
    }
}

fn normalize_ascii_punctuation(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '０'..='９' => out.push((b'0' + (ch as u32 - '０' as u32) as u8) as char),
            '％' => out.push('%'),
            '＋' => out.push('+'),
            '－' | '−' => out.push('-'),
            '：' => out.push(':'),
            '，' => out.push(','),
            '（' => out.push('('),
            '）' => out.push(')'),
            '\u{3000}' | '\u{00A0}' => out.push(' '),
            other => out.push(other),
        }
    }
    out.replace("(增强)", "(augmented)")
        .replace("(強化)", "(augmented)")
        .replace("(强化)", "(augmented)")
        .replace("(未满足)", "(unmet)")
        .replace("(未滿足)", "(unmet)")
}

fn normalize_radius_value(val: &str) -> Option<&'static str> {
    let trimmed = val.trim();
    if trimmed.eq_ignore_ascii_case("Small") || matches!(trimmed, "小型" | "小") {
        Some("Small")
    } else if trimmed.eq_ignore_ascii_case("Medium") || matches!(trimmed, "中型" | "中") {
        Some("Medium")
    } else if trimmed.eq_ignore_ascii_case("Large") || matches!(trimmed, "大型" | "大") {
        Some("Large")
    } else if trimmed.eq_ignore_ascii_case("Very Large")
        || matches!(trimmed, "非常大" | "极大" | "極大" | "超大型" | "超大")
    {
        Some("Very Large")
    } else {
        None
    }
}

fn normalize_requirements_value(val: &str) -> String {
    let norm = normalize_ascii_punctuation(val.trim());
    norm.replace("需求等级", "Level")
        .replace("需求等級", "Level")
        .replace("等级", "Level")
        .replace("等級", "Level")
        .replace("力量", "Str")
        .replace("敏捷", "Dex")
        .replace("智慧", "Int")
        .replace("智力", "Int")
}

fn normalize_struct_line<'a>(
    trimmed: &str,
    in_requirements: bool,
    parsers: &[Rc<LineParser>],
    names: &impl Fn() -> &'a InputNameIndex,
) -> Option<String> {
    let (raw_key, raw_val) = trimmed.split_once([':', '：'])?;
    let key_trimmed = raw_key.trim();
    let val_trimmed = raw_val.trim();

    // Check ASCII English keys first so standard PoB lines stay intact.
    if key_trimmed.is_ascii() {
        if key_trimmed.eq_ignore_ascii_case("Radius")
            && let Some(radius) = normalize_radius_value(val_trimmed)
        {
            return Some(format!("Radius: {radius}"));
        }
        if matches!(key_trimmed, "Rune" | "Soul Core" | "Idol") {
            let resolved = names()
                .resolve_base(val_trimmed, false)
                .unwrap_or_else(|| val_trimmed.to_string());
            return Some(format!("Rune: {resolved}"));
        }
        if key_trimmed.eq_ignore_ascii_case("Requirements") {
            let val = normalize_requirements_value(val_trimmed);
            return Some(if val.is_empty() {
                "Requirements:".to_string()
            } else {
                format!("Requirements: {val}")
            });
        }
        if is_known_english_struct_key(key_trimmed) {
            let val = normalize_ascii_punctuation(val_trimmed);
            return Some(if val.is_empty() {
                format!("{key_trimmed}:")
            } else {
                format!("{key_trimmed}: {val}")
            });
        }
        return None;
    }

    // Localized structural keys (exact or after TC->SC conversion).
    let sc_key = traditional_to_simplified(key_trimmed);
    let lookup_key = sc_key.as_deref().unwrap_or(key_trimmed);

    if matches!(lookup_key, "符文" | "灵核" | "灵魂核心" | "神像" | "偶像") {
        let resolved = names()
            .resolve_base(val_trimmed, false)
            .unwrap_or_else(|| val_trimmed.to_string());
        return Some(format!("Rune: {resolved}"));
    }
    if lookup_key == "范围" {
        let radius = normalize_radius_value(val_trimmed).unwrap_or(val_trimmed);
        return Some(format!("Radius: {radius}"));
    }
    if lookup_key == "需求" {
        let val = normalize_requirements_value(val_trimmed);
        return Some(if val.is_empty() {
            "Requirements:".to_string()
        } else {
            format!("Requirements: {val}")
        });
    }
    if lookup_key == "备注" {
        return Some(format!("Note: {val_trimmed}"));
    }

    let canonical_key = match lookup_key {
        "物品类别" | "物品种类" => Some("Item Class"),
        "物品等级" => Some("Item Level"),
        "品质" => Some("Quality"),
        "需求等级" => Some("LevelReq"),
        "等级" => Some(if in_requirements { "Level" } else { "LevelReq" }),
        "力量" | "需求力量" => Some("Str"),
        "敏捷" | "需求敏捷" => Some("Dex"),
        "需求智慧" | "智慧" | "智力" => Some("Int"),
        "固有词缀" | "基底词缀" => Some("Implicits"),
        "插槽" => Some("Sockets"),
        "护甲" => Some("Armour"),
        "闪避值" => Some("Evasion Rating"),
        "闪避" => Some("Evasion"),
        "能量护盾" => Some("Energy Shield"),
        "结界" => Some("Ward"),
        "精魂" => Some("Spirit"),
        "格挡几率" | "格挡机率" => Some("Block Chance"),
        "物理伤害" => Some("Physical Damage"),
        "元素伤害" => Some("Elemental Damage"),
        "混沌伤害" => Some("Chaos Damage"),
        "暴击几率" | "暴击机率" => Some("Critical Hit Chance"),
        "每秒攻击次数" => Some("Attacks per Second"),
        "武器范围" => Some("Weapon Range"),
        "咒符插槽" | "护符插槽" => Some("Charm Slots"),
        "限装" => Some("Limited to"),
        "唯一 ID" | "唯一ID" => Some("Unique ID"),
        "需求职业" => Some("Requires Class"),
        _ => None,
    };

    if let Some(en_key) = canonical_key {
        let val = normalize_ascii_punctuation(val_trimmed);
        return Some(if val.is_empty() {
            format!("{en_key}:")
        } else {
            format!("{en_key}: {val}")
        });
    }

    // Catalyst quality keys (e.g. `品质 (生命词缀): +20%` -> `Quality (Life Modifiers): +20%`)
    // translate through the locale pack's own template table.
    let key_norm = normalize_ascii_punctuation(key_trimmed);
    let translated_key = translate_with_parsers(&key_norm, parsers).or_else(|| {
        traditional_to_simplified(&key_norm).and_then(|sc| translate_with_parsers(&sc, parsers))
    });
    if let Some(en_key) = translated_key
        && en_key.starts_with("Quality (")
        && en_key.ends_with(" Modifiers)")
    {
        let val = normalize_ascii_punctuation(val_trimmed);
        return Some(format!("{en_key}: {val}"));
    }

    None
}

fn is_known_english_struct_key(key: &str) -> bool {
    matches!(
        key,
        "Item Class"
            | "Item Level"
            | "Quality"
            | "LevelReq"
            | "Requires Level"
            | "Level"
            | "Str"
            | "Dex"
            | "Int"
            | "Implicits"
            | "Sockets"
            | "Armour"
            | "Evasion"
            | "Evasion Rating"
            | "Energy Shield"
            | "Ward"
            | "Runic Ward"
            | "Spirit"
            | "Block Chance"
            | "Block chance"
            | "Physical Damage"
            | "Elemental Damage"
            | "Chaos Damage"
            | "Critical Hit Chance"
            | "Critical Strike Chance"
            | "Attacks per Second"
            | "Weapon Range"
            | "Charm Slots"
            | "Limited to"
            | "Unique ID"
            | "Requires Class"
            | "Class"
            | "Catalyst"
            | "CatalystQuality"
            | "Note"
            | "Variant"
            | "Selected Variant"
            | "Version"
            | "Selected Version"
            | "League"
            | "Talisman Tier"
            | "Prefix"
            | "Suffix"
    ) || (key.starts_with("Quality (") && key.ends_with(" Modifiers)"))
}

/// Splits leading `{...}` PoB annotations and an optional trailing parenthesized
/// modifier tag (`(implicit)`, `（基底）`, `（已分裂）`, `（工艺）`, ...).
/// Localized source tags like `（已分裂）` are promoted to their PoB prefix
/// (`{fractured}`) so `ItemDraft` / `classify_display_lines` and calculation
/// agree on modifier source and bucket.
fn split_mod_decorations(trimmed: &str) -> (String, String, Option<&'static str>) {
    let mut rest = trimmed;
    let mut prefix_end = 0usize;
    // Tags may be separated by whitespace (`{crafted} {fractured}+20 ...`),
    // as `pobr_item` annotation parsing accepts.
    loop {
        let after = rest.trim_start();
        if !after.starts_with('{') {
            break;
        }
        let Some(close) = after.find('}') else {
            break;
        };
        prefix_end += rest.len() - after.len() + close + 1;
        rest = &after[close + 1..];
    }
    let mut prefix = trimmed[..prefix_end].to_string();
    let mut body = rest.trim();
    let mut suffix: Option<&'static str> = None;

    const TRAILING_TAGS: &[(&str, Option<&str>, Option<&str>)] = &[
        ("(implicit)", None, Some(" (implicit)")),
        ("（基底）", None, Some(" (implicit)")),
        ("(基底)", None, Some(" (implicit)")),
        ("（固有）", None, Some(" (implicit)")),
        ("(固有)", None, Some(" (implicit)")),
        ("(enchant)", Some("{enchant}"), None),
        ("（附魔）", Some("{enchant}"), None),
        ("(附魔)", Some("{enchant}"), None),
        ("（已附魔）", Some("{enchant}"), None),
        ("(已附魔)", Some("{enchant}"), None),
        ("(rune)", Some("{rune}"), None),
        ("（符文）", Some("{rune}"), None),
        ("(符文)", Some("{rune}"), None),
        ("(fractured)", Some("{fractured}"), None),
        ("（已分裂）", Some("{fractured}"), None),
        ("(已分裂)", Some("{fractured}"), None),
        ("（分裂）", Some("{fractured}"), None),
        ("(分裂)", Some("{fractured}"), None),
        ("(crafted)", Some("{crafted}"), None),
        ("（工艺）", Some("{crafted}"), None),
        ("(工艺)", Some("{crafted}"), None),
        ("（工藝）", Some("{crafted}"), None),
        ("(工藝)", Some("{crafted}"), None),
        ("(desecrated)", Some("{desecrated}"), None),
        ("（亵渎）", Some("{desecrated}"), None),
        ("(亵渎)", Some("{desecrated}"), None),
        ("（褻瀆）", Some("{desecrated}"), None),
        ("(褻瀆)", Some("{desecrated}"), None),
        ("(mutated)", Some("{mutated}"), None),
        ("（变异）", Some("{mutated}"), None),
        ("(变异)", Some("{mutated}"), None),
        ("（變異）", Some("{mutated}"), None),
        ("(變異)", Some("{mutated}"), None),
    ];

    // Strip any stacked trailing tags (e.g. `... (fractured)` or `... (implicit)`).
    loop {
        let mut matched = false;
        for &(tag, promote_prefix, keep_suffix) in TRAILING_TAGS {
            if let Some(before) = strip_suffix_ignore_ascii_case(body, tag) {
                body = before.trim_end();
                if let Some(p) = promote_prefix
                    && !prefix.contains(p)
                {
                    prefix.push_str(p);
                }
                if let Some(s) = keep_suffix {
                    suffix = Some(s);
                }
                matched = true;
                break;
            }
        }
        if !matched {
            break;
        }
    }

    (prefix, body.to_string(), suffix)
}

fn strip_suffix_ignore_ascii_case<'a>(text: &'a str, suffix: &str) -> Option<&'a str> {
    let len = suffix.len();
    if text.len() < len || !text.is_char_boundary(text.len() - len) {
        return None;
    }
    let tail = &text[text.len() - len..];
    tail.eq_ignore_ascii_case(suffix)
        .then_some(&text[..text.len() - len])
}

fn format_mod_line(prefix: &str, body: &str, suffix: Option<&str>) -> String {
    let mut out = String::with_capacity(prefix.len() + body.len() + suffix.map_or(0, str::len));
    out.push_str(prefix);
    out.push_str(body);
    if let Some(suffix) = suffix {
        out.push_str(suffix);
    }
    out
}

fn translate_with_parsers(text: &str, parsers: &[Rc<LineParser>]) -> Option<String> {
    parsers.iter().find_map(|parser| parser.parse_line(text))
}

fn translate_mod_body<'a>(
    body: &str,
    parsers: &[Rc<LineParser>],
    names: &impl Fn() -> &'a InputNameIndex,
) -> Option<String> {
    // Traditional Chinese needs no second pass here: `LineParser::parse_line`,
    // the bonded inner effect and skill-name resolution each fall back to
    // Simplified Chinese themselves, accepting only a real template or name.
    translate_with_parsers(body, parsers)
        .or_else(|| translate_bonded_line(body, parsers))
        .or_else(|| translate_grants_skill_line(body, names))
        .or_else(|| names().resolve_affinity(body))
}

/// Composes `Bonded: <effect>` when the prefix and inner effect mix languages
/// or use an alternate localized prefix (`羁绊：` / `纽带：` / `Bonded：`).
fn translate_bonded_line(body: &str, parsers: &[Rc<LineParser>]) -> Option<String> {
    let (raw_prefix, inner) = body.split_once([':', '：'])?;
    let fullwidth_separator = body[raw_prefix.len()..].starts_with('：');
    let prefix = raw_prefix.trim();
    let inner = inner.trim();
    if inner.is_empty() {
        return None;
    }
    let is_english_prefix = prefix.eq_ignore_ascii_case("Bonded");
    let is_local_prefix = matches!(prefix, "羁绊" | "纽带" | "羈絆" | "紐帶");
    if !is_english_prefix && !is_local_prefix {
        return None;
    }
    if let Some(en_inner) = translate_with_parsers(inner, parsers) {
        return Some(format!("Bonded: {en_inner}"));
    }
    // An all-English line only needs rewriting for a localized prefix or separator.
    if (is_local_prefix || fullwidth_separator)
        && let Some(en_inner) = parsers
            .iter()
            .find_map(|parser| parser.matches_english_numeric(inner))
    {
        return Some(format!("Bonded: {en_inner}"));
    }
    None
}

/// Splits `Level N <skill>` / `等级 N <skill>` / `N 级 <skill>` into the level
/// digits and the skill part.
fn split_skill_level(rest: &str) -> Option<(&str, &str)> {
    fn digits(text: &str) -> Option<(&str, &str)> {
        let len = text.bytes().take_while(u8::is_ascii_digit).count();
        (len > 0).then(|| text.split_at(len))
    }
    let after_word = rest
        .get(..6)
        .filter(|word| word.eq_ignore_ascii_case("Level "))
        .map(|_| &rest[6..])
        .or_else(|| rest.strip_prefix("等级"))
        .or_else(|| rest.strip_prefix("等級"));
    let (level, skill) = match after_word {
        Some(after) => digits(after.trim_start())?,
        None => {
            let (level, after) = digits(rest)?;
            let after = after.trim_start();
            (
                level,
                after
                    .strip_prefix("级")
                    .or_else(|| after.strip_prefix("級"))?,
            )
        }
    };
    let skill = skill.trim();
    (!skill.is_empty()).then_some((level, skill))
}

/// Handles `Grants Skill: Level N <skill>` / `获得技能: 等级 N <skill>` /
/// `获得技能：N 级 <skill>` with mixed-language or Traditional Chinese skill names.
fn translate_grants_skill_line<'a>(
    body: &str,
    names: &impl Fn() -> &'a InputNameIndex,
) -> Option<String> {
    let (prefix, rest) = body.split_once([':', '：'])?;
    let prefix = prefix.trim();
    let is_english = prefix.eq_ignore_ascii_case("Grants Skill");
    let is_local = matches!(prefix, "获得技能" | "獲得技能" | "赋予技能" | "賦予技能");
    if !is_english && !is_local {
        return None;
    }
    let rest = normalize_ascii_punctuation(rest.trim());
    let (level, skill_part) = split_skill_level(&rest)?;
    // Pure English skill lines are already canonical; avoid unnecessary rewrites.
    if is_english && body.is_ascii() && rest.starts_with("Level ") {
        return None;
    }
    let canonical_skill = names().resolve_skill(skill_part)?;
    Some(format!("Grants Skill: Level {level} {canonical_skill}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names() -> InputNameIndex {
        let english_bases: HashSet<String> = ["Sapphire Ring".to_string()].into();
        InputNameIndex {
            english_base_chars: english_bases.iter().flat_map(|n| n.chars()).collect(),
            english_bases_desc: english_bases.iter().cloned().collect(),
            english_bases,
            skill_by_localized: [("三位一体".to_string(), "Trinity".to_string())].into(),
            english_skills: ["Trinity".to_string()].into(),
            english_skills_ci: [("trinity".to_string(), Some("Trinity".to_string()))].into(),
            ..Default::default()
        }
    }

    fn zh_parser() -> Rc<LineParser> {
        let pack = pobr_i18n::LocalePack::from_files(
            "zh-CN",
            [(
                pobr_i18n::STAT_LINES_FILE,
                r#"[{"src":"+{0} 最大生命","en":"+{0} to maximum Life"}]"#,
            )],
        )
        .unwrap();
        Rc::new(LineParser::new(&[&pack], []).unwrap())
    }

    #[test]
    fn canonical_input_skips_every_locale_table() {
        assert!(is_canonical_input(
            "Rarity: RARE\nX\n+10 to Strength",
            false
        ));
        assert!(!is_canonical_input("Rarity: RARE\n+10 to Strength", true));
        for raw in [
            "item class: Rings\nRarity: MAGIC",
            "Item Class：Rings\nRarity: MAGIC",
            "Item Level: ８１",
            "Quality: \u{2212}5%",
            "Item\u{3000}Level: 81",
            "+50 生命上限",
        ] {
            assert!(!is_canonical_input(raw, false), "{raw:?}");
        }
    }

    #[test]
    fn english_clipboard_magic_item_folds_its_second_base_line() {
        let index = names();
        let raw = "Item Class: Rings\nRarity: Magic\nHealthy Sapphire Ring of Mirth\nSapphire Ring\n+10 to Strength";
        let out = normalize_input_text(raw, &[], &|| &index, false);
        assert_eq!(out.text, "Rarity: Magic\nSapphire Ring\n+10 to Strength");
        let spans: Vec<_> = out.line_spans.iter().map(|s| (s.start, s.end)).collect();
        assert_eq!(spans, [(1, 2), (2, 4), (4, 5)]);
    }

    #[test]
    fn mod_decorations_accept_whitespace_between_tags() {
        let (prefix, body, suffix) = split_mod_decorations("{crafted} {range:0.5}+20 to Strength");
        assert_eq!(prefix, "{crafted} {range:0.5}");
        assert_eq!(body, "+20 to Strength");
        assert_eq!(suffix, None);
        let (prefix, body, _) = split_mod_decorations("{crafted} +20 to Strength （已分裂）");
        assert_eq!(
            (prefix.as_str(), body.as_str()),
            ("{crafted}{fractured}", "+20 to Strength")
        );
    }

    #[test]
    fn granted_skill_levels_accept_every_client_order() {
        let index = names();
        let names = || &index;
        for (line, expected) in [
            (
                "获得技能: 等级 5 三位一体",
                Some("Grants Skill: Level 5 Trinity"),
            ),
            (
                "获得技能：5 级 三位一体",
                Some("Grants Skill: Level 5 Trinity"),
            ),
            (
                "獲得技能：５ 級 三位一體",
                Some("Grants Skill: Level 5 Trinity"),
            ),
            (
                "Grants Skill: Level 5 三位一体",
                Some("Grants Skill: Level 5 Trinity"),
            ),
            (
                "grants skill: LEVEL 3 trinity",
                Some("Grants Skill: Level 3 Trinity"),
            ),
            (
                "Grants Skill：Level 3 Trinity",
                Some("Grants Skill: Level 3 Trinity"),
            ),
            ("Grants Skill: Level 5 Trinity", None),
            ("获得技能: 三位一体", None),
            ("获得技能: 5 级", None),
        ] {
            assert_eq!(
                translate_grants_skill_line(line, &names).as_deref(),
                expected,
                "{line}"
            );
        }
    }

    #[test]
    fn bonded_lines_rewrite_only_localized_prefixes_or_separators() {
        let parsers = [zh_parser()];
        for (line, expected) in [
            ("羁绊：+60 最大生命", Some("Bonded: +60 to maximum Life")),
            (
                "羈絆：+60 to maximum Life",
                Some("Bonded: +60 to maximum Life"),
            ),
            ("Bonded: +60 最大生命", Some("Bonded: +60 to maximum Life")),
            (
                "Bonded：+60 to maximum Life",
                Some("Bonded: +60 to maximum Life"),
            ),
            ("Bonded: +60 to maximum Life", None),
            ("羁绊：未知效果", None),
        ] {
            assert_eq!(
                translate_bonded_line(line, &parsers).as_deref(),
                expected,
                "{line}"
            );
        }
    }

    #[test]
    fn traditional_mod_lines_translate_once_through_the_parser_fallback() {
        let index = names();
        let parsers = [zh_parser()];
        assert_eq!(
            translate_mod_body("+60 最大生命", &parsers, &|| &index).as_deref(),
            Some("+60 to maximum Life")
        );
        assert_eq!(
            translate_mod_body("測試用未知詞綴", &parsers, &|| &index),
            None
        );
    }

    #[test]
    fn localized_affinity_lines_normalize_and_ignore_non_affinities() {
        let english_bases: HashSet<String> = ["Diamond".to_string()].into();
        let mut affinity_by_localized = HashMap::new();
        for (alias, canonical) in [
            ("获得 高阶熔火亲和", "Grants Greater Molten Affinity"),
            ("获得高阶熔火亲和", "Grants Greater Molten Affinity"),
            ("獲得高階守護親和", "Grants Greater Aegis Affinity"),
            ("获得 高阶护盾亲和", "Grants Greater Aegis Affinity"),
            ("获得高阶护盾亲和", "Grants Greater Aegis Affinity"),
            ("冲突亲和", "Grants Greater Molten Affinity"),
            ("冲突亲和", "Grants Greater Aegis Affinity"),
        ] {
            insert_unique_alias(&mut affinity_by_localized, alias.to_string(), canonical);
        }
        let index = InputNameIndex {
            english_base_chars: english_bases.iter().flat_map(|n| n.chars()).collect(),
            english_bases_desc: english_bases.iter().cloned().collect(),
            english_bases,
            base_by_localized: [("宝钻".to_string(), "Diamond".to_string())].into(),
            localized_bases_desc: vec![("宝钻".to_string(), "Diamond".to_string())],
            english_affinities: [
                "Greater Molten Affinity".to_string(),
                "Greater Aegis Affinity".to_string(),
            ]
            .into(),
            affinity_by_localized,
            ..Default::default()
        };

        for (line, expected) in [
            ("获得 高阶熔火亲和", Some("Grants Greater Molten Affinity")),
            ("获得高阶熔火亲和", Some("Grants Greater Molten Affinity")),
            ("獲得 高階熔火親和", Some("Grants Greater Molten Affinity")),
            ("獲得高階熔火親和", Some("Grants Greater Molten Affinity")),
            ("獲得 高階守護親和", Some("Grants Greater Aegis Affinity")),
            ("获得 高阶护盾亲和", Some("Grants Greater Aegis Affinity")),
            (
                "获得 Greater Molten Affinity",
                Some("Grants Greater Molten Affinity"),
            ),
            ("Grants Greater Molten Affinity", None),
            ("冲突亲和", None),
            ("苍白王谕", None),
        ] {
            assert_eq!(index.resolve_affinity(line).as_deref(), expected, "{line}");
        }

        let raw = "物品类别: 珠宝\n稀有度：传奇\n苍白王谕\n宝钻\n--------\n获得 高阶熔火亲和\n获得高阶护盾亲和";
        let out = normalize_input_text(raw, &[], &|| &index, false);
        assert_eq!(
            out.text,
            "Rarity: UNIQUE\n苍白王谕\nDiamond\n--------\nGrants Greater Molten Affinity\nGrants Greater Aegis Affinity"
        );
    }
}
