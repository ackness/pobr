//! The reserving gem determines which modifiers apply to each group.
use std::collections::BTreeSet;

use super::{ResolveCtx, gems, has_ci, projects_buff};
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

/// The skill whose tags govern Spirit efficiency when an action is selected.
#[derive(Debug, Clone)]
pub(crate) struct ReservationOwner {
    pub id: String,
    pub tags: T,
}

impl ResolveCtx<'_> {
    pub(super) fn selected_reserver(&self) -> Option<ReservationOwner> {
        let b = &self.out;
        let (action, _) = b.skill_level.as_ref()?;
        let socket = b.skill_parent.as_ref().unwrap_or(action);
        let id = if let Some(host) = self.valid_trigger_host {
            host
        } else if b.skill_executor.is_some() {
            let host = b.linked_group_actives.first()?;
            gems::execution_link(
                self.pack,
                self.pack.primary_skill_set(host)?,
                self.pack.primary_skill_set(socket)?,
            )?;
            host
        } else if b.is_main_meta_child() {
            let host = &b.meta_links.get(action)?.0;
            gems::is_meta_aura_link(self.pack, host, action).then_some(host)?
        } else {
            b.skill_parent.as_ref()?
        };
        let owner = self.pack.primary_skill_set(id)?;
        has_ci(&owner.skill_types, "HasReservation").then(|| ReservationOwner {
            id: owner.effect_id.clone(),
            tags: tags(&owner.skill_types),
        })
    }
}

mod links;
use crate::build_document::SkillGroup;
use crate::calc::{ReservationLink, ReservationProblem as Problem, ReservationWaiver};
use links::ResolvedLinks;

pub(crate) struct Reservation {
    pub tags: T,
    pub base: f64,
    pub percent_bp: f64,
    pub extra: f64,
    pub multiplier: f64,
    pub life_per_spirit: f64,
    pub paid: f64,
    pub count: u16,
    pub efficiency: f64,
    pub trace: Option<Box<ReservationTrace>>,
}

pub(crate) struct ReservationTrace {
    pub level: u16,
    pub quality: u16,
    pub waiver: Option<ReservationWaiver>,
    pub monster: Option<String>,
    pub monster_name: Option<String>,
    pub all_sets: bool,
    pub sets: Option<[bool; 3]>,
    pub links: Vec<ReservationLink>,
}

// Only the monster on the reserving socket can price a transformed gem.
fn monster_cost(
    pack: &crate::GamePack,
    owner: &crate::SkillStatSetRecord,
    parent: &str,
    experience: u32,
    template: i32,
) -> Option<(f64, f64)> {
    let capture = pack.primary_skill_set(parent)?;
    let xp = u128::from(experience);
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
    ) -> Result<Reservation, Problem> {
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
        let reservation =
            self.reservation(id, *level, quality, links, bonuses.for_group(id), None)?;
        if reservation.tags.matches(T::LIFE, T::NONE) {
            Ok(reservation)
        } else {
            Err(Problem::InvalidConversion)
        }
    }

    fn reservation(
        &self,
        id: &str,
        level: u16,
        quality: u16,
        links: &[String],
        mut bonus: gems::Bonus,
        group: Option<&SkillGroup>,
    ) -> Result<Reservation, Problem> {
        let pack = self.pack;
        let set = pack
            .primary_skill_set(id)
            .filter(|s| !s.is_support)
            .ok_or(Problem::UnknownOwner)?;
        let waiver = if self.forge.is_some_and(|grant| grant.skill == id) {
            Some(ReservationWaiver::Passive)
        } else if group.is_some_and(|g| g.waived_item_grant(pack, &self.out.equipped_bases)) {
            Some(ReservationWaiver::Item)
        } else {
            None
        };
        let resolved = ResolvedLinks::resolve(self, set, links, &mut bonus)?;
        let row = bonus
            .record(pack, id, 0, level)
            .ok_or(Problem::MissingLevel)?;
        let mut base = if row.spirit_reservation == 0 {
            set.constant("base_spirit_reservation")
        } else {
            f64::from(row.spirit_reservation)
        };
        if base <= 0. && resolved.extra <= 0. && group.is_none() {
            return Err(Problem::InvalidConversion);
        }
        let gem = group.and_then(|g| g.enabled(false).next());
        let count = if has_ci(&set.skill_types, "MultipleReservation") && group.is_some() {
            gem.and_then(|g| g.count).ok_or(Problem::MissingCount)?
        } else {
            1
        };
        let free = if group.is_some() {
            set.constant("first_X_minions_have_0_base_spirit_reservation")
        } else {
            0.
        };
        let paid = if waiver.is_some() {
            0.
        } else {
            (f64::from(count) - free).max(0.)
        };
        let mut percent_bp = 0.;
        let parent = pack.base_skill_effects.get(id);
        let monster = gem
            .and_then(|g| g.skill_minion.as_deref())
            .filter(|key| parent.is_some() && !key.is_empty());
        // Waived and zero-count sockets still retain their selected identity
        // in a detailed report. They never require a monster to price a base.
        let variety = monster
            .filter(|_| paid > 0. || resolved.trace.is_some())
            .and_then(|key| pack.monster_varieties.iter().find(|m| m.id == key));
        if paid > 0. && has_ci(&set.skill_types, "CreatesMinion") {
            if let Some(parent) = parent {
                let variety = variety.ok_or(if monster.is_some() {
                    Problem::UnknownMonster
                } else {
                    Problem::MissingMonster
                })?;
                let xp = variety.experience_mult.ok_or(Problem::UnknownMonsterCost)?;
                (base, percent_bp) =
                    monster_cost(pack, set, parent, xp.get(), row.spirit_reservation)
                        .ok_or(Problem::UnknownMonsterCost)?;
                if percent_bp > 0. && resolved.life_per_spirit > 0. {
                    return Err(Problem::InvalidConversion);
                }
            } else if pack.base_skill_effects.is_empty()
                && set.uncraftable_gem
                && has_ci(&set.skill_types, "Triggerable")
                && has_ci(&set.implicit_stats, "is_resummoning_minion")
            {
                return Err(Problem::UnknownMonsterCost);
            }
        }
        let quality = bonus.quality(quality);
        let efficiency = set
            .quality(i64::from(quality))
            .filter(|(k, _)| *k == "base_reservation_efficiency_+%")
            .map(|(_, v)| v)
            .sum::<f64>();
        let resource = if resolved.life_per_spirit > 0. {
            T::LIFE
        } else {
            T::SPIRIT
        };
        if ![
            base,
            percent_bp,
            resolved.extra,
            resolved.multiplier,
            resolved.life_per_spirit,
            free,
        ]
        .iter()
        .all(|n| n.is_finite() && *n >= 0.)
        {
            return Err(Problem::InvalidModifier);
        }
        Ok(Reservation {
            tags: tags(&set.skill_types) | resource,
            base,
            percent_bp,
            paid,
            count,
            efficiency,
            multiplier: resolved.multiplier,
            extra: resolved.extra,
            life_per_spirit: resolved.life_per_spirit,
            trace: resolved.trace.map(|links| {
                Box::new(ReservationTrace {
                    level: row.level,
                    quality,
                    waiver,
                    monster: monster.map(str::to_owned),
                    monster_name: variety.map(|m| m.name.clone()),
                    all_sets: has_ci(&set.skill_types, "ReserveInAllSets"),
                    sets: group.and_then(|g| g.sets),
                    links,
                })
            }),
        })
    }
}

pub(crate) struct ReservationGroup {
    pub level: u16,
    pub life: bool,
    pub id: String,
    pub skill: String,
    pub reservation: Result<Reservation, Problem>,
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
        let duplicates: BTreeSet<_> = groups
            .iter()
            .filter(|g| g.enabled && !ids.insert(&g.id))
            .map(|g| &g.id)
            .collect();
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
                && !duplicates.contains(&group.id)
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
            let mut links = Vec::new();
            let reservation = if !unique {
                Err(Problem::AmbiguousGroup)
            } else if group.gems.len() > 64 {
                Err(Problem::TooManyGems)
            } else if let Some(gem) = group.gems.iter().filter(|g| g.enabled).find(|gem| {
                self.pack
                    .primary_skill_set(&gem.skill_id)
                    .is_none_or(|s| s.is_support != gem.is_support)
            }) {
                Err(Problem::InvalidGem {
                    link_id: gem.skill_id.clone(),
                })
            } else {
                links = group.reservation_links();
                self.reservation(
                    id,
                    owner.level,
                    owner.quality,
                    &links,
                    bonuses.for_reservation(id, owner.corrupted),
                    Some(group),
                )
            };
            // Identical converted buff copies project a single active effect.
            if life
                && reservation.is_ok()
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
            .filter(|g| g.active_in_projection(self.out.reservation_sets))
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
                    reservation: Err(Problem::MissingGroup),
                });
            }
        }
        rows
    }
}
