//! The reserving gem determines which modifiers apply to each group.
use std::collections::BTreeSet;

use super::{ResolveCtx, eval_actor_rpn, gems, has_ci, projected_grant, projects_buff};
use crate::TagMask as T;

pub(crate) const LORD_OF_THE_WILDS: &str = "keystone_lord_of_the_wilds";
pub(crate) const SCOPES: [(&str, T); 5] = [
    ("herald", T::HERALD),
    ("aura", T::AURA),
    ("meta", T::META),
    ("minion", T::MINION),
    ("companion", T::COMPANION),
];

pub(crate) fn tags(types: &[String]) -> T {
    // Only the reserving skill supplies these tags, never the active weapon or its linked hit.
    let mut mask = crate::calc::skill_types_to_mask(types);
    if has_ci(types, "Persistent") && has_ci(types, "Buff") {
        mask |= T::PERSISTENT_BUFF;
    }
    for (ty, tag) in SCOPES {
        if has_ci(types, ty) {
            mask |= tag;
        }
    }
    mask
}

pub(crate) struct Reservation {
    pub tags: T,
    base: f64,
    pub percent_bp: f64,
    extra: f64,
    paid: f64,
    pub count: u16,
    pub efficiency: f64,
}

impl Reservation {
    // Each minion pays its own whole-unit cost. Free base reservations
    // still include the flat Spirit added by linked supports.
    pub(crate) fn whole_units(&self, factor: f64) -> f64 {
        let cost = |amount: f64| (amount * factor - 1e-9).ceil().max(0.);
        self.paid * cost(self.base + self.extra)
            + (f64::from(self.count) - self.paid) * cost(self.extra)
    }
}

// Only the monster on the reserving socket can price a transformed gem.
fn monster_cost(
    pack: &crate::GamePack,
    owner: &crate::SkillStatSetRecord,
    parent: &str,
    monster: &str,
    template: i32,
) -> Option<(f64, f64)> {
    let capture = pack.primary_skill_set(parent)?;
    let variety = pack.monster_varieties.iter().find(|m| m.id == monster)?;
    let xp = u128::from(variety.experience_mult?.get());
    let companion = has_ci(&capture.skill_types, "Companion");
    let undead = has_ci(&owner.skill_types, "CreatesUndeadMinion");
    if has_ci(&owner.skill_types, "CreatesCompanion") {
        // Each whole point of sqrt(100 * XP) costs 0.30% of total Spirit.
        // Captured undead companions have no verified rate.
        return (companion && !undead).then(|| (0., (100 * xp).isqrt() as f64 * 30.));
    }
    if companion || !undead || !has_ci(&owner.skill_types, "MultipleReservation") || template <= 0 {
        return None;
    }
    // Floor template * (XP / 100)^(3/4) exactly at fourth-power boundaries.
    let power = u128::try_from(template)
        .ok()?
        .checked_pow(4)?
        .checked_mul(xp.pow(3))?;
    Some(((power / 1_000_000).isqrt().isqrt() as f64, 0.))
}

impl ResolveCtx<'_> {
    // A reservation belongs to its gem group. Its quality cannot raise the efficiency of another group.
    fn legacy_life_reservation(
        &self,
        (id, level, links): &(String, u16, Vec<String>),
        bonuses: &gems::Bonuses<'_>,
    ) -> Option<Reservation> {
        let build = &self.out;
        let quality = if build.skill_level.as_ref().is_some_and(|(k, _)| k == id)
            && (!build.meta_links.contains_key(id) || build.is_detached_from_meta())
        {
            build.skill_quality
        } else if build.meta_links.contains_key(id)
            && let Some(sb) = build.standalone_banners.get(id).filter(|s| !s.is_legacy())
        {
            sb.quality
        } else {
            build
                .active_buff_qualities
                .iter()
                .find(|(k, _)| k == id)
                .map_or(0, |(_, v)| *v)
        };
        self.reservation(id, *level, quality, links, bonuses.for_group(id), None)
            .filter(|r| r.tags.matches(T::LIFE, T::NONE))
    }

    fn reservation(
        &self,
        id: &str,
        level: u16,
        quality: u16,
        links: &[String],
        mut bonus: gems::Bonus,
        group: Option<&crate::build_document::SkillGroup>,
    ) -> Option<Reservation> {
        let pack = self.pack;
        let set = pack.primary_skill_set(id).filter(|s| !s.is_support)?;
        let waived = self.forge.is_some_and(|grant| grant.skill == id)
            || group.is_some_and(|g| g.waived_item_grant(self.pack, &self.out.equipped_bases));
        let mut added_spirit = 0.;
        let mut convert = 0.;
        let mut mult = 1.;
        let mut seen = BTreeSet::new();
        let mut supports = Vec::new();
        let mut children = Vec::new();
        for link in links {
            if !seen.insert(link.as_str()) {
                return None;
            }
            let s = pack.primary_skill_set(link)?;
            if s.is_support {
                if supports
                    .iter()
                    .any(|&other| super::shares_gem_family(other, s))
                {
                    return None;
                }
                supports.push(s);
                continue;
            }
            if gems::is_meta_aura_link(pack, id, link) {
                if has_ci(&s.skill_types, "AppliesCurse") {
                    added_spirit +=
                        set.constant("blasphemy_base_spirit_reservation_per_socketed_curse");
                }
                if has_ci(&s.skill_types, "Banner") {
                    added_spirit +=
                        set.constant("enduring_legacy_base_spirit_reservation_per_socketed_banner");
                }
                children.push((s, gems::Delivery::default()));
                if let Some((_, buff)) = pack.buff_set(link)
                    && buff.effect_id != s.effect_id
                {
                    children.push((buff, gems::Delivery::default()));
                }
            } else {
                children.push((s, gems::execution_link(pack, set, s)?.delivery()));
            }
        }
        let (owner_ok, _) = eval_actor_rpn(&set.skill_types, &supports, false);
        let (mut eligible, _) =
            gems::expand_grant_closure(pack, set, &supports, gems::Delivery::default());
        if let Some((_, buff)) = pack.buff_set(id) {
            if buff.effect_id != set.effect_id {
                children.push((buff, gems::Delivery::default()));
            }
            if let Some(child) = projected_grant(pack, buff) {
                children.push((child, gems::Delivery::default()));
            }
        }
        for (actor, delivery) in children {
            let (other, _) = gems::expand_grant_closure(pack, actor, &supports, delivery);
            for (ok, hit) in eligible.iter_mut().zip(other) {
                *ok |= hit;
            }
        }
        if eligible.iter().any(|&ok| !ok) {
            return None;
        }
        let support_count = owner_ok.iter().filter(|&&ok| ok).count();
        for (s, owner_eligible) in supports.into_iter().zip(owner_ok) {
            let life_per_spirit = s.life_reservation_per_spirit();
            if life_per_spirit > 0. && !owner_eligible {
                return None;
            }
            convert += life_per_spirit;
            let lv = pack.skill_level_slice(&s.effect_id, 0).first()?;
            added_spirit += f64::from(lv.spirit_reservation);
            if lv.reservation_multiplier > 0 {
                mult *= f64::from(lv.reservation_multiplier) / 100.;
            }
            if !owner_eligible {
                continue;
            }
            for (k, v) in &s.constant_stats {
                bonus.add_support_stat(self.registry, k, *v, set, support_count, false);
            }
        }
        let row = bonus.record(pack, id, 0, level)?;
        let mut base = if row.spirit_reservation == 0 {
            set.constant("base_spirit_reservation")
        } else {
            f64::from(row.spirit_reservation)
        };
        if base <= 0. && added_spirit <= 0. && group.is_none() {
            return None;
        }
        let count = if has_ci(&set.skill_types, "MultipleReservation") && group.is_some() {
            group?.enabled(false).next()?.count?
        } else {
            1
        };
        let free = if group.is_some() {
            set.constant("first_X_minions_have_0_base_spirit_reservation")
        } else {
            0.
        };
        let paid = if waived {
            0.
        } else {
            (f64::from(count) - free).max(0.)
        };
        let mut percent_bp = 0.;
        if paid > 0. && has_ci(&set.skill_types, "CreatesMinion") {
            if let Some(parent) = pack.base_skill_effects.get(id) {
                let monster = group?.enabled(false).next()?.skill_minion.as_deref()?;
                (base, percent_bp) =
                    monster_cost(pack, set, parent, monster, row.spirit_reservation)?;
                if percent_bp > 0. && convert > 0. {
                    return None;
                }
            } else if pack.base_skill_effects.is_empty()
                && set.uncraftable_gem
                && has_ci(&set.skill_types, "Triggerable")
                && has_ci(&set.implicit_stats, "is_resummoning_minion")
            {
                // Older packs lack capture links. Do not price these gems from placeholders.
                return None;
            }
        }
        let spirit = added_spirit * f64::from(count) + base * paid;
        let efficiency = set
            .quality(i64::from(bonus.quality(quality)))
            .filter(|(k, _)| *k == "base_reservation_efficiency_+%")
            .map(|(_, v)| v)
            .sum::<f64>();
        let (resource, scale) = if convert > 0. {
            (T::LIFE, convert)
        } else {
            (T::SPIRIT, 1.)
        };
        (spirit >= 0. && mult.is_finite()).then(|| Reservation {
            tags: tags(&set.skill_types) | resource,
            base: base * scale * mult,
            percent_bp: percent_bp * paid * mult,
            extra: added_spirit * scale * mult,
            paid,
            count,
            efficiency,
        })
    }
}

pub(crate) struct ReservationGroup {
    pub level: u16,
    pub life: bool,
    pub id: String,
    pub skill: String,
    pub reservation: Option<Reservation>,
}

impl ResolveCtx<'_> {
    pub(super) fn reservations(&self, bonuses: &gems::Bonuses<'_>) -> Vec<ReservationGroup> {
        let Some(groups) = &self.out.reservation_groups else {
            return self
                .out
                .life_reserved_groups
                .iter()
                .map(|g| ReservationGroup {
                    id: String::new(),
                    skill: g.0.clone(),
                    level: g.1,
                    life: true,
                    reservation: self.legacy_life_reservation(g, bonuses),
                })
                .collect();
        };
        let mut life_buffs = BTreeSet::new();
        let mut rows = Vec::new();
        let mut ids = BTreeSet::new();
        for group in groups.iter().filter(|g| g.enabled) {
            let mut active = group.enabled(false);
            let Some(owner) = active.next() else {
                continue;
            };
            let id = &owner.skill_id;
            if matches!(id.as_str(), "ThornsPlayer" | "EnemyExplode") {
                continue;
            }
            let unique = !group.id.is_empty()
                && ids.insert(&group.id)
                && !self.out.ambiguous_reservations.contains(&group.id);
            let supports = group.enabled(true);
            let set = self.pack.primary_skill_set(id);
            let life = group.converts_life(self.pack);
            // Ordinary attack and spell links do not reserve anything. Avoid
            // treating an unrelated unsupported damage link as a missing cost.
            if unique
                && !life
                && let Some(s) = set
                && !s.is_support
                && !has_ci(&s.skill_types, "HasReservation")
                && self
                    .pack
                    .skill_level_slice(id, 0)
                    .iter()
                    .all(|l| l.spirit_reservation == 0)
                && supports.clone().all(|g| {
                    self.pack
                        .skill_level_slice(&g.skill_id, 0)
                        .first()
                        .is_some_and(|l| l.spirit_reservation == 0)
                })
                && active.clone().all(|g| {
                    self.pack
                        .primary_skill_set(&g.skill_id)
                        .is_some_and(|s| !has_ci(&s.skill_types, "HasReservation"))
                })
            {
                continue;
            }
            let links = group.reservation_links();
            let valid = group.gems.iter().filter(|g| g.enabled).all(|gem| {
                self.pack
                    .primary_skill_set(&gem.skill_id)
                    .is_some_and(|s| s.is_support == gem.is_support)
            });
            let reservation = if unique && valid && group.gems.len() <= 64 {
                self.reservation(
                    id,
                    owner.level,
                    owner.quality,
                    &links,
                    bonuses.for_reservation(id, owner.corrupted),
                    Some(group),
                )
            } else {
                None
            };
            // Identical converted buff copies project a single active effect.
            if life
                && reservation.is_some()
                && set.is_some_and(|s| {
                    projects_buff(s) && !has_ci(&s.skill_types, "MultipleReservation")
                })
                && !life_buffs.insert((id, owner.level, owner.quality, owner.corrupted, links))
            {
                continue;
            }
            rows.push(ReservationGroup {
                level: owner.level,
                life,
                id: group.id.clone(),
                skill: id.clone(),
                reservation,
            });
        }
        // Manually added effects may have no socket information. A partial
        // set of groups must not silently price these skills at zero.
        let projected: BTreeSet<_> = groups
            .iter()
            .filter(|g| g.enabled)
            .flat_map(|g| g.enabled(false).map(|gem| gem.skill_id.as_str()))
            .collect();
        for (id, _) in &self.out.active_buffs {
            if !projected.contains(id.as_str())
                && self
                    .pack
                    .primary_skill_set(id)
                    .is_some_and(|s| has_ci(&s.skill_types, "HasReservation"))
            {
                rows.push(ReservationGroup {
                    level: 0,
                    life: false,
                    id: id.clone(),
                    skill: id.clone(),
                    reservation: None,
                });
            }
        }
        rows
    }
}
