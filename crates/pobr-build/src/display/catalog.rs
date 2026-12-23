//! The display stat catalog.
//!
//! Maps calculation results ([`OutputTable`](pobr_calc::calc::OutputTable)) to the
//! stable [`DisplayStatDefinition`] / [`DisplayStatValue`] (pobr-data
//! contract) consumed by upstream UI and tooling. Calculations use only
//! stable IDs internally; display text goes through i18n.
//!
//! - [`display_catalog`]: statically declares every display field (id /
//!   category / value type / higher-is-better).
//! - [`extract_display_values`]: extracts the current value of every
//!   declared field from an `OutputTable`.

use pobr_data::prelude::*;

use pobr_calc::calc::OutputTable;

/// All display field definitions (stable declarations, no values).
///
/// A copy of [`display_catalog_ref`]; per-calculation readers use that one instead.
pub fn display_catalog() -> Vec<DisplayStatDefinition> {
    display_catalog_ref().to_vec()
}

/// The display catalog, built once. It holds only declarations, so every calculation
/// and every response can share it instead of rebuilding about 700 definitions.
pub fn display_catalog_ref() -> &'static [DisplayStatDefinition] {
    static CATALOG: std::sync::LazyLock<Vec<DisplayStatDefinition>> =
        std::sync::LazyLock::new(build_display_catalog);
    &CATALOG
}

fn build_display_catalog() -> Vec<DisplayStatDefinition> {
    use DisplayStatCategory as Cat;
    use StatValueType as Vt;

    let computed = |id: &str, cat: Cat, vt: Vt| DisplayStatDefinition::computed(id, cat, vt);
    let mut catalog = vec![
        DisplayStatDefinition::computed("CadiroArrowReturn", Cat::Offence, Vt::Number),
        DisplayStatDefinition::computed("CadiroArrowKillRarity", Cat::Offence, Vt::Percent),
        computed("PhysicalMin", Cat::Offence, Vt::Number),
        computed("PhysicalMax", Cat::Offence, Vt::Number),
        computed("PhysicalEffMult", Cat::Offence, Vt::Number),
        computed("FireMin", Cat::Offence, Vt::Number),
        computed("FireMax", Cat::Offence, Vt::Number),
        computed("FireEffMult", Cat::Offence, Vt::Number),
        computed("ColdMin", Cat::Offence, Vt::Number),
        computed("ColdMax", Cat::Offence, Vt::Number),
        computed("ColdEffMult", Cat::Offence, Vt::Number),
        computed("LightningMin", Cat::Offence, Vt::Number),
        computed("LightningMax", Cat::Offence, Vt::Number),
        computed("LightningEffMult", Cat::Offence, Vt::Number),
        computed("ChaosMin", Cat::Offence, Vt::Number),
        computed("ChaosMax", Cat::Offence, Vt::Number),
        computed("ChaosEffMult", Cat::Offence, Vt::Number),
        computed("TotalMin", Cat::Offence, Vt::Number),
        computed("TotalMax", Cat::Offence, Vt::Number),
        computed("CritEffect", Cat::Offence, Vt::Number),
        computed("DpsMultiplier", Cat::Offence, Vt::Number),
        computed("MainHandPhysicalMin", Cat::Offence, Vt::Number),
        computed("MainHandPhysicalMax", Cat::Offence, Vt::Number),
        computed("MainHandPhysicalEffMult", Cat::Offence, Vt::Number),
        computed("MainHandFireMin", Cat::Offence, Vt::Number),
        computed("MainHandFireMax", Cat::Offence, Vt::Number),
        computed("MainHandFireEffMult", Cat::Offence, Vt::Number),
        computed("MainHandColdMin", Cat::Offence, Vt::Number),
        computed("MainHandColdMax", Cat::Offence, Vt::Number),
        computed("MainHandColdEffMult", Cat::Offence, Vt::Number),
        computed("MainHandLightningMin", Cat::Offence, Vt::Number),
        computed("MainHandLightningMax", Cat::Offence, Vt::Number),
        computed("MainHandLightningEffMult", Cat::Offence, Vt::Number),
        computed("MainHandChaosMin", Cat::Offence, Vt::Number),
        computed("MainHandChaosMax", Cat::Offence, Vt::Number),
        computed("MainHandChaosEffMult", Cat::Offence, Vt::Number),
        computed("MainHandTotalMin", Cat::Offence, Vt::Number),
        computed("MainHandTotalMax", Cat::Offence, Vt::Number),
        computed("MainHandCritEffect", Cat::Offence, Vt::Number),
        computed("MainHandDpsMultiplier", Cat::Offence, Vt::Number),
        computed("OffHandPhysicalMin", Cat::Offence, Vt::Number),
        computed("OffHandPhysicalMax", Cat::Offence, Vt::Number),
        computed("OffHandPhysicalEffMult", Cat::Offence, Vt::Number),
        computed("OffHandFireMin", Cat::Offence, Vt::Number),
        computed("OffHandFireMax", Cat::Offence, Vt::Number),
        computed("OffHandFireEffMult", Cat::Offence, Vt::Number),
        computed("OffHandColdMin", Cat::Offence, Vt::Number),
        computed("OffHandColdMax", Cat::Offence, Vt::Number),
        computed("OffHandColdEffMult", Cat::Offence, Vt::Number),
        computed("OffHandLightningMin", Cat::Offence, Vt::Number),
        computed("OffHandLightningMax", Cat::Offence, Vt::Number),
        computed("OffHandLightningEffMult", Cat::Offence, Vt::Number),
        computed("OffHandChaosMin", Cat::Offence, Vt::Number),
        computed("OffHandChaosMax", Cat::Offence, Vt::Number),
        computed("OffHandChaosEffMult", Cat::Offence, Vt::Number),
        computed("OffHandTotalMin", Cat::Offence, Vt::Number),
        computed("OffHandTotalMax", Cat::Offence, Vt::Number),
        computed("OffHandCritEffect", Cat::Offence, Vt::Number),
        computed("OffHandDpsMultiplier", Cat::Offence, Vt::Number),
        computed("Repeats", Cat::Offence, Vt::Number),
        computed("TotalNumberOfHits", Cat::Defence, Vt::Number),
        computed("ExposureEffectOnSelf", Cat::Defence, Vt::Percent)
            .with_higher_is_better(Some(false)),
        computed("WitherEffectOnSelf", Cat::Defence, Vt::Percent)
            .with_higher_is_better(Some(false)),
        computed("SelfBleedEffect", Cat::Defence, Vt::Percent).with_higher_is_better(Some(false)),
        computed("SelfIgniteEffect", Cat::Defence, Vt::Percent).with_higher_is_better(Some(false)),
        computed("SelfChillEffect", Cat::Defence, Vt::Percent).with_higher_is_better(Some(false)),
        computed("SelfFreezeEffect", Cat::Defence, Vt::Percent).with_higher_is_better(Some(false)),
        computed("SelfPoisonEffect", Cat::Defence, Vt::Percent).with_higher_is_better(Some(false)),
        computed("SelfBlindDuration", Cat::Defence, Vt::Percent).with_higher_is_better(Some(false)),
        computed("DebuffExpirationModifier", Cat::Defence, Vt::Percent)
            .with_higher_is_better(Some(false)),
        computed("CurseEffectOnSelf", Cat::Defence, Vt::Percent).with_higher_is_better(Some(false)),
        computed("SelfBleedDuration", Cat::Defence, Vt::Percent).with_higher_is_better(Some(false)),
        computed("SelfPoisonDuration", Cat::Defence, Vt::Percent)
            .with_higher_is_better(Some(false)),
        computed("SelfIgniteDuration", Cat::Defence, Vt::Percent)
            .with_higher_is_better(Some(false)),
        computed("SelfChillDuration", Cat::Defence, Vt::Percent).with_higher_is_better(Some(false)),
        computed("SelfFreezeDuration", Cat::Defence, Vt::Percent)
            .with_higher_is_better(Some(false)),
        computed("SelfShockDuration", Cat::Defence, Vt::Percent).with_higher_is_better(Some(false)),
        computed("CorruptedBloodImmunity", Cat::Defence, Vt::Bool),
        computed("MaimImmunity", Cat::Defence, Vt::Bool),
        computed("FlammabilityImmunity", Cat::Defence, Vt::Bool),
        computed("HinderImmunity", Cat::Defence, Vt::Bool),
        computed("CurseImmunity", Cat::Defence, Vt::Bool),
        computed("ExposureImmunity", Cat::Defence, Vt::Bool),
        computed("BlindImmunity", Cat::Defence, Vt::Bool),
        computed("IgniteChancePerHit", Cat::Ailment, Vt::Percent),
        computed("IgniteDuration", Cat::Ailment, Vt::TimeSeconds),
        computed("IgniteEffMult", Cat::Ailment, Vt::Number),
        computed("IgniteMagnitudeEffect", Cat::Ailment, Vt::Number),
        computed("IgniteRollAverage", Cat::Ailment, Vt::Percent),
        computed("IgniteStacksMax", Cat::Ailment, Vt::Number),
        computed("IgniteStackPotentialPercent", Cat::Ailment, Vt::Percent),
        computed("IgniteFireMin", Cat::Ailment, Vt::Number),
        computed("IgniteFireMax", Cat::Ailment, Vt::Number),
        computed("IgniteColdMin", Cat::Ailment, Vt::Number),
        computed("IgniteColdMax", Cat::Ailment, Vt::Number),
        computed("IgniteLightningMin", Cat::Ailment, Vt::Number),
        computed("IgniteLightningMax", Cat::Ailment, Vt::Number),
        computed("BleedChance", Cat::Ailment, Vt::Percent),
        computed("BleedDuration", Cat::Ailment, Vt::TimeSeconds),
        computed("BleedEffMult", Cat::Ailment, Vt::Number),
        computed("BleedMagnitudeEffect", Cat::Ailment, Vt::Number),
        computed("BleedRollAverage", Cat::Ailment, Vt::Percent),
        computed("BleedStacksMax", Cat::Ailment, Vt::Number),
        computed("BleedStackPotentialPercent", Cat::Ailment, Vt::Percent),
        computed("BleedPhysicalMin", Cat::Ailment, Vt::Number),
        computed("BleedPhysicalMax", Cat::Ailment, Vt::Number),
        computed("PoisonChance", Cat::Ailment, Vt::Percent),
        computed("PoisonDuration", Cat::Ailment, Vt::TimeSeconds),
        computed("PoisonEffMult", Cat::Ailment, Vt::Number),
        computed("PoisonMagnitudeEffect", Cat::Ailment, Vt::Number),
        computed("PoisonRollAverage", Cat::Ailment, Vt::Percent),
        computed("PoisonStacksMax", Cat::Ailment, Vt::Number),
        computed("PoisonStackPotentialPercent", Cat::Ailment, Vt::Percent),
        computed("PoisonPhysicalMin", Cat::Ailment, Vt::Number),
        computed("PoisonPhysicalMax", Cat::Ailment, Vt::Number),
        computed("PoisonChaosMin", Cat::Ailment, Vt::Number),
        computed("PoisonChaosMax", Cat::Ailment, Vt::Number),
        computed("ShockChance", Cat::Ailment, Vt::Percent),
        computed("DecayDPS", Cat::DotDamage, Vt::Number),
        computed("DecayInflictedPerSecond", Cat::SkillMechanics, Vt::Number),
        computed("MirageBurningGroundDPS", Cat::DotDamage, Vt::Number),
        computed("ReservationDPS", Cat::Offence, Vt::Number),
        computed("NetWardRegen", Cat::Recovery, Vt::Number),
        computed("MirageDPS", Cat::Offence, Vt::Number),
        computed("BurningGroundDPS", Cat::DotDamage, Vt::Number),
        computed("EffectiveMovementSpeedMod", Cat::Defence, Vt::Number),
        computed(
            "MovementSpeedWhileUsingSkill",
            Cat::SkillMechanics,
            Vt::Number,
        ),
        computed("PresenceRadiusMetres", Cat::Defence, Vt::Number),
        // Limits, speed and recovery multipliers (neutral 1), and ailment
        // maximums; values come from the stages that resolve them.
        computed("PresenceRadius", Cat::Defence, Vt::Number),
        computed("CharmLimit", Cat::Utility, Vt::Number),
        computed("CharmSlotCap", Cat::Utility, Vt::Number),
        computed("EnemyCurseLimit", Cat::SkillMechanics, Vt::Number),
        computed("EnemyMarkLimit", Cat::SkillMechanics, Vt::Number),
        computed("ActiveHazardLimit", Cat::SkillMechanics, Vt::Number),
        computed("TrapLimit", Cat::SkillMechanics, Vt::Number),
        computed("OrbLimit", Cat::SkillMechanics, Vt::Number),
        computed("AdditionalOrbLimit", Cat::SkillMechanics, Vt::Number),
        computed(
            "DifferentCompanionAllowance",
            Cat::SkillMechanics,
            Vt::Number,
        ),
        computed("UniqueTamedBeastLimit", Cat::SkillMechanics, Vt::Number),
        computed("ActionSpeedMod", Cat::Defence, Vt::Number),
        computed("MovementSpeedMod", Cat::Defence, Vt::Number),
        computed("LightRadiusMod", Cat::Misc, Vt::Number),
        computed("FreezeThreshold", Cat::Defence, Vt::Number),
        computed("FreezeThresholdAdded", Cat::Defence, Vt::Number),
        computed("FreezeThresholdMod", Cat::Defence, Vt::Number),
        computed("GemLevel", Cat::Misc, Vt::Number),
        computed("EffectiveLootRarityMod", Cat::Misc, Vt::Number),
        computed("LifeRecoveryRateMod", Cat::Recovery, Vt::Number),
        computed("ManaRecoveryRateMod", Cat::Recovery, Vt::Number),
        computed("EnergyShieldRecoveryRateMod", Cat::Recovery, Vt::Number),
        computed("LowLifePercentage", Cat::Resource, Vt::Percent),
        computed("LifeCancellableReservation", Cat::Resource, Vt::Percent),
        computed("ManaCancellableReservation", Cat::Resource, Vt::Percent),
        computed("FullLifePercentage", Cat::Resource, Vt::Percent),
        computed("FullManaPercentage", Cat::Resource, Vt::Percent),
        computed("DurationMod", Cat::SkillMechanics, Vt::Number),
        computed("StrikeTargets", Cat::SkillMechanics, Vt::Number),
        computed("LowestAttribute", Cat::Resource, Vt::Number),
        computed(
            "GlobalGemAttributeRequirements",
            Cat::Requirement,
            Vt::Number,
        ),
        computed(
            "GlobalItemAttributeRequirements",
            Cat::Requirement,
            Vt::Number,
        ),
        computed(
            "GlobalWeaponAttributeRequirements",
            Cat::Requirement,
            Vt::Number,
        ),
        computed("MaximumChill", Cat::Ailment, Vt::Percent),
        computed("MaximumShock", Cat::Ailment, Vt::Percent),
        computed("CurrentChill", Cat::Ailment, Vt::Percent),
        computed("CurrentShock", Cat::Ailment, Vt::Percent),
        computed("AuraEffectMod", Cat::SkillMechanics, Vt::Number),
        computed("CurseEffectMod", Cat::SkillMechanics, Vt::Number),
        computed("ActiveMinionLimit", Cat::SkillMechanics, Vt::Number),
        computed("ShadeLife", Cat::SkillMechanics, Vt::Number),
        computed("ShadeLimit", Cat::SkillMechanics, Vt::Number),
        computed("ShadeDuration", Cat::SkillMechanics, Vt::TimeSeconds),
        computed("ExplodeChance", Cat::Offence, Vt::Percent),
        computed("CombinedAvgToMonsterLife", Cat::Offence, Vt::Percent),
        computed("CritBifurcates", Cat::Offence, Vt::Number),
        // Damage and accuracy views
        computed("AverageDamage", Cat::Offence, Vt::Number),
        computed("AverageBurstDamage", Cat::Offence, Vt::Number),
        computed("AverageBurstHits", Cat::Offence, Vt::Number),
        computed("CombinedAvg", Cat::Offence, Vt::Number),
        computed("HitSpeed", Cat::SkillMechanics, Vt::Number),
        computed("IgniteDamage", Cat::DotDamage, Vt::Number),
        computed("BleedDamage", Cat::DotDamage, Vt::Number),
        computed("PoisonDamage", Cat::DotDamage, Vt::Number),
        computed("WithIgniteDPS", Cat::Offence, Vt::Number),
        computed("WithBleedDPS", Cat::Offence, Vt::Number),
        computed("WithPoisonDPS", Cat::Offence, Vt::Number),
        computed("MainHandAccuracy", Cat::Offence, Vt::Number),
        computed("OffHandAccuracy", Cat::Offence, Vt::Number),
        computed("AccuracyHitChance", Cat::Offence, Vt::Percent),
        computed("AccuracyHitChanceUncapped", Cat::Offence, Vt::Percent),
        computed("QuantityMultiplier", Cat::SkillMechanics, Vt::Number),
        computed("Duration", Cat::SkillMechanics, Vt::TimeSeconds),
        computed("DurationSecondary", Cat::SkillMechanics, Vt::TimeSeconds),
        computed("AuraDuration", Cat::SkillMechanics, Vt::TimeSeconds),
        computed("ReserveDuration", Cat::SkillMechanics, Vt::TimeSeconds),
        computed("AreaOfEffectRadiusMetres", Cat::SkillMechanics, Vt::Number),
        computed("PierceCount", Cat::SkillMechanics, Vt::Number),
        computed("ForkCount", Cat::SkillMechanics, Vt::Number),
        computed("ChainMax", Cat::SkillMechanics, Vt::Number),
        computed("SplitCount", Cat::SkillMechanics, Vt::Number),
        computed("BounceCount", Cat::SkillMechanics, Vt::Number),
        computed("TerrainChainChance", Cat::SkillMechanics, Vt::Percent),
        computed("DetonationTime", Cat::SkillMechanics, Vt::TimeSeconds)
            .with_higher_is_better(Some(false)),
        computed("MeleeStrikeRange", Cat::SkillMechanics, Vt::Number),
        computed("ReqStr", Cat::Requirement, Vt::Number).with_higher_is_better(Some(false)),
        computed("ReqDex", Cat::Requirement, Vt::Number).with_higher_is_better(Some(false)),
        computed("ReqInt", Cat::Requirement, Vt::Number).with_higher_is_better(Some(false)),
        computed("ManaPercentCost", Cat::SkillMechanics, Vt::Percent)
            .with_higher_is_better(Some(false)),
        computed("ManaPercentPerSecondCost", Cat::SkillMechanics, Vt::Percent)
            .with_higher_is_better(Some(false)),
        computed("ManaPerSecondCost", Cat::SkillMechanics, Vt::Number)
            .with_higher_is_better(Some(false)),
        computed("LifePercentCost", Cat::SkillMechanics, Vt::Percent)
            .with_higher_is_better(Some(false)),
        computed("LifePercentPerSecondCost", Cat::SkillMechanics, Vt::Percent)
            .with_higher_is_better(Some(false)),
        computed("LifePerSecondCost", Cat::SkillMechanics, Vt::Number)
            .with_higher_is_better(Some(false)),
        computed("ESCost", Cat::SkillMechanics, Vt::Number).with_higher_is_better(Some(false)),
        computed("ESPercentCost", Cat::SkillMechanics, Vt::Percent)
            .with_higher_is_better(Some(false)),
        computed("ESPercentPerSecondCost", Cat::SkillMechanics, Vt::Percent)
            .with_higher_is_better(Some(false)),
        computed("ESPerSecondCost", Cat::SkillMechanics, Vt::Number)
            .with_higher_is_better(Some(false)),
        computed("WardCost", Cat::SkillMechanics, Vt::Number).with_higher_is_better(Some(false)),
        computed("WardPercentCost", Cat::SkillMechanics, Vt::Percent)
            .with_higher_is_better(Some(false)),
        computed("WardPercentPerSecondCost", Cat::SkillMechanics, Vt::Percent)
            .with_higher_is_better(Some(false)),
        computed("WardPerSecondCost", Cat::SkillMechanics, Vt::Number)
            .with_higher_is_better(Some(false)),
        computed("RageCost", Cat::SkillMechanics, Vt::Number).with_higher_is_better(Some(false)),
        computed("RagePerSecondCost", Cat::SkillMechanics, Vt::Number)
            .with_higher_is_better(Some(false)),
        computed(
            "TotalTotemPlacementTime",
            Cat::SkillMechanics,
            Vt::TimeSeconds,
        )
        .with_higher_is_better(Some(false)),
        computed("TotemLife", Cat::SkillMechanics, Vt::Number),
        computed("TotemLifeRegen", Cat::SkillMechanics, Vt::Number),
        computed("TotemArmour", Cat::SkillMechanics, Vt::Number),
        computed("ActiveTotemLimit", Cat::SkillMechanics, Vt::Number),
        computed("TotemEvasion", Cat::SkillMechanics, Vt::Number),
        computed("TotemEnergyShield", Cat::SkillMechanics, Vt::Number),
        computed("TotemDurationMod", Cat::SkillMechanics, Vt::Number),
        computed("TotemFireResist", Cat::SkillMechanics, Vt::Percent),
        computed("TotemColdResist", Cat::SkillMechanics, Vt::Percent),
        computed("TotemLightningResist", Cat::SkillMechanics, Vt::Percent),
        computed("TotemChaosResist", Cat::SkillMechanics, Vt::Percent),
        computed("TotemFireResistTotal", Cat::SkillMechanics, Vt::Percent),
        computed("TotemColdResistTotal", Cat::SkillMechanics, Vt::Percent),
        computed(
            "TotemLightningResistTotal",
            Cat::SkillMechanics,
            Vt::Percent,
        ),
        computed("TotemChaosResistTotal", Cat::SkillMechanics, Vt::Percent),
        computed("MissingTotemFireResist", Cat::SkillMechanics, Vt::Percent)
            .with_higher_is_better(Some(false)),
        computed("MissingTotemColdResist", Cat::SkillMechanics, Vt::Percent)
            .with_higher_is_better(Some(false)),
        computed(
            "MissingTotemLightningResist",
            Cat::SkillMechanics,
            Vt::Percent,
        )
        .with_higher_is_better(Some(false)),
        computed("MissingTotemChaosResist", Cat::SkillMechanics, Vt::Percent)
            .with_higher_is_better(Some(false)),
        computed("TrapThrowingTime", Cat::SkillMechanics, Vt::TimeSeconds)
            .with_higher_is_better(Some(false)),
        computed("TrapThrowCount", Cat::SkillMechanics, Vt::Number),
        computed("MineLayingTime", Cat::SkillMechanics, Vt::TimeSeconds)
            .with_higher_is_better(Some(false)),
        computed("MineThrowCount", Cat::SkillMechanics, Vt::Number),
        computed("WarcryCastTime", Cat::SkillMechanics, Vt::TimeSeconds)
            .with_higher_is_better(Some(false)),
        computed("ChannelTime", Cat::SkillMechanics, Vt::TimeSeconds)
            .with_higher_is_better(Some(false)),
        computed("ChannelTimeToTrigger", Cat::SkillMechanics, Vt::TimeSeconds)
            .with_higher_is_better(Some(false)),
        computed("ArchonDuration", Cat::SkillMechanics, Vt::TimeSeconds),
        computed("ArchonRecoveryPeriod", Cat::SkillMechanics, Vt::TimeSeconds),
        // Offence
        computed("TotalDPS", Cat::Offence, Vt::Number),
        computed("TotalHitAvg", Cat::HitDamage, Vt::Number),
        computed("FullDPS", Cat::Offence, Vt::Number),
        computed("FullDotDPS", Cat::DotDamage, Vt::Number),
        computed("CombinedDPS", Cat::Offence, Vt::Number),
        computed("Accuracy", Cat::Offence, Vt::Number),
        computed("HitChance", Cat::Offence, Vt::Percent),
        computed("ActionRate", Cat::SkillMechanics, Vt::Number),
        computed("EffectiveActionRate", Cat::SkillMechanics, Vt::Number),
        computed("CritChance", Cat::Offence, Vt::Percent),
        computed("CritMultiplier", Cat::Offence, Vt::Number),
        // DoT / Ailment
        computed("TotalDotDPS", Cat::DotDamage, Vt::Number),
        computed("BleedDPS", Cat::DotDamage, Vt::Number),
        computed("IgniteDPS", Cat::DotDamage, Vt::Number),
        computed("PoisonDPS", Cat::DotDamage, Vt::Number),
        computed("ShockEffect", Cat::Ailment, Vt::Number),
        // Resource
        computed("Life", Cat::Resource, Vt::Number),
        computed("Mana", Cat::Resource, Vt::Number),
        computed("EnergyShield", Cat::Resource, Vt::Number),
        computed("LifeReserved", Cat::Resource, Vt::Number).with_higher_is_better(Some(false)),
        computed("LifeUnreserved", Cat::Resource, Vt::Number),
        computed("ManaReserved", Cat::Resource, Vt::Number).with_higher_is_better(Some(false)),
        computed("ManaUnreserved", Cat::Resource, Vt::Number),
        // Recovery
        computed("LifeRegenRecovery", Cat::Recovery, Vt::Number),
        computed("ManaRegenRecovery", Cat::Recovery, Vt::Number),
        computed("EnergyShieldRegenRecovery", Cat::Recovery, Vt::Number),
        computed("WardRegenRecovery", Cat::Recovery, Vt::Number),
        computed("RageRegenRecovery", Cat::Recovery, Vt::Number),
        computed("NetLifeRegen", Cat::Recovery, Vt::Number),
        computed("NetManaRegen", Cat::Recovery, Vt::Number),
        computed("NetEnergyShieldRegen", Cat::Recovery, Vt::Number),
        computed("TotalNetRegen", Cat::Recovery, Vt::Number),
        computed("TotalBuildDegen", Cat::Recovery, Vt::Number).with_higher_is_better(Some(false)),
        computed("LifeLeechGainRate", Cat::Recovery, Vt::Number),
        computed("ManaLeechGainRate", Cat::Recovery, Vt::Number),
        computed("EnergyShieldLeechGainRate", Cat::Recovery, Vt::Number),
        computed("LifeLeechGainPerHit", Cat::Recovery, Vt::Number),
        computed("ManaLeechGainPerHit", Cat::Recovery, Vt::Number),
        computed("EnergyShieldLeechGainPerHit", Cat::Recovery, Vt::Number),
        computed("LifeRegen", Cat::Recovery, Vt::Number),
        computed("ManaRegen", Cat::Recovery, Vt::Number),
        computed("EnergyShieldRegen", Cat::Recovery, Vt::Number),
        // Defence / Mitigation
        computed("Armour", Cat::Defence, Vt::Number),
        computed("Evasion", Cat::Defence, Vt::Number),
        computed("FireResist", Cat::Resistance, Vt::Percent),
        computed("ColdResist", Cat::Resistance, Vt::Percent),
        computed("LightningResist", Cat::Resistance, Vt::Percent),
        computed("ChaosResist", Cat::Resistance, Vt::Percent),
        computed("FireResistMax", Cat::Resistance, Vt::Percent),
        computed("ColdResistMax", Cat::Resistance, Vt::Percent),
        computed("LightningResistMax", Cat::Resistance, Vt::Percent),
        computed("ChaosResistMax", Cat::Resistance, Vt::Percent),
        computed("BlockChance", Cat::Avoidance, Vt::Percent),
        computed("SpellBlockChance", Cat::Avoidance, Vt::Percent),
        // EHP / max hit
        computed("TotalEHP", Cat::Mitigation, Vt::Number),
        computed("PhysicalMaxHit", Cat::Mitigation, Vt::Number),
        computed("FireMaxHit", Cat::Mitigation, Vt::Number),
        computed("ColdMaxHit", Cat::Mitigation, Vt::Number),
        computed("LightningMaxHit", Cat::Mitigation, Vt::Number),
        computed("ChaosMaxHit", Cat::Mitigation, Vt::Number),
        // ES Recharge (Wave 2)
        computed("EsRechargeRate", Cat::Recovery, Vt::Number),
        computed("EsRechargeDelay", Cat::Recovery, Vt::TimeSeconds)
            .with_higher_is_better(Some(false)),
        computed("EsRechargePerSecond", Cat::Recovery, Vt::Number),
        computed("LifeRecharge", Cat::Recovery, Vt::Number),
        // Avoidance (Wave 2)
        computed("AvoidAllDamageFromHits", Cat::Avoidance, Vt::Percent),
        computed("AvoidProjectileDamage", Cat::Avoidance, Vt::Percent),
        computed("AvoidStun", Cat::Avoidance, Vt::Percent),
        computed("AvoidIgnite", Cat::Avoidance, Vt::Percent),
        computed("AvoidShock", Cat::Avoidance, Vt::Percent),
        computed("AvoidElectrocute", Cat::Avoidance, Vt::Percent),
        computed("AvoidChill", Cat::Avoidance, Vt::Percent),
        computed("AvoidFreeze", Cat::Avoidance, Vt::Percent),
        computed("AvoidPoison", Cat::Avoidance, Vt::Percent),
        computed("AvoidBleeding", Cat::Avoidance, Vt::Percent),
        // Taken multipliers (Wave 2)
        computed("TakenMultiPhysical", Cat::Mitigation, Vt::Number)
            .with_higher_is_better(Some(false)),
        computed("TakenMultiFire", Cat::Mitigation, Vt::Number).with_higher_is_better(Some(false)),
        computed("TakenMultiCold", Cat::Mitigation, Vt::Number).with_higher_is_better(Some(false)),
        computed("TakenMultiLightning", Cat::Mitigation, Vt::Number)
            .with_higher_is_better(Some(false)),
        computed("TakenMultiChaos", Cat::Mitigation, Vt::Number).with_higher_is_better(Some(false)),
        computed("CritExtraDamageReduction", Cat::Mitigation, Vt::Percent),
        computed("EnemyCritEffect", Cat::Mitigation, Vt::Number).with_higher_is_better(Some(false)),
        computed("EnemyCritChance", Cat::Mitigation, Vt::Percent)
            .with_higher_is_better(Some(false)),
        computed("SecondMinimalMaximumHitTaken", Cat::Mitigation, Vt::Number),
        // Charges (Wave 2 / Lane A)
        computed("ChargePowerCurrent", Cat::Utility, Vt::Number),
        computed("ChargePowerMaximum", Cat::Utility, Vt::Number),
        computed("ChargeFrenzyCurrent", Cat::Utility, Vt::Number),
        computed("ChargeFrenzyMaximum", Cat::Utility, Vt::Number),
        computed("ChargeEnduranceCurrent", Cat::Utility, Vt::Number),
        computed("ChargeEnduranceMaximum", Cat::Utility, Vt::Number),
        computed("PowerChargesDuration", Cat::Utility, Vt::TimeSeconds),
        computed("FrenzyChargesDuration", Cat::Utility, Vt::TimeSeconds),
        computed("EnduranceChargesDuration", Cat::Utility, Vt::TimeSeconds),
        // Leech / Recoup (Wave 2 / Lane A)
        computed("LifeLeechRate", Cat::Recovery, Vt::Number),
        computed("ManaLeechRate", Cat::Recovery, Vt::Number),
        computed("EsLeechRate", Cat::Recovery, Vt::Number),
        computed("MaxLifeLeechRate", Cat::Recovery, Vt::Number),
        computed("MaxManaLeechRate", Cat::Recovery, Vt::Number),
        computed("MaxEnergyShieldLeechRate", Cat::Recovery, Vt::Number),
        computed("MaxLifeLeechRatePercent", Cat::Recovery, Vt::Percent),
        computed("LifeRecoupRate", Cat::Recovery, Vt::Number),
        computed("ManaRecoupRate", Cat::Recovery, Vt::Number),
        computed("EsRecoupRate", Cat::Recovery, Vt::Number),
        computed("AilmentThreshold", Cat::Defence, Vt::Number),
        computed("LifeOnKill", Cat::Recovery, Vt::Number),
        computed("ManaOnKill", Cat::Recovery, Vt::Number),
        computed("EnergyShieldOnKill", Cat::Recovery, Vt::Number),
        computed("HeavyStunBuildupAvg", Cat::Ailment, Vt::Percent),
        computed("PinBuildupAvg", Cat::Ailment, Vt::Percent),
        DisplayStatDefinition::computed("PinBuildupRequired", Cat::Ailment, Vt::Percent)
            .with_higher_is_better(Some(false)),
        DisplayStatDefinition::computed("PinDuration", Cat::Ailment, Vt::TimeSeconds),
        computed("DazeChance", Cat::Ailment, Vt::Percent),
        computed("FullyBrokenArmourEffect", Cat::Ailment, Vt::Percent),
        computed("SunderArmourChance", Cat::Ailment, Vt::Percent),
        computed("CorruptedBloodPerHit", Cat::Ailment, Vt::Number),
        // On-hit effect views (`calc::effect_views`): reported only; the
        // configured enemy state still decides each effect.
        computed("ArmourBreakPerHit", Cat::Ailment, Vt::Number),
        computed("MaximumImpales", Cat::Ailment, Vt::Number),
        computed("ImpaleDamagePerStack", Cat::Ailment, Vt::Number),
        computed(
            "SpectralImpaleExplosionDamagePerStack",
            Cat::Ailment,
            Vt::Number,
        ),
        computed(
            "NeurotoxinBuildupPerSpectralImpale",
            Cat::Ailment,
            Vt::Percent,
        ),
        computed(
            "ElectrifiedImpaleExplosionDamagePerStack",
            Cat::Ailment,
            Vt::Number,
        ),
        computed("ImpalesExtractedPerHit", Cat::Ailment, Vt::Number),
        computed("HitsToFullyBreakArmour", Cat::Ailment, Vt::Number)
            .with_higher_is_better(Some(false)),
        computed("TimeToFullyBreakArmour", Cat::Ailment, Vt::TimeSeconds)
            .with_higher_is_better(Some(false)),
        computed("DazeUptime", Cat::Ailment, Vt::Percent),
        computed("MaimUptime", Cat::Ailment, Vt::Percent),
        computed("BlindUptime", Cat::Ailment, Vt::Percent),
        computed("CoveredInAshUptime", Cat::Ailment, Vt::Percent),
        computed("SelfBlindChanceOnHit", Cat::Ailment, Vt::Percent).with_higher_is_better(None),
        computed("SelfIgniteChanceOnHit", Cat::Ailment, Vt::Percent).with_higher_is_better(None),
        computed("MaximumFireInfusions", Cat::SkillMechanics, Vt::Number),
        computed("MaximumColdInfusions", Cat::SkillMechanics, Vt::Number),
        computed("MaximumLightningInfusions", Cat::SkillMechanics, Vt::Number),
        computed(
            "ElementalInfusionDuration",
            Cat::SkillMechanics,
            Vt::TimeSeconds,
        ),
        computed("SurroundedRadiusMetres", Cat::Defence, Vt::Number),
        computed("CurseActivationDelay", Cat::SkillMechanics, Vt::TimeSeconds)
            .with_higher_is_better(Some(false)),
        computed("RemnantsPerUse", Cat::SkillMechanics, Vt::Number),
        // Ailment extensions (Wave 2 / Lane B)
        computed("ChillEffect", Cat::Ailment, Vt::Percent),
        computed("ChillEffectMod", Cat::Ailment, Vt::Number),
        computed("ChillDuration", Cat::Ailment, Vt::TimeSeconds),
        computed("ShockDuration", Cat::Ailment, Vt::TimeSeconds),
        computed("FreezeDuration", Cat::Ailment, Vt::TimeSeconds),
        computed("OpeningBlowFreezeChance", Cat::Ailment, Vt::Percent),
        computed("ElectrocuteDuration", Cat::Ailment, Vt::TimeSeconds),
        computed("FreezeBuildupAvg", Cat::Ailment, Vt::Percent),
        computed("FreezeBuildupPct", Cat::Ailment, Vt::Percent),
        computed("ElectrocuteBuildupPct", Cat::Ailment, Vt::Percent),
        computed("BleedStackedDPS", Cat::DotDamage, Vt::Number),
        computed("BleedActiveStacks", Cat::DotDamage, Vt::Number),
        computed("PoisonStackedDPS", Cat::DotDamage, Vt::Number),
        computed("PoisonActiveStacks", Cat::DotDamage, Vt::Number),
        // Skill mechanics (Wave 2 / Lane C)
        computed("AoeRadius", Cat::SkillMechanics, Vt::Number),
        computed("AoeAreaMod", Cat::SkillMechanics, Vt::Number),
        computed("ProjectileCount", Cat::SkillMechanics, Vt::Number),
        computed("WarcryLifeRecovery", Cat::Recovery, Vt::Number),
        computed("RageOnLifeFlaskExpiry", Cat::Resource, Vt::Number),
        computed("ArmourGrantedToAllies", Cat::Defence, Vt::Number),
        computed("WarcryManaRecovery", Cat::Recovery, Vt::Number),
        computed("BannerLifeRecovery", Cat::Recovery, Vt::Number),
        computed("BannerManaRecovery", Cat::Recovery, Vt::Number),
        computed("BannerRemovesDamagingAilments", Cat::Recovery, Vt::Bool),
        computed("FinalStrikesInSuccession", Cat::SkillMechanics, Vt::Number),
        computed("GuardOnBlockPercent", Cat::Defence, Vt::Percent),
        computed("GuardOnSavageHit", Cat::Defence, Vt::Number),
        computed("DodgeRollLifeSacrifice", Cat::Defence, Vt::Number),
        computed("DodgeRollGuardFromLife", Cat::Defence, Vt::Number),
        computed("DodgeRollGuardFromMissingES", Cat::Defence, Vt::Number),
        computed("GuardOnBlockDuration", Cat::Defence, Vt::TimeSeconds),
        computed("DeflectedHitLightStunImmunity", Cat::Defence, Vt::Bool),
        computed("DeflectedHitBleedingImmunity", Cat::Defence, Vt::Bool),
        computed("DeflectedHitMaimImmunity", Cat::Defence, Vt::Bool),
        computed("SpellCastEnergyShieldSacrifice", Cat::Defence, Vt::Number)
            .with_higher_is_better(Some(false)),
        computed(
            "EnergyShieldSacrificeDoesNotInterruptRecharge",
            Cat::Defence,
            Vt::Bool,
        ),
        computed(
            "EnemyStealthDetectionRangeModifier",
            Cat::Avoidance,
            Vt::Percent,
        )
        .with_higher_is_better(Some(false)),
        computed("DelayedEnemyHitDamagePercent", Cat::Defence, Vt::Percent)
            .with_higher_is_better(Some(false)),
        computed("DelayedEnemyHitDamageDelay", Cat::Defence, Vt::TimeSeconds)
            .with_higher_is_better(None),
        computed("PresenceDeathLifeRecovery", Cat::Recovery, Vt::Number),
        computed("PresenceDeathManaRecovery", Cat::Recovery, Vt::Number),
        computed("MinionRevivalLifeRecovery", Cat::Recovery, Vt::Number),
        computed("CompanionRevivalLifeRecovery", Cat::Recovery, Vt::Number),
        computed("LowLifeTriggerLifeRecovery", Cat::Recovery, Vt::Number),
        computed("ComboExpendedLifeRecovery", Cat::Recovery, Vt::Number),
        computed("DeflectEvasionLifeRecovery", Cat::Recovery, Vt::Number),
        computed("BannerLinger", Cat::SkillMechanics, Vt::TimeSeconds),
        computed("BannerExpiryGlory", Cat::SkillMechanics, Vt::Number),
        computed("ValourPerGloryUse", Cat::SkillMechanics, Vt::Number),
        computed("GloryPerTwoSeconds", Cat::SkillMechanics, Vt::Number),
        computed("GloryPerWarcry", Cat::SkillMechanics, Vt::Number),
        computed(
            "GloryPerSecondAfterLifeFlask",
            Cat::SkillMechanics,
            Vt::Number,
        ),
        computed("GloryPerBoostedSkill", Cat::SkillMechanics, Vt::Number),
        computed("GloryPerKill", Cat::SkillMechanics, Vt::Number),
        computed(
            "GloryPerRareOrUniqueInterval",
            Cat::SkillMechanics,
            Vt::Number,
        ),
        computed(
            "ValourPerRareOrUniqueInterval",
            Cat::SkillMechanics,
            Vt::Number,
        ),
        computed("GloryGenerationModifier", Cat::SkillMechanics, Vt::Percent),
        computed("BoostedIntimidateChance", Cat::Ailment, Vt::Percent),
        computed("BoostedIntimidateMagnitude", Cat::Ailment, Vt::Percent),
        computed("AttackAggravateChance", Cat::Ailment, Vt::Percent),
        computed("ChargePreservationChance", Cat::SkillMechanics, Vt::Percent),
        computed(
            "InfusionPreservationChance",
            Cat::SkillMechanics,
            Vt::Percent,
        ),
        computed("ExtraRandomChargeChance", Cat::SkillMechanics, Vt::Percent),
        computed("ExtraSpellRepeatChance", Cat::SkillMechanics, Vt::Percent),
        computed(
            "CascadableSpellEchoChance",
            Cat::SkillMechanics,
            Vt::Percent,
        ),
        computed("RearmChance", Cat::SkillMechanics, Vt::Percent),
        computed(
            "ReadyStanceSwordEchoChance",
            Cat::SkillMechanics,
            Vt::Percent,
        ),
        computed(
            "FirstStealthTrapRearmChance",
            Cat::SkillMechanics,
            Vt::Percent,
        ),
        computed(
            "SecondStealthTrapRearmChance",
            Cat::SkillMechanics,
            Vt::Percent,
        ),
        computed(
            "ThirdStealthTrapRearmChance",
            Cat::SkillMechanics,
            Vt::Percent,
        ),
        computed(
            "AdditionalHazardFreezeUses",
            Cat::SkillMechanics,
            Vt::Number,
        ),
        computed(
            "AdditionalHazardElectrocuteUses",
            Cat::SkillMechanics,
            Vt::Number,
        ),
        computed("HasShrineEffect", Cat::Misc, Vt::Bool),
        computed(
            "EnduranceChargeConsumeLifeRecovery",
            Cat::Recovery,
            Vt::Number,
        ),
        computed("PowerChargeConsumeManaRecovery", Cat::Recovery, Vt::Number),
        computed("AvoidDeathFromHitsChance", Cat::Avoidance, Vt::Percent),
        computed(
            "CrossbowNotConsumeAmmoChance",
            Cat::SkillMechanics,
            Vt::Percent,
        ),
        computed(
            "WarcryExplodeCorpsePercent",
            Cat::SkillMechanics,
            Vt::Percent,
        ),
        computed("CritKillExplodeLifePercent", Cat::Offence, Vt::Percent),
        computed("IntimidateOnHitChance", Cat::Ailment, Vt::Percent),
        computed("IntimidateOnHitMagnitude", Cat::Ailment, Vt::Percent),
        computed("BlockCorruptedBloodDPS", Cat::DotDamage, Vt::Number),
        computed(
            "BlockCorruptedBloodDuration",
            Cat::DotDamage,
            Vt::TimeSeconds,
        ),
        computed("LifeLeechCanOverflow", Cat::Recovery, Vt::Bool),
        computed("PeriodicRegenBurstLifeRecovery", Cat::Recovery, Vt::Number),
        computed("PeriodicRegenBurstInterval", Cat::Recovery, Vt::TimeSeconds)
            .with_higher_is_better(None),
        computed("SprintHitHeavyStunBuildup", Cat::Defence, Vt::Percent)
            .with_higher_is_better(Some(false)),
        computed("ArmourBreakDuration", Cat::Ailment, Vt::TimeSeconds),
        computed("ArmourBreakTaken", Cat::Defence, Vt::Number).with_higher_is_better(Some(false)),
        computed("ArmourBreakMaimActive", Cat::Ailment, Vt::Bool),
        computed("EnemyLifeRegenerationBlocked", Cat::Ailment, Vt::Bool),
        computed("EnemyLifeRegeneration", Cat::Ailment, Vt::Number)
            .with_higher_is_better(Some(false)),
        computed("EnemyEnergyShieldRechargeBlocked", Cat::Ailment, Vt::Bool),
        computed("WitheredStacksEffective", Cat::Ailment, Vt::Number),
        computed("WitheredStacksPersist", Cat::Ailment, Vt::Bool),
        computed("AbyssalWastingActive", Cat::Ailment, Vt::Bool),
        computed("AbyssalWastingPersists", Cat::Ailment, Vt::Bool),
        computed("MeleeSplashTargets", Cat::SkillMechanics, Vt::Number),
        computed("MeleeSplashSecondaryDPS", Cat::Offence, Vt::Number),
        computed("IgniteSpreadDelay", Cat::Ailment, Vt::TimeSeconds)
            .with_higher_is_better(Some(false)),
        computed("IgniteSpreadTargets", Cat::Ailment, Vt::Number),
        computed("IgniteSpreadTotalDamage", Cat::DotDamage, Vt::Number),
        computed("CurseSpreadTargets", Cat::SkillMechanics, Vt::Number),
        computed("CurseSpreadApplications", Cat::SkillMechanics, Vt::Number),
        computed("CrushingBlowPrimedThreshold", Cat::Ailment, Vt::Percent)
            .with_higher_is_better(Some(false)),
        computed("CrushingBlowHeavyStuns", Cat::Ailment, Vt::Bool),
        computed("TotemCannotDie", Cat::Defence, Vt::Bool),
        computed("BloodLossKillingBlowLifeLeech", Cat::Recovery, Vt::Number),
        computed(
            "BloodLossKillingBlowLifeLeechRate",
            Cat::Recovery,
            Vt::Number,
        ),
        computed("CompanionReviveTime", Cat::SkillMechanics, Vt::TimeSeconds)
            .with_higher_is_better(Some(false)),
        computed(
            "MinionRevivalSpeedModifier",
            Cat::SkillMechanics,
            Vt::Percent,
        ),
        computed(
            "PurifyOnKillingBlowChance",
            Cat::SkillMechanics,
            Vt::Percent,
        ),
        computed("PurifyExplosionBaseDamage", Cat::Offence, Vt::Number),
        computed("OverkillNearbyDamage", Cat::Offence, Vt::Number),
        computed("DecayTransferredOnKill", Cat::SkillMechanics, Vt::Number),
        computed("OfferingLife", Cat::Resource, Vt::Number),
        computed("OfferingCannotBeDamaged", Cat::Defence, Vt::Bool),
        computed("HitThornsChance", Cat::Offence, Vt::Percent),
        computed("HitThornsAverageDamage", Cat::Offence, Vt::Number),
        computed("DecimatingStrikeActive", Cat::Offence, Vt::Bool),
        computed("AllySharedLifeLeechGainRate", Cat::Recovery, Vt::Number),
        computed("DoubleProjectileChance", Cat::SkillMechanics, Vt::Percent),
        computed("AftershockChance", Cat::SkillMechanics, Vt::Percent),
        computed("AftershockHits", Cat::SkillMechanics, Vt::Number),
        computed("AftershockAreaMod", Cat::SkillMechanics, Vt::Number),
        computed("AftershockRadiusMetres", Cat::SkillMechanics, Vt::Number),
        computed("AdditionalFissureChance", Cat::SkillMechanics, Vt::Percent),
        computed(
            "AdditionalFissureBranchChance",
            Cat::SkillMechanics,
            Vt::Percent,
        ),
        computed("Cooldown", Cat::SkillMechanics, Vt::TimeSeconds)
            .with_higher_is_better(Some(false)),
        computed("CooldownStoredUses", Cat::SkillMechanics, Vt::Number),
        computed(
            "GrenadesPerSecondFromCooldown",
            Cat::SkillMechanics,
            Vt::Number,
        ),
        computed("ManaCost", Cat::Cost, Vt::Number).with_higher_is_better(Some(false)),
        computed("LifeCost", Cat::Cost, Vt::Number).with_higher_is_better(Some(false)),
        computed("SpiritReserved", Cat::Cost, Vt::Number).with_higher_is_better(Some(false)),
        // Trigger (Wave 2 / Lane 4)
        computed("TriggerRateCap", Cat::SkillMechanics, Vt::Number),
        computed("SkillTriggerRate", Cat::SkillMechanics, Vt::Number),
        // --- Defence extensions (entered the catalog in W0.2 → flipped to
        //     Computed in F-3; golden compares against the matching key in
        //     meta.json::player_stats) ---
        // The Spirit pool (Track D wiring).
        computed("Spirit", Cat::Resource, Vt::Number),
        computed("SpiritUnreserved", Cat::Resource, Vt::Number),
        // The Block family (Track D; CalcDefence.lua:961-1058).
        computed("BlockChanceMax", Cat::Avoidance, Vt::Percent),
        computed("SpellBlockChanceMax", Cat::Avoidance, Vt::Percent),
        computed("EffectiveBlockChance", Cat::Avoidance, Vt::Percent),
        computed("EffectiveSpellBlockChance", Cat::Avoidance, Vt::Percent),
        // The percentage of incoming hit damage prevented by a block.
        computed("BlockEffect", Cat::Mitigation, Vt::Percent),
        computed("BlockRecovery", Cat::Defence, Vt::Percent),
        // Deflection (Track D; CalcDefence.lua:48-54, :1487-1506).
        computed("DeflectionRating", Cat::Avoidance, Vt::Number),
        computed("DeflectChance", Cat::Avoidance, Vt::Percent),
        computed("DeflectEffect", Cat::Avoidance, Vt::Percent),
        // The four Evade subtypes + the combined figure (Track E; CalcDefence.lua:1396-1466).
        computed("EvadeChance", Cat::Avoidance, Vt::Percent),
        computed("MeleeEvadeChance", Cat::Avoidance, Vt::Percent),
        computed("ProjectileEvadeChance", Cat::Avoidance, Vt::Percent),
        computed("SpellEvadeChance", Cat::Avoidance, Vt::Percent),
        computed("SpellProjectileEvadeChance", Cat::Avoidance, Vt::Percent),
        // The Stun system (Track E; CalcDefence.lua:2525-2643).
        computed("StunThreshold", Cat::Defence, Vt::Number),
        computed("SelfStunChance", Cat::Defence, Vt::Percent).with_higher_is_better(Some(false)),
        computed("StunDuration", Cat::Defence, Vt::TimeSeconds).with_higher_is_better(Some(false)),
        // The Ward pool (Track D; CalcDefence.lua:1144-1273).
        computed("Ward", Cat::Resource, Vt::Number),
        computed("MaximumNightguard", Cat::Resource, Vt::Number),
        computed(
            "BaseEnergyShieldRecoveryPerBlock",
            Cat::Recovery,
            Vt::Number,
        ),
        computed("ManaCostSelfDamage", Cat::Cost, Vt::Number).with_higher_is_better(Some(false)),
        computed(
            "NightguardReservationDuration",
            Cat::Resource,
            Vt::TimeSeconds,
        )
        .with_higher_is_better(Some(false)),
        computed("WardRegen", Cat::Recovery, Vt::Number),
        // Pool-value semantics (Track F; the pool snapshot values consumed by the EHP loop).
        computed("LifeRecoverable", Cat::Resource, Vt::Number),
        computed("EnergyShieldRecoveryCap", Cat::Resource, Vt::Number),
        computed("PhysicalDamageReduction", Cat::Mitigation, Vt::Percent),
        // The new EHP semantics (Track F; CalcDefence.lua:2979-3153, :3246-3247, :3322).
        computed("NumberOfDamagingHits", Cat::Mitigation, Vt::Number),
        computed("NumberOfMitigatedHits", Cat::Mitigation, Vt::Number),
        // Retained EHP hit terms; totals and ratios are views of the same snapshot.
        computed("PhysicalEnemyDamage", Cat::Mitigation, Vt::Number),
        computed("FireEnemyDamage", Cat::Mitigation, Vt::Number),
        computed("ColdEnemyDamage", Cat::Mitigation, Vt::Number),
        computed("LightningEnemyDamage", Cat::Mitigation, Vt::Number),
        computed("ChaosEnemyDamage", Cat::Mitigation, Vt::Number),
        computed("PhysicalTakenDamage", Cat::Mitigation, Vt::Number)
            .with_higher_is_better(Some(false)),
        computed("FireTakenDamage", Cat::Mitigation, Vt::Number).with_higher_is_better(Some(false)),
        computed("ColdTakenDamage", Cat::Mitigation, Vt::Number).with_higher_is_better(Some(false)),
        computed("LightningTakenDamage", Cat::Mitigation, Vt::Number)
            .with_higher_is_better(Some(false)),
        computed("ChaosTakenDamage", Cat::Mitigation, Vt::Number)
            .with_higher_is_better(Some(false)),
        computed("PhysicalTakenHit", Cat::Mitigation, Vt::Number)
            .with_higher_is_better(Some(false)),
        computed("FireTakenHit", Cat::Mitigation, Vt::Number).with_higher_is_better(Some(false)),
        computed("ColdTakenHit", Cat::Mitigation, Vt::Number).with_higher_is_better(Some(false)),
        computed("LightningTakenHit", Cat::Mitigation, Vt::Number)
            .with_higher_is_better(Some(false)),
        computed("ChaosTakenHit", Cat::Mitigation, Vt::Number).with_higher_is_better(Some(false)),
        computed("PhysicalTakenHitMult", Cat::Mitigation, Vt::Number)
            .with_higher_is_better(Some(false)),
        computed("FireTakenHitMult", Cat::Mitigation, Vt::Number)
            .with_higher_is_better(Some(false)),
        computed("ColdTakenHitMult", Cat::Mitigation, Vt::Number)
            .with_higher_is_better(Some(false)),
        computed("LightningTakenHitMult", Cat::Mitigation, Vt::Number)
            .with_higher_is_better(Some(false)),
        computed("ChaosTakenHitMult", Cat::Mitigation, Vt::Number)
            .with_higher_is_better(Some(false)),
        computed("PhysicalEnergyShieldBypass", Cat::Mitigation, Vt::Percent),
        computed("FireEnergyShieldBypass", Cat::Mitigation, Vt::Percent),
        computed("ColdEnergyShieldBypass", Cat::Mitigation, Vt::Percent),
        computed("LightningEnergyShieldBypass", Cat::Mitigation, Vt::Percent),
        computed("ChaosEnergyShieldBypass", Cat::Mitigation, Vt::Percent),
        computed("FireDamageReduction", Cat::Mitigation, Vt::Percent),
        computed("ColdDamageReduction", Cat::Mitigation, Vt::Percent),
        computed("LightningDamageReduction", Cat::Mitigation, Vt::Percent),
        computed("totalEnemyDamage", Cat::Mitigation, Vt::Number),
        computed("totalTakenDamage", Cat::Mitigation, Vt::Number)
            .with_higher_is_better(Some(false)),
        computed("totalTakenHit", Cat::Mitigation, Vt::Number).with_higher_is_better(Some(false)),
        computed("ConfiguredDamageChance", Cat::Mitigation, Vt::Percent),
        computed("ConfiguredNotHitChance", Cat::Mitigation, Vt::Percent),
        computed("DamageTakenOnBlock", Cat::Mitigation, Vt::Percent)
            .with_higher_is_better(Some(false)),
        // Further retained EHP terms: enemy assembly, the mitigation snapshot and hit pools.
        computed("PhysicalEnemyDamageMult", Cat::Mitigation, Vt::Number),
        computed("FireEnemyDamageMult", Cat::Mitigation, Vt::Number),
        computed("ColdEnemyDamageMult", Cat::Mitigation, Vt::Number),
        computed("LightningEnemyDamageMult", Cat::Mitigation, Vt::Number),
        computed("ChaosEnemyDamageMult", Cat::Mitigation, Vt::Number),
        computed("PhysicalEnemyPen", Cat::Mitigation, Vt::Percent),
        computed("FireEnemyPen", Cat::Mitigation, Vt::Percent),
        computed("ColdEnemyPen", Cat::Mitigation, Vt::Percent),
        computed("LightningEnemyPen", Cat::Mitigation, Vt::Percent),
        computed("ChaosEnemyPen", Cat::Mitigation, Vt::Percent),
        computed("PhysicalResistTakenHitMulti", Cat::Mitigation, Vt::Number)
            .with_higher_is_better(Some(false)),
        computed("FireResistTakenHitMulti", Cat::Mitigation, Vt::Number)
            .with_higher_is_better(Some(false)),
        computed("ColdResistTakenHitMulti", Cat::Mitigation, Vt::Number)
            .with_higher_is_better(Some(false)),
        computed("LightningResistTakenHitMulti", Cat::Mitigation, Vt::Number)
            .with_higher_is_better(Some(false)),
        computed("ChaosResistTakenHitMulti", Cat::Mitigation, Vt::Number)
            .with_higher_is_better(Some(false)),
        computed("PhysicalAttackTakenHitMult", Cat::Mitigation, Vt::Number)
            .with_higher_is_better(Some(false)),
        computed("FireAttackTakenHitMult", Cat::Mitigation, Vt::Number)
            .with_higher_is_better(Some(false)),
        computed("ColdAttackTakenHitMult", Cat::Mitigation, Vt::Number)
            .with_higher_is_better(Some(false)),
        computed("LightningAttackTakenHitMult", Cat::Mitigation, Vt::Number)
            .with_higher_is_better(Some(false)),
        computed("ChaosAttackTakenHitMult", Cat::Mitigation, Vt::Number)
            .with_higher_is_better(Some(false)),
        computed("PhysicalSpellTakenHitMult", Cat::Mitigation, Vt::Number)
            .with_higher_is_better(Some(false)),
        computed("FireSpellTakenHitMult", Cat::Mitigation, Vt::Number)
            .with_higher_is_better(Some(false)),
        computed("ColdSpellTakenHitMult", Cat::Mitigation, Vt::Number)
            .with_higher_is_better(Some(false)),
        computed("LightningSpellTakenHitMult", Cat::Mitigation, Vt::Number)
            .with_higher_is_better(Some(false)),
        computed("ChaosSpellTakenHitMult", Cat::Mitigation, Vt::Number)
            .with_higher_is_better(Some(false)),
        computed(
            "PhysicalAfterReductionTakenHitMulti",
            Cat::Mitigation,
            Vt::Number,
        )
        .with_higher_is_better(Some(false)),
        computed(
            "FireAfterReductionTakenHitMulti",
            Cat::Mitigation,
            Vt::Number,
        )
        .with_higher_is_better(Some(false)),
        computed(
            "ColdAfterReductionTakenHitMulti",
            Cat::Mitigation,
            Vt::Number,
        )
        .with_higher_is_better(Some(false)),
        computed(
            "LightningAfterReductionTakenHitMulti",
            Cat::Mitigation,
            Vt::Number,
        )
        .with_higher_is_better(Some(false)),
        computed(
            "ChaosAfterReductionTakenHitMulti",
            Cat::Mitigation,
            Vt::Number,
        )
        .with_higher_is_better(Some(false)),
        computed("PhysicalBaseTakenHitMult", Cat::Mitigation, Vt::Number)
            .with_higher_is_better(Some(false)),
        computed("FireBaseTakenHitMult", Cat::Mitigation, Vt::Number)
            .with_higher_is_better(Some(false)),
        computed("ColdBaseTakenHitMult", Cat::Mitigation, Vt::Number)
            .with_higher_is_better(Some(false)),
        computed("LightningBaseTakenHitMult", Cat::Mitigation, Vt::Number)
            .with_higher_is_better(Some(false)),
        computed("ChaosBaseTakenHitMult", Cat::Mitigation, Vt::Number)
            .with_higher_is_better(Some(false)),
        computed("PhysicalDamageReductionMax", Cat::Mitigation, Vt::Percent),
        computed("FireDamageReductionMax", Cat::Mitigation, Vt::Percent),
        computed("ColdDamageReductionMax", Cat::Mitigation, Vt::Percent),
        computed("LightningDamageReductionMax", Cat::Mitigation, Vt::Percent),
        computed("ChaosDamageReductionMax", Cat::Mitigation, Vt::Percent),
        computed("PhysicalManaEffectiveLife", Cat::Resource, Vt::Number),
        computed("FireManaEffectiveLife", Cat::Resource, Vt::Number),
        computed("ColdManaEffectiveLife", Cat::Resource, Vt::Number),
        computed("LightningManaEffectiveLife", Cat::Resource, Vt::Number),
        computed("ChaosManaEffectiveLife", Cat::Resource, Vt::Number),
        computed("PhysicalMoMHitPool", Cat::Resource, Vt::Number),
        computed("FireMoMHitPool", Cat::Resource, Vt::Number),
        computed("ColdMoMHitPool", Cat::Resource, Vt::Number),
        computed("LightningMoMHitPool", Cat::Resource, Vt::Number),
        computed("ChaosMoMHitPool", Cat::Resource, Vt::Number),
        computed("PhysicalTotalHitPool", Cat::Resource, Vt::Number),
        computed("FireTotalHitPool", Cat::Resource, Vt::Number),
        computed("ColdTotalHitPool", Cat::Resource, Vt::Number),
        computed("LightningTotalHitPool", Cat::Resource, Vt::Number),
        computed("ChaosTotalHitPool", Cat::Resource, Vt::Number),
        computed("DamageReductionMax", Cat::Mitigation, Vt::Percent),
        computed("LifeHitPool", Cat::Resource, Vt::Number),
        computed("FireResistTotal", Cat::Resistance, Vt::Percent),
        computed("ColdResistTotal", Cat::Resistance, Vt::Percent),
        computed("LightningResistTotal", Cat::Resistance, Vt::Percent),
        computed("ChaosResistTotal", Cat::Resistance, Vt::Percent),
        computed("FireResistOverTime", Cat::Resistance, Vt::Percent),
        computed("ColdResistOverTime", Cat::Resistance, Vt::Percent),
        computed("LightningResistOverTime", Cat::Resistance, Vt::Percent),
        computed("ChaosResistOverTime", Cat::Resistance, Vt::Percent),
        computed("PhysicalTakenDotMult", Cat::Mitigation, Vt::Number)
            .with_higher_is_better(Some(false)),
        computed("FireTakenDotMult", Cat::Mitigation, Vt::Number)
            .with_higher_is_better(Some(false)),
        computed("ColdTakenDotMult", Cat::Mitigation, Vt::Number)
            .with_higher_is_better(Some(false)),
        computed("LightningTakenDotMult", Cat::Mitigation, Vt::Number)
            .with_higher_is_better(Some(false)),
        computed("ChaosTakenDotMult", Cat::Mitigation, Vt::Number)
            .with_higher_is_better(Some(false)),
        computed("PhysicalTotalPool", Cat::Resource, Vt::Number),
        computed("FireTotalPool", Cat::Resource, Vt::Number),
        computed("ColdTotalPool", Cat::Resource, Vt::Number),
        computed("LightningTotalPool", Cat::Resource, Vt::Number),
        computed("ChaosTotalPool", Cat::Resource, Vt::Number),
        computed("PhysicalDotEHP", Cat::Mitigation, Vt::Number),
        computed("FireDotEHP", Cat::Mitigation, Vt::Number),
        computed("ColdDotEHP", Cat::Mitigation, Vt::Number),
        computed("LightningDotEHP", Cat::Mitigation, Vt::Number),
        computed("ChaosDotEHP", Cat::Mitigation, Vt::Number),
        computed("EHPSurvivalTime", Cat::Mitigation, Vt::TimeSeconds),
        // The old lowest-max-hit semantics are kept as a supplementary metric
        // (still comparable after F switches total_ehp's semantics).
        computed("TotalEHPLowestMaxHit", Cat::Mitigation, Vt::Number),
        // Additional sidebar views of the calculation's existing results.
        computed("Str", Cat::Requirement, Vt::Number),
        computed("Dex", Cat::Requirement, Vt::Number),
        computed("Int", Cat::Requirement, Vt::Number),
        computed("Rage", Cat::Resource, Vt::Number),
        computed("FireResistOverCap", Cat::Resistance, Vt::Percent),
        computed("ColdResistOverCap", Cat::Resistance, Vt::Percent),
        computed("LightningResistOverCap", Cat::Resistance, Vt::Percent),
        computed("ChaosResistOverCap", Cat::Resistance, Vt::Percent),
        computed("LifeUnreservedPercent", Cat::Resource, Vt::Percent),
        computed("ManaUnreservedPercent", Cat::Resource, Vt::Percent),
        computed("SpiritUnreservedPercent", Cat::Resource, Vt::Percent),
        computed("PreEffectiveCritChance", Cat::Offence, Vt::Percent),
        computed("PreEffectiveCritMultiplier", Cat::Offence, Vt::Number),
        computed("StoredUses", Cat::SkillMechanics, Vt::Number),
        computed("TotalDot", Cat::DotDamage, Vt::Number),
        computed("WithDotDPS", Cat::Offence, Vt::Number),
        computed("FiringRate", Cat::SkillMechanics, Vt::Number),
        computed("ReloadTime", Cat::SkillMechanics, Vt::TimeSeconds)
            .with_higher_is_better(Some(false)),
        computed("CullingDPS", Cat::Offence, Vt::Number),
        computed("CullMultiplier", Cat::Offence, Vt::Number),
        computed("EnemyAilmentThreshold", Cat::Offence, Vt::Number),
        computed("ReservationDpsMultiplier", Cat::Offence, Vt::Number),
        computed("ProjectileSpeedMod", Cat::SkillMechanics, Vt::Number),
    ];
    for id in pobr_calc::calc::beira_ground::STATS {
        catalog.push(DisplayStatDefinition::computed(
            *id,
            Cat::DotDamage,
            Vt::Number,
        ));
    }
    for id in pobr_calc::calc::combo::STATS {
        catalog.push(DisplayStatDefinition::computed(
            *id,
            Cat::SkillMechanics,
            Vt::Number,
        ));
    }
    for id in pobr_calc::calc::remnant_pickup::STATS {
        catalog.push(DisplayStatDefinition::computed(
            *id,
            Cat::Recovery,
            if id.ends_with("Percent") || id.ends_with("Chance") {
                Vt::Percent
            } else {
                Vt::Number
            },
        ));
    }
    for id in pobr_calc::calc::volatility_events::STATS {
        catalog.push(DisplayStatDefinition::computed(
            *id,
            Cat::SkillMechanics,
            if *id == "VolatilityRefreshChance" {
                Vt::Percent
            } else {
                Vt::Number
            },
        ));
    }
    for id in pobr_calc::calc::charge_generation::STATS {
        catalog.push(DisplayStatDefinition::computed(
            *id,
            Cat::Recovery,
            if *id == "DynamismChargeInterval" {
                Vt::TimeSeconds
            } else {
                Vt::Number
            },
        ));
    }
    for (id, _) in pobr_calc::calc::resource_generation::STATS {
        let value_type = if id.ends_with("Chance") {
            Vt::Percent
        } else if *id == "InherentRageLossDelay" {
            Vt::TimeSeconds
        } else {
            Vt::Number
        };
        let mut definition = computed(id, Cat::Resource, value_type);
        if *id == "InherentRageLossRate" {
            definition = definition.with_higher_is_better(Some(false));
        }
        catalog.push(definition);
    }
    for (id, _) in pobr_calc::calc::utility::GLOBAL_STATS {
        catalog.push(computed(
            id,
            Cat::Recovery,
            if *id == "FlaskEffect" {
                Vt::Percent
            } else {
                Vt::Number
            },
        ));
    }
    for (kind, count) in [
        ("Flask", 2),
        ("Charm", pobr_calc::calc::utility::CHARM_SLOTS.len()),
    ] {
        for slot in 1..=count {
            for field in pobr_calc::calc::utility::ITEM_STATS
                .iter()
                .chain(if kind == "Charm" {
                    pobr_calc::calc::utility::CHARM_STATS
                } else {
                    pobr_calc::calc::utility::FLASK_STATS
                })
            {
                if kind == "Charm"
                    && field.contains("Recovery")
                    && !pobr_calc::calc::utility::CHARM_STATS.contains(field)
                {
                    continue;
                }
                let id = format!("{kind}{slot}{field}");
                let vt = if matches!(
                    *field,
                    "Duration"
                        | "GuardDuration"
                        | "GuardOnUseDuration"
                        | "ConsecratedGroundDuration"
                        | "IgnitedGroundDuration"
                        | "IgnitedGroundIgniteDuration"
                ) {
                    Vt::TimeSeconds
                } else if matches!(
                    *field,
                    "LifeRecoveryCanOverflow" | "EffectNotRemovedAtFullLife"
                ) {
                    Vt::Bool
                } else {
                    Vt::Number
                };
                let category = if field.starts_with("IgnitedGround") {
                    Cat::DotDamage
                } else if *field == "BowAttackAddedPhysicalDamage" {
                    Cat::Offence
                } else {
                    Cat::Recovery
                };
                let definition = DisplayStatDefinition::computed(id.as_str(), category, vt);
                let definition = if matches!(
                    *field,
                    "ChargesUsed"
                        | "ManaRemovedOnUse"
                        | "LifeRemovedOnUse"
                        | "CompanionLifeFlaskChargesOnLowLife"
                        | "BowAttackLifeFlaskChargesConsumed"
                ) {
                    definition.with_higher_is_better(Some(false))
                } else if kind == "Flask" && *field == "Duration" {
                    // Faster recovery shortens this time; a longer duration can also sustain effects.
                    definition.with_higher_is_better(None)
                } else {
                    definition
                };
                catalog.push(definition);
            }
        }
    }
    catalog
}

/// Extracts the current value of every declared display field from an
/// `OutputTable`, in the same order as [`display_catalog`].
pub fn extract_display_values(output: &OutputTable) -> Vec<DisplayStatValue> {
    display_catalog_ref()
        .iter()
        .filter(|def| {
            output.full_dps.is_some() || !matches!(def.id.as_str(), "FullDPS" | "FullDotDPS")
        })
        .filter(|def| {
            output.grenade_recharge_rate.is_some()
                || def.id.as_str() != "GrenadesPerSecondFromCooldown"
        })
        .filter(|def| output.shade_life.is_some() || def.id.as_str() != "ShadeLife")
        .filter(|def| match def.id.as_str() {
            "MaximumNightguard" => output.maximum_nightguard.is_some(),
            "BaseEnergyShieldRecoveryPerBlock" => output.base_es_recovery_per_block.is_some(),
            "ManaCostSelfDamage" => output.mana_cost_self_damage.is_some(),
            "NightguardReservationDuration" => output.nightguard_reservation_duration.is_some(),
            _ => true,
        })
        .filter(|def| {
            let views = &output.limit_views;
            match def.id.as_str() {
                "TrapLimit" => views.trap_limit.is_some(),
                "OrbLimit" => views.orb_limit.is_some(),
                "AdditionalOrbLimit" => views.additional_orb_limit.is_some(),
                "ShadeLimit" => views.shade_limit.is_some(),
                "ShadeDuration" => views.shade_duration.is_some(),
                "DifferentCompanionAllowance" => views.different_companion_allowance.is_some(),
                "UniqueTamedBeastLimit" => views.unique_tamed_beast_limit.is_some(),
                _ => true,
            }
        })
        .filter(|def| {
            pobr_calc::calc::utility::item_stat(def.id.as_str()).is_none()
                || output.utility_stats.contains_key(def.id.as_str())
        })
        .map(|def| {
            let value = display_value(output, def.id.as_str());
            DisplayStatValue {
                id: def.id.clone(),
                value,
                category: def.category.clone(),
            }
        })
        .collect()
}

/// Reads one display field without allocating the full catalog. Units match
/// [`extract_display_values`], including fractional chance to percent conversion.
/// Unknown ids return 0.
pub fn display_value(output: &OutputTable, id: &str) -> f64 {
    if let Some(value) = output.combo_generation.value(id) {
        return value;
    }
    if let Some(value) = output.volatility_events.value(id) {
        return value;
    }
    if let Some(value) = output.charge_generation.value(id) {
        return value;
    }
    if let Some(value) = output.resource_generation.value(id) {
        return value;
    }
    if let Some(value) = output.utility_stats.get(id) {
        return *value;
    }
    if let Some(value) = super::hit_display::display_value(output, id) {
        return value;
    }
    if let Some(value) = super::ailment_display::display_value(output, id) {
        return value;
    }
    if let Some(value) = super::limit_display::display_value(output, id) {
        return value;
    }
    if let Some((i, view)) = pobr_calc::calc::totem::resist_stat(id) {
        return match view {
            "final" => output.totem_resist[i],
            "total" => output.totem_resist_total[i],
            _ => output.missing_totem_resist[i],
        };
    }
    match id {
        "TotemLife" => output.totem_life,
        "TotemLifeRegen" => output.totem_life_regen,
        "TotemArmour" => output.totem_armour,
        "ActiveTotemLimit" => output.active_totem_limit,
        "TotemEvasion" => output.totem_evasion,
        "TotemEnergyShield" => output.totem_energy_shield,
        "TotemDurationMod" => output.totem_duration_mod,
        "DecayDPS" => output.decay_dps,
        "DecayInflictedPerSecond" => output.decay_inflicted_per_second,
        "MirageBurningGroundDPS" => output.mirage_burning_ground_dps,

        "ReservationDPS" => output.reservation_dps,
        "NetWardRegen" => output.net_ward_regen,
        "MirageDPS" => output.mirage_dps,
        "BurningGroundDPS" => output.burning_ground_dps,

        "EffectiveMovementSpeedMod" => output.effective_movement_speed_mod,
        "EffectiveLootRarityMod" => output.effective_loot_rarity_mod,
        "CadiroArrowReturn" => output.cadiro_arrow_return,
        "CadiroArrowKillRarity" => output.cadiro_arrow_kill_rarity,
        "GemLevel" => output.gem_level,
        "MovementSpeedWhileUsingSkill" => output.movement_speed_while_using_skill,
        "PresenceRadiusMetres" => output.presence_radius_metres,
        "AuraEffectMod" => output.aura_effect_mod,
        "CurseEffectMod" => output.curse_effect_mod,
        "ActiveMinionLimit" => output.active_minion_limit,
        "ShadeLife" => output.shade_life.unwrap_or_default(),
        "TrapLimit" => output.limit_views.trap_limit.unwrap_or_default(),
        "OrbLimit" => output.limit_views.orb_limit.unwrap_or_default(),
        "AdditionalOrbLimit" => output.limit_views.additional_orb_limit.unwrap_or_default(),
        "ShadeLimit" => output.limit_views.shade_limit.unwrap_or_default(),
        "ShadeDuration" => output.limit_views.shade_duration.unwrap_or_default(),
        "DifferentCompanionAllowance" => output
            .limit_views
            .different_companion_allowance
            .unwrap_or_default(),
        "UniqueTamedBeastLimit" => output
            .limit_views
            .unique_tamed_beast_limit
            .unwrap_or_default(),
        "ExplodeChance" => output.explode_chance,
        "CombinedAvgToMonsterLife" => output.combined_avg_to_monster_life,
        "CritBifurcates" => output.crit_bifurcates,

        "TotalTotemPlacementTime" => output.total_totem_placement_time,
        "TrapThrowingTime" => output.trap_throwing_time,
        "TrapThrowCount" => output.trap_throw_count,
        "MineLayingTime" => output.mine_laying_time,
        "MineThrowCount" => output.mine_throw_count,
        "WarcryCastTime" => output.warcry_cast_time,
        "ChannelTime" => output.channel_time,
        "ChannelTimeToTrigger" => output.channel_time_to_trigger,
        "ArchonDuration" => output.archon_duration,
        "ArchonRecoveryPeriod" => output.archon_recovery_period,
        "ManaPercentCost" => output.mana_percent_cost,
        "ManaPercentPerSecondCost" => output.mana_percent_per_second_cost,
        "ManaPerSecondCost" => output.mana_per_second_cost,
        "LifePercentCost" => output.life_percent_cost,
        "LifePercentPerSecondCost" => output.life_percent_per_second_cost,
        "LifePerSecondCost" => output.life_per_second_cost,
        "ESCost" => output.es_cost,
        "ESPercentCost" => output.es_percent_cost,
        "ESPercentPerSecondCost" => output.es_percent_per_second_cost,
        "ESPerSecondCost" => output.es_per_second_cost,
        "WardCost" => output.ward_cost,
        "WardPercentCost" => output.ward_percent_cost,
        "WardPercentPerSecondCost" => output.ward_percent_per_second_cost,
        "WardPerSecondCost" => output.ward_per_second_cost,
        "RageCost" => output.rage_cost,
        "RagePerSecondCost" => output.rage_per_second_cost,
        "ReqStr" => output.req_str,
        "ReqDex" => output.req_dex,
        "ReqInt" => output.req_int,
        "PierceCount" => output.pierce_count,
        "ForkCount" => output.fork_count,
        "ChainMax" => output.chain_max,
        "SplitCount" => output.split_count,
        "BounceCount" => output.bounce_count,
        "TerrainChainChance" => output.terrain_chain_chance,
        "DetonationTime" => output.detonation_time,
        "MeleeStrikeRange" => output.melee_strike_range,
        "AreaOfEffectRadiusMetres" => output.aoe_radius / 10.0,
        "Duration" if output.curse_never_expires => f64::INFINITY,
        "Duration" => output.duration,
        "DurationSecondary" => output.duration_secondary,
        "AuraDuration" => output.aura_duration,
        "ReserveDuration" => output.reserve_duration,
        "AverageDamage" => output.average_damage,
        "AverageBurstDamage" => output.average_burst_damage,
        "AverageBurstHits" => output.average_burst_hits,
        "CombinedAvg" => output.combined_avg,
        "HitSpeed" => output.hit_speed,
        "IgniteDamage" => output.ignite_damage,
        "BleedDamage" => output.bleed_damage,
        "PoisonDamage" => output.poison_damage,
        "WithIgniteDPS" => output.with_ignite_dps,
        "WithBleedDPS" => output.with_bleed_dps,
        "WithPoisonDPS" => output.with_poison_dps,
        "MainHandAccuracy" => output
            .main_hand
            .as_ref()
            .map_or_default(|hand| hand.accuracy),
        "OffHandAccuracy" => output
            .off_hand
            .as_ref()
            .map_or_default(|hand| hand.accuracy),
        "AccuracyHitChance" => output.accuracy_hit_chance,
        "AccuracyHitChanceUncapped" => output.accuracy_hit_chance_uncapped,
        "QuantityMultiplier" => output.quantity_multiplier,
        "Str" => output.strength,
        "Dex" => output.dexterity,
        "Int" => output.intelligence,
        "Rage" => output.rage,
        "FireResistOverCap" => output.fire_resistance_over_cap,
        "ColdResistOverCap" => output.cold_resistance_over_cap,
        "LightningResistOverCap" => output.lightning_resistance_over_cap,
        "ChaosResistOverCap" => output.chaos_resistance_over_cap,
        "LifeUnreservedPercent" => unreserved_percent(output.life_unreserved, output.life),
        "ManaUnreservedPercent" => unreserved_percent(output.mana_unreserved, output.mana),
        "SpiritUnreservedPercent" => unreserved_percent(output.spirit_unreserved, output.spirit),
        "PreEffectiveCritChance" => output.pre_effective_crit_chance * 100.0,
        "PreEffectiveCritMultiplier" => output.pre_effective_crit_multiplier,
        "StoredUses" => f64::from(output.cooldown_stored_uses),
        "TotalDot" => output.skill_total_dot,
        "WithDotDPS" => output.with_dot_dps,
        "FiringRate" => output.firing_rate,
        "ReloadTime" => output.reload_time,
        "CullingDPS" => output.culling_dps,
        "CullMultiplier" => output.cull_multiplier,
        "EnemyAilmentThreshold" => output.enemy_ailment_threshold,
        "ReservationDpsMultiplier" => output.reservation_dps_multiplier,
        "ProjectileSpeedMod" => output.projectile_speed_mod,
        "TotalDPS" => output.dps,
        "TotalHitAvg" => output.total_hit_avg,
        // hit_chance / crit_chance are fractions (0..1) on the calc side, but
        // the display contract's Vt::Percent expects 0..100 (matching every
        // other Percent field), so we convert here at extraction time.
        "Accuracy" => output.accuracy,
        "HitChance" => output.hit_chance * 100.0,
        "ActionRate" => output.action_rate,
        "EffectiveActionRate" => output.effective_action_rate,
        "CritChance" => output.crit_chance * 100.0,
        "CritMultiplier" => output.crit_multiplier,
        "FullDPS" => output.full_dps.as_ref().map_or_default(|full| full.dps),
        "FullDotDPS" => output.full_dps.as_ref().map_or_default(|full| full.dot_dps),
        "CombinedDPS" => output.combined_dps,
        "TotalDotDPS" => output.total_dot_dps,
        "BleedDPS" => output.bleed_dps,
        "IgniteDPS" => output.ignite_dps,
        "PoisonDPS" => output.poison_dps,
        "ShockEffect" => output.shock_effect_mod,
        "Life" => output.life,
        "Mana" => output.mana,
        "EnergyShield" => output.energy_shield,
        "LifeReserved" => output.life_reserved,
        "LifeUnreserved" => output.life_unreserved,
        "ManaReserved" => output.mana_reserved,
        "ManaUnreserved" => output.mana_unreserved,
        "LifeRegenRecovery" => output.life_regen_recovery,
        "ManaRegenRecovery" => output.mana_regen_recovery,
        "EnergyShieldRegenRecovery" => output.energy_shield_regen_recovery,
        "WardRegenRecovery" => output.ward_regen_recovery,
        "RageRegenRecovery" => output.rage_regen_recovery,
        "NetLifeRegen" => output.net_life_regen,
        "NetManaRegen" => output.net_mana_regen,
        "NetEnergyShieldRegen" => output.net_energy_shield_regen,
        "TotalNetRegen" => output.total_net_regen,
        "TotalBuildDegen" => output.total_build_degen,
        "LifeLeechGainRate" => output.life_leech_gain_rate,
        "ManaLeechGainRate" => output.mana_leech_gain_rate,
        "EnergyShieldLeechGainRate" => output.energy_shield_leech_gain_rate,
        "LifeLeechGainPerHit" => output.life_leech_gain_per_hit,
        "ManaLeechGainPerHit" => output.mana_leech_gain_per_hit,
        "EnergyShieldLeechGainPerHit" => output.energy_shield_leech_gain_per_hit,
        "LifeRegen" => output.life_regen,
        "ManaRegen" => output.mana_regen,
        "EnergyShieldRegen" => output.energy_shield_regen,
        "Armour" => output.armour,
        "Evasion" => output.evasion,
        "FireResist" => output.fire_resistance,
        "ColdResist" => output.cold_resistance,
        "LightningResist" => output.lightning_resistance,
        "ChaosResist" => output.chaos_resistance,
        "FireResistMax" => output.max_fire_resistance,
        "ColdResistMax" => output.max_cold_resistance,
        "LightningResistMax" => output.max_lightning_resistance,
        "ChaosResistMax" => output.max_chaos_resistance,
        "BlockChance" => output.block_chance,
        "SpellBlockChance" => output.spell_block_chance,
        "TotalEHP" => output.total_ehp,
        "PhysicalMaxHit" => output.physical_max_hit,
        "FireMaxHit" => output.fire_max_hit,
        "ColdMaxHit" => output.cold_max_hit,
        "LightningMaxHit" => output.lightning_max_hit,
        "ChaosMaxHit" => output.chaos_max_hit,

        // ES Recharge
        "EsRechargeRate" => output.es_recharge_rate,
        "EsRechargeDelay" => output.es_recharge_delay,
        "EsRechargePerSecond" => output.es_recharge_per_second,
        "LifeRecharge" => output.life_recharge_per_second,

        // Avoidance
        "AvoidAllDamageFromHits" => output.avoid_all_damage_from_hits,
        "AvoidProjectileDamage" => output.avoid_projectile_damage,
        "AvoidStun" => output.avoid_stun,
        "AvoidIgnite" => output.avoid_ignite,
        "AvoidShock" => output.avoid_shock,
        "AvoidElectrocute" => output.avoid_electrocute,
        "AvoidChill" => output.avoid_chill,
        "AvoidFreeze" => output.avoid_freeze,
        "AvoidPoison" => output.avoid_poison,
        "AvoidBleeding" => output.avoid_bleeding,

        // Taken multipliers
        "TakenMultiPhysical" => output.taken_multi_physical,
        "TakenMultiFire" => output.taken_multi_fire,
        "TakenMultiCold" => output.taken_multi_cold,
        "TakenMultiLightning" => output.taken_multi_lightning,
        "TakenMultiChaos" => output.taken_multi_chaos,
        "CritExtraDamageReduction" => output.crit_extra_damage_reduction,
        "EnemyCritEffect" => output.enemy_crit_effect,
        "EnemyCritChance" => output.enemy_crit_chance,
        "SecondMinimalMaximumHitTaken" => output.second_minimal_maximum_hit_taken,

        // Charges
        "ChargePowerCurrent" => output.charge_power_current,
        "ChargePowerMaximum" => output.charge_power_maximum as f64,
        "ChargeFrenzyCurrent" => output.charge_frenzy_current,
        "ChargeFrenzyMaximum" => output.charge_frenzy_maximum as f64,
        "ChargeEnduranceCurrent" => output.charge_endurance_current,
        "ChargeEnduranceMaximum" => output.charge_endurance_maximum as f64,

        "PowerChargesDuration" => output.charge_power_duration,
        "FrenzyChargesDuration" => output.charge_frenzy_duration,
        "EnduranceChargesDuration" => output.charge_endurance_duration,

        // Leech / Recoup
        "LifeLeechRate" => output.life_leech_rate,
        "ManaLeechRate" => output.mana_leech_rate,
        "EsLeechRate" => output.es_leech_rate,
        "MaxLifeLeechRate" => output.max_life_leech_rate,
        "MaxManaLeechRate" => output.max_mana_leech_rate,
        "MaxEnergyShieldLeechRate" => output.max_energy_shield_leech_rate,
        "MaxLifeLeechRatePercent" => output.max_life_leech_rate_percent,
        "LifeRecoupRate" => output.life_recoup_rate,
        "ManaRecoupRate" => output.mana_recoup_rate,
        "EsRecoupRate" => output.es_recoup_rate,

        // Ailment extensions
        "ChillEffect" => output.chill_effect,
        "ChillEffectMod" => output.chill_effect_mod,
        "ChillDuration" => output.chill_duration,
        "ShockDuration" => output.shock_duration,
        "FreezeDuration" => output.freeze_duration,
        "OpeningBlowFreezeChance" => output.effect_terms.opening_blow_freeze_chance,
        "ElectrocuteDuration" => output.electrocute_duration,
        "FreezeBuildupAvg" => output.freeze_buildup_avg,
        "AilmentThreshold" => output.ailment_threshold,
        "LifeOnKill" => output.life_on_kill,
        "ManaOnKill" => output.mana_on_kill,
        "EnergyShieldOnKill" => output.energy_shield_on_kill,
        "DazeChance" => output.daze_chance,
        "HeavyStunBuildupAvg" => output.heavy_stun_buildup_avg,
        "PinBuildupAvg" => output.pin_buildup_avg,
        "PinBuildupRequired" => output.effect_terms.pin.required_buildup(),
        "PinDuration" => output.effect_terms.pin.duration(),
        "FullyBrokenArmourEffect" => output.fully_broken_armour_effect,
        "SunderArmourChance" => output.effect_terms.sunder_armour_chance,
        "CorruptedBloodPerHit" => output.effect_terms.corrupted_blood_per_hit,
        "ArmourBreakPerHit" => output.effect_terms.armour_break.per_hit(),
        "MaximumImpales" => output.effect_terms.impale.maximum,
        "ImpaleDamagePerStack" => output.effect_terms.impale.stored_per_stack,
        "SpectralImpaleExplosionDamagePerStack" => {
            output.effect_terms.impale.spectral_explosion_per_stack
        }
        "NeurotoxinBuildupPerSpectralImpale" => {
            output.effect_terms.impale.neurotoxin_buildup_per_stack
        }
        "ElectrifiedImpaleExplosionDamagePerStack" => {
            output.effect_terms.impale.electrified_explosion_per_stack
        }
        "ImpalesExtractedPerHit" => output.effect_terms.impale.extracted_per_hit,
        "HitsToFullyBreakArmour" => output.effect_terms.armour_break.hits_to_fully_break(),
        "TimeToFullyBreakArmour" => output.effect_terms.armour_break.time_to_fully_break(),
        "DazeUptime" => output.effect_terms.uptime[0].uptime(),
        "MaimUptime" => output.effect_terms.uptime[1].uptime(),
        "BlindUptime" => output.effect_terms.uptime[2].uptime(),
        "CoveredInAshUptime" => output.effect_terms.uptime[3].uptime(),
        "SelfBlindChanceOnHit" => output.effect_terms.self_blind_chance_on_hit,
        "SelfIgniteChanceOnHit" => output.effect_terms.self_ignite_chance_on_hit,
        "MaximumFireInfusions" => output.effect_terms.maximum_infusions(0),
        "MaximumColdInfusions" => output.effect_terms.maximum_infusions(1),
        "MaximumLightningInfusions" => output.effect_terms.maximum_infusions(2),
        "ElementalInfusionDuration" => output.effect_terms.elemental_infusion_duration(),
        "SurroundedRadiusMetres" => output.effect_terms.surrounded_radius_metres(),
        "CurseActivationDelay" => output.effect_terms.curse_activation_delay(),
        "RemnantsPerUse" => output.effect_terms.remnants_per_use(),
        "FreezeBuildupPct" => output.freeze_buildup_pct,
        "ElectrocuteBuildupPct" => output.electrocute_buildup_pct,
        "BleedStackedDPS" => output.bleed_stacked_dps,
        "BleedActiveStacks" => output.bleed_active_stacks,
        "PoisonStackedDPS" => output.poison_stacked_dps,
        "PoisonActiveStacks" => output.poison_active_stacks,

        // Skill mechanics
        "AoeRadius" => output.aoe_radius,
        "AoeAreaMod" => output.aoe_area_mod,
        "ProjectileCount" => output.projectile_count,
        "WarcryLifeRecovery" => output.action_effects.warcry_life_recovery,
        "RageOnLifeFlaskExpiry" => output.action_effects.rage_on_life_flask_expiry,
        "ArmourGrantedToAllies" => output.action_effects.armour_granted_to_allies,
        "WarcryManaRecovery" => output.action_effects.warcry_mana_recovery,
        "BannerLifeRecovery" => output.action_effects.banner_life_recovery,
        "BannerManaRecovery" => output.action_effects.banner_mana_recovery,
        "BannerRemovesDamagingAilments" => {
            f64::from(output.action_effects.banner_removes_damaging_ailments)
        }
        "FinalStrikesInSuccession" => output.action_effects.final_strikes_in_succession,
        "GuardOnBlockPercent" => output.action_effects.guard_on_block_percent,
        "GuardOnSavageHit" => output.action_effects.guard_on_savage_hit,
        "DodgeRollLifeSacrifice" => output.action_effects.dodge_roll_life_sacrifice,
        "DodgeRollGuardFromLife" => output.action_effects.dodge_roll_guard_from_life,
        "DodgeRollGuardFromMissingES" => output.action_effects.dodge_roll_guard_from_missing_es,
        "GuardOnBlockDuration" => output.action_effects.guard_on_block_duration,
        "DeflectedHitLightStunImmunity" => {
            f64::from(output.action_effects.deflected_hit_light_stun_immunity)
        }
        "DeflectedHitBleedingImmunity" => {
            f64::from(output.action_effects.deflected_hit_bleeding_immunity)
        }
        "DeflectedHitMaimImmunity" => f64::from(output.action_effects.deflected_hit_maim_immunity),
        "SpellCastEnergyShieldSacrifice" => {
            output.action_effects.spell_cast_energy_shield_sacrifice
        }
        "EnergyShieldSacrificeDoesNotInterruptRecharge" => f64::from(
            output
                .action_effects
                .energy_shield_sacrifice_does_not_interrupt_recharge,
        ),
        "EnemyStealthDetectionRangeModifier" => {
            output.action_effects.enemy_stealth_detection_range_modifier
        }
        "DelayedEnemyHitDamagePercent" => output.action_effects.delayed_enemy_hit_damage_percent,
        "DelayedEnemyHitDamageDelay" => output.action_effects.delayed_enemy_hit_damage_delay,
        "PresenceDeathLifeRecovery" => output.action_effects.presence_death_life_recovery,
        "PresenceDeathManaRecovery" => output.action_effects.presence_death_mana_recovery,
        "MinionRevivalLifeRecovery" => output.action_effects.minion_revival_life_recovery,
        "CompanionRevivalLifeRecovery" => output.action_effects.companion_revival_life_recovery,
        "LowLifeTriggerLifeRecovery" => output.action_effects.low_life_trigger_life_recovery,
        "ComboExpendedLifeRecovery" => output.action_effects.combo_expended_life_recovery,
        "DeflectEvasionLifeRecovery" => output.action_effects.deflect_evasion_life_recovery,
        "BannerLinger" => output.action_effects.banner_linger,
        "BannerExpiryGlory" => output.action_effects.banner_expiry_glory,
        "ValourPerGloryUse" => output.action_effects.valour_per_glory_use,
        "GloryPerTwoSeconds" => output.action_effects.glory_per_two_seconds,
        "GloryPerWarcry" => output.action_effects.glory_per_warcry,
        "GloryPerSecondAfterLifeFlask" => output.action_effects.glory_per_second_after_life_flask,
        "GloryPerBoostedSkill" => output.action_effects.glory_per_boosted_skill,
        "GloryPerKill" => output.action_effects.glory_per_kill,
        "GloryPerRareOrUniqueInterval" => output.action_effects.glory_per_rare_or_unique_interval,
        "ValourPerRareOrUniqueInterval" => output.action_effects.valour_per_rare_or_unique_interval,
        "GloryGenerationModifier" => output.action_effects.glory_generation_modifier,
        "BoostedIntimidateChance" => output.action_effects.boosted_intimidate_chance,
        "BoostedIntimidateMagnitude" => output.action_effects.boosted_intimidate_magnitude,
        "AttackAggravateChance" => output.action_effects.attack_aggravate_chance,
        "ChargePreservationChance" => output.action_effects.charge_preservation_chance,
        "InfusionPreservationChance" => output.action_effects.infusion_preservation_chance,
        "ExtraRandomChargeChance" => output.action_effects.extra_random_charge_chance,
        "ExtraSpellRepeatChance" => output.action_effects.extra_spell_repeat_chance,
        "CascadableSpellEchoChance" => output.action_effects.cascadable_spell_echo_chance,
        "ReadyStanceSwordEchoChance" => output.action_effects.ready_stance_sword_echo_chance,
        "RearmChance" => output.action_effects.rearm_chance,
        "FirstStealthTrapRearmChance" => output.action_effects.first_stealth_trap_rearm_chance,
        "SecondStealthTrapRearmChance" => output.action_effects.second_stealth_trap_rearm_chance,
        "ThirdStealthTrapRearmChance" => output.action_effects.third_stealth_trap_rearm_chance,
        "AdditionalHazardFreezeUses" => output.action_effects.additional_hazard_freeze_uses,
        "AdditionalHazardElectrocuteUses" => {
            output.action_effects.additional_hazard_electrocute_uses
        }
        "HasShrineEffect" => f64::from(output.action_effects.has_shrine_effect),
        "EnduranceChargeConsumeLifeRecovery" => {
            output.action_effects.endurance_charge_consume_life_recovery
        }
        "PowerChargeConsumeManaRecovery" => {
            output.action_effects.power_charge_consume_mana_recovery
        }
        "AvoidDeathFromHitsChance" => output.action_effects.avoid_death_from_hits_chance,
        "CrossbowNotConsumeAmmoChance" => output.action_effects.crossbow_not_consume_ammo_chance,
        "WarcryExplodeCorpsePercent" => output.action_effects.warcry_explode_corpse_percent,
        "CritKillExplodeLifePercent" => output.action_effects.crit_kill_explode_life_percent,
        "IntimidateOnHitChance" => output.action_effects.intimidate_on_hit_chance,
        "IntimidateOnHitMagnitude" => output.action_effects.intimidate_on_hit_magnitude,
        "BlockCorruptedBloodDPS" => output.action_effects.block_corrupted_blood_dps,
        "BlockCorruptedBloodDuration" => output.action_effects.block_corrupted_blood_duration,
        "LifeLeechCanOverflow" => f64::from(output.action_effects.life_leech_can_overflow),
        "PeriodicRegenBurstLifeRecovery" => {
            output.action_effects.periodic_regen_burst_life_recovery
        }
        "PeriodicRegenBurstInterval" => output.action_effects.periodic_regen_burst_interval,
        "SprintHitHeavyStunBuildup" => output.combat_effects.sprint_hit_heavy_stun_buildup,
        "ArmourBreakDuration" => output.combat_effects.armour_break_duration,
        "ArmourBreakTaken" => output.combat_effects.armour_break_taken,
        "ArmourBreakMaimActive" => f64::from(output.combat_effects.armour_break_maim_active),
        "EnemyLifeRegenerationBlocked" => {
            f64::from(output.combat_effects.enemy_life_regeneration_blocked)
        }
        "EnemyLifeRegeneration" => output.combat_effects.enemy_life_regeneration,
        "EnemyEnergyShieldRechargeBlocked" => {
            f64::from(output.combat_effects.enemy_es_recharge_blocked)
        }
        "WitheredStacksEffective" => output.combat_effects.withered_stacks,
        "WitheredStacksPersist" => f64::from(output.combat_effects.withered_stacks_persist),
        "AbyssalWastingActive" => f64::from(output.combat_effects.abyssal_wasting_active),
        "AbyssalWastingPersists" => f64::from(output.combat_effects.abyssal_wasting_persists),
        "MeleeSplashTargets" => output.combat_effects.splash_targets,
        "MeleeSplashSecondaryDPS" => output.combat_effects.splash_secondary_dps,
        "IgniteSpreadDelay" => output.combat_effects.ignite_spread_delay,
        "IgniteSpreadTargets" => output.combat_effects.ignite_spread_targets,
        "IgniteSpreadTotalDamage" => output.combat_effects.ignite_spread_total_damage,
        "CurseSpreadTargets" => output.combat_effects.curse_spread_targets,
        "CurseSpreadApplications" => output.combat_effects.curse_spread_applications,
        "CrushingBlowPrimedThreshold" => output.combat_effects.crushing_blow_primed_threshold,
        "CrushingBlowHeavyStuns" => f64::from(output.combat_effects.crushing_blow_heavy_stuns),
        "TotemCannotDie" => f64::from(output.combat_effects.totem_cannot_die),
        "BloodLossKillingBlowLifeLeech" => output.combat_effects.blood_loss_life_leech,
        "BloodLossKillingBlowLifeLeechRate" => output.combat_effects.blood_loss_life_leech_rate,
        "CompanionReviveTime" => output.combat_effects.companion_revive_time,
        "MinionRevivalSpeedModifier" => output.combat_effects.minion_revival_speed_modifier,
        "PurifyOnKillingBlowChance" => output.combat_effects.purify_on_killing_blow_chance,
        "PurifyExplosionBaseDamage" => output.combat_effects.purify_explosion_base_damage,
        "OverkillNearbyDamage" => output.combat_effects.overkill_nearby_damage,
        "DecayTransferredOnKill" => output.combat_effects.decay_transferred_on_kill,
        "OfferingLife" => output.combat_effects.offering_life,
        "OfferingCannotBeDamaged" => f64::from(output.combat_effects.offering_cannot_be_damaged),
        "HitThornsChance" => output.combat_effects.hit_thorns_chance,
        "HitThornsAverageDamage" => output.combat_effects.hit_thorns_average_damage,
        "DecimatingStrikeActive" => f64::from(output.combat_effects.decimating_strike_active),
        "AllySharedLifeLeechGainRate" => output.combat_effects.ally_shared_life_leech_rate,
        "DoubleProjectileChance" => output.double_projectile_chance,
        "AftershockChance" => output.hit_calcs.dps.aftershocks.chance,
        "AftershockHits" => output.hit_calcs.dps.aftershocks.hits,
        "AftershockAreaMod" => output.aftershock_area_mod,
        "AftershockRadiusMetres" => output.aftershock_radius / 10.0,
        "AdditionalFissureChance" => output.additional_fissure_chance,
        "AdditionalFissureBranchChance" => output.additional_fissure_branch_chance,
        "Cooldown" => output.cooldown,
        "CooldownStoredUses" => output.cooldown_stored_uses as f64,
        "GrenadesPerSecondFromCooldown" => output.grenade_recharge_rate.unwrap_or_default(),
        "ManaCost" => output.mana_cost,
        "LifeCost" => output.life_cost,
        "SpiritReserved" => output.spirit_reserved,

        // Trigger
        "TriggerRateCap" => output.trigger_rate_cap,
        "SkillTriggerRate" => output.skill_trigger_rate,

        // Defence extensions (the W0.2 mapping is already in place; entries enter extract once F-3 flips them to Computed)
        "Spirit" => output.spirit,
        "SpiritUnreserved" => output.spirit_unreserved,
        "BlockChanceMax" => output.block_chance_max,
        "SpellBlockChanceMax" => output.spell_block_chance_max,
        "EffectiveBlockChance" => output.effective_block_chance,
        "EffectiveSpellBlockChance" => output.effective_spell_block_chance,
        "BlockEffect" => 100.0 - output.block_effect,
        "BlockRecovery" => output.block_recovery_modifier,
        "DeflectionRating" => output.deflection_rating,
        "DeflectChance" => output.deflect_chance,
        "DeflectEffect" => output.deflect_effect,
        "EvadeChance" => output.evade_chance,
        "MeleeEvadeChance" => output.melee_evade_chance,
        "ProjectileEvadeChance" => output.projectile_evade_chance,
        "SpellEvadeChance" => output.spell_evade_chance,
        "SpellProjectileEvadeChance" => output.spell_projectile_evade_chance,
        "ExposureEffectOnSelf" => output.exposure_effect_on_self,
        "WitherEffectOnSelf" => output.wither_effect_on_self,
        "SelfBleedEffect" => output.self_bleed_effect,
        "SelfIgniteEffect" => output.self_ignite_effect,
        "SelfChillEffect" => output.self_chill_effect,
        "SelfFreezeEffect" => output.self_freeze_effect,
        "SelfPoisonEffect" => output.self_poison_effect,
        "SelfBlindDuration" => output.self_blind_duration,
        "DebuffExpirationModifier" => output.debuff_expiration_modifier,
        "CurseEffectOnSelf" => output.curse_effect_on_self,
        "SelfBleedDuration" => output.self_bleed_duration,
        "SelfPoisonDuration" => output.self_poison_duration,
        "SelfIgniteDuration" => output.self_ignite_duration,
        "SelfChillDuration" => output.self_chill_duration,
        "SelfFreezeDuration" => output.self_freeze_duration,
        "SelfShockDuration" => output.self_shock_duration,
        "CorruptedBloodImmunity" => f64::from(output.corrupted_blood_immunity),
        "MaimImmunity" => f64::from(output.maim_immunity),
        "FlammabilityImmunity" => f64::from(output.flammability_immunity),
        "HinderImmunity" => f64::from(output.hinder_immunity),
        "CurseImmunity" => f64::from(output.curse_immunity),
        "ExposureImmunity" => f64::from(output.exposure_immunity),
        "BlindImmunity" => f64::from(output.blind_immunity),
        "StunThreshold" => output.stun_threshold,
        "SelfStunChance" => output.self_stun_chance,
        "StunDuration" => output.stun_duration,
        "Ward" => output.ward,
        "MaximumNightguard" => output.maximum_nightguard.unwrap_or_default(),
        "BaseEnergyShieldRecoveryPerBlock" => output.base_es_recovery_per_block.unwrap_or_default(),
        "ManaCostSelfDamage" => output.mana_cost_self_damage.unwrap_or_default(),
        "NightguardReservationDuration" => {
            output.nightguard_reservation_duration.unwrap_or_default()
        }
        "WardRegen" => output.ward_regen,
        "LifeRecoverable" => output.life_recoverable,
        "EnergyShieldRecoveryCap" => output.energy_shield_recovery_cap,
        "PhysicalDamageReduction" => output.physical_damage_reduction,
        "NumberOfDamagingHits" => output.number_of_damaging_hits,
        "NumberOfMitigatedHits" => output.number_of_mitigated_hits,
        "PhysicalEnemyDamage" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.enemy_damage[0]),
        "PhysicalTakenDamage" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.taken_damage[0]),
        "PhysicalTakenHit" => output.ehp_terms.as_ref().map_or_default(|t| t.taken_hit[0]),
        "PhysicalEnergyShieldBypass" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.energy_shield_bypass[0]),
        "PhysicalTakenHitMult" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.taken_hit_multiplier(0)),
        "FireEnemyDamage" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.enemy_damage[1]),
        "FireTakenDamage" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.taken_damage[1]),
        "FireTakenHit" => output.ehp_terms.as_ref().map_or_default(|t| t.taken_hit[1]),
        "FireEnergyShieldBypass" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.energy_shield_bypass[1]),
        "FireTakenHitMult" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.taken_hit_multiplier(1)),
        "FireDamageReduction" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| 100.0 - t.damage_reduction[1].taken_multiplier() * 100.0),
        "ColdEnemyDamage" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.enemy_damage[2]),
        "ColdTakenDamage" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.taken_damage[2]),
        "ColdTakenHit" => output.ehp_terms.as_ref().map_or_default(|t| t.taken_hit[2]),
        "ColdEnergyShieldBypass" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.energy_shield_bypass[2]),
        "ColdTakenHitMult" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.taken_hit_multiplier(2)),
        "ColdDamageReduction" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| 100.0 - t.damage_reduction[2].taken_multiplier() * 100.0),
        "LightningEnemyDamage" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.enemy_damage[3]),
        "LightningTakenDamage" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.taken_damage[3]),
        "LightningTakenHit" => output.ehp_terms.as_ref().map_or_default(|t| t.taken_hit[3]),
        "LightningEnergyShieldBypass" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.energy_shield_bypass[3]),
        "LightningTakenHitMult" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.taken_hit_multiplier(3)),
        "LightningDamageReduction" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| 100.0 - t.damage_reduction[3].taken_multiplier() * 100.0),
        "ChaosEnemyDamage" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.enemy_damage[4]),
        "ChaosTakenDamage" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.taken_damage[4]),
        "ChaosTakenHit" => output.ehp_terms.as_ref().map_or_default(|t| t.taken_hit[4]),
        "ChaosEnergyShieldBypass" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.energy_shield_bypass[4]),
        "ChaosTakenHitMult" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.taken_hit_multiplier(4)),
        "totalEnemyDamage" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.enemy_damage.iter().sum()),
        "totalTakenDamage" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.taken_damage.iter().sum()),
        "totalTakenHit" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.taken_hit.iter().sum()),
        "ConfiguredDamageChance" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.damage_chance),
        "ConfiguredNotHitChance" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.not_hit_chance),
        "DamageTakenOnBlock" => output.block_effect,
        "TotalEHPLowestMaxHit" => output.total_ehp_lowest_max_hit,
        "PhysicalEnemyDamageMult" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.enemy_damage_multipliers[0]),
        "FireEnemyDamageMult" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.enemy_damage_multipliers[1]),
        "ColdEnemyDamageMult" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.enemy_damage_multipliers[2]),
        "LightningEnemyDamageMult" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.enemy_damage_multipliers[3]),
        "ChaosEnemyDamageMult" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.enemy_damage_multipliers[4]),
        "PhysicalEnemyPen" => output.ehp_terms.as_ref().map_or_default(|t| t.enemy_pen[0]),
        "FireEnemyPen" => output.ehp_terms.as_ref().map_or_default(|t| t.enemy_pen[1]),
        "ColdEnemyPen" => output.ehp_terms.as_ref().map_or_default(|t| t.enemy_pen[2]),
        "LightningEnemyPen" => output.ehp_terms.as_ref().map_or_default(|t| t.enemy_pen[3]),
        "ChaosEnemyPen" => output.ehp_terms.as_ref().map_or_default(|t| t.enemy_pen[4]),
        "PhysicalResistTakenHitMulti" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.resist_taken_multi[0]),
        "FireResistTakenHitMulti" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.resist_taken_multi[1]),
        "ColdResistTakenHitMulti" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.resist_taken_multi[2]),
        "LightningResistTakenHitMulti" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.resist_taken_multi[3]),
        "ChaosResistTakenHitMulti" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.resist_taken_multi[4]),
        "PhysicalAttackTakenHitMult" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.mitigation.attack_taken_multi[0]),
        "FireAttackTakenHitMult" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.mitigation.attack_taken_multi[1]),
        "ColdAttackTakenHitMult" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.mitigation.attack_taken_multi[2]),
        "LightningAttackTakenHitMult" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.mitigation.attack_taken_multi[3]),
        "ChaosAttackTakenHitMult" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.mitigation.attack_taken_multi[4]),
        "PhysicalSpellTakenHitMult" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.mitigation.spell_taken_multi[0]),
        "FireSpellTakenHitMult" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.mitigation.spell_taken_multi[1]),
        "ColdSpellTakenHitMult" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.mitigation.spell_taken_multi[2]),
        "LightningSpellTakenHitMult" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.mitigation.spell_taken_multi[3]),
        "ChaosSpellTakenHitMult" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.mitigation.spell_taken_multi[4]),
        "PhysicalAfterReductionTakenHitMulti" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.after_reduction_multi[0]),
        "FireAfterReductionTakenHitMulti" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.after_reduction_multi[1]),
        "ColdAfterReductionTakenHitMulti" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.after_reduction_multi[2]),
        "LightningAfterReductionTakenHitMulti" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.after_reduction_multi[3]),
        "ChaosAfterReductionTakenHitMulti" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.after_reduction_multi[4]),
        "PhysicalBaseTakenHitMult" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.base_taken_hit_multiplier(0)),
        "FireBaseTakenHitMult" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.base_taken_hit_multiplier(1)),
        "ColdBaseTakenHitMult" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.base_taken_hit_multiplier(2)),
        "LightningBaseTakenHitMult" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.base_taken_hit_multiplier(3)),
        "ChaosBaseTakenHitMult" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.base_taken_hit_multiplier(4)),
        "PhysicalDamageReductionMax" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.mitigation.dr_max_pct[0]),
        "FireDamageReductionMax" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.mitigation.dr_max_pct[1]),
        "ColdDamageReductionMax" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.mitigation.dr_max_pct[2]),
        "LightningDamageReductionMax" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.mitigation.dr_max_pct[3]),
        "ChaosDamageReductionMax" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.mitigation.dr_max_pct[4]),
        "PhysicalManaEffectiveLife" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.mom.effective_life_by_type[0]),
        "FireManaEffectiveLife" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.mom.effective_life_by_type[1]),
        "ColdManaEffectiveLife" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.mom.effective_life_by_type[2]),
        "LightningManaEffectiveLife" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.mom.effective_life_by_type[3]),
        "ChaosManaEffectiveLife" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.mom.effective_life_by_type[4]),
        "PhysicalMoMHitPool" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.mom.hit_pool_by_type[0]),
        "FireMoMHitPool" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.mom.hit_pool_by_type[1]),
        "ColdMoMHitPool" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.mom.hit_pool_by_type[2]),
        "LightningMoMHitPool" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.mom.hit_pool_by_type[3]),
        "ChaosMoMHitPool" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.mom.hit_pool_by_type[4]),
        "PhysicalTotalHitPool" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.total_hit_pool[0]),
        "FireTotalHitPool" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.total_hit_pool[1]),
        "ColdTotalHitPool" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.total_hit_pool[2]),
        "LightningTotalHitPool" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.total_hit_pool[3]),
        "ChaosTotalHitPool" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.total_hit_pool[4]),
        "DamageReductionMax" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.mitigation.dr_max_global),
        "LifeHitPool" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.mom.life_hit_pool),
        "FireResistTotal" => output.fire_resistance_total,
        "ColdResistTotal" => output.cold_resistance_total,
        "LightningResistTotal" => output.lightning_resistance_total,
        "ChaosResistTotal" => output.chaos_resistance_total,
        "FireResistOverTime" => output.resistance_over_time[0],
        "ColdResistOverTime" => output.resistance_over_time[1],
        "LightningResistOverTime" => output.resistance_over_time[2],
        "ChaosResistOverTime" => output.resistance_over_time[3],
        "PhysicalTakenDotMult" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.dot_taken[0].multiplier()),
        "FireTakenDotMult" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.dot_taken[1].multiplier()),
        "ColdTakenDotMult" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.dot_taken[2].multiplier()),
        "LightningTakenDotMult" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.dot_taken[3].multiplier()),
        "ChaosTakenDotMult" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.dot_taken[4].multiplier()),
        "PhysicalTotalPool" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.total_pool[0]),
        "FireTotalPool" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.total_pool[1]),
        "ColdTotalPool" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.total_pool[2]),
        "LightningTotalPool" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.total_pool[3]),
        "ChaosTotalPool" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.total_pool[4]),
        "PhysicalDotEHP" => output.ehp_terms.as_ref().map_or_default(|t| t.dot_ehp(0)),
        "FireDotEHP" => output.ehp_terms.as_ref().map_or_default(|t| t.dot_ehp(1)),
        "ColdDotEHP" => output.ehp_terms.as_ref().map_or_default(|t| t.dot_ehp(2)),
        "LightningDotEHP" => output.ehp_terms.as_ref().map_or_default(|t| t.dot_ehp(3)),
        "ChaosDotEHP" => output.ehp_terms.as_ref().map_or_default(|t| t.dot_ehp(4)),
        "EHPSurvivalTime" => output
            .ehp_terms
            .as_ref()
            .map_or_default(|t| t.survival_time(output.total_number_of_hits)),

        _ => 0.0,
    }
}

/// A pool with no capacity has no unreserved share to display.
fn unreserved_percent(unreserved: f64, maximum: f64) -> f64 {
    if maximum > 0.0 {
        unreserved / maximum * 100.0
    } else {
        0.0
    }
}
