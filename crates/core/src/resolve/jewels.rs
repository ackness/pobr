//! Jewel pairs depend on the bases still contributing to this evaluation.
use super::{
    BaseItemRecord, BuildSpec, GamePack, SlotKind, SourceDomain, SourceInstanceId, SourcePacket,
    is_player_jewel,
};
use crate::ConditionKey;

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
    pub(crate) fn from_base(id: &str) -> Option<Self> {
        match id.strip_prefix("Metadata/Items/Jewels/")? {
            "JewelStr" | "JewelRadiusStr" => Some(Self::Ruby),
            "JewelDex" | "JewelRadiusDex" => Some(Self::Emerald),
            "JewelInt" | "JewelRadiusInt" => Some(Self::Sapphire),
            _ => None,
        }
    }
}

#[derive(Default)]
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

    pub(super) fn include(&mut self, packet: &SourcePacket) {
        if is_player_jewel(packet)
            && let Some(colour) = Colour::from_base(&packet.provenance.entity_id)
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
