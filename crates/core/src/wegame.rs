//! Lean, pure-Rust WeGame PoE2 share JSON importer (`format: "wegame", version: 1`).
//!
//! Zero networking, zero Python, zero Chinese->English re-serialization: decodes
//! `zh-CN` item/jewel lines directly through [`ClipboardDecoder`] + [`LocalePack`]
//! and resolves bases, gems, passives, and `PassiveJewel_<n>` sockets from [`GamePack`].

use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;
use serde_json::Value;

use crate::build_code::{ImportSummary, ImportedBuild, is_redundant_local_header_stat};
use crate::calc::BuildSpec;
use crate::clipboard::{ClipboardDecoder, LineDecode};
use crate::locale::LocalePack;
use crate::pack::{BaseItemRecord, GamePack, PassiveNodeRecord};
use crate::resolve::{UnsupLog, global_slot, has_ci};
use crate::rules::{ConditionKey, ScenarioVar, UnsupportedEntry};
use crate::types::{
    LocaleCode, Provenance, SlotKind, SourceDomain, SourceInstanceId, SourcePacket, StatSlot,
};

pub const MAX_WEGAME_BYTES: usize = 4 * 1024 * 1024;

#[derive(Deserialize)]
struct WeGameShare {
    format: String,
    version: u32,
    role: WeGameRole,
    #[serde(default)]
    equipments: Vec<Value>,
    #[serde(default)]
    talent_tree: WeGameTree,
    #[serde(default)]
    jewel_data: Value,
    #[serde(default)]
    skills: Vec<Value>,
}

#[derive(Deserialize)]
struct WeGameRole {
    level: u32,
    #[serde(default)]
    class_name: String,
}

#[derive(Default, Deserialize)]
struct WeGameTree {
    #[serde(default)]
    hashes: Vec<u32>,
    #[serde(default)]
    skill_overrides: BTreeMap<String, Value>,
    #[serde(default)]
    specialisations: BTreeMap<String, Vec<u32>>,
}

/// Maps a WeGame `role.class_name` (ascendancy or base class, EN or zh-CN) to `(class, ascendancy)`.
fn resolve_class_and_ascendancy(raw: &str, zh_cn: Option<&LocalePack>) -> (String, String) {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return ("Warrior".into(), String::new());
    }
    const ASC_TO_CLASS: &[(&str, &str)] = &[
        ("Titan", "Warrior"),
        ("Warbringer", "Warrior"),
        ("Smith of Kitava", "Warrior"),
        ("Deadeye", "Ranger"),
        ("Pathfinder", "Ranger"),
        ("Infernalist", "Witch"),
        ("Blood Mage", "Witch"),
        ("Lich", "Witch"),
        ("Abyssal Lich", "Witch"),
        ("Stormweaver", "Sorceress"),
        ("Chronomancer", "Sorceress"),
        ("Disciple of Varashta", "Sorceress"),
        ("Witchhunter", "Mercenary"),
        ("Gemling Legionnaire", "Mercenary"),
        ("Tactician", "Mercenary"),
        ("Invoker", "Monk"),
        ("Acolyte of Chayula", "Monk"),
        ("Martial Artist", "Monk"),
        ("Amazon", "Huntress"),
        ("Ritualist", "Huntress"),
        ("Oracle", "Druid"),
        ("Shaman", "Druid"),
        ("Knight", "Duelist"),
        ("Master at Arms", "Duelist"),
        ("Infiltrator", "Shadow"),
    ];
    const BASE_CLASSES: &[(&str, &str)] = &[
        ("Warrior", "战士"),
        ("Ranger", "游侠"),
        ("Witch", "女巫"),
        ("Sorceress", "魔巫"),
        ("Mercenary", "佣兵"),
        ("Monk", "行者"),
        ("Huntress", "女猎手"),
        ("Druid", "德鲁伊"),
        ("Duelist", "决斗者"),
        ("Shadow", "暗影"),
    ];
    for &(en, zh) in BASE_CLASSES {
        if trimmed.eq_ignore_ascii_case(en) || trimmed == zh {
            return (en.into(), String::new());
        }
    }
    for &(asc, cls) in ASC_TO_CLASS {
        if trimmed.eq_ignore_ascii_case(asc) {
            return (cls.into(), asc.into());
        }
    }
    if let Some(lp) = zh_cn
        && let Some((id, _)) = lp
            .ascendancies
            .iter()
            .find(|(_, name)| name.as_str() == trimmed)
    {
        for &(asc, cls) in ASC_TO_CLASS {
            if id.eq_ignore_ascii_case(asc) {
                return (cls.into(), asc.into());
            }
        }
        return (infer_class_from_asc_id(id).into(), id.clone());
    }
    (trimmed.into(), String::new())
}

pub(crate) fn infer_class_from_asc_id(id: &str) -> &'static str {
    let prefix = id
        .split(|c: char| c.is_ascii_digit())
        .next()
        .unwrap_or_default();
    crate::build_document::CLASSES
        .iter()
        .copied()
        .find(|&c| c != "Marauder" && prefix.eq_ignore_ascii_case(c))
        .unwrap_or("Warrior")
}

/// Strips PoE2 bracket annotations (`[Key|Display]` -> `Display`, `[Display]` -> `Display`)
/// and inline tag wrappers (`<underline>{Text}` -> `Text`), trimming whitespace.
pub(crate) fn clean_wegame_text(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '[' => {
                let mut inner = String::new();
                let mut closed = false;
                for ch in chars.by_ref() {
                    if ch == ']' {
                        closed = true;
                        break;
                    }
                    inner.push(ch);
                }
                if closed {
                    if let Some((_, vis)) = inner.rsplit_once('|') {
                        out.push_str(vis);
                    } else {
                        out.push_str(&inner);
                    }
                } else {
                    out.push('[');
                    out.push_str(&inner);
                }
            }
            '<' => {
                let mut tag = String::new();
                let mut closed = false;
                for ch in chars.by_ref() {
                    if ch == '>' {
                        closed = true;
                        break;
                    }
                    tag.push(ch);
                }
                if closed && chars.peek() == Some(&'{') {
                    chars.next();
                    for ch in chars.by_ref() {
                        if ch == '}' {
                            break;
                        }
                        out.push(ch);
                    }
                } else if !closed {
                    out.push('<');
                    out.push_str(&tag);
                }
            }
            '\r' => {}
            '\u{3000}' | '\u{00a0}' => out.push(' '),
            _ => out.push(c),
        }
    }
    out.trim().to_owned()
}

fn str_field<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or("")
}

fn leading_f64(raw: &str) -> Option<f64> {
    let s = raw.trim().trim_start_matches('+');
    let end = s
        .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))
        .unwrap_or(s.len());
    let num = &s[..end];
    (!num.is_empty()).then(|| num.parse::<f64>().ok()).flatten()
}

fn prop_num(item: &Value, prop_type: u64) -> Option<f64> {
    item.get("properties")?.as_array()?.iter().find_map(|p| {
        (p.get("type").and_then(Value::as_u64) == Some(prop_type))
            .then(|| {
                p.get("values")?
                    .as_array()?
                    .first()?
                    .as_array()?
                    .first()?
                    .as_str()
                    .and_then(leading_f64)
            })
            .flatten()
    })
}

fn support_granted_level_bonus(item: &Value) -> u16 {
    let Some(props) = item.get("properties").and_then(Value::as_array) else {
        return 0;
    };
    for p in props {
        let name = clean_wegame_text(str_field(p, "name"));
        if name.contains("由辅助宝石增加") || name.to_ascii_lowercase().contains("from support")
        {
            if let Some(n) = p
                .get("values")
                .and_then(Value::as_array)
                .and_then(|vs| vs.first())
                .and_then(Value::as_array)
                .and_then(|v| v.first())
                .and_then(Value::as_str)
                .and_then(leading_f64)
            {
                return n.clamp(0.0, 20.0) as u16;
            }
            if let Some(n) = name
                .split(|c: char| !c.is_ascii_digit())
                .find_map(|tok| tok.parse::<u16>().ok())
            {
                return n.min(20);
            }
        }
    }
    0
}

struct LookupIndex<'a> {
    pack: &'a GamePack,
    decoder: &'a ClipboardDecoder,
    zh_base_ids: BTreeMap<&'a str, Vec<&'a str>>,
    zh_skill_ids: BTreeMap<&'a str, Vec<&'a str>>,
    zh_passive_gid: BTreeMap<&'a str, u32>,
    passive_by_id: BTreeMap<&'a str, &'a PassiveNodeRecord>,
    gem_effect_by_key: BTreeMap<&'a str, &'a str>,
    jewel_slot_gid: BTreeMap<u32, u32>,
}

impl<'a> LookupIndex<'a> {
    fn build(
        pack: &'a GamePack,
        zh_cn: Option<&'a LocalePack>,
        decoder: &'a ClipboardDecoder,
    ) -> Self {
        let passive_by_id: BTreeMap<&str, &PassiveNodeRecord> =
            pack.passives.iter().map(|p| (p.id.as_str(), p)).collect();
        let gem_effect_by_key: BTreeMap<&str, &str> = pack
            .gem_effects
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        let jewel_slot_gid: BTreeMap<u32, u32> = pack.jewel_slots.iter().copied().collect();
        let (mut zh_base_ids, mut zh_skill_ids, mut zh_passive_gid) = (
            BTreeMap::<&str, Vec<&str>>::new(),
            BTreeMap::<&str, Vec<&str>>::new(),
            BTreeMap::<&str, u32>::new(),
        );
        if let Some(lp) = zh_cn {
            for (id, name) in &lp.base_items {
                zh_base_ids
                    .entry(name.as_str())
                    .or_default()
                    .push(id.as_str());
            }
            for (id, name) in &lp.active_skills {
                zh_skill_ids
                    .entry(name.as_str())
                    .or_default()
                    .push(id.as_str());
            }
            for (pid, name) in &lp.passives {
                if let Some(p) = passive_by_id.get(pid.as_str()) {
                    zh_passive_gid.entry(name.as_str()).or_insert(p.graph_id);
                }
            }
        }
        Self {
            pack,
            decoder,
            zh_base_ids,
            zh_skill_ids,
            zh_passive_gid,
            passive_by_id,
            gem_effect_by_key,
            jewel_slot_gid,
        }
    }

    fn resolve_base(&self, raw_name: &str, slot_pat: &str) -> Option<&'a BaseItemRecord> {
        let clean = clean_wegame_text(raw_name);
        if let Some(ids) = self.zh_base_ids.get(clean.as_str()) {
            let pick = ids
                .iter()
                .filter_map(|id| self.pack.base_item(id))
                .find(|b| slot_pat.is_empty() || b.id.contains(slot_pat))
                .or_else(|| ids.iter().find_map(|id| self.pack.base_item(id)));
            if pick.is_some() {
                return pick;
            }
        }
        self.pack
            .base_items
            .iter()
            .find(|b| {
                b.name.eq_ignore_ascii_case(&clean)
                    && (slot_pat.is_empty() || b.id.contains(slot_pat))
            })
            .or_else(|| {
                self.pack
                    .base_items
                    .iter()
                    .find(|b| b.name.eq_ignore_ascii_case(&clean))
            })
    }

    fn resolve_skill(&self, raw_name: &str, want_support: bool) -> Option<String> {
        let clean = clean_wegame_text(raw_name);
        if clean.is_empty() {
            return None;
        }
        if !want_support {
            if clean.starts_with("伙伴：") || clean.starts_with("伙伴:") {
                return self.find_effect_matching("SummonBeastPlayer", false);
            }
            if clean.starts_with("灵体：")
                || clean.starts_with("灵体:")
                || clean.starts_with("灵魂水晶：")
                || clean.starts_with("灵魂水晶:")
            {
                return self.find_effect_matching("SummonSpectrePlayer", false);
            }
        }
        let mut cands: Vec<&str> = Vec::new();
        if let Some(bids) = self.zh_base_ids.get(clean.as_str()) {
            for bid in bids {
                if let Some(&eff) = self.gem_effect_by_key.get(bid) {
                    cands.push(eff);
                }
            }
        }
        if let Some(aids) = self.zh_skill_ids.get(clean.as_str()) {
            for aid in aids {
                if let Some(&eff) = self.gem_effect_by_key.get(aid) {
                    cands.push(eff);
                }
            }
        }
        // Fallback: English base_items match -> gem_effect_by_key or direct effect_id.
        if cands.is_empty() {
            for b in &self.pack.base_items {
                if b.name.eq_ignore_ascii_case(&clean)
                    && let Some(&eff) = self.gem_effect_by_key.get(b.id.as_str())
                {
                    cands.push(eff);
                }
            }
        }
        let mut best: Option<(u32, &str)> = None;
        for eff in cands {
            let Some(ss) = self.pack.primary_skill_set(eff) else {
                continue;
            };
            if ss.is_support != want_support {
                continue;
            }
            let score = (u32::from(!eff.starts_with("Unique")) << 20)
                | (u32::from(
                    eff.ends_with("Player")
                        || eff.ends_with("PlayerTwo")
                        || eff.ends_with("PlayerThree"),
                ) << 19)
                | (u32::from(!eff.starts_with("Monster")) << 18)
                | (1024u32.saturating_sub(eff.len() as u32));
            if best.is_none_or(|(prev, _)| score > prev) {
                best = Some((score, eff));
            }
        }
        best.map(|(_, e)| e.to_owned())
            .or_else(|| self.find_effect_matching(&clean, want_support))
    }

    fn find_effect_matching(&self, id: &str, want_support: bool) -> Option<String> {
        self.pack
            .primary_skill_set(id)
            .filter(|ss| ss.is_support == want_support)
            .map(|ss| ss.effect_id.clone())
    }

    fn resolve_passive_by_name(&self, name: &str) -> Option<u32> {
        let clean = clean_wegame_text(name);
        self.zh_passive_gid
            .get(clean.as_str())
            .copied()
            .or_else(|| {
                self.pack
                    .passives
                    .iter()
                    .find(|p| p.name.eq_ignore_ascii_case(&clean))
                    .map(|p| p.graph_id)
            })
    }

    fn decode_mod_lines(
        &self,
        lines: &[String],
        ctx: (SlotKind, &str, bool, [f64; 4], f64),
        out: (
            &mut Vec<SourcePacket>,
            &mut Vec<u32>,
            &mut Vec<UnsupportedEntry>,
        ),
        counts: (&mut usize, &mut usize),
    ) -> Result<(), String> {
        let (slot, inst_prefix, bonded, hdr_def, hdr_spirit) = ctx;
        let (out_packets, out_anoints, unsup) = out;
        let (decoded_cnt, unmatched_cnt) = counts;
        let mut to_decode = Vec::new();
        for raw in lines {
            if raw.contains('\n') {
                let joined = clean_wegame_text(&raw.replace('\n', " "));
                let loc = if joined.is_ascii() {
                    LocaleCode::En
                } else {
                    LocaleCode::ZhCn
                };
                if !joined.is_empty()
                    && let Ok(res) = self.decoder.decode_block(&joined, loc, slot)
                    && res.len() == 1
                    && matches!(res[0], LineDecode::Resolved(_))
                {
                    to_decode.push(joined);
                    continue;
                }
            }
            for sub in raw.split('\n') {
                let mut line = clean_wegame_text(sub);
                if line.is_empty() {
                    continue;
                }
                if let Some(rest) = line
                    .strip_prefix("羁绊：")
                    .or_else(|| line.strip_prefix("羁绊:"))
                    .or_else(|| line.strip_prefix("Bonded:"))
                {
                    if !bonded {
                        continue;
                    }
                    line = rest.trim().to_owned();
                }
                if line.starts_with("获得技能")
                    || line.starts_with("Grants Skill:")
                    || line.starts_with("使用条件：")
                    || line == "插槽绑定"
                    || line.eq_ignore_ascii_case("Socket Bound")
                    || line.contains("半径内的天赋可以在未连接")
                {
                    continue;
                }
                if let Some(notable) = line
                    .strip_prefix("配置 ")
                    .or_else(|| line.strip_prefix("配置"))
                    .filter(|s| {
                        !s.is_empty()
                            && !s.starts_with("珠宝插槽")
                            && !s.chars().next().is_some_and(|c| c.is_ascii_digit())
                    })
                    .or_else(|| line.strip_prefix("Allocates "))
                    && let Some(gid) = self.resolve_passive_by_name(notable.trim())
                {
                    out_anoints.push(gid);
                    continue;
                }
                // Unique jewels like Flesh Crucible / Megalomaniac grant a keystone/notable by bare name.
                if matches!(slot, SlotKind::Jewel)
                    && let Some(gid) = self.resolve_passive_by_name(&line)
                {
                    out_anoints.push(gid);
                    continue;
                }
                to_decode.push(line);
            }
        }
        if to_decode.is_empty() {
            return Ok(());
        }
        let block = to_decode.join("\n");
        let locale = if block.is_ascii() {
            LocaleCode::En
        } else {
            LocaleCode::ZhCn
        };
        let mut results = self.decoder.decode_block(&block, locale, slot)?;
        // Retry any ASCII-only unmatched lines in English when mixed with Chinese lines.
        if locale == LocaleCode::ZhCn {
            for (idx, res) in results.iter_mut().enumerate() {
                if matches!(res, LineDecode::Unmatched { .. })
                    && let Some(orig) = to_decode.get(idx)
                    && orig.is_ascii()
                    && let Ok(mut en) = self.decoder.decode_block(orig, LocaleCode::En, slot)
                    && let Some(first) = en.pop()
                    && matches!(first, LineDecode::Resolved(_))
                {
                    *res = first;
                }
            }
        }
        let mut local_slots: Vec<StatSlot> = Vec::new();
        let mut global_slots: Vec<StatSlot> = Vec::new();
        for res in results {
            match res {
                LineDecode::Resolved(c) => {
                    for s in c.slots {
                        if is_redundant_local_header_stat(&s.stat_id, hdr_def, hdr_spirit) {
                            continue;
                        }
                        if s.is_local {
                            local_slots.push(s);
                        } else {
                            global_slots.push(s);
                        }
                    }
                }
                LineDecode::Ambiguous { raw_line, .. } => {
                    *unmatched_cnt += 1;
                    unsup.log0(
                        format!("{inst_prefix}:amb:{unmatched_cnt}"),
                        raw_line,
                        "ambiguous_item_line",
                    );
                }
                LineDecode::Unmatched { raw_line } => {
                    *unmatched_cnt += 1;
                    unsup.log0(
                        format!("{inst_prefix}:unm:{unmatched_cnt}"),
                        raw_line,
                        "unmatched_item_line",
                    );
                }
            }
        }
        if !local_slots.is_empty() {
            *decoded_cnt += 1;
            out_packets.push(SourcePacket {
                instance_id: SourceInstanceId(format!("{inst_prefix}:local")),
                domain: SourceDomain::Item {
                    slot,
                    is_local_section: true,
                },
                slots: local_slots,
                provenance: Provenance::default(),
            });
        }
        if !global_slots.is_empty() {
            *decoded_cnt += 1;
            out_packets.push(SourcePacket {
                instance_id: SourceInstanceId(format!("{inst_prefix}:global")),
                domain: SourceDomain::Item {
                    slot,
                    is_local_section: false,
                },
                slots: global_slots,
                provenance: Provenance::default(),
            });
        }
        Ok(())
    }
}

fn collect_item_mod_strings(item: &Value) -> Vec<String> {
    const FIELDS: &[&str] = &[
        "implicitMods",
        "enchantMods",
        "runeMods",
        "fracturedMods",
        "desecratedMods",
        "mutatedMods",
        "explicitMods",
        "craftedMods",
    ];
    let mut out = Vec::new();
    for &f in FIELDS {
        if let Some(arr) = item.get(f).and_then(Value::as_array) {
            for v in arr {
                if let Some(s) = v
                    .as_str()
                    .or_else(|| v.get("description").and_then(Value::as_str))
                {
                    out.push(s.to_owned());
                }
            }
        }
    }
    out
}

fn collect_granted_skill_levels(equipments: &[Value]) -> BTreeMap<String, u16> {
    let mut out = BTreeMap::new();
    for item in equipments {
        let Some(gs) = item.get("grantedSkills").and_then(Value::as_array) else {
            continue;
        };
        for entry in gs {
            let Some(vals) = entry.get("values").and_then(Value::as_array) else {
                continue;
            };
            for pair in vals {
                let Some(text) = pair
                    .as_array()
                    .and_then(|a| a.first())
                    .and_then(Value::as_str)
                else {
                    continue;
                };
                let clean = clean_wegame_text(text);
                let rest = clean
                    .strip_prefix("等级")
                    .or_else(|| clean.strip_prefix("Level"))
                    .map(str::trim);
                if let Some(r) = rest
                    && let Some((num_s, name_s)) = r.split_once(char::is_whitespace)
                    && let Ok(lv) = num_s.parse::<u16>()
                {
                    let name = name_s.trim();
                    if !name.is_empty() && (1..=40).contains(&lv) {
                        out.entry(name.to_owned()).or_insert(lv);
                    }
                }
            }
        }
    }
    out
}

fn classify_slot(inv: &str, active_ws: u8) -> Option<(SlotKind, &'static str)> {
    match inv {
        "Weapon" if active_ws == 1 => Some((SlotKind::WeaponMain, "/Weapons/")),
        "Offhand" if active_ws == 1 => Some((SlotKind::WeaponOff, "")),
        "Weapon2" if active_ws == 2 => Some((SlotKind::WeaponMain, "/Weapons/")),
        "Offhand2" if active_ws == 2 => Some((SlotKind::WeaponOff, "")),
        "Weapon3" if active_ws == 3 => Some((SlotKind::WeaponMain, "/Weapons/")),
        "Offhand3" if active_ws == 3 => Some((SlotKind::WeaponOff, "")),
        "Helm" => Some((SlotKind::Armour, "/Helmets/")),
        "BodyArmour" => Some((SlotKind::Armour, "/BodyArmours/")),
        "Gloves" => Some((SlotKind::Armour, "/Gloves/")),
        "Boots" => Some((SlotKind::Armour, "/Boots/")),
        "Amulet" => Some((SlotKind::Jewellery, "/Amulets/")),
        "Ring" | "Ring2" | "Ring3" => Some((SlotKind::Jewellery, "/Rings/")),
        "Belt" => Some((SlotKind::Jewellery, "/Belts/")),
        "Flask" => Some((SlotKind::Flask, "/Flasks/")),
        "Chakra" => Some((SlotKind::Jewellery, "")),
        _ => None,
    }
}

fn pick_active_weapon_set(equipments: &[Value]) -> u8 {
    let has = |names: &[&str]| {
        equipments
            .iter()
            .any(|it| names.contains(&str_field(it, "inventoryId")))
    };
    if has(&["Weapon", "Offhand"]) {
        1
    } else if has(&["Weapon2", "Offhand2"]) {
        2
    } else if has(&["Weapon3", "Offhand3"]) {
        3
    } else {
        1
    }
}

fn is_buff_or_curse(pack: &GamePack, effect_id: &str) -> bool {
    let Some(ss) = pack.primary_skill_set(effect_id) else {
        return false;
    };
    let t = |k| has_ci(&ss.skill_types, k);
    t("Herald")
        || t("AppliesCurse")
        || t("Banner")
        || (t("Aura") && !ss.implicit_stats.iter().any(|x| x == "curse_apply_as_aura"))
        || (t("Buff") && t("Persistent") && !t("CreatesMinion") && !t("Meta"))
}

/// Imports a WeGame share JSON bundle (`{ "format": "wegame", "version": 1, ... }`)
/// directly into a live [`ImportedBuild`] (`BuildSpec` + `ImportSummary`).
pub fn import_wegame_json(
    raw_json: &str,
    pack: &GamePack,
    zh_cn: Option<&LocalePack>,
    decoder: &ClipboardDecoder,
) -> Result<ImportedBuild, String> {
    (raw_json.len() <= MAX_WEGAME_BYTES)
        .ok_or_else(|| format!("wegame payload exceeds {MAX_WEGAME_BYTES} bytes"))?;
    let share: WeGameShare =
        serde_json::from_str(raw_json).map_err(|e| format!("invalid wegame json: {e}"))?;
    (share.format == "wegame").ok_or_else(|| format!("unexpected format '{}'", share.format))?;
    (share.version == 1).ok_or_else(|| format!("unsupported wegame version {}", share.version))?;

    let idx = LookupIndex::build(pack, zh_cn, decoder);
    let (class_name, ascendancy_name) = resolve_class_and_ascendancy(&share.role.class_name, zh_cn);
    let level = share.role.level.clamp(1, 100) as u8;
    let active_ws = pick_active_weapon_set(&share.equipments);

    let mut build = BuildSpec {
        level,
        class_name: class_name.clone(),
        ..Default::default()
    };
    build.scenario.apply_crit_average = true;
    build.scenario.base_resistance_penalty = -60.0;
    build.scenario.enemy_level = Some(82);
    build.scenario.enemy_resists = [0.0, 50.0, 50.0, 50.0, 0.0];
    build
        .scenario
        .conditions
        .insert(ConditionKey::EnemyRareOrUnique);
    if active_ws == 1 {
        build.scenario.conditions.insert(ConditionKey::WeaponSetOne);
    } else if active_ws == 2 {
        build.scenario.conditions.insert(ConditionKey::WeaponSetTwo);
    }

    // 1. Passive tree: hashes + active weapon-set specialisation + skill_overrides.
    let mut alloc_set: BTreeSet<u32> = share.talent_tree.hashes.iter().copied().collect();
    let spec_key = format!("set{active_ws}");
    if let Some(ws_nodes) = share.talent_tree.specialisations.get(&spec_key) {
        alloc_set.extend(ws_nodes.iter().copied());
    }
    build.allocated_passives = alloc_set.into_iter().collect();

    let (mut decoded_cnt, mut unmatched_cnt) = (0usize, 0usize);
    for (gid_str, ov) in &share.talent_tree.skill_overrides {
        let Ok(gid) = gid_str.parse::<u32>() else {
            continue;
        };
        let Some(obj) = ov.as_object() else {
            continue;
        };
        let ov_name = clean_wegame_text(obj.get("name").and_then(Value::as_str).unwrap_or(""));
        let attr_choice = match ov_name.as_str() {
            "力量" | "Strength" => Some("str"),
            "敏捷" | "Dexterity" => Some("dex"),
            "智慧" | "Intelligence" => Some("int"),
            "全局防御" | "Global Defences" => Some("defences"),
            "伤害" | "Damage" => Some("damage"),
            "消耗效能" | "Cost Efficiency" => Some("cost_efficiency"),
            _ => None,
        };
        if let Some(c) = attr_choice {
            build.passive_attribute_choices.push((gid, c.to_owned()));
            continue;
        }
        let ov_id = obj.get("id").and_then(Value::as_str).unwrap_or("");
        if !ov_id.is_empty()
            && let Some(target) = idx.passive_by_id.get(ov_id)
        {
            build.passive_variant_overrides.push((gid, target.graph_id));
            continue;
        }
        if let Some(stats) = obj.get("stats").and_then(Value::as_array) {
            let lines: Vec<String> = stats
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect();
            let mut dummy_anoints = Vec::new();
            idx.decode_mod_lines(
                &lines,
                (
                    SlotKind::Jewellery,
                    &format!("wg_override:{gid}"),
                    false,
                    [0.0; 4],
                    0.0,
                ),
                (
                    &mut build.packets,
                    &mut dummy_anoints,
                    &mut build.import_unsupported,
                ),
                (&mut decoded_cnt, &mut unmatched_cnt),
            )?;
        }
    }

    let enable_bonded = ascendancy_name.eq_ignore_ascii_case("Shaman")
        || build.allocated_passives.iter().any(|&g| {
            pack.passive(g)
                .is_some_and(|p| p.id.to_ascii_lowercase().contains("bonded"))
        });

    // 2. Equipments: bases, rolled defences/quality/spirit, runes, anoints, embedded gear jewels.
    let granted_levels = collect_granted_skill_levels(&share.equipments);
    let (mut total_runes, mut corrupted_items) = (0usize, 0usize);
    for (i, item) in share.equipments.iter().enumerate() {
        let inv = str_field(item, "inventoryId");
        let Some((mut slot, pat)) = classify_slot(inv, active_ws) else {
            continue;
        };
        let raw_base = str_field(item, "baseType");
        let fallback_type = str_field(item, "typeLine");
        let base_name = if raw_base.is_empty() {
            fallback_type
        } else {
            raw_base
        };
        let br = idx.resolve_base(base_name, pat);
        if slot == SlotKind::Flask && br.is_some_and(|b| b.id.contains("Charm")) {
            slot = SlotKind::Charm;
        }
        let mut dslot = slot;
        let def = [
            prop_num(item, 16).unwrap_or(0.0),
            prop_num(item, 17).unwrap_or(0.0),
            prop_num(item, 18).unwrap_or(0.0),
            prop_num(item, 15).unwrap_or(0.0),
        ];
        let spirit = prop_num(item, 25).unwrap_or(0.0);
        if let Some(b) = br {
            if slot == SlotKind::WeaponOff {
                dslot = [
                    ("/Quivers/", SlotKind::Quiver),
                    ("/Shields/", SlotKind::Shield),
                    ("/Foci/", SlotKind::Armour),
                    ("/Focii/", SlotKind::Armour),
                    ("/Sceptres/", SlotKind::Jewellery),
                ]
                .into_iter()
                .find_map(|(k, s)| b.id.contains(k).then_some(s))
                .unwrap_or(slot);
            }
            if inv != "Chakra" {
                build.equipped_bases.push((slot, b.id.clone()));
                if def.iter().sum::<f64>() > 0.0 {
                    build.item_armour_overrides.push((slot, b.id.clone(), def));
                }
                if spirit > 0.0 {
                    build.packets.push(SourcePacket {
                        instance_id: SourceInstanceId(format!("wg_spirit:{i}:{inv}")),
                        domain: SourceDomain::Item {
                            slot: dslot,
                            is_local_section: false,
                        },
                        slots: vec![global_slot("base_spirit", spirit)],
                        provenance: Provenance::default(),
                    });
                }
            }
        } else if inv != "Chakra" {
            build.import_unsupported.log0(
                format!("wg_base:{i}:{inv}"),
                clean_wegame_text(base_name),
                "unknown_base_item",
            );
        }
        if item
            .get("corrupted")
            .and_then(Value::as_bool)
            .unwrap_or(false)
            && !matches!(slot, SlotKind::Flask | SlotKind::Charm)
        {
            corrupted_items += 1;
        }
        if let Some(q) = prop_num(item, 6)
            && q > 0.0
            && matches!(slot, SlotKind::WeaponMain | SlotKind::WeaponOff)
        {
            build.weapon_quality[usize::from(slot == SlotKind::WeaponOff)] = q;
        }
        if let Some(subs) = item.get("socketedItems").and_then(Value::as_array) {
            for (si, sub) in subs.iter().enumerate() {
                let frame = sub.get("frameType").and_then(Value::as_u64).unwrap_or(0);
                let is_gem = frame == 4 || str_field(sub, "frameTypeId") == "Gem";
                if is_gem {
                    continue;
                }
                let sub_base = str_field(sub, "baseType");
                if idx
                    .resolve_base(sub_base, "/Jewels/")
                    .is_some_and(|b| b.id.contains("/Jewels/"))
                {
                    let jmods = collect_item_mod_strings(sub);
                    let mut janoints = Vec::new();
                    idx.decode_mod_lines(
                        &jmods,
                        (
                            SlotKind::Jewel,
                            &format!("wg_gear_jewel:{i}:{si}"),
                            enable_bonded,
                            [0.0; 4],
                            0.0,
                        ),
                        (
                            &mut build.packets,
                            &mut janoints,
                            &mut build.import_unsupported,
                        ),
                        (&mut decoded_cnt, &mut unmatched_cnt),
                    )?;
                    build.allocated_passives.extend(janoints);
                } else if !matches!(slot, SlotKind::Flask | SlotKind::Charm) {
                    total_runes += 1;
                }
            }
        }
        let mods = collect_item_mod_strings(item);
        let mut item_anoints = Vec::new();
        let start = build.packets.len();
        idx.decode_mod_lines(
            &mods,
            (
                dslot,
                &format!("wg_item:{i}:{inv}"),
                enable_bonded,
                def,
                spirit,
            ),
            (
                &mut build.packets,
                &mut item_anoints,
                &mut build.import_unsupported,
            ),
            (&mut decoded_cnt, &mut unmatched_cnt),
        )?;
        if matches!(slot, SlotKind::Flask | SlotKind::Charm)
            && let Some(base) = br
        {
            crate::resolve::attach_flask(
                &mut build.flask_quality,
                &mut build.packets[start..],
                &base.id,
                prop_num(item, 6).unwrap_or_default() as u16,
                item["x"]
                    .as_u64()
                    .filter(|x| slot == SlotKind::Charm && (2..=7).contains(x))
                    .map(|x| {
                        (
                            (x - 1) as u8,
                            item["frameType"].as_u64().map(|n| matches!(n, 3 | 9)),
                        )
                    }),
            );
        }
        build.allocated_passives.extend(item_anoints);
    }
    if total_runes > 0 {
        build
            .scenario
            .vars
            .insert(ScenarioVar::SocketedRunes, total_runes as f64);
    }
    if corrupted_items > 0 {
        build
            .scenario
            .vars
            .insert(ScenarioVar::CorruptedItems, corrupted_items as f64);
    }

    // 3. Tree jewels (`GetJewels` `jewel_data` string or array).
    let jewel_arr: Vec<Value> = match &share.jewel_data {
        Value::String(s) if !s.trim().is_empty() => {
            serde_json::from_str(s).map_err(|e| format!("invalid wegame jewel_data: {e}"))?
        }
        Value::Array(a) => a.clone(),
        _ => Vec::new(),
    };
    let (mut jewel_map, mut jewel_anoints) = (
        BTreeMap::<u32, Vec<SourcePacket>>::new(),
        BTreeMap::<u32, Vec<u32>>::new(),
    );
    for (ji, entry) in jewel_arr.iter().enumerate() {
        let sock_id = str_field(entry, "socket_id");
        let slot_idx = sock_id
            .strip_prefix("PassiveJewel_")
            .and_then(|n| n.parse::<u32>().ok());
        let Some(gid) = slot_idx.and_then(|n| idx.jewel_slot_gid.get(&n).copied()) else {
            build.import_unsupported.log0(
                format!("wg_jewel_slot:{ji}"),
                sock_id,
                "unknown_jewel_socket",
            );
            continue;
        };
        let Some(jewel) = entry.get("jewel") else {
            continue;
        };
        let mut lines = Vec::new();
        if let Some(mds) = jewel.get("mod_descriptions").and_then(Value::as_array) {
            for md in mds {
                if let Some(vals) = md.get("values").and_then(Value::as_array) {
                    for v in vals {
                        if let Some(s) = v.as_str() {
                            lines.push(s.to_owned());
                        }
                    }
                }
            }
        } else {
            lines = collect_item_mod_strings(jewel);
        }
        let mut pkts = Vec::new();
        let mut anoints = Vec::new();
        idx.decode_mod_lines(
            &lines,
            (
                SlotKind::Jewel,
                &format!("wg_tree_jewel:{gid}"),
                enable_bonded,
                [0.0; 4],
                0.0,
            ),
            (&mut pkts, &mut anoints, &mut build.import_unsupported),
            (&mut decoded_cnt, &mut unmatched_cnt),
        )?;
        if !pkts.is_empty() {
            jewel_map.entry(gid).or_default().extend(pkts);
        }
        if !anoints.is_empty() {
            jewel_anoints.entry(gid).or_default().extend(anoints);
        }
    }
    build.socketed_jewels = jewel_map.into_iter().collect();
    build.socketed_jewel_anoints = jewel_anoints.into_iter().collect();

    // 4. Skills: resolve active gems, embedded meta skills, buffs/curses, supports, and default main skill.
    struct ParsedGroup {
        main_eff: String,
        level: u16,
        quality: u16,
        supports: Vec<(String, u16)>,
        is_buff_curse: bool,
        is_meta: bool,
        deals_damage: bool,
    }
    let mut groups: Vec<ParsedGroup> = Vec::new();
    let mut seen_buffs: BTreeSet<String> = BTreeSet::new();
    for (si, sk) in share.skills.iter().enumerate() {
        let raw_name = {
            let b = str_field(sk, "baseType");
            if b.is_empty() {
                str_field(sk, "typeLine")
            } else {
                b
            }
        };
        let clean_name = clean_wegame_text(raw_name);
        let raw_lv = prop_num(sk, 5).map(|v| v.clamp(1.0, 40.0) as u16);
        let lv = match raw_lv {
            Some(v) if v > 1 => v,
            other => granted_levels
                .get(&clean_name)
                .copied()
                .or(other)
                .unwrap_or(20),
        }
        .saturating_sub(support_granted_level_bonus(sk))
        .max(1);
        let qual = prop_num(sk, 6)
            .map(|v| v.clamp(0.0, 30.0) as u16)
            .unwrap_or(0);
        let Some(main_eff) = idx.resolve_skill(raw_name, false) else {
            build.import_unsupported.log0(
                format!("wg_skill:{si}"),
                clean_wegame_text(raw_name),
                "unknown_skill",
            );
            continue;
        };
        if main_eff == "SquireCompanionPlayer" {
            build.has_squire = true;
        }
        let mut supports: Vec<(String, u16)> = Vec::new();
        let mut embedded_actives: Vec<(String, u16, u16)> = Vec::new();
        if let Some(subs) = sk.get("socketedItems").and_then(Value::as_array) {
            for (gi, sub) in subs.iter().enumerate() {
                let sname = {
                    let b = str_field(sub, "baseType");
                    if b.is_empty() {
                        str_field(sub, "typeLine")
                    } else {
                        b
                    }
                };
                let is_sup = sub.get("support").and_then(Value::as_bool).unwrap_or(true);
                let slv = prop_num(sub, 5)
                    .map(|v| v.clamp(1.0, 40.0) as u16)
                    .unwrap_or(1);
                let sq = prop_num(sub, 6)
                    .map(|v| v.clamp(0.0, 30.0) as u16)
                    .unwrap_or(0);
                if let Some(seff) = idx.resolve_skill(sname, is_sup) {
                    if is_sup {
                        supports.push((seff, slv));
                    } else {
                        embedded_actives.push((seff, slv, sq));
                    }
                } else {
                    build.import_unsupported.log0(
                        format!("wg_subgem:{si}:{gi}"),
                        clean_wegame_text(sname),
                        if is_sup {
                            "unknown_linked_support"
                        } else {
                            "unknown_secondary_skill"
                        },
                    );
                }
            }
        }
        let ss = pack.primary_skill_set(&main_eff);
        let is_meta = ss.is_some_and(|s| has_ci(&s.skill_types, "Meta"));
        let is_bc = is_buff_or_curse(pack, &main_eff);
        let deals_damage = ss.is_some_and(|s| {
            has_ci(&s.skill_types, "Hit") || has_ci(&s.skill_types, "DamageOverTime")
        });
        if is_bc && seen_buffs.insert(main_eff.clone()) {
            build.active_buffs.push((main_eff.clone(), lv));
            if qual > 0 {
                build.active_buff_qualities.push((main_eff.clone(), qual));
            }
            for (sup, _) in &supports {
                build
                    .active_buff_supports
                    .push((main_eff.clone(), sup.clone()));
            }
        }
        for (aeff, alv, aq) in embedded_actives {
            if is_buff_or_curse(pack, &aeff) && seen_buffs.insert(aeff.clone()) {
                build.active_buffs.push((aeff.clone(), alv));
                if aq > 0 {
                    build.active_buff_qualities.push((aeff.clone(), aq));
                }
                for (sup, _) in &supports {
                    build.active_buff_supports.push((aeff.clone(), sup.clone()));
                }
            }
        }
        groups.push(ParsedGroup {
            main_eff,
            level: lv,
            quality: qual,
            supports,
            is_buff_curse: is_bc,
            is_meta,
            deals_damage,
        });
    }

    let best_main = groups.iter().max_by_key(|g| {
        (
            g.deals_damage && !g.is_buff_curse && !g.is_meta,
            !g.is_buff_curse && !g.is_meta,
            g.supports.len(),
            g.level,
        )
    });
    let mut main_skill_name = String::new();
    if let Some(g) = best_main {
        build.skill_level = Some((g.main_eff.clone(), g.level));
        build.skill_quality = g.quality;
        for (s, slv) in &g.supports {
            build.linked_supports.push(s.clone());
            if *slv > 1 {
                build.linked_support_levels.push((s.clone(), *slv));
            }
        }
        main_skill_name.clone_from(&g.main_eff);
    }

    build.allocated_passives.sort_unstable();
    build.allocated_passives.dedup();
    Ok(ImportedBuild {
        meta: None,
        summary: ImportSummary {
            decoded_item_packets: decoded_cnt,
            unmatched_item_lines: unmatched_cnt,
            level,
            class_name,
            ascendancy_name,
            main_skill: main_skill_name,
            passive_count: build.allocated_passives.len(),
            equipped_bases_count: build.equipped_bases.len(),
        },
        build,
    })
}
