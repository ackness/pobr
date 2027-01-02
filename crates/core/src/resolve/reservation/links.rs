//! The socket owner pays once, even when several of its actions claim a link.
use super::{Problem, ReservationLink, ResolveCtx, gems, has_ci};
use crate::SkillStatSetRecord as Skill;
use crate::resolve::{projected_grant, shares_gem_family};
use std::collections::BTreeSet;

pub(super) struct ResolvedLinks {
    pub extra: f64,
    pub life_per_spirit: f64,
    pub multiplier: f64,
    pub trace: Option<Vec<ReservationLink>>,
}

impl ResolvedLinks {
    pub(super) fn resolve(
        ctx: &ResolveCtx<'_>,
        owner: &Skill,
        links: &[String],
        bonus: &mut gems::Bonus,
    ) -> Result<Self, Problem> {
        let pack = ctx.pack;
        let mut cost = Self {
            extra: 0.,
            life_per_spirit: 0.,
            multiplier: 1.,
            trace: ctx.trace.0.is_some().then(Vec::new),
        };
        let mut seen = BTreeSet::new();
        let mut supports: Vec<&Skill> = Vec::new();
        let mut actors = vec![(owner, gems::Delivery::default())];
        for id in links {
            if !seen.insert(id) || id == &owner.effect_id {
                return Err(Problem::DuplicateLink {
                    link_id: id.clone(),
                });
            }
            let s = pack
                .primary_skill_set(id)
                .ok_or_else(|| Problem::InvalidGem {
                    link_id: id.clone(),
                })?;
            if s.is_support {
                if let Some(other) = supports.iter().find(|other| shares_gem_family(other, s)) {
                    return Err(Problem::ConflictingSupport {
                        link_id: id.clone(),
                        other_id: other.effect_id.clone(),
                    });
                }
                supports.push(s);
                continue;
            }

            let mut added = 0.;
            let mut executor = None;
            if gems::is_meta_aura_link(pack, &owner.effect_id, id) {
                if has_ci(&s.skill_types, "AppliesCurse") {
                    added += owner.constant("blasphemy_base_spirit_reservation_per_socketed_curse");
                }
                if has_ci(&s.skill_types, "Banner") {
                    added += owner
                        .constant("enduring_legacy_base_spirit_reservation_per_socketed_banner");
                }
                actors.push((s, gems::Delivery::default()));
                if let Some((_, buff)) = pack.buff_set(id)
                    && buff.effect_id != s.effect_id
                {
                    actors.push((buff, gems::Delivery::default()));
                }
            } else {
                let link = gems::execution_link(pack, owner, s).ok_or_else(|| {
                    Problem::InapplicableSkill {
                        link_id: id.clone(),
                    }
                })?;
                executor = Some(link.executor);
                actors.push((s, link.delivery()));
            }
            cost.extra += added;
            if let Some(rows) = &mut cost.trace {
                rows.push(ReservationLink::Active {
                    skill_id: id.clone(),
                    executor,
                    added_spirit: added,
                });
            }
        }
        if let Some((_, buff)) = pack.buff_set(&owner.effect_id) {
            if buff.effect_id != owner.effect_id {
                actors.push((buff, gems::Delivery::default()));
            }
            if let Some(child) = projected_grant(pack, buff) {
                actors.push((child, gems::Delivery::default()));
            }
        }
        cost.apply_supports(ctx, owner, bonus, &supports, actors)?;
        Ok(cost)
    }

    fn apply_supports(
        &mut self,
        ctx: &ResolveCtx<'_>,
        owner: &Skill,
        bonus: &mut gems::Bonus,
        supports: &[&Skill],
        actors: Vec<(&Skill, gems::Delivery<'_>)>,
    ) -> Result<(), Problem> {
        if supports.is_empty() {
            return Ok(());
        }
        // The socketed gem owns its minion actions. A separate granted
        // effect can claim a link without counting toward the gem's level.
        let mut owner_ok = vec![false; supports.len()];
        let mut eligible = vec![false; supports.len()];
        let mut targets = self
            .trace
            .as_ref()
            .map(|_| vec![Vec::new(); supports.len()]);
        for (actor, delivery) in actors {
            let (claims, _) = gems::expand_grant_closure_with(
                ctx.pack,
                actor,
                supports,
                delivery,
                |effect, _, matched, conflicts, other| {
                    let direct =
                        actor.effect_id == owner.effect_id && effect.effect_id == owner.effect_id;
                    for (i, applied) in owner_ok.iter_mut().enumerate() {
                        if !matched[i] || conflicts[i] || other[i] {
                            continue;
                        }
                        *applied |= direct;
                        if let Some(rows) = &mut targets
                            && !rows[i].contains(&effect.effect_id)
                        {
                            rows[i].push(effect.effect_id.clone());
                        }
                    }
                },
            );
            for (hit, claim) in eligible.iter_mut().zip(claims) {
                *hit |= claim;
            }
        }
        let support_count = owner_ok.iter().filter(|&&ok| ok).count();
        for (i, &s) in supports.iter().enumerate() {
            if !eligible[i] {
                return Err(Problem::InapplicableSupport {
                    link_id: s.effect_id.clone(),
                });
            }
            let conversion = s.life_reservation_per_spirit();
            if conversion > 0. && !owner_ok[i] {
                return Err(Problem::InvalidConversion);
            }
            let lv = ctx
                .pack
                .skill_level_slice(&s.effect_id, 0)
                .first()
                .ok_or_else(|| Problem::InvalidGem {
                    link_id: s.effect_id.clone(),
                })?;
            let multiplier = if lv.reservation_multiplier > 0 {
                f64::from(lv.reservation_multiplier) / 100.
            } else {
                1.
            };
            let added = f64::from(lv.spirit_reservation);
            self.life_per_spirit += conversion;
            self.extra += added;
            self.multiplier *= multiplier;
            if let (Some(rows), Some(targets)) = (&mut self.trace, &mut targets) {
                rows.push(ReservationLink::Support {
                    skill_id: s.effect_id.clone(),
                    owner_eligible: owner_ok[i],
                    claims: std::mem::take(&mut targets[i]),
                    added_spirit: added,
                    multiplier,
                    life_percent_per_spirit: conversion,
                });
            }
            if owner_ok[i] {
                for (k, v) in &s.constant_stats {
                    bonus.add_support_stat(ctx.registry, k, *v, owner, support_count, false);
                }
            }
        }
        Ok(())
    }
}
