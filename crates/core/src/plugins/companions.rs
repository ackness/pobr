//! A pack is one persistent skill. Its member count comes from the summoning grant.
use std::collections::BTreeMap;

use crate::calc::ModView;
use crate::calc::buffs::{BuffInput, RECOUP};
use crate::resolve::UnsupLog;
use crate::{
    BuildSpec, ConditionKey, CoverageGate, DamageType, FlagId, GamePack, MinionSpec, ModKey as K,
    ScenarioInput, ScenarioVar as V, SkillStatSetRecord, TagMask, TargetSel,
};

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
    pub const ACTOR: TagMask = TagMask(TagMask::MINION.0 | TagMask::COMPANION.0);
    pub const ATTACK: TagMask = TagMask(
        Self::ACTOR.0 | TagMask::MELEE.0 | TagMask::STRIKE.0 | TagMask::ATTACK.0 | TagMask::PHYS.0,
    );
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

    pub(crate) fn settle(
        &self,
        buff: &BuffInput,
        mv: ModView<'_>,
        build: &BuildSpec,
        order: Option<PackOrder>,
        companion_redirect: Option<&crate::calc::buffs::CompanionRedirect>,
        gate: &mut CoverageGate,
    ) -> Vec<(&'static str, f64)> {
        let l = &buff.local;
        let ctx = Self::ATTACK;
        let attack_ctx = TagMask(ctx.0 & !TagMask::PHYS.0);
        let attacking = order.is_none_or(|o| o.attacks);
        let bonus = order.map_or(1., |o| o.damage);
        let base_dmgs = [1., 0., 0., 0., 0.];
        let post_dmgs = mv.conversions(attack_ctx, true).map_or(base_dmgs, |table| {
            crate::calc::apply_conversion_and_gain(base_dmgs, &table)
        });
        let blocked = mv.prohibited_damage(attack_ctx);
        let dmg_mult: f64 = DamageType::ALL
            .into_iter()
            .filter(|&dt| (TagMask::damage_ctx(dt) & blocked).0 == 0)
            .map(|dt| {
                post_dmgs[dt.idx()] * mv.hit_damage_mult(attack_ctx | TagMask::damage_ctx(dt), 0.)
            })
            .sum();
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
        ];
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
        if attacking {
            for (name, kind) in [
                ("minion_wither_on_hit_pct", TagMask::WITHER),
                ("minion_maim_on_hit_pct", TagMask::MAIM),
                ("minion_blind_on_hit_pct", TagMask::BLIND),
                ("minion_knockback_on_hit_pct", TagMask::KNOCKBACK),
            ] {
                let pct = 100. * mv.chance_on_hit(attack_ctx, kind);
                if pct > 0. {
                    out.push((name, pct.min(100.)));
                }
            }
            if l.mods
                .contains_for(TargetSel::Minion, K::Flag(FlagId::CullingStrike))
                || l.mods.contains_for(TargetSel::Minion, K::CullThreshold)
                || mv.flag(FlagId::CullingStrike, attack_ctx)
            {
                let threshold = if mv.flag(FlagId::CullingStrike, attack_ctx) {
                    mv.snap.base_cull_threshold() * mv.mult(K::CullThreshold, attack_ctx)
                } else {
                    0.
                };
                out.push(("minion_cull_threshold_pct", threshold));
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
