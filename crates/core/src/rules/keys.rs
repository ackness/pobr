use serde::{Deserialize, Serialize};

use super::{NamedBuff, ScenarioVar, TagMask};
use crate::types::DamageType;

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
    ReflectIgnite,
    ReflectBlind,
    SelfBlind,
    InvertSelfBlind,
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
    IronGrip,
    IronWill,
    UnwaveringStance,
    CannotBeLightStunned,
    CannotBeLightStunnedByDeflected,
    CannotBeHeavyStunned,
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
    MinionDamageToPlayer,
    SpellDamageToAttacks,
    ManaRegenToEsRecharge,
    MoveSpeedToEsRecharge,
    EvasionAlsoReducesPhys,
    ConsecratedGround,
    AlwaysLowLife,
    CannotUseCharms,
    TacticianTotemAuras,
    DefendWithDoubleArmour,
    CharmStartsEsRecharge,
    EnemyLowestElemRes,
    IgnorePositiveElemRes,
    CritIgnorePositiveElemRes,
    CritIgnoreEnemyRes,
    ElemPenBelowZero,
    BrokenArmourHits,
    ArmourOverbreak,
    CannotBreakArmour,
    SunderDuration,
    FlaskAlwaysActive,
    ConstantLifeFlasks,
    NoInherentManaRegen,
    SpiritDoesNotExist,
    CannotGainEquipmentSpirit,
    Nightguard,
    BarrierAllHits,
    ArcaneSurgeToLifeRegen,
    IndomitableWill,
    ArmourAppliesToChaos,
    NearbyExposure,
    EnemyCountsAsLowLife,
    EnemyCountsAsFullLife,
    RevealWeakness,
    EnemyMaimed,
    EnemyCannotAct,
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
    NoResistance,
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
    WarcryInflictsBlind,
    AlwaysFreeze,
    AlwaysIgnite,
    IgniteDealsChaos,
    DoubleFlammability,
    InfiniteCurseDuration,
    CursesIgnoreHexproof,
    ExposureNeverExpires,
    LifeRecoupAlsoAppliesToEs,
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
    NovaTargetsLocation,
    DoubleAdaptationEffect,
    SandsOfTime,
    SpellsCostEs,
    Feral,
    DotCannotBypassEs,
    BleedEffectToBloodGround,
    FasterBurnAppliesToSpread,
    BoneSpellConsumesDefiler,
    ChillingGroundOnFreeze,
    NoInherentRageLoss,
    CrossFlaskRecovery,
    BlindedEnemiesNoDamagingAilments,
    LightRadiusToIgniteMagnitude,
    LightRadiusToAreaOfEffect,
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
    EndurancePerPowerOnHeavyStun,
    EndurancePerPowerOnFullArmourBreak,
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

/// Shaman Adaptation mechanic modifiers settled in `calc/buffs/named.rs`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AdaptationStat {
    Max,
    GainOnHit,
    DamageTakenPerStack,
    Duration,
    DamagePerFire,
    SpeedPerCold,
    CritPerLightning,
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
    FlameBreath,
    StagedProjectile,
    FlameStrikes,
    ShieldWall,
    RaiseShield,
    Wave,
    Flameblast,
    EmberFusillade,
    Ambrosia,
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
    EvadeChanceLuck,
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
    LifeOnDeflect,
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
    CharmManaDrainPct,
    MinionReviveRecovery,
    CharmSpiritDuration,
    GroundIgniteLifePct,
    GuardPool,
    GuardOnBlockPct,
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
    Adaptation(AdaptationStat),
    PuppetMasterEffect,
    PuppetMasterDuration,
    ManaWaveRegenPct,
    GloryConsumedAttackPct,
    RedbladePowerThreshold,
    ExplodeOnKill(u8),
    WarcryCorpseExplodePct,
    OverkillSplashPct,
    MaimAfterUnpinSeconds,
    HauntedOnBlindSeconds,
    EnemyLifeReservedPct,
    FreeSelfSpellInterval,
    ExtraLimit,
    ObjectHitLimit,
    CorpseRetention,
    OnImmobiliseChance,
    SmallHitTaken,
    DelayedLifeLoss,
    DelayedHitDamagePct,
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
    SpellRepeatChance,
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
    SandDiskTravel,
    SandDiskArmourBreak,
    ArchonOnIgniteChance,
    ImmobiliseThreshold,
    LightRadius,
    FreeCharmChance,
    StealthDarknessGain,
    MinionDeathManaRecoupPct,
    ElementalGroundGainPct,
    WindGroundBoostChance,
    BuriedBladeLimit,
    BuriedBladeTriggerLimit,
    BuriedBladeFontRadius,
    SpellCascadesPerSide,
    CascadeSideArea,
    VampiricBoostInterval,
    SelfCorruptedBloodOnHitPct,
    SharpenedBladesDuration,
    JaggedGroundEffect,
    JaggedGroundChance,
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
    InstantReloadChance,
    CrossbowAmmoConserveChance,
    CrossbowBolts,
    BaseProjectiles,
    ExtraProjectiles,
    ExtraProjectileChance,
    DoubleProjectilesChance,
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
    ExcessHitToCritPct,
    WeaponItemAccuracyToPhysPct,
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
    MinionInstabilityPct,
    // Ailments, buildup, skill geometry, cooldowns, buffs
    AilmentChance,
    AilmentEffect,
    MaxAilmentMagnitude,
    AilmentDuration,
    AilmentFaster,
    IgniteSpreadRadius,
    PoisonStackLimit,
    PoisonReapplyChance,
    Decay,
    DecayConsumption,
    DecayBonusDps,
    AggravateBleedChance,
    AggravateDelay,
    WitheredEffect,
    JoltDamageTaken,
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
    ArmourBreakOnHeavyStunPct,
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
    GroundRadius,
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
        if req == TagMask::OFFERING {
            return mode == AggMode::Inc
                && matches!(
                    (target, self),
                    (
                        TargetSel::Player,
                        Self::SkillDuration | Self::AreaOfEffect | Self::BuffEffect
                    ) | (TargetSel::Minion, Self::Life)
                );
        }
        let player_or_skill = matches!(target, TargetSel::Player | TargetSel::SupportedSkill);
        let ground_actor = player_or_skill || target == TargetSel::Minion;
        match self {
            Self::GroundRadius | Self::GroundDuration if mode == AggMode::Base => {
                return ground_actor && req == TagMask::FREEZE;
            }
            Self::GroundRadius => return false,
            Self::GroundDuration if req == TagMask::JAGGED_GROUND => {
                return target == TargetSel::Player && mode == AggMode::Inc;
            }
            Self::GroundDuration => {
                return ground_actor
                    && matches!(mode, AggMode::Inc | AggMode::More)
                    && req == TagMask::NONE;
            }
            Self::GroundRadiusGrowthPerSec | Self::GroundRadiusGrowthMax => {
                return ground_actor && mode == AggMode::Base && req == TagMask::NONE;
            }
            Self::Flag(FlagId::GroundCannotTrigger) => {
                return ground_actor && mode == AggMode::Flag && req == TagMask::NONE;
            }
            _ => {}
        }
        if matches!(
            self,
            Self::Unmodeled | Self::FlaskChargeOnKillChance | Self::Flag(FlagId::FlaskAlwaysActive)
        ) || (self == Self::SelfImmunity && req == TagMask::NONE)
            || (self == Self::ReservationEfficiency && req.matches(TagMask::MANA, TagMask::NONE))
            || matches!(self, Self::ExtraVolleyChance(size) if size != 2 && size != 8)
            || (matches!(mode, AggMode::Cap) && !matches!(self, Self::MaxBlock))
            || mode == AggMode::Total
                && !(target == TargetSel::Player
                    && matches!(
                        self,
                        Self::Armour
                            | Self::Evasion
                            | Self::EnergyShield
                            | Self::Adaptation(AdaptationStat::Max)
                    ))
            || req.intersects(TagMask::UNMODELED_TAGS)
            || (matches!(mode, AggMode::Flag) != matches!(self, Self::Flag(_)))
            || (matches!(mode, AggMode::Override)
                && !matches!(
                    self,
                    Self::CrossbowBolts
                        | Self::EnergyShield
                        | Self::BaseCritChance
                        | Self::MaxResist
                        | Self::MaxBlock
                        | Self::MaxEvade
                        | Self::MaxPhysDamageReduction
                        | Self::MaxAilmentMagnitude
                        | Self::ArmourDefendPct
                        | Self::Adaptation(AdaptationStat::Max)
                )
                && !(self == Self::AilmentDuration
                    && target == TargetSel::Player
                    && req == TagMask::BLEED)
                && !(self == Self::BuffDuration && req == TagMask::WITHER))
            || (matches!(self, Self::BuffEffect)
                && (!matches!(mode, AggMode::Inc | AggMode::More)
                    || !req.intersects(
                        TagMask::RAGE
                            | TagMask::DAZE
                            | TagMask::WASTING
                            | TagMask::ARCHON
                            | TagMask::ARCANE_SURGE
                            | TagMask::UNHOLY_MIGHT
                            | TagMask::DEFILER
                            | TagMask::SHAPESHIFT,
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
            ) && (!player_or_skill || mode != AggMode::Base || req != TagMask::CURSE))
            || (matches!(self, Self::CriticalWeaknessOnHit)
                && (!player_or_skill || mode != AggMode::Base || req != TagMask::NONE))
            || (matches!(self, Self::StormBaseSpeed)
                && (!player_or_skill || mode != AggMode::Base || req != TagMask::STORM))
            || (matches!(self, Self::StormSpeed)
                && (!player_or_skill
                    || !matches!(mode, AggMode::Inc | AggMode::More)
                    || req != TagMask::STORM))
            || (matches!(self, Self::CorpseConsumeRadius | Self::MaxCorpsesPerUse)
                && (!player_or_skill || mode != AggMode::Base || req != TagMask::NONE))
            || (matches!(self, Self::GuardDuration)
                && (req != TagMask::NONE || mode != AggMode::Base))
            || (matches!(self, Self::GuardOnBlockPct | Self::DelayedHitDamagePct)
                && (target != TargetSel::Player || mode != AggMode::Base || req != TagMask::NONE))
            || (self == Self::InstantReloadChance
                && (!player_or_skill || mode != AggMode::Base || req != TagMask::CROSSBOW))
            || (self == Self::CrossbowAmmoConserveChance
                && (!player_or_skill
                    || mode != AggMode::Base
                    || req != (TagMask::ATTACK | TagMask::CROSSBOW)))
            || (self == Self::CharmManaDrainPct
                && (target != TargetSel::Player || mode != AggMode::Base || req != TagMask::CHARM))
            || (self == Self::CorruptedBloodOnHitPct
                && !(mode == AggMode::Base
                    && ((target == TargetSel::SelfItem
                        && matches!(req, TagMask::PHYS | TagMask::ATTACK))
                        || (target == TargetSel::Player && req == TagMask::ATTACK))))
            || matches!(
                self,
                Self::StackLimit(v)
                    if !matches!(
                        target,
                        TargetSel::Player | TargetSel::SupportedSkill | TargetSel::BuffOwner
                    ) || !matches!(
                        v,
                        ScenarioVar::MountainTeachings
                            | ScenarioVar::JadeStacks
                            | ScenarioVar::ValourStacks
                            | ScenarioVar::PuppetMasterStacks
                            | ScenarioVar::SharpenedBladesStacks
                            | ScenarioVar::VolatilePowerStacks
                            | ScenarioVar::DefilerStacks
                    ) || req != TagMask::NONE
                        || mode != AggMode::Base
            )
            || matches!(
                self,
                Self::StackInterval(v)
                    if target != TargetSel::Player
                        || !matches!(
                            v,
                            ScenarioVar::JadeStacks
                                | ScenarioVar::ValourStacks
                                | ScenarioVar::DefilerStacks
                        )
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
                                | ScenarioVar::VolatilePowerStacks
                                | ScenarioVar::DefilerStacks
                        )
            )
            || matches!(
                self,
                Self::StackLoss(v)
                    if target != TargetSel::Player
                        || mode != AggMode::Base
                        || req != TagMask::NONE
                        || !matches!(
                            v,
                            ScenarioVar::DaressosDanceStacks | ScenarioVar::DefilerStacks
                        )
            )
            || matches!(
                self,
                Self::NamedBuffDuration(nb)
                    if mode != AggMode::Base
                        || req != TagMask::NONE
                        || !match nb {
                            NamedBuff::OverflowingChalice => player_or_skill,
                            _ => target == TargetSel::Player,
                        }
            )
            || matches!(
                self,
                Self::Adaptation(stat)
                    if target != TargetSel::Player
                        || req != TagMask::NONE
                        || match stat {
                            AdaptationStat::Max => {
                                !matches!(mode, AggMode::Override | AggMode::Total)
                            }
                            AdaptationStat::Duration => {
                                !matches!(mode, AggMode::Base | AggMode::Inc)
                            }
                            _ => mode != AggMode::Base,
                        }
            )
            || (self == Self::Flag(FlagId::DoubleAdaptationEffect)
                && (target != TargetSel::Player || req != TagMask::NONE))
            || (self == Self::PoisonReapplyChance
                && (target != TargetSel::Player || mode != AggMode::Base || req != TagMask::POISON))
            || (matches!(self, Self::PuppetMasterEffect | Self::PuppetMasterDuration)
                && (target != TargetSel::Player
                    || !matches!(mode, AggMode::Inc | AggMode::More)
                    || req != TagMask::NONE))
            || (matches!(
                self,
                Self::GloryConsumedAttackPct | Self::ExcessHitToCritPct
            ) && (target != TargetSel::Player
                || mode != AggMode::Base
                || req != TagMask::ATTACK))
            || (self == Self::WeaponItemAccuracyToPhysPct
                && (target != TargetSel::Player
                    || mode != AggMode::Base
                    || req != (TagMask::ATTACK | TagMask::WEAPON)))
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
        let minion_ignite = || {
            req != TagMask::NONE
                && (TagMask::MINION
                    | TagMask::COMPANION
                    | TagMask::FIRE
                    | TagMask::IGNITE.ailment_ctx())
                .matches(req, TagMask::NONE)
        };
        match target {
            TargetSel::Shade => super::dsl::SHADE_RULES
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
                    || super::dsl::presence_fields()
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
            TargetSel::Minion if matches!(self, Self::AilmentEffect | Self::AilmentFaster) => {
                if self == Self::AilmentEffect {
                    req.matches(TagMask::CHILL, TagMask::NONE) || minion_ignite()
                } else {
                    matches!(mode, AggMode::Inc | AggMode::More) && minion_ignite()
                }
            }
            TargetSel::Minion if self == Self::AilmentChance => {
                req.matches(TagMask::POISON, TagMask::NONE)
            }
            TargetSel::Minion if self == Self::ManaRegen => {
                matches!(mode, AggMode::Base | AggMode::Inc) && req == TagMask::NONE
            }
            TargetSel::Minion if matches!(self, Self::StunThreshold | Self::AilmentThreshold) => {
                mode == AggMode::Inc && req == TagMask::NONE
            }
            TargetSel::Minion if self == Self::SelfAilmentDuration => {
                mode == AggMode::Inc && req == TagMask::AILMENT
            }
            TargetSel::Minion if self == Self::RecoveryRate => {
                req.matches(TagMask::LIFE, TagMask::NONE)
            }
            TargetSel::Minion if self == Self::GainOnHit => {
                mode == AggMode::Base
                    && (req == TagMask::RAGE || req == (TagMask::MELEE | TagMask::RAGE))
            }
            TargetSel::Minion if self == Self::ArmourBreakAmount => {
                matches!(mode, AggMode::Base | AggMode::Inc | AggMode::More) && req == TagMask::NONE
            }
            TargetSel::Minion if self == Self::ArmourBreakFromDamage => {
                mode == AggMode::Base
                    && (req == TagMask::NONE
                        || DamageType::ALL.into_iter().any(|d| {
                            req == TagMask::element_req(d)
                                || req == (TagMask::MINION | TagMask::element_req(d))
                        }))
            }
            TargetSel::Minion if self == Self::MinionInstabilityPct => {
                mode == AggMode::Base && req == (TagMask::MINION | TagMask::FIRE | TagMask::AREA)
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
            TargetSel::Minion if self == Self::Flag(FlagId::GrantOnslaught) => {
                mode == AggMode::Flag && (req == TagMask::MINION || req == TagMask::COMPANION)
            }
            TargetSel::Minion if self == Self::DamageMax => {
                mode == AggMode::More && req == TagMask::PHYS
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
                    | Self::PhysDamageReduction
                    | Self::GainedEnergyShield
                    | Self::ExtraProjectileChance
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
            TargetSel::SelfItem => match self {
                Self::LocalWeaponPhysPct
                | Self::LocalBaseSplit(_)
                | Self::LocalWeaponAttackSpeedPct
                | Self::LocalWeaponCritPct
                | Self::LocalWeaponCritFlat
                | Self::LocalWeaponAccuracy
                | Self::LocalWeaponCritMult
                | Self::LocalBleedChance
                | Self::CorruptedBloodOnHitPct
                | Self::LocalWeaponRallyPct
                | Self::LocalWeaponPurifyPct
                | Self::ArmourBreakAmount
                | Self::ArmourBreakFromDamage
                | Self::PhysicalLeech
                | Self::Penetration
                | Self::OnKillChance
                | Self::OnHitChance
                | Self::GainOnHit
                | Self::Flag(
                    FlagId::LocalWeaponNoPhys
                    | FlagId::AlwaysHit
                    | FlagId::AlwaysFreeze
                    | FlagId::AlwaysIgnite
                    | FlagId::MinOrMaxDamage
                    | FlagId::NoAccuracyPenalty,
                ) => true,
                Self::MeleeRange => matches!(mode, AggMode::Base | AggMode::Inc),
                Self::Buildup => mode == AggMode::Inc && req == (TagMask::STUN | TagMask::ATTACK),
                Self::Projectile(ProjectileStat::ChainChance) => {
                    mode == AggMode::Base && req == TagMask::ATTACK
                }
                Self::ImpalesOnHit => mode == AggMode::Base,
                Self::AncestralInterval | Self::VampiricBoostInterval => {
                    mode == AggMode::Base && req == TagMask::STRIKE
                }
                Self::Flag(FlagId::LuckyDamage) => req == TagMask::ATTACK,
                Self::MovementPenalty => mode == AggMode::More && req == TagMask::READIED_STANCE,
                Self::IgniteSpreadRadius => mode == AggMode::Base && req == TagMask::IGNITE,
                Self::AilmentDuration => {
                    (mode == AggMode::Inc && req == (TagMask::STUN | TagMask::ATTACK))
                        || (mode == AggMode::More && req == (TagMask::ATTACK | TagMask::IGNITE))
                }
                _ => false,
            },
            TargetSel::Player | TargetSel::SupportedSkill | TargetSel::BuffOwner => match self {
                Self::ParryDamage | Self::CascadeSideArea => mode == AggMode::Inc,
                Self::SandDiskDamage => mode == AggMode::More,
                Self::SandDiskArea
                | Self::SandDiskTravel
                | Self::LightRadius
                | Self::JaggedGroundEffect => {
                    matches!(mode, AggMode::Inc | AggMode::More)
                }
                Self::BuriedBladeTriggerLimit => mode == AggMode::Base && req == TagMask::NONE,
                Self::JaggedGroundChance => mode == AggMode::Base && req == TagMask::SLAM,
                Self::JoltDamageTaken => mode == AggMode::Base && req == TagMask::NONE,
                Self::FrenzyOnParryConsume
                | Self::ExtraChargesConsumed
                | Self::DefaultStanceAttackTime
                | Self::SandDiskFinalArea
                | Self::SandDiskArmourBreak
                | Self::ArchonOnIgniteChance
                | Self::ImmobiliseThreshold
                | Self::FreeCharmChance
                | Self::StealthDarknessGain
                | Self::MinionDeathManaRecoupPct
                | Self::ElementalGroundGainPct
                | Self::WindGroundBoostChance
                | Self::BuriedBladeLimit
                | Self::BuriedBladeFontRadius
                | Self::SpellCascadesPerSide
                | Self::SpellRepeatChance
                | Self::HauntedOnBlindSeconds
                | Self::EnemyLifeReservedPct
                | Self::VampiricBoostInterval
                | Self::SelfCorruptedBloodOnHitPct
                | Self::SharpenedBladesDuration
                | Self::ManaWaveRegenPct
                | Self::DoubleProjectilesChance => mode == AggMode::Base,
                Self::PhysArmourBonus => {
                    target == TargetSel::Player
                        && mode == AggMode::Base
                        && matches!(req, TagMask::PHYS | TagMask::ELEM)
                }
                Self::Flag(
                    FlagId::SimultaneousWhenAmbushing
                    | FlagId::BleedEffectToBloodGround
                    | FlagId::EvasionAlsoReducesPhys
                    | FlagId::MoveSpeedToEsRecharge,
                ) => req == TagMask::NONE,
                Self::Flag(FlagId::FasterBurnAppliesToSpread) => req == TagMask::IGNITE,
                Self::Flag(FlagId::BoneSpellConsumesDefiler) => {
                    target == TargetSel::Player && req == (TagMask::BONE | TagMask::SPELL)
                }
                Self::Flag(
                    FlagId::LifeRecoupAlsoAppliesToEs
                    | FlagId::CannotBeLightStunnedByDeflected
                    | FlagId::ChillingGroundOnFreeze
                    | FlagId::NoInherentRageLoss
                    | FlagId::CrossFlaskRecovery
                    | FlagId::BlindedEnemiesNoDamagingAilments
                    | FlagId::LightRadiusToIgniteMagnitude
                    | FlagId::LightRadiusToAreaOfEffect,
                ) => {
                    matches!(target, TargetSel::Player | TargetSel::SupportedSkill)
                        && mode == AggMode::Flag
                        && req == TagMask::NONE
                }
                Self::Flag(FlagId::CursesIgnoreHexproof) => {
                    target == TargetSel::Player && mode == AggMode::Flag && req == TagMask::CURSE
                }
                Self::Flag(FlagId::ExposureNeverExpires) => {
                    target == TargetSel::Player && mode == AggMode::Flag && req == TagMask::EXPOSURE
                }
                Self::Flag(FlagId::CritIgnoreEnemyRes) => {
                    mode == AggMode::Flag && (req == TagMask::ELEM || req == TagMask::LIGHTNING)
                }
                Self::ArmourBreakOnHeavyStunPct => {
                    target == TargetSel::Player && mode == AggMode::Base && req == TagMask::NONE
                }
                Self::Flag(FlagId::WarcryInflictsBlind | FlagId::TacticianTotemAuras) => {
                    target == TargetSel::Player && mode == AggMode::Flag && req == TagMask::NONE
                }
                Self::Flag(FlagId::ReflectBlind | FlagId::SelfBlind | FlagId::InvertSelfBlind) => {
                    target == TargetSel::Player && mode == AggMode::Flag && req == TagMask::BLIND
                }
                _ => true,
            },
        }
    }
}
