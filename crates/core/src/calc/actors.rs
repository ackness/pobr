//! Stage 2 actor input settlement: packet filtering, modifier applicability checks,
//! local weapon aggregation (`TargetSel::SelfItem`), and actor `ModStore` routing.

use std::collections::{BTreeMap, BTreeSet};

use crate::plugins::Action;
use crate::resolve::UnsupLog;
use crate::rules::{
    AdaptationStat, AggMode, BoundEffect, BuffWindow, ConditionKey, CoverageGate, EffectOp, FlagId,
    ModKey, ModTag, ScenarioVar, TagMask, TargetSel, ValueExpr,
};
use crate::types::{DamageType, SlotKind, SourceInstanceId, StatSlot};

use super::{
    BuildSpec, ModStore, PKT_ACTIVE, PKT_MINION, PKT_PLAYER, PKT_REJECTED, PKT_SKILL_SRC,
    ResolvedBuild, StatSnapshot, WeaponSpec, buffs, charges, eval_tags, hit, is_pos_finite,
    minions, mod_store, skill_charges, skill_elem_mask,
};

type ArchonGrants = crate::plugins::archon::Grants;

#[derive(Debug, Clone)]
pub(crate) struct ActorInputs {
    pub settled_weapons: Vec<SettledWeapon>,
    pub attack_base: Option<Vec<SettledWeapon>>,
    pub settled_squire_weapons: Vec<SettledWeapon>,
    pub archon_duration: Option<f64>,
    pub has_charm_buff: bool,
    pub mods: ModStore,
}

impl ActorInputs {
    pub(super) fn attack_hands(&self) -> &[SettledWeapon] {
        self.attack_base.as_deref().unwrap_or(&self.settled_weapons)
    }

    pub(super) fn readied_stance_penalty_mult(&self) -> Option<f64> {
        self.settled_weapons
            .iter()
            .filter_map(|w| w.lw.readied_stance_penalty_mult)
            .reduce(|a, b| a * b)
    }
}

#[derive(Debug, Clone, Default)]
pub(crate) struct SettledWeapon {
    pub slot: SlotKind,
    pub unscalable_phys: f64,
    pub base_min: [f64; 5],
    pub base_max: [f64; 5],
    pub local_aps: f64,
    pub strike_range: f64,
    pub base_crit_pct: f64,
    pub lw: LocalWeaponMods,
    pub ignore_poison_cap: bool,
    pub base_poison_dps: f64,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct LocalWeaponMods {
    pub(super) phys_pct: f64,
    pub(super) base_split: [f64; 5],
    aps_pct: f64,
    pub(super) range: f64,
    range_inc: f64,
    crit_pct: f64,
    crit_flat: f64,
    pub(super) crit_mult: f64,
    pub(super) accuracy: f64,
    pub(super) bleed_chance: f64,
    pub(super) stun_buildup_inc: f64,
    pub(super) attack_chain_chance: f64,
    pub(super) impales_on_hit: f64,
    pub(super) corrupted_blood_phys_pct: f64,
    pub(super) corrupted_blood_all_pct: f64,
    pub(super) ancestral_interval: f64,
    pub(super) vampiric_interval: f64,
    pub(super) readied_stance_penalty_mult: Option<f64>,
    pub(super) ignite_spread_dm: f64,
    ally_rally_pct: f64,
    pub(super) purify_chance: f64,
    pub(super) physical_leech: [f64; 2],
    pub(super) armour_break: [f64; 2],
    pub(super) break_from_damage: f64,
    pub(super) pen: [f64; 5],
    pub(super) min_or_max: [bool; 5],
    pub(super) lucky_damage: bool,
    pub(super) no_phys: bool,
    pub(super) always_hit: bool,
    pub(super) always_freeze: bool,
    pub(super) always_ignite: bool,
    pub(super) no_accuracy_penalty: bool,
    pub(super) add_min: [f64; 5],
    pub(super) add_max: [f64; 5],
}

impl LocalWeaponMods {
    pub(super) fn always_hit() -> Self {
        Self {
            always_hit: true,
            ..Default::default()
        }
    }

    /// Accumulates a `TargetSel::SelfItem` modifier onto this weapon hand.
    /// Returns `false` when the key/mode/value combination is unsupported on a local weapon.
    fn apply_mod(
        &mut self,
        key: ModKey,
        mode: AggMode,
        req: TagMask,
        exc: TagMask,
        ev: f64,
    ) -> bool {
        match key {
            ModKey::AncestralInterval if self.ancestral_interval == 0. && ev > 0. => {
                self.ancestral_interval = ev
            }
            ModKey::VampiricBoostInterval if self.vampiric_interval == 0. && ev > 0. => {
                self.vampiric_interval = ev
            }
            ModKey::LocalWeaponPhysPct => self.phys_pct += ev,
            ModKey::LocalBaseSplit(dt)
                if (0.0..=100.0 - self.base_split.iter().sum::<f64>()).contains(&ev) =>
            {
                self.base_split[dt.idx()] += ev;
            }
            ModKey::MeleeRange if mode == AggMode::Base => self.range += ev,
            ModKey::MeleeRange if mode == AggMode::Inc => self.range_inc += ev,
            ModKey::Flag(FlagId::LocalWeaponNoPhys) if ev != 0.0 => self.no_phys = true,
            ModKey::Flag(FlagId::AlwaysHit) if ev != 0.0 => self.always_hit = true,
            ModKey::Flag(FlagId::AlwaysFreeze) if ev != 0.0 => self.always_freeze = true,
            ModKey::Flag(FlagId::AlwaysIgnite) if ev != 0.0 => self.always_ignite = true,
            ModKey::Flag(FlagId::MinOrMaxDamage) if ev == 1. => {
                for dt in DamageType::ALL {
                    self.min_or_max[dt.idx()] |= TagMask::damage_ctx(dt).matches(req, exc);
                }
            }
            ModKey::Flag(FlagId::LuckyDamage) if req == TagMask::ATTACK && ev == 1. => {
                self.lucky_damage = true;
            }
            ModKey::Flag(FlagId::NoAccuracyPenalty) if ev != 0. => {
                self.no_accuracy_penalty = true;
            }
            ModKey::LocalWeaponAttackSpeedPct => self.aps_pct += ev,
            ModKey::LocalWeaponCritPct => self.crit_pct += ev,
            ModKey::LocalWeaponCritFlat => self.crit_flat += ev,
            ModKey::LocalWeaponAccuracy => self.accuracy += ev,
            ModKey::LocalWeaponCritMult => self.crit_mult += ev,
            ModKey::LocalBleedChance => self.bleed_chance += ev,
            ModKey::Buildup if mode == AggMode::Inc && req == (TagMask::STUN | TagMask::ATTACK) => {
                self.stun_buildup_inc += ev;
            }
            ModKey::Projectile(crate::ProjectileStat::ChainChance)
                if mode == AggMode::Base && req == TagMask::ATTACK =>
            {
                self.attack_chain_chance += ev;
            }
            ModKey::ImpalesOnHit if mode == AggMode::Base => self.impales_on_hit += ev,
            ModKey::MovementPenalty
                if mode == AggMode::More && req == TagMask::READIED_STANCE && ev > -100. =>
            {
                let next = (1. + ev / 100.).max(0.);
                self.readied_stance_penalty_mult =
                    Some(self.readied_stance_penalty_mult.unwrap_or(1.) * next);
            }
            ModKey::IgniteSpreadRadius
                if mode == AggMode::Base && req == TagMask::IGNITE && ev > 0. =>
            {
                self.ignite_spread_dm = self.ignite_spread_dm.max(ev);
            }
            ModKey::CorruptedBloodOnHitPct if mode == AggMode::Base && req == TagMask::PHYS => {
                self.corrupted_blood_phys_pct += ev;
            }
            ModKey::CorruptedBloodOnHitPct if mode == AggMode::Base && req == TagMask::ATTACK => {
                self.corrupted_blood_all_pct += ev;
            }
            ModKey::LocalWeaponRallyPct => self.ally_rally_pct += ev,
            ModKey::LocalWeaponPurifyPct => self.purify_chance += ev,
            ModKey::ArmourBreakAmount => {
                self.armour_break[usize::from(req == TagMask::CRITICAL)] += ev;
            }
            ModKey::ArmourBreakFromDamage => self.break_from_damage += ev,
            ModKey::PhysicalLeech => {
                self.physical_leech[usize::from((req & TagMask::MANA) != TagMask::NONE)] += ev;
            }
            ModKey::Penetration => DamageType::ALL
                .into_iter()
                .filter(|&dt| TagMask::damage_ctx(dt).matches(req, exc))
                .for_each(|dt| self.pen[dt.idx()] += ev),
            _ => return false,
        }
        true
    }
}

enum Applicability {
    Allow,
    Skip,
    Inactive(&'static str),
    Reject(&'static str),
}

impl From<bool> for Applicability {
    fn from(ok: bool) -> Self {
        if ok {
            Self::Allow
        } else {
            Self::Reject("unexecuted_mod_key")
        }
    }
}

/// Resolved per-packet target flags and weapon binding.
#[derive(Clone, Copy)]
struct PacketScope {
    slot: SlotKind,
    pkt_flags: u8,
    to_p: bool,
    to_m: bool,
    is_src: bool,
    is_squire_pkt: bool,
    grant: bool,
    has_weapon: bool,
}

/// Precomputed immutable context shared across all effect rows in Stage 2.
struct ActorBuildCtx<'a> {
    build: &'a BuildSpec,
    pack: Option<&'a crate::GamePack>,
    ctx: TagMask,
    init_snap: &'a StatSnapshot,
    buffs: &'a [buffs::BuffInput],
    effects: &'a [(SlotKind, u8, usize, BoundEffect)],
    action: Option<Action>,
    shade: Option<crate::plugins::Shade>,
    revival: Option<crate::plugins::companions::RevivalSource>,
    charge_types: TagMask,
    regulation: bool,
    granted_shade: bool,
    has_minion_dur: bool,
    main_double_charges: TagMask,
    global_double_charges: TagMask,
    action_limit: Option<TagMask>,
    limited: bool,
    skill_tags: TagMask,
    main_has_infernal_legion: bool,
    any_pack_has_infernal_legion: bool,
}

impl<'a> ActorBuildCtx<'a> {
    fn new(
        build: &'a BuildSpec,
        resolved: &'a ResolvedBuild,
        pack: Option<&'a crate::GamePack>,
        ctx: TagMask,
        init_snap: &'a StatSnapshot,
        buffs: &'a [buffs::BuffInput],
    ) -> Self {
        let action_limit = resolved.action.and_then(Action::limit_scope);
        let limited = resolved.limit.is_some()
            || resolved.shade.is_some_and(|s| s.limited)
            || action_limit == Some(TagMask::NONE)
            || (crate::resolve::has_ci(&build.active_skill_types, "CreatesBuriedBlades")
                && crate::resolve::has_ci(&build.active_skill_types, "Limit"));
        let has_main_minion_or_pack = build.minion.is_some()
            || buffs.iter().any(|b| {
                b.pack.is_some()
                    && build
                        .skill_level
                        .as_ref()
                        .is_some_and(|(id, _)| id == &b.id)
            });
        let main_has_infernal_legion = has_main_minion_or_pack
            && resolved.effects.iter().any(|(_, _, _, e)| {
                matches!(
                    e.op,
                    EffectOp::Mod {
                        key: ModKey::InfernalLegionLifePct,
                        ..
                    }
                ) && e.slot_values.first().is_some_and(|s| s.value > 0.)
            });
        let any_pack_has_infernal_legion = buffs.iter().any(|b| {
            b.pack.is_some()
                && b.local
                    .mods
                    .contains_for(TargetSel::Minion, ModKey::InfernalLegionLifePct)
        });
        Self {
            build,
            pack,
            ctx,
            init_snap,
            buffs,
            effects: &resolved.effects,
            action: resolved.action,
            shade: resolved.shade,
            revival: resolved.revival,
            charge_types: resolved.charge_types,
            regulation: resolved.regulation,
            granted_shade: buffs.iter().any(|b| b.shade.is_some()),
            has_minion_dur: minions::has_minion_duration(build, &resolved.effects),
            main_double_charges: charges::double_effect_kinds(build, resolved, buffs, true),
            global_double_charges: charges::double_effect_kinds(build, resolved, buffs, false),
            action_limit,
            limited,
            skill_tags: ctx | skill_elem_mask(&build.active_skill_types),
            main_has_infernal_legion,
            any_pack_has_infernal_legion,
        }
    }

    fn has_minion_target(&self, need_damage: bool, is_src: bool) -> bool {
        let active_minion =
            self.build.minion.as_ref().is_some_and(|m| {
                (!need_damage || !m.deals_no_damage) && (!is_src || !m.is_secondary)
            });
        active_minion
            || self.buffs.iter().any(|b| {
                b.pack.is_some()
                    && (!is_src
                        || self
                            .build
                            .skill_level
                            .as_ref()
                            .is_some_and(|(id, _)| id == &b.id))
            })
    }

    fn has_mod(&self, wanted: ModKey, tags: TagMask, source: Option<&SourceInstanceId>) -> bool {
        self.effects.iter().any(|(_, _, _, e)| {
            matches!(e.op, EffectOp::Mod { key, req, .. } if key == wanted && req == tags)
                && source.is_none_or(|id| &e.instance_id == id)
        })
    }

    fn hit_player_ok(&self, scope: PacketScope, target: TargetSel, req: TagMask) -> bool {
        scope.to_p
            && (target == TargetSel::BuffOwner
                || (matches!(target, TargetSel::Player | TargetSel::SupportedSkill)
                    && !(self.build.deals_no_damage
                        && (scope.is_src || target == TargetSel::SupportedSkill))))
            && !req.intersects(TagMask::UNMODELED_TAGS)
    }

    fn bind_packet_scope(&self, raw_slot: SlotKind, pkt_flags: u8, op: &EffectOp) -> PacketScope {
        let to_p = (pkt_flags & PKT_PLAYER) != 0;
        let to_m = (pkt_flags & PKT_MINION) != 0;
        let is_src = (pkt_flags & PKT_SKILL_SRC) != 0;
        let is_squire_pkt = to_m && !to_p && !is_src;
        // A quiver's local attack rolls belong to the bow that fires it.
        let slot = if raw_slot == SlotKind::Quiver
            && matches!(op, EffectOp::Mod { target: TargetSel::SelfItem, req, .. }
                if req.matches(TagMask::ATTACK, TagMask::NONE))
            && weapon_context(self.build, SlotKind::WeaponMain).matches(TagMask::BOW, TagMask::NONE)
        {
            SlotKind::WeaponMain
        } else {
            raw_slot
        };
        let weapons = if is_squire_pkt {
            &self.build.squire_weapons
        } else {
            &self.build.weapons
        };
        PacketScope {
            slot,
            pkt_flags,
            to_p,
            to_m,
            is_src,
            is_squire_pkt,
            grant: op.modifies(TargetSel::AlliesInPresence),
            has_weapon: slot.is_weapon() && weapons.iter().any(|w| w.slot == slot),
        }
    }

    fn is_illegal_aura_grant(&self, scope: PacketScope, op: &EffectOp) -> bool {
        // A skill-local effect or another actor's equipment cannot grant a player aura.
        scope.grant
            && (!scope.to_p
                || (scope.is_src
                    && !matches!(op,
                        EffectOp::Mod { tags, .. } if matches!(tags.as_slice(),
                            [ModTag::PercentStat { stat: crate::StatRef::MainHandDamage(_), .. }])
                    )))
    }

    fn eval_roll(&self, bound: &BoundEffect) -> Result<f64, &'static str> {
        let (expr, tags) = match &bound.op {
            EffectOp::Mod { expr, tags, .. } | EffectOp::ConvertOrGain { expr, tags, .. } => {
                (expr, tags)
            }
            _ => return Ok(0.),
        };
        if let Some(reason) = tags
            .iter()
            .find_map(|tag| self.init_snap.nearby_count_error(tag))
        {
            return Err(reason);
        }
        expr.eval(&bound.slot_values, |v| self.init_snap.var(v))
            .ok_or(match expr {
                ValueExpr::IfEnabled { .. } => "invalid_skill_flag",
                _ => "invalid_effect_cycle",
            })
    }

    fn window_active(&self, w: &BuffWindow, slots: &[StatSlot]) -> bool {
        let more = w
            .more
            .filter(|(c, _)| self.init_snap.has_cond(*c))
            .map_or(0., |(_, i)| slot_val(slots, i));
        let seconds = slot_val(slots, w.duration_slot) / 1000. * (1. + more / 100.);
        if w.events.iter().any(|e| self.init_snap.vars.contains_key(e)) {
            w.events.iter().any(|e| self.init_snap.within(*e, seconds))
        } else {
            w.fallback.is_some_and(|c| self.init_snap.has_cond(c))
        }
    }

    fn check_projectile_mod(
        &self,
        scope: PacketScope,
        kind: crate::ProjectileStat,
        req: TagMask,
        exc: TagMask,
        v0: f64,
    ) -> Applicability {
        use crate::ProjectileStat as P;
        if kind == P::PierceChance && !self.ctx.intersects(TagMask::PROJECTILE) {
            return Applicability::Inactive("no_projectile");
        }
        if !self.ctx.matches(TagMask::PROJECTILE | req, exc) || self.build.deals_no_damage {
            return Applicability::Reject("unexecuted_mod_key");
        }
        let path_dependent = matches!(kind, P::AfterPierce | P::AfterFork | P::AfterChain);
        if path_dependent && self.build.scenario.projectile.is_none() {
            return Applicability::Reject("missing_scenario_input:projectile");
        }
        let flag = matches!(
            kind,
            P::CannotPierce
                | P::CannotFork
                | P::CannotChain
                | P::Fork
                | P::AlwaysPierce
                | P::PierceAfterFork
        );
        let ok = match kind {
            P::ChainChance if req == TagMask::ATTACK => {
                scope.has_weapon && !scope.is_squire_pkt && self.build.attack_base.is_none()
            }
            _ => !flag || v0 == 1.,
        };
        ok.into()
    }

    fn check_minion_or_ailment_mod(
        &self,
        scope: PacketScope,
        target: TargetSel,
        key: ModKey,
        req: TagMask,
        v0: f64,
    ) -> Option<bool> {
        let minion_scoped = target == TargetSel::Minion || (scope.to_m && !scope.to_p);
        let infernal_legion = || {
            self.main_has_infernal_legion
                || (!scope.is_src
                    && target == TargetSel::Minion
                    && self.any_pack_has_infernal_legion)
        };
        match key {
            ModKey::Flag(FlagId::MeleeSplash) if minion_scoped => {
                Some(self.has_minion_target(true, scope.is_src) && v0 == 1.)
            }
            ModKey::Flag(FlagId::MeleeSplash) => {
                Some(!self.build.active_skill_types.is_empty() && v0 == 1.)
            }
            ModKey::AilmentEffect | ModKey::AilmentFaster
                if minion_scoped
                    && !(key == ModKey::AilmentEffect
                        && req.matches(TagMask::CHILL, TagMask::NONE)) =>
            {
                Some(infernal_legion())
            }
            ModKey::Flag(FlagId::CannotBuild) if minion_scoped && req == TagMask::IGNITE => {
                Some(infernal_legion())
            }
            ModKey::OnHitChance | ModKey::OnKillChance | ModKey::AilmentChance if minion_scoped => {
                Some(self.has_minion_target(true, scope.is_src))
            }
            ModKey::GainOnHit if target == TargetSel::Minion || scope.to_m => {
                let scope_req = req.without(TagMask::RAGE);
                let active_ok = self.build.minion.as_ref().is_some_and(|m| {
                    !m.deals_no_damage
                        && (!scope.is_src || !m.is_secondary)
                        && m.skill_context(self.build, TagMask::MINION)
                            .matches(scope_req, TagMask::NONE)
                });
                let pack_ok = self.buffs.iter().any(|b| {
                    b.pack.is_some()
                        && (!scope.is_src
                            || self
                                .build
                                .skill_level
                                .as_ref()
                                .is_some_and(|(id, _)| id == &b.id))
                        && crate::plugins::companions::CompanionPack::ATTACK
                            .matches(scope_req, TagMask::NONE)
                });
                Some(v0 > 0. && req.matches(TagMask::RAGE, TagMask::NONE) && (active_ok || pack_ok))
            }
            ModKey::ArmourBreakAmount if target == TargetSel::Minion || scope.to_m => {
                Some(self.has_minion_target(true, scope.is_src))
            }
            ModKey::ArmourBreakFromDamage if target == TargetSel::Minion || scope.to_m => Some(
                self.build
                    .minion
                    .as_ref()
                    .is_some_and(|m| !m.deals_no_damage && (!scope.is_src || !m.is_secondary)),
            ),
            ModKey::ExtraProjectileChance if target == TargetSel::Minion || scope.to_m => {
                Some(self.build.minion.as_ref().is_some_and(|m| {
                    (!scope.is_src || !m.is_secondary)
                        && super::minions::uses_projectiles(
                            m,
                            self.build,
                            m.skill_context(self.build, TagMask::MINION),
                        )
                }))
            }
            ModKey::MinionInstabilityPct if minion_scoped => {
                let damageable = self.build.minion.as_ref().is_some_and(|m| {
                    m.base_life > 0.
                        && (!scope.is_src || !m.is_secondary)
                        && !crate::resolve::has_ci(
                            &self.build.active_skill_types,
                            "MinionsAreUndamagable",
                        )
                }) || (!scope.is_src
                    && self.buffs.iter().any(|b| b.pack.is_some()));
                Some(v0 > 0. && damageable)
            }
            ModKey::DamageTaken
            | ModKey::MinionSelfFireTakenPct
            | ModKey::InfernalLegionLifePct
            | ModKey::InfernalLegionRadius
            | ModKey::Armour
            | ModKey::Evasion
            | ModKey::PhysDamageReduction
            | ModKey::GainedEnergyShield
                if minion_scoped =>
            {
                Some(self.has_minion_target(false, scope.is_src))
            }
            ModKey::Flag(FlagId::GrantOnslaught) if minion_scoped => {
                Some(self.has_minion_target(false, scope.is_src) && v0 == 1.)
            }
            ModKey::SkillDuration if target == TargetSel::Minion => Some(self.has_minion_dur),
            _ => None,
        }
    }

    fn ground_applicable(
        &self,
        scope: PacketScope,
        key: ModKey,
        req: TagMask,
        bound: &BoundEffect,
    ) -> bool {
        use crate::resolve::has_ci;
        let paired = |effect: &BoundEffect| {
            effect.slot_values.len() == 2
                && effect.slot_values.iter().all(|s| is_pos_finite(s.value))
        };
        if key == ModKey::GroundDuration && req == TagMask::JAGGED_GROUND {
            return !scope.is_src && scope.to_p;
        }
        let freeze = req == TagMask::FREEZE;
        let valid = match key {
            ModKey::GroundRadius | ModKey::GroundDuration if freeze => paired(bound),
            ModKey::GroundDuration => true,
            ModKey::Flag(FlagId::GroundCannotTrigger) => slot_val(&bound.slot_values, 0) == 1.,
            _ => slot_val(&bound.slot_values, 0) > 0.,
        };
        if !scope.is_src || !valid || scope.to_p == scope.to_m {
            return false;
        }
        if scope.to_p {
            return has_ci(&self.build.active_skill_types, "CreatesGroundEffect")
                && (!freeze || self.build.can_hit());
        }
        let Some(m) = self.build.minion.as_ref().filter(|m| !m.is_secondary) else {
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
                                key: ModKey::GroundRadius,
                                ..
                            }
                        )
                        && paired(effect)
                })
    }

    fn check_mod_applicability(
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

        if key == ModKey::JoltDamageTaken && (v0 != 1. || !is_pos_finite(roll)) {
            return Applicability::Reject("invalid_skill_parameters");
        }
        if !is_pos_finite(roll) && tags.iter().any(|t| matches!(t, ModTag::InvPerStat { .. })) {
            return Applicability::Reject("unexecuted_mod_key");
        }

        if req.intersects(TagMask::OFFERING)
            || tags.contains(&ModTag::from(ConditionKey::TwoDifferentActiveOfferings))
        {
            if self.buffs.iter().any(|b| b.offering.is_some()) {
                // Offering effect is consumed while projecting the buff. A leftover cannot scale it here.
                if key == ModKey::BuffEffect || scope.is_src {
                    return Applicability::Reject("unexecuted_mod_key");
                }
                return (key != ModKey::AreaOfEffect
                    || self
                        .buffs
                        .iter()
                        .any(|b| b.offering.is_some() && b.tags.intersects(TagMask::AREA)))
                .into();
            }
            return if self.has_native_target("Offering") {
                Applicability::Reject("unexecuted_mod_key")
            } else {
                Applicability::Inactive("no_active_offering")
            };
        }

        if let [ModTag::PerVar { var, .. }] = tags.as_slice() {
            let active = scope.pkt_flags & PKT_ACTIVE != 0 && scope.to_p;
            match var {
                ScenarioVar::ChannelStages => {
                    return (active
                        && matches!(
                            self.action,
                            Some(Action::StagedProjectile(_) | Action::Flameblast(_))
                        ))
                    .into();
                }
                ScenarioVar::WhirlwindStages => {
                    if self.init_snap.vars.contains_key(var) && self.init_snap.count(*var).is_none()
                    {
                        return Applicability::Reject("invalid_event_input");
                    }
                    return (active && v0 == 1. && self.ctx.matches(req, exc)).into();
                }
                _ => {}
            }
        }
        if (matches!(self.action, Some(Action::StagedProjectile(_)))
            && matches!(
                key,
                ModKey::ExtraProjectileChance
                    | ModKey::DoubleProjectilesChance
                    | ModKey::ExtraVolleyChance(_)
                    | ModKey::WildshardsPerCast
            )
            || matches!(self.action, Some(Action::EmberFusillade(_)))
                && matches!(
                    key,
                    ModKey::ExtraVolleyChance(8) | ModKey::WildshardsPerCast
                ))
            && roll > 0.
            && self.ctx.matches(req, exc)
        {
            return Applicability::Reject("unexecuted_mod_key");
        }
        if matches!(key, ModKey::MaxEvade | ModKey::MaxPhysDamageReduction) {
            return if v0 == 0. {
                Applicability::Skip
            } else {
                (v0 == 1.).into()
            };
        }
        if req == TagMask::COMBO && target == TargetSel::SupportedSkill {
            return (scope.is_src
                && scope.to_p
                && self.ctx.matches(req, exc)
                && v0 >= 1.
                && v0.fract() == 0.)
                .into();
        }
        if matches!(
            key,
            ModKey::AncestralInterval | ModKey::VampiricBoostInterval
        ) && target == TargetSel::SelfItem
        {
            return self.local_strike_boost_applicable(scope, bound, key, v0);
        }
        if target == TargetSel::Shade {
            if key == ModKey::ExtraLimit && roll.fract() != 0. {
                return Applicability::Reject("unexecuted_mod_key");
            }
            if key == ModKey::HitDamageRedirect
                || self.shade.is_some()
                || (!scope.is_src && self.granted_shade)
            {
                return Applicability::Allow;
            }
            if !self.has_native_target("CreatesShades") {
                return Applicability::Inactive("no_active_shade");
            }
            return Applicability::Reject("unexecuted_mod_key");
        }
        if key == ModKey::Flag(FlagId::TacticianTotemAuras) {
            if scope.to_p && !scope.to_m && !scope.is_src && v0 == 1. && tags.is_empty() {
                let Some(pack) = self.pack else {
                    return Applicability::Reject("unexecuted_mod_key");
                };
                let Some(buff_id) = active_tactician_totem_buff(self.build, pack) else {
                    return Applicability::Inactive("no_active_totem");
                };
                if pack
                    .buff_templates
                    .get(buff_id)
                    .is_some_and(|t| !t.stats.is_empty())
                {
                    *tactician_buff = Some(buff_id.to_owned());
                    return Applicability::Allow;
                }
            }
            return Applicability::Reject("unexecuted_mod_key");
        }
        if key == ModKey::Flag(FlagId::GrantElementalArchon) {
            if scope.to_p && !scope.to_m && v0 == 1. {
                *archon = self.pack.and_then(crate::plugins::archon::grants);
                return archon.is_some().into();
            }
            return Applicability::Reject("unexecuted_mod_key");
        }
        if key == ModKey::ArchonOnIgniteChance {
            if scope.to_p
                && !scope.to_m
                && is_pos_finite(v0)
                && (!scope.is_src || !self.build.deals_no_damage)
            {
                *archon = self.pack.and_then(crate::plugins::archon::grants);
                return archon.is_some().into();
            }
            return Applicability::Reject("unexecuted_mod_key");
        }
        if let ModKey::Projectile(kind) = key {
            return self.check_projectile_mod(scope, kind, req, exc, v0);
        }
        if key == ModKey::DelayedHitDamagePct && scope.to_p && !is_pos_finite(v0) {
            return Applicability::Reject("invalid_delayed_hit_damage");
        }
        if key == ModKey::CharmManaDrainPct && scope.to_p && !is_pos_finite(v0) {
            return Applicability::Reject("invalid_flask_parameters");
        }
        if matches!(key, ModKey::DoubleArmourChance | ModKey::GuardOnBlockPct) {
            if key == ModKey::GuardOnBlockPct && !is_pos_finite(v0) {
                return Applicability::Reject("unexecuted_mod_key");
            }
            if self.build.scenario.enemy_hit().is_none() {
                return Applicability::Reject("missing_scenario_input:enemy_hit_damage");
            }
        }
        if matches!(
            key,
            ModKey::GroundRadius
                | ModKey::GroundDuration
                | ModKey::GroundRadiusGrowthPerSec
                | ModKey::GroundRadiusGrowthMax
                | ModKey::Flag(FlagId::GroundCannotTrigger)
        ) {
            return self.ground_applicable(scope, key, req, bound).into();
        }
        if let Some(ok) =
            skill_support_mod_applicable(key, self.ctx, self.build, self.pack, scope.is_src, v0)
        {
            return ok.into();
        }
        if matches!(
            key,
            ModKey::WitherStacksOnHit
                | ModKey::WitherThresholdChance
                | ModKey::Flag(FlagId::SurpassingWither)
        ) && !self.build.can_hit()
        {
            return Applicability::Reject("unexecuted_mod_key");
        }
        if key == ModKey::WitherThresholdChance
            && !self
                .build
                .scenario
                .enemy_ailment_threshold
                .is_some_and(|v| v > 0.)
        {
            return Applicability::Reject("missing_scenario_input:enemy_ailment_threshold");
        }
        if let Some(ok) = self.check_minion_or_ailment_mod(scope, target, key, req, v0) {
            if !ok && target == TargetSel::Minion {
                let no_minion = !self.has_minion_target(false, false)
                    && self.build.active_minion.is_none()
                    && !self.build.has_squire
                    && !self.has_native_target("Minion")
                    && !self.has_native_target("CreatesMinion");
                if (key == ModKey::AilmentEffect && req == TagMask::DAMAGING_AILMENT
                    || matches!(
                        key,
                        ModKey::PhysDamageReduction | ModKey::GainedEnergyShield
                    )
                    || (key == ModKey::Flag(FlagId::GrantOnslaught) && v0 == 1.))
                    && no_minion
                {
                    return Applicability::Inactive("no_active_minion");
                }
                if key == ModKey::ExtraProjectileChance {
                    return Applicability::Inactive(if no_minion {
                        "no_active_minion"
                    } else {
                        "no_projectile_minion"
                    });
                }
            }
            return ok.into();
        }
        if key == ModKey::ExtraLimit {
            if self.extra_limit_applicable(scope, target, req, exc, roll) {
                return Applicability::Allow;
            }
            if roll.fract() == 0.
                && !scope.is_src
                && ((matches!(req, TagMask::ORB | TagMask::ELEM)
                    && !self.has_native_target("Limit"))
                    || (req == TagMask::STORM && !self.has_native_target("Storm"))
                    || (req == TagMask::MINION
                        && !self.has_native_target("Limit")
                        && !self.has_temp_minion_target()))
            {
                return Applicability::Inactive("no_matching_limit");
            }
            return Applicability::Reject("unexecuted_mod_key");
        }
        if key == ModKey::AilmentDuration && matches!(req, TagMask::CHILL | TagMask::IGNITE) {
            if req == TagMask::IGNITE
                && target == TargetSel::Player
                && !scope.is_src
                && self.buffs.iter().any(buffs::BuffInput::has_ignite_duration)
            {
                return Applicability::Allow;
            }
            if self.build.deals_no_damage
                && self.build.chill_basis == 0.
                && self.build.base_ignite_dps == 0.
            {
                return Applicability::Inactive("no_damaging_action");
            }
        }
        self.check_key_applicability(scope, bound, roll).into()
    }

    fn check_key_applicability(&self, scope: PacketScope, bound: &BoundEffect, roll: f64) -> bool {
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
        let slot_v = |i: usize| slot_val(&bound.slot_values, i);
        let v0 = slot_v(0);
        let has_type = |ty| crate::resolve::has_ci(&self.build.active_skill_types, ty);
        match key {
            ModKey::RerollCritLoss => self.reroll_crit_loss_pct(scope, v0).is_some(),
            ModKey::ItemChargesOnKill | ModKey::DelayedItemChargesOnKill => {
                scope.is_src
                    && scope.to_p
                    && !scope.to_m
                    && v0 > 0.
                    && self.build.skill_level.is_some()
                    && self.build.can_hit()
                    && has_type("Hit")
            }
            ModKey::Flag(FlagId::CannotConsumeInfusion) => {
                scope.is_src
                    && v0 == 1.
                    && (self
                        .build
                        .skill_costs
                        .as_ref()
                        .is_some_and(|c| c.infusion.is_some())
                        || self.has_mod(ModKey::InfusionUse, TagMask::SPELL, None))
            }
            ModKey::Flag(FlagId::ChainingLightning) => scope.is_src && v0 == 1.,
            ModKey::WildshardsPerCast | ModKey::ExtraVolleyChance(8) => {
                self.ctx
                    .matches(req | TagMask::PROJECTILE_NUMBER, TagMask::FIXED_PROJECTILES)
                    && !self.build.deals_no_damage
            }
            ModKey::BaseProjectiles | ModKey::ExtraProjectiles if req == TagMask::NONE => {
                self.ctx.matches(TagMask::PROJECTILE_NUMBER, TagMask::NONE)
            }
            ModKey::ExtraProjectiles
                if target == TargetSel::SupportedSkill && req == TagMask::PROJECTILE =>
            {
                scope.is_src
                    && v0 == 1.
                    && !self.build.deals_no_damage
                    && self.ctx.matches(
                        TagMask::PROJECTILE | TagMask::PROJECTILE_NUMBER,
                        TagMask::FIXED_PROJECTILES,
                    )
            }
            ModKey::HitDamage
                if target == TargetSel::SupportedSkill
                    && req == (TagMask::SLAM | TagMask::FISSURE) =>
            {
                scope.is_src
                    && v0 >= 0.
                    && self.build.can_hit()
                    && self.ctx.matches(req, exc)
                    && self.limited
            }
            ModKey::MeleeRange
                if target == TargetSel::SupportedSkill && req == TagMask::MAIN_HAND =>
            {
                scope.is_src
                    && v0 > 0.
                    && !self.build.deals_no_damage
                    && self.build.spell_base.is_none()
                    && self.build.attack_base.is_none()
                    && self.ctx.matches(req, exc)
                    && self
                        .build
                        .weapons
                        .iter()
                        .any(|w| w.slot == SlotKind::WeaponMain && w.base_range_dm > 0)
            }
            ModKey::ProjectileSpeed | ModKey::ProjectileSpeedFromCast if mode != AggMode::Inc => {
                self.ctx.matches(TagMask::PROJECTILE_SPEED, TagMask::NONE)
            }
            ModKey::AilmentDuration if target == TargetSel::SelfItem => {
                scope.has_weapon && !scope.is_squire_pkt
            }
            ModKey::AilmentDuration if req == TagMask::IGNITE || req == TagMask::CHILL => {
                // The default physical attack alone establishes no enemy ailment window.
                !self.build.deals_no_damage
                    && (self
                        .build
                        .scenario
                        .enemy_ailment_threshold
                        .is_some_and(|v| v > 0.)
                        || (self.build.base_ignite_dps > 0. && req == TagMask::IGNITE))
            }
            ModKey::ChargeRetention => {
                let kinds = if scope.is_src {
                    skill_charges(self.build, self.action)
                } else if self.regulation {
                    TagMask::POWER | TagMask::FRENZY | TagMask::ENDURANCE
                } else {
                    self.charge_types
                };
                kinds != TagMask::NONE && kinds.matches(req, exc)
            }
            ModKey::ChargeDoubleEffect => {
                let kinds = if scope.is_src {
                    self.main_double_charges
                } else {
                    self.global_double_charges
                };
                kinds != TagMask::NONE && kinds.matches(req, exc)
            }
            ModKey::Flag(FlagId::IgnoreInsufficientMana) | ModKey::ManaCostRefund
                if target == TargetSel::SupportedSkill =>
            {
                self.build.skill_costs.is_some()
            }
            ModKey::UseThreshold if req == TagMask::MANA => v0 == 100.,
            ModKey::UseThreshold if req == TagMask::LIFE => roll > 0.,
            ModKey::RearmChance if scope.is_src => self.ctx.matches(req, exc) && v0 > 0.,
            ModKey::IgniteSpreadRadius if target == TargetSel::SelfItem => {
                !scope.is_squire_pkt && v0 == 1.
            }
            ModKey::MovementPenalty if target == TargetSel::SelfItem => {
                !scope.is_squire_pkt
                    && v0.is_finite()
                    && v0 != 0.
                    && v0 > -100.
                    && self
                        .pack
                        .and_then(|p| p.primary_skill_set("ReadiedStancePlayer"))
                        .is_some_and(|s| s.constant(super::ACTION_MOVEMENT) < 0.)
            }
            ModKey::IgniteSpreadRadius if scope.is_src => {
                ((!self.build.deals_no_damage && self.build.can_hit())
                    || self.build.base_ignite_dps > 0.)
                    && v0 > 0.
            }
            ModKey::OnUseResourceLoss if scope.is_src => {
                !["Persistent", "HasReservation", "Triggered"]
                    .iter()
                    .any(|t| has_type(t))
                    && v0 > 0.
            }
            ModKey::Flag(FlagId::MinOrMaxDamage) => !scope.is_squire_pkt && roll == 1.,
            ModKey::Flag(FlagId::LuckyDamage) if target == TargetSel::SelfItem => {
                !scope.is_squire_pkt && roll == 1.
            }
            ModKey::CorruptedBloodOnHitPct if target == TargetSel::SelfItem => {
                !scope.is_squire_pkt && is_pos_finite(roll)
            }
            ModKey::CorruptedBloodOnHitPct if target == TargetSel::Player => {
                !scope.is_squire_pkt && !scope.is_src && is_pos_finite(roll)
            }
            ModKey::PhysicalLeech
            | ModKey::ArmourBreakAmount
            | ModKey::ArmourBreakFromDamage
            | ModKey::Buildup
            | ModKey::ImpalesOnHit
            | ModKey::Flag(FlagId::AlwaysFreeze | FlagId::AlwaysIgnite)
                if target == TargetSel::SelfItem =>
            {
                !scope.is_squire_pkt
            }
            ModKey::MeleeRange if target == TargetSel::SelfItem => {
                !scope.is_squire_pkt
                    && self
                        .build
                        .weapons
                        .iter()
                        .any(|w| w.slot == scope.slot && w.base_range_dm > 0)
            }
            ModKey::ManaWaveRegenPct => {
                scope.pkt_flags & PKT_ACTIVE != 0
                    && roll > 0.
                    && self
                        .build
                        .minion
                        .as_ref()
                        .is_some_and(|m| m.mana_wave.is_some())
            }
            ModKey::AccuracyPerCritBonus => v0 > 0.,
            ModKey::ExcessHitToCritPct | ModKey::WeaponItemAccuracyToPhysPct => {
                !scope.is_src && is_pos_finite(roll)
            }
            ModKey::RevivalSpeed | ModKey::MinionReviveRecovery => {
                self.revival.is_some() && !scope.is_src
            }
            ModKey::LocalWeaponRallyPct if target == TargetSel::SelfItem => {
                !scope.is_squire_pkt && roll > 0.
            }
            ModKey::LocalWeaponPurifyPct if target == TargetSel::SelfItem => {
                !scope.is_squire_pkt && roll >= 0.
            }
            ModKey::Flag(
                FlagId::GrantExecutioner
                | FlagId::DestroyOnKill
                | FlagId::BleedEffectToBloodGround
                | FlagId::FasterBurnAppliesToSpread,
            ) => !scope.is_src && v0 == 1.,
            ModKey::BuriedBladeTriggerLimit => {
                v0 >= 1.
                    && v0.fract() == 0.
                    && (!scope.is_src
                        || has_type("CreatesBuriedBlades")
                        || has_type("BuriedBlade")
                        || (!self.build.deals_no_damage
                            && self.ctx.matches(
                                TagMask::SLAM,
                                TagMask::TOTEM | TagMask::TRIGGERED | TagMask::PROXY,
                            )))
            }
            ModKey::JaggedGroundChance => {
                is_pos_finite(roll)
                    && (!scope.is_src
                        || (!self.build.deals_no_damage
                            && self.ctx.matches(TagMask::SLAM, TagMask::NONE)
                            && !has_type("CannotCreateJaggedGround")))
            }
            ModKey::Flag(FlagId::DoubleAdaptationEffect) => !scope.is_src && (v0 == 0. || v0 == 1.),
            ModKey::Adaptation(AdaptationStat::GainOnHit) => is_pos_finite(roll),
            ModKey::Adaptation(AdaptationStat::Duration) if mode == AggMode::Base => {
                is_pos_finite(roll)
            }
            ModKey::NamedBuffDuration(crate::rules::NamedBuff::OverflowingChalice) => {
                scope.is_src
                    && is_pos_finite(roll)
                    && self.build.skill_cooldown_ms.is_some_and(is_pos_finite)
                    && !has_type("Triggered")
                    && !has_type("UsedByProxy")
                    && self.build.trigger_group.is_none()
            }
            ModKey::PoisonReapplyChance => !scope.is_src && is_pos_finite(roll),
            ModKey::StackInterval(ScenarioVar::DefilerStacks) => !scope.is_src && v0 == 1.,
            ModKey::StackLimit(ScenarioVar::DefilerStacks) => !scope.is_src,
            ModKey::StackGain(ScenarioVar::DefilerStacks)
            | ModKey::StackLoss(ScenarioVar::DefilerStacks) => !scope.is_src && is_pos_finite(roll),
            ModKey::Flag(FlagId::BoneSpellConsumesDefiler) => {
                !scope.is_src && (roll == 0. || roll == 1.)
            }
            ModKey::NamedBuffDuration(_)
            | ModKey::StackGain(_)
            | ModKey::StackLoss(_)
            | ModKey::StackInterval(ScenarioVar::ValourStacks)
            | ModKey::GloryConsumedAttackPct
            | ModKey::RedbladePowerThreshold
            | ModKey::WarcryCorpseExplodePct
            | ModKey::OverkillSplashPct
            | ModKey::MaimAfterUnpinSeconds
            | ModKey::FreeSelfSpellInterval => is_pos_finite(roll),
            ModKey::ExplodeOnKill(_)
                if target == TargetSel::Minion || (scope.to_m && !scope.to_p) =>
            {
                self.has_minion_target(true, scope.is_src) && roll > 0.
            }
            ModKey::ExplodeOnKill(_) => roll > 0.,
            ModKey::KnockbackLimit => {
                scope.is_src
                    && v0 > 0.
                    && self.build.can_hit()
                    && (self.has_mod(
                        ModKey::KnockbackDistance,
                        TagMask::NONE,
                        Some(&bound.instance_id),
                    ) || self.has_mod(
                        ModKey::OnHitChance,
                        TagMask::KNOCKBACK,
                        Some(&bound.instance_id),
                    ))
            }
            ModKey::CrossbowAmmoConserveChance if scope.is_src => self
                .ctx
                .matches(TagMask::ATTACK | TagMask::CROSSBOW, TagMask::GRENADE),
            ModKey::LightningArrowTargets => {
                scope.pkt_flags & PKT_ACTIVE != 0
                    && v0 > 0.
                    && v0.fract() == 0.
                    && self.ctx.matches(req, exc)
            }
            ModKey::ObjectHitLimit => {
                // Spectral bells have their own durability, but the equipment
                // modifier explicitly applies to Tempest Bells only.
                roll.fract() == 0.
                    && ((scope.pkt_flags & PKT_ACTIVE != 0 && roll > 0.)
                        || (!scope.is_src
                            && target == TargetSel::Player
                            && has_type("IsTempestBell")))
            }
            ModKey::CorpseRetention => {
                matches!(self.action, Some(Action::Cores(_) | Action::Ritual(_)))
            }
            ModKey::Flag(
                FlagId::LoseRageAtMaximum
                | FlagId::WarcryInflictsBlind
                | FlagId::ChillingGroundOnFreeze
                | FlagId::NoInherentRageLoss
                | FlagId::CrossFlaskRecovery
                | FlagId::BlindedEnemiesNoDamagingAilments
                | FlagId::LightRadiusToIgniteMagnitude,
            ) => !scope.is_src && v0 == 1.,
            ModKey::Flag(FlagId::LightRadiusToAreaOfEffect) => {
                scope.is_src
                    && v0 == 1.
                    && has_type("Area")
                    && self
                        .build
                        .skill_level
                        .as_ref()
                        .is_some_and(|(id, _)| id == "RadiancePlayer")
            }
            ModKey::ImmobiliseThreshold => !scope.is_src && roll > 0. && roll <= 100.,
            ModKey::FreeCharmChance => !scope.is_src && is_pos_finite(roll),
            ModKey::MinionDeathManaRecoupPct => {
                scope.is_src
                    && is_pos_finite(roll)
                    && has_type("Persistent")
                    && has_type("CreatesMinion")
                    && self.active_skill_revives()
            }
            ModKey::Charge(crate::rules::Charge::RandomOnMaxRage) => !scope.is_src && v0 > 0.,
            ModKey::RageRetention => self.has_mod(
                ModKey::UseThreshold,
                TagMask::RAGE,
                scope.is_src.then_some(&bound.instance_id),
            ),
            ModKey::AncestralInterval
            | ModKey::AncestralUses
            | ModKey::BoostsOnParry
            | ModKey::ParryBoostCooldown
            | ModKey::ParryBoostDuration => scope.is_src && self.ctx.matches(req, exc),
            ModKey::WallLength | ModKey::Flag(FlagId::WallOnFissure) => {
                matches!(self.action, Some(Action::Wall(_))) && self.ctx.matches(req, exc)
            }
            ModKey::DecayConsumption | ModKey::DecayBonusDps => {
                scope.is_src
                    && self.has_mod(
                        ModKey::Damage,
                        TagMask::DOT | TagMask::CHAOS,
                        Some(&bound.instance_id),
                    )
            }
            ModKey::Damage if unit == crate::UnitKind::PerMinute => {
                scope.pkt_flags & PKT_ACTIVE != 0 && roll >= 0.
            }
            ModKey::Damage | ModKey::ExposureDuration if scope.is_src && req == TagMask::WARCRY => {
                self.build.can_hit() && self.ctx.matches(req, exc)
            }
            ModKey::BaseFissures | ModKey::ExtraFissures if scope.is_src => {
                self.ctx.matches(req, exc)
            }
            _ => skill_mod_applicable(
                self.build,
                self.ctx,
                target,
                key,
                scope.is_src,
                roll,
                slot_v,
            )
            .unwrap_or(true),
        }
    }

    fn local_strike_boost_applicable(
        &self,
        scope: PacketScope,
        bound: &BoundEffect,
        key: ModKey,
        v0: f64,
    ) -> Applicability {
        if scope.is_squire_pkt || !is_pos_finite(v0) {
            return Applicability::Reject("unexecuted_mod_key");
        }
        let has_type = |ty| crate::resolve::has_ci(&self.build.active_skill_types, ty);
        let strike_eligible = self.build.spell_base.is_none()
            && self.build.attack_base.is_none()
            && self
                .ctx
                .matches(TagMask::STRIKE, TagMask::TOTEM | TagMask::TRIGGERED)
            && !has_type("UsedByProxy")
            && (key != ModKey::AncestralInterval || !has_type("CannotSpiritStrike"));
        if !strike_eligible {
            // Neither local strike timer grants a boost to an unrelated skill.
            return Applicability::Allow;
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
    fn has_native_target(&self, kind: &str) -> bool {
        crate::resolve::has_ci(&self.build.active_skill_types, kind)
            || self.build.active_buffs.iter().any(|(id, _)| {
                self.pack
                    .and_then(|p| p.primary_skill_set(id))
                    .is_none_or(|s| crate::resolve::has_ci(&s.skill_types, kind))
            })
    }

    fn reroll_crit_loss_pct(&self, scope: PacketScope, v0: f64) -> Option<f64> {
        if (1.0..=100.0).contains(&-v0) {
            return Some(-v0);
        }
        // CSD for Inevitable [Attack] Critical Hits has no numeric placeholder, so clipboard/WeGame
        // decodes it as `1.0`; resolve the official per-reroll penalty from `pack.passives`.
        if v0 != 1.0 || scope.is_src {
            return None;
        }
        const KEY: &str =
            "oracle_hits_eventually_crit_with_critical_strike_multiplier_+%_final_per_failed_roll";
        let native = self.pack?.passives.iter().find_map(|p| {
            p.stats
                .iter()
                .find_map(|(id, v)| (id == KEY).then_some(f64::from(*v)))
        })?;
        (1.0..=100.0).contains(&-native).then_some(-native)
    }

    fn active_skill_revives(&self) -> bool {
        self.build
            .skill_level
            .as_ref()
            .and_then(|(id, _)| self.pack?.primary_skill_set(id))
            .is_some_and(|s| crate::resolve::has_ci(&s.implicit_stats, "is_resummoning_minion"))
    }

    fn active_skill_is_temp_minion(&self) -> bool {
        crate::resolve::has_ci(&self.build.active_skill_types, "CreatesMinion")
            && !crate::resolve::has_ci(&self.build.active_skill_types, "Offering")
            && !self.active_skill_revives()
    }

    fn has_temp_minion_target(&self) -> bool {
        self.active_skill_is_temp_minion()
            || self.build.active_buffs.iter().any(|(id, _)| {
                self.pack
                    .and_then(|p| p.primary_skill_set(id))
                    .is_none_or(is_temp_minion_set)
            })
    }

    fn extra_limit_applicable(
        &self,
        scope: PacketScope,
        target: TargetSel,
        req: TagMask,
        exc: TagMask,
        roll: f64,
    ) -> bool {
        if roll.fract() != 0. {
            return false;
        }
        if req == TagMask::MINION {
            return self.action_limit == Some(req)
                || (self.limited
                    && self.skill_tags.matches(req, exc)
                    && self.active_skill_is_temp_minion())
                || (!scope.is_src
                    && target == TargetSel::Player
                    && self
                        .buffs
                        .iter()
                        .any(|b| b.accepts_limit(req, exc) && b.is_temp_minion));
        }
        (self.limited && self.skill_tags.matches(req, exc))
            || (!scope.is_src
                && target == TargetSel::Player
                && self.buffs.iter().any(|b| b.accepts_limit(req, exc)))
    }

    fn target_executes_mod(
        &self,
        scope: PacketScope,
        target: TargetSel,
        key: ModKey,
        mode: AggMode,
        req: TagMask,
    ) -> bool {
        if key == ModKey::DamageMax
            && (target == TargetSel::Minion || scope.to_m)
            && !self.build.minion.as_ref().is_some_and(|m| {
                !m.deals_no_damage
                    && (!scope.is_src || !m.is_secondary)
                    && (m.native_damage_range.is_some()
                        || m.is_squire && !self.build.squire_weapons.is_empty())
            })
        {
            return false;
        }
        match target {
            TargetSel::SelfItem => scope.has_weapon && key.is_executed_on(target, mode, req),
            TargetSel::BuffOwner => scope.to_p && key.is_executed_on(TargetSel::Player, mode, req),
            TargetSel::Player | TargetSel::SupportedSkill => {
                (scope.to_p || scope.to_m)
                    && (!scope.to_p || key.is_executed_on(TargetSel::Player, mode, req))
                    && (!scope.to_m || key.is_executed_on(TargetSel::Minion, mode, req))
                    && !(scope.to_p
                        && !scope.to_m
                        && self.build.deals_no_damage
                        && scope.is_src
                        && matches!(key, ModKey::DamageMax))
            }
            other => key.is_executed_on(other, mode, req),
        }
    }
}

/// Mutable routing state accumulated across Stage 2 effects.
struct ActorRouter {
    mods: ModStore,
    local_w: BTreeMap<SlotKind, LocalWeaponMods>,
    squire_local_w: BTreeMap<SlotKind, LocalWeaponMods>,
    archon: Option<ArchonGrants>,
    tactician_buff: Option<String>,
    gate: CoverageGate,
    last_rejected: Option<(SourceInstanceId, usize)>,
    rejected_sources: Vec<(SourceInstanceId, usize)>,
}

impl ActorRouter {
    fn new(build: &BuildSpec, pack: Option<&crate::GamePack>, gate: CoverageGate) -> Self {
        let mut mods = ModStore::default();
        if let Some(pack) = pack {
            mods.connected = crate::SkillStatSetRecord::support_counts(
                build
                    .linked_supports
                    .iter()
                    .filter_map(|id| pack.primary_skill_set(id)),
            );
        }
        Self {
            mods,
            local_w: BTreeMap::new(),
            squire_local_w: BTreeMap::new(),
            archon: None,
            tactician_buff: None,
            gate,
            last_rejected: None,
            rejected_sources: Vec::new(),
        }
    }

    fn matches_last_rejected(&self, id: &SourceInstanceId, group: usize) -> bool {
        self.last_rejected
            .as_ref()
            .is_some_and(|(prev, g)| prev == id && *g == group)
    }

    fn reject(&mut self, bound: &BoundEffect, group: usize, reason: &'static str) {
        if !self.matches_last_rejected(&bound.instance_id, group) {
            self.gate.reject(bound, reason);
            let source = (bound.instance_id.clone(), group);
            self.last_rejected = Some(source.clone());
            self.rejected_sources.push(source);
        }
    }

    fn mark_rejected_effects(&self, effects: &mut [(SlotKind, u8, usize, BoundEffect)]) {
        if self.rejected_sources.is_empty() {
            return;
        }
        for (_, flags, group, bound) in effects {
            if self
                .rejected_sources
                .iter()
                .any(|(id, g)| id == &bound.instance_id && g == group)
            {
                *flags |= PKT_REJECTED;
            }
        }
    }

    fn local_map_mut(&mut self, is_squire_pkt: bool) -> &mut BTreeMap<SlotKind, LocalWeaponMods> {
        if is_squire_pkt {
            &mut self.squire_local_w
        } else {
            &mut self.local_w
        }
    }

    fn process_effect(
        &mut self,
        acx: &ActorBuildCtx<'_>,
        raw_slot: SlotKind,
        pkt_flags: u8,
        group: usize,
        bound: &BoundEffect,
    ) {
        if self.matches_last_rejected(&bound.instance_id, group) {
            return;
        }
        let scope = acx.bind_packet_scope(raw_slot, pkt_flags, &bound.op);
        if acx.is_illegal_aura_grant(scope, &bound.op) {
            self.reject(bound, group, "unexecuted_mod_key");
            return;
        }
        let roll = match acx.eval_roll(bound) {
            Ok(v) => v,
            Err(reason) => {
                self.reject(bound, group, reason);
                return;
            }
        };
        if let EffectOp::AddDamageRange {
            window_ms: Some(w), ..
        }
        | EffectOp::ConvertOrGain {
            window_ms: Some(w), ..
        } = &bound.op
            && !acx.window_active(w, &bound.slot_values)
        {
            return;
        }
        match &bound.op {
            EffectOp::Mod { .. } => self.route_mod(acx, scope, group, bound, roll),
            EffectOp::AddDamageRange { .. } => self.route_damage_range(acx, scope, group, bound),
            EffectOp::ConvertOrGain { .. } => self.route_conversion(acx, scope, group, bound, roll),
            EffectOp::GemBonus(_) => self.reject(bound, group, "missing_skill_target"),
            EffectOp::Plugin { .. } | EffectOp::NoCombatEffect => {}
        }
    }

    fn route_mod(
        &mut self,
        acx: &ActorBuildCtx<'_>,
        scope: PacketScope,
        group: usize,
        bound: &BoundEffect,
        roll: f64,
    ) {
        let EffectOp::Mod {
            target,
            key,
            mode,
            unit,
            req,
            exc,
            expr,
            tags,
        } = &bound.op
        else {
            unreachable!()
        };
        match acx.check_mod_applicability(
            scope,
            bound,
            roll,
            &mut self.archon,
            &mut self.tactician_buff,
        ) {
            Applicability::Allow => {}
            Applicability::Skip => return,
            Applicability::Inactive(reason) => {
                if scope.pkt_flags & super::PKT_GLOBAL_ROLL != 0
                    && matches!(
                        target,
                        TargetSel::Player | TargetSel::Shade | TargetSel::Minion
                    )
                    && acx.target_executes_mod(scope, *target, *key, *mode, *req)
                {
                    self.gate.deactivate(bound, reason);
                } else {
                    self.reject(bound, group, "unexecuted_mod_key");
                }
                return;
            }
            Applicability::Reject(reason) => {
                self.reject(bound, group, reason);
                return;
            }
        }
        if !acx.target_executes_mod(scope, *target, *key, *mode, *req) {
            self.reject(bound, group, "unexecuted_mod_key");
            return;
        }
        if !base_plus_per_var_ready(expr, acx.init_snap) {
            return;
        }

        let val = if *key == ModKey::RerollCritLoss {
            acx.reroll_crit_loss_pct(scope, slot_val(&bound.slot_values, 0))
                .unwrap_or_else(|| unit.normalize(roll))
        } else {
            unit.normalize(roll)
        };
        // A local proc belongs to the striking weapon. A dual-wield kill needs a hand.
        let local_proc = *target == TargetSel::SelfItem
            && matches!(
                key,
                ModKey::OnKillChance
                    | ModKey::OnHitChance
                    | ModKey::GainOnHit
                    | ModKey::AilmentDuration
            );
        if local_proc && !scope.is_squire_pkt && acx.build.attack_base.is_some() {
            // The equipped weapon did not deliver this attack.
            return;
        }
        if local_proc && (scope.is_squire_pkt || acx.build.weapons.len() != 1) {
            self.reject(bound, group, "unexecuted_mod_key");
            return;
        }
        if *target == TargetSel::SelfItem && !local_proc {
            if acx.init_snap.has_ambiguous_low_es()
                && tags.iter().any(mod_store::tag_reads_current_es)
            {
                self.reject(
                    bound,
                    group,
                    "missing_scenario_input:missing_energy_shield_pct",
                );
                return;
            }
            let Some(ev) = eval_tags(val, tags, acx.init_snap) else {
                return;
            };
            let ok = self
                .local_map_mut(scope.is_squire_pkt)
                .entry(scope.slot)
                .or_default()
                .apply_mod(*key, *mode, *req, *exc, ev);
            if !ok {
                self.reject(bound, group, "unexecuted_mod_key");
            }
            return;
        }
        if is_buff_owned_surge(*target, *key, *req, scope.is_src, acx.buffs) {
            return;
        }

        // Preserve penalties and passive grants based on equipment, even when gear cannot grant Spirit.
        let mut required = *req;
        if *key == ModKey::Spirit
            && val > 0.
            && (scope.slot.is_weapon()
                || scope.slot.is_armour_or_shield()
                || matches!(scope.slot, SlotKind::Quiver | SlotKind::Jewellery)
                || bound
                    .slot_values
                    .iter()
                    .any(|s| s.stat_id == "base_spirit_from_equipment"))
        {
            required |= TagMask::EQUIPMENT;
        }
        let entry = mod_store::ModEntry {
            skill_only: !scope.grant
                && *target != TargetSel::BuffOwner
                && (scope.is_src || *target == TargetSel::SupportedSkill),
            mode: *mode,
            val,
            req: required,
            exc: *exc,
            tags: tags.clone(),
        };
        if local_proc || *target == TargetSel::BuffOwner {
            self.mods.add(TargetSel::Player, *key, entry);
        } else if matches!(target, TargetSel::Player | TargetSel::SupportedSkill) {
            if scope.to_p && scope.to_m && *key != ModKey::SkillDuration {
                self.mods.add(TargetSel::Player, *key, entry.clone());
                self.mods.add(TargetSel::Minion, *key, entry);
            } else if scope.to_p {
                self.mods.add(TargetSel::Player, *key, entry);
            } else if scope.to_m {
                self.mods.add(TargetSel::Minion, *key, entry);
            }
        } else {
            self.mods.add(*target, *key, entry);
            if scope.grant
                && acx.build.minion.is_some()
                && !key.is_executed_on(TargetSel::Minion, *mode, *req)
            {
                // The grant is known but the recipient cannot use this stat yet.
                self.reject(bound, group, "unexecuted_mod_key");
            }
        }
    }

    fn route_damage_range(
        &mut self,
        acx: &ActorBuildCtx<'_>,
        scope: PacketScope,
        group: usize,
        bound: &BoundEffect,
    ) {
        let EffectOp::AddDamageRange {
            target,
            req,
            exc,
            element,
            min_slot,
            max_slot,
            tags,
            ..
        } = &bound.op
        else {
            unreachable!()
        };
        let lo = slot_val(&bound.slot_values, *min_slot);
        let hi = bound.slot_values.get(*max_slot).map_or(lo, |s| s.value);
        if *target == TargetSel::SelfItem && scope.has_weapon {
            if acx.init_snap.has_ambiguous_low_es()
                && tags.iter().any(mod_store::tag_reads_current_es)
            {
                self.reject(
                    bound,
                    group,
                    "missing_scenario_input:missing_energy_shield_pct",
                );
                return;
            }
            if let (Some(a), Some(b)) = (
                eval_tags(lo, tags, acx.init_snap),
                eval_tags(hi, tags, acx.init_snap),
            ) {
                let lw = self
                    .local_map_mut(scope.is_squire_pkt)
                    .entry(scope.slot)
                    .or_default();
                lw.add_min[element.idx()] += a;
                lw.add_max[element.idx()] += b;
            }
            return;
        }
        let to_minion = acx.build.minion.is_some()
            && (*target == TargetSel::Minion
                || (scope.is_squire_pkt && *target == TargetSel::Player));
        if scope.grant || to_minion {
            self.mods.add(
                if scope.grant {
                    *target
                } else {
                    TargetSel::Minion
                },
                ModKey::Damage,
                mod_store::ModEntry {
                    skill_only: scope.is_src,
                    mode: AggMode::Base,
                    val: (lo + hi) * 0.5,
                    req: *req | TagMask::damage_ctx(*element),
                    exc: *exc,
                    tags: tags.clone(),
                },
            );
            return;
        }
        let ok = acx.hit_player_ok(scope, *target, *req);
        if scope.to_m || !ok {
            self.reject(bound, group, "unexecuted_mod_key");
        }
        if ok {
            let skill_only = *target != TargetSel::BuffOwner
                && (scope.is_src || *target == TargetSel::SupportedSkill);
            self.mods.add_range(&bound.op, lo, hi, skill_only);
        }
    }

    fn route_conversion(
        &mut self,
        acx: &ActorBuildCtx<'_>,
        scope: PacketScope,
        group: usize,
        bound: &BoundEffect,
        roll: f64,
    ) {
        let EffectOp::ConvertOrGain {
            target, req, tags, ..
        } = &bound.op
        else {
            unreachable!()
        };
        let no_unmodeled = (*req & TagMask::UNMODELED_TAGS) == TagMask::NONE;
        let actor = match target {
            TargetSel::Minion | TargetSel::AlliesInPresence if no_unmodeled => *target,
            TargetSel::Enemy if scope.to_p && !scope.to_m && *req == TagMask::NONE => {
                TargetSel::Enemy
            }
            TargetSel::Player | TargetSel::SupportedSkill
                if scope.to_m
                    && scope.is_src
                    && acx.build.packet_targets.contains_key(&bound.instance_id.0)
                    && tags.is_empty()
                    && no_unmodeled
                    && acx
                        .build
                        .minion
                        .as_ref()
                        .is_some_and(|m| !m.deals_no_damage && !m.is_secondary) =>
            {
                // Only a native target match proves which actors own the hit.
                self.mods
                    .add_conversion(TargetSel::Minion, &bound.op, roll, true);
                if !scope.to_p || acx.build.deals_no_damage {
                    return;
                }
                TargetSel::Player
            }
            _ => {
                let ok = acx.hit_player_ok(scope, *target, *req);
                if scope.to_m || !ok {
                    self.reject(bound, group, "unexecuted_mod_key");
                }
                if !ok {
                    return;
                }
                TargetSel::Player
            }
        };
        self.mods.add_conversion(
            actor,
            &bound.op,
            roll,
            scope.is_src && *target != TargetSel::BuffOwner,
        );
    }
}

fn slot_val(slots: &[StatSlot], i: usize) -> f64 {
    slots.get(i).map_or(0.0, |s| s.value)
}

fn base_plus_per_var_ready(expr: &ValueExpr, snap: &StatSnapshot) -> bool {
    let ValueExpr::BasePlusPerVar { var, .. } = expr else {
        return true;
    };
    let c = snap.var(*var);
    snap.has_cond(ConditionKey::EffectiveMode)
        && c.is_finite()
        && c >= 1.0
        && (c - c.round()).abs() < 1e-9
}

pub(super) fn is_temp_minion_set(set: &crate::SkillStatSetRecord) -> bool {
    crate::resolve::has_ci(&set.skill_types, "CreatesMinion")
        && !crate::resolve::has_ci(&set.skill_types, "Offering")
        && !crate::resolve::has_ci(&set.implicit_stats, "is_resummoning_minion")
}

fn inject_archon_grants(mods: &mut ModStore, grants: [(ModKey, TagMask, f64); 4]) {
    for (key, req, val) in grants {
        mods.add(
            TargetSel::Player,
            key,
            mod_store::ModEntry {
                skill_only: false,
                val,
                req,
                exc: TagMask::NONE,
                mode: AggMode::More,
                tags: vec![ModTag::BuffGrant(
                    crate::rules::StatRef::ElementalArchonEffect,
                )],
            },
        );
    }
}

fn settle_weapons(
    weapons: &[WeaponSpec],
    locals: &BTreeMap<SlotKind, LocalWeaponMods>,
    quals: [f64; 2],
) -> Vec<SettledWeapon> {
    let empty = LocalWeaponMods::default();
    weapons
        .iter()
        .map(|w| {
            let lw = locals.get(&w.slot).unwrap_or(&empty);
            let qual = w.slot.weapon_index().map_or(0., |i| quals[i]);
            let (base_min, base_max) = hit::settle_weapon_base(w, lw, qual);
            SettledWeapon {
                slot: w.slot,
                unscalable_phys: 0.,
                base_min,
                base_max,
                local_aps: w.base_aps * (1.0 + lw.aps_pct / 100.0),
                strike_range: (f64::from(w.base_range_dm) + lw.range).max(0.)
                    * (1. + lw.range_inc / 100.).max(0.),
                base_crit_pct: ((w.base_crit_pct + lw.crit_flat)
                    * (1.0 + lw.crit_pct / 100.0).max(0.0))
                .max(0.0),
                lw: lw.clone(),
                ignore_poison_cap: w.ignore_poison_cap,
                base_poison_dps: w.base_poison_dps,
            }
        })
        .collect()
}

fn emit_rally_aura(settled_weapons: &[SettledWeapon], mods: &mut ModStore) {
    // shortcut: dual-wield RallyAura assumes each hand stacks additively, pending in-game confirmation.
    for w in settled_weapons {
        if w.lw.ally_rally_pct <= 0. {
            continue;
        }
        for dt in DamageType::ALL {
            let avg = (w.base_min[dt.idx()] + w.base_max[dt.idx()]) * 0.5;
            let granted = avg * w.lw.ally_rally_pct / 100.;
            if granted <= 0. {
                continue;
            }
            mods.add(
                TargetSel::AlliesInPresence,
                ModKey::Damage,
                mod_store::ModEntry {
                    skill_only: false,
                    mode: AggMode::Base,
                    val: granted,
                    req: TagMask::ATTACK | TagMask::element_req(dt),
                    exc: TagMask::NONE,
                    tags: Vec::new(),
                },
            );
        }
    }
}

/// Inherent animal form bonuses verified from official PoE2 1.0 form keywords.
fn inject_shapeshift_form_bonuses(build: &BuildSpec, snap: &StatSnapshot, mods: &mut ModStore) {
    let has = |ty| crate::resolve::has_ci(&build.active_skill_types, ty);
    let (wolf, bear, wyvern) = (has("Wolf"), has("Bear"), has("Wyvern"));
    if !wolf && !bear && !wyvern {
        return;
    }
    let scale = mods
        .view(TargetSel::Player, snap)
        .mult(ModKey::BuffEffect, TagMask::SHAPESHIFT);
    let mut push = |key, mode, req, val: f64, tags| {
        let val = val * scale;
        if val != 0. {
            mods.add(
                TargetSel::Player,
                key,
                mod_store::ModEntry {
                    skill_only: false,
                    mode,
                    val,
                    req,
                    exc: TagMask::NONE,
                    tags,
                },
            );
        }
    };
    if wolf {
        push(
            ModKey::MovementSpeed,
            AggMode::Inc,
            TagMask::NONE,
            30.,
            vec![ModTag::Cond(ConditionKey::Sprinting, true)],
        );
    }
    if bear {
        push(
            ModKey::Armour,
            AggMode::Base,
            TagMask::NONE,
            10. + 10. * f64::from(build.level),
            Vec::new(),
        );
        push(
            ModKey::ArmourAppliesToElem,
            AggMode::Base,
            TagMask::ELEM,
            30.,
            Vec::new(),
        );
    }
    if wyvern {
        // `EsRechargeDelay` stores negated percent (`1.0 - inc/100`), so `-50` is 50% faster start.
        push(
            ModKey::EsRechargeDelay,
            AggMode::Inc,
            TagMask::NONE,
            -50.,
            Vec::new(),
        );
        push(
            ModKey::StunThreshold,
            AggMode::Inc,
            TagMask::NONE,
            50.,
            Vec::new(),
        );
        push(
            ModKey::AilmentThreshold,
            AggMode::Inc,
            TagMask::NONE,
            50.,
            Vec::new(),
        );
    }
}

pub(crate) fn active_tactician_totem_buff<'a>(
    build: &BuildSpec,
    pack: &'a crate::GamePack,
) -> Option<&'a str> {
    let main = build.skill_level.as_ref().map(|(id, _)| id.as_str());
    let main_set = main.and_then(|id| pack.primary_skill_set(id).filter(|s| !s.is_support));
    let trigger_host = build.trigger_group.as_ref().map(|tg| tg.owner.0.as_str());
    if let Some(buff) = [main, build.skill_parent.as_deref(), trigger_host]
        .into_iter()
        .flatten()
        .find_map(|id| {
            let set = pack.primary_skill_set(id).filter(|s| !s.is_support)?;
            set.tactician_buff.as_deref().or_else(|| {
                // Totem attack/projectile sub-skills (e.g. SiegeBallistaProjectilePlayer,
                // ShockwaveTotemQuakePlayer) are granted by their owning totem skill set.
                pack.skill_sets
                    .iter()
                    .find(|s| {
                        s.is_primary
                            && !s.is_support
                            && s.tactician_buff.is_some()
                            && s.additional_granted_effects.iter().any(|g| g == id)
                    })
                    .and_then(|s| s.tactician_buff.as_deref())
            })
        })
    {
        return Some(buff);
    }
    let main_set = main_set?;
    // Meta-totem container in the same socket group (e.g. Mortar Cannon + Explosive Grenade).
    if let Some(host_id) = build.meta_totem_host.as_deref()
        && let Some(owner) = pack.primary_skill_set(host_id).filter(|s| !s.is_support)
        && let Some(buff) = owner.tactician_buff.as_deref()
        && crate::resolve::gems::meta_link(pack, owner, main_set).is_some()
    {
        return Some(buff);
    }
    // Direct meta-totem support link (e.g. `linked_supports: ["SupportMortarCannonPlayer"]`).
    let support_ids =
        build
            .linked_supports
            .iter()
            .map(String::as_str)
            .chain(
                build
                    .supports
                    .iter()
                    .filter_map(|s| match &s.packet.domain {
                        crate::SourceDomain::Skill { effect_id, .. } => Some(effect_id.as_str()),
                        _ => None,
                    }),
            );
    for sup_id in support_ids {
        if let Some(owner) = pack.skill_sets.iter().find(|s| {
            s.is_primary
                && !s.is_support
                && s.tactician_buff.is_some()
                && s.additional_granted_effects.iter().any(|g| g == sup_id)
        }) && crate::resolve::gems::meta_link(pack, owner, main_set).is_some()
        {
            return owner.tactician_buff.as_deref();
        }
    }
    None
}

#[allow(clippy::too_many_arguments)]
fn inject_template_stat(
    registry: &crate::BindingRegistry,
    mods: &mut ModStore,
    extra_conds: &mut BTreeSet<ConditionKey>,
    gate: &mut CoverageGate,
    source: &str,
    stat_id: &str,
    raw_val: f64,
    fixed_tags: &[ModTag],
    scale_tag: Option<&ModTag>,
) -> bool {
    let Some(ops) = registry.single_ops(stat_id) else {
        gate.unsupported
            .log(source, stat_id, raw_val, "unmapped_stat_id");
        return false;
    };
    let mut injected = false;
    for op in ops.iter() {
        match op {
            EffectOp::NoCombatEffect => {}
            EffectOp::Mod {
                target: TargetSel::Player,
                key,
                mode,
                unit,
                req,
                exc,
                expr,
                tags,
            } => {
                let roll = match expr {
                    ValueExpr::Slot(0) => raw_val,
                    ValueExpr::Const(v) => *v,
                    _ => {
                        gate.unsupported
                            .log(source, stat_id, raw_val, "unexecuted_mod_key");
                        continue;
                    }
                };
                if !key.is_executed_on(TargetSel::Player, *mode, *req) {
                    gate.unsupported
                        .log(source, stat_id, raw_val, "unexecuted_mod_key");
                    continue;
                }
                let mut combined = tags.clone();
                combined.extend(fixed_tags.iter().cloned());
                if let Some(scale) = scale_tag
                    && matches!(expr, ValueExpr::Slot(_))
                    && !matches!(key, ModKey::Flag(_) | ModKey::SelfImmunity)
                {
                    combined.push(scale.clone());
                }
                for tag in tags {
                    if let ModTag::Cond(c, _) = *tag {
                        extra_conds.insert(c);
                    }
                }
                mods.add(
                    TargetSel::Player,
                    *key,
                    mod_store::ModEntry {
                        skill_only: false,
                        mode: *mode,
                        val: unit.normalize(roll),
                        req: *req,
                        exc: *exc,
                        tags: combined,
                    },
                );
                injected = true;
            }
            EffectOp::ConvertOrGain {
                target: TargetSel::Player,
                expr,
                tags,
                window_ms: None,
                ..
            } => {
                let roll = match expr {
                    ValueExpr::Slot(0) => raw_val,
                    ValueExpr::Const(v) => *v,
                    _ => {
                        gate.unsupported
                            .log(source, stat_id, raw_val, "unexecuted_mod_key");
                        continue;
                    }
                };
                let mut combined = tags.clone();
                combined.extend(fixed_tags.iter().cloned());
                if let Some(scale) = scale_tag
                    && matches!(expr, ValueExpr::Slot(_))
                {
                    combined.push(scale.clone());
                }
                for tag in tags {
                    if let ModTag::Cond(c, _) = *tag {
                        extra_conds.insert(c);
                    }
                }
                let mut adjusted = op.clone();
                if let EffectOp::ConvertOrGain { tags: op_tags, .. } = &mut adjusted {
                    *op_tags = combined;
                }
                mods.add_conversion(TargetSel::Player, &adjusted, roll, false);
                injected = true;
            }
            _ => {
                gate.unsupported
                    .log(source, stat_id, raw_val, "unexecuted_mod_key");
            }
        }
    }
    injected
}

#[allow(clippy::too_many_arguments)]
fn inject_charm_buffs(
    build: &BuildSpec,
    pack: Option<&crate::GamePack>,
    registry: &crate::BindingRegistry,
    flasks: &[super::flasks::Equipped<'_>],
    charm_slots: f64,
    init_snap: &StatSnapshot,
    mods: &mut ModStore,
    extra_conds: &mut BTreeSet<ConditionKey>,
    gate: &mut CoverageGate,
) -> bool {
    let Some(pack) = pack else {
        return false;
    };
    let cap = charm_slots.clamp(0., 6.).floor() as usize;
    if cap == 0 {
        return false;
    }
    // Preserve packet slot positions for rejected/ambiguous charms so they still occupy their
    // real belt slots fail-closed instead of losing sort order to higher slots.
    let mut fallback_slots = BTreeMap::<&str, (Vec<u8>, Option<u8>)>::new();
    for p in &build.packets {
        if p.domain.slot() == SlotKind::Charm
            && let Some(c) = p.provenance.charm
            && (1..=6).contains(&c.slot)
        {
            let (slots, min_slot) = fallback_slots
                .entry(p.provenance.entity_id.as_str())
                .or_default();
            if !slots.contains(&c.slot) {
                slots.push(c.slot);
            }
            *min_slot = Some(min_slot.map_or(c.slot, |prev| prev.min(c.slot)));
        }
    }
    for (slots, _) in fallback_slots.values_mut() {
        slots.sort_unstable();
        slots.reverse();
    }
    let mut equipped: Vec<_> = build
        .equipped_bases
        .iter()
        .enumerate()
        .filter_map(|(index, (slot, id))| {
            if *slot != SlotKind::Charm {
                return None;
            }
            let base = pack
                .base_item(id)
                .filter(|b| crate::resolve::base_fits_slot(SlotKind::Charm, b))?;
            let validated = flasks
                .iter()
                .find(|f| f.slot == SlotKind::Charm && f.index == index);
            let slot_order = validated.and_then(|f| f.charm).map(|c| c.slot).or_else(|| {
                validated.is_none().then(|| {
                    fallback_slots
                        .get_mut(id.as_str())
                        .and_then(|(s, min)| s.pop().or(*min))
                })?
            });
            Some((slot_order, index, validated.map(|f| (base, f))))
        })
        .collect();
    equipped.sort_unstable_by_key(|&(slot_order, index, _)| (slot_order.unwrap_or(u8::MAX), index));

    let mut seen_bases = BTreeSet::new();
    let mut any_combat = false;
    let fixed_tags = [ModTag::Cond(ConditionKey::CharmActive, false)];
    let scale_tag = ModTag::BuffGrant(crate::rules::StatRef::CharmEffect);
    for (_, index, maybe_entry) in equipped.into_iter().take(cap) {
        let Some((base, flask)) = maybe_entry else {
            continue;
        };
        if !flask.is_usable_charm(mods.view(TargetSel::Player, init_snap)) {
            continue;
        }
        if !seen_bases.insert(base.id.as_str()) {
            continue;
        }
        let source = format!("base:{index}:{}", base.id);
        for (stat_id, raw_val) in &base.flask_buff_stats {
            any_combat |= inject_template_stat(
                registry,
                mods,
                extra_conds,
                gate,
                &source,
                stat_id,
                f64::from(*raw_val),
                &fixed_tags,
                Some(&scale_tag),
            );
        }
    }
    any_combat
}

#[allow(clippy::too_many_arguments)]
fn inject_tactician_aura(
    buff_id: &str,
    aura_eff: f64,
    pack: Option<&crate::GamePack>,
    registry: &crate::BindingRegistry,
    mods: &mut ModStore,
    extra_conds: &mut BTreeSet<ConditionKey>,
    gate: &mut CoverageGate,
) {
    let Some(template) = pack.and_then(|p| p.buff_templates.get(buff_id)) else {
        return;
    };
    let source = format!("tactician_aura:{buff_id}");
    let aura_mult = (1.0 + aura_eff / 100.0).max(0.0);
    for (stat_id, raw_val) in &template.stats {
        let scaled = (f64::from(*raw_val) * aura_mult).trunc();
        inject_template_stat(
            registry,
            mods,
            extra_conds,
            gate,
            &source,
            stat_id,
            scaled,
            &[],
            None,
        );
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn stage2_actor_inputs(
    build: &BuildSpec,
    resolved: &mut ResolvedBuild,
    registry: &crate::BindingRegistry,
    pack: Option<&crate::GamePack>,
    flasks: &[super::flasks::Equipped<'_>],
    ctx: TagMask,
    init_snap: &StatSnapshot,
    buffs: &[buffs::BuffInput],
    aura_eff: f64,
) -> ActorInputs {
    let mut router = ActorRouter::new(build, pack, std::mem::take(&mut resolved.coverage_gate));
    {
        let acx = ActorBuildCtx::new(build, resolved, pack, ctx, init_snap, buffs);
        for &(raw_slot, pkt_flags, group, ref bound) in &resolved.effects {
            router.process_effect(&acx, raw_slot, pkt_flags, group, bound);
        }
    }
    router.mark_rejected_effects(&mut resolved.effects);
    resolved.coverage_gate = router.gate;
    let buff_archon = buffs
        .iter()
        .any(|b| b.local.mods.contains(ModKey::ArchonOnIgniteChance));
    let archon_grants = router.archon.or_else(|| {
        buff_archon
            .then(|| pack.and_then(crate::plugins::archon::grants))
            .flatten()
    });
    let archon_duration = archon_grants.map(|(dur, _)| dur);
    if let Some((_, grants)) = archon_grants {
        inject_archon_grants(&mut router.mods, grants);
    }
    if let Some(buff_id) = router.tactician_buff.as_deref() {
        inject_tactician_aura(
            buff_id,
            aura_eff,
            pack,
            registry,
            &mut router.mods,
            &mut resolved.buff_conds,
            &mut resolved.coverage_gate,
        );
    }
    let has_charm_buff = inject_charm_buffs(
        build,
        pack,
        registry,
        flasks,
        resolved.charm_slots,
        init_snap,
        &mut router.mods,
        &mut resolved.buff_conds,
        &mut resolved.coverage_gate,
    );
    buffs::inject_actor_buffs(
        &mut router.mods,
        init_snap,
        buffs,
        has_puppet_consumer(build, buffs, ctx),
        &mut resolved.coverage_gate,
    );
    inject_shapeshift_form_bonuses(build, init_snap, &mut router.mods);

    let settled_weapons = settle_weapons(&build.weapons, &router.local_w, build.weapon_quality);
    emit_rally_aura(&settled_weapons, &mut router.mods);
    let settled_squire_weapons =
        settle_weapons(&build.squire_weapons, &router.squire_local_w, [0.0, 0.0]);
    let attack_base = build
        .attack_base
        .as_ref()
        .map(|ws| settle_weapons(ws, &BTreeMap::new(), [0.; 2]));
    ActorInputs {
        settled_weapons,
        attack_base,
        settled_squire_weapons,
        archon_duration,
        has_charm_buff,
        mods: router.mods,
    }
}

/// Checks skill-type and parameter eligibility for skill-scoped modifiers.
/// Returns `None` for keys whose applicability is decided elsewhere.
fn skill_mod_applicable(
    build: &BuildSpec,
    ctx: TagMask,
    target: TargetSel,
    key: ModKey,
    is_src: bool,
    roll: f64,
    slot_v: impl Fn(usize) -> f64,
) -> Option<bool> {
    let has_type = |ty| crate::resolve::has_ci(&build.active_skill_types, ty);
    let ok = match key {
        ModKey::DefaultStanceAttackTime => {
            is_src && ctx.matches(TagMask::BEAR, TagMask::NONE) && slot_v(0) >= 0.
        }
        ModKey::SandDiskFinalArea => is_src && build.is_sand_disk,
        ModKey::SandDiskArmourBreak => {
            is_src && roll > 0. && (build.is_sand_disk || has_type("CreatesSandDisk"))
        }
        ModKey::StealthDarknessGain => is_src && roll > 0. && has_type("GrantsStealth"),
        ModKey::BuriedBladeLimit if target == TargetSel::SupportedSkill => {
            is_src && has_type("CreatesBuriedBlades")
        }
        ModKey::BuriedBladeFontRadius => {
            is_src && (has_type("CreatesBuriedBlades") || has_type("BuriedBlade")) && roll > 0.
        }
        ModKey::SpellCascadesPerSide | ModKey::CascadeSideArea => {
            is_src && ctx.matches(TagMask::SPELL | TagMask::CASCADABLE, TagMask::NONE)
        }
        ModKey::VampiricBoostInterval | ModKey::Flag(FlagId::VampiricBoost) => {
            is_src && ctx.matches(TagMask::STRIKE, TagMask::NONE)
        }
        ModKey::SharpenedBladesDuration
        | ModKey::StackLimit(ScenarioVar::SharpenedBladesStacks) => {
            is_src && ctx.matches(TagMask::MELEE, TagMask::NONE) && slot_v(1) > 0. && slot_v(2) > 0.
        }
        ModKey::ElementalGroundGainPct => {
            is_src && has_type("InteractsWithElementalGround") && roll > 0.
        }
        ModKey::FrenzyOnParryConsume => is_src && build.can_hit() && slot_v(0) > 0.,
        ModKey::Flag(FlagId::ProjectileNova) => {
            ctx.matches(TagMask::PROJECTILE, TagMask::NONE) && slot_v(0) == 1.
        }
        ModKey::Flag(FlagId::SimultaneousWhenAmbushing) => is_src && roll == 1.,
        ModKey::Flag(
            FlagId::CannotApplyParried
            | FlagId::SkillCannotBeStunned
            | FlagId::CannotGainRageDuringUse,
        ) => is_src && slot_v(0) == 1.,
        ModKey::Flag(FlagId::IgnoresProximityShield) => {
            is_src && build.can_hit() && slot_v(0) == 1.
        }
        ModKey::Flag(FlagId::SandsOfTime) => {
            slot_v(0) == 1.
                && slot_v(1) == 1.
                && build
                    .scenario
                    .vars
                    .get(&ScenarioVar::SecondsSinceSandsOfTime)
                    .is_some_and(|t| t.is_finite() && *t >= 0.)
        }
        ModKey::Flag(FlagId::InfiniteInfusionPickupRange) => {
            is_src && has_type("GeneratesInfusion") && slot_v(0) == 1.
        }
        _ => return None,
    };
    Some(ok)
}

fn skill_support_mod_applicable(
    key: ModKey,
    ctx: TagMask,
    build: &BuildSpec,
    pack: Option<&crate::GamePack>,
    is_src: bool,
    v0: f64,
) -> Option<bool> {
    match key {
        ModKey::CriticalWeaknessOnHit => Some(build.can_hit() && v0 > 0.),
        ModKey::CursePacifyPct | ModKey::CursePacifyImmunity => Some(
            is_src
                && v0 > 0.
                && ctx.matches(TagMask::CURSE, TagMask::AURA)
                && !is_aura_skill(build, pack),
        ),
        ModKey::HexTransferTargets => {
            Some(is_src && v0 > 0. && ctx.matches(TagMask::CURSE, TagMask::NONE))
        }
        ModKey::StormBaseSpeed => {
            Some(is_src && v0 > 0. && ctx.matches(TagMask::STORM, TagMask::NONE))
        }
        ModKey::StormSpeed => Some(is_src && ctx.matches(TagMask::STORM, TagMask::NONE)),
        ModKey::Flag(FlagId::StormSpawnsAtCaster | FlagId::StormTargetsLocation) => {
            Some(is_src && v0 == 1. && ctx.matches(TagMask::STORM, TagMask::NONE))
        }
        ModKey::Flag(FlagId::NovaTargetsLocation) => {
            Some(is_src && v0 == 1. && ctx.matches(TagMask::NOVA, TagMask::NONE))
        }
        ModKey::CorpseConsumeRadius | ModKey::MaxCorpsesPerUse => Some(
            is_src
                && v0 > 0.
                && !["Aura", "UsedByProxy", "Persistent", "Triggered"]
                    .iter()
                    .any(|t| crate::resolve::has_ci(&build.active_skill_types, t)),
        ),
        _ => None,
    }
}

pub(super) fn is_aura_skill(build: &BuildSpec, pack: Option<&crate::GamePack>) -> bool {
    crate::resolve::has_ci(&build.active_skill_types, "Aura")
        || build.skill_tags.matches(TagMask::AURA, TagMask::NONE)
        || build
            .skill_level
            .as_ref()
            .is_some_and(|(id, _)| build.meta_links.contains_key(id))
        || pack
            .zip(build.skill_level.as_ref())
            .and_then(|(p, (id, _))| p.primary_skill_set(id))
            .is_some_and(|s| s.implicit_stats.iter().any(|i| i == "curse_apply_as_aura"))
}

fn is_buff_owned_surge(
    target: TargetSel,
    key: ModKey,
    req: TagMask,
    is_src: bool,
    buffs: &[buffs::BuffInput],
) -> bool {
    !is_src
        && target == TargetSel::BuffOwner
        && key == ModKey::Flag(FlagId::GrantArcaneSurge)
        && req == TagMask::MANA
        && buffs.iter().any(|b| b.local.arcane_surge_ms.is_some())
}

pub(crate) fn has_puppet_consumer(
    build: &BuildSpec,
    buffs: &[buffs::BuffInput],
    ctx: TagMask,
) -> bool {
    build.minion.is_some()
        || buffs.iter().any(|b| b.pack.is_some())
        || ctx.matches(TagMask::COMMAND, TagMask::NONE)
}

pub(crate) fn weapon_context(build: &BuildSpec, weapon_slot: SlotKind) -> TagMask {
    use TagMask as TM;
    let mut ctx = if build.weapons.iter().any(|w| w.slot == weapon_slot) {
        if weapon_slot == SlotKind::WeaponMain {
            TM::WEAPON | TM::MAIN_HAND
        } else {
            TM::WEAPON
        }
    } else {
        TM::NONE
    };
    if weapon_slot.is_weapon()
        && let Some((_, id)) = build.equipped_bases.iter().find(|(s, _)| *s == weapon_slot)
        && let Some((_, path)) = id.split_once("/Weapons/")
        && let Some((hand, base)) = path.split_once('/')
        && let Some((class, name)) = base.split_once('/')
    {
        ctx |= match hand {
            "OneHandWeapons" => TM::ONE_HAND,
            "TwoHandWeapons" => TM::TWO_HAND,
            _ => TM::NONE,
        };
        // A thrown spear is still a melee weapon. Its projectile need not be a melee hit.
        let melee = TM::MARTIAL_WEAPON | TM::MELEE_WEAPON;
        ctx |= match class.trim_prefix("OneHand").trim_prefix("TwoHand") {
            "Swords" => melee | TM::SWORD,
            "Maces" => melee | TM::MACE,
            "Daggers" => melee | TM::DAGGER,
            "Spears" => melee | TM::SPEAR,
            "Flails" => melee | TM::FLAIL,
            "Claws" => melee | TM::CLAW,
            "Axes" => melee | TM::AXE,
            "Talismans" => melee,
            "Staves" if name.contains("Quarterstaff") || name.contains("Warstaff") => {
                melee | TM::QUARTERSTAFF
            }
            "Staves" => TM::STAFF,
            "Wands" => TM::WAND,
            "Bows" => TM::MARTIAL_WEAPON | TM::BOW,
            "Crossbows" => TM::MARTIAL_WEAPON | TM::CROSSBOW,
            "Traps" => TM::MARTIAL_WEAPON,
            _ => TM::NONE,
        };
    }
    if build.has_shield() {
        ctx |= TM::SHIELD;
    }
    ctx
}
