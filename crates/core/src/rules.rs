//! Orthogonal semantic rule engine:
//! `SourcePacket` -> `BindingRegistry` -> typed `EffectOp` (`ModKey` + `TagMask([u128; 2])` + `ModTag`)
//! + explicit `Unsupported` / `NoCombatEffect` reporting (zero silent drops).

use std::borrow::Cow;
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::ops::{BitAnd, BitAndAssign, BitOr, BitOrAssign};

use serde::{Deserialize, Serialize};

use crate::resolve::UnsupLog;
use crate::types::{DamageType, SourceInstanceId, SourcePacket, StatSlot};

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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TargetSel {
    SelfItem,
    Player,
    Enemy,
    Minion,
    Shade,
    AlliesInPresence,
    SupportedSkill,
    /// A valid linked buff grants this modifier to its owner across skills.
    BuffOwner,
}

/// Typed scenario/combat conditions shared between bindings and build patches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConditionKey {
    DuringFlask,
    DuringManaFlask,
    Onslaught,
    OnLowLife,
    OnFullLife,
    OnLowMana,
    HighMana,
    WhileLeeching,
    WhileLifeLeeching,
    WhileEsLeeching,
    WhileMissingWard,
    NotHitRecently,
    BeenHitRecently,
    LostGhostShroudRecently,
    BlockedRecently,
    AffectedByHerald,
    AffectedByHeraldAsh,
    AffectedByHeraldIce,
    AffectedByHeraldThunder,
    WhileMoving,
    Sprinting,
    MeleeHitRecently,
    CritRecently,
    EnemyMarked,
    EnemyImmobilised,
    EnemyFrozen,
    EnemyDazed,
    EnemyCrushed,
    EnemyMagic,
    EnemyRare,
    EnemyRareOrUnique,
    EnemyCursed,
    EnemyAlwaysDecayed,
    #[serde(skip)]
    EnemyCursedByYou,
    EnemyOutsideCursedGround,
    WhileFrozen,
    WhileShocked,
    WhilePoisoned,
    OnElementalGround,
    OnConsecratedGround,
    WhileSurrounded,
    #[serde(skip)]
    NoNearbyEnemies,
    Ambushing,
    UsedFromReadied,
    UsedFromReadiedRecently,
    EmpoweredAttack,
    Boosted,
    #[serde(skip)]
    AncestrallyBoosted,
    InfusionCollected(DamageType),
    LightningInfused,
    EffectiveMode,
    BannerPlanted,
    EnemyInBanner,
    ArcaneSurge,
    UsedWarcryRecently,
    InfernalCryEmpowered,
    WhispersEmpowered,
    DualWielding,
    HasRage,
    GainedRageRecently,
    WeaponSetOne,
    WeaponSetTwo,
    Above90PctMana,
    EnemyLowLife,
    EnemyIsolated,
    HaveMomentum,
    #[serde(skip)]
    EnragedSkill,
    #[serde(skip)]
    PaidLifeCost,
    HasIceBite,
    BuffLifetap,
    EnemyBleeding,
    EnemyMoving,
    BleedAggravated,
    WhileBleeding,
    ImpaledRecently,
    EnemyArmourBroken,
    EnemyArmourSundered,
    ConsumedInfusionRecently,
    ConsumedCorpseRecently,
    AtMaxRage,
    EnemyBlinded,
    CriticalKill,
    #[serde(skip)]
    EnemyInPresence,
    #[serde(skip)]
    EnemyPoisoned,
    #[serde(skip)]
    EnemyAffectedByAilment,
    #[serde(skip)]
    EnemyWasting,
    EnemyHindered,
    EnemyMaimed,
    KilledRecently,
    UsedManaFlaskRecently,
    ConsumedPowerChargeRecently,
    ConsumedEnduranceChargeRecently,
    ConsumedFrenzyChargeRecently,
    #[serde(skip)]
    HasCharge,
    RaisingShield,
    MeleeHitEnemyRecently,
    CharmActive,
    GuardActive,
    EnemyIntimidated,
    EnemyDebilitated,
    EnemyIgnited,
    EnemyElectrocuted,
    EnemyElectrocutedByYou,
    EnemyPinned,
    EnemyShocked,
    EnemyFullLife,
    EnemyCloseRange,
    OnFullEs,
    OnLowEs,
    TakenSavageHitRecently,
    Attacking,
    InStealth,
    TriggeredSkillRecently,
    UsedLifeFlaskRecently,
    UsedMarkRecently,
    StunnedEnemyRecently,
    IncomingProjectileAttack,
    OnLeyline,
    MajorityRedSupports,
    MajorityGreenSupports,
    MajorityBlueSupports,
    MostSupports(ScenarioVar),
    HelmetArmourGtEvasion,
    HelmetEvasionGtArmour,
    HasRubyEmerald,
    HasEmeraldSapphire,
    HasRubySapphire,
    ShieldWallSlammed,
    HasStoneSkin,
    Shapeshifted,
    Bonded,
    ChangedToAnimalRecently,
    DodgeRolling,
    DodgeRolledRecently,
    UsedTravelSkillRecently,
    AffectedByDamagingAilment,
    EnemyChilled,
    EnemyHighAlert,
    HasAllyInPresence,
    CompanionInPresence,
    PackCommanded,
    AllMinionsAreCompanions,
    WhileManaLeeching,
    HitEnemyRecently,
    StunnedRecently,
    HeavyStunnedRecently,
    StunnedWithTwoHandedMeleeRecently,
    HeavyStunnedEnemyRecently,
    ChilledEnemyRecently,
    IgnitedEnemyRecently,
    ShockedEnemyRecently,
    EnemyStunned,
    EnemyHeavyStunned,
    EnemyUnique,
    #[serde(skip)]
    Within(ScenarioVar, u8),
    #[serde(skip)]
    UsedFlaskWithin(u8),
    Channelling,
    TotemActive,
    ArchonActive,
    EnemyInYourStorm,
    InYourStorm,
    EnemyOnChilledGround,
    EnemyOnIgnitedGround,
    EnemyOnShockedGround,
    EnemyCoveredInAsh,
    NoLifeFlaskUses,
    CastSpellRecently,
    SprintedRecently,
    EnemyUndead,
    EnemyBeast,
    EnemyDemon,
    BloodthirstyGladiator,
    SkilledGladiator,
    GladiatorsProwess,
    RedbladeFerocity,
    BladePillarInPresence,
    CurseHalfExpired,
    #[serde(skip)]
    EnemyBurning,
    #[serde(skip)]
    EnemyUndeadOrDemon,
    #[serde(skip)]
    DetonationHit,
}

/// Named numeric scenario variables referenced by scaling/threshold tags.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScenarioVar {
    PowerCharges,
    FrenzyCharges,
    #[serde(skip)]
    FrenzyChargesOnUse,
    EnduranceCharges,
    EnemyArmourRemoved,
    PoisonStacksOnEnemy,
    PoisonStacksOnSelf,
    PoisonsAppliedRecently,
    CursesOnEnemy,
    Rage,
    StrengthMotes,
    DexterityMotes,
    IntelligenceMotes,
    WindDancerStacks,
    MountainTeachings,
    SecondsSinceMountainTeaching,
    ScavengedPlatingStacks,
    JadeStacks,
    TrinityResonance,
    ConfluxElement,
    EnemyElementalAilments,
    FreezeConsumed,
    PlayerLevel,
    PlayerInt,
    PlayerMaxLife,
    PlayerMaxMana,
    CommandSkillsUsedRecently,
    CooldownSkillsUsedLastEightSeconds,
    SkillsOnCooldown,
    /// Retained for reading existing builds. Current banners only spend Glory.
    BannerValour,
    WitheredStacks,
    EnemyShockEffect,
    CriticalWeaknessStacks,
    SocketedRunes,
    SocketedIdols,
    NearbyEnemies,
    MarkedTargetEnemies,
    FrostBombPulses,
    SecondsSinceRodAttached,
    SecondsSinceInsideManaTempest,
    SecondsSincePinnacleOfPower,
    SigilStages,
    RestorationStages,
    NearbyRareOrUniqueEnemies,
    NearbySecondaryEnemies,
    CorruptedItems,
    GrandSpectrumCount,
    RedSupportsSocketed,
    GreenSupportsSocketed,
    BlueSupportsSocketed,
    ShotNumber,
    SkillLifeCost,
    TriggerRate,
    TriggerEventsPerSecond,
    TriggerEnergyPerEvent,
    Combo,
    PurpleFlames,
    SacrificialFlames,
    ExternalDecayPerSecond,
    EnemyBloodLoss,
    ConsumedDecay,
    DemonFlameStacks,
    TailwindStacks,
    JaggedEdges,
    UniqueSpellsCastRecently,
    DifferentWarcriesUsedRecently,
    PersistentMinionTypesInPresence,
    WarcriesUsedRecently,
    AttacksUsedRecently,
    MeleeAttacksUsedRecently,
    PriorMeleeAttacks,
    PriorSlams,
    ChannellingSeconds,
    StoicismSeconds,
    SecondsSinceAncestralBoost,
    SecondsSinceRareHeavyStun,
    SecondsSinceCombustionKill,
    SecondsSinceParryConsumed,
    EnemiesKilledRecently,
    EnemyHitsTakenRecently,
    HitsDealtRecently,
    EnemyBleedAge,
    BlocksLastTenSeconds,
    IncomingCritBonus,
    SecondsSinceEnemyEnteredPresence,
    SecondsSinceEnemyLeftPresence,
    SecondsSincePowerChargeGained,
    SecondsSinceEnemyHitYou,
    SecondsSinceHitTaken,
    SecondsSinceEnemyHitOnLowLife,
    SecondsSinceKill,
    SecondsSinceBoostedKill,
    SecondsSinceLongSprint,
    SecondsSinceMarkActivation,
    SecondsSinceHitOnTarget,
    SecondsSinceBlindingTarget,
    SecondsSinceShockingTarget,
    SecondsSinceImmobilisingTarget,
    SecondsSinceStealthBroken,
    SecondsSinceGlorySkill,
    SecondsSinceEsRechargeStart,
    SecondsSinceCrit,
    SecondsSinceSupportedCull,
    SecondsSinceMeleeHit,
    SecondsSincePowerChargeConsumed,
    SecondsSinceCorpseConsumed,
    SecondsSinceFrenzyChargeConsumed,
    SecondsSinceLifeFlaskUse,
    SecondsSinceManaFlaskUse,
    SecondsSinceSpendingMaxMana,
    SecondsSinceArchonLost,
    SecondsSinceIgnitedGroundDropped,
    SecondsSinceSupportedManaThreshold,
    SecondsSinceReachingLowMana,
    SecondsSinceMinionDeath,
    SecondsSinceSupportedIgnite,
    SecondsSinceSupportedFreeze,
    SecondsSinceFreezingMarkActivated,
    SecondsSinceVoltaicMarkActivated,
    SecondsSinceSupportedShock,
    SecondsSinceSupportedElectrocute,
    SecondsSinceWarcryHit,
    WarcryPower,
    LinkedTargets,
    SecondsSinceRemnantPickup,
    SecondsSinceFireInfusion,
    SecondsSinceColdInfusion,
    SecondsSinceLightningInfusion,
    SecondsSinceRunicInflux,
    SecondsSinceShieldWallPlaced,
    ShieldWallSegmentDamage,
    MetresMovedDuringSkill,
    NormalKillsDuringSkill,
    MagicKillsDuringSkill,
    RareOrUniqueKillsDuringSkill,
    KhatalStacks,
    Wildshards,
    BlindedEnemiesInPresence,
    EnemiesIgnitedLastEightSeconds,
    EnemiesFrozenLastEightSeconds,
    MissingManaPct,
    MissingLifePct,
    MissingWardPct,
    ReservedNightguard,
    MissingCompanionLifePct,
    SecondsSinceLowLifeRecovery,
    MissingEnergyShieldPct,
    SelfCurses,
    RageSpentRecently,
    ElementalSkillsUsedLastEightSeconds,
    ValourStacks,
    DaressosDanceStacks,
    FearIncarnateStacks,
    GloryConsumedRecently,
    PuppetMasterStacks,
    SecondsSinceEnemyUnpinned,
    NearbyBuriedBlades,
    SecondsSinceVampiricBoost,
    SharpenedBladesStacks,
    CorpsesConsumedOnUse,
}

impl ScenarioVar {
    pub(crate) fn missing(self) -> String {
        let name = serde_json::to_value(self).expect("scenario vars are strings");
        format!("missing_scenario_input:{}", name.as_str().unwrap())
    }

    pub(crate) const SUPPORTS: [Self; 3] = [
        Self::RedSupportsSocketed,
        Self::GreenSupportsSocketed,
        Self::BlueSupportsSocketed,
    ];
    pub(crate) const CHARGES: [Self; 3] = [
        Self::PowerCharges,
        Self::FrenzyCharges,
        Self::EnduranceCharges,
    ];
}

/// Aggregation semantics for numeric modifiers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AggMode {
    Base,
    /// Added to the final pool. A conversion carries this separately from the scalable base.
    Total,
    Inc,
    More,
    /// Additive sum within the same group ID before applying as a single `More` multiplier.
    GroupedMore(u16),
    Override,
    Flag,
    Cap,
}

/// Explicit unit scaling applied at binding time so formulas never guess scale factors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UnitKind {
    Flat,
    PercentPoints,
    Permille,
    Permyriad,
    PerMinute,
    Milliseconds,
    Decimetres,
    NegatedPercent,
}

impl UnitKind {
    pub const fn normalize(self, raw: f64) -> f64 {
        match self {
            Self::Flat | Self::PercentPoints => raw,
            Self::Permille | Self::Decimetres => raw / 10.,
            Self::Permyriad => raw / 100.0,
            Self::PerMinute => raw / 60.0,
            Self::Milliseconds => raw / 1000.0,
            Self::NegatedPercent => -raw,
        }
    }
}

/// Comparison operator for generic threshold tags.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CmpOp {
    Eq,
    Ge,
    Gt,
    Le,
    Lt,
}

impl CmpOp {
    pub fn test(self, lhs: f64, rhs: f64) -> bool {
        match self {
            Self::Eq => lhs == rhs,
            Self::Ge => lhs >= rhs,
            Self::Gt => lhs > rhs,
            Self::Le => lhs <= rhs,
            Self::Lt => lhs < rhs,
        }
    }
}

/// Snapshot stat references readable by `PerStat` / `InvPerStat` / `PercentStat` / `StatThresh`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StatRef {
    Level,
    Strength,
    Dexterity,
    Intelligence,
    LowestAttribute,
    BaseLife,
    BaseMana,
    BaseEvasion,
    MaxLife,
    BaseLifeRegen,
    MainHandDamage(DamageType),
    MaxRage,
    MaxMana,
    CurrentMana,
    MaxEs,
    CurrentEs,
    CurrentEsPct,
    Armour,
    Evasion,
    BlockChance,
    DeflectChance,
    LowElementalResists,
    Spirit,
    HelmetArmour,
    HelmetEvasion,
    HelmetEs,
    HelmetMinArmourEvasion,
    BootsArmour,
    BootsEvasion,
    BootsEs,
    BootsMinArmourEvasion,
    GlovesArmour,
    BodyArmour,
    BodyEvasion,
    BodyArmourAndEvasion,
    BodyEs,
    EquippedArmour,
    EquippedEvasion,
    LowestItemEvasion,
    LowestItemEs,
    ShieldArmour,
    ShieldEvasion,
    ShieldArmourOrEvasion,
    FocusEs,
    BootsGlovesHelmetReqStr,
    ThresholdEsPool,
    ArchonEffect,
    StolenSightEffect,
    PuppetMasterEffect,
    TargetsPierced,
    MaxWard,
    DetonationTime,
    EmptyCharmSlots,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ModTag {
    Equipped(TagMask),
    Cond(ConditionKey, bool),
    VarThresh {
        var: ScenarioVar,
        op: CmpOp,
        val: f64,
    },
    StatThresh {
        stat: StatRef,
        op: CmpOp,
        val: f64,
    },
    PerVar {
        var: ScenarioVar,
        div: f64,
        cap: Option<f64>,
    },
    PerStat {
        stat: StatRef,
        div: f64,
        cap: Option<f64>,
    },
    InvPerStat {
        stat: StatRef,
    },
    PercentStat {
        stat: StatRef,
        cap: Option<f64>,
    },
    /// The bound value is the event window in seconds. Missing clocks never trigger.
    During(ScenarioVar),
    Scale(f64),
    ScaleWhen(ConditionKey, f64),
    BuffGrant(StatRef),
    PerConnectedSupport(usize),
    DistanceRamp {
        near: f64,
        far: f64,
        near_mult: f64,
        far_mult: f64,
    },
}

impl From<ConditionKey> for ModTag {
    fn from(condition: ConditionKey) -> Self {
        Self::Cond(condition, false)
    }
}

impl ModTag {
    pub(crate) const fn at_least(var: ScenarioVar, val: f64) -> Self {
        Self::VarThresh {
            var,
            op: CmpOp::Ge,
            val,
        }
    }

    pub(crate) const fn per_var(var: ScenarioVar, div: f64) -> Self {
        Self::PerVar {
            var,
            div,
            cap: None,
        }
    }
}

/// Boolean engine flags (carried via `ModKey::Flag(FlagId)`); every variant is executed in `calc/`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FlagId {
    ChaosInoculation,
    EldritchBattery,
    CannotConvertEnergyShield,
    IronReflexes,
    IgnoreArmourMovementPenalties,
    BloodMagic,
    MatchManaCostWithLife,
    GrantArcaneSurge,
    GrantUnholyMight,
    GrantOnslaught,
    GrantElementalArchon,
    GrantExecutioner,
    NoBuffRecovery,
    IgnoreInsufficientMana,
    ArchmageAttacks,
    TempestAttacks,
    MindOverMatter,
    LocalWeaponNoPhys,
    MeleeSplash,
    WallOnFissure,
    AlwaysHit,
    DoubleAccuracy,
    NoAccuracyPenalty,
    EnemyAccuracyFalloff,
    ProjSpeedToDamage,
    ArrowSpeedToBowDamage,
    Intimidate,
    GainAllAsColdInstead,
    ChaosResistDoubled,
    DoublePresenceRadius,
    CollectOnStealthBreak,
    BleedBecomesPoison,
    PoisonBecomesBleed,
    PoisonOnCrit,
    PoisonUsesSkillDuration,
    ReflectPoison,
    ReflectBlind,
    LuckyDamage,
    MinOrMaxDamage,
    CullingStrike,
    IgnoreEnemyRes,
    EnemyNoResistance,
    CannotCrit,
    AlwaysCrit,
    CannotRerollCrit,
    DealNoElementalDamage,
    DealNoChaosDamage,
    NecroticPoison,
    CrossbowNoAmmo,
    GiantsBlood,
    UnwaveringStance,
    CannotBeLightStunned,
    UnaffectedByAilment,
    RemoveAilment,
    ZealotsOath,
    HexMaster,
    NoCurseDelay,
    SelfDespair,
    CurseImmune,
    AvatarOfFire,
    ManaRegenToManaFlask,
    ManaRegenAlsoWard,
    LifeFlaskRecoversEs,
    CannotBuild,
    DoubleAilmentLimit,
    Contributes,
    CannotContribute,
    CannotLeech,
    ElementalLeech,
    LeechToEs,
    RetainLeech,
    OverflowLeech,
    StunToPin,
    NoExtraCritDamageTaken,
    RunicInflux,
    CompanionDamageToPlayer,
    ManaRegenToEsRecharge,
    ConsecratedGround,
    AlwaysLowLife,
    CannotUseCharms,
    DefendWithDoubleArmour,
    CharmStartsEsRecharge,
    EnemyLowestElemRes,
    IgnorePositiveElemRes,
    CritIgnorePositiveElemRes,
    ElemPenBelowZero,
    BrokenArmourHits,
    ArmourOverbreak,
    CannotBreakArmour,
    SunderDuration,
    FlaskAlwaysActive,
    ConstantLifeFlasks,
    NoInherentManaRegen,
    SpiritDoesNotExist,
    Nightguard,
    BarrierAllHits,
    ArcaneSurgeToLifeRegen,
    IndomitableWill,
    ArmourAppliesToChaos,
    NearbyExposure,
    EnemyCountsAsLowLife,
    EnemyBlinded,
    WarcryDebilitate,
    WastingOnHit,
    WitheredHits,
    WitherOnEntry,
    AncestralReady,
    AlternateSlam,
    RepeatFinalStrike,
    DoubleAncestral,
    DealNoDot,
    EnemyHindered,
    EnemyCannotInflictElementalAilments,
    EnemyCannotRechargeEs,
    EnemyLightningResEqualsYours,
    NoLightningResForLightning,
    CritCullingStrike,
    FullManaOnLowMana,
    FullLifeOnLowLife,
    DeflectedHitImmune,
    EnemyCritChanceUnlucky,
    EternalLife,
    CannotConsumeInfusion,
    CannotConsumeCharges,
    WarcryMinimum,
    FreeWarcry,
    AllAttacksExerted,
    ChainingLightning,
    Conduit,
    ChargeCycle,
    LoseRageAtMaximum,
    BlindOnShock,
    AlwaysFreeze,
    AlwaysIgnite,
    IgniteDealsChaos,
    DoubleFlammability,
    InfiniteCurseDuration,
    SurpassingWither,
    WitherNeverExpires,
    DestroyOnKill,
    VampiricSandDisks,
    VampiricBoost,
    ProjectileNova,
    CannotApplyParried,
    NoRestackNonNecroticPoison,
    SkillCannotBeStunned,
    CannotGainRageDuringUse,
    IgnoresProximityShield,
    InfiniteInfusionPickupRange,
    AutoInvocation,
    SimultaneousWhenAmbushing,
    GroundCannotTrigger,
    StormSpawnsAtCaster,
    StormTargetsLocation,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NamedBuff {
    BloodthirstyGladiator,
    SkilledGladiator,
    GladiatorsProwess,
    RedbladeFerocity,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Charge {
    Extra,
    ExtraRandom,
    Duration,
    Interval,
    PowerOnCrit,
    PowerOnBlock,
    PowerOnStun,
    PowerOnInfusion,
    RandomOnKill,
    RandomOnMaxRage,
    AllyOnHit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Glory {
    Required,
    DoubleCapacity,
    Retain,
    Conserve,
    Refund,
    Kill,
    HitTaken,
    Boost,
    Second,
    TwoSeconds,
    Power,
    AttackHit,
    HeavyStun,
    Ignite,
    ArmourBreak,
    Freeze,
    ElementalHit,
    ChaosHit,
}

/// Modifiers along one projectile's path. Counts and probabilities use separate keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProjectileStat {
    Pierces,
    PierceChance,
    AlwaysPierce,
    AfterPierce,
    Fork,
    ForkChance,
    ExtraFork,
    AfterFork,
    PierceAfterFork,
    ChainChance,
    AfterChain,
    TerrainChance,
    CannotPierce,
    CannotFork,
    CannotChain,
}

/// Orthogonal modifier keys with explicit units and target contexts.
/// Every non-`Unmodeled` variant is consumed in `calc/`; `Unmodeled` preserves schema
/// classification while failing closed (`CoverageGate::unsupported`) during evaluation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModKey {
    // Pools & attributes
    Life,
    Mana,
    EnergyShield,
    Ward,
    Spirit,
    MaxRage,
    Strength,
    Dexterity,
    Intelligence,
    AllAttributes,
    // Defences & mitigation (slot/element qualifiers in TagMask)
    Armour,
    PhysArmourBonus,
    HitDamageRedirect,
    Evasion,
    BlockChance,
    MaxBlock,
    MaxEvade,
    MaxPhysDamageReduction,
    Resist,
    MaxResist,
    ShareResist,
    ShareMaxResist,
    PhysDamageReduction,
    DamageTaken,
    TakenAs(DamageType),
    ArmourAppliesToElem,
    DeflectionRating,
    DeflectChanceLuck,
    DeflectedDamagePct,
    RevivalSpeed,
    ArmourToStunThreshold,
    EvasionToAilmentThreshold,
    ManaBeforeLife,
    LifeToEsPct,
    LifeToArmourPerChaosRes,
    GainedEnergyShield,
    SlotArmourPct,
    SlotEvasionPct,
    SlotEsPct,
    StunThreshold,
    AilmentThreshold,
    CritDamageReduction,
    CurseEffectOnSelf,
    BlockDamageTakenPct,
    BlockChanceLuck,
    ArmourDefendPct,
    DoubleArmourChance,
    TreatResistsAs90Chance,
    EsBypassPct,
    ChaosDrFromEvasion,
    WardRegen,
    ResourceLoss,
    OnUseResourceLoss,
    Darkness,
    DarknessRegen,
    DarknessConsumed,
    FreezeThreshold,
    SelfAilmentDuration,
    SelfAilmentEffect,
    StunRecovery,
    StunAvoidance,
    SlowEffectOnSelf,
    SelfAilmentAvoidance,
    SelfImmunity,
    // Recovery & utility
    LifeRegen,
    LifeRegenPct,
    EsRegenFromEvasion,
    ManaRegen,
    RecoveryRate,
    LifeReservedPct,
    MissingLifeRecoveredBeforeHit,
    LowLifeRecovery,
    EsRechargeDelay,
    EsRechargeRate,
    LifeRecoup,
    ManaRecoup,
    EsRecoup,
    RecoupSpeed,
    PreventedRecoup,
    DeflectedRecoup,
    LeechAmount,
    LeechRate,
    PhysicalLeech,
    HitLeech,
    BloodLossOnHit,
    BloodLossOnKill,
    BloodLossConsumed,
    LifeOnKillFlat,
    ManaOnKillFlat,
    LifeOnKillPct,
    ManaOnKillPct,
    BlockRecovery,
    GainOnHit,
    WarcryRecoveryPct,
    BannerRecoveryPct,
    FlaskRecovery,
    FlaskRecoveryRate,
    ChargesPerMinute,
    ItemChargesOnKill,
    EnemyChargesGranted,
    DelayedItemChargesOnKill,
    ChargesUsed,
    ItemDuration,
    PresenceArea,
    RemnantPickupRange,
    DodgeRollDistance,
    DodgeRollSpeed,
    FlaskInstantPct,
    FlaskChargeOnKillChance,
    CharmUtility,
    CharmRecovery,
    MinionReviveRecovery,
    CharmSpiritDuration,
    GroundIgniteLifePct,
    GuardPool,
    GuardDuration,
    MaxCharges,
    Charge(Charge),
    ChargeRetention,
    ChargeDoubleEffect,
    EnemyUnluckyDamageChance,
    ManaRemnantGain,
    BuffDuration,
    NamedBuffDuration(NamedBuff),
    StackLimit(ScenarioVar),
    StackInterval(ScenarioVar),
    StackGain(ScenarioVar),
    StackLoss(ScenarioVar),
    PuppetMasterEffect,
    GloryConsumedAttackPct,
    RedbladePowerThreshold,
    ExplodeOnKill(u8),
    WarcryCorpseExplodePct,
    OverkillSplashPct,
    MaimAfterUnpinSeconds,
    FreeSelfSpellInterval,
    ExtraLimit,
    ObjectHitLimit,
    CorpseRetention,
    OnImmobiliseChance,
    SmallHitTaken,
    DelayedLifeLoss,
    BuffRecovery,
    ReservationEfficiency,
    ReservationAmount,
    RageWhenHit,
    RageRegen,
    MaxRageOnGain,
    OnKillChance,
    WhenHitChance,
    OnUseChance,
    OnConsumeChance,
    UseThreshold,
    AncestralInterval,
    AncestralUses,
    BoostsOnParry,
    ParryBoostCooldown,
    ParryBoostDuration,
    EchoChance,
    SpellEchoes,
    RageRetention,
    RageDecay,
    RageLossDelay,
    WarcryPower,
    ExertedAttacks,
    GloryGen,
    Glory(Glory),
    MetaEnergyGen,
    InvocationCapacity,
    HalfEnergyChance,
    EnergyRefundChance,
    ProjectileChains,
    Projectile(ProjectileStat),
    MarkEffect,
    RemnantEffect,
    RemnantReappearTime,
    AdditionalRemnantChance,
    DuplicateRemnantPickupChance,
    ParryEffect,
    ParryDamage,
    FrenzyOnParryConsume,
    ExtraChargesConsumed,
    DefaultStanceAttackTime,
    SandDiskArea,
    SandDiskFinalArea,
    SandDiskDamage,
    ElementalGroundGainPct,
    WindGroundBoostChance,
    BuriedBladeLimit,
    BuriedBladeFontRadius,
    SpellCascadesPerSide,
    CascadeSideArea,
    VampiricBoostInterval,
    SelfCorruptedBloodOnHitPct,
    SharpenedBladesDuration,
    JaggedGroundEffect,
    FissureChance,
    BaseFissures,
    ExtraFissures,
    FissureBranches,
    Thorns,
    MovementSpeed,
    MovementPenalty,
    // Offence (weapon/attack/spell/element/minion qualifiers in TagMask & TargetSel)
    Damage,
    HitDamage,
    DamageMax,
    ExtraDamageRollChance,
    BarrageRepeats,
    BarrageRepeatDamage,
    LifeCostDamagePct,
    Speed,
    ReloadSpeed,
    CrossbowBolts,
    BaseProjectiles,
    ExtraProjectiles,
    ExtraProjectileChance,
    ExtraVolleyChance(u8),
    WildshardsPerCast,
    NonProjectileLightningChains,
    ProjectileSpeedFromCast,
    AftershockChance,
    AftershockDamage,
    CullThreshold,
    CritChance,
    RerollCritLoss,
    BaseCritChance,
    CritMult,
    Accuracy,
    AccuracyPenalty,
    AccuracyPerCritBonus,
    Penetration,
    IgnorePhysDrChance,
    IgnoreArmourChance,
    EnemyDamageTaken,
    EnemyResist,
    InvertResChance,
    IntimidateChance,
    IntimidateEffect,
    ExtraComboChance,
    ComboLimit,
    MaxInfusions,
    InfusionDuration,
    InfusionUse,
    InfusionRetention,
    ExtraInfusionChance,
    MeleeRange,
    CooldownUses,
    LifeOnCooldown,
    RearmChance,
    MinionSelfFireTakenPct,
    InfernalLegionLifePct,
    InfernalLegionRadius,
    // Ailments, buildup, skill geometry, cooldowns, buffs
    AilmentChance,
    AilmentEffect,
    MaxAilmentMagnitude,
    AilmentDuration,
    AilmentFaster,
    IgniteSpreadRadius,
    PoisonStackLimit,
    Decay,
    DecayConsumption,
    DecayBonusDps,
    AggravateBleedChance,
    AggravateDelay,
    WitheredEffect,
    ExposureEffect,
    ExposureDuration,
    BannerExposure,
    AreaOfEffect,
    SkillDuration,
    CurseDelay,
    CurseLimit,
    EnemyExpiry,
    CostEfficiency,
    Cost,
    BaseCost,
    ManaCostToLife,
    ExtraCost,
    ManaCostRefund,
    SelfHitFromManaCost,
    Buildup,
    ChillDamage,
    EnemyThreshold,
    ArmourBreakAmount,
    ArmourBreakFromDamage,
    ArmourBreakTaken,
    BrokenArmourEffect,
    ArmourBreakDuration,
    SlowPotency,
    HinderMagnitude,
    PresenceSlow,
    OnHitChance,
    KnockbackDistance,
    KnockbackLimit,
    LightningArrowTargets,
    WallLength,
    BlindEffect,
    EnemyLifeRegen,
    EnemyCritChance,
    CooldownRecovery,
    BuffEffect,
    ProjectileSpeed,
    SurroundedOffset,
    CoverInAshDuration,
    WitherStacksOnHit,
    WitherThresholdChance,
    CriticalWeaknessOnHit,
    ImpalesOnHit,
    ImpaleMagnitude,
    CorrosionArmourBreakPct,
    DetonationTime,
    CurseEffect,
    CursePacifyPct,
    CursePacifyImmunity,
    HexTransferTargets,
    StormBaseSpeed,
    StormSpeed,
    GroundDuration,
    GroundRadiusGrowthPerSec,
    GroundRadiusGrowthMax,
    CorpseConsumeRadius,
    MaxCorpsesPerUse,
    // Item-local weapon stats settled before actor aggregation
    LocalWeaponPhysPct,
    LocalBaseSplit(DamageType),
    LocalWeaponAttackSpeedPct,
    LocalWeaponCritFlat,
    LocalWeaponCritPct,
    LocalWeaponCritMult,
    LocalWeaponAccuracy,
    LocalBleedChance,
    LocalWeaponRallyPct,
    LocalWeaponPurifyPct,
    CorruptedBloodOnHitPct,
    // Boolean flags (all executed)
    Flag(FlagId),
    /// Recognized combat stat whose mechanic is not yet executed in `calc/` (always fails closed).
    Unmodeled,
}

impl ModKey {
    pub fn is_executed_on(self, target: TargetSel, mode: AggMode, req: TagMask) -> bool {
        if matches!(self, Self::Unmodeled)
            || (self == Self::SelfImmunity && req == TagMask::NONE)
            || (self == Self::ReservationEfficiency && req.matches(TagMask::MANA, TagMask::NONE))
            || matches!(self, Self::ExtraVolleyChance(size) if size != 2 && size != 8)
            || (matches!(mode, AggMode::Cap) && !matches!(self, Self::MaxBlock))
            || mode == AggMode::Total
                && !(target == TargetSel::Player
                    && matches!(self, Self::Armour | Self::Evasion | Self::EnergyShield))
            || req.intersects(TagMask::UNMODELED_TAGS)
            || (matches!(mode, AggMode::Flag) != matches!(self, Self::Flag(_)))
            || (matches!(mode, AggMode::Override)
                && !matches!(
                    self,
                    Self::CrossbowBolts
                        | Self::EnergyShield
                        | Self::BaseCritChance
                        | Self::MaxBlock
                        | Self::MaxEvade
                        | Self::MaxPhysDamageReduction
                        | Self::MaxAilmentMagnitude
                        | Self::ArmourDefendPct
                )
                && !(self == Self::BuffDuration && req == TagMask::WITHER))
            || (matches!(self, Self::BuffEffect)
                && (!matches!(mode, AggMode::Inc | AggMode::More)
                    || !req.intersects(
                        TagMask::RAGE
                            | TagMask::DAZE
                            | TagMask::WASTING
                            | TagMask::ARCHON
                            | TagMask::ARCANE_SURGE
                            | TagMask::UNHOLY_MIGHT,
                    )))
            || (matches!(
                self,
                Self::FlaskRecovery | Self::FlaskRecoveryRate | Self::CharmUtility
            ) && !matches!(mode, AggMode::Inc | AggMode::More))
            || (matches!(self, Self::AilmentEffect) && matches!(mode, AggMode::Base))
            || (matches!(self, Self::CurseEffect)
                && (target != TargetSel::Player || mode != AggMode::Inc || req != TagMask::CURSE))
            || (matches!(
                self,
                Self::CursePacifyPct | Self::CursePacifyImmunity | Self::HexTransferTargets
            ) && (target != TargetSel::Player
                || mode != AggMode::Base
                || req != TagMask::CURSE))
            || (matches!(self, Self::CriticalWeaknessOnHit)
                && (target != TargetSel::Player || mode != AggMode::Base || req != TagMask::NONE))
            || (matches!(self, Self::StormBaseSpeed)
                && (target != TargetSel::Player || mode != AggMode::Base || req != TagMask::STORM))
            || (matches!(self, Self::StormSpeed)
                && (target != TargetSel::Player
                    || !matches!(mode, AggMode::Inc | AggMode::More)
                    || req != TagMask::STORM))
            || (matches!(self, Self::GroundDuration)
                && (target != TargetSel::Player
                    || !matches!(mode, AggMode::Inc | AggMode::More)
                    || req != TagMask::NONE))
            || (matches!(
                self,
                Self::GroundRadiusGrowthPerSec
                    | Self::GroundRadiusGrowthMax
                    | Self::CorpseConsumeRadius
                    | Self::MaxCorpsesPerUse
            ) && (target != TargetSel::Player || mode != AggMode::Base || req != TagMask::NONE))
            || (matches!(self, Self::GuardDuration)
                && (req != TagMask::NONE || mode != AggMode::Base))
            || (self == Self::CorruptedBloodOnHitPct
                && (target != TargetSel::SelfItem || mode != AggMode::Base))
            || matches!(
                self,
                Self::StackLimit(v)
                    if !matches!(
                        v,
                        ScenarioVar::MountainTeachings
                            | ScenarioVar::JadeStacks
                            | ScenarioVar::ValourStacks
                            | ScenarioVar::PuppetMasterStacks
                            | ScenarioVar::SharpenedBladesStacks
                    ) || req != TagMask::NONE
                        || mode != AggMode::Base
            )
            || matches!(
                self,
                Self::StackInterval(v)
                    if v != ScenarioVar::JadeStacks
                        || req != TagMask::NONE
                        || mode != AggMode::Base
            )
            || matches!(
                self,
                Self::StackGain(v)
                    if target != TargetSel::Player
                        || mode != AggMode::Base
                        || req != TagMask::NONE
                        || !matches!(
                            v,
                            ScenarioVar::ValourStacks
                                | ScenarioVar::DaressosDanceStacks
                                | ScenarioVar::FearIncarnateStacks
                                | ScenarioVar::PuppetMasterStacks
                        )
            )
            || matches!(
                self,
                Self::StackLoss(v)
                    if target != TargetSel::Player
                        || mode != AggMode::Base
                        || req != TagMask::NONE
                        || v != ScenarioVar::DaressosDanceStacks
            )
            || (matches!(self, Self::NamedBuffDuration(_))
                && (target != TargetSel::Player || mode != AggMode::Base || req != TagMask::NONE))
            || (self == Self::PuppetMasterEffect
                && (target != TargetSel::Player
                    || !matches!(mode, AggMode::Inc | AggMode::More)
                    || req != TagMask::NONE))
            || (self == Self::GloryConsumedAttackPct
                && (target != TargetSel::Player || mode != AggMode::Base || req != TagMask::ATTACK))
            || (matches!(
                self,
                Self::RedbladePowerThreshold | Self::WarcryCorpseExplodePct
            ) && (target != TargetSel::Player
                || mode != AggMode::Base
                || req != TagMask::WARCRY))
            || (self == Self::OverkillSplashPct
                && (target != TargetSel::Player || mode != AggMode::Base || req != TagMask::NONE))
            || (self == Self::MaimAfterUnpinSeconds
                && (target != TargetSel::Player || mode != AggMode::Base || req != TagMask::PIN))
            || (self == Self::FreeSelfSpellInterval
                && (target != TargetSel::Player || mode != AggMode::Base || req != TagMask::SPELL))
            || (self == Self::LocalWeaponPurifyPct
                && (target != TargetSel::SelfItem || mode != AggMode::Base || req != TagMask::NONE))
            || matches!(
                self,
                Self::ExplodeOnKill(pct)
                    if mode != AggMode::Base
                        || !matches!(
                            (pct, req),
                            (10, TagMask::PHYS | TagMask::FIRE)
                                | (25, TagMask::CHAOS)
                                | (100, TagMask::PHYS)
                        )
            )
        {
            return false;
        }
        match target {
            TargetSel::Shade => crate::rules_items::SHADE_RULES
                .iter()
                .any(|&(_, k, (m, _), tag)| (self, mode, req) == (k, m, tag)),
            TargetSel::Enemy if self == Self::CritMult => {
                req == TagMask::NONE && matches!(mode, AggMode::Inc | AggMode::More)
            }
            TargetSel::Enemy if self == Self::KnockbackDistance => {
                req == TagMask::ACTIVE_BLOCK && matches!(mode, AggMode::Inc | AggMode::More)
            }
            TargetSel::Enemy => matches!(
                self,
                Self::Damage
                    | Self::EnemyDamageTaken
                    | Self::EnemyResist
                    | Self::EnemyExpiry
                    | Self::EnemyThreshold
            ),
            TargetSel::AlliesInPresence => {
                self == Self::Flag(FlagId::GrantUnholyMight)
                    || self == Self::ExplodeOnKill(25)
                        && mode == AggMode::Base
                        && req == TagMask::CHAOS
                    || self == Self::Damage
                        && mode == AggMode::Base
                        && DamageType::ALL
                            .into_iter()
                            .any(|d| req == TagMask::ATTACK | TagMask::element_req(d))
                    || crate::rules_items::presence_fields()
                        .any(|(key, m, tag, _)| (self, mode, req) == (key, m, tag))
            }
            TargetSel::Minion
                if matches!(
                    self,
                    Self::Flag(FlagId::Contributes | FlagId::CannotContribute)
                ) =>
            {
                req & (TagMask::FREEZE | TagMask::CHILL | TagMask::POISON) != TagMask::NONE
            }
            TargetSel::Minion if self == Self::OnHitChance => [
                TagMask::WITHER,
                TagMask::MAIM,
                TagMask::BLIND,
                TagMask::KNOCKBACK,
            ]
            .into_iter()
            .any(|kind| req.matches(kind, TagMask::NONE)),
            TargetSel::Minion if self == Self::OnKillChance => {
                req.matches(TagMask::ONSLAUGHT, TagMask::NONE)
            }
            TargetSel::Minion if self == Self::AilmentEffect => {
                req.matches(TagMask::CHILL, TagMask::NONE)
                    || req != TagMask::NONE
                        && (TagMask::MINION
                            | TagMask::COMPANION
                            | TagMask::FIRE
                            | TagMask::IGNITE.ailment_ctx())
                        .matches(req, TagMask::NONE)
            }
            TargetSel::Minion if self == Self::AilmentFaster => {
                matches!(mode, AggMode::Inc | AggMode::More)
                    && req != TagMask::NONE
                    && (TagMask::MINION
                        | TagMask::COMPANION
                        | TagMask::FIRE
                        | TagMask::IGNITE.ailment_ctx())
                    .matches(req, TagMask::NONE)
            }
            TargetSel::Minion if self == Self::AilmentChance => {
                req.matches(TagMask::POISON, TagMask::NONE)
            }
            TargetSel::Minion if self == Self::RecoveryRate => {
                req.matches(TagMask::LIFE, TagMask::NONE)
            }
            TargetSel::Minion if self == Self::Flag(FlagId::CannotBuild) => {
                use TagMask as T;
                [
                    T::STUN,
                    T::PIN,
                    T::ELECTROCUTE,
                    T::CHILL,
                    T::FREEZE,
                    T::POISON,
                    T::IGNITE,
                ]
                .into_iter()
                .any(|kind| kind.ailment_ctx().matches(req, T::NONE))
            }
            TargetSel::Minion => matches!(
                self,
                Self::Damage
                    | Self::HitDamage
                    | Self::Speed
                    | Self::RevivalSpeed
                    | Self::Life
                    | Self::LifeRegen
                    | Self::LifeRegenPct
                    | Self::Armour
                    | Self::Evasion
                    | Self::SkillDuration
                    | Self::Strength
                    | Self::CritChance
                    | Self::CritMult
                    | Self::CullThreshold
                    | Self::Penetration
                    | Self::AreaOfEffect
                    | Self::MovementSpeed
                    | Self::Buildup
                    | Self::ChillDamage
                    | Self::CooldownRecovery
                    | Self::DamageTaken
                    | Self::Resist
                    | Self::MaxResist
                    | Self::GloryGen
                    | Self::RageRegen
                    | Self::MinionSelfFireTakenPct
                    | Self::InfernalLegionLifePct
                    | Self::InfernalLegionRadius
                    | Self::ExplodeOnKill(_)
                    | Self::Flag(
                        FlagId::DealNoElementalDamage
                            | FlagId::GrantUnholyMight
                            | FlagId::DealNoChaosDamage
                            | FlagId::CannotCrit
                            | FlagId::MeleeSplash
                            | FlagId::CullingStrike
                            | FlagId::GainAllAsColdInstead
                    )
            ),
            TargetSel::SelfItem => !matches!(
                self,
                Self::ParryDamage
                    | Self::CascadeSideArea
                    | Self::SandDiskDamage
                    | Self::SandDiskArea
                    | Self::JaggedGroundEffect
                    | Self::FrenzyOnParryConsume
                    | Self::ExtraChargesConsumed
                    | Self::DefaultStanceAttackTime
                    | Self::SandDiskFinalArea
                    | Self::ElementalGroundGainPct
                    | Self::WindGroundBoostChance
                    | Self::BuriedBladeLimit
                    | Self::BuriedBladeFontRadius
                    | Self::SpellCascadesPerSide
                    | Self::VampiricBoostInterval
                    | Self::SelfCorruptedBloodOnHitPct
                    | Self::SharpenedBladesDuration
                    | Self::Flag(FlagId::SimultaneousWhenAmbushing)
            ),
            TargetSel::Player | TargetSel::SupportedSkill | TargetSel::BuffOwner => match self {
                Self::ParryDamage | Self::CascadeSideArea => mode == AggMode::Inc,
                Self::SandDiskDamage => mode == AggMode::More,
                Self::SandDiskArea | Self::JaggedGroundEffect => {
                    matches!(mode, AggMode::Inc | AggMode::More)
                }
                Self::FrenzyOnParryConsume
                | Self::ExtraChargesConsumed
                | Self::DefaultStanceAttackTime
                | Self::SandDiskFinalArea
                | Self::ElementalGroundGainPct
                | Self::WindGroundBoostChance
                | Self::BuriedBladeLimit
                | Self::BuriedBladeFontRadius
                | Self::SpellCascadesPerSide
                | Self::VampiricBoostInterval
                | Self::SelfCorruptedBloodOnHitPct
                | Self::SharpenedBladesDuration => mode == AggMode::Base,
                Self::Flag(FlagId::SimultaneousWhenAmbushing) => req == TagMask::NONE,
                _ => true,
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ValueExpr {
    Slot(usize),
    Const(f64),
    Scale {
        slot: usize,
        factor: f64,
    },
    IfEnabled {
        slot: usize,
        flag_slot: usize,
    },
    Periodic {
        slot: usize,
        period_slot: usize,
        var: ScenarioVar,
    },
    CappedPerVar {
        per_slot: usize,
        cap_slot: usize,
        var: ScenarioVar,
    },
    PerVarCappedStacks {
        per_slot: usize,
        max_stacks_slot: usize,
        var: ScenarioVar,
    },
    BasePlusPerVar {
        base_slot: usize,
        per_slot: usize,
        var: ScenarioVar,
    },
}

impl ValueExpr {
    pub fn eval(&self, slots: &[StatSlot], lookup_var: impl Fn(ScenarioVar) -> f64) -> Option<f64> {
        let get = |i: usize| slots.get(i).map_or(0.0, |s| s.value);
        Some(match *self {
            Self::Slot(i) => get(i),
            Self::Const(c) => c,
            Self::Scale { slot, factor } => get(slot) * factor,
            Self::IfEnabled { slot, flag_slot } => match get(flag_slot) {
                1. => get(slot),
                0. => 0.,
                _ => return None,
            },
            Self::Periodic {
                slot,
                period_slot,
                var,
            } => {
                let (n, period) = (lookup_var(var), get(period_slot));
                if n < 0. || period < 1. || n.fract() != 0. || period.fract() != 0. {
                    return None;
                }
                // No position selected: report the per-use average over a full cycle.
                get(slot)
                    * if n == 0. {
                        period.recip()
                    } else {
                        f64::from(n % period == 0.)
                    }
            }
            Self::CappedPerVar {
                per_slot,
                cap_slot,
                var,
            } => (get(per_slot) * lookup_var(var).floor().max(0.0)).min(get(cap_slot)),
            Self::PerVarCappedStacks {
                per_slot,
                max_stacks_slot,
                var,
            } => {
                get(per_slot)
                    * lookup_var(var)
                        .floor()
                        .clamp(0.0, get(max_stacks_slot).max(0.0))
            }
            Self::BasePlusPerVar {
                base_slot,
                per_slot,
                var,
            } => get(base_slot) + get(per_slot) * lookup_var(var).floor().max(0.0),
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StageId {
    PostHit,
    PostRates,
    PostPools,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PluginId {
    WardboundMinions,
    LivingBomb,
    ProfaneRitual,
    CorpseCores,
    DarkEffigyTargetCount,
    FrenzyStrikes,
    PowerStrikes,
    FlameStrikes,
    ShieldWall,
    RaiseShield,
    Wave,
    Ambrosia,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BuffWindow {
    pub events: Vec<ScenarioVar>,
    pub duration_slot: usize,
    pub more: Option<(ConditionKey, usize)>,
    pub fallback: Option<ConditionKey>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum EffectOp {
    Mod {
        target: TargetSel,
        key: ModKey,
        mode: AggMode,
        unit: UnitKind,
        #[serde(default)]
        req: TagMask,
        #[serde(default)]
        exc: TagMask,
        expr: ValueExpr,
        #[serde(default)]
        tags: Vec<ModTag>,
    },
    AddDamageRange {
        target: TargetSel,
        #[serde(default)]
        req: TagMask,
        #[serde(default)]
        exc: TagMask,
        element: DamageType,
        min_slot: usize,
        max_slot: usize,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        window_ms: Option<BuffWindow>,
        #[serde(default)]
        tags: Vec<ModTag>,
    },
    ConvertOrGain {
        target: TargetSel,
        #[serde(default)]
        req: TagMask,
        #[serde(default)]
        exc: TagMask,
        from: Option<DamageType>,
        to: DamageType,
        expr: ValueExpr,
        is_gain: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        window_ms: Option<BuffWindow>,
        #[serde(default)]
        tags: Vec<ModTag>,
    },
    Plugin {
        id: PluginId,
        stage: StageId,
    },
    /// Resolved against the socket group before selecting level and quality rows.
    GemBonus(String),
    /// Explicitly audited non-combat / display-only stat (S0).
    NoCombatEffect,
}

impl EffectOp {
    pub(crate) fn modifies(&self, actor: TargetSel) -> bool {
        matches!(self,
            Self::Mod { target, .. } | Self::ConvertOrGain { target, .. }
            | Self::AddDamageRange { target, .. } if *target == actor
        )
    }
}

/// Bound effect ready for the immutable calc stages, retaining source provenance.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BoundEffect {
    pub instance_id: SourceInstanceId,
    pub op: EffectOp,
    pub slot_values: Vec<StatSlot>,
}

/// Explicit unmodeled / unconsumed slot surfaced through `CoverageGate`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UnsupportedEntry {
    pub instance_id: SourceInstanceId,
    pub stat_id: String,
    pub value: f64,
    pub reason: String,
}

impl UnsupportedEntry {
    pub fn new(
        inst: impl Into<String>,
        stat_id: impl Into<String>,
        value: f64,
        reason: impl Into<String>,
    ) -> Self {
        Self {
            instance_id: SourceInstanceId(inst.into()),
            stat_id: stat_id.into(),
            value,
            reason: reason.into(),
        }
    }
}

/// Honest coverage report propagated through core, WASM, planner, and CLI.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CoverageGate {
    pub modeled_slots: usize,
    pub no_combat_slots: usize,
    pub unsupported: Vec<UnsupportedEntry>,
    pub ambiguous: Vec<String>,
}

impl CoverageGate {
    pub(crate) fn reject(&mut self, bound: &BoundEffect, reason: &str) {
        self.modeled_slots = self.modeled_slots.saturating_sub(bound.slot_values.len());
        for s in &bound.slot_values {
            let source = bound.instance_id.0.clone();
            if reason == "unexecuted_mod_key" {
                self.unsupported
                    .unbound(source, &s.stat_id, s.value, "unexecuted_mod_key");
            } else {
                self.unsupported.log(source, &s.stat_id, s.value, reason);
            }
        }
    }

    pub fn is_complete(&self) -> bool {
        self.unsupported.is_empty() && self.ambiguous.is_empty()
    }

    pub fn issue_count(&self) -> usize {
        self.unsupported.len() + self.ambiguous.len()
    }

    /// Count new occurrences, even if an equal number of unrelated issues disappeared.
    pub fn added_since(&self, before: &Self) -> usize {
        fn issues(g: &CoverageGate) -> impl Iterator<Item = (&str, Option<(&str, &str, u64)>)> {
            g.unsupported
                .iter()
                .map(|u| {
                    (
                        u.instance_id.0.as_str(),
                        Some((u.stat_id.as_str(), u.reason.as_str(), u.value.to_bits())),
                    )
                })
                .chain(g.ambiguous.iter().map(|id| (id.as_str(), None)))
        }
        let mut remaining = BTreeMap::new();
        for issue in issues(before) {
            *remaining.entry(issue).or_insert(0usize) += 1;
        }
        let mut added = 0;
        for issue in issues(self) {
            match remaining.get_mut(&issue) {
                Some(n) if *n > 0 => *n -= 1,
                _ => added += 1,
            }
        }
        added
    }

    pub fn merge(&mut self, other: Self) {
        self.modeled_slots += other.modeled_slots;
        self.no_combat_slots += other.no_combat_slots;
        self.unsupported.extend(other.unsupported);
        self.ambiguous.extend(other.ambiguous);
    }
}

/// Compile-time validated exact binding index (single slots + ordered multi-slot tuples).
#[derive(Debug, Clone, Default)]
pub struct BindingRegistry {
    single: BTreeMap<String, Vec<EffectOp>>,
    multi: BTreeMap<(Reverse<usize>, Vec<String>), Vec<EffectOp>>,
    coupled: BTreeSet<String>,
    owner_grants: BTreeSet<String>,
    required: BTreeMap<String, ScenarioVar>,
}

impl BindingRegistry {
    pub fn new() -> Self {
        Self::default()
    }
    pub(crate) fn single_ops(&self, id: &str) -> Option<Cow<'_, [EffectOp]>> {
        match self.single.get(id) {
            Some(ops) => Some(Cow::Borrowed(ops)),
            None => crate::rules_patterns::resolve_pattern_stat(id, &self.single).map(Cow::Owned),
        }
    }

    pub(crate) fn gem_selector(&self, id: &str) -> Option<&str> {
        if id.contains("_skill_gem_")
            && let [EffectOp::GemBonus(kind)] = self.single.get(id)?.as_slice()
        {
            Some(kind)
        } else {
            None
        }
    }

    pub(crate) fn grants_player_buff(&self, id: &str) -> bool {
        self.owner_grants.contains(id)
    }

    pub(crate) fn coupled(&self, id: &str) -> bool {
        self.coupled.contains(id)
    }

    fn index_owner_grants(&mut self, ids: &[String], ops: &[EffectOp]) {
        if ops.iter().all(|op| op.modifies(TargetSel::BuffOwner)) {
            self.owner_grants.extend(ids.iter().cloned());
        }
    }

    pub fn single_count(&self) -> usize {
        self.single.len()
    }
    pub fn multi_count(&self) -> usize {
        self.multi.len()
    }
    pub fn register_single(
        &mut self,
        stat_id: impl Into<String>,
        ops: Vec<EffectOp>,
    ) -> Result<(), String> {
        let k = stat_id.into();
        (!ops.is_empty()).ok_or_else(|| format!("empty effect list for `{k}`"))?;
        if self.single.contains_key(&k) {
            return Err(format!("duplicate single binding for `{k}`"));
        }
        self.index_owner_grants(std::slice::from_ref(&k), &ops);
        self.single.insert(k, ops);
        Ok(())
    }
    pub(crate) fn register_input(
        &mut self,
        id: &str,
        var: ScenarioVar,
        op: EffectOp,
    ) -> Result<(), String> {
        self.register_single(id, vec![op])?;
        self.require_input(id, var);
        Ok(())
    }

    pub(crate) fn require_input(&mut self, id: &str, var: ScenarioVar) {
        self.required.insert(id.to_owned(), var);
    }

    pub(crate) fn required_var(&self, stat_id: &str) -> Option<ScenarioVar> {
        self.required.get(stat_id).copied()
    }

    pub fn register_multi(
        &mut self,
        stat_ids: Vec<String>,
        ops: Vec<EffectOp>,
    ) -> Result<(), String> {
        (stat_ids.len() >= 2).ok_or("multi binding requires at least 2 stat ids")?;
        (!ops.is_empty()).ok_or_else(|| format!("empty effect list for `{stat_ids:?}`"))?;
        // A more specific tuple (e.g. a support tier with a refund) binds first.
        let key = (Reverse(stat_ids.len()), stat_ids);
        let ids = &key.1;
        if self.multi.contains_key(&key) || ids.iter().collect::<BTreeSet<_>>().len() != ids.len() {
            return Err(format!("duplicate multi binding or slot in `{ids:?}`"));
        }
        self.index_owner_grants(ids, &ops);
        self.coupled.extend(ids.iter().cloned());
        self.multi.insert(key, ops);
        Ok(())
    }

    /// Binds a `SourcePacket`: matches coupled multi-slot tuples first (non-overlapping),
    /// then single slots. Any unconsumed slot lands in `CoverageGate::unsupported`.
    pub fn bind_packet(&self, packet: &SourcePacket) -> (Vec<BoundEffect>, CoverageGate) {
        let (effects, gate) = self.bind_with_local(packet, |_| false, |_| false);
        (effects.into_iter().map(|(_, op)| op).collect(), gate)
    }

    pub(crate) fn bind_with_local(
        &self,
        packet: &SourcePacket,
        has_input: impl Fn(&ScenarioVar) -> bool,
        mut bind: impl FnMut(&StatSlot) -> bool,
    ) -> (Vec<(usize, BoundEffect)>, CoverageGate) {
        let mut available = Vec::with_capacity(packet.slots.len());
        let mut paired = BTreeMap::<&str, VecDeque<usize>>::new();
        let (mut effects, mut gate) = (Vec::new(), CoverageGate::default());
        let id = &packet.instance_id;
        let skill = matches!(packet.domain, crate::SourceDomain::Skill { .. });
        let u = &mut gate.unsupported;
        if packet.slots.is_empty() {
            u.log0(id.0.clone(), "", "empty_packet");
            return (effects, gate);
        }
        for slot in &packet.slots {
            if !slot.value.is_finite() {
                u.log0(id.0.clone(), &slot.stat_id, "non_finite_value");
            } else if bind(slot) {
                gate.modeled_slots += 1;
            } else {
                if self.coupled.contains(&slot.stat_id)
                    || skill && slot.stat_id.contains("_maximum_")
                {
                    paired
                        .entry(&slot.stat_id)
                        .or_default()
                        .push_back(available.len());
                }
                available.push(Some(slot));
            }
        }
        let mut emit = |ops: &[EffectOp], sv: Vec<StatSlot>, u: &mut Vec<UnsupportedEntry>| {
            // A missing input blocks the entire tuple, including its dependent grants.
            if let Some(var) = sv
                .iter()
                .filter_map(|s| self.required.get(&s.stat_id))
                .find(|v| !has_input(v))
            {
                let reason = var.missing();
                for s in sv {
                    u.log(id.0.clone(), s.stat_id, s.value, &reason);
                }
                return;
            }
            if ops.len() == 1 && matches!(ops[0], EffectOp::NoCombatEffect) {
                gate.no_combat_slots += sv.len();
                return;
            }
            gate.modeled_slots += sv.len();
            // Consecutive operations emitted for one tuple share its first effect index.
            let group = effects.len();
            let mut values = sv;
            for (i, op) in ops.iter().enumerate() {
                let slot_values = if i + 1 == ops.len() {
                    std::mem::take(&mut values)
                } else {
                    values.clone()
                };
                let effect = BoundEffect {
                    instance_id: id.clone(),
                    op: op.clone(),
                    slot_values,
                };
                effects.push((group, effect));
            }
        };
        // Consume complete tuples in occurrence order, leaving unmatched rolls for single bindings.
        if paired.len() >= 2 {
            for ((_, pattern), ops) in &self.multi {
                while pattern
                    .iter()
                    .all(|k| paired.get(k.as_str()).is_some_and(|q| !q.is_empty()))
                {
                    let slots = pattern
                        .iter()
                        .map(|k| {
                            let i = paired.get_mut(k.as_str()).unwrap().pop_front().unwrap();
                            available[i].take().unwrap().clone()
                        })
                        .collect();
                    emit(ops, slots, u);
                }
            }
        }
        // Native skill ranges can add whole steps of the shield's local defences.
        // Leave incomplete or reversed pairs visible to the ordinary diagnostics.
        if skill && !paired.is_empty() {
            for i in 0..available.len() {
                if let Some(lo) = available[i]
                    && let Some((_, upper, op)) = crate::rules_damage::intrinsic_attack(&lo.stat_id)
                    && let Some(j) = paired.get_mut(upper.as_str()).and_then(VecDeque::pop_front)
                    && available[j].is_some_and(|hi| hi.value >= lo.value)
                {
                    let pair = [i, j].map(|idx| available[idx].take().unwrap().clone());
                    emit(&[op], pair.into(), u);
                }
            }
        }
        for slot in available.into_iter().flatten() {
            if let Some(ops) = self.single_ops(&slot.stat_id) {
                emit(&ops, vec![slot.clone()], u);
            } else {
                u.unbound(id.0.clone(), &slot.stat_id, slot.value, "unmapped_stat_id");
            }
        }
        (effects, gate)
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
