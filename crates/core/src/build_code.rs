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
    has_hdr_armour: bool,
    has_hdr_evasion: bool,
    has_hdr_es: bool,
}

/// Shared item header key table used by header extraction, base-name extraction, and mod filtering.
const ITEM_HEADER_PREFIXES: &[&str] = &[
    "Rarity:",
    "Unique ID:",
    "Item Level:",
    "Quality:",
    "Sockets:",
    "LevelReq:",
    "Implicits:",
    "Variant:",
    "Selected Variant:",
    "Has Alt Variant:",
    "League:",
    "Radius:",
    "Limited to:",
    "Armour:",
    "ArmourBasePercentile:",
    "Evasion:",
    "Evasion Rating:",
    "EvasionBasePercentile:",
    "Energy Shield:",
    "EnergyShieldBasePercentile:",
    "Ward:",
    "Runic Ward:",
    "Spirit:",
    "Block Chance:",
    "Charm Slots:",
    "Catalyst:",
    "CatalystQuality:",
    "Base Type Id:",
    "Physical Damage:",
    "Elemental Damage:",
    "Chaos Damage:",
    "Critical Strike Chance:",
    "Attacks per Second:",
    "Weapon Range:",
    "Crafted:",
    "Prefix:",
    "Suffix:",
    "Rune:",
];

fn is_item_header_line(line: &str) -> bool {
    ITEM_HEADER_PREFIXES.iter().any(|p| line.starts_with(p))
        || matches!(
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

/// Single-pass XML entity unescape for PoB2 apostrophes/ampersands only (never `<`, `>`, or `"`).
fn unescape_xml_entities(xml: String) -> Result<String, String> {
    if !xml.contains('&') {
        return Ok(xml);
    }
    let mut out = String::with_capacity(xml.len());
    let mut rest = xml.as_str();
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after = &rest[amp..];
        if let Some(tail) = after.strip_prefix("&apos;") {
            out.push('\'');
            rest = tail;
        } else if let Some(tail) = after.strip_prefix("&#39;") {
            out.push('\'');
            rest = tail;
        } else if let Some(tail) = after.strip_prefix("&amp;") {
            out.push('&');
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
    let (
        main_skill,
        main_skill_id,
        main_skill_level,
        linked_supports,
        active_buffs,
        effective_weapon_set,
    ) = parse_skills(&xml, pack);
    let (mut equipped_slots, ring_pair) = parse_equipped_slots(&xml, effective_weapon_set);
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
    let skill_level = pack.and_then(|p| {
        if !main_skill_id.is_empty()
            && p.skill_levels
                .iter()
                .any(|sl| sl.effect_id == main_skill_id)
        {
            return Some((main_skill_id, main_skill_level));
        }
        None
    });
    let resolved_supports = if let Some(p) = pack {
        linked_supports
            .into_iter()
            .filter(|id| {
                p.skill_sets
                    .iter()
                    .any(|s| s.effect_id == *id && s.is_primary)
            })
            .collect()
    } else {
        Vec::new()
    };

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
        linked_supports: resolved_supports,
        active_buffs,
        ..BuildSpec::default()
    };
    build.scenario.base_resistance_penalty = config.resistance_penalty.unwrap_or(-60.0);
    build.scenario.apply_crit_average = true;
    for cond in config.conditions {
        build.scenario.conditions.insert(cond);
    }
    match effective_weapon_set {
        "1" => {
            build.scenario.conditions.insert(ConditionKey::WeaponSetOne);
        }
        "2" => {
            build.scenario.conditions.insert(ConditionKey::WeaponSetTwo);
        }
        _ => {}
    }
    // In PoE2 auras reserve Spirit rather than Mana, so unreserved mana is >= 90%
    // unless explicit Low Mana is configured.
    if !build.scenario.conditions.contains(&ConditionKey::OnLowMana) {
        build
            .scenario
            .conditions
            .insert(ConditionKey::Above90PctMana);
    }
    for (var, val) in config.vars {
        build.scenario.vars.insert(var, val);
    }
    for (i, exp) in config.enemy_exposures.into_iter().enumerate() {
        build.scenario.enemy_resists[i] += exp;
    }

    // Bind passive-tree attribute selections and variant overrides by node graph_id.
    let mut attr_map = BTreeMap::new();
    parse_attribute_overrides(&xml, &mut attr_map, &mut build.import_unsupported);
    build.passive_attribute_choices = attr_map.into_iter().collect();
    build.passive_variant_overrides = parse_variant_overrides(&xml);

    let mut sink = ItemDecodeSink {
        pack,
        decoder,
        main_skill_name: &main_skill,
        has_skill_level: build.skill_level.is_some(),
        decoded_item_packets: 0,
        unmatched_item_lines: 0,
    };

    // Decode equipped items in the active ItemSet.
    for (slot, item_id) in equipped_slots {
        let Some(&raw_text) = items_by_id.get(item_id.as_str()) else {
            continue;
        };
        let hdr = extract_item_header_info(raw_text);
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
            if hdr.has_hdr_armour || hdr.has_hdr_evasion || hdr.has_hdr_es || hdr.block > 0.0 {
                build.item_armour_overrides.push((
                    slot,
                    base_rec.id.clone(),
                    [
                        if hdr.has_hdr_armour { hdr.armour } else { 0.0 },
                        if hdr.has_hdr_evasion {
                            hdr.evasion
                        } else {
                            0.0
                        },
                        if hdr.has_hdr_es { hdr.es } else { 0.0 },
                        hdr.block,
                    ],
                ));
            }
            if slot == SlotKind::WeaponOff {
                let bid = base_rec.id.as_str();
                if bid.contains("/Quivers/") {
                    decode_slot = SlotKind::Quiver;
                } else if bid.contains("/Shields/") {
                    decode_slot = SlotKind::Shield;
                } else if bid.contains("/Foci/") || bid.contains("/Focii/") {
                    decode_slot = SlotKind::Armour;
                } else if bid.contains("/Sceptres/") {
                    decode_slot = SlotKind::Jewellery;
                }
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
            extract_pob_item_mod_lines(raw_text, &hdr, config.enable_bonded_mods);
        if let Some(p) = pack {
            for gid in resolve_anoint_graph_ids(anoints, p) {
                if !build.allocated_passives.contains(&gid) {
                    build.allocated_passives.push(gid);
                }
            }
        }
        sink.decode_item(&clean_mods, decode_slot, &item_id, &hdr, &mut build.packets)?;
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
            extract_pob_item_mod_lines(raw_text, &hdr, config.enable_bonded_mods);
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
        let block = config.quest_lines.join("\n");
        let lines = dec.decode_block(&block, LocaleCode::En, SlotKind::Jewellery)?;
        for (qi, line) in lines.into_iter().enumerate() {
            match line {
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
                }
                LineDecode::Ambiguous { raw_line, .. } => {
                    sink.unmatched_item_lines += 1;
                    build.import_unsupported.push(UnsupportedEntry {
                        instance_id: SourceInstanceId(format!("config_quest_{qi}")),
                        stat_id: raw_line,
                        value: 0.0,
                        reason: "ambiguous_quest_reward".into(),
                    });
                }
                LineDecode::Unmatched { raw_line } => {
                    sink.unmatched_item_lines += 1;
                    build.import_unsupported.push(UnsupportedEntry {
                        instance_id: SourceInstanceId(format!("config_quest_{qi}")),
                        stat_id: raw_line,
                        value: 0.0,
                        reason: "unmatched_quest_reward".into(),
                    });
                }
            }
        }
    }

    let decoded_item_packets = sink.decoded_item_packets;
    let unmatched_item_lines = sink.unmatched_item_lines;
    let summary = ImportSummary {
        level: decoded.level,
        class_name: decoded.class_name,
        ascendancy_name: decoded.ascendancy_name,
        main_skill,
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

impl ItemDecodeSink<'_> {
    fn push_authored_item_pkt(
        &mut self,
        tag: (&str, &str),
        slot: SlotKind,
        entity_id: String,
        raw_text: Option<String>,
        slots: Vec<StatSlot>,
        out_packets: &mut Vec<SourcePacket>,
    ) {
        self.decoded_item_packets += 1;
        out_packets.push(SourcePacket {
            instance_id: SourceInstanceId(format!(
                "{}_{}_{}",
                tag.0, tag.1, self.decoded_item_packets
            )),
            domain: SourceDomain::Item {
                slot,
                is_local_section: false,
            },
            slots,
            provenance: Provenance {
                entity_id,
                raw_text,
                origin: StatOrigin::Authored,
            },
        });
    }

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
        let filtered_mods;
        let mods_for_decoder = if let Some(pack) = self.pack {
            let mut legacy_effect_pct = 0.0_f64;
            let mut matched_legacies: Vec<&[(String, i32)]> = Vec::new();
            let mut unique_legacies: BTreeSet<&str> = BTreeSet::new();
            let mut remaining: Vec<&str> = Vec::new();

            for line in clean_mods.lines() {
                let trimmed = line.trim();
                if let Some(pct_str) =
                    trimmed
                        .strip_prefix("All Mage's Legacies have ")
                        .and_then(|s| {
                            s.strip_suffix(
                                "% increased effect per duplicate Mage's Legacy you have",
                            )
                        })
                    && let Ok(pct) = pct_str.parse::<f64>()
                    && pct.is_finite()
                {
                    legacy_effect_pct = pct;
                    continue;
                }
                if trimmed.starts_with("Legacy of ")
                    && let Ok(idx) = pack
                        .named_grants
                        .binary_search_by(|(k, _)| k.as_str().cmp(trimmed))
                {
                    matched_legacies.push(&pack.named_grants[idx].1);
                    unique_legacies.insert(trimmed);
                    continue;
                }
                if let Some(rest) = trimmed.strip_prefix("Grants ")
                    && let Ok(idx) = pack
                        .named_grants
                        .binary_search_by(|(k, _)| k.as_str().cmp(rest))
                {
                    let stats = &pack.named_grants[idx].1;
                    if !stats.is_empty() {
                        let slots = stats
                            .iter()
                            .map(|(sid, v)| StatSlot {
                                stat_id: sid.clone(),
                                value: f64::from(*v),
                                is_local: false,
                            })
                            .collect();
                        self.push_authored_item_pkt(
                            ("import_named_grant", item_id),
                            slot,
                            rest.to_owned(),
                            Some(trimmed.to_owned()),
                            slots,
                            out_packets,
                        );
                    }
                    continue;
                }
                if self.has_skill_level
                    && !self.main_skill_name.is_empty()
                    && let Some((num_str, skill_rest)) = trimmed
                        .strip_prefix('+')
                        .and_then(|s| s.split_once(" to Level of all "))
                    && let Some(target) = skill_rest.strip_suffix(" Skills")
                    && target.eq_ignore_ascii_case(self.main_skill_name)
                    && let Ok(n) = num_str.parse::<u8>()
                    && (1..=10).contains(&n)
                {
                    self.push_authored_item_pkt(
                        ("import_prism", item_id),
                        slot,
                        target.to_owned(),
                        Some(trimmed.to_owned()),
                        vec![StatSlot {
                            stat_id: "all_skill_gem_level_+".into(),
                            value: f64::from(n),
                            is_local: false,
                        }],
                        out_packets,
                    );
                    continue;
                }
                remaining.push(line);
            }

            if !matched_legacies.is_empty() {
                let dup_count = matched_legacies.len() - unique_legacies.len();
                let mult = (1.0 + (dup_count as f64) * legacy_effect_pct / 100.0).max(0.0);
                let slots: Vec<StatSlot> = matched_legacies
                    .iter()
                    .flat_map(|stats| stats.iter())
                    .map(|(sid, v)| {
                        let scaled = f64::from(*v) * mult;
                        let value = if scaled == 0.0 {
                            0.0
                        } else {
                            (scaled + scaled.signum() * 1e-9).trunc()
                        };
                        StatSlot {
                            stat_id: sid.clone(),
                            value,
                            is_local: false,
                        }
                    })
                    .collect();
                if !slots.is_empty() {
                    self.push_authored_item_pkt(
                        ("import_named_legacy", item_id),
                        slot,
                        format!("item:{item_id}"),
                        None,
                        slots,
                        out_packets,
                    );
                }
            }
            filtered_mods = remaining.join("\n");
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
        let lines = dec.decode_block(mods_for_decoder, LocaleCode::En, slot)?;
        for line in lines {
            let mut cand = match line {
                LineDecode::Resolved(cand) => cand,
                LineDecode::Ambiguous { .. } | LineDecode::Unmatched { .. } => {
                    self.unmatched_item_lines += 1;
                    continue;
                }
            };
            if matches!(
                slot,
                SlotKind::Armour | SlotKind::Shield | SlotKind::WeaponOff
            ) && (hdr.has_hdr_armour || hdr.has_hdr_evasion || hdr.has_hdr_es)
            {
                cand.slots
                    .retain(|s| !is_redundant_local_armour_stat(&s.stat_id, hdr));
                if cand.slots.is_empty() {
                    continue;
                }
            }
            self.decoded_item_packets += 1;
            out_packets.push(SourcePacket {
                instance_id: SourceInstanceId(format!(
                    "import_item_{item_id}_{}",
                    self.decoded_item_packets
                )),
                domain: SourceDomain::Clipboard {
                    locale: LocaleCode::En,
                    slot,
                },
                slots: cand.slots,
                provenance: Provenance {
                    entity_id: format!("item_{item_id}"),
                    raw_text: Some(cand.template),
                    origin: StatOrigin::Authored,
                },
            });
        }
        Ok(())
    }
}

fn is_redundant_local_armour_stat(stat_id: &str, hdr: &ItemHeaderInfo) -> bool {
    if !stat_id.starts_with("local_") {
        return false;
    }
    let arm_stat = stat_id.contains("physical_damage_reduction_rating")
        || stat_id.starts_with("local_base_armour")
        || stat_id.contains("armour_and_")
        || stat_id.contains("armour_evasion_");
    let eva_stat = stat_id.contains("evasion_rating")
        || stat_id.starts_with("local_base_evasion")
        || stat_id.contains("evasion_and_")
        || stat_id.contains("armour_and_evasion")
        || stat_id.contains("armour_evasion_");
    let es_stat = stat_id.contains("local_energy_shield") || stat_id.contains("_and_energy_shield");
    (hdr.has_hdr_armour && arm_stat)
        || (hdr.has_hdr_evasion && eva_stat)
        || (hdr.has_hdr_es && es_stat)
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
    let items_tag = find_tag(xml, "Items");
    let active_set = items_tag
        .and_then(|t| extract_attr(t, "activeItemSet"))
        .unwrap_or("1");

    let Some(body) = extract_block_by_id(xml, "ItemSet", active_set) else {
        return (Vec::new(), None);
    };

    let mut raw_slots: Vec<(&str, String)> = Vec::new();
    let mut r1 = None;
    let mut r2 = None;
    for tag in iter_open_tags(body, "<Slot ") {
        if let (Some(name), Some(item_id)) =
            (extract_attr(tag, "name"), extract_attr(tag, "itemId"))
            && item_id != "0"
            && !item_id.is_empty()
        {
            if name == "Ring 1" {
                r1 = Some(item_id.to_owned());
            } else if name == "Ring 2" {
                r2 = Some(item_id.to_owned());
            }
            raw_slots.push((name, item_id.to_owned()));
        }
    }
    // Only inherit Weapon 1 from set 1 when weaponSet="2" has neither Weapon 1 Swap nor Weapon 2 Swap
    // (indicating a single locked weapon setup); never leak set 1's off-hand into an occupied set 2.
    let has_any_swap = raw_slots
        .iter()
        .any(|(n, _)| *n == "Weapon 1 Swap" || *n == "Weapon 2 Swap");
    let eff_ws = if weapon_set == "2" && !has_any_swap {
        "1"
    } else {
        weapon_set
    };
    let mut slots = Vec::with_capacity(raw_slots.len());
    for (name, item_id) in raw_slots {
        if let Some(slot) = map_pob_slot(name, eff_ws) {
            slots.push((slot, item_id));
        }
    }
    let ring_pair = r1.zip(r2);
    (slots, ring_pair)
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
    let Some(gt) = after.find('>') else {
        return;
    };
    let tag = &after[..=gt];
    let insert_choice = |gid: u32,
                         label: &str,
                         out: &mut BTreeMap<u32, String>,
                         unsupported: &mut Vec<UnsupportedEntry>| {
        if let Some(prev) = out.insert(gid, label.to_owned())
            && prev != label
        {
            unsupported.push(UnsupportedEntry {
                instance_id: SourceInstanceId(format!("attr_override:{gid}")),
                stat_id: format!("passive_attribute_override:{gid}"),
                value: f64::from(gid),
                reason: "conflicting_attribute_override".into(),
            });
        }
    };
    for (attr, label) in [
        ("strNodes", "str"),
        ("dexNodes", "dex"),
        ("intNodes", "int"),
    ] {
        let Some(list) = extract_attr(tag, attr) else {
            continue;
        };
        for tok in list.split(',').map(str::trim).filter(|s| !s.is_empty()) {
            let Ok(gid) = tok.parse::<u32>() else {
                unsupported.push(UnsupportedEntry {
                    instance_id: SourceInstanceId("tree_attribute_overrides".into()),
                    stat_id: format!("attribute_override:{tok}"),
                    value: 0.0,
                    reason: "invalid_attribute_override_node".into(),
                });
                continue;
            };
            insert_choice(gid, label, out, unsupported);
        }
    }
    if !tag.ends_with("/>") {
        let body_start = &after[gt + 1..];
        let body_end = body_start
            .find("</AttributeOverride>")
            .unwrap_or(body_start.len());
        for otag in iter_open_tags(&body_start[..body_end], "<other ") {
            if let (Some(dn), Some(id_str)) = (extract_attr(otag, "dn"), extract_attr(otag, "id")) {
                let label = match dn {
                    "Defences" => "defences",
                    "Damage" => "damage",
                    "Cost Efficiency" => "cost_efficiency",
                    _ => {
                        unsupported.push(UnsupportedEntry {
                            instance_id: SourceInstanceId("tree_attribute_overrides".into()),
                            stat_id: format!("attribute_override:{dn}"),
                            value: 0.0,
                            reason: "unknown_attribute_override_choice".into(),
                        });
                        continue;
                    }
                };
                if let Ok(gid) = id_str.parse::<u32>() {
                    insert_choice(gid, label, out, unsupported);
                } else {
                    unsupported.push(UnsupportedEntry {
                        instance_id: SourceInstanceId("tree_attribute_overrides".into()),
                        stat_id: format!("attribute_override:{id_str}"),
                        value: 0.0,
                        reason: "invalid_attribute_override_node".into(),
                    });
                }
            }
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

    let mut enemy_ailments_seen = std::collections::BTreeSet::new();
    let mut crit_weakness_on = false;
    let mut crit_weakness_stacks: Option<f64> = None;
    for tag in iter_open_tags(body, "<Input ") {
        let Some(name) = extract_attr(tag, "name") else {
            continue;
        };
        let is_true = extract_attr(tag, "boolean") == Some("true");
        let num = extract_attr(tag, "number")
            .and_then(|v| v.parse::<f64>().ok())
            .filter(|v| v.is_finite());
        match name {
            "resistancePenalty" => cfg.resistance_penalty = num.or(cfg.resistance_penalty),
            "enableBondedMods" => cfg.enable_bonded_mods = is_true,
            "conditionCritRecently" if is_true => cfg.conditions.push(ConditionKey::CritRecently),
            "conditionBeenHitRecently" if is_true => {
                cfg.conditions.push(ConditionKey::BeenHitRecently)
            }
            "conditionMoving" if is_true => cfg.conditions.push(ConditionKey::WhileMoving),
            "conditionLowLife" if is_true => cfg.conditions.push(ConditionKey::OnLowLife),
            "conditionFullLife" if is_true => cfg.conditions.push(ConditionKey::OnFullLife),
            "bannerPlanted" if is_true => cfg.conditions.push(ConditionKey::BannerPlanted),
            "buffArcaneSurge" if is_true => cfg.conditions.push(ConditionKey::ArcaneSurge),
            "conditionUsedWarcryRecently" if is_true => {
                cfg.conditions.push(ConditionKey::UsedWarcryRecently)
            }
            "conditionEnemyDazed" if is_true => cfg.conditions.push(ConditionKey::EnemyDazed),
            "multiplierNearbyRareOrUniqueEnemies" => {
                if num.is_some_and(|v| v >= 1.0) {
                    cfg.conditions.push(ConditionKey::EnemyRareOrUnique);
                }
            }
            "bannerValour" => {
                if let Some(v) = num {
                    cfg.vars.push((ScenarioVar::BannerValour, v));
                }
            }
            "multiplierWitheredStackCount" => {
                if let Some(v) = num {
                    cfg.vars.push((ScenarioVar::WitheredStacks, v));
                }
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
            "scavengedPlatingStacks" => {
                if let Some(v) = num {
                    cfg.vars.push((ScenarioVar::ScavengedPlatingStacks, v));
                }
            }
            "configResonanceCount" => {
                if let Some(v) = num {
                    cfg.vars.push((ScenarioVar::TrinityResonance, v));
                }
            }
            "conditionEnemyFireExposure" if is_true => cfg.enemy_exposures[1] = -20.0,
            "conditionEnemyColdExposure" if is_true => cfg.enemy_exposures[2] = -20.0,
            "conditionEnemyLightningExposure" if is_true => cfg.enemy_exposures[3] = -20.0,
            "multiplierRage" => {
                if let Some(v) = num {
                    cfg.vars.push((ScenarioVar::Rage, v));
                }
            }
            "windDancerStacks" => {
                if let Some(v) = num {
                    cfg.vars.push((ScenarioVar::WindDancerStacks, v));
                }
            }
            "usePowerCharges" if is_true => cfg.vars.push((ScenarioVar::PowerCharges, 3.0)),
            "useFrenzyCharges" if is_true => cfg.vars.push((ScenarioVar::FrenzyCharges, 3.0)),
            "useEnduranceCharges" if is_true => cfg.vars.push((ScenarioVar::EnduranceCharges, 3.0)),
            _ if name.starts_with("quest") => {
                if let Some(val) = extract_attr(tag, "string") {
                    for part in val.split("  ") {
                        let p = part.trim();
                        if !p.is_empty() && !p.eq_ignore_ascii_case("none") {
                            cfg.quest_lines.push(p.to_owned());
                        }
                    }
                }
            }
            _ => {}
        }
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

/// Extracts settled header fields (`Armour:`, `Evasion:` / `Evasion Rating:`, `Energy Shield:`,
/// `Block Chance:`, `Quality:`, `Selected Variant:`, and non-`None` `Rune:` count).
fn extract_item_header_info(raw_text: &str) -> ItemHeaderInfo {
    let mut info = ItemHeaderInfo::default();
    for line in raw_text.lines().map(str::trim) {
        if line == "--------" || line.starts_with("Implicits:") {
            break;
        }
        let parse_val = |rest: &str| -> f64 {
            rest.split_whitespace()
                .next()
                .and_then(|tok| {
                    tok.trim_start_matches('+')
                        .trim_end_matches('%')
                        .parse::<f64>()
                        .ok()
                })
                .filter(|v| v.is_finite() && *v > 0.0)
                .unwrap_or(0.0)
        };
        if let Some(r) = line.strip_prefix("Armour:") {
            info.armour = parse_val(r.trim());
            info.has_hdr_armour = info.armour > 0.0;
        } else if let Some(r) = line
            .strip_prefix("Evasion Rating:")
            .or_else(|| line.strip_prefix("Evasion:"))
        {
            info.evasion = parse_val(r.trim());
            info.has_hdr_evasion = info.evasion > 0.0;
        } else if let Some(r) = line.strip_prefix("Energy Shield:") {
            info.es = parse_val(r.trim());
            info.has_hdr_es = info.es > 0.0;
        } else if let Some(r) = line.strip_prefix("Block Chance:") {
            info.block = parse_val(r.trim());
        } else if let Some(r) = line.strip_prefix("Quality:") {
            info.quality = parse_val(r.trim());
        } else if let Some(r) = line.strip_prefix("Catalyst:") {
            info.catalyst = r.trim().to_ascii_lowercase();
        } else if let Some(r) = line.strip_prefix("CatalystQuality:") {
            info.catalyst_quality = parse_val(r.trim());
        } else if let Some(r) = line.strip_prefix("Selected Variant:") {
            info.selected_variant = r.trim().parse::<u32>().ok();
        } else if let Some(r) = line.strip_prefix("Rune:") {
            let rune = r.trim();
            if !rune.is_empty() && !rune.eq_ignore_ascii_case("None") {
                info.filled_sockets += 1;
            }
        }
    }
    info
}

/// Linear-time O(N) PoB numeric range expansion `(min-max)` using `{range:R}`.
fn expand_pob_ranges(line: &str, range: f64) -> String {
    if !line.contains('(') || line.len() > MAX_MOD_LINE_BYTES {
        return line.to_owned();
    }
    let bytes = line.as_bytes();
    let mut out = String::with_capacity(line.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'(' {
            let Some(close_rel) = line[i + 1..].find(')') else {
                // No closing parenthesis left in the line: copy remainder in O(N) and stop.
                out.push_str(&line[i..]);
                break;
            };
            let inner = &line[i + 1..i + 1 + close_rel];
            if let Some(val_str) = eval_range_token(inner, range) {
                out.push_str(&val_str);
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

fn format_scaled_num(v: f64, is_float: bool) -> String {
    if is_float {
        let s = format!("{:.2}", (v * 100.0).round() / 100.0);
        s.trim_end_matches('0').trim_end_matches('.').to_owned()
    } else {
        format!("{}", v.round() as i64)
    }
}

fn eval_range_token(inner: &str, range: f64) -> Option<String> {
    let search_start = usize::from(inner.starts_with('-'));
    let dash = inner[search_start..].find('-')? + search_start;
    let a_str = inner[..dash].trim();
    let b_str = inner[dash + 1..].trim();
    let a = a_str.parse::<f64>().ok()?;
    let b = b_str.parse::<f64>().ok()?;
    let v = a + range.clamp(0.0, 1.0) * (b - a);
    Some(format_scaled_num(
        v,
        a_str.contains('.') || b_str.contains('.'),
    ))
}

/// Scales the leading numeric value in a `... per Socket filled` modifier by `filled_sockets`.
fn expand_per_socket_filled(line: &str, filled_sockets: usize) -> Option<String> {
    let prefix = line.strip_suffix(" per Socket filled")?.trim_end();
    if filled_sockets == 0 {
        return Some(String::new());
    }
    let scale = filled_sockets as f64;
    let mut out = String::with_capacity(prefix.len());
    let mut chars = prefix.chars().peekable();
    let mut scaled_first = false;
    while let Some(c) = chars.next() {
        if !scaled_first
            && (c.is_ascii_digit()
                || ((c == '+' || c == '-') && chars.peek().is_some_and(char::is_ascii_digit)))
        {
            let sign = if c == '+' {
                "+"
            } else if c == '-' {
                "-"
            } else {
                ""
            };
            let mut num = String::new();
            if c.is_ascii_digit() {
                num.push(c);
            }
            while let Some(&nc) = chars.peek() {
                if nc.is_ascii_digit() || nc == '.' {
                    num.push(nc);
                    chars.next();
                } else {
                    break;
                }
            }
            if let Ok(v) = num.parse::<f64>() {
                out.push_str(sign);
                out.push_str(&format_scaled_num(v * scale, num.contains('.')));
                scaled_first = true;
                continue;
            }
        }
        out.push(c);
    }
    Some(out)
}

/// Extracts modifier lines and variant/Bonded-filtered `Allocates <Notable>` anoints in one pass.
fn extract_pob_item_mod_lines(
    raw_text: &str,
    hdr: &ItemHeaderInfo,
    enable_bonded_mods: bool,
) -> (String, Vec<String>) {
    let mut out = String::new();
    let mut anoints = Vec::new();
    let mut seen_header_end = false;
    let mut non_header_seen = 0usize;

    let mut logical_lines: Vec<String> = Vec::new();
    let mut can_join_prev = false;
    for raw in raw_text.lines() {
        let line = raw.trim();
        if line.is_empty() || line == "--------" {
            if non_header_seen > 0 {
                seen_header_end = true;
            }
            can_join_prev = false;
            continue;
        }
        if is_item_header_line(line) {
            if line.starts_with("Implicits:") {
                seen_header_end = true;
            }
            can_join_prev = false;
            continue;
        }
        if !seen_header_end {
            non_header_seen += 1;
            if non_header_seen <= 2 {
                continue;
            }
        }
        let mut stripped = line;
        while stripped.starts_with('{') {
            if let Some(close) = stripped.find('}') {
                stripped = stripped[close + 1..].trim_start();
            } else {
                break;
            }
        }
        let is_cont = can_join_prev
            && (stripped
                .as_bytes()
                .first()
                .is_some_and(u8::is_ascii_lowercase)
                || logical_lines.last().is_some_and(|p| {
                    p.ends_with(" per") || p.ends_with(" of") || p.ends_with(" among")
                }));
        if is_cont && let Some(prev) = logical_lines.last_mut() {
            prev.push(' ');
            prev.push_str(stripped);
        } else {
            logical_lines.push(line.to_owned());
        }
        can_join_prev = true;
    }

    for logical in &logical_lines {
        let mut line = logical.as_str();
        let mut range = 0.5_f64;
        let mut variant_allowed = true;
        let mut unscalable = false;
        let mut tags_str = "";
        while line.starts_with('{') {
            if let Some(close) = line.find('}') {
                let tag = &line[1..close];
                if tag == "unscalable" {
                    unscalable = true;
                } else if let Some(rstr) = tag.strip_prefix("range:")
                    && let Ok(rv) = rstr.trim().parse::<f64>()
                    && rv.is_finite()
                {
                    range = rv;
                } else if let Some(vstr) = tag.strip_prefix("variant:")
                    && let Some(sel) = hdr.selected_variant
                {
                    variant_allowed = vstr
                        .split(',')
                        .filter_map(|t| t.trim().parse::<u32>().ok())
                        .any(|v| v == sel);
                } else if let Some(tstr) = tag.strip_prefix("tags:") {
                    tags_str = tstr;
                }
                line = line[close + 1..].trim_start();
            } else {
                break;
            }
        }
        if !variant_allowed || line.is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix("Bonded:") {
            if !enable_bonded_mods {
                continue;
            }
            line = rest.trim_start();
        }
        if let Some(target) = line.strip_prefix("Allocates ") {
            let trimmed = target.trim();
            if !trimmed.is_empty() {
                anoints.push(trimmed.to_owned());
            }
            continue;
        }
        let expanded = expand_pob_ranges(line, range);
        let scaled = if !unscalable
            && hdr.catalyst_quality > 0.0
            && catalyst_matches_tags(&hdr.catalyst, tags_str)
        {
            scale_line_numbers(&expanded, hdr.catalyst_quality)
        } else {
            expanded
        };
        let final_line = match expand_per_socket_filled(&scaled, hdr.filled_sockets) {
            Some(s) => s,
            None => scaled,
        };
        if final_line.is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(&final_line);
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

fn scale_line_numbers(line: &str, catalyst_quality: f64) -> String {
    let mut out = String::with_capacity(line.len());
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if c.is_ascii_digit() {
            let mut num = String::from(c);
            while let Some(&nc) = chars.peek() {
                if nc.is_ascii_digit() || nc == '.' {
                    num.push(nc);
                    chars.next();
                } else {
                    break;
                }
            }
            if let Ok(v) = num.parse::<f64>() {
                // Avoid IEEE-754 downward drift like `100.0 * 1.15 = 114.99999999999999 -> 114`.
                let prod = (v * (100.0 + catalyst_quality) / 100.0 + 1e-9).floor();
                out.push_str(&format_scaled_num(prod, false));
                continue;
            }
            out.push_str(&num);
        } else {
            out.push(c);
        }
    }
    out
}

fn extract_item_base_name(raw_text: &str) -> Option<&str> {
    let mut lines = raw_text.lines().map(str::trim).filter(|l| !l.is_empty());
    let first = lines.next()?;
    let mut non_header: Vec<&str> = Vec::new();
    if !first.starts_with("Rarity:") {
        non_header.push(first);
    }
    for line in lines {
        if line.starts_with("--------") || is_item_header_line(line) {
            break;
        }
        non_header.push(line);
        if non_header.len() >= 2 {
            break;
        }
    }
    match non_header.as_slice() {
        [] => None,
        [only] => Some(only),
        [_, base, ..] => Some(base),
    }
}

type ParsedSkills = (
    String,
    String,
    u16,
    Vec<String>,
    Vec<(String, u16)>,
    &'static str,
);

struct ParsedSkillGroup {
    enabled: bool,
    set1: bool,
    set2: bool,
    set3: bool,
    chosen_name: String,
    chosen_sid: String,
    chosen_level: u16,
    supports: Vec<String>,
    active_gems: Vec<(String, String, u16)>,
}

impl ParsedSkillGroup {
    fn enabled_in_set(&self, weapon_set: &str) -> bool {
        match weapon_set {
            "2" => self.set2,
            "3" => self.set3,
            _ => self.set1,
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
        return (
            String::new(),
            String::new(),
            1,
            Vec::new(),
            Vec::new(),
            raw_weapon_set,
        );
    };
    let active_set = find_tag(xml, "Skills")
        .and_then(|t| extract_attr(t, "activeSkillSet"))
        .unwrap_or("1");
    let body = extract_block_by_id(skills_block, "SkillSet", active_set).unwrap_or(skills_block);

    let is_support_gem = |sid: &str| -> bool {
        if sid.is_empty() {
            return false;
        }
        if let Some(p) = pack
            && let Some(ss) = p
                .skill_sets
                .iter()
                .find(|s| s.effect_id == sid && s.is_primary)
        {
            return ss.is_support;
        }
        sid.starts_with("Support") || sid.contains("SupportPlayer")
    };

    let mut skills: Vec<ParsedSkillGroup> = Vec::new();
    let mut rest = body;
    while let Some(s) = rest.find("<Skill ") {
        let skill_after = &rest[s..];
        let Some(gt) = skill_after.find('>') else {
            break;
        };
        let open_tag = &skill_after[..=gt];
        let enabled = extract_attr(open_tag, "enabled").unwrap_or("true") != "false";
        let set1 = extract_attr(open_tag, "set1").unwrap_or("true") != "false";
        let set2 = extract_attr(open_tag, "set2").unwrap_or("true") != "false";
        let set3 = extract_attr(open_tag, "set3").map_or(set1 && set2, |v| v != "false");
        let main_active_idx = extract_attr(open_tag, "mainActiveSkill")
            .and_then(|v| v.parse::<usize>().ok())
            .filter(|&v| v >= 1)
            .unwrap_or(1);
        let skill_body_start = &skill_after[gt + 1..];
        let skill_end = skill_body_start
            .find("</Skill>")
            .unwrap_or(skill_body_start.len());
        let skill_body = &skill_body_start[..skill_end];

        let mut active_gems: Vec<(String, String, u16)> = Vec::new();
        let mut supports = Vec::new();
        for gtag in iter_open_tags(skill_body, "<Gem ") {
            if extract_attr(gtag, "enabled").unwrap_or("true") == "false" {
                continue;
            }
            let sid = extract_attr(gtag, "skillId").unwrap_or("").to_owned();
            let name = extract_attr(gtag, "nameSpec").unwrap_or("").to_owned();
            let base_lvl = extract_attr(gtag, "level")
                .and_then(|v| v.parse::<u16>().ok())
                .filter(|&l| l >= 1)
                .unwrap_or(1);
            let corrupt_lvl = extract_attr(gtag, "corruptLevel")
                .and_then(|v| v.parse::<i32>().ok())
                .unwrap_or(0);
            let level = (i32::from(base_lvl).saturating_add(corrupt_lvl)).clamp(1, 40) as u16;
            if is_support_gem(&sid) {
                supports.push(sid);
            } else {
                active_gems.push((name, sid, level));
            }
        }

        // Honor explicit `mainActiveSkill` index first; only when it lands on a `Meta*` trigger
        // shell and another non-Meta active gem is socketed in the same group, pick the triggered gem.
        let indexed = active_gems
            .get(main_active_idx.saturating_sub(1))
            .or_else(|| active_gems.first())
            .cloned()
            .unwrap_or_else(|| (String::new(), String::new(), 1));
        let chosen = if indexed.1.starts_with("Meta")
            && let Some(triggered) = active_gems
                .iter()
                .find(|(_, sid, _)| !sid.starts_with("Meta") && !sid.is_empty())
        {
            triggered.clone()
        } else {
            indexed
        };
        skills.push(ParsedSkillGroup {
            enabled,
            set1,
            set2,
            set3,
            chosen_name: chosen.0,
            chosen_sid: chosen.1,
            chosen_level: chosen.2,
            supports,
            active_gems,
        });
        rest = &skill_body_start[skill_end..];
    }

    let chosen_idx = main_group_idx
        .checked_sub(1)
        .filter(|&i| {
            skills.get(i).is_some_and(|s| {
                s.enabled && (!s.chosen_name.is_empty() || !s.chosen_sid.is_empty())
            })
        })
        .or_else(|| {
            skills.iter().position(|s| {
                s.enabled
                    && s.enabled_in_set(raw_weapon_set)
                    && (!s.chosen_name.is_empty() || !s.chosen_sid.is_empty())
            })
        })
        .or_else(|| {
            skills
                .iter()
                .position(|s| s.enabled && (!s.chosen_name.is_empty() || !s.chosen_sid.is_empty()))
        });
    let effective_weapon_set: &'static str = match chosen_idx.and_then(|i| skills.get(i)) {
        Some(chosen) if !chosen.enabled_in_set(raw_weapon_set) => ["1", "2", "3"]
            .into_iter()
            .find(|&ws| chosen.enabled_in_set(ws))
            .unwrap_or(raw_weapon_set),
        _ => raw_weapon_set,
    };

    const KNOWN_ACTIVE_BUFFS: &[&str] = &[
        "WindDancerPlayer",
        "ScavengedPlatingPlayer",
        "ArchmagePlayer",
        "ChargeRegulationPlayer",
        "TrinityPlayer",
        "HeraldOfAshPlayer",
        "HeraldOfIcePlayer",
        "HeraldOfThunderPlayer",
        "ElementalWeaknessPlayer",
        "DespairPlayer",
        "FlammabilityPlayer",
        "ConductivityPlayer",
        "HypothermiaPlayer",
        "VulnerabilityPlayer",
        "PurityOfFirePlayer",
        "PurityOfIcePlayer",
        "PurityOfLightningPlayer",
        "DefianceBannerPlayer",
        "WarBannerPlayer",
        "DreadBannerPlayer",
    ];
    let map_buff_or_curse = |sid: &str| -> Option<&'static str> {
        match sid {
            "DefianceBannerReservationPlayer" => Some("DefianceBannerPlayer"),
            "WarBannerReservationPlayer" => Some("WarBannerPlayer"),
            "DreadBannerReservationPlayer" => Some("DreadBannerPlayer"),
            _ => KNOWN_ACTIVE_BUFFS.iter().copied().find(|&k| k == sid),
        }
    };
    let mut active_buffs: Vec<(String, u16)> = Vec::new();
    for (i, group) in skills.iter().enumerate() {
        if !group.enabled || !group.enabled_in_set(effective_weapon_set) {
            continue;
        }
        for (_, sid, lvl) in &group.active_gems {
            if Some(i) == chosen_idx && sid == &group.chosen_sid {
                continue;
            }
            if let Some(mapped) = map_buff_or_curse(sid) {
                active_buffs.push((mapped.to_owned(), *lvl));
            }
        }
    }
    if let Some(i) = chosen_idx {
        let s = &skills[i];
        return (
            s.chosen_name.clone(),
            s.chosen_sid.clone(),
            s.chosen_level,
            s.supports.clone(),
            active_buffs,
            effective_weapon_set,
        );
    }
    (
        String::new(),
        String::new(),
        1,
        Vec::new(),
        active_buffs,
        effective_weapon_set,
    )
}

/// Shared helper for `<SkillSet id="...">`, `<ItemSet id="...">`, and `<ConfigSet id="...">`.
fn extract_block_by_id<'a>(xml: &'a str, tag_name: &str, target_id: &str) -> Option<&'a str> {
    let open_needle = format!("<{tag_name} ");
    let close_needle = format!("</{tag_name}>");
    let mut first: Option<&'a str> = None;
    let mut rest = xml;
    while let Some(s) = rest.find(&open_needle) {
        let after = &rest[s..];
        let gt = after.find('>')?;
        let open_tag = &after[..=gt];
        let body_start = &after[gt + 1..];
        let end = body_start.find(&close_needle).unwrap_or(body_start.len());
        let body = &body_start[..end];
        if first.is_none() {
            first = Some(body);
        }
        if extract_attr(open_tag, "id") == Some(target_id) {
            return Some(body);
        }
        rest = &body_start[end..];
    }
    first
}

fn extract_active_spec_body(xml: &str) -> Option<&str> {
    let active_spec = find_tag(xml, "Tree")
        .and_then(|t| extract_attr(t, "activeSpec"))
        .and_then(|s| s.parse::<usize>().ok())
        .filter(|&v| v >= 1)
        .unwrap_or(1);
    let mut idx = 0usize;
    let mut first: Option<&str> = None;
    let mut rest = xml;
    while let Some(s) = rest.find("<Spec ") {
        idx += 1;
        let after = &rest[s..];
        let end = after.find("</Spec>").unwrap_or(after.len());
        let block = &after[..end];
        if first.is_none() {
            first = Some(block);
        }
        if idx == active_spec {
            return Some(block);
        }
        rest = &after[end..];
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
            .filter(|&l| (1..=100).contains(&l))
            .ok_or_else(|| format!("invalid build level `{s}`"))?,
    };
    let class_name = extract_attr(build_tag, "className")
        .unwrap_or("Unknown")
        .to_owned();
    let ascendancy_name = extract_attr(build_tag, "ascendClassName")
        .unwrap_or("")
        .to_owned();

    let passive_nodes = if let Some(spec) = extract_active_spec_body(xml)
        && let Some(spec_tag) = find_tag(spec, "Spec")
        && let Some(list) = extract_attr(spec_tag, "nodes")
    {
        let mut nodes = Vec::new();
        for tok in list.split(',').map(str::trim).filter(|s| !s.is_empty()) {
            let id = tok
                .parse::<u32>()
                .map_err(|_| format!("invalid passive node id `{tok}`"))?;
            nodes.push(id);
        }
        nodes
    } else {
        Vec::new()
    };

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
        class_name,
        ascendancy_name,
        passive_nodes,
        raw_items,
    })
}

fn iter_open_tags<'a>(xml: &'a str, open_prefix: &'a str) -> impl Iterator<Item = &'a str> {
    let mut rest = xml;
    std::iter::from_fn(move || {
        let s = rest.find(open_prefix)?;
        let after = &rest[s..];
        let gt = after.find('>')?;
        rest = &after[gt + 1..];
        Some(&after[..=gt])
    })
}

fn extract_tag_body<'a>(xml: &'a str, tag: &str) -> Option<&'a str> {
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    let after = &xml[xml.find(&open)?..];
    let gt = after.find('>')?;
    let body = &after[gt + 1..];
    Some(&body[..body.find(&close).unwrap_or(body.len())])
}

fn find_tag<'a>(xml: &'a str, name: &str) -> Option<&'a str> {
    let needle = format!("<{name} ");
    let start = xml.find(&needle)?;
    let end = xml[start..].find('>')? + start;
    Some(&xml[start..=end])
}

fn extract_attr<'a>(tag: &'a str, attr: &str) -> Option<&'a str> {
    let needle = format!("{attr}=\"");
    let start = tag.find(&needle)? + needle.len();
    let end = tag[start..].find('"')? + start;
    Some(&tag[start..end])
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
