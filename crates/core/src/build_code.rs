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
    def: [f64; 4],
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
    let s = String::from_utf8(xml_bytes).map_err(|_| "build XML is not valid UTF-8".to_owned())?;
    Ok(s.replace("\r\n", "\n").replace('\r', "\n"))
}

/// Decodes a PoB URL-safe Base64 + zlib build code with strict size limits.
pub fn decode_build_code(code: &str) -> Result<DecodedBuildCode, String> {
    let xml = inflate_build_xml(code)?;
    let root = parse_xml(&xml)?;
    let mut d = parse_minimal_pob_xml(&root)?;
    if let Some(items) = root.unique_child("Items")? {
        d.raw_items = items
            .children("Item")
            .map(|n| n.text.trim())
            .filter(|t| !t.is_empty())
            .map(str::to_owned)
            .collect();
    }
    Ok(d)
}

fn log_item_err(u: &mut Vec<UnsupportedEntry>, pfx: &str, id: &str, r: &str) {
    u.log0(format!("{pfx}:{id}"), format!("item_id:{id}"), r);
}

/// Imports a PoB URL-safe Base64 + zlib build code into a live `BuildSpec` + `ImportSummary`.
pub fn import_build_code(
    code: &str,
    pack: Option<&GamePack>,
    decoder: Option<&ClipboardDecoder>,
) -> Result<ImportedBuild, String> {
    let xml = inflate_build_xml(code)?;
    let root = parse_xml(&xml)?;
    let decoded = parse_minimal_pob_xml(&root)?;
    let (mut items_by_id, mut unsup) =
        (BTreeMap::<String, Result<String, bool>>::new(), Vec::new());
    for item in root
        .unique_child("Items")?
        .into_iter()
        .flat_map(|n| n.children("Item"))
    {
        let Some(id) = item.attr("id") else {
            continue;
        };
        let txt = item.text.trim();
        let entry = if txt.is_empty() {
            Err(false)
        } else {
            Ok(txt.to_owned())
        };
        if let Some(slot) = items_by_id.get_mut(id) {
            if *slot != Err(true) {
                log_item_err(&mut unsup, "item_def_dup", id, "duplicate_item_id");
            }
            *slot = Err(true);
        } else {
            items_by_id.insert(id.to_owned(), entry);
        }
    }
    let active_item_set = root.active_set(("Items", "activeItemSet", "ItemSet"), false)?;
    let (scenario, enable_bonded_mods, quest_lines) = parse_pob_config(&root)?;
    let mut build = BuildSpec {
        level: decoded.level,
        class_name: decoded.class_name.clone(),
        base_life: 28.0 + f64::from(decoded.level) * 12.0,
        base_mana: 34.0 + f64::from(decoded.level) * 4.0,
        weapons: Vec::new(),
        skip_base_implicits: true,
        allocated_passives: decoded.passive_nodes.clone(),
        scenario,
        ..BuildSpec::default()
    };
    let (main_skill_name, eff_ws) = parse_skills(&root, active_item_set, pack, &mut build)?;
    if let Some(ck) = [ConditionKey::WeaponSetOne, ConditionKey::WeaponSetTwo].get(eff_ws) {
        build.scenario.conditions.insert(*ck);
    }
    let (raw_equipped, ring_pair, slot_jewels) =
        parse_equipped_slots(active_item_set, eff_ws, &mut unsup);
    let (mut equipped_slots, mut seen_item_ids) = (Vec::new(), BTreeSet::new());
    for (slot, pat, id) in raw_equipped {
        if !seen_item_ids.insert(id.clone()) {
            log_item_err(&mut unsup, "slot_item_dup", &id, "duplicate_item_ref");
        } else {
            equipped_slots.push((slot, pat, id));
        }
    }
    let item_ok = |id: &str| items_by_id.get(id).and_then(|r| r.as_deref().ok());
    if let Some((r1, r2)) = ring_pair
        && r1 != r2
    {
        let kt = |id: &str| item_ok(id).is_some_and(|t| t.contains("Reflects opposite Ring"));
        if kt(&r1) != kt(&r2) {
            let pick = if kt(&r1) { r2 } else { r1 };
            equipped_slots.push((SlotKind::Jewellery, "/Rings/", pick));
        }
    }

    let spec = root.active_spec()?;
    parse_attribute_overrides(spec, &mut build.passive_attribute_choices, &mut unsup);
    for vo in spec
        .into_iter()
        .flat_map(|s| s.children("Overrides"))
        .flat_map(|o| o.children("VariantOverride"))
    {
        let p = |k| vo.attr(k).and_then(|s| s.parse().ok());
        if let (Some(n), Some(e)) = (p("nodeId"), p("effectId")) {
            build.passive_variant_overrides.push((n, e));
        } else {
            let l = vo.attr("nodeId").unwrap_or("missing_node_id");
            let k = format!("variant_override:{l}");
            unsup.log0(k, l, "invalid_variant_override");
        }
    }

    build.import_unsupported.append(&mut unsup);
    let mut sink = ItemDecodeSink {
        pack,
        decoder,
        main_skill_name: &main_skill_name,
        has_skill_level: build.skill_level.is_some(),
        bonded: enable_bonded_mods,
        decoded_item_packets: 0,
        unmatched_item_lines: 0,
        unsupported: &mut build.import_unsupported,
    };

    let mut total_socketed_runes = 0usize;
    for (slot, base_pat, id) in equipped_slots {
        let raw = match items_by_id.get(&id) {
            Some(Ok(r)) => r.as_str(),
            Some(Err(true)) => continue,
            _ => {
                log_item_err(sink.unsupported, "slot_item", &id, "missing_item_ref");
                continue;
            }
        };
        let hdr = extract_item_header_info(raw);
        let mut dslot = slot;
        if let Some(p) = pack {
            if let Some(br) = sink.resolve_base(p, raw, false, format!("slot_base:{id}")) {
                if !base_matches_pat(br, base_pat) {
                    sink.unsupported
                        .log0(format!("slot_mismatch:{id}"), &br.id, "slot_mismatch");
                    continue;
                }
                if hdr.def.iter().sum::<f64>() > 0.0 {
                    build
                        .item_armour_overrides
                        .push((slot, br.id.clone(), hdr.def));
                }
                if slot == SlotKind::WeaponOff {
                    dslot = [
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
            build.base_armour += hdr.def[0];
            build.base_evasion += hdr.def[1];
            build.base_es += hdr.def[2];
            if hdr.def[3] > 0.0 && matches!(slot, SlotKind::Shield | SlotKind::WeaponOff) {
                build.base_block_chance = build.base_block_chance.max(hdr.def[3]);
            }
        }
        if !matches!(slot, SlotKind::Jewel | SlotKind::Flask | SlotKind::Charm) {
            total_socketed_runes += hdr.filled_sockets;
        }
        if hdr.quality > 0.0 && matches!(slot, SlotKind::WeaponMain | SlotKind::WeaponOff) {
            build.weapon_quality[usize::from(slot == SlotKind::WeaponOff)] = hdr.quality;
        }
        sink.decode_item(
            (raw, dslot, &id),
            &hdr,
            (&mut build.allocated_passives, &mut build.packets),
        )?;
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
    let tree_sockets = spec
        .into_iter()
        .flat_map(|s| s.children("Sockets"))
        .flat_map(|s| s.children("Socket"))
        .filter_map(|n| {
            let id = n.attr("itemId").filter(|i| !i.is_empty() && *i != "0")?;
            Some((n.attr("nodeId").and_then(|s| s.parse().ok()), id.to_owned()))
        });
    for (opt_node, id) in tree_sockets.chain(slot_jewels) {
        let Some(nid) = opt_node else {
            log_item_err(sink.unsupported, "slot_jewel", &id, "slot_mismatch");
            continue;
        };
        let mut fj = |t, s, r| {
            sink.unsupported
                .log0(format!("socket_jewel_{t}:{nid}:{id}"), s, r)
        };
        if let Some(prev) = seen_sockets.get(&nid) {
            if prev != &id {
                fj("dup", format!("node_id:{nid}"), "duplicate_jewel_socket");
            }
            continue;
        }
        if !seen_item_ids.insert(id.clone()) {
            fj("item_dup", format!("item_id:{id}"), "duplicate_item_ref");
            continue;
        }
        seen_sockets.insert(nid, id.clone());
        let raw = match items_by_id.get(&id) {
            Some(Ok(r)) => r.as_str(),
            Some(Err(true)) => continue,
            _ => {
                fj("item", format!("item_id:{id}"), "missing_item_ref");
                continue;
            }
        };
        let hdr = extract_item_header_info(raw);
        if let Some(p) = pack
            && sink
                .resolve_base(p, raw, true, format!("socket_jewel_base:{nid}:{id}"))
                .is_none()
        {
            continue;
        }
        let mut gids = Vec::new();
        let pkts = jewel_map.entry(nid).or_default();
        sink.decode_item((raw, SlotKind::Jewel, &id), &hdr, (&mut gids, pkts))?;
        if !gids.is_empty() {
            jewel_anoints.entry(nid).or_default().extend(gids);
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
            main_skill: main_skill_name,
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
        raw: &str,
        jewel: bool,
        inst: String,
    ) -> Option<&'a crate::pack::BaseItemRecord> {
        let bn = extract_item_base_name(raw);
        let rec = bn
            .and_then(|n| {
                let it = || p.base_items.iter();
                it().find(|b| b.name.eq_ignore_ascii_case(n) || b.id == n)
                    .or_else(|| {
                        let lo = raw
                            .contains("Rarity: MAGIC")
                            .then(|| format!(" {} ", n.to_lowercase()))?;
                        it().filter(|b| {
                            !b.name.is_empty()
                                && lo.contains(&format!(" {} ", b.name.to_lowercase()))
                        })
                        .max_by_key(|b| b.name.len())
                    })
            })
            .filter(|b| !jewel || b.id.contains("/Jewels/"));
        if rec.is_none() {
            self.unsupported
                .log0(inst, bn.unwrap_or("missing_base_name"), "unknown_base_item");
        }
        rec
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
            dst.push_src(
                format!("{id}_{}", self.decoded_item_packets),
                dom.clone(),
                slots,
            );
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
        for t in &anoints {
            let Some(p) = self.pack else {
                self.unsupported
                    .log0(format!("anoint:{t}"), t, "missing_game_pack");
                continue;
            };
            let hit = p
                .passives
                .iter()
                .find(|n| (n.is_notable || n.is_keystone) && n.name.eq_ignore_ascii_case(t));
            if let Some(n) = hit {
                if !anoint_dst.contains(&n.graph_id) {
                    anoint_dst.push(n.graph_id);
                }
            } else {
                self.unsupported
                    .log0(format!("anoint:{t}"), t, "unknown_anoint_notable");
            }
        }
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
            let mut push_s = |tag: &str, slots| {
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
                    let sl = stats
                        .iter()
                        .map(|(s, v)| global_slot(s, f64::from(*v)))
                        .collect();
                    push_s("named_grant", sl);
                } else if has_sl
                    && !main_sn.is_empty()
                    && let Some((ns, rest)) = t
                        .strip_prefix('+')
                        .and_then(|s| s.split_once(" to Level of all "))
                    && rest
                        .strip_suffix(" Skills")
                        .is_some_and(|x| x.eq_ignore_ascii_case(main_sn))
                    && let Ok(n) = ns.parse::<u8>()
                    && (1..=10).contains(&n)
                {
                    push_s(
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
                let sl = legacies
                    .iter()
                    .flat_map(|s| s.iter())
                    .map(|(s, v)| {
                        let sc = f64::from(*v) * mult;
                        global_slot(s, (sc + sc.signum() * 1e-9).trunc())
                    })
                    .collect();
                push_s("named_legacy", sl);
            }
            filtered_mods = rem.join("\n");
            filtered_mods.as_str()
        } else {
            clean_mods.as_str()
        };
        let has_hdr = matches!(
            slot,
            SlotKind::Armour | SlotKind::Shield | SlotKind::WeaponOff
        ) && hdr.def[..3].iter().any(|&v| v > 0.0);
        let pfx = format!("import_item_{item_id}");
        self.decode_lines(
            mods_for_decoder,
            (slot, pfx.as_str(), "item_line"),
            has_hdr.then_some(hdr),
            out_packets,
        )
    }
}

fn is_redundant_local_armour_stat(s: &str, h: &ItemHeaderInfo) -> bool {
    const RULES: [&str; 3] = [
        "physical_damage_reduction_rating|local_base_armour|armour_and_|armour_evasion_",
        "evasion_rating|local_base_evasion|evasion_and_|armour_and_evasion|armour_evasion_",
        "local_energy_shield|_and_energy_shield",
    ];
    s.starts_with("local_")
        && RULES
            .iter()
            .enumerate()
            .any(|(i, ks)| h.def[i] > 0.0 && ks.split('|').any(|k| s.contains(k)))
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

type EquippedSlots = (
    Vec<(SlotKind, &'static str, String)>,
    Option<(String, String)>,
    Vec<(Option<u32>, String)>,
);

fn parse_equipped_slots(
    active_set: Option<&XmlNode<'_>>,
    weapon_set: usize,
    unsup: &mut Vec<UnsupportedEntry>,
) -> EquippedSlots {
    let Some(set) = active_set else {
        return (Vec::new(), None, Vec::new());
    };
    let raw_slots: Vec<(&str, String)> = set
        .children("Slot")
        .filter_map(|n| {
            let (name, id) = (n.attr("name")?, n.attr("itemId")?);
            (!id.is_empty() && id != "0").then(|| (name, id.to_owned()))
        })
        .collect();
    let mut name_counts: BTreeMap<&str, usize> = BTreeMap::new();
    for (n, _) in &raw_slots {
        if !n.starts_with("Jewel") {
            *name_counts.entry(n).or_insert(0) += 1;
        }
    }
    let is_dup = |n: &str| name_counts.get(n).is_some_and(|&c| c > 1);
    for (&n, &c) in &name_counts {
        if c > 1 {
            unsup.log0(format!("slot_dup:{n}"), n, "duplicate_equip_slot");
        }
    }
    let find_ring = |r| {
        (!is_dup(r))
            .then(|| raw_slots.iter().find(|(n, _)| *n == r))
            .flatten()
            .map(|(_, i)| i.clone())
    };
    let rings = find_ring("Ring 1").zip(find_ring("Ring 2"));
    let swap = weapon_set == 1
        && raw_slots
            .iter()
            .any(|(n, _)| *n == "Weapon 1 Swap" || *n == "Weapon 2 Swap");
    const ALT_WP: &str =
        "Weapon 1|Weapon 2|Weapon 1 Swap|Weapon 2 Swap|Weapon 1 Set 3|Weapon 2 Set 3";
    let (mut slots, mut jewels) = (Vec::new(), Vec::new());
    for (n, id) in raw_slots {
        if let Some(rest) = n.strip_prefix("Jewel") {
            jewels.push((rest.trim().parse::<u32>().ok(), id));
        } else if is_dup(n) {
            continue;
        } else if let Some((s, p)) = pob_slot_spec(n, swap) {
            slots.push((s, p, id));
        } else if ALT_WP.split('|').all(|k| k != n) {
            unsup.log0(format!("slot_unk:{n}:{id}"), n, "unknown_equip_slot");
        }
    }
    (slots, rings, jewels)
}

fn parse_attribute_overrides(
    spec: Option<&XmlNode<'_>>,
    out: &mut Vec<(u32, String)>,
    unsupported: &mut Vec<UnsupportedEntry>,
) {
    let mut record = |u: &mut Vec<UnsupportedEntry>, tok: &str, label: &str| {
        if let Ok(gid) = tok.parse::<u32>() {
            out.push((gid, label.to_owned()));
        } else {
            let s = format!("attribute_override:{tok}");
            u.log0(
                "tree_attribute_overrides",
                s,
                "invalid_attribute_override_node",
            );
        }
    };
    for node in spec.into_iter().flat_map(|s| {
        s.children("Overrides")
            .flat_map(|o| o.children("AttributeOverride"))
            .chain(s.children("AttributeOverride"))
    }) {
        for (attr, label) in [
            ("strNodes", "str"),
            ("dexNodes", "dex"),
            ("intNodes", "int"),
        ] {
            for tok in node.attr(attr).unwrap_or("").split(',').map(str::trim) {
                if !tok.is_empty() {
                    record(unsupported, tok, label);
                }
            }
        }
        for o in node.children("other") {
            let (Some(dn), Some(id)) = (o.attr("dn"), o.attr("id")) else {
                record(unsupported, "other", "");
                continue;
            };
            match dn {
                "Defences" => record(unsupported, id, "defences"),
                "Damage" => record(unsupported, id, "damage"),
                "Cost Efficiency" => record(unsupported, id, "cost_efficiency"),
                _ => {
                    let s = format!("attribute_override:{dn}");
                    unsupported.log0(
                        "tree_attribute_overrides",
                        s,
                        "unknown_attribute_override_choice",
                    );
                }
            }
        }
    }
}

fn parse_pob_config(
    root: &XmlNode<'_>,
) -> Result<(crate::calc::ScenarioInput, bool, Vec<String>), String> {
    use {ConditionKey as C, ScenarioVar as V};
    let mut sc = crate::calc::ScenarioInput {
        base_resistance_penalty: -60.0,
        apply_crit_average: true,
        ..Default::default()
    };
    let (mut bonded, mut quest_lines) = (false, Vec::new());
    let Some(cfg) = root.active_set(("Config", "activeConfigSet", "ConfigSet"), true)? else {
        return Ok((sc, bonded, quest_lines));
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
    let parse_num = |n: &XmlNode<'_>| {
        n.attr("number")
            .and_then(|s| s.parse::<f64>().ok())
            .filter(|v| v.is_finite())
    };
    let mut apply_enemy = |name: &str, v: f64, ph: bool, s: &mut crate::calc::ScenarioInput| {
        const KEYS: &str = "enemyArmour|enemyFireResist|enemyColdResist|enemyLightningResist|enemyChaosResist|enemyPhysicalDamage|enemyFireDamage|enemyColdDamage|enemyLightningDamage|enemyChaosDamage";
        if let Some(b) = KEYS.split('|').position(|k| k == name) {
            if !ph || (seen & (1u16 << b)) == 0 {
                seen |= 1u16 << b;
                match b {
                    0 => s.enemy_armour = v.max(0.0),
                    1..=4 => s.enemy_resists[b] = v,
                    _ => dmg[b - 5] = v.max(0.0),
                }
            }
            return;
        }
        match name {
            "enemyLevel" if (!ph || s.enemy_level.is_none()) && (1.0..=100.0).contains(&v) => {
                s.enemy_level = Some(v.round() as u16);
            }
            "enemyEvasion" if !ph || s.enemy_evasion.is_none() => {
                s.enemy_evasion = Some(v.max(0.0))
            }
            "enemyDistance" if !ph || s.enemy_distance.is_none() => {
                s.enemy_distance = Some(v.max(0.0))
            }
            _ => {}
        }
    };
    for node in cfg.children("Input") {
        let Some(name) = node.attr("name") else {
            continue;
        };
        let (is_true, num) = (node.attr("boolean") == Some("true"), parse_num(node));
        if is_true && let Some(&(_, ck)) = CONDS.iter().find(|&&(k, _)| k == name) {
            sc.conditions.insert(ck);
            continue;
        }
        if let Some(v) = num {
            if let Some(&(_, sv)) = VARS.iter().find(|&&(k, _)| k == name) {
                sc.vars.insert(sv, v);
                continue;
            }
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
            "conditionEnemyFireExposure" if is_true => sc.enemy_exposures[1] = -20.0,
            "conditionEnemyColdExposure" if is_true => sc.enemy_exposures[2] = -20.0,
            "conditionEnemyLightningExposure" if is_true => sc.enemy_exposures[3] = -20.0,
            "usePowerCharges" if is_true => _ = sc.vars.insert(V::PowerCharges, 3.0),
            "useFrenzyCharges" if is_true => _ = sc.vars.insert(V::FrenzyCharges, 3.0),
            "useEnduranceCharges" if is_true => _ = sc.vars.insert(V::EnduranceCharges, 3.0),
            _ if name.starts_with("quest")
                && let Some(v) = node.attr("string") =>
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
    for node in cfg.children("Placeholder") {
        if let (Some(name), Some(v)) = (node.attr("name"), parse_num(node)) {
            apply_enemy(name, v, true, &mut sc);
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
    Ok((sc, bonded, quest_lines))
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
        let Some((key, val)) = line.split_once(':') else {
            continue;
        };
        let v = val.trim();
        match key {
            "Armour" => info.def[0] = parse_val(v),
            "Evasion Rating" | "Evasion" => info.def[1] = parse_val(v),
            "Energy Shield" => info.def[2] = parse_val(v),
            "Block Chance" => info.def[3] = parse_val(v),
            "Quality" => info.quality = parse_val(v),
            "Catalyst" => info.catalyst = v.to_ascii_lowercase(),
            "CatalystQuality" => info.catalyst_quality = parse_val(v),
            "Selected Variant" => info.selected_variant = v.parse().ok(),
            "Rune" if !v.is_empty() && !v.eq_ignore_ascii_case("None") => info.filled_sockets += 1,
            _ => {}
        }
    }
    info
}

fn format_scaled_num(v: f64, is_float: bool) -> String {
    if !is_float {
        return format!("{}", v.round() as i64);
    }
    let s = format!("{:.2}", (v * 100.0).round() / 100.0);
    s.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// Linear-time O(N) PoB numeric range expansion `(min-max)` using `{range:R}`.
fn expand_pob_ranges(line: &str, range: f64) -> String {
    if !line.contains('(') || line.len() > MAX_MOD_LINE_BYTES {
        return line.to_owned();
    }
    let (mut out, mut rest, r) = (
        String::with_capacity(line.len()),
        line,
        range.clamp(0.0, 1.0),
    );
    while let Some(open) = rest.find('(') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let parsed = after.find(')').and_then(|close| {
            let inner = &after[..close];
            let s0 = usize::from(inner.starts_with('-'));
            let d = inner[s0..].find('-')? + s0;
            let (a, b): (f64, f64) = (
                inner[..d].trim().parse().ok()?,
                inner[d + 1..].trim().parse().ok()?,
            );
            Some((
                close,
                format_scaled_num(a + r * (b - a), inner.contains('.')),
            ))
        });
        if let Some((close, num)) = parsed {
            out.push_str(&num);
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
        if (first_only && scaled) || !c.is_ascii_digit() {
            out.push(c);
            continue;
        }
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
        } else {
            out.push_str(&num);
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
    let (mut out, mut anoints, mut logical) = (Vec::new(), Vec::new(), Vec::<String>::new());
    let (mut seen_end, mut non_hdr, mut can_join) = (false, 0usize, false);
    for line in raw_text.lines().map(str::trim) {
        if line.is_empty() || line == "--------" || is_item_header_line(line) {
            seen_end |= ((line.is_empty() || line == "--------") && non_hdr > 0)
                || line.starts_with("Implicits:");
            can_join = false;
            continue;
        }
        if !seen_end {
            non_hdr += 1;
            if non_hdr <= 2 {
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
        if let Some(t) = line.strip_prefix("Allocates ").map(str::trim) {
            if !t.is_empty() {
                anoints.push(t.to_owned());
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
            out.push(s);
        }
    }
    (out.join("\n"), anoints)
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

fn parse_nn<T: std::str::FromStr>(
    n: &XmlNode<'_>,
    attr: &str,
    (def, err_v): (T, T),
    on_err: impl FnOnce(&str),
) -> T {
    let Some(s) = n.non_nil(attr) else { return def };
    s.parse().unwrap_or_else(|_| {
        on_err(s);
        err_v
    })
}

fn parse_nz(n: &XmlNode<'_>, attr: &str, on_err: impl FnOnce(&str)) -> usize {
    let min = std::num::NonZeroUsize::MIN;
    parse_nn(n, attr, (min, min), on_err).get()
}

fn parse_skills(
    root: &XmlNode<'_>,
    active_item_set: Option<&XmlNode<'_>>,
    pack: Option<&GamePack>,
    build: &mut BuildSpec,
) -> Result<(String, usize), String> {
    let items_node = root.unique_child("Items")?;
    let item_attr = |k| {
        active_item_set
            .and_then(|n| n.attr(k))
            .or_else(|| items_node.and_then(|n| n.attr(k)))
    };
    let (unsup, mut raw_ws) = (&mut build.import_unsupported, 0usize);
    match (item_attr("weaponSet"), item_attr("useSecondWeaponSet")) {
        (Some("1"), _) => {}
        (Some("2"), _) => raw_ws = 1,
        (Some("3"), _) => raw_ws = 2,
        (Some(v), _) => unsup.log0("items:weaponSet", v, "invalid_weapon_set"),
        (None, Some("true")) => raw_ws = 1,
        (None, None | Some("false")) => {}
        (None, Some(v)) => unsup.log0("items:useSecondWeaponSet", v, "invalid_weapon_set"),
    }
    let main_group_idx = root.unique_child("Build")?.map_or(1, |n| {
        parse_nz(n, "mainSocketGroup", |s| {
            unsup.log0("build:mainSocketGroup", s, "invalid_main_socket_group");
        })
    });
    let Some(skill_set) = root.active_set(("Skills", "activeSkillSet", "SkillSet"), true)? else {
        return Ok((String::new(), raw_ws));
    };
    let is_sup = |sid: &str| {
        !sid.is_empty()
            && pack
                .and_then(|p| p.primary_skill_set(sid).map(|s| s.is_support))
                .unwrap_or_else(|| sid.starts_with("Support") || sid.contains("SupportPlayer"))
    };

    struct SkillGroup {
        sets: [bool; 3],
        chosen: Option<usize>,
        supports: Vec<(String, Option<u16>)>,
        gems: Vec<ParsedGem>,
        missing: Vec<(String, &'static str)>,
    }
    let mut skills = Vec::<SkillGroup>::new();
    for (gi, snode) in skill_set.children("Skill").enumerate() {
        let mut flag = |a: &str, d: bool| match snode.attr(a) {
            None => d,
            Some("true") => true,
            Some("false") => false,
            Some(v) => {
                unsup.log0(format!("skill_flag:{gi}:{a}"), v, "invalid_skill_flag");
                false
            }
        };
        let (en, s1, s2) = (
            flag("enabled", true),
            flag("set1", true),
            flag("set2", true),
        );
        let sets = if en {
            [s1, s2, flag("set3", s1 && s2)]
        } else {
            [false; 3]
        };
        let main_idx = parse_nz(snode, "mainActiveSkill", |s| {
            unsup.log0(format!("skill_main:{gi}"), s, "invalid_main_active_skill");
        });
        let (mut gems, mut supports, mut missing) = (Vec::new(), Vec::new(), Vec::new());
        for gnode in snode.children("Gem") {
            let sid = gnode.attr("skillId").unwrap_or_default().to_owned();
            let name = gnode.attr("nameSpec").unwrap_or_default().to_owned();
            let lbl = if !sid.is_empty() {
                sid.as_str()
            } else if !name.is_empty() {
                name.as_str()
            } else {
                "unnamed_gem"
            };
            match gnode.attr("enabled") {
                None | Some("true") => {}
                Some("false") => continue,
                Some(_) => {
                    missing.push((lbl.to_owned(), "invalid_gem_enabled"));
                    continue;
                }
            }
            let corrupt = parse_nn(gnode, "corruptLevel", (0i32, 0), |_| {
                missing.push((lbl.to_owned(), "invalid_gem_corrupt_level"));
            });
            let quality = parse_nn(gnode, "quality", (0u16, 0), |_| {
                missing.push((lbl.to_owned(), "invalid_gem_quality"));
            });
            let raw_lvl = gnode.attr("level");
            let level = raw_lvl.map_or(1u16, |s| match s.parse::<i32>() {
                Ok(l) if l >= 1 => l.saturating_add(corrupt).clamp(0, i32::from(u16::MAX)) as u16,
                _ => {
                    if s != "0" {
                        let w = if sid.is_empty() { s } else { sid.as_str() };
                        missing.push((w.to_owned(), "invalid_gem_level"));
                    }
                    0
                }
            });
            if sid.is_empty() {
                missing.push((lbl.to_owned(), "missing_gem_skill_id"));
            } else if is_sup(&sid) {
                supports.push((sid, raw_lvl.map(|_| level)));
                continue;
            }
            let minion = gnode.non_nil("skillMinion").map(|m| {
                let sk = parse_nn(gnode, "skillMinionSkill", (1u8, 0), |_| {
                    missing.push((m.to_owned(), "invalid_minion_skill_index"));
                });
                (m.to_owned(), sk)
            });
            let set_index = parse_nn(
                gnode,
                "statSetIndex",
                (std::num::NonZeroU8::MIN, std::num::NonZeroU8::MAX),
                |_| missing.push((sid.clone(), "invalid_skill_set_index")),
            )
            .get()
                - 1;
            gems.push(ParsedGem {
                name,
                sid,
                level,
                quality,
                set_index,
                minion,
            });
        }
        let mut chosen = (!gems.is_empty()).then(|| {
            if main_idx <= gems.len() {
                main_idx - 1
            } else {
                0
            }
        });
        if chosen.is_some_and(|i| gems[i].sid.starts_with("Meta")) {
            chosen = gems
                .iter()
                .position(|g| !g.sid.starts_with("Meta") && !g.sid.is_empty())
                .or(chosen);
        }
        skills.push(SkillGroup {
            sets,
            chosen,
            supports,
            gems,
            missing,
        });
    }

    fn chosen_gem(g: &SkillGroup) -> Option<&ParsedGem> {
        g.gems.get(g.chosen?)
    }
    let has_skill = |g: &SkillGroup| {
        g.sets.iter().any(|&b| b)
            && chosen_gem(g).is_some_and(|c| !c.name.is_empty() || !c.sid.is_empty())
    };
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
    let mut seen_buffs = BTreeMap::<String, (u16, u16)>::new();
    for (i, grp) in skills.iter().enumerate().filter(|(_, g)| g.sets[eff_ws]) {
        for (mi, (name, r)) in grp.missing.iter().enumerate() {
            unsup.log0(format!("missing_gem:{i}:{mi}"), name, *r);
        }
        let (is_main_grp, mut grp_has_buff) = (Some(i) == chosen_idx, false);
        let main_sid = chosen_gem(grp).map_or("", |c| c.sid.as_str());
        for gem in &grp.gems {
            if is_main_grp && gem.sid == main_sid || gem.sid.is_empty() {
                continue;
            }
            let Some(p) = pack else {
                let k = format!("secondary_skill:{i}:{}", gem.sid);
                unsup.log(k, &gem.sid, f64::from(gem.level), "missing_game_pack");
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
                let k = format!("secondary_skill:{i}:{}", gem.sid);
                unsup.log(k, &gem.sid, f64::from(gem.level), "unknown_secondary_skill");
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
                    let k = format!("duplicate_buff:{i}:{eff_id}");
                    unsup.log(
                        k,
                        &eff_id,
                        f64::from(gem.level),
                        "conflicting_duplicate_buff",
                    );
                }
                continue;
            }
            seen_buffs.insert(eff_id.clone(), (gem.level, gem.quality));
            if gem.quality > 0 {
                build
                    .active_buff_qualities
                    .push((eff_id.clone(), gem.quality));
            }
            build.active_buffs.push((eff_id, gem.level));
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
    let main_name = if let Some(g) = chosen_idx.map(|i| &skills[i])
        && let Some(c) = chosen_gem(g)
    {
        if !c.sid.is_empty() {
            build.skill_level = Some((c.sid.clone(), c.level));
        }
        (build.skill_quality, build.skill_set_index) = (c.quality, c.set_index);
        build.active_minion = c.minion.clone().map(|(m, sk)| (m, c.level, sk));
        for (s, l) in &g.supports {
            build.linked_supports.push(s.clone());
            if let Some(lv) = *l {
                build.linked_support_levels.push((s.clone(), lv));
            }
        }
        c.name.clone()
    } else {
        String::new()
    };
    Ok((main_name, eff_ws))
}

const MAX_XML_DEPTH: usize = 64;

#[derive(Default)]
struct XmlNode<'a> {
    tag: &'a str,
    attrs: Vec<(&'a str, Cow<'a, str>)>,
    text: String,
    children: Vec<XmlNode<'a>>,
}

impl<'a> XmlNode<'a> {
    fn attr(&self, k: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(n, _)| *n == k)
            .map(|(_, v)| v.as_ref())
    }
    fn non_nil(&self, k: &str) -> Option<&str> {
        self.attr(k).filter(|s| !s.is_empty() && *s != "nil")
    }
    fn children<'b>(&'b self, tag: &'b str) -> impl Iterator<Item = &'b Self> {
        self.children.iter().filter(move |c| c.tag == tag)
    }
    fn unique_child(&self, tag: &str) -> Result<Option<&Self>, String> {
        let mut it = self.children.iter().filter(|c| c.tag == tag);
        let first = it.next();
        it.next()
            .is_none()
            .ok_or_else(|| format!("duplicate `<{tag}>`"))?;
        Ok(first)
    }
    fn active_set(
        &self,
        (outer, attr, inner): (&str, &str, &str),
        fb: bool,
    ) -> Result<Option<&Self>, String> {
        let Some(o) = self.unique_child(outer)? else {
            return Ok(None);
        };
        let kids: Vec<&Self> = o.children.iter().filter(|c| c.tag == inner).collect();
        if kids.is_empty() {
            return Ok(fb.then_some(o));
        }
        let mut seen = BTreeSet::new();
        for id in kids.iter().filter_map(|c| c.attr("id")) {
            seen.insert(id)
                .ok_or_else(|| format!("duplicate `<{inner} id=\"{id}\">`"))?;
        }
        let id = o.attr(attr).unwrap_or("1");
        kids.iter()
            .copied()
            .find(|c| c.attr("id") == Some(id))
            .or_else(|| (o.attr(attr).is_none() && kids.len() == 1).then(|| kids[0]))
            .map(Some)
            .ok_or_else(|| format!("missing `<{inner} id=\"{id}\">` for `{attr}`"))
    }
    fn active_spec(&self) -> Result<Option<&Self>, String> {
        let Some(t) = self.unique_child("Tree")? else {
            return Ok(None);
        };
        let specs: Vec<&Self> = t.children("Spec").collect();
        let Some(raw) = t.attr("activeSpec") else {
            return (specs.len() <= 1)
                .then(|| specs.first().copied())
                .ok_or_else(|| "ambiguous `<Spec>` without `activeSpec`".into());
        };
        let idx = raw
            .parse::<usize>()
            .ok()
            .filter(|&i| i >= 1 && i <= specs.len());
        idx.map(|i| Some(specs[i - 1]))
            .ok_or_else(|| format!("invalid `activeSpec=\"{raw}\"`"))
    }
}

fn trim_xml_ws(s: &str) -> &str {
    s.trim_start_matches([' ', '\t', '\n', '\r'])
}

fn is_xml_char(v: u32) -> bool {
    matches!(v, 0x9 | 0xA | 0xD | 0x20..=0xD7FF | 0xE000..=0xFFFD | 0x10000..=0x10FFFF)
}

fn take_xml_name(s: &str) -> Option<(&str, &str)> {
    let mut it = s.char_indices();
    let (_, f) = it.next()?;
    (f.is_alphabetic() || matches!(f, '_' | ':')).then(|| {
        let end = it
            .find(|&(_, c)| !(c.is_alphanumeric() || matches!(c, '_' | '-' | ':' | '.')))
            .map_or(s.len(), |(i, _)| i);
        s.split_at(end)
    })
}

fn take_xml_attr(s: &str) -> Result<(&str, &str, &str), String> {
    let (k, rem) = take_xml_name(s).ok_or("invalid XML attribute name")?;
    let rem = trim_xml_ws(trim_xml_ws(rem).strip_prefix('=').ok_or("missing `=`")?);
    let q = rem
        .bytes()
        .next()
        .filter(|&b| b == b'"' || b == b'\'')
        .ok_or("unquoted attr")?;
    let qe = rem[1..].find(q as char).ok_or("unclosed attr")?;
    Ok((k, &rem[1..1 + qe], &rem[qe + 2..]))
}

fn unescape_xml(s: &str, is_attr: bool) -> Result<Cow<'_, str>, String> {
    if !s.contains('&') && !(is_attr && s.contains(['\t', '\n', '\r'])) {
        return Ok(Cow::Borrowed(s));
    }
    let (mut out, mut rest) = (String::with_capacity(s.len()), s);
    let push_lit = |dst: &mut String, c: &str| {
        if is_attr && c.contains(['\t', '\n', '\r']) {
            dst.push_str(&c.replace(['\t', '\n', '\r'], " "));
        } else {
            dst.push_str(c);
        }
    };
    while let Some(amp) = rest.find('&') {
        push_lit(&mut out, &rest[..amp]);
        let a = &rest[amp + 1..];
        let semi = a
            .bytes()
            .position(|b| !(b.is_ascii_alphanumeric() || b == b'#'))
            .filter(|&i| a.as_bytes()[i] == b';')
            .ok_or("malformed XML entity")?;
        let tok = &a[..semi];
        let ch = match tok {
            "amp" => '&',
            "lt" => '<',
            "gt" => '>',
            "quot" => '"',
            "apos" => '\'',
            _ => tok
                .strip_prefix('#')
                .and_then(|n| {
                    let (raw, r) = n.strip_prefix('x').map_or((n, 10), |h| (h, 16));
                    let d = raw.trim_start_matches('0');
                    let ok = !d.is_empty() && raw.bytes().all(|b| (b as char).is_digit(r));
                    let v = ok.then(|| u32::from_str_radix(d, r).ok())??;
                    is_xml_char(v).then(|| char::from_u32(v))?
                })
                .ok_or_else(|| format!("invalid XML entity `&{tok};`"))?,
        };
        out.push(ch);
        rest = &a[semi + 1..];
    }
    push_lit(&mut out, rest);
    Ok(Cow::Owned(out))
}

fn push_xml_node<'a>(st: &mut [XmlNode<'a>], rt: &mut Option<XmlNode<'a>>, n: XmlNode<'a>) {
    if let Some(p) = st.last_mut() {
        p.children.push(n);
    } else {
        *rt = Some(n);
    }
}

fn parse_xml<'a>(xml: &'a str) -> Result<XmlNode<'a>, String> {
    xml.chars()
        .all(|c| is_xml_char(c as u32))
        .ok_or("invalid XML character")?;
    let mut s = xml.strip_prefix('\u{FEFF}').unwrap_or(xml);
    if let Some(r) = s.strip_prefix("<?xml")
        && r.starts_with([' ', '\t', '\n', '\r'])
    {
        let end = r.find("?>").ok_or("unclosed XML declaration")?;
        let (mut d, mut st) = (trim_xml_ws(&r[..end]), 0u8);
        while !d.is_empty() {
            let (k, v, after) = take_xml_attr(d)?;
            let enc = v.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
                && v.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'));
            st = match k {
                "version" if st == 0 && matches!(v, "1.0" | "1.1") => 1,
                "encoding" if st == 1 && enc => 2,
                "standalone" if (1..=2).contains(&st) && matches!(v, "yes" | "no") => 3,
                _ => return Err("invalid XML declaration".into()),
            };
            d = trim_xml_ws(after);
            (d.is_empty() || d.len() < after.len()).ok_or("invalid XML declaration")?;
        }
        (st >= 1).ok_or("missing version in XML declaration")?;
        s = &r[end + 2..];
    }
    let (mut stack, mut root): (Vec<XmlNode<'a>>, Option<XmlNode<'a>>) = (Vec::new(), None);
    while let Some(lt) = s.find('<') {
        let txt = &s[..lt];
        (!txt.contains("]]>")).ok_or("invalid `]]>` in XML")?;
        if let Some(cur) = stack.last_mut() {
            if !txt.is_empty() {
                cur.text.push_str(&unescape_xml(txt, false)?);
            }
        } else {
            trim_xml_ws(txt).is_empty().ok_or("text outside root XML")?;
        }
        s = &s[lt..];
        if let Some(r) = s.strip_prefix("<!--") {
            let end = r.find("-->").ok_or("unclosed XML comment")?;
            (!r[..end].contains("--") && !r[..end].ends_with('-')).ok_or("invalid XML comment")?;
            s = &r[end + 3..];
        } else if let Some(r) = s.strip_prefix("<![CDATA[") {
            let cur = stack.last_mut().ok_or("CDATA outside root XML")?;
            let end = r.find("]]>").ok_or("unclosed XML CDATA")?;
            cur.text.push_str(&r[..end]);
            s = &r[end + 3..];
        } else if let Some(r) = s.strip_prefix("<?") {
            let (tgt, rem) = take_xml_name(r).ok_or("invalid XML PI")?;
            (!tgt.eq_ignore_ascii_case("xml")).ok_or("misplaced XML declaration")?;
            let end = rem.find("?>").ok_or("unclosed XML PI")?;
            (end == 0 || rem.starts_with([' ', '\t', '\n', '\r'])).ok_or("invalid XML PI")?;
            s = &rem[end + 2..];
        } else if let Some(r) = s.strip_prefix("</") {
            let (name, rem) = take_xml_name(r).ok_or("invalid XML closing tag")?;
            s = trim_xml_ws(rem)
                .strip_prefix('>')
                .ok_or("malformed XML closing tag")?;
            let node = stack.pop().ok_or("unexpected XML closing tag")?;
            (node.tag == name).ok_or_else(|| format!("mismatched `</{name}>`"))?;
            push_xml_node(&mut stack, &mut root, node);
        } else if s.starts_with("<!") {
            return Err("unsupported XML declaration".into());
        } else {
            (!(stack.is_empty() && root.is_some())).ok_or("multiple XML roots")?;
            (stack.len() < MAX_XML_DEPTH).ok_or("XML depth exceeded")?;
            let (tag, mut cur) = take_xml_name(&s[1..]).ok_or("invalid XML opening tag")?;
            let mut attrs = Vec::new();
            let self_close = loop {
                let rem = trim_xml_ws(cur);
                let had_ws = rem.len() < cur.len();
                cur = rem;
                if let Some(r) = cur.strip_prefix("/>") {
                    cur = r;
                    break true;
                }
                if let Some(r) = cur.strip_prefix('>') {
                    cur = r;
                    break false;
                }
                had_ws.ok_or_else(|| format!("expected whitespace in `<{tag}>`"))?;
                let (aname, raw_v, next) = take_xml_attr(cur)?;
                (!attrs.iter().any(|(k, _)| *k == aname)).ok_or("duplicate XML attribute")?;
                (!raw_v.contains('<')).ok_or("invalid `<` in XML attribute")?;
                attrs.push((aname, unescape_xml(raw_v, true)?));
                cur = next;
            };
            let node = XmlNode {
                tag,
                attrs,
                ..Default::default()
            };
            if self_close {
                push_xml_node(&mut stack, &mut root, node);
            } else {
                stack.push(node);
            }
            s = cur;
        }
    }
    (stack.is_empty() && !s.contains("]]>") && trim_xml_ws(s).is_empty())
        .ok_or("malformed build XML")?;
    root.ok_or_else(|| "empty build XML".into())
}

fn parse_minimal_pob_xml(root: &XmlNode<'_>) -> Result<DecodedBuildCode, String> {
    let build = root
        .unique_child("Build")?
        .ok_or("missing <Build> element in build XML")?;
    let level = build.attr("level").map_or(Ok(1), |s| {
        s.parse::<u8>()
            .ok()
            .filter(|l| (1..=100).contains(l))
            .ok_or_else(|| format!("invalid build level `{s}`"))
    })?;
    let mut passive_nodes = Vec::new();
    for t in root
        .active_spec()?
        .and_then(|n| n.attr("nodes"))
        .unwrap_or("")
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        passive_nodes.push(
            t.parse()
                .map_err(|_| format!("invalid passive node id `{t}`"))?,
        );
    }
    Ok(DecodedBuildCode {
        level,
        class_name: build.attr("className").unwrap_or("Unknown").to_owned(),
        ascendancy_name: build.attr("ascendClassName").unwrap_or_default().to_owned(),
        passive_nodes,
        raw_items: Vec::new(),
    })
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
