//! The reserving gem determines which modifiers apply to each group.
use std::collections::BTreeSet;

use super::{ResolveCtx, eval_actor_rpn, gems, has_ci, projected_grant};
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

pub(crate) struct LifeReservation {
    pub tags: T,
    pub percent: f64,
    pub efficiency: f64,
}

impl ResolveCtx<'_> {
    // A reservation belongs to its gem group. Its quality cannot raise the efficiency of another group.
    pub(super) fn life_reservation(
        &self,
        (id, level, links): &(String, u16, Vec<String>),
        mut bonus: gems::Bonus,
    ) -> Option<LifeReservation> {
        let (build, pack) = (&self.out, self.pack);
        let set = pack.primary_skill_set(id).filter(|s| !s.is_support)?;
        let waived = self.forge.is_some_and(|grant| grant.skill == id);
        let mut added_spirit = 0.;
        let mut convert = 0.;
        let mut mult = 1.;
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
        let mut seen = BTreeSet::new();
        let mut supports = Vec::new();
        let mut children: Vec<(&crate::SkillStatSetRecord, &[String])> = Vec::new();
        for link in links {
            if !seen.insert(link.as_str()) {
                return None;
            }
            let s = pack.primary_skill_set(link)?;
            if s.is_support {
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
                children.push((s, &[]));
                if let Some((_, buff)) = pack.buff_set(link)
                    && buff.effect_id != s.effect_id
                {
                    children.push((buff, &[]));
                }
            } else {
                let trigger_link = gems::meta_trigger_link(pack, set, s)?;
                children.push((s, &trigger_link.added_skill_types));
            }
        }
        let (owner_ok, _) = eval_actor_rpn(&set.skill_types, &supports, false);
        let mut eligible = owner_ok.clone();
        let mut accept = |types: &[String], minion: bool| {
            let (other, _) = eval_actor_rpn(types, &supports, minion);
            for (ok, hit) in eligible.iter_mut().zip(other) {
                *ok |= hit;
            }
        };
        if set.pack_member.is_some() {
            let minion_types = super::minion_rpn_types(&set.skill_types, &set.minion_skill_types);
            accept(&minion_types, true);
        }
        if let Some((_, buff)) = pack.buff_set(id) {
            if buff.effect_id != set.effect_id {
                accept(&buff.skill_types, false);
            }
            if let Some(child) = projected_grant(pack, buff) {
                accept(&child.skill_types, false);
            }
        }
        for (child, extra_types) in children {
            if extra_types.is_empty() {
                accept(&child.skill_types, false);
            } else {
                let mut types = child.skill_types.clone();
                types.extend_from_slice(extra_types);
                accept(&types, false);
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
        let base = bonus.record(pack, id, 0, *level)?.spirit_reservation;
        if base <= 0 && added_spirit <= 0. {
            return None;
        }
        let spirit = added_spirit + if waived { 0. } else { f64::from(base) };
        let efficiency = set
            .quality(i64::from(bonus.quality(quality)))
            .filter(|(k, _)| *k == "base_reservation_efficiency_+%")
            .map(|(_, v)| v)
            .sum::<f64>();
        (spirit >= 0. && convert > 0.).then(|| LifeReservation {
            tags: tags(&set.skill_types) | T::LIFE,
            percent: spirit * convert * mult,
            efficiency,
        })
    }
}
