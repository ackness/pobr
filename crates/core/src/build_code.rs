//! Minimal, bounds-checked PoB Build Code decoder (URL-safe Base64 + zlib + lean XML).
//! Enforces pre-allocation compressed and decompressed caps; zero `quick-xml` or `base64` deps.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;

use flate2::read::ZlibDecoder;
use serde::{Deserialize, Serialize};

use crate::calc::BuildSpec;
use crate::clipboard::{ClipboardDecoder, LineDecode};
use crate::pack::GamePack;
use crate::resolve::{PktLog, UnsupLog, global_slot, has_ci};
use crate::rules::{ConditionKey, ScenarioVar, UnsupportedEntry};
use crate::types::{LocaleCode, SlotKind, SourceDomain, SourcePacket};

pub const MAX_ENCODED_BYTES: usize = 512 * 1024;
pub const MAX_DECODED_BYTES: usize = 4 * 1024 * 1024;
const MAX_MOD_LINE_BYTES: usize = 4 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DecodedBuildCode {
    pub level: u8,
    pub class_name: String,
    pub ascendancy_name: String,
    pub passive_nodes: Vec<u32>,
    pub raw_items: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportSummary {
    pub level: u8,
    pub class_name: String,
    pub ascendancy_name: String,
    pub main_skill: String,
    pub passive_count: usize,
    pub equipped_bases_count: usize,
    pub decoded_item_packets: usize,
    pub unmatched_item_lines: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ImportedBuild {
    pub build: BuildSpec,
    pub summary: ImportSummary,
}

#[derive(Debug, Default)]
struct ItemHeaderInfo {
    armour: f64,
    evasion: f64,
    es: f64,
    block: f64,
    quality: f64,
    catalyst: String,
    catalyst_quality: f64,
    selected_variant: Option<u32>,
    filled_sockets: usize,
}

const ITEM_HEADER_KEYS: &str = concat!(
    "Rarity|Unique ID|Item Level|Quality|Sockets|LevelReq|Implicits|Variant|Selected Variant|",
    "Has Alt Variant|League|Radius|Limited to|Armour|ArmourBasePercentile|Evasion|",
    "Evasion Rating|EvasionBasePercentile|Energy Shield|EnergyShieldBasePercentile|Ward|",
    "Runic Ward|Spirit|Block Chance|Charm Slots|Catalyst|CatalystQuality|Base Type Id|",
    "Physical Damage|Elemental Damage|Chaos Damage|Critical Strike Chance|Attacks per Second|",
    "Weapon Range|Crafted|Prefix|Suffix|Rune"
);

fn is_item_header_line(line: &str) -> bool {
    if let Some((key, _)) = line.split_once(':') {
        return ITEM_HEADER_KEYS.split('|').any(|k| k == key);
    }
    matches!(
        line,
        "Corrupted" | "Mirrored" | "Unidentified" | "Sanctified" | "Foil" | "Twice Corrupted"
    )
}

fn inflate_build_xml(code: &str) -> Result<String, String> {
    let trimmed = code.trim();
    (!trimmed.is_empty()).ok_or("empty build code")?;
    (trimmed.len() <= MAX_ENCODED_BYTES)
        .ok_or_else(|| format!("build code exceeds {MAX_ENCODED_BYTES} bytes"))?;

    let compressed = decode_base64_urlsafe(trimmed)?;
    let mut decoder = ZlibDecoder::new(compressed.as_slice()).take(MAX_DECODED_BYTES as u64 + 1);
    let mut xml_bytes = Vec::new();
    decoder
        .read_to_end(&mut xml_bytes)
        .map_err(|e| format!("invalid zlib payload: {e}"))?;
    (xml_bytes.len() <= MAX_DECODED_BYTES)
        .ok_or_else(|| format!("decompressed build XML exceeds {MAX_DECODED_BYTES} bytes"))?;
    String::from_utf8(xml_bytes).map_err(|_| "build XML is not valid UTF-8".to_owned())
}

/// Decodes a PoB URL-safe Base64 + zlib build code with strict size limits.
pub fn decode_build_code(code: &str) -> Result<DecodedBuildCode, String> {
    let xml = inflate_build_xml(code)?;
    let mut d = parse_minimal_pob_xml(&xml)?;
    d.raw_items = iter_items(&xml)?.into_iter().map(|(_, t)| t).collect();
    Ok(d)
}

/// Imports a PoB URL-safe Base64 + zlib build code into a live `BuildSpec` + `ImportSummary`.
pub fn import_build_code(
    code: &str,
    pack: Option<&GamePack>,
    decoder: Option<&ClipboardDecoder>,
) -> Result<ImportedBuild, String> {
    let xml = inflate_build_xml(code)?;
    let decoded = parse_minimal_pob_xml(&xml)?;
    let items_by_id: BTreeMap<String, String> = iter_items(&xml)?
        .into_iter()
        .filter_map(|(id, t)| Some((id?, t)))
        .collect();
    let (scenario, enable_bonded_mods, quest_lines) = parse_pob_config(&xml);
    let parsed_skills = parse_skills(&xml, pack);
    let (raw_equipped, ring_pair, slot_jewels) =
        parse_equipped_slots(&xml, parsed_skills.effective_weapon_set);
    let (mut equipped_slots, mut seen_item_ids, mut dup_item_unsup) =
        (Vec::new(), BTreeSet::new(), Vec::new());
    for (slot, pat, item_id) in raw_equipped {
        if !seen_item_ids.insert(item_id.clone()) {
            let (i, s) = (
                format!("slot_item_dup:{item_id}"),
                format!("item_id:{item_id}"),
            );
            dup_item_unsup.log0(i, s, "duplicate_item_ref");
        } else {
            equipped_slots.push((slot, pat, item_id));
        }
    }
    if let Some((r1, r2)) = ring_pair
        && r1 != r2
    {
        let is_kt = |id: &str| {
            items_by_id
                .get(id)
                .is_some_and(|t| t.contains("Reflects opposite Ring"))
        };
        if is_kt(&r1) != is_kt(&r2) {
            equipped_slots.push((
                SlotKind::Jewellery,
                "/Rings/",
                if is_kt(&r1) { r2 } else { r1 },
            ));
        }
    }
    let skill_level = (!parsed_skills.main.sid.is_empty())
        .then(|| (parsed_skills.main.sid.clone(), parsed_skills.main.level));
    let mut build = BuildSpec {
        level: decoded.level,
        class_name: decoded.class_name.clone(),
        base_life: 28.0 + f64::from(decoded.level) * 12.0,
        base_mana: 34.0 + f64::from(decoded.level) * 4.0,
        weapons: Vec::new(),
        skip_base_implicits: true,
        allocated_passives: decoded.passive_nodes.clone(),
        skill_level,
        skill_quality: parsed_skills.main.quality,
        skill_set_index: parsed_skills.main.set_index,
        linked_supports: parsed_skills.supports,
        linked_support_levels: parsed_skills.support_levels,
        active_buffs: parsed_skills.active_buffs,
        active_buff_qualities: parsed_skills.active_buff_qualities,
        active_minion: parsed_skills
            .main
            .minion
            .map(|(m, sk)| (m, parsed_skills.main.level, sk)),
        import_unsupported: parsed_skills.import_unsupported,
        scenario,
        ..BuildSpec::default()
    };
    if let Some(ck) = [ConditionKey::WeaponSetOne, ConditionKey::WeaponSetTwo]
        .get(parsed_skills.effective_weapon_set)
    {
        build.scenario.conditions.insert(*ck);
    }

    // Bind passive-tree attribute selections and variant overrides by node graph_id.
    let mut attr_map = BTreeMap::new();
    parse_attribute_overrides(&xml, &mut attr_map, &mut build.import_unsupported);
    build.passive_attribute_choices = attr_map.into_iter().collect();
    build.passive_variant_overrides = iter_spec_tags(&xml, "Overrides", "VariantOverride")
        .filter_map(|t| Some((parse_attr(t, "nodeId")?, parse_attr(t, "effectId")?)))
        .collect();

    build.import_unsupported.append(&mut dup_item_unsup);
    let mut sink = ItemDecodeSink {
        pack,
        decoder,
        main_skill_name: &parsed_skills.main.name,
        has_skill_level: build.skill_level.is_some(),
        bonded: enable_bonded_mods,
        decoded_item_packets: 0,
        unmatched_item_lines: 0,
        unsupported: &mut build.import_unsupported,
    };

    // Decode equipped items in the active ItemSet.
    let mut total_socketed_runes = 0usize;
    for (slot, base_pat, item_id) in equipped_slots {
        let Some(raw_text) = items_by_id.get(item_id.as_str()).map(String::as_str) else {
            sink.unsupported.log0(
                format!("slot_item:{item_id}"),
                format!("item_id:{item_id}"),
                "missing_item_ref",
            );
            continue;
        };
        let hdr = extract_item_header_info(raw_text);
        let mut decode_slot = slot;
        if let Some(p) = pack {
            if let Some(br) = sink.resolve_base(p, raw_text, false, format!("slot_base:{item_id}"))
            {
                if !base_matches_pat(br, base_pat) {
                    sink.unsupported.log0(
                        format!("slot_mismatch:{item_id}"),
                        &br.id,
                        "slot_mismatch",
                    );
                    continue;
                }
                if hdr.armour + hdr.evasion + hdr.es + hdr.block > 0.0 {
                    build.item_armour_overrides.push((
                        slot,
                        br.id.clone(),
                        [hdr.armour, hdr.evasion, hdr.es, hdr.block],
                    ));
                }
                if slot == SlotKind::WeaponOff {
                    decode_slot = [
                        ("/Quivers/", SlotKind::Quiver),
                        ("/Shields/", SlotKind::Shield),
                        ("/Foci/", SlotKind::Armour),
                        ("/Focii/", SlotKind::Armour),
                        ("/Sceptres/", SlotKind::Jewellery),
                    ]
                    .into_iter()
                    .find_map(|(k, s)| br.id.contains(k).then_some(s))
                    .unwrap_or(slot);
                }
                build.equipped_bases.push((slot, br.id.clone()));
            }
        } else {
            build.base_armour += hdr.armour;
            build.base_evasion += hdr.evasion;
            build.base_es += hdr.es;
            if hdr.block > 0.0 && matches!(slot, SlotKind::Shield | SlotKind::WeaponOff) {
                build.base_block_chance = build.base_block_chance.max(hdr.block);
            }
        }
        if !matches!(slot, SlotKind::Jewel | SlotKind::Flask | SlotKind::Charm) {
            total_socketed_runes += hdr.filled_sockets;
        }
        if hdr.quality > 0.0 && matches!(slot, SlotKind::WeaponMain | SlotKind::WeaponOff) {
            build.weapon_quality[usize::from(slot == SlotKind::WeaponOff)] = hdr.quality;
        }
        let dst = (&mut build.allocated_passives, &mut build.packets);
        sink.decode_item((raw_text, decode_slot, &item_id), &hdr, dst)?;
    }
    if total_socketed_runes > 0 {
        build
            .scenario
            .vars
            .insert(ScenarioVar::SocketedRunes, total_socketed_runes as f64);
    }

    let (mut jewel_map, mut jewel_anoints, mut seen_sockets) = (
        BTreeMap::<u32, Vec<SourcePacket>>::new(),
        BTreeMap::<u32, Vec<u32>>::new(),
        BTreeMap::<u32, String>::new(),
    );
    let tree_sockets = iter_spec_tags(&xml, "Sockets", "Socket").filter_map(|t| {
        let id = extract_attr(t, "itemId").filter(|id| !id.is_empty() && id.as_ref() != "0")?;
        Some((parse_attr::<u32>(t, "nodeId"), id.into_owned()))
    });
    for (opt_node, item_id) in tree_sockets.chain(slot_jewels) {
        let Some(node_id) = opt_node else {
            let s = format!("item_id:{item_id}");
            sink.unsupported
                .log0(format!("slot_jewel:{item_id}"), s, "slot_mismatch");
            continue;
        };
        let mut fail_j = |tag, stat, r| {
            let id = format!("socket_jewel_{tag}:{node_id}:{item_id}");
            sink.unsupported.log0(id, stat, r);
        };
        if let Some(prev) = seen_sockets.get(&node_id) {
            if prev != &item_id {
                fail_j(
                    "dup",
                    format!("node_id:{node_id}"),
                    "duplicate_jewel_socket",
                );
            }
            continue;
        }
        if !seen_item_ids.insert(item_id.clone()) {
            fail_j(
                "item_dup",
                format!("item_id:{item_id}"),
                "duplicate_item_ref",
            );
            continue;
        }
        seen_sockets.insert(node_id, item_id.clone());
        let Some(raw_text) = items_by_id.get(item_id.as_str()).map(String::as_str) else {
            fail_j("item", format!("item_id:{item_id}"), "missing_item_ref");
            continue;
        };
        let hdr = extract_item_header_info(raw_text);
        let j_inst = format!("socket_jewel_base:{node_id}:{item_id}");
        if let Some(p) = pack
            && sink.resolve_base(p, raw_text, true, j_inst).is_none()
        {
            continue;
        }
        let mut gids = Vec::new();
        let pkts = jewel_map.entry(node_id).or_default();
        sink.decode_item(
            (raw_text, SlotKind::Jewel, &item_id),
            &hdr,
            (&mut gids, pkts),
        )?;
        if !gids.is_empty() {
            jewel_anoints.entry(node_id).or_default().extend(gids);
        }
    }
    build.socketed_jewels = jewel_map.into_iter().collect();
    build.socketed_jewel_anoints = jewel_anoints.into_iter().collect();

    if !quest_lines.is_empty() {
        let q = quest_lines.join("\n");
        let meta = (SlotKind::Jewellery, "config_quest", "quest_reward");
        sink.decode_lines(&q, meta, None, &mut build.packets)?;
    }
    Ok(ImportedBuild {
        summary: ImportSummary {
            decoded_item_packets: sink.decoded_item_packets,
            unmatched_item_lines: sink.unmatched_item_lines,
            level: decoded.level,
            class_name: decoded.class_name,
            ascendancy_name: decoded.ascendancy_name,
            main_skill: parsed_skills.main.name,
            passive_count: build.allocated_passives.len(),
            equipped_bases_count: build.equipped_bases.len(),
        },
        build,
    })
}

struct ItemDecodeSink<'a> {
    pack: Option<&'a GamePack>,
    decoder: Option<&'a ClipboardDecoder>,
    main_skill_name: &'a str,
    has_skill_level: bool,
    bonded: bool,
    decoded_item_packets: usize,
    unmatched_item_lines: usize,
    unsupported: &'a mut Vec<UnsupportedEntry>,
}

impl<'a> ItemDecodeSink<'a> {
    fn resolve_base(
        &mut self,
        p: &'a GamePack,
        raw_text: &str,
        jewel_only: bool,
        inst: String,
    ) -> Option<&'a crate::pack::BaseItemRecord> {
        let bn = extract_item_base_name(raw_text);
        let rec = bn
            .and_then(|n| {
                p.base_items
                    .iter()
                    .find(|b| b.name.eq_ignore_ascii_case(n) || b.id == n)
                    .or_else(|| {
                        let lo = raw_text
                            .contains("Rarity: MAGIC")
                            .then(|| format!(" {} ", n.to_ascii_lowercase()))?;
                        p.base_items
                            .iter()
                            .filter(|b| {
                                !b.name.is_empty()
                                    && lo.contains(&format!(" {} ", b.name.to_ascii_lowercase()))
                            })
                            .max_by_key(|b| b.name.len())
                    })
            })
            .filter(|b| !jewel_only || b.id.contains("/Jewels/"));
        if rec.is_none() {
            self.unsupported
                .log0(inst, bn.unwrap_or("missing_base_name"), "unknown_base_item");
        }
        rec
    }

    fn push_anoints(&mut self, anoints: &[String], dst: &mut Vec<u32>) {
        for t in anoints {
            let Some(p) = self.pack else {
                self.unsupported
                    .log0(format!("anoint:{t}"), t, "missing_game_pack");
                continue;
            };
            let hit = p
                .passives
                .iter()
                .find(|n| (n.is_notable || n.is_keystone) && n.name.eq_ignore_ascii_case(t));
            match hit {
                Some(n) if !dst.contains(&n.graph_id) => dst.push(n.graph_id),
                Some(_) => {}
                None => self
                    .unsupported
                    .log0(format!("anoint:{t}"), t, "unknown_anoint_notable"),
            }
        }
    }

    fn push(
        &mut self,
        dst: &mut Vec<SourcePacket>,
        id: String,
        dom: &SourceDomain,
        slots: Vec<crate::types::StatSlot>,
    ) {
        if !slots.is_empty() {
            self.decoded_item_packets += 1;
            let pid = format!("{id}_{}", self.decoded_item_packets);
            dst.push_src(pid, dom.clone(), slots);
        }
    }

    fn decode_lines(
        &mut self,
        text: &str,
        (slot, prefix, reason_kind): (SlotKind, &str, &str),
        hdr_filter: Option<&ItemHeaderInfo>,
        out_packets: &mut Vec<SourcePacket>,
    ) -> Result<(), String> {
        if text.is_empty() {
            return Ok(());
        }
        let Some(dec) = self.decoder else {
            self.unmatched_item_lines += text.lines().count();
            self.unsupported
                .log0(prefix, "clipboard_decoder", "missing_clipboard_decoder");
            return Ok(());
        };
        let dom = SourceDomain::Clipboard {
            locale: LocaleCode::En,
            slot,
        };
        for (li, line) in dec
            .decode_block(text, LocaleCode::En, slot)?
            .into_iter()
            .enumerate()
        {
            let (raw, pfx) = match line {
                LineDecode::Resolved(mut cand) => {
                    if let Some(h) = hdr_filter {
                        cand.slots
                            .retain(|s| !is_redundant_local_armour_stat(&s.stat_id, h));
                    }
                    self.push(out_packets, format!("{prefix}_{li}"), &dom, cand.slots);
                    continue;
                }
                LineDecode::Ambiguous { raw_line, .. } => (raw_line, "ambiguous"),
                LineDecode::Unmatched { raw_line } => (raw_line, "unmatched"),
            };
            self.unmatched_item_lines += 1;
            let (i, r) = (format!("{prefix}_{li}"), format!("{pfx}_{reason_kind}"));
            self.unsupported.log0(i, raw, r);
        }
        Ok(())
    }

    fn decode_item(
        &mut self,
        (raw_text, slot, item_id): (&str, SlotKind, &str),
        hdr: &ItemHeaderInfo,
        (anoint_dst, out_packets): (&mut Vec<u32>, &mut Vec<SourcePacket>),
    ) -> Result<(), String> {
        let (clean_mods, anoints) = parse_item_mods_and_anoints(raw_text, hdr, self.bonded);
        self.push_anoints(&anoints, anoint_dst);
        if clean_mods.is_empty() {
            return Ok(());
        }
        let item_dom = SourceDomain::Item {
            slot,
            is_local_section: false,
        };
        let filtered_mods;
        let mods_for_decoder = if let Some(pack) = self.pack {
            let (has_sl, main_sn) = (self.has_skill_level, self.main_skill_name);
            let (mut legacy_pct, mut legacies, mut uniq, mut rem) = (
                0.0_f64,
                Vec::<&[(String, i32)]>::new(),
                BTreeSet::new(),
                Vec::new(),
            );
            let find_grant = |k: &str| {
                pack.named_grants
                    .binary_search_by(|(g, _)| g.as_str().cmp(k))
                    .ok()
                    .map(|i| pack.named_grants[i].1.as_slice())
            };
            let mut push_slots = |tag: &str, slots| {
                self.push(
                    out_packets,
                    format!("import_{tag}_{item_id}"),
                    &item_dom,
                    slots,
                );
            };
            for line in clean_mods.lines() {
                let t = line.trim();
                if let Some(pct) = t
                    .strip_prefix("All Mage's Legacies have ")
                    .and_then(|s| {
                        s.strip_suffix("% increased effect per duplicate Mage's Legacy you have")
                    })
                    .and_then(|s| s.parse::<f64>().ok())
                    .filter(|v| v.is_finite())
                {
                    legacy_pct = pct;
                } else if t.starts_with("Legacy of ")
                    && let Some(stats) = find_grant(t)
                {
                    legacies.push(stats);
                    uniq.insert(t);
                } else if let Some(rest) = t.strip_prefix("Grants ")
                    && let Some(stats) = find_grant(rest)
                {
                    push_slots(
                        "named_grant",
                        stats
                            .iter()
                            .map(|(s, v)| global_slot(s, f64::from(*v)))
                            .collect(),
                    );
                } else if has_sl
                    && !main_sn.is_empty()
                    && let Some((ns, rest)) = t
                        .strip_prefix('+')
                        .and_then(|s| s.split_once(" to Level of all "))
                    && let Some(target) = rest.strip_suffix(" Skills")
                    && target.eq_ignore_ascii_case(main_sn)
                    && let Ok(n) = ns.parse::<u8>()
                    && (1..=10).contains(&n)
                {
                    push_slots(
                        "prism",
                        vec![global_slot("all_skill_gem_level_+", f64::from(n))],
                    );
                } else {
                    rem.push(line);
                }
            }
            if !legacies.is_empty() {
                let mult =
                    (1.0 + (legacies.len() - uniq.len()) as f64 * legacy_pct / 100.0).max(0.0);
                let slots = legacies
                    .iter()
                    .flat_map(|s| s.iter())
                    .map(|(s, v)| {
                        let sc = f64::from(*v) * mult;
                        global_slot(s, (sc + sc.signum() * 1e-9).trunc())
                    })
                    .collect();
                push_slots("named_legacy", slots);
            }
            filtered_mods = rem.join("\n");
            filtered_mods.as_str()
        } else {
            clean_mods.as_str()
        };
        let has_hdr = matches!(
            slot,
            SlotKind::Armour | SlotKind::Shield | SlotKind::WeaponOff
        ) && (hdr.armour > 0.0 || hdr.evasion > 0.0 || hdr.es > 0.0);
        let pfx = format!("import_item_{item_id}");
        let meta = (slot, pfx.as_str(), "item_line");
        self.decode_lines(mods_for_decoder, meta, has_hdr.then_some(hdr), out_packets)
    }
}

fn is_redundant_local_armour_stat(s: &str, h: &ItemHeaderInfo) -> bool {
    const RULES: [(usize, &str); 3] = [
        (
            0,
            "physical_damage_reduction_rating|local_base_armour|armour_and_|armour_evasion_",
        ),
        (
            1,
            "evasion_rating|local_base_evasion|evasion_and_|armour_and_evasion|armour_evasion_",
        ),
        (2, "local_energy_shield|_and_energy_shield"),
    ];
    let vals = [h.armour, h.evasion, h.es];
    s.starts_with("local_")
        && RULES
            .iter()
            .any(|&(i, ks)| vals[i] > 0.0 && ks.split('|').any(|k| s.contains(k)))
}

fn pob_slot_spec(name: &str, swap: bool) -> Option<(SlotKind, &'static str)> {
    let (w1, w2) = (
        "*|/Sceptres/|/Wands/|/Staves/",
        "*|/Shields/|/Quivers/|/Foci/|/Focii/|/Sceptres/|/Wands/",
    );
    Some(match name {
        "Weapon 1" if !swap => (SlotKind::WeaponMain, w1),
        "Weapon 2" if !swap => (SlotKind::WeaponOff, w2),
        "Weapon 1 Swap" if swap => (SlotKind::WeaponMain, w1),
        "Weapon 2 Swap" if swap => (SlotKind::WeaponOff, w2),
        "Body Armour" => (SlotKind::Armour, "/BodyArmours/"),
        "Helmet" => (SlotKind::Armour, "/Helmets/"),
        "Gloves" => (SlotKind::Armour, "/Gloves/"),
        "Boots" => (SlotKind::Armour, "/Boots/"),
        "Shield" => (SlotKind::Shield, "/Shields/"),
        "Quiver" => (SlotKind::Quiver, "/Quivers/"),
        "Amulet" => (SlotKind::Jewellery, "/Amulets/"),
        "Ring 1" | "Ring 2" | "Ring 3" => (SlotKind::Jewellery, "/Rings/"),
        "Belt" => (SlotKind::Jewellery, "/Belts/"),
        "Arm 1" | "Arm 2" => (SlotKind::Jewellery, "/Incursion/Arm"),
        "Leg 1" | "Leg 2" => (SlotKind::Jewellery, "/Incursion/Leg"),
        s if s.starts_with("Flask") => (SlotKind::Flask, "/Flasks/!Charm"),
        s if s.starts_with("Charm") => (SlotKind::Charm, "/Flasks/FourCharm"),
        _ => return None,
    })
}

fn base_matches_pat(br: &crate::pack::BaseItemRecord, pat: &str) -> bool {
    let (pos, neg) = pat.split_once('!').unwrap_or((pat, ""));
    let ok = pos.split('|').any(|p| {
        if p == "*" {
            br.weapon.is_some()
        } else {
            br.id.contains(p)
        }
    });
    ok && (neg.is_empty() || !br.id.contains(neg))
}

/// Shared `<Item id="...">...</Item>` scanner stripping XML comments/PIs and decoding entities.
fn iter_items(xml: &str) -> Result<Vec<(Option<String>, String)>, String> {
    let (mut out, mut rest) = (Vec::new(), xml);
    while let Some(start) = find_xml_tag(rest, "Item", true) {
        let after = &rest[start..];
        let gt = find_tag_end(after).ok_or("unclosed <Item> opening tag in build XML")?;
        let body = &after[gt + 1..];
        let end = find_xml_tag(body, "</Item>", false)
            .ok_or("missing </Item> closing tag in build XML")?;
        let text = extract_xml_text(&body[..end]);
        let item_text = text.trim();
        if !item_text.is_empty() {
            out.push((
                extract_attr(&after[..=gt], "id").map(Cow::into_owned),
                item_text.to_owned(),
            ));
        }
        rest = &body[end + 7..];
    }
    Ok(out)
}

type EquippedSlots = (
    Vec<(SlotKind, &'static str, String)>,
    Option<(String, String)>,
    Vec<(Option<u32>, String)>,
);

fn parse_equipped_slots(xml: &str, weapon_set: usize) -> EquippedSlots {
    let Some(body) = active_set_body(xml, "Items", "activeItemSet", "ItemSet", false) else {
        return (Vec::new(), None, Vec::new());
    };
    let raw_slots: Vec<(String, String)> = iter_open_tags(body, "Slot")
        .filter_map(|tag| {
            let (name, id) = (extract_attr(tag, "name")?, extract_attr(tag, "itemId")?);
            (!id.is_empty() && id.as_ref() != "0").then(|| (name.into_owned(), id.into_owned()))
        })
        .collect();
    let find_ring = |r| {
        raw_slots
            .iter()
            .find(|(n, _)| n == r)
            .map(|(_, i)| i.clone())
    };
    let rings = find_ring("Ring 1").zip(find_ring("Ring 2"));
    let swap = weapon_set == 1
        && raw_slots
            .iter()
            .any(|(n, _)| n == "Weapon 1 Swap" || n == "Weapon 2 Swap");
    let (mut slots, mut jewels) = (Vec::new(), Vec::new());
    for (n, id) in raw_slots {
        if let Some(rest) = n.strip_prefix("Jewel") {
            jewels.push((rest.trim().parse::<u32>().ok(), id));
        } else if let Some((s, p)) = pob_slot_spec(&n, swap) {
            slots.push((s, p, id));
        }
    }
    (slots, rings, jewels)
}

fn iter_spec_tags<'a>(xml: &'a str, sec: &'a str, tag: &'a str) -> impl Iterator<Item = &'a str> {
    extract_active_spec(xml)
        .and_then(|(_, s)| iter_elements(s, sec).next())
        .into_iter()
        .flat_map(move |(_, b)| iter_open_tags(b, tag))
}

fn parse_attribute_overrides(
    xml: &str,
    out: &mut BTreeMap<u32, String>,
    unsupported: &mut Vec<UnsupportedEntry>,
) {
    let Some((tag, body)) = extract_active_spec(xml)
        .and_then(|(_, spec)| iter_elements(spec, "AttributeOverride").next())
    else {
        return;
    };
    let mut record =
        |u: &mut Vec<UnsupportedEntry>, id_str: &str, label: &str| match id_str.parse::<u32>() {
            Ok(gid)
                if out
                    .insert(gid, label.to_owned())
                    .is_some_and(|p| p != label) =>
            {
                let (i, s) = (
                    format!("attr_override:{gid}"),
                    format!("passive_attribute_override:{gid}"),
                );
                u.log(i, s, f64::from(gid), "conflicting_attribute_override");
            }
            Ok(_) => {}
            Err(_) => {
                let s = format!("attribute_override:{id_str}");
                u.log0(
                    "tree_attribute_overrides",
                    s,
                    "invalid_attribute_override_node",
                );
            }
        };
    for (attr, label) in [
        ("strNodes", "str"),
        ("dexNodes", "dex"),
        ("intNodes", "int"),
    ] {
        if let Some(l) = extract_attr(tag, attr) {
            l.split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .for_each(|tok| record(unsupported, tok, label));
        }
    }
    for otag in iter_open_tags(body, "other") {
        let (Some(dn), Some(id)) = (extract_attr(otag, "dn"), extract_attr(otag, "id")) else {
            continue;
        };
        match dn.as_ref() {
            "Defences" => record(unsupported, &id, "defences"),
            "Damage" => record(unsupported, &id, "damage"),
            "Cost Efficiency" => record(unsupported, &id, "cost_efficiency"),
            _ => unsupported.log0(
                "tree_attribute_overrides",
                format!("attribute_override:{dn}"),
                "unknown_attribute_override_choice",
            ),
        }
    }
}

fn parse_pob_config(xml: &str) -> (crate::calc::ScenarioInput, bool, Vec<String>) {
    use {ConditionKey as C, ScenarioVar as V};
    let mut sc = crate::calc::ScenarioInput {
        base_resistance_penalty: -60.0,
        apply_crit_average: true,
        ..Default::default()
    };
    let (mut bonded, mut quest_lines) = (false, Vec::new());
    let Some(body) = active_set_body(xml, "Config", "activeConfigSet", "ConfigSet", true) else {
        return (sc, bonded, quest_lines);
    };
    const CONDS: &[(&str, C)] = &[
        ("conditionCritRecently", C::CritRecently),
        ("conditionBeenHitRecently", C::BeenHitRecently),
        ("conditionMoving", C::WhileMoving),
        ("conditionLowLife", C::OnLowLife),
        ("conditionFullLife", C::OnFullLife),
        ("bannerPlanted", C::BannerPlanted),
        ("buffArcaneSurge", C::ArcaneSurge),
        ("buffLifetap", C::BuffLifetap),
        ("conditionUsedWarcryRecently", C::UsedWarcryRecently),
        ("conditionEnemyDazed", C::EnemyDazed),
        ("conditionEnemyLowLife", C::EnemyLowLife),
        ("conditionEnemyIsolated", C::EnemyIsolated),
        ("conditionHaveMomentum", C::HaveMomentum),
        ("conditionHasIceBite", C::HasIceBite),
        ("conditionEnemyBleeding", C::EnemyBleeding),
        ("conditionImpaledRecently", C::ImpaledRecently),
    ];
    const VARS: &[(&str, V)] = &[
        ("bannerValour", V::BannerValour),
        ("multiplierWitheredStackCount", V::WitheredStacks),
        ("scavengedPlatingStacks", V::ScavengedPlatingStacks),
        ("configResonanceCount", V::TrinityResonance),
        ("multiplierRage", V::Rage),
        ("windDancerStacks", V::WindDancerStacks),
        ("multiplierNearbyEnemies", V::NearbyEnemies),
    ];
    let (mut ailments, mut cw_on, mut cw_stacks) = (0u8, false, None);
    let (mut seen, mut dmg) = (0u16, [0.0_f64; 5]);
    let parse_num = |tag: &str| parse_attr::<f64>(tag, "number").filter(|v| v.is_finite());
    let mut apply_enemy = |name: &str, v: f64, ph: bool, s: &mut crate::calc::ScenarioInput| {
        let mut claim = |b: usize| {
            (!ph || (seen & (1u16 << b)) == 0)
                .then(|| seen |= 1u16 << b)
                .is_some()
        };
        if let Some(i) = "enemyFireResist|enemyColdResist|enemyLightningResist|enemyChaosResist"
            .split('|')
            .position(|k| k == name)
        {
            if claim(i + 1) { s.enemy_resists[i + 1] = v; }
        } else if let Some(i) = "enemyPhysicalDamage|enemyFireDamage|enemyColdDamage|enemyLightningDamage|enemyChaosDamage"
            .split('|')
            .position(|k| k == name)
        {
            if claim(i + 5) { dmg[i] = v.max(0.0); }
        } else if name == "enemyLevel" && (!ph || s.enemy_level.is_none()) && (1.0..=100.0).contains(&v) {
            s.enemy_level = Some(v.round() as u16);
        } else if name == "enemyArmour" && claim(0) {
            s.enemy_armour = v.max(0.0);
        } else if let Some(d) = match name {
            "enemyEvasion" => Some(&mut s.enemy_evasion),
            "enemyDistance" => Some(&mut s.enemy_distance),
            _ => None,
        } && (!ph || d.is_none())
        {
            *d = Some(v.max(0.0));
        }
    };
    for tag in iter_open_tags(body, "Input") {
        let Some(name_cow) = extract_attr(tag, "name") else {
            continue;
        };
        let name = name_cow.as_ref();
        let (is_true, num) = (
            extract_attr(tag, "boolean").as_deref() == Some("true"),
            parse_num(tag),
        );
        if is_true && let Some(&(_, ck)) = CONDS.iter().find(|&&(k, _)| k == name) {
            sc.conditions.insert(ck);
            continue;
        }
        if let Some(v) = num
            && let Some(&(_, sv)) = VARS.iter().find(|&&(k, _)| k == name)
        {
            sc.vars.insert(sv, v);
            continue;
        }
        if let Some(v) = num {
            apply_enemy(name, v, false, &mut sc);
        }
        match name {
            "resistancePenalty" if let Some(v) = num => sc.base_resistance_penalty = v,
            "enableBondedMods" => bonded = is_true,
            "multiplierNearbyRareOrUniqueEnemies" if num.is_some_and(|v| v >= 1.0) => {
                sc.conditions.insert(C::EnemyRareOrUnique);
            }
            "conditionEnemyCriticalWeakness" => cw_on = is_true,
            "enemyCriticalWeaknessStacks" => cw_stacks = num,
            "conditionEnemyIgnited" if is_true => ailments |= 1,
            "conditionEnemyChilled" if is_true => ailments |= 2,
            "conditionEnemyShocked" if is_true => ailments |= 4,
            "conditionEnemyFrozen" if is_true => {
                sc.conditions.insert(C::EnemyFrozen);
                ailments |= 8;
            }
            "conditionEnemyFireExposure"
            | "conditionEnemyColdExposure"
            | "conditionEnemyLightningExposure"
                if is_true =>
            {
                sc.enemy_exposures[if name.contains("Fire") {
                    1
                } else if name.contains("Cold") {
                    2
                } else {
                    3
                }] = -20.0;
            }
            "usePowerCharges" | "useFrenzyCharges" | "useEnduranceCharges" if is_true => {
                let var = match name {
                    "usePowerCharges" => V::PowerCharges,
                    "useFrenzyCharges" => V::FrenzyCharges,
                    _ => V::EnduranceCharges,
                };
                sc.vars.insert(var, 3.0);
            }
            _ if name.starts_with("quest")
                && let Some(v) = extract_attr(tag, "string") =>
            {
                quest_lines.extend(
                    v.split("  ")
                        .map(str::trim)
                        .filter(|p| !p.is_empty() && !p.eq_ignore_ascii_case("none"))
                        .map(str::to_owned),
                );
            }
            _ => {}
        }
    }
    for tag in iter_open_tags(body, "Placeholder") {
        if let (Some(name), Some(v)) = (extract_attr(tag, "name"), parse_num(tag)) {
            apply_enemy(&name, v, true, &mut sc);
        }
    }
    if (seen >> 5) != 0 && dmg.iter().sum::<f64>() > 0.0 {
        sc.enemy_hit_damage = Some(dmg);
    }
    if ailments != 0 {
        sc.vars
            .insert(V::EnemyElementalAilments, f64::from(ailments.count_ones()));
    }
    if cw_on {
        sc.vars
            .insert(V::CriticalWeaknessStacks, cw_stacks.unwrap_or(10.0));
    }
    (sc, bonded, quest_lines)
}

fn extract_item_header_info(raw_text: &str) -> ItemHeaderInfo {
    let mut info = ItemHeaderInfo::default();
    let parse_val = |s: &str| {
        s.split_whitespace()
            .next()
            .and_then(|t| t.trim_matches(['+', '%']).parse::<f64>().ok())
            .filter(|v| v.is_finite() && *v > 0.0)
            .unwrap_or(0.0)
    };
    for line in raw_text.lines().map(str::trim) {
        if line == "--------" || line.starts_with("Implicits:") {
            break;
        }
        if let Some((key, val)) = line.split_once(':') {
            let v = val.trim();
            match key {
                "Armour" => info.armour = parse_val(v),
                "Evasion Rating" | "Evasion" => info.evasion = parse_val(v),
                "Energy Shield" => info.es = parse_val(v),
                "Block Chance" => info.block = parse_val(v),
                "Quality" => info.quality = parse_val(v),
                "Catalyst" => info.catalyst = v.to_ascii_lowercase(),
                "CatalystQuality" => info.catalyst_quality = parse_val(v),
                "Selected Variant" => info.selected_variant = v.parse().ok(),
                "Rune" if !v.is_empty() && !v.eq_ignore_ascii_case("None") => {
                    info.filled_sockets += 1;
                }
                _ => {}
            }
        }
    }
    info
}

fn format_scaled_num(v: f64, is_float: bool) -> String {
    if is_float {
        format!("{:.2}", (v * 100.0).round() / 100.0)
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_owned()
    } else {
        format!("{}", v.round() as i64)
    }
}

/// Linear-time O(N) PoB numeric range expansion `(min-max)` using `{range:R}`.
fn expand_pob_ranges(line: &str, range: f64) -> String {
    if !line.contains('(') || line.len() > MAX_MOD_LINE_BYTES {
        return line.to_owned();
    }
    let (mut out, mut rest) = (String::with_capacity(line.len()), line);
    while let Some(open) = rest.find('(') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        if let Some(close) = after.find(')')
            && let inner = &after[..close]
            && let s0 = usize::from(inner.starts_with('-'))
            && let Some(d) = inner[s0..].find('-').map(|d| d + s0)
            && let (Ok(a), Ok(b)) = (
                inner[..d].trim().parse::<f64>(),
                inner[d + 1..].trim().parse::<f64>(),
            )
        {
            out.push_str(&format_scaled_num(
                a + range.clamp(0.0, 1.0) * (b - a),
                inner.contains('.'),
            ));
            rest = &after[close + 1..];
        } else {
            out.push('(');
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

/// Scales numeric tokens in `line` by `mult` (optionally only the first number, or floored).
fn scale_line_numbers(line: &str, mult: f64, floor_int: bool, first_only: bool) -> String {
    let (mut out, mut chars, mut scaled) = (
        String::with_capacity(line.len()),
        line.chars().peekable(),
        false,
    );
    while let Some(c) = chars.next() {
        if !(first_only && scaled) && c.is_ascii_digit() {
            let mut num = String::from(c);
            while let Some(&nc) = chars.peek().filter(|&&nc| nc.is_ascii_digit() || nc == '.') {
                num.push(nc);
                chars.next();
            }
            if let Ok(v) = num.parse::<f64>() {
                let prod = if floor_int {
                    (v * mult + 1e-9).floor()
                } else {
                    v * mult
                };
                out.push_str(&format_scaled_num(prod, !floor_int && num.contains('.')));
                scaled = true;
                continue;
            }
            out.push_str(&num);
        } else {
            out.push(c);
        }
    }
    out
}

fn strip_braced_tags<'a>(mut line: &'a str, mut on_tag: impl FnMut(&'a str)) -> &'a str {
    while let Some(close) = line.starts_with('{').then(|| line.find('}')).flatten() {
        on_tag(&line[1..close]);
        line = line[close + 1..].trim_start();
    }
    line
}

fn parse_item_mods_and_anoints(
    raw_text: &str,
    hdr: &ItemHeaderInfo,
    enable_bonded_mods: bool,
) -> (String, Vec<String>) {
    let (mut out_lines, mut anoints, mut logical) = (Vec::new(), Vec::new(), Vec::<String>::new());
    let (mut seen_header_end, mut non_header_seen, mut can_join) = (false, 0usize, false);
    for line in raw_text.lines().map(str::trim) {
        if line.is_empty() || line == "--------" || is_item_header_line(line) {
            seen_header_end |= ((line.is_empty() || line == "--------") && non_header_seen > 0)
                || line.starts_with("Implicits:");
            can_join = false;
            continue;
        }
        if !seen_header_end {
            non_header_seen += 1;
            if non_header_seen <= 2 {
                continue;
            }
        }
        let stripped = strip_braced_tags(line, |_| {});
        let is_cont = can_join
            && (stripped
                .as_bytes()
                .first()
                .is_some_and(u8::is_ascii_lowercase)
                || logical.last().is_some_and(|p| {
                    p.ends_with(" per") || p.ends_with(" of") || p.ends_with(" among")
                }));
        if is_cont && let Some(prev) = logical.last_mut() {
            prev.push(' ');
            prev.push_str(stripped);
        } else {
            logical.push(line.to_owned());
        }
        can_join = true;
    }

    for entry in &logical {
        let (mut range, mut allowed, mut unscalable, mut tags_str) = (0.5_f64, true, false, "");
        let mut line = strip_braced_tags(entry, |tag| {
            if tag == "unscalable" {
                unscalable = true;
            } else if let Some(rv) = tag
                .strip_prefix("range:")
                .and_then(|s| s.trim().parse::<f64>().ok())
                .filter(|v| v.is_finite())
            {
                range = rv;
            } else if let Some(vstr) = tag.strip_prefix("variant:")
                && let Some(sel) = hdr.selected_variant
            {
                allowed = vstr
                    .split(',')
                    .filter_map(|t| t.trim().parse::<u32>().ok())
                    .any(|v| v == sel);
            } else if let Some(tstr) = tag.strip_prefix("tags:") {
                tags_str = tstr;
            }
        });
        if !allowed || line.is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix("Bonded:") {
            if !enable_bonded_mods {
                continue;
            }
            line = rest.trim_start();
        }
        if let Some(target) = line.strip_prefix("Allocates ").map(str::trim) {
            if !target.is_empty() {
                anoints.push(target.to_owned());
            }
            continue;
        }
        let mut s = expand_pob_ranges(line, range);
        if !unscalable
            && hdr.catalyst_quality > 0.0
            && catalyst_matches_tags(&hdr.catalyst, tags_str)
        {
            s = scale_line_numbers(&s, (100.0 + hdr.catalyst_quality) / 100.0, true, false);
        }
        if let Some(prefix) = s.strip_suffix(" per Socket filled") {
            if hdr.filled_sockets == 0 {
                continue;
            }
            s = scale_line_numbers(prefix.trim_end(), hdr.filled_sockets as f64, false, true);
        }
        if !s.is_empty() {
            out_lines.push(s);
        }
    }
    (out_lines.join("\n"), anoints)
}

fn catalyst_matches_tags(catalyst: &str, tags: &str) -> bool {
    const MAP: &str = concat!(
        "reaver:attack|sibilant:caster|carapace:defences|flesh:life|neural:mana|",
        "adaptive:attribute|esh:lightning|tul:cold|xoph:fire|uul-netol:physical|",
        "chayula:chaos|skittering:speed"
    );
    let norm = catalyst.trim().trim_end_matches("'s");
    MAP.split('|')
        .filter_map(|p| p.split_once(':'))
        .find(|&(k, _)| k == norm)
        .is_some_and(|(_, needle)| tags.split(',').any(|t| t.trim() == needle))
}

fn extract_item_base_name(raw_text: &str) -> Option<&str> {
    let mut it = raw_text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with("Rarity:"))
        .take_while(|l| !l.starts_with("--------") && !is_item_header_line(l));
    let first = it.next()?;
    Some(it.next().unwrap_or(first))
}

#[derive(Clone, Default)]
struct ParsedGem {
    name: String,
    sid: String,
    level: u16,
    quality: u16,
    set_index: u8,
    minion: Option<(String, u8)>,
}

#[derive(Default)]
struct ParsedSkills {
    main: ParsedGem,
    supports: Vec<String>,
    support_levels: Vec<(String, u16)>,
    active_buffs: Vec<(String, u16)>,
    active_buff_qualities: Vec<(String, u16)>,
    import_unsupported: Vec<UnsupportedEntry>,
    effective_weapon_set: usize,
}

fn parse_skills(xml: &str, pack: Option<&GamePack>) -> ParsedSkills {
    let items_tag = find_tag(xml, "Items");
    let ws = items_tag
        .and_then(|t| extract_attr(t, "weaponSet"))
        .or_else(|| find_tag(xml, "ItemSet").and_then(|t| extract_attr(t, "weaponSet")));
    let use2 =
        items_tag.is_some_and(|t| extract_attr(t, "useSecondWeaponSet").as_deref() == Some("true"));
    let raw_ws = match ws.as_deref() {
        Some("2") => 1,
        Some("3") => 2,
        _ if use2 => 1,
        _ => 0,
    };
    let main_group_idx = find_tag(xml, "Build")
        .and_then(|t| parse_attr::<usize>(t, "mainSocketGroup"))
        .unwrap_or(1);
    let Some(body) = active_set_body(xml, "Skills", "activeSkillSet", "SkillSet", true) else {
        return ParsedSkills {
            effective_weapon_set: raw_ws,
            ..Default::default()
        };
    };
    let is_sup = |sid: &str| {
        !sid.is_empty()
            && pack
                .and_then(|p| p.primary_skill_set(sid).map(|s| s.is_support))
                .unwrap_or_else(|| sid.starts_with("Support") || sid.contains("SupportPlayer"))
    };

    struct SkillGroup {
        enabled: bool,
        sets: [bool; 3],
        chosen: ParsedGem,
        supports: Vec<(String, Option<u16>)>,
        gems: Vec<ParsedGem>,
        missing: Vec<(String, &'static str)>,
    }
    let mut skills: Vec<SkillGroup> = Vec::new();
    for (open_tag, skill_body) in iter_elements(body, "Skill") {
        let flag = |a| extract_attr(open_tag, a).as_deref() != Some("false");
        let (enabled, s1, s2) = (flag("enabled"), flag("set1"), flag("set2"));
        let s3 = extract_attr(open_tag, "set3").map_or(s1 && s2, |v| v.as_ref() != "false");
        let main_idx = parse_attr::<usize>(open_tag, "mainActiveSkill")
            .filter(|&v| v >= 1)
            .unwrap_or(1);
        let (mut active_gems, mut supports, mut missing_gems) =
            (Vec::new(), Vec::new(), Vec::new());
        for gtag in iter_open_tags(skill_body, "Gem") {
            if extract_attr(gtag, "enabled").as_deref() == Some("false") {
                continue;
            }
            let sid = attr_owned(gtag, "skillId");
            let corrupt = parse_attr::<i32>(gtag, "corruptLevel").unwrap_or(0);
            let raw_lvl_attr = extract_attr(gtag, "level");
            let lvl = raw_lvl_attr.as_deref().map_or(1u16, |s| {
                if let Some(l) = s.parse::<i32>().ok().filter(|&v| v >= 1) {
                    l.saturating_add(corrupt).clamp(0, i32::from(u16::MAX)) as u16
                } else {
                    if s != "0" {
                        let lbl = if sid.is_empty() { s } else { sid.as_str() };
                        missing_gems.push((lbl.to_owned(), "invalid_gem_level"));
                    }
                    0
                }
            });
            let name = attr_owned(gtag, "nameSpec");
            if sid.is_empty() {
                let n = if name.is_empty() {
                    "unnamed_gem".into()
                } else {
                    name.clone()
                };
                missing_gems.push((n, "missing_gem_skill_id"));
            } else if is_sup(&sid) {
                supports.push((sid, raw_lvl_attr.map(|_| lvl)));
                continue;
            }
            let minion = non_nil_attr(gtag, "skillMinion").map(|m| {
                let sk = non_nil_attr(gtag, "skillMinionSkill").map_or(1u8, |s| {
                    s.parse::<u8>().unwrap_or_else(|_| {
                        missing_gems.push((m.to_string(), "invalid_minion_skill_index"));
                        0
                    })
                });
                (m.into_owned(), sk)
            });
            let set_index = non_nil_attr(gtag, "statSetIndex").map_or(0u8, |s| {
                s.parse::<u8>()
                    .ok()
                    .and_then(|i| i.checked_sub(1))
                    .unwrap_or_else(|| {
                        missing_gems.push((sid.clone(), "invalid_skill_set_index"));
                        u8::MAX
                    })
            });
            active_gems.push(ParsedGem {
                name,
                sid,
                level: lvl,
                quality: parse_attr(gtag, "quality").unwrap_or(0),
                set_index,
                minion,
            });
        }
        let indexed = active_gems
            .get(main_idx - 1)
            .or_else(|| active_gems.first())
            .cloned()
            .unwrap_or_default();
        let chosen = if indexed.sid.starts_with("Meta") {
            active_gems
                .iter()
                .find(|g| !g.sid.starts_with("Meta") && !g.sid.is_empty())
                .cloned()
                .unwrap_or(indexed)
        } else {
            indexed
        };
        skills.push(SkillGroup {
            enabled,
            sets: [s1, s2, s3],
            chosen,
            supports,
            gems: active_gems,
            missing: missing_gems,
        });
    }

    let has_skill =
        |g: &SkillGroup| g.enabled && (!g.chosen.name.is_empty() || !g.chosen.sid.is_empty());
    let chosen_idx = main_group_idx
        .checked_sub(1)
        .filter(|&i| skills.get(i).is_some_and(has_skill))
        .or_else(|| skills.iter().position(|g| has_skill(g) && g.sets[raw_ws]))
        .or_else(|| skills.iter().position(has_skill));
    let eff_ws = chosen_idx
        .and_then(|i| (!skills[i].sets[raw_ws]).then(|| skills[i].sets.iter().position(|&b| b)))
        .flatten()
        .unwrap_or(raw_ws);

    const BUFF_PFX: &str = "base_skill_buff_|base_skill_aura_buff_|archmage_|charge_mastery_|wind_dancer_evasion_|scavenged_plating_armour_|trinity_damage_";
    let is_buff_stat = |s: &str| BUFF_PFX.split('|').any(|p| s.starts_with(p));
    let (mut active_buffs, mut active_buff_qualities, mut unsup, mut seen_buffs) = (
        Vec::new(),
        Vec::new(),
        Vec::new(),
        BTreeMap::<String, (u16, u16)>::new(),
    );
    for (i, grp) in skills.iter().enumerate() {
        if !grp.enabled || !grp.sets[eff_ws] {
            continue;
        }
        for (mi, (name, reason)) in grp.missing.iter().enumerate() {
            unsup.log0(format!("missing_gem:{i}:{mi}"), name, *reason);
        }
        let (is_main_grp, mut grp_has_buff) = (Some(i) == chosen_idx, false);
        for gem in &grp.gems {
            if is_main_grp && gem.sid == grp.chosen.sid || gem.sid.is_empty() {
                continue;
            }
            let Some(p) = pack else {
                let id = format!("secondary_skill:{i}:{}", gem.sid);
                unsup.log(id, &gem.sid, f64::from(gem.level), "missing_game_pack");
                continue;
            };
            let eff_id = gem
                .sid
                .strip_suffix("ReservationPlayer")
                .map(|s| format!("{s}Player"))
                .filter(|c| {
                    p.primary_skill_set(c)
                        .is_some_and(|s| has_ci(&s.skill_types, "Banner"))
                })
                .unwrap_or_else(|| gem.sid.clone());
            let Some(ss) = p.primary_skill_set(&eff_id) else {
                let id = format!("secondary_skill:{i}:{}", gem.sid);
                unsup.log(
                    id,
                    &gem.sid,
                    f64::from(gem.level),
                    "unknown_secondary_skill",
                );
                continue;
            };
            let has_t = |k| has_ci(&ss.skill_types, k);
            let is_typed = has_t("Herald")
                || has_t("AppliesCurse")
                || has_t("Banner")
                || (has_t("Aura") && !ss.implicit_stats.iter().any(|x| x == "curse_apply_as_aura"))
                || (has_t("Buff")
                    && has_t("Persistent")
                    && !has_t("CreatesMinion")
                    && !has_t("Meta"));
            let has_stat = ss.constant_stats.iter().any(|(k, _)| is_buff_stat(k))
                || p.find_skill_level(&eff_id, 0, gem.level)
                    .is_some_and(|r| r.level_stats.iter().any(|(k, _)| is_buff_stat(k)));
            if !(is_typed || has_stat) {
                continue;
            }
            grp_has_buff = true;
            if let Some(&prev) = seen_buffs.get(&eff_id) {
                if prev != (gem.level, gem.quality) {
                    let id = format!("duplicate_buff:{i}:{eff_id}");
                    unsup.log(
                        id,
                        &eff_id,
                        f64::from(gem.level),
                        "conflicting_duplicate_buff",
                    );
                }
                continue;
            }
            seen_buffs.insert(eff_id.clone(), (gem.level, gem.quality));
            if gem.quality > 0 {
                active_buff_qualities.push((eff_id.clone(), gem.quality));
            }
            active_buffs.push((eff_id, gem.level));
        }
        if !is_main_grp && let Some(p) = pack {
            for (si, (sup, _)) in grp.supports.iter().enumerate() {
                let r = if p.primary_skill_set(sup).is_none() {
                    "unknown_linked_support"
                } else if grp_has_buff {
                    "unmodeled_buff_support"
                } else {
                    continue;
                };
                unsup.log0(format!("secondary_support:{i}:{si}:{sup}"), sup, r);
            }
        }
    }
    let (main, supports, support_levels) = match chosen_idx.map(|i| &skills[i]) {
        Some(g) => (
            g.chosen.clone(),
            g.supports.iter().map(|(s, _)| s.clone()).collect(),
            g.supports
                .iter()
                .filter_map(|(s, l)| Some((s.clone(), (*l)?)))
                .collect(),
        ),
        None => (ParsedGem::default(), Vec::new(), Vec::new()),
    };
    ParsedSkills {
        main,
        supports,
        support_levels,
        active_buffs,
        active_buff_qualities,
        import_unsupported: unsup,
        effective_weapon_set: eff_ws,
    }
}

fn unescape_xml(s: &str) -> Cow<'_, str> {
    if !s.contains('&') {
        return Cow::Borrowed(s);
    }
    let (mut out, mut rest) = (String::with_capacity(s.len()), s);
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let a = &rest[amp + 1..];
        if let Some(semi) = a.find(';').filter(|&i| i <= 12)
            && let Some(c) = match &a[..semi] {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                e => e.strip_prefix('#').and_then(|n| {
                    let (d, r) = n.strip_prefix(['x', 'X']).map_or((n, 10), |h| (h, 16));
                    u32::from_str_radix(d, r).ok().and_then(char::from_u32)
                }),
            }
        {
            out.push(c);
            rest = &a[semi + 1..];
        } else {
            out.push('&');
            rest = a;
        }
    }
    out.push_str(rest);
    Cow::Owned(out)
}

fn skip_xml_special(xml: &str) -> Option<usize> {
    [("<!--", "-->"), ("<![CDATA[", "]]>"), ("<?", "?>")]
        .into_iter()
        .find_map(|(o, c)| {
            xml.starts_with(o).then(|| {
                xml[o.len()..]
                    .find(c)
                    .map_or(xml.len(), |e| o.len() + e + c.len())
            })
        })
}

fn extract_xml_text(body: &str) -> String {
    let (mut out, mut rest) = (String::with_capacity(body.len()), body);
    while let Some(i) = rest.find('<') {
        out.push_str(&unescape_xml(&rest[..i]));
        let a = &rest[i..];
        if let Some(len) = skip_xml_special(a) {
            if let Some(cd) = a[..len].strip_prefix("<![CDATA[") {
                out.push_str(cd.strip_suffix("]]>").unwrap_or(cd));
            }
            rest = &a[len..];
        } else if a
            .as_bytes()
            .get(1)
            .is_some_and(|b| b.is_ascii_alphabetic() || *b == b'/')
            && let Some(gt) = find_tag_end(a)
        {
            rest = &a[gt + 1..];
        } else {
            out.push('<');
            rest = &a[1..];
        }
    }
    out.push_str(&unescape_xml(rest));
    out
}

fn find_tag_end(s: &str) -> Option<usize> {
    let mut quote: Option<u8> = None;
    for (i, &b) in s.as_bytes().iter().enumerate() {
        match quote {
            Some(q) if b == q => quote = None,
            Some(_) => {}
            None if b == b'"' || b == b'\'' => quote = Some(b),
            None if b == b'>' => return Some(i),
            None => {}
        }
    }
    None
}

fn find_xml_tag(xml: &str, needle: &str, is_open: bool) -> Option<usize> {
    let mut off = 0;
    while let Some(rel) = xml[off..].find('<') {
        let i = off + rel;
        if let Some(len) = skip_xml_special(&xml[i..]) {
            off = i + len;
            continue;
        }
        let hit = if is_open {
            xml[i + 1..].strip_prefix(needle).is_some_and(|a| {
                a.as_bytes()
                    .first()
                    .is_some_and(|b| matches!(b, b' ' | b'\t' | b'\n' | b'\r' | b'>' | b'/'))
            })
        } else {
            xml[i..].starts_with(needle)
        };
        if hit {
            return Some(i);
        }
        off = i + find_tag_end(&xml[i..]).map_or(1, |gt| gt + 1);
    }
    None
}

/// Shared XML element iterator yielding `(open_tag, body)` for `<Tag ...>...</Tag>`.
fn iter_elements<'a>(xml: &'a str, tag: &'a str) -> impl Iterator<Item = (&'a str, &'a str)> {
    let (close, mut rest) = (format!("</{tag}>"), xml);
    std::iter::from_fn(move || {
        let after = &rest[find_xml_tag(rest, tag, true)?..];
        let gt = find_tag_end(after)?;
        let open = &after[..=gt];
        if open.ends_with("/>") {
            rest = &after[gt + 1..];
            return Some((open, ""));
        }
        let body = &after[gt + 1..];
        let end = find_xml_tag(body, &close, false).unwrap_or(body.len());
        rest = &body[end..];
        Some((open, &body[..end]))
    })
}

fn pick_element<'a>(
    xml: &'a str,
    tag: &'a str,
    mut pred: impl FnMut(usize, &'a str) -> bool,
) -> Option<(&'a str, &'a str)> {
    let mut first = None;
    for (idx, pair) in iter_elements(xml, tag).enumerate() {
        first.get_or_insert(pair);
        if pred(idx, pair.0) {
            return Some(pair);
        }
    }
    first
}

fn active_set_body<'a>(
    xml: &'a str,
    outer: &'a str,
    attr: &str,
    inner: &'a str,
    fallback: bool,
) -> Option<&'a str> {
    let (open, body) = iter_elements(xml, outer).next()?;
    let active = extract_attr(open, attr).unwrap_or(Cow::Borrowed("1"));
    pick_element(body, inner, |_, o| {
        extract_attr(o, "id").as_deref() == Some(&active)
    })
    .map(|(_, b)| b)
    .or_else(|| fallback.then_some(body))
}

fn extract_active_spec(xml: &str) -> Option<(&str, &str)> {
    let active = find_tag(xml, "Tree")
        .and_then(|t| parse_attr::<usize>(t, "activeSpec"))
        .unwrap_or(1)
        .max(1);
    pick_element(xml, "Spec", |idx, _| idx + 1 == active)
}

fn parse_minimal_pob_xml(xml: &str) -> Result<DecodedBuildCode, String> {
    let build_tag = find_tag(xml, "Build").ok_or("missing <Build> element in build XML")?;
    let level = match extract_attr(build_tag, "level") {
        None => 1,
        Some(s) => s
            .parse::<u8>()
            .ok()
            .filter(|l| (1..=100).contains(l))
            .ok_or_else(|| format!("invalid build level `{s}`"))?,
    };
    let nodes = extract_active_spec(xml)
        .and_then(|(t, _)| extract_attr(t, "nodes"))
        .unwrap_or_default();
    let passive_nodes = nodes
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|t| {
            t.parse::<u32>()
                .map_err(|_| format!("invalid passive node id `{t}`"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(DecodedBuildCode {
        level,
        class_name: extract_attr(build_tag, "className")
            .map_or_else(|| "Unknown".into(), Cow::into_owned),
        ascendancy_name: attr_owned(build_tag, "ascendClassName"),
        passive_nodes,
        raw_items: Vec::new(),
    })
}

fn iter_open_tags<'a>(xml: &'a str, name: &'a str) -> impl Iterator<Item = &'a str> {
    let mut rest = xml;
    std::iter::from_fn(move || {
        let after = &rest[find_xml_tag(rest, name, true)?..];
        let gt = find_tag_end(after)?;
        rest = &after[gt + 1..];
        Some(&after[..=gt])
    })
}

fn find_tag<'a>(xml: &'a str, name: &'a str) -> Option<&'a str> {
    iter_open_tags(xml, name).next()
}

fn extract_attr<'a>(tag: &'a str, attr: &str) -> Option<Cow<'a, str>> {
    let mut s = tag.strip_prefix('<')?;
    let i = s.find(|c: char| c.is_ascii_whitespace() || matches!(c, '/' | '>'))?;
    s = &s[i..];
    loop {
        s = s.trim_start();
        if s.is_empty() || s.starts_with(['>', '/']) {
            return None;
        }
        let n = s.find(|c: char| c.is_ascii_whitespace() || matches!(c, '=' | '>' | '/'))?;
        let name = &s[..n];
        s = s[n..].trim_start();
        let Some(after) = s.strip_prefix('=') else {
            continue;
        };
        let v = after.trim_start();
        let &q @ (b'"' | b'\'') = v.as_bytes().first()? else {
            return None;
        };
        let end = v[1..].find(q as char)?;
        if name == attr {
            return Some(unescape_xml(&v[1..1 + end]));
        }
        s = &v[end + 2..];
    }
}

fn attr_owned(tag: &str, attr: &str) -> String {
    extract_attr(tag, attr)
        .map(Cow::into_owned)
        .unwrap_or_default()
}

fn non_nil_attr<'a>(tag: &'a str, attr: &str) -> Option<Cow<'a, str>> {
    extract_attr(tag, attr).filter(|s| !s.is_empty() && s.as_ref() != "nil")
}

fn parse_attr<T: std::str::FromStr>(tag: &str, attr: &str) -> Option<T> {
    extract_attr(tag, attr)?.parse().ok()
}

fn decode_base64_urlsafe(input: &str) -> Result<Vec<u8>, String> {
    let mut vals = Vec::with_capacity(input.len());
    for b in input.bytes() {
        vals.push(match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'-' | b'+' => 62,
            b'_' | b'/' => 63,
            b'=' | b'\r' | b'\n' | b' ' | b'\t' => continue,
            _ => return Err("invalid base64 character in build code".into()),
        });
    }
    let mut out = Vec::with_capacity(vals.len() * 3 / 4);
    let (chunks, rem) = vals.as_chunks::<4>();
    for &[a, b, c, d] in chunks {
        out.extend([(a << 2) | (b >> 4), (b << 4) | (c >> 2), (c << 6) | d]);
    }
    match rem {
        [] => {}
        [a, b] => out.push((a << 2) | (b >> 4)),
        [a, b, c] => out.extend([(a << 2) | (b >> 4), (b << 4) | (c >> 2)]),
        _ => return Err("truncated base64 tail in build code".into()),
    }
    Ok(out)
}
