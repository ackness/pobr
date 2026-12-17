use crate::stat::StatId;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ItemBaseId(String);

impl From<&str> for ItemBaseId {
    fn from(value: &str) -> Self {
        Self(value.into())
    }
}

impl std::fmt::Display for ItemBaseId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ItemRarity {
    Normal,
    Magic,
    Rare,
    Unique,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Socket {
    pub group: u8,
}

/// Displayed item values read from exported text, including the item's local
/// modifiers and quality where applicable. They may predate the current game data.
///
/// Armour, evasion and energy shield are recomputed from a known catalog base,
/// local modifiers and quality; these fields are a fallback for unknown bases.
/// Per-level defence is added separately at the player's level. `None` means the
/// item text had no such line. Spirit and Ward follow their own calculation rules.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RolledDefence {
    pub armour: Option<f64>,
    pub evasion: Option<f64>,
    pub energy_shield: Option<f64>,
    /// Spirit as rolled, from the `Spirit:` line on a sceptre. Already includes
    /// the item's local `increased Spirit` and `+N to Spirit`
    /// (`item.spiritValue`, Item.lua:523/:1724-1727).
    pub spirit: Option<f64>,
    /// Ward as rolled, from the `Ward:` line (`armourData.Ward` in PoB2).
    pub ward: Option<f64>,
}

/// Which section of an [`Item`] holds a parsed modifier line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ItemModSectionKind {
    Implicit,
    Explicit,
    Enchant,
}

/// Origin annotations captured when parsing raw item text (`{crafted}`,
/// `{enchant}`, `{rune}`, `{desecrated}`, `{fractured}`, `{tags:...}`).
///
/// Keyed by `(section, text)` so downstream section filtering (e.g. removing
/// inactive `Bonded:` lines from `enchant_texts`) never invalidates positions.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ItemModLineMeta {
    pub section: ItemModSectionKind,
    pub text: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub crafted: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub enchant: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub rune: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub desecrated: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fractured: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Item {
    pub base: ItemBaseId,
    pub rarity: ItemRarity,
    pub quality: u8,
    /// Set by the `Corrupted` line in the item text. Gates things like The
    /// Adorned's jewel-effect scaling, which only counts corrupted magic jewels.
    pub corrupted: bool,
    /// Implicit mod lines — the ones inherent to the base type. Attributed to
    /// `SourceKind::ItemImplicit`.
    pub implicit_texts: Vec<String>,
    /// Explicit mod lines — prefixes and suffixes. Attributed to
    /// `SourceKind::ItemAffix`. The name is historical; it predates the split
    /// into implicit/explicit/enchant and is kept for compatibility.
    pub modifier_texts: Vec<String>,
    /// Enchant mod lines. Attributed to `SourceKind::ItemEnchant`.
    pub enchant_texts: Vec<String>,
    /// Imported display values can disambiguate same-named armour bases.
    /// They only replace calculated defences for unknown bases.
    pub rolled_defence: RolledDefence,
    /// What the item's sockets hold (Runes, Idols, Soul Cores), by name, from
    /// the `Rune:` and `Soul Core:` lines; an empty socket is not listed. Their
    /// modifiers are among the item's own lines. The names say how many
    /// sockets are filled, which `per Socket filled` modifiers scale on, and
    /// which of the item's `Bonded:` modifiers belong to an Idol.
    pub socketed: Vec<String>,
    pub parsed_stats: Vec<StatId>,
    /// Origin annotations preserved from raw item text for modifier lines that
    /// carried markers (`{crafted}`, `{enchant}`, `{rune}`, `{desecrated}`,
    /// `{fractured}`, or `{tags:...}`). Empty for programmatically built items.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mod_line_meta: Vec<ItemModLineMeta>,
}

/// An equipment slot. [`Self::id`] gives the stable string used when attributing
/// mods to a slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EquipmentSlot {
    Weapon1,
    Weapon2,
    Helmet,
    BodyArmour,
    Gloves,
    Boots,
    Amulet,
    Ring1,
    Ring2,
    /// Third ring slot, granted by the Ritualist notable Unfurled Finger. Only
    /// counts once a node carrying `AdditionalRingSlot` is allocated; the
    /// orchestrator enforces that (CalcSetup.lua:821).
    Ring3,
    Belt,
    /// Prospero's Blade grants two AssassinCoin slots (has_ascendancy_assassin_contracts).
    Coin1,
    Coin2,
}

impl EquipmentSlot {
    /// Every slot, in declaration order.
    pub const ALL: [Self; 13] = [
        Self::Weapon1,
        Self::Weapon2,
        Self::Helmet,
        Self::BodyArmour,
        Self::Gloves,
        Self::Boots,
        Self::Amulet,
        Self::Ring1,
        Self::Ring2,
        Self::Ring3,
        Self::Belt,
        Self::Coin1,
        Self::Coin2,
    ];

    /// Stable id used inside the engine. Display text is resolved by the Web UI.
    pub fn id(self) -> &'static str {
        match self {
            Self::Weapon1 => "weapon1",
            Self::Weapon2 => "weapon2",
            Self::Helmet => "helmet",
            Self::BodyArmour => "bodyarmour",
            Self::Gloves => "gloves",
            Self::Boots => "boots",
            Self::Amulet => "amulet",
            Self::Ring1 => "ring1",
            Self::Ring2 => "ring2",
            Self::Ring3 => "ring3",
            Self::Belt => "belt",
            Self::Coin1 => "coin1",
            Self::Coin2 => "coin2",
        }
    }
}

/// A slot for a Transcendent limb: two arms and two legs that the character
/// wears beside the equipment (the game's item classes `IncursionArm` and
/// `IncursionLeg`). A limb's modifiers are its own lines, global like a
/// jewel's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LimbSlot {
    Arm1,
    Arm2,
    Leg1,
    Leg2,
}

impl LimbSlot {
    /// Every slot, in declaration order.
    pub const ALL: [Self; 4] = [Self::Arm1, Self::Arm2, Self::Leg1, Self::Leg2];

    /// Stable id used inside the engine, as for [`EquipmentSlot::id`].
    pub fn id(self) -> &'static str {
        match self {
            Self::Arm1 => "arm1",
            Self::Arm2 => "arm2",
            Self::Leg1 => "leg1",
            Self::Leg2 => "leg2",
        }
    }

    /// The slot named by a stable id.
    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|slot| slot.id() == id)
    }

    /// The slot's name in a Path of Building build (`<Slot name="Arm 1">`).
    pub fn pob_name(self) -> &'static str {
        match self {
            Self::Arm1 => "Arm 1",
            Self::Arm2 => "Arm 2",
            Self::Leg1 => "Leg 1",
            Self::Leg2 => "Leg 2",
        }
    }

    /// The slot a Path of Building build names.
    pub fn from_pob_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|slot| slot.pob_name() == name)
    }

    /// The game's item class of the limbs this slot takes.
    pub fn item_class(self) -> &'static str {
        match self {
            Self::Arm1 | Self::Arm2 => "IncursionArm",
            Self::Leg1 | Self::Leg2 => "IncursionLeg",
        }
    }
}

/// An equipment slot worn by the Knight ascendancy's Summon Squire companion:
/// two weapon slots plus Helmet, Body Armour, Gloves and Boots.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SquireSlot {
    Weapon1,
    Weapon2,
    Helmet,
    BodyArmour,
    Gloves,
    Boots,
}

impl SquireSlot {
    /// Every slot, in declaration order.
    pub const ALL: [Self; 6] = [
        Self::Weapon1,
        Self::Weapon2,
        Self::Helmet,
        Self::BodyArmour,
        Self::Gloves,
        Self::Boots,
    ];

    /// Stable id used inside the engine and API (`squire_weapon1`, …).
    pub fn id(self) -> &'static str {
        match self {
            Self::Weapon1 => "squire_weapon1",
            Self::Weapon2 => "squire_weapon2",
            Self::Helmet => "squire_helmet",
            Self::BodyArmour => "squire_bodyarmour",
            Self::Gloves => "squire_gloves",
            Self::Boots => "squire_boots",
        }
    }

    /// The slot named by a stable id.
    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|slot| slot.id() == id)
    }

    /// The slot's name in a Path of Building build (`<Slot name="Squire Weapon 1">`).
    pub fn pob_name(self) -> &'static str {
        match self {
            Self::Weapon1 => "Squire Weapon 1",
            Self::Weapon2 => "Squire Weapon 2",
            Self::Helmet => "Squire Helmet",
            Self::BodyArmour => "Squire Body Armour",
            Self::Gloves => "Squire Gloves",
            Self::Boots => "Squire Boots",
        }
    }

    /// The slot a Path of Building build names.
    pub fn from_pob_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|slot| slot.pob_name() == name)
    }

    /// The corresponding player equipment slot kind.
    pub fn equipment_slot(self) -> EquipmentSlot {
        match self {
            Self::Weapon1 => EquipmentSlot::Weapon1,
            Self::Weapon2 => EquipmentSlot::Weapon2,
            Self::Helmet => EquipmentSlot::Helmet,
            Self::BodyArmour => EquipmentSlot::BodyArmour,
            Self::Gloves => EquipmentSlot::Gloves,
            Self::Boots => EquipmentSlot::Boots,
        }
    }
}

/// Whether `item_class` is any shield class (including 1.0's split shield classes).
pub fn is_shield_item_class(item_class: &str) -> bool {
    matches!(
        item_class,
        "Shield"
            | "Shields"
            | "Tower Shield"
            | "Tower Shields"
            | "TowerShield"
            | "Crest Shield"
            | "Crest Shields"
            | "CrestShield"
            | "Targe"
            | "Targes"
            | "Buckler"
            | "Bucklers"
    )
}
