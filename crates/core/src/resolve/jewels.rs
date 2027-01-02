//! Jewel pairs depend on the bases still contributing to this evaluation.
use super::{BuildSpec, SourcePacket, is_player_jewel};
use crate::ConditionKey;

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
