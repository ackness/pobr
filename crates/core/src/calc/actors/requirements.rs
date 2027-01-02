//! Value, source and skill requirements for actor modifiers.
use super::{ActorBuildCtx, PacketScope, is_aura_skill, slot_val};
use crate::calc::{ACTION_MOVEMENT, PKT_ACTIVE, is_pos_finite, skill_charges};
use crate::plugins::Action;
use crate::resolve::has_ci;
use crate::rules::{
    AdaptationStat, AggMode, BoundEffect, Charge, EffectOp, FlagId as F, ModKey as K, NamedBuff,
    ScenarioVar as V, TagMask as T, TargetSel,
};
use crate::{SlotKind, StatSlot, UnitKind};

impl ActorBuildCtx<'_> {
    /// These checks take precedence over broader minion and ailment handling.
    pub(super) fn support_requirement(&self, key: K, is_src: bool, v0: f64) -> Option<bool> {
        let (build, ctx) = (self.build, self.ctx);
        Some(match key {
            K::CriticalWeaknessOnHit => build.can_hit() && v0 > 0.,
            K::CursePacifyPct | K::CursePacifyImmunity => {
                is_src
                    && v0 > 0.
                    && ctx.matches(T::CURSE, T::AURA)
                    && !is_aura_skill(build, self.pack)
            }
            K::HexTransferTargets => is_src && v0 > 0. && ctx.contains(T::CURSE),
            K::StormBaseSpeed => is_src && v0 > 0. && ctx.contains(T::STORM),
            K::StormSpeed => is_src && ctx.contains(T::STORM),
            K::Flag(F::StormSpawnsAtCaster | F::StormTargetsLocation) => {
                is_src && v0 == 1. && ctx.contains(T::STORM)
            }
            K::Flag(F::NovaTargetsLocation) => is_src && v0 == 1. && ctx.contains(T::NOVA),
            K::CorpseConsumeRadius | K::MaxCorpsesPerUse => {
                is_src
                    && v0 > 0.
                    && !["Aura", "UsedByProxy", "Persistent", "Triggered"]
                        .iter()
                        .any(|t| has_ci(&build.active_skill_types, t))
            }
            _ => return None,
        })
    }

    /// Additional requirements for a key after ordered scope and diagnostic checks.
    pub(super) fn check_key_applicability(
        &self,
        scope: PacketScope,
        bound: &BoundEffect,
        v0: f64,
        roll: f64,
    ) -> bool {
        let EffectOp::Mod {
            target,
            key,
            mode,
            unit,
            req,
            exc,
            ..
        } = bound.op
        else {
            unreachable!()
        };
        let (build, ctx) = (self.build, self.ctx);
        let is_src = scope.is_src;
        let active = scope.pkt_flags & PKT_ACTIVE != 0;
        let supported = target == TargetSel::SupportedSkill;
        let local = target == TargetSel::SelfItem;
        let has_type = |ty| has_ci(&build.active_skill_types, ty);
        let has_range = |slot| {
            build
                .weapons
                .iter()
                .any(|w| w.slot == slot && w.base_range_dm > 0)
        };
        let variable_projectiles = || {
            ctx.matches(req | T::PROJECTILE_NUMBER, T::FIXED_PROJECTILES) && !build.deals_no_damage
        };
        let from_source = |key, tags| self.has_mod(key, tags, Some(&bound.instance_id));
        match key {
            K::RerollCritLoss => self.reroll_crit_loss_pct(scope, v0).is_some(),
            K::ItemChargesOnKill | K::DelayedItemChargesOnKill => {
                is_src
                    && scope.to_p
                    && !scope.to_m
                    && v0 > 0.
                    && build.skill_level.is_some()
                    && build.can_hit()
                    && has_type("Hit")
            }
            K::Flag(F::CannotConsumeInfusion) => {
                is_src
                    && v0 == 1.
                    && (build
                        .skill_costs
                        .as_ref()
                        .is_some_and(|c| c.infusion.is_some())
                        || self.has_mod(K::InfusionUse, T::SPELL, None))
            }
            K::WildshardsPerCast | K::ExtraVolleyChance(8) => variable_projectiles(),
            K::BaseProjectiles | K::ExtraProjectiles if req == T::NONE => {
                ctx.contains(T::PROJECTILE_NUMBER)
            }
            K::ExtraProjectiles if supported && req == T::PROJECTILE => {
                is_src && v0 == 1. && variable_projectiles()
            }
            K::HitDamage if supported && req == (T::SLAM | T::FISSURE) => {
                is_src && v0 >= 0. && build.can_hit() && ctx.matches(req, exc) && self.limited
            }
            K::MeleeRange if supported && req == T::MAIN_HAND => {
                is_src
                    && v0 > 0.
                    && !build.deals_no_damage
                    && build.spell_base.is_none()
                    && build.attack_base.is_none()
                    && ctx.matches(req, exc)
                    && has_range(SlotKind::WeaponMain)
            }
            K::ProjectileSpeed | K::ProjectileSpeedFromCast if mode != AggMode::Inc => {
                ctx.contains(T::PROJECTILE_SPEED)
            }
            K::AilmentDuration if local => scope.has_weapon && !scope.is_squire_pkt,
            K::AilmentDuration if matches!(req, T::IGNITE | T::CHILL) => {
                // The default physical attack alone establishes no enemy ailment window.
                !build.deals_no_damage
                    && (build
                        .scenario
                        .enemy_ailment_threshold
                        .is_some_and(|v| v > 0.)
                        || (build.base_ignite_dps > 0. && req == T::IGNITE))
            }
            K::ChargeRetention | K::ChargeDoubleEffect => {
                let kinds = match key {
                    K::ChargeDoubleEffect if is_src => self.main_double_charges,
                    K::ChargeDoubleEffect => self.global_double_charges,
                    _ if is_src => skill_charges(build, self.action),
                    _ if self.regulation => T::POWER | T::FRENZY | T::ENDURANCE,
                    _ => self.charge_types,
                };
                kinds != T::NONE && kinds.matches(req, exc)
            }
            K::Flag(F::IgnoreInsufficientMana) | K::ManaCostRefund if supported => {
                build.skill_costs.is_some()
            }
            K::UseThreshold if req == T::MANA => v0 == 100.,
            K::UseThreshold if req == T::LIFE => roll > 0.,
            K::RearmChance if is_src => ctx.matches(req, exc) && v0 > 0.,
            K::IgniteSpreadRadius if local => !scope.is_squire_pkt && v0 == 1.,
            K::MovementPenalty if local => {
                !scope.is_squire_pkt
                    && v0.is_finite()
                    && v0 != 0.
                    && v0 > -100.
                    && self
                        .pack
                        .and_then(|p| p.primary_skill_set("ReadiedStancePlayer"))
                        .is_some_and(|s| s.constant(ACTION_MOVEMENT) < 0.)
            }
            K::IgniteSpreadRadius if is_src => {
                (build.can_hit() || build.base_ignite_dps > 0.) && v0 > 0.
            }
            K::OnUseResourceLoss if is_src => {
                !["Persistent", "HasReservation", "Triggered"]
                    .iter()
                    .any(|t| has_type(t))
                    && v0 > 0.
            }
            K::Flag(F::MinOrMaxDamage) => !scope.is_squire_pkt && roll == 1.,
            K::Flag(F::LuckyDamage) if local => !scope.is_squire_pkt && roll == 1.,
            K::CorruptedBloodOnHitPct if local || target == TargetSel::Player => {
                !scope.is_squire_pkt && (local || !is_src) && is_pos_finite(roll)
            }
            K::PhysicalLeech
            | K::ArmourBreakAmount
            | K::ArmourBreakFromDamage
            | K::Buildup
            | K::ImpalesOnHit
            | K::Flag(F::AlwaysFreeze | F::AlwaysIgnite)
                if local =>
            {
                !scope.is_squire_pkt
            }
            K::MeleeRange if local => !scope.is_squire_pkt && has_range(scope.slot),
            K::ManaWaveRegenPct => {
                active && roll > 0. && build.minion.as_ref().is_some_and(|m| m.mana_wave.is_some())
            }
            K::AccuracyPerCritBonus => v0 > 0.,
            K::RevivalSpeed | K::MinionReviveRecovery => self.revival.is_some() && !is_src,
            K::LocalWeaponRallyPct if local => !scope.is_squire_pkt && roll > 0.,
            K::LocalWeaponPurifyPct if local => !scope.is_squire_pkt && roll >= 0.,
            K::BuriedBladeTriggerLimit => {
                v0 >= 1.
                    && v0.fract() == 0.
                    && (!is_src
                        || has_type("CreatesBuriedBlades")
                        || has_type("BuriedBlade")
                        || (!build.deals_no_damage
                            && ctx.matches(T::SLAM, T::TOTEM | T::TRIGGERED | T::PROXY)))
            }
            K::JaggedGroundChance => {
                is_pos_finite(roll)
                    && (!is_src
                        || (!build.deals_no_damage
                            && ctx.contains(T::SLAM)
                            && !has_type("CannotCreateJaggedGround")))
            }
            K::Flag(F::DoubleAdaptationEffect) => !is_src && (v0 == 0. || v0 == 1.),
            K::Adaptation(AdaptationStat::Duration) if mode == AggMode::Base => is_pos_finite(roll),
            K::NamedBuffDuration(NamedBuff::OverflowingChalice) => {
                is_src
                    && is_pos_finite(roll)
                    && build.skill_cooldown_ms.is_some_and(is_pos_finite)
                    && !has_type("Triggered")
                    && !has_type("UsedByProxy")
                    && build.trigger_group.is_none()
            }
            K::ExcessHitToCritPct
            | K::WeaponItemAccuracyToPhysPct
            | K::PoisonReapplyChance
            | K::FreeCharmChance
            | K::StackGain(V::DefilerStacks)
            | K::StackLoss(V::DefilerStacks) => !is_src && is_pos_finite(roll),
            K::StackLimit(V::DefilerStacks) => !is_src,
            K::Flag(F::BoneSpellConsumesDefiler) => !is_src && (roll == 0. || roll == 1.),
            K::Adaptation(AdaptationStat::GainOnHit)
            | K::NamedBuffDuration(_)
            | K::StackGain(_)
            | K::StackLoss(_)
            | K::StackInterval(V::ValourStacks)
            | K::GloryConsumedAttackPct
            | K::RedbladePowerThreshold
            | K::WarcryCorpseExplodePct
            | K::OverkillSplashPct
            | K::MaimAfterUnpinSeconds
            | K::FreeSelfSpellInterval => is_pos_finite(roll),
            K::ExplodeOnKill(_) if target == TargetSel::Minion || (scope.to_m && !scope.to_p) => {
                self.has_minion_target(true, is_src) && roll > 0.
            }
            K::ExplodeOnKill(_) => roll > 0.,
            K::KnockbackLimit => {
                is_src
                    && v0 > 0.
                    && build.can_hit()
                    && (from_source(K::KnockbackDistance, T::NONE)
                        || from_source(K::OnHitChance, T::KNOCKBACK))
            }
            K::CrossbowAmmoConserveChance if is_src => {
                ctx.matches(T::ATTACK | T::CROSSBOW, T::GRENADE)
            }
            K::LightningArrowTargets => {
                active && v0 > 0. && v0.fract() == 0. && ctx.matches(req, exc)
            }
            K::ObjectHitLimit => {
                // Spectral bells have their own durability, but the equipment
                // modifier explicitly applies to Tempest Bells only.
                roll.fract() == 0.
                    && ((active && roll > 0.)
                        || (!is_src && target == TargetSel::Player && has_type("IsTempestBell")))
            }
            K::CorpseRetention => {
                matches!(self.action, Some(Action::Cores(_) | Action::Ritual(_)))
            }
            K::StackInterval(V::DefilerStacks)
            | K::Flag(
                F::GrantExecutioner
                | F::DestroyOnKill
                | F::BleedEffectToBloodGround
                | F::FasterBurnAppliesToSpread
                | F::LoseRageAtMaximum
                | F::WarcryInflictsBlind
                | F::ChillingGroundOnFreeze
                | F::NoInherentRageLoss
                | F::CrossFlaskRecovery
                | F::BlindedEnemiesNoDamagingAilments
                | F::LightRadiusToIgniteMagnitude,
            ) => !is_src && v0 == 1.,
            K::Flag(F::LightRadiusToAreaOfEffect) => {
                is_src
                    && v0 == 1.
                    && has_type("Area")
                    && build.selected_skill_id() == Some("RadiancePlayer")
            }
            K::ImmobiliseThreshold => !is_src && roll > 0. && roll <= 100.,
            K::MinionDeathManaRecoupPct => {
                is_src
                    && is_pos_finite(roll)
                    && has_type("Persistent")
                    && has_type("CreatesMinion")
                    && self.active_skill_revives()
            }
            K::Charge(Charge::RandomOnMaxRage) => !is_src && v0 > 0.,
            K::RageRetention => self.has_mod(
                K::UseThreshold,
                T::RAGE,
                is_src.then_some(&bound.instance_id),
            ),
            K::AncestralInterval
            | K::AncestralUses
            | K::BoostsOnParry
            | K::ParryBoostCooldown
            | K::ParryBoostDuration => is_src && ctx.matches(req, exc),
            K::WallLength | K::Flag(F::WallOnFissure) => {
                matches!(self.action, Some(Action::Wall(_))) && ctx.matches(req, exc)
            }
            K::DecayConsumption | K::DecayBonusDps => {
                is_src && from_source(K::Damage, T::DOT | T::CHAOS)
            }
            K::Damage if unit == UnitKind::PerMinute => active && roll >= 0.,
            K::Damage | K::ExposureDuration if is_src && req == T::WARCRY => {
                build.can_hit() && ctx.matches(req, exc)
            }
            K::BaseFissures | K::ExtraFissures if is_src => ctx.matches(req, exc),
            _ => self.skill_requirement(target, key, is_src, roll, &bound.slot_values),
        }
    }

    fn skill_requirement(
        &self,
        target: TargetSel,
        key: K,
        is_src: bool,
        roll: f64,
        slots: &[StatSlot],
    ) -> bool {
        let (build, ctx) = (self.build, self.ctx);
        let has_type = |ty| has_ci(&build.active_skill_types, ty);
        let slot_v = |i| slot_val(slots, i);
        match key {
            K::DefaultStanceAttackTime => is_src && ctx.contains(T::BEAR) && slot_v(0) >= 0.,
            K::SandDiskFinalArea => is_src && build.is_sand_disk,
            K::SandDiskArmourBreak => {
                is_src && roll > 0. && (build.is_sand_disk || has_type("CreatesSandDisk"))
            }
            K::StealthDarknessGain => is_src && roll > 0. && has_type("GrantsStealth"),
            K::BuriedBladeLimit if target == TargetSel::SupportedSkill => {
                is_src && has_type("CreatesBuriedBlades")
            }
            K::BuriedBladeFontRadius => {
                is_src && (has_type("CreatesBuriedBlades") || has_type("BuriedBlade")) && roll > 0.
            }
            K::SpellCascadesPerSide | K::CascadeSideArea => {
                is_src && ctx.contains(T::SPELL | T::CASCADABLE)
            }
            K::VampiricBoostInterval | K::Flag(F::VampiricBoost) => {
                is_src && ctx.contains(T::STRIKE)
            }
            K::SharpenedBladesDuration | K::StackLimit(V::SharpenedBladesStacks) => {
                is_src && ctx.contains(T::MELEE) && slot_v(1) > 0. && slot_v(2) > 0.
            }
            K::ElementalGroundGainPct => {
                is_src && has_type("InteractsWithElementalGround") && roll > 0.
            }
            K::FrenzyOnParryConsume => is_src && build.can_hit() && slot_v(0) > 0.,
            K::Flag(F::ProjectileNova) => ctx.contains(T::PROJECTILE) && slot_v(0) == 1.,
            K::Flag(F::SimultaneousWhenAmbushing) => is_src && roll == 1.,
            K::Flag(
                F::ChainingLightning
                | F::CannotApplyParried
                | F::SkillCannotBeStunned
                | F::CannotGainRageDuringUse,
            ) => is_src && slot_v(0) == 1.,
            K::Flag(F::IgnoresProximityShield) => is_src && build.can_hit() && slot_v(0) == 1.,
            K::Flag(F::SandsOfTime) => {
                slot_v(0) == 1.
                    && slot_v(1) == 1.
                    && build
                        .scenario
                        .vars
                        .get(&V::SecondsSinceSandsOfTime)
                        .is_some_and(|t| t.is_finite() && *t >= 0.)
            }
            K::Flag(F::InfiniteInfusionPickupRange) => {
                is_src && has_type("GeneratesInfusion") && slot_v(0) == 1.
            }
            _ => true,
        }
    }
}
