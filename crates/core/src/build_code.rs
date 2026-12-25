//! Minimal, bounds-checked PoB Build Code decoder (URL-safe Base64 + zlib + lean XML).
//! Enforces pre-allocation compressed and decompressed caps; zero `quick-xml` or `base64` deps.

use std::collections::BTreeMap;
use std::io::Read;

use flate2::read::ZlibDecoder;
use serde::{Deserialize, Serialize};

use crate::calc::BuildSpec;
use crate::clipboard::{ClipboardDecoder, DecodeCandidate, LineDecode};
use crate::pack::GamePack;
use crate::types::{
    LocaleCode, Provenance, SlotKind, SourceDomain, SourceInstanceId, SourcePacket, StatOrigin,
};

pub const MAX_ENCODED_BYTES: usize = 512 * 1024;
pub const MAX_DECODED_BYTES: usize = 4 * 1024 * 1024;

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
    String::from_utf8(xml_bytes).map_err(|_| "build XML is not valid UTF-8".into())
}

/// Decodes a PoB URL-safe Base64 + zlib build code with strict size limits.
pub fn decode_build_code(code: &str) -> Result<DecodedBuildCode, String> {
    let xml = inflate_build_xml(code)?;
    parse_minimal_pob_xml(&xml)
}

/// Imports a PoB URL-safe Base64 + zlib build code into a live `BuildSpec` + `ImportSummary`.
pub fn import_build_code(
    code: &str,
    pack: Option<&GamePack>,
    decoder: Option<&ClipboardDecoder>,
) -> Result<ImportedBuild, String> {
    let xml = inflate_build_xml(code)?;
    let decoded = parse_minimal_pob_xml(&xml)?;
    let items_by_id = parse_items_by_id(&xml)?;
    let equipped_slots = parse_equipped_slots(&xml);
    let (main_skill, main_skill_id, main_skill_level, linked_supports) = parse_main_skill(&xml);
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
        base_life: 28.0 + f64::from(decoded.level) * 12.0,
        base_mana: 34.0 + f64::from(decoded.level) * 4.0,
        base_es: 0.0,
        weapons: Vec::new(),
        allocated_passives: decoded.passive_nodes.clone(),
        skill_level,
        linked_supports: resolved_supports,
        ..BuildSpec::default()
    };
    build.scenario.base_resistance_penalty = -60.0;
    build.scenario.apply_crit_average = true;
    let mut decoded_item_packets = 0usize;
    let mut unmatched_item_lines = 0usize;

    for (slot, item_id) in equipped_slots {
        let Some(raw_text) = items_by_id.get(&item_id) else {
            continue;
        };
        let (hdr_arm, hdr_eva, hdr_es) = extract_item_header_defences(raw_text);
        if let Some(p) = pack
            && let Some(base_name) = extract_item_base_name(raw_text)
            && let Some(base_rec) = p
                .base_items
                .iter()
                .find(|b| b.name.eq_ignore_ascii_case(base_name) || b.id == base_name)
        {
            // Apply local defence delta above base item props (from local quality & local mods already settled in PoB item header).
            if let Some(arm) = base_rec.armour {
                build.base_armour += (hdr_arm - f64::from(arm.armour)).max(0.0);
                build.base_evasion += (hdr_eva - f64::from(arm.evasion)).max(0.0);
                build.base_es += (hdr_es - f64::from(arm.energy_shield)).max(0.0);
            }
            build.equipped_bases.push((slot, base_rec.id.clone()));
        } else {
            build.base_armour += hdr_arm;
            build.base_evasion += hdr_eva;
            build.base_es += hdr_es;
        }

        let clean_mods = extract_pob_item_mod_lines(raw_text);
        if let Some(dec) = decoder
            && !clean_mods.is_empty()
            && let Ok(lines) = dec.decode_block(&clean_mods, LocaleCode::En, slot)
        {
            for line in lines {
                let maybe_cand: Option<DecodeCandidate> = match line {
                    LineDecode::Resolved(cand) => Some(cand),
                    LineDecode::Ambiguous { .. } | LineDecode::Unmatched { .. } => {
                        unmatched_item_lines += 1;
                        None
                    }
                };
                if let Some(cand) = maybe_cand {
                    decoded_item_packets += 1;
                    build.packets.push(SourcePacket {
                        instance_id: SourceInstanceId(format!(
                            "import_item_{item_id}_{decoded_item_packets}"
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
            }
        }
    }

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

fn map_pob_slot(name: &str) -> Option<SlotKind> {
    if name.starts_with("Weapon 1 Swap") || name.starts_with("Weapon 2 Swap") {
        return None;
    }
    match name {
        "Weapon 1" => Some(SlotKind::WeaponMain),
        "Weapon 2" => Some(SlotKind::WeaponOff),
        "Body Armour" | "Helmet" | "Gloves" | "Boots" => Some(SlotKind::Armour),
        "Shield" => Some(SlotKind::Shield),
        "Amulet" | "Ring 1" | "Ring 2" | "Belt" => Some(SlotKind::Jewellery),
        "Quiver" => Some(SlotKind::Quiver),
        s if s.starts_with("Flask") => Some(SlotKind::Flask),
        s if s.starts_with("Charm") => Some(SlotKind::Charm),
        s if s.starts_with("Jewel") => Some(SlotKind::Jewel),
        _ => None,
    }
}

fn parse_items_by_id(xml: &str) -> Result<BTreeMap<String, String>, String> {
    let mut map = BTreeMap::new();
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
        if let Some(id) = extract_attr(open_tag, "id")
            && !item_text.is_empty()
        {
            map.insert(id.to_owned(), item_text.to_owned());
        }
        rest = &body[end + 7..];
    }
    Ok(map)
}

fn parse_equipped_slots(xml: &str) -> Vec<(SlotKind, String)> {
    let Some(start) = xml.find("<ItemSet ") else {
        return Vec::new();
    };
    let section = &xml[start..];
    let end = section.find("</ItemSet>").unwrap_or(section.len());
    let body = &section[..end];
    let mut slots = Vec::new();
    let mut rest = body;
    while let Some(s) = rest.find("<Slot ") {
        let after = &rest[s..];
        let Some(gt) = after.find('>') else {
            break;
        };
        let tag = &after[..=gt];
        if let (Some(name), Some(item_id)) =
            (extract_attr(tag, "name"), extract_attr(tag, "itemId"))
            && item_id != "0"
            && !item_id.is_empty()
            && let Some(slot) = map_pob_slot(name)
        {
            slots.push((slot, item_id.to_owned()));
        }
        rest = &after[gt + 1..];
    }
    slots
}

/// Extracts locally-settled Armour / Evasion / Energy Shield from PoB item header lines
/// (e.g. `Armour: 1420`, `Evasion Rating: 850`, `Energy Shield: 310`).
fn extract_item_header_defences(raw_text: &str) -> (f64, f64, f64) {
    let mut armour = 0.0;
    let mut evasion = 0.0;
    let mut es = 0.0;
    for line in raw_text.lines().map(str::trim) {
        if line == "--------" {
            break;
        }
        let parse_val = |rest: &str| -> f64 {
            rest.split_whitespace()
                .next()
                .and_then(|tok| tok.trim_end_matches(" (augmented)").parse::<f64>().ok())
                .filter(|v| v.is_finite() && *v > 0.0)
                .unwrap_or(0.0)
        };
        if let Some(r) = line.strip_prefix("Armour:") {
            armour = parse_val(r.trim());
        } else if let Some(r) = line.strip_prefix("Evasion Rating:") {
            evasion = parse_val(r.trim());
        } else if let Some(r) = line.strip_prefix("Energy Shield:") {
            es = parse_val(r.trim());
        }
    }
    (armour, evasion, es)
}

/// Extracts only modifier lines from a PoB `<Item>` text block, skipping header/metadata
/// lines and stripping leading PoB `{crafted}` / `{fractured}` / `{rune}` / `{range:...}` tags.
fn extract_pob_item_mod_lines(raw_text: &str) -> String {
    let mut out = String::new();
    let mut seen_header_end = false;
    let mut non_header_seen = 0usize;

    for raw in raw_text.lines() {
        let mut line = raw.trim();
        if line.is_empty() || line == "--------" {
            if non_header_seen > 0 {
                seen_header_end = true;
            }
            continue;
        }
        // Skip PoB item metadata & header key-value lines.
        if line.starts_with("Rarity:")
            || line.starts_with("Unique ID:")
            || line.starts_with("Item Level:")
            || line.starts_with("Quality:")
            || line.starts_with("Sockets:")
            || line.starts_with("LevelReq:")
            || line.starts_with("Implicits:")
            || line.starts_with("Variant:")
            || line.starts_with("Selected Variant:")
            || line.starts_with("Has Alt Variant:")
            || line.starts_with("League:")
            || line.starts_with("Radius:")
            || line.starts_with("Limited to:")
            || line.starts_with("Armour:")
            || line.starts_with("Evasion Rating:")
            || line.starts_with("Energy Shield:")
            || line.starts_with("Ward:")
            || line.starts_with("Block Chance:")
            || line.starts_with("Physical Damage:")
            || line.starts_with("Elemental Damage:")
            || line.starts_with("Chaos Damage:")
            || line.starts_with("Critical Strike Chance:")
            || line.starts_with("Attacks per Second:")
            || line.starts_with("Weapon Range:")
            || line.starts_with("Crafted:")
            || line.starts_with("Prefix:")
            || line.starts_with("Suffix:")
            || line.starts_with("Rune:")
            || matches!(
                line,
                "Corrupted" | "Mirrored" | "Unidentified" | "Sanctified" | "Foil"
            )
        {
            if line.starts_with("Implicits:") {
                seen_header_end = true;
            }
            continue;
        }

        // Skip item name and base type lines at the top of the PoB block.
        if !seen_header_end {
            non_header_seen += 1;
            if non_header_seen <= 2 {
                continue;
            }
        }

        // Strip leading PoB tag prefixes such as `{crafted}`, `{fractured}`, `{rune}`, `{range:0.5}`.
        while line.starts_with('{') {
            if let Some(close) = line.find('}') {
                line = line[close + 1..].trim_start();
            } else {
                break;
            }
        }
        if line.is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(line);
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
        if line.starts_with("--------")
            || line.starts_with("Unique ID:")
            || line.starts_with("Item Level:")
            || line.starts_with("Quality:")
            || line.starts_with("Sockets:")
            || line.starts_with("LevelReq:")
            || line.starts_with("Implicits:")
            || line.starts_with("Variant:")
        {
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

fn parse_main_skill(xml: &str) -> (String, String, u16, Vec<String>) {
    let main_group_idx = find_tag(xml, "Build")
        .and_then(|t| extract_attr(t, "mainSocketGroup"))
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(1);
    let Some(skills_start) = xml.find("<Skills") else {
        return (String::new(), String::new(), 1, Vec::new());
    };
    let after = &xml[skills_start..];
    let end = after.find("</Skills>").unwrap_or(after.len());
    let skills_block = &after[..end];
    let active_set = find_tag(skills_block, "Skills")
        .and_then(|t| extract_attr(t, "activeSkillSet"))
        .unwrap_or("1");
    let body = extract_skill_set_body(skills_block, active_set).unwrap_or(skills_block);

    let mut skills: Vec<(bool, String, String, u16, Vec<String>)> = Vec::new();
    let mut rest = body;
    while let Some(s) = rest.find("<Skill ") {
        let skill_after = &rest[s..];
        let Some(gt) = skill_after.find('>') else {
            break;
        };
        let open_tag = &skill_after[..=gt];
        let enabled = extract_attr(open_tag, "enabled").unwrap_or("true") != "false";
        let skill_body_start = &skill_after[gt + 1..];
        let skill_end = skill_body_start
            .find("</Skill>")
            .unwrap_or(skill_body_start.len());
        let skill_body = &skill_body_start[..skill_end];

        let mut gem_name = String::new();
        let mut gem_skill_id = String::new();
        let mut gem_level = 1u16;
        let mut supports = Vec::new();
        let mut grest = skill_body;
        let mut gem_idx = 0usize;
        while let Some(gs) = grest.find("<Gem ") {
            let gafter = &grest[gs..];
            let Some(ggt) = gafter.find('>') else {
                break;
            };
            let gtag = &gafter[..=ggt];
            let gem_enabled = extract_attr(gtag, "enabled").unwrap_or("true") != "false";
            if gem_enabled {
                let sid = extract_attr(gtag, "skillId").unwrap_or("").to_owned();
                if gem_idx == 0 {
                    gem_name = extract_attr(gtag, "nameSpec").unwrap_or("").to_owned();
                    gem_skill_id = sid;
                    gem_level = extract_attr(gtag, "level")
                        .and_then(|v| v.parse::<u16>().ok())
                        .filter(|&l| l >= 1)
                        .unwrap_or(1);
                } else if !sid.is_empty() {
                    supports.push(sid);
                }
                gem_idx += 1;
            }
            grest = &gafter[ggt + 1..];
        }
        skills.push((enabled, gem_name, gem_skill_id, gem_level, supports));
        rest = &skill_body_start[skill_end..];
    }

    if let Some((true, name, sid, level, sups)) =
        main_group_idx.checked_sub(1).and_then(|i| skills.get(i))
        && (!name.is_empty() || !sid.is_empty())
    {
        return (name.clone(), sid.clone(), *level, sups.clone());
    }
    skills
        .into_iter()
        .find(|(enabled, name, sid, _, _)| *enabled && (!name.is_empty() || !sid.is_empty()))
        .map(|(_, name, sid, level, sups)| (name, sid, level, sups))
        .unwrap_or_else(|| (String::new(), String::new(), 1, Vec::new()))
}

fn extract_skill_set_body<'a>(skills_block: &'a str, active_set: &str) -> Option<&'a str> {
    let mut rest = skills_block;
    while let Some(s) = rest.find("<SkillSet ") {
        let after = &rest[s..];
        let gt = after.find('>')?;
        let open_tag = &after[..=gt];
        let body_start = &after[gt + 1..];
        let end = body_start.find("</SkillSet>").unwrap_or(body_start.len());
        if extract_attr(open_tag, "id") == Some(active_set) {
            return Some(&body_start[..end]);
        }
        rest = &body_start[end..];
    }
    None
}

fn parse_minimal_pob_xml(xml: &str) -> Result<DecodedBuildCode, String> {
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

    let passive_nodes =
        if let Some(list) = find_tag(xml, "Spec").and_then(|t| extract_attr(t, "nodes")) {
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

    let mut raw_items = Vec::new();
    let mut rest = xml;
    while let Some(start) = rest.find("<Item ") {
        let after_open = &rest[start..];
        let gt = after_open
            .find('>')
            .ok_or("unclosed <Item> opening tag in build XML")?;
        let body = &after_open[gt + 1..];
        let end = body
            .find("</Item>")
            .ok_or("missing </Item> closing tag in build XML")?;
        let item_text = body[..end].trim();
        if !item_text.is_empty() {
            raw_items.push(item_text.to_owned());
        }
        rest = &body[end + 7..];
    }

    Ok(DecodedBuildCode {
        level,
        class_name,
        ascendancy_name,
        passive_nodes,
        raw_items,
    })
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
