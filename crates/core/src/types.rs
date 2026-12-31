use serde::{Deserialize, Serialize};

/// Canonical damage elements in PoE2.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DamageType {
    Physical,
    Fire,
    Cold,
    Lightning,
    Chaos,
}

impl DamageType {
    pub(crate) const NAMES: [&str; 5] = ["physical", "fire", "cold", "lightning", "chaos"];
    pub const ALL: [Self; 5] = [
        Self::Physical,
        Self::Fire,
        Self::Cold,
        Self::Lightning,
        Self::Chaos,
    ];

    pub const fn idx(self) -> usize {
        self as usize
    }

    pub(crate) fn from_name(name: &str) -> Option<Self> {
        Self::NAMES
            .iter()
            .position(|&s| s == name)
            .map(|i| Self::ALL[i])
    }
}

/// Supported locales for clipboard decoding and display keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum LocaleCode {
    #[serde(rename = "en")]
    En,
    #[serde(rename = "zh-CN")]
    ZhCn,
    #[serde(rename = "zh-TW")]
    ZhTw,
}

/// Coarse equipment slot context used to disambiguate local vs global item stats.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum SlotKind {
    WeaponMain,
    WeaponOff,
    Armour,
    Shield,
    Jewellery,
    Quiver,
    Flask,
    Charm,
    Jewel,
    #[default]
    Unknown,
}

impl SlotKind {
    /// Whether weapon-local attack/damage/crit/speed mods apply locally here.
    pub const fn is_weapon(self) -> bool {
        self.weapon_index().is_some()
    }

    pub(crate) const fn weapon_index(self) -> Option<usize> {
        match self {
            Self::WeaponMain => Some(0),
            Self::WeaponOff => Some(1),
            _ => None,
        }
    }

    /// Whether armour-local defence mods apply locally here.
    pub const fn is_armour_or_shield(self) -> bool {
        matches!(self, Self::Armour | Self::Shield)
    }
}

/// Identifies a single equipped/allocated instance so duplicate rings or dual-wield
/// hands never collapse into one source.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct SourceInstanceId(pub String);

impl SourceInstanceId {
    pub(crate) fn is_squire(&self) -> bool {
        ["squire_", "import_squire_", "ui_slot:squire_"]
            .iter()
            .any(|prefix| self.0.starts_with(prefix))
    }
}

/// Origin domain of a `SourcePacket`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SourceDomain {
    Item {
        slot: SlotKind,
        #[serde(default)]
        is_local_section: bool,
    },
    Passive,
    Skill {
        effect_id: String,
        set_id: String,
    },
    Clipboard {
        locale: LocaleCode,
        slot: SlotKind,
    },
}

impl SourceDomain {
    pub(crate) fn slot(&self) -> SlotKind {
        match self {
            Self::Item { slot, .. } | Self::Clipboard { slot, .. } => *slot,
            _ => SlotKind::Unknown,
        }
    }
}

/// Ordered stat slot preserving client native `stat_id` and value.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StatSlot {
    pub stat_id: String,
    pub value: f64,
    #[serde(default)]
    pub is_local: bool,
}

/// Authored vs inherited provenance for skill stat sets (e.g. Blood Nova sub-sets).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum StatOrigin {
    #[default]
    Authored,
    Inherited,
    Ignored,
}

/// A charm socket identifies an equipped roll, even when two charms have the same base.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct CharmSource {
    pub slot: u8,
    pub quality: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unique: Option<bool>,
}

/// Traceable provenance attached to every `SourcePacket`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Provenance {
    pub entity_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unique: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unique_name: Option<Box<str>>,
    /// Native modifier tags from the item line. An empty set excludes socketed grants.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mod_tags: Option<Box<str>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ring: Option<u8>,
    /// Once per item, like augments. Count it only while the slot contributes.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub counts_corrupted_item: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub augments: Option<Box<crate::Augments>>,
    /// Before equipment and tree bonuses. Present only on scaled import previews.
    #[serde(default, skip_serializing_if = "<[f64]>::is_empty")]
    pub rolls: Box<[f64]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub charm: Option<CharmSource>,
    /// Imported ring copy depends on both the reflection modifier and the opposite line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reflection: Option<Box<(SourceInstanceId, SourceInstanceId)>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw_text: Option<Box<str>>,
    #[serde(default)]
    pub origin: StatOrigin,
}

/// Single normalized input packet entering the 4-layer rule engine.
/// Native and text paths are strictly mutually exclusive per source instance.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SourcePacket {
    pub instance_id: SourceInstanceId,
    pub domain: SourceDomain,
    pub slots: Vec<StatSlot>,
    #[serde(default)]
    pub provenance: Provenance,
}

impl SourcePacket {
    /// A parameter of a coupled effect must occur exactly once in this source.
    pub(crate) fn unique_value(&self, id: &str) -> Option<f64> {
        let mut rows = self.slots.iter().filter(|s| s.stat_id == id);
        let value = rows.next()?.value;
        (rows.next().is_none() && value.is_finite()).then_some(value)
    }
}
