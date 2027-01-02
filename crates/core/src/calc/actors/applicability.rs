//! Ordered checks that can deactivate, skip, or reject an actor modifier.
use super::{
    ActorBuildCtx, Applicability,
    Applicability::{Allow, Inactive, Reject, Skip},
    ArchonGrants, PacketScope, is_temp_minion_set, slot_val,
};
use crate::calc::{PKT_ACTIVE, PKT_MINION, buffs, is_pos_finite, minions};
use crate::plugins::Action;
use crate::resolve::has_ci;
use crate::rules::{
    BoundEffect, ConditionKey, EffectOp, FlagId as F, ModKey as K, ModTag, ProjectileStat as P,
    ScenarioVar as V, TagMask as T, TargetSel,
};

const UNEXECUTED: Applicability = Reject("unexecuted_mod_key");

impl ActorBuildCtx<'_> {
    /// Packet-wide conditions take precedence over each key's own requirements.
    pub(super) fn check_mod_applicability(
        &self,
        scope: PacketScope,
        bound: &BoundEffect,
        roll: f64,
        archon: &mut Option<ArchonGrants>,
        tactician_buff: &mut Option<String>,
    ) -> Applicability {
        let EffectOp::Mod {
            target,
            key,
            req,
            exc,
            ref tags,
            ..
        } = bound.op
        else {
            unreachable!()
        };
        let v0 = slot_val(&bound.slot_values, 0);

        if key == K::JoltDamageTaken && (v0 != 1. || !is_pos_finite(roll)) {
            return Reject("invalid_skill_parameters");
        }
        if !is_pos_finite(roll) && tags.iter().any(|t| matches!(t, ModTag::InvPerStat { .. })) {
            return UNEXECUTED;
        }

        if req.intersects(T::OFFERING)
            || tags.contains(&ModTag::from(ConditionKey::TwoDifferentActiveOfferings))
        {
            return self.check_offering(scope, key);
        }

        if let [ModTag::PerVar { var, .. }] = tags.as_slice() {
            let active = scope.pkt_flags & PKT_ACTIVE != 0 && scope.to_p;
            match var {
                V::ChannelStages => {
                    return (active
                        && matches!(
                            self.action,
                            Some(Action::StagedProjectile(_) | Action::Flameblast(_))
                        ))
                    .into();
                }
                V::WhirlwindStages => {
                    if self.init_snap.vars.contains_key(var) && self.init_snap.count(*var).is_none()
                    {
                        return Reject("invalid_event_input");
                    }
                    return (active && v0 == 1. && self.ctx.matches(req, exc)).into();
                }
                _ => {}
            }
        }
        let unsupported_volley = match self.action {
            Some(Action::StagedProjectile(_)) => matches!(
                key,
                K::ExtraProjectileChance
                    | K::DoubleProjectilesChance
                    | K::ExtraVolleyChance(_)
                    | K::WildshardsPerCast
            ),
            Some(Action::EmberFusillade(_)) => {
                matches!(key, K::ExtraVolleyChance(8) | K::WildshardsPerCast)
            }
            _ => false,
        };
        if unsupported_volley && roll > 0. && self.ctx.matches(req, exc) {
            return UNEXECUTED;
        }
        if matches!(key, K::MaxEvade | K::MaxPhysDamageReduction) {
            return if v0 == 0. { Skip } else { (v0 == 1.).into() };
        }
        if req == T::COMBO && target == TargetSel::SupportedSkill {
            return (scope.is_src
                && scope.to_p
                && self.ctx.matches(req, exc)
                && v0 >= 1.
                && v0.fract() == 0.)
                .into();
        }
        if target == TargetSel::Shade {
            return self.check_shade(scope, key, roll);
        }

        let player_only = scope.to_p && !scope.to_m;
        match key {
            K::AncestralInterval | K::VampiricBoostInterval if target == TargetSel::SelfItem => {
                return self.local_strike_boost_applicable(scope, bound, key, v0);
            }
            K::Flag(F::TacticianTotemAuras) => {
                if !player_only || scope.is_src || v0 != 1. || !tags.is_empty() {
                    return UNEXECUTED;
                }
                let Some(pack) = self.pack else {
                    return UNEXECUTED;
                };
                let Some(id) = self.tactician_totem_buff else {
                    return Inactive("no_active_totem");
                };
                if pack
                    .buff_templates
                    .get(id)
                    .is_none_or(|t| t.stats.is_empty())
                {
                    return UNEXECUTED;
                }
                *tactician_buff = Some(id.to_owned());
                return Allow;
            }
            K::Flag(F::GrantElementalArchon) | K::ArchonOnIgniteChance => {
                let eligible = if key == K::ArchonOnIgniteChance {
                    is_pos_finite(v0) && (!scope.is_src || !self.build.deals_no_damage)
                } else {
                    v0 == 1.
                };
                if !player_only || !eligible {
                    return UNEXECUTED;
                }
                *archon = self.pack.and_then(crate::plugins::archon::grants);
                return archon.is_some().into();
            }
            K::Projectile(kind) => return self.check_projectile_mod(scope, kind, req, exc, v0),
            K::DelayedHitDamagePct if scope.to_p && !is_pos_finite(v0) => {
                return Reject("invalid_delayed_hit_damage");
            }
            K::CharmManaDrainPct if scope.to_p && !is_pos_finite(v0) => {
                return Reject("invalid_flask_parameters");
            }
            K::GuardOnBlockPct if !is_pos_finite(v0) => return UNEXECUTED,
            K::DoubleArmourChance | K::GuardOnBlockPct
                if self.build.scenario.enemy_hit().is_none() =>
            {
                return Reject("missing_scenario_input:enemy_hit_damage");
            }
            K::GroundRadius
            | K::GroundDuration
            | K::GroundRadiusGrowthPerSec
            | K::GroundRadiusGrowthMax
            | K::Flag(F::GroundCannotTrigger) => {
                return self.ground_applicable(scope, key, req, bound).into();
            }
            K::WitherStacksOnHit | K::WitherThresholdChance | K::Flag(F::SurpassingWither)
                if !self.build.can_hit() =>
            {
                return UNEXECUTED;
            }
            K::WitherThresholdChance if !self.has_ailment_threshold() => {
                return Reject("missing_scenario_input:enemy_ailment_threshold");
            }
            K::ExtraLimit => return self.check_extra_limit(scope, target, req, exc, roll),
            K::AilmentDuration => return self.check_ailment_duration(scope, target, req),
            _ => {}
        }
        if let Some(ok) = self.support_requirement(key, scope.is_src, v0) {
            return ok.into();
        }
        if let Some(result) = self.check_minion_or_ailment_mod(scope, target, key, req, v0) {
            return result;
        }
        self.check_key_applicability(scope, bound, v0, roll).into()
    }

    fn check_offering(&self, scope: PacketScope, key: K) -> Applicability {
        let mut offerings = self
            .buffs
            .iter()
            .filter(|b| b.offering.is_some())
            .peekable();
        if offerings.peek().is_none() {
            return if self.has_native_target("Offering") {
                UNEXECUTED
            } else {
                Inactive("no_active_offering")
            };
        }
        // Offering effect is consumed while projecting the buff. A leftover cannot scale it here.
        if key == K::BuffEffect || scope.is_src {
            return UNEXECUTED;
        }
        (key != K::AreaOfEffect || offerings.any(|b| b.tags.intersects(T::AREA))).into()
    }

    fn check_shade(&self, scope: PacketScope, key: K, roll: f64) -> Applicability {
        if key == K::ExtraLimit && roll.fract() != 0. {
            return UNEXECUTED;
        }
        if key == K::HitDamageRedirect
            || self.shade.is_some()
            || (!scope.is_src && self.granted_shade)
        {
            return Allow;
        }
        if self.has_native_target("CreatesShades") {
            UNEXECUTED
        } else {
            Inactive("no_active_shade")
        }
    }

    fn has_ailment_threshold(&self) -> bool {
        self.build
            .scenario
            .enemy_ailment_threshold
            .is_some_and(|v| v > 0.)
    }

    fn check_ailment_duration(
        &self,
        scope: PacketScope,
        target: TargetSel,
        req: T,
    ) -> Applicability {
        let build = self.build;
        let needs_window = matches!(req, T::CHILL | T::IGNITE);
        if req == T::IGNITE
            && target == TargetSel::Player
            && !scope.is_src
            && self.buffs.iter().any(buffs::BuffInput::has_ignite_duration)
        {
            return Allow;
        }
        if needs_window
            && build.deals_no_damage
            && build.chill_basis == 0.
            && build.base_ignite_dps == 0.
        {
            return Inactive("no_damaging_action");
        }
        if target == TargetSel::SelfItem {
            return (scope.has_weapon && !scope.is_squire_pkt).into();
        }
        // The default physical attack alone establishes no enemy ailment window.
        (!needs_window
            || (!build.deals_no_damage
                && (self.has_ailment_threshold()
                    || (build.base_ignite_dps > 0. && req == T::IGNITE))))
            .into()
    }

    fn check_projectile_mod(
        &self,
        scope: PacketScope,
        kind: P,
        req: T,
        exc: T,
        v0: f64,
    ) -> Applicability {
        if kind == P::PierceChance && !self.ctx.intersects(T::PROJECTILE) {
            return Inactive("no_projectile");
        }
        if !self.ctx.matches(T::PROJECTILE | req, exc) || self.build.deals_no_damage {
            return UNEXECUTED;
        }
        let path_dependent = matches!(kind, P::AfterPierce | P::AfterFork | P::AfterChain);
        if path_dependent && self.build.scenario.projectile.is_none() {
            return Reject("missing_scenario_input:projectile");
        }
        let ok = match kind {
            P::CannotPierce
            | P::CannotFork
            | P::CannotChain
            | P::Fork
            | P::AlwaysPierce
            | P::PierceAfterFork => v0 == 1.,
            P::ChainChance if req == T::ATTACK => {
                scope.has_weapon && !scope.is_squire_pkt && self.build.attack_base.is_none()
            }
            _ => true,
        };
        ok.into()
    }

    fn check_minion_or_ailment_mod(
        &self,
        scope: PacketScope,
        target: TargetSel,
        key: K,
        req: T,
        v0: f64,
    ) -> Option<Applicability> {
        let minion_scoped = target == TargetSel::Minion || (scope.to_m && !scope.to_p);
        let includes_minion = target == TargetSel::Minion || scope.to_m;
        let minion = self.minion_target(scope.is_src);
        let infernal_legion = || {
            self.main_has_infernal_legion
                || (!scope.is_src
                    && target == TargetSel::Minion
                    && self.any_pack_has_infernal_legion)
        };
        let ok = match key {
            K::Flag(F::MeleeSplash) if minion_scoped => {
                self.has_minion_target(true, scope.is_src) && v0 == 1.
            }
            K::Flag(F::MeleeSplash) => !self.build.active_skill_types.is_empty() && v0 == 1.,
            K::AilmentEffect | K::AilmentFaster
                if minion_scoped && !(key == K::AilmentEffect && req.contains(T::CHILL)) =>
            {
                infernal_legion()
            }
            K::Flag(F::CannotBuild) if minion_scoped && req == T::IGNITE => infernal_legion(),
            K::OnHitChance | K::OnKillChance | K::AilmentChance if minion_scoped => {
                self.has_minion_target(true, scope.is_src)
            }
            K::GainOnHit if includes_minion => {
                let required = req.without(T::RAGE);
                let active = minion.is_some_and(|m| {
                    !m.deals_no_damage && m.skill_context(self.build, T::MINION).contains(required)
                });
                let pack = self.has_pack_target(scope.is_src)
                    && crate::plugins::companions::CompanionPack::ATTACK.contains(required);
                v0 > 0. && req.contains(T::RAGE) && (active || pack)
            }
            K::ArmourBreakAmount if includes_minion => self.has_minion_target(true, scope.is_src),
            K::ArmourBreakFromDamage if includes_minion => {
                minion.is_some_and(|m| !m.deals_no_damage)
            }
            K::ExtraProjectileChance if includes_minion => minion.is_some_and(|m| {
                minions::uses_projectiles(m, self.build, m.skill_context(self.build, T::MINION))
            }),
            K::MinionInstabilityPct if minion_scoped => {
                let damageable = minion.is_some_and(|m| {
                    m.base_life > 0.
                        && !has_ci(&self.build.active_skill_types, "MinionsAreUndamagable")
                }) || !scope.is_src && self.has_pack_target(false);
                v0 > 0. && damageable
            }
            K::DamageTaken
            | K::MinionSelfFireTakenPct
            | K::InfernalLegionLifePct
            | K::InfernalLegionRadius
            | K::Armour
            | K::Evasion
            | K::PhysDamageReduction
            | K::GainedEnergyShield
                if minion_scoped =>
            {
                self.has_minion_target(false, scope.is_src)
            }
            K::Flag(F::GrantOnslaught) if minion_scoped => {
                self.has_minion_target(false, scope.is_src) && v0 == 1.
            }
            K::SkillDuration if target == TargetSel::Minion => self.has_minion_dur,
            _ => return None,
        };
        if ok || target != TargetSel::Minion {
            return Some(ok.into());
        }

        // A missing actor can deactivate a global roll. A present but unsupported
        // actor usually needs a diagnostic instead.
        let no_minion = !self.has_minion_target(false, false)
            && self.build.active_minion.is_none()
            && !self.build.has_squire
            && !self.has_native_target("Minion")
            && !self.has_native_target("CreatesMinion");
        let inactive_without_minion = match key {
            K::AilmentEffect => req == T::DAMAGING_AILMENT,
            K::PhysDamageReduction | K::GainedEnergyShield | K::ExtraProjectileChance => true,
            K::Flag(F::GrantOnslaught) => v0 == 1.,
            _ => false,
        };
        Some(if no_minion && inactive_without_minion {
            Inactive("no_active_minion")
        } else if key == K::ExtraProjectileChance {
            Inactive("no_projectile_minion")
        } else {
            UNEXECUTED
        })
    }

    fn ground_applicable(&self, scope: PacketScope, key: K, req: T, bound: &BoundEffect) -> bool {
        let paired = |effect: &BoundEffect| {
            effect.slot_values.len() == 2
                && effect.slot_values.iter().all(|s| is_pos_finite(s.value))
        };
        if key == K::GroundDuration && req == T::JAGGED_GROUND {
            return !scope.is_src && scope.to_p;
        }
        let freeze = req == T::FREEZE;
        let valid = match key {
            K::GroundRadius | K::GroundDuration if freeze => paired(bound),
            K::GroundDuration => true,
            K::Flag(F::GroundCannotTrigger) => slot_val(&bound.slot_values, 0) == 1.,
            _ => slot_val(&bound.slot_values, 0) > 0.,
        };
        if !scope.is_src || !valid || scope.to_p == scope.to_m {
            return false;
        }
        if scope.to_p {
            return has_ci(&self.build.active_skill_types, "CreatesGroundEffect")
                && (!freeze || self.build.can_hit());
        }
        let Some(m) = self.minion_target(scope.is_src) else {
            return false;
        };
        // The summoner advertises the union of all minion actions. Only the selected
        // hit can supply a linked ground source for this action.
        let hit = !m.deals_no_damage && has_ci(&m.skill_types, "Hit");
        if freeze {
            return hit;
        }
        has_ci(&m.skill_types, "CreatesGroundEffect")
            || hit
                && self.effects.iter().any(|(_, mask, _, effect)| {
                    mask & PKT_MINION != 0
                        && matches!(
                            effect.op,
                            EffectOp::Mod {
                                key: K::GroundRadius,
                                ..
                            }
                        )
                        && paired(effect)
                })
    }

    fn local_strike_boost_applicable(
        &self,
        scope: PacketScope,
        bound: &BoundEffect,
        key: K,
        v0: f64,
    ) -> Applicability {
        if scope.is_squire_pkt || !is_pos_finite(v0) {
            return UNEXECUTED;
        }
        if !self.build.uses_local_strike_timer(self.ctx, key) {
            // Neither local strike timer grants a boost to an unrelated skill.
            return Allow;
        }
        // The one shared timer cannot represent alternating hands or independent boosts.
        (self.build.weapons.len() == 1
            && self.build.weapons[0].slot == scope.slot
            && !self.effects.iter().any(|(_, _, _, e)| {
                e.instance_id != bound.instance_id
                    && matches!(e.op, EffectOp::Mod { key: k, .. } if k == key)
            }))
        .into()
    }

    // An unresolved native source still needs a diagnostic, even if its actor is absent.
    fn has_native_buff(&self, matches: impl Fn(&crate::SkillStatSetRecord) -> bool) -> bool {
        self.build.active_buffs.iter().any(|(id, _)| {
            self.pack
                .and_then(|p| p.primary_skill_set(id))
                .is_none_or(&matches)
        })
    }

    fn has_native_target(&self, kind: &str) -> bool {
        has_ci(&self.build.active_skill_types, kind)
            || self.has_native_buff(|s| has_ci(&s.skill_types, kind))
    }

    fn active_skill_is_temp_minion(&self) -> bool {
        has_ci(&self.build.active_skill_types, "CreatesMinion")
            && !has_ci(&self.build.active_skill_types, "Offering")
            && !self.active_skill_revives()
    }

    fn has_temp_minion_target(&self) -> bool {
        self.active_skill_is_temp_minion() || self.has_native_buff(is_temp_minion_set)
    }

    fn check_extra_limit(
        &self,
        scope: PacketScope,
        target: TargetSel,
        req: T,
        exc: T,
        roll: f64,
    ) -> Applicability {
        if roll.fract() != 0. {
            return UNEXECUTED;
        }
        let minion = req == T::MINION;
        let applies = (minion && self.action_limit == Some(req))
            || (self.limited
                && self.skill_tags.matches(req, exc)
                && (!minion || self.active_skill_is_temp_minion()))
            || (!scope.is_src
                && target == TargetSel::Player
                && self
                    .buffs
                    .iter()
                    .any(|b| b.accepts_limit(req, exc) && (!minion || b.is_temp_minion)));
        if applies {
            return Allow;
        }
        let missing = !scope.is_src
            && match req {
                T::ORB | T::ELEM => !self.has_native_target("Limit"),
                T::STORM => !self.has_native_target("Storm"),
                T::MINION => !self.has_native_target("Limit") && !self.has_temp_minion_target(),
                _ => false,
            };
        if missing {
            Inactive("no_matching_limit")
        } else {
            UNEXECUTED
        }
    }
}
