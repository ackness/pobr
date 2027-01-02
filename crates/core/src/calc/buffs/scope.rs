//! Bind a complete local modifier group to its skill, hit, or companion.
use super::{
    CompanionPack, LocalBonuses, SLOW, can_cast, has_ci, has_manual_use, links, skill_elem_mask,
    skill_types_to_mask,
};
use crate::calc::mod_store::ModEntry;
use crate::resolve::gems::has_any_cost;
use crate::{
    AggMode as M, EffectOp, FlagId as F, GamePack, ModKey as K, ModTag,
    SkillStatSetRecord as Skill, TagMask, TargetSel as T, ValueExpr,
};

pub(super) fn requires_distance(op: &EffectOp) -> bool {
    match op {
        EffectOp::Mod { tags, .. } | EffectOp::ConvertOrGain { tags, .. } => tags
            .iter()
            .any(|t| matches!(t, ModTag::DistanceRamp { .. })),
        _ => false,
    }
}

struct Scope<'a> {
    set: &'a Skill,
    pack: &'a GamePack,
    local: &'a LocalBonuses,
    tags: TagMask,
    elements: TagMask,
    ignited_ground: bool,
    has_overkill: bool,
}

impl LocalBonuses {
    pub(super) fn bind_ops(
        &mut self,
        set: &Skill,
        pack: &GamePack,
        ops: &[EffectOp],
        v: f64,
        distance: bool,
        hit: bool,
    ) -> bool {
        if ops.is_empty() {
            return false;
        }

        let scope = Scope {
            set,
            pack,
            local: self,
            tags: skill_types_to_mask(&set.skill_types),
            elements: skill_elem_mask(&set.skill_types),
            ignited_ground: links::is_ignited_ground(set, pack),
            has_overkill: set.constant(super::OVERKILL) > 0.,
        };
        let non_hit_ignite = scope.has_overkill || scope.ignited_ground;
        if let EffectOp::ConvertOrGain { .. } = ops[0] {
            let member = set.pack_member.is_some();
            if (hit && non_hit_ignite) || (!hit && !member) {
                return false;
            }
            let (dst, ctx) = if member {
                (
                    T::Minion,
                    skill_types_to_mask(&set.minion_skill_types)
                        | TagMask::MINION
                        | TagMask::COMPANION,
                )
            } else {
                (T::Player, scope.tags | scope.elements)
            };
            let accepts = |op: &EffectOp| {
                matches!(
                    op,
                    EffectOp::ConvertOrGain {
                        target: T::Player | T::Minion | T::SupportedSkill,
                        req, exc,
                        expr: ValueExpr::Slot(0),
                        window_ms: None,
                        ..
                    } if ctx.matches(*req, *exc) && (distance || !requires_distance(op))
                )
            };
            if !ops.iter().all(accepts) {
                return false;
            }
            for op in ops {
                self.mods.add_conversion(dst, op, v, true);
            }
            return true;
        }
        // Skill duration and ailment duration may share a roll on a hit with no skill duration.
        let is = |op: &EffectOp, k| matches!(op, EffectOp::Mod { key, .. } if *key == k);
        let only_ailment = hit
            && non_hit_ignite
            && !has_ci(&set.skill_types, "Duration")
            && ops.iter().any(|op| is(op, K::AilmentDuration));
        let active = ops
            .iter()
            .filter(|op| !only_ailment || !is(op, K::SkillDuration));
        // A coupled roll is valid only if every remaining effect has a consumer.
        let Some(entries) = active
            .map(|op| scope.modifier(op, v, distance, hit))
            .collect::<Option<Vec<_>>>()
        else {
            return false;
        };
        for (target, key, entry) in entries {
            self.mods.add(target, key, entry);
        }
        true
    }
}

impl Scope<'_> {
    fn modifier(
        &self,
        op: &EffectOp,
        roll: f64,
        distance_known: bool,
        hit: bool,
    ) -> Option<(T, K, ModEntry)> {
        let &EffectOp::Mod {
            target,
            key,
            mode,
            unit,
            req,
            exc,
            ref expr,
            ref tags,
        } = op
        else {
            return None;
        };
        let value = match expr {
            ValueExpr::Slot(0) => roll,
            ValueExpr::Const(c) if roll == 1. => *c,
            _ => return None,
        };
        if !distance_known && requires_distance(op) {
            return None;
        }
        let set = self.set;
        let dst = match target {
            T::Shade
                if super::Shade::source(set, self.pack)
                    && key.is_executed_on(T::Shade, mode, req) =>
            {
                T::Shade
            }
            T::Minion
                if has_ci(&set.skill_types, "Offering")
                    && key == K::Life
                    && matches!(mode, M::Inc | M::More)
                    && (TagMask::MINION | TagMask::OFFERING).matches(req, exc) =>
            {
                T::Minion
            }
            T::Player | T::Minion | T::SupportedSkill if set.pack_member.is_some() => {
                CompanionPack::accepts_local_mod(key, mode, req, exc, value).then_some(T::Minion)?
            }
            T::Player | T::SupportedSkill => {
                let applies = if !hit {
                    self.player(key, mode, req, exc, value)
                } else if self.has_overkill {
                    self.overkill(target, key, mode, req, exc)
                } else if self.ignited_ground {
                    self.ground(key, mode, req, exc, value)
                } else {
                    self.hit(key, mode, req, exc, value)
                };
                applies.then_some(T::Player)?
            }
            _ => return None,
        };
        // A linked detonation must never borrow the main skill's current part.
        let mut tags = tags.clone();
        let detonation = ModTag::from(crate::ConditionKey::DetonationHit);
        if tags.contains(&detonation) {
            if !hit
                || !has_ci(&set.skill_types, "DetonatesAfterTime")
                || self.pack.skill_set(&set.effect_id, 1).is_some()
            {
                return None;
            }
            tags.retain(|tag| *tag != detonation);
        }

        let entry = ModEntry {
            skill_only: true,
            mode,
            val: unit.normalize(value),
            req,
            exc,
            tags,
        };
        Some((dst, key, entry))
    }

    fn overkill(&self, target: T, key: K, mode: M, req: TagMask, exc: TagMask) -> bool {
        // The linked hit multiplier and the fixed overkill Ignite have separate scopes.
        let scope = match key {
            K::HitDamage if target == T::SupportedSkill && mode == M::More => self.elements,
            K::AilmentEffect
            | K::AilmentDuration
            | K::AilmentFaster
            | K::IgniteSpreadRadius
            | K::ArchonOnIgniteChance
            | K::Flag(F::CannotBuild) => TagMask::IGNITE.ailment_ctx(),
            _ => return false,
        };

        (self.tags | scope).matches(req, exc)
    }

    fn ground(&self, key: K, mode: M, req: TagMask, exc: TagMask, value: f64) -> bool {
        // Ignited ground scales a virtual Fire basis by non-hit Damage and settles Ignite directly.
        let base = self.tags | TagMask::SECONDARY;
        let fire_ctx = base | TagMask::damage_ctx(crate::DamageType::Fire);
        let ignite_ctx = base | TagMask::IGNITE.ailment_ctx();
        match (key, mode) {
            (K::Damage, M::Inc | M::More) => fire_ctx.matches(req, exc),
            (K::AilmentEffect | K::AilmentDuration | K::AilmentFaster, M::Inc | M::More) => {
                ignite_ctx.matches(req, exc)
            }
            (K::IgniteSpreadRadius | K::ArchonOnIgniteChance, M::Base) => {
                value > 0. && ignite_ctx.matches(req, exc)
            }
            (K::Flag(F::CannotBuild), M::Flag) => value == 1. && ignite_ctx.matches(req, exc),
            _ => false,
        }
    }

    fn hit(&self, key: K, mode: M, req: TagMask, exc: TagMask, value: f64) -> bool {
        let (ctx, set) = (self.tags, self.set);
        match (key, mode) {
            (
                K::Flag(
                    F::GainAllAsColdInstead
                    | F::MinOrMaxDamage
                    | F::AlwaysHit
                    | F::CannotCrit
                    | F::IgnoreEnemyRes
                    | F::IgnorePositiveElemRes
                    | F::CritIgnorePositiveElemRes
                    | F::CritIgnoreEnemyRes
                    | F::StunToPin
                    | F::CannotBreakArmour
                    | F::DealNoElementalDamage
                    | F::DealNoChaosDamage
                    | F::CullingStrike
                    | F::SurpassingWither,
                ),
                M::Flag,
            ) => value == 1.,
            (K::Flag(F::Contributes | F::CannotContribute | F::CannotBuild), M::Flag) => {
                value == 1.
                    && std::iter::once(TagMask::PIN)
                        .chain(TagMask::AILMENTS.map(|(_, tag)| tag))
                        .any(|kind| {
                            req.contains(kind)
                                || key == K::Flag(F::CannotBuild)
                                    && kind.ailment_ctx().matches(req, exc)
                        })
            }
            (K::PhysicalLeech | K::HitLeech, M::Base) => {
                (ctx | TagMask::LIFE | TagMask::MANA).matches(req, exc)
            }
            (K::Flag(F::RetainLeech | F::ElementalLeech), M::Flag) => {
                value == 1. && ctx.contains(TagMask::ATTACK)
            }
            (K::SlowPotency, M::Inc | M::More) => {
                has_ci(&set.skill_types, "Cold") && ctx.matches(req, exc)
            }
            (K::Speed, M::Inc | M::More) => {
                req == TagMask::ATTACK && ctx.matches(req, exc) && super::variable_attack_time(set)
            }
            (K::AilmentEffect | K::ChillDamage, M::Inc | M::More) => req == TagMask::CHILL,
            (K::AilmentFaster, M::Inc | M::More) => TagMask::IGNITE.ailment_ctx().matches(req, exc),
            (K::WitherThresholdChance, M::Base) => value > 0. && ctx.matches(req, exc),
            (K::BuffDuration, M::Override) => value > 0. && req == TagMask::WITHER,
            (K::Buildup, M::Inc | M::More) if req == TagMask::STUN => true,
            (K::Buildup | K::AilmentDuration, M::Inc | M::More) => {
                matches!(req, TagMask::PIN | TagMask::ELECTROCUTE | TagMask::FREEZE)
            }
            (K::CritChance | K::CritMult | K::CullThreshold, M::Inc | M::More)
            | (K::BaseCritChance | K::CritMult, M::Base)
            | (K::ImpalesOnHit | K::CriticalWeaknessOnHit, M::Base)
            | (K::ImpaleMagnitude, M::Inc | M::More) => ctx.matches(req, exc),
            (K::IgniteSpreadRadius | K::ArchonOnIgniteChance, M::Base) => {
                TagMask::IGNITE.ailment_ctx().matches(req, exc) && value > 0.
            }
            (K::GainOnHit, M::Base) => {
                value > 0.
                    && (req == TagMask::RAGE || req == (TagMask::MELEE | TagMask::RAGE))
                    && (ctx | TagMask::RAGE).matches(req, exc)
            }
            (K::AilmentChance, M::Base | M::Inc | M::More) => [
                TagMask::IGNITE,
                TagMask::SHOCK,
                TagMask::BLEED,
                TagMask::POISON,
            ]
            .into_iter()
            .any(|kind| (ctx | kind.ailment_ctx()).matches(req, exc)),
            (K::Damage | K::HitDamage | K::ArmourBreakAmount, M::Inc | M::More)
            | (K::ArmourBreakAmount | K::ArmourBreakFromDamage, M::Base)
            | (K::DamageMax, M::More)
            | (K::Penetration | K::InvertResChance, M::Base) => crate::DamageType::ALL
                .into_iter()
                .any(|d| (ctx | TagMask::damage_ctx(d)).matches(req, exc)),
            _ => false,
        }
    }

    fn player(&self, key: K, mode: M, req: TagMask, exc: TagMask, value: f64) -> bool {
        let (set, pack, local) = (self.set, self.pack, self.local);
        let ignited_ground = self.ignited_ground;
        let has = |ty: &str| has_ci(&set.skill_types, ty);
        let real_hit = has("Hit") && !ignited_ground;
        let added_cooldown = local.added_cooldown.is_some();
        let manual = local.aura_curse.is_none();
        let ctx = self.tags | self.elements;
        let charge = super::spell::charge_kind(set);
        let allowed = match (key, mode) {
            (K::Cost | K::CostEfficiency | K::ExtraCost | K::ManaCostToLife, _) => {
                manual && (has_any_cost(pack, set) || has_manual_use(set))
            }
            (K::OnUseResourceLoss, M::Base) => manual && has_manual_use(set) && value > 0.,
            (K::RearmChance, M::Base) => {
                (has("Hazard") || has("Trap") || has("Grenade")) && value > 0.
            }
            (K::DetonationTime, M::Base | M::Inc | M::More) => {
                has("DetonatesAfterTime")
                    && set.constant("base_skill_detonation_time") > 0.
                    && ctx.matches(req, exc)
            }
            (K::Flag(F::InfiniteInfusionPickupRange), M::Flag) => {
                has("GeneratesInfusion") && value == 1.
            }
            (K::Flag(F::LightRadiusToAreaOfEffect), M::Flag) => {
                set.effect_id == "RadiancePlayer" && has("Area") && value == 1.
            }
            (K::StealthDarknessGain, M::Base) => has("GrantsStealth") && value > 0.,
            (K::MinionDeathManaRecoupPct, M::Base) => {
                value > 0.
                    && (set.pack_member.is_some()
                        || (has("Persistent")
                            && has("CreatesMinion")
                            && has_ci(&set.implicit_stats, "is_resummoning_minion")))
            }
            (K::ExtraLimit, M::Base) => {
                let level = pack.skill_level_slice(&set.effect_id, 0).first();
                let base = crate::resolve::base_values(Some(set), level);
                value.fract() == 0.
                    && req != TagMask::MINION
                    && ctx.matches(req, exc)
                    && (crate::resolve::instance_limit(&set.skill_types, base).is_some()
                        || has("Limit") && super::Shade::source(set, pack))
            }
            (K::BannerExposure, M::Base) => has("Banner"),
            (K::ItemChargesOnKill | K::DelayedItemChargesOnKill, M::Base) => real_hit && value > 0.,
            (K::WarcryPower, M::More | M::Inc) => set.empowering_cry(),
            (K::ExposureDuration, M::Base) => {
                real_hit
                    || (ignited_ground && req == TagMask::IGNITE)
                    || (req == TagMask::SHOCK && local.charged_mark.is_some())
            }
            (K::ExposureEffect, M::Inc) => has("Hit") || local.charged_mark.is_some(),
            (
                K::Charge(crate::rules::Charge::Extra | crate::rules::Charge::ExtraRandom),
                M::Base,
            ) => super::super::charges::grant_kind(set, pack).is_some(),
            (K::Glory(_), _) => set.constant("active_skill_requires_X_glory") > 0.,
            (K::SpellEchoes | K::EchoChance, M::Base) => has("Cascadable"),
            (K::SpellRepeatChance, M::Base) => has("Spell") && has("Unleashable"),
            (K::SpellCascadesPerSide, M::Base) | (K::CascadeSideArea, M::Inc) => {
                has("Spell") && has("Cascadable")
            }
            (K::AreaOfEffect, M::Inc | M::More) => has("Area"),
            (K::NamedBuffDuration(crate::rules::NamedBuff::OverflowingChalice), M::Base) => {
                local.can_overflowing_chalice(set) && crate::calc::is_pos_finite(value)
            }
            (K::SkillDuration, M::Inc | M::More) => {
                has("Duration")
                    || local.arcane_surge_ms.is_some()
                    || local.has_chalice_duration(set)
            }
            (K::StormBaseSpeed, M::Base) => has("Storm") && value > 0.,
            (K::StormSpeed, M::Inc | M::More) => has("Storm"),
            (K::Flag(F::StormSpawnsAtCaster | F::StormTargetsLocation), M::Flag) if value == 1. => {
                has("Storm")
            }
            (K::Flag(F::NovaTargetsLocation), M::Flag) if value == 1. => has("Nova"),
            (K::CorpseConsumeRadius | K::MaxCorpsesPerUse, M::Base) => {
                manual
                    && !has("Aura")
                    && !has("UsedByProxy")
                    && !has("Persistent")
                    && !has("Triggered")
                    && value > 0.
            }
            (K::GroundDuration, M::Inc | M::More) => has("CreatesGroundEffect"),
            (K::GroundRadiusGrowthPerSec | K::GroundRadiusGrowthMax, M::Base) => {
                has("CreatesGroundEffect") && value > 0.
            }
            (K::Flag(F::GroundCannotTrigger), M::Flag) if value == 1. => has("CreatesGroundEffect"),
            (K::CursePacifyPct | K::CursePacifyImmunity, M::Base) => {
                manual
                    && has("AppliesCurse")
                    && !has("Aura")
                    && !set
                        .implicit_stats
                        .iter()
                        .any(|s| s == "curse_apply_as_aura")
                    && value > 0.
            }
            (K::HexTransferTargets, M::Base) => has("AppliesCurse") && value > 0.,
            // The type checker also considers cooldowns added by sibling supports.
            // A repeating buff alone has no stored uses.
            (K::CooldownUses, M::Base | M::More) | (K::LifeOnCooldown, M::Base) => {
                !has("Instant") && (has("Cooldown") || added_cooldown)
            }
            (K::CooldownRecovery, M::Inc | M::More) => {
                has("Cooldown") || has("AffectedByCooldownRate") || added_cooldown
            }
            (K::CurseDelay, M::Inc | M::More) => has("AppliesCurse"),
            (K::MovementPenalty, M::Inc | M::More) => manual && has("UsableWhileMoving"),
            (K::Speed, M::Inc | M::More) => can_cast(set),
            (K::Flag(F::CannotConsumeCharges), M::Flag) if value == 1. => charge != TagMask::NONE,
            (K::ChargeRetention | K::ChargeDoubleEffect, M::Base) => charge != TagMask::NONE,
            (K::SlowPotency, M::Inc | M::More) => {
                has("AppliesCurse")
                    && pack
                        .skill_level_slice(&set.effect_id, 0)
                        .first()
                        .is_some_and(|lv| lv.level_stats.iter().any(|(id, _)| id == SLOW))
                    || set.constant(super::MOVE_SLOW) < 0.
            }
            (K::AdditionalRemnantChance | K::DuplicateRemnantPickupChance, M::Base)
            | (K::RemnantPickupRange | K::RemnantEffect, M::Inc | M::More) => {
                has("GeneratesRemnants")
            }
            (K::OnHitChance | K::KnockbackLimit, M::Base)
            | (K::KnockbackDistance | K::BlindEffect, M::Inc | M::More) => real_hit,
            // This preview describes the links. It never scales a fixed overkill amount.
            (K::Damage, M::More) => has("Hit") && has("Herald") && ctx.contains(TagMask::ELEM),
            _ => false,
        };
        let scope = ctx
            | charge
            | TagMask::ECHO
            | TagMask::IGNITE
            | TagMask::FREEZE
            | TagMask::SHOCK
            | TagMask::KNOCKBACK
            | TagMask::BLIND
            | TagMask::MAIM
            | TagMask::MANA
            | TagMask::LIFE
            | TagMask::ES
            | TagMask::WARD
            | TagMask::HAZARD
            | TagMask::TRAP;
        allowed && scope.matches(req, exc)
    }
}
