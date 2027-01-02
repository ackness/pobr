//! Minimal, bounds-checked PoB Build Code decoder (URL-safe Base64 + zlib + lean XML).
//! Enforces pre-allocation compressed and decompressed caps; zero `quick-xml` or `base64` deps.

pub(crate) mod config;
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
use crate::resolve::jewels::{Colour, Colours};
use crate::resolve::{PktLog, UnsupLog, equipment};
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

enum ItemSource {
    Equipped(SlotKind),
    Squire(SlotKind),
    TreeJewel(u32),
}

#[derive(Debug, Default)]
struct ItemHeaderInfo {
    base_type: Option<String>,
    unique: Option<bool>,
    def: [f64; 4],
    ward: f64,
    spirit: Vec<f64>,
    quality: f64,
    corrupted: bool,
    crafted: bool,
    has_affix_mods: bool,
    catalyst: String,
    catalyst_quality: f64,
    selected_variant: Option<u32>,
    runes: Vec<String>,
    socket_class: Option<u16>,
    radius: String,
}

const ITEM_HEADER_KEYS: &str = concat!(
    "Rarity|Unique ID|Item Level|Quality|Sockets|LevelReq|Implicits|Variant|Selected Variant|",
    "Has Alt Variant|League|Radius|Limited to|Armour|ArmourBasePercentile|Evasion|",
    "Evasion Rating|EvasionBasePercentile|Energy Shield|EnergyShieldBasePercentile|Ward|",
    "Runic Ward|Spirit|Block Chance|Charm Slots|Catalyst|CatalystQuality|Base Type Id|",
    "Physical Damage|Elemental Damage|Chaos Damage|Critical Strike Chance|Attacks per Second|",
    "Weapon Range|Crafted|Prefix|Suffix|Rune"
);

pub(crate) fn is_granted_skill_line(line: &str) -> bool {
    line.split_once([':', '：']).is_some_and(|(k, _)| {
        let k = k.trim();
        k.eq_ignore_ascii_case("Grants Skill") || matches!(k, "获得技能" | "赋予技能" | "賦予技能")
    })
}

pub(crate) fn strip_bonded_prefix(line: &str) -> Option<&str> {
    let (tag, rest) = line.split_once([':', '：'])?;
    let tag = tag.trim();
    (matches!(tag, "纽带" | "羁绊" | "羈絆") || tag.eq_ignore_ascii_case("Bonded"))
        .then(|| rest.trim_start())
}

fn is_item_header_line(line: &str) -> bool {
    if is_granted_skill_line(line) {
        return true;
    }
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
    let (mut vault_items, mut duplicates, mut unsup) =
        (BTreeMap::new(), BTreeSet::new(), Vec::new());
    for item in root
        .unique_child("Items")?
        .into_iter()
        .flat_map(|n| n.children("Item"))
    {
        let Some(id) = item.attr("id") else { continue };
        if vault_items
            .insert(id.to_owned(), item.text.trim().to_owned())
            .is_some()
            && duplicates.insert(id)
        {
            log_item_err(&mut unsup, "item_def_dup", id, "duplicate_item_id");
        }
    }
    vault_items.retain(|id, raw| !raw.is_empty() && !duplicates.contains(id.as_str()));
    let active_item_set = root.active_set(("Items", "activeItemSet", "ItemSet"))?;
    let mut build = BuildSpec::imported(decoded.level, decoded.class_name);
    if let Some(set) = active_item_set {
        for n in set.children("RuneSlot") {
            if let Some(name) = n.attr("runeName").filter(|s| !matches!(*s, "" | "None")) {
                build
                    .rune_slots
                    .push((n.attr("slotName").unwrap_or_default().into(), name.into()));
            }
        }
    }
    build.allocated_passives = decoded.passive_nodes;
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

    let (quest_lines, cfg_defaults) =
        config::read(&root, &mut build, native.is_some(), &mut unsup)?;
    let mut meta = BuildMeta {
        notes: decoded.notes,
        ascendancy_name: decoded.ascendancy_name,
        vault_items,
        has_native_inputs: native.is_some(),
        ..Default::default()
    };
    let allocations = passive_weapon_sets(spec, &build.allocated_passives, &mut meta)?;
    let item_sets = equipped_item_sets(active_item_set, spec, &allocations, pack);
    let (main_skill_name, eff_ws) = parse_skills(
        &root,
        active_item_set,
        &item_sets,
        pack,
        cfg_defaults.in_demon_form,
        &mut build,
        &mut meta,
    )?;
    if cfg_defaults.companion_in_presence
        && let Some(pack) = pack
        && meta.has_active_companion_skill(pack, eff_ws)
    {
        build
            .scenario
            .conditions
            .insert(ConditionKey::CompanionInPresence);
    }
    let mut seen_item_ids = BTreeSet::new();
    let (equipped_slots, slot_jewels, squire_slots, active_flasks) = parse_equipped_slots(
        active_item_set,
        eff_ws,
        &mut meta.slot_item_ids,
        &mut seen_item_ids,
        &mut unsup,
    );
    build.allocated_passives.retain(|n| allocations[n][eff_ws]);
    let mut sink = ItemDecodeSink {
        pack,
        decoder,
        decoded_item_packets: 0,
        unmatched_item_lines: 0,
        unsupported: &mut unsup,
    };

    let get_item =
        |id: &str, prefix: &str, u: &mut Vec<UnsupportedEntry>| match meta.vault_items.get(id) {
            Some(raw) => Some((raw.as_str(), extract_item_header_info(raw))),
            None if duplicates.contains(id) => None,
            None => {
                log_item_err(u, prefix, id, "missing_item_ref");
                None
            }
        };
    // Socketed jewels can grant bonuses but do not count as equipped corrupted items.
    let mut grand_spectrums = 0usize;
    let mut packless_colours = Colours::default();
    let mut record_color = |line: &str| match line.trim().rsplit(' ').next() {
        Some("Ruby") => packless_colours.record(Colour::Ruby),
        Some("Emerald") => packless_colours.record(Colour::Emerald),
        Some("Sapphire") => packless_colours.record(Colour::Sapphire),
        _ => {}
    };
    for (slot, base_pat, id, position) in equipped_slots {
        let Some((raw, mut hdr)) = get_item(&id, "slot_item", sink.unsupported) else {
            continue;
        };
        let equipped = sink.resolve_base(raw, &hdr, false, format!("slot_base:{id}"));
        if let Some(base) = equipped {
            if !base_matches_pat(base, base_pat) {
                sink.unsupported
                    .log0(format!("slot_mismatch:{id}"), &base.id, "slot_mismatch");
                continue;
            }
            hdr.socket_class = crate::augments::is_socketable_slot(slot).then_some(base.item_class);
        } else if slot == SlotKind::Jewel {
            if base_pat == equipment::COINS || pack.is_some() {
                continue;
            }
        } else if pack.is_none() {
            build.base_armour += hdr.def[0];
            build.base_evasion += hdr.def[1];
            build.base_es += hdr.def[2];
            if hdr.def[3] > 0.0 && matches!(slot, SlotKind::Shield | SlotKind::WeaponOff) {
                build.base_block_chance = build.base_block_chance.max(hdr.def[3]);
            }
        }
        if slot == SlotKind::Flask
            && active_flasks.contains(&id)
            && (pack.is_none() || equipped.is_some())
        {
            let (life, mana) = match equipped {
                Some(base) => (base.id.contains("FlaskLife"), base.id.contains("FlaskMana")),
                None => (raw.contains("Life Flask"), raw.contains("Mana Flask")),
            };
            let conditions = &mut build.scenario.conditions;
            conditions.insert(ConditionKey::DuringFlask);
            if life {
                conditions.insert(ConditionKey::UsedLifeFlaskRecently);
            }
            if mana {
                conditions.insert(ConditionKey::UsedManaFlaskRecently);
            }
        }
        if slot == SlotKind::Jewel && base_pat == "/Jewels/" {
            if sink.decoder.is_none() {
                grand_spectrums += usize::from(is_grand_spectrum_text(raw));
            }
            if pack.is_none() {
                raw.lines().take(5).for_each(&mut record_color);
            }
        }
        let pkt_start = build.packets.len();
        let anoint_start = build.allocated_passives.len();
        let decoded_start = sink.decoded_item_packets;
        let dslot = equipped.map_or(slot, |base| equipment::mod_slot(base, slot));
        let emit_spirit =
            equipped.is_some_and(|b| b.id.contains("/Sceptres/")) && !hdr.spirit.is_empty();
        let augments = sink.decode_item(
            &mut build,
            ItemSource::Equipped(dslot),
            &id,
            raw,
            (&hdr, equipped),
            emit_spirit,
        )?;
        // A Base Type Id is authoritative. Name-only armour needs the decoded local rolls.
        let mut equipped = equipped;
        if let (Some(pack), Some(first)) = (pack, equipped)
            && first.armour.is_some()
            && hdr.base_type.is_none()
            && extract_item_base_name(raw) != Some(first.id.as_str())
        {
            let bases: Vec<_> = pack
                .base_items
                .iter()
                .filter(|b| b.name == first.name && b.item_class == first.item_class)
                .collect();
            equipped = equipment::armour_variant(
                &bases,
                build.level,
                hdr.quality,
                hdr.def,
                hdr.ward,
                &build.packets[pkt_start..],
            );
            if equipped.is_none() {
                sink.unsupported.log0(
                    format!("slot_base:{id}"),
                    &first.name,
                    "ambiguous_base_item",
                );
                sink.decoded_item_packets = decoded_start;
                build.packets.truncate(pkt_start);
                build.allocated_passives.truncate(anoint_start);
                continue;
            }
        }
        if slot != SlotKind::Jewel {
            equipment::record_base(&mut build, slot, equipped, hdr.def, hdr.ward, hdr.quality);
        }
        equipment::finalize_equipped(
            &mut build,
            equipment::EquippedFinalize {
                start: pkt_start,
                slot,
                mod_slot: dslot,
                base: equipped,
                quality: hdr.quality,
                unique: hdr.unique,
                corrupted_source: hdr.corrupted.then(|| format!("import_item_{id}_corrupted")),
                ring: position.filter(|_| base_pat == "/Rings/"),
                charm: position.filter(|_| slot == SlotKind::Charm),
                augments: augments.map(|aug| (format!("import_item_{id}_augments"), aug)),
                spirit: emit_spirit.then(|| (format!("import_item_{id}_spirit"), hdr.spirit)),
            },
        );
    }
    for (slot, id) in squire_slots {
        let Some((raw, hdr)) = get_item(&id, "squire_item", sink.unsupported) else {
            continue;
        };
        build.has_squire = true;
        let squire_base = slot
            .is_weapon()
            .then(|| sink.resolve_base(raw, &hdr, false, format!("squire_base:{id}")))
            .flatten();
        if let Some(br) = squire_base
            && let Some(w) = &br.weapon
        {
            let q = 1.0 + hdr.quality.max(0.0) / 100.0;
            build.squire_weapons.push(crate::calc::WeaponSpec {
                slot,
                base_phys_min: f64::from(w.damage_min) * q,
                base_phys_max: f64::from(w.damage_max) * q,
                base_aps: crate::resolve::rate_from_ms(w.speed_ms),
                base_crit_pct: f64::from(w.crit_chance) / 100.0,
                ..Default::default()
            });
        }
        sink.decode_item(
            &mut build,
            ItemSource::Squire(slot),
            &id,
            raw,
            (&hdr, squire_base),
            false,
        )?;
    }
    let mut seen_sockets = BTreeMap::new();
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
        let Some((raw, mut hdr)) =
            get_item(&id, &format!("socket_jewel_item:{nid}"), sink.unsupported)
        else {
            continue;
        };
        let mut jewel_base = None;
        if pack.is_some() {
            let Some(br) =
                sink.resolve_base(raw, &hdr, true, format!("socket_jewel_base:{nid}:{id}"))
            else {
                continue;
            };
            jewel_base = Some(br);
            if hdr.radius.is_empty()
                && br
                    .implicit_mods
                    .iter()
                    .any(|id| id == "JewelRadiusImplicit")
            {
                hdr.radius = "Small".into();
            }
        } else {
            raw.lines().take(5).for_each(&mut record_color);
        }
        if sink.decoder.is_none() && build.allocated_passives.contains(&nid) {
            grand_spectrums += usize::from(is_grand_spectrum_text(raw));
        }
        sink.decode_item(
            &mut build,
            ItemSource::TreeJewel(nid),
            &id,
            raw,
            (&hdr, jewel_base),
            false,
        )?;
    }
    // XML order determines packet IDs. Publish the unique sockets in node order.
    build.socketed_jewels.sort_unstable_by_key(|j| j.0);
    build.socketed_jewel_anoints.sort_unstable_by_key(|j| j.0);
    if pack.is_none() {
        packless_colours.apply(&mut build);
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
        sink.decode_lines(&q, meta, None, &mut [], &mut build.packets)?;
    }
    let counts = (sink.decoded_item_packets, sink.unmatched_item_lines);
    build.import_unsupported.append(&mut unsup);
    if let Some(pack) = pack {
        equipment::item_bonuses(
            pack,
            &mut build,
            true,
            &mut crate::resolve::SourceTrace::default(),
        );
    }
    if let Some(extra) = native {
        crate::build_export::restore_inputs(&mut build, &extra.text)?;
    }
    if pack.is_some()
        && (!build.socketed_jewels.is_empty()
            || build.packets.iter().any(crate::resolve::is_player_jewel))
    {
        build.refresh_jewel_colours();
    }
    for (node, id) in seen_sockets {
        meta.slot_item_ids.insert(format!("Jewel {node}"), id);
    }
    meta.slot_item_ids
        .retain(|_, id| meta.vault_items.contains_key(id));
    Ok(ImportedBuild {
        summary: meta.summary(&build, main_skill_name, counts),
        meta: Some(meta),
        build,
    })
}

struct ItemDecodeSink<'a> {
    pack: Option<&'a GamePack>,
    decoder: Option<&'a ClipboardDecoder>,
    decoded_item_packets: usize,
    unmatched_item_lines: usize,
    unsupported: &'a mut Vec<UnsupportedEntry>,
}

impl<'a> ItemDecodeSink<'a> {
    fn resolve_base(
        &mut self,
        raw: &str,
        header: &ItemHeaderInfo,
        jewel: bool,
        inst: String,
    ) -> Option<&'a crate::pack::BaseItemRecord> {
        let p = self.pack?;
        let bn = header
            .base_type
            .as_deref()
            .or_else(|| extract_item_base_name(raw));
        let rec = bn
            .and_then(|n| {
                if header.base_type.is_some() || n.starts_with("Metadata/Items/") {
                    return p.base_item(n);
                }
                let norm = n
                    .strip_prefix("Exceptional ")
                    .or_else(|| n.strip_prefix("Superior "))
                    .unwrap_or(n);
                let it = || p.base_items.iter();
                it().find(|b| b.name.eq_ignore_ascii_case(n) || b.name.eq_ignore_ascii_case(norm))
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

    fn push<'p>(
        &mut self,
        dst: &'p mut Vec<SourcePacket>,
        id: String,
        dom: &SourceDomain,
        slots: Vec<crate::types::StatSlot>,
    ) -> Option<&'p mut SourcePacket> {
        if slots.is_empty() {
            return None;
        }
        self.decoded_item_packets += 1;
        dst.push_src(
            format!("{id}_{}", self.decoded_item_packets),
            dom.clone(),
            slots,
        );
        dst.last_mut()
    }

    fn filter_runes(&self, runes: &[String]) -> Vec<String> {
        match self.pack {
            Some(pack) => runes
                .iter()
                .filter(|r| !crate::augments::is_skill_gem_name(pack, r))
                .cloned()
                .collect(),
            None => runes.to_vec(),
        }
    }

    fn resolve_augments(
        &mut self,
        hdr: &ItemHeaderInfo,
        base: Option<&crate::pack::BaseItemRecord>,
        n: usize,
        prefix: &str,
        rows: &mut [(usize, LineDecode)],
    ) -> Option<Box<crate::Augments>> {
        let Some(pack) = self.pack else {
            return (!hdr.runes.is_empty())
                .then(|| Box::new(crate::Augments::new(hdr.runes.clone())));
        };
        let class = hdr.socket_class?;
        let names = self.filter_runes(&hdr.runes);
        if names.is_empty() && n == 0 {
            crate::Augments::strip_empty_socket_mods(rows);
            return None;
        }
        let res = crate::Augments::new(names).normalize(
            rows,
            n,
            class,
            base.map(|b| (b, hdr.unique)),
            pack,
        );
        let Err(missing) = res else {
            return res.ok().filter(|aug| !aug.names.is_empty());
        };
        let src = format!("{prefix}_augments");
        if missing.is_empty() {
            self.unsupported
                .log0(src, "socket_grants", "unverified_socket_grants");
            return None;
        }
        for stat_id in missing {
            self.unsupported
                .log0(&src, stat_id, "unverified_socket_grants");
        }
        None
    }

    fn emit_resolved_line(
        &mut self,
        mut cand: crate::DecodeCandidate,
        slot: SlotKind,
        id: String,
        header: Option<(&ItemHeaderInfo, bool)>,
        mod_line: Option<&mut ItemLine>,
        out_packets: &mut Vec<SourcePacket>,
    ) {
        let dom = SourceDomain::Clipboard {
            locale: cand.source_locale.unwrap_or(LocaleCode::En),
            slot,
        };
        if let Some((h, emit_spirit)) = header {
            let def = h.socket_class.is_none().then_some(h.def);
            let spirit = if emit_spirit {
                h.spirit.as_slice()
            } else {
                &[]
            };
            cand.slots
                .retain(|s| !is_redundant_local_header_stat(&s.stat_id, def, spirit));
        }
        let Some(packet) = self.push(out_packets, id, &dom, cand.slots) else {
            return;
        };
        packet.provenance.unique = header.and_then(|(h, _)| h.unique);
        let Some(m) = mod_line else {
            return;
        };
        packet.provenance.mod_tags = m.tags.take();
        if let Some(pack) = self.pack {
            equipment::scale_item(pack, packet, m.pct, false);
        }
    }

    fn decode_lines(
        &mut self,
        text: &str,
        (slot, prefix, reason_kind): (SlotKind, &str, &str),
        item: Option<(
            &ItemHeaderInfo,
            Option<&crate::pack::BaseItemRecord>,
            usize,
            bool,
        )>,
        mods: &mut [ItemLine],
        out_packets: &mut Vec<SourcePacket>,
    ) -> Result<Option<Box<crate::Augments>>, String> {
        if text.trim().is_empty()
            || (!mods.is_empty() && mods.iter().all(|m| m.bonded || m.text.is_empty()))
        {
            return Ok(item.and_then(|(hdr, _, _, _)| {
                let names = self.filter_runes(&hdr.runes);
                ((hdr.socket_class.is_some() || self.pack.is_none()) && !names.is_empty())
                    .then(|| Box::new(crate::Augments::new(names)))
            }));
        }
        let Some(dec) = self.decoder else {
            self.unmatched_item_lines += text.lines().count();
            self.unsupported
                .log0(prefix, "clipboard_decoder", "missing_clipboard_decoder");
            return Ok(None);
        };
        let mut rows = dec.decode_rows(text, None, slot, |i| {
            i > 0
                && mods
                    .get(i)
                    .is_some_and(|m| !m.bonded && m.continues && m.row == mods[i - 1].row + 1)
                && item.is_none_or(|(_, _, n, _)| i != n)
        })?;
        // Named sockets supply Bonded stats at evaluation time; drop matched single- and multi-line entries.
        rows.retain(|(i, _)| mods.get(*i).is_none_or(|m| !m.bonded));
        if let Some((_, _, runes, _)) = item {
            rejoin_sorted_mod(dec, slot, &mut rows, mods, runes);
        }
        let augments = item
            .and_then(|(hdr, base, n, _)| self.resolve_augments(hdr, base, n, prefix, &mut rows));
        if let Some(pack) = self.pack {
            explicit_effects(&mut rows, mods, pack);
        }
        let header = item.map(|(h, _, _, emit_spirit)| (h, emit_spirit));
        for (li, line) in rows {
            let (raw, pfx) = match line {
                LineDecode::Resolved(cand) => {
                    self.emit_resolved_line(
                        cand,
                        slot,
                        format!("{prefix}_{li}"),
                        header,
                        mods.get_mut(li),
                        out_packets,
                    );
                    continue;
                }
                LineDecode::Ambiguous { raw_line, .. } => (raw_line, "ambiguous"),
                // This crafting notice can also be the last line of a historic jewel.
                LineDecode::Unmatched { raw_line }
                    if item.is_some() && raw_line == "Desecration makes this item unstable" =>
                {
                    continue;
                }
                LineDecode::Unmatched { raw_line } => (raw_line, "unmatched"),
            };
            self.unmatched_item_lines += 1;
            let (i, r) = (format!("{prefix}_{li}"), format!("{pfx}_{reason_kind}"));
            self.unsupported.log0(i, raw, r);
        }
        Ok(augments)
    }

    fn decode_item(
        &mut self,
        build: &mut BuildSpec,
        source: ItemSource,
        item_id: &str,
        raw_text: &str,
        (hdr, base): (&ItemHeaderInfo, Option<&crate::pack::BaseItemRecord>),
        emit_spirit: bool,
    ) -> Result<Option<Box<crate::Augments>>, String> {
        let mut jewel_anoints = Vec::new();
        let (slot, anoint_dst, out_packets) = match source {
            ItemSource::Equipped(slot) | ItemSource::Squire(slot) => {
                (slot, &mut build.allocated_passives, &mut build.packets)
            }
            ItemSource::TreeJewel(nid) => {
                let (_, packets) = build.socketed_jewels.push_mut((nid, Vec::new()));
                (SlotKind::Jewel, &mut jewel_anoints, packets)
            }
        };
        let aug_names = self.filter_runes(&hdr.runes);
        let (clean_mods, anoints, runes) =
            parse_item_mods_and_anoints(raw_text, hdr, aug_names.len());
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
        let is_jewel_source = matches!(
            source,
            ItemSource::TreeJewel(_) | ItemSource::Equipped(SlotKind::Jewel)
        );
        let jewel_unique_name = (is_jewel_source && hdr.unique == Some(true))
            .then(|| extract_unique_item_name(raw_text))
            .flatten()
            .map(|name| {
                self.pack
                    .zip(self.decoder)
                    .and_then(|(p, dec)| dec.canonical_unique_jewel_name(p, name))
                    .unwrap_or(name)
            });
        let pack_ref = self.pack;
        let push_jewel_marker = |out_packets: &mut Vec<SourcePacket>, start: usize| {
            if !out_packets[start..].is_empty() {
                return;
            }
            let base_limited =
                base.is_some_and(|b| pack_ref.is_some_and(|p| p.jewel_limits.contains_key(&b.id)));
            let name_limited = jewel_unique_name
                .is_some_and(|name| pack_ref.is_none_or(|p| p.jewel_limits.contains_key(name)));
            if !base_limited
                && !name_limited
                && base.and_then(|b| Colour::from_base(&b.id)).is_none()
            {
                return;
            }
            out_packets.push(SourcePacket {
                instance_id: crate::types::SourceInstanceId(format!(
                    "import_item_{item_id}_jewel_meta"
                )),
                domain: SourceDomain::Item {
                    slot: SlotKind::Jewel,
                    is_local_section: false,
                },
                slots: Vec::new(),
                provenance: crate::types::Provenance {
                    entity_id: base.map(|b| b.id.clone()).unwrap_or_default(),
                    unique: hdr.unique,
                    unique_name: jewel_unique_name.map(Into::into),
                    ..Default::default()
                },
            });
        };
        if let ItemSource::TreeJewel(nid) = source
            && !jewel_anoints.is_empty()
        {
            build.socketed_jewel_anoints.push((nid, jewel_anoints));
        }
        if clean_mods.is_empty() && runes.is_empty() {
            if is_jewel_source {
                let start = out_packets.len();
                push_jewel_marker(out_packets, start);
            }
            return Ok(((hdr.socket_class.is_some() || self.pack.is_none())
                && !aug_names.is_empty())
            .then(|| Box::new(crate::Augments::new(aug_names))));
        }
        let item_dom = SourceDomain::Item {
            slot,
            is_local_section: false,
        };
        let mut grants = RadiusGrants::default();
        let n = runes.len();
        let mut lines = runes;
        if let Some(pack) = self.pack {
            let (mut legacy_pct, mut legacies) = (0., Vec::new());
            let decoder = self.decoder;
            for line in clean_mods {
                if line.bonded {
                    lines.push(line);
                    continue;
                }
                let t = line.text.trim();
                if let Some(pct) = t
                    .strip_prefix("All Mage's Legacies have ")
                    .and_then(|s| {
                        s.strip_suffix("% increased effect per duplicate Mage's Legacy you have")
                    })
                    .and_then(|s| s.parse::<f64>().ok())
                    .filter(|v| v.is_finite())
                {
                    legacy_pct = pct;
                } else if let Some((key, _)) = pack.legacies.get_key_value(t) {
                    legacies.push(key.as_str());
                } else if matches!(t, "Greater Forgemark" | "+1 metre to Dodge Roll distance")
                    || t.starts_with("Bloodmarked by ")
                {
                    // Audited non-combat crafting/flavor/dodge-roll item metadata.
                } else if matches!(source, ItemSource::TreeJewel(_))
                    && pack.jewel_radii.contains_key(&hdr.radius)
                    && let Some(dec) = decoder
                    && grants.decode(dec, t)
                {
                    continue;
                } else {
                    lines.push(line);
                }
            }
            if !legacies.is_empty()
                && let Some(packet) = self.push(
                    out_packets,
                    format!("import_named_legacy_{item_id}"),
                    &item_dom,
                    equipment::legacy_slots(pack, legacies, legacy_pct),
                )
            {
                packet.provenance.mod_tags = Some("".into());
                packet.provenance.unique = hdr.unique;
            }
        } else {
            lines.extend(clean_mods);
        }
        let pfx = if matches!(source, ItemSource::Squire(_)) {
            format!("import_squire_{item_id}")
        } else {
            format!("import_item_{item_id}")
        };
        let out_start = out_packets.len();
        let augments = self.decode_lines(
            &lines
                .iter()
                .map(|m| m.text.as_str())
                .collect::<Vec<_>>()
                .join("\n"),
            (slot, pfx.as_str(), "item_line"),
            Some((hdr, base, n, emit_spirit)),
            &mut lines,
            out_packets,
        )?;
        if is_jewel_source {
            for p in &mut out_packets[out_start..] {
                if p.provenance.entity_id.is_empty()
                    && let Some(br) = base
                {
                    p.provenance.entity_id = br.id.clone();
                }
                if p.provenance.unique_name.is_none()
                    && let Some(name) = jewel_unique_name
                {
                    p.provenance.unique_name = Some(name.into());
                }
            }
            if let ItemSource::TreeJewel(nid) = source
                && let Some(pack) = self.pack
            {
                let start = build.radius_jewel_grants.len();
                grants.finish(
                    pack,
                    nid,
                    pack.jewel_radii.get(&hdr.radius).map(|r| r[0]),
                    &mut out_packets[out_start..],
                    &mut build.radius_jewel_grants,
                );
                if hdr.unique == Some(true) && build.radius_jewel_grants.len() > start {
                    build.unique_radius_jewel_sockets.insert(nid);
                }
                out_packets.retain(|p| !p.slots.is_empty());
            }
            push_jewel_marker(out_packets, out_start);
        }
        Ok(augments)
    }
}

fn strip_radius_grant_prefix(line: &str) -> Option<(bool, &str)> {
    const PREFIXES: &[(bool, &str)] = &[
        (true, "Notable Passive Skills in Radius also grant "),
        (false, "Small Passive Skills in Radius also grant "),
        (true, "范围内的核心天赋同时提供"),
        (false, "范围内的小型天赋同时提供"),
        (true, "范围内的核心天赋额外赋予："),
        (true, "范围内的核心天赋额外赋予:"),
        (false, "范围内的小型天赋额外赋予："),
        (false, "范围内的小型天赋额外赋予:"),
        (true, "範圍內的核心天賦同時提供"),
        (false, "範圍內的小型天賦同時提供"),
        (true, "範圍內的核心天賦額外賦予："),
        (true, "範圍內的核心天賦額外賦予:"),
        (false, "範圍內的小型天賦額外賦予："),
        (false, "範圍內的小型天賦額外賦予:"),
    ];
    PREFIXES.iter().find_map(|&(notable, prefix)| {
        line.strip_prefix(prefix)
            .map(|rest| (notable, rest.trim_start()))
            .filter(|(_, rest)| !rest.is_empty())
    })
}

/// Keep the inner stat scoped to its socket until all radius upgrades have been decoded.
#[derive(Default)]
pub(crate) struct RadiusGrants(Vec<(bool, crate::StatSlot)>);

impl RadiusGrants {
    pub(crate) fn decode(&mut self, decoder: &ClipboardDecoder, line: &str) -> bool {
        let Some((notable, body)) = strip_radius_grant_prefix(line) else {
            return false;
        };
        let Ok(mut decoded) = decoder.decode_block(body, None, SlotKind::Jewel) else {
            return false;
        };
        if decoded.len() != 1 {
            return false;
        }
        let Some(LineDecode::Resolved(candidate)) = decoded.pop() else {
            return false;
        };
        if candidate.slots.is_empty() || candidate.slots.iter().any(|s| s.is_local) {
            return false;
        }
        self.0
            .extend(candidate.slots.into_iter().map(|s| (notable, s)));
        true
    }

    pub(crate) fn finish(
        self,
        pack: &GamePack,
        node: u32,
        base_radius: Option<u16>,
        packets: &mut [SourcePacket],
        grants: &mut Vec<(u32, u16, bool, String, f64)>,
    ) {
        let mut changes = packets
            .iter()
            .flat_map(|p| &p.slots)
            .filter(|s| s.stat_id == "local_jewel_display_radius_change");
        let upgrade = match (changes.next().map(|s| s.value), changes.next()) {
            (Some(1.), None) => Some("Medium"),
            (Some(2.), None) => Some("Large"),
            (Some(3.), None) => Some("VeryLarge"),
            _ => None,
        };
        let upgrade = upgrade.and_then(|key| pack.jewel_radii.get(key).map(|r| r[0]));
        let Some(radius) = upgrade.or(base_radius) else {
            return;
        };
        grants.extend(
            self.0
                .into_iter()
                .map(|(notable, s)| (node, radius, notable, s.stat_id, s.value)),
        );
        for packet in packets {
            packet.slots.retain(|s| {
                if let Some(notable) = crate::resolve::jewel_effect(&s.stat_id) {
                    grants.push((node, radius, notable, s.stat_id.clone(), s.value));
                    return false;
                }
                upgrade.is_none() || s.stat_id != "local_jewel_display_radius_change"
            });
        }
    }
}

pub(crate) fn is_redundant_local_header_stat(
    s: &str,
    def: Option<[f64; 4]>,
    spirit: &[f64],
) -> bool {
    (matches!(spirit, [v] if *v > 0.) && matches!(s, "local_spirit_+%" | "local_spirit"))
        || def.is_some_and(|d| {
            equipment::channels(s).is_some_and(|(fields, _)| {
                fields.iter().all(|&i| d.get(i).is_some_and(|&v| v > 0.))
            })
        })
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
            &["Prospero's Coin 1", "Prospero's Coin 2"],
            None,
            S::Jewel,
            equipment::COINS,
        ),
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

pub(crate) fn parse_slot_spec(name: &str) -> Option<(Option<usize>, SlotKind, &'static str)> {
    let socket = name.rsplit_once(" Jewel Socket ");
    let host = socket.map_or(name, |(host, _)| host);
    let &(_, ws, kind, pat) = SLOTS.iter().find(|(names, ..)| names.contains(&host))?;
    if let Some((_, n)) = socket {
        n.parse::<std::num::NonZeroU8>().ok()?;
        return (kind != SlotKind::Jewel).then_some((ws, SlotKind::Jewel, "/Jewels/"));
    }
    Some((ws, kind, pat))
}

pub(crate) fn base_matches_pat(br: &crate::pack::BaseItemRecord, pat: &str) -> bool {
    let (pos, neg) = pat.split_once('!').unwrap_or((pat, ""));
    let ok = pos.split('|').any(|p| {
        if p == "*" {
            br.weapon.is_some()
        } else {
            crate::resolve::equipment::matches_base_path(&br.id, p)
        }
    });
    ok && (neg.is_empty() || !br.id.contains(neg))
}

fn is_grand_spectrum_text(raw: &str) -> bool {
    raw.contains("Grand Spectrum") || raw.contains("聚光之石") || raw.contains("巨光譜")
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

type EquippedSlots = (
    Vec<(SlotKind, &'static str, String, Option<u8>)>,
    Vec<(Option<u32>, String)>,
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
    let (mut slots, mut jewels, mut squire) = (Vec::new(), Vec::new(), Vec::new());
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
        } else {
            unsup.log0(format!("slot_unk:{n}:{id}"), n, "unknown_equip_slot");
        }
    }
    (slots, jewels, squire, active_flasks)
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
            "Base Type Id" => {
                info.base_type = Some(if info.base_type.is_none() {
                    v.into()
                } else {
                    String::new()
                })
            }
            "Armour" => info.def[0] = parse_val(v),
            "Evasion Rating" | "Evasion" => info.def[1] = parse_val(v),
            "Energy Shield" => info.def[2] = parse_val(v),
            "Block Chance" => info.def[3] = parse_val(v),
            "Ward" | "Runic Ward" => info.ward = parse_val(v),
            "Spirit" => {
                if let Ok(value) = v.split_whitespace().next().unwrap_or("").parse::<u32>() {
                    info.spirit.push(f64::from(value));
                }
            }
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
            "Radius" => info.radius = v.replace(' ', ""),
            "Crafted" => info.crafted = v.eq_ignore_ascii_case("true"),
            "Prefix" | "Suffix" if !v.is_empty() && !v.eq_ignore_ascii_case("None") => {
                info.has_affix_mods = true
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

fn strip_braced_tags<'a>(mut line: &'a str, mut on_tag: impl FnMut(&'a str)) -> &'a str {
    while let Some(close) = line.starts_with('{').then(|| line.find('}')).flatten() {
        on_tag(&line[1..close]);
        line = line[close + 1..].trim_start();
    }
    line
}

struct ItemLine {
    row: usize,
    continues: bool,
    bonded: bool,
    text: String,
    tags: Option<Box<str>>,
    pct: f64,
    affix: Option<usize>,
}

// Exporters can sort a wrapped modifier around other tagged rolls. Require all
// unmatched fragments in this section to form one complete native description.
fn rejoin_sorted_mod(
    dec: &ClipboardDecoder,
    slot: SlotKind,
    rows: &mut Vec<(usize, LineDecode)>,
    mods: &[ItemLine],
    runes: usize,
) {
    let missing = |(i, line): &(usize, LineDecode)| {
        *i >= runes && matches!(line, LineDecode::Unmatched { .. })
    };
    let Some(first) = rows.iter().position(missing) else {
        return;
    };
    let last = rows.iter().rposition(missing).unwrap();
    let (a, b) = (rows[first].0, rows[last].0);
    if first == last
        || mods[a].row + (b - a) != mods[b].row
        || mods[a..=b].iter().any(|m| m.text.is_empty())
    {
        return;
    }
    let mut parts = Vec::new();
    for (i, line) in &rows[first..=last] {
        match line {
            LineDecode::Unmatched { raw_line } if mods[*i].continues && mods[*i].tags.is_none() => {
                parts.push(raw_line.as_str())
            }
            LineDecode::Resolved(_) if !mods[*i].continues => {}
            _ => return,
        }
    }
    if parts.len() < last - first + 1
        && let Ok(mut result) = dec.decode_block(&parts.join("\n"), None, slot)
        && matches!(result.as_slice(), [LineDecode::Resolved(_)])
    {
        rows[first].1 = result.remove(0);
        rows.retain(|row| !missing(row));
    }
}

// Decode first so only native values scale, never numbers in the description.
fn explicit_effects(rows: &mut [(usize, LineDecode)], mods: &mut [ItemLine], pack: &GamePack) {
    for i in 0..rows.len() {
        let LineDecode::Resolved(c) = &rows[i].1 else {
            continue;
        };
        let [stat] = c.slots.as_slice() else { continue };
        let id = stat.stat_id.as_str();
        let Some(tag) = id
            .strip_prefix("heist_enchantment_")
            .or_else(|| id.strip_prefix("local_explicit_"))
            .and_then(|s| s.strip_suffix("_mod_effect_+%"))
        else {
            continue;
        };
        let tag = if tag == "defence" { "defences" } else { tag };
        let mut applied = false;
        for (idx, line) in rows.iter() {
            let Some(m) = mods.get_mut(*idx) else {
                continue;
            };
            if m.affix.is_some()
                && m.tags
                    .as_ref()
                    .is_some_and(|tags| tags.split(',').any(|t| t.trim() == tag))
                && let LineDecode::Resolved(dst) = line
                && dst
                    .slots
                    .iter()
                    .any(|s| equipment::scalable(pack, &s.stat_id))
            {
                m.pct += stat.value;
                applied = true;
            }
        }
        if applied && let LineDecode::Resolved(c) = &mut rows[i].1 {
            c.slots.clear();
        }
    }
}

fn parse_item_mods_and_anoints(
    raw_text: &str,
    hdr: &ItemHeaderInfo,
    augment_sockets: usize,
) -> (Vec<ItemLine>, Vec<String>, Vec<ItemLine>) {
    let mut runes = Vec::new();
    let (mut out, mut anoints) = (Vec::<ItemLine>::new(), Vec::new());
    let (mut seen_end, mut non_hdr) = (false, 0usize);
    let mut effects = [0.0, 0.0];
    for (row, entry) in raw_text.lines().map(str::trim).enumerate() {
        if entry.is_empty() || entry == "--------" || is_item_header_line(entry) {
            seen_end |= ((entry.is_empty() || entry == "--------") && non_hdr > 0)
                || entry.starts_with("Implicits:");
            if entry.is_empty()
                && seen_end
                && out
                    .last()
                    .is_some_and(|m| !m.text.is_empty() && m.row + 1 == row)
            {
                out.push(ItemLine {
                    row,
                    continues: true,
                    bonded: false,
                    text: String::new(),
                    pct: 0.,
                    affix: None,
                    tags: None,
                });
            }
            continue;
        }
        if !seen_end {
            non_hdr += 1;
            if non_hdr <= 2 {
                continue;
            }
        }
        let (mut range, mut allowed, mut unscalable, mut tags_str) = (0.5, true, false, "");
        let (mut rune, mut affix, mut implicit, mut custom) = (false, None, false, false);
        let line = strip_braced_tags(entry, |raw_tag| {
            let tag = raw_tag.trim();
            if tag.eq_ignore_ascii_case("rune") {
                rune = true;
            } else if tag.eq_ignore_ascii_case("unscalable") {
                unscalable = true;
            } else if tag.eq_ignore_ascii_case("custom") {
                custom = true;
            } else if tag.eq_ignore_ascii_case("implicit") || tag.eq_ignore_ascii_case("enchant") {
                implicit = true;
            } else if tag.eq_ignore_ascii_case("prefix") {
                affix = Some(0);
            } else if tag.eq_ignore_ascii_case("suffix") {
                affix.get_or_insert(1);
            } else if let Some((key, val)) = tag.split_once(':') {
                let key = key.trim();
                let val = val.trim();
                if key.eq_ignore_ascii_case("range") {
                    if let Some(rv) = val.parse::<f64>().ok().filter(|v| v.is_finite()) {
                        range = rv;
                    }
                } else if key.eq_ignore_ascii_case("variant") {
                    if let Some(sel) = hdr.selected_variant {
                        allowed = val
                            .split(',')
                            .filter_map(|t| t.trim().parse::<u32>().ok())
                            .any(|v| v == sel);
                    }
                } else if key.eq_ignore_ascii_case("tags") {
                    tags_str = val;
                }
            }
        });
        if !allowed || line.is_empty() {
            continue;
        }
        // PoB can wrap this allocation notice after the keystone name and verb.
        if line == "without being connected to your tree"
            && out.last().is_some_and(|prev| {
                prev.row + 1 == row
                    && prev.text.starts_with("Passives in Radius of ")
                    && prev.text.ends_with(" can be Allocated")
            })
        {
            out.pop();
            continue;
        }
        if is_granted_skill_line(line)
            || line == "Requires no charge to use"
            || line == "Cannot be used more than once per second"
            || (line.starts_with("Passives in Radius of ")
                && line.contains("can be Allocated without being connected"))
        {
            continue;
        }
        let (bonded, line) = if augment_sockets > 0
            && let Some(rest) = strip_bonded_prefix(line)
        {
            (true, rest)
        } else {
            (false, line)
        };
        if line.is_empty() {
            continue;
        }
        let s = expand_pob_ranges(line, range);
        // Socket counts are native CSD modifiers. Only named allocations are anoints.
        if !bonded
            && let Some(t) = s.strip_prefix("Allocates ").map(str::trim)
            && !t.starts_with(|c: char| c.is_ascii_digit())
        {
            if !t.is_empty() {
                anoints.push(t.to_owned());
            }
            continue;
        }
        if !bonded
            && let Some((pct, kind)) = s.split_once("% increased Effect of ")
            && let Some(i) = ["Prefixes", "Suffixes"].iter().position(|&k| k == kind)
            && let Ok(v) = pct.trim().parse::<f64>()
            && v.is_finite()
        {
            effects[i] += v;
            continue;
        }
        if !bonded && augment_sockets == 0 && s.ends_with(" per Socket filled") {
            continue;
        }
        let scalable = !unscalable && !rune;
        let dst = if rune && !unscalable && hdr.socket_class.is_some() && !hdr.runes.is_empty() {
            &mut runes
        } else {
            &mut out
        };
        // PoB2 omits `{tags:...}` on explicit `{prefix}`/`{suffix}` lines of crafted/affix-header
        // items iff the native mod has zero affinity tags; preserve `Some("")` instead of `None`.
        let zero_tag_affix = tags_str.is_empty()
            && (hdr.crafted || hdr.has_affix_mods)
            && affix.is_some()
            && !implicit
            && !custom;
        let tags_norm = (!tags_str.is_empty()).then(|| tags_str.to_ascii_lowercase());
        dst.push(ItemLine {
            row,
            // Rune exports repeat their source tags on every physical line.
            continues: line == entry || rune,
            bonded,
            text: s,
            pct: if scalable
                && hdr.catalyst_quality > 0.
                && catalyst_matches_tags(&hdr.catalyst, tags_norm.as_deref().unwrap_or(""))
            {
                hdr.catalyst_quality
            } else {
                0.
            },
            affix: affix.filter(|_| scalable && !implicit),
            tags: if rune || zero_tag_affix {
                Some("".into())
            } else {
                tags_norm.map(String::into_boxed_str)
            },
        });
    }
    while out.last().is_some_and(|m| m.text.is_empty()) {
        out.pop();
    }
    for m in &mut out {
        if let Some(i) = m.affix {
            m.pct += effects[i];
        }
    }
    (out, anoints, runes)
}

fn catalyst_matches_tags(catalyst: &str, tags: &str) -> bool {
    const MAP: &str = concat!(
        "reaver:attack|sibilant:caster|carapace:defences|flesh:life|neural:mana|",
        "adaptive:attribute|esh:lightning|tul:cold|xoph:fire|uul-netol:physical|",
        "chayula:chaos|skittering:speed|necrotic:minion"
    );
    let norm = catalyst.trim().trim_end_matches("'s");
    MAP.split('|')
        .filter_map(|p| p.split_once(':'))
        .find(|&(k, _)| k == norm)
        .is_some_and(|(_, needle)| tags.split(',').any(|t| t.trim() == needle))
}

fn extract_unique_item_name(raw_text: &str) -> Option<&str> {
    let mut it = raw_text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with("Rarity:"))
        .take_while(|l| !l.starts_with("--------") && !is_item_header_line(l));
    let first = it.next()?;
    it.next().is_some().then_some(first)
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

fn source_item_id(src: &str) -> Option<&str> {
    src.strip_prefix("Item:")
        .and_then(|rest| rest.split(':').next())
        .filter(|id| !id.is_empty())
}

// The selected skill can change the effective weapon set. Derive jewel grants and the
// final passive list from the same allocations, before selecting that skill.
fn passive_weapon_sets(
    spec: Option<&XmlNode<'_>>,
    nodes: &[u32],
    meta: &mut BuildMeta,
) -> Result<BTreeMap<u32, [bool; 3]>, String> {
    let mut masks: BTreeMap<_, _> = nodes.iter().map(|&id| (id, [true; 3])).collect();
    let Some(spec) = spec else { return Ok(masks) };
    for (i, key) in ["WeaponSet1", "WeaponSet2", "WeaponSet3"]
        .iter()
        .enumerate()
    {
        let Some(ids) = spec.unique_child(key)?.and_then(|n| n.attr("nodes")) else {
            continue;
        };
        for token in ids.split(',').map(str::trim).filter(|s| !s.is_empty()) {
            let id = token
                .parse::<u32>()
                .map_err(|_| "invalid weapon set passive")?;
            meta.weapon_set_nodes[i].push(id);
            if let Some(mask) = masks.get_mut(&id) {
                *mask = std::array::from_fn(|set| mask[set] && set == i);
            }
        }
    }
    Ok(masks)
}

fn equipped_item_sets<'a>(
    active_set: Option<&'a XmlNode<'a>>,
    spec: Option<&'a XmlNode<'a>>,
    allocations: &BTreeMap<u32, [bool; 3]>,
    pack: Option<&GamePack>,
) -> BTreeMap<&'a str, [bool; 3]> {
    let jewel_sets = |raw: &str| {
        let node = raw.trim().parse::<u32>().ok()?;
        if pack.is_some_and(|p| !p.passive(node).is_some_and(|n| n.is_jewel_socket)) {
            return None;
        }
        allocations.get(&node).copied()
    };
    let mut out = BTreeMap::<&'a str, [bool; 3]>::new();
    for slot in active_set.into_iter().flat_map(|s| s.children("Slot")) {
        let Some(id) = slot.attr("itemId").filter(|i| !i.is_empty() && *i != "0") else {
            continue;
        };
        let Some(name) = slot.attr("name").filter(|s| !s.is_empty()) else {
            continue;
        };
        if let Some(node) = name.strip_prefix("Jewel ") {
            out.insert(id, jewel_sets(node).unwrap_or_default());
        } else if let Some((ws, ..)) = parse_slot_spec(name) {
            let entry = out.entry(id).or_insert([false; 3]);
            if let Some(w) = ws {
                entry[w] = true;
            } else {
                *entry = [true; 3];
            }
        }
    }
    for sock in spec
        .into_iter()
        .flat_map(|s| s.children("Sockets"))
        .flat_map(|s| s.children("Socket"))
    {
        if let Some(id) = sock.attr("itemId").filter(|i| !i.is_empty() && *i != "0") {
            out.insert(
                id,
                sock.attr("nodeId").and_then(jewel_sets).unwrap_or_default(),
            );
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn parse_skills(
    root: &XmlNode<'_>,
    active_item_set: Option<&XmlNode<'_>>,
    item_sets: &BTreeMap<&str, [bool; 3]>,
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
    meta.active_weapon_set = raw_ws + 1;
    let Some(skill_set) = root.active_set(("Skills", "activeSkillSet", "SkillSet"))? else {
        return Ok(meta.project_skills(build, pack, None, in_demon_form));
    };
    let is_sup = |sid: &str| {
        !sid.is_empty()
            && pack
                .and_then(|p| p.primary_skill_set(sid).map(|s| s.is_support))
                .unwrap_or_else(|| sid.starts_with("Support") || sid.contains("SupportPlayer"))
    };

    let mut issues = Vec::new();
    let mut implicit_levels = BTreeMap::<String, BTreeSet<String>>::new();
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
        let mut mask = [s1, s2, flag("set3", s1 && s2)];
        if let Some(item_id) = snode.attr("source").and_then(source_item_id)
            && meta.vault_items.contains_key(item_id)
        {
            let equipped = item_sets.get(item_id).copied().unwrap_or([false; 3]);
            for (bit, eq) in mask.iter_mut().zip(equipped) {
                *bit &= eq;
            }
        }
        let mut main_idx = 1;
        let mut missing = Vec::new();
        if let Some(s) = snode.non_nil("mainActiveSkill") {
            match s.parse::<std::num::NonZeroUsize>() {
                Ok(v) => main_idx = v.get(),
                Err(_) => {
                    missing.push((s.to_owned(), "invalid_main_active_skill"));
                    main_idx = 0;
                }
            }
        }
        let group_id = format!("grp_{}", gi + 1);
        let group = meta
            .skill_groups
            .push_mut(crate::build_document::SkillGroup {
                id: group_id.clone(),
                label: snode.attr("label").unwrap_or_default().into(),
                slot: snode.attr("slot").map(str::to_owned),
                source: snode.attr("source").map(str::to_owned),
                enabled: en,
                include_in_full_dps: snode.attr("includeInFullDPS") == Some("true"),
                main_active_skill: main_idx,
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
            let corrupted = parse_nn(gnode, "corrupted", (corrupt != 0, false), |_| {
                miss(lbl, "invalid_gem_corruption")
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
            let count = gnode.non_nil("count").and_then(|value| {
                value
                    .parse::<u16>()
                    .map_err(|_| miss(lbl, "invalid_gem_count"))
                    .ok()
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
            let stat_set_node = |target: &str| {
                gnode
                    .children("StatSetIndex")
                    .find(|c| c.attr("grantedEffect") == Some(target))
            };
            // Crossbow ammo gems store stat set selection on their granted attack effect.
            let shot_id = pack
                .and_then(|p| crate::resolve::crossbow_ammo_attack(p, p.primary_skill_set(&sid)?))
                .map(|shot| shot.effect_id.as_str());
            let set_index = if gnode.non_nil("statSetIndex").is_some() {
                parse_nn(
                    gnode,
                    "statSetIndex",
                    (std::num::NonZeroU8::MIN, std::num::NonZeroU8::MAX),
                    |_| miss(&sid, "invalid_skill_set_index"),
                )
                .get()
                    - 1
            } else if let Some(ssi) = shot_id
                .and_then(stat_set_node)
                .or_else(|| stat_set_node(&sid))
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
            if enabled && is_support && raw_lvl.is_none() {
                implicit_levels
                    .entry(group_id.clone())
                    .or_default()
                    .insert(sid.clone());
            }
            group.gems.push(Gem {
                gem_id: gnode.non_nil("gemId").map(str::to_owned),
                name_spec: if name.is_empty() { sid.clone() } else { name },
                skill_id: sid,
                level,
                quality,
                corrupted,
                enabled,
                stat_set_index: set_index,
                is_support,
                count,
                skill_minion_skill: minion_skill,
                skill_minion: minion.map(str::to_owned),
                pob_minion_key: None,
            });
        }
        if !missing.is_empty() {
            issues.push((group_id, missing));
        }
    }

    // A selected weapon set may have only cross-set costs and no usable action.
    let main_grp = main_grp.or_else(|| (skill_set.attr("pobrNoMain") == Some("true")).then_some(0));
    let main_grp = meta.normalize_skill_groups(build, pack, main_grp);
    // Skill IDs in XML are positional. Coalescing a grant moves later groups.
    // Keep source positions for parse errors and omitted support levels only.
    let original_ids: Vec<_> = meta
        .skill_groups
        .iter_mut()
        .enumerate()
        .map(|(i, g)| std::mem::replace(&mut g.id, format!("grp_{}", i + 1)))
        .collect();
    let (name, ws) = meta.project_normalized(build, pack, main_grp, in_demon_form);
    // Flat legacy builds synthesize display groups that cannot prove a complete inventory.
    if skill_set.attr("pobrReservationGroups") == Some("unknown") {
        build.reservation_groups = None;
        build.reservation_sets = None;
    } else if let Some(sets) = &mut build.reservation_sets
        && let Some(raw) = skill_set.attr("pobrSavedWeaponSet")
    {
        sets.saved = raw
            .parse::<u8>()
            .ok()
            .filter(|s| (1..=3).contains(s))
            .ok_or("invalid saved weapon set")?;
    }
    for (gid, errors) in issues {
        if let Some(i) = original_ids.iter().position(|id| *id == gid)
            && meta.skill_groups[i].active_on(ws)
        {
            for (mi, (name, r)) in errors.into_iter().enumerate() {
                build
                    .import_unsupported
                    .log0(format!("missing_gem:{i}:{mi}"), &name, r);
            }
        }
    }
    // Omitted support levels select the first native row, which can be above level one.
    if let Some(implicit) = meta
        .main_socket_group
        .checked_sub(1)
        .and_then(|i| original_ids.get(i))
        .and_then(|id| implicit_levels.get(id))
    {
        build
            .linked_support_levels
            .retain(|(id, _)| !implicit.contains(id));
    }
    Ok((name, ws))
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
