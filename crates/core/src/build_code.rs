//! Minimal, bounds-checked PoB Build Code decoder (URL-safe Base64 + zlib + lean XML).
//! Enforces pre-allocation compressed and decompressed caps; zero `quick-xml` or `base64` deps.

mod augments;
pub(crate) mod quests;

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;

use flate2::read::ZlibDecoder;
use serde::{Deserialize, Serialize};

use crate::build_document::{BuildMeta, Gem};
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
    pub notes: String,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meta: Option<BuildMeta>,
}

type RadiusJewelGrant = (u32, u16, bool, String, f64);
type ItemDecodeOutputs<'a> = (
    &'a mut Vec<u32>,
    &'a mut Vec<SourcePacket>,
    &'a mut Vec<RadiusJewelGrant>,
);
type ParsedPobConfig = (
    crate::calc::ScenarioInput,
    bool,
    Vec<String>,
    [bool; 3],
    bool,
);

#[derive(Debug, Default)]
struct ItemHeaderInfo {
    unique: Option<bool>,
    def: [f64; 4],
    spirit: f64,
    quality: f64,
    corrupted: bool,
    catalyst: String,
    catalyst_quality: f64,
    selected_variant: Option<u32>,
    runes: Vec<String>,
    socket_class: Option<u16>,
    radius: u16,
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

/// Imports a PoB URL-safe Base64 + zlib build code with the effective stage metadata.
pub fn import_build_code(
    code: &str,
    pack: Option<&GamePack>,
    decoder: Option<&ClipboardDecoder>,
) -> Result<ImportedBuild, String> {
    import_build_xml(&inflate_build_xml(code)?, pack, decoder)
}

pub(crate) fn import_build_xml(
    xml: &str,
    pack: Option<&GamePack>,
    decoder: Option<&ClipboardDecoder>,
) -> Result<ImportedBuild, String> {
    let root = parse_xml(xml)?;
    let decoded = parse_minimal_pob_xml(&root)?;
    let (mut items_by_id, mut unsup) =
        (BTreeMap::<String, Result<String, bool>>::new(), Vec::new());
    for item in root
        .unique_child("Items")?
        .into_iter()
        .flat_map(|n| n.children("Item"))
    {
        let Some(id) = item.attr("id") else { continue };
        let txt = item.text.trim();
        let entry = (!txt.is_empty()).then(|| txt.to_owned()).ok_or(false);
        if let Some(slot) = items_by_id.get_mut(id) {
            if *slot != Err(true) {
                log_item_err(&mut unsup, "item_def_dup", id, "duplicate_item_id");
            }
            *slot = Err(true);
        } else {
            items_by_id.insert(id.to_owned(), entry);
        }
    }
    let active_item_set = root.active_set(("Items", "activeItemSet", "ItemSet"))?;
    let mut build = BuildSpec {
        level: decoded.level,
        class_name: decoded.class_name.clone(),
        base_life: 28.0 + f64::from(decoded.level) * 12.0,
        base_mana: 34.0 + f64::from(decoded.level) * 4.0,
        weapons: Vec::new(),
        skip_base_implicits: true,
        allocated_passives: decoded.passive_nodes,
        ..BuildSpec::default()
    };
    let spec = root.active_spec()?;
    let native = root.unique_child("PoBR")?;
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
            unsup.log0(
                format!("variant_override:{l}"),
                l,
                "invalid_variant_override",
            );
        }
    }

    let (scenario, enable_bonded_mods, quest_lines, use_max_charges, in_demon_form) =
        parse_pob_config(&root, &mut build, native.is_some(), &mut unsup)?;
    build.scenario = scenario;
    build.use_max_charges = use_max_charges;
    let mut meta = BuildMeta {
        notes: decoded.notes,
        ascendancy_name: decoded.ascendancy_name.clone(),
        has_native_inputs: native.is_some(),
        ..Default::default()
    };
    let (main_skill_name, eff_ws) = parse_skills(
        &root,
        active_item_set,
        pack,
        in_demon_form,
        &mut build,
        &mut meta,
    )?;
    meta.active_weapon_set = (eff_ws + 1) as u8;
    if let Some(ck) = [ConditionKey::WeaponSetOne, ConditionKey::WeaponSetTwo].get(eff_ws) {
        build.scenario.conditions.insert(*ck);
    }
    let mut seen_item_ids = BTreeSet::new();
    let (equipped_slots, slot_jewels, squire_slots, equip_jewels, active_flasks) =
        parse_equipped_slots(
            active_item_set,
            eff_ws,
            &mut meta.slot_item_ids,
            &mut seen_item_ids,
            &mut unsup,
        );
    // Spec.nodes contains all allocations. Only the effective weapon set contributes to evaluation.
    if let Some(spec) = spec {
        let mut inactive = BTreeSet::new();
        for (i, key) in ["WeaponSet1", "WeaponSet2", "WeaponSet3"]
            .iter()
            .enumerate()
        {
            if let Some(ids) = spec.unique_child(key)?.and_then(|n| n.attr("nodes")) {
                for token in ids.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                    let id = token
                        .parse::<u32>()
                        .map_err(|_| "invalid weapon set passive")?;
                    meta.weapon_set_nodes[i].push(id);
                    if i != eff_ws {
                        inactive.insert(id);
                    }
                }
            }
        }
        build.allocated_passives.retain(|n| !inactive.contains(n));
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

    let get_raw = |id: &str, inst: String, u: &mut Vec<UnsupportedEntry>| match items_by_id.get(id)
    {
        Some(Ok(r)) => Some(r.as_str()),
        Some(Err(true)) => None,
        _ => {
            u.log0(inst, format!("item_id:{id}"), "missing_item_ref");
            None
        }
    };
    let (mut total_socketed_runes, mut corrupted_items, mut grand_spectrums) =
        (0usize, 0usize, 0usize);
    let mut ring_pkt_ranges: [Vec<(usize, usize)>; 2] = [Vec::new(), Vec::new()];
    let mut other_jewellery_pkt_ranges: Vec<(usize, usize)> = Vec::new();
    let mut wand_pkt_ranges: Vec<(usize, usize)> = Vec::new();
    let mut has_bow = false;
    for (slot, base_pat, id, position) in equipped_slots {
        let Some(raw) = get_raw(&id, format!("slot_item:{id}"), sink.unsupported) else {
            continue;
        };
        let (mut hdr, mut dslot) = (extract_item_header_info(raw), slot);
        let mut is_wand = false;
        let mut flask_base = None;
        if hdr.corrupted && !matches!(slot, SlotKind::Flask | SlotKind::Charm) {
            corrupted_items += 1;
        }
        if let Some(p) = pack {
            if let Some(br) = sink.resolve_base(p, raw, false, format!("slot_base:{id}")) {
                if !base_matches_pat(br, base_pat) {
                    sink.unsupported
                        .log0(format!("slot_mismatch:{id}"), &br.id, "slot_mismatch");
                    continue;
                }
                hdr.socket_class = Some(br.item_class);
                if br.id.contains("/Bows/") {
                    has_bow = true;
                }
                if br.id.contains("/Wands/") {
                    is_wand = true;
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
                if matches!(slot, SlotKind::Flask | SlotKind::Charm) {
                    flask_base = Some(br.id.as_str());
                }
                build.equipped_bases.push((slot, br.id.clone()));
                if slot == SlotKind::Flask && active_flasks.contains(&id) {
                    build.scenario.conditions.insert(ConditionKey::DuringFlask);
                    if br.id.contains("FlaskLife") {
                        build
                            .scenario
                            .conditions
                            .insert(ConditionKey::UsedLifeFlaskRecently);
                    }
                    if br.id.contains("FlaskMana") {
                        build
                            .scenario
                            .conditions
                            .insert(ConditionKey::UsedManaFlaskRecently);
                    }
                }
            }
        } else {
            if slot == SlotKind::Flask && active_flasks.contains(&id) {
                build.scenario.conditions.insert(ConditionKey::DuringFlask);
                if raw.contains("Life Flask") {
                    build
                        .scenario
                        .conditions
                        .insert(ConditionKey::UsedLifeFlaskRecently);
                }
                if raw.contains("Mana Flask") {
                    build
                        .scenario
                        .conditions
                        .insert(ConditionKey::UsedManaFlaskRecently);
                }
            }
            (build.base_armour, build.base_evasion, build.base_es) = (
                build.base_armour + hdr.def[0],
                build.base_evasion + hdr.def[1],
                build.base_es + hdr.def[2],
            );
            if hdr.def[3] > 0.0 && matches!(slot, SlotKind::Shield | SlotKind::WeaponOff) {
                build.base_block_chance = build.base_block_chance.max(hdr.def[3]);
            }
        }
        if !matches!(slot, SlotKind::Jewel | SlotKind::Flask | SlotKind::Charm) {
            total_socketed_runes += hdr.runes.len();
        }
        if hdr.quality > 0.0 && matches!(slot, SlotKind::WeaponMain | SlotKind::WeaponOff) {
            build.weapon_quality[usize::from(slot == SlotKind::WeaponOff)] = hdr.quality;
        }
        let pkt_start = build.packets.len();
        sink.decode_item(
            (raw, dslot, &id, false, None),
            &hdr,
            (
                &mut build.allocated_passives,
                &mut build.packets,
                &mut build.radius_jewel_grants,
            ),
        )?;
        if let Some(base) = flask_base {
            crate::resolve::attach_flask(
                &mut build.flask_quality,
                &mut build.packets[pkt_start..],
                base,
                hdr.quality as u16,
                position.map(|pos| (pos, hdr.unique)),
            );
        }
        let pkt_end = build.packets.len();
        if pkt_end > pkt_start {
            if slot == SlotKind::Jewellery
                && let Some(rn @ (1 | 2)) = position
            {
                ring_pkt_ranges[usize::from(rn - 1)].push((pkt_start, pkt_end));
            } else if base_pat == "/Rings/" || base_pat == "/Amulets/" {
                other_jewellery_pkt_ranges.push((pkt_start, pkt_end));
            }
            if is_wand {
                wand_pkt_ranges.push((pkt_start, pkt_end));
            }
        }
    }
    reflect_ring(&mut build.packets, &mut ring_pkt_ranges);
    // Apply Ingenuity ring-effect bonuses, Mystic Attunement (`equipped_jewellery_effect_of_bonuses_+%`),
    // and Arcane Archery (`keystone_arcane_archery` 50% less bonuses from equipped Wand while wielding a Bow).
    let (mut r1_eff, mut r2_eff, mut jew_eff, mut arcane_archery) =
        (0.0_f64, 0.0_f64, 0.0_f64, false);
    for p in &build.packets {
        for s in &p.slots {
            match s.stat_id.as_str() {
                "equipped_ring1_effect_of_bonuses_+%" => r1_eff += s.value,
                "equipped_ring2_effect_of_bonuses_+%" => r2_eff += s.value,
                "equipped_jewellery_effect_of_bonuses_+%" => jew_eff += s.value,
                "keystone_arcane_archery" if s.value != 0.0 => arcane_archery = true,
                _ => {}
            }
        }
    }
    if let Some(p) = pack {
        for &gid in &build.allocated_passives {
            if let Some(n) = p.passives.iter().find(|n| n.graph_id == gid) {
                for (sid, val) in &n.stats {
                    if sid == "equipped_jewellery_effect_of_bonuses_+%" {
                        jew_eff += f64::from(*val);
                    } else if sid == "keystone_arcane_archery" && *val != 0 {
                        arcane_archery = true;
                    }
                }
            }
        }
    }
    let scale_ranges = |pkts: &mut [SourcePacket], ranges: &[(usize, usize)], mult: f64| {
        if (mult - 1.0).abs() < 1e-9 {
            return;
        }
        for &(lo, hi) in ranges {
            for p in &mut pkts[lo..hi] {
                for s in &mut p.slots {
                    if s.stat_id == REFLECT_RING {
                        continue;
                    }
                    let scaled = s.value * mult;
                    s.value = if (s.value - s.value.round()).abs() < 1e-9 {
                        (scaled + scaled.signum() * 1e-9).trunc()
                    } else {
                        scaled
                    };
                }
            }
        }
    };
    scale_ranges(
        &mut build.packets,
        &ring_pkt_ranges[0],
        (1.0 + (r1_eff + jew_eff) / 100.0).max(0.0),
    );
    scale_ranges(
        &mut build.packets,
        &ring_pkt_ranges[1],
        (1.0 + (r2_eff + jew_eff) / 100.0).max(0.0),
    );
    scale_ranges(
        &mut build.packets,
        &other_jewellery_pkt_ranges,
        (1.0 + jew_eff / 100.0).max(0.0),
    );
    if arcane_archery && has_bow {
        scale_ranges(&mut build.packets, &wand_pkt_ranges, 0.5);
    }
    for (squire_slot, id) in squire_slots {
        let Some(raw) = get_raw(&id, format!("squire_item:{id}"), sink.unsupported) else {
            continue;
        };
        build.has_squire = true;
        let hdr = extract_item_header_info(raw);
        if squire_slot.is_weapon()
            && let Some(p) = pack
            && let Some(br) = sink.resolve_base(p, raw, false, format!("squire_base:{id}"))
            && let Some(w) = &br.weapon
        {
            let q = 1.0 + hdr.quality.max(0.0) / 100.0;
            build.squire_weapons.push(crate::calc::WeaponSpec {
                slot: squire_slot,
                base_phys_min: f64::from(w.damage_min) * q,
                base_phys_max: f64::from(w.damage_max) * q,
                base_aps: if w.speed_ms > 0 {
                    1000.0 / f64::from(w.speed_ms)
                } else {
                    1.0
                },
                base_crit_pct: f64::from(w.crit_chance) / 100.0,
                ..Default::default()
            });
        }
        sink.decode_item(
            (raw, squire_slot, &id, true, None),
            &hdr,
            (
                &mut build.allocated_passives,
                &mut build.packets,
                &mut build.radius_jewel_grants,
            ),
        )?;
    }
    let (mut has_ruby, mut has_emerald, mut has_sapphire) = (false, false, false);
    let mut record_jewel_color = |raw: &str, base_name: Option<&str>| {
        let mut hit = |n: &str| {
            let t = n.trim();
            has_ruby |= t == "Ruby" || t.ends_with(" Ruby");
            has_emerald |= t == "Emerald" || t.ends_with(" Emerald");
            has_sapphire |= t == "Sapphire" || t.ends_with(" Sapphire");
        };
        if let Some(bn) = base_name {
            hit(bn);
        } else {
            for line in raw.lines().take(5) {
                hit(line);
            }
        }
    };
    for (eq_slot, id) in equip_jewels {
        let Some(raw) = get_raw(&id, format!("equip_jewel:{id}"), sink.unsupported) else {
            continue;
        };
        let hdr = extract_item_header_info(raw);
        if hdr.corrupted {
            corrupted_items += 1;
        }
        if raw.contains("Grand Spectrum") {
            grand_spectrums += 1;
        }
        if eq_slot == SlotKind::Jewel {
            record_jewel_color(raw, None);
        }
        sink.decode_item(
            (raw, eq_slot, &id, false, None),
            &hdr,
            (
                &mut build.allocated_passives,
                &mut build.packets,
                &mut build.radius_jewel_grants,
            ),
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
        let Some(raw) = get_raw(
            &id,
            format!("socket_jewel_item:{nid}:{id}"),
            sink.unsupported,
        ) else {
            continue;
        };
        let hdr = extract_item_header_info(raw);
        if hdr.corrupted {
            corrupted_items += 1;
        }
        if raw.contains("Grand Spectrum") {
            grand_spectrums += 1;
        }
        let mut jewel_base_name: Option<&str> = None;
        if let Some(p) = pack {
            let Some(br) = sink.resolve_base(p, raw, true, format!("socket_jewel_base:{nid}:{id}"))
            else {
                continue;
            };
            jewel_base_name = Some(br.name.as_str());
        }
        record_jewel_color(raw, jewel_base_name);
        let mut gids = Vec::new();
        let pkts = jewel_map.entry(nid).or_default();
        sink.decode_item(
            (raw, SlotKind::Jewel, &id, false, Some(nid)),
            &hdr,
            (&mut gids, pkts, &mut build.radius_jewel_grants),
        )?;
        if !gids.is_empty() {
            jewel_anoints.entry(nid).or_default().extend(gids);
        }
    }
    if has_ruby && has_emerald {
        build
            .scenario
            .conditions
            .insert(ConditionKey::HasRubyEmerald);
    }
    if has_emerald && has_sapphire {
        build
            .scenario
            .conditions
            .insert(ConditionKey::HasEmeraldSapphire);
    }
    if has_ruby && has_sapphire {
        build
            .scenario
            .conditions
            .insert(ConditionKey::HasRubySapphire);
    }
    build.socketed_jewels = jewel_map.into_iter().collect();
    build.socketed_jewel_anoints = jewel_anoints.into_iter().collect();
    if corrupted_items > 0 {
        build
            .scenario
            .vars
            .insert(ScenarioVar::CorruptedItems, corrupted_items as f64);
    }
    if grand_spectrums > 0 {
        build
            .scenario
            .vars
            .insert(ScenarioVar::GrandSpectrumCount, grand_spectrums as f64);
    }

    if !quest_lines.is_empty() {
        let q = quest_lines.join("\n");
        let meta = (SlotKind::Jewellery, "config_quest", "quest_reward");
        sink.decode_lines(&q, meta, None, &mut build.packets)?;
    }
    let counts = (sink.decoded_item_packets, sink.unmatched_item_lines);
    if let Some(extra) = native {
        crate::build_export::restore_inputs(&mut build, &extra.text)?;
    }
    for (node, id) in seen_sockets {
        meta.slot_item_ids.insert(format!("Jewel {node}"), id);
    }
    meta.vault_items = items_by_id
        .into_iter()
        .filter_map(|(id, raw)| Some((id, raw.ok()?)))
        .collect();
    meta.slot_item_ids
        .retain(|_, id| meta.vault_items.contains_key(id));
    Ok(ImportedBuild {
        meta: Some(meta),
        summary: ImportSummary {
            decoded_item_packets: counts.0,
            unmatched_item_lines: counts.1,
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

pub(crate) const REFLECT_RING: &str = "local_ring_duplicate_other_ring";

// Copy decoded bonuses before each side's jewellery scaling. The physical items,
// corruption count and socket contents must each be imported only once.
fn reflect_ring(packets: &mut Vec<SourcePacket>, rings: &mut [Vec<(usize, usize)>; 2]) {
    let [[(a, b)], [(c, d)]] = rings.each_ref().map(Vec::as_slice) else {
        return;
    };
    let marker = |span: &[SourcePacket]| {
        span.iter()
            .find(|p| {
                p.slots
                    .iter()
                    .any(|s| s.stat_id == REFLECT_RING && s.value == 1.0)
            })
            .map(|p| p.instance_id.clone())
    };
    let (side, owner, range) = match (marker(&packets[*a..*b]), marker(&packets[*c..*d])) {
        (Some(id), None) => (0, id, *c..*d),
        (None, Some(id)) => (1, id, *a..*b),
        _ => return,
    };
    let start = packets.len();
    for i in range {
        let mut copy = packets[i].clone();
        copy.provenance.reflection = Some((owner.clone(), copy.instance_id.clone()));
        copy.instance_id.0.push_str("_reflected");
        packets.push(copy);
    }
    rings[side].push((start, packets.len()));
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
                let norm = n
                    .strip_prefix("Exceptional ")
                    .or_else(|| n.strip_prefix("Superior "))
                    .unwrap_or(n);
                let it = || p.base_items.iter();
                it().find(|b| {
                    b.name.eq_ignore_ascii_case(n) || b.name.eq_ignore_ascii_case(norm) || b.id == n
                })
                .or_else(|| {
                    let lo = raw
                        .contains("Rarity: MAGIC")
                        .then(|| format!(" {} ", n.to_lowercase()))?;
                    it().filter(|b| {
                        !b.name.is_empty() && lo.contains(&format!(" {} ", b.name.to_lowercase()))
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
        item: Option<(&ItemHeaderInfo, usize)>,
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
        let mut lines = dec.decode_block(text, LocaleCode::En, slot)?;
        if let Some((hdr, n)) = item
            && n > 0
            && let Some(pack) = self.pack
        {
            augments::normalize(&mut lines, n, hdr, self.bonded, pack);
        }
        for (li, line) in lines.into_iter().enumerate() {
            let (raw, pfx) = match line {
                LineDecode::Resolved(mut cand) => {
                    if let Some((h, _)) = item {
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
        (raw_text, slot, item_id, is_squire, socket_node): (
            &str,
            SlotKind,
            &str,
            bool,
            Option<u32>,
        ),
        hdr: &ItemHeaderInfo,
        (anoint_dst, out_packets, radius_grants): ItemDecodeOutputs<'_>,
    ) -> Result<(), String> {
        let (clean_mods, anoints, runes) = parse_item_mods_and_anoints(raw_text, hdr, self.bonded);
        for t in &anoints {
            if let Some(p) = self.pack
                && let Some(n) = p
                    .passives
                    .iter()
                    .find(|n| (n.is_notable || n.is_keystone) && n.name.eq_ignore_ascii_case(t))
                    .or_else(|| p.passives.iter().find(|n| n.name.eq_ignore_ascii_case(t)))
            {
                if !anoint_dst.contains(&n.graph_id) {
                    anoint_dst.push(n.graph_id);
                }
                continue;
            }
            let r = if self.pack.is_some() {
                "unknown_anoint_notable"
            } else {
                "missing_game_pack"
            };
            self.unsupported.log0(format!("anoint:{t}"), t, r);
        }
        if clean_mods.is_empty() && runes.is_empty() {
            return Ok(());
        }
        let item_dom = SourceDomain::Item {
            slot,
            is_local_section: false,
        };
        let mut lines: Vec<_> = runes.iter().map(String::as_str).collect();
        if let Some(pack) = self.pack {
            let (has_sl, main_sn, dec_ref) =
                (self.has_skill_level, self.main_skill_name, self.decoder);
            let (mut legacy_pct, mut legacies, mut uniq) =
                (0.0_f64, Vec::<&[(String, i32)]>::new(), BTreeSet::new());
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
            for line in &clean_mods {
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
                } else if let Some((ns, rest)) = t
                    .strip_prefix('+')
                    .and_then(|s| s.split_once(" to Level of all "))
                    && let Some(skill_nm) = rest.strip_suffix(" Skills")
                    && let Ok(n) = ns.parse::<u8>()
                    && (1..=10).contains(&n)
                {
                    if has_sl && !main_sn.is_empty() && skill_nm.eq_ignore_ascii_case(main_sn) {
                        push_s(
                            "prism",
                            vec![global_slot("all_skill_gem_level_+", f64::from(n))],
                        );
                    } else if slot == SlotKind::Jewel {
                        let slug = skill_nm.to_ascii_lowercase().replace([' ', '\'', '-'], "");
                        let known_skill = pack.base_items.iter().any(|b| {
                            b.id.contains("/Gems/") && b.name.eq_ignore_ascii_case(skill_nm)
                        }) || pack.gem_effects.iter().any(|(k, v)| {
                            k.replace('_', "").eq_ignore_ascii_case(&slug)
                                || v.strip_suffix("Player")
                                    .unwrap_or(v)
                                    .to_ascii_lowercase()
                                    .ends_with(&slug)
                        });
                        if !known_skill {
                            lines.push(line);
                        }
                    } else {
                        lines.push(line);
                    }
                } else if matches!(
                    t,
                    "Greater Forgemark"
                        | "Desecration makes this item unstable"
                        | "+1 metre to Dodge Roll distance"
                ) || t.starts_with("Bloodmarked by ")
                {
                    // Audited non-combat crafting/flavor/dodge-roll item metadata.
                } else if let Some(nid) = socket_node
                    && hdr.radius > 0
                    && let Some((notable_only, rest)) = t
                        .strip_prefix("Notable Passive Skills in Radius also grant ")
                        .map(|r| (true, r))
                        .or_else(|| {
                            t.strip_prefix("Small Passive Skills in Radius also grant ")
                                .map(|r| (false, r))
                        })
                    && let Some(dec) = dec_ref
                    && let Ok(mut decoded) = dec.decode_block(rest, LocaleCode::En, SlotKind::Jewel)
                    && decoded.len() == 1
                    && let LineDecode::Resolved(cand) = decoded.remove(0)
                {
                    for s in cand.slots {
                        radius_grants.push((nid, hdr.radius, notable_only, s.stat_id, s.value));
                    }
                } else {
                    lines.push(line);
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
        } else {
            lines.extend(clean_mods.iter().map(String::as_str));
        }
        let pfx = if is_squire {
            format!("import_squire_{item_id}")
        } else {
            format!("import_item_{item_id}")
        };
        let out_start = out_packets.len();
        self.decode_lines(
            &lines.join("\n"),
            (slot, pfx.as_str(), "item_line"),
            Some((hdr, runes.len())),
            out_packets,
        )?;
        if let Some(nid) = socket_node
            && hdr.radius > 0
        {
            for p in &out_packets[out_start..] {
                for s in &p.slots {
                    if s.stat_id == "local_jewel_notable_passive_in_radius_effect_+%" {
                        radius_grants.push((nid, hdr.radius, true, s.stat_id.clone(), s.value));
                    } else if s.stat_id == "local_jewel_small_passive_in_radius_effect_+%" {
                        radius_grants.push((nid, hdr.radius, false, s.stat_id.clone(), s.value));
                    }
                }
            }
        }
        Ok(())
    }
}

pub(crate) fn is_redundant_local_header_stat(s: &str, def: [f64; 4], spirit: f64) -> bool {
    const RULES: [&str; 4] = [
        "physical_damage_reduction_rating|local_base_armour|armour_and_|armour_evasion_",
        "evasion_rating|local_base_evasion|evasion_and_|armour_and_evasion|armour_evasion_",
        "local_energy_shield|_and_energy_shield",
        "local_block_chance|local_additional_block_chance",
    ];
    s.starts_with("local_")
        && ((spirit > 0.0 && matches!(s, "local_spirit_+%" | "local_spirit"))
            || RULES
                .iter()
                .enumerate()
                .any(|(i, ks)| def[i] > 0.0 && ks.split('|').any(|k| s.contains(k))))
}

fn is_redundant_local_armour_stat(s: &str, h: &ItemHeaderInfo) -> bool {
    is_redundant_local_header_stat(s, h.def, h.spirit)
}

type SlotSpec = (
    &'static [&'static str],
    Option<usize>,
    SlotKind,
    &'static str,
);
pub(crate) const SLOTS: &[SlotSpec] = {
    use SlotKind as S;
    const W1: &str = "*|/Sceptres/|/Wands/|/Staves/";
    const W2: &str = "*|/Shields/|/Quivers/|/Foci/|/Focii/|/Sceptres/|/Wands/";
    &[
        (&["Weapon 1"], Some(0), S::WeaponMain, W1),
        (&["Weapon 2"], Some(0), S::WeaponOff, W2),
        (&["Weapon 1 Swap"], Some(1), S::WeaponMain, W1),
        (&["Weapon 2 Swap"], Some(1), S::WeaponOff, W2),
        (&["Weapon 1 Set 3"], Some(2), S::WeaponMain, W1),
        (&["Weapon 2 Set 3"], Some(2), S::WeaponOff, W2),
        (&["Body Armour"], None, S::Armour, "/BodyArmours/"),
        (&["Helmet"], None, S::Armour, "/Helmets/"),
        (&["Gloves"], None, S::Armour, "/Gloves/"),
        (&["Boots"], None, S::Armour, "/Boots/"),
        (&["Shield"], None, S::Shield, "/Shields/"),
        (&["Quiver"], None, S::Quiver, "/Quivers/"),
        (&["Amulet"], None, S::Jewellery, "/Amulets/"),
        (&["Belt"], None, S::Jewellery, "/Belts/"),
        (
            &["Ring 1", "Ring 2", "Ring 3"],
            None,
            S::Jewellery,
            "/Rings/",
        ),
        (&["Arm 1", "Arm 2"], None, S::Jewellery, "/Incursion/Arm"),
        (&["Leg 1", "Leg 2"], None, S::Jewellery, "/Incursion/Leg"),
        (
            &["Flask 1", "Flask 2", "Flask 3", "Flask 4", "Flask 5"],
            None,
            S::Flask,
            "/Flasks/!Charm",
        ),
        (
            &[
                "Charm 1", "Charm 2", "Charm 3", "Charm 4", "Charm 5", "Charm 6",
            ],
            None,
            S::Charm,
            "/Flasks/FourCharm",
        ),
    ]
};

fn parse_slot_spec(name: &str) -> Option<(Option<usize>, SlotKind, &'static str)> {
    SLOTS
        .iter()
        .find_map(|&(names, ws, k, pat)| names.contains(&name).then_some((ws, k, pat)))
}

pub(crate) fn base_matches_pat(br: &crate::pack::BaseItemRecord, pat: &str) -> bool {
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

fn parse_squire_slot(name: &str) -> Option<SlotKind> {
    use SlotKind as S;
    Some(match name {
        "Squire Weapon 1" => S::WeaponMain,
        "Squire Weapon 2" => S::WeaponOff,
        "Squire Helmet" | "Squire Body Armour" | "Squire Gloves" | "Squire Boots" => S::Armour,
        _ => return None,
    })
}

fn is_equip_jewel_or_coin_slot(name: &str) -> Option<SlotKind> {
    if name.contains(" Jewel Socket ") {
        Some(SlotKind::Jewel)
    } else if name.starts_with("Prospero's Coin") {
        Some(SlotKind::Charm)
    } else {
        None
    }
}

type EquippedSlots = (
    Vec<(SlotKind, &'static str, String, Option<u8>)>,
    Vec<(Option<u32>, String)>,
    Vec<(SlotKind, String)>,
    Vec<(SlotKind, String)>,
    BTreeSet<String>,
);

fn parse_equipped_slots(
    active_set: Option<&XmlNode<'_>>,
    weapon_set: usize,
    bindings: &mut BTreeMap<String, String>,
    seen_item_ids: &mut BTreeSet<String>,
    unsup: &mut Vec<UnsupportedEntry>,
) -> EquippedSlots {
    let Some(set) = active_set else {
        return EquippedSlots::default();
    };
    let (mut raw_slots, mut counts, mut active_flasks) =
        (Vec::new(), BTreeMap::<&str, usize>::new(), BTreeSet::new());
    for n in set.children("Slot") {
        let Some(id) = n.attr("itemId").filter(|i| !i.is_empty() && *i != "0") else {
            continue;
        };
        let Some(name) = n.attr("name").filter(|s| !s.is_empty()) else {
            log_item_err(unsup, "slot_noname", id, "missing_equip_slot_name");
            continue;
        };
        if !name.starts_with("Jewel ") {
            *counts.entry(name).or_insert(0) += 1;
        }
        if name.starts_with("Flask ") && n.attr("active") == Some("true") {
            active_flasks.insert(id.to_owned());
        }
        raw_slots.push((name, id.to_owned()));
    }
    for (&n, &c) in &counts {
        if c > 1
            && parse_slot_spec(n)
                .and_then(|s| s.0)
                .is_none_or(|w| w == weapon_set)
        {
            unsup.log0(format!("slot_dup:{n}"), n, "duplicate_equip_slot");
        }
    }
    let (mut slots, mut jewels, mut squire, mut eq_jewels) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for (n, id) in raw_slots {
        if let Some(rest) = n.strip_prefix("Jewel ") {
            jewels.push((rest.trim().parse::<u32>().ok(), id));
        } else if counts.get(n).copied().unwrap_or(0) > 1 {
            continue;
        } else if let Some((ws, s, p)) = parse_slot_spec(n) {
            if ws.is_some_and(|w| w != weapon_set) {
                bindings.insert(n.to_owned(), id);
                continue;
            }
            if !seen_item_ids.insert(id.clone()) {
                log_item_err(unsup, "slot_item_dup", &id, "duplicate_item_ref");
                continue;
            }
            bindings.insert(n.to_owned(), id.clone());
            let position = n
                .strip_prefix("Ring ")
                .or_else(|| n.strip_prefix("Charm "))
                .and_then(|v| v.parse().ok());
            slots.push((s, p, id, position));
        } else if let Some(s) = parse_squire_slot(n) {
            bindings.insert(n.to_owned(), id.clone());
            squire.push((s, id));
        } else if let Some(s) = is_equip_jewel_or_coin_slot(n) {
            eq_jewels.push((s, id));
        } else {
            unsup.log0(format!("slot_unk:{n}:{id}"), n, "unknown_equip_slot");
        }
    }
    (slots, jewels, squire, eq_jewels, active_flasks)
}

fn parse_attribute_overrides(
    spec: Option<&XmlNode<'_>>,
    out: &mut Vec<(u32, String)>,
    u: &mut Vec<UnsupportedEntry>,
) {
    let mut rec = |u: &mut Vec<UnsupportedEntry>, tok: &str, label: &str| {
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
        for (a, l) in [
            ("strNodes", "str"),
            ("dexNodes", "dex"),
            ("intNodes", "int"),
        ] {
            for t in node.attr(a).unwrap_or("").split(',').map(str::trim) {
                if !t.is_empty() {
                    rec(u, t, l);
                }
            }
        }
        for o in node.children("other") {
            let (Some(dn), Some(id)) = (o.attr("dn"), o.attr("id")) else {
                rec(u, "other", "");
                continue;
            };
            match dn {
                "Defences" => rec(u, id, "defences"),
                "Damage" => rec(u, id, "damage"),
                "Cost Efficiency" => rec(u, id, "cost_efficiency"),
                _ => {
                    let s = format!("attribute_override:{dn}");
                    u.log0(
                        "tree_attribute_overrides",
                        s,
                        "unknown_attribute_override_choice",
                    );
                }
            }
        }
    }
}

pub(crate) const CONDS: &[(&str, ConditionKey)] = &[
    ("conditionLeechingMana", ConditionKey::WhileManaLeeching),
    ("conditionHitRecently", ConditionKey::HitEnemyRecently),
    ("conditionStunnedRecently", ConditionKey::StunnedRecently),
    (
        "conditionStunnedEnemyRecently",
        ConditionKey::StunnedEnemyRecently,
    ),
    (
        "conditionChilledEnemyRecently",
        ConditionKey::ChilledEnemyRecently,
    ),
    (
        "conditionIgnitedEnemyRecently",
        ConditionKey::IgnitedEnemyRecently,
    ),
    (
        "conditionShockedEnemyRecently",
        ConditionKey::ShockedEnemyRecently,
    ),
    ("conditionEnemyStunned", ConditionKey::EnemyStunned),
    (
        "conditionEnemyHeavyStunned",
        ConditionKey::EnemyHeavyStunned,
    ),
    ("conditionCritRecently", ConditionKey::CritRecently),
    ("conditionBeenHitRecently", ConditionKey::BeenHitRecently),
    ("conditionMoving", ConditionKey::WhileMoving),
    ("conditionLowLife", ConditionKey::OnLowLife),
    ("conditionFullLife", ConditionKey::OnFullLife),
    ("bannerPlanted", ConditionKey::BannerPlanted),
    ("buffArcaneSurge", ConditionKey::ArcaneSurge),
    ("buffLifetap", ConditionKey::BuffLifetap),
    (
        "conditionUsedWarcryRecently",
        ConditionKey::UsedWarcryRecently,
    ),
    ("conditionEnemyDazed", ConditionKey::EnemyDazed),
    ("conditionEnemyIntimidated", ConditionKey::EnemyIntimidated),
    ("conditionEnemyLowLife", ConditionKey::EnemyLowLife),
    ("conditionEnemyIsolated", ConditionKey::EnemyIsolated),
    ("conditionHaveMomentum", ConditionKey::HaveMomentum),
    ("conditionHasIceBite", ConditionKey::HasIceBite),
    ("conditionEnemyBleeding", ConditionKey::EnemyBleeding),
    ("conditionImpaledRecently", ConditionKey::ImpaledRecently),
    ("conditionEnemyBlinded", ConditionKey::EnemyBlinded),
    ("conditionEnemyHindered", ConditionKey::EnemyHindered),
    ("conditionKilledRecently", ConditionKey::KilledRecently),
    (
        "conditionUsedManaFlaskRecently",
        ConditionKey::UsedManaFlaskRecently,
    ),
    (
        "conditionConsumedPowerChargeRecently",
        ConditionKey::ConsumedPowerChargeRecently,
    ),
    (
        "conditionConsumedEnduranceChargeRecently",
        ConditionKey::ConsumedEnduranceChargeRecently,
    ),
    (
        "conditionConsumedFrenzyChargeRecently",
        ConditionKey::ConsumedFrenzyChargeRecently,
    ),
    ("conditionRaisingShield", ConditionKey::RaisingShield),
    (
        "conditionHitRecentlyWithMelee",
        ConditionKey::MeleeHitEnemyRecently,
    ),
    ("conditionShapeshifted", ConditionKey::Shapeshifted),
    ("conditionChannelling", ConditionKey::Channelling),
];
pub(crate) const VARS: &[(&str, ScenarioVar)] = &[
    (
        "nearbySecondaryEnemyCount",
        ScenarioVar::NearbySecondaryEnemies,
    ),
    ("multiplierWitheredStackCount", ScenarioVar::WitheredStacks),
    (
        "scavengedPlatingStacks",
        ScenarioVar::ScavengedPlatingStacks,
    ),
    ("configResonanceCount", ScenarioVar::TrinityResonance),
    ("multiplierRage", ScenarioVar::Rage),
    ("windDancerStacks", ScenarioVar::WindDancerStacks),
    ("multiplierNearbyEnemies", ScenarioVar::NearbyEnemies),
    ("purpleFlameStacks", ScenarioVar::PurpleFlames),
    ("demonFormStacks", ScenarioVar::DemonFlameStacks),
    ("multiplierTailwind", ScenarioVar::TailwindStacks),
];
pub(crate) const ENEMY_KEYS: &str = "enemyArmour|enemyFireResist|enemyColdResist|enemyLightningResist|enemyChaosResist|enemyPhysicalDamage|enemyFireDamage|enemyColdDamage|enemyLightningDamage|enemyChaosDamage|enemyLevel|enemyEvasion|enemyDistance";

fn parse_pob_config(
    root: &XmlNode<'_>,
    build: &mut BuildSpec,
    native: bool,
    unsup: &mut Vec<UnsupportedEntry>,
) -> Result<ParsedPobConfig, String> {
    use {ConditionKey as C, ScenarioVar as V};
    let mut sc = crate::calc::ScenarioInput {
        base_resistance_penalty: -60.0,
        apply_crit_average: true,
        ..Default::default()
    };
    let (mut bonded, mut in_demon_form) = (false, true);
    let Some(cfg) = root.active_set(("Config", "activeConfigSet", "ConfigSet"))? else {
        return Ok((sc, bonded, Vec::new(), [false; 3], in_demon_form));
    };
    const EXTRA_NUM: &str =
        "resistancePenalty|multiplierNearbyRareOrUniqueEnemies|enemyCriticalWeaknessStacks";
    const EXTRA_BOOL: &str = "enableBondedMods|conditionEnemyCriticalWeakness|conditionEnemyIgnited|conditionEnemyChilled|conditionEnemyShocked|conditionEnemyFrozen|conditionEnemyFireExposure|conditionEnemyColdExposure|conditionEnemyLightningExposure|usePowerCharges|useFrenzyCharges|useEnduranceCharges|inDemonForm";
    let in_l = |s: &str, n: &str| s.split('|').any(|k| k == n);
    let is_num =
        |n: &str| VARS.iter().any(|&(k, _)| k == n) || in_l(ENEMY_KEYS, n) || in_l(EXTRA_NUM, n);
    let is_bool = |n: &str| CONDS.iter().any(|&(k, _)| k == n) || in_l(EXTRA_BOOL, n);
    let (mut ailments, mut cw_on, mut cw_stacks) = (0u8, false, None);
    let mut use_max_charges = [false; 3];
    let mut explicit_charges = [false; 3];
    let (mut seen, mut dmg, mut poisoned) = (0u16, [0.0_f64; 5], BTreeSet::<String>::new());
    let mark_dups = |tag: &str,
                     f: &dyn Fn(&str) -> bool,
                     p: &mut BTreeSet<String>,
                     u: &mut Vec<UnsupportedEntry>| {
        let mut c = BTreeMap::<&str, usize>::new();
        cfg.children(tag)
            .filter_map(|x| x.attr("name"))
            .filter(|n| f(n))
            .for_each(|n| *c.entry(n).or_insert(0) += 1);
        for (n, k) in c {
            if k > 1 && p.insert(n.to_owned()) {
                u.log0(format!("config_dup:{n}"), n, "duplicate_config_input");
            }
        }
    };
    mark_dups(
        "Input",
        &|n| is_num(n) || is_bool(n) || n.starts_with("quest"),
        &mut poisoned,
        unsup,
    );
    let get_num = |n: &XmlNode<'_>, k: &str, u: &mut Vec<UnsupportedEntry>| {
        n.attr("number")
            .and_then(|s| s.parse::<f64>().ok())
            .filter(|v| v.is_finite() && (k != "enemyLevel" || (1.0..=100.0).contains(v)))
            .or_else(|| {
                u.log0(format!("config_num:{k}"), k, "invalid_config_input");
                None
            })
    };
    let mut apply_enemy = |name: &str, v: f64, ph: bool, s: &mut crate::calc::ScenarioInput| {
        if let Some(b) = ENEMY_KEYS.split('|').position(|k| k == name)
            && (!ph || (seen & (1u16 << b)) == 0)
        {
            seen |= 1u16 << b;
            match b {
                0 => s.enemy_armour = Some(v.max(0.0)),
                1..=4 => s.enemy_resists[b] = v,
                5..=9 => dmg[b - 5] = v.max(0.0),
                10 => s.enemy_level = Some(v.round() as u16),
                11 => s.enemy_evasion = Some(v.max(0.0)),
                _ => s.enemy_distance = Some(v.max(0.0)),
            }
        }
    };
    for node in cfg.children("Input") {
        let Some(name) = node.attr("name").filter(|&n| !poisoned.contains(n)) else {
            continue;
        };
        if is_bool(name) {
            let b = match node.attr("boolean") {
                Some("true") => true,
                Some("false") => false,
                _ => {
                    unsup.log0(format!("config_bool:{name}"), name, "invalid_config_input");
                    poisoned.insert(name.to_owned());
                    continue;
                }
            };
            if b && let Some(&(_, ck)) = CONDS.iter().find(|&&(k, _)| k == name) {
                sc.conditions.insert(ck);
            } else if let Some(i) = EXTRA_BOOL.split('|').position(|k| k == name) {
                match i {
                    0 => bonded = b,
                    1 => cw_on = b,
                    2..=5 if b => {
                        if i == 2 {
                            sc.conditions.insert(C::EnemyIgnited);
                        } else if i == 3 {
                            sc.conditions.insert(C::EnemyChilled);
                        } else if i == 5 {
                            sc.conditions.insert(C::EnemyFrozen);
                        }
                        ailments |= 1 << (i - 2);
                    }
                    6..=8 if b => sc.enemy_exposures[i - 5] = -crate::calc::EXPOSURE,
                    9..=11 if b => {
                        let ci = i - 9;
                        let v = V::CHARGES[ci];
                        if !explicit_charges[ci] {
                            sc.vars.insert(v, 3.0);
                            use_max_charges[ci] = true;
                        }
                    }
                    12 => in_demon_form = b,
                    _ => {}
                }
            }
        } else if is_num(name) {
            let Some(v) = get_num(node, name, unsup) else {
                poisoned.insert(name.to_owned());
                continue;
            };
            if let Some(&(_, sv)) = VARS.iter().find(|&&(k, _)| k == name) {
                sc.vars.insert(sv, v);
                if let Some(ci) = V::CHARGES.iter().position(|&x| x == sv) {
                    explicit_charges[ci] = true;
                    use_max_charges[ci] = false;
                }
            } else if let Some(i) = EXTRA_NUM.split('|').position(|k| k == name) {
                match i {
                    0 => sc.base_resistance_penalty = v,
                    1 if v >= 1.0 => _ = sc.conditions.insert(C::EnemyRareOrUnique),
                    2 => cw_stacks = Some(v),
                    _ => {}
                }
            } else {
                apply_enemy(name, v, false, &mut sc);
            }
        }
    }
    let versioned = root
        .unique_child("Build")?
        .and_then(|b| b.non_nil("targetVersion"))
        .is_some();
    let quest_lines = quests::import(cfg, build, versioned, native, &poisoned, unsup);
    mark_dups(
        "Placeholder",
        &|n| in_l(ENEMY_KEYS, n),
        &mut poisoned,
        unsup,
    );
    for node in cfg.children("Placeholder") {
        if let Some(name) = node
            .attr("name")
            .filter(|&n| !poisoned.contains(n) && in_l(ENEMY_KEYS, n))
            && let Some(v) = get_num(node, name, unsup)
        {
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
    Ok((sc, bonded, quest_lines, use_max_charges, in_demon_form))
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
    let mut past_header = false;
    for line in raw_text.lines().map(str::trim) {
        if line == "Corrupted" || line == "Twice Corrupted" {
            info.corrupted = true;
            continue;
        }
        if past_header {
            continue;
        }
        if line == "--------" || line.starts_with("Implicits:") {
            past_header = true;
            continue;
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
            "Spirit" => info.spirit = parse_val(v),
            "Rarity" => {
                info.unique = match v {
                    "UNIQUE" | "RELIC" => Some(true),
                    "NORMAL" | "MAGIC" | "RARE" => Some(false),
                    _ => None,
                }
            }
            "Quality" => info.quality = parse_val(v),
            "Catalyst" => info.catalyst = v.to_ascii_lowercase(),
            "CatalystQuality" => info.catalyst_quality = parse_val(v),
            "Selected Variant" => info.selected_variant = v.parse().ok(),
            "Radius" => {
                info.radius = match v {
                    "Small" => 840,
                    "Medium" => 1092,
                    "Large" => 1260,
                    "Very Large" => 1512,
                    _ => 0,
                };
            }
            "Rune" if !v.is_empty() && !v.eq_ignore_ascii_case("None") => {
                info.runes.push(v.to_owned())
            }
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
) -> (Vec<String>, Vec<String>, Vec<String>) {
    let mut runes = Vec::new();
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
    let mut effects = [0.0, 0.0];
    let mut mods = Vec::with_capacity(logical.len());
    for entry in &logical {
        let (mut range, mut allowed, mut unscalable, mut tags_str) = (0.5, true, false, "");
        let (mut rune, mut affix) = (false, None);
        let mut line = strip_braced_tags(entry, |tag| {
            if tag == "rune" {
                rune = true;
            } else if tag == "unscalable" {
                unscalable = true;
            } else if tag == "prefix" {
                affix = Some(0);
            } else if tag == "suffix" {
                affix.get_or_insert(1);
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
        if line.starts_with("Grants Skill:")
            || line == "Requires no charge to use"
            || line == "Cannot be used more than once per second"
            || line.ends_with(" to Maximum Quality")
            || (line.starts_with("Passives in Radius of ")
                && line.contains("can be Allocated without being connected"))
            || line
                .strip_prefix("Allocates ")
                .and_then(|rest| rest.strip_suffix(" Jewel sockets"))
                .is_some_and(|n| n.bytes().next().is_some_and(|b| b.is_ascii_digit()))
        {
            continue;
        }
        if let Some(t) = line.strip_prefix("Allocates ").map(str::trim) {
            if !t.is_empty() {
                anoints.push(t.to_owned());
            }
            continue;
        }
        let s = expand_pob_ranges(line, range);
        if let Some((pct, kind)) = s.split_once("% increased Effect of ")
            && let Some(i) = ["Prefixes", "Suffixes"].iter().position(|&k| k == kind)
            && let Ok(v) = pct.trim().parse::<f64>()
            && v.is_finite()
        {
            effects[i] += v;
            continue;
        }
        mods.push((s, affix, unscalable, tags_str, rune));
    }
    for (mut s, affix, unscalable, tags_str, rune) in mods {
        let affix_pct = affix.map_or(0.0, |i| effects[i]);
        if !unscalable && affix_pct != 0.0 {
            s = scale_line_numbers(&s, (100.0 + affix_pct) / 100.0, true, false);
        }
        if !unscalable
            && hdr.catalyst_quality > 0.0
            && catalyst_matches_tags(&hdr.catalyst, tags_str)
        {
            s = scale_line_numbers(&s, (100.0 + hdr.catalyst_quality) / 100.0, true, false);
        }
        if let Some(prefix) = s.strip_suffix(" per Socket filled") {
            if hdr.runes.is_empty() {
                continue;
            }
            s = scale_line_numbers(prefix.trim_end(), hdr.runes.len() as f64, false, true);
        }
        if !s.is_empty() {
            if rune && !unscalable && hdr.socket_class.is_some() && !hdr.runes.is_empty() {
                runes.push(s);
            } else {
                out.push(s);
            }
        }
    }
    (out, anoints, runes)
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

fn parse_skills(
    root: &XmlNode<'_>,
    active_item_set: Option<&XmlNode<'_>>,
    pack: Option<&GamePack>,
    in_demon_form: bool,
    build: &mut BuildSpec,
    meta: &mut BuildMeta,
) -> Result<(String, usize), String> {
    let items_node = root.unique_child("Items")?;
    let item_attr = |k| {
        active_item_set
            .and_then(|n| n.attr(k))
            .or_else(|| items_node.and_then(|n| n.attr(k)))
    };
    let unsup = &mut build.import_unsupported;
    let raw_ws = match (item_attr("weaponSet"), item_attr("useSecondWeaponSet")) {
        (Some("1"), _) | (None, None | Some("false")) => 0,
        (Some("2"), _) | (None, Some("true")) => 1,
        (Some("3"), _) => 2,
        (Some(v), _) => {
            unsup.log0("items:weaponSet", v, "invalid_weapon_set");
            0
        }
        (None, Some(v)) => {
            unsup.log0("items:useSecondWeaponSet", v, "invalid_weapon_set");
            0
        }
    };
    let main_grp = root.unique_child("Build")?.and_then(|n| {
        n.non_nil("mainSocketGroup").map(|s| {
            s.parse::<std::num::NonZeroUsize>().map_or_else(
                |_| {
                    unsup.log0("build:mainSocketGroup", s, "invalid_main_socket_group");
                    0
                },
                std::num::NonZeroUsize::get,
            )
        })
    });
    let Some(skill_set) = root.active_set(("Skills", "activeSkillSet", "SkillSet"))? else {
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
        oob_main: Option<usize>,
        chosen_override: Option<Gem>,
        supports: Vec<(String, Option<u16>)>,
        gems: Vec<Gem>,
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
        let mask = [s1, s2, flag("set3", s1 && s2)];
        let sets = if en { mask } else { [false; 3] };
        let (mut main_idx, mut oob_main) = (None, None);
        let (mut gems, mut supports, mut missing) = (Vec::new(), Vec::new(), Vec::new());
        if let Some(s) = snode.non_nil("mainActiveSkill") {
            match s.parse::<std::num::NonZeroUsize>() {
                Ok(v) => main_idx = Some(v.get()),
                Err(_) => {
                    missing.push((s.to_owned(), "invalid_main_active_skill"));
                    oob_main = Some(0);
                }
            }
        }
        let group = meta
            .skill_groups
            .push_mut(crate::build_document::SkillGroup {
                id: format!("grp_{}", gi + 1),
                label: snode.attr("label").unwrap_or_default().into(),
                slot: snode.attr("slot").map(str::to_owned),
                source: snode.attr("source").map(str::to_owned),
                enabled: en,
                include_in_full_dps: snode.attr("includeInFullDPS") == Some("true"),
                main_active_skill: main_idx.unwrap_or(1),
                sets: Some(mask),
                gems: Vec::new(),
            });
        for gnode in snode.children("Gem") {
            let sid = gnode.attr("skillId").unwrap_or_default().to_owned();
            let name = gnode.attr("nameSpec").unwrap_or_default().to_owned();
            let lbl = [sid.as_str(), name.as_str(), "unnamed_gem"]
                .into_iter()
                .find(|s| !s.is_empty())
                .unwrap();
            let enabled = match gnode.attr("enabled") {
                None | Some("true") => true,
                Some("false") => false,
                Some(_) => {
                    missing.push((lbl.to_owned(), "invalid_gem_enabled"));
                    false
                }
            };
            let mut miss = |w: &str, r| {
                if enabled {
                    missing.push((w.to_owned(), r));
                }
            };
            let corrupt = parse_nn(gnode, "corruptLevel", (0i32, 0), |_| {
                miss(lbl, "invalid_gem_corrupt_level")
            });
            let quality = parse_nn(gnode, "quality", (0u16, 0), |_| {
                miss(lbl, "invalid_gem_quality")
            });
            let raw_lvl = gnode.attr("level");
            let level = raw_lvl.map_or(1u16, |s| match s.parse::<i32>() {
                Ok(l) if l >= 1 => l.saturating_add(corrupt).clamp(0, i32::from(u16::MAX)) as u16,
                _ => {
                    if s != "0" {
                        miss(if sid.is_empty() { s } else { &sid }, "invalid_gem_level");
                    }
                    0
                }
            });
            let is_support = is_sup(&sid);
            if sid.is_empty() {
                miss(lbl, "missing_gem_skill_id");
            }
            let minion = gnode.non_nil("skillMinion");
            let minion_skill = minion.map(|m| {
                parse_nn(gnode, "skillMinionSkill", (1u8, 0), |_| {
                    miss(m, "invalid_minion_skill_index")
                })
            });
            let set_index = if gnode.non_nil("statSetIndex").is_some() {
                parse_nn(
                    gnode,
                    "statSetIndex",
                    (std::num::NonZeroU8::MIN, std::num::NonZeroU8::MAX),
                    |_| miss(&sid, "invalid_skill_set_index"),
                )
                .get()
                    - 1
            } else if let Some(ssi) = gnode
                .children("StatSetIndex")
                .find(|c| c.attr("grantedEffect") == Some(sid.as_str()))
            {
                parse_nn(
                    ssi,
                    "index",
                    (std::num::NonZeroU8::MIN, std::num::NonZeroU8::MAX),
                    |_| miss(&sid, "invalid_skill_set_index"),
                )
                .get()
                    - 1
            } else {
                0
            };
            let gem = group.gems.push_mut(Gem {
                gem_id: gnode.non_nil("gemId").map(str::to_owned),
                name_spec: if name.is_empty() { sid.clone() } else { name },
                skill_id: sid,
                level,
                quality,
                enabled,
                stat_set_index: set_index,
                is_support,
                skill_minion_skill: minion_skill,
                skill_minion: minion.map(str::to_owned),
            });
            if enabled {
                if is_support {
                    supports.push((gem.skill_id.clone(), raw_lvl.map(|_| level)));
                } else {
                    gems.push(gem.clone());
                }
            }
        }
        let mut chosen_override = None;
        let mut chosen = match main_idx.filter(|_| oob_main.is_none()) {
            Some(mi) if mi <= gems.len() => Some(mi - 1),
            // PoB2 counts support-granted sub-skills (e.g. Doedre's Undoing -> ChaosFrogExplosionPlayer) in mainActiveSkill.
            Some(mi) if !gems.is_empty() => {
                let granted = supports
                    .iter()
                    .filter_map(|(id, _)| pack?.primary_skill_set(id))
                    .flat_map(|ss| &ss.additional_granted_effects)
                    .nth(mi - gems.len() - 1);
                if let Some(sid) = granted {
                    let mut granted = Gem::new(sid, gems[0].level, 0, false);
                    granted.name_spec.clone_from(sid);
                    chosen_override = Some(granted);
                    Some(0)
                } else {
                    oob_main = Some(mi);
                    None
                }
            }
            Some(mi) => {
                oob_main = (mi > 1).then_some(mi);
                None
            }
            None => (oob_main.is_none() && !gems.is_empty()).then_some(0),
        };
        if chosen_override.is_none()
            && chosen.is_some_and(|i| gems[i].skill_id.starts_with("Meta"))
            && let Some(i) = gems
                .iter()
                .position(|g| !g.skill_id.starts_with("Meta") && !g.skill_id.is_empty())
        {
            chosen = Some(i);
            group.main_active_skill = i + 1;
        }
        skills.push(SkillGroup {
            sets,
            chosen,
            oob_main,
            chosen_override,
            supports,
            gems,
            missing,
        });
    }

    fn chosen_gem(g: &SkillGroup) -> Option<&Gem> {
        g.chosen_override.as_ref().or_else(|| g.gems.get(g.chosen?))
    }
    let has_skill = |g: &SkillGroup| {
        g.sets.iter().any(|&b| b)
            && (g.oob_main.is_some()
                || chosen_gem(g).is_some_and(|c| !c.name_spec.is_empty() || !c.skill_id.is_empty()))
    };
    let chosen_idx = match main_grp {
        Some(0) => None,
        Some(mg) if mg > skills.len() => {
            unsup.log0(
                "build:mainSocketGroup",
                mg.to_string(),
                "invalid_main_socket_group",
            );
            None
        }
        Some(mg) if has_skill(&skills[mg - 1]) => Some(mg - 1),
        _ => skills
            .iter()
            .position(|g| has_skill(g) && g.sets[raw_ws])
            .or_else(|| skills.iter().position(has_skill)),
    };
    meta.main_socket_group = chosen_idx.map_or(0, |i| i + 1);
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
        let (is_main_grp, mut grp_buffs) = (Some(i) == chosen_idx, Vec::new());
        if is_main_grp && grp.oob_main.is_some() {
            continue;
        }
        // Track persistent skill groups linked to life-instead-of-spirit reservation supports
        // independently of active_buffs so non-buff/canary skills still reserve life.
        let reserves_life = grp.supports.iter().any(|(s, _)| {
            pack.and_then(|p| p.primary_skill_set(s))
                .is_some_and(|ss| ss.life_reservation_per_spirit() > 0.0)
        });
        if reserves_life && let Some(first_gem) = grp.gems.iter().find(|g| !g.skill_id.is_empty()) {
            let mut others: Vec<String> = grp.supports.iter().map(|(s, _)| s.clone()).collect();
            for g in &grp.gems {
                if !g.skill_id.is_empty() && g.skill_id != first_gem.skill_id {
                    others.push(g.skill_id.clone());
                }
            }
            build
                .life_reserved_groups
                .push((first_gem.skill_id.clone(), first_gem.level, others));
        }
        let main_sid = chosen_gem(grp).map_or("", |c| c.skill_id.as_str());
        // Keep independently projected groups enabled when the selected skill changes.
        let skip_main = is_main_grp
            && !pack
                .and_then(|p| p.primary_skill_set(main_sid))
                .is_some_and(crate::SkillStatSetRecord::projects_buff);
        for gem in grp
            .gems
            .iter()
            .filter(|g| !g.skill_id.is_empty() && !(skip_main && g.skill_id == main_sid))
        {
            if gem.skill_id == "SquireCompanionPlayer" {
                build.has_squire = true;
            }
            if matches!(gem.skill_id.as_str(), "ThornsPlayer" | "EnemyExplode") {
                continue;
            }
            let Some(p) = pack else {
                let k = format!("secondary_skill:{i}:{}", gem.skill_id);
                unsup.log(k, &gem.skill_id, f64::from(gem.level), "missing_game_pack");
                continue;
            };
            let eff_id = gem.skill_id.clone();
            let Some(ss) = p.primary_skill_set(&eff_id) else {
                let k = format!("secondary_skill:{i}:{}", gem.skill_id);
                unsup.log(
                    k,
                    &gem.skill_id,
                    f64::from(gem.level),
                    "unknown_secondary_skill",
                );
                continue;
            };
            let t = |k| has_ci(&ss.skill_types, k);
            let level = p.find_skill_level(&eff_id, 0, gem.level);
            let is_barrage_buff = t("Buff")
                && t("EmpowersOtherSkill")
                && ss.constant("empower_barrage_base_number_of_barrage_repeats") > 0.;
            let is_demon_form =
                in_demon_form && ss.has_stat(level, |k| k == crate::resolve::DEMON_DAMAGE);
            let is_typed = t("CreatesPackCompanion")
                || t("Herald")
                || t("AppliesCurse")
                || t("Banner")
                || is_barrage_buff
                || is_demon_form
                || (t("Aura") && !ss.implicit_stats.iter().any(|x| x == "curse_apply_as_aura"))
                || (t("Buff") && t("Persistent") && !t("CreatesMinion") && !t("Meta"));
            if !(is_typed || ss.has_stat(level, is_buff_stat)) {
                if reserves_life
                    && gem.quality > 0
                    && build
                        .life_reserved_groups
                        .last()
                        .is_some_and(|(s, ..)| s == &eff_id)
                {
                    build.active_buff_qualities.push((eff_id, gem.quality));
                }
                continue;
            }
            grp_buffs.push(eff_id.clone());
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
        if !skip_main && let Some(p) = pack {
            for (si, (sup, _)) in grp.supports.iter().enumerate() {
                if p.primary_skill_set(sup).is_none() {
                    unsup.log0(
                        format!("secondary_support:{i}:{si}:{sup}"),
                        sup,
                        "unknown_linked_support",
                    );
                } else if !grp_buffs.is_empty() {
                    for bf in &grp_buffs {
                        build.active_buff_supports.push((bf.clone(), sup.clone()));
                    }
                }
            }
        }
    }
    let mut main_name = String::new();
    if let Some(ci) = chosen_idx {
        let g = &skills[ci];
        if let Some(oob) = g.oob_main {
            if oob > 0 {
                unsup.log0(
                    format!("skill_main:{ci}"),
                    oob.to_string(),
                    "invalid_main_active_skill",
                );
            }
        } else if let Some(c) = chosen_gem(g) {
            if !c.skill_id.is_empty() {
                if c.skill_id == "SquireCompanionPlayer" {
                    build.has_squire = true;
                }
                build.skill_level = Some((c.skill_id.clone(), c.level));
            }
            (build.skill_quality, build.skill_set_index) = (c.quality, c.stat_set_index);
            build.active_minion = c
                .skill_minion
                .clone()
                .map(|m| (m, c.level, c.skill_minion_skill.unwrap_or(1)));
            for (s, l) in &g.supports {
                build.linked_supports.push(s.clone());
                if let Some(lv) = *l {
                    build.linked_support_levels.push((s.clone(), lv));
                }
            }
            main_name.clone_from(&c.name_spec);
        }
    }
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
    ) -> Result<Option<&Self>, String> {
        let Some(o) = self.unique_child(outer)? else {
            return Ok(None);
        };
        let kids: Vec<&Self> = o.children.iter().filter(|c| c.tag == inner).collect();
        let sel = o.attr(attr);
        if kids.is_empty() {
            return match sel {
                Some(id) => Err(format!("missing `<{inner} id=\"{id}\">` for `{attr}`")),
                None => Ok(Some(o)),
            };
        }
        let mut seen = BTreeSet::new();
        for id in kids.iter().filter_map(|c| c.attr("id")) {
            seen.insert(id)
                .ok_or_else(|| format!("duplicate `<{inner} id=\"{id}\">`"))?;
        }
        match sel {
            Some(id) => kids
                .into_iter()
                .find(|c| c.attr("id") == Some(id))
                .map(Some)
                .ok_or_else(|| format!("missing `<{inner} id=\"{id}\">` for `{attr}`")),
            None if kids.len() == 1 => Ok(Some(kids[0])),
            None => Err(format!("ambiguous `<{inner}>` without `{attr}`")),
        }
    }
    fn active_spec(&self) -> Result<Option<&Self>, String> {
        let Some(t) = self.unique_child("Tree")? else {
            return Ok(None);
        };
        let specs: Vec<&Self> = t.children("Spec").collect();
        match t.attr("activeSpec") {
            None if specs.len() <= 1 => Ok(specs.first().copied()),
            None => Err("ambiguous `<Spec>` without `activeSpec`".into()),
            Some(raw) => raw
                .parse::<usize>()
                .ok()
                .filter(|&i| i >= 1 && i <= specs.len())
                .map(|i| Some(specs[i - 1]))
                .ok_or_else(|| format!("invalid `activeSpec=\"{raw}\"`")),
        }
    }
}

fn trim_xml_ws(s: &str) -> &str {
    s.trim_start_matches([' ', '\t', '\n', '\r'])
}

fn is_xml_char(v: u32) -> bool {
    matches!(v, 0x9 | 0xA | 0xD | 0x20..=0xD7FF | 0xE000..=0xFFFD | 0x10000..=0x10FFFF)
}

fn is_xml_name_start(c: char) -> bool {
    const R: [u32; 24] = [
        0xC0, 0xD6, 0xD8, 0xF6, 0xF8, 0x2FF, 0x370, 0x37D, 0x37F, 0x1FFF, 0x200C, 0x200D, 0x2070,
        0x218F, 0x2C00, 0x2FEF, 0x3001, 0xD7FF, 0xF900, 0xFDCF, 0xFDF0, 0xFFFD, 0x10000, 0xEFFFF,
    ];
    let u = c as u32;
    c.is_ascii_alphabetic()
        || matches!(c, ':' | '_')
        || R.as_chunks::<2>().0.iter().any(|&[a, b]| u >= a && u <= b)
}

fn take_xml_name(s: &str) -> Option<(&str, &str)> {
    let mut it = s.char_indices();
    let (_, f) = it.next()?;
    is_xml_name_start(f).then(|| {
        let end = it
            .find(|&(_, c)| {
                !(is_xml_name_start(c)
                    || c.is_ascii_digit()
                    || matches!(c, '-' | '.' | '\u{B7}' | '\u{0300}'..='\u{036F}' | '\u{203F}'..='\u{2040}'))
            })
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
            let enc = v.eq_ignore_ascii_case("utf-8")
                || ((v.eq_ignore_ascii_case("us-ascii") || v.eq_ignore_ascii_case("ascii"))
                    && xml.is_ascii());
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
        notes: root
            .unique_child("Notes")?
            .map_or_default(|n| n.text.clone()),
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
