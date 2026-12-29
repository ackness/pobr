//! Native socket grants shared by item import and passive changes.
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::pack::GamePack;
use crate::resolve::{PktLog, UnsupLog, equipment, global_slot, strip_stat_sum};
use crate::{BuildSpec, ConditionKey, LineDecode, SourceDomain, StatSlot, UnsupportedEntry};

const SCALE: &str = "local_socketed_items_effect_+%";
const AS_IF: &str = "local_item_benefit_socketable_as_if_";
const SOUL_CORE_AS_WELL_PFX: &str = "local_soul_core_gain_benefits_from_";
const SOUL_CORE_AS_WELL_SFX: &str = "_as_well";
const NON_FOX_IDOLS: &str = "local_non_fox_idols_gain_additional_socketable_mods";
const BONDED: &str = "ascendancy_shaman_gain_additional_socketable_mods";

fn is_as_if(id: &str) -> Option<&str> {
    id.strip_prefix(AS_IF)
        .filter(|t| matches!(*t, "helmet" | "gloves" | "body_armour" | "boots" | "shield"))
}

fn is_soul_core_as_well(id: &str) -> Option<&str> {
    id.strip_circumfix(SOUL_CORE_AS_WELL_PFX, SOUL_CORE_AS_WELL_SFX)
        .filter(|t| matches!(*t, "helmet" | "gloves" | "boots" | "shield" | "sceptre"))
}

fn is_socket_category_mod(id: &str) -> bool {
    is_as_if(id).is_some() || is_soul_core_as_well(id).is_some()
}

/// One set per equipped item. Ordinary rolls and Bonded grants share the same socket scaling.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Augments {
    pub names: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    as_if: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    soul_core_as_well: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    idol_bonded: bool,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    effects: BTreeMap<String, f64>,
}

impl Augments {
    pub(crate) fn new(names: Vec<String>) -> Self {
        Self {
            names,
            ..Self::default()
        }
    }

    fn grants<'a>(
        &self,
        pack: &'a GamePack,
        class: u16,
        bonded: bool,
        only_non_fox_idols: bool,
    ) -> Option<BTreeMap<&'a str, (f64, f64)>> {
        let mut totals = BTreeMap::new();
        let effect = |stat: &str| self.effects.get(stat).copied().unwrap_or_default();
        for name in &self.names {
            if only_non_fox_idols && name == "Fox Idol" {
                continue;
            }
            let grants = pack.socket_grants.get(name)?;
            if only_non_fox_idols && grants.iter().all(|g| g.kind != "Idol") {
                continue;
            }
            let mut matched = false;
            for g in grants.iter().filter(|g| {
                (!only_non_fox_idols || g.kind == "Idol")
                    && (g.category == "all"
                        || self.as_if.as_ref().map_or_else(
                            || g.classes.contains(&class),
                            |s| s == &g.category || g.category == "armour",
                        )
                        || g.kind == "SoulCore"
                            && self
                                .soul_core_as_well
                                .as_deref()
                                .is_some_and(|s| s == g.category || g.category == "armour"))
            }) {
                matched = true;
                let pct = effect(SCALE) + g.effect_stat.as_deref().map_or(0., effect);
                if !pct.is_finite() || pct <= -100. {
                    return None;
                }
                for (id, value, scalable) in if bonded { &g.bonded } else { &g.stats } {
                    let v = f64::from(*value);
                    let id = if bonded {
                        id.as_str()
                    } else {
                        crate::clipboard::canonical_stat(id)
                    };
                    let (raw, scaled) = totals.entry(id).or_insert((0., 0.));
                    *raw += v;
                    *scaled += if *scalable {
                        (v * (100. + pct) / 100.).trunc()
                    } else {
                        v
                    };
                }
            }
            if !matched {
                return None;
            }
        }
        Some(totals)
    }

    /// Clears socket-category redirect lines on items with no socketed augments.
    pub(crate) fn strip_empty_socket_mods(rows: &mut [(usize, LineDecode)]) {
        let (mut seen_as_if, mut seen_sc) = (false, false);
        let mut to_clear = Vec::new();
        for (idx, (_, line)) in rows.iter().enumerate() {
            let LineDecode::Resolved(c) = line else {
                continue;
            };
            let [stat] = c.slots.as_slice() else { continue };
            let id = stat.stat_id.as_str();
            if is_as_if(id).is_some() {
                if stat.value != 1. || std::mem::replace(&mut seen_as_if, true) {
                    return;
                }
                to_clear.push(idx);
            } else if is_soul_core_as_well(id).is_some() {
                if stat.value != 1. || std::mem::replace(&mut seen_sc, true) {
                    return;
                }
                to_clear.push(idx);
            }
        }
        for idx in to_clear {
            if let LineDecode::Resolved(c) = &mut rows[idx].1 {
                c.slots.clear();
            }
        }
    }

    fn consume_control(&mut self, id: &str, value: f64) -> Result<bool, ()> {
        if let Some(target) = id.strip_prefix(AS_IF) {
            if is_as_if(id).is_none()
                || value != 1.
                || self.as_if.replace(target.to_owned()).is_some()
            {
                return Err(());
            }
            return Ok(true);
        }
        if let Some(target) = id.strip_circumfix(SOUL_CORE_AS_WELL_PFX, SOUL_CORE_AS_WELL_SFX) {
            if is_soul_core_as_well(id).is_none()
                || value != 1.
                || self.soul_core_as_well.replace(target.to_owned()).is_some()
            {
                return Err(());
            }
            return Ok(true);
        }
        if matches!(
            id,
            SCALE | "local_rune_effect_+%" | "local_soul_core_effect_+%"
        ) {
            if !value.is_finite() {
                return Err(());
            }
            *self.effects.entry(id.to_owned()).or_default() += value;
            return Ok(true);
        }
        Ok(false)
    }

    // Accept raw OR final values for the whole item. Never scale an unverified subset.
    pub(crate) fn normalize(
        mut self,
        rows: &mut [(usize, LineDecode)],
        rune_lines: usize,
        class: u16,
        pack: &GamePack,
    ) -> Result<Box<Self>, Vec<String>> {
        let end = rows.partition_point(|(line, _)| *line < rune_lines);
        let (runes, mods) = rows.split_at_mut(end);
        let mut consumed = Vec::new();
        for (_, line) in mods {
            let LineDecode::Resolved(c) = line else {
                continue;
            };
            let [stat] = c.slots.as_slice() else { continue };
            if self
                .consume_control(&stat.stat_id, stat.value)
                .map_err(|()| Vec::new())?
            {
                consumed.push(&mut c.slots);
            }
        }
        let has_fox_idol = self.names.iter().any(|n| n == "Fox Idol");
        if consumed.is_empty() {
            if has_fox_idol {
                for (_, line) in runes {
                    let LineDecode::Resolved(c) = line else {
                        continue;
                    };
                    if matches!(c.slots.as_slice(), [s] if s.stat_id == NON_FOX_IDOLS && s.value == 1.)
                    {
                        self.idol_bonded = true;
                        c.slots.clear();
                    }
                }
            }
            return Ok(Box::new(self));
        }
        let mut expected = self
            .grants(pack, class, false, false)
            .ok_or_else(Vec::new)?;
        let (mut raw, mut scaled) = (true, true);
        let mut matched_runes = 0usize;
        let mut updates = Vec::new();
        let mut clear_fox = Vec::new();
        for (idx, (_, line)) in runes.iter_mut().enumerate() {
            let LineDecode::Resolved(c) = line else {
                return Err(Vec::new());
            };
            // A multi-stat description may omit implicit slots. Only scale displayed values.
            if c.slots.len() > 1 && c.template.matches('{').count() != c.slots.len() {
                return Err(Vec::new());
            }
            if has_fox_idol
                && matches!(c.slots.as_slice(), [s] if s.stat_id == NON_FOX_IDOLS && s.value == 1.)
            {
                let (base, _) = expected.get_mut(NON_FOX_IDOLS).ok_or_else(Vec::new)?;
                if *base < 1. {
                    return Err(Vec::new());
                }
                *base -= 1.;
                if *base <= 0. {
                    expected.remove(NON_FOX_IDOLS);
                }
                self.idol_bonded = true;
                clear_fox.push(idx);
                continue;
            }
            for s in &mut c.slots {
                let (base, result) = expected
                    .remove(crate::clipboard::canonical_stat(&s.stat_id))
                    .ok_or_else(Vec::new)?;
                if c.template.contains('{') {
                    raw &= (s.value - base).abs() < 1e-7;
                    scaled &= (s.value - result).abs() < 1e-7;
                    updates.push((s, result));
                } else if s.value != base || result != base {
                    return Err(Vec::new());
                }
                matched_runes += 1;
            }
        }
        if self.idol_bonded {
            expected.remove(NON_FOX_IDOLS);
        }
        // Only skip explicitly audited display/crafting-only hidden socket stats.
        expected
            .retain(|id, _| !id.starts_with("display_") && *id != "local_maximum_mods_allowed_+");
        if !expected.is_empty() {
            return Err(expected.into_keys().map(str::to_owned).collect());
        }
        if (matched_runes == 0 && clear_fox.is_empty()) || (!raw && !scaled) {
            return Err(Vec::new());
        }
        for (s, value) in updates {
            s.value = value;
        }
        for idx in clear_fox {
            if let LineDecode::Resolved(c) = &mut runes[idx].1 {
                c.slots.clear();
            }
        }
        for slots in consumed {
            slots.clear();
        }
        Ok(Box::new(self))
    }

    /// Normalizes augment control stats and Fox Idol's `NON_FOX_IDOLS` across decoded packets
    /// (shared by WeGame import and `augments::apply` for `Clipboard` / `ui_slot:*` items).
    pub(crate) fn normalize_packets(
        mut self,
        mod_packets: &mut [crate::SourcePacket],
        mut rune_packets: Option<&mut [crate::SourcePacket]>,
        class: u16,
        pack: &GamePack,
    ) -> Result<(Box<Self>, usize), Vec<String>> {
        let mut control_locs = Vec::new();
        for (pi, pkt) in mod_packets.iter().enumerate() {
            for (si, stat) in pkt.slots.iter().enumerate() {
                if self
                    .consume_control(&stat.stat_id, stat.value)
                    .map_err(|()| Vec::new())?
                {
                    control_locs.push((pi, si));
                }
            }
        }
        let has_fox_idol = self.names.iter().any(|n| n == "Fox Idol");
        if control_locs.is_empty() {
            if has_fox_idol {
                let target_pkts = rune_packets.as_deref_mut().unwrap_or(mod_packets);
                for pkt in target_pkts {
                    pkt.slots.retain(|s| {
                        if s.stat_id == NON_FOX_IDOLS && s.value == 1. {
                            self.idol_bonded = true;
                            false
                        } else {
                            true
                        }
                    });
                }
            }
            return Ok((Box::new(self), 0));
        }
        let mut expected = self
            .grants(pack, class, false, false)
            .ok_or_else(Vec::new)?;
        let strict = rune_packets.is_some();
        let target_pkts: &mut [crate::SourcePacket] = match rune_packets {
            Some(r) => r,
            None => mod_packets,
        };
        let mut grouped: BTreeMap<&str, Vec<(usize, usize)>> = BTreeMap::new();
        let mut clear_fox = Vec::new();
        for (pi, pkt) in target_pkts.iter().enumerate() {
            for (si, stat) in pkt.slots.iter().enumerate() {
                if !strict && control_locs.contains(&(pi, si)) {
                    continue;
                }
                if has_fox_idol && stat.stat_id == NON_FOX_IDOLS && stat.value == 1. {
                    let (base, _) = expected.get_mut(NON_FOX_IDOLS).ok_or_else(Vec::new)?;
                    if *base < 1. {
                        return Err(Vec::new());
                    }
                    *base -= 1.;
                    if *base <= 0. {
                        expected.remove(NON_FOX_IDOLS);
                    }
                    self.idol_bonded = true;
                    clear_fox.push((pi, si));
                    continue;
                }
                let canon = crate::clipboard::canonical_stat(&stat.stat_id);
                if expected.contains_key(canon) {
                    grouped.entry(canon).or_default().push((pi, si));
                } else if strict {
                    return Err(Vec::new());
                }
            }
        }
        let (mut raw, mut scaled) = (true, true);
        let mut matched_runes = 0usize;
        let mut updates = Vec::new();
        let mut drop_locs = clear_fox;
        for (canon, locs) in grouped {
            let (base, result) = expected.remove(canon).ok_or_else(Vec::new)?;
            let sum: f64 = locs
                .iter()
                .map(|&(pi, si)| target_pkts[pi].slots[si].value)
                .sum();
            raw &= (sum - base).abs() < 1e-7;
            scaled &= (sum - result).abs() < 1e-7;
            if (sum - result).abs() >= 1e-7 {
                updates.push((locs[0], result));
                drop_locs.extend_from_slice(&locs[1..]);
            }
            matched_runes += locs.len();
        }
        if self.idol_bonded {
            expected.remove(NON_FOX_IDOLS);
        }
        expected
            .retain(|id, _| !id.starts_with("display_") && *id != "local_maximum_mods_allowed_+");
        if !expected.is_empty() {
            return Err(expected.into_keys().map(str::to_owned).collect());
        }
        if (matched_runes == 0 && drop_locs.is_empty()) || (!raw && !scaled) {
            return Err(Vec::new());
        }
        for ((pi, si), value) in updates {
            target_pkts[pi].slots[si].value = value;
        }
        let remove_indices = |pkts: &mut [crate::SourcePacket], locs: &[(usize, usize)]| {
            for (pi, pkt) in pkts.iter_mut().enumerate() {
                let mut si = 0usize;
                pkt.slots.retain(|_| {
                    let keep = !locs.contains(&(pi, si));
                    si += 1;
                    keep
                });
            }
        };
        if strict {
            remove_indices(target_pkts, &drop_locs);
            remove_indices(mod_packets, &control_locs);
        } else {
            drop_locs.extend_from_slice(&control_locs);
            remove_indices(mod_packets, &drop_locs);
        }
        Ok((Box::new(self), control_locs.len()))
    }
}

fn tattoo(pack: &GamePack, slot: &str, name: &str) -> Option<Vec<StatSlot>> {
    let category = match slot {
        "Helmet Rune #1" => "helmet",
        "Body Armour Rune #1" | "Body Armour Rune #2" => "body_armour",
        "Gloves Rune #1" => "gloves",
        "Boots Rune #1" => "boots",
        _ => return None,
    };
    if pack.socket_grants.get(name)?.first()?.kind != "Rune"
        || pack
            .base_items
            .iter()
            .any(|b| b.name == name && b.id.contains("OlrothsLegacy"))
    {
        return None;
    }
    // The slot supplies an armour category, but there is no item to modify.
    let socket = Augments {
        as_if: Some(category.into()),
        ..Augments::new(vec![name.into()])
    };
    let stats = socket.grants(pack, 0, false, false)?;
    if stats.is_empty()
        || stats
            .keys()
            .any(|id| id.starts_with("local_") || id.starts_with("dummy_"))
    {
        return None;
    }
    Some(
        stats
            .into_iter()
            .map(|(id, (v, _))| global_slot(id, v))
            .collect(),
    )
}

// Socket grants follow the current passive allocation, including temporary planner patches.
// Resolve them before gem levels and equipment multipliers.
pub(crate) fn apply(build: &mut BuildSpec, pack: &GamePack, issues: &mut Vec<UnsupportedEntry>) {
    use crate::ScenarioVar::{SocketedIdols, SocketedRunes};
    let mut unlock = |id| {
        let (sum, n) = strip_stat_sum(&mut build.packets, id);
        build.resolved_slots += n;
        sum > 0.
    };
    let unlocked_bonded = unlock(BONDED);
    if unlocked_bonded {
        build.scenario.conditions.insert(ConditionKey::Bonded);
    }
    let bonded = unlocked_bonded || build.scenario.conditions.contains(&ConditionKey::Bonded);
    let (mut runes, mut idols) = (0., 0.);
    if unlock("enable_chakras") {
        build.rune_slots.sort_unstable();
        for entries in build.rune_slots.chunk_by(|a, b| a.0 == b.0) {
            let (slot, name) = &entries[0];
            let source = format!("passive:rune:{slot}");
            if entries.len() == 1
                && let Some(stats) = tattoo(pack, slot, name)
            {
                build.packets.push_src(source, SourceDomain::Passive, stats);
                runes += 1.;
            } else {
                issues.log0(source, name, "unknown_socket_grants");
            }
        }
    }
    // Track items that have socketed augments so empty-socket items can cleanly
    // discard socket-category redirect mods while socketed items remain fail-closed.
    let socketed_items: std::collections::BTreeSet<_> = build
        .packets
        .iter()
        .filter(|p| !p.instance_id.is_squire() && p.provenance.augments.is_some())
        .map(|p| (p.domain.slot(), p.provenance.entity_id.clone()))
        .collect();
    build.packets.retain_mut(|p| {
        if p.instance_id.is_squire()
            || !matches!(
                p.domain,
                SourceDomain::Item { .. } | SourceDomain::Clipboard { .. }
            )
            || socketed_items.contains(&(p.domain.slot(), p.provenance.entity_id.clone()))
        {
            return true;
        }
        let had = !p.slots.is_empty();
        p.slots.retain(|s| {
            if is_socket_category_mod(&s.stat_id) && s.value == 1. {
                build.resolved_slots += 1;
                false
            } else {
                true
            }
        });
        !had || !p.slots.is_empty()
    });
    // Normalize any unnormalized augment packets (e.g. Web `ui_slot:*` / `Clipboard` / What-If).
    let mut drop_packets = Vec::new();
    for idx in 0..build.packets.len() {
        if build.packets[idx].instance_id.is_squire()
            || build.packets[idx].provenance.augments.is_none()
        {
            continue;
        }
        let slot = build.packets[idx].domain.slot();
        let entity_id = build.packets[idx].provenance.entity_id.clone();
        let ring = build.packets[idx].provenance.ring;
        let Some(base) = pack.base_item(&entity_id).filter(|b| {
            build
                .equipped_bases
                .iter()
                .any(|(s, id)| id == &b.id && equipment::mod_slot(b, *s) == slot)
        }) else {
            continue;
        };
        let rune_id = format!("{}_rune", build.packets[idx].instance_id.0);
        let rune_idx = build.packets.iter().position(|p| {
            !p.instance_id.is_squire()
                && p.instance_id.0 == rune_id
                && p.domain.slot() == slot
                && p.provenance.entity_id == entity_id
                && p.provenance.ring == ring
        });
        let aug = build.packets[idx].provenance.augments.take().unwrap();
        let had_rune_slots = rune_idx.is_some_and(|ri| !build.packets[ri].slots.is_empty());
        let norm = if let Some(ri) = rune_idx {
            let [owner, rune] = build.packets.get_disjoint_mut([idx, ri]).unwrap();
            aug.normalize_packets(
                std::slice::from_mut(owner),
                Some(std::slice::from_mut(rune)),
                base.item_class,
                pack,
            )
        } else {
            aug.normalize_packets(
                std::slice::from_mut(&mut build.packets[idx]),
                None,
                base.item_class,
                pack,
            )
        };
        match norm {
            Ok((normalized, consumed)) => {
                build.packets[idx].provenance.augments = Some(normalized);
                build.resolved_slots += consumed;
                if let Some(ri) = rune_idx
                    && had_rune_slots
                    && build.packets[ri].slots.is_empty()
                {
                    drop_packets.push(ri);
                }
            }
            Err(missing) => {
                let src = format!("{}_augments", build.packets[idx].instance_id.0);
                if missing.is_empty() {
                    issues.log0(src, "socket_grants", "unverified_socket_grants");
                } else {
                    for stat_id in missing {
                        issues.log0(&src, stat_id, "unverified_socket_grants");
                    }
                }
                if build.packets[idx].slots.is_empty() {
                    drop_packets.push(idx);
                }
            }
        }
    }
    if !drop_packets.is_empty() {
        drop_packets.sort_unstable();
        for idx in drop_packets.into_iter().rev() {
            build.packets.remove(idx);
        }
    }
    let mut bonded_out = Vec::new();
    for p in &mut build.packets {
        let item = &p.provenance;
        let Some(sockets) = &item.augments else {
            continue;
        };
        if p.instance_id.is_squire() {
            continue;
        }
        let base = pack.base_item(&item.entity_id).filter(|b| {
            build
                .equipped_bases
                .iter()
                .any(|(slot, id)| id == &b.id && equipment::mod_slot(b, *slot) == p.domain.slot())
        });
        let Some(base) = base else {
            issues.log0(&p.instance_id.0, &item.entity_id, "orphan_socket_grants");
            continue;
        };
        for name in &sockets.names {
            let kind = pack
                .socket_grants
                .get(name)
                .and_then(|v| v.first())
                .map(|g| g.kind.as_str());
            match kind {
                Some("Rune") => runes += 1.,
                Some("Idol") => idols += 1.,
                // A code can list a skill gem in a socket. It is not an augment.
                None if !bonded
                    && !pack
                        .base_items
                        .iter()
                        .any(|b| b.name == *name && b.id.contains("/Gems/")) =>
                {
                    issues.log0(&p.instance_id.0, name, "unknown_socket_grants");
                }
                _ => {}
            }
        }
        let mut bonded_pkts = Vec::new();
        let mut emit_bonded = |p: &mut crate::SourcePacket, stats: BTreeMap<&str, (f64, f64)>| {
            let slots: Vec<_> = stats
                .into_iter()
                .map(|(id, (_, v))| global_slot(id, v))
                .collect();
            if slots.is_empty() {
                return;
            }
            // Keep socketed Bonded grants out of `mod_tags: None` native item packets so
            // Affinity tag inference never mistakes augment stats for item modifiers.
            if p.provenance.mod_tags.is_some() {
                p.slots.extend(slots);
            } else {
                bonded_pkts.push(crate::SourcePacket {
                    instance_id: crate::SourceInstanceId(format!("{}_bonded", p.instance_id.0)),
                    domain: p.domain.clone(),
                    slots,
                    provenance: crate::Provenance {
                        entity_id: p.provenance.entity_id.clone(),
                        unique: p.provenance.unique,
                        ring: p.provenance.ring,
                        mod_tags: Some("".into()),
                        ..Default::default()
                    },
                });
            }
        };
        let idol_bonded = sockets.idol_bonded;
        let grants = if bonded {
            Some((
                BONDED,
                sockets.grants(pack, base.item_class, true, false),
                usize::from(idol_bonded),
            ))
        } else if idol_bonded {
            Some((
                NON_FOX_IDOLS,
                sockets.grants(pack, base.item_class, true, true),
                1,
            ))
        } else {
            None
        };
        if let Some((missing_label, result, resolved)) = grants {
            match result {
                Some(stats) => {
                    emit_bonded(p, stats);
                    build.resolved_slots += resolved;
                }
                None => issues.log0(&p.instance_id.0, missing_label, "unknown_socket_grants"),
            }
        }
        bonded_out.extend(bonded_pkts);
    }
    build.packets.extend(bonded_out);
    for (var, n) in [(SocketedRunes, runes), (SocketedIdols, idols)] {
        build.scenario.vars.entry(var).or_insert(n);
    }
    // Drop empty augment marker packets once grants and counts are applied.
    build
        .packets
        .retain(|p| !(p.slots.is_empty() && p.provenance.augments.is_some()));
}
