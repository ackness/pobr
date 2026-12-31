//! Affinity thresholds refer to distinct equipped items, never to the number of matching lines.
use super::{
    BTreeMap, ResolveCtx, SlotKind as S, SourcePacket, UnsupLog, global_slot, is_player_jewel,
};
use crate::pack::Affinities;

fn bounds(rules: &Affinities, packet: &SourcePacket, required: u32) -> [u32; 2] {
    // Check both tags on one modifier before combining different lines from the same item.
    let eligible = |mask: u32| if mask & required == required { mask } else { 0 };
    if let Some(tags) = &packet.provenance.mod_tags {
        let mask = tags
            .split(',')
            .filter_map(|s| rules.tags.get(s.trim()))
            .fold(0, |a, b| a | b);
        return [eligible(mask); 2];
    }
    packet
        .slots
        .iter()
        .filter_map(|s| rules.modifiers.get(&s.stat_id))
        .filter_map(|groups| match packet.provenance.unique {
            Some(unique) => groups[usize::from(unique)],
            None => groups
                .iter()
                .flatten()
                .copied()
                .reduce(|[a, b], [c, d]| [a & c, b | d]),
        })
        .fold([0; 2], |[a, b], [lo, hi]| {
            [a | eligible(lo), b | eligible(hi)]
        })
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
                    .entry((super::equipment::mod_slot(base, *slot), id))
                    .or_insert_with(Equipped::default)
                    .copies += 1;
            }
        }
        for p in &self.out.packets {
            let src = &p.provenance;
            let key = (p.domain.slot(), &src.entity_id);
            if let Some(piece) = equipped.get_mut(&key)
                && !p.instance_id.is_squire()
            {
                let [lo, hi] = bounds(&self.pack.affinities, p, required);
                let item = piece.tags.entry(src.ring).or_default();
                item[0] |= lo;
                item[1] |= hi;
            }
        }
        equipped.into_values().collect()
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
