//! Resolve each item's local rolls once, before global modifiers and shield-based attacks.
use super::{
    BaseItemRecord, BuildSpec, GamePack, ResolveCtx, SlotKind as S, SourceDomain, SourcePacket,
    UnsupLog,
};
use crate::{
    AggMode as M, ArmourOverride, BindingRegistry, ModKey as K, ScenarioVar, TagMask, TargetSel,
    UnitKind,
};

pub(crate) const COINS: &str = "/AssassinCoins/";
pub(super) const RING_GRANT: &str = "enable_ring_slot_3";
pub(super) const COIN_GRANT: &str = "has_ascendancy_assassin_contracts";

pub(crate) fn required_grant(p: &SourcePacket) -> Option<&'static str> {
    match p.domain.slot() {
        S::Jewellery if p.provenance.ring == Some(3) => Some(RING_GRANT),
        S::Jewel if p.provenance.entity_id.contains(COINS) => Some(COIN_GRANT),
        _ => None,
    }
}

fn counts_as_gear(slot: S) -> bool {
    !matches!(slot, S::Flask | S::Charm | S::Jewel | S::Unknown)
}

fn record_corruption(
    build: &mut BuildSpec,
    start: usize,
    slot: S,
    ring: Option<u8>,
    marker_id: String,
) {
    if !counts_as_gear(slot) {
        return;
    }
    if let Some(first) = build.packets.get_mut(start) {
        first.provenance.counts_corrupted_item = true;
    } else if ring == Some(3) {
        // Keep Ring 3 provenance under the item's source ID so passive gating and Web slot clears apply.
        build.packets.push(SourcePacket {
            instance_id: super::SourceInstanceId(marker_id),
            domain: SourceDomain::Item {
                slot,
                is_local_section: false,
            },
            slots: Vec::new(),
            provenance: super::Provenance {
                counts_corrupted_item: true,
                ring,
                ..Default::default()
            },
        });
    } else {
        // A corrupted base with no decoded rolls still counts.
        let vars = &mut build.scenario.vars;
        *vars.entry(ScenarioVar::CorruptedItems).or_default() += 1.;
    }
}

pub(crate) fn count_corruption(build: &mut BuildSpec) {
    let vars = &mut build.scenario.vars;
    build.packets.retain(|p| {
        if p.provenance.counts_corrupted_item
            && counts_as_gear(p.domain.slot())
            && !p.instance_id.is_squire()
            && p.provenance.reflection.is_none()
        {
            *vars.entry(ScenarioVar::CorruptedItems).or_default() += 1.;
        }
        !(p.slots.is_empty()
            && p.provenance.counts_corrupted_item
            && p.provenance.augments.is_none())
    });
}

const KEYS: [K; 5] = [
    K::Armour,
    K::Evasion,
    K::EnergyShield,
    K::BlockChance,
    K::Ward,
];
const LOCAL: &[(&str, &[usize])] = &[
    ("local_base_physical_damage_reduction_rating", &[0]),
    ("local_base_evasion_rating", &[1]),
    ("local_energy_shield", &[2]),
    ("local_additional_block_chance_%", &[3]),
    ("local_ward", &[4]),
    ("local_physical_damage_reduction_rating_+%", &[0]),
    ("local_evasion_rating_+%", &[1]),
    ("local_energy_shield_+%", &[2]),
    ("local_block_chance_+%", &[3]),
    ("local_ward_+%", &[4]),
    ("local_armour_and_evasion_+%", &[0, 1]),
    ("local_armour_and_energy_shield_+%", &[0, 2]),
    ("local_evasion_and_energy_shield_+%", &[1, 2]),
    ("local_armour_and_evasion_and_energy_shield_+%", &[0, 1, 2]),
];

pub(crate) fn register(reg: &mut BindingRegistry) -> Result<(), String> {
    for &(id, channels) in LOCAL {
        let mode = if id.ends_with("_+%") { M::Inc } else { M::Base };
        let unit = if mode == M::Inc || id.ends_with('%') {
            UnitKind::PercentPoints
        } else {
            UnitKind::Flat
        };
        let ops = channels
            .iter()
            .map(|&i| {
                crate::rules_items::m(TargetSel::SelfItem, KEYS[i], (mode, unit), TagMask::NONE)
            })
            .collect();
        reg.register_single(id, ops)?;
    }
    Ok(())
}

pub(crate) fn channels(id: &str) -> Option<(&'static [usize], Option<f64>)> {
    if !id.starts_with("local_") {
        return None;
    }
    let (id, step) = match crate::rules_patterns::step_suffix(id) {
        Some((
            base,
            crate::ModTag::PerStat {
                stat: crate::StatRef::Level,
                div,
                ..
            },
        )) => (base, Some(div)),
        _ => (id, None),
    };
    LOCAL
        .iter()
        .find_map(|&(key, fields)| (key == id).then_some((fields, step)))
}

pub(crate) fn record_base(
    build: &mut BuildSpec,
    slot: S,
    base: Option<&BaseItemRecord>,
    def: [f64; 4],
    ward: f64,
    quality: f64,
) {
    if quality > 0.
        && let Some(i) = slot.weapon_index()
    {
        build.weapon_quality[i] = quality;
    }
    let Some(base) = base else { return };
    build.equipped_bases.push((slot, base.id.clone()));
    if ward > 0. || base.armour.is_some() && (quality > 0. || def.iter().any(|&v| v > 0.)) {
        build
            .item_armour_overrides
            .push(ArmourOverride(slot, base.id.clone(), def, ward, quality));
    }
}

pub(crate) struct EquippedFinalize<'a> {
    pub start: usize,
    pub slot: S,
    pub mod_slot: S,
    pub base: Option<&'a BaseItemRecord>,
    pub quality: f64,
    pub unique: Option<bool>,
    pub corrupted_source: Option<String>,
    pub ring: Option<u8>,
    pub charm: Option<u8>,
    pub augments: Option<(String, Box<crate::Augments>)>,
    pub spirit: Option<(String, Vec<f64>)>,
}

/// Applies the shared post-decode lifecycle for an equipped item across PoB2 XML and WeGame:
/// emit sceptre spirit before attaching augments and recording corruption, then bind item
/// provenance and Ring slot gating across every packet created for this item.
pub(crate) fn finalize_equipped(build: &mut BuildSpec, item: EquippedFinalize<'_>) {
    if let Some((source, values)) = item.spirit {
        build
            .packets
            .push(spirit_packet(source, item.mod_slot, values, item.unique));
    }
    if let Some((source, augments)) = item.augments {
        if let Some(first) = build.packets.get_mut(item.start) {
            first.provenance.augments = Some(augments);
        } else {
            // Preserve augment provenance when normalization consumed every item line.
            build.packets.push(SourcePacket {
                instance_id: super::SourceInstanceId(source),
                domain: SourceDomain::Item {
                    slot: item.mod_slot,
                    is_local_section: false,
                },
                slots: Vec::new(),
                provenance: super::Provenance {
                    augments: Some(augments),
                    unique: item.unique,
                    mod_tags: Some("".into()),
                    ..Default::default()
                },
            });
        }
    }
    if let Some(marker_id) = item.corrupted_source {
        record_corruption(build, item.start, item.slot, item.ring, marker_id);
    }
    if let Some(base) = item.base {
        attach_item(
            build,
            item.start,
            base,
            item.quality,
            item.charm,
            item.unique,
        );
    }
    if item.ring.is_some() {
        for packet in &mut build.packets[item.start..] {
            packet.provenance.ring = item.ring;
        }
    }
}

fn attach_item(
    build: &mut BuildSpec,
    first: usize,
    base: &BaseItemRecord,
    quality: f64,
    charm: Option<u8>,
    unique: Option<bool>,
) {
    let packets = &mut build.packets[first..];
    let quality = quality as u16;
    if base.flask.is_some() && quality > 0 && (charm.is_none() || packets.is_empty()) {
        build.flask_quality.insert(base.id.clone(), quality);
    }
    if base.flask.is_some_and(|f| f.life > 0 || f.mana > 0)
        && let Some(unique) = unique
    {
        build.flask_unique.insert(base.id.clone(), unique);
    }
    for packet in packets {
        packet.provenance.entity_id.clone_from(&base.id);
        packet.provenance.charm = charm.map(|slot| crate::types::CharmSource {
            slot,
            quality,
            unique,
        });
    }
}

pub(crate) fn mod_slot(base: &BaseItemRecord, slot: S) -> S {
    if slot != S::WeaponOff {
        return slot;
    }
    match base.id.rsplit('/').nth(1) {
        Some("Quivers") => S::Quiver,
        Some("Shields") => S::Shield,
        Some("Foci" | "Focii") => S::Armour,
        Some("Sceptres") => S::Jewellery,
        _ => slot,
    }
}

// Like a displayed defence, the header has no affix tags of its own.
const SPIRIT: &str = "base_spirit";

fn spirit_packet(source: String, slot: S, values: Vec<f64>, unique: Option<bool>) -> SourcePacket {
    SourcePacket {
        instance_id: super::SourceInstanceId(source),
        domain: SourceDomain::Item {
            slot,
            is_local_section: false,
        },
        // Preserve duplicate properties for the same validation as native packets.
        slots: values
            .into_iter()
            .map(|v| super::global_slot(SPIRIT, v))
            .collect(),
        provenance: super::Provenance {
            unique,
            ..Default::default()
        },
    }
}

impl ResolveCtx<'_> {
    pub(super) fn resolve_sceptres(&mut self, gear: &[(S, &BaseItemRecord)]) {
        let talisman = gear
            .iter()
            .any(|(s, b)| *s == S::WeaponMain && b.id.contains("/Talismans/"));
        for &(slot, base) in gear.iter().filter(|(_, b)| b.id.contains("/Sceptres/")) {
            let belongs = |p: &SourcePacket| {
                !p.instance_id.is_squire()
                    && p.provenance.entity_id == base.id
                    && (p.domain.slot() == slot || p.domain.slot() == mod_slot(base, slot))
            };
            if talisman && slot == S::WeaponOff {
                let key = super::reservation::LORD_OF_THE_WILDS;
                let mut rarity = self
                    .out
                    .packets
                    .iter()
                    .filter(|p| belongs(p))
                    .filter_map(|p| p.provenance.unique);
                let reason = match rarity.next() {
                    _ if super::packet_sum(&self.out.packets, key) <= 0. => {
                        Some("requires_lord_of_the_wilds")
                    }
                    Some(first) if rarity.any(|v| v != first) => Some("conflicting_sceptre_rarity"),
                    Some(true) => Some("unique_sceptre_with_talisman"),
                    None => Some("missing_sceptre_rarity"),
                    Some(false) => None,
                };
                if let Some(reason) = reason {
                    self.unsup.log0(&base.id, key, reason);
                }
            }
            let mut shown = self
                .out
                .packets
                .iter()
                .filter(|p| belongs(p))
                .flat_map(|p| &p.slots)
                .filter(|s| s.stat_id == SPIRIT);
            let valid = match (shown.next(), shown.next()) {
                (Some(s), None) if s.value >= 0. && s.value.fract() == 0. => true,
                (None, _) => {
                    self.unsup.log0(&base.id, SPIRIT, "missing_sceptre_spirit");
                    false
                }
                _ => {
                    self.unsup.log0(&base.id, SPIRIT, "invalid_sceptre_spirit");
                    false
                }
            };
            // The displayed value includes local modifiers. The clipboard can
            // resolve the same wording as a global roll for an off-hand sceptre.
            self.out.packets.retain_mut(|p| {
                if !belongs(p) || p.slots.is_empty() {
                    return true;
                }
                p.slots.retain(|s| match s.stat_id.as_str() {
                    SPIRIT => valid,
                    "local_spirit" | "local_spirit_+%" | "spirit_+%" => {
                        self.out.resolved_slots += usize::from(valid);
                        false
                    }
                    _ => true,
                });
                !p.slots.is_empty()
            });
        }
    }

    pub(super) fn resolve_hand_wraps(&mut self, gear: &[(S, &BaseItemRecord)]) {
        if super::packet_sum(&self.out.packets, "ascendancy_hand_wraps") != 1. {
            return;
        }
        // Way of the Stonefist transforms equipped gloves to Fists of Stone with transformed
        // explicits. Only resolve when no untransformed gloves are equipped.
        let ok = gear
            .iter()
            .filter(|(_, b)| b.id.contains("/Gloves/"))
            .all(|(_, b)| b.id.contains("FourGlovesDexIntAscendancy"));
        if ok {
            let (_, n) = super::strip_stat_sum(&mut self.out.packets, "ascendancy_hand_wraps");
            self.out.resolved_slots += n;
        }
    }

    pub(super) fn resolve_disabled_chest(&mut self, gear: &[(S, &BaseItemRecord)]) {
        if super::packet_sum(&self.out.packets, "disable_chest_slot") != 1. {
            return;
        }
        // The Bringer of Rain disables the Body Armour slot; fail closed if any chest is equipped.
        let has_body = gear.iter().any(|(_, b)| b.id.contains("/BodyArmours/"))
            || self
                .out
                .equipped_bases
                .iter()
                .any(|(_, id)| id.contains("/BodyArmours/"))
            || self
                .out
                .item_armour_overrides
                .iter()
                .any(|o| o.1.contains("/BodyArmours/"))
            || self.out.packets.iter().any(|p| {
                !p.instance_id.is_squire()
                    && (p.provenance.entity_id.contains("/BodyArmours/")
                        || p.instance_id.0.contains("Body Armour")
                        || p.instance_id.0.contains("BodyArmour"))
            })
            || self
                .out
                .rune_slots
                .iter()
                .any(|(slot, _)| slot.starts_with("Body Armour"));
        if !has_body {
            let (_, n) = super::strip_stat_sum(&mut self.out.packets, "disable_chest_slot");
            self.out.resolved_slots += n;
        }
    }

    pub(super) fn resolve_defences(&mut self, gear: &[(S, &BaseItemRecord)]) {
        let out = &mut self.out;
        let uses_bgh_req_str = super::packet_sum(
            &out.packets,
            "armour_+_from_%_strength_requirements_from_boots_gloves_helmets",
        ) > 0.;
        let mut overrides = std::mem::take(&mut out.item_armour_overrides);
        for &(slot, base) in gear {
            let is_bgh = slot == S::Armour
                && (base.id.contains("/Boots/")
                    || base.id.contains("/Gloves/")
                    || base.id.contains("/Helmets/"));
            let a = base.armour.unwrap_or_default();
            let mut shown = [0.; 5];
            let mut quality = 0.;
            if let Some(i) = overrides.iter().position(|v| v.0 == slot && v.1 == base.id) {
                let ArmourOverride(_, _, values, ward, q) = overrides.swap_remove(i);
                shown[..4].copy_from_slice(&values);
                shown[4] = ward;
                quality = q;
                if shown.iter().chain([&q]).any(|v| !v.is_finite() || *v < 0.)
                    || base.armour.is_none() && values != [0.; 4]
                {
                    self.unsup
                        .log0(&base.id, "defences", "invalid_armour_override");
                    shown = [0.; 5];
                    quality = 0.;
                }
            }
            let mut flat = [a.armour, a.evasion, a.energy_shield, a.block, a.ward].map(f64::from);
            let mut inc = [0.; 5];
            let mut share = 0.;
            let mut req_str_inc = 0.;
            let kind = mod_slot(base, slot);
            let unique = gear.iter().filter(|(s, b)| mod_slot(b, *s) == kind).count() == 1;
            out.packets.retain_mut(|p| {
                let src = p.domain.slot();
                let id = &p.provenance.entity_id;
                if (src != kind && src != slot)
                    || p.slots.is_empty()
                    || !(id == &base.id || unique && id.is_empty())
                    || p.instance_id.is_squire()
                {
                    return true;
                }
                p.slots.retain(|s| {
                    if s.stat_id == "local_strength_requirement_+%" && s.value.is_finite() {
                        req_str_inc += s.value;
                        out.resolved_slots += 1;
                        return false;
                    }
                    if s.stat_id == "local_requirements_%_to_convert_to_strength"
                        && s.value.is_finite()
                        && (!is_bgh || !uses_bgh_req_str)
                    {
                        out.resolved_slots += 1;
                        return false;
                    }
                    if s.stat_id == "local_%_of_item_armour_granted_to_allies_in_presence"
                        && base.armour.is_some()
                        && s.value.is_finite()
                    {
                        share += s.value;
                        out.resolved_slots += 1;
                        return false;
                    }
                    let Some((fields, step)) = channels(&s.stat_id) else {
                        return true;
                    };
                    if !s.value.is_finite() || (base.armour.is_none() && fields != [4]) {
                        return true;
                    }
                    let dst = if s.stat_id.contains("_+%") {
                        &mut inc
                    } else {
                        &mut flat
                    };
                    let value =
                        step.map_or(1., |div| (f64::from(out.level) / div).floor()) * s.value;
                    for &i in fields {
                        dst[i] += value;
                    }
                    out.resolved_slots += 1;
                    false
                });
                !p.slots.is_empty()
            });
            if is_bgh && base.req_str > 0 {
                out.boots_gloves_helmet_req_str +=
                    (f64::from(base.req_str) * (1. + req_str_inc / 100.).max(0.)).floor();
            }
            for (i, d) in flat.iter_mut().enumerate() {
                let more = if i == 3 || base.armour.is_none() {
                    1.
                } else {
                    1. + quality / 100.
                };
                *d = if shown[i] > 0. {
                    shown[i]
                } else {
                    (*d * (1. + inc[i] / 100.) * more).max(0.).round()
                };
            }
            let [armour, evasion, es, block, ward] = flat;
            if base.armour.is_none() && ward == 0. {
                continue;
            }
            out.armour_movement_bp = out.armour_movement_bp.saturating_add(a.movement_speed_bp);
            out.ally_armour += armour * share / 100.;
            out.base_armour += armour;
            out.base_evasion += evasion;
            out.base_es += es;
            out.base_ward += ward;
            if kind == S::Shield {
                let (replace, n) = super::strip_stat_sum(
                    &mut out.packets,
                    "block_chance_from_equipped_shield_is_%",
                );
                out.resolved_slots += n;
                out.base_block_chance =
                    out.base_block_chance
                        .max(if replace > 0. { replace } else { block });
            }
            out.item_armour_overrides.push(ArmourOverride(
                slot,
                base.id.clone(),
                [armour, evasion, es, block],
                ward,
                quality,
            ));
        }
        for item in overrides {
            self.unsup
                .log0(item.1, "defences", "orphan_armour_override");
        }
    }
}

// Imported values are a preview. Remove those projections before resolving current equipment.
pub(crate) fn restore_rolls(build: &mut BuildSpec, unsup: &mut Vec<crate::UnsupportedEntry>) {
    build.packets.retain_mut(|p| {
        let item = &p.provenance;
        if let Some((owner, source)) = item.reflection.as_deref() {
            if owner == source
                || p.domain.slot() != S::Jewellery
                || p.instance_id.0.strip_suffix("_reflected") != Some(source.0.as_str())
            {
                unsup.log0(&p.instance_id.0, REFLECT, "invalid_ring_source");
            }
            return false;
        }
        if item
            .ring
            .is_some_and(|n| !(1..=3).contains(&n) || p.domain.slot() != S::Jewellery)
        {
            unsup.log0(&p.instance_id.0, "ring", "invalid_ring_source");
            return false;
        }
        let rolls = std::mem::take(&mut p.provenance.rolls);
        if !rolls.is_empty() {
            if p.domain.slot() == S::Unknown
                || rolls.len() != p.slots.len()
                || !rolls.iter().all(|v| v.is_finite())
            {
                unsup.log0(&p.instance_id.0, "rolls", "invalid_item_rolls");
                return false;
            }
            for (s, v) in p.slots.iter_mut().zip(rolls) {
                s.value = v;
            }
        }
        true
    });
}

const REFLECT: &str = "local_ring_duplicate_other_ring";

// Only the two original rings can reflect one another. The third ring has no opposite.
fn reflect_ring(build: &mut BuildSpec, preview: bool) {
    let packets = &mut build.packets;
    let mut markers = packets.iter().enumerate().filter_map(|(i, p)| {
        let n @ (1 | 2) = p.provenance.ring? else {
            return None;
        };
        matches!(&p.slots[..], [s] if s.stat_id == REFLECT && s.value == 1.).then_some((i, n, p))
    });
    let (Some((index, slot, owner)), None) = (markers.next(), markers.next()) else {
        return;
    };
    let rings = build
        .equipped_bases
        .iter()
        .filter(|(s, id)| *s == S::Jewellery && id.contains("/Rings/"));
    let equipped = |p: &SourcePacket| rings.clone().any(|(_, id)| id == &p.provenance.entity_id);
    if !equipped(owner) || rings.clone().count() < 2 {
        return;
    }
    let mut copies = Vec::new();
    for src in packets
        .iter()
        .filter(|p| p.provenance.ring == Some(3 - slot) && equipped(p))
    {
        let mut copy = src.clone();
        copy.provenance.reflection = Some(Box::new((
            owner.instance_id.clone(),
            src.instance_id.clone(),
        )));
        copy.provenance.ring = Some(slot);
        copy.provenance
            .entity_id
            .clone_from(&owner.provenance.entity_id);
        copy.instance_id.0.push_str("_reflected");
        copies.push(copy);
    }
    if !preview && !copies.is_empty() {
        packets.remove(index);
        build.resolved_slots += 1;
    }
    packets.extend(copies);
}

pub(crate) fn scalable(pack: &GamePack, id: &str) -> bool {
    pack.stats
        .binary_search_by(|row| row.id.as_str().cmp(id))
        .is_ok_and(|i| !pack.stats[i].unscalable)
}

pub(crate) fn scale_item(pack: &GamePack, packet: &mut SourcePacket, pct: f64, preview: bool) {
    scale_item_filtered(pack, packet, pct, preview, false);
}

fn scale_item_filtered(
    pack: &GamePack,
    packet: &mut SourcePacket,
    pct: f64,
    preview: bool,
    skip_local_defences: bool,
) {
    if pct == 0. {
        return;
    }
    if preview {
        packet.provenance.rolls = packet.slots.iter().map(|s| s.value).collect();
    }
    for s in &mut packet.slots {
        if skip_local_defences && channels(&s.stat_id).is_some() {
            continue;
        }
        if scalable(pack, &s.stat_id) {
            let v = s.value * (100. + pct).max(0.) / 100.;
            s.value = if s.value.fract() == 0. { v.trunc() } else { v };
        }
    }
}

pub(crate) fn item_bonuses(pack: &GamePack, build: &mut BuildSpec, preview: bool) {
    reflect_ring(build, preview);
    let (mut rings, mut amulet, mut quiver, mut focus, mut archery) = ([0.; 3], 0., 0., 0., false);
    let mut effect = |stat: &str, v: f64| {
        match stat {
            "equipped_ring1_effect_of_bonuses_+%" => rings[0] += v,
            "equipped_ring2_effect_of_bonuses_+%" => rings[1] += v,
            "equipped_rings_effect_of_bonuses_+%" => rings[2] += v,
            "equipped_amulet_effect_of_bonuses_+%" => amulet += v,
            "equipped_jewellery_effect_of_bonuses_+%" => {
                rings[2] += v;
                amulet += v;
            }
            "keystone_arcane_archery" if v == 1. => archery = true,
            "quiver_mod_effect_+%" => quiver += v,
            "focus_mod_effect_+%" => focus += v,
            _ => return false,
        }
        true
    };
    if preview {
        for id in &build.allocated_passives {
            if let Some(node) = pack.passive(*id) {
                for (stat, v) in &node.stats {
                    effect(stat, f64::from(*v));
                }
            }
        }
    }
    build.packets.retain_mut(|p| {
        if p.slots.is_empty()
            || p.instance_id.is_squire()
            || matches!(p.domain, SourceDomain::Skill { .. })
        {
            return true;
        }
        p.slots.retain(|s| {
            let applied = effect(&s.stat_id, s.value);
            build.resolved_slots += usize::from(applied && !preview);
            preview || !applied
        });
        !p.slots.is_empty()
    });
    if rings == [0.; 3] && amulet == 0. && quiver == 0. && focus == 0. && !archery {
        return;
    }
    let off_quiver = quiver != 0.
        && build
            .equipped_bases
            .iter()
            .any(|(s, id)| *s == S::WeaponOff && id.contains("/Quivers/"));
    let off_focus = focus != 0.
        && build
            .equipped_bases
            .iter()
            .any(|(s, id)| *s == S::WeaponOff && (id.contains("/Foci/") || id.contains("/Focii/")));
    for p in &mut build.packets {
        if p.instance_id.is_squire() {
            continue;
        }
        let item = &p.provenance;
        let is_focus = item.entity_id.contains("/Foci/")
            || item.entity_id.contains("/Focii/")
            || (off_focus && p.domain.slot() == S::WeaponOff && item.entity_id.is_empty());
        let pct = match p.domain.slot() {
            S::Jewellery if item.ring.is_some() || item.entity_id.contains("/Rings/") => {
                rings[2]
                    + match item.ring {
                        Some(1) => rings[0],
                        Some(2) => rings[1],
                        _ => 0.,
                    }
            }
            S::Jewellery if item.entity_id.contains("/Amulets/") => amulet,
            S::Quiver => quiver,
            S::WeaponOff if off_quiver => quiver,
            S::Armour | S::WeaponOff if is_focus => focus,
            S::WeaponMain | S::WeaponOff if archery && item.entity_id.contains("/Wands/") => -50.,
            _ => continue,
        };
        scale_item_filtered(pack, p, pct, preview, is_focus);
    }
}
