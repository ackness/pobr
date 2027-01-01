use serde::{Deserialize, Serialize};

use super::TagMask;
use crate::types::{DamageType, StatSlot};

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
    HitByFireRecently,
    HitByColdRecently,
    HitByLightningRecently,
    LostGhostShroudRecently,
    BlockedRecently,
    DeflectedHitRecently,
    AffectedByHerald,
    AffectedByHeraldAsh,
    AffectedByHeraldIce,
    AffectedByHeraldThunder,
    WhileMoving,
    Sprinting,
    MeleeHitRecently,
    NotCritRecently,
    CritRecently,
    EnemyMarked,
    EnemyHasOpenWeakness,
    OpenWeaknessInPresence,
    PlantOvergrown,
    EnemyImmobilised,
    EnemyFrozen,
    EnemyFrozenByBrittleArmour,
    EnemyArmourBrokenByBrittleArmour,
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
    WhileIgnited,
    WhileChilled,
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
    ReloadedRecently,
    EnemyArmourBroken,
    EnemyArmourBrokenByYou,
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
    EnemyHaunted,
    EnemyIgnited,
    EnemyIgnitedByYou,
    EnemyElectrocuted,
    EnemyElectrocutedByYou,
    EnemyPinned,
    EnemyPinnedByYou,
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
    NotDodgeRolledRecently,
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
    EnemyOnJaggedGround,
    OnIgnitedGround,
    EnemyOnShockedGround,
    EnemyCoveredInAsh,
    NoLifeFlaskUses,
    NotCastSpellRecently,
    CastSpellRecently,
    SprintedRecently,
    EnemyUndead,
    EnemyBeast,
    EnemyDemon,
    BloodthirstyGladiator,
    SkilledGladiator,
    GladiatorsProwess,
    RedbladeFerocity,
    BloodHarvest,
    OverflowingChalice,
    BladePillarInPresence,
    CurseHalfExpired,
    #[serde(skip)]
    EnemyBurning,
    #[serde(skip)]
    EnemyUndeadOrDemon,
    #[serde(skip)]
    DetonationHit,
    #[serde(skip)]
    TwoDifferentActiveOfferings,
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
    EnemyFirePenetration,
    EnemyColdPenetration,
    EnemyLightningPenetration,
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
    /// Observed extra-damage element, using the Fire, Cold and Lightning damage indices.
    RandomGainElement,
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
    JoltStacks,
    EnemyShockEffect,
    CriticalWeaknessStacks,
    SocketedRunes,
    SocketedIdols,
    SocketedNonIdolAugments,
    NearbyEnemies,
    MarkedTargetEnemies,
    FrostBombPulses,
    SecondsSinceRodAttached,
    SecondsSinceDrenched,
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
    RevivingUndeadMinionTypes,
    WarcriesUsedRecently,
    AttacksUsedRecently,
    MeleeAttacksUsedRecently,
    PriorMeleeAttacks,
    PriorSlams,
    ChannellingSeconds,
    ChannelStages,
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
    SecondsSinceSupportedCrit,
    SecondsSinceSupportedCull,
    SecondsSinceMeleeHit,
    SecondsSincePowerChargeConsumed,
    SecondsSinceCorpseConsumed,
    SecondsSinceEnduranceChargeConsumed,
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
    SecondsSincePurpleFlamePickup,
    SecondsSinceFireInfusion,
    SecondsSinceColdInfusion,
    SecondsSinceLightningInfusion,
    SecondsSinceRunicInflux,
    SecondsSinceSandsOfTime,
    SecondsSinceLeavingFullEs,
    SecondsSinceShieldWallPlaced,
    ShieldWallSegmentDamage,
    MetresMovedDuringSkill,
    MetresMovedSinceLastUse,
    NormalKillsDuringSkill,
    MagicKillsDuringSkill,
    RareOrUniqueKillsDuringSkill,
    KhatalStacks,
    Wildshards,
    BlindedEnemiesInPresence,
    EnemiesIgnitedLastEightSeconds,
    EnemiesPinnedLastEightSeconds,
    EnemiesFrozenLastEightSeconds,
    /// Observed points, including any mana recovered above maximum.
    CurrentMana,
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
    VolatilePowerStacks,
    DefilerStacks,
    GloryConsumedRecently,
    PuppetMasterStacks,
    SecondsSinceEnemyUnpinned,
    SecondsSinceInflictedDamagingAilment,
    SecondsSinceExtractedImpale,
    MinionsInPresence,
    NearbyBuriedBlades,
    SecondsSinceVampiricBoost,
    SharpenedBladesStacks,
    CorpsesConsumedOnUse,
    FireAdaptations,
    ColdAdaptations,
    LightningAdaptations,
    AttritionSeconds,
    EsLostToHitsRecently,
    WhirlwindStages,
    EarthenPillars,
    CrossbowAmmoTypesFiredLastTenSeconds,
    CrossbowBoltsReloadedLastFourSeconds,
    CrossbowBoltsReloadedLastEightSeconds,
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
    pub(crate) const ADAPTATIONS: [Self; 3] = [
        Self::FireAdaptations,
        Self::ColdAdaptations,
        Self::LightningAdaptations,
    ];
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
    UncappedResist(DamageType),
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
    ElementalArchonEffect,
    StolenSightEffect,
    PuppetMasterEffect,
    DefilerEffect,
    TargetsPierced,
    MaxWard,
    CurrentWardPct,
    MinionInPresence,
    DetonationTime,
    EmptyCharmSlots,
    EquippedCharms,
    CharmEffect,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NamedBuff {
    BloodthirstyGladiator,
    SkilledGladiator,
    GladiatorsProwess,
    RedbladeFerocity,
    OverflowingChalice,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ValueExpr {
    Slot(usize),
    DurationFromExpiryRate(usize),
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
    PerResourceStep {
        per_slot: usize,
        rate_slot: usize,
        cap_slot: usize,
        step: u16,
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
            Self::DurationFromExpiryRate(i) => {
                let rate = 100. + slots.get(i)?.value;
                if !rate.is_finite() || rate <= 0. {
                    return None;
                }
                100. * (100. / rate - 1.)
            }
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
            Self::PerResourceStep {
                per_slot,
                rate_slot,
                cap_slot,
                step,
                var,
            } => {
                let (rate, cap, distance) = (get(rate_slot), get(cap_slot), lookup_var(var));
                if step == 0 || rate <= 0. || cap <= 0. || !distance.is_finite() || distance < 0. {
                    return None;
                }
                let resource = (rate * distance).min(cap);
                get(per_slot) * (resource / f64::from(step)).floor()
            }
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
