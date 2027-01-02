//! Lean, pure-Rust WeGame PoE2 share JSON importer (`format: "wegame", version: 1`).
//!
//! Zero networking, zero Python, zero Chinese->English re-serialization: decodes
//! `zh-CN` item/jewel lines directly through [`ClipboardDecoder`] + [`LocalePack`]
//! and resolves bases, gems, passives, and `PassiveJewel_<n>` sockets from [`GamePack`].

use std::collections::{BTreeMap, HashMap, btree_map::Entry};

use serde::Deserialize;
use serde_json::Value;

use crate::build_code::{
    ImportedBuild, RadiusGrants, is_granted_skill_line, is_redundant_local_header_stat,
    strip_bonded_prefix,
};
use crate::build_document::{BuildMeta, Gem};
use crate::calc::BuildSpec;
use crate::clipboard::{
    ClipboardDecoder, HISTORIC_OVERRIDE_1, HISTORIC_OVERRIDE_2, LineDecode, MAX_CLIPBOARD_BYTES,
    MAX_CLIPBOARD_LINES,
};
use crate::locale::LocalePack;
use crate::pack::{BaseItemRecord, GamePack};
use crate::resolve::{PktLog, UnsupLog, equipment, has_ci};
use crate::rules::{ConditionKey, UnsupportedEntry};
use crate::types::{SlotKind, SourceDomain, SourcePacket};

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
#[serde(default)]
struct WeGameTree {
    hashes: Vec<u32>,
    skill_overrides: BTreeMap<String, Value>,
    specialisations: BTreeMap<String, Vec<u32>>,
    jewel_data: Value,
}

/// Maps a WeGame `role.class_name` (ascendancy or base class, EN or zh-CN) to `(class, ascendancy)`.
fn resolve_class_and_ascendancy(raw: &str, zh_cn: Option<&LocalePack>) -> (String, String) {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return ("Warrior".into(), String::new());
    }
    const ROLES: &[(&str, &str, &[&str])] = &[
        (
            "Warrior",
            "战士",
            &["Titan", "Warbringer", "Smith of Kitava"],
        ),
        ("Ranger", "游侠", &["Deadeye", "Pathfinder"]),
        (
            "Witch",
            "女巫",
            &["Infernalist", "Blood Mage", "Lich", "Abyssal Lich"],
        ),
        (
            "Sorceress",
            "魔巫",
            &["Stormweaver", "Chronomancer", "Disciple of Varashta"],
        ),
        (
            "Mercenary",
            "佣兵",
            &["Witchhunter", "Gemling Legionnaire", "Tactician"],
        ),
        (
            "Monk",
            "行者",
            &["Invoker", "Acolyte of Chayula", "Martial Artist"],
        ),
        (
            "Huntress",
            "女猎手",
            &["Amazon", "Ritualist", "Spirit Walker"],
        ),
        ("Druid", "德鲁伊", &["Oracle", "Shaman"]),
        ("Duelist", "决斗者", &["Knight", "Master at Arms"]),
        ("Shadow", "暗影", &["Infiltrator", "Assassin"]),
    ];
    let localized_ids: Vec<&str> = zh_cn
        .into_iter()
        .flat_map(|lp| lp.ascendancies.iter())
        .filter_map(|(id, name)| (name == trimmed).then_some(id.as_str()))
        .collect();
    for &(class, zh, ascendancies) in ROLES {
        if trimmed.eq_ignore_ascii_case(class) || trimmed == zh {
            return (class.into(), String::new());
        }
        if let Some(&asc) = ascendancies.iter().find(|asc| {
            trimmed.eq_ignore_ascii_case(asc)
                || localized_ids.iter().any(|id| id.eq_ignore_ascii_case(asc))
        }) {
            return (class.into(), asc.into());
        }
    }
    if let Some(&id) = localized_ids.first() {
        return (infer_class_from_asc_id(id).into(), id.into());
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

/// Strips PoE2 inline tag wrappers (`<underline>{Text}` -> `Text`) and, when `strip_links` is
/// true, bracket annotations (`[Key|Display]` -> `Display`, `[Display]` -> `Display`).
fn clean_wegame_text_inner(input: &str, strip_links: bool) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars();
    while let Some(c) = chars.next() {
        match c {
            '[' if strip_links => {
                let Some((inner, rest)) = chars.as_str().split_once(']') else {
                    out.push(c);
                    out.push_str(chars.as_str());
                    break;
                };
                chars = rest.chars();
                out.push_str(inner.rsplit('|').next().unwrap_or(inner));
            }
            '<' => {
                let Some((_, rest)) = chars.as_str().split_once('>') else {
                    out.push(c);
                    out.push_str(chars.as_str());
                    break;
                };
                chars = rest.chars();
                if let Some(body) = rest.strip_prefix('{') {
                    let (text, rest) = body.split_once('}').unwrap_or((body, ""));
                    out.push_str(text);
                    chars = rest.chars();
                }
            }
            '\r' => {}
            '\u{3000}' | '\u{00a0}' => out.push(' '),
            _ => out.push(c),
        }
    }
    out.trim().to_owned()
}

fn clean_wegame_text(input: &str) -> String {
    clean_wegame_text_inner(input, true)
}

fn clean_wegame_style_keep_links(input: &str) -> String {
    clean_wegame_text_inner(input, false)
}

fn array_field<'a>(item: &'a Value, key: &str) -> &'a [Value] {
    item[key].as_array().map_or(&[], Vec::as_slice)
}

fn str_field<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or("")
}

fn leading_f64(raw: &str) -> Option<f64> {
    let s = raw.trim().trim_start_matches('+');
    let end = s
        .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))
        .unwrap_or(s.len());
    s[..end].parse().ok()
}

fn property_values(item: &Value, kind: u64) -> impl Iterator<Item = f64> {
    array_field(item, "properties")
        .iter()
        .filter(move |prop| prop["type"].as_u64() == Some(kind))
        // Catalyst and base quality share a property type on dual-quality armour.
        .filter(move |prop| kind != 6 || !str_field(prop, "name").contains("词缀"))
        .filter_map(|prop| leading_f64(prop["values"][0][0].as_str()?))
}

fn prop_nums<const N: usize>(item: &Value, kinds: [u64; N]) -> [Option<f64>; N] {
    kinds.map(|kind| property_values(item, kind).next())
}

fn support_granted_level_bonus(item: &Value) -> u16 {
    for p in array_field(item, "properties") {
        let name = clean_wegame_text(str_field(p, "name"));
        let value = p["values"][0][0].as_str().unwrap_or_default();
        // Shares may put the entire tooltip line in the value. Quality and
        // corruption have separate rows and remain part of the imported gem.
        if name.is_empty()
            && let Some(n) = value
                .trim()
                .strip_prefix("由辅助宝石增加")
                .and_then(|v| v.strip_suffix("等级"))
                .and_then(|v| v.trim().parse::<u16>().ok())
        {
            return n.min(20);
        }
        let lower = name.to_ascii_lowercase();
        if (name.contains("由辅助宝石增加") || lower.contains("from support"))
            && !name.contains("品质")
            && !lower.contains("quality")
            && !value.contains('%')
        {
            if let Some(n) = leading_f64(value) {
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

enum ModContext<'a> {
    Plain,
    Socketed,
    Tree(Option<&'a mut RadiusGrants>),
}

struct WeGameImport<'a> {
    pack: &'a GamePack,
    decoder: &'a ClipboardDecoder,
    localized_ids: BTreeMap<&'a str, Vec<&'a str>>,
    passive_by_name: BTreeMap<&'a str, u32>,
    passive_by_id: BTreeMap<&'a str, u32>,
    jewel_slot_gid: BTreeMap<u32, u32>,
    unsupported: Vec<UnsupportedEntry>,
    decoded: usize,
    unmatched: usize,
}

impl<'a> WeGameImport<'a> {
    fn new(
        pack: &'a GamePack,
        zh_cn: Option<&'a LocalePack>,
        decoder: &'a ClipboardDecoder,
    ) -> Self {
        let mut import = Self {
            pack,
            decoder,
            localized_ids: BTreeMap::new(),
            passive_by_name: BTreeMap::new(),
            passive_by_id: pack
                .passives
                .iter()
                .map(|p| (p.id.as_str(), p.graph_id))
                .collect(),
            jewel_slot_gid: pack.jewel_slots.iter().copied().collect(),
            unsupported: Vec::new(),
            decoded: 0,
            unmatched: 0,
        };
        if let Some(lp) = zh_cn {
            for (id, name) in lp.base_items.iter().chain(&lp.active_skills) {
                import.localized_ids.entry(name).or_default().push(id);
            }
            for (id, name) in &lp.passives {
                if let Some(&gid) = import.passive_by_id.get(id.as_str()) {
                    import.passive_by_name.entry(name).or_insert(gid);
                }
            }
        }
        import
    }

    fn base_candidates(&self, name: &str, slot_pat: &str) -> Vec<&'a BaseItemRecord> {
        let mut bases: Vec<_> = self
            .localized_ids
            .get(name)
            .into_iter()
            .flatten()
            .filter_map(|id| self.pack.base_item(id))
            .collect();
        if bases.is_empty() {
            bases.extend(
                self.pack
                    .base_items
                    .iter()
                    .filter(|b| b.name.eq_ignore_ascii_case(name)),
            );
        }
        let fits = |b: &&BaseItemRecord| equipment::matches_base_path(&b.id, slot_pat);
        if slot_pat.starts_with("/Incursion/") || bases.iter().any(fits) {
            bases.retain(fits);
        }
        bases
    }

    fn resolve_skill(&self, name: &str, support: bool) -> Option<&'a str> {
        let matching = |id: &str| {
            self.pack
                .primary_skill_set(id)
                .filter(|set| set.is_support == support)
                .map(|set| set.effect_id.as_str())
        };
        if name.is_empty() {
            return None;
        }
        let effects = &self.pack.gem_effects;
        if !support && let Some((prefix, _)) = name.split_once(['：', ':']) {
            let template = format!("{}：{{0}}", prefix.trim());
            let mut ids = self
                .localized_ids
                .get(template.as_str())
                .into_iter()
                .flatten()
                .filter_map(|k| effects.get(*k))
                .filter(|id| self.pack.base_skill_effects.contains_key(*id))
                .filter_map(|id| matching(id));
            if let Some(id) = ids.next()
                && ids.all(|other| other == id)
            {
                return Some(id);
            }
        }
        let mut candidates: Vec<_> = self
            .localized_ids
            .get(name)
            .into_iter()
            .flatten()
            .filter_map(|id| effects.get(*id))
            .collect();
        if candidates.is_empty() {
            candidates.extend(
                self.pack
                    .base_items
                    .iter()
                    .filter(|b| b.name.eq_ignore_ascii_case(name))
                    .filter_map(|b| effects.get(&b.id)),
            );
        }
        // A gem and the action it grants can share a localized name. Only the
        // owner carries the gem's attribute requirements, quality and reservation.
        if !support && candidates.len() > 1 {
            candidates.retain(|id| matching(id).is_some());
            let mut owners = candidates.iter().filter_map(|id| {
                let set = self.pack.primary_skill_set(id)?;
                (!set.gem_tags.is_empty()
                    && set
                        .additional_granted_effects
                        .iter()
                        .any(|grant| candidates.contains(&grant)))
                .then_some(set.effect_id.as_str())
            });
            if let Some(owner) = owners.next()
                && owners.all(|id| id == owner)
            {
                return Some(owner);
            }
        }
        // Keep the first equal candidate in base-item then active-skill order.
        candidates
            .into_iter()
            .filter_map(|id| matching(id))
            .min_by_key(|id| {
                (
                    id.starts_with("Unique"),
                    !["Player", "PlayerTwo", "PlayerThree"]
                        .iter()
                        .any(|suffix| id.ends_with(suffix)),
                    id.starts_with("Monster"),
                    id.len().min(1024),
                )
            })
            .or_else(|| matching(name))
    }

    fn resolve_passive_by_name(&self, name: &str) -> Option<u32> {
        self.passive_by_name.get(name).copied().or_else(|| {
            self.pack
                .passives
                .iter()
                .find(|p| p.name.eq_ignore_ascii_case(name))
                .map(|p| p.graph_id)
        })
    }

    // The China-realm keyword and passive tree names differ for this keystone.
    fn resolve_jewel_passive(&self, raw: &str, name: &str) -> Option<u32> {
        if !raw.starts_with("[WitheringDisintegration|") {
            return self.resolve_passive_by_name(name);
        }
        let (_, "凋零崩解" | "凋零衰解" | "Withering Disintegration" | "枯萎崩解") =
            parse_bracket_token(raw)?
        else {
            return None;
        };
        let &gid = self
            .passive_by_id
            .get("passive_keystone_withering_disintegration")?;
        self.pack.passive(gid)?.is_keystone.then_some(gid)
    }

    #[allow(clippy::too_many_arguments)]
    fn decode_mod_lines<'s>(
        &mut self,
        lines: impl IntoIterator<Item = &'s str>,
        slot: SlotKind,
        prefix: &str,
        mut context: ModContext<'_>,
        historic_overrides: &mut u8,
        packets: &mut Vec<SourcePacket>,
        anoints: &mut Vec<u32>,
    ) -> Result<(), String> {
        let has_augments = matches!(context, ModContext::Socketed);
        let mut raw_entries = Vec::new();
        let (mut raw_lines, mut raw_bytes) = (0usize, 0usize);
        for raw in lines {
            raw_bytes = raw_bytes.saturating_add(raw.len() + usize::from(!raw_entries.is_empty()));
            (raw_bytes <= MAX_CLIPBOARD_BYTES)
                .ok_or_else(|| format!("clipboard input exceeds {MAX_CLIPBOARD_BYTES} bytes"))?;
            raw_lines = raw_lines.saturating_add(raw.split('\n').count());
            (raw_lines <= MAX_CLIPBOARD_LINES)
                .ok_or_else(|| format!("clipboard input exceeds {MAX_CLIPBOARD_LINES} lines"))?;
            raw_entries.push(raw);
        }
        let decode = |text: &str| self.decoder.decode_block(text, None, slot);
        let mut to_decode = Vec::new();
        let mut local = Vec::new();
        for raw in raw_entries {
            // Named sockets supply Bonded stats at evaluation time; skip whole multi-line entries.
            if has_augments
                && raw
                    .split('\n')
                    .map(clean_wegame_text)
                    .find(|l| !l.is_empty())
                    .is_some_and(|first| strip_bonded_prefix(&first).is_some())
            {
                continue;
            }
            if raw.contains('\n') {
                let joined_raw = raw.replace('\n', " ");
                let joined_clean = clean_wegame_text(&joined_raw);
                if is_noncombat_jewel_alloc_line(&joined_clean) {
                    continue;
                }
                let joined = clean_wegame_style_keep_links(&joined_raw);
                if !joined.is_empty() {
                    let res = decode(&joined)?;
                    if res.len() == 1 && matches!(res[0], LineDecode::Resolved(_)) {
                        to_decode.push(joined);
                        continue;
                    }
                }
            }
            for sub in raw.split('\n') {
                let line = clean_wegame_text(sub);
                if line.is_empty() {
                    continue;
                }
                if has_augments && strip_bonded_prefix(&line).is_some() {
                    continue;
                }
                if line.starts_with("获得技能")
                    || is_granted_skill_line(&line)
                    || line.starts_with("使用条件：")
                    || line == "插槽绑定"
                    || line.eq_ignore_ascii_case("Socket Bound")
                    || is_noncombat_jewel_alloc_line(&line)
                {
                    continue;
                }
                if let ModContext::Tree(Some(grants)) = &mut context
                    && grants.decode(self.decoder, &line)
                {
                    continue;
                }
                let notable = line
                    .strip_prefix("配置")
                    .map(str::trim_start)
                    .filter(|s| {
                        !s.is_empty()
                            && !s.starts_with("珠宝插槽")
                            && !s.starts_with(|c: char| c.is_ascii_digit())
                    })
                    .or_else(|| line.strip_prefix("Allocates "))
                    .and_then(|name| self.resolve_passive_by_name(name.trim()));
                // Unique jewels can grant a keystone or notable by bare name.
                if let Some(gid) = notable.or_else(|| match slot {
                    SlotKind::Jewel => self.resolve_jewel_passive(sub.trim(), &line),
                    _ => None,
                }) {
                    anoints.push(gid);
                    continue;
                }
                // Keep native keyword links until the decoder has broken any template ties.
                to_decode.push(clean_wegame_style_keep_links(sub));
            }
        }
        if to_decode.is_empty() && local.is_empty() {
            return Ok(());
        }
        let results = if to_decode.is_empty() {
            Vec::new()
        } else {
            let block = to_decode.join("\n");
            decode(&block)?
        };
        let mut global = Vec::new();
        for result in results {
            let (line, code, reason) = match result {
                LineDecode::Resolved(mut c) => {
                    if let [s] = c.slots.as_mut_slice()
                        && matches!(
                            s.stat_id.as_str(),
                            HISTORIC_OVERRIDE_1 | HISTORIC_OVERRIDE_2
                        )
                    {
                        if *historic_overrides >= 2 {
                            self.unmatched += 1;
                            self.unsupported.log0(
                                format!("{prefix}:unm:{}", self.unmatched),
                                clean_wegame_text(&c.template),
                                "unmatched_item_line",
                            );
                            continue;
                        }
                        *historic_overrides += 1;
                        s.stat_id = if *historic_overrides == 1 {
                            HISTORIC_OVERRIDE_1
                        } else {
                            HISTORIC_OVERRIDE_2
                        }
                        .into();
                    }
                    for s in c.slots {
                        if s.is_local {
                            local.push(s);
                        } else {
                            global.push(s);
                        }
                    }
                    continue;
                }
                LineDecode::Ambiguous { raw_line, .. } => (raw_line, "amb", "ambiguous_item_line"),
                LineDecode::Unmatched { raw_line } => (raw_line, "unm", "unmatched_item_line"),
            };
            self.unmatched += 1;
            self.unsupported.log0(
                format!("{prefix}:{code}:{}", self.unmatched),
                clean_wegame_text(&line),
                reason,
            );
        }
        let start = packets.len();
        for (kind, slots) in [("local", local), ("global", global)] {
            packets.push_src(
                format!("{prefix}:{kind}"),
                SourceDomain::Item {
                    slot,
                    is_local_section: kind == "local",
                },
                slots,
            );
        }
        self.decoded += packets.len() - start;
        Ok(())
    }
}

fn item_mods(item: &Value) -> [impl Iterator<Item = &str>; 3] {
    const FIELDS: [&[&str]; 3] = [
        &[
            "implicitMods",
            "fracturedMods",
            "desecratedMods",
            "mutatedMods",
            "explicitMods",
            "craftedMods",
        ],
        &["enchantMods"],
        &["runeMods"],
    ];
    FIELDS.map(|fields| {
        fields
            .iter()
            .flat_map(move |key| array_field(item, key))
            .filter_map(|v| v.as_str().or_else(|| v["description"].as_str()))
    })
}

fn collect_granted_skill_levels(item: &Value, levels: &mut BTreeMap<String, u16>) {
    for raw in array_field(item, "grantedSkills")
        .iter()
        .flat_map(|entry| array_field(entry, "values"))
        .filter_map(|pair| pair[0].as_str())
    {
        let text = clean_wegame_text(raw);
        if let Some(rest) = text
            .strip_prefix("等级")
            .or_else(|| text.strip_prefix("Level"))
            && let Some((level, name)) = rest.trim().split_once(char::is_whitespace)
            && let Ok(level @ 1..=40) = level.parse()
        {
            levels.entry(name.trim().to_owned()).or_insert(level);
        }
    }
}

fn strip_null_coordinates(item: &mut Value) {
    if let Some(fields) = item.as_object_mut() {
        fields.retain(|key, v| !v.is_null() || !matches!(key.as_str(), "inventoryId" | "x" | "y"));
    }
}

fn is_socketed_gem(item: &Value) -> bool {
    item["frameType"] == 4 || item["frameTypeId"] == "Gem"
}

fn weapon_set(inv: &str) -> Option<u8> {
    match inv {
        "Weapon" | "Offhand" => Some(1),
        "Weapon2" | "Offhand2" => Some(2),
        "Weapon3" | "Offhand3" => Some(3),
        _ => None,
    }
}

fn is_noncombat_jewel_alloc_line(line: &str) -> bool {
    line.contains("半径内的天赋可以在未连接")
        || (line.contains("范围内的天赋可以在") && line.contains("未连结至天赋树的情况下配置"))
        || (line.contains("範圍內的天賦可以在") && line.contains("未連結至天賦樹的情況下配置"))
        || line == "未连结至天赋树的技能，仍然可以在范围内配置"
        || line == "未連結至天賦樹的技能，仍然可以在範圍內配置"
        || (line.starts_with("Passives in Radius of ")
            && line.contains("can be Allocated without being connected"))
        || line == "Passives in Radius can be Allocated without being connected to your tree"
}

fn parse_bracket_token(raw: &str) -> Option<(&str, &str)> {
    let inner = raw.strip_circumfix("[", "]")?;
    let (key, display) = inner.split_once('|')?;
    (!key.is_empty()
        && !display.is_empty()
        && !key.contains(['[', ']', '|'])
        && !display.contains(['[', ']', '|']))
    .then_some((key, display))
}

fn match_legacy<'a>(raw: &str, pack: &'a GamePack) -> Option<&'a str> {
    let cleaned = clean_wegame_text(raw);
    if let Some((k, _)) = pack.legacies.get_key_value(cleaned.as_str()) {
        return Some(k.as_str());
    }
    let after = raw.trim().strip_prefix("[LegacyOf")?;
    let (name, rest) = after.split_once('|')?;
    let key = rest.contains(']').then(|| format!("Legacy of {name}"))?;
    pack.legacies.get_key_value(&key).map(|(k, _)| k.as_str())
}

fn item_unique(item: &Value) -> Option<bool> {
    if let Some(n) = item["frameType"]
        .as_u64()
        .or_else(|| item["frameTypeId"].as_u64())
        .or_else(|| item["rarity"].as_u64())
    {
        match n {
            3 | 9 | 14 => return Some(true),
            0 | 1 | 2 | 5 | 11 | 12 | 13 => return Some(false),
            _ => {}
        }
    }
    let tag = item["rarity"]
        .as_str()
        .or_else(|| item["frameTypeId"].as_str())?;
    match tag {
        "Unique" | "RunicUnique" | "Foil" | "Legend" => Some(true),
        "Normal" | "Magic" | "Rare" | "Currency" | "RunicNormal" | "RunicMagic" | "RunicRare" => {
            Some(false)
        }
        _ => None,
    }
}

fn chakra_slot_name(item: &Value, index: usize) -> String {
    match item["x"].as_u64() {
        Some(0) => "Helmet Rune #1".into(),
        Some(1) => "Body Armour Rune #1".into(),
        Some(2) => "Body Armour Rune #2".into(),
        Some(3) => "Gloves Rune #1".into(),
        Some(4) => "Boots Rune #1".into(),
        Some(x) => format!("Chakra #{x}"),
        None => format!("Chakra #{index}"),
    }
}

fn shared_slot(inv: &str) -> Option<(SlotKind, &'static str)> {
    match inv {
        "Helm" => Some((SlotKind::Armour, "/Helmets/")),
        "BodyArmour" => Some((SlotKind::Armour, "/BodyArmours/")),
        "Gloves" => Some((SlotKind::Armour, "/Gloves/")),
        "Boots" => Some((SlotKind::Armour, "/Boots/")),
        "Amulet" => Some((SlotKind::Jewellery, "/Amulets/")),
        "Ring" | "Ring2" | "Ring3" => Some((SlotKind::Jewellery, "/Rings/")),
        "Belt" => Some((SlotKind::Jewellery, "/Belts/")),
        "IncursionArmLeft" | "IncursionArmRight" => Some((SlotKind::Jewellery, "/Incursion/Arm")),
        "IncursionLegLeft" | "IncursionLegRight" => Some((SlotKind::Jewellery, "/Incursion/Leg")),
        "AssassinCoins" => Some((SlotKind::Jewel, equipment::COINS)),
        "Flask" => Some((SlotKind::Flask, "/Flasks/")),
        _ => None,
    }
}

fn item_name(item: &Value) -> String {
    let base = clean_wegame_text(str_field(item, "baseType"));
    if base.is_empty() {
        clean_wegame_text(str_field(item, "typeLine"))
    } else {
        base
    }
}

fn jewel_base_name(jewel: &Value) -> String {
    let base = item_name(jewel);
    if base.is_empty() {
        clean_wegame_text(str_field(jewel, "name"))
    } else {
        base
    }
}

fn resolve_unique_jewel_name(
    pack: &GamePack,
    zh_cn: Option<&LocalePack>,
    decoder: &ClipboardDecoder,
    item: &Value,
) -> Option<String> {
    let display = clean_wegame_text(str_field(item, "display_name"));
    let name = clean_wegame_text(str_field(item, "name"));
    [display, name].into_iter().find_map(|cand| {
        let cand = cand.trim();
        if cand.is_empty() {
            return None;
        }
        if let Some(key) = decoder.canonical_unique_jewel_name(pack, cand) {
            return Some(key.to_owned());
        }
        zh_cn.and_then(|lp| {
            let mut matches = lp
                .unique_jewel_names
                .iter()
                .filter(|(k, v)| v.as_str() == cand && pack.jewel_limits.contains_key(k.as_str()))
                .map(|(k, _)| k.as_str());
            let first = matches.next()?;
            matches.next().is_none().then(|| first.to_owned())
        })
    })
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
    let mut share: WeGameShare =
        serde_json::from_str(raw_json).map_err(|e| format!("invalid wegame json: {e}"))?;
    (share.format == "wegame").ok_or_else(|| format!("unexpected format '{}'", share.format))?;
    (share.version == 1).ok_or_else(|| format!("unsupported wegame version {}", share.version))?;

    let (class_name, ascendancy_name) = resolve_class_and_ascendancy(&share.role.class_name, zh_cn);
    let level = share.role.level.clamp(1, 100) as u8;
    let active_ws = share
        .equipments
        .iter()
        .filter_map(|item| weapon_set(str_field(item, "inventoryId")))
        .min()
        .unwrap_or(1);

    let mut build = BuildSpec::imported(level, class_name);
    let mut meta = BuildMeta {
        active_weapon_set: active_ws,
        ascendancy_name,
        weapon_set_nodes: ["set1", "set2", "set3"].map(|k| {
            share
                .talent_tree
                .specialisations
                .remove(k)
                .unwrap_or_default()
        }),
        ..Default::default()
    };
    build.scenario.enemy_level = Some(82);
    build.scenario.enemy_resists = [0.0, 50.0, 50.0, 50.0, 0.0];
    build
        .scenario
        .conditions
        .insert(ConditionKey::EnemyRareOrUnique);
    build.allocated_passives = share.talent_tree.hashes;
    build
        .allocated_passives
        .extend(&meta.weapon_set_nodes[usize::from(active_ws - 1)]);

    let mut import = WeGameImport::new(pack, zh_cn, decoder);
    for (gid_str, ov) in &share.talent_tree.skill_overrides {
        let Ok(gid) = gid_str.parse::<u32>() else {
            continue;
        };
        if pack
            .passive(gid)
            .is_some_and(crate::is_decorative_mastery_passive)
        {
            import.unsupported.log(
                format!("wg_override:{gid}"),
                format!("passive_graph_id:{gid}"),
                f64::from(gid),
                "unallocatable_passive",
            );
            continue;
        }
        let ov_name = clean_wegame_text(str_field(ov, "name"));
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
        let ov_id = str_field(ov, "id");
        if !ov_id.is_empty()
            && let Some(&target) = import.passive_by_id.get(ov_id)
        {
            build.passive_variant_overrides.push((gid, target));
            continue;
        }
        let mut override_historic = 0u8;
        import.decode_mod_lines(
            array_field(ov, "stats").iter().filter_map(Value::as_str),
            SlotKind::Jewellery,
            &format!("wg_override:{gid}"),
            ModContext::Plain,
            &mut override_historic,
            &mut build.packets,
            &mut Vec::new(),
        )?;
    }

    let mut granted_levels = BTreeMap::new();
    let mut grants = HashMap::<&Value, (Vec<usize>, usize)>::new();
    let mut free_amulets = BTreeMap::new();
    for (i, item) in share.equipments.iter_mut().enumerate() {
        let set = weapon_set(str_field(item, "inventoryId"));
        let inactive = set.is_some_and(|ws| ws != active_ws);
        if let Some(sockets) = item.get_mut("socketedItems").and_then(Value::as_array_mut) {
            for gem in sockets.iter_mut().filter(|g| is_socketed_gem(g)) {
                strip_null_coordinates(gem);
            }
        }
        for gem in array_field(item, "socketedItems")
            .iter()
            .filter(|g| is_socketed_gem(g))
        {
            let (active, other) = grants.entry(gem).or_default();
            if inactive {
                *other += 1;
            } else {
                active.push(i);
            }
        }
        let inv = str_field(item, "inventoryId");
        if inactive {
            continue;
        }
        if inv == "Chakra" {
            let base_name = item_name(item);
            let rune = import
                .base_candidates(&base_name, "/SoulCores/")
                .first()
                .map_or(base_name, |b| b.name.clone());
            build.rune_slots.push((chakra_slot_name(item, i), rune));
            continue;
        }
        let binding = match set {
            Some(_) if inv.starts_with("Weapon") => Some((SlotKind::WeaponMain, "/Weapons/")),
            Some(_) => Some((SlotKind::WeaponOff, "")),
            None => shared_slot(inv),
        };
        collect_granted_skill_levels(item, &mut granted_levels);
        let Some((mut slot, pat)) = binding else {
            continue;
        };
        let base_name = item_name(item);
        let bases = import.base_candidates(&base_name, pat);
        let base = bases.first().copied();
        if inv == "Amulet"
            && let Some(base) = base.filter(|b| b.no_reservation_grants)
        {
            free_amulets.insert(i, base);
        }
        if slot == SlotKind::Flask && base.is_some_and(|b| b.id.contains("Charm")) {
            slot = SlotKind::Charm;
        }
        let mod_slot = base.map_or(slot, |b| equipment::mod_slot(b, slot));
        // Properties 6, 16, 17, 18, 15, 54 are quality, armour, evasion, ES, block and ward.
        let [quality, armour, evasion, es, block, ward] =
            prop_nums(item, [6, 16, 17, 18, 15, 54]).map(Option::unwrap_or_default);
        let defences = [armour, evasion, es, block];
        let sceptre = base.is_some_and(|b| b.id.contains("/Sceptres/"));
        let mut displayed = property_values(item, 25);
        let spirit: Vec<_> = if sceptre {
            displayed.collect()
        } else {
            displayed.next().filter(|&v| v > 0.).into_iter().collect()
        };
        if slot == SlotKind::Jewel && base.is_none() {
            import
                .unsupported
                .log0(format!("wg_base:{i}:{inv}"), base_name, "unknown_base_item");
            continue;
        }
        let utility = matches!(slot, SlotKind::Flask | SlotKind::Charm);

        let item_start = build.packets.len();
        let anoint_start = build.allocated_passives.len();
        let mut runes = Vec::new();
        for (si, sub) in array_field(item, "socketedItems").iter().enumerate() {
            if is_socketed_gem(sub) {
                continue;
            }
            let name = item_name(sub);
            let socket = import.base_candidates(&name, "/Jewels/").first().copied();
            if socket.is_some_and(|b| b.id.contains("/Jewels/")) {
                let sub_start = build.packets.len();
                let mut jewel_historic = 0u8;
                for (suffix, mods) in ["", ":enchant", ":rune"].into_iter().zip(item_mods(sub)) {
                    let from = build.packets.len();
                    import.decode_mod_lines(
                        mods,
                        SlotKind::Jewel,
                        &format!("wg_gear_jewel:{i}:{si}{suffix}"),
                        ModContext::Plain,
                        &mut jewel_historic,
                        &mut build.packets,
                        &mut build.allocated_passives,
                    )?;
                    if suffix == ":rune" {
                        for packet in &mut build.packets[from..] {
                            packet.provenance.mod_tags = Some("".into());
                        }
                    }
                }
                let sub_unique = item_unique(sub);
                let sub_unique_name = (sub_unique == Some(true))
                    .then(|| resolve_unique_jewel_name(pack, zh_cn, decoder, sub))
                    .flatten();
                for packet in &mut build.packets[sub_start..] {
                    packet.provenance.unique = sub_unique;
                    if packet.provenance.entity_id.is_empty()
                        && let Some(b) = socket
                    {
                        packet.provenance.entity_id = b.id.clone();
                    }
                    if packet.provenance.unique_name.is_none()
                        && let Some(name) = &sub_unique_name
                    {
                        packet.provenance.unique_name = Some(name.clone().into_boxed_str());
                    }
                }
                let sub_base_limited =
                    socket.is_some_and(|b| pack.jewel_limits.contains_key(&b.id));
                if build.packets[sub_start..].is_empty()
                    && (sub_unique_name.is_some() || sub_base_limited)
                {
                    build.packets.push(SourcePacket {
                        instance_id: crate::types::SourceInstanceId(format!(
                            "wg_gear_jewel:{i}:{si}:meta"
                        )),
                        domain: SourceDomain::Item {
                            slot: SlotKind::Jewel,
                            is_local_section: false,
                        },
                        slots: Vec::new(),
                        provenance: crate::types::Provenance {
                            entity_id: socket.map(|b| b.id.clone()).unwrap_or_default(),
                            unique: sub_unique,
                            unique_name: sub_unique_name.map(String::into_boxed_str),
                            ..Default::default()
                        },
                    });
                }
            } else if !utility {
                runes.push(socket.map_or(name, |b| b.name.clone()));
            }
        }
        let start = build.packets.len();
        let unique = item_unique(item);
        let ring = ["Ring", "Ring2", "Ring3"]
            .iter()
            .position(|&id| inv == id)
            .map(|i| i as u8 + 1);
        let emit_spirit = base.is_some() && !spirit.is_empty();
        let header_spirit = if emit_spirit { spirit.as_slice() } else { &[] };
        let mut rune_start = start;
        let mut legacies = Vec::new();
        let mut item_historic = 0u8;
        for (suffix, mods) in ["", ":enchant", ":rune"].into_iter().zip(item_mods(item)) {
            let from = build.packets.len();
            if suffix == ":rune" {
                rune_start = from;
            }
            let filtered: Vec<&str> = if suffix != ":rune" {
                let mut kept = Vec::new();
                for raw in mods {
                    if let Some(key) = match_legacy(raw, pack) {
                        legacies.push(key);
                    } else {
                        kept.push(raw);
                    }
                }
                kept
            } else {
                mods.collect()
            };
            import.decode_mod_lines(
                filtered,
                mod_slot,
                &format!("wg_item:{i}:{inv}{suffix}"),
                if runes.is_empty() {
                    ModContext::Plain
                } else {
                    ModContext::Socketed
                },
                &mut item_historic,
                &mut build.packets,
                &mut build.allocated_passives,
            )?;
            for packet in &mut build.packets[from..] {
                packet.provenance.unique = unique;
                packet.provenance.mod_tags = (suffix == ":rune").then(|| "".into());
            }
        }
        let base = equipment::armour_variant(
            &bases,
            level,
            quality,
            defences,
            ward,
            &build.packets[start..],
        );
        if base.is_none() && !bases.is_empty() {
            import.unsupported.log0(
                format!("wg_base:{i}:{inv}"),
                base_name,
                "ambiguous_base_item",
            );
            import.decoded -= build.packets.len() - item_start;
            build.packets.truncate(item_start);
            build.allocated_passives.truncate(anoint_start);
            continue;
        }
        if slot != SlotKind::Jewel {
            equipment::record_base(&mut build, slot, base, defences, ward, quality);
            if base.is_none() {
                import.unsupported.log0(
                    format!("wg_base:{i}:{inv}"),
                    base_name,
                    "unknown_base_item",
                );
            }
        }
        let augments = if !runes.is_empty()
            && let Some(base) = base
        {
            let (mod_pkts, rune_pkts) = build.packets[start..].split_at_mut(rune_start - start);
            match crate::Augments::new(runes).normalize_packets(
                mod_pkts,
                Some(rune_pkts),
                base.item_class,
                Some((base, unique)),
                pack,
            ) {
                Ok((aug, _)) => Some((format!("wg_item:{i}:{inv}:augments"), aug)),
                Err(missing) => {
                    let src = format!("wg_item:{i}:{inv}:augments");
                    if missing.is_empty() {
                        import
                            .unsupported
                            .log0(src, "socket_grants", "unverified_socket_grants");
                    } else {
                        for stat_id in missing {
                            import
                                .unsupported
                                .log0(&src, stat_id, "unverified_socket_grants");
                        }
                    }
                    None
                }
            }
        } else {
            None
        };
        if !legacies.is_empty() {
            const LEGACY_EFFECT: &str =
                "local_unique_mages_legacy_effect_+%_per_duplicate_mages_legacy";
            let mut legacy_pct = 0.;
            for packet in &mut build.packets[start..] {
                packet.slots.retain(|s| {
                    if s.stat_id == LEGACY_EFFECT && s.value.is_finite() {
                        legacy_pct += s.value;
                        false
                    } else {
                        true
                    }
                });
            }
            let before_leg = build.packets.len();
            build.packets.push_src(
                format!("wg_item:{i}:{inv}:legacy"),
                SourceDomain::Item {
                    slot: mod_slot,
                    is_local_section: false,
                },
                equipment::legacy_slots(pack, legacies, legacy_pct),
            );
            if build.packets.len() > before_leg {
                let packet = build.packets.last_mut().unwrap();
                packet.provenance.unique = unique;
                packet.provenance.mod_tags = Some("".into());
                import.decoded += 1;
            }
        }
        // Strip local_spirit* only after augment normalization so scaled idols like Rabbit Idol verify first.
        if !header_spirit.is_empty() {
            for packet in &mut build.packets[start..] {
                packet
                    .slots
                    .retain(|s| !is_redundant_local_header_stat(&s.stat_id, None, header_spirit));
            }
        }
        let before = build.packets.len();
        let mut idx = 0;
        build.packets.retain(|p| {
            let keep = idx < start || !p.slots.is_empty();
            idx += 1;
            keep
        });
        import.decoded -= before - build.packets.len();
        let charm = item["x"]
            .as_u64()
            .filter(|x| slot == SlotKind::Charm && (2..=7).contains(x))
            .map(|x| (x - 1) as u8);
        equipment::finalize_equipped(
            &mut build,
            equipment::EquippedFinalize {
                start,
                slot,
                mod_slot,
                base,
                quality,
                unique,
                corrupted_source: (item["corrupted"] == true)
                    .then(|| format!("wg_item:{i}:{inv}:corrupted")),
                ring,
                charm,
                augments,
                spirit: emit_spirit.then(|| (format!("wg_spirit:{i}:{inv}"), spirit)),
            },
        );
    }

    // GetJewels encodes the array either directly or as a JSON string.
    let jewel_arr: Vec<Value> = match share.jewel_data {
        Value::String(s) if !s.trim().is_empty() => {
            serde_json::from_str(&s).map_err(|e| format!("invalid wegame jewel_data: {e}"))?
        }
        Value::Array(a) => a,
        _ => Vec::new(),
    };
    let mut jewels = BTreeMap::new();
    let (mut ruby, mut emerald, mut sapphire) = (false, false, false);
    for (ji, entry) in jewel_arr.iter().enumerate() {
        let sock_id = str_field(entry, "socket_id");
        let slot_idx = sock_id
            .strip_prefix("PassiveJewel_")
            .and_then(|n| n.parse::<u32>().ok());
        let Some((idx, &gid)) =
            slot_idx.and_then(|n| import.jewel_slot_gid.get(&n).map(|gid| (n, gid)))
        else {
            import.unsupported.log0(
                format!("wg_jewel_slot:{ji}"),
                sock_id,
                "unknown_jewel_socket",
            );
            continue;
        };
        let Some(jewel) = entry.get("jewel").filter(|j| j.is_object()) else {
            continue;
        };
        let Entry::Vacant(socket) = jewels.entry(gid) else {
            import.unsupported.log0(
                format!("wg_jewel_slot:{ji}"),
                sock_id,
                "duplicate_jewel_socket",
            );
            continue;
        };
        let tt_entry = share
            .talent_tree
            .jewel_data
            .as_object()
            .and_then(|m| m.get(&idx.to_string()));
        let base_name = jewel_base_name(jewel);
        let jewel_base = (!base_name.is_empty())
            .then(|| {
                import
                    .base_candidates(&base_name, "/Jewels/")
                    .first()
                    .copied()
            })
            .flatten();
        match tt_entry.and_then(|e| e.get("type")).and_then(Value::as_str) {
            Some("JewelStr" | "JewelRadiusStr") => ruby = true,
            Some("JewelDex" | "JewelRadiusDex") => emerald = true,
            Some("JewelInt" | "JewelRadiusInt") => sapphire = true,
            _ => match jewel_base
                .map_or(base_name.as_str(), |b| b.name.as_str())
                .rsplit(' ')
                .next()
            {
                Some("Ruby" | "红玉" | "紅寶石") => ruby = true,
                Some("Emerald" | "绿宝石" | "綠寶石") => emerald = true,
                Some("Sapphire" | "蓝宝石" | "藍寶石") => sapphire = true,
                _ => {}
            },
        }
        let is_ring = tt_entry.is_some_and(|e| e.get("radiusMin").is_some());
        let jewel_unique = item_unique(jewel);
        // An explicit radius wins. Only a verified implicit can supply an omitted Small radius.
        let base_radius = match tt_entry.and_then(|e| e.get("radius")) {
            Some(r) => r
                .as_u64()
                .and_then(|n| u16::try_from(n).ok())
                .filter(|&n| n > 0),
            None => jewel_base
                .filter(|base| {
                    base.id.contains("/Jewels/")
                        && base
                            .implicit_mods
                            .iter()
                            .any(|id| id == "JewelRadiusImplicit")
                })
                .and_then(|_| pack.jewel_radii.get("Small").map(|r| r[0])),
        }
        .filter(|_| !is_ring && jewel_unique.is_some());
        let grant_start = build.radius_jewel_grants.len();

        let (packets, anoints) = socket.insert((Vec::new(), Vec::new()));
        let mut grants = RadiusGrants::default();
        let mut jewel_historic = 0u8;
        if let Some(descriptions) = jewel["mod_descriptions"].as_array() {
            let lines = descriptions
                .iter()
                .flat_map(|md| array_field(md, "values"))
                .filter_map(Value::as_str);
            import.decode_mod_lines(
                lines,
                SlotKind::Jewel,
                &format!("wg_tree_jewel:{gid}"),
                ModContext::Tree(base_radius.map(|_| &mut grants)),
                &mut jewel_historic,
                packets,
                anoints,
            )?;
            let rune_from = packets.len();
            let [_, _, rune_mods] = item_mods(jewel);
            import.decode_mod_lines(
                rune_mods,
                SlotKind::Jewel,
                &format!("wg_tree_jewel:{gid}:rune"),
                ModContext::Plain,
                &mut jewel_historic,
                packets,
                anoints,
            )?;
            for packet in &mut packets[rune_from..] {
                packet.provenance.mod_tags = Some("".into());
            }
        } else {
            for (suffix, mods) in ["", ":enchant", ":rune"].into_iter().zip(item_mods(jewel)) {
                let from = packets.len();
                import.decode_mod_lines(
                    mods,
                    SlotKind::Jewel,
                    &format!("wg_tree_jewel:{gid}{suffix}"),
                    if suffix == ":rune" {
                        ModContext::Plain
                    } else {
                        ModContext::Tree(base_radius.map(|_| &mut grants))
                    },
                    &mut jewel_historic,
                    packets,
                    anoints,
                )?;
                if suffix == ":rune" {
                    for packet in &mut packets[from..] {
                        packet.provenance.mod_tags = Some("".into());
                    }
                }
            }
        }
        let jewel_unique_name = (jewel_unique == Some(true))
            .then(|| resolve_unique_jewel_name(pack, zh_cn, decoder, jewel))
            .flatten();
        for packet in &mut *packets {
            packet.provenance.unique = jewel_unique;
            if packet.provenance.entity_id.is_empty()
                && let Some(base) = jewel_base
            {
                packet.provenance.entity_id = base.id.clone();
            }
            if packet.provenance.unique_name.is_none()
                && let Some(name) = &jewel_unique_name
            {
                packet.provenance.unique_name = Some(name.clone().into_boxed_str());
            }
        }
        if base_radius.is_some() {
            grants.finish(
                pack,
                gid,
                base_radius,
                packets,
                &mut build.radius_jewel_grants,
            );
            if jewel_unique == Some(true) && build.radius_jewel_grants.len() > grant_start {
                build.unique_radius_jewel_sockets.insert(gid);
            }
            let before = packets.len();
            packets.retain(|p| !p.slots.is_empty());
            import.decoded -= before - packets.len();
        }
        let base_limited = jewel_base.is_some_and(|b| pack.jewel_limits.contains_key(&b.id));
        if packets.is_empty() && (jewel_unique_name.is_some() || base_limited) {
            packets.push(SourcePacket {
                instance_id: crate::types::SourceInstanceId(format!("wg_tree_jewel:{gid}:meta")),
                domain: SourceDomain::Item {
                    slot: SlotKind::Jewel,
                    is_local_section: false,
                },
                slots: Vec::new(),
                provenance: crate::types::Provenance {
                    entity_id: jewel_base.map(|b| b.id.clone()).unwrap_or_default(),
                    unique: jewel_unique,
                    unique_name: jewel_unique_name.map(String::into_boxed_str),
                    ..Default::default()
                },
            });
        }
    }
    for (gid, (packets, anoints)) in jewels {
        if !packets.is_empty() {
            build.socketed_jewels.push((gid, packets));
        }
        if !anoints.is_empty() {
            build.socketed_jewel_anoints.push((gid, anoints));
        }
    }
    for (active, condition) in [
        (ruby && emerald, ConditionKey::HasRubyEmerald),
        (emerald && sapphire, ConditionKey::HasEmeraldSapphire),
        (ruby && sapphire, ConditionKey::HasRubySapphire),
    ] {
        if active {
            build.scenario.conditions.insert(condition);
        }
    }

    // WeGame reports the displayed level, including any bonus from linked supports.
    for (si, mut skill) in share.skills.into_iter().enumerate() {
        // Equipment grants reappear in skills with null inventory coordinates.
        // Match entire copies one to one, keeping active grants first on ties.
        strip_null_coordinates(&mut skill);
        let mut free_grant = None;
        if let Some((active, inactive)) = grants.get_mut(&skill) {
            if let Some(index) = active.pop() {
                free_grant = free_amulets.get(&index).map(|base| (index, *base));
            } else if *inactive > 0 {
                *inactive -= 1;
                continue;
            }
        }
        for (i, item) in std::iter::once(&skill)
            .chain(array_field(&skill, "socketedItems"))
            .enumerate()
        {
            let name = item_name(item);
            let (support, id) = match (i != 0, item["support"].as_bool()) {
                (false, _) => (false, import.resolve_skill(&name, false)),
                (true, Some(sup)) => (sup, import.resolve_skill(&name, sup)),
                (true, None) => match import.resolve_skill(&name, true) {
                    Some(id) => (true, Some(id)),
                    None => match import.resolve_skill(&name, false) {
                        Some(id) => (false, Some(id)),
                        None => (true, None),
                    },
                },
            };
            let Some(id) = id else {
                if i == 0 {
                    import
                        .unsupported
                        .log0(format!("wg_skill:{si}"), name, "unknown_skill");
                    break;
                }
                let why = if support {
                    "unknown_linked_support"
                } else {
                    "unknown_secondary_skill"
                };
                import
                    .unsupported
                    .log0(format!("wg_subgem:{si}:{}", i - 1), name, why);
                continue;
            };
            let [level, quality] = prop_nums(item, [5, 6]);
            let mut level = level.map(|v| v.clamp(1., 40.) as u16);
            if i == 0 && level.is_none_or(|lv| lv <= 1) {
                level = granted_levels.get(&name).copied().or(level);
            }
            let level = level
                .unwrap_or(if i == 0 { 20 } else { 1 })
                .saturating_sub(support_granted_level_bonus(item))
                .max(1);
            let quality = quality.unwrap_or_default().clamp(0., 30.) as u16;
            let mut gem = Gem::new(id, level, quality, support);
            gem.name_spec = name;
            gem.corrupted = item["corrupted"] == true;
            if i == 0 {
                let group = meta.add_group(gem);
                if let Some((index, base)) = free_grant
                    && base.granted_skills.iter().any(|s| s == id)
                {
                    group.source = Some(format!("Item:wg_{index}"));
                    group.slot = Some("Amulet".into());
                }
            } else {
                meta.skill_groups.last_mut().unwrap().gems.push(gem);
            }
        }
    }
    // No main group is marked in the share. Prefer a damaging skill, then links and level.
    let best = meta
        .skill_groups
        .iter()
        .enumerate()
        .max_by_key(|(_, group)| {
            let gem = &group.gems[0];
            let set = pack.primary_skill_set(&gem.skill_id).unwrap();
            let direct = !has_ci(&set.skill_types, "Meta")
                && !set.is_buff(pack.find_skill_level(&gem.skill_id, 0, gem.level), true);
            let hit = has_ci(&set.skill_types, "Hit") || has_ci(&set.skill_types, "DamageOverTime");
            (
                direct && hit,
                direct,
                group.gems.iter().filter(|g| g.is_support).count(),
                gem.level,
            )
        })
        .map(|(i, _)| i + 1);
    let counts = (import.decoded, import.unmatched);
    build.import_unsupported = import.unsupported;
    meta.project_skills(&mut build, Some(pack), best, true);
    let main = build.skill_level.as_ref().map_or_default(|g| g.0.clone());
    build.allocated_passives.sort_unstable();
    build.allocated_passives.dedup();
    Ok(ImportedBuild {
        summary: meta.summary(&build, main, counts),
        meta: Some(meta),
        build,
    })
}
