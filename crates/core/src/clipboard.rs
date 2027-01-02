//! Zero-regex, bounds-checked reverse CSD clipboard decoder.
//!
//! Disambiguates local vs global candidates using `SlotKind` context; when multiple
//! distinct semantic candidates remain (e.g. `10% increased Attack Speed` with
//! `SlotKind::Unknown`), preserves explicit `Ambiguous` status rather than guessing.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::pack::{CsdBranch, CsdRecord, GamePack};
use crate::types::{LocaleCode, SlotKind, SourceDomain, SourcePacket, StatSlot};

pub const MAX_CLIPBOARD_BYTES: usize = 64 * 1024;
pub const MAX_CLIPBOARD_LINES: usize = 256;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DecodeCandidate {
    pub stat_ids: Vec<String>,
    pub slots: Vec<StatSlot>,
    pub template: String,
    pub any_local: bool,
    /// Physical lines consumed by a wrapped modifier. Omitted for a single line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_lines: Option<usize>,
    /// Origin of a match when importing a block without an explicit language.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_locale: Option<LocaleCode>,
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
    /// Numeric-first templates share an empty prefix. Cache fixed trailing bytes for early rejection.
    suffix: Option<[u8; 4]>,
    /// Relative blank-line positions inside multi-line CSD templates (e.g. `\n\n`).
    blank_mask: u32,
    ids: Vec<String>,
    is_local: Vec<bool>,
    raw_template: String,
    units: Vec<[f64; 2]>,
    conditions: Vec<String>,
    /// Literal segments separating `{idx}` placeholders (normalized lowercase, brackets stripped).
    literals: Vec<String>,
    placeholder_indices: Vec<usize>,
}

type Templates = BTreeMap<LocaleCode, Vec<CompiledTemplate>>;

/// Precompiled zero-regex reverse CSD index by native line count and locale.
#[derive(Debug, Clone, Default)]
pub struct ClipboardDecoder {
    by_lines: BTreeMap<usize, Templates>,
    skills: BTreeMap<LocaleCode, BTreeMap<String, u16>>,
    historic_notables: BTreeMap<LocaleCode, BTreeMap<String, (u32, String)>>,
    unique_jewels: BTreeMap<LocaleCode, BTreeMap<String, String>>,
}

impl ClipboardDecoder {
    pub fn from_pack(pack: &GamePack) -> Self {
        let mut decoder = Self::default();
        let local_map = pack_local_map(pack);
        decoder.add_locale_templates(LocaleCode::En, &pack.csd, &local_map);
        decoder.add_locale_templates(LocaleCode::En, &legacy_en_csd(&local_map), &local_map);
        decoder.add_locale_templates(
            LocaleCode::En,
            &rune_convert_marker_csd(pack, LocaleCode::En, None, &local_map),
            &local_map,
        );
        decoder.skill_names(pack, LocaleCode::En, None);
        decoder.historic_notable_names(pack, LocaleCode::En, None);
        decoder
    }

    fn skill_names(&mut self, pack: &GamePack, locale: LocaleCode, lp: Option<&crate::LocalePack>) {
        let names = self.skills.entry(locale).or_default();
        names.clear();
        let mut insert = |raw: &str, key: u16, id: &String| {
            // Multiple native indices can name the same gem. Different gems are ambiguous.
            names
                .entry(normalize_text(raw))
                .and_modify(|prior| {
                    if pack.specific_gems.get(prior) != Some(id) {
                        *prior = 0;
                    }
                })
                .or_insert(key);
        };
        for (&key, id) in &pack.specific_gems {
            if let Some(name) = match lp {
                Some(lp) => lp.base_items.get(id),
                None => pack.base_item(id).map(|base| &base.name),
            } {
                insert(name, key, id);
                let bare = name.trim_suffix(": {0}").trim_suffix("：{0}").trim();
                if bare != name && !bare.is_empty() {
                    insert(bare, key, id);
                }
            }
            // Prism of Belief names the skill without its captured-monster placeholder.
            if id == "Metadata/Items/Gems/SkillGemSummonSpectre" {
                let alias = match locale {
                    LocaleCode::En => "Summon Spectre",
                    LocaleCode::ZhCn => "召唤灵体",
                    LocaleCode::ZhTw => "召喚幽魂",
                };
                insert(alias, key, id);
            }
        }
        names.retain(|name, key| *key != 0 && !name.is_empty());
    }

    fn historic_notable_names(
        &mut self,
        pack: &GamePack,
        locale: LocaleCode,
        lp: Option<&crate::LocalePack>,
    ) {
        let names = self.historic_notables.entry(locale).or_default();
        names.clear();
        for p in &pack.passives {
            if !p.is_notable || !p.id.starts_with("AbyssJewelHistoricOverrideNotable_") {
                continue;
            }
            let name = lp.and_then(|lp| lp.passives.get(&p.id)).unwrap_or(&p.name);
            names
                .entry(normalize_text(name))
                .and_modify(|prior| {
                    if prior.0 != p.graph_id {
                        prior.0 = 0;
                    }
                })
                .or_insert_with(|| (p.graph_id, p.id.clone()));
        }
        names.retain(|name, (gid, _)| *gid != 0 && !name.is_empty());
    }

    fn unique_jewel_names(&mut self, pack: &GamePack, locale: LocaleCode, lp: &crate::LocalePack) {
        let names = self.unique_jewels.entry(locale).or_default();
        names.clear();
        for (canonical, localized) in &lp.unique_jewel_names {
            let key = localized.trim();
            if key.is_empty() || !pack.jewel_limits.contains_key(canonical.as_str()) {
                continue;
            }
            // Keep an empty tombstone on collision so another locale cannot shadow the ambiguity.
            names
                .entry(key.to_owned())
                .and_modify(|prior| {
                    if prior != canonical {
                        prior.clear();
                    }
                })
                .or_insert_with(|| canonical.clone());
        }
    }

    /// Resolves a canonical English or loaded localized unique jewel name to its
    /// `pack.jewel_limits` key. Ambiguous collisions fail closed (`None`).
    pub fn canonical_unique_jewel_name<'a>(
        &'a self,
        pack: &'a GamePack,
        raw: &str,
    ) -> Option<&'a str> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return None;
        }
        if let Some((key, _)) = pack.jewel_limits.get_key_value(trimmed) {
            return Some(key.as_str());
        }
        let mut found: Option<&str> = None;
        for names in self.unique_jewels.values() {
            if let Some(canonical) = names.get(trimmed) {
                if canonical.is_empty() || !pack.jewel_limits.contains_key(canonical.as_str()) {
                    return None;
                }
                if found.is_some_and(|prev| prev != canonical.as_str()) {
                    return None;
                }
                found = Some(canonical.as_str());
            }
        }
        found
    }

    pub fn from_pack_with_locales(
        pack: &GamePack,
        locales: &[&crate::LocalePack],
    ) -> Result<Self, String> {
        let mut decoder = Self::from_pack(pack);
        for lp in locales {
            decoder.add_locale(pack, lp)?;
        }
        Ok(decoder)
    }

    pub(crate) fn add_locale(
        &mut self,
        pack: &GamePack,
        lp: &crate::LocalePack,
    ) -> Result<(), String> {
        lp.validate_against(pack)?;
        let loc = match lp.meta.lang.as_str() {
            "en" => LocaleCode::En,
            "zh-CN" => LocaleCode::ZhCn,
            "zh-TW" => LocaleCode::ZhTw,
            other => return Err(format!("unsupported locale-pack lang '{other}'")),
        };
        let local_map = pack_local_map(pack);
        self.skill_names(pack, loc, Some(lp));
        self.historic_notable_names(pack, loc, Some(lp));
        self.unique_jewel_names(pack, loc, lp);
        if loc != LocaleCode::En || !pack.csd.starts_with(&lp.csd) {
            self.add_locale_templates(loc, &lp.csd, &local_map);
            self.add_locale_templates(
                loc,
                &rune_convert_marker_csd(pack, loc, Some(lp), &local_map),
                &local_map,
            );
        }
        Ok(())
    }

    pub fn add_locale_templates(
        &mut self,
        locale: LocaleCode,
        records: &[CsdRecord],
        local_map: &BTreeMap<&str, bool>,
    ) {
        for record in records {
            compile_csd_record(record, local_map, locale, &mut self.by_lines);
        }
    }

    /// Use a specific language for the clipboard, or all loaded languages for imports.
    pub fn decode_block(
        &self,
        text: &str,
        locale: impl Into<Option<LocaleCode>>,
        slot: SlotKind,
    ) -> Result<Vec<LineDecode>, String> {
        Ok(self
            .decode_rows(text, locale.into(), slot, |_| true)?
            .into_iter()
            .map(|(_, line)| line)
            .collect())
    }

    /// Keep the first physical index so item tags and socket rolls stay with their source.
    pub(crate) fn decode_rows(
        &self,
        text: &str,
        locale: Option<LocaleCode>,
        slot: SlotKind,
        continues: impl Fn(usize) -> bool,
    ) -> Result<Vec<(usize, LineDecode)>, String> {
        (text.len() <= MAX_CLIPBOARD_BYTES)
            .ok_or_else(|| format!("clipboard input exceeds {MAX_CLIPBOARD_BYTES} bytes"))?;
        let lines: Vec<&str> = text
            .lines()
            .take(MAX_CLIPBOARD_LINES + 1)
            .map(str::trim)
            .collect();
        (lines.len() <= MAX_CLIPBOARD_LINES)
            .ok_or_else(|| format!("clipboard input exceeds {MAX_CLIPBOARD_LINES} lines"))?;
        let separator = |s: &str| s.is_empty() || s.starts_with("--------");
        let mut rows = Vec::new();
        let mut section_start = 0;
        let mut historic_overrides = 0u8;
        let mut i = 0;
        while i < lines.len() {
            if separator(lines[i]) {
                self.rejoin_rotated_section(&mut rows, section_start, locale, slot, &continues);
                i += 1;
                section_start = rows.len();
                historic_overrides = 0;
                continue;
            }
            // Some shorter branches are exact prefixes of the full multi-stat description.
            let wrapped = self.by_lines.range(2..).rev().find_map(|(&n, group)| {
                let chunk = lines.get(i..i + n)?;
                let mut chunk_blanks = 0u32;
                for (offset, &line) in chunk.iter().enumerate().skip(1) {
                    if line.starts_with("--------") || !continues(i + offset) {
                        return None;
                    }
                    if line.is_empty() {
                        if offset >= u32::BITS as usize {
                            return None;
                        }
                        chunk_blanks |= 1u32 << offset;
                    }
                }
                if chunk_blanks != 0
                    && !group
                        .values()
                        .any(|ts| ts.iter().any(|t| t.blank_mask == chunk_blanks))
                {
                    return None;
                }
                let result =
                    self.decode_with(&chunk.join("\n"), locale, slot, [group], Some(chunk_blanks));
                (!matches!(result, LineDecode::Unmatched { .. })).then_some((n, result))
            });
            let (n, mut line) =
                wrapped.unwrap_or_else(|| (1, self.decode_line(lines[i], locale, slot)));
            if let LineDecode::Resolved(c) = &mut line
                && let [s] = c.slots.as_slice()
                && s.stat_id == HISTORIC_OVERRIDE_1
            {
                if historic_overrides >= 2 {
                    line = LineDecode::Unmatched {
                        raw_line: lines[i].to_owned(),
                    };
                } else {
                    historic_overrides += 1;
                    if historic_overrides == 2 {
                        c.stat_ids[0] = HISTORIC_OVERRIDE_2.into();
                        c.slots[0].stat_id = HISTORIC_OVERRIDE_2.into();
                    }
                }
            }
            rows.push((i, line));
            i += n;
        }
        self.rejoin_rotated_section(&mut rows, section_start, locale, slot, &continues);
        Ok(rows)
    }

    // Exporters can sort a tagged head line after its untagged continuation lines when an
    // independent tagged line (e.g. `{tags:red_herring}Historic`) sorts earlier alphabetically.
    fn rejoin_rotated_section(
        &self,
        rows: &mut Vec<(usize, LineDecode)>,
        start: usize,
        locale: Option<LocaleCode>,
        slot: SlotKind,
        continues: &impl Fn(usize) -> bool,
    ) {
        let unm: Vec<usize> = (start..rows.len())
            .filter(|&r| matches!(rows[r].1, LineDecode::Unmatched { .. }))
            .collect();
        let k = unm.len();
        let (2..=4) = k else { return };
        let Some(group) = self.by_lines.get(&k) else {
            return;
        };
        let (first, last) = (unm[0], unm[k - 1]);
        for (r, &(line_idx, ref dec)) in rows[first..=last].iter().enumerate() {
            if !unm.contains(&(first + r))
                && (!matches!(dec, LineDecode::Resolved(_)) || continues(line_idx))
            {
                return;
            }
        }
        let mut found: Option<(usize, DecodeCandidate)> = None;
        for rot in 1..k {
            let head_row = unm[rot];
            if continues(rows[head_row].0) {
                continue;
            }
            let order: Vec<usize> = (0..k).map(|j| unm[(rot + j) % k]).collect();
            // Continuation fragments following the rotated head must remain contiguous untagged lines.
            let mut contiguous = true;
            for pos in 1..k {
                if pos != k - rot {
                    let (prev_li, cur_li) = (rows[order[pos - 1]].0, rows[order[pos]].0);
                    if cur_li != prev_li + 1 || !continues(cur_li) {
                        contiguous = false;
                        break;
                    }
                }
            }
            if !contiguous {
                continue;
            }
            let joined = order
                .iter()
                .filter_map(|&r| match &rows[r].1 {
                    LineDecode::Unmatched { raw_line } => Some(raw_line.as_str()),
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join("\n");
            if let LineDecode::Resolved(cand) =
                self.decode_with(&joined, locale, slot, [group], Some(0))
            {
                if found
                    .as_ref()
                    .is_some_and(|(_, prev)| prev.slots != cand.slots)
                {
                    return;
                }
                found = Some((head_row, cand));
            }
        }
        if let Some((head_row, cand)) = found {
            rows[head_row].1 = LineDecode::Resolved(cand);
            let mut idx = 0usize;
            rows.retain(|_| {
                let keep = idx == head_row || !unm.contains(&idx);
                idx += 1;
                keep
            });
        }
    }

    pub fn decode_line(
        &self,
        raw_line: &str,
        locale: impl Into<Option<LocaleCode>>,
        slot: SlotKind,
    ) -> LineDecode {
        // A single physical line may already contain a flattened description.
        self.decode_with(raw_line, locale.into(), slot, self.by_lines.values(), None)
    }

    fn decode_with<'a>(
        &self,
        raw_line: &str,
        locale: Option<LocaleCode>,
        slot: SlotKind,
        groups: impl IntoIterator<Item = &'a Templates>,
        expected_blanks: Option<u32>,
    ) -> LineDecode {
        let norm = normalize_text(raw_line);
        let suffix = norm.as_bytes().last_chunk().copied();
        let unm = || LineDecode::Unmatched {
            raw_line: raw_line.to_owned(),
        };
        let single_line = !raw_line.contains('\n');
        let jewel_notables = slot == SlotKind::Jewel;
        // Pool candidates before disambiguation so pack load order cannot decide a roll.
        let language = locale.or_else(|| raw_line.is_ascii().then_some(LocaleCode::En));
        let templates = groups
            .into_iter()
            .flatten()
            .filter(|&(&lang, _)| language.is_none_or(|l| l == lang))
            .flat_map(|(&lang, templates)| {
                let skills = self.skills.get(&lang);
                let notables = jewel_notables
                    .then(|| self.historic_notables.get(&lang))
                    .flatten();
                templates
                    .iter()
                    .map(move |tpl| (lang, skills, notables, tpl))
            });
        let mut matches = Vec::<DecodeCandidate>::new();
        for (lang, skills, notables, tpl) in templates {
            if expected_blanks.is_some_and(|mask| tpl.blank_mask != mask) {
                continue;
            }
            if tpl.suffix.is_some() && tpl.suffix != suffix {
                continue;
            }
            let Some(vals) = match_template(tpl, raw_line, &norm, single_line, skills, notables)
            else {
                continue;
            };
            let n = tpl.ids.len();
            let (mut slots, mut stat_ids, mut any_local) =
                (Vec::with_capacity(n), Vec::with_capacity(n), false);
            for (i, sid) in tpl.ids.iter().enumerate() {
                // A hidden selector can come from the branch. A displayed zero is a roll.
                let val = match (vals[i], tpl.conditions.get(i).map(String::as_str)) {
                    (Some(v), _) => v,
                    (_, Some("0" | "0|0")) => continue,
                    (_, Some(c)) if let Ok(exact) = c.parse::<f64>() => exact,
                    _ if tpl.placeholder_indices.is_empty() => 1.0,
                    _ => continue,
                };
                any_local |= tpl.is_local[i];
                stat_ids.push(sid.clone());
                slots.push(StatSlot {
                    stat_id: sid.clone(),
                    value: val,
                    is_local: tpl.is_local[i],
                });
            }
            if !slots.is_empty() && !matches.iter().any(|c| c.slots == slots) {
                matches.push(DecodeCandidate {
                    stat_ids,
                    any_local,
                    slots,
                    template: tpl.raw_template.clone(),
                    source_lines: raw_line
                        .contains('\n')
                        .then(|| raw_line.split('\n').count()),
                    source_locale: locale.is_none().then_some(lang),
                });
            }
        }

        if matches.is_empty() {
            return unm();
        }
        if matches.len() > 1 {
            // A sign can distinguish a bonus from an override even before we know the slot.
            // Unsigned positive inputs (no `+` or `-` before a digit) prefer non-`:+` templates.
            // Keep every tie in source order. Armour prefers local defences over global stats;
            // non-armour slots never prefer armour-local defence channels (e.g. `local_ward`).
            let has_sign = |sign: u8| {
                norm.as_bytes()
                    .array_windows()
                    .any(|&[a, b]| a == sign && b.is_ascii_digit())
            };
            let signed = has_sign(b'+');
            let unsigned = !signed && !has_sign(b'-');
            let annotated = keywords(raw_line).next().is_some();
            let priority = |c: &DecodeCandidate| {
                const DEFENCES: &str =
                    "armour|evasion|energy_shield|physical_damage_reduction_rating|block|ward";
                let local_defence = slot.is_armour_or_shield()
                    && c.any_local
                    && c.stat_ids
                        .iter()
                        .all(|id| DEFENCES.split('|').any(|k| id.contains(k)));
                let armour_local = c.any_local
                    && c.stat_ids
                        .iter()
                        .all(|id| crate::resolve::equipment::channels(id).is_some());
                let belt_local = c.any_local
                    && c.stat_ids
                        .iter()
                        .all(|id| id == "local_additional_charm_slots");
                let fits = match slot {
                    SlotKind::Unknown => false,
                    s if s.is_weapon() => c.any_local && !armour_local && !belt_local,
                    SlotKind::Charm | SlotKind::Flask => c
                        .stat_ids
                        .iter()
                        .all(|id| id.contains("charm") == (slot == SlotKind::Charm)),
                    _ => !c.any_local,
                };
                let plus_tpl = c.template.contains(":+");
                (
                    (signed && plus_tpl) || (unsigned && !plus_tpl),
                    local_defence,
                    slot == SlotKind::Unknown || slot.is_armour_or_shield() || !armour_local,
                    !(slot.is_weapon() || slot.is_armour_or_shield()) || !belt_local,
                    fits,
                    slot == SlotKind::Flask
                        && c.stat_ids.iter().all(|id| id.contains("local_flask_")),
                    slot == SlotKind::Unknown
                        || slot == SlotKind::Flask
                        || !c.stat_ids.iter().any(|id| id.contains("_flask_display_")),
                    annotated && keywords(raw_line).eq(keywords(&c.template)),
                )
            };
            let best = matches.iter().map(priority).max().unwrap();
            matches.retain(|c| priority(c) == best);
        }
        if matches.len() == 1 {
            return LineDecode::Resolved(matches.pop().unwrap());
        }
        if slot != SlotKind::Unknown
            && let Some(resolved) = pick_canonical_synonym(&matches)
        {
            return LineDecode::Resolved(resolved);
        }
        LineDecode::Ambiguous {
            raw_line: raw_line.to_owned(),
            candidates: matches,
        }
    }
}

fn canonical_stem(stat_id: &str) -> &str {
    const PFX: &str = concat!(
        "essence_grants_|natures_sustenance_|virtual_|map_|global_|local_|",
        "wand_mod_|staff_mod_|foci_mod_|additional_|base_"
    );
    let mut s = stat_id.strip_suffix("_from_equipment").unwrap_or(stat_id);
    for p in PFX.split('|') {
        s = s.strip_prefix(p).unwrap_or(s);
    }
    s
}

fn pack_local_map(pack: &GamePack) -> BTreeMap<&str, bool> {
    pack.stats
        .iter()
        .map(|s| (s.id.as_str(), s.is_local))
        .collect()
}

// PoB2 exports pre-1.0.1.x English wording for Winter's Bite without the once-per-enemy clause.
fn legacy_en_csd(local_map: &BTreeMap<&str, bool>) -> Vec<CsdRecord> {
    if !local_map.contains_key("local_always_freeze_on_opening_strike") {
        return Vec::new();
    }
    vec![CsdRecord {
        ids: vec!["local_always_freeze_on_opening_strike".into()],
        lang: None,
        branches: vec![CsdBranch {
            conditions: vec!["#".into()],
            template: "Freezes targets with Opening Blows".into(),
            units: Vec::new(),
        }],
    }]
}

fn rune_convert_marker_csd(
    pack: &GamePack,
    locale: LocaleCode,
    lp: Option<&crate::LocalePack>,
    local_map: &BTreeMap<&str, bool>,
) -> Vec<CsdRecord> {
    const MARKERS: &[(&str, &str)] = &[
        (
            "Metadata/Items/SoulCores/RuneConvertChaos",
            "dummy_display_stat_rune_chaos_convert",
        ),
        (
            "Metadata/Items/SoulCores/RuneConvertCold",
            "dummy_display_stat_rune_cold_convert",
        ),
        (
            "Metadata/Items/SoulCores/RuneConvertFire",
            "dummy_display_stat_rune_fire_convert",
        ),
        (
            "Metadata/Items/SoulCores/RuneConvertLightning",
            "dummy_display_stat_rune_lightning_convert",
        ),
    ];
    let mut out = Vec::new();
    for &(base_id, stat_id) in MARKERS {
        if !local_map.contains_key(stat_id) {
            continue;
        }
        let Some(name) = (match lp {
            Some(lp) => lp.base_items.get(base_id),
            None => pack.base_item(base_id).map(|b| &b.name),
        }) else {
            continue;
        };
        let template = match locale {
            LocaleCode::En => format!("Forged by {name}"),
            LocaleCode::ZhCn => format!("由{name}铸造"),
            LocaleCode::ZhTw => format!("由{name}鑄造"),
        };
        out.push(CsdRecord {
            ids: vec![stat_id.into()],
            lang: None,
            branches: vec![CsdBranch {
                conditions: vec!["1".into()],
                template,
                units: Vec::new(),
            }],
        });
    }
    out
}

pub(crate) const HISTORIC_OVERRIDE_1: &str =
    "local_historic_jewel_override_1_conquored_notable_to_passive_hash_1";
pub(crate) const HISTORIC_OVERRIDE_2: &str =
    "local_historic_jewel_override_1_conquored_notable_to_passive_hash_2";

// Exact semantic synonym families with identical CSD wording in at least one locale in PoE2 1.0.1.2.2
#[rustfmt::skip]
const EXACT_SYNONYMS: &[(&str, &[&str])] = &[
    ("recover_%_maximum_life_on_kill", &["maximum_life_%_lost_on_kill"]),
    ("recover_%_maximum_mana_on_kill", &["maximum_mana_%_gained_on_kill"]),
    ("local_flask_recovers_instantly", &["local_flask_recovery_amount_%_to_recover_instantly"]),
    ("enemies_in_presence_are_blinded", &["enemies_in_presence_are_blinded_by_the_wendigo"]),
    ("base_armour_%_applies_to_lightning_damage", &["base_armour_applies_to_lightning_damage"]),
    ("base_enemy_critical_strike_chance_+%_against_self", &["enemy_critical_strike_chance_+%_against_self_20_times_value"]),
    ("hand_wraps_evasion_rating_and_energy_shield_+%_final", &["evasion_rating_and_energy_shield_+%_final_from_killstreak"]),
    ("life_lost_%_per_minute_nonlethal", &["life_degeneration_%_per_minute_not_in_grace"]),
    ("oracle_maximum_mana_+%_final", &["vivisection_maximum_mana_+%_final"]),
    ("berserker_damage_+%_final", &["doedre_aura_damage_+%_final", "vivisection_damage_+%_final"]),
    (HISTORIC_OVERRIDE_1, &[HISTORIC_OVERRIDE_2]),
    ("unique_body_armour_item_rarity_only_+%", &["unique_gloves_item_rarity_only_+%"]),
    (
        "display_can_take_character_start_point",
        &[
            "local_jewel_can_allocate_passives_from_str_start",
            "local_jewel_can_allocate_passives_from_dex_start",
            "local_jewel_can_allocate_passives_from_int_start",
            "local_jewel_can_allocate_passives_from_strdex_start",
            "local_jewel_can_allocate_passives_from_strint_start",
            "local_jewel_can_allocate_passives_from_dexint_start",
        ],
    ),
    ("spirit_+%", &["local_spirit_+%"]),
    ("immune_to_bleeding", &["base_cannot_gain_bleeding"]),
    ("attack_and_cast_speed_+%_during_flask_effect", &["attack_and_cast_speed_+%_while_using_flask"]),
    ("critical_strike_chance_+%_vs_marked_enemies", &["critical_strike_chance_+%_against_enemies_marked_by_you"]),
    (
        "oracle_maximum_life_+%_final",
        &[
            "monster_life_+%_final_from_rarity",
            "monster_life_+%_final_from_map",
            "maximum_life_+%_final_from_caster_weapon_runic_ward_socketable",
            "titan_maximum_life_+%_final",
            "unique_jewel_reserved_blood_maximum_life_+%_final",
            "vivisection_maximum_life_+%_final",
        ],
    ),
];

pub(crate) fn canonical_stat(id: &str) -> &str {
    EXACT_SYNONYMS
        .iter()
        .find_map(|&(key, aliases)| aliases.contains(&id).then_some(key))
        .unwrap_or(id)
}

fn pick_canonical_synonym(candidates: &[DecodeCandidate]) -> Option<DecodeCandidate> {
    let first = candidates.first().filter(|_| candidates.len() >= 2)?;
    if candidates.iter().any(|c| c.slots.len() != 1) {
        return None;
    }
    let preferred = canonical_stat(&first.stat_ids[0]);
    let mut exact = candidates.iter().filter(|c| c.stat_ids[0] == preferred);
    if candidates
        .iter()
        .all(|c| canonical_stat(&c.stat_ids[0]) == preferred)
        && let Some(hit) = exact.next()
    {
        // Identical rolls were deduplicated. A second native value is a real conflict.
        return exact.next().is_none().then(|| hit.clone());
    }
    let (stem, val, local) = (
        canonical_stem(&first.stat_ids[0]),
        first.slots[0].value,
        first.any_local,
    );
    if !candidates.iter().all(|c| {
        canonical_stem(&c.stat_ids[0]) == stem
            && c.any_local == local
            && (c.slots[0].value - val).abs() < 1e-9
    }) {
        return None;
    }
    let by = |f: fn(&str) -> bool| candidates.iter().find(|c| f(&c.stat_ids[0]));
    by(|s| s.starts_with("additional_"))
        .or_else(|| by(|s| s.starts_with("base_") && !s.ends_with("_from_equipment")))
        .or_else(|| {
            by(|id| {
                !"essence_|map_|virtual_|natures_sustenance_"
                    .split('|')
                    .any(|p| id.starts_with(p))
            })
        })
        .or(Some(first))
        .cloned()
}

fn unescape_newlines(s: &str) -> std::borrow::Cow<'_, str> {
    if s.contains("\\n") {
        std::borrow::Cow::Owned(s.replace("\\n", "\n"))
    } else {
        std::borrow::Cow::Borrowed(s)
    }
}

fn compile_csd_record(
    rec: &CsdRecord,
    local_map: &BTreeMap<&str, bool>,
    locale: LocaleCode,
    out: &mut BTreeMap<usize, Templates>,
) {
    let is_local: Vec<bool> = rec
        .ids
        .iter()
        .map(|id| local_map.get(id.as_str()).copied().unwrap_or(false))
        .collect();
    for br in &rec.branches {
        let norm_tpl = normalize_text(&br.template);
        if !norm_tpl.is_empty()
            && (br.units.is_empty() || br.units.len() == rec.ids.len())
            && let Some((literals, placeholder_indices)) = parse_template_parts(&norm_tpl)
            && placeholder_indices.iter().all(|&i| i < rec.ids.len())
        {
            let raw_normalized = unescape_newlines(&br.template);
            let raw_lines: Vec<&str> = raw_normalized.split('\n').collect();
            let physical_lines = raw_lines.len();
            let mut blank_mask = 0u32;
            let mut mask_ok = true;
            for (idx, line) in raw_lines.iter().enumerate() {
                if line.trim().is_empty() {
                    if idx < u32::BITS as usize {
                        blank_mask |= 1u32 << idx;
                    } else {
                        mask_ok = false;
                    }
                }
            }
            let non_empty_lines = raw_lines.iter().filter(|l| !l.trim().is_empty()).count();
            let tpl = CompiledTemplate {
                suffix: literals
                    .last()
                    .and_then(|s| s.as_bytes().last_chunk())
                    .copied(),
                blank_mask,
                ids: rec.ids.clone(),
                is_local: is_local.clone(),
                raw_template: br.template.clone(),
                units: br.units.clone(),
                conditions: br.conditions.clone(),
                literals,
                placeholder_indices,
            };
            if (blank_mask != 0 || !mask_ok)
                && non_empty_lines >= 2
                && non_empty_lines != physical_lines
            {
                // Exporters (PoB XML, WeGame) may strip blank lines from `\n\n` templates.
                let mut compacted = tpl.clone();
                compacted.blank_mask = 0;
                out.entry(non_empty_lines)
                    .or_default()
                    .entry(locale)
                    .or_default()
                    .push(compacted);
            }
            if mask_ok {
                out.entry(physical_lines)
                    .or_default()
                    .entry(locale)
                    .or_default()
                    .push(tpl);
            }
        }
    }
}

const JEWEL_BASES: &[(&str, &[&str])] = &[
    (
        "Metadata/Items/Jewels/JewelStr",
        &["Ruby", "红玉", "紅寶石"],
    ),
    (
        "Metadata/Items/Jewels/JewelDex",
        &["Emerald", "绿宝石", "翡翠", "綠寶石"],
    ),
    (
        "Metadata/Items/Jewels/JewelInt",
        &["Sapphire", "蓝宝石", "蓝玉", "藍寶石"],
    ),
];

pub(crate) fn named_jewel_base(label: &str) -> Option<&'static str> {
    JEWEL_BASES
        .iter()
        .find(|(_, names)| names.contains(&label))
        .map(|&(id, _)| id)
}

// Magic titles include affixes. A different or competing base makes the colour uncertain.
fn magic_jewel_base(title: &str) -> Option<&'static str> {
    let matches = |&name: &&str| {
        if name.is_ascii() {
            title
                .split_whitespace()
                .any(|word| word.eq_ignore_ascii_case(name))
        } else {
            title.contains(name)
        }
    };
    let other_bases = [
        "Diamond",
        "Timeless",
        "Ring",
        "宝钻",
        "鑽石",
        "永恒珠宝",
        "永恆珠寶",
        "戒指",
    ];
    if other_bases.iter().any(matches) {
        return None;
    }
    let mut bases = JEWEL_BASES
        .iter()
        .filter(|(_, names)| names.iter().any(matches));
    let &(id, _) = bases.next()?;
    bases.next().is_none().then_some(id)
}

/// Older web saves used the display title as entity_id. Only read an explicit
/// clipboard header, never a rare name or a modifier mentioning another jewel.
pub(crate) fn saved_jewel_base(packet: &SourcePacket) -> Option<&'static str> {
    if !packet.instance_id.0.starts_with("ui_jewel:")
        || !matches!(
            packet.domain,
            SourceDomain::Clipboard {
                slot: SlotKind::Jewel,
                ..
            }
        )
    {
        return None;
    }
    let raw = packet
        .provenance
        .raw_text
        .as_deref()
        .filter(|s| s.len() <= MAX_CLIPBOARD_BYTES)?;
    let mut header = raw
        .lines()
        .take(MAX_CLIPBOARD_LINES)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .take_while(|line| !line.starts_with("--------"));
    let mut field = || header.next()?.split_once([':', '：']);
    let (mut key, mut value) = field()?;
    if matches!(key.trim(), "Item Class" | "物品类别" | "物品種類") {
        if !matches!(value.trim(), "Jewels" | "珠宝" | "珠寶") {
            return None;
        }
        (key, value) = field()?;
    }
    if !key.trim().eq_ignore_ascii_case("Rarity")
        && !key
            .chars()
            .filter(|c| !c.is_whitespace())
            .eq("稀有度".chars())
    {
        return None;
    }
    let title = header.next()?;
    if title != packet.provenance.entity_id {
        return None;
    }
    let base = match value.trim().to_ascii_uppercase().as_str() {
        "RARE" | "UNIQUE" | "RELIC" | "稀有" | "传奇" | "傳奇" | "独特" | "獨特" | "遗物"
        | "遺物" => header.next()?,
        "MAGIC" | "魔法" => return magic_jewel_base(title),
        "NORMAL" | "普通" => title,
        _ => return None,
    };
    named_jewel_base(
        base.trim_prefix("Time-Lost ")
            .trim_prefix("失落的")
            .trim_prefix("時迭"),
    )
}

fn condition_matches(token: &str, value: f64) -> bool {
    match token {
        "#" | "" => true,
        "!0" => value != 0.,
        _ if let Some((lo, hi)) = token.split_once('|') => {
            !lo.parse::<f64>().is_ok_and(|n| value < n)
                && !hi.parse::<f64>().is_ok_and(|n| value > n)
        }
        _ => !token.parse::<f64>().is_ok_and(|n| (value - n).abs() > 1e-9),
    }
}

// A signed roll and a fixed override can render identically after stripping markup.
fn keywords(text: &str) -> impl Iterator<Item = &str> {
    text.split('[')
        .skip(1)
        .filter_map(|s| s.split_once(']').map(|(key, _)| key))
        .filter(|s| s.contains('|'))
}

/// Strips PoE2 bracket annotations like `[Attack]` or `[Armour|Physical]` -> visible label,
/// collapses whitespace, and lowercases. Terminates unclosed tags at line breaks or nested `[`
/// so malformed client templates (e.g. `zh-TW` `keystone_auto_invocation`) never swallow lines.
fn normalize_text(input: &str) -> String {
    let input = unescape_newlines(input);
    let (mut out, mut chars) = (String::with_capacity(input.len()), input.chars().peekable());
    while let Some(c) = chars.next() {
        if c == '[' {
            let mut inner = String::new();
            while let Some(&nc) = chars.peek() {
                if nc == ']' {
                    chars.next();
                    break;
                }
                if nc == '\n' || nc == '[' {
                    break;
                }
                inner.push(nc);
                chars.next();
            }
            out.push_str(inner.rsplit('|').next().unwrap_or(&inner));
        } else {
            out.push(c);
        }
    }
    out.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn parse_template_parts(tpl: &str) -> Option<(Vec<String>, Vec<usize>)> {
    let (mut literals, mut indices, mut rest) = (Vec::new(), Vec::new(), tpl);
    while let Some(open) = rest.find('{') {
        let close = rest[open + 1..].find('}')? + open + 1;
        let raw_idx = rest[open + 1..close].split(':').next()?;
        let idx: usize = if raw_idx.is_empty() {
            indices.len()
        } else {
            raw_idx.parse().ok()?
        };
        literals.push(rest[..open].to_owned());
        indices.push(idx);
        rest = &rest[close + 1..];
    }
    literals.push(rest.to_owned());
    Some((literals, indices))
}

fn match_historic_notable(
    raw_line: &str,
    trimmed: &str,
    notables: Option<&BTreeMap<String, (u32, String)>>,
) -> Option<f64> {
    let &(gid, ref passive_id) = notables?.get(trimmed)?;
    if raw_line.contains(['[', ']']) {
        let mut kw = keywords(raw_line);
        let pair = kw.next()?;
        if kw.next().is_some() {
            return None;
        }
        let (key, display) = pair.split_once('|')?;
        if key != passive_id || normalize_text(display) != trimmed {
            return None;
        }
    }
    Some(f64::from(gid))
}

fn match_template(
    tpl: &CompiledTemplate,
    raw_line: &str,
    norm: &str,
    single_line: bool,
    skills: Option<&BTreeMap<String, u16>>,
    notables: Option<&BTreeMap<String, (u32, String)>>,
) -> Option<Vec<Option<f64>>> {
    let first = tpl.literals[0].as_str();
    let is_historic = tpl
        .ids
        .iter()
        .any(|id| matches!(id.as_str(), HISTORIC_OVERRIDE_1 | HISTORIC_OVERRIDE_2));
    let mut rest = norm.strip_prefix(first).or_else(|| {
        let trimmed = first.trim_end();
        (is_historic && trimmed != first && !trimmed.is_ascii())
            .then(|| norm.strip_prefix(trimmed))
            .flatten()
    })?;
    if tpl.placeholder_indices.is_empty() {
        return rest.is_empty().then(|| vec![None; tpl.ids.len()]);
    }
    if !rest.ends_with(tpl.literals.last()?.as_str()) {
        return None;
    }
    let mut values = vec![None; tpl.ids.len()];
    for (pos, &slot_idx) in tpl.placeholder_indices.iter().enumerate() {
        let next_lit = &tpl.literals[pos + 1];
        let num_str = if next_lit.is_empty() {
            std::mem::take(&mut rest)
        } else {
            let end = rest.find(next_lit.as_str())?;
            let s = &rest[..end];
            rest = &rest[end + next_lit.len()..];
            s
        };
        let trimmed = num_str.trim();
        let parsed = if tpl.ids[slot_idx] == crate::resolve::gems::SPECIFIC_SKILL {
            f64::from(*skills?.get(trimmed)?)
        } else if matches!(
            tpl.ids[slot_idx].as_str(),
            HISTORIC_OVERRIDE_1 | HISTORIC_OVERRIDE_2
        ) {
            match_historic_notable(raw_line, trimmed, notables)?
        } else if let Ok(v) = trimmed.trim_prefix('+').parse::<f64>() {
            v
        } else if single_line
            && !trimmed.is_empty()
            && tpl.ids[slot_idx].starts_with("headhunter_corruption_mod_index_X_into_random_")
        {
            1.0
        } else {
            return None;
        };
        let [scale, offset] = tpl.units.get(slot_idx).copied().unwrap_or([1., 0.]);
        // Native scaled stats are integers. The client can show 37 per minute as 0.62/s.
        let native = parsed * scale + offset;
        let native = if scale.abs() > 1. {
            native.round()
        } else {
            native
        };
        if !native.is_finite()
            || scale == 0.
            || (scale < 0. && num_str.trim().starts_with('+'))
            || values[slot_idx].is_some_and(|prev| prev != native)
            || tpl
                .conditions
                .get(slot_idx)
                .is_some_and(|c| !condition_matches(c, native))
        {
            return None;
        }
        values[slot_idx] = Some(native);
    }
    rest.is_empty().then_some(values)
}
