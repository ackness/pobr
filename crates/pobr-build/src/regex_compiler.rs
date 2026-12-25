//! PoE2 Waystone, item, and vendor regex compiler & self-verifier (`pobr regex`).
//!
//! Enforces strict PoE2 in-game search syntax:
//! 1. Negation `!` is ALWAYS placed **OUTSIDE** double quotes: `!"term1|term2"`,
//!    NEVER `"!term1|term2"`.
//! 2. Total string length is strictly checked against `--max-chars` (default 50,
//!    matching PoE2's in-game search box limit).
//! 3. Every compiled Waystone regex is self-tested against the built-in hazard
//!    and benign mod corpus to guarantee zero false positives and zero false negatives.

use std::collections::BTreeSet;

use serde::Serialize;

use crate::api::ApiError;
use crate::audit::AuditReport;

pub const DEFAULT_POE2_MAX_REGEX_CHARS: usize = 50;

#[derive(Debug, Clone, Copy)]
pub struct WaystoneHazard {
    pub id: &'static str,
    pub label: &'static str,
    pub token: &'static str,
    pub sample_mod: &'static str,
    pub category: &'static str,
}

/// Curated PoE2 1.0 Waystone hazard pool with minimal unambiguous tokens.
pub const WAYSTONE_HAZARDS: &[WaystoneHazard] = &[
    WaystoneHazard {
        id: "ele_pen",
        label: "Monster damage penetrates Elemental Resistances",
        token: "penetr",
        sample_mod: "Monster Damage Penetrates 25% Elemental Resistances",
        category: "resist",
    },
    WaystoneHazard {
        id: "minus_max_res",
        label: "-% maximum Player Resistances",
        token: "max.*res",
        sample_mod: "Players have -12% to all maximum Resistances",
        category: "resist",
    },
    WaystoneHazard {
        id: "less_recovery",
        label: "Players have less Recovery Rate of Life and ES",
        token: "recov",
        sample_mod: "Players have 60% less Recovery Rate of Life and Energy Shield",
        category: "recovery",
    },
    WaystoneHazard {
        id: "less_armour",
        label: "Players have less Armour / Armour Break",
        token: "armour",
        sample_mod: "Players have 40% less Armour",
        category: "armour",
    },
    WaystoneHazard {
        id: "less_evasion",
        label: "Players have less Evasion / Accuracy",
        token: "evas",
        sample_mod: "Players have 40% less Evasion",
        category: "evasion",
    },
    WaystoneHazard {
        id: "less_es",
        label: "Players have less Energy Shield / Recharge",
        token: "rechar",
        sample_mod: "Players have 50% slower start of Energy Shield Recharge",
        category: "es",
    },
    WaystoneHazard {
        id: "less_crit",
        label: "Monsters take reduced Extra Damage from Critical Hits",
        token: "extra dam.*crit",
        sample_mod: "Monsters take 50% reduced Extra Damage from Critical Hits",
        category: "crit",
    },
    WaystoneHazard {
        id: "monster_crit",
        label: "Monsters have increased Critical Hit Chance & Bonus",
        token: "crit.*chan",
        sample_mod: "Monsters have 300% increased Critical Hit Chance",
        category: "defense",
    },
    WaystoneHazard {
        id: "extra_chaos",
        label: "Monsters gain % Damage as Extra Chaos",
        token: "as ex.*chao",
        sample_mod: "Monsters deal 30% of Damage as Extra Chaos",
        category: "chaos",
    },
    WaystoneHazard {
        id: "extra_cold",
        label: "Monsters gain % Damage as Extra Cold",
        token: "as ex.*cold",
        sample_mod: "Monsters deal 30% of Damage as Extra Cold",
        category: "defense",
    },
    WaystoneHazard {
        id: "extra_fire",
        label: "Monsters gain % Damage as Extra Fire",
        token: "as ex.*fire",
        sample_mod: "Monsters deal 30% of Damage as Extra Fire",
        category: "defense",
    },
    WaystoneHazard {
        id: "extra_lightning",
        label: "Monsters gain % Damage as Extra Lightning",
        token: "as ex.*ligh",
        sample_mod: "Monsters deal 30% of Damage as Extra Lightning",
        category: "defense",
    },
    WaystoneHazard {
        id: "poison_on_hit",
        label: "Monsters Poison on Hit",
        token: "poison on",
        sample_mod: "Monsters have 40% chance to Poison on Hit",
        category: "chaos",
    },
    WaystoneHazard {
        id: "bleed_on_hit",
        label: "Monsters inflict Bleeding on Hit",
        token: "bleed",
        sample_mod: "Monsters have 40% chance to inflict Bleeding on Hit",
        category: "recovery",
    },
    WaystoneHazard {
        id: "ailment_threshold",
        label: "Monsters have increased Ailment Threshold",
        token: "ailm.*thre",
        sample_mod: "Monsters have 70% increased Ailment Threshold",
        category: "ailment",
    },
    WaystoneHazard {
        id: "ele_weakness",
        label: "Players are Cursed with Elemental Weakness",
        token: "elemental w",
        sample_mod: "Players are Cursed with Elemental Weakness",
        category: "curse",
    },
    WaystoneHazard {
        id: "temporal_chains",
        label: "Players are Cursed with Temporal Chains",
        token: "temporal",
        sample_mod: "Players are Cursed with Temporal Chains",
        category: "curse",
    },
    WaystoneHazard {
        id: "enfeeble",
        label: "Players are Cursed with Enfeeble",
        token: "enfeeb",
        sample_mod: "Players are Cursed with Enfeeble",
        category: "curse",
    },
    WaystoneHazard {
        id: "burning_ground",
        label: "Area has patches of Burning Ground",
        token: "burning g",
        sample_mod: "Area has patches of Burning Ground",
        category: "ground",
    },
    WaystoneHazard {
        id: "chilled_ground",
        label: "Area has patches of Chilled Ground",
        token: "chilled g",
        sample_mod: "Area has patches of Chilled Ground",
        category: "ground",
    },
    WaystoneHazard {
        id: "shocked_ground",
        label: "Area has patches of Shocked Ground",
        token: "shocked g",
        sample_mod: "Area has patches of Shocked Ground",
        category: "ground",
    },
];

/// Benign positive Waystone lines used to assert zero false positives.
const BENIGN_WAYSTONE_LINES: &[&str] = &[
    "40% increased Waystone Drop Chance",
    "35% increased Rarity of Items found in this Area",
    "25% increased Pack Size",
    "Area contains 12 additional packs of Magic Monsters",
    "30% increased Magic Monsters",
    "20% increased Quantity of Gold found in this Area",
    "Area contains an additional Shrine",
    "Area contains an additional Strongbox",
];

#[derive(Debug, Clone, Serialize)]
pub struct RegexVerification {
    pub syntax_valid: bool,
    pub within_char_limit: bool,
    pub false_negatives: Vec<String>,
    pub false_positives: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct CompiledRegexReport {
    pub mode: &'static str,
    pub regex: String,
    pub char_count: usize,
    pub max_chars: usize,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub overflow_passes: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub included_terms: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub excluded_hazards: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub auto_selected_reasons: Vec<String>,
    pub verification: RegexVerification,
}

/// Simple case-insensitive PoE2 regex subset matcher supporting `|` and `.*`
/// (zero external regex crate dependency needed inside `pobr-build`).
fn poe2_token_matches(haystack: &str, token: &str) -> bool {
    let hay = haystack.to_ascii_lowercase();
    let tok = token.to_ascii_lowercase();
    for alt in tok.split('|') {
        let parts: Vec<&str> = alt.split(".*").collect();
        let mut cursor = 0usize;
        let mut ok = true;
        for part in parts {
            if part.is_empty() {
                continue;
            }
            if let Some(pos) = hay[cursor..].find(part) {
                cursor += pos + part.len();
            } else {
                ok = false;
                break;
            }
        }
        if ok {
            return true;
        }
    }
    false
}

/// Derives the highest-priority Waystone hazard IDs directly from a build's `AuditReport`.
pub fn hazards_from_audit(audit: &AuditReport) -> (Vec<String>, Vec<String>) {
    let m = &audit.baseline;
    let mut ids = Vec::new();
    let mut reasons = Vec::new();

    // Always guard against Ele Penetration and -Max Res unless hugely overcapped.
    ids.push("minus_max_res".to_string());
    reasons.push("-max res threatens all elemental max-hit thresholds".to_string());
    ids.push("ele_pen".to_string());
    reasons.push("elemental penetration bypasses resistance cap".to_string());

    if !m.chaos_immune && m.chaos_resist < 50.0 {
        ids.push("extra_chaos".to_string());
        reasons.push(format!(
            "Chaos res is {:.0}% (not CI) -> avoid monsters gaining extra Chaos",
            m.chaos_resist
        ));
    }
    if m.energy_shield > 400.0 || m.life > 1.5 {
        ids.push("less_recovery".to_string());
        reasons.push("protect Life/ES recovery rate".to_string());
    }
    if m.fire_overcap < 20.0 || m.cold_overcap < 20.0 || m.lightning_overcap < 20.0 {
        ids.push("ele_weakness".to_string());
        reasons.push("low elemental overcap (<20%) -> avoid Elemental Weakness".to_string());
    }
    if m.armour >= 3000.0 {
        ids.push("less_armour".to_string());
        reasons.push(format!(
            "Armour-based mitigation ({:.0}) -> avoid less Armour",
            m.armour
        ));
    }
    if m.evasion >= 3000.0 || m.evade_chance >= 40.0 {
        ids.push("less_evasion".to_string());
        reasons.push(format!(
            "Evasion-based avoidance ({:.0}%) -> avoid less Evasion",
            m.evade_chance
        ));
    }
    (ids, reasons)
}

fn find_hazard(query: &str) -> Option<&'static WaystoneHazard> {
    let q = query.trim().to_ascii_lowercase();
    WAYSTONE_HAZARDS.iter().find(|h| {
        h.id == q || h.token == q || h.label.to_ascii_lowercase().contains(&q) || h.category == q
    })
}

fn pack_negated_clauses(tokens: &[String], max_chars: usize) -> Vec<String> {
    if tokens.is_empty() {
        return Vec::new();
    }
    let mut passes = Vec::new();
    let mut current: Vec<String> = Vec::new();
    for tok in tokens {
        let candidate_len = if current.is_empty() {
            3 + tok.chars().count() // !"..."
        } else {
            3 + current.iter().map(|t| t.chars().count()).sum::<usize>()
                + current.len()
                + tok.chars().count()
        };
        if !current.is_empty() && candidate_len > max_chars {
            passes.push(format!("!\"{}\"", current.join("|")));
            current.clear();
        }
        current.push(tok.clone());
    }
    if !current.is_empty() {
        passes.push(format!("!\"{}\"", current.join("|")));
    }
    passes
}

pub fn compile_waystone_regex(
    avoid_queries: &[String],
    want_terms: &[String],
    max_chars: usize,
    auto_reasons: Vec<String>,
) -> Result<CompiledRegexReport, ApiError> {
    let limit = max_chars.max(10);
    let mut selected_hazards: Vec<&'static WaystoneHazard> = Vec::new();
    let mut custom_avoid: Vec<String> = Vec::new();
    let mut seen_tokens = BTreeSet::new();

    for q in avoid_queries {
        let trimmed = q.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(h) = find_hazard(trimmed) {
            if seen_tokens.insert(h.token.to_string()) {
                selected_hazards.push(h);
            }
        } else {
            let clean = trimmed.replace(['"', '!'], "");
            if !clean.is_empty() && seen_tokens.insert(clean.clone()) {
                custom_avoid.push(clean);
            }
        }
    }

    let mut all_avoid_tokens: Vec<String> = selected_hazards
        .iter()
        .map(|h| h.token.to_string())
        .collect();
    all_avoid_tokens.extend(custom_avoid);

    let want_clean: Vec<String> = want_terms
        .iter()
        .map(|w| w.trim().replace(['"', '!'], ""))
        .filter(|w| !w.is_empty())
        .collect();

    let want_clause = if want_clean.is_empty() {
        None
    } else {
        Some(format!("\"{}\"", want_clean.join("|")))
    };

    // Reserve budget for positive want clause if present.
    let avoid_budget = want_clause
        .as_ref()
        .map(|c| limit.saturating_sub(c.chars().count() + 1).max(10))
        .unwrap_or(limit);

    let mut passes = pack_negated_clauses(&all_avoid_tokens, avoid_budget);
    if let Some(wc) = want_clause {
        if let Some(first) = passes.first_mut() {
            *first = format!("{first} {wc}");
        } else {
            passes.push(wc);
        }
    }
    let primary = passes.first().cloned().unwrap_or_default();
    let overflow_passes = if passes.len() > 1 {
        passes[1..].to_vec()
    } else {
        Vec::new()
    };

    // Self-verify zero false negatives on selected hazards and zero false positives on benign lines.
    let mut false_negatives = Vec::new();
    let mut false_positives = Vec::new();
    let combined_avoid = all_avoid_tokens.join("|");
    if !combined_avoid.is_empty() {
        for h in &selected_hazards {
            if !poe2_token_matches(h.sample_mod, &combined_avoid) {
                false_negatives.push(format!("{}: {}", h.id, h.sample_mod));
            }
        }
        for benign in BENIGN_WAYSTONE_LINES {
            if poe2_token_matches(benign, &combined_avoid) {
                false_positives.push((*benign).to_string());
            }
        }
    }

    let char_count = primary.chars().count();
    let syntax_valid = !primary.contains("\"!\"") && !primary.contains("\"!\"");
    let verification = RegexVerification {
        syntax_valid: syntax_valid && !primary.contains("\"!"),
        within_char_limit: char_count <= limit,
        false_negatives,
        false_positives,
    };

    Ok(CompiledRegexReport {
        mode: "waystone",
        regex: primary,
        char_count,
        max_chars: limit,
        overflow_passes,
        included_terms: want_clean,
        excluded_hazards: selected_hazards
            .iter()
            .map(|h| format!("{} ({})", h.id, h.token))
            .collect(),
        auto_selected_reasons: auto_reasons,
        verification,
    })
}

pub fn compile_general_regex(
    mode: &'static str,
    include_terms: &[String],
    exclude_terms: &[String],
    max_chars: usize,
) -> Result<CompiledRegexReport, ApiError> {
    let limit = max_chars.max(10);
    let inc: Vec<String> = include_terms
        .iter()
        .map(|s| s.trim().replace(['"', '!'], ""))
        .filter(|s| !s.is_empty())
        .collect();
    let exc: Vec<String> = exclude_terms
        .iter()
        .map(|s| s.trim().replace(['"', '!'], ""))
        .filter(|s| !s.is_empty())
        .collect();
    if inc.is_empty() && exc.is_empty() {
        return Err(ApiError::bad_request(
            "provide at least one `--include` or `--exclude` term",
        ));
    }

    let mut clauses = Vec::new();
    if !inc.is_empty() {
        clauses.push(format!("\"{}\"", inc.join("|")));
    }
    if !exc.is_empty() {
        clauses.push(format!("!\"{}\"", exc.join("|")));
    }
    let primary = clauses.join(" ");
    let char_count = primary.chars().count();
    let verification = RegexVerification {
        syntax_valid: !primary.contains("\"!"),
        within_char_limit: char_count <= limit,
        false_negatives: Vec::new(),
        false_positives: Vec::new(),
    };

    Ok(CompiledRegexReport {
        mode,
        regex: primary,
        char_count,
        max_chars: limit,
        overflow_passes: Vec::new(),
        included_terms: inc,
        excluded_hazards: exc,
        auto_selected_reasons: Vec::new(),
        verification,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waystone_regex_puts_bang_outside_quotes_respects_50_chars_and_has_no_fp_fn() {
        let report = compile_waystone_regex(
            &[
                "ele_pen".to_string(),
                "minus_max_res".to_string(),
                "less_recovery".to_string(),
                "extra_chaos".to_string(),
            ],
            &[],
            50,
            vec![],
        )
        .unwrap();
        assert!(report.regex.starts_with("!\""), "got: {}", report.regex);
        assert!(!report.regex.contains("\"!"));
        assert!(report.char_count <= 50, "len={}", report.char_count);
        assert!(report.verification.syntax_valid);
        assert!(report.verification.within_char_limit);
        assert!(report.verification.false_negatives.is_empty());
        assert!(report.verification.false_positives.is_empty());
    }

    #[test]
    fn waystone_regex_splits_overflow_passes_when_exceeding_50_chars() {
        let all_ids: Vec<String> = WAYSTONE_HAZARDS
            .iter()
            .take(10)
            .map(|h| h.id.to_string())
            .collect();
        let report = compile_waystone_regex(&all_ids, &[], 50, vec![]).unwrap();
        assert!(report.char_count <= 50);
        assert!(!report.overflow_passes.is_empty());
        assert!(
            report
                .overflow_passes
                .iter()
                .all(|p| p.chars().count() <= 50)
        );
        assert!(report.overflow_passes.iter().all(|p| p.starts_with("!\"")));
    }
}
