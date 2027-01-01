use std::ops::{BitAnd, BitAndAssign, BitOr, BitOrAssign};

use serde::{Deserialize, Serialize};

use crate::types::DamageType;

/// 256-bit orthogonal tag mask for skills, weapons, elements, ailments, and armour slots.
/// Matching is strictly `(ctx & req) == req && (ctx & exc) == 0`.
///
/// Serializes as `[u128; 2]` (`[low, high]`). Deserialization accepts both `[u128; 2]`
/// (full 256-bit precision in JSON) and legacy single-integer payloads (mapped to `[low, 0]`)
/// during the 128-to-256-bit migration: `visit_u64` handles legacy JSON masks up to `u64::MAX`
/// losslessly, `visit_u128` handles full 128-bit legacy integers in deserializers that emit
/// `u128` directly, and lossy float fallbacks fail closed rather than dropping bits.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
pub struct TagMask([u128; 2]);

impl TagMask {
    pub const NONE: Self = Self([0, 0]);
    // Action / skill categories (bits 0..23)
    pub const ATTACK: Self = Self::bit(0);
    pub const SPELL: Self = Self::bit(1);
    pub const MELEE: Self = Self::bit(2);
    pub const PROJECTILE: Self = Self::bit(3);
    pub const AREA: Self = Self::bit(4);
    pub const DOT: Self = Self::bit(5);
    pub const CHANNEL: Self = Self::bit(6);
    pub const TRIGGERED: Self = Self::bit(7);
    pub const MINION: Self = Self::bit(8);
    pub const TOTEM: Self = Self::bit(9);
    pub const TRAP: Self = Self::bit(10);
    pub const GRENADE: Self = Self::bit(11);
    pub const WARCRY: Self = Self::bit(12);
    pub const CURSE: Self = Self::bit(13);
    pub const MARK: Self = Self::bit(14);
    pub const AURA: Self = Self::bit(15);
    pub const BANNER: Self = Self::bit(16);
    pub const OFFERING: Self = Self::bit(17);
    pub const FLASK: Self = Self::bit(18);
    pub const CHARM: Self = Self::bit(19);
    pub const THORNS: Self = Self::bit(20);
    pub const SLAM: Self = Self::bit(21);
    pub const SHIELD_SKILL: Self = Self::bit(22);
    pub const SHAPESHIFT: Self = Self::bit(23);
    // Weapon & armour slot qualifiers (bits 24..38)
    pub const BOW: Self = Self::bit(24);
    pub const CROSSBOW: Self = Self::bit(25);
    pub const SWORD: Self = Self::bit(26);
    pub const MACE: Self = Self::bit(27);
    pub const DAGGER: Self = Self::bit(28);
    pub const STAFF: Self = Self::bit(29);
    pub const QUARTERSTAFF: Self = Self::bit(30);
    pub const SHIELD: Self = Self::bit(31);
    pub const ONE_HAND: Self = Self::bit(32);
    pub const TWO_HAND: Self = Self::bit(33);
    pub const HAZARD: Self = Self::bit(34);
    pub const BODY_ARMOUR: Self = Self::bit(35);
    pub const FOCUS: Self = Self::bit(37);
    pub const HELMET: Self = Self::bit(38);
    // Damage elements & ailments (bits 39..52)
    pub const PHYS: Self = Self::bit(39);
    pub const FIRE: Self = Self::bit(40);
    pub const COLD: Self = Self::bit(41);
    pub const LIGHTNING: Self = Self::bit(42);
    pub const CHAOS: Self = Self::bit(43);
    pub const ELEM: Self = Self::bit(44);
    pub const AILMENT: Self = Self::bit(45);
    pub const DAMAGING_AILMENT: Self = Self::bit(46);
    pub const IGNITE: Self = Self::bit(47);
    pub const BLEED: Self = Self::bit(48);
    pub const POISON: Self = Self::bit(49);
    pub const SHOCK: Self = Self::bit(50);
    pub const FREEZE: Self = Self::bit(51);
    pub const CHILL: Self = Self::bit(52);
    // Utility & secondary qualifiers (bits 53..63)
    pub const MOVE: Self = Self::bit(53);
    pub const SPRINT: Self = Self::bit(54);
    pub const ARCHON: Self = Self::bit(55);
    pub const ARCANE_SURGE: Self = Self::bit(56);
    pub const CRUSH: Self = Self::bit(57);
    pub const BLIND: Self = Self::bit(58);
    pub const DAZE: Self = Self::bit(59);
    pub const ONSLAUGHT: Self = Self::bit(60);
    pub const LIFE: Self = Self::bit(61);
    pub const MANA: Self = Self::bit(62);
    pub const ES: Self = Self::bit(63);
    // Extended PoE2 weapon classes (bits 64..69)
    pub const SPEAR: Self = Self::bit(64);
    pub const FLAIL: Self = Self::bit(65);
    pub const CLAW: Self = Self::bit(66);
    pub const AXE: Self = Self::bit(67);
    pub const WAND: Self = Self::bit(68);
    pub const MARTIAL_WEAPON: Self = Self::bit(69);
    pub const RAGE: Self = Self::bit(70);
    pub const FRENZY: Self = Self::bit(71);
    pub const POWER: Self = Self::bit(72);
    pub const ENDURANCE: Self = Self::bit(73);
    pub const HERALD: Self = Self::bit(74);
    pub const GLORY: Self = Self::bit(75);
    pub const NON_DAMAGING_AILMENT: Self = Self::bit(76);
    pub const MAIM: Self = Self::bit(77);
    pub const KNOCKBACK: Self = Self::bit(78);
    pub const COMPANION: Self = Self::bit(79);
    pub const STRIKE: Self = Self::bit(80);
    pub const INSTANT: Self = Self::bit(81);
    pub const ACTIVE_BLOCK: Self = Self::bit(82);
    pub const COMMAND: Self = Self::bit(83);
    pub const WARD: Self = Self::bit(84);
    pub const ARCHMAGE: Self = Self::bit(85);
    pub const RAIN: Self = Self::bit(86);
    pub const PROJECTILE_NUMBER: Self = Self::bit(87);
    pub const PROJECTILE_SPEED: Self = Self::bit(88);
    pub const FIXED_PROJECTILES: Self = Self::bit(89);
    pub const NO_CHAIN: Self = Self::bit(90);
    pub const NO_TERRAIN_CHAIN: Self = Self::bit(91);
    pub const WASTING: Self = Self::bit(92);
    pub const HINDER: Self = Self::bit(93);
    pub const WITHER: Self = Self::bit(94);
    pub const FISSURE: Self = Self::bit(95);
    pub const TEACHINGS: Self = Self::bit(96);
    pub const STUN: Self = Self::bit(97);
    pub const PIN: Self = Self::bit(98);
    pub const ELECTROCUTE: Self = Self::bit(99);
    pub const WEAPON: Self = Self::bit(100);
    pub const DEBILITATE: Self = Self::bit(101);
    pub const BEAR: Self = Self::bit(102);
    pub const NORMAL_STRIKE: Self = Self::bit(103);
    pub const FINAL_STRIKE: Self = Self::bit(104);
    pub const EXPOSURE: Self = Self::bit(105);
    pub const CASCADABLE: Self = Self::bit(106);
    pub const ECHO: Self = Self::bit(107);
    pub const INVOCATION: Self = Self::bit(108);
    pub const CRITICAL: Self = Self::bit(109);
    pub const UNHOLY_MIGHT: Self = Self::bit(110);
    pub const META: Self = Self::bit(111);
    pub const PERSISTENT_BUFF: Self = Self::bit(112);
    pub const SPIRIT: Self = Self::bit(113);
    pub const CORRUPTED_BLOOD: Self = Self::bit(114);
    pub const FRAGMENT: Self = Self::bit(115);
    pub const COMBO: Self = Self::bit(116);
    pub const ORB: Self = Self::bit(117);
    pub const STORM: Self = Self::bit(118);
    pub const SECONDARY: Self = Self::bit(119);
    pub const ARROW: Self = Self::bit(120);
    pub const MELEE_WEAPON: Self = Self::bit(121);
    pub const IMMOBILISATION: Self = Self::bit(122);
    pub const AFTERSHOCK: Self = Self::bit(123);
    pub const PROXY: Self = Self::bit(124);
    pub const FLAMMABILITY: Self = Self::bit(125);
    pub const FIRE_SKILL: Self = Self::bit(126);
    pub const IMPALE: Self = Self::bit(127);
    pub const REPEATABLE: Self = Self::bit(128);
    pub const NOVA: Self = Self::bit(129);
    pub const PLANT: Self = Self::bit(130);
    pub const MAIN_HAND: Self = Self::bit(131);
    pub const GROUND: Self = Self::bit(132);
    pub const READIED_STANCE: Self = Self::bit(133);
    pub const BLOOD_GROUND: Self = Self::bit(134);
    pub const JAGGED_GROUND: Self = Self::bit(135);
    pub const EQUIPMENT: Self = Self::bit(136);
    pub const BONE: Self = Self::bit(137);
    pub const DEFILER: Self = Self::bit(138);
    pub const BOOTS: Self = Self::bit(139);
    pub const GLOVES: Self = Self::bit(140);
    pub const BALLISTA: Self = Self::bit(141);
    pub const MERGING: Self = Self::bit(142);
    pub const INDIRECT: Self = Self::PROXY
        .or(Self::TOTEM)
        .or(Self::TRAP)
        .or(Self::TRIGGERED)
        .or(Self::MINION);

    pub const fn from_u128(low: u128) -> Self {
        Self([low, 0])
    }

    pub const fn bit(n: u32) -> Self {
        assert!(n < 256, "TagMask bit index out of range");
        if n < 128 {
            Self([1u128 << n, 0])
        } else {
            Self([0, 1u128 << (n - 128)])
        }
    }

    pub const fn is_empty(self) -> bool {
        (self.0[0] | self.0[1]) == 0
    }

    pub const fn or(self, other: Self) -> Self {
        Self([self.0[0] | other.0[0], self.0[1] | other.0[1]])
    }

    pub const fn union(self, other: Self) -> Self {
        self.or(other)
    }

    pub const fn and(self, other: Self) -> Self {
        Self([self.0[0] & other.0[0], self.0[1] & other.0[1]])
    }

    pub const fn without(self, other: Self) -> Self {
        Self([self.0[0] & !other.0[0], self.0[1] & !other.0[1]])
    }

    pub const fn intersects(self, other: Self) -> bool {
        ((self.0[0] & other.0[0]) | (self.0[1] & other.0[1])) != 0
    }

    pub const fn contains(self, req: Self) -> bool {
        (self.0[0] & req.0[0]) == req.0[0] && (self.0[1] & req.0[1]) == req.0[1]
    }

    pub const fn count_ones(self) -> u32 {
        self.0[0].count_ones() + self.0[1].count_ones()
    }

    pub(crate) const AILMENTS: [(&'static str, Self); 7] = [
        ("chill", Self::CHILL),
        ("freeze", Self::FREEZE),
        ("ignite", Self::IGNITE),
        ("shock", Self::SHOCK),
        ("electrocute", Self::ELECTROCUTE),
        ("bleed", Self::BLEED),
        ("poison", Self::POISON),
    ];

    pub(crate) const OTHER_DEBUFFS: [(&'static str, Self); 6] = [
        ("blind", Self::BLIND),
        ("maim", Self::MAIM),
        ("hinder", Self::HINDER),
        ("exposure", Self::EXPOSURE),
        ("corrupted_blood", Self::CORRUPTED_BLOOD),
        ("flammability", Self::FLAMMABILITY),
    ];

    pub(crate) fn ailment_or_pin(name: &str) -> Option<Self> {
        match name {
            "pin" => Some(Self::PIN),
            _ => Self::AILMENTS.iter().find(|(k, _)| *k == name).map(|p| p.1),
        }
    }

    pub(crate) fn ailment_ctx(self) -> Self {
        let control = match self {
            Self::STUN | Self::PIN => return self | Self::IMMOBILISATION,
            Self::FREEZE | Self::ELECTROCUTE => Self::IMMOBILISATION,
            _ => Self::NONE,
        };
        let category = match self {
            Self::BLEED | Self::POISON => Self::DAMAGING_AILMENT,
            Self::IGNITE => Self::DAMAGING_AILMENT | Self::ELEM,
            Self::CHILL | Self::FREEZE => Self::NON_DAMAGING_AILMENT | Self::ELEM | Self::COLD,
            _ => Self::NON_DAMAGING_AILMENT | Self::ELEM,
        };
        self | Self::AILMENT | category | control
    }

    /// Generic hit and conversion paths cannot consume these tags. Dedicated keys opt in explicitly.
    pub const UNMODELED_TAGS: Self = Self::OFFERING;

    pub const fn matches(self, req: Self, exc: Self) -> bool {
        self.contains(req) && !self.intersects(exc)
    }

    /// Single-element requirement bit (without `ELEM`).
    pub const fn element_req(dt: DamageType) -> Self {
        Self::bit(39 + dt.idx() as u32)
    }

    /// Context mask for a specific `DamageType`; elemental types also set `ELEM`.
    pub const fn damage_ctx(dt: DamageType) -> Self {
        let base = Self::bit(39 + dt.idx() as u32);
        if matches!(
            dt,
            DamageType::Fire | DamageType::Cold | DamageType::Lightning
        ) {
            base.or(Self::ELEM)
        } else {
            base
        }
    }
}

impl BitOr for TagMask {
    type Output = Self;
    fn bitor(self, rhs: Self) -> Self {
        self.or(rhs)
    }
}
impl BitOrAssign for TagMask {
    fn bitor_assign(&mut self, rhs: Self) {
        *self = self.or(rhs);
    }
}
impl BitAnd for TagMask {
    type Output = Self;
    fn bitand(self, rhs: Self) -> Self {
        self.and(rhs)
    }
}
impl BitAndAssign for TagMask {
    fn bitand_assign(&mut self, rhs: Self) {
        *self = self.and(rhs);
    }
}

impl<'de> Deserialize<'de> for TagMask {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct TagMaskVisitor;

        impl<'de> serde::de::Visitor<'de> for TagMaskVisitor {
            type Value = TagMask;

            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a [u128; 2] tag mask or legacy u128")
            }

            fn visit_u64<E: serde::de::Error>(self, v: u64) -> Result<Self::Value, E> {
                Ok(TagMask::from_u128(u128::from(v)))
            }

            fn visit_u128<E: serde::de::Error>(self, v: u128) -> Result<Self::Value, E> {
                Ok(TagMask::from_u128(v))
            }

            fn visit_seq<A: serde::de::SeqAccess<'de>>(
                self,
                mut seq: A,
            ) -> Result<Self::Value, A::Error> {
                let lo = seq
                    .next_element::<u128>()?
                    .ok_or_else(|| serde::de::Error::invalid_length(0, &self))?;
                let hi = seq
                    .next_element::<u128>()?
                    .ok_or_else(|| serde::de::Error::invalid_length(1, &self))?;
                if seq.next_element::<serde::de::IgnoredAny>()?.is_some() {
                    return Err(serde::de::Error::invalid_length(3, &self));
                }
                Ok(TagMask([lo, hi]))
            }
        }

        deserializer.deserialize_any(TagMaskVisitor)
    }
}

#[cfg(test)]
mod tests {
    use super::TagMask;

    #[test]
    fn tagmask_supports_full_256_bit_range_and_preserves_low_bits() {
        assert!(TagMask::NONE.is_empty());
        assert_eq!(TagMask::NONE.count_ones(), 0);
        assert_eq!(TagMask::ATTACK, TagMask::bit(0));
        assert_eq!(TagMask::HAZARD, TagMask::bit(34));
        assert_eq!(TagMask::IMPALE, TagMask::bit(127));
        assert_eq!(
            (TagMask::REPEATABLE
                | TagMask::NOVA
                | TagMask::PLANT
                | TagMask::MAIN_HAND
                | TagMask::GROUND
                | TagMask::READIED_STANCE
                | TagMask::BLOOD_GROUND
                | TagMask::JAGGED_GROUND
                | TagMask::EQUIPMENT
                | TagMask::BONE
                | TagMask::DEFILER
                | TagMask::BOOTS
                | TagMask::GLOVES)
                .count_ones(),
            13
        );
        assert_eq!(TagMask::from_u128(1), TagMask::ATTACK);
        assert_eq!(
            TagMask::ATTACK.union(TagMask::IMPALE),
            TagMask::ATTACK.or(TagMask::IMPALE)
        );
        assert_eq!(
            TagMask::from_u128((1u128 << 127) | 1),
            TagMask::ATTACK.union(TagMask::IMPALE)
        );

        let hi0 = TagMask::bit(128);
        let hi_last = TagMask::bit(255);
        assert!(!hi0.is_empty());
        assert!(!hi_last.is_empty());
        assert_ne!(TagMask::IMPALE, hi0);
        assert!(!TagMask::IMPALE.intersects(hi0));

        let mut combined = TagMask::ATTACK.union(TagMask::IMPALE).union(hi0);
        combined |= hi_last;
        assert_eq!(combined.count_ones(), 4);
        assert!(combined.contains(TagMask::ATTACK | hi0));
        assert!(combined.contains(TagMask::IMPALE | hi_last));
        assert!(combined.matches(
            TagMask::ATTACK | hi_last,
            TagMask::SPELL | TagMask::bit(200)
        ));
        assert!(!combined.matches(TagMask::ATTACK | hi_last, hi0));
        assert!(!combined.matches(TagMask::ATTACK | TagMask::bit(200), TagMask::NONE));

        let stripped = combined.without(hi0 | TagMask::ATTACK);
        assert_eq!(stripped, TagMask::IMPALE | hi_last);
        assert_eq!(stripped & (TagMask::IMPALE | hi0), TagMask::IMPALE);
        assert_eq!(stripped.count_ones(), 2);

        let json = serde_json::to_string(&combined).unwrap();
        let roundtrip: TagMask = serde_json::from_str(&json).unwrap();
        assert_eq!(roundtrip, combined);
    }

    #[test]
    fn tagmask_deserializes_legacy_u128_and_new_pair_formats() {
        use serde::Deserialize;
        use serde::de::value::{Error as ValueError, U128Deserializer};

        // Legacy JSON integers up to u64::MAX map losslessly to [low, 0].
        let small: TagMask = serde_json::from_str("1").unwrap();
        assert_eq!(small, TagMask::ATTACK);
        let low_mask = TagMask::ATTACK | TagMask::FIRE | TagMask::ES;
        let low_json = serde_json::from_str::<TagMask>(&low_mask.0[0].to_string()).unwrap();
        assert_eq!(low_json, low_mask);

        // Full 128-bit legacy u128 integers map losslessly via visit_u128.
        let legacy_u128_val = (1u128 << 127) | (1u128 << 64) | 1u128;
        let legacy =
            TagMask::deserialize(U128Deserializer::<ValueError>::new(legacy_u128_val)).unwrap();
        assert_eq!(legacy, TagMask::from_u128(legacy_u128_val));
        assert_eq!(legacy, TagMask::ATTACK | TagMask::SPEAR | TagMask::IMPALE);
        // Standard serde_json without arbitrary_precision falls back to f64 above u64::MAX;
        // fail closed rather than silently dropping low bits.
        assert!(serde_json::from_str::<TagMask>(&legacy_u128_val.to_string()).is_err());

        // New [u128; 2] wire format round-trips full 256-bit values (including bits >= 64 and >= 128).
        let high = TagMask::ATTACK
            | TagMask::SPEAR
            | TagMask::IMPALE
            | TagMask::bit(128)
            | TagMask::bit(200)
            | TagMask::bit(255);
        let serialized = serde_json::to_string(&high).unwrap();
        assert!(serialized.starts_with('[') && serialized.ends_with(']'));
        let decoded: TagMask = serde_json::from_str(&serialized).unwrap();
        assert_eq!(decoded, high);

        // Malformed lengths or negative values fail closed.
        for bad in ["[]", "[1]", "[1, 2, 3]", "-1"] {
            assert!(serde_json::from_str::<TagMask>(bad).is_err(), "{bad}");
        }
    }

    #[test]
    #[should_panic(expected = "TagMask bit index out of range")]
    fn tagmask_bit_rejects_out_of_range_index() {
        let _ = TagMask::bit(256);
    }
}
