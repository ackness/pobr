//! Affinity thresholds refer to distinct equipped items, never to the number of matching lines.
use super::{BTreeMap, ResolveCtx, SlotKind as S, SourcePacket, UnsupLog, global_slot};
use crate::pack::Affinities;

impl Affinities {
    fn bounds(&self, packet: &SourcePacket) -> [u32; 2] {
        if let Some(tags) = &packet.provenance.mod_tags {
            let mask = tags
                .split(',')
                .filter_map(|s| self.tags.get(s.trim()))
                .fold(0, |a, b| a | b);
            return [mask; 2];
        }
        packet
            .slots
            .iter()
            .filter_map(|s| self.modifiers.get(&s.stat_id))
            .filter_map(|groups| match packet.provenance.unique {
                Some(unique) => groups[usize::from(unique)],
                None => groups
                    .iter()
                    .flatten()
                    .copied()
                    .reduce(|[a, b], [c, d]| [a & c, b | d]),
            })
            .fold([0; 2], |[a, b], [lo, hi]| [a | lo, b | hi])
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
    fn equipped_tags(&self) -> Vec<Equipped> {
        let mut equipped = BTreeMap::new();
        for (slot, id) in &self.out.equipped_bases {
            if !matches!(slot, S::Flask | S::Charm | S::Jewel | S::Unknown)
                && let Some(base) = self.pack.base_item(id)
            {
                equipped
                    .entry((base.mod_slot(*slot), id))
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
                let [lo, hi] = self.pack.affinities.bounds(p);
                let item = piece.tags.entry(src.ring).or_default();
                item[0] |= lo;
                item[1] |= hi;
            }
        }
        equipped.into_values().collect()
    }

    pub(super) fn resolve_affinities(&mut self) {
        let rules = &self.pack.affinities;
        let is_jewel = |p: &SourcePacket| p.domain.slot() == S::Jewel && !p.instance_id.is_squire();
        let mut selected = BTreeMap::new();
        self.out.packets.retain(|p| {
            if !is_jewel(p) {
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
        let equipped = self.equipped_tags();
        let b = &mut self.out;
        b.packets.retain_mut(|p| {
            if !is_jewel(p) || p.slots.is_empty() {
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
