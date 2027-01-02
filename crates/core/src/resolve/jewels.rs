//! Identify imported jewels and resolve their shared limits, colours, and granted sockets.
use super::{
    BaseItemRecord, BuildSpec, GamePack, ResolveCtx, SlotKind, SourceDomain, SourceInstanceId,
    SourcePacket, SourceRoute, UnsupLog, UnsupportedEntry, gems, has_tree_refs,
};
use crate::ConditionKey;
use std::collections::{BTreeMap, BTreeSet};

/// A jewel can affect limits and colour pairs even when it has no ordinary modifiers.
/// Such a marker describes the item, so it must not count as a decoded modifier.
pub(crate) fn attach_identity(
    packets: &mut Vec<SourcePacket>,
    start: usize,
    pack: Option<&GamePack>,
    base: Option<&BaseItemRecord>,
    unique: Option<bool>,
    name: Option<&str>,
    marker_id: impl FnOnce() -> String,
) {
    if packets.len() == start {
        let needed = base.is_some_and(|b| {
            Colour::from_base(&b.id).is_some()
                || pack.is_some_and(|p| p.jewel_limits.contains_key(&b.id))
        }) || name
            .is_some_and(|n| pack.is_none_or(|p| p.jewel_limits.contains_key(n)));
        if !needed {
            return;
        }
        packets.push(SourcePacket {
            instance_id: SourceInstanceId(marker_id()),
            domain: SourceDomain::Item {
                slot: SlotKind::Jewel,
                is_local_section: false,
            },
            slots: Vec::new(),
            provenance: Default::default(),
        });
    }
    for p in &mut packets[start..] {
        let meta = &mut p.provenance;
        meta.unique = unique;
        if let Some(base) = base {
            meta.entity_id.clone_from(&base.id);
        }
        meta.unique_name = name.map(Into::into);
    }
}

pub(crate) enum Colour {
    Ruby,
    Emerald,
    Sapphire,
}

impl Colour {
    pub(crate) fn named_base(label: &str) -> Option<&'static str> {
        match label {
            "Ruby" | "红玉" | "紅寶石" => Some("Metadata/Items/Jewels/JewelStr"),
            "Emerald" | "绿宝石" | "翡翠" | "綠寶石" => {
                Some("Metadata/Items/Jewels/JewelDex")
            }
            "Sapphire" | "蓝宝石" | "蓝玉" | "藍寶石" => {
                Some("Metadata/Items/Jewels/JewelInt")
            }
            _ => None,
        }
    }

    fn from_packet(packet: &SourcePacket) -> Option<Self> {
        let id = &packet.provenance.entity_id;
        if id.starts_with("Metadata/") {
            return Self::from_base(id);
        }
        let label = crate::clipboard::jewel_base_label(packet)?;
        Self::from_base(Self::named_base(label)?)
    }

    pub(crate) fn from_base(id: &str) -> Option<Self> {
        match id.strip_prefix("Metadata/Items/Jewels/")? {
            "JewelStr" | "JewelRadiusStr" => Some(Self::Ruby),
            "JewelDex" | "JewelRadiusDex" => Some(Self::Emerald),
            "JewelInt" | "JewelRadiusInt" => Some(Self::Sapphire),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Colours {
    ruby: bool,
    emerald: bool,
    sapphire: bool,
}

impl Colours {
    pub(crate) fn record(&mut self, colour: Colour) {
        match colour {
            Colour::Ruby => self.ruby = true,
            Colour::Emerald => self.emerald = true,
            Colour::Sapphire => self.sapphire = true,
        }
    }

    fn include(&mut self, packet: &SourcePacket) {
        if is_player_jewel(packet)
            && let Some(colour) = Colour::from_packet(packet)
        {
            self.record(colour);
        }
    }

    pub(crate) fn apply(self, build: &mut BuildSpec) {
        let flags = &mut build.scenario.conditions;
        for (active, condition) in [
            (self.ruby && self.emerald, ConditionKey::HasRubyEmerald),
            (
                self.emerald && self.sapphire,
                ConditionKey::HasEmeraldSapphire,
            ),
            (self.ruby && self.sapphire, ConditionKey::HasRubySapphire),
        ] {
            if active {
                flags.insert(condition);
            } else {
                flags.remove(&condition);
            }
        }
    }
}

impl BuildSpec {
    /// Keep the imported socket inventory, including sockets granted by Voices.
    /// Only resolution knows which sockets and shared limits actually apply.
    pub(crate) fn refresh_jewel_colours(&mut self) {
        let mut colours = Colours::default();
        let tree = self.socketed_jewels.iter().flat_map(|(_, packets)| packets);
        for p in self.packets.iter().chain(tree) {
            colours.include(p);
        }
        colours.apply(self);
    }
}

pub(crate) fn jewel_effect(stat: &str) -> Option<bool> {
    match stat {
        "local_jewel_notable_passive_in_radius_effect_+%" => Some(true),
        "local_jewel_small_passive_in_radius_effect_+%" => Some(false),
        _ => None,
    }
}

const VOICES: &str = "unique_jewel_grants_x_voices_jewel_sockets";
pub(super) const ZAROKH: &str = "dummy_stat_zarokhs_gift_jewel_slot";

pub(crate) fn is_player_jewel(p: &SourcePacket) -> bool {
    p.domain.slot() == SlotKind::Jewel && !p.instance_id.is_squire()
}

#[derive(Default)]
pub(super) struct Jewels<'a> {
    counts: BTreeMap<&'a str, usize>,
    colours: Colours,
    spectra: usize,
}

impl<'a> Jewels<'a> {
    // All packets of one jewel share a single limit check. Report every violation
    // before committing any of its counts or colour contributions.
    fn admit<'p>(
        &mut self,
        pack: &'a GamePack,
        pkts: impl IntoIterator<Item = &'p SourcePacket>,
        source: impl std::fmt::Display,
        issues: &mut Vec<UnsupportedEntry>,
    ) -> bool {
        let mut buckets = BTreeMap::<&'a str, u8>::new();
        let mut colours = self.colours;
        let mut spectrum = false;
        let mut record = |key: &str| {
            if let Some((rule_key, rule)) = pack.jewel_limits.get_key_value(key) {
                let bucket = rule.group.as_deref().unwrap_or(rule_key.as_str());
                buckets
                    .entry(bucket)
                    .and_modify(|lim| *lim = (*lim).min(rule.limit))
                    .or_insert(rule.limit);
            }
        };
        for p in pkts {
            colours.include(p);
            if !p.provenance.entity_id.is_empty() {
                record(&p.provenance.entity_id);
            }
            if let Some(name) = p.provenance.unique_name.as_deref() {
                record(name);
            }
            if let Some(raw) = p.provenance.raw_text.as_deref() {
                for line in raw
                    .lines()
                    .map(str::trim)
                    .filter(|l| !l.is_empty() && !l.starts_with("Rarity:"))
                    .take(2)
                {
                    record(line);
                }
            }
            for s in &p.slots {
                record(&s.stat_id);
            }
            if p.provenance.unique != Some(false) {
                if is_player_jewel(p)
                    && p.slots.iter().any(|s| {
                        s.stat_id.ends_with("_per_stackable_unique_jewel")
                            && pack
                                .stats
                                .binary_search_by(|row| row.id.cmp(&s.stat_id))
                                .is_ok()
                    })
                {
                    spectrum = true;
                    record("Grand Spectrum");
                }
                if p.slots.iter().any(|s| s.stat_id == gems::SPECIFIC_SKILL) {
                    record("Prism of Belief");
                }
                if p.slots.iter().any(|s| s.stat_id == VOICES) {
                    record("Voices");
                }
            }
        }
        let mut exceeded = false;
        for (&bucket, &limit) in &buckets {
            if self.counts.get(bucket).copied().unwrap_or_default() >= usize::from(limit) {
                issues.log(
                    source.to_string(),
                    bucket,
                    f64::from(limit),
                    "jewel_limit_exceeded",
                );
                exceeded = true;
            }
        }
        if exceeded {
            return false;
        }
        for bucket in buckets.into_keys() {
            *self.counts.entry(bucket).or_default() += 1;
        }
        self.colours = colours;
        self.spectra += usize::from(spectrum);
        true
    }
}

pub(super) fn is_voices_socket(node: &crate::pack::PassiveNodeRecord) -> bool {
    node.is_jewel_socket && node.id.starts_with("voices_jewel_slot")
}

pub(super) fn is_sinister_socket(node: &crate::pack::PassiveNodeRecord) -> bool {
    is_voices_socket(node) || node.stats.iter().any(|(s, _)| s == ZAROKH)
}

pub(super) fn valid_sockets<T>(
    pack: &GamePack,
    entries: &[(u32, T)],
    prefix: &str,
    unsup: &mut Vec<UnsupportedEntry>,
) -> BTreeSet<u32> {
    let mut counts = BTreeMap::<u32, usize>::new();
    for (gid, _) in entries {
        *counts.entry(*gid).or_default() += 1;
    }
    let mut valid = BTreeSet::new();
    for (gid, count) in counts {
        let reason = match pack.passive(gid) {
            _ if count > 1 => "duplicate_jewel_socket",
            None => "unknown_passive_graph_id",
            Some(n) if !n.is_jewel_socket => "non_jewel_socket_node",
            Some(_) => {
                valid.insert(gid);
                continue;
            }
        };
        let key = format!("{prefix}:{gid}");
        unsup.log(key.clone(), key, f64::from(gid), reason);
    }
    valid
}

pub(super) struct Sockets {
    pub active: BTreeSet<u32>,
    voices: BTreeSet<u32>,
    exceeded: BTreeSet<u32>,
}

impl Sockets {
    pub(super) fn enabled(&self, gid: u32, allocated: &BTreeSet<u32>) -> bool {
        (allocated.contains(&gid) || self.voices.contains(&gid)) && !self.exceeded.contains(&gid)
    }
}

impl<'a> ResolveCtx<'a> {
    pub(super) fn resolve_tree_and_jewels(&mut self) {
        let mut jewels = Jewels::default();
        // Gear has priority over tree sockets. A single gear jewel can have several sections.
        let mut owners = BTreeMap::<&str, Vec<&SourcePacket>>::new();
        for p in self.out.packets.iter().filter(|p| is_player_jewel(p)) {
            let id = &p.instance_id.0;
            let owner = crate::augments::packet_item_owner(id).unwrap_or(id);
            owners.entry(owner).or_default().push(p);
        }
        let has_jewels = !owners.is_empty() || !self.out.socketed_jewels.is_empty();
        if !owners.is_empty() {
            let mut rejected = BTreeSet::new();
            for (owner, packets) in owners {
                if !jewels.admit(self.pack, packets.iter().copied(), owner, self.unsup) {
                    rejected.extend(packets.into_iter().map(|p| p.instance_id.clone()));
                }
            }
            self.out.packets.retain(|p| {
                !is_player_jewel(p) || (!p.slots.is_empty() && !rejected.contains(&p.instance_id))
            });
        }
        if has_tree_refs(self.out) {
            self.resolve_passives(&mut jewels);
        }
        if has_jewels {
            jewels.colours.apply(self.out);
        }
        if jewels.spectra > 0 {
            self.out
                .scenario
                .vars
                .entry(crate::ScenarioVar::GrandSpectrumCount)
                .or_insert(jewels.spectra as f64);
        }
    }

    fn unambiguous_jewel(&self, gid: u32, p: &SourcePacket) -> bool {
        let allocated = &self.out.allocated_passives;
        if !is_player_jewel(p) || allocated.iter().filter(|&&id| id == gid).count() > 1 {
            return false;
        }
        // Imports keep the first binding after reporting a conflicting socket or item.
        let slots = &self.pack.jewel_slots;
        !self
            .out
            .import_unsupported
            .iter()
            .any(|u| match u.reason.as_str() {
                "duplicate_jewel_socket" => {
                    u.stat_id == format!("node_id:{gid}")
                        || slots
                            .iter()
                            .any(|&(i, id)| id == gid && u.stat_id == format!("PassiveJewel_{i}"))
                }
                "duplicate_item_ref" if let Some(id) = u.stat_id.strip_prefix("item_id:") => {
                    p.instance_id.0.starts_with(&format!("import_item_{id}_"))
                }
                _ => false,
            })
    }

    fn voices_sockets(
        &mut self,
        active: &BTreeSet<u32>,
        dup_jewel_ids: &BTreeSet<SourceInstanceId>,
    ) -> BTreeSet<u32> {
        let pack = self.pack;
        let parents = self
            .out
            .socketed_jewels
            .iter()
            .filter(|(gid, _)| active.contains(gid))
            .flat_map(|(gid, packets)| packets.iter().map(move |p| (*gid, p)));
        let mut grants = Vec::new();
        for (gid, p) in parents {
            for s in &p.slots {
                if s.stat_id == VOICES {
                    grants.push((gid, p, s));
                }
            }
        }
        let valid_source = |gid, p: &SourcePacket| {
            let id = &p.instance_id;
            self.unambiguous_jewel(gid, p)
                && p.provenance.unique != Some(false)
                && !dup_jewel_ids.contains(id)
                && pack
                    .passive(gid)
                    .is_some_and(|n| n.id.starts_with("jewel_slot"))
        };
        // Voices is limited to one. Its three rolls are narrower than the CSD
        // display range and the number of positions reserved on the tree.
        if let &[(gid, p, s)] = grants.as_slice()
            && matches!(s.value, 2. | 3. | 4.)
            && !s.is_local
            && valid_source(gid, p)
        {
            let count = s.value as usize;
            let sockets: BTreeSet<_> = pack
                .jewel_slots
                .iter()
                .filter_map(|&(_, id)| is_voices_socket(pack.passive(id)?).then_some(id))
                .take(count)
                .collect();
            if sockets.len() == count {
                self.out.resolved_slots += 1;
                self.trace
                    .record(&p.instance_id.0, || SourceRoute::JewelSockets);
                return sockets;
            }
        }
        for (_, p, s) in grants {
            self.unsup.log(
                &p.instance_id.0,
                VOICES,
                s.value,
                "invalid_voices_jewel_sockets",
            );
        }
        BTreeSet::new()
    }

    pub(super) fn emit_tree_jewels(
        &mut self,
        jewels: &mut Jewels<'a>,
        active: &BTreeSet<u32>,
        bonus: impl Fn(u32) -> f64,
    ) {
        let pack = self.pack;
        for (gid, mut pkts) in std::mem::take(&mut self.out.socketed_jewels) {
            if !active.contains(&gid) {
                continue;
            }
            if pack.passive(gid).is_some_and(is_sinister_socket) {
                pkts.retain(|p| {
                    self.seen_ids.insert(p.instance_id.clone()) || {
                        self.unsup
                            .log0(&p.instance_id.0, "", "duplicate_instance_id");
                        false
                    }
                });
                for p in &pkts {
                    jewels.colours.include(p);
                }
            } else {
                let (_, n) = super::strip_stat_sum(&mut pkts, VOICES);
                self.out.resolved_slots += n;
                let pct = bonus(gid);
                for p in &mut pkts {
                    super::equipment::scale_item(pack, p, pct, false);
                }
            }
            pkts.retain(|p| !p.slots.is_empty());
            self.out.packets.extend(pkts);
        }
    }

    pub(super) fn active_sockets(
        &mut self,
        allocated: &BTreeSet<u32>,
        jewels: &mut Jewels<'a>,
    ) -> Sockets {
        let pack = self.pack;
        let sinister = |gid| pack.passive(gid).is_some_and(is_sinister_socket);
        let valid = valid_sockets(pack, &self.out.socketed_jewels, "socket_jewel", self.unsup);
        let mut active: BTreeSet<_> = valid
            .intersection(allocated)
            .copied()
            .filter(|&id| !sinister(id))
            .collect();
        // Enforce unique/Historic jewel limits before Voices grants, anoints, radius grants,
        // and packet emission so exceeded sockets fail closed across every jewel path.
        let mut dup_jewel_ids = BTreeSet::new();
        let mut exceeded = BTreeSet::new();
        for (gid, pkts) in &mut self.out.socketed_jewels {
            if !active.contains(gid) {
                continue;
            }
            pkts.retain(|p| {
                self.seen_ids.insert(p.instance_id.clone()) || {
                    dup_jewel_ids.insert(p.instance_id.clone());
                    self.unsup
                        .log0(&p.instance_id.0, "", "duplicate_instance_id");
                    false
                }
            });
            if !jewels.admit(
                pack,
                pkts.iter(),
                format_args!("socket_jewel:{gid}"),
                self.unsup,
            ) {
                active.remove(gid);
                exceeded.insert(*gid);
            }
        }
        // Resolve grants once from ordinary sockets, never from their children.
        let voices = self.voices_sockets(&active, &dup_jewel_ids);
        let enabled = |gid| allocated.contains(&gid) || voices.contains(&gid);
        for (gid, packets) in &self.out.socketed_jewels {
            if packets.is_empty() || !valid.contains(gid) || !sinister(*gid) || !enabled(*gid) {
                continue;
            }
            if packets.iter().any(|p| {
                !self.unambiguous_jewel(*gid, p)
                    || p.provenance.unique != Some(false)
                    || p.slots.iter().any(|s| s.stat_id == VOICES)
            }) {
                self.unsup.log0(
                    format!("socket_jewel:{gid}"),
                    "jewel",
                    "invalid_sinister_jewel",
                );
            } else {
                active.insert(*gid);
            }
        }
        Sockets {
            active,
            voices,
            exceeded,
        }
    }
}
