//! Execution coverage by aggregation mode and recipient. Runtime prerequisites
//! (active skill, weapons, scenario inputs) are checked when routing actors.
use super::{
    AdaptationStat, AggMode as M, FlagId as F, ModKey, NamedBuff, ProjectileStat, ScenarioVar as V,
    TagMask as T, TargetSel, dsl,
};
use crate::types::DamageType;

impl ModKey {
    pub fn is_executed_on(self, target: TargetSel, mode: M, req: T) -> bool {
        use TargetSel::*;
        // Only the exact offering scope has consumers. Combined offering masks remain unsupported.
        if req == T::OFFERING {
            return mode == M::Inc
                && matches!(
                    (target, self),
                    (
                        Player,
                        Self::SkillDuration | Self::AreaOfEffect | Self::BuffEffect
                    ) | (Minion, Self::Life)
                );
        }
        if req.intersects(T::UNMODELED_TAGS) || !self.accepts_mode(target, mode, req) {
            return false;
        }
        let ground_actor = matches!(target, Player | SupportedSkill | Minion);
        match self {
            Self::Unmodeled | Self::FlaskChargeOnKillChance | Self::Flag(F::FlaskAlwaysActive) => {
                return false;
            }
            Self::AilmentEffect if mode == M::Base => return false,
            Self::GroundRadius | Self::GroundDuration if mode == M::Base => {
                return ground_actor && req == T::FREEZE;
            }
            Self::GroundRadius => return false,
            Self::GroundDuration if req == T::JAGGED_GROUND => {
                return target == Player && mode == M::Inc;
            }
            Self::GroundDuration => {
                return ground_actor && matches!(mode, M::Inc | M::More) && req == T::NONE;
            }
            Self::GroundRadiusGrowthPerSec | Self::GroundRadiusGrowthMax => {
                return ground_actor && mode == M::Base && req == T::NONE;
            }
            Self::Flag(F::GroundCannotTrigger) => return ground_actor && req == T::NONE,
            Self::LocalWeaponPurifyPct => {
                return target == SelfItem && mode == M::Base && req == T::NONE;
            }
            Self::CorruptedBloodOnHitPct => {
                return mode == M::Base
                    && matches!(
                        (target, req),
                        (SelfItem, T::PHYS | T::ATTACK) | (Player, T::ATTACK)
                    );
            }
            Self::ExplodeOnKill(pct) => {
                return mode == M::Base
                    && match target {
                        Player | SupportedSkill | BuffOwner | Minion => matches!(
                            (pct, req),
                            (10, T::PHYS | T::FIRE) | (25, T::CHAOS) | (100, T::PHYS)
                        ),
                        AlliesInPresence => pct == 25 && req == T::CHAOS,
                        _ => false,
                    };
            }
            _ => {}
        }
        match target {
            Player | SupportedSkill | BuffOwner => self.player_effect(target, mode, req),
            Minion => self.minion_effect(mode, req),
            SelfItem => self.local_effect(mode, req),
            Shade => dsl::SHADE_RULES
                .iter()
                .any(|&(_, key, (m, _), tag)| (self, mode, req) == (key, m, tag)),
            Enemy => match self {
                Self::CritMult => req == T::NONE && matches!(mode, M::Inc | M::More),
                Self::KnockbackDistance => {
                    req == T::ACTIVE_BLOCK && matches!(mode, M::Inc | M::More)
                }
                Self::Damage
                | Self::EnemyDamageTaken
                | Self::EnemyResist
                | Self::EnemyExpiry
                | Self::EnemyThreshold => true,
                _ => false,
            },
            AlliesInPresence => {
                self == Self::Flag(F::GrantUnholyMight)
                    || self == Self::Damage
                        && mode == M::Base
                        && DamageType::ALL
                            .into_iter()
                            .any(|d| req == T::ATTACK | T::element_req(d))
                    || dsl::presence_fields()
                        .any(|(key, m, tag, _)| (self, mode, req) == (key, m, tag))
            }
        }
    }

    fn accepts_mode(self, target: TargetSel, mode: M, req: T) -> bool {
        if matches!(self, Self::Flag(_)) {
            return mode == M::Flag;
        }
        match mode {
            M::Flag => false,
            M::Cap => self == Self::MaxBlock,
            M::Total => {
                target == TargetSel::Player
                    && matches!(
                        self,
                        Self::Armour
                            | Self::Evasion
                            | Self::EnergyShield
                            | Self::Adaptation(AdaptationStat::Max)
                    )
            }
            M::Override => match self {
                Self::AilmentDuration => target == TargetSel::Player && req == T::BLEED,
                Self::BuffDuration => req == T::WITHER,
                Self::CrossbowBolts
                | Self::EnergyShield
                | Self::BaseCritChance
                | Self::MaxResist
                | Self::MaxBlock
                | Self::MaxEvade
                | Self::MaxPhysDamageReduction
                | Self::MaxAilmentMagnitude
                | Self::ArmourDefendPct
                | Self::Adaptation(AdaptationStat::Max) => true,
                _ => false,
            },
            M::Base | M::Inc | M::More | M::GroupedMore(_) => true,
        }
    }

    fn minion_effect(self, mode: M, req: T) -> bool {
        let ignite = || {
            req != T::NONE
                && (T::MINION | T::COMPANION | T::FIRE | T::IGNITE.ailment_ctx()).contains(req)
        };
        match self {
            Self::Flag(F::Contributes | F::CannotContribute) => {
                req.intersects(T::FREEZE | T::CHILL | T::POISON)
            }
            Self::OnHitChance => dsl::MINION_HIT_CHANCES
                .iter()
                .any(|&(kind, _)| req.contains(kind)),
            Self::OnKillChance => req.contains(T::ONSLAUGHT),
            Self::AilmentEffect => req.contains(T::CHILL) || ignite(),
            Self::AilmentFaster => matches!(mode, M::Inc | M::More) && ignite(),
            Self::AilmentChance => req.contains(T::POISON),
            Self::ManaRegen => matches!(mode, M::Base | M::Inc) && req == T::NONE,
            Self::StunThreshold | Self::AilmentThreshold => mode == M::Inc && req == T::NONE,
            Self::SelfAilmentDuration => mode == M::Inc && req == T::AILMENT,
            Self::RecoveryRate => req.contains(T::LIFE),
            Self::GainOnHit => mode == M::Base && (req == T::RAGE || req == (T::MELEE | T::RAGE)),
            Self::ArmourBreakAmount => matches!(mode, M::Base | M::Inc | M::More) && req == T::NONE,
            Self::ArmourBreakFromDamage => {
                mode == M::Base
                    && (req == T::NONE
                        || DamageType::ALL.into_iter().any(|d| {
                            let element = T::element_req(d);
                            req == element || req == (T::MINION | element)
                        }))
            }
            Self::MinionInstabilityPct => mode == M::Base && req == (T::MINION | T::FIRE | T::AREA),
            Self::Flag(F::CannotBuild) => [
                T::STUN,
                T::PIN,
                T::ELECTROCUTE,
                T::CHILL,
                T::FREEZE,
                T::POISON,
                T::IGNITE,
            ]
            .into_iter()
            .any(|kind| kind.ailment_ctx().contains(req)),
            Self::Flag(F::GrantOnslaught) => matches!(req, T::MINION | T::COMPANION),
            Self::DamageMax => mode == M::More && req == T::PHYS,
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
            | Self::Flag(
                F::DealNoElementalDamage
                | F::GrantUnholyMight
                | F::DealNoChaosDamage
                | F::CannotCrit
                | F::MeleeSplash
                | F::CullingStrike
                | F::GainAllAsColdInstead,
            ) => true,
            _ => false,
        }
    }

    fn local_effect(self, mode: M, req: T) -> bool {
        match self {
            Self::LocalWeaponPhysPct
            | Self::LocalBaseSplit(_)
            | Self::LocalWeaponAttackSpeedPct
            | Self::LocalWeaponCritPct
            | Self::LocalWeaponCritFlat
            | Self::LocalWeaponAccuracy
            | Self::LocalWeaponCritMult
            | Self::LocalBleedChance
            | Self::LocalWeaponRallyPct
            | Self::ArmourBreakAmount
            | Self::ArmourBreakFromDamage
            | Self::PhysicalLeech
            | Self::Penetration
            | Self::OnKillChance
            | Self::OnHitChance
            | Self::GainOnHit
            | Self::Flag(
                F::LocalWeaponNoPhys
                | F::AlwaysHit
                | F::AlwaysFreeze
                | F::AlwaysIgnite
                | F::MinOrMaxDamage
                | F::NoAccuracyPenalty,
            ) => true,
            Self::MeleeRange => matches!(mode, M::Base | M::Inc),
            Self::Buildup => mode == M::Inc && req == (T::STUN | T::ATTACK),
            Self::Projectile(ProjectileStat::ChainChance) => mode == M::Base && req == T::ATTACK,
            Self::ImpalesOnHit => mode == M::Base,
            Self::AncestralInterval | Self::VampiricBoostInterval => {
                mode == M::Base && req == T::STRIKE
            }
            Self::Flag(F::LuckyDamage) => req == T::ATTACK,
            Self::MovementPenalty => mode == M::More && req == T::READIED_STANCE,
            Self::IgniteSpreadRadius => mode == M::Base && req == T::IGNITE,
            Self::AilmentDuration => {
                (mode == M::Inc && req == (T::STUN | T::ATTACK))
                    || (mode == M::More && req == (T::ATTACK | T::IGNITE))
            }
            _ => false,
        }
    }

    fn player_effect(self, target: TargetSel, mode: M, req: T) -> bool {
        let player = target == TargetSel::Player;
        let player_or_skill = matches!(target, TargetSel::Player | TargetSel::SupportedSkill);
        let base = |tag| mode == M::Base && req == tag;
        let scaled = matches!(mode, M::Inc | M::More);
        match self {
            Self::SelfImmunity => req != T::NONE,
            Self::ReservationEfficiency => !req.contains(T::MANA),
            Self::ExtraVolleyChance(size) => matches!(size, 2 | 8),
            Self::BuffEffect => {
                scaled
                    && req.intersects(
                        T::RAGE
                            | T::DAZE
                            | T::WASTING
                            | T::ARCHON
                            | T::ARCANE_SURGE
                            | T::UNHOLY_MIGHT
                            | T::DEFILER
                            | T::SHAPESHIFT,
                    )
            }
            Self::FlaskRecovery
            | Self::FlaskRecoveryRate
            | Self::CharmUtility
            | Self::SandDiskArea
            | Self::SandDiskTravel
            | Self::LightRadius
            | Self::JaggedGroundEffect => scaled,
            Self::CurseEffect => player && mode == M::Inc && req == T::CURSE,
            Self::CursePacifyPct | Self::CursePacifyImmunity | Self::HexTransferTargets => {
                player_or_skill && base(T::CURSE)
            }
            Self::CriticalWeaknessOnHit | Self::CorpseConsumeRadius | Self::MaxCorpsesPerUse => {
                player_or_skill && base(T::NONE)
            }
            Self::StormBaseSpeed => player_or_skill && base(T::STORM),
            Self::StormSpeed => player_or_skill && scaled && req == T::STORM,
            Self::InstantReloadChance => player_or_skill && base(T::CROSSBOW),
            Self::CrossbowAmmoConserveChance => player_or_skill && base(T::ATTACK | T::CROSSBOW),
            Self::GuardDuration | Self::BuriedBladeTriggerLimit | Self::JoltDamageTaken => {
                base(T::NONE)
            }
            Self::GuardOnBlockPct
            | Self::DelayedHitDamagePct
            | Self::OverkillSplashPct
            | Self::ArmourBreakOnHeavyStunPct => player && base(T::NONE),
            Self::CharmManaDrainPct => player && base(T::CHARM),
            Self::StackLimit(
                V::MountainTeachings
                | V::JadeStacks
                | V::ValourStacks
                | V::PuppetMasterStacks
                | V::SharpenedBladesStacks
                | V::VolatilePowerStacks
                | V::DefilerStacks,
            ) => base(T::NONE),
            Self::StackInterval(V::JadeStacks | V::ValourStacks | V::DefilerStacks)
            | Self::StackGain(
                V::ValourStacks
                | V::DaressosDanceStacks
                | V::FearIncarnateStacks
                | V::PuppetMasterStacks
                | V::VolatilePowerStacks
                | V::DefilerStacks,
            )
            | Self::StackLoss(V::DaressosDanceStacks | V::DefilerStacks) => player && base(T::NONE),
            Self::StackLimit(_)
            | Self::StackInterval(_)
            | Self::StackGain(_)
            | Self::StackLoss(_) => false,
            Self::NamedBuffDuration(NamedBuff::OverflowingChalice) => {
                player_or_skill && base(T::NONE)
            }
            Self::NamedBuffDuration(_) => player && base(T::NONE),
            Self::Adaptation(stat) => {
                player
                    && req == T::NONE
                    && match stat {
                        AdaptationStat::Max => matches!(mode, M::Override | M::Total),
                        AdaptationStat::Duration => matches!(mode, M::Base | M::Inc),
                        _ => mode == M::Base,
                    }
            }
            Self::PoisonReapplyChance => player && base(T::POISON),
            Self::PuppetMasterEffect | Self::PuppetMasterDuration => {
                player && scaled && req == T::NONE
            }
            Self::GloryConsumedAttackPct | Self::ExcessHitToCritPct => player && base(T::ATTACK),
            Self::WeaponItemAccuracyToPhysPct => player && base(T::ATTACK | T::WEAPON),
            Self::RedbladePowerThreshold | Self::WarcryCorpseExplodePct => {
                player && base(T::WARCRY)
            }
            Self::MaimAfterUnpinSeconds => player && base(T::PIN),
            Self::FreeSelfSpellInterval => player && base(T::SPELL),
            Self::ParryDamage | Self::CascadeSideArea => mode == M::Inc,
            Self::SandDiskDamage => mode == M::More,
            Self::JaggedGroundChance => base(T::SLAM),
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
            | Self::DoubleProjectilesChance => mode == M::Base,
            Self::PhysArmourBonus => player && mode == M::Base && matches!(req, T::PHYS | T::ELEM),
            Self::Flag(
                F::SimultaneousWhenAmbushing
                | F::BleedEffectToBloodGround
                | F::EvasionAlsoReducesPhys
                | F::MoveSpeedToEsRecharge,
            ) => req == T::NONE,
            Self::Flag(F::FasterBurnAppliesToSpread) => req == T::IGNITE,
            Self::Flag(F::BoneSpellConsumesDefiler) => player && req == (T::BONE | T::SPELL),
            Self::Flag(
                F::LifeRecoupAlsoAppliesToEs
                | F::CannotBeLightStunnedByDeflected
                | F::ChillingGroundOnFreeze
                | F::NoInherentRageLoss
                | F::CrossFlaskRecovery
                | F::BlindedEnemiesNoDamagingAilments
                | F::LightRadiusToIgniteMagnitude
                | F::LightRadiusToAreaOfEffect,
            ) => player_or_skill && req == T::NONE,
            Self::Flag(F::CursesIgnoreHexproof) => player && req == T::CURSE,
            Self::Flag(F::ExposureNeverExpires) => player && req == T::EXPOSURE,
            Self::Flag(F::CritIgnoreEnemyRes) => matches!(req, T::ELEM | T::LIGHTNING),
            Self::Flag(
                F::WarcryInflictsBlind | F::TacticianTotemAuras | F::DoubleAdaptationEffect,
            ) => player && req == T::NONE,
            Self::Flag(F::ReflectBlind | F::SelfBlind | F::InvertSelfBlind) => {
                player && req == T::BLIND
            }
            _ => true,
        }
    }
}
