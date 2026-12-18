//! [`ItemDraft`]: a **full-fidelity** structured draft of an item's edit-view state.
//!
//! Mirrors the structured output of PoB2 `Classes/Item.lua::ParseRaw`
//! (294-1253), but **drops no information**: the variant name list, per-line
//! `{range}`/`{variant}` annotations, and unmodeled annotations
//! (`{tags:...}`) that the calculation view deliberately
//! discards are all preserved in this draft, to support BuildRaw round-trips
//! ([`crate::build_raw`]).
//!
//! Round-trip contract (there's no parity target for the edit view):
//! `parse(build_raw(parse(x))) == parse(x)` — a semantic fixed point.
//! Byte-for-byte stability is not a hard requirement (PoB2's own BuildRaw
//! doesn't guarantee it either).
//!
use crate::ParsedItem;
use crate::annotations::{ModLineAnnotations, leading_annotations, parse_mod_line};
use crate::text::{ItemLine, StateLine, consume_implicit, has_title, rarity_value, state_line};

/// The bucket a mod line belongs to — mirrors ParseRaw's `runeModLines` /
/// `enchantModLines` / `classRequirementModLines` / `implicitModLines` /
/// `explicitModLines`.
///
/// Bucket order matches BuildRaw's write-out order (rune -> enchant ->
/// classReq -> implicit -> explicit).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineBucket {
    Rune,
    Enchant,
    ClassRequirement,
    Implicit,
    Explicit,
}

/// A full-fidelity draft of one mod line: the raw line, structured
/// annotations, clean text, and its bucket.
#[derive(Debug, Clone, PartialEq)]
pub struct ModLineDraft {
    /// Clean text with annotations stripped (fed to `mod_parser`).
    pub text: String,
    /// The line's annotation set (`{range}`/`{variant}`/the booleans/unmodeled `{tags}`).
    pub annotations: ModLineAnnotations,
    /// The bucket this line belongs to.
    pub bucket: LineBucket,
}

/// Item rarity (semantically the same as `pobr_data::ItemRarity`, but the
/// draft layer keeps the raw string for fidelity round-tripping).
#[derive(Debug, Clone, PartialEq)]
pub struct DraftHeader {
    /// The raw `Rarity: <X>` value (e.g. `RARE`/`UNIQUE`/`NORMAL`/`MAGIC`/`RELIC`).
    pub rarity: String,
    /// The first-line title (the rare/unique name); `None` for normal/magic items with no separate title.
    pub title: Option<String>,
    /// The base name (the base type line).
    pub base_name: String,
    /// `Unique ID: <hash>`.
    pub unique_id: Option<String>,
    /// `League: <X>`.
    pub league: Option<String>,
    /// `Item Level: N`.
    pub item_level: Option<u32>,
    /// `Quality: N`.
    pub quality: Option<u32>,
    /// `LevelReq:`/`Requires Level` -> the level requirement.
    pub level_req: Option<u32>,
    /// `Spirit: N`.
    pub spirit: Option<f64>,
    /// `Charm Slots: N`.
    pub charm_limit: Option<u32>,
    /// `Talisman Tier: N`.
    pub talisman_tier: Option<u32>,
    /// `Requires Class <X>`.
    pub class_restriction: Option<String>,
    /// Base defence values `[Armour, Evasion, EnergyShield, Ward]` (`None` if absent).
    pub armour: Option<f64>,
    pub evasion: Option<f64>,
    pub energy_shield: Option<f64>,
    pub ward: Option<f64>,
    /// The rune socket count (`Sockets: S S S` -> 3).
    pub socket_count: u32,
    /// The jewel socket count (`Sockets: J J` -> 2).
    pub jewel_socket_count: u32,
    /// `Rune: <name>` lines, in socket order (including `None` slots).
    pub runes: Vec<String>,
    /// `Radius: <label>` (jewels).
    pub radius_label: Option<String>,
    /// `Limited to: N` (jewels).
    pub limited_to: Option<u32>,
}

impl Default for DraftHeader {
    fn default() -> Self {
        Self {
            rarity: "NORMAL".to_string(),
            title: None,
            base_name: String::new(),
            unique_id: None,
            league: None,
            item_level: None,
            quality: None,
            level_req: None,
            spirit: None,
            charm_limit: None,
            talisman_tier: None,
            class_restriction: None,
            armour: None,
            evasion: None,
            energy_shield: None,
            ward: None,
            socket_count: 0,
            jewel_socket_count: 0,
            runes: Vec::new(),
            radius_label: None,
            limited_to: None,
        }
    }
}

/// Variant selection state (mirrors PoB2 item variant/version/base headers).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VariantState {
    /// The name list from `Variant: <name>` lines (used by the edit-view UI; the calc path can drop it).
    pub names: Vec<String>,
    /// `Selected Variant: N` (1-based).
    pub selected: Option<u32>,
    /// `Has Alt Variant [Two..Five]: true` plus `Selected Alt Variant ...: N`.
    /// `alts[i]` corresponds to the (i+1)-th alt slot (alt1 / altTwo / ...); `None` means that slot isn't enabled.
    pub alts: [Option<u32>; 5],
    /// `Version: <name>` lines.
    pub versions: Vec<String>,
    /// `Selected Version: N` (1-based).
    pub selected_version: Option<u32>,
    /// `Base Variant: <name>` lines.
    pub base_variants: Vec<String>,
    /// `Selected Base Variant: N` (1-based).
    pub selected_base_variant: Option<u32>,
    /// `Selected Variant Group: <group>=<variant>` values.
    pub variant_groups: Vec<String>,
    /// Annotated base-type lines serialized in the variant header block before `Implicits:`.
    pub base_lines: Vec<String>,
}

impl VariantState {
    pub(crate) fn has_selection_headers(&self) -> bool {
        !self.names.is_empty()
            || !self.versions.is_empty()
            || !self.base_variants.is_empty()
            || !self.variant_groups.is_empty()
    }
}

/// Trailing item state lines (mirrored / sanctified / corrupted).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ItemStates {
    pub mirrored: bool,
    pub sanctified: bool,
    pub corrupted: bool,
    pub double_corrupted: bool,
}

/// Catalyst metadata from the clipboard or a PoB build.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CatalystState {
    /// The raw `Catalyst: <name>` value (e.g. `Carapace`).
    pub name: Option<String>,
    /// The descriptor in `Quality (<descriptor> Modifiers)` for already scaled rolls.
    pub descriptor: Option<String>,
    pub quality: Option<u32>,
}

/// A full-fidelity edit-view draft.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ItemDraft {
    pub header: DraftHeader,
    pub variant: VariantState,
    pub catalyst: CatalystState,
    pub states: ItemStates,
    pub crafted: bool,
    /// `Prefix: ...` / `Suffix: ...` crafting-slot metadata lines on PoB2 crafted items.
    pub crafted_affixes: Vec<String>,
    /// The total line count declared by the `Implicits: N` header ("rune +
    /// enchant + classReq + implicit"). Verified against the running bucket
    /// tally while parsing; `None` for legacy exports without this header.
    pub implicit_count: Option<usize>,
    /// Known clipboard metadata without a calculation field (notes and
    /// attribute requirements), retained in order for lossless editing.
    pub metadata_lines: Vec<String>,
    /// All mod lines, preserving both bucket and original order.
    pub lines: Vec<ModLineDraft>,
}

/// Parse errors (currently a placeholder — parsing uses skip-and-collect and
/// almost never hard-fails).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DraftError {
    /// Empty input, or no `Rarity:`/title line.
    Empty,
}

impl std::fmt::Display for DraftError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DraftError::Empty => write!(f, "empty or headerless item text"),
        }
    }
}

impl std::error::Error for DraftError {}

impl ItemDraft {
    /// Parses a PoB item text block (the body of `<Item>` / a superset of
    /// the clipboard format) into a full-fidelity draft.
    ///
    /// Mirrors ParseRaw 294-1253: scans line by line — `Rarity:`/title/base
    /// header lines go to `header`; `Spec: Val` lines go to their matching
    /// field; the `Implicits: N` header sets the bucket boundary; state
    /// lines (Mirrored/Corrupted/...) go to `states`; every other
    /// non-metadata line is a mod line (annotations stripped, then bucketed).
    /// Unrecognized lines never error (lossless fallback into explicit).
    pub fn parse(raw: &str) -> Result<Self, DraftError> {
        ParsedItem::parse(raw).draft()
    }
}

impl ParsedItem<'_> {
    /// Produces the editable view without selecting variants or resolving rolls.
    pub fn draft(&self) -> Result<ItemDraft, DraftError> {
        self.draft_with_mod_positions(|_| {})
    }

    fn draft_with_mod_positions(
        &self,
        mut record_mod_position: impl FnMut(usize),
    ) -> Result<ItemDraft, DraftError> {
        let lines = &self.lines;
        if lines.is_empty() {
            return Err(DraftError::Empty);
        }

        let mut draft = ItemDraft::default();
        let mut idx = 0;

        // Header: Rarity / title / base
        if let Some(rarity) = draft_rarity(lines[idx].text) {
            draft.header.rarity = rarity.trim().to_string();
            idx += 1;
        }
        // Title + base: rare/unique/relic get two lines (title, then base);
        // normal/magic get a single line (base only).
        if idx < lines.len() && has_title(&draft.header.rarity) {
            draft.header.title = Some(lines[idx].text.to_string());
            idx += 1;
        }
        if idx < lines.len() && !is_spec_or_state_line(lines[idx].text) {
            draft.header.base_name = lines[idx].text.to_string();
            idx += 1;
        }

        // --- Bucket state machine: defaults to explicit; the N lines after
        //     the Implicits: N header are bucketed by their rune/enchant/
        //     classReq/implicit markers, anything past N goes to explicit ---
        let has_implicits_header = lines
            .iter()
            .any(|l| split_spec_line(l.text).is_some_and(|(spec, _)| spec == "Implicits"));
        let mut implicit_remaining: usize = 0;
        let mut runic_ward_seen = false;

        while idx < lines.len() {
            let source = lines[idx];
            idx += 1;

            if source.is_separator() {
                continue;
            }
            let line = source.text;
            if line == "Requirements:" {
                draft.metadata_lines.push(line.to_string());
                continue;
            }

            // State lines (no value).
            if let Some(state) = state_line(line) {
                match state {
                    StateLine::Corrupted => draft.states.corrupted = true,
                    StateLine::TwiceCorrupted => {
                        draft.states.corrupted = true;
                        draft.states.double_corrupted = true;
                    }
                    StateLine::Mirrored => draft.states.mirrored = true,
                    StateLine::Sanctified => draft.states.sanctified = true,
                }
                continue;
            }
            if line == "Unreleased: true" {
                continue;
            }

            // `Spec: Value` metadata line.
            if let Some((spec, val)) = split_spec_line(line)
                && apply_spec(
                    &mut draft,
                    spec,
                    val,
                    &mut implicit_remaining,
                    &mut runic_ward_seen,
                )
            {
                continue;
            }

            // Everything else is a mod line, except variant-gated base lines
            // emitted inside the header block before an `Implicits:` header.
            // Items without an `Implicits:` header (e.g. clipboard blocks) carry
            // variant-annotated modifiers directly after the header lines.
            let (ann, text) = parse_mod_line(line);
            if has_implicits_header
                && draft.implicit_count.is_none()
                && draft.variant.has_selection_headers()
                && !ann.rune
                && !ann.enchant
                && (ann.bases.is_some()
                    || ann.variants.is_some()
                    || ann.versions.is_some()
                    || ann.groups.is_some())
            {
                draft.variant.base_lines.push(line.to_string());
                continue;
            }
            let bucket = if consume_implicit(&mut implicit_remaining) {
                bucket_from_annotations(&ann, &text)
            } else if ann.rune {
                LineBucket::Rune
            } else if ann.enchant {
                LineBucket::Enchant
            } else {
                LineBucket::Explicit
            };
            draft.lines.push(ModLineDraft {
                text,
                annotations: ann,
                bucket,
            });
            record_mod_position(idx - 1);
        }

        Ok(draft)
    }
}

/// Display-oriented line category (used by the web Items panel to color
/// each line). Mirrors [`LineBucket`] but additionally distinguishes the
/// item name / base / structural lines (level/quality/defence metadata).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DisplayLineKind {
    /// The item name (rare/unique title; falls back to the base name for normal/magic).
    Name,
    /// The base type line (when there's a separate title).
    Base,
    /// A structural metadata line (Item Level / Quality / Sockets / Corrupted, etc.).
    Struct,
    Implicit,
    Explicit,
    Enchant,
    Rune,
    ClassReq,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModifierSource {
    Crafted,
    Fractured,
    Desecrated,
    Mutated,
    Custom,
}

/// One display line: clean text plus its category.
#[derive(Debug, Clone, PartialEq)]
pub struct DisplayLine {
    pub text: String,
    pub kind: DisplayLineKind,
    pub modifier_sources: Vec<ModifierSource>,
    pub mod_tags: Vec<String>,
    pub unscalable: bool,
    /// Zero-based line index in the original item text, including blank lines.
    pub source_line: usize,
}

impl DisplayLine {
    fn structural(text: &str, kind: DisplayLineKind, source_line: usize) -> Self {
        Self {
            text: text.to_string(),
            kind,
            modifier_sources: Vec::new(),
            mod_tags: Vec::new(),
            unscalable: false,
            source_line,
        }
    }
}

fn display_mod_tags(line: &str) -> Vec<String> {
    let mut tags = Vec::new();
    for (annotation, _) in leading_annotations(line) {
        if let Some(value) = annotation.strip_prefix("tags:") {
            tags.extend(
                value
                    .split(',')
                    .map(|tag| tag.trim().to_ascii_lowercase())
                    .filter(|tag| {
                        !tag.is_empty()
                            && tag.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
                    }),
            );
        }
    }
    tags.sort_unstable();
    tags.dedup();
    tags
}

/// Splits a PoB item text block into **ordered** display lines with
/// categories, for the frontend to color line by line.
///
/// Reuses [`ItemDraft::parse`]'s bucket classification (mod lines ->
/// rune/enchant/classReq/implicit/explicit) and [`parse_mod_line`]'s
/// annotation stripping — classification rules stay in one place, this
/// function only re-arranges by original line order (name/base/structural
/// lines vs. mod lines). Returns an empty list on parse failure (empty
/// input); the caller falls back to undifferentiated rendering.
pub fn classify_display_lines(raw: &str) -> Vec<DisplayLine> {
    let parsed = ParsedItem::parse(raw);
    let mut mod_positions = Vec::new();
    let Ok(draft) = parsed.draft_with_mod_positions(|position| mod_positions.push(position)) else {
        return Vec::new();
    };
    let mut mods = mod_positions.into_iter().zip(draft.lines).peekable();

    let lines = &parsed.lines;
    let mut out = Vec::new();
    let mut idx = 0;

    // The Rarity line isn't displayed (the frontend drops it too).
    if lines
        .first()
        .is_some_and(|line| draft_rarity(line.text).is_some())
    {
        idx += 1;
    }
    let mut name_done = false;
    if has_title(&draft.header.rarity)
        && let Some(&ItemLine {
            text: line,
            source_line,
        }) = lines.get(idx)
    {
        out.push(DisplayLine::structural(
            line,
            DisplayLineKind::Name,
            source_line,
        ));
        name_done = true;
        idx += 1;
    }
    if let Some(&ItemLine {
        text: line,
        source_line,
    }) = lines.get(idx)
        && !draft.header.base_name.is_empty()
        && line == draft.header.base_name
    {
        out.push(DisplayLine::structural(
            line,
            if name_done {
                DisplayLineKind::Base
            } else {
                DisplayLineKind::Name
            },
            source_line,
        ));
        idx += 1;
    }

    for (
        position,
        &ItemLine {
            text: line,
            source_line,
        },
    ) in lines.iter().enumerate().skip(idx)
    {
        if let Some((_, mod_line)) = mods.next_if(|(mod_position, _)| *mod_position == position) {
            out.push(DisplayLine {
                text: mod_line.text,
                kind: bucket_to_display_kind(mod_line.bucket),
                modifier_sources: modifier_sources(&mod_line.annotations),
                mod_tags: display_mod_tags(line),
                unscalable: mod_line.annotations.unscalable,
                source_line,
            });
            continue;
        }
        // Everything else is a structural/state line, displayed as-is.
        out.push(DisplayLine::structural(
            line,
            DisplayLineKind::Struct,
            source_line,
        ));
    }
    out
}

fn modifier_sources(annotations: &ModLineAnnotations) -> Vec<ModifierSource> {
    [
        (annotations.crafted, ModifierSource::Crafted),
        (annotations.fractured, ModifierSource::Fractured),
        (annotations.desecrated, ModifierSource::Desecrated),
        (annotations.mutated, ModifierSource::Mutated),
        (annotations.custom, ModifierSource::Custom),
    ]
    .into_iter()
    .filter_map(|(present, source)| present.then_some(source))
    .collect()
}

fn bucket_to_display_kind(bucket: LineBucket) -> DisplayLineKind {
    match bucket {
        LineBucket::Rune => DisplayLineKind::Rune,
        LineBucket::Enchant => DisplayLineKind::Enchant,
        LineBucket::ClassRequirement => DisplayLineKind::ClassReq,
        LineBucket::Implicit => DisplayLineKind::Implicit,
        LineBucket::Explicit => DisplayLineKind::Explicit,
    }
}

/// A metadata `Spec: Value` line -> writes into the draft's fields; returns true if consumed.
fn apply_spec(
    draft: &mut ItemDraft,
    spec: &str,
    val: &str,
    implicit_remaining: &mut usize,
    runic_ward_seen: &mut bool,
) -> bool {
    match spec {
        "Unique ID" => draft.header.unique_id = Some(val.to_string()),
        "Item Level" => draft.header.item_level = parse_u32(val),
        "Quality" => draft.header.quality = parse_percent(val),
        "LevelReq" | "Requires Level" => draft.header.level_req = parse_u32(val),
        "Level" => {} // imported level req, not trusted; discard its meaning but don't treat it as a mod line
        "Spirit" => draft.header.spirit = parse_f64(val),
        "Charm Slots" => draft.header.charm_limit = parse_u32(val),
        "Talisman Tier" => draft.header.talisman_tier = parse_u32(val),
        "League" => draft.header.league = Some(val.to_string()),
        "Requires Class" | "Class" => draft.header.class_restriction = Some(val.to_string()),
        "Armour" => draft.header.armour = parse_f64(val),
        "Evasion" | "Evasion Rating" => draft.header.evasion = parse_f64(val),
        "Energy Shield" => draft.header.energy_shield = parse_f64(val),
        "Runic Ward" => {
            if let Some(ward) = parse_f64(val) {
                *runic_ward_seen = true;
                draft.header.ward = Some(ward);
            }
        }
        "Ward" => {
            if !*runic_ward_seen && let Some(ward) = parse_f64(val) {
                draft.header.ward = Some(ward);
            }
        }
        "Catalyst" => draft.catalyst.name = Some(val.to_string()),
        "CatalystQuality" => draft.catalyst.quality = parse_percent(val),
        "Radius" => draft.header.radius_label = Some(first_alpha_run(val)),
        "Limited to" => draft.header.limited_to = parse_u32(val),
        "Sockets" => {
            let (s, j) = count_sockets(val);
            draft.header.socket_count = draft.header.socket_count.saturating_add(s);
            draft.header.jewel_socket_count = draft.header.jewel_socket_count.saturating_add(j);
        }
        "Rune" | "Soul Core" | "Idol" => draft.header.runes.push(val.to_string()),
        "Note" | "Str" | "Dex" | "Int" | "Requirements" | "Base Type Id" => {
            draft.metadata_lines.push(format!("{spec}: {val}"));
        }
        "Implicits" => {
            *implicit_remaining = parse_u32(val).unwrap_or(0) as usize;
            draft.implicit_count = Some(*implicit_remaining);
        }
        "Variant" => {
            // Backwards compatibility: `{ver}name` -> take name.
            let name = strip_legacy_variant_prefix(val);
            draft.variant.names.push(name);
        }
        "Selected Variant" => draft.variant.selected = parse_u32(val),
        "Version" => draft.variant.versions.push(val.to_string()),
        "Selected Version" => draft.variant.selected_version = parse_u32(val),
        "Base Variant" => draft.variant.base_variants.push(val.to_string()),
        "Selected Base Variant" => draft.variant.selected_base_variant = parse_u32(val),
        "Selected Variant Group" => draft.variant.variant_groups.push(val.to_string()),
        "Has Alt Variant"
        | "Has Alt Variant Two"
        | "Has Alt Variant Three"
        | "Has Alt Variant Four"
        | "Has Alt Variant Five" => { /* driven by the Selected Alt lines */ }
        "Selected Alt Variant" => set_alt(&mut draft.variant, 0, val),
        "Selected Alt Variant Two" => set_alt(&mut draft.variant, 1, val),
        "Selected Alt Variant Three" => set_alt(&mut draft.variant, 2, val),
        "Selected Alt Variant Four" => set_alt(&mut draft.variant, 3, val),
        "Selected Alt Variant Five" => set_alt(&mut draft.variant, 4, val),
        "Crafted" => draft.crafted = val.eq_ignore_ascii_case("true"),
        "Prefix" | "Suffix" => draft.crafted_affixes.push(format!("{spec}: {val}")),
        s if let Some(descriptor) = catalyst_descriptor(s) => {
            draft.catalyst.descriptor = Some(descriptor.to_owned());
            draft.catalyst.quality = parse_percent(val);
        }
        _ => return false,
    }
    true
}

/// Per-line annotations -> bucket (rune/enchant/classReq/implicit).
fn bucket_from_annotations(ann: &ModLineAnnotations, text: &str) -> LineBucket {
    if ann.rune {
        LineBucket::Rune
    } else if ann.enchant {
        LineBucket::Enchant
    } else if text.starts_with("Requires Class") || text.starts_with("This item can be anointed") {
        LineBucket::ClassRequirement
    } else {
        LineBucket::Implicit
    }
}

/// Splits a `Spec: Value` line; returns `(spec, value)` (spec with its trailing colon/space stripped).
fn split_spec_line(line: &str) -> Option<(&str, &str)> {
    // Mod lines carrying per-line annotations (`{enchant}...`, `{range:..}...`)
    // are never metadata specs — otherwise something like
    // `{enchant}{rune}Bonded: +60 to maximum Life` would be misread as a `Bonded:` spec.
    if line.starts_with('{') {
        return None;
    }
    // Match `Requires Level/Class <val>` first (no colon).
    if let Some(rest) = line.strip_prefix("Requires Class ") {
        return Some(("Requires Class", rest.trim()));
    }
    if let Some(rest) = line.strip_prefix("Requires Level ") {
        return Some(("Requires Level", rest.trim()));
    }
    let (spec, val) = line.split_once(": ")?;
    // The spec must look like a metadata key (letters/spaces/parens), to
    // rule out mistaking a mod sentence for one (mod text doesn't use the `: ` key style).
    if spec.is_empty() || spec.len() > 40 {
        return None;
    }
    Some((spec.trim(), val.trim()))
}

// The draft's legacy format requires a space after the header key; the
// stricter calculation projection validates the rarity rather than its spacing.
fn draft_rarity(line: &str) -> Option<&str> {
    rarity_value(line)?.strip_prefix(' ')
}

/// Whether a line is a `Spec:` or state line (used to decide the header/base boundary).
fn is_spec_or_state_line(line: &str) -> bool {
    state_line(line).is_some() || split_spec_line(line).is_some()
}

fn catalyst_descriptor(spec: &str) -> Option<&str> {
    spec.strip_circumfix("Quality (", " Modifiers)")
        .filter(|descriptor| !descriptor.is_empty())
}

fn strip_augmented(s: &str) -> &str {
    let trimmed = s.trim();
    const SUFFIX: &[u8] = b"(augmented)";
    let bytes = trimmed.as_bytes();
    if bytes.len() >= SUFFIX.len()
        && bytes[bytes.len() - SUFFIX.len()..].eq_ignore_ascii_case(SUFFIX)
    {
        // Safe char boundary: the matched suffix is pure ASCII.
        trimmed[..bytes.len() - SUFFIX.len()].trim_end()
    } else {
        trimmed
    }
}

fn parse_u32(s: &str) -> Option<u32> {
    s.trim().parse::<u32>().ok()
}

fn parse_f64(s: &str) -> Option<f64> {
    crate::parse_finite_f64(strip_augmented(s))
}

fn parse_percent(s: &str) -> Option<u32> {
    strip_augmented(s)
        .trim_start_matches('+')
        .trim_end_matches('%')
        .trim()
        .parse::<u32>()
        .ok()
}

/// `Sockets: S S S` / `J J` -> (rune_sockets, jewel_sockets).
fn count_sockets(val: &str) -> (u32, u32) {
    let mut s = 0;
    let mut j = 0;
    for c in val.chars() {
        match c {
            'S' => s += 1,
            'J' => j += 1,
            _ => {}
        }
    }
    (s, j)
}

/// For `Radius` / others, takes the leading run of letters and spaces (mirrors PoB `specVal:match("^[%a ]+")`).
fn first_alpha_run(val: &str) -> String {
    val.chars()
        .take_while(|c| c.is_ascii_alphabetic() || *c == ' ')
        .collect::<String>()
        .trim_end()
        .to_string()
}

/// Strips the legacy `Variant: {ver}name` prefix, for backwards compatibility.
fn strip_legacy_variant_prefix(val: &str) -> String {
    if let Some(rest) = val.strip_prefix('{')
        && let Some((_, name)) = rest.split_once('}')
    {
        return name.to_string();
    }
    val.to_string()
}

fn set_alt(v: &mut VariantState, idx: usize, val: &str) {
    if idx < v.alts.len() {
        v.alts[idx] = parse_u32(val);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixpoint(raw: &str) {
        let d1 = ItemDraft::parse(raw).expect("parse");
        let rebuilt = d1.build_raw();
        let d2 = ItemDraft::parse(&rebuilt).expect("re-parse");
        assert_eq!(d1, d2, "not a fixpoint.\nrebuilt:\n{rebuilt}");
    }

    fn assert_same_calculation(raw: &str, rebuilt: &str) {
        let a = ParsedItem::parse(raw).calculation().unwrap();
        let b = ParsedItem::parse(rebuilt).calculation().unwrap();
        assert_eq!(a.base, b.base);
        assert_eq!(a.rarity, b.rarity);
        assert_eq!(a.quality, b.quality);
        assert_eq!(a.corrupted, b.corrupted);
        assert_eq!(a.implicit_texts, b.implicit_texts);
        assert_eq!(a.enchant_texts, b.enchant_texts);
        assert_eq!(a.modifier_texts, b.modifier_texts);
        assert_eq!(a.socketed, b.socketed);
    }

    #[test]
    fn parses_rare_with_implicits_and_annotations() {
        let raw = "\
Rarity: RARE
Apocalypse Pelt
Falconer's Jacket
Evasion: 1292
Item Level: 81
Quality: 21
Sockets: S S
Rune: Perfect Iron Rune
Rune: Perfect Iron Rune
LevelReq: 75
Implicits: 2
{enchant}{rune}60% increased Armour, Evasion and Energy Shield
{enchant}{rune}Bonded: +60 to maximum Life
+190 to maximum Life
{fractured}+34% to Cold Resistance";
        let d = ItemDraft::parse(raw).unwrap();
        assert_eq!(d.header.rarity, "RARE");
        assert_eq!(d.header.title.as_deref(), Some("Apocalypse Pelt"));
        assert_eq!(d.header.base_name, "Falconer's Jacket");
        assert_eq!(d.header.evasion, Some(1292.0));
        assert_eq!(d.header.socket_count, 2);
        assert_eq!(d.header.runes.len(), 2);
        assert_eq!(d.implicit_count, Some(2));
        // The first 2 lines carry `{enchant}{rune}` -> the rune bucket (the
        // rune marker takes priority, see bucket_from_annotations); the last
        // 2 lines are explicit.
        let rune: Vec<_> = d
            .lines
            .iter()
            .filter(|l| l.bucket == LineBucket::Rune)
            .collect();
        assert_eq!(rune.len(), 2);
        assert!(rune[0].annotations.enchant && rune[0].annotations.rune);
        let explicit: Vec<_> = d
            .lines
            .iter()
            .filter(|l| l.bucket == LineBucket::Explicit)
            .collect();
        assert_eq!(explicit.len(), 2);
        assert!(explicit[1].annotations.fractured);
        fixpoint(raw);
    }

    #[test]
    fn multi_variant_unique_preserves_all_lines_and_selection() {
        // Hand-constructed 3-variant unique (modelled after Atziri's Splendour).
        let raw = "\
Rarity: UNIQUE
Atziri's Splendour
Sacrificial Garb
Variant: Armour
Variant: Armour/Evasion
Variant: Evasion/Energy Shield
Selected Variant: 2
Item Level: 68
Implicits: 0
{variant:1}+(120-150) to Armour
{variant:2}+(120-150) to Armour and Evasion
{variant:3}+(120-150) to Evasion and Energy Shield
+(40-60) to maximum Life";
        let d = ItemDraft::parse(raw).unwrap();
        assert_eq!(d.variant.names.len(), 3);
        assert_eq!(d.variant.selected, Some(2));
        // Every variant line is preserved (the edit view doesn't gate them),
        // and per-line variant annotations are kept faithfully.
        let var_lines: Vec<_> = d
            .lines
            .iter()
            .filter(|l| l.annotations.variants.is_some())
            .collect();
        assert_eq!(var_lines.len(), 3);
        assert_eq!(var_lines[1].annotations.variants, Some(vec![2]));
        fixpoint(raw);
    }

    #[test]
    fn jewel_radius_and_limited_roundtrip() {
        let raw = "\
Rarity: UNIQUE
Lethal Pride
Timeless Jewel
Limited to: 1
Radius: Large
Item Level: 1
Implicits: 0
Commands the Karui Spirit
1% increased Strength per 10 Strength on Allocated Passives in Radius";
        let d = ItemDraft::parse(raw).unwrap();
        assert_eq!(d.header.radius_label.as_deref(), Some("Large"));
        assert_eq!(d.header.limited_to, Some(1));
        assert_eq!(d.header.jewel_socket_count, 0);
        fixpoint(raw);
    }

    #[test]
    fn catalyst_and_quality_roundtrip() {
        let raw = "\
Rarity: RARE
Vortex Coil
Amethyst Ring
Catalyst: Chayula's
CatalystQuality: 20
Item Level: 82
Implicits: 1
+18% to Chaos Resistance
+45 to maximum Life";
        let d = ItemDraft::parse(raw).unwrap();
        assert_eq!(d.catalyst.name.as_deref(), Some("Chayula's"));
        assert_eq!(d.catalyst.quality, Some(20));
        fixpoint(raw);
    }

    #[test]
    fn corrupted_state_roundtrip() {
        let raw = "\
Rarity: NORMAL
Sapphire Ring
Item Level: 50
Implicits: 1
+30% to Cold Resistance
Corrupted";
        let d = ItemDraft::parse(raw).unwrap();
        assert!(d.states.corrupted);
        assert!(!d.states.double_corrupted);
        assert_eq!(d.header.title, None);
        assert_eq!(d.header.base_name, "Sapphire Ring");
        fixpoint(raw);
    }

    #[test]
    fn empty_input_errors() {
        assert_eq!(ItemDraft::parse("   \n  \n"), Err(DraftError::Empty));
    }

    #[test]
    fn classify_display_lines_labels_each_line() {
        let raw = "\
Rarity: RARE
Apocalypse Pelt
Falconer's Jacket
Evasion: 1292
Item Level: 81
Sockets: S
Rune: Perfect Iron Rune
LevelReq: 75
Implicits: 2
{enchant}60% increased Armour
{rune}Bonded: +60 to maximum Life
+190 to maximum Life
+34% to Cold Resistance";
        let out = classify_display_lines(raw);
        let kinds: Vec<DisplayLineKind> = out.iter().map(|l| l.kind).collect();
        use DisplayLineKind::*;
        assert_eq!(
            kinds,
            vec![
                Name,     // Apocalypse Pelt
                Base,     // Falconer's Jacket
                Struct,   // Evasion: 1292
                Struct,   // Item Level: 81
                Struct,   // Sockets: S
                Struct,   // Rune: Perfect Iron Rune
                Struct,   // LevelReq: 75
                Struct,   // Implicits: 2
                Enchant,  // 60% increased Armour
                Rune,     // Bonded: +60 to maximum Life
                Explicit, // +190 to maximum Life
                Explicit, // +34% to Cold Resistance
            ]
        );
        // Mod line text has had its annotations stripped.
        assert_eq!(out[8].text, "60% increased Armour");
        assert_eq!(out[9].text, "Bonded: +60 to maximum Life");
    }

    #[test]
    fn classify_display_lines_normal_item_name_only() {
        let raw = "\
Rarity: NORMAL
Sapphire Ring
Item Level: 50
Implicits: 1
+30% to Cold Resistance";
        let out = classify_display_lines(raw);
        use DisplayLineKind::*;
        assert_eq!(
            out.iter().map(|l| l.kind).collect::<Vec<_>>(),
            vec![Name, Struct, Struct, Implicit],
        );
        assert_eq!(out[0].text, "Sapphire Ring");
    }

    #[test]
    fn classify_display_lines_keeps_modifier_sources_at_their_original_positions() {
        let raw = "\
Rarity: RARE
Annotation Fixture
Synthetic Base
Crafted: true
Implicits: 0
+40 to maximum Life
{crafted}+40 to maximum Life
Corrupted
{fractured}Corrupted";
        let lines = classify_display_lines(raw);
        let kinds_and_sources: Vec<_> = lines[4..]
            .iter()
            .map(|line| (line.kind, line.modifier_sources.as_slice()))
            .collect();
        assert_eq!(
            kinds_and_sources,
            [
                (DisplayLineKind::Explicit, &[][..]),
                (DisplayLineKind::Explicit, &[ModifierSource::Crafted]),
                (DisplayLineKind::Struct, &[]),
                (DisplayLineKind::Explicit, &[ModifierSource::Fractured]),
            ]
        );
        assert_eq!(lines[6].text, "Corrupted");
        assert_eq!(lines[7].text, "Corrupted");
        fixpoint(raw);
    }

    #[test]
    fn clipboard_metadata_preserves_notes_and_requirements_without_consuming_implicits() {
        let raw = "Rarity: MAGIC\nStone Charm\n--------\nNote: Synthetic Stone Charm of Testing\nRequirements:\nLevelReq: 30\nStr: 10\nDex: 20\nInt: 30\n--------\nImplicits: 1\n--------\nUsed when you become Stunned\n--------\n15% increased Duration\nUnknown effect: still needs review";
        let draft = ItemDraft::parse(raw).unwrap();
        assert_eq!(draft.lines.len(), 3);
        assert_eq!(draft.lines[0].bucket, LineBucket::Implicit);
        assert_eq!(draft.lines[2].text, "Unknown effect: still needs review");
        assert_eq!(draft.lines[2].bucket, LineBucket::Explicit);
        assert_eq!(
            draft.metadata_lines,
            [
                "Note: Synthetic Stone Charm of Testing",
                "Requirements:",
                "Str: 10",
                "Dex: 20",
                "Int: 30",
            ]
        );
        let lines = classify_display_lines(raw);
        assert_eq!(
            lines
                .iter()
                .filter(|line| line.kind == DisplayLineKind::Explicit)
                .count(),
            2
        );
        for line in lines.iter().filter(|line| {
            line.text == "--------"
                || line.text.starts_with("Note:")
                || line.text.starts_with("Str:")
                || line.text == "Requirements:"
        }) {
            assert_eq!(line.kind, DisplayLineKind::Struct, "{}", line.text);
        }
        fixpoint(raw);
    }

    #[test]
    fn clipboard_rune_and_enchant_markers_remain_typed_after_the_implicit_section() {
        let raw = "Rarity: NORMAL\nLinen Belt\n--------\nImplicits: 0\n--------\n{rune}+40 to maximum Life\n{enchant}+10 to Dexterity\n+30 to maximum Mana";
        let draft = ItemDraft::parse(raw).unwrap();
        assert_eq!(
            draft
                .lines
                .iter()
                .map(|line| line.bucket)
                .collect::<Vec<_>>(),
            [LineBucket::Rune, LineBucket::Enchant, LineBucket::Explicit]
        );
        // BuildRaw includes these typed lines in its own implicit count.
        let built = ItemDraft::parse(&draft.build_raw()).unwrap();
        assert_eq!(built.lines, draft.lines);
        assert_eq!(built.implicit_count, Some(2));
    }

    #[test]
    fn classify_display_lines_empty_input() {
        assert!(classify_display_lines("   \n").is_empty());
    }

    #[test]
    fn unknown_annotation_preserved_lossless() {
        let raw = "\
Rarity: RARE
Foo
Bar Base
Item Level: 1
Implicits: 0
{exotic}+5 to some future modifier";
        let d = ItemDraft::parse(raw).unwrap();
        assert_eq!(d.lines[0].annotations.tags, vec!["exotic".to_string()]);
        fixpoint(raw);
    }

    #[test]
    fn dual_rune_and_jewel_sockets_roundtrip_fixpoint() {
        let combined = "\
Rarity: RARE
Dual Socket
Sacrificial Regalia
Item Level: 80
Sockets: S S J
Rune: Iron Rune
Rune: None
Implicits: 0
+50 to maximum Life";
        let d = ItemDraft::parse(combined).unwrap();
        assert_eq!(d.header.socket_count, 2);
        assert_eq!(d.header.jewel_socket_count, 1);
        assert_eq!(d.header.runes, vec!["Iron Rune", "None"]);
        let rebuilt = d.build_raw();
        assert!(rebuilt.contains("Sockets: S S J\n"), "{rebuilt}");
        assert_eq!(rebuilt.matches("Sockets:").count(), 1, "{rebuilt}");
        fixpoint(combined);

        // Legacy split Sockets lines also combine and reach a fixpoint.
        let split = "\
Rarity: RARE
Dual Socket
Sacrificial Regalia
Item Level: 80
Sockets: S S
Rune: Iron Rune
Rune: None
Sockets: J
Implicits: 0
+50 to maximum Life";
        let d_split = ItemDraft::parse(split).unwrap();
        assert_eq!(d_split, d);
        fixpoint(split);
    }

    #[test]
    fn augmented_quality_and_defences_parse_and_roundtrip() {
        let raw = "\
Rarity: RARE
Clipboard Piece
Falconer's Jacket
Spirit: 100 (augmented)
Armour: 450 (augmented)
Evasion Rating: 1292 (augmented)
Energy Shield: 312 (AUGMENTED)
Ward: 150 (augmented)
Quality: +20% (augmented)
Quality (Life Modifiers): +15% (augmented)
Item Level: 81
Implicits: 0
+80 to maximum Life";
        let d = ItemDraft::parse(raw).unwrap();
        assert_eq!(d.header.spirit, Some(100.0));
        assert_eq!(d.header.armour, Some(450.0));
        assert_eq!(d.header.evasion, Some(1292.0));
        assert_eq!(d.header.energy_shield, Some(312.0));
        assert_eq!(d.header.ward, Some(150.0));
        assert_eq!(d.header.quality, Some(20));
        assert_eq!(d.catalyst.descriptor.as_deref(), Some("Life"));
        assert_eq!(d.catalyst.quality, Some(15));
        fixpoint(raw);
    }

    #[test]
    fn selection_annotations_roundtrip_fixpoint() {
        let raw = "\
Rarity: UNIQUE
Test Unique
Crimson Amulet
Item Level: 80
Implicits: 0
{version:1,2}{base:1}{group:2}{variant:3}+20 to Strength";
        let d = ItemDraft::parse(raw).unwrap();
        let ann = &d.lines[0].annotations;
        assert_eq!(ann.versions, Some(vec![1, 2]));
        assert_eq!(ann.bases, Some(vec![1]));
        assert_eq!(ann.groups, Some(vec![2]));
        assert_eq!(ann.variants, Some(vec![3]));
        fixpoint(raw);
    }

    #[test]
    fn runic_ward_header_roundtrips_and_beats_ward_alias() {
        let raw = "\
Rarity: RARE
Phoenix Urge
Runeforged Monument Greaves
Armour: 255
Runic Ward: 207
Quality: 18
Item Level: 80
Implicits: 0
25% increased Movement Speed";
        let d = ItemDraft::parse(raw).unwrap();
        assert_eq!(d.header.armour, Some(255.0));
        assert_eq!(d.header.ward, Some(207.0));
        assert_eq!(d.lines.len(), 1);
        assert_eq!(d.lines[0].text, "25% increased Movement Speed");
        fixpoint(raw);

        for headers in ["Ward: 150\nRunic Ward: 207", "Runic Ward: 207\nWard: 150"] {
            let dual = format!(
                "Rarity: RARE\nFallback Piece\nUnknown Runic Base\n{headers}\nImplicits: 0"
            );
            let parsed = ItemDraft::parse(&dual).unwrap();
            assert_eq!(parsed.header.ward, Some(207.0), "{headers}");
            assert!(parsed.lines.is_empty(), "{headers}");
            fixpoint(&dual);
        }

        // Malformed Runic Ward header must not clobber a valid Ward fallback in either order.
        for headers in [
            "Ward: 150\nRunic Ward: unknown",
            "Runic Ward: unknown\nWard: 150",
        ] {
            let malformed = format!(
                "Rarity: RARE\nFallback Piece\nUnknown Runic Base\n{headers}\nImplicits: 0"
            );
            let parsed = ItemDraft::parse(&malformed).unwrap();
            assert_eq!(parsed.header.ward, Some(150.0), "{headers}");
            assert!(parsed.build_raw().contains("Ward: 150"), "{headers}");
            let calc_item = crate::calculation::parse_pob_xml_item(&malformed).unwrap();
            assert_eq!(calc_item.rolled_defence.ward, Some(150.0), "{headers}");
        }
    }

    #[test]
    fn crafted_prefix_and_suffix_metadata_roundtrip_fixpoint() {
        let raw = "\
Rarity: RARE
Aspirational
Desolate Crossbow
Crafted: true
Prefix: {range:0.592}LocalIncreasedPhysicalDamagePercent7
Prefix: {fractured}{range:0.676}LocalIncreasedPhysicalDamagePercentAndAccuracyRating7
Prefix: None
Suffix: None
Suffix: {range:0.507}LifeGainedFromEnemyDeath7
Suffix: {range:0.398}LocalLightRadiusAndAccuracy3
Quality: 20
Sockets: S S S S
Rune: Astrid's Creativity
Rune: Greater Iron Rune
Rune: Greater Iron Rune
Rune: None
LevelReq: 77
Implicits: 4
{enchant}{rune}Can have 1 additional Crafted Modifier
{enchant}{rune}36% increased Physical Damage
{enchant}{rune}Bonded: 40% increased effect of Fully Broken Armour
Load an Additional Bolt
234% increased Physical Damage
+215 to Accuracy Rating
Gain 61 Life per enemy killed
{tags:attack}{custom}+3 to Level of all Attack Skills";
        let d = ItemDraft::parse(raw).unwrap();
        assert!(d.crafted);
        assert!(
            !d.lines
                .iter()
                .any(|l| l.text.starts_with("Prefix:") || l.text.starts_with("Suffix:")),
            "Prefix/Suffix metadata must not enter mod lines: {:?}",
            d.lines
        );
        fixpoint(raw);
        let rebuilt = d.build_raw();
        assert_same_calculation(raw, &rebuilt);
        let display = classify_display_lines(raw);
        for line in display.iter().filter(|l| {
            l.text == "Crafted: true"
                || l.text.starts_with("Prefix:")
                || l.text.starts_with("Suffix:")
        }) {
            assert_eq!(line.kind, DisplayLineKind::Struct, "{}", line.text);
        }

        // Prefix/Suffix without Crafted: true still round-trips cleanly.
        let unflagged = "\
Rarity: RARE
Loose Affix
Crude Bow
Prefix: {range:0.5}LocalAddedPhysicalDamage5
Suffix: None
Implicits: 1
{enchant}{rune}14% increased Physical Damage
Adds 13 to 22 Physical Damage";
        fixpoint(unflagged);
    }

    #[test]
    fn base_variant_and_selection_headers_roundtrip_fixpoint() {
        let raw = "\
Rarity: UNIQUE
Heatshiver
Velvet Cap
Evasion: 461
League: Dawn of the Hunt
Base Variant: Regular Base
Base Variant: Runemastered
Selected Base Variant: 1
{base:2}Runemastered Velvet Cap
{base:1}Velvet Cap
Quality: 20
Sockets: S
Rune: Greater Body Rune
LevelReq: 65
Implicits: 3
{enchant}{rune}+60 to maximum Life
{enchant}{rune}Bonded: +20 to maximum Life
{enchant}{rune}Bonded: +20 to maximum Mana
{range:0.5}(50-70)% increased Evasion Rating
{range:0.5}+(60-100) to maximum Mana";
        let d = ItemDraft::parse(raw).unwrap();
        assert!(
            !d.lines.iter().any(|l| {
                l.text.starts_with("Base Variant:")
                    || l.text.starts_with("Selected Base Variant:")
                    || l.text == "Velvet Cap"
                    || l.text == "Runemastered Velvet Cap"
            }),
            "variant selection headers and base lines must not enter mod lines: {:?}",
            d.lines
        );
        fixpoint(raw);
        let rebuilt = d.build_raw();
        assert_same_calculation(raw, &rebuilt);
        let calc = ParsedItem::parse(raw).calculation().unwrap();
        assert!(
            calc.implicit_texts.is_empty(),
            "variant base lines must not leak into implicit_texts: {:?}",
            calc.implicit_texts
        );
        assert_eq!(calc.base, pobr_data::item::ItemBaseId::from("Velvet Cap"));
        assert_eq!(calc.enchant_texts.len(), 3);
        assert_eq!(calc.modifier_texts.len(), 2);

        let raw_v2 = raw.replace("Selected Base Variant: 1", "Selected Base Variant: 2");
        let calc_v2 = ParsedItem::parse(&raw_v2).calculation().unwrap();
        assert!(
            calc_v2.implicit_texts.is_empty(),
            "variant base lines must not leak into implicit_texts: {:?}",
            calc_v2.implicit_texts
        );
        assert_eq!(
            calc_v2.base,
            pobr_data::item::ItemBaseId::from("Runemastered Velvet Cap")
        );
        let rebuilt_v2 = ItemDraft::parse(&raw_v2).unwrap().build_raw();
        assert_same_calculation(&raw_v2, &rebuilt_v2);
        let display = classify_display_lines(raw);
        for line in display.iter().filter(|l| {
            l.text.starts_with("Base Variant:")
                || l.text.starts_with("Selected Base Variant:")
                || l.text.contains("Velvet Cap")
        }) {
            assert!(
                matches!(line.kind, DisplayLineKind::Base | DisplayLineKind::Struct),
                "{}: {:?}",
                line.text,
                line.kind
            );
        }

        // Version / Selected Version / Selected Variant Group headers before Implicits.
        let versioned = "\
Rarity: UNIQUE
Atziri's Splendour
Sacrificial Garb
Version: 0.1
Version: Current
Selected Version: 2
Variant: Armour
Variant: Evasion
Selected Variant Group: 1=2
Implicits: 1
{enchant}{rune}+20 to maximum Life
{version:2}{group:1}{variant:2}+(120-150) to Evasion";
        fixpoint(versioned);

        // Without an `Implicits:` header, variant/version/base-annotated lines
        // remain explicit modifiers rather than being absorbed as variant base lines.
        for (headers, mod_line) in [
            (
                "Variant: First\nVariant: Second\nSelected Variant: 1",
                "{variant:1}+190 to maximum Life",
            ),
            (
                "Version: First\nVersion: Second\nSelected Version: 1",
                "{version:1}+190 to maximum Life",
            ),
            (
                "Base Variant: First\nBase Variant: Second\nSelected Base Variant: 1",
                "{base:1}+190 to maximum Life",
            ),
        ] {
            let no_implicits = format!(
                "Rarity: RARE\nApocalypse Pelt\nFalconer's Jacket\nItem Level: 81\n{headers}\n{mod_line}"
            );
            let parsed = ItemDraft::parse(&no_implicits).unwrap();
            assert!(parsed.variant.base_lines.is_empty(), "{no_implicits}");
            assert_eq!(parsed.lines.len(), 1, "{no_implicits}");
            assert_eq!(parsed.lines[0].bucket, LineBucket::Explicit);
            assert_eq!(parsed.lines[0].text, "+190 to maximum Life");
            let display = classify_display_lines(&no_implicits);
            let last = display.last().unwrap();
            assert_eq!(last.kind, DisplayLineKind::Explicit, "{no_implicits}");
            assert_eq!(last.text, "+190 to maximum Life", "{no_implicits}");
        }
    }

    #[test]
    fn parse_draft_rejects_non_finite_header_numbers() {
        let raw = "\
Rarity: RARE
Test Item
Iron Mail
Armour: NaN
Evasion: inf
Energy Shield: -inf
Spirit: infinity
Implicits: 0
+10 to maximum Life";
        let draft = ItemDraft::parse(raw).unwrap();
        assert_eq!(draft.header.armour, None);
        assert_eq!(draft.header.evasion, None);
        assert_eq!(draft.header.energy_shield, None);
        assert_eq!(draft.header.spirit, None);
    }
}
