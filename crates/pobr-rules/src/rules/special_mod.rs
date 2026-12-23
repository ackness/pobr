//! Interpreter for special-mod templates.
//!
//! Input = the concatenation of `overlay/special_mods.json` and
//! `generated/special_derived.json` as a list of [`SpecialTemplateDef`]
//! (schema in [`pobr_data::catalog::parser_rules`]). Compilation happens at
//! load time ([`RegexSet`] prefilter + a per-entry [`Regex`], whole-line
//! anchored, input lowercased); at runtime a single (already-lowercased)
//! line is matched against the whole pattern and instantiated as a
//! [`Modifier`].
//!
//! **Single evaluator**: evaluation of `$n` numeric placeholders, the five
//! operators, and restricted predicates is shared with
//! [`crate::rules::value_expr`] (config / special / parser all use the same
//! restricted language — no third dialect). This module is only responsible
//! for (1) applying each [`ValueOpDef`] in order through
//! `value_expr::eval`; (2) enum
//! closed-set lookups (a small approved DSL extension — every output is an
//! explicit literal from the table, never string concatenation).
//!
//! **DSL hard boundaries** (20-target-architecture §5): numeric captures are
//! `(\d+(?:\.\d+)?)`, word captures are explicit closed sets, open captures
//! `(.+)` are forbidden (entries that need those go through `handler_id`
//! instead). This interpreter does not enforce pattern shape at compile time
//! (compilation only checks that the regex itself is valid) — shape
//! conformance is enforced by curation plus the gate test (C-4).
//!
//! Conditions, flags and value operations are validated before compilation.
//! Unsupported scopes fail loading; `verified:false` never permits dropping a
//! condition. Structured LIST payloads still have no general consumer and are
//! reported separately by the offline audit.

use std::collections::BTreeMap;

use pobr_data::catalog::parser_rules::{
    SpecialTemplateDef, TemplateNameDef, TemplateScalarDef, TemplateTagDef, TemplateValueDef,
    ValueExprDef, ValueOpDef,
};
use pobr_data::catalog::value_expr::ValueExpr;
use pobr_data::constants::DamageType;
use pobr_data::item::EquipmentSlot;
use pobr_data::modifier::{KeywordFlags, ModFlags, ModType};
use pobr_data::skill::{SkillTypeTable, SkillTypes};
use regex::bytes::{Regex, RegexBuilder, RegexSet, RegexSetBuilder};

use crate::parse::mod_parser::template::{
    normalize_attribute_var, normalize_enemy_cond_var, normalize_perstat_slot_suffix,
    slot_name_to_id,
};
use crate::rules::registry::{HandlerCtx, HandlerRegistry};
use crate::rules::stat_map_engine::damage_bound_mod_name;
use crate::rules::value_expr::eval;
use pobr_calc::model::modifier::{ActorRef, ModTag, ModValue, Modifier};

mod validate;

/// Compile-time error (fail-fast at load time, never silent).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpecialCompileError {
    /// Invalid field or semantics, including nested modifier paths.
    InvalidRule {
        entry_id: String,
        field: String,
        reason: String,
    },
    /// Pattern is not a valid regex.
    BadPattern {
        /// Entry id.
        entry_id: String,
        /// Original pattern.
        pattern: String,
        /// Error reported by the regex crate.
        reason: String,
    },
    /// Duplicate `id` (uniqueness is checked after concatenating both
    /// tables).
    DuplicateId {
        /// Conflicting id.
        entry_id: String,
    },
    /// Out-of-range `enums` reference (the `n` in `{"enum": n}` has no key
    /// in the entry's `enums` table).
    EnumRefMissing {
        /// Entry id.
        entry_id: String,
        /// Referenced capture index.
        capture_index: u32,
    },
    /// Unknown mod_type literal.
    BadModType {
        /// Entry id.
        entry_id: String,
        /// Original literal.
        literal: String,
    },
    /// Both template mods and handler_id are present (mutually exclusive).
    ModsAndHandler {
        /// Entry id.
        entry_id: String,
    },
}

impl std::fmt::Display for SpecialCompileError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidRule {
                entry_id,
                field,
                reason,
            } => write!(f, "special `{entry_id}` {field}: {reason}"),
            Self::BadPattern {
                entry_id,
                pattern,
                reason,
            } => write!(
                f,
                "special `{entry_id}` pattern is not a valid regex `{pattern}`: {reason}"
            ),
            Self::DuplicateId { entry_id } => write!(f, "duplicate special id: `{entry_id}`"),
            Self::EnumRefMissing {
                entry_id,
                capture_index,
            } => write!(
                f,
                "special `{entry_id}` enums reference out of range: ${capture_index} has no mapping table"
            ),
            Self::BadModType { entry_id, literal } => {
                write!(f, "special `{entry_id}` has unknown mod_type `{literal}`")
            }
            Self::ModsAndHandler { entry_id } => {
                write!(
                    f,
                    "special `{entry_id}` mods and handler_id are mutually exclusive"
                )
            }
        }
    }
}

impl std::error::Error for SpecialCompileError {}

/// A compiled special entry.
#[derive(Debug)]
struct CompiledEntry {
    id: String,
    regex: LazyRegex,
    /// Loaded from `generated/special_vendor.json`; yields to PoBR-owned Rust
    /// rules while curated overlays and derived entries still outrank them.
    vendor_fallback: bool,
    verified: bool,
    /// Registered as changing nothing a calculation reports (batch `S0`).
    /// Batch `unmodelled` entries are recognised too, but their mechanic is
    /// missing, so they stay `no_effect = false` and report as unmodelled.
    no_effect: bool,
    /// Instantiated as template mods (mutually exclusive with `handler_id`).
    template: Option<CompiledTemplate>,
    /// Handler routing (mutually exclusive with template).
    handler_id: Option<String>,
    /// Handler arguments (in `"$n"` form).
    handler_args: Vec<String>,
    /// Enum closed sets (capture index → word → full literal).
    enums: BTreeMap<u32, BTreeMap<String, String>>,
}

/// Compiled template (mod list + already-resolved mod_type).
#[derive(Debug)]
struct CompiledTemplate {
    mods: Vec<CompiledModTemplate>,
}

#[derive(Debug)]
struct CompiledModTemplate {
    name: TemplateNameDef,
    mod_type: ModType,
    value: TemplateValueDef,
    flags: ModFlags,
    keyword_flags: KeywordFlags,
    /// Validated tags; unsupported fields fail compilation.
    tags: Vec<CompiledTag>,
}

#[derive(Debug)]
enum CompiledTag {
    Literal(ModTag),
    PercentStatCapture {
        stat: String,
        capture: String,
    },
    MultiplierLimitCapture {
        var: String,
        div: f64,
        capture: String,
        actor: Option<ActorRef>,
        limit_total: bool,
    },
}

impl CompiledTag {
    fn instantiate(&self, captures: &[String]) -> Option<ModTag> {
        Some(match self {
            Self::Literal(tag) => tag.clone(),
            Self::PercentStatCapture { stat, capture } => ModTag::PercentStat {
                stat: stat.clone(),
                percent: Some(capture_number(capture, captures)?),
            },
            Self::MultiplierLimitCapture {
                var,
                div,
                capture,
                actor,
                limit_total,
            } => ModTag::Multiplier {
                var: var.clone(),
                div: *div,
                limit: Some(capture_number(capture, captures)?),
                actor: *actor,
                limit_var: None,
                limit_actor: None,
                invert: false,
                limit_total: *limit_total,
            },
        })
    }
}

/// A single special match (produced by [`SpecialModRules::try_match`]).
#[derive(Debug, Clone, PartialEq)]
pub struct SpecialMatch {
    /// Stable id of the matched entry.
    pub entry_id: String,
    /// The instantiated modifiers (already carrying the source mod text).
    pub mods: Vec<Modifier>,
    /// Forwarded for the parity report (`verified:false` gets its own
    /// column).
    pub verified: bool,
    /// The entry is registered as changing nothing a calculation reports
    /// (batch `S0`): its line is recognised, not dropped.
    pub no_effect: bool,
    /// Set when `handler_id` isn't registered (the match still hits but
    /// produces empty mods; used for reporting, never panics).
    pub unregistered_handler: Option<String>,
    /// True when the winning entry came from `generated/special_vendor.json`
    /// rather than curated overlays, derived entries, or explicit overrides.
    pub vendor_fallback: bool,
}

/// Cache the set's lazy DFA may grow to. The default (2 MiB) is too small for about
/// 2,400 whole-line patterns: the DFA keeps discarding its states, the regex engine
/// gives up on it, and every line is matched by the much slower PikeVM instead. On 60
/// worked builds the whole calculation took 45 ms with the default and 19 ms at 8 MiB;
/// 16 and 64 MiB were no faster, and peak memory at 8 MiB matched the default's.
const SET_DFA_CACHE_BYTES: usize = 8 << 20;

/// An entry's own regex, compiled the first time its entry matches a line. The set
/// decides which entries match; this one only reads their capture groups, and most of
/// the 2,400 entries never match in a session, so compiling them all at load was the
/// larger part of the load-time cost of the rules. The pattern is parsed at load (its
/// syntax and capture count are checked then), so compiling it later cannot fail.
#[derive(Debug)]
struct LazyRegex {
    pattern: String,
    compiled: std::sync::OnceLock<Regex>,
}

impl LazyRegex {
    fn new(pattern: String) -> Self {
        Self {
            pattern,
            compiled: std::sync::OnceLock::new(),
        }
    }

    fn get(&self) -> &Regex {
        self.compiled.get_or_init(|| {
            RegexBuilder::new(&self.pattern)
                .unicode(false)
                .build()
                .expect("a special pattern that parsed at load compiles")
        })
    }
}

/// Compiled special rule set (compiled at load time, read-only at runtime).
#[derive(Debug)]
pub struct SpecialModRules {
    skill_type_table: SkillTypeTable,
    set: RegexSet,
    entries: Vec<CompiledEntry>,
}

impl SpecialModRules {
    /// Compiles at load time. Returns `Err` (fail fast) on an invalid
    /// pattern, a duplicate id, an out-of-range enums reference, or an
    /// unknown mod_type.
    pub fn compile(
        defs: &[SpecialTemplateDef],
        registry: &HandlerRegistry,
    ) -> Result<Self, SpecialCompileError> {
        Self::compile_with_skill_types(defs, registry, SkillTypeTable::default())
    }

    pub fn compile_with_skill_types(
        defs: &[SpecialTemplateDef],
        registry: &HandlerRegistry,
        skill_type_table: SkillTypeTable,
    ) -> Result<Self, SpecialCompileError> {
        Self::compile_with_vendor(defs, &[], registry, skill_type_table)
    }

    /// Compiles primary (curated / derived / override) entries together with
    /// PoB2-derived `vendor_defs` into a single [`RegexSet`]. Primary entries
    /// sit ahead of vendor entries so they always win first-match order and
    /// outrank PoBR's native Rust rules, while vendor entries yield to them.
    pub fn compile_with_vendor(
        defs: &[SpecialTemplateDef],
        vendor_defs: &[SpecialTemplateDef],
        registry: &HandlerRegistry,
        skill_type_table: SkillTypeTable,
    ) -> Result<Self, SpecialCompileError> {
        let total = defs.len() + vendor_defs.len();
        let mut seen_ids = std::collections::BTreeSet::new();
        let mut entries = Vec::with_capacity(total);
        let mut patterns = Vec::with_capacity(total);

        for (def, vendor_fallback) in defs
            .iter()
            .map(|d| (d, false))
            .chain(vendor_defs.iter().map(|d| (d, true)))
        {
            if !seen_ids.insert(def.id.clone()) {
                return Err(SpecialCompileError::DuplicateId {
                    entry_id: def.id.clone(),
                });
            }
            if !def.mods.is_empty() && def.handler_id.is_some() {
                return Err(SpecialCompileError::ModsAndHandler {
                    entry_id: def.id.clone(),
                });
            }

            // Reject ungrouped top-level `|` alternations before wrapping in `^...$`:
            // `^a|b$` would anchor only the outer edges instead of the full line.
            if has_top_level_alternation(&def.pattern) {
                return Err(SpecialCompileError::BadPattern {
                    entry_id: def.id.clone(),
                    pattern: def.pattern.clone(),
                    reason: "top-level `|` alternation must be grouped (e.g. `(a|b)`) so `^...$` anchors every branch".into(),
                });
            }

            // Whole-line anchor + lowercase input (pattern literals are
            // already lowercase, per vendor :6155-6158). Doesn't double-wrap
            // if the pattern already has `^`/`$`.
            let anchored = anchor_pattern(&def.pattern);
            // Parsed with the syntax the `regex` crate itself uses, which checks the
            // pattern and counts its groups without building a matcher.
            let parsed = regex_syntax::ParserBuilder::new()
                .unicode(false)
                .utf8(false)
                .build()
                .parse(&anchored)
                .map_err(|e| SpecialCompileError::BadPattern {
                    entry_id: def.id.clone(),
                    pattern: def.pattern.clone(),
                    reason: e.to_string(),
                })?;
            if let Err(err) = validate::entry(
                def,
                parsed.properties().explicit_captures_len(),
                registry,
                &skill_type_table,
            ) {
                // Frozen 0.5.5.4.2 vendor compatibility rules can reference SkillTypes
                // retired in 1.0+ (e.g. `Stance`). Skip those vendor-only entries while
                // keeping strict load-time validation on all curated/primary rules.
                if vendor_fallback
                    && matches!(
                        &err,
                        SpecialCompileError::InvalidRule { reason, .. }
                            if reason == "unsupported SkillType values"
                    )
                {
                    continue;
                }
                return Err(err);
            }
            let regex = LazyRegex::new(anchored.clone());
            patterns.push(anchored);

            // enums table (keys converted to u32).
            let mut enums = BTreeMap::new();
            for (key, table) in &def.enums {
                if let Ok(idx) = key.parse::<u32>() {
                    enums.insert(idx, table.clone());
                }
            }

            let template = if def.mods.is_empty() {
                None
            } else {
                Some(compile_template(def, &enums, &skill_type_table)?)
            };

            entries.push(CompiledEntry {
                id: def.id.clone(),
                regex,
                vendor_fallback,
                verified: def.verified,
                no_effect: def.batch == "S0",
                template,
                handler_id: def.handler_id.clone(),
                handler_args: def.handler_args.clone(),
                enums,
            });
        }

        let set = RegexSetBuilder::new(&patterns)
            .unicode(false)
            .dfa_size_limit(SET_DFA_CACHE_BYTES)
            .build()
            .map_err(|e| SpecialCompileError::BadPattern {
                entry_id: "<regexset>".into(),
                pattern: "<all>".into(),
                reason: e.to_string(),
            })?;

        Ok(Self {
            set,
            entries,
            skill_type_table,
        })
    }

    /// Empty rule set (no entries; `try_match` always returns `None`) — the
    /// "no data loaded" branch.
    pub fn empty() -> Self {
        Self {
            skill_type_table: SkillTypeTable::default(),
            set: RegexSet::empty(),
            entries: Vec::new(),
        }
    }

    /// Number of entries.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the rule set is empty.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Matching IDs in actual first-match priority order, for overlap diagnostics.
    pub fn matching_entry_ids(&self, line: &str) -> Vec<&str> {
        self.set
            .matches(line.as_bytes())
            .iter()
            .map(|i| self.entries[i].id.as_str())
            .collect()
    }

    /// Matches a single (already-lowercased) line against the whole
    /// pattern. Returns `Some` when it hits and can be instantiated.
    ///
    /// When several entries match, takes the **first** one (entries are
    /// ordered as in the data file) — special entries are designed to be
    /// mutually exclusive per line; overlap is a curation issue (the gate
    /// test C-4 checks pattern uniqueness).
    pub fn try_match(&self, line: &str, registry: &HandlerRegistry) -> Option<SpecialMatch> {
        let matches = self.set.matches(line.as_bytes());
        if !matches.matched_any() {
            return None;
        }
        for idx in matches.iter() {
            let entry = &self.entries[idx];
            // RegexSet only prefilters; grab the capture groups with the
            // per-entry Regex (RegexSet itself produces no captures).
            let Some(caps) = entry.regex.get().captures(line.as_bytes()) else {
                continue;
            };
            let captures: Vec<String> = caps
                .iter()
                .skip(1)
                .map(|m| {
                    m.and_then(|m| std::str::from_utf8(m.as_bytes()).ok())
                        .unwrap_or_default()
                        .to_string()
                })
                .collect();

            // Handler path.
            if let Some(handler_id) = &entry.handler_id {
                let Some(handler) = registry.get(handler_id) else {
                    return Some(SpecialMatch {
                        entry_id: entry.id.clone(),
                        mods: Vec::new(),
                        verified: entry.verified,
                        no_effect: entry.no_effect,
                        unregistered_handler: Some(handler_id.clone()),
                        vendor_fallback: entry.vendor_fallback,
                    });
                };
                let nums: Vec<f64> = entry
                    .handler_args
                    .iter()
                    .map(|arg| resolve_capture_number(arg, &captures))
                    .collect();
                let outcome = handler(&HandlerCtx::with_inputs_and_captures(&nums, &captures));
                let mut mods = outcome.player_mods;
                for m in &mut mods {
                    if m.source.is_none() {
                        m.source = Some(line.to_string());
                    }
                }
                return Some(SpecialMatch {
                    entry_id: entry.id.clone(),
                    mods,
                    verified: entry.verified,
                    no_effect: entry.no_effect,
                    unregistered_handler: None,
                    vendor_fallback: entry.vendor_fallback,
                });
            }

            // Template path.
            let Some(template) = &entry.template else {
                // Pure-recognition entry (no mods, no handler): matches but
                // produces no mod.
                return Some(SpecialMatch {
                    entry_id: entry.id.clone(),
                    mods: Vec::new(),
                    verified: entry.verified,
                    no_effect: entry.no_effect,
                    unregistered_handler: None,
                    vendor_fallback: entry.vendor_fallback,
                });
            };
            let mods = instantiate_template(
                template,
                &captures,
                &entry.enums,
                line,
                &self.skill_type_table,
            );
            return Some(SpecialMatch {
                entry_id: entry.id.clone(),
                mods,
                verified: entry.verified,
                no_effect: entry.no_effect,
                unregistered_handler: None,
                vendor_fallback: entry.vendor_fallback,
            });
        }
        None
    }
}

/// Anchors the whole line (doesn't double-wrap if the pattern already has
/// `^`/`$`).
/// Returns true if `pattern` has a `|` at parenthesis depth 0 outside any `[...]`
/// character class. Wrapping such a pattern in `^...$` would yield `^a|b$`, silently
/// matching unanchored prefixes/suffixes.
fn has_top_level_alternation(pattern: &str) -> bool {
    let mut depth: usize = 0;
    let mut in_class = false;
    let mut escaped = false;
    for ch in pattern.chars() {
        if escaped {
            escaped = false;
            continue;
        }
        if ch == '\\' {
            escaped = true;
            continue;
        }
        if in_class {
            if ch == ']' {
                in_class = false;
            }
            continue;
        }
        match ch {
            '[' => in_class = true,
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            '|' if depth == 0 => return true,
            _ => {}
        }
    }
    false
}

fn anchor_pattern(pattern: &str) -> String {
    let pattern = ascii_digits(pattern);
    let head = if pattern.starts_with('^') { "" } else { "^" };
    let tail = if pattern.ends_with('$') { "" } else { "$" };
    format!("{head}{pattern}{tail}")
}

/// `\d` as the ASCII digits the rules mean (the source patterns' `%d`, and
/// the digits of every modifier line). Rust's `\d` is every Unicode decimal
/// digit, whose automaton for two thousand rules exceeds the regex size limit.
fn ascii_digits(pattern: &str) -> String {
    let mut out = String::with_capacity(pattern.len());
    let mut chars = pattern.chars();
    let mut in_class = false;
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next() {
                Some('d') if in_class => out.push_str("0-9"),
                Some('d') => out.push_str("[0-9]"),
                Some(next) => {
                    out.push('\\');
                    out.push(next);
                }
                None => out.push('\\'),
            },
            '[' if !in_class => {
                in_class = true;
                out.push(c);
                // A `]` or `^]` right after the opening bracket is a literal.
                let rest = chars.as_str();
                for prefix in ["^]", "]"] {
                    if let Some(after) = rest.strip_prefix(prefix) {
                        out.push_str(prefix);
                        chars = after.chars();
                        break;
                    }
                }
            }
            ']' if in_class => {
                in_class = false;
                out.push(c);
            }
            _ => out.push(c),
        }
    }
    out
}

fn compile_template(
    def: &SpecialTemplateDef,
    enums: &BTreeMap<u32, BTreeMap<String, String>>,
    skill_type_table: &SkillTypeTable,
) -> Result<CompiledTemplate, SpecialCompileError> {
    let mut mods = Vec::with_capacity(def.mods.len());
    for m in &def.mods {
        let mod_type =
            m.mod_type
                .parse::<ModType>()
                .map_err(|()| SpecialCompileError::BadModType {
                    entry_id: def.id.clone(),
                    literal: m.mod_type.clone(),
                })?;
        // Validate that the enums reference isn't out of range (name).
        if let TemplateNameDef::Enum { capture_index } = &m.name
            && !enums.contains_key(capture_index)
        {
            return Err(SpecialCompileError::EnumRefMissing {
                entry_id: def.id.clone(),
                capture_index: *capture_index,
            });
        }
        // Fail-fast validation of the nested mod payload (recompiled on
        // demand at instantiation time, see `instantiate_mod_def`).
        validate_nested_value(&def.id, &m.value, enums)?;
        // vendor→PoBR mod name translation (literal names only; the enums
        // table has been audited to contain no affected names).
        let (name, flag_names) = match &m.name {
            TemplateNameDef::Literal(n) => {
                let (translated, remaining) = translate_vendor_name(n, &m.flags);
                (TemplateNameDef::Literal(translated), remaining)
            }
            other => (other.clone(), m.flags.clone()),
        };
        let flags = compile_flags(&flag_names);
        let keyword_flags = compile_keyword_flags(&m.keyword_flags);
        let tags = m
            .tags
            .iter()
            .filter_map(|tag| compile_tag(tag, skill_type_table))
            .collect();
        mods.push(CompiledModTemplate {
            name,
            mod_type,
            value: m.value.clone(),
            flags,
            keyword_flags,
            tags,
        });
    }
    Ok(CompiledTemplate { mods })
}

/// Compile-time validation for `TemplateValueDef::Nested`: inner mod_type is
/// known and enums references aren't out of range (recursive). Non-nested
/// value shapes pass through unchecked.
fn validate_nested_value(
    entry_id: &str,
    value: &TemplateValueDef,
    enums: &BTreeMap<u32, BTreeMap<String, String>>,
) -> Result<(), SpecialCompileError> {
    let TemplateValueDef::Nested { mods } = value else {
        return Ok(());
    };
    for m in mods {
        m.mod_type
            .parse::<ModType>()
            .map_err(|()| SpecialCompileError::BadModType {
                entry_id: entry_id.to_string(),
                literal: m.mod_type.clone(),
            })?;
        if let TemplateNameDef::Enum { capture_index } = &m.name
            && !enums.contains_key(capture_index)
        {
            return Err(SpecialCompileError::EnumRefMissing {
                entry_id: entry_id.to_string(),
                capture_index: *capture_index,
            });
        }
        validate_nested_value(entry_id, &m.value, enums)?;
    }
    Ok(())
}

/// ModFlags name → bit (shared vendor names for damage mode / weapon type).
/// Unknown names are rejected by validation before compilation.
fn flag_bit(name: &str) -> Option<ModFlags> {
    super::rule_mod_flag_bit(name)
}

fn compile_flags(names: &[String]) -> ModFlags {
    let mut flags = ModFlags::NONE;
    for name in names {
        if let Some(bit) = flag_bit(name) {
            flags |= bit;
        }
    }
    flags
}

fn keyword_bit(name: &str) -> Option<KeywordFlags> {
    // Validation rejects unknown keywords before compilation.
    KeywordFlags::from_name(name)
}

fn compile_keyword_flags(names: &[String]) -> KeywordFlags {
    let mut flags = KeywordFlags::NONE;
    for name in names {
        if let Some(bit) = keyword_bit(name) {
            flags = flags | bit;
        }
    }
    flags
}

/// Maps a template tag to a pobr `ModTag`. **Mappable list**:
/// - `Condition` / `ActorCondition` (actor=enemy → `Enemy<Var>` condition);
/// - `SkillType` (strips the `SkillType:` prefix, known closed set);
/// - `DamageType`;
/// - `Multiplier` (**literal** var/div/limit; linear scaling by some
///   resource/attribute count, reads `cfg.multiplier(var)`);
/// - `PerStat` (**literal** stat/div/limit; linear scaling by an actor's
///   already-computed stat, reads `EvalContext::stat_lookup` — wired up at
///   runtime via [`ModTag::PerStat`]);
/// - `PercentStat` (literal stat, literal or numeric `$n` percent; scales by a
///   percentage of an already-computed stat,
///   `value = ceil(value × stat × percent/100)`, runtime
///   [`ModTag::PercentStat`]. Vendor's `statList`/`percentVar`/`actor`/
///   `base`/`limit`/`floor` shapes are kept out by the extractor's
///   whitelist);
/// - `MultiplierThreshold` (**literal** var/threshold/upper binary gate,
///   wired up at runtime via [`ModTag::MultiplierThreshold`]);
/// - `StatThreshold` (V2s4: **literal** stat/threshold/upper binary gate,
///   reads the [`CalcConfig::stat`] snapshot, runtime
///   [`ModTag::StatThreshold`]);
/// - `SkillName` (V2: a single `skillName` or a `skillNameList` list is
///   uniformly lowercased into [`ModTag::SkillName`], gated by equality
///   against `cfg.skill_name`; `includeTransfigured` is ignored — PoE2 has
///   no transfigured gems, so vendor's gem-name→gameId equality degenerates
///   to plain name equality. `partialMatch`/`summonSkill`/`neg` never occur
///   in vendor's PoE2 data and are kept out by the extractor's whitelist).
///
/// **Unmappable** (no pobr counterpart): `ItemCondition` / `GlobalEffect` /
/// a `Multiplier` with a `$n`-captured field value — returns `None`, and the
/// validator rejects the entry before instantiation.
fn compile_tag(tag: &TemplateTagDef, skill_type_table: &SkillTypeTable) -> Option<CompiledTag> {
    if tag.tag_type == "PercentStat"
        && let Some(TemplateScalarDef::Text(capture)) = tag.fields.get("percent")
        && capture_index(capture).is_some_and(|index| index > 0)
    {
        let stat = scalar_text(tag.fields.get("stat")?)?;
        if stat.starts_with('$') {
            return None;
        }
        // Keep BASE=1 and capture the tag's percentage. Moving the percent
        // into BASE changes ScaleAddMod truncation for Adorned/item effects.
        return Some(CompiledTag::PercentStatCapture {
            stat: normalize_stat_name(&stat),
            capture: capture.clone(),
        });
    }
    if tag.tag_type == "Multiplier"
        && let Some(TemplateScalarDef::Text(capture)) = tag.fields.get("limit")
        && capture_index(capture).is_some_and(|index| index > 0)
    {
        let var = scalar_text(tag.fields.get("var")?)?;
        if var.starts_with('$') {
            return None;
        }
        let div = match tag.fields.get("div") {
            None => 1.0,
            Some(v) => scalar_number(v)?,
        };
        let actor = parse_tag_actor(tag.fields.get("actor"))?;
        let limit_total = tag
            .fields
            .get("limitTotal")
            .and_then(scalar_bool)
            .unwrap_or(false);
        return Some(CompiledTag::MultiplierLimitCapture {
            var,
            div,
            capture: capture.clone(),
            actor,
            limit_total,
        });
    }
    compile_literal_tag(tag, skill_type_table).map(CompiledTag::Literal)
}

fn parse_tag_actor(field: Option<&TemplateScalarDef>) -> Option<Option<ActorRef>> {
    match field {
        None => Some(None),
        Some(v) => match scalar_text(v)?.as_str() {
            "player" => Some(Some(ActorRef::Player)),
            "parent" => Some(Some(ActorRef::Parent)),
            "minion" => Some(Some(ActorRef::Minion)),
            _ => None,
        },
    }
}

fn compile_literal_tag(tag: &TemplateTagDef, skill_type_table: &SkillTypeTable) -> Option<ModTag> {
    match tag.tag_type.as_str() {
        "Condition" => {
            let neg = tag.fields.get("neg").and_then(scalar_bool).unwrap_or(false);
            if let Some(list) = tag.fields.get("varList") {
                let TemplateScalarDef::TextList(vars) = list else {
                    return None;
                };
                return (!vars.is_empty() && !tag.fields.contains_key("var")).then(|| {
                    ModTag::ConditionAnyOf {
                        vars: vars.clone(),
                        negated: neg,
                    }
                });
            }
            let var = scalar_text(tag.fields.get("var")?)?;
            Some(ModTag::condition(var, neg))
        }
        "ActorCondition" => {
            let neg = tag.fields.get("neg").and_then(scalar_bool).unwrap_or(false);
            let actor = tag.fields.get("actor").and_then(scalar_text);
            // An enemy `varList` holds if any of its conditions does
            // ("on targets with Ailments").
            if let (Some("enemy"), Some(TemplateScalarDef::TextList(vars))) =
                (actor.as_deref(), tag.fields.get("varList"))
                && !vars.is_empty()
            {
                return Some(ModTag::ConditionAnyOf {
                    vars: vars
                        .iter()
                        .map(|var| normalize_enemy_cond_var(var))
                        .collect(),
                    negated: neg,
                });
            }
            let var = scalar_text(tag.fields.get("var")?)?;
            match actor.as_deref() {
                Some("enemy") => Some(ModTag::condition(normalize_enemy_cond_var(&var), neg)),
                Some("player") => Some(ModTag::Condition {
                    var,
                    negated: neg,
                    actor: Some(ActorRef::Player),
                }),
                Some("parent") => Some(ModTag::Condition {
                    var,
                    negated: neg,
                    actor: Some(ActorRef::Parent),
                }),
                Some("minion") => Some(ModTag::Condition {
                    var,
                    negated: neg,
                    actor: Some(ActorRef::Minion),
                }),
                _ => None,
            }
        }
        "SkillType" => {
            // Full enum table (data-driven A1, single source of truth
            // `SkillTypeTable::from_name`): special_vendor names come from
            // a reverse lookup on vendor's enum, so a miss means corrupt
            // data; validation rejects it in debug and release builds.
            let lookup = |name: &str| {
                let bare = name.trim_prefix("SkillType:");
                skill_type_table.from_name(bare)
            };
            // `neg`: the skill has none of the types ("Non-Channelling Spells").
            let neg = tag.fields.get("neg").and_then(scalar_bool).unwrap_or(false);
            let tag_of = |types| {
                if neg {
                    ModTag::SkillTypesNeg(types)
                } else {
                    ModTag::SkillTypes(types)
                }
            };
            if let Some(v) = tag.fields.get("skillType") {
                return lookup(&scalar_text(v)?).map(tag_of);
            }
            // `skillTypeList` (vendor OR over multiple types — the ModStore
            // SkillType branch fires on any match) → folded into a single
            // SkillTypes bitset (ModTag::SkillTypes matches via
            // `intersects`, which is OR semantics). If any name misses, the
            // tag is rejected during validation.
            let TemplateScalarDef::TextList(items) = tag.fields.get("skillTypeList")? else {
                return None;
            };
            let mut acc = SkillTypes::NONE;
            for name in items {
                acc |= lookup(name)?;
            }
            (!acc.is_empty()).then_some(tag_of(acc))
        }
        "DamageType" => {
            let name = scalar_text(tag.fields.get("damageType")?)?;
            name.parse::<DamageType>().ok().map(ModTag::DamageType)
        }
        "Multiplier" => {
            // Multiplier with literal var/div/limit/actor/limitTotal (linear
            // scaling by a resource/attribute, reads cfg.multiplier(var)). A
            // var with a `$n` capture is rejected by validation.
            let var = scalar_text(tag.fields.get("var")?)?;
            if var.starts_with('$') {
                None
            } else {
                let div = tag.fields.get("div").and_then(scalar_number).unwrap_or(1.0);
                let limit = tag.fields.get("limit").and_then(scalar_number);
                let actor = parse_tag_actor(tag.fields.get("actor"))?;
                let limit_total = tag
                    .fields
                    .get("limitTotal")
                    .and_then(scalar_bool)
                    .unwrap_or(false);
                Some(ModTag::Multiplier {
                    var,
                    div,
                    limit,
                    actor,
                    limit_var: None,
                    limit_actor: None,
                    invert: false,
                    limit_total,
                })
            }
        }
        "PerStat" => {
            // Literal stat/div/limit (vendor's `statList`/`base`/`actor`
            // shapes have no counterpart and are kept out by the caller's
            // shape whitelist — fields here can only be these three keys).
            let stat = scalar_text(tag.fields.get("stat")?)?;
            if stat.starts_with('$') {
                return None;
            }
            let stat = normalize_stat_name(&stat);
            let div = tag.fields.get("div").and_then(scalar_number).unwrap_or(1.0);
            let limit = tag.fields.get("limit").and_then(scalar_number);
            Some(ModTag::PerStat {
                stat,
                div,
                limit,
                limit_var: None,
                actor: None,
            })
        }
        "PercentStat" => {
            // Literal stat/percent (vendor's statList/percentVar/actor/
            // base/limit/floor shapes are kept out by the extractor's
            // whitelist). A missing percent matches vendor's `(percent and
            // percent/100 or 1)` or-1 branch (mult = the stat itself).
            let stat = scalar_text(tag.fields.get("stat")?)?;
            if stat.starts_with('$') {
                return None;
            }
            let stat = normalize_stat_name(&stat);
            // Captures are handled by compile_tag. Other nonnumeric values
            // make the whole tag unmappable; must not
            // silently fall back to the or-1 branch (mult would be off by
            // 100x).
            let percent = match tag.fields.get("percent") {
                None => None,
                Some(v) => Some(scalar_number(v)?),
            };
            Some(ModTag::PercentStat { stat, percent })
        }
        "SkillName" => {
            // Either a single skillName or a skillNameList list (vendor
            // ModStore.lua:752-780), lowercased. An empty list or a `$n`
            // capture inside a name → unmappable (defensive; the extractor
            // rejects these too).
            let names: Vec<String> =
                match (tag.fields.get("skillName"), tag.fields.get("skillNameList")) {
                    (Some(single), None) => vec![scalar_text(single)?.to_lowercase()],
                    (None, Some(TemplateScalarDef::TextList(list))) if !list.is_empty() => {
                        list.iter().map(|s| s.to_lowercase()).collect()
                    }
                    _ => return None,
                };
            if names.iter().any(|n| n.contains('$')) {
                return None;
            }
            Some(ModTag::SkillName { names })
        }
        "SlotName" => {
            // The equipment slot the modifier is scoped to, by the name the
            // game's text uses (`Body Armour`, `Helmet`, …). A line naming
            // several slots is one modifier per slot. A name that is not a
            // slot would never match an item, so it is rejected.
            let slot = slot_name_to_id(&scalar_text(tag.fields.get("slotName")?)?);
            EquipmentSlot::ALL
                .iter()
                .any(|known| known.id() == slot)
                .then_some(ModTag::SlotName(slot))
        }
        "SourceSlot" => {
            let slot = slot_name_to_id(&scalar_text(tag.fields.get("slotName")?)?);
            EquipmentSlot::ALL
                .into_iter()
                .find(|known| known.id() == slot)
                .map(ModTag::SourceSlot)
        }
        "MultiplierThreshold" => {
            // Literal var/threshold/upper (vendor's `thresholdVar`/`actor`
            // shapes are skipped). upper defaults to false, matching
            // vendor's `stat ≥ threshold` active side.
            let var = scalar_text(tag.fields.get("var")?)?;
            if var.starts_with('$') {
                return None;
            }
            let threshold = tag.fields.get("threshold").and_then(scalar_number)?;
            let upper = tag
                .fields
                .get("upper")
                .and_then(scalar_bool)
                .unwrap_or(false);
            Some(ModTag::MultiplierThreshold {
                var,
                threshold,
                upper,
            })
        }
        "StatThreshold" => {
            // Literal stat/threshold/upper (vendor's `statList`/
            // `thresholdStat`/`thresholdPercent(Var)`/`actor` shapes are
            // kept out by the extractor's whitelist). The gate reads the
            // cfg.stats snapshot inside `matches`, so it applies across all
            // FLAG/LIST/OVERRIDE query paths (unlike an eval-time tag).
            let stat = scalar_text(tag.fields.get("stat")?)?;
            if stat.starts_with('$') {
                return None;
            }
            let stat = normalize_stat_name(&stat);
            let threshold = tag.fields.get("threshold").and_then(scalar_number)?;
            let upper = tag
                .fields
                .get("upper")
                .and_then(scalar_bool)
                .unwrap_or(false);
            Some(ModTag::StatThreshold {
                stat,
                threshold,
                upper,
            })
        }
        "DistanceRamp" => {
            // Distance interpolation (vendor ModStore.lua:574-590).
            // TemplateScalarDef has no nested-array shape, so ramp points
            // are transcribed as `"distance multiplier"` text pairs (e.g.
            // `["35 0.2", "70 0"]` = vendor's `{ {35,0.2}, {70,0} }`);
            // semantics match the statmap engine's DistanceRamp branch
            // (linear interpolation over `cfg.skill_distance` at eval
            // time).
            let TemplateScalarDef::TextList(points) = tag.fields.get("ramp")? else {
                return None;
            };
            let mut ramp = Vec::with_capacity(points.len());
            for point in points {
                let mut parts = point.split_whitespace();
                let (Some(dist), Some(mult), None) = (parts.next(), parts.next(), parts.next())
                else {
                    return None;
                };
                ramp.push((dist.parse().ok()?, mult.parse().ok()?));
            }
            (!ramp.is_empty()).then_some(ModTag::DistanceRamp { ramp })
        }
        "GlobalLimit" => {
            let value = scalar_number(tag.fields.get("globalLimit")?)?;
            let key = scalar_text(tag.fields.get("globalLimitKey")?)?;
            if key.is_empty() || key.starts_with('$') || !value.is_finite() || value < 0.0 {
                return None;
            }
            Some(ModTag::GlobalLimit { value, key })
        }
        // Unmapped tag shape: validation rejects the containing entry.
        _ => None,
    }
}

/// Normalizes stat names for PerStat/PercentStat/StatThreshold: expands
/// vendor's short attribute names (`Str`→`Strength`) and normalizes the
/// `On<Slot>` slot suffix (`OnBoots`→`Onboots`), matching the statmap
/// engine's convention (`template.rs::compile_tag`) — the key space written
/// back by actor preparation and build equipment facts (writing
/// `cfg.stats`) is `Strength`/`<Stat>On<slot.id()>`; without normalization
/// the lookup key is missing and reads back as 0.
fn normalize_stat_name(stat: &str) -> String {
    normalize_attribute_var(&normalize_perstat_slot_suffix(stat))
}

/// Translates vendor mod names to PoBR names (a narrow closed set, matching
/// the corresponding dispatch in the statmap engine's `translate_mod_name`).
/// special entry names come straight from vendor Lua literals; entries
/// whose name doesn't match what PoBR's consumers expect just sit unqueried
/// in the db — this is an activation fix, not a behaviour change:
/// - `<Type>Min/Max` → `<Type>DamageMin/Max` (consumed by `calc::damage`:236
///   for the additional damage bucket; [`damage_bound_mod_name`] matches
///   exactly, so `FireResistMax` etc. aren't mistakenly affected);
/// - `CritChance`/`CritMultiplier` → `CriticalStrike{Chance,Multiplier}`
///   (consumed by `calc::crit`);
/// - `Speed` is dispatched by flag: `Attack→AttackSpeed`/`Cast→CastSpeed`/
///   bare→`SkillSpeed` (consumed by `skill_use_time::SPEED_BUCKET`; a bare
///   `Speed` is never queried), and the flag consumed by the dispatch is
///   removed from the passthrough set (same convention as statmap
///   :1528-1539).
///
/// Every other name passes through unchanged (PoBR names go straight
/// through, and the dormant LIST channel is left alone).
fn translate_vendor_name(name: &str, flags: &[String]) -> (String, Vec<String>) {
    if let Some(bound) = damage_bound_mod_name(name) {
        return (bound.to_owned(), flags.to_vec());
    }
    match name {
        "CritChance" => ("CriticalStrikeChance".into(), flags.to_vec()),
        "CritMultiplier" => ("CriticalStrikeMultiplier".into(), flags.to_vec()),
        "Speed" if let Some(pos) = flags.iter().position(|f| f == "Attack") => {
            let mut rest = flags.to_vec();
            rest.remove(pos);
            ("AttackSpeed".into(), rest)
        }
        "Speed" if let Some(pos) = flags.iter().position(|f| f == "Cast") => {
            let mut rest = flags.to_vec();
            rest.remove(pos);
            ("CastSpeed".into(), rest)
        }
        "Speed" => ("SkillSpeed".into(), flags.to_vec()),
        _ => (name.to_string(), flags.to_vec()),
    }
}

/// Precheck for converting external special-mod entries into rules: whether
/// a tag can be faithfully mapped by [`compile_tag`]. Bulk conversion must
/// skip entries with unsupported tags;
/// emitting a modifier without its scope would broaden its effect. The same
/// field validation runs when compiling the resulting rules.
pub fn tag_is_mappable(tag: &TemplateTagDef, skill_type_table: &SkillTypeTable) -> bool {
    validate::tag(tag, usize::MAX, skill_type_table).is_ok()
}

/// Same precheck: whether a ModFlags bit name can be mapped ([`flag_bit`]).
/// Unknown names are rejected, never discarded from an effective modifier.
pub fn flag_name_is_mappable(name: &str) -> bool {
    flag_bit(name).is_some()
}

/// Same precheck: whether a KeywordFlags bit name can be mapped
/// ([`keyword_bit`]).
pub fn keyword_flag_name_is_mappable(name: &str) -> bool {
    keyword_bit(name).is_some()
}

fn scalar_number(scalar: &TemplateScalarDef) -> Option<f64> {
    match scalar {
        TemplateScalarDef::Number(n) => Some(*n),
        _ => None,
    }
}

fn scalar_text(scalar: &TemplateScalarDef) -> Option<String> {
    match scalar {
        TemplateScalarDef::Text(s) => Some(s.clone()),
        TemplateScalarDef::Number(n) => Some(n.to_string()),
        TemplateScalarDef::Bool(b) => Some(b.to_string()),
        TemplateScalarDef::Enum { .. } | TemplateScalarDef::TextList(_) => None,
    }
}

fn scalar_bool(scalar: &TemplateScalarDef) -> Option<bool> {
    match scalar {
        TemplateScalarDef::Bool(b) => Some(*b),
        _ => None,
    }
}

/// `"$n"` → the nth capture's numeric value (1-based); a non-capture form
/// is parsed as a literal; parse failure → 0.
fn resolve_capture_number(arg: &str, captures: &[String]) -> f64 {
    if let Some(idx) = capture_index(arg) {
        captures
            .get(idx - 1)
            .and_then(|s| s.parse::<f64>().ok())
            .unwrap_or(0.0)
    } else {
        arg.parse::<f64>().unwrap_or(0.0)
    }
}

// Numeric template values cannot use the handler's zero fallback for text captures.
fn capture_number(arg: &str, captures: &[String]) -> Option<f64> {
    let index = capture_index(arg)?.checked_sub(1)?;
    captures
        .get(index)?
        .parse::<f64>()
        .ok()
        .filter(|n| n.is_finite())
}

/// `"$3"` → `Some(3)`; anything else → `None`.
fn capture_index(s: &str) -> Option<usize> {
    s.strip_prefix('$').and_then(|n| n.parse::<usize>().ok())
}

/// Apply every operation in order through the shared scalar evaluator.
fn eval_value_expr_def(def: &ValueExprDef, captures: &[String]) -> Option<f64> {
    let value = capture_number(&def.capture, captures)?;
    def.ops.iter().try_fold(value, |value, op| {
        let expr = match op {
            ValueOpDef::Div(n) => ValueExpr::Input {
                mult: 1.0,
                div: *n,
                base: 0.0,
            },
            ValueOpDef::Mult(n) => ValueExpr::Input {
                mult: *n,
                div: 1.0,
                base: 0.0,
            },
            ValueOpDef::Base(n) => ValueExpr::Input {
                mult: 1.0,
                div: 1.0,
                base: *n,
            },
            ValueOpDef::Negate {} => ValueExpr::Negate {
                inner: Box::new(ValueExpr::input()),
            },
            ValueOpDef::Clamp { min, max } => ValueExpr::Clamp {
                min: Some(*min),
                max: Some(*max),
                inner: Box::new(ValueExpr::input()),
            },
        };
        let value = eval(&expr, value);
        value.is_finite().then_some(value)
    })
}

fn instantiate_template(
    template: &CompiledTemplate,
    captures: &[String],
    enums: &BTreeMap<u32, BTreeMap<String, String>>,
    source: &str,
    skill_type_table: &SkillTypeTable,
) -> Vec<Modifier> {
    let mut out = Vec::with_capacity(template.mods.len());
    'modifiers: for m in &template.mods {
        let Some(name) = resolve_name(&m.name, captures, enums).filter(|n| !n.is_empty()) else {
            continue;
        };
        // Map legacy ExplodeMod LIST templates to top-level EnemyExplodeChance
        // BASE so sidebar, detail breakdown, and event queries share one channel
        // while keeping the outer modifier's source, flags, and conditions.
        let (mod_name, mod_type, value) = if name == "ExplodeMod"
            && m.mod_type == ModType::List
            && let TemplateValueDef::List(fields) = &m.value
        {
            let chance = match fields.get("value") {
                Some(TemplateScalarDef::Number(value)) => Some(*value),
                Some(TemplateScalarDef::Text(value)) => capture_index(value)
                    .and_then(|index| captures.get(index - 1))
                    .and_then(|value| value.parse::<f64>().ok()),
                _ => None,
            };
            let Some(chance) = chance.filter(|chance| chance.is_finite()) else {
                continue;
            };
            (
                "EnemyExplodeChance".to_string(),
                ModType::Base,
                ModValue::Number(chance),
            )
        } else {
            let Some(value) = instantiate_value(
                &m.value,
                captures,
                m.mod_type,
                enums,
                source,
                name == "EnemyModifier",
                skill_type_table,
            ) else {
                continue;
            };
            (name, m.mod_type, value)
        };
        let mut modifier = Modifier::new(mod_name, mod_type, value).with_source(source);
        if !m.flags.is_empty() {
            modifier = modifier.with_flags(m.flags);
        }
        if !m.keyword_flags.is_empty() {
            modifier = modifier.with_keyword_flags(m.keyword_flags);
        }
        for tag in &m.tags {
            let Some(tag) = tag.instantiate(captures) else {
                continue 'modifiers;
            };
            modifier = modifier.with_tag(tag);
        }
        out.push(modifier);
    }
    out
}

/// Instantiates a nested mod template (the inner payload of
/// `TemplateValueDef::Nested`): mod_type / flags / tags are compiled on
/// demand ([`validate_nested_value`] already fail-fast validates mod_type /
/// enums at compile time; nested entries are rare, so the on-demand
/// compilation cost is negligible).
fn instantiate_mod_def(
    def: &pobr_data::catalog::parser_rules::ModTemplateDef,
    captures: &[String],
    enums: &BTreeMap<u32, BTreeMap<String, String>>,
    source: &str,
    in_enemy_modifier: bool,
    skill_type_table: &SkillTypeTable,
) -> Option<Modifier> {
    let mod_type = def.mod_type.parse::<ModType>().ok()?;
    let name = resolve_name(&def.name, captures, enums).filter(|n| !n.is_empty())?;
    // Same vendor→PoBR name translation as compile_template (on-demand
    // compile path for nested payloads).
    let (name, flag_names) = translate_vendor_name(&name, &def.flags);
    let value = instantiate_value(
        &def.value,
        captures,
        mod_type,
        enums,
        source,
        in_enemy_modifier || name == "EnemyModifier",
        skill_type_table,
    )?;
    let mut modifier = Modifier::new(name, mod_type, value).with_source(source);
    let flags = compile_flags(&flag_names);
    if !flags.is_empty() {
        modifier = modifier.with_flags(flags);
    }
    let keyword_flags = compile_keyword_flags(&def.keyword_flags);
    if !keyword_flags.is_empty() {
        modifier = modifier.with_keyword_flags(keyword_flags);
    }
    for tag in def
        .tags
        .iter()
        .filter_map(|tag| compile_tag(tag, skill_type_table))
    {
        let mut tag = tag.instantiate(captures)?;
        // Inside an EnemyModifier payload, bare Condition tags (excluding
        // view gates like Effective/Combat and the per-hit CriticalStrike leg)
        // describe the enemy's own state, which PoBR stores under `Enemy<Var>`.
        if in_enemy_modifier
            && let ModTag::Condition {
                ref mut var,
                actor: None,
                ..
            } = tag
            && !matches!(var.as_str(), "Effective" | "Combat" | "CriticalStrike")
        {
            *var = normalize_enemy_cond_var(var);
        }
        modifier = modifier.with_tag(tag);
    }
    Some(modifier)
}

fn resolve_name(
    name: &TemplateNameDef,
    captures: &[String],
    enums: &BTreeMap<u32, BTreeMap<String, String>>,
) -> Option<String> {
    match name {
        TemplateNameDef::Literal(s) => Some(s.clone()),
        TemplateNameDef::Enum { capture_index } => resolve_enum(*capture_index, captures, enums),
    }
}

/// Enum closed-set lookup: looks up the full literal for the nth captured
/// word in the `enums[n]` table.
fn resolve_enum(
    capture_index: u32,
    captures: &[String],
    enums: &BTreeMap<u32, BTreeMap<String, String>>,
) -> Option<String> {
    let table = enums.get(&capture_index)?;
    let word = captures.get((capture_index as usize).saturating_sub(1))?;
    table.get(word).cloned()
}

fn instantiate_value(
    value: &TemplateValueDef,
    captures: &[String],
    mod_type: ModType,
    enums: &BTreeMap<u32, BTreeMap<String, String>>,
    source: &str,
    in_enemy_modifier: bool,
    skill_type_table: &SkillTypeTable,
) -> Option<ModValue> {
    match value {
        TemplateValueDef::Flag(b) => Some(ModValue::Bool(*b)),
        TemplateValueDef::Number(n) => Some(ModValue::Number(*n)),
        TemplateValueDef::Capture(s) if let Some(idx) = capture_index(s) => {
            let raw = captures.get(idx - 1)?;
            if matches!(mod_type, ModType::List) {
                Some(ModValue::Text(raw.clone()))
            } else {
                raw.parse::<f64>()
                    .ok()
                    .filter(|n| n.is_finite())
                    .map(ModValue::Number)
            }
        }
        // Literal string (a LIST text value, e.g. a GrantedPassive name).
        TemplateValueDef::Capture(s) => Some(ModValue::Text(s.clone())),
        TemplateValueDef::Expr(expr) => {
            let value = eval_value_expr_def(expr, captures)?;
            value.is_finite().then_some(ModValue::Number(value))
        }
        // Nested mod payload (the `{ mod = mod(...) }` shape) →
        // ModValue::NestedMods, forwarded by the orchestration layer
        // through `ModDb::list_nested` (EnemyModifier/MinionModifier,
        // etc.). If every inner mod fails to instantiate → None (skip the
        // outer mod rather than producing an empty payload).
        TemplateValueDef::Nested { mods } => {
            let nested: Vec<Modifier> = mods
                .iter()
                .filter_map(|m| {
                    instantiate_mod_def(
                        m,
                        captures,
                        enums,
                        source,
                        in_enemy_modifier,
                        skill_type_table,
                    )
                })
                .collect();
            if nested.is_empty() {
                None
            } else {
                Some(ModValue::NestedMods(nested))
            }
        }
        // Complex LIST payloads (PoB2 tables like explode/level grant) have
        // no pobr counterpart yet. The validation report lists these fields
        // as non-effective regardless of the verified marker.
        TemplateValueDef::List(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn def(json: &str) -> SpecialTemplateDef {
        serde_json::from_str(json).unwrap()
    }

    fn rules(defs: Vec<SpecialTemplateDef>) -> SpecialModRules {
        SpecialModRules::compile(&defs, &HandlerRegistry::new()).unwrap()
    }

    /// A rule's `\d` is an ASCII digit, inside a class too; an escaped
    /// backslash and a literal bracket stay as written.
    #[test]
    fn a_rule_digit_is_an_ascii_digit() {
        assert_eq!(ascii_digits(r"(\d+)% more"), "([0-9]+)% more");
        assert_eq!(ascii_digits(r"([\d.]+) metres"), "([0-9.]+) metres");
        assert_eq!(ascii_digits(r"a\\d []\d] \[\d"), r"a\\d []0-9] \[[0-9]");
        let rule = RegexBuilder::new(&anchor_pattern(r"(\d+)% more"))
            .unicode(false)
            .build()
            .unwrap();
        assert!(rule.is_match(b"25% more"));
        assert!(!rule.is_match("٢٥% more".as_bytes()));
    }

    /// Numeric capture + operator chain: `(\d+)% increased X` → INC,
    /// capture referenced directly.
    #[test]
    fn number_capture_inc() {
        let d = def(r#"{"id":"t","pattern":"(\\d+)% increased buffs","mods":[
                {"name":"BuffEffect","type":"INC","value":"$1"}],"batch":"S1"}"#);
        let r = rules(vec![d]);
        let reg = HandlerRegistry::new();
        let m = r.try_match("50% increased buffs", &reg).unwrap();
        assert_eq!(m.entry_id, "t");
        assert_eq!(m.mods.len(), 1);
        assert_eq!(m.mods[0].mod_type, ModType::Inc);
        assert_eq!(m.mods[0].value.as_number(), Some(50.0));
        assert!(!m.verified);
    }

    /// Operator chain negate: "slower" → a negative MORE value.
    #[test]
    fn ops_negate() {
        let d = def(
            r#"{"id":"t","pattern":"buffs expire (\\d+)% slower","mods":[
                {"name":"BuffExpireRate","type":"MORE",
                 "value":{"ref":"$1","ops":[{"negate":{}}]}}],"batch":"S1"}"#,
        );
        let r = rules(vec![d]);
        let reg = HandlerRegistry::new();
        let m = r.try_match("buffs expire 30% slower", &reg).unwrap();
        assert_eq!(m.mods[0].value.as_number(), Some(-30.0));
    }

    /// Nested mod payload: a `{"mods":[...]}` value → ModValue::NestedMods
    /// (captures are evaluated in the inner mods), forwarded by the
    /// orchestration layer through list_nested.
    #[test]
    fn nested_mods_value() {
        let d = def(
            r#"{"id":"t","pattern":"enemies have (\\d+)% reduced armour","mods":[
                {"name":"EnemyModifier","type":"LIST","value":{"mods":[
                    {"name":"Armour","type":"INC",
                     "value":{"ref":"$1","ops":[{"negate":{}}]}}]}}],"batch":"V0"}"#,
        );
        let r = rules(vec![d]);
        let reg = HandlerRegistry::new();
        let m = r
            .try_match("enemies have 20% reduced armour", &reg)
            .unwrap();
        assert_eq!(m.mods.len(), 1);
        assert_eq!(m.mods[0].name, "EnemyModifier".into());
        let ModValue::NestedMods(inner) = &m.mods[0].value else {
            panic!("expected nested mods value");
        };
        assert_eq!(inner.len(), 1);
        assert_eq!(inner[0].name, "Armour".into());
        assert_eq!(inner[0].mod_type, ModType::Inc);
        assert_eq!(inner[0].value.as_number(), Some(-20.0));
    }

    /// PerStat tag mapping: scales by an already-computed stat.
    #[test]
    fn per_stat_tag_maps() {
        let d = def(
            r#"{"id":"t","pattern":"gain (\\d+) armour per 50 life","mods":[
                {"name":"Armour","type":"BASE","value":"$1",
                 "tags":[{"type":"PerStat","stat":"Life","div":50.0}]}],"batch":"V0"}"#,
        );
        let r = rules(vec![d]);
        let reg = HandlerRegistry::new();
        let m = r.try_match("gain 10 armour per 50 life", &reg).unwrap();
        assert_eq!(
            m.mods[0].tags,
            vec![ModTag::PerStat {
                stat: "Life".into(),
                div: 50.0,
                limit: None,
                limit_var: None,
                actor: None,
            }]
        );

        // Slot-suffix normalization (normalize_stat_name): vendor
        // `OnBoots` → `Onboots`, matching the `<Stat>On<slot.id()>` key
        // filled in by the orchestration layer's
        // per_slot_defence_multipliers.
        let d = def(r#"{"id":"t2","pattern":"noop","mods":[
                {"name":"X","type":"BASE","value":1,
                 "tags":[{"type":"PerStat","stat":"ArmourOnBoots","div":25.0}]}],"batch":"V2"}"#);
        let r = rules(vec![d]);
        let m = r.try_match("noop", &reg).unwrap();
        assert_eq!(
            m.mods[0].tags,
            vec![ModTag::PerStat {
                stat: "ArmourOnboots".into(),
                div: 25.0,
                limit: None,
                limit_var: None,
                actor: None,
            }]
        );
    }

    #[test]
    fn global_limit_tag_maps_and_validates() {
        let d = def(
            r#"{"id":"gl","pattern":"gain (\\d+)% speed per 15 spirit","mods":[
                {"name":"MovementSpeed","type":"INC","value":"$1",
                 "tags":[
                   {"type":"PerStat","stat":"Spirit","div":15.0},
                   {"type":"GlobalLimit","globalLimit":40.0,"globalLimitKey":"TestCap"}
                 ]}],"batch":"S2"}"#,
        );
        let r = rules(vec![d]);
        let reg = HandlerRegistry::new();
        let m = r.try_match("gain 2% speed per 15 spirit", &reg).unwrap();
        assert_eq!(
            m.mods[0].tags,
            vec![
                ModTag::PerStat {
                    stat: "Spirit".into(),
                    div: 15.0,
                    limit: None,
                    limit_var: None,
                    actor: None,
                },
                ModTag::GlobalLimit {
                    value: 40.0,
                    key: "TestCap".into(),
                },
            ]
        );
        let bad_neg = def(r#"{"id":"gl_bad","pattern":"noop","mods":[
                {"name":"MovementSpeed","type":"INC","value":1,
                 "tags":[{"type":"GlobalLimit","globalLimit":-1.0,"globalLimitKey":"Bad"}]}],"batch":"S2"}"#);
        assert!(SpecialModRules::compile(&[bad_neg], &HandlerRegistry::new()).is_err());
    }

    /// vendor→PoBR mod name translation (translate_vendor_name):
    /// `<Type>Min/Max` for the additional damage family,
    /// CritChance/CritMultiplier, Speed dispatched by flag (consuming the
    /// dispatch flag); PoBR names and dormant-channel names pass through
    /// unchanged.
    #[test]
    fn vendor_mod_names_translate_to_pobr_names() {
        let d = def(
            r#"{"id":"t","pattern":"adds (\\d+)% of your maximum energy shield as cold damage","mods":[
                {"name":"ColdMin","type":"BASE","value":1,
                 "tags":[{"type":"PercentStat","stat":"EnergyShield","percent":"$1"}]},
                {"name":"CritChance","type":"INC","value":50},
                {"name":"Speed","type":"INC","value":8,"flags":["Attack"]},
                {"name":"Speed","type":"MORE","value":5},
                {"name":"FireResistMax","type":"OVERRIDE","value":90},
                {"name":"Armour","type":"BASE","value":100}],"batch":"V2"}"#,
        );
        let r = rules(vec![d]);
        let reg = HandlerRegistry::new();
        let m = r
            .try_match(
                "adds 10% of your maximum energy shield as cold damage",
                &reg,
            )
            .unwrap();
        let names: Vec<&str> = m.mods.iter().map(|m| m.name.as_str()).collect();
        assert_eq!(
            names,
            vec![
                "ColdDamageMin", // additional-damage family rewrite (name consumed by damage.rs:236)
                "CriticalStrikeChance", // crit family rewrite
                "AttackSpeed",   // Speed+Attack dispatch
                "SkillSpeed",    // bare Speed dispatch
                "FireResistMax", // not Min/Max after stripping, so untouched
                "Armour",        // PoBR name passthrough
            ]
        );
        // The Speed→AttackSpeed dispatch consumes the Attack flag (same
        // convention as statmap).
        assert!(m.mods[2].flags.is_empty());
    }

    /// PercentStat tag mapping (V2 slice 2): scales by a percentage of an
    /// already-computed stat; percent can be omitted (vendor's or-1
    /// branch).
    #[test]
    fn percent_stat_tag_maps() {
        let d = def(
            r#"{"id":"t","pattern":"gain accuracy equal to (\\d+)% of dexterity","mods":[
                {"name":"Accuracy","type":"BASE","value":1,
                 "tags":[{"type":"PercentStat","stat":"Dex","percent":40.0}]}],"batch":"V2"}"#,
        );
        let r = rules(vec![d]);
        let reg = HandlerRegistry::new();
        let m = r
            .try_match("gain accuracy equal to 40% of dexterity", &reg)
            .unwrap();
        // Stat name normalization (normalize_stat_name): short attribute
        // name Dex → full name Dexterity, matching the key space the
        // orchestration layer fills into cfg.stats.
        assert_eq!(
            m.mods[0].tags,
            vec![ModTag::PercentStat {
                stat: "Dexterity".into(),
                percent: Some(40.0),
            }]
        );

        // A captured percentage must remain in the tag, so scaling/truncating
        // the mod's BASE retains the upstream ScaleAddMod representation.
        let d = def(
            r#"{"id":"captured","pattern":"gain (\\d+(?:\\.\\d+)?)% of energy shield","mods":[
                {"name":"StunThreshold","type":"BASE","value":1,
                 "tags":[{"type":"PercentStat","stat":"EnergyShield","percent":"$1"}]}],"batch":"V2"}"#,
        );
        assert!(tag_is_mappable(
            &d.mods[0].tags[0],
            &SkillTypeTable::default()
        ));
        let r = rules(vec![d]);
        for percent in [2.0, 8.0, 13.0, 13.5] {
            let m = r
                .try_match(&format!("gain {percent}% of energy shield"), &reg)
                .unwrap();
            assert_eq!(m.mods[0].value, ModValue::Number(1.0));
            assert_eq!(
                m.mods[0].tags,
                vec![ModTag::PercentStat {
                    stat: "EnergyShield".into(),
                    percent: Some(percent),
                }]
            );
        }

        // percent omitted → None (at runtime, mult = the stat itself).
        let d = def(r#"{"id":"t2","pattern":"noop","mods":[
                {"name":"X","type":"BASE","value":1,
                 "tags":[{"type":"PercentStat","stat":"Life"}]}],"batch":"V2"}"#);
        let r = rules(vec![d]);
        let m = r.try_match("noop", &reg).unwrap();
        assert_eq!(
            m.mods[0].tags,
            vec![ModTag::PercentStat {
                stat: "Life".into(),
                percent: None,
            }]
        );
    }

    /// StatThreshold tag mapping (V2s4): a binary gate reading the
    /// cfg.stats snapshot.
    #[test]
    fn stat_threshold_tag_maps() {
        let d = def(
            r#"{"id":"t","pattern":"gain (\\d+) rage on hit while at maximum frenzy charges","mods":[
                {"name":"RageOnHit","type":"BASE","value":"$1",
                 "tags":[{"type":"StatThreshold","stat":"FrenzyCharges","threshold":3.0}]}],"batch":"V2"}"#,
        );
        let r = rules(vec![d]);
        let reg = HandlerRegistry::new();
        let m = r
            .try_match("gain 2 rage on hit while at maximum frenzy charges", &reg)
            .unwrap();
        assert_eq!(
            m.mods[0].tags,
            vec![ModTag::StatThreshold {
                stat: "FrenzyCharges".into(),
                threshold: 3.0,
                upper: false,
            }]
        );
    }

    /// MultiplierThreshold tag mapping: a binary gate.
    #[test]
    fn multiplier_threshold_tag_maps() {
        let d = def(
            r#"{"id":"t","pattern":"(\\d+)% more damage at close range","mods":[
                {"name":"Damage","type":"MORE","value":"$1",
                 "tags":[{"type":"MultiplierThreshold","var":"enemyDistance",
                          "threshold":20.0,"upper":true}]}],"batch":"V0"}"#,
        );
        let r = rules(vec![d]);
        let reg = HandlerRegistry::new();
        let m = r.try_match("30% more damage at close range", &reg).unwrap();
        assert_eq!(
            m.mods[0].tags,
            vec![ModTag::MultiplierThreshold {
                var: "enemyDistance".into(),
                threshold: 20.0,
                upper: true,
            }]
        );
    }

    /// SkillName tag mapping: a single name or a list, both lowercased
    /// uniformly; includeTransfigured is ignored (PoE2 has no transfigured
    /// gems, so it degenerates to plain equality); a missing name field →
    /// compile error.
    #[test]
    fn skill_name_tag_maps() {
        let d = def(r#"{"id":"t","pattern":"fireball explodes twice","mods":[
                {"name":"FireballExtraExplosion","type":"FLAG","value":true,
                 "tags":[{"type":"SkillName","skillName":"Fireball","includeTransfigured":true}]}],"batch":"V2"}"#);
        let r = rules(vec![d]);
        let reg = HandlerRegistry::new();
        let m = r.try_match("fireball explodes twice", &reg).unwrap();
        assert_eq!(
            m.mods[0].tags,
            vec![ModTag::SkillName {
                names: vec!["fireball".into()],
            }]
        );

        let d = def(r#"{"id":"t2","pattern":"strikes chain","mods":[
                {"name":"ChainCountMax","type":"BASE","value":1,
                 "tags":[{"type":"SkillName","skillNameList":["Flicker Strike","Viper Strike"]}]}],"batch":"V2"}"#);
        let r = rules(vec![d]);
        let m = r.try_match("strikes chain", &reg).unwrap();
        assert_eq!(
            m.mods[0].tags,
            vec![ModTag::SkillName {
                names: vec!["flicker strike".into(), "viper strike".into()],
            }]
        );

        // A missing name must not broaden the modifier to every skill.
        let d = def(r#"{"id":"t3","pattern":"noop","mods":[
                {"name":"X","type":"BASE","value":1,
                 "tags":[{"type":"SkillName"}]}],"batch":"V2"}"#);
        assert!(SpecialModRules::compile(&[d], &reg).is_err());
    }

    /// Compile-time validation of a nested mod payload: unknown inner
    /// mod_type fails fast.
    #[test]
    fn nested_bad_mod_type_fails_compile() {
        let d = def(r#"{"id":"t","pattern":"x","mods":[
                {"name":"EnemyModifier","type":"LIST","value":{"mods":[
                    {"name":"Armour","type":"MAX","value":1}]}}],"batch":"V0"}"#);
        let err = SpecialModRules::compile(&[d], &HandlerRegistry::new()).unwrap_err();
        std::assert_matches!(err, SpecialCompileError::BadModType { .. });
    }

    /// Linear-folded div: `$1 / 100`.
    #[test]
    fn ops_div_linear() {
        let d = def(r#"{"id":"t","pattern":"gain (\\d+) per cent","mods":[
                {"name":"X","type":"BASE","value":{"ref":"$1","ops":[{"div":100.0}]}}],"batch":"S1"}"#);
        let r = rules(vec![d]);
        let reg = HandlerRegistry::new();
        let m = r.try_match("gain 50 per cent", &reg).unwrap();
        assert_eq!(m.mods[0].value.as_number(), Some(0.5));
    }

    /// FLAG literal value.
    #[test]
    fn flag_literal() {
        let d = def(r#"{"id":"t","pattern":"cannot be ignited","mods":[
                {"name":"AvoidIgnite","type":"FLAG","value":true}],"batch":"S2"}"#);
        let r = rules(vec![d]);
        let reg = HandlerRegistry::new();
        let m = r.try_match("cannot be ignited", &reg).unwrap();
        assert_eq!(m.mods[0].mod_type, ModType::Flag);
        assert_eq!(m.mods[0].value.as_bool(), Some(true));
    }

    /// LIST text value (keystone/granted-passive name).
    #[test]
    fn list_text_capture() {
        let d = def(r#"{"id":"t","pattern":"allocates (.+)","mods":[
                {"name":"GrantedPassive","type":"LIST","value":"$1"}],"batch":"S2"}"#);
        let r = rules(vec![d]);
        let reg = HandlerRegistry::new();
        let m = r.try_match("allocates icebreaker", &reg).unwrap();
        assert_eq!(m.mods[0].mod_type, ModType::List);
        assert_eq!(m.mods[0].value.as_text(), Some("icebreaker"));
    }

    /// Whole-line anchoring: extra characters before/after don't match.
    #[test]
    fn anchored_no_partial_match() {
        let d = def(r#"{"id":"t","pattern":"cannot be ignited","mods":[
                {"name":"AvoidIgnite","type":"FLAG","value":true}],"batch":"S2"}"#);
        let r = rules(vec![d]);
        let reg = HandlerRegistry::new();
        assert!(r.try_match("you cannot be ignited", &reg).is_none());
        assert!(r.try_match("cannot be ignited sometimes", &reg).is_none());
    }

    /// Enum closed-set mapping: word → full ModName literal.
    #[test]
    fn enums_name_mapping() {
        let d = def(
            r#"{"id":"t","pattern":"adds (fire|cold) damage taken","enums":{"1":{"fire":"FireDamageTaken","cold":"ColdDamageTaken"}},
                "mods":[{"name":{"enum":1},"type":"BASE","value":10.0}],"batch":"S1"}"#,
        );
        let r = rules(vec![d]);
        let reg = HandlerRegistry::new();
        let m = r.try_match("adds cold damage taken", &reg).unwrap();
        assert_eq!(m.mods[0].name.as_str(), "ColdDamageTaken");
    }

    /// Condition tag mapping.
    #[test]
    fn condition_tag() {
        let d = def(r#"{"id":"t","pattern":"never crit","mods":[
                {"name":"X","type":"FLAG","value":true,
                 "tags":[{"type":"Condition","var":"NeverCrit","neg":true}]}],"batch":"S2"}"#);
        let r = rules(vec![d]);
        let reg = HandlerRegistry::new();
        let m = r.try_match("never crit", &reg).unwrap();
        assert_eq!(m.mods[0].tags.len(), 1);
        std::assert_matches!(&m.mods[0].tags[0], ModTag::Condition { var, negated, .. } if var=="NeverCrit" && *negated
        );
    }

    /// A negated SkillType tag: the skill has none of the types.
    #[test]
    fn negated_skill_type_tag() {
        let d = def(r#"{"id":"t","pattern":"not channelled","mods":[
                {"name":"X","type":"BASE","value":1,
                 "tags":[{"type":"SkillType","skillType":"SkillType:Channel","neg":true}]}],"batch":"S2"}"#);
        let r = rules(vec![d]);
        let reg = HandlerRegistry::new();
        let m = r.try_match("not channelled", &reg).unwrap();
        std::assert_matches!(
            &m.mods[0].tags[0],
            ModTag::SkillTypesNeg(types) if *types == SkillTypes::CHANNEL
        );
    }

    /// Literal Multiplier tag mapping (fork-a: Blood Mage's
    /// `MaximumLife BASE 1 × Multiplier`).
    #[test]
    fn multiplier_tag_literal() {
        let d = def(r#"{"id":"t","pattern":"life per es on body","mods":[
                {"name":"MaximumLife","type":"BASE","value":1,
                 "tags":[{"type":"Multiplier","var":"EnergyShieldOnbodyarmour","div":1}]}],"batch":"S2"}"#);
        let r = rules(vec![d]);
        let reg = HandlerRegistry::new();
        let m = r.try_match("life per es on body", &reg).unwrap();
        assert_eq!(m.mods[0].name.as_str(), "MaximumLife");
        assert_eq!(m.mods[0].tags.len(), 1);
        std::assert_matches!(
            &m.mods[0].tags[0],
            ModTag::Multiplier { var, div, .. } if var == "EnergyShieldOnbodyarmour" && *div == 1.0
        );
    }

    /// A slot tag scopes the modifier to the item in that slot, under the
    /// slot's stable id.
    #[test]
    fn slot_name_tag() {
        let d = def(
            r#"{"id":"t","pattern":"evasion from body armour is halved","mods":[
                {"name":"Evasion","type":"MORE","value":-50,
                 "tags":[{"type":"SlotName","slotName":"Body Armour"}]}],"batch":"S2"}"#,
        );
        let r = rules(vec![d]);
        let reg = HandlerRegistry::new();
        let m = r
            .try_match("evasion from body armour is halved", &reg)
            .unwrap();
        assert_eq!(m.mods[0].slot_name(), Some("bodyarmour"));
    }

    #[test]
    fn unmapped_tag_fails_instead_of_widening_the_effect() {
        let d = def(r#"{"id":"t","pattern":"body armour grants x","mods":[
                {"name":"X","type":"FLAG","value":true,
                 "tags":[{"type":"ItemCondition","itemSlot":"Body Armour","rarityCond":"NORMAL"}]}],"batch":"S2"}"#);
        let error = SpecialModRules::compile(&[d], &HandlerRegistry::new()).unwrap_err();
        assert!(error.to_string().contains("unsupported tag ItemCondition"));
    }

    #[test]
    fn unregistered_handler_fails_at_compile_time() {
        let d = def(
            r#"{"id":"t","pattern":"explode on kill","handler_id":"special:explode","batch":"S2"}"#,
        );
        let error = SpecialModRules::compile(&[d], &HandlerRegistry::new()).unwrap_err();
        assert!(error.to_string().contains("unregistered handler"));
    }

    /// Compile error: duplicate id.
    #[test]
    fn duplicate_id_errors() {
        let a = def(
            r#"{"id":"dup","pattern":"a","mods":[{"name":"X","type":"FLAG","value":true}],"batch":"S2"}"#,
        );
        let b = def(
            r#"{"id":"dup","pattern":"b","mods":[{"name":"Y","type":"FLAG","value":true}],"batch":"S2"}"#,
        );
        let err = SpecialModRules::compile(&[a, b], &HandlerRegistry::new()).unwrap_err();
        std::assert_matches!(err, SpecialCompileError::DuplicateId { .. });
    }

    /// Compile error: invalid regex.
    #[test]
    fn bad_pattern_errors() {
        let a = def(
            r#"{"id":"t","pattern":"(unclosed","mods":[{"name":"X","type":"FLAG","value":true}],"batch":"S2"}"#,
        );
        let err = SpecialModRules::compile(&[a], &HandlerRegistry::new()).unwrap_err();
        std::assert_matches!(err, SpecialCompileError::BadPattern { .. });
    }

    /// Compile error: unknown mod_type.
    #[test]
    fn bad_mod_type_errors() {
        let a = def(
            r#"{"id":"t","pattern":"a","mods":[{"name":"X","type":"WAT","value":1.0}],"batch":"S2"}"#,
        );
        let err = SpecialModRules::compile(&[a], &HandlerRegistry::new()).unwrap_err();
        std::assert_matches!(err, SpecialCompileError::BadModType { .. });
    }

    /// Representative entries from the C-2 safe batch (plain INC/BASE
    /// templates for gaps in vendor's name table, verified:false):
    /// instantiation → expected Modifier (name/type/value).
    #[test]
    fn c2_safe_batch_representative() {
        let cases = [
            (
                r#"{"id":"increased_skill_effect_duration","pattern":"(\\d+)% increased skill effect duration","mods":[{"name":"Duration","type":"INC","value":"$1"}],"batch":"S1"}"#,
                "12% increased skill effect duration",
                "Duration",
                ModType::Inc,
                12.0,
            ),
            (
                r#"{"id":"charm_slots_colon","pattern":"charm slots: (\\d+)","mods":[{"name":"CharmLimit","type":"BASE","value":"$1"}],"batch":"S1"}"#,
                "charm slots: 3",
                "CharmLimit",
                ModType::Base,
                3.0,
            ),
            (
                r#"{"id":"life_regeneration_per_second","pattern":"(\\d+(?:\\.\\d+)?) life regeneration per second","mods":[{"name":"LifeRegen","type":"BASE","value":"$1"}],"batch":"S1"}"#,
                "5.5 life regeneration per second",
                "LifeRegen",
                ModType::Base,
                5.5,
            ),
        ];
        let reg = HandlerRegistry::new();
        for (json, line, name, mod_type, value) in cases {
            let r = rules(vec![def(json)]);
            let m = r
                .try_match(line, &reg)
                .unwrap_or_else(|| panic!("should match {line}"));
            assert_eq!(m.mods.len(), 1, "{line}");
            assert_eq!(m.mods[0].name.as_str(), name, "{line}");
            assert_eq!(m.mods[0].mod_type, mod_type, "{line}");
            assert_eq!(m.mods[0].value.as_number(), Some(value), "{line}");
            assert!(!m.verified);
        }
    }

    #[test]
    fn enemy_modifier_inner_condition_tags_normalize_to_enemy_namespace() {
        let d = def(
            r#"{"id":"bleed_aggravated_cursed","pattern":"bleeding you inflict on cursed targets is aggravated","mods":[{"name":"EnemyModifier","type":"LIST","value":{"mods":[{"name":"Condition:BleedAggravated","type":"FLAG","value":true,"tags":[{"type":"Condition","var":"Cursed"},{"type":"Condition","var":"Effective"}]}]}}],"batch":"V0"}"#,
        );
        let r = rules(vec![d]);
        let m = r
            .try_match(
                "bleeding you inflict on cursed targets is aggravated",
                &HandlerRegistry::new(),
            )
            .expect("should match");
        let ModValue::NestedMods(inner) = &m.mods[0].value else {
            panic!("expected NestedMods");
        };
        assert_eq!(inner[0].name.as_str(), "Condition:BleedAggravated");
        assert!(inner[0].tags.iter().any(
            |t| matches!(t, ModTag::Condition { var, negated: false, actor: None } if var == "EnemyCursed")
        ));
        assert!(inner[0].tags.iter().any(
            |t| matches!(t, ModTag::Condition { var, negated: false, actor: None } if var == "Effective")
        ));
    }

    #[test]
    fn rejects_ungrouped_top_level_alternation() {
        let bad = def(
            r#"{"id":"bad_alt","pattern":"foo|bar","mods":[{"name":"Life","type":"BASE","value":1}],"batch":"S2"}"#,
        );
        let err = SpecialModRules::compile(&[bad], &HandlerRegistry::new())
            .expect_err("ungrouped top-level alternation must fail compile");
        assert!(
            matches!(err, SpecialCompileError::BadPattern { ref entry_id, .. } if entry_id == "bad_alt"),
            "unexpected error: {err:?}"
        );

        let good = def(
            r#"{"id":"good_alt","pattern":"(?:foo|bar)","mods":[{"name":"Life","type":"BASE","value":1}],"batch":"S2"}"#,
        );
        let compiled = SpecialModRules::compile(&[good], &HandlerRegistry::new())
            .expect("grouped alternation compiles");
        assert!(compiled.try_match("foo", &HandlerRegistry::new()).is_some());
        assert!(
            compiled
                .try_match("foo extra", &HandlerRegistry::new())
                .is_none()
        );
    }

    #[test]
    fn vendor_entry_with_retired_skill_type_is_skipped_while_curated_fails() {
        use pobr_data::catalog::skill_types::ActiveSkillTypeDef;
        let table = SkillTypeTable::new(&[ActiveSkillTypeDef {
            id: "Attack".into(),
            index: 1,
        }])
        .unwrap();
        let retired_vendor = def(
            r#"{"id":"vnd_stance","pattern":"stance skills have (\\d+)% cooldown","mods":[{"name":"Cooldown","type":"INC","value":"$1","tags":[{"type":"SkillType","skillType":"Stance"}]}],"batch":"V0"}"#,
        );
        let compiled = SpecialModRules::compile_with_vendor(
            &[],
            std::slice::from_ref(&retired_vendor),
            &HandlerRegistry::new(),
            table.clone(),
        )
        .expect("retired vendor SkillType should be skipped");
        assert!(
            compiled
                .try_match("stance skills have 10% cooldown", &HandlerRegistry::new())
                .is_none()
        );
        let err = SpecialModRules::compile_with_vendor(
            &[retired_vendor],
            &[],
            &HandlerRegistry::new(),
            table,
        )
        .expect_err("curated rule with unknown SkillType must still fail");
        assert!(
            matches!(err, SpecialCompileError::InvalidRule { ref reason, .. } if reason == "unsupported SkillType values"),
            "unexpected error: {err:?}"
        );
    }
}
