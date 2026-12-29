//! Lean, pure-Rust WeGame PoE2 share JSON importer (`format: "wegame", version: 1`).
//!
//! Zero networking, zero Python, zero Chinese->English re-serialization: decodes
//! `zh-CN` item/jewel lines directly through [`ClipboardDecoder`] + [`LocalePack`]
//! and resolves bases, gems, passives, and `PassiveJewel_<n>` sockets from [`GamePack`].

use std::collections::{BTreeMap, btree_map::Entry};

use serde::Deserialize;
use serde_json::Value;

use crate::build_code::{ImportedBuild, is_redundant_local_header_stat};
use crate::build_document::{BuildMeta, Gem};
use crate::calc::BuildSpec;
use crate::clipboard::{ClipboardDecoder, LineDecode};
use crate::locale::LocalePack;
use crate::pack::{BaseItemRecord, GamePack};
use crate::resolve::{PktLog, UnsupLog, equipment, global_slot, has_ci};
use crate::rules::{ConditionKey, ScenarioVar, UnsupportedEntry};
use crate::types::{LocaleCode, SlotKind, SourceDomain, SourcePacket};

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
        ("Huntress", "女猎手", &["Amazon", "Ritualist"]),
        ("Druid", "德鲁伊", &["Oracle", "Shaman"]),
        ("Duelist", "决斗者", &["Knight", "Master at Arms"]),
        ("Shadow", "暗影", &["Infiltrator"]),
    ];
    let localized_id = zh_cn.and_then(|lp| {
        lp.ascendancies
            .iter()
            .find_map(|(id, name)| (name == trimmed).then_some(id))
    });
    let id = localized_id.map_or(trimmed, String::as_str);
    for &(class, zh, ascendancies) in ROLES {
        if trimmed.eq_ignore_ascii_case(class) || trimmed == zh {
            return (class.into(), String::new());
        }
        if let Some(&asc) = ascendancies.iter().find(|asc| id.eq_ignore_ascii_case(asc)) {
            return (class.into(), asc.into());
        }
    }
    if let Some(id) = localized_id {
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
fn clean_wegame_text(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars();
    while let Some(c) = chars.next() {
        match c {
            '[' | '<' => {
                let end = if c == '[' { ']' } else { '>' };
                let Some((inner, rest)) = chars.as_str().split_once(end) else {
                    out.push(c);
                    out.push_str(chars.as_str());
                    break;
                };
                chars = rest.chars();
                if c == '[' {
                    out.push_str(inner.rsplit('|').next().unwrap_or(inner));
                } else if let Some(body) = rest.strip_prefix('{') {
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

fn prop_nums<const N: usize>(item: &Value, kinds: [u64; N]) -> [Option<f64>; N] {
    let mut values = [None; N];
    for prop in array_field(item, "properties") {
        if let Some(kind) = prop["type"].as_u64()
            && let Some(i) = kinds.iter().position(|&n| n == kind)
            && values[i].is_none()
        {
            values[i] = prop["values"][0][0].as_str().and_then(leading_f64);
        }
    }
    values
}

fn support_granted_level_bonus(item: &Value) -> u16 {
    for p in array_field(item, "properties") {
        let name = clean_wegame_text(str_field(p, "name"));
        if name.contains("由辅助宝石增加") || name.to_ascii_lowercase().contains("from support")
        {
            if let Some(n) = p["values"][0][0].as_str().and_then(leading_f64) {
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

struct WeGameImport<'a> {
    pack: &'a GamePack,
    decoder: &'a ClipboardDecoder,
    localized_ids: BTreeMap<&'a str, Vec<&'a str>>,
    passive_by_name: BTreeMap<&'a str, u32>,
    passive_by_id: BTreeMap<&'a str, u32>,
    jewel_slot_gid: BTreeMap<u32, u32>,
    unsupported: &'a mut Vec<UnsupportedEntry>,
    decoded: usize,
    unmatched: usize,
}

impl<'a> WeGameImport<'a> {
    fn new(
        pack: &'a GamePack,
        zh_cn: Option<&'a LocalePack>,
        decoder: &'a ClipboardDecoder,
        unsupported: &'a mut Vec<UnsupportedEntry>,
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
            unsupported,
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

    fn resolve_base(&self, name: &str, slot_pat: &str) -> Option<&'a BaseItemRecord> {
        let outside_slot = |b: &&BaseItemRecord| !b.id.contains(slot_pat);
        self.localized_ids
            .get(name)
            .into_iter()
            .flatten()
            .filter_map(|id| self.pack.base_item(id))
            .min_by_key(outside_slot)
            .or_else(|| {
                self.pack
                    .base_items
                    .iter()
                    .filter(|b| b.name.eq_ignore_ascii_case(name))
                    .min_by_key(outside_slot)
            })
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
        if !support && let Some((prefix, _)) = name.split_once(['：', ':']) {
            match prefix {
                "伙伴" => return matching("SummonBeastPlayer"),
                "灵体" | "灵魂水晶" => return matching("SummonSpectrePlayer"),
                _ => {}
            }
        }
        let effects = &self.pack.gem_effects;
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

    fn decode_mod_lines<'s>(
        &mut self,
        lines: impl IntoIterator<Item = &'s str>,
        slot: SlotKind,
        prefix: &str,
        (has_augments, spirit): (bool, f64),
        packets: &mut Vec<SourcePacket>,
        anoints: &mut Vec<u32>,
    ) -> Result<(), String> {
        let decode = |text: &str| -> Result<_, String> {
            if text.is_ascii() {
                return self.decoder.decode_block(text, LocaleCode::En, slot);
            }
            let mut lines = self.decoder.decode_block(text, LocaleCode::ZhCn, slot)?;
            // Separators are skipped by the decoder. Retry only its unmatched text.
            for line in &mut lines {
                if let LineDecode::Unmatched { raw_line } = line {
                    let locale = if raw_line.is_ascii() {
                        LocaleCode::En
                    } else {
                        LocaleCode::ZhTw
                    };
                    *line = self.decoder.decode_line(raw_line, locale, slot);
                }
            }
            Ok(lines)
        };
        let mut to_decode = Vec::new();
        for raw in lines {
            if raw.contains('\n') {
                let joined = clean_wegame_text(&raw.replace('\n', " "));
                if !joined.is_empty()
                    && let Ok(res) = decode(&joined)
                    && matches!(res.as_slice(), [LineDecode::Resolved(_)])
                {
                    to_decode.push(joined);
                    continue;
                }
            }
            for sub in raw.split('\n') {
                let line = clean_wegame_text(sub);
                if line.is_empty() {
                    continue;
                }
                // Named sockets supply Bonded stats at evaluation time.
                if has_augments
                    && line.split_once([':', '：']).is_some_and(|(tag, _)| {
                        matches!(tag, "纽带" | "羁绊" | "羈絆")
                            || tag.eq_ignore_ascii_case("Bonded")
                    })
                {
                    continue;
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
                    SlotKind::Jewel => self.resolve_passive_by_name(&line),
                    _ => None,
                }) {
                    anoints.push(gid);
                    continue;
                }
                to_decode.push(line);
            }
        }
        if to_decode.is_empty() {
            return Ok(());
        }
        let block = to_decode.join("\n");
        let mut local = Vec::new();
        let mut global = Vec::new();
        for result in decode(&block)? {
            let (line, code, reason) = match result {
                LineDecode::Resolved(c) => {
                    for s in c.slots {
                        if is_redundant_local_header_stat(&s.stat_id, None, spirit) {
                            continue;
                        }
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
            self.unsupported
                .log0(format!("{prefix}:{code}:{}", self.unmatched), line, reason);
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

fn item_mods(item: &Value) -> [impl Iterator<Item = &str>; 2] {
    const FIELDS: [&[&str]; 2] = [
        &[
            "implicitMods",
            "enchantMods",
            "fracturedMods",
            "desecratedMods",
            "mutatedMods",
            "explicitMods",
            "craftedMods",
        ],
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

fn weapon_set(inv: &str) -> Option<u8> {
    match inv {
        "Weapon" | "Offhand" => Some(1),
        "Weapon2" | "Offhand2" => Some(2),
        "Weapon3" | "Offhand3" => Some(3),
        _ => None,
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
        "Flask" => Some((SlotKind::Flask, "/Flasks/")),
        "Chakra" => Some((SlotKind::Jewellery, "")),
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

    let mut import = WeGameImport::new(pack, zh_cn, decoder, &mut build.import_unsupported);
    for (gid_str, ov) in &share.talent_tree.skill_overrides {
        let Ok(gid) = gid_str.parse::<u32>() else {
            continue;
        };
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
        import.decode_mod_lines(
            array_field(ov, "stats").iter().filter_map(Value::as_str),
            SlotKind::Jewellery,
            &format!("wg_override:{gid}"),
            (false, 0.),
            &mut build.packets,
            &mut Vec::new(),
        )?;
    }

    let mut granted_levels = BTreeMap::new();
    let mut corrupted_items = 0usize;
    for (i, item) in share.equipments.iter().enumerate() {
        let inv = str_field(item, "inventoryId");
        let binding = match weapon_set(inv) {
            Some(ws) if ws != active_ws => continue,
            Some(_) if inv.starts_with("Weapon") => Some((SlotKind::WeaponMain, "/Weapons/")),
            Some(_) => Some((SlotKind::WeaponOff, "")),
            None => shared_slot(inv),
        };
        collect_granted_skill_levels(item, &mut granted_levels);
        let Some((mut slot, pat)) = binding else {
            continue;
        };
        let base_name = item_name(item);
        let base = import.resolve_base(&base_name, pat);
        if slot == SlotKind::Flask && base.is_some_and(|b| b.id.contains("Charm")) {
            slot = SlotKind::Charm;
        }
        let mod_slot = base.map_or(slot, |b| equipment::mod_slot(b, slot));
        // The last four values are armour, evasion, energy shield and block in build order.
        let [quality, spirit, defences @ ..] =
            prop_nums(item, [6, 25, 16, 17, 18, 15]).map(Option::unwrap_or_default);
        if inv != "Chakra" {
            if let Some(b) = base {
                build.equipped_bases.push((slot, b.id.clone()));
                equipment::record_defences(
                    b,
                    &mut build.item_armour_overrides,
                    slot,
                    defences,
                    0.,
                    quality,
                );
                if spirit > 0. {
                    build.packets.push_src(
                        format!("wg_spirit:{i}:{inv}"),
                        SourceDomain::Item {
                            slot: mod_slot,
                            is_local_section: false,
                        },
                        vec![global_slot("base_spirit", spirit)],
                    );
                }
            } else {
                import.unsupported.log0(
                    format!("wg_base:{i}:{inv}"),
                    base_name,
                    "unknown_base_item",
                );
            }
        }
        let utility = matches!(slot, SlotKind::Flask | SlotKind::Charm);
        if !utility && item["corrupted"] == true {
            corrupted_items += 1;
        }
        if quality > 0. && slot.is_weapon() {
            build.weapon_quality[usize::from(slot == SlotKind::WeaponOff)] = quality;
        }
        let mut runes = Vec::new();
        for (si, sub) in array_field(item, "socketedItems").iter().enumerate() {
            if sub["frameType"] == 4 || sub["frameTypeId"] == "Gem" {
                continue;
            }
            let name = item_name(sub);
            let socket = import.resolve_base(&name, "/Jewels/");
            if socket.is_some_and(|b| b.id.contains("/Jewels/")) {
                import.decode_mod_lines(
                    item_mods(sub).into_iter().flatten(),
                    SlotKind::Jewel,
                    &format!("wg_gear_jewel:{i}:{si}"),
                    (false, 0.),
                    &mut build.packets,
                    &mut build.allocated_passives,
                )?;
            } else if !utility {
                runes.push(socket.map_or(name, |b| b.name.clone()));
            }
        }
        let start = build.packets.len();
        let unique = item["frameType"]
            .as_u64()
            .or_else(|| item["frameTypeId"].as_u64())
            .map(|n| matches!(n, 3 | 9));
        let ring = ["Ring", "Ring2", "Ring3"]
            .iter()
            .position(|&id| inv == id)
            .map(|i| i as u8 + 1);
        for (suffix, mods) in ["", ":rune"].into_iter().zip(item_mods(item)) {
            let from = build.packets.len();
            import.decode_mod_lines(
                mods,
                mod_slot,
                &format!("wg_item:{i}:{inv}{suffix}"),
                (!runes.is_empty(), spirit),
                &mut build.packets,
                &mut build.allocated_passives,
            )?;
            for packet in &mut build.packets[from..] {
                packet.provenance.unique = unique;
                packet.provenance.ring = ring;
                packet.provenance.mod_tags = (!suffix.is_empty()).then(|| "".into());
            }
        }
        if let Some(p) = build.packets.get_mut(start)
            && !runes.is_empty()
        {
            p.provenance.augments = Some(Box::new(crate::Augments::new(runes)));
        }
        if let Some(base) = base {
            crate::resolve::attach_item(
                &mut build.flask_quality,
                &mut build.packets[start..],
                base,
                quality as u16,
                item["x"]
                    .as_u64()
                    .filter(|x| slot == SlotKind::Charm && (2..=7).contains(x))
                    .map(|x| ((x - 1) as u8, unique)),
            );
        }
    }
    if corrupted_items > 0 {
        build
            .scenario
            .vars
            .insert(ScenarioVar::CorruptedItems, corrupted_items as f64);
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
    for (ji, entry) in jewel_arr.iter().enumerate() {
        let sock_id = str_field(entry, "socket_id");
        let slot_idx = sock_id
            .strip_prefix("PassiveJewel_")
            .and_then(|n| n.parse::<u32>().ok());
        let Some(&gid) = slot_idx.and_then(|n| import.jewel_slot_gid.get(&n)) else {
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
        let (packets, anoints) = socket.insert((Vec::new(), Vec::new()));
        let lines: Vec<_> = if let Some(descriptions) = jewel["mod_descriptions"].as_array() {
            descriptions
                .iter()
                .flat_map(|md| array_field(md, "values"))
                .filter_map(Value::as_str)
                .collect()
        } else {
            item_mods(jewel).into_iter().flatten().collect()
        };
        import.decode_mod_lines(
            lines,
            SlotKind::Jewel,
            &format!("wg_tree_jewel:{gid}"),
            (false, 0.),
            packets,
            anoints,
        )?;
    }
    for (gid, (packets, anoints)) in jewels {
        if !packets.is_empty() {
            build.socketed_jewels.push((gid, packets));
        }
        if !anoints.is_empty() {
            build.socketed_jewel_anoints.push((gid, anoints));
        }
    }

    // WeGame reports the displayed level, including any bonus from linked supports.
    for (si, skill) in share.skills.iter().enumerate() {
        for (i, item) in std::iter::once(skill)
            .chain(array_field(skill, "socketedItems"))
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
                meta.add_group(gem);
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
