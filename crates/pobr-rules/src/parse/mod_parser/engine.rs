//! Data-driven parseMod orchestration (vendor `ModParser.lua:6389-6755`).
//!
//! Entry point: [`parse_mod_engine`]`(text, &CompiledParserRules) -> ParseOutcome`.
//! The engine is already the main calc path: the orchestration layer always loads
//! `mod_parser_rules.json` via pobr-gamedata, compiles it into [`CompiledParserRules`], and
//! injects it into the session; legacy only serves as a fallback when engine rules aren't injected.
//!
//! Main sequence (mirrors vendor step by step):
//! 1. PoBR pre-pass (bracket stripping + whitespace normalization + a lowercase view, reusing
//!    legacy's semantics);
//! 2. unsupported table lookup;
//! 3. pre_flags scan (replicating the vendor quirk of appending a trailing space to the line);
//! 4. formList scan, no match → Unsupported;
//! 5. modTagList scan ×2;
//! 6. dispatch by form (forms.rs) → name/suffix/value;
//! 7. modFlagList scan;
//! 8. merge flags/keywordFlags/tagList → produce Vec<Modifier>;
//! 9. misc wrapping (addToAura/newAura/addToMinion/addToSkill/applyToEnemy → LIST mod);
//! 10. leftover non-whitespace text → unparsed.
//!
//! Wiring up the special channel / skillNameList / order=1/2 double pass tracks dual-run
//! coverage progress (steps 3/5; this batch implements the form main path first to reach C1
//! corpus diff=0 shape parity — special-channel wiring is deferred as a follow-up item, see
//! report §2.4).

use pobr_data::catalog::parser_rules::{RuleEffectsDef, StatMapValue, TagTemplate};
use pobr_data::prelude::ModType;

use super::compiled::CompiledParserRules;
use super::forms::{FormReject, eval_form};
use super::outcome::{ParseOutcome, ParseStatus, SpecialMatchMeta};
use super::template::{compile_tag, try_compile_flags, try_compile_keyword_flags};
use crate::{ModTag, ModValue, Modifier};
use pobr_calc::model::modifier::{mark_resistance_expansions, resistance_expansion};
use pobr_data::modifier::{KeywordFlags, ModFlags};
use pobr_data::skill::{SkillTypeTable, SkillTypes};
use pobr_data::text::strip_display_markup;

/// Silent-degradation diagnostics from engine parsing (surfaced for A2): returned alongside
/// [`parse_mod_engine_diag`] and aggregated per line in the corpus report. Not carried on
/// [`ParseOutcome`] (would touch all 40 construction sites) and not part of canonical (the C1
/// dual-run gate doesn't compare it).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct EngineDiag {
    /// Count of tags silently dropped when a pre_flag entry matched but the tag has no pobr
    /// landing type (dropping a tag broadens the modifier's scope into an approximate
    /// global-effect — the over-apply risk surface).
    pub dropped_pre_flag_tags: u16,
}

/// Parse one modifier line data-driven. Never errors (same closure as legacy's `Unsupported`;
/// empty input returns an empty Unsupported outcome).
///
/// Results are memoized via [`CompiledParserRules::memo`] — parsing is a pure function of
/// (text, rule set), so repeated lines (re-ingest / per-gem scans) hit the cache directly. The
/// diagnostic path [`parse_mod_engine_diag`] bypasses the cache (it needs a fresh diag count
/// each time).
pub fn parse_mod_engine(text: &str, rules: &CompiledParserRules) -> ParseOutcome {
    if let Some(cached) = rules.memo.get(text) {
        return cached;
    }
    let outcome = parse_mod_engine_diag(text, rules).0;
    rules.memo.insert(text, &outcome);
    outcome
}

/// Diagnostic variant of [`parse_mod_engine`]: also returns the silent-degradation count (for
/// the A2 report; both share the same implementation).
pub fn parse_mod_engine_diag(
    text: &str,
    rules: &CompiledParserRules,
) -> (ParseOutcome, EngineDiag) {
    parse_mod_engine_inner(text, true, rules)
}

fn parse_mod_engine_inner(
    text: &str,
    allow_past_8s: bool,
    rules: &CompiledParserRules,
) -> (ParseOutcome, EngineDiag) {
    let original = text.trim();
    if original.is_empty() {
        return (unsupported(text), EngineDiag::default());
    }
    let normalized = normalize_spaces(&strip_display_markup(original));
    let lower = normalized.to_ascii_lowercase();
    if rules.unsupported.contains(&lower) {
        return (
            ParseOutcome {
                mods: Vec::new(),
                status: ParseStatus::Unsupported,
                unparsed: Some(normalized),
                special_meta: None,
            },
            EngineDiag::default(),
        );
    }
    let mut diag = EngineDiag::default();
    let outcome = parse_mod_engine_normalized(original, &normalized, &lower, rules, &mut diag);
    if outcome.is_complete() {
        return (outcome, diag);
    }
    if let Some((mut cand_outcome, cand_diag)) =
        try_1_0_wording_fallbacks(&normalized, rules, &outcome, &diag)
    {
        for modifier in &mut cand_outcome.mods {
            restore_modifier_source(modifier, original);
        }
        return (cand_outcome, cand_diag);
    }
    if allow_past_8s
        && let Some((mut cand_outcome, cand_diag)) =
            try_past_8_seconds_fallback(&normalized, rules, &outcome, &diag)
    {
        for modifier in &mut cand_outcome.mods {
            restore_modifier_source(modifier, original);
        }
        return (cand_outcome, cand_diag);
    }
    if allow_past_8s
        && let Some((mut cand_outcome, cand_diag)) =
            try_per_tribute_fallback(&normalized, rules, &outcome, &diag)
    {
        for modifier in &mut cand_outcome.mods {
            restore_modifier_source(modifier, original);
        }
        return (cand_outcome, cand_diag);
    }
    (outcome, diag)
}

fn contains_ascii_ci(haystack: &str, needle_lower: &[u8]) -> bool {
    haystack.as_bytes().windows(needle_lower.len()).any(|w| {
        w.iter()
            .zip(needle_lower)
            .all(|(a, b)| a.to_ascii_lowercase() == *b)
    })
}

fn try_1_0_wording_fallbacks(
    normalized: &str,
    rules: &CompiledParserRules,
    primary: &ParseOutcome,
    primary_diag: &EngineDiag,
) -> Option<(ParseOutcome, EngineDiag)> {
    let rewrites: [fn(&str) -> Option<String>; 4] = [
        rewrite_target_to_enemy,
        rewrite_two_metres_to_close_range,
        rewrite_have_pierced_to_contracted,
        rewrite_while_blocking_to_actively_blocking,
    ];
    let mut candidates = Vec::new();
    for rewrite in rewrites {
        if let Some(candidate) = rewrite(normalized)
            && candidate != normalized
            && !candidates.contains(&candidate)
        {
            candidates.push(candidate);
        }
    }
    if candidates.is_empty() {
        return None;
    }
    let mut frontier = candidates.clone();
    for _depth in 0..2 {
        let mut next_frontier = Vec::new();
        for base in &frontier {
            for rewrite in rewrites {
                if let Some(candidate) = rewrite(base)
                    && candidate != normalized
                    && !candidates.contains(&candidate)
                {
                    candidates.push(candidate.clone());
                    next_frontier.push(candidate);
                }
            }
        }
        if next_frontier.is_empty() {
            break;
        }
        frontier = next_frontier;
    }

    for candidate in candidates {
        let cand_lower = candidate.to_ascii_lowercase();
        if rules.unsupported.contains(&cand_lower) {
            continue;
        }
        let mut cand_diag = EngineDiag::default();
        let cand_outcome =
            parse_mod_engine_normalized(&candidate, &candidate, &cand_lower, rules, &mut cand_diag);
        let preserves_tag_quality = primary.status != ParseStatus::Parsed
            || cand_diag.dropped_pre_flag_tags <= primary_diag.dropped_pre_flag_tags;
        if cand_outcome.is_complete() && preserves_tag_quality {
            return Some((cand_outcome, cand_diag));
        }
    }
    None
}

fn previous_ascii_word(text: &str, pos: usize) -> &str {
    text[..pos]
        .trim_end()
        .rsplit(|c: char| !c.is_ascii_alphanumeric() && c != '\'')
        .next()
        .unwrap_or("")
}

fn is_literal_targets_phrase(text: &str, start: usize, end: usize) -> bool {
    if previous_ascii_word(text, start).eq_ignore_ascii_case("pierced") {
        return true;
    }
    let after = text[end..].trim_start();
    const PHRASE: &str = "they pierce";
    after
        .get(..PHRASE.len())
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(PHRASE))
        && after
            .as_bytes()
            .get(PHRASE.len())
            .is_none_or(|b| !b.is_ascii_alphanumeric())
}

fn ascii_regex(pattern: &str, label: &str) -> regex::Regex {
    regex::RegexBuilder::new(pattern)
        .unicode(false)
        .build()
        .unwrap_or_else(|err| panic!("invalid {label}: {err}"))
}

fn rewrite_target_to_enemy(text: &str) -> Option<String> {
    if !contains_ascii_ci(text, b"target") {
        return None;
    }
    static TARGET_RE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        ascii_regex(r"(?i)\b(targets|target's|target)\b", "target regex")
    });
    let mut out = String::with_capacity(text.len() + 8);
    let mut last = 0;
    let mut changed = false;
    for m in TARGET_RE.find_iter(text) {
        out.push_str(&text[last..m.start()]);
        let raw = m.as_str();
        let upper = raw.as_bytes()[0].is_ascii_uppercase();
        let replacement = match raw.to_ascii_lowercase().as_str() {
            "targets"
                if is_verb_target_context(text, m.start(), m.end())
                    || is_literal_targets_phrase(text, m.start(), m.end()) =>
            {
                raw
            }
            "targets" => {
                if upper {
                    "Enemies"
                } else {
                    "enemies"
                }
            }
            "target's" => {
                if upper {
                    "Enemy's"
                } else {
                    "enemy's"
                }
            }
            _ if is_verb_target_context(text, m.start(), m.end()) => raw,
            _ => {
                if upper {
                    "Enemy"
                } else {
                    "enemy"
                }
            }
        };
        if replacement != raw {
            changed = true;
        }
        out.push_str(replacement);
        last = m.end();
    }
    out.push_str(&text[last..]);
    changed.then_some(out)
}

fn is_verb_target_context(text: &str, start: usize, end: usize) -> bool {
    let prev_word = previous_ascii_word(text, start);
    if matches!(
        prev_word.to_ascii_lowercase().as_str(),
        "can" | "cannot" | "can't" | "will" | "must" | "may" | "also" | "not"
    ) {
        return true;
    }

    let after = text[end..].trim_start();
    if after.as_bytes().first().is_some_and(u8::is_ascii_digit) {
        return true;
    }
    let next_end = after
        .find(|c: char| !c.is_ascii_alphanumeric())
        .unwrap_or(after.len());
    let next_word = after[..next_end].to_ascii_lowercase();
    if matches!(next_word.as_str(), "a" | "an" | "additional" | "extra") {
        return true;
    }
    if next_word == "up" {
        let rest = after[next_end..].trim_start();
        let second_end = rest
            .find(|c: char| !c.is_ascii_alphanumeric())
            .unwrap_or(rest.len());
        if rest[..second_end].eq_ignore_ascii_case("to") {
            return true;
        }
    }
    false
}

fn rewrite_two_metres_to_close_range(text: &str) -> Option<String> {
    if !contains_ascii_ci(text, b"within 2") {
        return None;
    }
    static PER_RE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        ascii_regex(
            r"(?i)\bper (?:enemy|target) within 2 ?(?:metres|m)(?: of you)?\b",
            "per-close-range regex",
        )
    });
    static AT_RE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        ascii_regex(
            r"(?i)(?:\bagainst (?:enemies|an enemy|targets|a target) )?\bwithin 2 ?(?:metres|m)(?: of you)?\b",
            "close-range regex",
        )
    });
    let per_replaced = PER_RE.replace_all(text, "per enemy in close range");
    let mut changed = matches!(per_replaced, std::borrow::Cow::Owned(_));
    let source = per_replaced.as_ref();
    let mut out = String::with_capacity(source.len() + 16);
    let mut last = 0;
    for m in AT_RE.find_iter(source) {
        out.push_str(&source[last..m.start()]);
        let raw = m.as_str();
        let has_against = raw
            .get(..8)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("against "));
        let prev = previous_ascii_word(source, m.start());
        let non_enemy_subject = !has_against
            && matches!(
                prev.to_ascii_lowercase().as_str(),
                "minion"
                    | "minions"
                    | "ally"
                    | "allies"
                    | "totem"
                    | "totems"
                    | "corpse"
                    | "corpses"
                    | "companion"
                    | "companions"
                    | "spectre"
                    | "spectres"
                    | "player"
                    | "players"
                    | "party"
                    | "member"
                    | "members"
            );
        if non_enemy_subject {
            out.push_str(raw);
        } else {
            out.push_str("at close range");
            changed = true;
        }
        last = m.end();
    }
    out.push_str(&source[last..]);
    changed.then_some(out)
}

fn rewrite_have_pierced_to_contracted(text: &str) -> Option<String> {
    if !contains_ascii_ci(text, b"have pierced") {
        return None;
    }
    static HAVE_PIERCED_RE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        ascii_regex(
            r"(?i)\bfor each time they have pierced\b",
            "have-pierced regex",
        )
    });
    match HAVE_PIERCED_RE.replace_all(text, "for each time they've pierced") {
        std::borrow::Cow::Owned(s) if s != text => Some(s),
        _ => None,
    }
}

fn match_past_8s_trailing(normalized: &str) -> Option<(&str, &'static str)> {
    if !contains_ascii_ci(normalized, b"in the past 8 seconds") {
        return None;
    }
    static PAST_8S_RE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        ascii_regex(
            concat!(
                r"(?i)(?:,\s*|\s+)if (?:you(?:'ve| have) (?:",
                r"consumed an? (?<charge>endurance|frenzy|power) charge",
                r"|used a (?:(?<flask>life|mana) )?flask",
                r"|(?<ailment>inflicted a damaging ailment))",
                r"|(?<impale>your hits have extracted impale)) in the past 8 seconds$",
            ),
            "past-8s trailing regex",
        )
    });
    let caps = PAST_8S_RE.captures(normalized)?;
    let whole = caps.get(0)?;
    let base_clause = normalized[..whole.start()].trim_end_matches([',', ' ']);
    if base_clause.is_empty() {
        return None;
    }
    let cond_var = if caps.name("ailment").is_some() {
        "InflictedDamagingAilmentPast8Seconds"
    } else if caps.name("impale").is_some() {
        "ExtractedImpalePast8Seconds"
    } else if let Some(charge) = caps.name("charge") {
        match charge.as_str().to_ascii_lowercase().as_str() {
            "endurance" => "ConsumedEnduranceChargePast8Seconds",
            "frenzy" => "ConsumedFrenzyChargePast8Seconds",
            "power" => "ConsumedPowerChargePast8Seconds",
            _ => return None,
        }
    } else if let Some(flask) = caps.name("flask") {
        match flask.as_str().to_ascii_lowercase().as_str() {
            "life" => "UsedLifeFlaskPast8Seconds",
            "mana" => "UsedManaFlaskPast8Seconds",
            _ => return None,
        }
    } else {
        "UsedFlaskPast8Seconds"
    };
    Some((base_clause, cond_var))
}

fn try_past_8_seconds_fallback(
    normalized: &str,
    rules: &CompiledParserRules,
    primary: &ParseOutcome,
    primary_diag: &EngineDiag,
) -> Option<(ParseOutcome, EngineDiag)> {
    use crate::ModTag;

    let (base_clause, cond_var) = match_past_8s_trailing(normalized)?;
    let (mut cand_outcome, cand_diag) = parse_mod_engine_inner(base_clause, false, rules);
    let preserves_tag_quality = primary.status != ParseStatus::Parsed
        || cand_diag.dropped_pre_flag_tags <= primary_diag.dropped_pre_flag_tags;
    if cand_outcome.is_complete() && preserves_tag_quality && !cand_outcome.mods.is_empty() {
        for modifier in &mut cand_outcome.mods {
            modifier.tags.push(ModTag::condition(cond_var, false));
        }
        return Some((cand_outcome, cand_diag));
    }
    None
}

fn match_per_tribute_trailing(normalized: &str) -> Option<(&str, f64)> {
    if !contains_ascii_ci(normalized, b"tribute") {
        return None;
    }
    static PER_TRIBUTE_RE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        ascii_regex(r"(?i)\s+per\s+(\d+)\s+tribute$", "per-tribute regex")
    });
    let caps = PER_TRIBUTE_RE.captures(normalized)?;
    let whole = caps.get(0)?;
    let div: u32 = caps.get(1)?.as_str().parse().ok()?;
    if div == 0 {
        return None;
    }
    let base_clause = normalized[..whole.start()].trim_end_matches([',', ' ']);
    if base_clause.is_empty() {
        return None;
    }
    Some((base_clause, f64::from(div)))
}

fn all_modifiers_numeric(mods: &[Modifier]) -> bool {
    mods.iter().all(|m| match &m.value {
        ModValue::Number(_) => true,
        ModValue::NestedMods(inner) => !inner.is_empty() && all_modifiers_numeric(inner),
        ModValue::Bool(_) | ModValue::Text(_) => false,
    })
}

fn prepend_tribute_multiplier(modifier: &mut Modifier, div: f64) {
    if let ModValue::NestedMods(inner) = &mut modifier.value {
        for nested in inner {
            prepend_tribute_multiplier(nested, div);
        }
        return;
    }
    // Insert before PercentStat so "Recover 1% of maximum Life on Kill per 50 Tribute"
    // scales the percentage before PercentStat rounds up the recovered amount.
    modifier.tags.insert(
        0,
        ModTag::Multiplier {
            var: "Tribute".into(),
            div,
            limit: None,
            actor: None,
            limit_var: None,
            limit_actor: None,
            invert: false,
            limit_total: false,
        },
    );
}

/// Applies trailing `per N Tribute` scaling (AlternatePassiveSkills abyss notables)
/// to lines whose base clause is matched by a whole-line special rule.
fn try_per_tribute_fallback(
    normalized: &str,
    rules: &CompiledParserRules,
    primary: &ParseOutcome,
    primary_diag: &EngineDiag,
) -> Option<(ParseOutcome, EngineDiag)> {
    let (base_clause, div) = match_per_tribute_trailing(normalized)?;
    let (mut cand_outcome, cand_diag) = parse_mod_engine_inner(base_clause, false, rules);
    let preserves_tag_quality = primary.status != ParseStatus::Parsed
        || cand_diag.dropped_pre_flag_tags <= primary_diag.dropped_pre_flag_tags;
    if !cand_outcome.is_complete() || !preserves_tag_quality {
        return None;
    }
    if cand_outcome.mods.is_empty() {
        return cand_outcome
            .special_meta
            .is_some()
            .then_some((cand_outcome, cand_diag));
    }
    if !all_modifiers_numeric(&cand_outcome.mods) {
        return None;
    }
    for modifier in &mut cand_outcome.mods {
        prepend_tribute_multiplier(modifier, div);
    }
    Some((cand_outcome, cand_diag))
}

fn rewrite_while_blocking_to_actively_blocking(text: &str) -> Option<String> {
    if !contains_ascii_ci(text, b"while blocking") {
        return None;
    }
    static WHILE_BLOCKING_RE: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| ascii_regex(r"(?i)\bwhile blocking\b", "while-blocking regex"));
    match WHILE_BLOCKING_RE.replace_all(text, "while actively blocking") {
        std::borrow::Cow::Owned(s) if s != text => Some(s),
        _ => None,
    }
}

fn restore_modifier_source(modifier: &mut Modifier, source: &str) {
    modifier.source = Some(source.to_string());
    if let ModValue::NestedMods(inner) = &mut modifier.value {
        for nested in inner {
            restore_modifier_source(nested, source);
        }
    }
}

#[cfg(test)]
mod wording_fallback_tests {
    use super::{
        match_past_8s_trailing, rewrite_target_to_enemy, rewrite_two_metres_to_close_range,
        rewrite_while_blocking_to_actively_blocking,
    };

    #[test]
    fn rewrites_noun_targets_without_touching_verb_uses() {
        let rewrite = |s: &str| rewrite_target_to_enemy(s).unwrap_or_else(|| s.to_string());
        assert_eq!(
            rewrite("25% increased Damage against Targets"),
            "25% increased Damage against Enemies"
        );
        assert_eq!(
            rewrite("Hits against Target's Armour"),
            "Hits against Enemy's Armour"
        );
        assert_eq!(rewrite("Target cannot Evade"), "Enemy cannot Evade");
        assert_eq!(
            rewrite("Projectiles deal 20% more damage to targets in the first 3.5 metres"),
            "Projectiles deal 20% more damage to enemies in the first 3.5 metres"
        );
        for verb_sentence in [
            "Skills target 1 additional Enemy",
            "Skill targets 1 additional Enemy",
            "Projectiles target a nearby Enemy",
            "Chains target an additional Enemy",
            "Projectiles target extra Enemies",
            "Skills target up to 3 Enemies",
            "Skills can target Enemies behind you",
            "Skills cannot target Totems",
            "Attacks will target nearby Corpses",
            "Must target a Corpse",
            "25% increased Damage against pierced targets",
            "25% increased Damage against targets they pierce",
        ] {
            assert_eq!(
                rewrite_target_to_enemy(verb_sentence),
                None,
                "{verb_sentence}"
            );
        }
        assert_eq!(
            rewrite("Skills target 1 additional Target"),
            "Skills target 1 additional Enemy"
        );
        assert_eq!(
            rewrite("Skill targets 1 additional Target"),
            "Skill targets 1 additional Enemy"
        );
        assert_eq!(
            rewrite_two_metres_to_close_range(
                "Minions within 2 metres of you deal 20% increased Damage"
            ),
            None
        );
    }

    #[test]
    fn rewrites_selected_1_0_charge_flask_and_blocking_phrases() {
        assert_eq!(
            match_past_8s_trailing(
                "10% increased Armour if you've consumed an Endurance Charge in the past 8 seconds"
            ),
            Some((
                "10% increased Armour",
                "ConsumedEnduranceChargePast8Seconds"
            ))
        );
        assert_eq!(
            match_past_8s_trailing(
                "15% increased Damage if you've consumed a Frenzy Charge in the past 8 seconds"
            ),
            Some(("15% increased Damage", "ConsumedFrenzyChargePast8Seconds"))
        );
        assert_eq!(
            match_past_8s_trailing(
                "20% increased Critical Damage Bonus if you've consumed a Power Charge in the past 8 seconds"
            ),
            Some((
                "20% increased Critical Damage Bonus",
                "ConsumedPowerChargePast8Seconds"
            ))
        );
        assert_eq!(
            match_past_8s_trailing(
                "Recover 3% of maximum Life on Kill if you have used a Life Flask in the past 8 seconds"
            ),
            Some((
                "Recover 3% of maximum Life on Kill",
                "UsedLifeFlaskPast8Seconds"
            ))
        );
        assert_eq!(
            match_past_8s_trailing(
                "30% increased Spell Damage if you've used a Mana Flask in the past 8 seconds"
            ),
            Some(("30% increased Spell Damage", "UsedManaFlaskPast8Seconds"))
        );
        assert_eq!(
            match_past_8s_trailing(
                "10% increased Attack Speed if you've used a Flask in the past 8 seconds"
            ),
            Some(("10% increased Attack Speed", "UsedFlaskPast8Seconds"))
        );
        assert_eq!(
            rewrite_while_blocking_to_actively_blocking(
                "10% reduced Movement Speed Penalty while Blocking"
            )
            .as_deref(),
            Some("10% reduced Movement Speed Penalty while actively blocking")
        );
        // Genuine 8s window stats and unrelated block wording must stay untouched.
        assert_eq!(
            match_past_8s_trailing(
                "35% increased Damage if you've dealt a Critical Hit in the past 8 seconds"
            ),
            None
        );
        assert_eq!(
            rewrite_while_blocking_to_actively_blocking("Gain 10 Energy Shield when you Block"),
            None
        );
        assert_eq!(
            rewrite_while_blocking_to_actively_blocking(
                "10% reduced Movement Speed Penalty while Actively Blocking"
            ),
            None
        );
    }
}

/// All matching special IDs, including shadowed entries, in runtime priority order.
/// Uses the same normalization as parsing; an unsupported-table entry can still
/// prevent these candidates from being selected (inspect ParseOutcome for the winner).
pub fn matching_special_entry_ids<'a>(text: &str, rules: &'a CompiledParserRules) -> Vec<&'a str> {
    let normalized = normalize_spaces(&strip_display_markup(text.trim())).to_ascii_lowercase();
    rules.special.matching_entry_ids(&normalized)
}

fn parse_mod_engine_normalized(
    original: &str,
    normalized: &str,
    lower: &str,
    rules: &CompiledParserRules,
    diag: &mut EngineDiag,
) -> ParseOutcome {
    // 2b. Whole-line special rules. Curated/derived entries (and explicit
    // overrides compiled as primary) outrank PoBR's Rust rules; imported
    // vendor entries are only a fallback. All special entries are searched
    // once, so the first-match and audit ordering stay identical.
    let matched = rules.special.try_match(lower, &rules.special_handlers);
    if matched.as_ref().is_none_or(|m| m.vendor_fallback)
        && let Some(outcome) = try_match_pobr_rule(lower, original)
    {
        return outcome;
    }
    if let Some(mut matched) = matched {
        mark_resistance_expansions(matched.mods.iter_mut());
        let mods: Vec<Modifier> = matched
            .mods
            .into_iter()
            .map(|mut inner| {
                inner.source = Some(original.to_string());
                inner
            })
            .collect();
        // A special match consumes the whole line. An empty mods result is
        // still Parsed (pure recognition), with no leftover text.
        return ParseOutcome {
            mods,
            status: ParseStatus::Parsed,
            unparsed: None,
            special_meta: Some(SpecialMatchMeta {
                entry_id: matched.entry_id,
                verified: matched.verified,
                no_effect: matched.no_effect,
            }),
        };
    }

    // working line: vendor appends a trailing space before form scanning, `line = line .. " "`.
    let mut work = format!("{normalized} ");

    // 3. pre_flags scan (pattern, mostly ^-anchored).
    let mut effects_acc = EffectsAccumulator::default();
    {
        let lw = work.to_ascii_lowercase();
        if let Some((idx, _m, rest)) = rules.pre_flags.scan(&lw, &work) {
            let payload = rules.pre_flags.payload(idx);
            // Handler-backed entries: conservatively skip the effects (produce no mod, leave
            // it as unparsed) — this batch doesn't wire up the handler registry (Track A found
            // only 3 handler-backed entries in practice).
            if payload.handler_id.is_none() {
                // Note: when the absorb drop count is >0 (a tag has a type pobr has no landing
                // point for), we **keep the silent tag drop** — a large number of pre_flag
                // entries (buff/aura-domain prefixes) rely on the approximation of taking
                // global effect once the tag is dropped (most downstream cfg consumers lack a
                // skill_types bit). Tightening this to a conservative mismatch measured -4
                // def@5% / -9 @10% in practice. Scope tightening will land incrementally as
                // downstream per-skill cfg rolls out (same treatment as tag_phrase). The drop
                // count is recorded in diag (A2 report).
                diag.dropped_pre_flag_tags +=
                    effects_acc.absorb_pre_flag(payload, &_m.captures, &rules.skill_type_table);
                if effects_acc.unknown_scope {
                    return unsupported(original);
                }
                work = rest;
            }
        }
    }

    // 4. formList scan.
    let (form_id, form_match, after_form) = {
        let lw = work.to_ascii_lowercase();
        match rules.forms.scan(&lw, &work) {
            Some((idx, m, rest)) => (rules.forms.payload(idx).clone(), m, rest),
            None => return unsupported_remaining(&work),
        }
    };
    work = after_form;

    // 5. modTagList scan ×2 (entries can carry two tags).
    for _ in 0..2 {
        let lw = work.to_ascii_lowercase();
        match rules.tag_phrases.scan(&lw, &work) {
            Some((idx, m, rest)) => {
                let payload = rules.tag_phrases.payload(idx);
                if payload.handler_id.is_some() {
                    // Handler-backed: not wired up this batch, stop the tag scan (conservative).
                    break;
                }
                let dropped = effects_acc.absorb_tag_phrase(
                    &payload.effects,
                    &m.captures,
                    &rules.skill_type_table,
                );
                if effects_acc.unknown_scope {
                    return unsupported(original);
                }
                work = rest;
                if dropped > 0 {
                    // A tag has a type pobr has no landing point for → conservatively mismatch
                    // the whole line.
                    return unsupported_remaining(&work);
                }
            }
            None => break,
        }
    }

    // 6. form dispatch (name/suffix/value are resolved inside forms.rs, including any
    // form-internal scan).
    let lw = work.to_ascii_lowercase();
    let form_result = match eval_form(&form_id, &form_match, &lw, &work, rules) {
        Ok(r) => r,
        Err(FormReject::EmptyTable) => {
            // vendor `return {}, line`: recognized but produced nothing (Parsed, empty mods).
            return ParseOutcome {
                mods: Vec::new(),
                status: ParseStatus::Parsed,
                unparsed: tail_unparsed(&work),
                special_meta: None,
            };
        }
        Err(FormReject::Nil) => return unsupported_remaining(&work),
    };
    work = form_result.remaining.clone();

    // 6b. Inject the effects (keyword_flags / flags / tags) carried by a matched name_map entry
    //     into the accumulator (.3 normalization: keywordFlags/tags on vendor modNameList
    //     entries — e.g. the DamageType tag on each damage-type special name, or the Poison kw
    //     on `magnitude of poison you inflict`).
    if let Some(name_eff) = &form_result.name_effects {
        let dropped = effects_acc.absorb_effects(name_eff, &[], &rules.skill_type_table);
        if effects_acc.unknown_scope || dropped > 0 {
            return unsupported(original);
        }
    }

    // 7. modFlagList scan (plain).
    {
        let lw = work.to_ascii_lowercase();
        if let Some((idx, rest)) = rules.flag_phrases.scan(&lw, &work) {
            let eff = rules.flag_phrases.payload(idx);
            let dropped = effects_acc.absorb_effects(eff, &[], &rules.skill_type_table);
            if effects_acc.unknown_scope || dropped > 0 {
                return unsupported(original);
            }
            work = rest;
        }
    }

    // 8. Merge flags/kw/tags → Vec<Modifier>.
    let mut flags = effects_acc.flags | form_result.extra_flags;
    // Default keyword for the DMG family: only filled in when no explicit keyword was set
    // (vendor `modFlag or {kw=...}`).
    let mut keyword_flags = if effects_acc.keyword_flags.is_empty() {
        form_result.default_keyword
    } else {
        effects_acc.keyword_flags
    };
    // .3 normalization (C3): legacy has no Attack/Spell keyword bits, they're always folded
    // into ModFlags (legacy's parsing convention, see legacy.rs:1904 / :397). Fold keyword
    // ATTACK/SPELL into flags and clear the corresponding keyword bits — matching semantics
    // are equivalent under subset matching, and this keeps byte-for-byte parity with legacy.
    if keyword_flags.intersects(KeywordFlags::ATTACK) {
        flags |= ModFlags::ATTACK;
        keyword_flags = keyword_flags.without(KeywordFlags::ATTACK);
    }
    if keyword_flags.intersects(KeywordFlags::SPELL) {
        flags |= ModFlags::SPELL;
        keyword_flags = keyword_flags.without(KeywordFlags::SPELL);
    }

    let tags = effects_acc.tags.clone();

    // (bug #3 fix): the SPELL flag from a `Triggered Spells deal …` prefix and the SPELL bit
    // from `Spell Damage` scope are two independent sources in legacy — legacy's `SpellDamage`
    // special name still carries the prefix's SPELL bit (flags=0x2). Under the engine's single
    // flag channel, C3 normalization folding `Damage`+SPELL into a name would normally clear
    // SPELL; when a triggered SkillType tag is present (= the prefix source), keep the SPELL
    // bit instead, matching legacy byte-for-byte (downstream SPELL subset-matching semantics
    // are unaffected).
    let has_triggered = tags
        .iter()
        .any(|t| matches!(t, ModTag::SkillTypes(st) if rules.skill_type_table.intersects(st, SkillTypes::TRIGGERED)));

    let expanded_from = resistance_expansion(form_result.names.iter().map(String::as_str));
    let mut mods = Vec::with_capacity(form_result.names.len());
    for ((name, ty), value) in form_result
        .names
        .iter()
        .zip(form_result.types.iter())
        .zip(form_result.values.iter())
    {
        // The form's own suffix + the pre_flag `mod_suffix` (vendor `modSuffix`, e.g. `enemies
        // you curse take ` → `"Taken"`, so inner name `Damage` → `DamageTaken`,
        // ModParser.lua:6683 `name .. misc.modSuffix`).
        let full_name = format!("{name}{}{}", form_result.suffix, effects_acc.mod_suffix);
        // .3 route-B engine normalization: fold vendor's "generic name + flag/kw" combinations
        // into PoBR special names (C3 damage flag→special name / Speed flag→AttackSpeed,
        // CastSpeed), and attach the corresponding DamageType tag by final name (C5) +
        // reabsorb the flag/kw bits consumed by the special name.
        let norm = normalize_pobr_name(
            &full_name,
            flags,
            keyword_flags,
            has_triggered,
            &rules.weapon_types,
        );
        let modv = match ty {
            ModType::Flag => ModValue::Bool(*value != 0.0),
            _ => ModValue::Number(*value),
        };
        let mut m = Modifier::new(norm.name, *ty, modv).with_source(original);
        m.expanded_from = expanded_from;
        if !norm.flags.is_empty() {
            m = m.with_flags(norm.flags);
        }
        if !norm.keyword_flags.is_empty() {
            m = m.with_keyword_flags(norm.keyword_flags);
        }
        for t in &tags {
            m = m.with_tag(t.clone());
        }
        for tag in &form_result.form_tags {
            m = m.with_tag(tag.clone());
        }
        if let Some(dt) = norm.damage_type {
            m = m.with_tag(ModTag::DamageType(dt));
        }
        for cond in &norm.extra_conditions {
            m = m.with_tag(ModTag::condition(cond.clone(), false));
        }
        if form_result.hand_attack_condition {
            // GRANTS/REMOVES local: emit the `{Hand}Attack` placeholder so item ingest binds
            // it to MainHandAttack or OffHandAttack based on the equipped weapon slot.
            m = m.with_tag(ModTag::condition(
                crate::ingest::item::HAND_ATTACK_PLACEHOLDER,
                false,
            ));
        }
        mods.push(m);
    }

    // C3 continued (splitting flagless `Speed`): vendor phrases like "attack and cast speed",
    // "use speed", "attack, cast and movement speed" map to the generic name `Speed` (no
    // attack/cast flag, so the C3 Speed-family branch above never fires). But PoBR's speed
    // calc aggregates **by name** over `[AttackSpeed, CastSpeed, SkillSpeed]`
    // (calc/skill_use_time.rs), and a bare `Speed` **isn't consumed by any speed calc** —
    // attack/cast speed is silently lost entirely (the root cause of low Speed on bow-shot/
    // ice-shot etc). legacy never produces a bare `Speed` (expand_compound turns "attack and
    // cast speed" → `["attack speed","cast speed"]` → AttackSpeed+CastSpeed, legacy.rs:735).
    // To match: split every bare `Speed` into AttackSpeed + CastSpeed.
    let mut split_mods = Vec::with_capacity(mods.len());
    for mut m in mods {
        if m.name.as_str() == "Speed" {
            let mut cast = m.clone();
            cast.name = "CastSpeed".into();
            m.name = "AttackSpeed".into();
            split_mods.push(m);
            split_mods.push(cast);
        } else {
            split_mods.push(m);
        }
    }
    let mods = split_mods;

    // 9. misc LIST wrapping (addToMinion / addToAura / newAura / addToSkill / applyToEnemy).
    let mods = effects_acc.wrap_list(mods);

    ParseOutcome {
        mods,
        status: ParseStatus::Parsed,
        unparsed: tail_unparsed(&work),
        special_meta: None,
    }
}

/// Accumulates the effects of pre_flag / flag_phrase / tag_phrase entries (flags / kw / tags +
/// minion / enemy wrapping).
///
/// LIST wrapping implemented so far: `addToMinion` (MinionModifier), `applyToEnemy`
/// (EnemyModifier), and `newAura` (ExtraAura for allies, with a player copy
/// unless `newAuraOnlyAllies` is set). The remaining misc
/// wrappers (addToAura / addToSkill) aren't wired up yet (their lines are returned unchanged).
#[derive(Default)]
struct EffectsAccumulator {
    flags: ModFlags,
    unknown_scope: bool,
    keyword_flags: KeywordFlags,
    tags: Vec<ModTag>,
    add_to_minion: bool,
    add_to_minion_tags: Vec<ModTag>,
    /// `applyToEnemy` (vendor `applyToEnemy` / `actorEnemy`) — wraps the result as an
    /// `EnemyModifier LIST`, with the inner mod carrying enemy-side conditions plus
    /// `Condition(Effective)`.
    apply_to_enemy: bool,
    /// `newAura` (vendor) — wraps the result as an `ExtraAura LIST` (not consumed by the
    /// player's offence pipeline).
    new_aura: bool,
    /// `newAuraOnlyAllies` (vendor) — the aura only affects allies, so the player's own
    /// contribution is 0 (mirrors `CalcPerform.lua:3104`'s `if not onlyAllies` skipping the
    /// player).
    new_aura_only_allies: bool,
    /// `modSuffix` (vendor, e.g. `take ` → `"Taken"`) — appended to the end of the inner name.
    mod_suffix: String,
}

impl EffectsAccumulator {
    /// Absorb one RuleEffectsDef (flags/kw/tags + minion/enemy wrapping directives). Returns
    /// the **number of dropped tags** (>0 = a tag type pobr has no landing point for;
    /// surfaced in the A2 report).
    fn absorb_effects(
        &mut self,
        eff: &RuleEffectsDef,
        captures: &[String],
        skill_type_table: &SkillTypeTable,
    ) -> u16 {
        match try_compile_flags(&eff.flags) {
            Some(bits) => self.flags |= bits,
            None => self.unknown_scope = true,
        }
        match try_compile_keyword_flags(&eff.keyword_flags) {
            Some(bits) => self.keyword_flags = self.keyword_flags | bits,
            None => self.unknown_scope = true,
        }
        let mut dropped: u16 = 0;
        for tag in &eff.tags {
            if is_non_restrictive_tag(tag) {
                continue;
            }
            self.unknown_scope |= tag_has_unknown_flags(tag);
            match compile_tag(tag, captures, skill_type_table) {
                Some(t) => self.tags.push(t),
                None => {
                    self.unknown_scope |=
                        matches!(tag.tag_type.as_str(), "SkillType" | "ModFlagOr");
                    dropped += 1;
                }
            }
        }
        // minion wrapping directives.
        self.add_to_minion |= eff.add_to_minion;
        for tag in &eff.add_to_minion_tags {
            if is_non_restrictive_tag(tag) {
                continue;
            }
            self.unknown_scope |= tag_has_unknown_flags(tag);
            if let Some(t) = compile_tag(tag, captures, skill_type_table) {
                self.add_to_minion_tags.push(t);
            } else {
                self.unknown_scope |= matches!(tag.tag_type.as_str(), "SkillType" | "ModFlagOr");
                dropped += 1;
            }
        }
        // enemy wrapping directives (applyToEnemy / actorEnemy both go through EnemyModifier
        // wrapping) + modSuffix.
        self.apply_to_enemy |= eff.apply_to_enemy || eff.actor_enemy;
        // aura wrapping directives (newAura + newAuraOnlyAllies).
        self.new_aura |= eff.new_aura;
        self.new_aura_only_allies |= eff.new_aura_only_allies;
        if let Some(suffix) = &eff.mod_suffix {
            self.mod_suffix = suffix.clone();
        }
        dropped
    }

    fn absorb_pre_flag(
        &mut self,
        payload: &super::compiled::PreFlagPayload,
        captures: &[String],
        skill_type_table: &SkillTypeTable,
    ) -> u16 {
        self.absorb_effects(&payload.effects, captures, skill_type_table)
    }

    fn absorb_tag_phrase(
        &mut self,
        eff: &RuleEffectsDef,
        captures: &[String],
        skill_type_table: &SkillTypeTable,
    ) -> u16 {
        self.absorb_effects(eff, captures, skill_type_table)
    }

    /// misc wrapping: turn the produced mods into LIST-wrapped mods (vendor :6680-6750).
    /// Implemented so far: MinionModifier, EnemyModifier, ExtraAura (newAura); the
    /// rest (addToAura / addToSkill) are conservatively skipped — those lines are returned
    /// unchanged.
    fn wrap_list(&self, mods: Vec<Modifier>) -> Vec<Modifier> {
        // Presence auras grant their modifiers to allies. "You and Allies"
        // also retains the player's own copy; the ExtraAura payload is read
        // with each recipient's skill flags, not the summoner's attack.
        if self.new_aura && !mods.is_empty() {
            let mut result = Vec::new();
            for inner in mods {
                let mut wrapper = Modifier::new(
                    "ExtraAura",
                    ModType::List,
                    ModValue::NestedMods(vec![inner.clone()]),
                );
                if let Some(src) = &inner.source {
                    wrapper = wrapper.with_source(src.clone());
                }
                if !self.new_aura_only_allies {
                    result.push(inner);
                }
                result.push(wrapper);
            }
            return result;
        }
        if self.add_to_minion && !mods.is_empty() {
            return mods
                .into_iter()
                .map(|inner| {
                    let mut wrapper = Modifier::new(
                        "MinionModifier",
                        ModType::List,
                        ModValue::NestedMods(vec![inner.clone()]),
                    );
                    if let Some(src) = &inner.source {
                        wrapper = wrapper.with_source(src.clone());
                    }
                    for t in &self.add_to_minion_tags {
                        wrapper = wrapper.with_tag(t.clone());
                    }
                    wrapper
                })
                .collect();
        }
        // EnemyModifier wrapping (vendor `applyToEnemy`, ModParser.lua:6733-6748): a single
        // outer `EnemyModifier LIST NestedMods([inner...])`, with every inner mod uniformly
        // getting `Condition(Effective)` attached (pobr's enemy-side debuff convention,
        // legacy.rs:1236); enemy-side conditions use the `Enemy<X>` naming convention (vendor
        // enemy-actor conditions get an `Enemy` prefix in pobr; ones that already carry it,
        // like `EnemyInPresence`, aren't prefixed twice, legacy.rs:1198/:1207).
        if self.apply_to_enemy && !mods.is_empty() {
            let src = mods.first().and_then(|m| m.source.clone());
            let inner: Vec<Modifier> = mods
                .into_iter()
                .map(|mut m| {
                    m.tags = m.tags.into_iter().map(prefix_enemy_condition).collect();
                    m = m.with_tag(ModTag::condition("Effective", false));
                    m
                })
                .collect();
            let mut wrapper =
                Modifier::new("EnemyModifier", ModType::List, ModValue::NestedMods(inner));
            if let Some(src) = src {
                wrapper = wrapper.with_source(src);
            }
            return vec![wrapper];
        }
        mods
    }
}

/// Tags that only signal non-local item classification in PoB2 and carry no
/// scope restriction once modifiers enter PoBR's global parser.
fn is_non_restrictive_tag(tag: &TagTemplate) -> bool {
    tag.tag_type == "Global" && tag.fields.is_empty()
}

fn tag_has_unknown_flags(tag: &TagTemplate) -> bool {
    let unknown_mod_flag = matches!(tag.fields.get("mod_flags"), Some(StatMapValue::List(flags))
        if flags.iter().any(|flag| matches!(flag, StatMapValue::Text(name)
            if super::template::flag_bit(name).is_none())));
    let unknown_keyword_flag = matches!(tag.fields.get("keyword_flags"), Some(StatMapValue::List(flags))
        if flags.iter().any(|flag| matches!(flag, StatMapValue::Text(name)
            if super::template::keyword_bit(name).is_none())));
    unknown_mod_flag || unknown_keyword_flag
}

/// Add an `Enemy` prefix to an enemy-side `Condition(var)` (vendor enemy-actor condition →
/// pobr's naming convention; ones that already carry the prefix, like
/// `EnemyInPresence`/`EnemyCursed`, aren't prefixed twice). Non-Condition tags pass through
/// unchanged.
fn prefix_enemy_condition(tag: ModTag) -> ModTag {
    match tag {
        ModTag::Condition {
            var,
            negated,
            actor,
        } if !var.starts_with("Enemy") => {
            // Inferred pre_flag `^enemies you (%a+) have ` captures present-tense
            // verb stems ("curse", "mark", "shock", ...); normalize them to the
            // canonical enemy state names (`EnemyCursed`, `EnemyMarked`, ...).
            let canonical = match var.as_str() {
                "Curse" => "Cursed",
                "Mark" => "Marked",
                "Shock" => "Shocked",
                "Ignite" => "Ignited",
                "Chill" => "Chilled",
                "Freeze" => "Frozen",
                "Poison" => "Poisoned",
                "Bleed" => "Bleeding",
                "Electrocute" => "Electrocuted",
                "Blind" => "Blinded",
                "Pin" => "Pinned",
                "Daze" => "Dazed",
                "Taunt" => "Taunted",
                "Intimidate" => "Intimidated",
                "Crush" => "Crushed",
                "Hinder" => "Hindered",
                other => other,
            };
            ModTag::Condition {
                var: format!("Enemy{canonical}"),
                negated,
                actor,
            }
        }
        other => other,
    }
}

/// Result of engine name normalization: the PoBR special name + the reabsorbed flag/kw + any
/// DamageType tag to attach + extra conditions.
struct NormalizedName {
    name: String,
    flags: ModFlags,
    keyword_flags: KeywordFlags,
    damage_type: Option<pobr_data::prelude::DamageType>,
    /// Extra condition tags (C3 weapon scope on a non-damage name becomes `Condition(UsingX)`).
    extra_conditions: Vec<String>,
}

/// .3 route-B engine normalization (C3 + C5): folds vendor's "generic name + flag" combinations
/// into PoBR special names, reabsorbing the flag bits the special name consumes; and attaches a
/// DamageType tag based on the final name.
///
/// - **C3 Damage family**: `Damage` + a weapon/scope flag → a special name (`SpellDamage` /
///   `ProjectileDamage` / `AreaDamage` / `{Weapon}Damage`). Historical unscoped
///   names clear the consumed bits; other weapon names retain per-hand scope.
/// - **C3 Speed family**: `Speed` + ATTACK → `AttackSpeed`, + CAST → `CastSpeed` (the
///   `Condition(UsingX)` implied by a weapon-attack combo is attached separately by
///   flag_phrases; the engine here conservatively only renames and clears the attack bit).
/// - **C5 DamageType**: if the final name is one of the five basic damage-type names, attach
///   the matching DamageType (same table as legacy's `damage_type_for_name`).
fn normalize_pobr_name(
    name: &str,
    flags: ModFlags,
    kw: KeywordFlags,
    keep_spell: bool,
    weapons: &pobr_data::catalog::WeaponTypeTable,
) -> NormalizedName {
    use pobr_data::prelude::DamageType;

    let mut out_name = name.to_string();
    let mut out_flags = flags;
    let out_kw = kw;

    // (bug #4 fix) + fork-a: the resource-pool **prefix** used by suffix-concatenation families
    // (`GainAs<Dst>` / `ConvertTo<Dst>`) must use vendor's short pool name (`Life`/`Mana`), not
    // the extraction-time aliased `MaximumLife`/`MaximumMana`. Both vendor
    // `CalcDefence.lua:92,1316` and pobr's downstream `calc/defence.rs`
    // `format!("{src}ConvertTo{dst}")` (src=`Life`) rebuild the lookup name from the short
    // form — if the engine produced `MaximumLifeConvertToEnergyShield`, the conversion matrix
    // lookup would miss (silently dropping the conversion; the root cause of detonate-dead's
    // 0.38x overall defence / comet's low PhysMaxHit). `GainAs` was fixed earlier; `ConvertTo`
    // in the same family was missed — strip the `Maximum` prefix here too, matching legacy
    // byte-for-byte.
    if name.contains("GainAs") || name.contains("ConvertTo") {
        if let Some(rest) = name.strip_prefix("MaximumLife") {
            out_name = format!("Life{rest}");
        } else if let Some(rest) = name.strip_prefix("MaximumMana") {
            out_name = format!("Mana{rest}");
        }
    }

    // C3 Damage family: generic name Damage + a scope flag → a special name. Priority: spell >
    // projectile > area > weapon (matches legacy's special-name mapping; in practice items have
    // at most one scope flag per line).
    if name == "Damage" {
        // Weapon rows supply the name and whether compatibility requires
        // consuming its type/Hit bits.
        if flags.intersects(ModFlags::SPELL) {
            out_name = "SpellDamage".to_string();
            // By default clear the scope SPELL bit (legacy's special name doesn't carry it);
            // but the SPELL bit from a triggered prefix is an independent source that legacy
            // keeps (bug #3 fix) — don't clear it when keep_spell is set.
            if !keep_spell {
                out_flags = out_flags.without(ModFlags::SPELL);
            }
        } else if let Some((row, bit)) = weapons.0.iter().find_map(|row| {
            let bit = ModFlags::weapon_type_bit(&row.flag)?;
            flags.intersects(bit).then_some((row, bit))
        }) {
            out_name = row.damage_keyword();
            if row.uses_legacy_damage_keyword() {
                out_flags = out_flags.without(bit | ModFlags::HIT);
            }
        } else if flags.intersects(ModFlags::PROJECTILE) {
            out_name = "ProjectileDamage".to_string();
            out_flags = out_flags.without(ModFlags::PROJECTILE);
        } else if flags.intersects(ModFlags::AREA) {
            out_name = "AreaDamage".to_string();
            out_flags = out_flags.without(ModFlags::AREA);
        }
    }

    // C3 Speed family: generic name Speed + ATTACK/CAST → AttackSpeed/CastSpeed, clearing the
    // matching bit.
    let mut extra_conditions: Vec<String> = Vec::new();
    if name == "Speed" {
        if flags.intersects(ModFlags::ATTACK) {
            out_name = "AttackSpeed".to_string();
            out_flags = out_flags.without(ModFlags::ATTACK);
        } else if flags.intersects(ModFlags::CAST) {
            out_name = "CastSpeed".to_string();
            out_flags = out_flags.without(ModFlags::CAST);
        }
    }

    // C3 weapon scope on a non-damage name (Speed/Crit etc): legacy converts it to
    // `Condition(UsingX)` + clears the HIT bit (keeping the weapon bit). Damage names have
    // already been absorbed by the special-name branch above and don't enter this branch.
    if !out_name.ends_with("Damage") && !out_name.starts_with("Damage") {
        // Combined weapon categories (Weapon1H/2H + WeaponMelee) → `UsingOneHandedMelee` /
        // `UsingTwoHandedMelee` (vendor's "with one handed melee weapons" = Weapon1H|
        // WeaponMelee|Hit). Matched by **full-bitset subset** and checked **before** the
        // single-type table — otherwise a plain "with melee weapons" (WeaponMelee only) would
        // be misjudged as one/two-handed melee. `|` isn't const, hence `let` here.
        let weapon_combo_cond: [(ModFlags, &str); 2] = [
            (
                ModFlags::WEAPON_1H | ModFlags::WEAPON_MELEE,
                "UsingOneHandedMelee",
            ),
            (
                ModFlags::WEAPON_2H | ModFlags::WEAPON_MELEE,
                "UsingTwoHandedMelee",
            ),
        ];
        if let Some((_, cond)) = weapon_combo_cond
            .iter()
            .find(|(b, _)| b.is_subset_of(out_flags))
        {
            extra_conditions.push((*cond).to_string());
            out_flags = out_flags.without(ModFlags::HIT);
        } else if let Some(row) = weapons.0.iter().find(|row| {
            row.uses_legacy_damage_keyword()
                && ModFlags::weapon_type_bit(&row.flag).is_some_and(|bit| out_flags.intersects(bit))
        }) {
            extra_conditions.push(format!("Using{}", row.scope_name()));
            out_flags = out_flags.without(ModFlags::HIT);
        }
    }

    // C5 DamageType: if the final name is one of the five basic damage-type names, attach the
    // matching DamageType.
    let damage_type = match out_name.as_str() {
        "PhysicalDamage" => Some(DamageType::Physical),
        "FireDamage" => Some(DamageType::Fire),
        "ColdDamage" => Some(DamageType::Cold),
        "LightningDamage" => Some(DamageType::Lightning),
        "ChaosDamage" => Some(DamageType::Chaos),
        _ => None,
    };

    NormalizedName {
        name: out_name,
        flags: out_flags,
        keyword_flags: out_kw,
        damage_type,
        extra_conditions,
    }
}

/// PoBR-owned Rust modifier rules for lines outside the data-driven parser tables.
fn try_match_pobr_rule(lower: &str, original: &str) -> Option<ParseOutcome> {
    let flag = match lower {
        // Unfurled Finger's slot eligibility is checked against allocated passives.
        "+1 ring slot" => Some("AdditionalRingSlot"),
        // Stats.maximum_guard_is_based_on_energy_shield
        "maximum amount of guard is based on maximum energy shield instead" => {
            Some("GuardMaximumBasedOnEnergyShield")
        }
        _ => None,
    };
    if let Some(flag) = flag {
        return Some(ParseOutcome {
            mods: vec![Modifier::flag(flag).with_source(original)],
            status: ParseStatus::Parsed,
            unparsed: None,
            special_meta: None,
        });
    }
    parse_dodge_roll_distance(lower, original)
}

/// Parses `dodge_roll_base_travel_distance` and conditional
/// `dodge_roll_travel_distance_*` lines (`+0.3 metres to Dodge Roll distance`,
/// `+0.5 metres to Dodge Roll distance while Surrounded`, Lioneye's Paws
/// recently-rolled modifiers) into `DodgeRollDistance BASE` (in metres).
fn parse_dodge_roll_distance(lower: &str, original: &str) -> Option<ParseOutcome> {
    let (prefix, rest) = lower.split_once(" to dodge roll distance")?;
    let amount = prefix
        .strip_suffix(" metres")
        .or_else(|| prefix.strip_suffix(" metre"))?;
    if !amount.starts_with(['+', '-']) {
        return None;
    }
    let value: f64 = amount.parse().ok()?;
    if !value.is_finite() {
        return None;
    }
    let tag = match rest {
        "" => None,
        " while surrounded" => Some(ModTag::condition("Surrounded", false)),
        " if you've dodge rolled recently" | " if you have dodge rolled recently" => {
            Some(ModTag::condition("DodgeRolledRecently", false))
        }
        " if you haven't dodge rolled recently" | " if you have not dodge rolled recently" => {
            Some(ModTag::condition("DodgeRolledRecently", true))
        }
        _ => return None,
    };
    let mut modifier = Modifier::number(
        pobr_calc::calc::energy::DODGE_ROLL_DISTANCE,
        ModType::Base,
        value,
    )
    .with_source(original);
    if let Some(tag) = tag {
        modifier = modifier.with_tag(tag);
    }
    Some(ParseOutcome {
        mods: vec![modifier],
        status: ParseStatus::Parsed,
        unparsed: None,
        special_meta: None,
    })
}

fn unsupported(text: &str) -> ParseOutcome {
    ParseOutcome {
        mods: Vec::new(),
        status: ParseStatus::Unsupported,
        unparsed: Some(text.trim().to_string()),
        special_meta: None,
    }
}

fn unsupported_remaining(work: &str) -> ParseOutcome {
    ParseOutcome {
        mods: Vec::new(),
        status: ParseStatus::Unsupported,
        unparsed: Some(work.trim().to_string()),
        special_meta: None,
    }
}

/// vendor `line:match("%S") and line`: leftover text with any non-whitespace becomes unparsed,
/// otherwise None.
fn tail_unparsed(work: &str) -> Option<String> {
    if work.chars().any(|c| !c.is_whitespace()) {
        Some(work.trim().to_string())
    } else {
        None
    }
}

// ---- pre-pass reuses legacy's semantics (step 1, no maintaining two implementations — markup
//      stripping is the shared `pobr_data::text::strip_display_markup`; whitespace
//      normalization is private to legacy, so the engine side replicates the same logic and
//      keeps it byte-for-byte identical; dual-run catches any drift) ----

fn normalize_spaces(text: &str) -> String {
    // legacy's normalize_spaces also lowercases — but the engine needs to keep the original
    // case for faithful text slicing/source. So this only normalizes whitespace; the lowercase
    // view is computed separately.
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Test helper: path to the real rule table.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unfurled_finger_needs_no_special_template() {
        let rules = CompiledParserRules::compile(&Default::default()).unwrap();
        let text = "+1 Ring Slot";
        let parsed = parse_mod_engine(text, &rules);
        assert_eq!(parsed.status, ParseStatus::Parsed);
        assert_eq!(
            parsed.mods,
            vec![Modifier::flag("AdditionalRingSlot").with_source(text)]
        );
        assert!(parse_mod_engine("+2 Ring Slots", &rules).mods.is_empty());
    }

    #[test]
    fn unfurled_finger_respects_an_explicit_override_of_the_old_entry() {
        let id = "vnd_1_ring_slot_0faa9afb";
        let entry: pobr_data::catalog::parser_rules::SpecialTemplateDef =
            serde_json::from_value(serde_json::json!({
                "id": id, "batch": "V0", "pattern": r"\+1 ring slot",
                "mods": [{"name": "MaximumLife", "type": "BASE", "value": 10}]
            }))
            .unwrap();
        let text = "+1 Ring Slot";

        // Vendor tier: PoBR's native rule wins over the unmodified vendor entry,
        // while matching_special_entry_ids still surfaces the shadowed vendor ID for audits.
        let vendor_rules = CompiledParserRules::compile_for_tables_with_vendor(
            &Default::default(),
            &[],
            std::slice::from_ref(&entry),
            &Default::default(),
            Default::default(),
        )
        .unwrap();
        let vendor_parsed = parse_mod_engine(text, &vendor_rules);
        assert!(vendor_parsed.special_meta.is_none());
        assert_eq!(
            vendor_parsed.mods,
            vec![Modifier::flag("AdditionalRingSlot").with_source(text)]
        );
        assert_eq!(matching_special_entry_ids(text, &vendor_rules), vec![id]);

        // Primary tier: an explicit override (curated/derived/user patch) outranks PoBR's rule.
        let rules =
            CompiledParserRules::compile_with_special(&Default::default(), &[entry]).unwrap();
        let parsed = parse_mod_engine(text, &rules);
        assert_eq!(parsed.special_meta.unwrap().entry_id, id);
        assert_eq!(
            parsed.mods,
            vec![Modifier::number("MaximumLife", ModType::Base, 10.0).with_source(text)]
        );
    }

    #[test]
    fn inc_fire_damage() {
        let r = crate::parse::mod_parser::synthetic_compiled_rules();
        let o = parse_mod_engine("50% increased Fire Damage", &r);
        assert_eq!(o.status, ParseStatus::Parsed, "unparsed={:?}", o.unparsed);
        assert_eq!(o.mods.len(), 1);
        assert_eq!(o.mods[0].name.as_str(), "FireDamage");
        assert_eq!(o.mods[0].mod_type, ModType::Inc);
        assert_eq!(o.mods[0].value, ModValue::Number(50.0));
    }

    #[test]
    fn flat_max_life() {
        let r = crate::parse::mod_parser::synthetic_compiled_rules();
        let o = parse_mod_engine("+50 to maximum Life", &r);
        assert_eq!(o.status, ParseStatus::Parsed, "unparsed={:?}", o.unparsed);
        // .3 route B: after extraction-time normalization, the engine produces PoBR StatId
        // `MaximumLife` (not vendor's `Life`).
        assert!(o.mods.iter().any(|m| m.name.as_str() == "MaximumLife"
            && m.mod_type == ModType::Base
            && m.value == ModValue::Number(50.0)));
    }

    #[test]
    fn unsupported_garbage() {
        let r = crate::parse::mod_parser::synthetic_compiled_rules();
        let o = parse_mod_engine("this is not a modifier xyzzy", &r);
        assert_eq!(o.status, ParseStatus::Unsupported);
    }

    #[test]
    fn mirrored_is_unsupported() {
        let r = crate::parse::mod_parser::synthetic_compiled_rules();
        let o = parse_mod_engine("Mirrored", &r);
        assert_eq!(o.status, ParseStatus::Unsupported);
    }

    #[test]
    fn per_tribute_fallback_scales_numeric_special_rules_and_rejects_flags_or_zero() {
        let entries: Vec<pobr_data::catalog::parser_rules::SpecialTemplateDef> =
            serde_json::from_value(serde_json::json!([
                {
                    "id": "evasion_deflect",
                    "batch": "S1",
                    "pattern": r"gain deflection rating equal to (\d+)% of evasion rating",
                    "mods": [{"name": "EvasionGainAsDeflection", "type": "BASE", "value": "$1"}]
                },
                {
                    "id": "life_on_kill_pct",
                    "batch": "S2",
                    "pattern": r"recover (\d+)% of maximum life on kill",
                    "mods": [{
                        "name": "LifeOnKill",
                        "type": "BASE",
                        "value": 1,
                        "tags": [{"type": "PercentStat", "stat": "Life", "percent": "$1"}]
                    }]
                },
                {
                    "id": "flag_only",
                    "batch": "S2",
                    "pattern": "you count as on low life",
                    "mods": [{"name": "Condition:LowLife", "type": "FLAG", "value": true}]
                },
                {
                    "id": "fork_unmodelled",
                    "batch": "unmodelled",
                    "pattern": r"projectiles have (\d+)% chance for an additional projectile when forking",
                    "mods": []
                }
            ]))
            .unwrap();
        let rules =
            CompiledParserRules::compile_with_special(&Default::default(), &entries).unwrap();

        let deflect = parse_mod_engine(
            "Gain Deflection Rating equal to 2% of Evasion Rating per 25 Tribute",
            &rules,
        );
        assert!(deflect.is_complete());
        assert_eq!(deflect.mods.len(), 1);
        assert_eq!(deflect.mods[0].name.as_str(), "EvasionGainAsDeflection");
        assert_eq!(deflect.mods[0].value, ModValue::Number(2.0));
        assert!(matches!(
            deflect.mods[0].tags.first(),
            Some(ModTag::Multiplier { var, div, .. }) if var == "Tribute" && (*div - 25.0).abs() < 1e-9
        ));

        let on_kill = parse_mod_engine("Recover 1% of maximum Life on Kill per 50 Tribute", &rules);
        assert!(on_kill.is_complete());
        assert_eq!(on_kill.mods.len(), 1);
        assert!(matches!(
            on_kill.mods[0].tags.as_slice(),
            [
                ModTag::Multiplier { var, div, .. },
                ModTag::PercentStat { stat, percent: Some(p) }
            ] if var == "Tribute" && (*div - 50.0).abs() < 1e-9 && stat == "Life" && (*p - 1.0).abs() < 1e-9
        ));

        let fork = parse_mod_engine(
            "Projectiles have 10% chance for an additional Projectile when Forking per 10 Tribute",
            &rules,
        );
        assert!(fork.is_complete());
        assert!(fork.mods.is_empty());
        assert_eq!(fork.special_meta.unwrap().entry_id, "fork_unmodelled");

        // Zero divisor and non-numeric FLAG rules must not be scaled by Tribute.
        assert!(
            !parse_mod_engine(
                "Gain Deflection Rating equal to 2% of Evasion Rating per 0 Tribute",
                &rules,
            )
            .is_complete()
        );
        assert!(!parse_mod_engine("You count as on Low Life per 10 Tribute", &rules).is_complete());
    }

    #[test]
    fn dropped_tags_in_name_map_and_flag_phrases_fail_closed_while_global_succeeds() {
        let doc: pobr_data::catalog::parser_rules::ModParserRulesDoc = serde_json::from_value(
            serde_json::json!({
                "forms": [
                    {"pattern": "^(%d+)%% increased", "form": "INC", "literal": "% increased", "anchored": true},
                    {"pattern": "^%+(%d+) to", "form": "BASE", "literal": " to", "anchored": true}
                ],
                "name_map": [
                    {"phrase": "damage", "names": ["Damage"]},
                    {"phrase": "physical damage", "names": ["PhysicalDamage"]},
                    {
                        "phrase": "maximum life, mana and global energy shield",
                        "names": ["MaximumLife", "MaximumMana", "EnergyShield"],
                        "tags": [{"type": "Global"}]
                    },
                    {
                        "phrase": "gated damage",
                        "names": ["Damage"],
                        "tags": [{"type": "ItemCondition", "itemSlot": "Body Armour"}]
                    }
                ],
                "flag_phrases": [
                    {"phrase": "global", "tags": [{"type": "Global"}]},
                    {
                        "phrase": "with axes or swords",
                        "flags": ["Hit"],
                        "tags": [{"type": "ModFlagOr", "mod_flags": ["Axe", "Sword"]}]
                    },
                    {
                        "phrase": "with claws or daggers",
                        "flags": ["Hit"],
                        "tags": [{"type": "ModFlagOr", "mod_flags": ["Claw", "Dagger"]}]
                    }
                ],
                "pre_flags": [
                    {
                        "pattern": "^axe or sword attacks deal ",
                        "literal": "axe or sword attacks deal ",
                        "anchored": true,
                        "tags": [{"type": "ModFlagOr", "mod_flags": ["Axe", "Sword"]}]
                    }
                ],
                "tag_phrases": []
            }),
        )
        .unwrap();
        let rules = CompiledParserRules::compile(&doc).unwrap();

        for rejected in [
            "20% increased Damage with Axes or Swords",
            "20% increased Damage with Claws or Daggers",
            "Axe or Sword Attacks deal 20% increased Damage",
            "20% increased Gated Damage",
        ] {
            let outcome = parse_mod_engine(rejected, &rules);
            assert_eq!(
                outcome.status,
                ParseStatus::Unsupported,
                "{rejected}: {outcome:?}"
            );
            assert!(outcome.mods.is_empty(), "{rejected}: {outcome:?}");
            assert_eq!(outcome.unparsed.as_deref(), Some(rejected));
        }

        // Benign non-restrictive `Global` tags remain supported in both name_map and flag_phrases.
        let global_phys = parse_mod_engine("12% increased Global Physical Damage", &rules);
        assert!(global_phys.is_complete(), "{global_phys:?}");
        assert_eq!(global_phys.mods.len(), 1);
        assert_eq!(global_phys.mods[0].name.as_str(), "PhysicalDamage");

        let global_es =
            parse_mod_engine("+50 to maximum Life, Mana and Global Energy Shield", &rules);
        assert!(global_es.is_complete(), "{global_es:?}");
        assert_eq!(global_es.mods.len(), 3);
    }

    #[test]
    fn unknown_keyword_flags_fail_closed() {
        let doc: pobr_data::catalog::parser_rules::ModParserRulesDoc = serde_json::from_value(
            serde_json::json!({
                "forms": [
                    {"pattern": "^(%d+)%% increased", "form": "INC", "literal": "% increased", "anchored": true}
                ],
                "name_map": [
                    {"phrase": "damage", "names": ["Damage"]},
                    {"phrase": "mystery damage", "names": ["Damage"], "keyword_flags": ["NotARealKeyword"]}
                ],
                "flag_phrases": [
                    {"phrase": "with mystery skills", "keyword_flags": ["NotARealKeyword"]}
                ],
                "pre_flags": [
                    {
                        "pattern": "^mystery skills deal ",
                        "literal": "mystery skills deal ",
                        "anchored": true,
                        "keyword_flags": ["NotARealKeyword"]
                    }
                ],
                "tag_phrases": []
            }),
        )
        .unwrap();
        let rules = CompiledParserRules::compile(&doc).unwrap();

        for line in [
            "20% increased Mystery Damage",
            "20% increased Damage with Mystery Skills",
            "Mystery Skills deal 20% increased Damage",
        ] {
            let outcome = parse_mod_engine(line, &rules);
            assert_eq!(
                outcome.status,
                ParseStatus::Unsupported,
                "{line}: {outcome:?}"
            );
            assert!(outcome.mods.is_empty(), "{line}: {outcome:?}");
        }
    }

    #[test]
    fn unknown_mod_type_in_flag_type_mod_def_fails_closed() {
        let doc: pobr_data::catalog::parser_rules::ModParserRulesDoc = serde_json::from_value(
            serde_json::json!({
                "forms": [
                    {"pattern": "^you are ", "form": "FLAG", "literal": "you are ", "anchored": true}
                ],
                "name_map": [],
                "flag_phrases": [],
                "pre_flags": [],
                "tag_phrases": [],
                "flag_types": [
                    {
                        "phrase": "brokenproof",
                        "mod": {"name": "CurseEffectOnSelf", "mod_type": "NOT_A_TYPE", "value": -100.0}
                    }
                ]
            }),
        )
        .unwrap();
        let rules = CompiledParserRules::compile(&doc).unwrap();
        let outcome = parse_mod_engine("You are Brokenproof", &rules);
        assert_eq!(outcome.status, ParseStatus::Unsupported, "{outcome:?}");
        assert!(outcome.mods.is_empty());
    }
}
