//! A pack is one persistent skill. Its member count comes from the summoning grant.
use std::collections::BTreeMap;

use crate::calc::buffs::LocalBonuses;
use crate::calc::{ModStore, ModView, StatSnapshot};
use crate::resolve::UnsupLog;
use crate::{
    AggMode, BuildSpec, ConditionKey, CoverageGate, DamageType, FlagId, GamePack, MinionSpec,
    ModKey as K, ScenarioInput, ScenarioVar as V, SkillStatSetRecord, TagMask, TargetSel,
};

pub(crate) const SHARE: &str = "support_loyalty_parent_damage_takes_%_from_companion_life";
pub(crate) const RECOUP: &str = "loyalty_%_of_redirected_damage_recouped_as_life_for_owner";

/// Settled companion hit redirect target and link-vs-total split for recoup attribution.
#[derive(Debug, Clone)]
pub(crate) struct CompanionRedirect {
    pub skill_id: String,
    pub total_share: f64,
    pub link_share: f64,
    pub hit_taken: Option<f64>,
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum RevivalSource {
    Active,
    Pack,
}

pub(crate) struct CompanionPack {
    pub size: f64,
    pub span: f64,
    pub member: MinionSpec,
}

impl CompanionRedirect {
    pub(crate) fn report(
        &self,
        recoup: f64,
        gate: &mut CoverageGate,
        mut put: impl FnMut(&'static str, f64),
    ) {
        if let Some(n) = self.hit_taken {
            put("companion_hit_taken", n);
            if self.link_share > 0. && self.total_share > 0. && recoup > 0. {
                put(
                    "companion_life_recoup",
                    n * (self.link_share / self.total_share) * recoup,
                );
                gate.modeled_slots += 1;
            }
        } else if recoup > 0. {
            gate.unsupported.log(
                &self.skill_id,
                RECOUP,
                100. * recoup,
                "missing_companion_hit",
            );
        }
    }
}

impl CompanionPack {
    pub const ACTOR: TagMask = TagMask::MINION.or(TagMask::COMPANION);
    pub const ATTACK: TagMask = Self::ACTOR
        .or(TagMask::MELEE)
        .or(TagMask::STRIKE)
        .or(TagMask::ATTACK)
        .or(TagMask::PHYS);
    pub fn from_grant(
        set: &SkillStatSetRecord,
        stats: &mut BTreeMap<&str, f64>,
        level: u16,
        pack: &GamePack,
    ) -> Option<Self> {
        let variety = crate::resolve::find_minion_variety(pack, set.pack_member.as_ref()?).ok()?;
        let (_, level) = crate::resolve::minion_level(pack, level, 0).ok()?;
        if stats.get("is_resummoning_minion") != Some(&1.) {
            return None;
        }
        let mut sizes = stats
            .keys()
            .copied()
            .filter(|s| s.starts_with("skill_") && s.ends_with("_size"));
        let key = sizes.next()?;
        let size = stats[key];
        let interval = "skill_minion_summon_delay_interval_ms";
        let delay = *stats.get(interval)?;
        if sizes.next().is_some() || size < 1. || size.fract() != 0. || delay <= 0. {
            return None;
        }
        stats.remove("is_resummoning_minion");
        stats.remove(key);
        stats.remove(interval);
        Some(Self {
            size,
            member: MinionSpec::from_variety(variety, level),
            span: (size - 1.) * delay / 1000.,
        })
    }

    pub(crate) fn accepts_local_mod(
        key: K,
        mode: AggMode,
        req: TagMask,
        exc: TagMask,
        value: f64,
    ) -> bool {
        let ctx = Self::ATTACK;
        let actor_ctx = ctx.without(TagMask::PHYS);
        let ignite_ctx = Self::ACTOR | TagMask::FIRE | TagMask::IGNITE.ailment_ctx();
        match (key, mode) {
            (
                K::Life | K::AreaOfEffect | K::DamageTaken | K::Speed | K::CullThreshold,
                AggMode::Inc | AggMode::More,
            ) => ctx.matches(req, exc),
            (K::Damage | K::HitDamage, AggMode::Inc | AggMode::More) => DamageType::ALL
                .into_iter()
                .any(|d| (actor_ctx | TagMask::damage_ctx(d)).matches(req, exc)),
            (K::Resist, AggMode::Base | AggMode::Inc | AggMode::More)
            | (K::MaxResist, AggMode::Base) => DamageType::ALL[1..]
                .iter()
                .any(|&d| (Self::ACTOR | TagMask::damage_ctx(d)).matches(req, exc)),
            (K::LifeRegen | K::LifeRegenPct, AggMode::Base | AggMode::Inc | AggMode::More) => {
                Self::ACTOR.matches(req, exc)
            }
            (K::RecoveryRate, AggMode::Inc | AggMode::More) => {
                req.matches(TagMask::LIFE, TagMask::NONE)
                    && (Self::ACTOR | TagMask::LIFE).matches(req, exc)
            }
            (K::OnHitChance, AggMode::Base) => crate::rules::dsl::MINION_HIT_CHANCES
                .iter()
                .any(|&(kind, _)| (actor_ctx | kind).matches(req, exc)),
            (K::AilmentChance, AggMode::Base | AggMode::Inc | AggMode::More) => {
                (actor_ctx | TagMask::POISON.ailment_ctx()).matches(req, exc)
            }
            (K::OnKillChance, AggMode::Base) => (ctx | TagMask::ONSLAUGHT).matches(req, exc),
            (K::GainOnHit, AggMode::Base) => {
                value > 0.
                    && (req == TagMask::RAGE || req == (TagMask::MELEE | TagMask::RAGE))
                    && (ctx | TagMask::RAGE).matches(req, exc)
            }
            (K::ArmourBreakAmount, AggMode::Base | AggMode::Inc | AggMode::More) => {
                req == TagMask::NONE && ctx.matches(req, exc)
            }
            (
                K::MinionSelfFireTakenPct | K::InfernalLegionLifePct | K::InfernalLegionRadius,
                AggMode::Base,
            ) => (actor_ctx | TagMask::FIRE | TagMask::AREA).matches(req, exc),
            (K::MinionInstabilityPct, AggMode::Base) => {
                value > 0. && (actor_ctx | TagMask::FIRE | TagMask::AREA).matches(req, exc)
            }
            (K::MinionDeathManaRecoupPct, AggMode::Base) => {
                value > 0. && Self::ACTOR.matches(req, exc)
            }
            (K::AilmentEffect | K::AilmentFaster, AggMode::Inc | AggMode::More) => {
                req != TagMask::NONE && ignite_ctx.matches(req, exc)
            }
            (K::Flag(FlagId::CannotBuild), AggMode::Flag) => {
                value == 1. && req != TagMask::NONE && ignite_ctx.matches(req, exc)
            }
            (
                K::Flag(
                    FlagId::MeleeSplash
                    | FlagId::CullingStrike
                    | FlagId::DealNoElementalDamage
                    | FlagId::DealNoChaosDamage
                    | FlagId::GainAllAsColdInstead
                    | FlagId::GrantOnslaught,
                ),
                AggMode::Flag,
            ) => value == 1. && ctx.matches(req, exc),
            _ => false,
        }
    }

    // A linked recipient is explicit. A passive alone needs exactly one eligible companion.
    pub(crate) fn hit_share(
        skills: &crate::resolve::SkillInputs,
        mods: &ModStore,
        snap: &StatSnapshot,
        build: &BuildSpec,
        gate: &mut CoverageGate,
    ) -> ((f64, f64), Option<CompanionRedirect>) {
        let passive = mods
            .view(TargetSel::Player, snap)
            .base(K::HitDamageRedirect, TagMask::COMPANION)
            / 100.;
        let buffs = &skills.buffs;
        let total_companions =
            buffs.iter().filter(|b| b.pack.is_some()).count() + skills.other_companions;
        let active = skills
            .active_companion
            .and_then(|(share, _)| Some((&build.skill_level.as_ref()?.0, share)));
        let linked = || {
            buffs
                .iter()
                .filter(|b| b.local.share > 0.)
                .map(|b| (&b.id, b.local.share))
                .chain(active.filter(|&(_, share)| share > 0.))
        };
        if linked().nth(1).is_some() {
            for (id, share) in linked() {
                gate.unsupported
                    .log(id, SHARE, share * 100., "ambiguous_companion_redirect");
            }
            return ((0., 0.), None);
        }
        let sole = passive > 0. && total_companions == 1;
        let pack = buffs
            .iter()
            .filter(|b| sole || b.local.share > 0.)
            .find_map(|b| Some((b, b.pack.as_ref()?)));
        let recipient = if let Some((buff, group)) = pack {
            let view = buff.pack_minion_view(mods, snap, build);
            Some((
                &buff.id,
                buff.local.share,
                group.member.max_life(view, Self::ATTACK) * group.size,
            ))
        } else if let Some((id, share)) = active
            && (sole || share > 0.)
            && let Some(m) = build
                .minion
                .as_ref()
                .filter(|m| !m.is_squire && m.base_life > 0.)
        {
            let view = mods.view(TargetSel::Minion, snap);
            Some((
                id,
                share,
                m.max_life(view, m.skill_context(build, Self::ACTOR)),
            ))
        } else {
            None
        };
        if let Some((id, link_share, max_life)) = recipient {
            let total_share =
                Self::combine_passive_share(link_share, passive, total_companions, gate);
            let missing = snap.var(V::MissingCompanionLifePct).clamp(0., 100.);
            gate.modeled_slots += usize::from(link_share > 0.);
            let redirect = CompanionRedirect {
                skill_id: id.clone(),
                total_share,
                link_share,
                hit_taken: None,
            };
            return (
                (total_share, max_life * (1. - missing / 100.)),
                Some(redirect),
            );
        }
        if let Some((id, share)) = linked().next() {
            gate.unsupported
                .log(id, SHARE, share * 100., "unmodeled_companion_redirect");
        }
        if passive <= 0. {
            return ((0., 0.), None);
        }
        let reason = match total_companions {
            0 => "missing_companion_source",
            1 => "unmodeled_companion_redirect",
            _ => "ambiguous_companion_redirect",
        };
        gate.unsupported.log(
            "defence",
            "companion_takes_%_damage_before_you",
            passive * 100.,
            reason,
        );
        ((0., 0.), None)
    }

    fn combine_passive_share(
        link_share: f64,
        passive: f64,
        total_companions: usize,
        gate: &mut CoverageGate,
    ) -> f64 {
        if passive <= 0. {
            return link_share;
        }
        if total_companions > 1 {
            gate.unsupported.log(
                "defence",
                "companion_takes_%_damage_before_you",
                passive * 100.,
                "ambiguous_companion_redirect",
            );
            link_share
        } else {
            (link_share + passive).clamp(0., 1.)
        }
    }

    pub(crate) fn settle(
        &self,
        local: &LocalBonuses,
        mv: ModView<'_>,
        build: &BuildSpec,
        order: Option<PackOrder>,
        gate: &mut CoverageGate,
        mut put: impl FnMut(&'static str, f64),
    ) {
        let member = &self.member;
        let (actor, ctx) = (Self::ACTOR, Self::ATTACK);
        let attack_ctx = ctx.without(TagMask::PHYS);
        let attacking = order.is_none_or(|o| o.attacks);
        let bonus = order.map_or(1., |o| o.damage);
        let base_dmgs = [1., 0., 0., 0., 0.];
        let mut hit_dmgs = [0.; 5];
        for (dt, tags, amount) in mv.converted_hit(attack_ctx, base_dmgs) {
            hit_dmgs[dt.idx()] = amount * mv.hit_damage_mult(tags, 0.);
        }
        let dmg_mult: f64 = hit_dmgs.iter().sum();
        let max_life = member.max_life(mv, ctx);
        put("pack_size", self.size);
        put("pack_summon_span", self.span);
        put("pack_attackers", if attacking { self.size } else { 0. });
        put("pack_damage_mult", 100. * bonus * dmg_mult);
        put(
            "pack_damage_taken_mult",
            100. * mv.mult(K::DamageTaken, ctx),
        );
        put("minion_max_life", max_life);
        put("minion_elem_resist", member.elemental_resistance(mv, actor));
        put("minion_chaos_resist", member.chaos_resistance(mv, actor));
        put("minion_life_regen", member.life_regen(mv, actor, max_life));
        for (name, key, tags) in [
            (
                "minion_movement_speed_mult",
                K::MovementSpeed,
                actor | TagMask::MOVE,
            ),
            ("minion_area_mult", K::AreaOfEffect, attack_ctx),
        ] {
            let factor = mv.mult(key, tags);
            if factor != 1. {
                put(name, 100. * factor);
            }
        }
        if let Some(radius) = mv.minion_splash_radius(attack_ctx) {
            put("minion_splash_radius_m", radius);
        }
        let has_legion = member.settle_infernal_legion(mv, build, actor, max_life, &mut put);
        if has_legion {
            gate.modeled_slots += local.legion_links.len();
        } else {
            for (id, slot) in &local.legion_links {
                gate.unsupported
                    .log(id, &slot.stat_id, slot.value, "unmodeled_buff_support");
            }
        }
        member.settle_instability(mv, build, actor, max_life, &mut put);
        member.settle_defences(mv, build, actor, max_life, &mut put);
        let hits = attacking && dmg_mult > 0.;
        if hits {
            mv.settle_minion_hit_procs(attack_ctx, hit_dmgs, &mut put);
            mv.report_minion_armour_break(attack_ctx, None, &mut put);
            if mv.flag(FlagId::CullingStrike, attack_ctx) {
                put("minion_cull_threshold_pct", mv.cull_threshold(attack_ctx));
            } else if [K::Flag(FlagId::CullingStrike), K::CullThreshold]
                .into_iter()
                .any(|k| local.mods.contains_for(TargetSel::Minion, k))
            {
                put("minion_cull_threshold_pct", 0.);
            }
        }
        if hits || has_legion {
            mv.report_minion_explosions(&mut put);
        }
        let aps = if attacking {
            member.base_aps * mv.mult(K::Speed, ctx)
        } else {
            0.
        };
        put("minion_aps", aps);
        if let Some(seconds) = mv.first_revive() {
            put("pack_first_revive", local.death_delay + seconds);
        }
        gate.modeled_slots += 3;
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct PackOrder {
    pub attacks: bool,
    pub damage: f64,
}

pub(crate) const PACKLEADER: &str = "you_have_packleader_buff";

impl PackOrder {
    // The item tooltip only carries the flag. The other fixed rolls belong to the same mod.
    pub fn from_item(pack: &GamePack, sc: &ScenarioInput) -> Option<Self> {
        let row = pack.native_mod("UniquePackleader1")?;
        let roll = |id: &str| {
            row.stats
                .iter()
                .find(|s| s.stat_id == id && s.min == s.max && s.min > 0)
                .map(|s| f64::from(s.min))
        };
        if roll(PACKLEADER)? != 1. {
            return None;
        }
        let per = roll("pack_companion_damage_+%_final_per_parent_melee_attack")?;
        let cap = roll("pack_companion_damage_+%_final_per_parent_melee_attack_max")?;
        let [recent, prior] = [V::MeleeAttacksUsedRecently, V::PriorMeleeAttacks]
            .map(|v| sc.vars.get(&v).copied().unwrap_or_default());
        if [recent, prior].iter().any(|n| *n < 0. || n.fract() != 0.) {
            return None;
        }
        Some(Self {
            attacks: recent > 0. || sc.conditions.contains(&ConditionKey::PackCommanded),
            damage: 1. + ((recent + prior) * per).min(cap) / 100.,
        })
    }
}
