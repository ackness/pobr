//! Minimal, bounds-checked PoB Build Code decoder (URL-safe Base64 + zlib + lean XML).
//! Enforces pre-allocation compressed and decompressed caps; zero `quick-xml` or `base64` deps.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;

use flate2::read::ZlibDecoder;
use serde::{Deserialize, Serialize};

use crate::calc::BuildSpec;
use crate::clipboard::{ClipboardDecoder, LineDecode};
use crate::pack::GamePack;
use crate::rules::{ConditionKey, ScenarioVar, UnsupportedEntry};
use crate::types::{
    LocaleCode, Provenance, SlotKind, SourceDomain, SourceInstanceId, SourcePacket, StatOrigin,
    StatSlot,
};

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
struct ParsedConfig {
    resistance_penalty: Option<f64>,
    enable_bonded_mods: bool,
    quest_lines: Vec<String>,
    conditions: Vec<ConditionKey>,
    vars: Vec<(ScenarioVar, f64)>,
    enemy_exposures: [f64; 5],
    enemy_resists: [f64; 5],
    enemy_level: Option<u16>,
    enemy_armour: Option<f64>,
    enemy_evasion: Option<f64>,
    enemy_distance: Option<f64>,
    enemy_hit_damage: Option<[f64; 5]>,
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

const ITEM_HEADER_KEYS: &[&str] = &[
    "Rarity",
    "Unique ID",
    "Item Level",
    "Quality",
    "Sockets",
    "LevelReq",
    "Implicits",
    "Variant",
    "Selected Variant",
    "Has Alt Variant",
    "League",
    "Radius",
    "Limited to",
    "Armour",
    "ArmourBasePercentile",
    "Evasion",
    "Evasion Rating",
    "EvasionBasePercentile",
    "Energy Shield",
    "EnergyShieldBasePercentile",
    "Ward",
    "Runic Ward",
    "Spirit",
    "Block Chance",
    "Charm Slots",
    "Catalyst",
    "CatalystQuality",
    "Base Type Id",
    "Physical Damage",
    "Elemental Damage",
    "Chaos Damage",
    "Critical Strike Chance",
    "Attacks per Second",
    "Weapon Range",
    "Crafted",
    "Prefix",
    "Suffix",
    "Rune",
];

fn is_item_header_line(line: &str) -> bool {
    if let Some((key, _)) = line.split_once(':') {
        return ITEM_HEADER_KEYS.contains(&key);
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
    let xml =
        String::from_utf8(xml_bytes).map_err(|_| "build XML is not valid UTF-8".to_owned())?;
    unescape_xml_entities(xml)
}

fn unescape_xml_entities(xml: String) -> Result<String, String> {
    if !xml.contains('&') {
        return Ok(xml);
    }
    let mut out = String::with_capacity(xml.len());
    let mut rest = xml.as_str();
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after = &rest[amp..];
        if let Some((ch, tail)) = [("&apos;", '\''), ("&#39;", '\''), ("&amp;", '&')]
            .into_iter()
            .find_map(|(ent, ch)| after.strip_prefix(ent).map(|t| (ch, t)))
        {
            out.push(ch);
            rest = tail;
        } else {
            out.push('&');
            rest = &after[1..];
        }
    }
    out.push_str(rest);
    Ok(out)
}

/// Decodes a PoB URL-safe Base64 + zlib build code with strict size limits.
pub fn decode_build_code(code: &str) -> Result<DecodedBuildCode, String> {
    let xml = inflate_build_xml(code)?;
    parse_minimal_pob_xml(&xml, true)
}

/// Imports a PoB URL-safe Base64 + zlib build code into a live `BuildSpec` + `ImportSummary`.
pub fn import_build_code(
    code: &str,
    pack: Option<&GamePack>,
    decoder: Option<&ClipboardDecoder>,
) -> Result<ImportedBuild, String> {
    let xml = inflate_build_xml(code)?;
    let decoded = parse_minimal_pob_xml(&xml, false)?;
    let items_by_id = parse_items_by_id(&xml)?;
    let config = parse_pob_config(&xml);
    let parsed_skills = parse_skills(&xml, pack);
    let (mut equipped_slots, ring_pair) =
        parse_equipped_slots(&xml, parsed_skills.effective_weapon_set);
    // Kalandra's Touch (`Reflects opposite Ring`) in the active ItemSet mirrors the opposite ring.
    if let Some((r1, r2)) = ring_pair {
        let mirrors = |id: &str| {
            items_by_id
                .get(id)
                .is_some_and(|t| t.contains("Reflects opposite Ring"))
        };
        if mirrors(&r1) && !mirrors(&r2) {
            equipped_slots.push((SlotKind::Jewellery, r2));
        } else if mirrors(&r2) && !mirrors(&r1) {
            equipped_slots.push((SlotKind::Jewellery, r1));
        }
    }
    let skill_level = pack
        .filter(|p| {
            !parsed_skills.main_sid.is_empty()
                && p.skill_levels
                    .iter()
                    .any(|sl| sl.effect_id == parsed_skills.main_sid)
        })
        .map(|_| (parsed_skills.main_sid.clone(), parsed_skills.main_level));
    let resolved_supports = pack.map_or_else(Vec::new, |p| {
        parsed_skills
            .supports
            .into_iter()
            .filter(|id| p.primary_skill_set(id).is_some())
            .collect()
    });

    let mut build = BuildSpec {
        level: decoded.level,
        class_name: decoded.class_name.clone(),
        base_life: 28.0 + f64::from(decoded.level) * 12.0,
        base_mana: 34.0 + f64::from(decoded.level) * 4.0,
        base_es: 0.0,
        skip_base_implicits: true,
        weapons: Vec::new(),
        allocated_passives: decoded.passive_nodes.clone(),
        skill_level,
        skill_quality: parsed_skills.main_quality,
        skill_set_index: parsed_skills.main_set_index,
        linked_supports: resolved_supports,
        active_buffs: parsed_skills.active_buffs,
        active_minion: parsed_skills.active_minion,
        scenario: crate::calc::ScenarioInput {
            base_resistance_penalty: config.resistance_penalty.unwrap_or(-60.0),
            apply_crit_average: true,
            enemy_resists: config.enemy_resists,
            enemy_exposures: config.enemy_exposures,
            enemy_level: config.enemy_level,
            enemy_armour: config.enemy_armour.unwrap_or(0.0),
            enemy_evasion: config.enemy_evasion,
            enemy_distance: config.enemy_distance,
            enemy_hit_damage: config.enemy_hit_damage,
            conditions: config.conditions.into_iter().collect(),
            vars: config.vars.into_iter().collect(),
            ..Default::default()
        },
        ..BuildSpec::default()
    };
    if parsed_skills.effective_weapon_set == "1" {
        build.scenario.conditions.insert(ConditionKey::WeaponSetOne);
    } else if parsed_skills.effective_weapon_set == "2" {
        build.scenario.conditions.insert(ConditionKey::WeaponSetTwo);
    }

    // Bind passive-tree attribute selections and variant overrides by node graph_id.
    let mut attr_map = BTreeMap::new();
    parse_attribute_overrides(&xml, &mut attr_map, &mut build.import_unsupported);
    build.passive_attribute_choices = attr_map.into_iter().collect();
    build.passive_variant_overrides = parse_variant_overrides(&xml);

    let mut sink = ItemDecodeSink {
        pack,
        decoder,
        main_skill_name: &parsed_skills.main_name,
        has_skill_level: build.skill_level.is_some(),
        decoded_item_packets: 0,
        unmatched_item_lines: 0,
    };

    // Decode equipped items in the active ItemSet.
    let mut total_socketed_runes = 0usize;
    for (slot, item_id) in equipped_slots {
        let Some(&raw_text) = items_by_id.get(item_id.as_str()) else {
            continue;
        };
        let hdr = extract_item_header_info(raw_text);
        if !matches!(slot, SlotKind::Jewel | SlotKind::Flask | SlotKind::Charm) {
            total_socketed_runes += hdr.filled_sockets;
        }
        if hdr.quality > 0.0 && matches!(slot, SlotKind::WeaponMain | SlotKind::WeaponOff) {
            build.weapon_quality[usize::from(slot == SlotKind::WeaponOff)] = hdr.quality;
        }

        let mut decode_slot = slot;
        if let Some(p) = pack
            && let Some(base_name) = extract_item_base_name(raw_text)
            && let Some(base_rec) = p
                .base_items
                .iter()
                .find(|b| b.name.eq_ignore_ascii_case(base_name) || b.id == base_name)
        {
            if hdr.armour > 0.0 || hdr.evasion > 0.0 || hdr.es > 0.0 || hdr.block > 0.0 {
                build.item_armour_overrides.push((
                    slot,
                    base_rec.id.clone(),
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
                .find_map(|(pat, s)| base_rec.id.contains(pat).then_some(s))
                .unwrap_or(slot);
            }
            build.equipped_bases.push((slot, base_rec.id.clone()));
        } else {
            build.base_armour += hdr.armour;
            build.base_evasion += hdr.evasion;
            build.base_es += hdr.es;
            if hdr.block > 0.0 && matches!(slot, SlotKind::Shield | SlotKind::WeaponOff) {
                build.base_block_chance = build.base_block_chance.max(hdr.block);
            }
        }
        let (clean_mods, anoints) =
            parse_item_mods_and_anoints(raw_text, &hdr, config.enable_bonded_mods);
        if let Some(p) = pack {
            for gid in resolve_anoint_graph_ids(anoints, p) {
                if !build.allocated_passives.contains(&gid) {
                    build.allocated_passives.push(gid);
                }
            }
        }
        sink.decode_item(&clean_mods, decode_slot, &item_id, &hdr, &mut build.packets)?;
    }
    if total_socketed_runes > 0 {
        build
            .scenario
            .vars
            .insert(ScenarioVar::SocketedRunes, total_socketed_runes as f64);
    }

    // Bind socketed passive-tree jewels to their owning `nodeId` so unallocating the socket node
    // cleanly disables the jewel's modifiers on re-evaluation.
    let mut jewel_map: BTreeMap<u32, Vec<SourcePacket>> = BTreeMap::new();
    let mut jewel_anoints: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for (node_id, item_id) in parse_tree_socket_jewels(&xml) {
        let Some(&raw_text) = items_by_id.get(item_id.as_str()) else {
            continue;
        };
        let hdr = extract_item_header_info(raw_text);
        let (clean_mods, anoints) =
            parse_item_mods_and_anoints(raw_text, &hdr, config.enable_bonded_mods);
        if let Some(p) = pack {
            let gids = resolve_anoint_graph_ids(anoints, p);
            if !gids.is_empty() {
                jewel_anoints.entry(node_id).or_default().extend(gids);
            }
        }
        let entry = jewel_map.entry(node_id).or_default();
        sink.decode_item(&clean_mods, SlotKind::Jewel, &item_id, &hdr, entry)?;
    }
    build.socketed_jewels = jewel_map.into_iter().collect();
    build.socketed_jewel_anoints = jewel_anoints.into_iter().collect();

    // Decode PoB2 <Config> quest reward strings via the same data-driven ClipboardDecoder.
    if let Some(dec) = decoder
        && !config.quest_lines.is_empty()
    {
        for (qi, line) in dec
            .decode_block(
                &config.quest_lines.join("\n"),
                LocaleCode::En,
                SlotKind::Jewellery,
            )?
            .into_iter()
            .enumerate()
        {
            let (raw_line, reason) = match line {
                LineDecode::Resolved(cand) => {
                    build.packets.push(SourcePacket {
                        instance_id: SourceInstanceId(format!("config_quest_{qi}")),
                        domain: SourceDomain::Clipboard {
                            locale: LocaleCode::En,
                            slot: SlotKind::Jewellery,
                        },
                        slots: cand.slots,
                        provenance: Provenance {
                            entity_id: "config_quest".into(),
                            raw_text: Some(cand.template),
                            origin: StatOrigin::Authored,
                        },
                    });
                    continue;
                }
                LineDecode::Ambiguous { raw_line, .. } => (raw_line, "ambiguous_quest_reward"),
                LineDecode::Unmatched { raw_line } => (raw_line, "unmatched_quest_reward"),
            };
            sink.unmatched_item_lines += 1;
            build.import_unsupported.push(UnsupportedEntry {
                instance_id: SourceInstanceId(format!("config_quest_{qi}")),
                stat_id: raw_line,
                value: 0.0,
                reason: reason.into(),
            });
        }
    }

    let (decoded_item_packets, unmatched_item_lines) =
        (sink.decoded_item_packets, sink.unmatched_item_lines);
    let summary = ImportSummary {
        level: decoded.level,
        class_name: decoded.class_name,
        ascendancy_name: decoded.ascendancy_name,
        main_skill: parsed_skills.main_name,
        passive_count: build.allocated_passives.len(),
        equipped_bases_count: build.equipped_bases.len(),
        decoded_item_packets,
        unmatched_item_lines,
    };
    Ok(ImportedBuild { build, summary })
}

fn resolve_anoint_graph_ids(anoints: Vec<String>, pack: &GamePack) -> Vec<u32> {
    anoints
        .into_iter()
        .filter_map(|target| {
            pack.passives
                .iter()
                .find(|n| (n.is_notable || n.is_keystone) && n.name.eq_ignore_ascii_case(&target))
                .map(|n| n.graph_id)
        })
        .collect()
}

struct ItemDecodeSink<'a> {
    pack: Option<&'a GamePack>,
    decoder: Option<&'a ClipboardDecoder>,
    main_skill_name: &'a str,
    has_skill_level: bool,
    decoded_item_packets: usize,
    unmatched_item_lines: usize,
}

fn push_pkt(
    out_packets: &mut Vec<SourcePacket>,
    counter: &mut usize,
    tag: (&str, &str),
    domain: &SourceDomain,
    entity_id: String,
    raw_text: Option<String>,
    slots: Vec<StatSlot>,
) {
    if slots.is_empty() {
        return;
    }
    *counter += 1;
    out_packets.push(SourcePacket {
        instance_id: SourceInstanceId(format!("{}_{}_{}", tag.0, tag.1, *counter)),
        domain: domain.clone(),
        slots,
        provenance: Provenance {
            entity_id,
            raw_text,
            origin: StatOrigin::Authored,
        },
    });
}

impl ItemDecodeSink<'_> {
    fn decode_item(
        &mut self,
        clean_mods: &str,
        slot: SlotKind,
        item_id: &str,
        hdr: &ItemHeaderInfo,
        out_packets: &mut Vec<SourcePacket>,
    ) -> Result<(), String> {
        if clean_mods.is_empty() {
            return Ok(());
        }
        let gslot = |stat_id: String, value: f64| StatSlot {
            stat_id,
            value,
            is_local: false,
        };
        let item_dom = SourceDomain::Item {
            slot,
            is_local_section: false,
        };
        let filtered_mods;
        let mods_for_decoder = if let Some(pack) = self.pack {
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
                    let slots = stats
                        .iter()
                        .map(|(s, v)| gslot(s.clone(), f64::from(*v)))
                        .collect();
                    push_pkt(
                        out_packets,
                        &mut self.decoded_item_packets,
                        ("import_named_grant", item_id),
                        &item_dom,
                        rest.to_owned(),
                        Some(t.to_owned()),
                        slots,
                    );
                } else if self.has_skill_level
                    && !self.main_skill_name.is_empty()
                    && let Some((num_s, rest)) = t
                        .strip_prefix('+')
                        .and_then(|s| s.split_once(" to Level of all "))
                    && let Some(target) = rest.strip_suffix(" Skills")
                    && target.eq_ignore_ascii_case(self.main_skill_name)
                    && let Ok(n) = num_s.parse::<u8>()
                    && (1..=10).contains(&n)
                {
                    push_pkt(
                        out_packets,
                        &mut self.decoded_item_packets,
                        ("import_prism", item_id),
                        &item_dom,
                        target.to_owned(),
                        Some(t.to_owned()),
                        vec![gslot("all_skill_gem_level_+".into(), f64::from(n))],
                    );
                } else {
                    rem.push(line);
                }
            }
            if !legacies.is_empty() {
                let mult =
                    (1.0 + (legacies.len() - uniq.len()) as f64 * legacy_pct / 100.0).max(0.0);
                let slots: Vec<StatSlot> = legacies
                    .iter()
                    .flat_map(|stats| stats.iter())
                    .map(|(s, v)| {
                        let sc = f64::from(*v) * mult;
                        let val = if sc == 0.0 {
                            0.0
                        } else {
                            (sc + sc.signum() * 1e-9).trunc()
                        };
                        gslot(s.clone(), val)
                    })
                    .collect();
                push_pkt(
                    out_packets,
                    &mut self.decoded_item_packets,
                    ("import_named_legacy", item_id),
                    &item_dom,
                    format!("item:{item_id}"),
                    None,
                    slots,
                );
            }
            filtered_mods = rem.join("\n");
            filtered_mods.as_str()
        } else {
            clean_mods
        };

        let Some(dec) = self.decoder else {
            return Ok(());
        };
        if mods_for_decoder.is_empty() {
            return Ok(());
        }
        let clip_dom = SourceDomain::Clipboard {
            locale: LocaleCode::En,
            slot,
        };
        for line in dec.decode_block(mods_for_decoder, LocaleCode::En, slot)? {
            let LineDecode::Resolved(mut cand) = line else {
                self.unmatched_item_lines += 1;
                continue;
            };
            if matches!(
                slot,
                SlotKind::Armour | SlotKind::Shield | SlotKind::WeaponOff
            ) && (hdr.armour > 0.0 || hdr.evasion > 0.0 || hdr.es > 0.0)
            {
                cand.slots
                    .retain(|s| !is_redundant_local_armour_stat(&s.stat_id, hdr));
            }
            push_pkt(
                out_packets,
                &mut self.decoded_item_packets,
                ("import_item", item_id),
                &clip_dom,
                format!("item_{item_id}"),
                Some(cand.template),
                cand.slots,
            );
        }
        Ok(())
    }
}

fn is_redundant_local_armour_stat(stat_id: &str, hdr: &ItemHeaderInfo) -> bool {
    if !stat_id.starts_with("local_") {
        return false;
    }
    let has = |ks: &[&str]| ks.iter().any(|k| stat_id.contains(k));
    (hdr.armour > 0.0
        && has(&[
            "physical_damage_reduction_rating",
            "local_base_armour",
            "armour_and_",
            "armour_evasion_",
        ]))
        || (hdr.evasion > 0.0
            && has(&[
                "evasion_rating",
                "local_base_evasion",
                "evasion_and_",
                "armour_and_evasion",
                "armour_evasion_",
            ]))
        || (hdr.es > 0.0 && has(&["local_energy_shield", "_and_energy_shield"]))
}

fn map_pob_slot(name: &str, weapon_set: &str) -> Option<SlotKind> {
    let use_swap = weapon_set == "2";
    match name {
        "Weapon 1" if !use_swap => Some(SlotKind::WeaponMain),
        "Weapon 2" if !use_swap => Some(SlotKind::WeaponOff),
        "Weapon 1 Swap" if use_swap => Some(SlotKind::WeaponMain),
        "Weapon 2 Swap" if use_swap => Some(SlotKind::WeaponOff),
        "Weapon 1" | "Weapon 2" | "Weapon 1 Swap" | "Weapon 2 Swap" => None,
        "Body Armour" | "Helmet" | "Gloves" | "Boots" => Some(SlotKind::Armour),
        "Shield" => Some(SlotKind::Shield),
        "Amulet" | "Ring 1" | "Ring 2" | "Ring 3" | "Belt" => Some(SlotKind::Jewellery),
        "Quiver" => Some(SlotKind::Quiver),
        s if s.starts_with("Flask") => Some(SlotKind::Flask),
        s if s.starts_with("Charm") => Some(SlotKind::Charm),
        s if s.starts_with("Jewel") => Some(SlotKind::Jewel),
        _ => None,
    }
}

/// Shared zero-copy `<Item id="...">...</Item>` scanner.
fn iter_items(xml: &str) -> Result<Vec<(Option<&str>, &str)>, String> {
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(start) = rest.find("<Item ") {
        let after_open = &rest[start..];
        let gt = after_open
            .find('>')
            .ok_or("unclosed <Item> opening tag in build XML")?;
        let open_tag = &after_open[..=gt];
        let body = &after_open[gt + 1..];
        let end = body
            .find("</Item>")
            .ok_or("missing </Item> closing tag in build XML")?;
        let item_text = body[..end].trim();
        if !item_text.is_empty() {
            out.push((extract_attr(open_tag, "id"), item_text));
        }
        rest = &body[end + 7..];
    }
    Ok(out)
}

fn parse_items_by_id(xml: &str) -> Result<BTreeMap<&str, &str>, String> {
    let mut map = BTreeMap::new();
    for (id, text) in iter_items(xml)? {
        if let Some(id) = id {
            map.insert(id, text);
        }
    }
    Ok(map)
}

type EquippedSlots = (Vec<(SlotKind, String)>, Option<(String, String)>);

fn parse_equipped_slots(xml: &str, weapon_set: &str) -> EquippedSlots {
    let active_set = find_tag(xml, "Items")
        .and_then(|t| extract_attr(t, "activeItemSet"))
        .unwrap_or("1");
    let Some(body) = extract_block_by_id(xml, "ItemSet", active_set) else {
        return (Vec::new(), None);
    };
    let mut raw_slots: Vec<(&str, String)> = Vec::new();
    let (mut r1, mut r2) = (None, None);
    for tag in iter_open_tags(body, "<Slot ") {
        if let (Some(name), Some(id)) = (extract_attr(tag, "name"), extract_attr(tag, "itemId"))
            && !id.is_empty()
            && id != "0"
        {
            if name == "Ring 1" {
                r1 = Some(id.to_owned());
            } else if name == "Ring 2" {
                r2 = Some(id.to_owned());
            }
            raw_slots.push((name, id.to_owned()));
        }
    }
    let has_swap = raw_slots
        .iter()
        .any(|(n, _)| *n == "Weapon 1 Swap" || *n == "Weapon 2 Swap");
    let eff_ws = if weapon_set == "2" && !has_swap {
        "1"
    } else {
        weapon_set
    };
    let slots = raw_slots
        .into_iter()
        .filter_map(|(n, id)| map_pob_slot(n, eff_ws).map(|s| (s, id)))
        .collect();
    (slots, r1.zip(r2))
}

/// Extracts `(nodeId, itemId)` pairs for jewels socketed in the active `<Tree><Spec><Sockets>`.
fn parse_tree_socket_jewels(xml: &str) -> Vec<(u32, String)> {
    let Some(body) = extract_active_spec_body(xml).and_then(|s| extract_tag_body(s, "Sockets"))
    else {
        return Vec::new();
    };
    iter_open_tags(body, "<Socket ")
        .filter_map(|tag| {
            let (node_str, item_id) = (extract_attr(tag, "nodeId")?, extract_attr(tag, "itemId")?);
            (item_id != "0" && !item_id.is_empty()).then(|| {
                node_str
                    .parse::<u32>()
                    .ok()
                    .map(|nid| (nid, item_id.to_owned()))
            })?
        })
        .collect()
}

fn parse_variant_overrides(xml: &str) -> Vec<(u32, u32)> {
    let Some(body) = extract_active_spec_body(xml).and_then(|s| extract_tag_body(s, "Overrides"))
    else {
        return Vec::new();
    };
    iter_open_tags(body, "<VariantOverride ")
        .filter_map(|tag| {
            Some((
                extract_attr(tag, "nodeId")?.parse().ok()?,
                extract_attr(tag, "effectId")?.parse().ok()?,
            ))
        })
        .collect()
}

fn parse_attribute_overrides(
    xml: &str,
    out: &mut BTreeMap<u32, String>,
    unsupported: &mut Vec<UnsupportedEntry>,
) {
    let Some(spec) = extract_active_spec_body(xml) else {
        return;
    };
    let Some(start) = spec
        .find("<AttributeOverride ")
        .or_else(|| spec.find("<AttributeOverride>"))
    else {
        return;
    };
    let after = &spec[start..];
    let Some(gt) = after.find('>') else { return };
    let tag = &after[..=gt];
    let mut record = |id_str: &str, label: &str| match id_str.parse::<u32>() {
        Ok(gid) => {
            if out
                .insert(gid, label.to_owned())
                .is_some_and(|p| p != label)
            {
                unsupported.push(UnsupportedEntry {
                    instance_id: SourceInstanceId(format!("attr_override:{gid}")),
                    stat_id: format!("passive_attribute_override:{gid}"),
                    value: f64::from(gid),
                    reason: "conflicting_attribute_override".into(),
                });
            }
        }
        Err(_) => unsupported.push(UnsupportedEntry {
            instance_id: SourceInstanceId("tree_attribute_overrides".into()),
            stat_id: format!("attribute_override:{id_str}"),
            value: 0.0,
            reason: "invalid_attribute_override_node".into(),
        }),
    };
    for (attr, label) in [
        ("strNodes", "str"),
        ("dexNodes", "dex"),
        ("intNodes", "int"),
    ] {
        if let Some(list) = extract_attr(tag, attr) {
            for tok in list.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                record(tok, label);
            }
        }
    }
    let mut unknown_choices = Vec::new();
    if !tag.ends_with("/>") {
        let body = &after[gt + 1..];
        let body = &body[..body.find("</AttributeOverride>").unwrap_or(body.len())];
        for otag in iter_open_tags(body, "<other ") {
            if let (Some(dn), Some(id_str)) = (extract_attr(otag, "dn"), extract_attr(otag, "id")) {
                match dn {
                    "Defences" => record(id_str, "defences"),
                    "Damage" => record(id_str, "damage"),
                    "Cost Efficiency" => record(id_str, "cost_efficiency"),
                    _ => unknown_choices.push(dn.to_owned()),
                }
            }
        }
    }
    drop(record);
    for dn in unknown_choices {
        unsupported.push(UnsupportedEntry {
            instance_id: SourceInstanceId("tree_attribute_overrides".into()),
            stat_id: format!("attribute_override:{dn}"),
            value: 0.0,
            reason: "unknown_attribute_override_choice".into(),
        });
    }
}

fn apply_enemy_field(
    name: &str,
    v: f64,
    is_ph: bool,
    cfg: &mut ParsedConfig,
    seen: &mut u16,
    dmg: &mut [f64; 5],
) {
    let mut claim = |bit: u16| {
        let m = 1u16 << bit;
        if is_ph && (*seen & m) != 0 {
            return false;
        }
        *seen |= m;
        true
    };
    if let Some(&(_, i)) = [
        ("enemyFireResist", 1),
        ("enemyColdResist", 2),
        ("enemyLightningResist", 3),
        ("enemyChaosResist", 4),
    ]
    .iter()
    .find(|&&(k, _)| k == name)
    {
        if claim(i as u16) {
            cfg.enemy_resists[i] = v;
        }
    } else if let Some(&(_, i)) = [
        ("enemyPhysicalDamage", 0),
        ("enemyFireDamage", 1),
        ("enemyColdDamage", 2),
        ("enemyLightningDamage", 3),
        ("enemyChaosDamage", 4),
    ]
    .iter()
    .find(|&&(k, _)| k == name)
    {
        if claim((5 + i) as u16) {
            dmg[i] = v.max(0.0);
        }
    } else {
        match name {
            "enemyLevel" if (!is_ph || cfg.enemy_level.is_none()) && (1.0..=100.0).contains(&v) => {
                cfg.enemy_level = Some(v.round() as u16);
            }
            "enemyArmour" if !is_ph || cfg.enemy_armour.is_none() => {
                cfg.enemy_armour = Some(v.max(0.0));
            }
            "enemyEvasion" if !is_ph || cfg.enemy_evasion.is_none() => {
                cfg.enemy_evasion = Some(v.max(0.0));
            }
            "enemyDistance" if !is_ph || cfg.enemy_distance.is_none() => {
                cfg.enemy_distance = Some(v.max(0.0));
            }
            _ => {}
        }
    }
}

fn parse_pob_config(xml: &str) -> ParsedConfig {
    let mut cfg = ParsedConfig::default();
    let Some(config_block) = extract_tag_body(xml, "Config") else {
        return cfg;
    };
    let active_cfg = find_tag(xml, "Config")
        .and_then(|t| extract_attr(t, "activeConfigSet"))
        .unwrap_or("1");
    let body = extract_block_by_id(config_block, "ConfigSet", active_cfg).unwrap_or(config_block);

    const COND_INPUTS: &[(&str, ConditionKey)] = &[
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
        ("conditionEnemyLowLife", ConditionKey::EnemyLowLife),
        ("conditionEnemyIsolated", ConditionKey::EnemyIsolated),
        ("conditionHaveMomentum", ConditionKey::HaveMomentum),
        ("conditionHasIceBite", ConditionKey::HasIceBite),
        ("conditionEnemyBleeding", ConditionKey::EnemyBleeding),
        ("conditionImpaledRecently", ConditionKey::ImpaledRecently),
    ];
    const VAR_INPUTS: &[(&str, ScenarioVar)] = &[
        ("bannerValour", ScenarioVar::BannerValour),
        ("multiplierWitheredStackCount", ScenarioVar::WitheredStacks),
        (
            "scavengedPlatingStacks",
            ScenarioVar::ScavengedPlatingStacks,
        ),
        ("configResonanceCount", ScenarioVar::TrinityResonance),
        ("multiplierRage", ScenarioVar::Rage),
        ("windDancerStacks", ScenarioVar::WindDancerStacks),
    ];

    let mut enemy_ailments_seen = BTreeSet::new();
    let (mut crit_weakness_on, mut crit_weakness_stacks) = (false, None);
    let (mut seen_mask, mut dmg) = (0u16, [0.0_f64; 5]);
    let parse_num = |tag: &str| {
        extract_attr(tag, "number")
            .and_then(|v| v.parse::<f64>().ok())
            .filter(|v| v.is_finite())
    };

    for tag in iter_open_tags(body, "<Input ") {
        let Some(name) = extract_attr(tag, "name") else {
            continue;
        };
        let is_true = extract_attr(tag, "boolean") == Some("true");
        let num = parse_num(tag);
        if is_true && let Some(&(_, ck)) = COND_INPUTS.iter().find(|&&(k, _)| k == name) {
            cfg.conditions.push(ck);
            continue;
        }
        if let Some(v) = num
            && let Some(&(_, sv)) = VAR_INPUTS.iter().find(|&&(k, _)| k == name)
        {
            cfg.vars.push((sv, v));
            continue;
        }
        if let Some(v) = num {
            apply_enemy_field(name, v, false, &mut cfg, &mut seen_mask, &mut dmg);
        }
        match name {
            "resistancePenalty" => cfg.resistance_penalty = num.or(cfg.resistance_penalty),
            "enableBondedMods" => cfg.enable_bonded_mods = is_true,
            "multiplierNearbyRareOrUniqueEnemies" if num.is_some_and(|v| v >= 1.0) => {
                cfg.conditions.push(ConditionKey::EnemyRareOrUnique);
            }
            "conditionEnemyCriticalWeakness" => crit_weakness_on = is_true,
            "enemyCriticalWeaknessStacks" => crit_weakness_stacks = num,
            "conditionEnemyIgnited"
            | "conditionEnemyChilled"
            | "conditionEnemyShocked"
            | "conditionEnemyFrozen"
                if is_true =>
            {
                if name == "conditionEnemyFrozen" {
                    cfg.conditions.push(ConditionKey::EnemyFrozen);
                }
                enemy_ailments_seen.insert(name);
            }
            "conditionEnemyFireExposure" if is_true => cfg.enemy_exposures[1] = -20.0,
            "conditionEnemyColdExposure" if is_true => cfg.enemy_exposures[2] = -20.0,
            "conditionEnemyLightningExposure" if is_true => cfg.enemy_exposures[3] = -20.0,
            "usePowerCharges" if is_true => cfg.vars.push((ScenarioVar::PowerCharges, 3.0)),
            "useFrenzyCharges" if is_true => cfg.vars.push((ScenarioVar::FrenzyCharges, 3.0)),
            "useEnduranceCharges" if is_true => cfg.vars.push((ScenarioVar::EnduranceCharges, 3.0)),
            _ if name.starts_with("quest") => {
                if let Some(val) = extract_attr(tag, "string") {
                    cfg.quest_lines.extend(
                        val.split("  ")
                            .map(str::trim)
                            .filter(|p| !p.is_empty() && !p.eq_ignore_ascii_case("none"))
                            .map(str::to_owned),
                    );
                }
            }
            _ => {}
        }
    }
    for tag in iter_open_tags(body, "<Placeholder ") {
        if let (Some(name), Some(v)) = (extract_attr(tag, "name"), parse_num(tag)) {
            apply_enemy_field(name, v, true, &mut cfg, &mut seen_mask, &mut dmg);
        }
    }
    if (seen_mask >> 5) != 0 && dmg.iter().sum::<f64>() > 0.0 {
        cfg.enemy_hit_damage = Some(dmg);
    }
    if !enemy_ailments_seen.is_empty() {
        cfg.vars.push((
            ScenarioVar::EnemyElementalAilments,
            enemy_ailments_seen.len() as f64,
        ));
    }
    if crit_weakness_on {
        cfg.vars.push((
            ScenarioVar::CriticalWeaknessStacks,
            crit_weakness_stacks.unwrap_or(10.0),
        ));
    }
    cfg
}

fn extract_item_header_info(raw_text: &str) -> ItemHeaderInfo {
    let mut info = ItemHeaderInfo::default();
    let parse_val = |s: &str| {
        s.split_whitespace()
            .next()
            .and_then(|t| {
                t.trim_start_matches('+')
                    .trim_end_matches('%')
                    .parse::<f64>()
                    .ok()
            })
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
    let (mut out, mut i) = (String::with_capacity(line.len()), 0);
    while i < line.len() {
        if line.as_bytes()[i] == b'(' {
            let Some(close_rel) = line[i + 1..].find(')') else {
                out.push_str(&line[i..]);
                break;
            };
            let inner = &line[i + 1..i + 1 + close_rel];
            let s0 = usize::from(inner.starts_with('-'));
            if let Some(dash) = inner[s0..].find('-').map(|d| d + s0)
                && let (Ok(a), Ok(b)) = (
                    inner[..dash].trim().parse::<f64>(),
                    inner[dash + 1..].trim().parse::<f64>(),
                )
            {
                let v = a + range.clamp(0.0, 1.0) * (b - a);
                out.push_str(&format_scaled_num(v, inner.contains('.')));
                i += close_rel + 2;
                continue;
            }
        }
        let ch = line[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// Scales numeric tokens in `line` by `mult` (optionally only the first number, or floored).
fn scale_line_numbers(line: &str, mult: f64, floor_int: bool, first_only: bool) -> String {
    let (mut out, mut chars, mut scaled_any) = (
        String::with_capacity(line.len()),
        line.chars().peekable(),
        false,
    );
    while let Some(c) = chars.next() {
        if !(first_only && scaled_any) && c.is_ascii_digit() {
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
                scaled_any = true;
                continue;
            }
            out.push_str(&num);
        } else {
            out.push(c);
        }
    }
    out
}

fn expand_per_socket_filled(line: &str, filled_sockets: usize) -> Option<String> {
    let prefix = line.strip_suffix(" per Socket filled")?.trim_end();
    Some(if filled_sockets == 0 {
        String::new()
    } else {
        scale_line_numbers(prefix, filled_sockets as f64, false, true)
    })
}

fn parse_item_mods_and_anoints(
    raw_text: &str,
    hdr: &ItemHeaderInfo,
    enable_bonded_mods: bool,
) -> (String, Vec<String>) {
    let (mut out, mut anoints, mut logical) = (String::new(), Vec::new(), Vec::<String>::new());
    let (mut seen_header_end, mut non_header_seen, mut can_join) = (false, 0usize, false);
    for line in raw_text.lines().map(str::trim) {
        if line.is_empty() || line == "--------" || is_item_header_line(line) {
            if (line.is_empty() || line == "--------") && non_header_seen > 0
                || line.starts_with("Implicits:")
            {
                seen_header_end = true;
            }
            can_join = false;
            continue;
        }
        if !seen_header_end {
            non_header_seen += 1;
            if non_header_seen <= 2 {
                continue;
            }
        }
        let mut stripped = line;
        while let Some(close) = stripped
            .starts_with('{')
            .then(|| stripped.find('}'))
            .flatten()
        {
            stripped = stripped[close + 1..].trim_start();
        }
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
        let (mut line, mut range, mut allowed, mut unscalable, mut tags_str) =
            (entry.as_str(), 0.5_f64, true, false, "");
        while let Some(close) = line.starts_with('{').then(|| line.find('}')).flatten() {
            let tag = &line[1..close];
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
            line = line[close + 1..].trim_start();
        }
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
        let final_line = expand_per_socket_filled(&s, hdr.filled_sockets).unwrap_or(s);
        if !final_line.is_empty() {
            if !out.is_empty() {
                out.push('\n');
            }
            out.push_str(&final_line);
        }
    }
    (out, anoints)
}

fn catalyst_matches_tags(catalyst: &str, tags: &str) -> bool {
    if catalyst.is_empty() || tags.is_empty() {
        return false;
    }
    let norm = catalyst.trim().trim_end_matches("'s");
    let needle = match norm {
        "reaver" => "attack",
        "sibilant" => "caster",
        "carapace" => "defences",
        "flesh" => "life",
        "neural" => "mana",
        "adaptive" => "attribute",
        "esh" => "lightning",
        "tul" => "cold",
        "xoph" => "fire",
        "uul-netol" => "physical",
        "chayula" => "chaos",
        "skittering" => "speed",
        _ => return false,
    };
    tags.split(',').any(|t| t.trim() == needle)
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
    main_name: String,
    main_sid: String,
    main_level: u16,
    main_quality: u16,
    main_set_index: u8,
    supports: Vec<String>,
    active_buffs: Vec<(String, u16)>,
    active_minion: Option<(String, u16, u8)>,
    effective_weapon_set: &'static str,
}

struct ParsedSkillGroup {
    enabled: bool,
    sets: [bool; 3],
    chosen: ParsedGem,
    supports: Vec<String>,
    active_gems: Vec<ParsedGem>,
}

impl ParsedSkillGroup {
    fn enabled_in_set(&self, weapon_set: &str) -> bool {
        match weapon_set {
            "2" => self.sets[1],
            "3" => self.sets[2],
            _ => self.sets[0],
        }
    }
}

fn parse_skills(xml: &str, pack: Option<&GamePack>) -> ParsedSkills {
    let items_tag = find_tag(xml, "Items");
    let raw_weapon_set = match items_tag
        .and_then(|t| extract_attr(t, "weaponSet"))
        .or_else(|| find_tag(xml, "ItemSet").and_then(|t| extract_attr(t, "weaponSet")))
    {
        Some("2") => "2",
        Some("3") => "3",
        _ if items_tag.and_then(|t| extract_attr(t, "useSecondWeaponSet")) == Some("true") => "2",
        _ => "1",
    };
    let main_group_idx = find_tag(xml, "Build")
        .and_then(|t| extract_attr(t, "mainSocketGroup"))
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(1);
    let Some(skills_block) = extract_tag_body(xml, "Skills") else {
        return ParsedSkills {
            main_level: 1,
            effective_weapon_set: raw_weapon_set,
            ..Default::default()
        };
    };
    let active_set = find_tag(xml, "Skills")
        .and_then(|t| extract_attr(t, "activeSkillSet"))
        .unwrap_or("1");
    let body = extract_block_by_id(skills_block, "SkillSet", active_set).unwrap_or(skills_block);

    let is_support_gem = |sid: &str| {
        !sid.is_empty()
            && pack
                .and_then(|p| p.primary_skill_set(sid).map(|s| s.is_support))
                .unwrap_or_else(|| sid.starts_with("Support") || sid.contains("SupportPlayer"))
    };

    let mut skills: Vec<ParsedSkillGroup> = Vec::new();
    for (open_tag, skill_body) in iter_elements(body, "Skill") {
        let enabled = extract_attr(open_tag, "enabled").unwrap_or("true") != "false";
        let set1 = extract_attr(open_tag, "set1").unwrap_or("true") != "false";
        let set2 = extract_attr(open_tag, "set2").unwrap_or("true") != "false";
        let set3 = extract_attr(open_tag, "set3").map_or(set1 && set2, |v| v != "false");
        let main_active_idx = parse_attr::<usize>(open_tag, "mainActiveSkill")
            .filter(|&v| v >= 1)
            .unwrap_or(1);

        let (mut active_gems, mut supports) = (Vec::new(), Vec::new());
        for gtag in iter_open_tags(skill_body, "<Gem ") {
            if extract_attr(gtag, "enabled").unwrap_or("true") == "false" {
                continue;
            }
            let sid = extract_attr(gtag, "skillId").unwrap_or("").to_owned();
            if is_support_gem(&sid) {
                supports.push(sid);
                continue;
            }
            let base_lvl = parse_attr::<u16>(gtag, "level")
                .filter(|&l| l >= 1)
                .unwrap_or(1);
            let corrupt = parse_attr::<i32>(gtag, "corruptLevel").unwrap_or(0);
            active_gems.push(ParsedGem {
                name: extract_attr(gtag, "nameSpec").unwrap_or("").to_owned(),
                sid,
                level: i32::from(base_lvl).saturating_add(corrupt).clamp(1, 40) as u16,
                quality: parse_attr(gtag, "quality").unwrap_or(0),
                set_index: parse_attr::<u8>(gtag, "statSetIndex")
                    .and_then(|i| i.checked_sub(1))
                    .unwrap_or(0),
                minion: extract_attr(gtag, "skillMinion")
                    .filter(|s| !s.is_empty() && *s != "nil")
                    .map(|m| {
                        (
                            m.to_owned(),
                            parse_attr(gtag, "skillMinionSkill").unwrap_or(1),
                        )
                    }),
            });
        }

        // Honor explicit `mainActiveSkill` index first; if it lands on a `Meta*` trigger shell
        // with another non-Meta active gem socketed in the same group, pick the triggered gem.
        let indexed = active_gems
            .get(main_active_idx.saturating_sub(1))
            .or_else(|| active_gems.first())
            .cloned()
            .unwrap_or(ParsedGem {
                level: 1,
                ..Default::default()
            });
        let chosen = if indexed.sid.starts_with("Meta")
            && let Some(t) = active_gems
                .iter()
                .find(|g| !g.sid.starts_with("Meta") && !g.sid.is_empty())
        {
            t.clone()
        } else {
            indexed
        };
        skills.push(ParsedSkillGroup {
            enabled,
            sets: [set1, set2, set3],
            chosen,
            supports,
            active_gems,
        });
    }

    let has_skill =
        |s: &ParsedSkillGroup| s.enabled && (!s.chosen.name.is_empty() || !s.chosen.sid.is_empty());
    let chosen_idx = main_group_idx
        .checked_sub(1)
        .filter(|&i| skills.get(i).is_some_and(has_skill))
        .or_else(|| {
            skills
                .iter()
                .position(|s| has_skill(s) && s.enabled_in_set(raw_weapon_set))
        })
        .or_else(|| skills.iter().position(has_skill));
    let effective_weapon_set: &'static str = match chosen_idx.and_then(|i| skills.get(i)) {
        Some(chosen) if !chosen.enabled_in_set(raw_weapon_set) => ["1", "2", "3"]
            .into_iter()
            .find(|&ws| chosen.enabled_in_set(ws))
            .unwrap_or(raw_weapon_set),
        _ => raw_weapon_set,
    };

    let mut active_buffs: Vec<(String, u16)> = Vec::new();
    const BUFF_PREFIXES: &[&str] = &[
        "base_skill_buff_",
        "archmage_",
        "charge_mastery_",
        "wind_dancer_evasion_",
        "scavenged_plating_armour_",
        "trinity_damage_",
    ];
    let is_buff_stat = |s: &str| BUFF_PREFIXES.iter().any(|p| s.starts_with(p));
    if let Some(p) = pack {
        for (i, group) in skills.iter().enumerate() {
            if !group.enabled || !group.enabled_in_set(effective_weapon_set) {
                continue;
            }
            for gem in &group.active_gems {
                if Some(i) == chosen_idx && gem.sid == group.chosen.sid {
                    continue;
                }
                let eff_id = gem
                    .sid
                    .strip_suffix("ReservationPlayer")
                    .map(|stem| format!("{stem}Player"))
                    .filter(|cand| {
                        p.primary_skill_set(cand).is_some_and(|s| {
                            s.skill_types
                                .iter()
                                .any(|t| t.eq_ignore_ascii_case("Banner"))
                        })
                    })
                    .unwrap_or_else(|| gem.sid.clone());
                let Some(ss) = p.primary_skill_set(&eff_id) else {
                    continue;
                };
                let is_typed = eff_id.starts_with("HeraldOf")
                    || ss.skill_types.iter().any(|t| {
                        t.eq_ignore_ascii_case("AppliesCurse")
                            || t.eq_ignore_ascii_case("Banner")
                            || (t.eq_ignore_ascii_case("Aura")
                                && !ss.implicit_stats.iter().any(|x| x == "curse_apply_as_aura"))
                    });
                let has_stat = ss.constant_stats.iter().any(|(k, _)| is_buff_stat(k))
                    || p.find_skill_level(&eff_id, 0, gem.level)
                        .is_some_and(|r| r.level_stats.iter().any(|(k, _)| is_buff_stat(k)));
                if is_typed || has_stat {
                    active_buffs.push((eff_id, gem.level));
                }
            }
        }
    }
    if let Some(i) = chosen_idx {
        let s = &skills[i];
        return ParsedSkills {
            main_name: s.chosen.name.clone(),
            main_sid: s.chosen.sid.clone(),
            main_level: s.chosen.level,
            main_quality: s.chosen.quality,
            main_set_index: s.chosen.set_index,
            supports: s.supports.clone(),
            active_buffs,
            active_minion: s
                .chosen
                .minion
                .as_ref()
                .map(|(m, sk)| (m.clone(), s.chosen.level, *sk)),
            effective_weapon_set,
        };
    }
    ParsedSkills {
        main_level: 1,
        active_buffs,
        effective_weapon_set,
        ..Default::default()
    }
}

/// Shared XML element iterator yielding `(open_tag, body)` for `<Tag ...>...</Tag>`.
fn iter_elements<'a>(xml: &'a str, tag_name: &str) -> impl Iterator<Item = (&'a str, &'a str)> {
    let open = format!("<{tag_name} ");
    let close = format!("</{tag_name}>");
    let mut rest = xml;
    std::iter::from_fn(move || {
        let s = rest.find(&open)?;
        let after = &rest[s..];
        let gt = after.find('>')?;
        let open_tag = &after[..=gt];
        let body_start = &after[gt + 1..];
        let end = body_start.find(&close).unwrap_or(body_start.len());
        rest = &body_start[end..];
        Some((open_tag, &body_start[..end]))
    })
}

/// Shared helper for `<SkillSet id="...">`, `<ItemSet id="...">`, and `<ConfigSet id="...">`.
fn extract_block_by_id<'a>(xml: &'a str, tag_name: &str, target_id: &str) -> Option<&'a str> {
    let mut first = None;
    for (open_tag, body) in iter_elements(xml, tag_name) {
        if first.is_none() {
            first = Some(body);
        }
        if extract_attr(open_tag, "id") == Some(target_id) {
            return Some(body);
        }
    }
    first
}

fn extract_active_spec_body(xml: &str) -> Option<&str> {
    let active_spec = find_tag(xml, "Tree")
        .and_then(|t| extract_attr(t, "activeSpec"))
        .and_then(|s| s.parse::<usize>().ok())
        .filter(|&v| v >= 1)
        .unwrap_or(1);
    let mut first = None;
    for (idx, (_, body)) in iter_elements(xml, "Spec").enumerate() {
        let block = {
            let start = body.as_ptr() as usize - xml.as_ptr() as usize;
            let open_start = xml[..start].rfind("<Spec ").unwrap_or(start);
            &xml[open_start..start + body.len()]
        };
        if first.is_none() {
            first = Some(block);
        }
        if idx + 1 == active_spec {
            return Some(block);
        }
    }
    first
}

fn parse_minimal_pob_xml(xml: &str, collect_items: bool) -> Result<DecodedBuildCode, String> {
    let build_tag = find_tag(xml, "Build").ok_or("missing <Build> element in build XML")?;
    let level = match extract_attr(build_tag, "level") {
        None => 1,
        Some(s) => s
            .parse::<u8>()
            .ok()
            .filter(|l| (1..=100).contains(l))
            .ok_or_else(|| format!("invalid build level `{s}`"))?,
    };
    let passive_nodes = extract_active_spec_body(xml)
        .and_then(|spec| find_tag(spec, "Spec"))
        .and_then(|tag| extract_attr(tag, "nodes"))
        .map(|list| {
            list.split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|tok| {
                    tok.parse::<u32>()
                        .map_err(|_| format!("invalid passive node id `{tok}`"))
                })
                .collect::<Result<Vec<_>, _>>()
        })
        .transpose()?
        .unwrap_or_default();
    let raw_items = if collect_items {
        iter_items(xml)?
            .into_iter()
            .map(|(_, t)| t.to_owned())
            .collect()
    } else {
        Vec::new()
    };
    Ok(DecodedBuildCode {
        level,
        class_name: extract_attr(build_tag, "className")
            .unwrap_or("Unknown")
            .to_owned(),
        ascendancy_name: extract_attr(build_tag, "ascendClassName")
            .unwrap_or("")
            .to_owned(),
        passive_nodes,
        raw_items,
    })
}

fn iter_open_tags<'a>(xml: &'a str, open_prefix: &'a str) -> impl Iterator<Item = &'a str> {
    let mut rest = xml;
    std::iter::from_fn(move || {
        let after = &rest[rest.find(open_prefix)?..];
        let gt = after.find('>')?;
        rest = &after[gt + 1..];
        Some(&after[..=gt])
    })
}

fn extract_tag_body<'a>(xml: &'a str, tag: &str) -> Option<&'a str> {
    let after = &xml[xml.find(&format!("<{tag}"))?..];
    let body = &after[after.find('>')? + 1..];
    Some(&body[..body.find(&format!("</{tag}>")).unwrap_or(body.len())])
}

fn find_tag<'a>(xml: &'a str, name: &str) -> Option<&'a str> {
    let start = xml.find(&format!("<{name} "))?;
    Some(&xml[start..=start + xml[start..].find('>')?])
}

fn extract_attr<'a>(tag: &'a str, attr: &str) -> Option<&'a str> {
    let needle = format!("{attr}=\"");
    let start = tag.find(&needle)? + needle.len();
    Some(&tag[start..start + tag[start..].find('"')?])
}

fn parse_attr<T: std::str::FromStr>(tag: &str, attr: &str) -> Option<T> {
    extract_attr(tag, attr)?.parse().ok()
}

fn decode_base64_urlsafe(input: &str) -> Result<Vec<u8>, String> {
    let mut vals = Vec::with_capacity(input.len());
    for b in input.bytes() {
        let v = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'-' | b'+' => 62,
            b'_' | b'/' => 63,
            b'=' | b'\r' | b'\n' | b' ' | b'\t' => continue,
            _ => return Err("invalid base64 character in build code".into()),
        };
        vals.push(v);
    }
    let mut out = Vec::with_capacity(vals.len() * 3 / 4);
    let (chunks, rem) = vals.as_chunks::<4>();
    for c in chunks {
        out.push((c[0] << 2) | (c[1] >> 4));
        out.push((c[1] << 4) | (c[2] >> 2));
        out.push((c[2] << 6) | c[3]);
    }
    match rem {
        [] => {}
        [a, b] => out.push((a << 2) | (b >> 4)),
        [a, b, c] => {
            out.push((a << 2) | (b >> 4));
            out.push((b << 4) | (c >> 2));
        }
        _ => return Err("truncated base64 tail in build code".into()),
    }
    Ok(out)
}
