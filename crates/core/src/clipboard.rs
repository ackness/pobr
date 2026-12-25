//! Zero-regex, bounds-checked reverse CSD clipboard decoder.
//!
//! Disambiguates local vs global candidates using `SlotKind` context; when multiple
//! distinct semantic candidates remain (e.g. `10% increased Attack Speed` with
//! `SlotKind::Unknown`), preserves explicit `Ambiguous` status rather than guessing.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::pack::{CsdRecord, GamePack};
use crate::types::{LocaleCode, SlotKind, StatSlot};

pub const MAX_CLIPBOARD_BYTES: usize = 64 * 1024;
pub const MAX_CLIPBOARD_LINES: usize = 256;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DecodeCandidate {
    pub stat_ids: Vec<String>,
    pub slots: Vec<StatSlot>,
    pub template: String,
    pub any_local: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum LineDecode {
    Resolved(DecodeCandidate),
    Ambiguous {
        raw_line: String,
        candidates: Vec<DecodeCandidate>,
    },
    Unmatched {
        raw_line: String,
    },
}

#[derive(Debug, Clone)]
struct CompiledTemplate {
    ids: Vec<String>,
    is_local: Vec<bool>,
    raw_template: String,
    negate: bool,
    per_minute: bool,
    conditions: Vec<String>,
    /// Literal segments separating `{idx}` placeholders (normalized lowercase, brackets stripped).
    literals: Vec<String>,
    placeholder_indices: Vec<usize>,
}

/// Precompiled zero-regex reverse CSD index built from `GamePack` + optional locale templates.
#[derive(Debug, Clone, Default)]
pub struct ClipboardDecoder {
    by_locale: BTreeMap<LocaleCode, Vec<CompiledTemplate>>,
}

impl ClipboardDecoder {
    pub fn from_pack(pack: &GamePack) -> Self {
        let local_map: BTreeMap<&str, bool> = pack
            .stats
            .iter()
            .map(|s| (s.id.as_str(), s.is_local))
            .collect();
        let mut by_locale: BTreeMap<LocaleCode, Vec<CompiledTemplate>> = BTreeMap::new();
        let mut seen: BTreeSet<(LocaleCode, Vec<String>, String, bool)> = BTreeSet::new();

        for rec in &pack.csd {
            let loc = match rec.lang.as_deref() {
                None => LocaleCode::En,
                Some("Simplified Chinese") => LocaleCode::ZhCn,
                Some("Traditional Chinese") => LocaleCode::ZhTw,
                _ => continue,
            };
            let list = by_locale.entry(loc).or_default();
            compile_csd_record(loc, rec, &local_map, &mut seen, list);
        }

        Self { by_locale }
    }

    /// Builds a decoder from `GamePack` (canonical English CSD) plus validated `LocalePack`s.
    pub fn from_pack_with_locales(
        pack: &GamePack,
        locales: &[&crate::LocalePack],
    ) -> Result<Self, String> {
        let mut decoder = Self::from_pack(pack);
        let local_map: BTreeMap<&str, bool> = pack
            .stats
            .iter()
            .map(|s| (s.id.as_str(), s.is_local))
            .collect();
        for lp in locales {
            lp.validate_against(pack)?;
            let loc = match lp.meta.lang.as_str() {
                "en" => LocaleCode::En,
                "zh-CN" => LocaleCode::ZhCn,
                "zh-TW" => LocaleCode::ZhTw,
                other => {
                    return Err(format!(
                        "clipboard decoder does not support locale-pack lang '{other}'"
                    ));
                }
            };
            decoder.add_locale_templates(loc, &lp.csd, &local_map);
        }
        Ok(decoder)
    }

    /// Registers additional translated templates (e.g. `zh-CN` / `zh-TW`) from a locale pack.
    pub fn add_locale_templates(
        &mut self,
        locale: LocaleCode,
        records: &[CsdRecord],
        local_map: &BTreeMap<&str, bool>,
    ) {
        let entry = self.by_locale.entry(locale).or_default();
        let mut seen = BTreeSet::new();
        for rec in records {
            compile_csd_record(locale, rec, local_map, &mut seen, entry);
        }
    }

    /// Decodes a clipboard text block under strict size/line caps.
    pub fn decode_block(
        &self,
        text: &str,
        locale: LocaleCode,
        slot: SlotKind,
    ) -> Result<Vec<LineDecode>, String> {
        (text.len() <= MAX_CLIPBOARD_BYTES)
            .ok_or_else(|| format!("clipboard input exceeds {MAX_CLIPBOARD_BYTES} bytes"))?;
        let lines: Vec<&str> = text
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with("--------"))
            .collect();
        (lines.len() <= MAX_CLIPBOARD_LINES)
            .ok_or_else(|| format!("clipboard input exceeds {MAX_CLIPBOARD_LINES} lines"))?;
        Ok(lines
            .into_iter()
            .map(|line| self.decode_line(line, locale, slot))
            .collect())
    }

    pub fn decode_line(&self, raw_line: &str, locale: LocaleCode, slot: SlotKind) -> LineDecode {
        let norm = normalize_text(raw_line);
        let Some(templates) = self.by_locale.get(&locale) else {
            return LineDecode::Unmatched {
                raw_line: raw_line.to_owned(),
            };
        };

        let mut matches = Vec::new();
        let mut seen_sig = BTreeSet::new();
        for tpl in templates {
            if let Some(mut vals) = match_template(tpl, &norm) {
                if tpl.negate {
                    for v in &mut vals {
                        *v = -*v;
                    }
                }
                if tpl.per_minute {
                    for v in &mut vals {
                        *v *= 60.0;
                    }
                }
                if !conditions_match(&tpl.conditions, &vals) {
                    continue;
                }
                let mut slots = Vec::with_capacity(tpl.ids.len());
                let mut stat_ids = Vec::with_capacity(tpl.ids.len());
                let mut any_local = false;
                for (i, sid) in tpl.ids.iter().enumerate() {
                    let val = if tpl.placeholder_indices.contains(&i) {
                        vals.get(i).copied().unwrap_or(0.0)
                    } else if let Some(cond) = tpl.conditions.get(i) {
                        if cond == "0" || cond == "0|0" {
                            // Zero-guarded companion stat (e.g. `local_weapon_no_physical_damage == 0`):
                            // condition only gates text formatting; never emit it as active flag `1.0`.
                            continue;
                        } else if let Ok(exact) = cond.parse::<f64>() {
                            exact
                        } else if tpl.placeholder_indices.is_empty() {
                            1.0
                        } else {
                            continue;
                        }
                    } else if tpl.placeholder_indices.is_empty() {
                        1.0
                    } else {
                        continue;
                    };
                    // Clipboard text renders permyriad local crit as percentage points (`+2%`),
                    // whereas native `local_critical_strike_chance` is stored in basis points (200).
                    let norm_val = if sid == "local_critical_strike_chance" {
                        val * 100.0
                    } else {
                        val
                    };
                    any_local |= tpl.is_local[i];
                    stat_ids.push(sid.clone());
                    slots.push(StatSlot {
                        stat_id: sid.clone(),
                        value: norm_val,
                        is_local: tpl.is_local[i],
                    });
                }
                if slots.is_empty() {
                    continue;
                }
                let sig = (stat_ids.clone(), any_local, tpl.negate);
                if seen_sig.insert(sig) {
                    matches.push(DecodeCandidate {
                        stat_ids,
                        any_local,
                        slots,
                        template: tpl.raw_template.clone(),
                    });
                }
            }
        }

        if matches.is_empty() {
            return LineDecode::Unmatched {
                raw_line: raw_line.to_owned(),
            };
        }

        // Apply slot-context locality filter when slot is known.
        let filtered: Vec<DecodeCandidate> = match slot {
            SlotKind::Unknown => matches,
            s if s.is_weapon() => {
                let local_only: Vec<_> = matches.iter().filter(|c| c.any_local).cloned().collect();
                if local_only.is_empty() {
                    matches
                } else {
                    local_only
                }
            }
            s if s.is_armour_or_shield() => {
                let local_armour: Vec<_> = matches
                    .iter()
                    .filter(|c| {
                        c.any_local
                            && c.stat_ids.iter().all(|id| {
                                id.contains("armour")
                                    || id.contains("evasion")
                                    || id.contains("energy_shield")
                                    || id.contains("physical_damage_reduction_rating")
                                    || id.contains("block")
                                    || id.contains("ward")
                            })
                    })
                    .cloned()
                    .collect();
                if !local_armour.is_empty() {
                    local_armour
                } else {
                    let global_only: Vec<_> =
                        matches.iter().filter(|c| !c.any_local).cloned().collect();
                    if global_only.is_empty() {
                        matches
                    } else {
                        global_only
                    }
                }
            }
            _ => {
                let global_only: Vec<_> =
                    matches.iter().filter(|c| !c.any_local).cloned().collect();
                if global_only.is_empty() {
                    matches
                } else {
                    global_only
                }
            }
        };

        if filtered.len() == 1 {
            return LineDecode::Resolved(filtered.into_iter().next().unwrap());
        }
        // When slot context is known and all remaining candidates are synonymous `base_*` /
        // `additional_*` aliases for the exact same stat stem (e.g. `+20 to Strength`), pick
        // the canonical `additional_*` (or `base_*`) entry deterministically instead of dropping it.
        if slot != SlotKind::Unknown
            && let Some(resolved) = pick_canonical_synonym(&filtered)
        {
            return LineDecode::Resolved(resolved);
        }
        LineDecode::Ambiguous {
            raw_line: raw_line.to_owned(),
            candidates: filtered,
        }
    }
}

fn canonical_stem(stat_id: &str) -> &str {
    stat_id
        .strip_prefix("additional_")
        .or_else(|| stat_id.strip_prefix("base_"))
        .or_else(|| stat_id.strip_prefix("local_"))
        .or_else(|| stat_id.strip_prefix("wand_mod_"))
        .or_else(|| stat_id.strip_prefix("staff_mod_"))
        .or_else(|| stat_id.strip_prefix("foci_mod_"))
        .unwrap_or(stat_id)
}

fn pick_canonical_synonym(candidates: &[DecodeCandidate]) -> Option<DecodeCandidate> {
    if candidates.len() < 2 || candidates.iter().any(|c| c.slots.len() != 1) {
        return None;
    }
    let first_stem = canonical_stem(&candidates[0].stat_ids[0]);
    let first_val = candidates[0].slots[0].value;
    let first_local = candidates[0].any_local;
    let same_family = candidates.iter().all(|c| {
        canonical_stem(&c.stat_ids[0]) == first_stem
            && c.any_local == first_local
            && (c.slots[0].value - first_val).abs() < 1e-9
    });
    if same_family {
        return candidates
            .iter()
            .find(|c| c.stat_ids[0].starts_with("additional_"))
            .or_else(|| {
                candidates
                    .iter()
                    .find(|c| c.stat_ids[0].starts_with("base_"))
            })
            .or_else(|| candidates.first())
            .cloned();
    }
    None
}

fn compile_csd_record(
    locale: LocaleCode,
    rec: &CsdRecord,
    local_map: &BTreeMap<&str, bool>,
    seen: &mut BTreeSet<(LocaleCode, Vec<String>, String, bool)>,
    out: &mut Vec<CompiledTemplate>,
) {
    let is_local: Vec<bool> = rec
        .ids
        .iter()
        .map(|id| local_map.get(id.as_str()).copied().unwrap_or(false))
        .collect();
    for br in &rec.branches {
        let norm_tpl = normalize_text(&br.template);
        if norm_tpl.is_empty() {
            continue;
        }
        if !seen.insert((locale, rec.ids.clone(), norm_tpl.clone(), br.negate)) {
            continue;
        }
        if let Some((literals, placeholder_indices)) = parse_template_parts(&norm_tpl) {
            out.push(CompiledTemplate {
                ids: rec.ids.clone(),
                is_local: is_local.clone(),
                raw_template: br.template.clone(),
                negate: br.negate,
                per_minute: br.per_minute,
                conditions: br.conditions.clone(),
                literals,
                placeholder_indices,
            });
        }
    }
}

fn conditions_match(conds: &[String], vals: &[f64]) -> bool {
    for (idx, tok) in conds.iter().enumerate() {
        let Some(&v) = vals.get(idx) else {
            continue;
        };
        if tok == "#" || tok.is_empty() {
            continue;
        }
        if let Some((lo_s, hi_s)) = tok.split_once('|') {
            if lo_s != "#" && lo_s.parse::<f64>().is_ok_and(|lo| v < lo) {
                return false;
            }
            if hi_s != "#" && hi_s.parse::<f64>().is_ok_and(|hi| v > hi) {
                return false;
            }
        } else if let Ok(exact) = tok.parse::<f64>()
            && (v - exact).abs() > 1e-9
        {
            return false;
        }
    }
    true
}

/// Strips PoE2 bracket annotations like `[Attack]` or `[Armour|Physical]` -> visible label,
/// collapses whitespace, and lowercases.
fn normalize_text(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '[' {
            let mut inner = String::new();
            for nc in chars.by_ref() {
                if nc == ']' {
                    break;
                }
                inner.push(nc);
            }
            let visible = inner.rsplit('|').next().unwrap_or(&inner);
            out.push_str(visible);
        } else {
            out.push(c);
        }
    }
    out.replace("\\n", " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn parse_template_parts(tpl: &str) -> Option<(Vec<String>, Vec<usize>)> {
    let mut literals = Vec::new();
    let mut indices = Vec::new();
    let mut rest = tpl;
    while let Some(open) = rest.find('{') {
        let close = rest[open + 1..].find('}')? + open + 1;
        let inner = &rest[open + 1..close];
        let idx_str = inner.split(':').next()?;
        let idx: usize = idx_str.parse().ok()?;
        literals.push(rest[..open].to_owned());
        indices.push(idx);
        rest = &rest[close + 1..];
    }
    literals.push(rest.to_owned());
    Some((literals, indices))
}

fn match_template(tpl: &CompiledTemplate, norm: &str) -> Option<Vec<f64>> {
    let first = &tpl.literals[0];
    let mut rest = norm.strip_prefix(first.as_str())?;
    if tpl.placeholder_indices.is_empty() {
        return rest.is_empty().then(Vec::new);
    }

    let max_idx = tpl.placeholder_indices.iter().copied().max().unwrap_or(0);
    let mut values = vec![0.0; max_idx + 1];

    for (pos, &slot_idx) in tpl.placeholder_indices.iter().enumerate() {
        let next_lit = &tpl.literals[pos + 1];
        let num_str = if next_lit.is_empty() {
            let s = rest;
            rest = "";
            s
        } else {
            let end = rest.find(next_lit.as_str())?;
            let s = &rest[..end];
            rest = &rest[end + next_lit.len()..];
            s
        };
        let cleaned = num_str.trim().trim_prefix('+');
        let parsed: f64 = cleaned.parse().ok()?;
        if !parsed.is_finite() {
            return None;
        }
        values[slot_idx] = parsed;
    }

    rest.is_empty().then_some(values)
}
