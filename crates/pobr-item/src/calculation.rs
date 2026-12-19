//! Raw item text block parsing: PoB-style English export text → [`Item`].
//!
//! Splits a multi-line PoB item text (first-line `Rarity:` / name / base /
//! several `--------`-separated sections / `Item Level:` / `Implicits: N` /
//! modifier lines / `{crafted}` enchant markers) into a structured [`Item`],
//! filling in the three section fields [`Item::implicit_texts`] /
//! [`Item::modifier_texts`] (explicit) / [`Item::enchant_texts`].
//!
//! This module **only splits text into sections**, it doesn't parse modifier
//! semantics — the resulting [`Item`] can be fed into the engine's modifier
//! rules and source attribution.
//!
//! ## Supported format subset
//!
//! Currently covers the common export structure from PoB / in-game copy:
//!
//! ```text
//! Rarity: RARE                 ← required, determines ItemRarity
//! <display name>                ← RARE/MAGIC/UNIQUE: the rare name; NORMAL: same as base
//! <base name>                   ← only present for RARE/MAGIC/UNIQUE
//! --------
//! Quality: +20% (augmented)    ← optional, the percentage becomes quality
//! --------
//! Item Level: 84               ← optional metadata section (along with Requirements/Armour/Sockets…)
//! --------
//! Implicits: 1                 ← optional, tells how many of the following lines are implicit
//! +30% to Fire Resistance      ← an implicit line
//! --------
//! +40 to maximum Life          ← an explicit line (any other non-metadata, non-implicit line)
//! ```
//!
//! Enchant lines are marked with a `{crafted}` / `{enchant}` prefix, which is
//! stripped before they land in [`Item::enchant_texts`]. Modifier lines that
//! can't be classified as metadata / implicit / enchant are all treated as
//! explicit.
//!
//! ## Export annotation stripping
//!
//! PoB-exported modifier lines often carry the following meta-annotations,
//! which must be stripped before being fed to `mod_parser`:
//!
//! | Format | Example | Notes |
//! |------|------|------|
//! | `{key:value}` / `{key}` | `{range:0.5}`, `{crafted}` | PoB internal annotation; the `{crafted}` / `{enchant}` prefix is used for section classification |
//! | ` (lowercase)` | ` (augmented)`, ` (fractured)` | an all-lowercase parenthetical annotation |
//! | `(tier: N)` | `(tier: 3)` | an affix tier annotation |
//! | `[word]` | `[augmented]`, `[crafted]` | a bracketed annotation |
//! | `value(min-max)` | `4(2-4)%` | a displayed roll followed by its tier range; keep the displayed value |
//!
//! See [`strip_pob_annotations`] for the stripping logic; the `{crafted}` /
//! `{enchant}` prefix is only stripped after section classification.
//!
//! ## Left for later (TODO)
//!
//! - Non-English exports must be normalized before calling this parser.
//! - A missing `Implicits: N` header degrades to "no implicits" (PoB exports usually include this header).

use pobr_data::prelude::*;
use regex::Regex;
use std::borrow::Cow;
use std::sync::LazyLock;

use crate::ParsedItem;
use crate::annotations::{leading_annotations, parse_mod_line};
use crate::selection::{ItemSelection, annotation};
use crate::text::{ItemLine, StateLine, consume_implicit, has_title, rarity_value, state_line};

/// Structural errors from parsing raw item text. Unrecognized **modifier
/// lines** aren't among these — they're kept as explicit (PoB2 compatibility
/// requires preserving the raw text block), never dropped or errored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ItemTextError {
    /// The input is empty or only whitespace.
    Empty,
    /// Missing the first-line `Rarity:` header, so rarity can't be determined.
    MissingRarity,
    /// The `Rarity:` header's value isn't recognized (not normal/magic/rare/unique).
    UnknownRarity(String),
    /// Missing a base name (no name line follows `Rarity:`).
    MissingBase,
}

impl std::fmt::Display for ItemTextError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Empty => write!(f, "empty item text"),
            Self::MissingRarity => write!(f, "missing `Rarity:` header"),
            Self::UnknownRarity(value) => write!(f, "unknown rarity: {value}"),
            Self::MissingBase => write!(f, "missing item base name"),
        }
    }
}

impl std::error::Error for ItemTextError {}

/// Parses a PoB-style item text block into a structured [`Item`].
///
/// Modifiers are split by section: the first `Implicits: N` modifier lines
/// consume the implicit span, including lines routed to enchant by a
/// `{crafted}` / `{enchant}` / `{rune}` prefix. Other lines past that span are
/// explicit. Metadata lines
/// (`Item Level:` / `Requirements:` / `Quality:`, etc.) don't enter any
/// modifier section.
///
/// Structural errors (empty input / missing Rarity / missing base) return
/// [`Err`]; unrecognized modifier lines are kept as explicit, without erroring.
pub fn parse_item_text(raw: &str) -> Result<Item, ItemTextError> {
    ParsedItem::parse(raw).clipboard_calculation()
}

/// Parses a `<Item>` text block embedded in PoB Build XML.
///
/// Difference from the clipboard format ([`parse_item_text`]): PoB Build
/// XML's item text block **has no `--------` section separators** — implicit
/// / explicit are split purely by the `Implicits: N` header count. Typical layout:
///
/// ```text
/// Rarity: RARE                  ← first line, determines rarity
/// Plague Core                   ← display name (RARE/MAGIC/UNIQUE)
/// Siege Crossbow                ← base (for NORMAL, the first line is already the base; MAGIC often has no separate base line)
/// Unique ID: …                  ← start of the metadata block
/// Item Level: 81
/// Quality: 20
/// Sockets: S S
/// Rune: …                       ← names an already-socketed rune (its modifiers are listed separately with a {rune} prefix)
/// LevelReq: 79
/// Implicits: 5                  ← the next 5 lines (may include {enchant}{rune}) are implicit
/// {enchant}{rune}…              ← a rune / enchant implicit (goes to the enchant section)
/// {fractured}…                  ← explicit ({tag} prefixes are stripped by strip_pob_annotations)
/// ```
///
/// As in the clipboard format, lines with a
/// `{crafted}` / `{enchant}` / `{rune}` prefix → the enchant section, while
/// still consuming a position in `Implicits: N`. Unmarked lines within that
/// span go to implicit; later ones go to explicit. Preserve these boundaries:
/// dedicated readers can require adjacent lines in the same section.
///
/// Structural errors (empty input / missing `Rarity:` / missing base) return
/// [`Err`]; individual modifier text that can't be parsed is still kept as a
/// string (handled downstream by `mod_parser`'s skip-and-collect).
/// Clipboard blocks with section separators are dispatched to [`parse_item_text`].
pub fn parse_pob_xml_item(raw: &str) -> Result<Item, ItemTextError> {
    ParsedItem::parse(raw).calculation()
}

impl ParsedItem<'_> {
    /// Produces the calculation view, detecting clipboard sections when present.
    /// Unlike the edit view, it filters inactive variants and resolves ranges.
    pub fn calculation(&self) -> Result<Item, ItemTextError> {
        if self.lines.iter().any(|line| line.is_separator()) {
            return self.clipboard_calculation();
        }
        let first = self.lines.first().ok_or(ItemTextError::Empty)?;
        let rarity = parse_rarity(first.text)?;

        // The XML format puts one name on NORMAL/MAGIC items and up to two on
        // RARE/UNIQUE/RELIC items. Known metadata or state ends the header early.
        let max_names = if has_title(rarity_value(first.text).unwrap_or_default().trim()) {
            2
        } else {
            1
        };
        let mut end = 1 + self.lines[1..]
            .iter()
            .take(max_names)
            .take_while(|line| !is_xml_metadata_line(line.text) && !is_item_state(line.text))
            .count();
        let base = parse_base(&self.lines[1..end], rarity)?;
        // Older editor templates repeated a utility base as both name and base.
        if max_names == 1
            && end == 2
            && self
                .lines
                .get(end)
                .is_some_and(|line| line.text == self.lines[1].text)
        {
            end += 1;
        }
        Ok(self.project_calculation(rarity, base, std::iter::once(&self.lines[end..])))
    }

    fn clipboard_calculation(&self) -> Result<Item, ItemTextError> {
        let mut sections = self.sections();
        let header = sections.next().ok_or(ItemTextError::Empty)?;
        let rarity = parse_rarity(header[0].text)?;
        let base = parse_base(&header[1..], rarity)?;
        Ok(self.project_calculation(rarity, base, sections))
    }

    fn project_calculation<'a>(
        &self,
        rarity: ItemRarity,
        base: ItemBaseId,
        sections: impl Iterator<Item = &'a [ItemLine<'a>]>,
    ) -> Item {
        let selection = ItemSelection::from_lines(&self.lines);
        let has_implicits_header = self
            .lines
            .iter()
            .any(|line| implicits_header(line.text).is_some());
        let mut seen_implicits_header = false;
        let mut has_selection_headers = false;
        let mut item = Item {
            base,
            rarity,
            quality: 0,
            corrupted: false,
            implicit_texts: Vec::new(),
            modifier_texts: Vec::new(),
            enchant_texts: Vec::new(),
            rolled_defence: RolledDefence::default(),
            socketed: Vec::new(),
            parsed_stats: Vec::new(),
            mod_line_meta: Vec::new(),
        };
        let mut resistance_rolls: Vec<(usize, usize)> = Vec::new();
        let crafted = self.lines.iter().any(|line| line.text == "Crafted: true");
        let mut implicit_remaining = 0;
        let mut runic_ward_seen = false;
        let mut mod_lines = Vec::new();
        for section in sections {
            // Legacy calculation semantics use the last valid Implicits header
            // anywhere within the section (all of the body for separatorless XML).
            // The editor instead applies a header from its position onwards.
            for &ItemLine { text: line, .. } in section {
                if let Some(value) = quality_from_line(line) {
                    item.quality = value;
                } else if let Some(count) = implicits_header(line) {
                    seen_implicits_header = true;
                    implicit_remaining = count;
                } else if accumulate_rolled_defence(
                    line,
                    &mut item.rolled_defence,
                    &mut runic_ward_seen,
                ) || accumulate_socketed(line, &mut item.socketed)
                {
                    // A rolled defence value or socket is not a modifier.
                } else if is_item_state(line) {
                    item.corrupted |= matches!(
                        state_line(line),
                        Some(StateLine::Corrupted | StateLine::TwiceCorrupted)
                    );
                } else if is_xml_metadata_line(line) {
                    has_selection_headers |= is_selection_header(line);
                } else if has_implicits_header
                    && !seen_implicits_header
                    && has_selection_headers
                    && let Some(base_name) = variant_base_line_name(line)
                {
                    if selection.accepts(line) && !base_name.is_empty() {
                        item.base = ItemBaseId::from(base_name.as_str());
                    }
                } else {
                    mod_lines.push(line);
                }
            }
            for line in mod_lines.drain(..) {
                // Enchant/rune lines and inactive variants still consume a
                // serialized implicit position before being routed/filtered.
                let implicit = consume_implicit(&mut implicit_remaining);
                if !selection.accepts(line) {
                    continue;
                }
                let (body, is_enchant) = strip_enchant_marker(line);
                let mut line_crafted = false;
                let mut line_enchant = false;
                let mut line_rune = false;
                let mut line_desecrated = false;
                let mut line_fractured = false;
                let mut line_tags: Vec<String> = Vec::new();
                for (tag, _) in leading_annotations(line) {
                    match tag {
                        "crafted" => line_crafted = true,
                        "enchant" => line_enchant = true,
                        "rune" => line_rune = true,
                        "desecrated" => line_desecrated = true,
                        "fractured" => line_fractured = true,
                        _ => {
                            if let Some(tags) = tag.strip_prefix("tags:") {
                                for t in tags.split(',') {
                                    let t = t.trim();
                                    if !t.is_empty() {
                                        line_tags.push(t.to_ascii_lowercase());
                                    }
                                }
                            }
                        }
                    }
                }
                let text = strip_pob_annotations(body);
                let range = annotation(line, "range")
                    .and_then(crate::parse_finite_f64)
                    .unwrap_or(1.0)
                    .clamp(0.0, 1.0);
                let roll = crate::apply_range::apply_range(&text, range);
                // AlloyEffectOfResistanceMods1 targets explicit affixes tagged
                // resistance. A tier range or crafted template is a raw roll.
                // Clipboard current(min-max) and final exported numbers already
                // include local effects. Never infer tags from the output stat.
                let is_resistance_roll = !implicit
                    && !is_enchant
                    && (crafted || text != roll)
                    && line_tags
                        .iter()
                        .any(|t| t.eq_ignore_ascii_case("resistance"))
                    && !line.contains("{unscalable}")
                    && !text.starts_with("Grants Skill:");
                let text = roll;
                let section = if is_enchant {
                    item.enchant_texts.push(text.clone());
                    pobr_data::item::ItemModSectionKind::Enchant
                } else if implicit {
                    item.implicit_texts.push(text.clone());
                    pobr_data::item::ItemModSectionKind::Implicit
                } else {
                    if is_resistance_roll {
                        resistance_rolls
                            .push((item.modifier_texts.len(), item.mod_line_meta.len()));
                    }
                    item.modifier_texts.push(text.clone());
                    pobr_data::item::ItemModSectionKind::Explicit
                };
                if line_crafted
                    || line_enchant
                    || line_rune
                    || line_desecrated
                    || line_fractured
                    || !line_tags.is_empty()
                {
                    item.mod_line_meta.push(pobr_data::item::ItemModLineMeta {
                        section,
                        text,
                        crafted: line_crafted,
                        enchant: line_enchant,
                        rune: line_rune,
                        desecrated: line_desecrated,
                        fractured: line_fractured,
                        tags: line_tags,
                    });
                }
            }
        }
        if !resistance_rolls.is_empty() {
            let percent: u32 = item
                .modifier_texts
                .iter()
                .chain(&item.enchant_texts)
                .filter_map(|line| resistance_magnitude(line))
                .fold(0u32, u32::saturating_add);
            if percent > 0 {
                for (modifier_idx, meta_idx) in resistance_rolls {
                    let old_text = &item.modifier_texts[modifier_idx];
                    if resistance_magnitude(old_text).is_none() {
                        let scaled = crate::local::scale_magnitude(old_text, percent);
                        item.modifier_texts[modifier_idx] = scaled.clone();
                        item.mod_line_meta[meta_idx].text = scaled;
                    }
                }
            }
        }
        item
    }
}

/// Mods.AlloyEffectOfResistanceMods1 (heist_enchantment_resistance_mod_effect_+%).
pub fn resistance_magnitude(line: &str) -> Option<u32> {
    crate::parse_finite_f64(
        line.strip_suffix("% increased Explicit Resistance Modifier magnitudes")?,
    )
    .filter(|value| *value >= 0.0)
    .map(|value| value.round() as u32)
}

/// Determines whether a line is metadata / not a modifier line, for PoB Build XML item blocks.
///
/// Builds on [`is_metadata_line`] by adding headers unique to PoB Build XML:
/// `Rune:` / `Sockets:` / `Implicits:` / variant / limit / affix-grouping
/// headers, etc. — the clipboard format never has these, so they aren't
/// folded into the shared set.
fn is_xml_metadata_line(line: &str) -> bool {
    const XML_PREFIXES: &[&str] = &[
        "Base Type Id:",
        "Rune:",
        "Soul Core:",
        "Idol:",
        "Sockets:",
        "Implicits:",
        "Selected Variant",
        "Selected Alt Variant",
        "Selected Version:",
        "Selected Base Variant:",
        "Version:",
        "Base Variant:",
        "Variant:",
        "Has Alt Variant",
        "Radius:",
        "Talisman Tier:",
        "Limited to:",
        "Requires",
        "Crafted:",
        "League:",
        "Prefix:",
        "Suffix:",
        "Catalyst:",
        "CatalystQuality:",
        "Source:",
    ];
    is_metadata_line(line) || XML_PREFIXES.iter().any(|prefix| line.starts_with(prefix))
}

fn is_selection_header(line: &str) -> bool {
    line.starts_with("Variant:")
        || line.starts_with("Version:")
        || line.starts_with("Base Variant:")
        || line.starts_with("Selected Variant Group:")
}

fn variant_base_line_name(line: &str) -> Option<String> {
    let (ann, text) = parse_mod_line(line);
    if !ann.rune
        && !ann.enchant
        && (ann.bases.is_some()
            || ann.variants.is_some()
            || ann.versions.is_some()
            || ann.groups.is_some())
    {
        Some(text)
    } else {
        None
    }
}

/// Reads and parses the `Rarity:` header from the first line.
fn parse_rarity(line: &str) -> Result<ItemRarity, ItemTextError> {
    let value = rarity_value(line)
        .ok_or(ItemTextError::MissingRarity)?
        .trim();

    match value.to_ascii_lowercase().as_str() {
        "normal" => Ok(ItemRarity::Normal),
        "magic" => Ok(ItemRarity::Magic),
        "rare" => Ok(ItemRarity::Rare),
        // PoB2 exports a foil unique as RELIC and treats it as a unique
        // everywhere else (vendor Item.lua:446); only its colour differs.
        "unique" | "relic" => Ok(ItemRarity::Unique),
        other => Err(ItemTextError::UnknownRarity(other.into())),
    }
}

/// Parses the base name from the first section's name lines.
///
/// NORMAL: the first line after `Rarity:` is already the base; RARE/MAGIC/
/// UNIQUE: the first line is the rare/magic/unique display name, and the
/// second line is the base; when there's only one name line, that line is
/// used as a fallback (magic item bases are often embedded in the name —
/// left as a TODO to refine).
fn parse_base(names: &[ItemLine<'_>], rarity: ItemRarity) -> Result<ItemBaseId, ItemTextError> {
    let first = names.first().ok_or(ItemTextError::MissingBase)?;
    let base = match rarity {
        ItemRarity::Normal => first,
        _ => names.get(1).unwrap_or(first),
    };
    Ok(ItemBaseId::from(base.text))
}

/// Parses `Quality: +20% (augmented)` → `20`. Returns `None` for non-Quality lines.
fn quality_from_line(line: &str) -> Option<u8> {
    let rest = line.strip_prefix("Quality:")?.trim();
    let digits: String = rest
        .chars()
        .skip_while(|c| !c.is_ascii_digit())
        .take_while(|c| c.is_ascii_digit())
        .collect();
    digits.parse::<u8>().ok()
}

/// Parses `Implicits: N` → `N`. Returns `None` for lines that aren't this header.
fn implicits_header(line: &str) -> Option<usize> {
    let rest = line.strip_prefix("Implicits:")?.trim();
    rest.parse::<usize>().ok()
}

/// Parses **rolled defence value** lines from PoB-exported item text
/// (`Armour: 4018` / `Evasion: 192` / `Energy Shield: 26`), accumulating them into `out`.
///
/// These display values already include the item's local modifiers. Armour,
/// evasion and energy shield are recomputed when the base is known, with these
/// fields retained as a fallback for unknown bases. Returns `true` when the line
/// was recognized as a defence line.
fn accumulate_rolled_defence(
    line: &str,
    out: &mut RolledDefence,
    runic_ward_seen: &mut bool,
) -> bool {
    let parse_num = |rest: &str| -> Option<f64> {
        // Tolerates parenthetical annotations / ranges (e.g. `Armour: 100 (augmented)`): takes the first number token.
        rest.split_whitespace()
            .next()
            .and_then(crate::parse_finite_f64)
    };
    if let Some(rest) = line.strip_prefix("Armour:") {
        if let Some(n) = parse_num(rest) {
            out.armour = Some(out.armour.unwrap_or(0.0) + n);
            return true;
        }
    } else if let Some(rest) = line.strip_prefix("Evasion Rating:") {
        if let Some(n) = parse_num(rest) {
            out.evasion = Some(out.evasion.unwrap_or(0.0) + n);
            return true;
        }
    } else if let Some(rest) = line.strip_prefix("Evasion:") {
        if let Some(n) = parse_num(rest) {
            out.evasion = Some(out.evasion.unwrap_or(0.0) + n);
            return true;
        }
    } else if let Some(rest) = line.strip_prefix("Energy Shield:") {
        if let Some(n) = parse_num(rest) {
            out.energy_shield = Some(out.energy_shield.unwrap_or(0.0) + n);
            return true;
        }
    } else if let Some(rest) = line.strip_prefix("Spirit:") {
        if let Some(n) = parse_num(rest) {
            // The `Spirit: N` line on sceptres (PoB2 `item.spiritValue`,
            // Item.lua:523) — already includes this item's local Spirit
            // modifier folded in (13-G11).
            out.spirit = Some(out.spirit.unwrap_or(0.0) + n);
            return true;
        }
    } else if let Some(rest) = line.strip_prefix("Runic Ward:") {
        if let Some(n) = parse_num(rest) {
            // `Runic Ward: N` takes precedence over `Ward: N` regardless of line order.
            *runic_ward_seen = true;
            out.ward = Some(n);
            return true;
        }
    } else if let Some(rest) = line.strip_prefix("Ward:")
        && let Some(n) = parse_num(rest)
    {
        if !*runic_ward_seen {
            out.ward = Some(n);
        }
        return true;
    }
    false
}

/// A socket line (`Rune: <name>` / `Soul Core: <name>` / `Idol: <name>`): one socket of the
/// item and what it holds. Returns `false` for any other line. An empty socket
/// (`None`, or no name) is recognized and adds nothing. What a socket holds
/// gives the item modifiers, which the text lists separately with a `{rune}`
/// marker; the name itself is not a modifier.
fn accumulate_socketed(line: &str, out: &mut Vec<String>) -> bool {
    let Some(name) = line
        .strip_prefix("Rune:")
        .or_else(|| line.strip_prefix("Soul Core:"))
        .or_else(|| line.strip_prefix("Idol:"))
    else {
        return false;
    };
    let name = name.trim();
    if !name.is_empty() && !name.eq_ignore_ascii_case("None") {
        out.push(name.to_string());
    }
    true
}

/// Determines whether a line is metadata (not counted as a modifier). Matches known `Key:` prefixes.
fn is_metadata_line(line: &str) -> bool {
    const METADATA_PREFIXES: &[&str] = &[
        "Item Level:",
        "Requirements:",
        "Level:",
        "Str:",
        "Dex:",
        "Int:",
        "Sockets:",
        "Armour:",
        "Evasion:",
        "Evasion Rating:",
        "Energy Shield:",
        "Spirit:",
        "Ward:",
        "Runic Ward:",
        "Block:",
        "Charm Slots:",
        "Quality:",
        "LevelReq:",
        "Unique ID:",
        "Item ID:",
        "Note:",
    ];
    line.strip_prefix("Quality (")
        .and_then(|quality| quality.split_once(":"))
        .is_some_and(|(kind, _)| kind.ends_with(" Modifiers)"))
        || METADATA_PREFIXES
            .iter()
            .any(|prefix| line.starts_with(prefix))
}

/// State lines must match in full: "Corrupted Blood cannot be inflicted on
/// you" is a modifier, not the "Corrupted" item state.
fn is_item_state(line: &str) -> bool {
    state_line(line).is_some() || matches!(line, "Desecrated Prefix" | "Desecrated Suffix")
}

/// Strips meta-annotations from PoB-exported modifier lines, leaving clean text that `mod_parser` can parse.
///
/// Stripped in the same order as PoB2's `Item.lua`:
///
/// 1. `{key:value}` / `{key}` curly-brace annotations (`{range:0.5}`,
///    `{variant:1}`, etc.). Corresponds to PoB2's Lua regex:
///    `{(%a*):?([^}]*)}` → `""`.
/// 2. ` (lowercase)` all-lowercase parenthetical annotations (` (augmented)`,
///    ` (crafted)`, ` (fractured)`). Corresponds to PoB2's Lua regex:
///    ` %((%l+)%)` → `""`.
/// 3. `(tier: N)` affix tier annotations (contains digits/colon, not covered by the above rules).
/// 4. `[word]` bracketed annotations (` [augmented]`, `[crafted]`).
/// 5. `value(min-max)` displayed-roll ranges, retaining the displayed value.
///
/// Source: PoB2 `src/Classes/Item.lua`'s `BuildAndParseRaw` function, lines 708-734, 926 and
/// 1179-1232.
pub fn strip_pob_annotations(text: &str) -> String {
    // 1. Strip curly-brace annotations: {key:value} or {key}.
    //    Corresponds to PoB2 Lua `{(%a*):?([^}]*)}` → `""` (Item.lua:708).
    let s = strip_paired_delim(text, '{', '}', false);

    // 2. Strip all-lowercase parenthetical annotations: " (augmented)" / " (fractured)" etc.
    //    Corresponds to PoB2 Lua ` %((%l+)%)` → `""` (Item.lua:729).
    let s = strip_lowercase_parens(&s);

    // 3. Strip "(tier: N)" / "(tier:N)" annotations (contains digits / colon, not matched by step 2).
    //    A PoB export format not in PoB2's standard Lua path, but seen in some exports.
    let s = strip_tier_annotations(&s);

    // 4. Strip bracketed annotations: " [augmented]" / "[crafted]" etc.
    //    Some third-party tools use this bracketed format in their exports.
    let s = strip_paired_delim(&s, '[', ']', true);

    // 5. Advanced clipboard text includes the actual roll immediately before
    //    its tier range. Remove only that annotation before XML range
    //    substitution, otherwise `4(2-4)` becomes `44`. Bare ranges such as
    //    `+(40-60)` must remain available to the caller's `{range:...}`
    //    selection. Corresponds to PoB2 Lua
    //    `(%-?%d+%.?%d*)%(%-?%d+%.?%d*%-%-?%d+%.?%d*%)` → `"%1"` (Item.lua:1232).
    static DISPLAYED_ROLL: LazyLock<Regex> = LazyLock::new(|| {
        const NUM: &str = r"[+-]?(?:[0-9]+(?:\.[0-9]+)?|\.[0-9]+)";
        ascii_regex(
            &format!(r"({NUM})\({NUM}-{NUM}\)"),
            "constant displayed-roll pattern",
        )
    });
    DISPLAYED_ROLL.replace_all(s.trim(), "$1").into_owned()
}

fn strip_paired_delim(s: &str, open: char, close: char, strip_leading_space: bool) -> Cow<'_, str> {
    if !s.contains(open) {
        return Cow::Borrowed(s);
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(open_idx) = rest.find(open) {
        let Some(close_rel) = rest[open_idx..].find(close) else {
            break;
        };
        out.push_str(&rest[..open_idx]);
        if strip_leading_space && out.ends_with(' ') {
            out.pop();
        }
        rest = &rest[open_idx + close_rel + close.len_utf8()..];
    }
    out.push_str(rest);
    Cow::Owned(out)
}

fn strip_lowercase_parens(s: &str) -> Cow<'_, str> {
    if !s.contains(')') {
        return Cow::Borrowed(s);
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(close) = rest.find(')') {
        out.push_str(&rest[..close]);
        let bytes = out.as_bytes();
        let mut j = bytes.len();
        while j > 0 && bytes[j - 1].is_ascii_lowercase() {
            j -= 1;
        }
        if j < bytes.len() && j >= 2 && bytes[j - 2] == b' ' && bytes[j - 1] == b'(' {
            out.truncate(j - 2);
        } else {
            out.push(')');
        }
        rest = &rest[close + 1..];
    }
    out.push_str(rest);
    Cow::Owned(out)
}

fn strip_tier_annotations(s: &str) -> Cow<'_, str> {
    if !crate::local::contains_ascii_ci(s, "(tier:") {
        return Cow::Borrowed(s);
    }
    let lower = s.to_ascii_lowercase();
    let mut out = String::with_capacity(s.len());
    let mut pos = 0;
    while let Some(rel) = lower[pos..].find("(tier:") {
        let idx = pos + rel;
        let Some(end_rel) = s[idx..].find(')') else {
            break;
        };
        out.push_str(&s[pos..idx]);
        if out.ends_with(' ') {
            out.pop();
        }
        pos = idx + end_rel + 1;
    }
    out.push_str(&s[pos..]);
    Cow::Owned(out)
}

/// Recognizes bare section markers in the leading annotation sequence.
fn strip_enchant_marker(line: &str) -> (&str, bool) {
    let mut body = line;
    let is_enchant = leading_annotations(line)
        .map(|(tag, rest)| {
            body = rest;
            matches!(tag, "crafted" | "enchant" | "rune")
        })
        .fold(false, |found, marker| found | marker);
    (body.trim_start(), is_enchant)
}

fn ascii_regex(pattern: &str, label: &str) -> Regex {
    regex::RegexBuilder::new(pattern)
        .unicode(false)
        .build()
        .unwrap_or_else(|err| panic!("invalid {label}: {err}"))
}

fn is_loreweave_rarity(first: &str, second: &str) -> bool {
    static RARITY: LazyLock<Regex> = LazyLock::new(|| {
        ascii_regex(
            r"(?i)^[+-]?\d+(?:\.\d+)?% increased rarity of items found$",
            "literal Loreweave rarity pattern",
        )
    });
    second.eq_ignore_ascii_case("Your other Modifiers to Rarity of Items found do not apply")
        && RARITY.is_match(first)
}

fn is_exclusive_movement_speed(first: &str, second: &str) -> bool {
    static AMANAMU: LazyLock<Regex> = LazyLock::new(|| {
        ascii_regex(
            r"(?i)^[+-]?\d+(?:\.\d+)?% increased movement speed per 15 spirit, up to a maximum of 40%$",
            "literal Amanamu's Gaze movement speed pattern",
        )
    });
    static QUEEN_OF_THE_FOREST: LazyLock<Regex> = LazyLock::new(|| {
        ascii_regex(
            r"(?i)^increases movement speed by \d+(?:\.\d+)?%, plus \d+(?:\.\d+)?% per \d+(?:\.\d+)? evasion rating, up to a maximum of \d+(?:\.\d+)?%$",
            "literal Queen of the Forest movement speed pattern",
        )
    });
    second
        .eq_ignore_ascii_case("Other Modifiers to Movement Speed except for Sprinting do not apply")
        && (AMANAMU.is_match(first) || QUEEN_OF_THE_FOREST.is_match(first))
}

fn is_ignite_spread_on_stay(first: &str, second: &str) -> bool {
    static STAY_TAIL: LazyLock<Regex> = LazyLock::new(|| {
        ascii_regex(
            r"(?i)^stay within \d+(?:\.\d+)? metres? for \d+(?:\.\d+)? seconds?$",
            "literal From the Ashes second line pattern",
        )
    });
    first.eq_ignore_ascii_case("Ignites you inflict spread to other Enemies that")
        && STAY_TAIL.is_match(second)
}

/// Join known multi-line affixes within one item modifier section. Keep the
/// original line break so the diagnostic still shows the whole description.
pub fn join_known_wrapped_modifiers(
    texts: &[String],
) -> impl Iterator<Item = std::borrow::Cow<'_, str>> {
    use pobr_data::text::strip_display_markup;

    static GLORY_START: LazyLock<Regex> = LazyLock::new(|| {
        ascii_regex(
            r"(?i)^skills which require glory generate \d+(?:\.\d+)? glory every$",
            "Life Flask Glory first line",
        )
    });
    static GLORY_END_ZH: LazyLock<Regex> = LazyLock::new(|| {
        ascii_regex(
            r"^需要荣耀的技能每秒产生 \d+(?:\.\d+)? 点荣耀$",
            "Life Flask Glory WeGame second line",
        )
    });
    static RUNE_GAIN_START: LazyLock<Regex> = LazyLock::new(|| {
        ascii_regex(
            r"(?i)^gain \d+(?:\.\d+)?% of damage as extra damage of a random element per$",
            "Emergent Possibility first line",
        )
    });
    static CROSSBOW_AMMO_START: LazyLock<Regex> = LazyLock::new(|| {
        ascii_regex(
            r"(?i)^bolts fired by crossbow attacks have \d+(?:\.\d+)?% chance to not$",
            "Rampart Raptor / Reusable Ammunition first line",
        )
    });
    static YOKE_START: LazyLock<Regex> = LazyLock::new(|| {
        ascii_regex(
            r"(?i)^enemies take \d+(?:\.\d+)?% (?:increased|reduced) damage for each elemental ailment type among$",
            "Yoke of Suffering first line",
        )
    });
    static BLOODBARRIER_START: LazyLock<Regex> = LazyLock::new(|| {
        ascii_regex(
            r"(?i)^inflict (?:\d+ (?:stacks? of )?)?corrupted blood for \d+(?:\.\d+)? seconds? on block, dealing \d+(?:\.\d+)?% of$",
            "Bloodbarrier first line",
        )
    });
    static DOUBLE_VISION_END: LazyLock<Regex> = LazyLock::new(|| {
        ascii_regex(
            r"(?i)^gain \d+ cold surges? or \d+ fire surges?$",
            "Double Vision second line",
        )
    });
    static OLROVASARA_END: LazyLock<Regex> = LazyLock::new(|| {
        ascii_regex(
            r"(?i)^the enemy's power for \d+ seconds?, up to a total of \d+$",
            "Olrovasara second line",
        )
    });
    static WIND_GROUND_END: LazyLock<regex::bytes::Regex> = LazyLock::new(|| {
        regex::bytes::RegexBuilder::new(r"(?i)^as being boosted by .+ ground$")
            .unicode(false)
            .build()
            .expect("Berek's Wind Skills second line")
    });
    static ALTERNATING_HEAD: LazyLock<Regex> = LazyLock::new(|| {
        ascii_regex(
            r"(?i)^alternating every \d+(?:\.\d+)? seconds?:$",
            "Keeper of the Arc alternating heading",
        )
    });
    static ALTERNATING_HITS: LazyLock<Regex> = LazyLock::new(|| {
        ascii_regex(
            r"(?i)^take \d+(?:\.\d+)?% (?:less|more) damage from hits$",
            "Keeper of the Arc hits phase line",
        )
    });
    static ALTERNATING_DOT: LazyLock<Regex> = LazyLock::new(|| {
        ascii_regex(
            r"(?i)^take \d+(?:\.\d+)?% (?:less|more) damage over time$",
            "Keeper of the Arc DoT phase line",
        )
    });
    static ABYSSAL_WASTING_KILL_START: LazyLock<Regex> = LazyLock::new(|| {
        ascii_regex(
            r"(?i)^\d+(?:\.\d+)?% chance to (?:revive one of your persistent minions|gain onslaught for 3 seconds) when you kill an$",
            "Grip of Kulemak wrapped kill-trigger first line",
        )
    });
    static ABYSSAL_WASTING_FLASK_END: LazyLock<Regex> = LazyLock::new(|| {
        ascii_regex(
            r"(?i)^grant \d+(?:\.\d+)?% increased flask charges$",
            "Grip of Kulemak wrapped flask-charges second line",
        )
    });

    let matches_pair = |first: &str, second: &str| {
        is_loreweave_rarity(first, second)
            || is_exclusive_movement_speed(first, second)
            || is_ignite_spread_on_stay(first, second)
            // The Flame of Hope, local_ignite_proliferation_radius.
            || (first.eq_ignore_ascii_case("Ignites inflicted with this Weapon Spread to other")
                && second.eq_ignore_ascii_case("Enemies that stay within 2 metres for 0.5 seconds"))
            // Corona of the Red Sun, life_leeched_from_hits_also_leeches_same_amount_to_allies_in_presence.
            || (first.eq_ignore_ascii_case("Leeching Life from your Hits causes Allies in your Presence to")
                && second.eq_ignore_ascii_case("also Leech the same amount of Life"))
            // Grip of Kulemak wrapped Abyssal Wasting kill-trigger lines.
            || (second.eq_ignore_ascii_case("enemy affected by Abyssal Wasting")
                && ABYSSAL_WASTING_KILL_START.is_match(first))
            || (first.eq_ignore_ascii_case("Enemies you kill while they are affected by Abyssal Wasting")
                && ABYSSAL_WASTING_FLASK_END.is_match(second))
            || (second.eq_ignore_ascii_case("second if you have used a Life Flask Recently")
                && GLORY_START.is_match(first))
            || (first == "若你近期使用过生命药剂，" && GLORY_END_ZH.is_match(second))
            || (second.eq_ignore_ascii_case("Rune Socketed in Equipped Items")
                && RUNE_GAIN_START.is_match(first))
            // Rampart Raptor / Reusable Ammunition.
            || (second.eq_ignore_ascii_case("expend Ammunition if you've Reloaded Recently")
                && CROSSBOW_AMMO_START.is_match(first))
            // Waveshaper / Celestial Concoction / Movement Speed -> ES Recharge Rate.
            || (first.eq_ignore_ascii_case("Increases and Reductions to Mana Regeneration Rate also")
                && (second.eq_ignore_ascii_case("apply to Energy Shield Recharge Rate")
                    || second.eq_ignore_ascii_case("apply to amount of Mana Recovered by Flasks")))
            || (first.eq_ignore_ascii_case("Increases and Reductions to Movement Speed also")
                && second.eq_ignore_ascii_case("apply to Energy Shield Recharge Rate"))
            // Yoke of Suffering.
            || (second.eq_ignore_ascii_case("your Ailments on them") && YOKE_START.is_match(first))
            // Berek's Grip / Pass / Respite.
            || (first.eq_ignore_ascii_case(
                "Wind Skills which can be boosted by Elemental Ground Surfaces count",
            ) && WIND_GROUND_END.is_match(second.as_bytes()))
            // Bloodbarrier.
            || (second.eq_ignore_ascii_case("your maximum Life as Physical damage per second")
                && BLOODBARRIER_START.is_match(first))
            // Double Vision.
            || (first.eq_ignore_ascii_case(
                "When you reload, triggers Gemini Surge to alternately",
            ) && DOUBLE_VISION_END.is_match(second))
            // Olrovasara.
            || (first.eq_ignore_ascii_case(
                "On Hitting an enemy, gains maximum added Lightning damage equal to",
            ) && OLROVASARA_END.is_match(second))
    };

    let mut i = 0;
    std::iter::from_fn(move || {
        let first_raw = texts.get(i)?;
        let first = strip_display_markup(first_raw.trim());
        if i + 2 < texts.len() && ALTERNATING_HEAD.is_match(&first) {
            let second = strip_display_markup(texts[i + 1].trim());
            let third = strip_display_markup(texts[i + 2].trim());
            if ALTERNATING_HITS.is_match(&second) && ALTERNATING_DOT.is_match(&third) {
                let joined = format!("{first_raw}\n{}\n{}", texts[i + 1], texts[i + 2]);
                i += 3;
                return Some(std::borrow::Cow::Owned(joined));
            }
        }
        if i + 1 < texts.len() {
            let second = strip_display_markup(texts[i + 1].trim());
            if matches_pair(&first, &second) {
                let joined = format!("{first_raw}\n{}", texts[i + 1]);
                i += 2;
                return Some(std::borrow::Cow::Owned(joined));
            }
        }
        i += 1;
        Some(std::borrow::Cow::Borrowed(first_raw.as_str()))
    })
}

#[cfg(test)]
mod tests {
    use super::{
        accumulate_rolled_defence, parse_item_text, parse_pob_xml_item, strip_pob_annotations,
    };
    use pobr_data::item::RolledDefence;

    #[test]
    fn runic_ward_header_parses_into_rolled_defence_and_not_modifiers() {
        let xml_raw = "Rarity: RARE\nPhoenix Urge\nRuneforged Monument Greaves\nArmour: 255\nRunic Ward: 207\nQuality: 18\nImplicits: 0\n25% increased Movement Speed";
        let xml_item = parse_pob_xml_item(xml_raw).expect("parse PoB XML item with Runic Ward");
        assert_eq!(xml_item.rolled_defence.armour, Some(255.0));
        assert_eq!(xml_item.rolled_defence.ward, Some(207.0));
        assert_eq!(xml_item.modifier_texts, ["25% increased Movement Speed"]);

        let clip_raw = "Rarity: RARE\nPhoenix Urge\nRuneforged Monument Greaves\n--------\nArmour: 255\nRunic Ward: 207\nQuality: 18\n--------\n25% increased Movement Speed";
        let clip_item = parse_item_text(clip_raw).expect("parse clipboard item with Runic Ward");
        assert_eq!(clip_item.rolled_defence.armour, Some(255.0));
        assert_eq!(clip_item.rolled_defence.ward, Some(207.0));
        assert_eq!(clip_item.modifier_texts, ["25% increased Movement Speed"]);

        for headers in ["Ward: 150\nRunic Ward: 207", "Runic Ward: 207\nWard: 150"] {
            let dual = format!(
                "Rarity: RARE\nFallback Piece\nUnknown Runic Base\n{headers}\nImplicits: 0"
            );
            let parsed = parse_pob_xml_item(&dual).expect("parse dual ward headers");
            assert_eq!(parsed.rolled_defence.ward, Some(207.0), "{headers}");
            assert!(parsed.modifier_texts.is_empty(), "{headers}");
        }
    }

    #[test]
    fn mod_line_meta_preserves_crafted_rune_desecrated_and_tags() {
        use pobr_data::item::ItemModSectionKind;

        let xml_raw = "Rarity: RARE\nBeast Goad\nVaal Greaves\nImplicits: 2\n\
            {enchant}{rune}5% increased Movement Speed\n\
            {enchant}{rune}Bonded: 10% increased Cooldown Recovery Rate\n\
            {fractured}64% increased Armour\n\
            {desecrated}+13% to Cold and Chaos Resistances\n\
            {tags:cold,resistance}{crafted}+34% to Cold Resistance\n\
            +126 to maximum Life";
        let item = parse_pob_xml_item(xml_raw).expect("parse PoB XML item");
        assert_eq!(
            item.enchant_texts,
            [
                "5% increased Movement Speed",
                "Bonded: 10% increased Cooldown Recovery Rate",
                "+34% to Cold Resistance",
            ]
        );
        let crafted = item
            .mod_line_meta
            .iter()
            .find(|m| m.text == "+34% to Cold Resistance")
            .expect("crafted metadata");
        assert_eq!(crafted.section, ItemModSectionKind::Enchant);
        assert!(crafted.crafted);
        assert!(!crafted.rune);
        assert!(!crafted.enchant);
        assert_eq!(crafted.tags, ["cold", "resistance"]);

        let rune = item
            .mod_line_meta
            .iter()
            .find(|m| m.text == "5% increased Movement Speed")
            .expect("rune metadata");
        assert_eq!(rune.section, ItemModSectionKind::Enchant);
        assert!(rune.rune && rune.enchant && !rune.crafted);

        let desecrated = item
            .mod_line_meta
            .iter()
            .find(|m| m.text == "+13% to Cold and Chaos Resistances")
            .expect("desecrated metadata");
        assert_eq!(desecrated.section, ItemModSectionKind::Explicit);
        assert!(desecrated.desecrated);

        let fractured = item
            .mod_line_meta
            .iter()
            .find(|m| m.text == "64% increased Armour")
            .expect("fractured metadata");
        assert_eq!(fractured.section, ItemModSectionKind::Explicit);
        assert!(fractured.fractured);
    }

    #[test]
    fn wrapped_ally_life_leech_modifier_joins_adjacent_lines() {
        let texts = vec![
            "Leeching Life from your Hits causes Allies in your Presence to".to_string(),
            "also Leech the same amount of Life".to_string(),
        ];
        let joined: Vec<String> = super::join_known_wrapped_modifiers(&texts)
            .map(std::borrow::Cow::into_owned)
            .collect();
        assert_eq!(
            joined,
            vec![
                "Leeching Life from your Hits causes Allies in your Presence to\nalso Leech the same amount of Life"
            ]
        );
    }

    #[test]
    fn join_known_wrapped_modifiers_joins_from_the_ashes_ignite_spread() {
        let lines = vec![
            "Ignites you inflict spread to other Enemies that".to_string(),
            "stay within 1.5 metres for 1 second".to_string(),
            "+10 to Intelligence".to_string(),
        ];
        let joined: Vec<String> = super::join_known_wrapped_modifiers(&lines)
            .map(|c| c.into_owned())
            .collect();
        assert_eq!(
            joined,
            vec![
                "Ignites you inflict spread to other Enemies that\nstay within 1.5 metres for 1 second",
                "+10 to Intelligence",
            ]
        );
    }

    #[test]
    fn league_xml_header_is_ignored_as_metadata() {
        let xml_raw = "Rarity: UNIQUE\nHeatshiver\nVelvet Cap\nLeague: Dawn of the Hunt\nImplicits: 0\n+25% to Cold Resistance";
        let item = parse_pob_xml_item(xml_raw).expect("parse PoB XML item with League header");
        assert!(item.implicit_texts.is_empty());
        assert_eq!(item.modifier_texts, ["+25% to Cold Resistance"]);
    }

    #[test]
    fn exclusive_movement_speed_lines_join_adjacent_pairs() {
        let amanamu = vec![
            "1% increased Movement Speed per 15 Spirit, up to a maximum of 40%".to_string(),
            "Other Modifiers to Movement Speed except for Sprinting do not apply".to_string(),
        ];
        let joined: Vec<_> = super::join_known_wrapped_modifiers(&amanamu)
            .map(|c| c.into_owned())
            .collect();
        assert_eq!(
            joined,
            [
                "1% increased Movement Speed per 15 Spirit, up to a maximum of 40%\nOther Modifiers to Movement Speed except for Sprinting do not apply"
            ]
        );

        let qotf = vec![
            "Increases Movement Speed by 25%, plus 1% per 500 Evasion Rating, up to a maximum of 75%"
                .to_string(),
            "Other Modifiers to Movement Speed except for Sprinting do not apply".to_string(),
        ];
        let joined: Vec<_> = super::join_known_wrapped_modifiers(&qotf)
            .map(|c| c.into_owned())
            .collect();
        assert_eq!(
            joined,
            [
                "Increases Movement Speed by 25%, plus 1% per 500 Evasion Rating, up to a maximum of 75%\nOther Modifiers to Movement Speed except for Sprinting do not apply"
            ]
        );
    }

    #[test]
    fn ignite_spread_on_stay_lines_join_adjacent_pairs() {
        let lines = vec![
            "Ignites you inflict spread to other Enemies that".to_string(),
            "stay within 1.5 metres for 0.5 seconds".to_string(),
        ];
        let joined: Vec<_> = super::join_known_wrapped_modifiers(&lines)
            .map(|c| c.into_owned())
            .collect();
        assert_eq!(
            joined,
            [
                "Ignites you inflict spread to other Enemies that\nstay within 1.5 metres for 0.5 seconds"
            ]
        );
    }

    #[test]
    fn grip_of_kulemak_wrapped_abyssal_wasting_lines_join() {
        let lines = vec![
            "10% chance to gain Onslaught for 3 seconds when you kill an".to_string(),
            "enemy affected by Abyssal Wasting".to_string(),
            "Enemies you kill while they are affected by Abyssal Wasting".to_string(),
            "grant 100% increased Flask Charges".to_string(),
            "10% chance to revive one of your Persistent Minions when you kill an".to_string(),
            "enemy affected by Abyssal Wasting".to_string(),
        ];
        let joined: Vec<_> = super::join_known_wrapped_modifiers(&lines)
            .map(|c| c.into_owned())
            .collect();
        assert_eq!(
            joined,
            [
                "10% chance to gain Onslaught for 3 seconds when you kill an\nenemy affected by Abyssal Wasting",
                "Enemies you kill while they are affected by Abyssal Wasting\ngrant 100% increased Flask Charges",
                "10% chance to revive one of your Persistent Minions when you kill an\nenemy affected by Abyssal Wasting",
            ]
        );
    }

    #[test]
    fn rolled_defence_rejects_non_finite_floats() {
        let mut out = RolledDefence::default();
        let mut runic_ward_seen = false;
        assert!(!accumulate_rolled_defence(
            "Armour: NaN",
            &mut out,
            &mut runic_ward_seen
        ));
        assert!(!accumulate_rolled_defence(
            "Evasion: inf",
            &mut out,
            &mut runic_ward_seen
        ));
        assert!(!accumulate_rolled_defence(
            "Energy Shield: -inf",
            &mut out,
            &mut runic_ward_seen
        ));
        assert!(!accumulate_rolled_defence(
            "Spirit: infinity",
            &mut out,
            &mut runic_ward_seen
        ));
        assert!(!accumulate_rolled_defence(
            "Runic Ward: NaN",
            &mut out,
            &mut runic_ward_seen
        ));
        assert!(!accumulate_rolled_defence(
            "Ward: inf",
            &mut out,
            &mut runic_ward_seen
        ));
        assert_eq!(out, RolledDefence::default());
        assert!(!runic_ward_seen);
    }

    #[test]
    fn strip_pob_annotations_linear_pass_matches_edge_cases() {
        assert_eq!(
            strip_pob_annotations(
                "{range:0.5}{crafted}+50 to Life (augmented) (tier: 2) [crafted] [fractured]"
            ),
            "+50 to Life"
        );
        assert_eq!(
            strip_pob_annotations("foo  (a)(b)  (TIER: 1)(tier: 2)  [x][y]"),
            "foo"
        );
        assert_eq!(
            strip_pob_annotations("keep (Title) () (a (b)c) {unclosed [also unclosed"),
            "keep (Title) () {unclosed [also unclosed"
        );
        // Large repetitive input stays linear without quadratic reallocation.
        let repeated = format!("{}+10 to Life", "{a}".repeat(4000));
        assert_eq!(strip_pob_annotations(&repeated), "+10 to Life");
    }
}
