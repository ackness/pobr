//! Queries for the optional Calcs explanations. Each source group is one
//! ModDb query: totals and rows always use the same names and configuration.
use pobr_calc::ModEvaluation;
use pobr_calc::calc::CalculationSession;
use pobr_data::prelude::ModType;

pub use super::detail_views::DERIVED_STATS;

pub struct SourceGroup<'a> {
    pub name: String,
    pub more_precision: Option<u32>,
    pub totals: (f64, f64, f64),
    pub rows: Vec<ModEvaluation<'a>>,
}

pub use pobr_calc::calc::DerivedDetail;

/// `<X>AttackTakenHitMult` / `<X>SpellTakenHitMult` read the hit damage-taken
/// names of that type plus the attack or spell layer
/// (`defence::taken_mult_for_type_with_source`).
fn hit_source_taken_names(stat: &str) -> Option<Vec<String>> {
    let (kind, source) = ["Physical", "Fire", "Cold", "Lightning", "Chaos"]
        .into_iter()
        .find_map(|kind| {
            let rest = stat.strip_prefix(kind)?;
            let source = rest.strip_suffix("TakenHitMult")?;
            matches!(source, "Attack" | "Spell").then_some((kind, source))
        })?;
    let mut names = vec![
        "DamageTaken".to_string(),
        format!("{kind}DamageTaken"),
        "DamageTakenWhenHit".to_string(),
        format!("{kind}DamageTakenWhenHit"),
    ];
    if kind != "Physical" && kind != "Chaos" {
        names.push("ElementalDamageTaken".into());
        names.push("ElementalDamageTakenWhenHit".into());
    }
    names.push(format!("{source}DamageTaken"));
    Some(names)
}

/// Each group represents a genuine query. Explicit enemy groups use the enemy
/// database; derived relationships never appear as synthetic modifier rows.
pub fn source_names(stat: &str) -> Vec<String> {
    if matches!(
        stat,
        "RemnantManaRecoveryPercent" | "CreatedRemnantDuplicateChance"
    ) {
        return vec![stat.into()];
    }
    if stat == "VolatilityRefreshChance" {
        return vec!["VolatilityRefreshChance".into()];
    }
    if pobr_calc::calc::charge_generation::STATS.contains(&stat) {
        return vec![
            "ThaumaturgicalDynamismChargeInterval".into(),
            "ChargesGainedByAllies".into(),
        ];
    }
    if let Some((_, names)) = pobr_calc::calc::resource_generation::STATS
        .iter()
        .find(|(id, _)| *id == stat)
    {
        return names.iter().map(|name| (*name).to_string()).collect();
    }
    if let Some(names) = hit_source_taken_names(stat) {
        return names;
    }
    let names = pobr_calc::calc::player_debuffs::view_names(stat);
    if !names.is_empty() {
        let mut names: Vec<_> = names.iter().map(|name| (*name).to_string()).collect();
        if pobr_calc::calc::player_debuffs::is_duration_view(stat) {
            names.push("SelfDebuffExpirationRate".into());
        }
        return names;
    }
    if let Some((_, names)) = pobr_calc::calc::utility::GLOBAL_STATS
        .iter()
        .find(|(id, _)| *id == stat)
    {
        return names.iter().map(|name| (*name).to_string()).collect();
    }
    let names: &[&str] = match stat {
        "Rage" => &[
            "MaximumRage",
            "MinimumRage",
            "RageRegen",
            "RageOnLifeFlaskExpiry",
            "RageOnLifeFlaskUse",
            "RageOnIgniteHit",
            "MaxRageOnHitChance",
            "Condition:RageOnHitFilledRage",
            "Condition:UsedGlorySkillPast20Seconds",
            "Condition:CanGainRage",
            "Multiplier:RageStack",
        ],
        "FiringRate" => &[
            "AttackSpeed",
            "CastSpeed",
            "SkillSpeed",
            "ActionSpeed",
            "SlowEffectOnSelf",
            "UnaffectedBySlows",
            "TotalAttackTime",
            "TotalCastTime",
            "MinimumAttackTime",
            "CooldownRecovery",
            "CrossbowReloadTimeBase",
        ],
        "ChillEffect" => &["AilmentMagnitude", "EnemyChillMagnitude", "CannotChill"],
        "TriggerRateCap" => &[
            "TriggerCooldownBase",
            "TriggeredSkillCooldown",
            "CooldownRecovery",
            "TriggerRateCapOverride",
            "SkillIsTriggered",
            "CWCTriggerTime",
            "CWCAddsCastTime",
        ],
        "SkillTriggerRate" => &[
            "TriggerCooldownBase",
            "TriggeredSkillCooldown",
            "CooldownRecovery",
            "TriggerSourceRate",
            "TriggerSourceHitChance",
            "TriggerSourceCritChance",
            "TriggerOnCrit",
            "TriggerSourceGlobal",
            "TriggerRateCapOverride",
            "SkillIsTriggered",
            "CWCTriggerTime",
            "CWCAddsCastTime",
            "EnergyTriggerMaximum",
            "EnergyPerPowerOnCrit",
            "EnergyTriggerCost",
            "EnergyPerBlock",
            "EnergyPerMinionPower",
            "EnergyPerDodgeMetre",
            "DodgeRollDistance",
            "EnergyPerCastMillisecond",
            "EnergyPerIgnitePower",
            "EnergyPerShockPower",
            "EnergyPerFreezePower",
            "EnergyInvocationCooldown",
            "InvocationPausesEnergy",
            "Multiplier:InvocationEnergyPausedPercent",
            "Multiplier:EnergyIncomingHitRate",
            "Multiplier:EnergyMinionDeathsPerSecond",
            "Multiplier:EnergyMinionPower",
            "Multiplier:EnergyDodgeRollsPerSecond",
            "Condition:CannotDodgeRoll",
            "Multiplier:EnergyInvocationUsesPerSecond",
            "EnergyGenerated",
            "Multiplier:EnemyPower",
            "EnergyRefundHalfChance",
            "EnergySource",
        ],
        "ReloadTime" => &[
            "CrossbowReloadTimeBase",
            "ReloadSpeed",
            "AttackSpeed",
            "CastSpeed",
            "SkillSpeed",
            "CrossbowHasNoAmmo",
        ],
        "ChannelTime" => &[
            "ChannelMinimumTime",
            "FlameblastMinimumChannelTime",
            "FlameblastMaxStages",
            "SkillChannelStages",
            "SkillChannelStageTimeOverride",
            "ChannelStartLock",
            "ChannelFixedAttackTime",
            "ChannelReleaseTime",
            "ChannelReleaseFraction",
            "ChannelMaxStages",
            "ChannelCycle",
            "TotalAttackTime",
            "TotalCastTime",
            "MinimumAttackTime",
            "AttackSpeed",
            "CastSpeed",
            "SkillSpeed",
            "ActionSpeed",
            "SlowEffectOnSelf",
            "UnaffectedBySlows",
        ],
        "ShockEffect" => &[
            "EnemyShockMagnitude",
            "AilmentMagnitude",
            "EnemySelfShockMagnitude",
            "EnemyAilmentMagnitude",
            "CannotShock",
        ],
        "AilmentThreshold" => &["AilmentThreshold"],
        "LifeOnKill" => &[
            "LifeOnKill",
            "CannotGainLife",
            "CannotRecoverLifeOutsideLeech",
        ],
        "ManaOnKill" => &["ManaOnKill", "CannotGainMana"],
        "EnergyShieldOnKill" => &["EnergyShieldOnKill", "CannotGainEnergyShield"],
        "DazeChance" => &["DazeChance"],
        "FullyBrokenArmourEffect" => &["FullyBrokenArmourEffect"],
        "SunderArmourChance" => &["SunderArmourChance", "ArmourBreakImmune"],
        "CorruptedBloodPerHit" => &["HitDamageAsCorruptedBlood"],
        "MaximumImpales" => &["AdditionalMaximumImpales"],
        "ImpaleDamagePerStack"
        | "SpectralImpaleExplosionDamagePerStack"
        | "NeurotoxinBuildupPerSpectralImpale"
        | "ElectrifiedImpaleExplosionDamagePerStack" => &[
            "ImpaleEffect",
            "ImpalesOnHit",
            "ImpalesOnHitPerMonsterPower",
            "SpectralImpales",
            "ImpaleExplosionsInflictNeurotoxin",
            "ElectrifiedImpales",
            "ColdCanImpale",
            "CannotImpale",
        ],
        "ImpalesExtractedPerHit" => &[
            "AdditionalImpalesExtracted",
            "SurpassingAdditionalImpaleExtractionChance",
            "SpellsCanExtractImpale",
            "CannotExtractImpale",
            "CritCannotExtractImpale",
        ],
        "OpeningBlowFreezeChance" => &["FreezeOnOpeningBlow", "CannotFreeze", "FreezeImmune"],
        "FreezeBuildupPct" => &[
            "FreezeBuildup",
            "EnemyFreezeBuildup",
            "EnemyImmobilisationBuildup",
            "ImmobilisationBuildup",
            "FreezeBuildupInsteadOfStunBuildup",
            "EnemyHeavyStunBuildup",
            "StunBuildup",
            "CannotFreeze",
        ],
        "ElectrocuteBuildupPct" => &[
            "ElectrocuteBuildup",
            "EnemyElectrocuteBuildup",
            "EnemyImmobilisationBuildup",
            "ImmobilisationBuildup",
            "CannotElectrocute",
        ],
        "Str" => &["Strength"],
        "Dex" => &["Dexterity"],
        "Int" => &["Intelligence"],
        "EffectiveMovementSpeedMod" => &[
            "MovementSpeed",
            "MovementSpeedExclusive",
            "QueenOfTheForestMovementSpeedBase",
            "QueenOfTheForestMovementSpeedPerStep",
            "QueenOfTheForestEvasionDivisor",
            "QueenOfTheForestMovementSpeedCap",
            "ArmourMovementPenalty",
            "ActionSpeed",
            "SlowEffectOnSelf",
            "UnaffectedBySlows",
            "MovementSpeedCannotBeBelowBase",
            "Condition:IgnoreMovementPenalties",
        ],
        "MovementSpeedWhileUsingSkill" => &[
            "MovementSpeed",
            "MovementSpeedExclusive",
            "QueenOfTheForestMovementSpeedBase",
            "QueenOfTheForestMovementSpeedPerStep",
            "QueenOfTheForestEvasionDivisor",
            "QueenOfTheForestMovementSpeedCap",
            "ActionSpeed",
            "SlowEffectOnSelf",
            "UnaffectedBySlows",
            "ArmourMovementPenalty",
            "MovementSpeedCannotBeBelowBase",
            "Condition:IgnoreMovementPenalties",
            "SkillMovementSpeed",
            "MovementSpeedPenalty",
            "UsableWhileMoving",
        ],
        "PresenceRadiusMetres" | "PresenceRadius" => &["PresenceRadius", "PresenceArea"],
        "CharmLimit" => &["CharmLimit"],
        "EnemyCurseLimit" => &[
            "EnemyCurseLimit",
            "CurseLimitIsMaximumPowerCharges",
            "PowerChargesMax",
        ],
        "EnemyMarkLimit" => &["EnemyMarkLimit"],
        "ActiveHazardLimit" => &["HazardRuneLimit"],
        "TrapLimit" => &["AdditionalTrapLimit"],
        "OrbLimit" => &["OrbLimitBase", "AdditionalOrbLimit"],
        "AdditionalOrbLimit" => &["AdditionalOrbLimit"],
        "DifferentCompanionAllowance" => &["DifferentCompanionAllowance"],
        "UniqueTamedBeastLimit" => &["UniqueTamedBeastLimit", "CanCaptureUniqueBeasts"],
        "ActionSpeedMod" => &[
            "ActionSpeed",
            "SlowEffectOnSelf",
            "UnaffectedBySlows",
            "ActionSpeedCannotBeBelowBase",
            "TotemActionSpeedCannotBeBelowBase",
        ],
        "TotemLifeRegen" => &["TotemLifeRegenPercent", "TotemLife"],
        "MovementSpeedMod" => &[
            "MovementSpeed",
            "MovementSpeedExclusive",
            "QueenOfTheForestMovementSpeedBase",
            "QueenOfTheForestMovementSpeedPerStep",
            "QueenOfTheForestEvasionDivisor",
            "QueenOfTheForestMovementSpeedCap",
            "ArmourMovementPenalty",
            "MovementSpeedCannotBeBelowBase",
            "Condition:IgnoreMovementPenalties",
        ],
        "LightRadiusMod" => &["LightRadius"],
        "FreezeThresholdAdded" | "FreezeThresholdMod" => &["FreezeThreshold"],
        "LifeRecoveryRateMod" => &["LifeRecoveryRate"],
        "ManaRecoveryRateMod" => &["ManaRecoveryRate"],
        "EnergyShieldRecoveryRateMod" => &["EnergyShieldRecoveryRate"],
        "GlobalGemAttributeRequirements" => &[
            "GlobalAttributeRequirements",
            "GlobalGemAttributeRequirements",
        ],
        "GlobalItemAttributeRequirements" => &[
            "GlobalAttributeRequirements",
            "GlobalItemAttributeRequirements",
        ],
        "GlobalWeaponAttributeRequirements" => &[
            "GlobalAttributeRequirements",
            "GlobalItemAttributeRequirements",
            "GlobalWeaponAttributeRequirements",
        ],
        "AuraEffectMod" => &[
            "AuraEffect",
            "SelectedAuraEffect",
            "SkillAuraEffectOnSelf",
            "SelectedSkillAuraEffectOnSelf",
            "Magnitude",
            "SelectedMagnitude",
            "AuraCannotAffectSelf",
        ],
        "CurseEffectMod" => &["CurseEffect", "SelectedCurseEffect"],
        "EffectiveLootRarityMod" => &[
            "LootRarity",
            "LootRarityExclusive",
            "CannotIncreaseLootRarity",
        ],
        "CadiroArrowReturn" => &["CadiroArrowReturn"],
        "CadiroArrowKillRarity" => &["CadiroArrowKillRarity"],
        "ActiveMinionLimit" => &["SelectedMinionLimit"],
        "ShadeLife" => &["ShadeLifeBase", "ShadeLife"],
        "ShadeLimit" => &["AdditionalShadeLimit"],
        "ShadeDuration" => &["ShadeDuration"],
        "ExplodeChance" => &[
            "EnemyExplodeChance",
            "AbyssalWastingExplodeChance",
            "AbyssalWastingEffect",
        ],
        "QuantityMultiplier" => &["QuantityMultiplier"],
        "PierceCount" => &[
            "PierceCount",
            "PierceChance",
            "CannotPierce",
            "PierceAllTargets",
            "EnemyAlwaysPierceSelf",
        ],
        "ForkCount" => &["ForkOnce", "ForkTwice", "ForkCountMax", "CannotFork"],
        "ChainMax" => &[
            "ChainCountMax",
            "BeamChainCountMax",
            "ChainChance",
            "CannotChain",
            "NoAdditionalChains",
            "AdditionalProjectilesAddChainsInstead",
            "ProjectileCount",
            "TwoAdditionalProjectilesChance",
            "SurpassingProjectileChance",
        ],
        "SplitCount" => &[
            "SplitCount",
            "EnemySelfSplitCount",
            "CannotSplit",
            "AdditionalProjectilesAddSplitsInstead",
            "AdditionalChainsAddSplitsInstead",
            "ChainCountMax",
            "ProjectileCount",
            "TwoAdditionalProjectilesChance",
            "SurpassingProjectileChance",
        ],
        "BounceCount" => &[
            "BounceCount",
            "AdditionalProjectilesAddBouncesInstead",
            "ProjectileCount",
            "TwoAdditionalProjectilesChance",
            "SurpassingProjectileChance",
        ],
        "TerrainChainChance" => &["TerrainChainChance", "CannotChain", "NoAdditionalChains"],
        "DetonationTime" => &["DetonationTime"],
        "MeleeStrikeRange" => &[
            "MeleeWeaponRangeMetre",
            "MeleeWeaponRange",
            "UnarmedRangeMetre",
            "UnarmedRange",
        ],
        "StoredUses" => &[
            "SkillStoredUsesBase",
            "AdditionalCooldownUses",
            "SkillCooldownBase",
        ],
        "AvoidAllDamageFromHits" => &["AvoidAllDamageFromHitsChance"],
        "AvoidProjectileDamage" => &["AvoidProjectileDamageChance"],
        "AvoidIgnite" => &[
            "AvoidIgnite",
            "IgniteImmune",
            "AvoidElementalAilments",
            "ElementalAilmentImmune",
            "ShockAvoidAppliesToElementalAilments",
            "AvoidShock",
        ],
        "AvoidChill" => &[
            "AvoidChill",
            "ChillImmune",
            "AvoidElementalAilments",
            "ElementalAilmentImmune",
            "ShockAvoidAppliesToElementalAilments",
            "AvoidShock",
        ],
        "AvoidFreeze" => &[
            "AvoidFreeze",
            "FreezeImmune",
            "AvoidElementalAilments",
            "ElementalAilmentImmune",
            "ShockAvoidAppliesToElementalAilments",
            "AvoidShock",
        ],
        "AvoidShock" => &[
            "AvoidShock",
            "ShockImmune",
            "AvoidElementalAilments",
            "ElementalAilmentImmune",
        ],
        "AvoidElectrocute" => &[
            "AvoidElectrocute",
            "ElectrocuteImmune",
            "AvoidElementalAilments",
            "ElementalAilmentImmune",
            "ShockAvoidAppliesToElementalAilments",
            "AvoidShock",
        ],
        "AvoidPoison" => &["AvoidPoison", "PoisonImmune"],
        "AvoidBleeding" => &["AvoidBleeding", "BleedImmune"],
        "CritExtraDamageReduction" => &["ReduceCritExtraDamage"],
        "PowerChargesDuration" => &["ChargeDuration", "PowerChargesDuration"],
        "FrenzyChargesDuration" => &["ChargeDuration", "FrenzyChargesDuration"],
        "EnduranceChargesDuration" => &["ChargeDuration", "EnduranceChargesDuration"],
        "ChargePowerCurrent" => &[
            "PowerCharges",
            "PowerChargesMin",
            "PowerChargesMax",
            "LosePowerChargesAtMaximum",
            "Multiplier:PowerChargeMaximumElapsedSeconds",
        ],
        "ChargePowerMaximum" => &["PowerChargesMax"],
        "ChargeFrenzyMaximum" => &["FrenzyChargesMax"],
        "ChargeEnduranceMaximum" => &["EnduranceChargesMax"],
        "Ward" => &["Ward", "Defences"],
        "MaximumNightguard" => &["MaximumNightguard"],
        "NightguardReservationDuration" => &["NightguardReservationDuration"],
        "BaseEnergyShieldRecoveryPerBlock" => &[
            "ArmourAsEnergyShieldRecoveryOnBlock",
            "Armour",
            "ArmourAndEvasion",
            "Defences",
        ],
        "ManaCostSelfDamage" => &[
            "ManaCostAsPhysicalDamage",
            "ManaCost",
            "ManaCostEfficiency",
            "CostEfficiency",
            "Cost",
        ],
        "LifeReserved" => &[
            "LifeReserved",
            "ExtraLifeReserved",
            "LifeReservedPercent",
            "SkillLifeReservedPercent",
            "LifeReservationEfficiency",
            "ReservationEfficiency",
            "ReservationMultiplier",
        ],
        "ManaReserved" => &[
            "ManaReserved",
            "ExtraManaReserved",
            "ManaReservedPercent",
            "ManaReservationEfficiency",
            "ReservationEfficiency",
            "ReservationMultiplier",
        ],
        "SpiritReserved" => &[
            "SkillSpiritReservationBase",
            "ReservationMultiplier",
            "ExtraSpirit",
            "HasNoCost",
        ],
        "BlockChance"
        | "BlockChanceMax"
        | "SpellBlockChance"
        | "SpellBlockChanceMax"
        | "EffectiveBlockChance"
        | "EffectiveSpellBlockChance"
        | "EffectiveProjectileBlockChance"
        | "EffectiveSpellProjectileBlockChance" => &[
            "ShieldBlockChance",
            "BlockChance",
            "BaseBlockChanceMax",
            "BlockChanceMax",
            "ProjectileBlockChance",
            "SpellBlockChance",
            "BaseSpellBlockChanceMax",
            "SpellBlockChanceMax",
            "ProjectileSpellBlockChance",
            "SpellBlockChanceIsBlockChance",
            "SpellBlockChanceMaxIsBlockChanceMax",
            "CannotBlockAttacks",
            "CannotBlockSpells",
            "BlockChanceIsLucky",
            "BlockChanceIsUnlucky",
            "SpellBlockChanceIsLucky",
            "SpellBlockChanceIsUnlucky",
            "ProjectileBlockChanceIsLucky",
            "ProjectileBlockChanceIsUnlucky",
            "SpellProjectileBlockChanceIsLucky",
            "SpellProjectileBlockChanceIsUnlucky",
        ],
        "FireResistMax" => &[
            "MaximumFireResistance",
            "FireResistMax",
            "MaximumAllElementalResistances",
            "ElementalResistMax",
        ],
        "ColdResistMax" => &[
            "MaximumColdResistance",
            "ColdResistMax",
            "MaximumAllElementalResistances",
            "ElementalResistMax",
            "MaximumFireResistance",
            "FireResistMax",
            "MaximumFireResistanceAlsoGrantsColdAndLightning",
            "FireResistAppliesToColdResist",
            "FireResistMaxAppliesToColdResist",
        ],
        "LightningResistMax" => &[
            "MaximumLightningResistance",
            "LightningResistMax",
            "MaximumAllElementalResistances",
            "ElementalResistMax",
            "MaximumFireResistance",
            "FireResistMax",
            "MaximumFireResistanceAlsoGrantsColdAndLightning",
            "FireResistAppliesToLightningResist",
            "FireResistMaxAppliesToLightningResist",
        ],
        "BlockEffect" => &["BlockEffect"],
        "AoeRadius" | "AoeAreaMod" | "AreaOfEffectRadiusMetres" => &[
            "SkillAreaRadiusBase",
            "SkillAreaRadiusExtra",
            "RepeatCount",
            "RepeatAreaOfEffect",
            "AreaOfEffect",
            "AreaOfEffectPrimary",
            "AreaOfEffectRadius",
        ],
        "ProjectileCount" => &[
            "NoAdditionalProjectiles",
            "ProjectileCount",
            "TwoAdditionalProjectilesChance",
            "SurpassingProjectileChance",
            "AdditionalProjectilesAddChainsInstead",
            "AdditionalProjectilesAddSplitsInstead",
            "AdditionalProjectilesAddBouncesInstead",
        ],
        "ProjectileSpeedMod" => &["ProjectileSpeed"],
        "RageOnLifeFlaskExpiry" => &["RageOnLifeFlaskExpiry"],
        "ArmourGrantedToAllies" => &["ArmourGrantedToAllies"],
        "WarcryLifeRecovery" => &[
            "WarcryLifeRecoveryPercent",
            "WarcryRecoveryPercent",
            "CannotGainLife",
            "CannotRecoverLifeOutsideLeech",
        ],
        "WarcryManaRecovery" => &["WarcryRecoveryPercent", "CannotGainMana"],
        "BannerLifeRecovery" => &[
            "BannerLifeRecoveryPercent",
            "CannotGainLife",
            "CannotRecoverLifeOutsideLeech",
        ],
        "BannerManaRecovery" => &["BannerManaRecoveryPercent", "CannotGainMana"],
        "BannerRemovesDamagingAilments" => &["BannerRemovesDamagingAilments"],
        "SelfBlindChanceOnHit" => &[
            "ReflectBlindToSelf",
            "BlindChance",
            "BlindImmune",
            "Condition:CannotBeBlinded",
            "CannotBlind",
        ],
        "SelfIgniteChanceOnHit" => &[
            "ReflectIgniteToSelf",
            "EnemyIgniteChance",
            "AilmentChance",
            "AlwaysIgnite",
            "CannotIgnite",
            "IgniteImmune",
            "AvoidIgnite",
            "AvoidElementalAilments",
            "AvoidAilments",
        ],
        "FinalStrikesInSuccession" => &["FinalStrikesInSuccession"],
        "GuardOnBlockPercent" => &["GuardOnBlockPercent"],
        "GuardOnSavageHit" => &["GuardOnSavageHitPercent", "GuardMaximumBasedOnEnergyShield"],
        "DodgeRollLifeSacrifice" => &["SacrificeLifeOnRollPercent", "Condition:CannotDodgeRoll"],
        "DodgeRollGuardFromLife" => &[
            "SacrificeLifeOnRollPercent",
            "GuardMaximumBasedOnEnergyShield",
            "Condition:CannotDodgeRoll",
        ],
        "DodgeRollGuardFromMissingES" => &[
            "GuardOnRollMissingESPercent",
            "MissingEnergyShieldBeforeDodgeRoll",
            "GuardMaximumBasedOnEnergyShield",
            "Condition:CannotDodgeRoll",
        ],
        "GuardOnBlockDuration" => &["GuardOnBlockDuration"],
        "DeflectedHitLightStunImmunity" => &["DeflectedHitLightStunImmunity"],
        "DeflectedHitBleedingImmunity" => &["DeflectedHitBleedingImmunity"],
        "DeflectedHitMaimImmunity" => &["DeflectedHitMaimImmunity"],
        "SpellCastEnergyShieldSacrifice" => &["SpellCastSacrificeESPercent"],
        "EnergyShieldSacrificeDoesNotInterruptRecharge" => {
            &["EnergyShieldSacrificeDoesNotInterruptRecharge"]
        }
        "EnemyStealthDetectionRangeModifier" => &["NearbyEnemyStealthDetectionRange"],
        "DelayedEnemyHitDamagePercent" => &["DelayedEnemyHitDamagePercent"],
        "DelayedEnemyHitDamageDelay" => &["DelayedEnemyHitDamageDelay"],
        "PresenceDeathLifeRecovery" => &[
            "PresenceDeathLifePercent",
            "CannotGainLife",
            "CannotRecoverLifeOutsideLeech",
        ],
        "BannerLinger" => &["BannerLinger"],
        "BannerExpiryGlory" => &["BannerGloryRefundPercent", "SkillGloryRequired"],
        "ValourPerGloryUse" => &["ValourPerTenGlory", "SkillGloryRequired"],
        "GloryPerTwoSeconds" => &["GloryPerTwoSeconds", "GloryGeneration"],
        "GloryPerWarcry" => &["GloryPerWarcry", "GloryGeneration"],
        "GloryPerKill" => &["GloryPerKill", "GloryGeneration"],
        "GloryPerRareOrUniqueInterval" => &["GloryPerRareOrUniqueInterval", "GloryGeneration"],
        "ValourPerRareOrUniqueInterval" => &["ValourPerRareOrUniqueInterval"],
        "PresenceDeathManaRecovery" => &["PresenceDeathManaPercent", "CannotGainMana"],
        "MinionRevivalLifeRecovery" => &[
            "MinionRevivalLifePercent",
            "CannotGainLife",
            "CannotRecoverLifeOutsideLeech",
        ],
        "CompanionRevivalLifeRecovery" => &[
            "CompanionRevivalLifeRecoveryPercent",
            "CannotGainLife",
            "CannotRecoverLifeOutsideLeech",
        ],
        "LowLifeTriggerLifeRecovery" => &[
            "LowLifeTriggerLifeRecoveryPercent",
            "CannotGainLife",
            "CannotRecoverLifeOutsideLeech",
        ],
        "ComboExpendedLifeRecovery" => &[
            "ComboExpendedLifeRecoveryPercent",
            "CannotGainLife",
            "CannotRecoverLifeOutsideLeech",
        ],
        "DeflectEvasionLifeRecovery" => &[
            "DeflectEvasionLifeRecoveryPercent",
            "CannotGainLife",
            "CannotRecoverLifeOutsideLeech",
        ],
        "GloryPerSecondAfterLifeFlask" => &["GloryPerSecondAfterLifeFlask", "GloryGeneration"],
        "GloryPerBoostedSkill" => &["GloryPerBoostedSkill", "GloryGeneration"],
        "GloryGenerationModifier" => &["GloryGeneration"],
        "BoostedIntimidateChance" => &["BoostedIntimidateChance"],
        "BoostedIntimidateMagnitude" => &[
            "BoostedIntimidateChance",
            "IntimidateEffect",
            "BoostedIntimidateEffect",
        ],
        "AttackAggravateChance" => &[
            "AttackAggravateChance",
            "CannotAggravate",
            "Condition:CannotAggravate",
        ],
        "ChargePreservationChance" => &["ChargePreservationChance"],
        "InfusionPreservationChance" => &["InfusionPreservationChance"],
        "ExtraRandomChargeChance" => &["ExtraRandomChargeChance"],
        "ExtraSpellRepeatChance" => &["ExtraSpellRepeatChance"],
        "CascadableSpellEchoChance" => &["CascadableSpellEchoChance"],
        "ReadyStanceSwordEchoChance" => &["ReadyStanceSwordEchoChance"],
        "RearmChance" => &["RearmChance"],
        "FirstStealthTrapRearmChance" => &["RearmChance", "FirstStealthTrapRearmBonus"],
        "SecondStealthTrapRearmChance" => &["RearmChance", "SecondStealthTrapRearmBonus"],
        "ThirdStealthTrapRearmChance" => &["RearmChance", "ThirdStealthTrapRearmBonus"],
        "AdditionalHazardFreezeUses" => &["AdditionalHazardFreezeUses"],
        "AdditionalHazardElectrocuteUses" => &["AdditionalHazardElectrocuteUses"],
        "HasShrineEffect" => &["Condition:HasShrineEffect"],
        "EnduranceChargeConsumeLifeRecovery" => &[
            "EnduranceChargeConsumeLifeRecoveryPercent",
            "CannotGainLife",
            "CannotRecoverLifeOutsideLeech",
        ],
        "PowerChargeConsumeManaRecovery" => {
            &["PowerChargeConsumeManaRecoveryPercent", "CannotGainMana"]
        }
        "AvoidDeathFromHitsChance" => &["AvoidDeathFromHitsChance"],
        "CrossbowNotConsumeAmmoChance" => &["CrossbowNotConsumeAmmoChance"],
        "WarcryExplodeCorpsePercent" => &["WarcryExplodeCorpsePercent"],
        "CritKillExplodeLifePercent" => &["EnemyExplodeOnCritKillPercent"],
        "IntimidateOnHitChance" => &["IntimidateOnHitChance"],
        "IntimidateOnHitMagnitude" => &["IntimidateOnHitChance", "IntimidateEffect"],
        "BlockCorruptedBloodDPS" | "BlockCorruptedBloodDuration" => &[
            "BlockCorruptedBloodLifePercent",
            "BlockCorruptedBloodDuration",
            "BlockCorruptedBloodStacks",
        ],
        "LifeLeechCanOverflow" => &["LifeLeechCanOverflow"],
        "PeriodicRegenBurstLifeRecovery" | "PeriodicRegenBurstInterval" => &[
            "PeriodicRegenBurstInterval",
            "PeriodicRegenBurstAmount",
            "PeriodicRegenBurstPerRegen",
            "UnaffectedByLifeRegen",
            "CannotGainLife",
            "CannotRecoverLifeOutsideLeech",
        ],
        "SprintHitHeavyStunBuildup" => {
            &["SprintHitHeavyStunBuildup", "StunImmune", "HeavyStunImmune"]
        }
        "ArmourBreakDuration" => &["ArmourBreakDuration"],
        "ArmourBreakTaken" => &[
            "IncomingArmourBreak",
            "ArmourBreakTaken",
            "ArmourBreakImmune",
        ],
        "ArmourBreakMaimActive" => &["MaimOnFullArmourBreak", "CannotMaim"],
        "EnemyLifeRegenerationBlocked" => &["DisableEnemyRegenerationOnFullArmourBreak"],
        "EnemyEnergyShieldRechargeBlocked" => &["DisableEnemyEsRecharge"],
        "EnemyLifeRegeneration" => &[
            "DisableEnemyRegenerationOnFullArmourBreak",
            "AbyssalWastingInfiniteDuration",
            "AbyssalWastingEffect",
            "EnemyLifeRegenRate",
        ],
        "WitheredStacksEffective" | "WitheredStacksPersist" => &[
            "Condition:CanWither",
            "WitheredInfiniteDuration",
            "WitheredPreservedByIgnite",
            "Condition:EnemyIgnitedByYou",
        ],
        "AbyssalWastingActive" | "AbyssalWastingPersists" => &[
            "AbyssalWastingInfiniteDuration",
            "AbyssalWastingEffect",
            "AbyssalWastingFireResistance",
            "AbyssalWastingColdResistance",
            "AbyssalWastingLightningResistance",
            "AbyssalWastingExplodeChance",
            "AbyssalWastingPreventsCrits",
            "AbyssalWastingHinders",
            "AbyssalWastingBlinds",
            "AbyssalWastingDebilitates",
            "AbyssalWastingDoubleEnemyPower",
        ],
        "MeleeSplashTargets" | "MeleeSplashSecondaryDPS" => &[
            "StrikeHasMeleeSplash",
            "NearbySecondaryEnemyCount",
            "MeleeSplashDamage",
        ],
        "IgniteSpreadDelay" | "IgniteSpreadTargets" | "IgniteSpreadTotalDamage" => &[
            "WeaponIgniteSpreadDelay",
            "IgniteSpreadDelay",
            "IgniteFasterAffectsSpread",
            "IgniteFaster",
            "NearbySecondaryEnemyCount",
            "NearbyIgniteStayTime",
        ],
        "CurseSpreadTargets" | "CurseSpreadApplications" => &[
            "CurseSpreadOnDeath",
            "Condition:CursedEnemyDied",
            "NearbySecondaryEnemyCount",
        ],
        "CrushingBlowPrimedThreshold" | "CrushingBlowHeavyStuns" => &[
            "CrushingBlows",
            "CannotHeavyStun",
            "CannotStun",
            "PinBuildupInsteadOfHeavyStunBuildup",
        ],
        "TotemCannotDie" => &[
            "RecentlySummonedTotemsCannotDie",
            "Condition:SelectedTotemSummonedRecently",
        ],
        "BloodLossKillingBlowLifeLeech" | "BloodLossKillingBlowLifeLeechRate" => &[
            "KillingBlowBloodLossLeech",
            "KillingBlowEnemyBloodLoss",
            "LifeLeechAmount",
            "LifeLeechRate",
            "LifeRecoveryRate",
            "InstantLifeLeech",
            "MaxLifeLeechRate",
        ],
        "CompanionReviveTime" => &["MinionRevivalSpeed", "CompanionOnlyReviveSpeed"],
        "MinionRevivalSpeedModifier" => &["MinionRevivalSpeed"],
        "PurifyOnKillingBlowChance" | "PurifyExplosionBaseDamage" => &[
            "PurifyOnKillingBlowChance",
            "Condition:KillingBlowWithOffHand",
            "PurifiedCorpseLife",
        ],
        "OverkillNearbyDamage" => &["OverkillDamageToNearbyPercent", "KillingBlowOverkillDamage"],
        "DecayTransferredOnKill" => &["DecayTransferOnKillPercent", "KillingBlowEnemyDecay"],
        "OfferingLife" => &["OfferingBaseLife", "OfferingLife", "MinionModifier"],
        "OfferingCannotBeDamaged" => &[
            "RecentlyCreatedOfferingsCannotBeDamaged",
            "Condition:SelectedOfferingCreatedRecently",
        ],
        "HitThornsChance" => &["HitThornsChance"],
        "HitThornsAverageDamage" => &[
            "HitThornsChance",
            "PhysicalDamageMin",
            "PhysicalDamageMax",
            "PhysicalMin",
            "PhysicalMax",
            "FireDamageMin",
            "FireDamageMax",
            "FireMin",
            "FireMax",
            "ColdDamageMin",
            "ColdDamageMax",
            "ColdMin",
            "ColdMax",
            "LightningDamageMin",
            "LightningDamageMax",
            "LightningMin",
            "LightningMax",
            "ChaosDamageMin",
            "ChaosDamageMax",
            "ChaosMin",
            "ChaosMax",
        ],
        "DecimatingStrikeActive" => &["DecimatingStrike"],
        "AllySharedLifeLeechGainRate" => &[
            "ShareHitLifeLeechWithAllies",
            "LifeLeech",
            "LifeLeechRate",
            "LifeRecoveryRate",
            "InstantLifeLeech",
            "MaxLifeLeechRate",
        ],
        "DoubleProjectileChance" => &["DoubleProjectileChance"],
        "AftershockChance" => &["AftershockChance"],
        "AftershockHits" => &[
            "AftershockChance",
            "CascadeAftershocks",
            "ThirdSlamAftershocks",
            "Multiplier:AftershockOverlap",
            "Multiplier:CascadeAftershockHits",
            "Multiplier:ThirdSlamAftershockHits",
            "ChannelMaxStages",
            "EarthquakeAftershock",
        ],
        "AftershockAreaMod" | "AftershockRadiusMetres" => &[
            "AftershockRadiusBase",
            "SkillAreaRadiusBase",
            "SkillAreaRadiusExtra",
            "AreaOfEffect",
            "AreaOfEffectPrimary",
            "AftershockAreaOfEffect",
            "AreaOfEffectRadius",
        ],
        "AdditionalFissureBranchChance" => &["AdditionalFissureBranchChance"],
        "AdditionalFissureChance" => {
            &["AdditionalFissureChance", "OrdinaryAdditionalFissureChance"]
        }
        "Cooldown" | "CooldownStoredUses" => &[
            "SocketedGrenadeCooldown",
            "SkillCooldownBase",
            "CooldownRecovery",
            "CooldownRecoveryFromTemporalis",
            "AdditionalCooldownUses",
        ],
        "TotalTotemPlacementTime" => &[
            "SkillTotemPlacementTimeBase",
            "TotemPlacementTime",
            "TotemPlacementSpeed",
            "ActionSpeed",
            "SlowEffectOnSelf",
            "UnaffectedBySlows",
        ],
        "TrapThrowingTime" => &[
            "SkillTrapThrowingTimeBase",
            "TrapThrowingTime",
            "TrapThrowingSpeed",
            "SkillTrapThrowingTime",
            "ActionSpeed",
            "SlowEffectOnSelf",
            "UnaffectedBySlows",
        ],
        "MineLayingTime" => &[
            "SkillMineLayingTimeBase",
            "MineLayingTime",
            "MineLayingSpeed",
            "SkillMineThrowingTime",
            "ActionSpeed",
            "SlowEffectOnSelf",
            "UnaffectedBySlows",
        ],
        "WarcryCastTime" => &[
            "SkillWarcryCastTimeBase",
            "WarcryCastTime",
            "WarcrySpeed",
            "ActionSpeed",
            "SlowEffectOnSelf",
            "UnaffectedBySlows",
            "InstantWarcry",
        ],
        "TrapThrowCount" => &["TrapThrowCount"],
        "MineThrowCount" => &["MineThrowCount"],
        "EsRechargeRate" => &[
            "EnergyShieldRecharge",
            "ZealotsOath",
            "NoEnergyShieldRecharge",
            "MovementSpeedAppliesToEnergyShieldRecharge",
            "ManaRegenAppliesToEnergyShieldRecharge",
        ],
        "LifeRecharge" => &[
            "EnergyShieldRechargeAppliesToLife",
            "EnergyShieldRecharge",
            "LifeRecoveryRate",
            "CannotRecoverLifeOutsideLeech",
            "NoEnergyShieldRecharge",
            "MovementSpeedAppliesToEnergyShieldRecharge",
            "ManaRegenAppliesToEnergyShieldRecharge",
        ],
        "EsRechargeDelay" => &[
            "EnergyShieldRechargeFaster",
            "EnergyShieldRechargeBase",
            "NoEnergyShieldRecharge",
            "EnergyShieldRechargeAppliesToLife",
        ],
        "ReqStr" | "ReqDex" | "ReqInt" => &[
            "GlobalAttributeRequirements",
            "GlobalGemAttributeRequirements",
            "GlobalItemAttributeRequirements",
            "GlobalWeaponAttributeRequirements",
            "IgnoreAttributeRequirements",
            "GemAttributeRequirementsSatisfiedByHighestAttribute",
            "StrengthSatisfiesMeleeWeaponsAndSkills",
        ],
        _ => &[],
    };
    if !names.is_empty() {
        return names.iter().map(|s| (*s).to_string()).collect();
    }
    if let Some(element) = stat.strip_prefix("TakenMulti")
        && ["Physical", "Fire", "Cold", "Lightning", "Chaos"].contains(&element)
    {
        let mut names = vec![
            "DamageTaken".into(),
            format!("{element}DamageTaken"),
            "DamageTakenWhenHit".into(),
            format!("{element}DamageTakenWhenHit"),
        ];
        if ["Fire", "Cold", "Lightning"].contains(&element) {
            names.extend([
                "ElementalDamageTaken".into(),
                "ElementalDamageTakenWhenHit".into(),
            ]);
        }
        return names;
    }
    for resource in ["Life", "Mana", "EnergyShield", "Ward", "Rage"] {
        if stat == format!("{resource}Regen") || stat == format!("{resource}RegenRecovery") {
            let mut names = [
                "Regen",
                "RegenPercent",
                "RegenRate",
                "RecoveryRate",
                "Recovery",
                "Degen",
                "DegenPercent",
            ]
            .map(|suffix| format!("{resource}{suffix}"))
            .to_vec();
            names.extend([
                format!("No{resource}Regen"),
                format!("CannotGain{resource}"),
                format!("UnaffectedBy{resource}Regen"),
                format!("Overflow{resource}Recovery"),
                "ZealotsOath".into(),
                "CannotRecoverLifeOutsideLeech".into(),
            ]);
            for source in ["Life", "Mana", "EnergyShield", "Ward", "Rage"] {
                names.push(format!("{source}RegenerationRecovers{resource}"));
            }
            match resource {
                "Mana" => names.push("LifeRegenAppliesToManaRegen".into()),
                "Rage" => names.push("ManaRegenAppliesToRageRegen".into()),
                _ => {}
            }
            return names;
        }
    }
    for resource in ["Mana", "Life", "ES", "Ward", "Rage"] {
        for suffix in ["", "Percent"] {
            if stat == format!("{resource}{suffix}Cost") {
                let mut names = vec![
                    "HasNoCost".into(),
                    "IgnoreUpfrontCosts".into(),
                    "Cost".into(),
                    "SupportManaMultiplier".into(),
                    "HybridManaAndLifeCost_Life".into(),
                    "BaseManaCostAsLifeCost".into(),
                    "ManaCostAsEnergyShieldCost".into(),
                    "WardCostAsPercentOfManaCost".into(),
                    "WardCostAsPercentOfLifeCost".into(),
                ];
                for r in [resource, "Mana"] {
                    for name in [
                        format!("Skill{r}{suffix}CostBase"),
                        format!("{r}{suffix}CostBase"),
                        format!("Base{r}{suffix}CostOverride"),
                        format!("{r}{suffix}Cost"),
                        format!("{r}Cost"),
                        format!("{r}CostPercentOfMaximum{r}"),
                        format!("SkillUnreserved{r}PercentCostBase"),
                        format!("{r}CostNoMult"),
                    ] {
                        if !names.contains(&name) {
                            names.push(name);
                        }
                    }
                }
                return names;
            }
        }
    }
    Vec::new()
}

/// Extension trait providing Calcs source groups and derived detail views on
/// a pure [`CalculationSession`].
pub trait SessionDetailExt {
    fn detail_sources(&self, stat: &str) -> Vec<SourceGroup<'_>>;
    fn derived_detail(&self, stat: &str) -> Option<DerivedDetail>;
}

impl SessionDetailExt for CalculationSession {
    fn detail_sources(&self, stat: &str) -> Vec<SourceGroup<'_>> {
        let db = &self.env().player.mod_db;
        if matches!(
            stat,
            "RemnantManaRecoveryPercent" | "CreatedRemnantDuplicateChance"
        ) {
            let cfg = pobr_calc::calc::utility::query_config(&self.env().cfg);
            let names = [stat];
            let filtered = db.filtered(pobr_calc::calc::remnant_pickup::is_player_source);
            return vec![SourceGroup {
                name: stat.into(),
                more_precision: None,
                totals: (filtered.sum_by_name(ModType::Base, &cfg, &names), 0.0, 1.0),
                rows: db
                    .evaluate_names_by_name(&cfg, &names)
                    .into_iter()
                    .filter(|r| pobr_calc::calc::remnant_pickup::is_player_source(r.modifier))
                    .collect(),
            }];
        }
        let view_names = pobr_calc::calc::player_debuffs::view_names(stat);
        if !view_names.is_empty() {
            let cfg = &self.env().cfg;
            let mut groups = vec![SourceGroup {
                name: stat.into(),
                more_precision: None,
                totals: (
                    db.sum_by_name(ModType::Base, cfg, view_names),
                    db.sum_by_name(ModType::Inc, cfg, view_names),
                    db.more_by_name(cfg, view_names),
                ),
                rows: db.evaluate_names_by_name(cfg, view_names),
            }];
            if pobr_calc::calc::player_debuffs::is_duration_view(stat) {
                let names = ["SelfDebuffExpirationRate"];
                groups.push(SourceGroup {
                    name: "SelfDebuffExpirationRate".into(),
                    more_precision: None,
                    totals: (
                        db.sum_by_name(ModType::Base, cfg, &names),
                        db.sum_by_name(ModType::Inc, cfg, &names),
                        db.more_by_name(cfg, &names),
                    ),
                    rows: db.evaluate_names_by_name(cfg, &names),
                });
            }
            return groups;
        }
        let mut cfg = if pobr_calc::calc::remnant_pickup::STATS.contains(&stat)
            || pobr_calc::calc::volatility_events::STATS.contains(&stat)
            || pobr_calc::calc::charge_generation::STATS.contains(&stat)
            || matches!(
                stat,
                "TrapLimit"
                    | "ShadeLimit"
                    | "ShadeDuration"
                    | "DifferentCompanionAllowance"
                    | "UniqueTamedBeastLimit"
            )
            || pobr_calc::calc::utility::GLOBAL_STATS
                .iter()
                .any(|(id, _)| *id == stat)
        {
            pobr_calc::calc::utility::query_config(&self.env().cfg)
        } else {
            self.env().cfg.clone()
        };
        if matches!(
            stat,
            "DazeChance" | "SelfBlindChanceOnHit" | "SelfIgniteChanceOnHit"
        ) {
            cfg.flags |= pobr_data::prelude::ModFlags::HIT;
            cfg.keyword_flags = cfg.keyword_flags | pobr_data::prelude::KeywordFlags::HIT;
        }
        if stat.starts_with("ManaRegen") && db.flag(&cfg, "Condition:NoInherentManaRegen") {
            cfg.conditions.insert("NoInherentManaRegen".into(), true);
        }
        if stat.starts_with("Req")
            || stat.starts_with("Global") && stat.ends_with("AttributeRequirements")
        {
            cfg.flags = pobr_data::prelude::ModFlags::NONE;
            cfg.keyword_flags = pobr_data::prelude::KeywordFlags::NONE;
        }
        let mut groups: Vec<_> = source_names(stat)
            .into_iter()
            .filter(|name| {
                !matches!(name.as_str(), "AttackSpeed" | "CastSpeed" | "SkillSpeed")
                    || pobr_calc::calc::skill_use_time::speed_names_slice(&cfg)
                        .contains(&name.as_str())
            })
            .map(|name| {
                let mut query_cfg = cfg.clone();
                if stat == "SkillTriggerRate"
                    && name == "EnergyGenerated"
                    && db.sum_by_name(ModType::Base, &cfg, &["EnergyPerPowerOnCrit"]) > 0.0
                {
                    query_cfg.conditions.insert("CritRecently".into(), true);
                }
                if stat == "Rage" && name == "Multiplier:RageStack" {
                    query_cfg.conditions.insert("Combat".into(), true);
                    query_cfg.conditions.insert("CanGainRage".into(), true);
                }
                if matches!(
                    stat,
                    "FiringRate" | "DoubleProjectileChance" | "AftershockChance" | "AftershockHits"
                ) && let Some((hand, _)) = pobr_calc::calc::perform::main_hand_scope(self.env())
                {
                    query_cfg = hand;
                }
                if matches!(
                    stat,
                    "EffectiveMovementSpeedMod"
                        | "PresenceRadiusMetres"
                        | "PresenceRadius"
                        | "MovementSpeedMod"
                        | "ActionSpeedMod"
                        | "LightRadiusMod"
                        | "EffectiveLootRarityMod"
                ) || stat == "MovementSpeedWhileUsingSkill"
                    && !matches!(
                        name.as_str(),
                        "SkillMovementSpeed" | "MovementSpeedPenalty" | "UsableWhileMoving"
                    )
                {
                    query_cfg.flags = pobr_data::prelude::ModFlags::NONE;
                    query_cfg.keyword_flags = pobr_data::prelude::KeywordFlags::NONE;
                    query_cfg.skill_types = pobr_data::prelude::SkillTypes::NONE;
                    query_cfg.skill_name = None;
                }
                let (db, query_name) = match name.as_str() {
                    "EnemySelfSplitCount" => (&self.env().enemy.mod_db, "SelfSplitCount"),
                    "EnemyAlwaysPierceSelf" => (&self.env().enemy.mod_db, "AlwaysPierceSelf"),
                    "EnemySelfShockMagnitude" => (&self.env().enemy.mod_db, "SelfShockMagnitude"),
                    "EnemyAilmentMagnitude" => (&self.env().enemy.mod_db, "AilmentMagnitude"),
                    _ => (db, name.as_str()),
                };
                let cfg = &query_cfg;
                let names = [query_name];
                if stat == "DifferentCompanionAllowance" {
                    return SourceGroup {
                        totals: (
                            self.output()
                                .limit_views
                                .different_companion_allowance
                                .unwrap_or_default(),
                            0.0,
                            1.0,
                        ),
                        more_precision: None,
                        rows: db.evaluate_names_by_name(cfg, &names),
                        name,
                    };
                }
                if stat == "EffectiveLootRarityMod" && query_name == "LootRarity" {
                    let keep = pobr_calc::calc::sidebar::loot_rarity_filter(db, cfg);
                    let rarity = db.filtered(&keep);
                    return SourceGroup {
                        totals: (
                            rarity.sum_by_name(ModType::Base, cfg, &names),
                            rarity.sum_by_name(ModType::Inc, cfg, &names),
                            rarity.more_by_name(cfg, &names),
                        ),
                        more_precision: rarity.more_precision_for(query_name),
                        rows: db
                            .evaluate_names_by_name(cfg, &names)
                            .into_iter()
                            .map(|mut row| {
                                row.active &= keep(row.modifier);
                                row
                            })
                            .collect(),
                        name,
                    };
                }
                if matches!(
                    stat,
                    "EffectiveMovementSpeedMod"
                        | "MovementSpeedMod"
                        | "MovementSpeedWhileUsingSkill"
                ) && query_name == "MovementSpeed"
                    && db.flag(cfg, "MovementSpeedExclusive")
                {
                    let keep = pobr_calc::calc::sidebar::movement_speed_filter(db, cfg);
                    let movement = db.filtered(&keep);
                    return SourceGroup {
                        totals: (
                            movement.sum_by_name(ModType::Base, cfg, &names),
                            movement.sum_by_name(ModType::Inc, cfg, &names),
                            movement.more_by_name(cfg, &names),
                        ),
                        more_precision: movement.more_precision_for(query_name),
                        rows: db
                            .evaluate_names_by_name(cfg, &names)
                            .into_iter()
                            .map(|mut row| {
                                row.active &= keep(row.modifier);
                                row
                            })
                            .collect(),
                        name,
                    };
                }
                if stat == "AilmentThreshold" && query_name == "AilmentThreshold" {
                    return SourceGroup {
                        totals: self.stat_totals("AilmentThreshold"),
                        more_precision: db.more_precision_for(query_name),
                        rows: self.evaluated_stat_mods("AilmentThreshold"),
                        name,
                    };
                }
                SourceGroup {
                    totals: (
                        db.sum_by_name(ModType::Base, cfg, &names),
                        db.sum_by_name(ModType::Inc, cfg, &names),
                        db.more_by_name(cfg, &names),
                    ),
                    more_precision: db.more_precision_for(query_name),
                    rows: db.evaluate_names_by_name(cfg, &names),
                    name,
                }
            })
            .collect();
        let regen_stat = stat.strip_suffix("Recovery").unwrap_or(stat);
        let shared_regen =
            pobr_calc::calc::survivability::shared_regen_increase_names(db, &cfg, regen_stat);
        if !shared_regen.is_empty() {
            let keep =
                pobr_calc::calc::survivability::shared_regen_increase_filter(db, &cfg, regen_stat);
            for &name in shared_regen {
                let names = [name];
                groups.push(SourceGroup {
                    name: name.to_string(),
                    more_precision: None,
                    totals: (0.0, db.sum_where(ModType::Inc, &cfg, &names, &keep), 1.0),
                    rows: db
                        .evaluate_names_by_name(&cfg, &names)
                        .into_iter()
                        .filter(|row| row.modifier.mod_type == ModType::Inc)
                        .map(|mut row| {
                            row.active &= keep(row.modifier);
                            row
                        })
                        .collect(),
                });
            }
        }
        if stat == "EsRechargeRate" || stat == "LifeRecharge" {
            for &name in pobr_calc::calc::defence::es_recharge_increase_names(db, &cfg)
                .iter()
                .skip(1)
            {
                let names = [name];
                groups.push(SourceGroup {
                    name: name.to_string(),
                    more_precision: None,
                    totals: (0.0, db.sum_by_name(ModType::Inc, &cfg, &names), 1.0),
                    rows: db
                        .evaluate_names_by_name(&cfg, &names)
                        .into_iter()
                        .filter(|row| row.modifier.mod_type == ModType::Inc)
                        .collect(),
                });
            }
        }
        groups
    }

    fn derived_detail(&self, stat: &str) -> Option<DerivedDetail> {
        if let Some(detail) = self.output().combo_generation.detail(stat) {
            return Some(detail);
        }
        if let Some(detail) = self.output().volatility_events.detail(stat) {
            return Some(detail);
        }
        if let Some(detail) = self.output().charge_generation.detail(stat) {
            return Some(detail);
        }
        if let Some(terms) = self.env().utility_details.get(stat) {
            return Some(pobr_calc::calc::utility::derived(terms));
        }
        if let Some(terms) = &self.output().energy_trigger {
            if stat == "SkillTriggerRate" {
                let formula = if terms.events_per_trigger > 0.0 {
                    "round(min(EnergyEventRate / EventsPerTrigger, TriggerRateCap), 9)"
                } else {
                    "0 * EnergyEventRate"
                };
                let mut context = vec![
                    ("MaximumEnergy".into(), terms.maximum_energy),
                    ("EnergyPerTrigger".into(), terms.energy_per_trigger),
                    ("EnergyPerEvent".into(), terms.energy_per_event),
                    ("EnergyRefundHalfChance".into(), terms.refund_half_chance),
                ];
                if let Some(reason) = terms.missing_source {
                    context.push((reason.into(), 1.0));
                }
                return Some(DerivedDetail {
                    formula: formula.into(),
                    inputs: vec![
                        ("EnergyEventRate".into(), terms.events_per_second),
                        ("EventsPerTrigger".into(), terms.events_per_trigger),
                        ("TriggerRateCap".into(), terms.trigger_rate_cap),
                    ],
                    context,
                });
            }
            if stat == "TriggerRateCap" {
                return Some(DerivedDetail {
                    formula: "EnergyTriggerRateCap".into(),
                    inputs: vec![("EnergyTriggerRateCap".into(), terms.trigger_rate_cap)],
                    context: terms
                        .missing_source
                        .map_or_default(|reason| vec![(reason.into(), 1.0)]),
                });
            }
        }
        if DERIVED_STATS.contains(&stat) {
            return super::detail_views::derived_view(self, stat);
        }
        let out = self.output();
        let mut context = Vec::new();
        let (formula, inputs): (String, Vec<(String, f64)>) = match stat {
            "SkillTriggerRate" => (
                "ResolvedTriggerRate".into(),
                vec![("ResolvedTriggerRate".into(), out.skill_trigger_rate)],
            ),
            "TriggerRateCap" => (
                "ResolvedTriggerRateCap".into(),
                vec![("ResolvedTriggerRateCap".into(), out.trigger_rate_cap)],
            ),
            "Duration" if out.curse_never_expires => (
                "UnboundedCurseDuration".into(),
                vec![("UnboundedCurseDuration".into(), f64::INFINITY)],
            ),
            "Duration" | "DurationSecondary" | "AuraDuration" | "ReserveDuration" => {
                let env = self.env();
                if stat == "Duration"
                    && env.cfg.constants.poe_1_0_enemy_rules
                    && env
                        .cfg
                        .skill_types_contain(pobr_data::skill::SkillTypes::BANNER)
                {
                    let names = ["SkillGloryRequired"];
                    let db = &env.player.mod_db;
                    let base = db.sum_by_name(pobr_data::modifier::ModType::Base, &env.cfg, &names);
                    if base > 0.0 {
                        context.push((
                            "BannerGloryRequired".into(),
                            base * db.more_by_name(&env.cfg, &names),
                        ));
                    }
                }
                let t = pobr_calc::calc::skill_mechanics::duration_terms(
                    &self.env().player.mod_db,
                    &self.env().enemy.mod_db,
                    &self.env().cfg,
                    stat,
                );
                ("round(ceil(max(0, BaseDuration) * DurationModifier * DebuffExpiration / ServerTick) * ServerTick, 9)".into(), vec![("BaseDuration".into(),t.base), ("DurationModifier".into(),t.modifier), ("DebuffExpiration".into(),t.expiration), ("ServerTick".into(),t.tick)])
            }
            "ReqStr" | "ReqDex" | "ReqInt" => {
                let terms = pobr_calc::calc::skill_mechanics::attribute_requirement_terms(
                    &self.env().player.mod_db,
                    &self.env().cfg,
                );
                let i = match stat {
                    "ReqStr" => 0,
                    "ReqDex" => 1,
                    _ => 2,
                };
                let names = [
                    "SupportRequirement",
                    "ItemRequirement",
                    "WeaponRequirement",
                    "MeleeWeaponRequirement",
                    "GemRequirement",
                    "MeleeGemRequirement",
                ];
                (
                    format!("max(0, {})", names.join(", ")),
                    names
                        .into_iter()
                        .zip(terms[i])
                        .map(|(id, value)| (id.into(), value))
                        .collect(),
                )
            }
            "FireResistOverCap"
            | "ColdResistOverCap"
            | "LightningResistOverCap"
            | "ChaosResistOverCap" => {
                let input = pobr_calc::calc::perform::player_input(self.env());
                let (element, base) = match stat {
                    "FireResistOverCap" => ("Fire", input.base_fire_resistance),
                    "ColdResistOverCap" => ("Cold", input.base_cold_resistance),
                    "LightningResistOverCap" => ("Lightning", input.base_lightning_resistance),
                    _ => ("Chaos", 0.0),
                };
                let terms = pobr_calc::calc::offence::resolve_resistance(
                    &self.env().player.mod_db,
                    &self.env().cfg,
                    base,
                    element,
                    element != "Chaos",
                );
                (
                    "round(max(0, UncappedResistance - MaximumResistance), 9)".into(),
                    vec![
                        ("UncappedResistance".into(), terms.total),
                        ("MaximumResistance".into(), terms.uncapped_max),
                    ],
                )
            }
            "LifeLeechGainRate"
            | "ManaLeechGainRate"
            | "EnergyShieldLeechGainRate"
            | "LifeLeechGainPerHit"
            | "ManaLeechGainPerHit"
            | "EnergyShieldLeechGainPerHit" => {
                let resource = if stat.starts_with("Life") {
                    0
                } else if stat.starts_with("Mana") {
                    1
                } else {
                    2
                };
                let rate = usize::from(stat.ends_with("Rate"));
                let values = self.env().leech_gain_terms[rate][resource];
                (
                    "SustainedLeech + InstantLeech + GainOnHit".into(),
                    ["SustainedLeech", "InstantLeech", "GainOnHit"]
                        .into_iter()
                        .zip(values)
                        .map(|(id, value)| (id.into(), value))
                        .collect(),
                )
            }
            "EsRechargePerSecond" => (
                "EnergyShield * EsRechargeRate".into(),
                vec![
                    ("EnergyShield".into(), out.energy_shield),
                    ("EsRechargeRate".into(), out.es_recharge_rate),
                ],
            ),
            "LifeUnreservedPercent" | "ManaUnreservedPercent" | "SpiritUnreservedPercent" => {
                let (resource, pool, unreserved) = match stat {
                    "LifeUnreservedPercent" => ("Life", out.life, out.life_unreserved),
                    "ManaUnreservedPercent" => ("Mana", out.mana, out.mana_unreserved),
                    _ => ("Spirit", out.spirit, out.spirit_unreserved),
                };
                (
                    if pool > 0.0 {
                        format!("{resource}Unreserved / {resource} * 100")
                    } else {
                        format!("0 * {resource}")
                    },
                    vec![
                        (resource.into(), pool),
                        (format!("{resource}Unreserved"), unreserved),
                    ],
                )
            }
            "LifeUnreserved" => (
                "max(0, Life - LifeReserved)".into(),
                vec![
                    ("Life".into(), out.life),
                    ("LifeReserved".into(), out.life_reserved),
                ],
            ),
            "ManaUnreserved" => (
                "max(0, Mana - ManaReserved)".into(),
                vec![
                    ("Mana".into(), out.mana),
                    ("ManaReserved".into(), out.mana_reserved),
                ],
            ),
            "SpiritUnreserved" => (
                "Spirit - SpiritReserved".into(),
                vec![
                    ("Spirit".into(), out.spirit),
                    ("SpiritReserved".into(), out.spirit_reserved),
                ],
            ),
            "TotalNetRegen" => (
                "NetLifeRegen + NetManaRegen + NetEnergyShieldRegen + NetWardRegen".into(),
                vec![
                    ("NetLifeRegen".into(), out.net_life_regen),
                    ("NetManaRegen".into(), out.net_mana_regen),
                    ("NetEnergyShieldRegen".into(), out.net_energy_shield_regen),
                    ("NetWardRegen".into(), out.net_ward_regen),
                ],
            ),
            "NetLifeRegen"
            | "NetManaRegen"
            | "NetEnergyShieldRegen"
            | "NetWardRegen"
            | "TotalBuildDegen" => {
                let terms = pobr_calc::calc::recovery::net_recovery_terms(self.env());
                if stat == "TotalBuildDegen" {
                    (
                        "ResourceDrain + UseLoss + SelfDamage + Spending".into(),
                        vec![
                            ("ResourceDrain".into(), terms.direct_drain),
                            ("UseLoss".into(), terms.use_loss.iter().sum()),
                            ("SelfDamage".into(), terms.typed_loss),
                            ("Spending".into(), terms.costs.iter().sum()),
                        ],
                    )
                } else {
                    let (i, resource, recovered) = match stat {
                        "NetLifeRegen" => (0, "Life", out.life_regen_recovery),
                        "NetManaRegen" => (1, "Mana", out.mana_regen_recovery),
                        "NetEnergyShieldRegen" => {
                            (2, "EnergyShield", out.energy_shield_regen_recovery)
                        }
                        _ => (3, "Ward", out.ward_regen_recovery),
                    };
                    (
                        format!("{resource}RegenRecovery - Spending - SelfDamage - UseLoss"),
                        vec![
                            (format!("{resource}RegenRecovery"), recovered),
                            ("Spending".into(), terms.costs[i]),
                            (
                                "UseLoss".into(),
                                terms.use_loss.get(i).copied().unwrap_or(0.0),
                            ),
                            (
                                "SelfDamage".into(),
                                if i < 3 {
                                    terms.loss[i] - terms.costs[i] - terms.use_loss[i]
                                } else {
                                    0.0
                                },
                            ),
                        ],
                    )
                }
            }
            "AreaOfEffectRadiusMetres" => (
                "AoeRadius / 10".into(),
                vec![("AoeRadius".into(), out.aoe_radius)],
            ),
            "TotalEHP" => {
                let terms = self.ehp_terms()?;
                context.extend([
                    ("LifeRecoverable".into(), out.life_recoverable),
                    ("ManaUnreserved".into(), out.mana_unreserved),
                    (
                        "EnergyShieldRecoveryCap".into(),
                        out.energy_shield_recovery_cap,
                    ),
                    ("Ward".into(), out.ward),
                ]);
                (
                    if terms.enemy_damage_in <= 0.0 {
                        "0 * EnemyDamage"
                    } else {
                        "round(NumberOfMitigatedHits * EnemyDamage / (1 - NotHitChance / 100), 9)"
                    }
                    .into(),
                    vec![
                        ("NumberOfMitigatedHits".into(), terms.mitigated_hits),
                        ("EnemyDamage".into(), terms.enemy_damage_in),
                        ("NotHitChance".into(), terms.not_hit_chance),
                    ],
                )
            }
            _ => {
                let mut cost = None;
                for (i, resource) in ["Mana", "Life", "ES", "Rage", "Ward"]
                    .into_iter()
                    .enumerate()
                {
                    for percent in [false, true] {
                        let suffix = if percent { "Percent" } else { "" };
                        if stat == format!("{resource}{suffix}PerSecondCost") {
                            let costs = pobr_calc::calc::skill_mechanics::resource_costs(
                                &self.env().player.mod_db,
                                &self.env().cfg,
                            );
                            cost = Some((
                                format!(
                                    "round({resource}{suffix}Cost * CostUseRate + ContinuousCost, 9)"
                                ),
                                vec![
                                    (
                                        format!("{resource}{suffix}Cost"),
                                        if percent {
                                            costs.percent[i]
                                        } else {
                                            costs.upfront[i]
                                        },
                                    ),
                                    (
                                        "CostUseRate".into(),
                                        pobr_calc::calc::perform::resource_cost_use_rate(
                                            self.env(),
                                        ),
                                    ),
                                    (
                                        "ContinuousCost".into(),
                                        if percent {
                                            costs.percent_per_second[i]
                                        } else {
                                            costs.per_second[i]
                                        },
                                    ),
                                ],
                            ));
                        }
                    }
                }
                cost?
            }
        };
        Some(DerivedDetail {
            formula,
            inputs,
            context,
        })
    }
}
