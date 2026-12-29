use std::ops::{BitAnd, BitAndAssign, BitOr, BitOrAssign};

use serde::{Deserialize, Serialize};

use crate::types::DamageType;

/// 256-bit orthogonal tag mask for skills, weapons, elements, ailments, and armour slots.
/// Matching is strictly `(ctx & req) == req && (ctx & exc) == 0`.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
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
    pub const HAZARD: Self = Self::bit(34);
    pub const FLAMMABILITY: Self = Self::bit(125);
    pub const FIRE_SKILL: Self = Self::bit(126);
    pub const IMPALE: Self = Self::bit(127);
    pub const INDIRECT: Self = Self::PROXY
        .or(Self::TOTEM)
        .or(Self::TRAP)
        .or(Self::TRIGGERED)
        .or(Self::MINION);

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

    /// Tags with no `calc/` consumer; any modifier requiring them fails closed as unexecuted.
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

        let hi0 = TagMask::bit(128);
        let hi_last = TagMask::bit(255);
        assert!(!hi0.is_empty());
        assert!(!hi_last.is_empty());
        assert_ne!(TagMask::IMPALE, hi0);
        assert!(!TagMask::IMPALE.intersects(hi0));

        let mut combined = TagMask::ATTACK.or(TagMask::IMPALE).or(hi0);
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
    #[should_panic(expected = "TagMask bit index out of range")]
    fn tagmask_bit_rejects_out_of_range_index() {
        let _ = TagMask::bit(256);
    }
}
