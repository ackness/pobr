//! A pack is one persistent skill. Its member count comes from the summoning grant.
use std::collections::BTreeMap;

use crate::calc::buffs::BuffInput;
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
        let level = crate::resolve::minion_level(pack, level, 0).ok()?;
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
            | (K::MaxResist, AggMode::Base) => [
                TagMask::FIRE,
                TagMask::COLD,
                TagMask::LIGHTNING,
                TagMask::CHAOS,
            ]
            .into_iter()
            .any(|kind| (ctx | TagMask::ELEM | kind).matches(req, exc)),
            (K::LifeRegen | K::LifeRegenPct, AggMode::Base | AggMode::Inc | AggMode::More) => {
                (ctx | TagMask::LIFE).matches(req, exc)
            }
            (K::RecoveryRate, AggMode::Inc | AggMode::More) => {
                req.matches(TagMask::LIFE, TagMask::NONE) && (ctx | TagMask::LIFE).matches(req, exc)
            }
            (K::OnHitChance, AggMode::Base) => [
                TagMask::WITHER,
                TagMask::MAIM,
                TagMask::BLIND,
                TagMask::KNOCKBACK,
            ]
            .into_iter()
            .any(|kind| (actor_ctx | kind).matches(req, exc)),
            (K::AilmentChance, AggMode::Base | AggMode::Inc | AggMode::More) => {
                (actor_ctx | TagMask::POISON.ailment_ctx()).matches(req, exc)
            }
            (K::OnKillChance, AggMode::Base) => (ctx | TagMask::ONSLAUGHT).matches(req, exc),
            (
                K::MinionSelfFireTakenPct | K::InfernalLegionLifePct | K::InfernalLegionRadius,
                AggMode::Base,
            ) => (actor_ctx | TagMask::FIRE | TagMask::AREA).matches(req, exc),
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
                    | FlagId::GainAllAsColdInstead,
                ),
                AggMode::Flag,
            ) => value == 1. && ctx.matches(req, exc),
            _ => false,
        }
    }

    fn pack_capacity(
        &self,
        buff: &BuffInput,
        mods: &ModStore,
        snap: &StatSnapshot,
        build: &BuildSpec,
    ) -> f64 {
        let view = buff.pack_minion_view(mods, snap, build);
        let missing = snap.var(V::MissingCompanionLifePct).clamp(0., 100.);
        self.member.max_life(view, Self::ATTACK) * self.size * (1. - missing / 100.)
    }

    // One fraction is shared by the eligible pack. Never add fractions from multiple links.
    pub(crate) fn hit_share(
        buffs: &[BuffInput],
        other_companions: usize,
        mods: &ModStore,
        snap: &StatSnapshot,
        build: &BuildSpec,
        gate: &mut CoverageGate,
    ) -> ((f64, f64), Option<CompanionRedirect>) {
        let passive = mods
            .view(TargetSel::Player, snap)
            .base(K::HitDamageRedirect, TagMask::COMPANION)
            / 100.;
        let pack_count = buffs.iter().filter(|b| b.pack.is_some()).count();
        let total_companions = pack_count + other_companions;
        let mut eligible = buffs.iter().filter(|b| b.local.share > 0.);
        if let Some(buff) = eligible.next() {
            let Some(group) = buff.pack.as_ref().filter(|_| eligible.next().is_none()) else {
                for b in buffs.iter().filter(|b| b.local.share > 0.) {
                    gate.unsupported.log(
                        &b.id,
                        SHARE,
                        b.local.share * 100.,
                        "ambiguous_companion_redirect",
                    );
                }
                return ((0., 0.), None);
            };
            let link_share = buff.local.share;
            let total_share =
                Self::combine_passive_share(link_share, passive, total_companions, gate);
            gate.modeled_slots += 1;
            return (
                (total_share, group.pack_capacity(buff, mods, snap, build)),
                Some(CompanionRedirect {
                    skill_id: buff.id.clone(),
                    total_share,
                    link_share,
                    hit_taken: None,
                }),
            );
        }
        if passive <= 0. {
            return ((0., 0.), None);
        }
        if total_companions == 1
            && other_companions == 0
            && let Some((buff, group)) = buffs.iter().find_map(|b| Some((b, b.pack.as_ref()?)))
        {
            let total_share = passive.clamp(0., 1.);
            return (
                (total_share, group.pack_capacity(buff, mods, snap, build)),
                Some(CompanionRedirect {
                    skill_id: buff.id.clone(),
                    total_share,
                    link_share: 0.,
                    hit_taken: None,
                }),
            );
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
        buff: &BuffInput,
        mv: ModView<'_>,
        build: &BuildSpec,
        order: Option<PackOrder>,
        companion_redirect: Option<&CompanionRedirect>,
        gate: &mut CoverageGate,
    ) -> Vec<(&'static str, f64)> {
        let l = &buff.local;
        let ctx = Self::ATTACK;
        let attack_ctx = ctx.without(TagMask::PHYS);
        let attacking = order.is_none_or(|o| o.attacks);
        let bonus = order.map_or(1., |o| o.damage);
        let base_dmgs = [1., 0., 0., 0., 0.];
        let post_dmgs = mv.conversions(attack_ctx, true).map_or(base_dmgs, |table| {
            crate::calc::apply_conversion_and_gain(base_dmgs, &table)
        });
        let blocked = mv.prohibited_damage(attack_ctx);
        let mut hit_dmgs = [0.; 5];
        for dt in DamageType::ALL {
            if !TagMask::damage_ctx(dt).intersects(blocked) {
                hit_dmgs[dt.idx()] = post_dmgs[dt.idx()]
                    * mv.hit_damage_mult(attack_ctx | TagMask::damage_ctx(dt), 0.);
            }
        }
        let dmg_mult: f64 = hit_dmgs.iter().sum();
        let max_life = self.member.max_life(mv, ctx);
        let mut out = vec![
            ("pack_size", self.size),
            ("pack_summon_span", self.span),
            ("pack_attackers", if attacking { self.size } else { 0. }),
            ("pack_damage_mult", 100. * bonus * dmg_mult),
            (
                "pack_damage_taken_mult",
                100. * mv.mult(K::DamageTaken, ctx),
            ),
            ("minion_max_life", max_life),
            (
                "minion_elem_resist",
                self.member.elemental_resistance(mv, Self::ACTOR),
            ),
            (
                "minion_chaos_resist",
                self.member.chaos_resistance(mv, Self::ACTOR),
            ),
            (
                "minion_life_regen",
                self.member.life_regen(mv, Self::ACTOR, max_life),
            ),
        ];
        let movement = mv.mult(K::MovementSpeed, Self::ACTOR | TagMask::MOVE);
        if movement != 1. {
            out.push(("minion_movement_speed_mult", 100. * movement));
        }
        let area = mv.mult(K::AreaOfEffect, attack_ctx);
        if area != 1. {
            out.push(("minion_area_mult", 100. * area));
        }
        if mv.flag(FlagId::MeleeSplash, attack_ctx) {
            let splash_area = mv.mult(K::AreaOfEffect, attack_ctx | TagMask::AREA);
            out.push((
                "minion_splash_radius_m",
                crate::calc::area_radius(15., splash_area),
            ));
        }
        let has_legion = mv.eval(K::InfernalLegionLifePct, Self::ACTOR | TagMask::FIRE, 0.) > 0.;
        if has_legion {
            gate.modeled_slots += l.legion_links.len();
        } else {
            for (id, slot) in &l.legion_links {
                gate.unsupported
                    .log(id, &slot.stat_id, slot.value, "unmodeled_buff_support");
            }
        }
        self.member
            .settle_infernal_legion(mv, build, Self::ACTOR, max_life, |k, v| {
                out.push((k, v));
            });
        self.member.settle_defences(mv, build, Self::ACTOR, |k, v| {
            out.push((k, v));
        });
        if attacking && dmg_mult > 0. {
            mv.settle_minion_hit_procs(attack_ctx, hit_dmgs, |k, v| out.push((k, v)));
            if l.mods
                .contains_for(TargetSel::Minion, K::Flag(FlagId::CullingStrike))
                || l.mods.contains_for(TargetSel::Minion, K::CullThreshold)
                || mv.flag(FlagId::CullingStrike, attack_ctx)
            {
                let threshold = if mv.flag(FlagId::CullingStrike, attack_ctx) {
                    (mv.snap.base_cull_threshold() * mv.mult(K::CullThreshold, attack_ctx))
                        .clamp(0., 100.)
                } else {
                    0.
                };
                out.push(("minion_cull_threshold_pct", threshold));
            }
        }
        if (attacking && dmg_mult > 0.) || has_legion {
            let (explode_pct, explode_life) = mv.on_kill_explosions();
            if explode_pct > 0. {
                out.push(("minion_explode_on_kill_pct", explode_pct));
                out.push(("minion_explode_enemy_life_pct", explode_life));
            }
        }
        out.push((
            "minion_aps",
            if attacking {
                self.member.base_aps * mv.mult(K::Speed, ctx)
            } else {
                0.
            },
        ));
        if let Some(seconds) = mv.first_revive() {
            out.push(("pack_first_revive", l.death_delay + seconds));
        }
        if let Some(redirect) = companion_redirect.filter(|r| r.skill_id == buff.id)
            && let Some(n) = redirect.hit_taken
        {
            out.push(("companion_hit_taken", n));
            if redirect.link_share > 0. && redirect.total_share > 0. && l.recoup > 0. {
                out.push((
                    "companion_life_recoup",
                    n * (redirect.link_share / redirect.total_share) * l.recoup,
                ));
                gate.modeled_slots += 1;
            }
        } else if l.recoup > 0. {
            gate.unsupported
                .log(&buff.id, RECOUP, 100. * l.recoup, "missing_companion_hit");
        }
        gate.modeled_slots += 3;
        out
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
