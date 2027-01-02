//! Resolve allocations, overrides, and grants scoped to the current passive tree.
use std::collections::{BTreeMap, BTreeSet};

use super::jewels::{Jewels, Sockets, ZAROKH, is_sinister_socket, is_voices_socket, valid_sockets};
use super::{
    Cadigan, GamePack, ResolveCtx, SourceDomain, SourceRoute, StatSlot, UnsupLog, UnsupportedEntry,
    equipment, global_slot, is_class_start_passive, is_decorative_mastery_passive, jewel_effect,
};

fn dedup_node_overrides<T: PartialEq>(
    items: impl IntoIterator<Item = (u32, T)>,
    (pfx, stat_pfx, dup_r, conf_r): (&str, &str, &str, &str),
    unsup: &mut Vec<UnsupportedEntry>,
) -> BTreeMap<u32, Option<T>> {
    let mut acc = BTreeMap::<u32, (T, Option<&str>)>::new();
    for (gid, val) in items {
        if let Some((first, reason)) = acc.get_mut(&gid) {
            // A conflict takes precedence over any identical copies.
            if *first != val {
                *reason = Some(conf_r);
            } else {
                reason.get_or_insert(dup_r);
            }
        } else {
            acc.insert(gid, (val, None));
        }
    }
    acc.into_iter()
        .map(|(gid, (val, reason))| {
            if let Some(reason) = reason {
                unsup.log(
                    format!("{pfx}:{gid}"),
                    format!("{stat_pfx}:{gid}"),
                    f64::from(gid),
                    reason,
                );
            }
            (gid, reason.is_none().then_some(val))
        })
        .collect()
}

fn passive_error(pack: &GamePack, id: u32) -> Option<&'static str> {
    match pack.passive(id) {
        None => Some("unknown_passive_graph_id"),
        Some(n) if is_decorative_mastery_passive(n) => Some("unallocatable_passive"),
        Some(_) => None,
    }
}

// Campaign rewards and class starts do not count as passive skills in radius.
fn tree_skill(n: &crate::PassiveNodeRecord) -> bool {
    !n.is_keystone
        && !n.is_jewel_socket
        && n.ascendancy.is_none()
        && !n.id.starts_with("QuestFlagRewardPassive")
        && !is_class_start_passive(n)
}

impl<'a> ResolveCtx<'a> {
    fn apply_anoints(
        &mut self,
        allocated: &BTreeSet<u32>,
        sockets: &Sockets,
        nodes: &mut Vec<u32>,
    ) {
        let pack = self.pack;
        let mut seen = allocated.clone();
        let valid = valid_sockets(
            pack,
            &self.out.socketed_jewel_anoints,
            "socket_jewel_anoint",
            self.unsup,
        );
        for (socket, mut grants) in std::mem::take(&mut self.out.socketed_jewel_anoints) {
            grants.retain(|&id| {
                let Some(reason) = passive_error(pack, id) else {
                    return true;
                };
                self.unsup.log(
                    format!("socket_jewel_anoint:{socket}:{id}"),
                    format!("passive_graph_id:{id}"),
                    f64::from(id),
                    reason,
                );
                false
            });
            if !valid.contains(&socket) || !sockets.enabled(socket, allocated) {
                continue;
            }
            if pack.passive(socket).is_some_and(is_sinister_socket)
                && !sockets.active.contains(&socket)
            {
                // An anoint without item packets cannot prove non-unique rarity.
                self.unsup.log0(
                    format!("socket_jewel_anoint:{socket}"),
                    "jewel",
                    "invalid_sinister_jewel",
                );
                continue;
            }
            if self.trace.0.is_some() && !grants.is_empty() {
                self.trace.record(&format!("socket_jewel:{socket}"), || {
                    SourceRoute::JewelAnoint
                });
            }
            nodes.extend(grants.into_iter().filter(|&id| seen.insert(id)));
        }
    }

    fn radius_bonuses(
        &mut self,
        allocated_set: &BTreeSet<u32>,
        unique: &[u32],
        sockets: &Sockets,
        non_unique_radius_pct: f64,
    ) -> (BTreeMap<u32, f64>, Vec<StatSlot>) {
        let pack = self.pack;
        // Effect modifiers also scale anointed nodes. Flat grants count allocated nodes only.
        let mut radius_bonus = BTreeMap::<u32, f64>::new();
        let mut rj_slots = Vec::new();
        for &(sock_gid, radius, notable_only, ref sid, val) in &self.out.radius_jewel_grants {
            if !sockets.enabled(sock_gid, allocated_set) {
                continue;
            }
            if pack.passive(sock_gid).is_some_and(is_sinister_socket) {
                if !sockets.active.contains(&sock_gid) {
                    // A radius grant without item packets cannot prove non-unique rarity.
                    self.unsup.log0(
                        format!("radius_jewel:{sock_gid}"),
                        "jewel",
                        "invalid_sinister_jewel",
                    );
                }
                continue;
            }
            let missing = |u: &mut Vec<UnsupportedEntry>| {
                u.log(
                    format!("radius_jewel:{sock_gid}"),
                    sid,
                    val,
                    "missing_passive_positions",
                );
            };
            let Some((x, y)) = pack.passive(sock_gid).and_then(|n| n.pos) else {
                missing(self.unsup);
                continue;
            };
            let scope = jewel_effect(sid);
            let scales = scope.is_some();
            let notable_only = scope.unwrap_or(notable_only);
            let is_unique = self.out.unique_radius_jewel_sockets.contains(&sock_gid)
                || self.out.socketed_jewels.iter().any(|(g, pkts)| {
                    *g == sock_gid && pkts.iter().any(|p| p.provenance.unique == Some(true))
                });
            let r = if !is_unique && non_unique_radius_pct != 0. {
                (f64::from(radius) * (1. + non_unique_radius_pct / 100.).max(0.)).round() as i64
            } else {
                i64::from(radius)
            };
            let mut count = 0u32;
            let mut incomplete = false;
            for &gid in unique {
                if gid == sock_gid || (!scales && !allocated_set.contains(&gid)) {
                    continue;
                }
                let Some(node) = pack.passive(gid) else {
                    continue;
                };
                if !tree_skill(node) || node.is_notable != notable_only {
                    continue;
                }
                let Some((nx, ny)) = node.pos else {
                    incomplete = true;
                    continue;
                };
                let (dx, dy) = (i64::from(nx.abs_diff(x)), i64::from(ny.abs_diff(y)));
                if dx > r || dy > r || dx * dx + dy * dy > r * r {
                    continue;
                }
                if scales {
                    *radius_bonus.entry(gid).or_default() += val;
                } else {
                    count += 1;
                }
            }
            if incomplete {
                missing(self.unsup);
            } else if scales {
                self.out.resolved_slots += 1;
            }
            if !incomplete && self.trace.0.is_some() {
                self.trace.record(&format!("socket_jewel:{sock_gid}"), || {
                    SourceRoute::JewelRadius
                });
            }
            if count > 0 {
                rj_slots.push(global_slot(sid, val * f64::from(count)));
            }
        }
        (radius_bonus, rj_slots)
    }

    fn attribute_choices(
        &mut self,
        allocated_set: &BTreeSet<u32>,
        has_tw: bool,
        definition: impl Fn(u32) -> Option<(u32, bool)>,
    ) {
        let pack = self.pack;
        let mut attr_slots = Vec::new();
        let unique_choices = dedup_node_overrides(
            self.out
                .passive_attribute_choices
                .iter()
                .map(|(g, c)| (*g, c.as_str())),
            (
                "attr_override",
                "passive_attribute_override",
                "duplicate_attribute_override",
                "conflicting_attribute_override",
            ),
            self.unsup,
        );
        for (gid, choice) in unique_choices
            .into_iter()
            .filter_map(|(g, c)| Some((g, c?)))
        {
            let mut fail = |r| {
                let s = format!("passive_attribute_override:{gid}");
                self.unsup
                    .log(format!("attr_override:{gid}"), s, f64::from(gid), r);
            };
            let Some(node) = definition(gid).and_then(|(id, _)| pack.passive(id)) else {
                fail("unknown_passive_graph_id");
                continue;
            };
            if !node
                .stats
                .iter()
                .any(|(k, _)| k == "display_passive_attribute_text")
            {
                fail("non_attribute_passive_override");
                continue;
            }
            let sid = match choice {
                "str" => "base_strength",
                "dex" => "base_dexterity",
                "int" => "base_intelligence",
                "defences" | "damage" | "cost_efficiency" if !has_tw => continue,
                "defences" => "global_armour_evasion_energy_shield_+%",
                "damage" => "damage_+%",
                "cost_efficiency" => "base_mana_cost_efficiency_+%",
                _ => {
                    fail("invalid_attribute_override");
                    continue;
                }
            };
            if allocated_set.contains(&gid) {
                attr_slots.push(global_slot(sid, 5.));
            }
        }
        self.emit(
            "tree_attribute_overrides".into(),
            SourceDomain::Passive,
            attr_slots,
            None,
        );
    }

    pub(super) fn resolve_passives(&mut self, jewels: &mut Jewels<'a>) {
        let pack = self.pack;
        let mut overrides = dedup_node_overrides(
            self.out.passive_variant_overrides.iter().copied(),
            (
                "variant_override",
                "passive_variant_override",
                "duplicate_variant_override",
                "conflicting_variant_override",
            ),
            self.unsup,
        );
        for (&gid, slot) in &mut overrides {
            let Some(ov) = *slot else { continue };
            let err = [gid, ov]
                .into_iter()
                .find_map(|id| passive_error(pack, id).map(|r| (id, r)));
            if let Some((id, reason)) = err {
                *slot = None;
                let (i, s) = (format!("passive:{gid}"), format!("passive_graph_id:{id}"));
                self.unsup.log(i, s, f64::from(id), reason);
            }
        }
        let mut allocated_set = BTreeSet::new();
        let mut rejected_passives = BTreeSet::new();
        let mut unique = Vec::new();
        for &id in &self.out.allocated_passives {
            if let Some(node) = pack.passive(id) {
                if is_voices_socket(node) {
                    continue;
                }
                if is_decorative_mastery_passive(node) {
                    if rejected_passives.insert(id) {
                        self.unsup.log(
                            format!("passive:{id}"),
                            format!("passive_graph_id:{id}"),
                            f64::from(id),
                            "unallocatable_passive",
                        );
                    }
                    continue;
                }
            }
            if allocated_set.insert(id) {
                unique.push(id);
            }
        }
        let sockets = self.active_sockets(&allocated_set, jewels);
        self.apply_anoints(&allocated_set, &sockets, &mut unique);
        let class = pack.class_overrides.get(&self.out.class_name);
        let definition = |gid| {
            let normal = class.and_then(|m| m.get(&gid)).copied().unwrap_or(gid);
            let id = overrides.get(&gid).copied().unwrap_or(Some(normal))?;
            Some((id, id != normal))
        };
        const SMALL: &str = "small_passives_effect_+%";
        const SOCKET: &str = "phylactery_jewel_socket_effect_+%";
        const NON_UNIQUE_RADIUS: &str = "ascendancy_non_unique_jewel_radius_+%";
        const LIFE_REMNANTS_GRANT: &str = "life_remnants_gain_per_globe";
        let bonus = |gid, stat: &str| {
            definition(gid)
                .and_then(|(id, _)| pack.passive(id))
                .and_then(|n| n.stats.iter().find(|(k, _)| k == stat))
                .map_or(0., |(_, v)| f64::from(*v))
        };
        let bonus_pct: f64 = unique.iter().map(|&id| bonus(id, SMALL)).sum();
        let non_unique_radius_pct: f64 =
            unique.iter().map(|&id| bonus(id, NON_UNIQUE_RADIUS)).sum();
        let (radius_bonus, rj_slots) =
            self.radius_bonuses(&allocated_set, &unique, &sockets, non_unique_radius_pct);
        let mut has_tw = false;
        let mut grants = BTreeSet::new();
        for gid in unique {
            let Some((eff_id, is_ov)) = definition(gid) else {
                continue;
            };
            let Some(node) = pack.passive(eff_id) else {
                let (i, s) = (
                    format!("passive:{gid}"),
                    format!("passive_graph_id:{eff_id}"),
                );
                self.unsup
                    .log(i, s, f64::from(eff_id), "unknown_passive_graph_id");
                continue;
            };
            let has_s = |k: &str| node.stats.iter().any(|(s, _)| s == k);
            let forge = Cadigan::grant(pack, node).filter(|_| self.forge.is_none());
            self.forge = self.forge.or(forge);
            has_tw |= has_s("display_travellers_wisdom_extra_attribute_options");
            // The position owns size and radius, even if a class replaces its stats.
            let position = pack.passive(gid).unwrap_or(node);
            let scalable =
                !is_ov && tree_skill(position) && !has_s("display_passive_attribute_text");
            let mult = if scalable {
                let small = if position.is_notable { 0. } else { bonus_pct };
                let radius = radius_bonus.get(&gid).copied().unwrap_or_default();
                (1. + (small + radius) / 100.).max(0.)
            } else {
                1.
            };
            let slots = node
                .stats
                .iter()
                .filter(|(k, value)| {
                    let grant = *value == 1
                        && matches!(k.as_str(), equipment::RING_GRANT | equipment::COIN_GRANT);
                    if grant {
                        grants.insert(k.as_str());
                    }
                    let life_remnants = k == LIFE_REMNANTS_GRANT
                        && *value == 1
                        && pack
                            .passive_skills
                            .get(&eff_id)
                            .is_some_and(|(s, _)| s == "LifeRemnantsPlayer");
                    let resolved = grant
                        || (k == SOCKET || k == ZAROKH) && position.is_jewel_socket
                        || k == NON_UNIQUE_RADIUS
                        || life_remnants
                        || forge.is_some() && Cadigan::STATS.contains(&k.as_str());
                    self.out.resolved_slots += usize::from(resolved);
                    !resolved && k != SMALL
                })
                .map(|(k, v)| {
                    let r = f64::from(*v);
                    global_slot(k, if mult != 1.0 { (r * mult).floor() } else { r })
                })
                .collect();
            self.emit(
                format!("passive:{gid}:{}", node.id),
                SourceDomain::Passive,
                slots,
                None,
            );
        }

        // Keep the imported slots intact so a passive change can reactivate their rolls.
        self.out.packets.retain(|p| {
            let Some(stat) = equipment::required_grant(p).filter(|k| !grants.contains(k)) else {
                return true;
            };
            self.trace
                .record(&p.instance_id.0, || SourceRoute::RequiresGrant {
                    stat: stat.into(),
                });
            false
        });
        self.attribute_choices(&allocated_set, has_tw, definition);
        self.emit_tree_jewels(jewels, &sockets.active, |gid| bonus(gid, SOCKET));
        self.emit(
            "radius_jewel_grants".into(),
            SourceDomain::Passive,
            rj_slots,
            None,
        );
    }
}
