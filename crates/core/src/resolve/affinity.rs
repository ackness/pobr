//! Affinity thresholds refer to distinct equipped items, never to the number of matching lines.
use std::collections::BTreeSet;

use super::{
    BTreeMap, BaseItemRecord, GamePack, ResolveCtx, SlotKind as S, SourcePacket, UnsupLog,
    equipment, global_slot, is_player_jewel,
};
use crate::pack::Affinities;

fn eligible(mask: u32, required: u32) -> u32 {
    if mask & required == required { mask } else { 0 }
}

fn slot_fallback_bounds(
    rules: &Affinities,
    stat_id: &str,
    unique: Option<bool>,
    required: u32,
) -> Option<[u32; 2]> {
    let groups = rules.modifiers.get(stat_id)?;
    let [lo, hi] = match unique {
        Some(unique) => groups[usize::from(unique)]?,
        None => groups
            .iter()
            .flatten()
            .copied()
            .reduce(|[a, b], [c, d]| [a & c, b | d])?,
    };
    Some([eligible(lo, required), eligible(hi, required)])
}

fn bounds(rules: &Affinities, packet: &SourcePacket, required: u32) -> [u32; 2] {
    // Check both tags on one modifier before combining different lines from the same item.
    if let Some(tags) = &packet.provenance.mod_tags {
        let mask = tags
            .split(',')
            .filter_map(|s| rules.tags.get(s.trim()))
            .fold(0, |a, b| a | b);
        return [eligible(mask, required); 2];
    }
    packet
        .slots
        .iter()
        .filter_map(|s| slot_fallback_bounds(rules, &s.stat_id, packet.provenance.unique, required))
        .fold([0; 2], |[a, b], [lo, hi]| [a | lo, b | hi])
}

fn canon_companion(id: &str) -> &str {
    match id {
        "local_spirit" => "base_spirit_from_equipment",
        "local_accuracy_rating" => "accuracy_rating",
        "wand_mod_all_spell_damage_+%_final" | "staff_mod_all_spell_damage_+%_final" => {
            "foci_mod_all_spell_damage_+%_final"
        }
        _ => crate::clipboard::canonical_stat(id),
    }
}

fn is_weapon_only_local_stat(id: &str) -> bool {
    matches!(
        id,
        "local_physical_damage_+%"
            | "local_attack_speed_+%"
            | "local_critical_strike_chance"
            | "local_critical_strike_chance_+%"
            | "local_critical_strike_multiplier_+"
            | "local_accuracy_rating"
            | "local_weapon_range_+"
            | "local_+%_weapon_range"
    ) || id.starts_with("local_minimum_added_")
        || id.starts_with("local_maximum_added_")
}

fn local_stat_fits_base(stat_id: &str, base: &BaseItemRecord) -> bool {
    if equipment::channels(stat_id).is_some() {
        return base.armour.is_some();
    }
    if matches!(stat_id, "local_spirit" | "local_spirit_+%") {
        return equipment::item_category(&base.id) == Some(equipment::ItemCategory::Sceptre);
    }
    if is_weapon_only_local_stat(stat_id) {
        return base.weapon.is_some();
    }
    true
}

fn is_wegame_enchant(packet: &SourcePacket) -> bool {
    packet.instance_id.0.starts_with("wg_item:") && packet.instance_id.0.contains(":enchant:")
}

fn is_rune_packet(packet: &SourcePacket) -> bool {
    let id = &packet.instance_id.0;
    id.contains(":rune:") || id.ends_with("_rune") || id.contains("_rune_")
}

#[derive(Debug)]
pub(crate) struct ModAffinityIndex {
    mods_by_stat: BTreeMap<String, Vec<(usize, i32, i32)>>,
    unique_mods_by_stat: BTreeMap<String, Vec<(usize, i32, i32)>>,
    csd_stats: BTreeSet<String>,
    cancellable: BTreeSet<String>,
    unique_cancellable: BTreeSet<String>,
}

fn stat_aliases(sid: &str, base: &BaseItemRecord) -> &'static [&'static str] {
    if sid == "local_accuracy_rating" && base.weapon.is_some() {
        &["accuracy_rating"]
    } else if sid == "foci_mod_all_spell_damage_+%_final" && base.id.contains("/Weapons/") {
        &[
            "wand_mod_all_spell_damage_+%_final",
            "staff_mod_all_spell_damage_+%_final",
        ]
    } else {
        &[]
    }
}

impl ModAffinityIndex {
    pub(crate) fn new(pack: &GamePack) -> Self {
        let base_implicits: BTreeSet<&str> = pack
            .base_items
            .iter()
            .flat_map(|b| b.implicit_mods.iter().map(String::as_str))
            .collect();
        let mut mods_by_stat: BTreeMap<String, Vec<(usize, i32, i32)>> = BTreeMap::new();
        let (mut neg, mut pos) = (BTreeSet::new(), BTreeSet::new());
        for (mod_idx, m) in pack.mods.iter().enumerate() {
            for s in &m.stats {
                if s.min < 0 {
                    neg.insert(canon_companion(&s.stat_id).to_owned());
                }
                if s.max > 0 {
                    pos.insert(canon_companion(&s.stat_id).to_owned());
                }
            }
            if (m.domain == 1 && m.generation_type != 3) || base_implicits.contains(m.id.as_str()) {
                for s in &m.stats {
                    mods_by_stat
                        .entry(s.stat_id.clone())
                        .or_default()
                        .push((mod_idx, s.min, s.max));
                }
            }
        }
        let cancellable: BTreeSet<String> = neg.intersection(&pos).cloned().collect();
        let mut unique_mods_by_stat: BTreeMap<String, Vec<(usize, i32, i32)>> = BTreeMap::new();
        for (um_idx, m) in pack.affinities.unique_mods.iter().enumerate() {
            for &(ref stat_id, min, max) in &m.stats {
                if min < 0 {
                    neg.insert(canon_companion(stat_id).to_owned());
                }
                if max > 0 {
                    pos.insert(canon_companion(stat_id).to_owned());
                }
                unique_mods_by_stat
                    .entry(stat_id.clone())
                    .or_default()
                    .push((um_idx, min, max));
            }
        }
        let unique_cancellable = neg.intersection(&pos).cloned().collect();
        let csd_stats = pack
            .csd
            .iter()
            .filter(|rec| {
                rec.branches
                    .iter()
                    .any(|b| !b.template.is_empty() && !b.template.starts_with("[DNT"))
            })
            .flat_map(|rec| rec.ids.iter().cloned())
            .collect();
        Self {
            mods_by_stat,
            unique_mods_by_stat,
            csd_stats,
            cancellable,
            unique_cancellable,
        }
    }

    fn candidate_entries(&self, sid: &str, base: &BaseItemRecord) -> Vec<(usize, i32, i32)> {
        let mut out = self.mods_by_stat.get(sid).cloned().unwrap_or_default();
        for &alt in stat_aliases(sid, base) {
            if let Some(entries) = self.mods_by_stat.get(alt) {
                out.extend_from_slice(entries);
            }
        }
        out
    }

    #[allow(clippy::too_many_arguments)]
    fn unique_stat_bounds(
        &self,
        pack: &GamePack,
        base: &BaseItemRecord,
        sid: &str,
        value: f64,
        present_canon: &BTreeSet<&str>,
        allow_companion_prune: bool,
        incursion_limb: bool,
        is_wegame_item: bool,
        required: u32,
    ) -> Option<[u32; 2]> {
        let rules = &pack.affinities;
        let fallback = slot_fallback_bounds(rules, sid, Some(true), required)?;
        if fallback[0] == fallback[1] {
            return Some(fallback);
        }
        let canon_sid = canon_companion(sid);
        let sign_ok = |min: i32, max: i32| !(value > 0. && max <= 0) && !(value < 0. && min >= 0);
        let companion_ok = |stat_id: &str, min: i32, max: i32| {
            let ms_canon = canon_companion(stat_id);
            ms_canon == canon_sid
                || (min <= 0 && 0 <= max)
                || !self.csd_stats.contains(stat_id)
                || self.unique_cancellable.contains(ms_canon)
                || present_canon.contains(ms_canon)
        };
        let mut cands: Option<[u32; 2]> = None;
        let mut push = |mask: u32| {
            cands = Some(match cands {
                Some([a, b]) => [a & mask, b | mask],
                None => [mask, mask],
            });
        };
        if !incursion_limb {
            for id in std::iter::once(sid).chain(stat_aliases(sid, base).iter().copied()) {
                let Some(entries) = self.unique_mods_by_stat.get(id) else {
                    continue;
                };
                for &(um_idx, min, max) in entries {
                    let um = &rules.unique_mods[um_idx];
                    if !sign_ok(min, max)
                        || !um
                            .stats
                            .iter()
                            .all(|(s, _, _)| local_stat_fits_base(s, base))
                    {
                        continue;
                    }
                    if allow_companion_prune
                        && !um.stats.iter().all(|(s, mn, mx)| companion_ok(s, *mn, *mx))
                    {
                        continue;
                    }
                    push(um.tags);
                }
            }
        }
        for (mod_idx, min, max) in self.candidate_entries(sid, base) {
            let m = &pack.mods[mod_idx];
            // WeGame separates corrupted enchants into `:enchant` packets; untagged non-WeGame
            // unique items may mix `generation_type == 5` enchants in with explicit/implicit lines.
            let extra_ok = base.implicit_mods.contains(&m.id)
                || (!is_wegame_item && m.domain == 1 && m.generation_type == 5);
            if !extra_ok
                || !sign_ok(min, max)
                || !m
                    .stats
                    .iter()
                    .all(|ms| local_stat_fits_base(&ms.stat_id, base))
            {
                continue;
            }
            if allow_companion_prune
                && !m
                    .stats
                    .iter()
                    .all(|ms| companion_ok(&ms.stat_id, ms.min, ms.max))
            {
                continue;
            }
            let Some(mask) = m.affinity_tags else {
                return Some(fallback);
            };
            push(mask);
        }
        Some(
            cands
                .map(|[lo, hi]| [eligible(lo, required), eligible(hi, required)])
                .unwrap_or(fallback),
        )
    }

    fn item_bounds<'b>(
        &self,
        pack: &GamePack,
        base: &BaseItemRecord,
        packets: &[&'b SourcePacket],
        incomplete_owners: &BTreeSet<&str>,
        required: u32,
    ) -> [u32; 2] {
        let rules = &pack.affinities;
        let non_sceptre_weapon = base.id.contains("/Weapons/")
            && equipment::item_category(&base.id) != Some(equipment::ItemCategory::Sceptre);
        let normalize_id = |id: &'b str| -> &'b str {
            if non_sceptre_weapon {
                equipment::non_sceptre_weapon_spirit_stat(id).unwrap_or(id)
            } else {
                id
            }
        };
        let allow_companion_prune = !packets.iter().any(|p| {
            crate::augments::packet_item_owner(&p.instance_id.0)
                .is_some_and(|owner| incomplete_owners.contains(owner))
        });
        let mut present_canon = BTreeSet::new();
        let mut has_spirit_header = false;
        for p in packets {
            if p.slots.iter().any(|s| s.stat_id == "base_spirit") {
                has_spirit_header = true;
            }
            if !is_wegame_enchant(p)
                && (p.provenance.mod_tags.is_none()
                    || (p.provenance.mod_tags.as_deref() == Some("") && !is_rune_packet(p)))
            {
                for s in &p.slots {
                    present_canon.insert(canon_companion(normalize_id(&s.stat_id)));
                }
            }
        }
        if has_spirit_header {
            present_canon.insert(canon_companion("local_spirit"));
            present_canon.insert(canon_companion("local_spirit_+%"));
        }
        let incursion_limb =
            base.id.contains("/Incursion/Arm") || base.id.contains("/Incursion/Leg");

        let mut acc = [0u32; 2];
        for p in packets {
            if p.provenance.mod_tags.is_some() {
                let [lo, hi] = bounds(rules, p, required);
                acc[0] |= lo;
                acc[1] |= hi;
                continue;
            }
            let enchant = is_wegame_enchant(p);
            let unique_index =
                !enchant && p.provenance.unique == Some(true) && !rules.unique_mods.is_empty();
            let non_unique_index =
                pack.has_mod_affinity_tags() && (enchant || p.provenance.unique == Some(false));
            if !unique_index && !non_unique_index {
                let [lo, hi] = bounds(rules, p, required);
                acc[0] |= lo;
                acc[1] |= hi;
                continue;
            }
            if unique_index {
                let is_wegame_item = p.instance_id.0.starts_with("wg_item:");
                for s in &p.slots {
                    let sid = normalize_id(&s.stat_id);
                    if let Some([lo, hi]) = self.unique_stat_bounds(
                        pack,
                        base,
                        sid,
                        s.value,
                        &present_canon,
                        allow_companion_prune,
                        incursion_limb,
                        is_wegame_item,
                        required,
                    ) {
                        acc[0] |= lo;
                        acc[1] |= hi;
                    }
                }
                continue;
            }
            for s in &p.slots {
                let sid = normalize_id(&s.stat_id);
                let canon_sid = canon_companion(sid);
                let entries = self.candidate_entries(sid, base);
                let cands = entries
                    .iter()
                    .filter(|&&(mod_idx, min, max)| {
                        let m = &pack.mods[mod_idx];
                        let source_ok = if enchant {
                            m.domain == 1 && m.generation_type == 5
                        } else if incursion_limb {
                            base.implicit_mods.contains(&m.id)
                        } else {
                            (m.domain == 1 && m.generation_type != 3)
                                || base.implicit_mods.contains(&m.id)
                        };
                        if !source_ok
                            || (s.value > 0. && max <= 0)
                            || (s.value < 0. && min >= 0)
                            || !m
                                .stats
                                .iter()
                                .all(|ms| local_stat_fits_base(&ms.stat_id, base))
                        {
                            return false;
                        }
                        if enchant || !allow_companion_prune {
                            return true;
                        }
                        m.stats.iter().all(|ms| {
                            let ms_canon = canon_companion(&ms.stat_id);
                            ms_canon == canon_sid
                                || (ms.min <= 0 && 0 <= ms.max)
                                || !self.csd_stats.contains(ms.stat_id.as_str())
                                || self.cancellable.contains(ms_canon)
                                || present_canon.contains(ms_canon)
                        })
                    })
                    .map(|&(mod_idx, _, _)| {
                        let mask = pack.mods[mod_idx].affinity_tags.unwrap_or(0);
                        [mask; 2]
                    })
                    .reduce(|[a, b], [c, d]| [a & c, b | d]);
                let Some([lo, hi]) = cands
                    .map(|[lo, hi]| [eligible(lo, required), eligible(hi, required)])
                    .or_else(|| slot_fallback_bounds(rules, sid, p.provenance.unique, required))
                else {
                    continue;
                };
                acc[0] |= lo;
                acc[1] |= hi;
            }
        }
        acc
    }
}

#[derive(Default)]
struct Equipped {
    copies: usize,
    tags: BTreeMap<Option<u8>, [u32; 2]>,
}

impl Equipped {
    fn count(&self, tag: u32, bound: usize) -> usize {
        let n = self.tags.values().filter(|v| v[bound] & tag != 0).count();
        // Removing a base alone can leave more tagged ring positions than copies.
        if bound == 0 {
            n.saturating_sub(self.tags.len().saturating_sub(self.copies))
        } else {
            n.min(self.copies)
        }
    }
}

impl ResolveCtx<'_> {
    fn equipped_tags(&self, required: u32) -> Vec<Equipped> {
        let mut equipped = BTreeMap::new();
        for (slot, id) in &self.out.equipped_bases {
            if !matches!(slot, S::Flask | S::Charm | S::Jewel | S::Unknown)
                && let Some(base) = self.pack.base_item(id)
            {
                equipped
                    .entry((equipment::mod_slot(base, *slot), id))
                    .or_insert_with(|| {
                        (
                            base,
                            Equipped::default(),
                            BTreeMap::<Option<u8>, Vec<&SourcePacket>>::new(),
                        )
                    })
                    .1
                    .copies += 1;
            }
        }
        for p in &self.out.packets {
            let src = &p.provenance;
            let key = (p.domain.slot(), &src.entity_id);
            if let Some((_, _, by_ring)) = equipped.get_mut(&key)
                && !p.instance_id.is_squire()
            {
                by_ring.entry(src.ring).or_default().push(p);
            }
        }
        let has_mod_tags = self.pack.has_mod_affinity_tags();
        let has_unique_mods = !self.pack.affinities.unique_mods.is_empty();
        let needs_mod_index = (has_mod_tags || has_unique_mods)
            && equipped.values().any(|(_, _, by_ring)| {
                by_ring.values().flat_map(|pkts| pkts.iter()).any(|p| {
                    p.provenance.mod_tags.is_none()
                        && ((has_mod_tags
                            && (is_wegame_enchant(p) || p.provenance.unique == Some(false)))
                            || (has_unique_mods
                                && !is_wegame_enchant(p)
                                && p.provenance.unique == Some(true)))
                })
            });
        let mod_index = needs_mod_index.then(|| {
            self.mod_affinity_index
                .get_or_init(|| ModAffinityIndex::new(self.pack))
        });
        let incomplete_owners: BTreeSet<&str> = self
            .out
            .import_unsupported
            .iter()
            .filter(|u| {
                matches!(
                    u.reason.as_str(),
                    "unmatched_item_line" | "ambiguous_item_line"
                )
            })
            .filter_map(|u| crate::augments::packet_item_owner(&u.instance_id.0))
            .collect();
        equipped
            .into_values()
            .map(|(base, mut piece, by_ring)| {
                for (ring, pkts) in by_ring {
                    let [lo, hi] = match mod_index {
                        Some(index) => {
                            index.item_bounds(self.pack, base, &pkts, &incomplete_owners, required)
                        }
                        None => pkts
                            .iter()
                            .map(|p| bounds(&self.pack.affinities, p, required))
                            .fold([0; 2], |[a, b], [lo, hi]| [a | lo, b | hi]),
                    };
                    piece.tags.insert(ring, [lo, hi]);
                }
                piece
            })
            .collect()
    }

    pub(super) fn resolve_resistance_mod_counts(&mut self) {
        let tags = &self.pack.affinities.tags;
        let Some(&resistance) = tags.get("resistance") else {
            return;
        };
        let pair = |slot: &crate::StatSlot| match slot.stat_id.as_str() {
            _ if slot.is_local => None,
            "cold_and_lightning_resist_+_per_equipped_item_with_a_fire_resistance_mod" => {
                Some(("fire", "cold_and_lightning_damage_resistance_%"))
            }
            "fire_and_lightning_resist_+_per_equipped_item_with_a_cold_resistance_mod" => {
                Some(("cold", "fire_and_lightning_damage_resistance_%"))
            }
            "fire_and_cold_resist_+_per_equipped_item_with_a_lightning_resistance_mod" => {
                Some(("lightning", "fire_and_cold_damage_resistance_%"))
            }
            _ => None,
        };
        let applies =
            |p: &SourcePacket| p.domain.slot() == S::Jewellery && !p.instance_id.is_squire();
        if !self
            .out
            .packets
            .iter()
            .filter(|p| applies(p))
            .flat_map(|p| &p.slots)
            .any(|s| pair(s).is_some())
        {
            return;
        }
        let equipped = self.equipped_tags(resistance);
        for packet in self.out.packets.iter_mut().filter(|p| applies(p)) {
            packet.slots.retain_mut(|s| {
                let Some((element, grant)) = pair(s) else {
                    return true;
                };
                let Some(&tag) = tags.get(element) else {
                    return true;
                };
                let count = |idx| {
                    equipped
                        .iter()
                        .map(|piece| piece.count(tag, idx))
                        .sum::<usize>()
                };
                let n = count(0);
                if n != count(1) {
                    self.unsup.log(
                        &packet.instance_id.0,
                        &s.stat_id,
                        s.value,
                        "ambiguous_affinity_tags",
                    );
                    return false;
                }
                *s = global_slot(grant, s.value * n as f64);
                true
            });
        }
    }

    pub(super) fn resolve_affinities(&mut self) {
        let rules = &self.pack.affinities;
        let mut selected = BTreeMap::new();
        self.out.packets.retain(|p| {
            if !is_player_jewel(p) {
                return true;
            }
            // Older imports stored all tiers as unconditional bonuses and lost the selection.
            if p.instance_id.0.starts_with("import_named_grant_") {
                self.unsup
                    .log0(&p.instance_id.0, "affinity", "missing_affinity_selection");
                return false;
            }
            for s in &p.slots {
                if let Some((id, _)) = rules.choices.get_key_value(&s.stat_id) {
                    *selected.entry(id).or_insert(0) += 1;
                }
            }
            true
        });
        if selected.is_empty() {
            return;
        }
        let equipped = self.equipped_tags(0);
        let b = &mut self.out;
        b.packets.retain_mut(|p| {
            if !is_player_jewel(p) || p.slots.is_empty() {
                return true;
            }
            let mut bonuses = vec![];
            p.slots.retain(|s| {
                let Some(choices) = rules.choices.get(&s.stat_id) else {
                    return true;
                };
                let key = s.value as u16;
                let mut issue = |reason| {
                    self.unsup
                        .log(&p.instance_id.0, &s.stat_id, s.value, reason)
                };
                let Some(grant) = choices
                    .get(&key)
                    .filter(|_| f64::from(key) == s.value && selected[&s.stat_id] == 1)
                else {
                    issue("invalid_affinity_selection");
                    return false;
                };
                let count = |idx: usize| {
                    equipped
                        .iter()
                        .map(|piece| piece.count(grant.tag, idx))
                        .sum::<usize>()
                        .min(grant.stats.len())
                };
                let n = count(0);
                if n != count(1) {
                    issue("ambiguous_affinity_tags");
                } else if n == 0 {
                    self.trace
                        .record(&p.instance_id.0, || super::SourceRoute::JewelAffinity);
                    b.resolved_slots += 1;
                }
                bonuses.extend(
                    grant.stats[..n]
                        .iter()
                        .map(|(id, v)| global_slot(id, f64::from(*v))),
                );
                false
            });
            p.slots.extend(bonuses);
            !p.slots.is_empty()
        });
    }
}
