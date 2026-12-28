//! The reserving gem determines which modifiers apply to each group.
use super::{BuildSpec, GamePack, gems, has_ci, packet_sum};
use crate::TagMask as T;

pub(crate) const BUFF_RESERVATION: &str =
    "tactician_spirit_reservation_+%_final_for_permanent_buffs";
pub(crate) const NON_MINION: &str = "reservation_efficiency_+%_of_non_minion_skills";
pub(crate) const LORD_OF_THE_WILDS: &str = "keystone_lord_of_the_wilds";
pub(crate) const WILDS_PENALTY: f64 = -50.;
#[rustfmt::skip]
pub(crate) const SCOPES: [(&str, T, &str); 5] = [
    ("Herald", T::HERALD, "reservation_efficiency_+%_of_herald_skills"),
    ("Aura", T::AURA, "reservation_efficiency_+%_of_aura_skills"),
    ("Meta", T::META, "reservation_efficiency_+%_of_meta_skills"),
    ("Minion", T::MINION, "reservation_efficiency_+%_of_minion_skills"),
    ("Companion", T::COMPANION, "reservation_efficiency_+%_of_companion_skills"),
];

fn persistent_buff(types: &[String]) -> bool {
    has_ci(types, "Persistent") && has_ci(types, "Buff")
}

pub(crate) fn tags(types: &[String]) -> T {
    let mut mask = if persistent_buff(types) {
        T::PERSISTENT_BUFF
    } else {
        T::NONE
    };
    for (ty, tag, _) in SCOPES {
        if has_ci(types, ty) {
            mask |= tag;
        }
    }
    mask
}

// A reservation belongs to its gem group. Its quality cannot raise the efficiency of another group.
pub(super) fn life(
    build: &BuildSpec,
    registry: &crate::BindingRegistry,
    pack: &GamePack,
    (id, level, links): &(String, u16, Vec<String>),
    mut bonus: gems::Bonus,
    waived: bool,
) -> Option<f64> {
    let set = pack.primary_skill_set(id)?;
    let mut added_spirit = 0.;
    let mut convert = 0.;
    let mut mult = 1.;
    let quality = if build.skill_level.as_ref().is_some_and(|(k, _)| k == id) {
        build.skill_quality
    } else {
        build
            .active_buff_qualities
            .iter()
            .find(|(k, _)| k == id)
            .map_or(0, |(_, v)| *v)
    };
    for link in links {
        let s = pack.primary_skill_set(link)?;
        if !s.is_support {
            if has_ci(&s.skill_types, "AppliesCurse") {
                added_spirit +=
                    set.constant("blasphemy_base_spirit_reservation_per_socketed_curse");
            }
            continue;
        }
        convert += s.life_reservation_per_spirit();
        let lv = pack.skill_level_slice(link, 0).first()?;
        added_spirit += f64::from(lv.spirit_reservation);
        if lv.reservation_multiplier > 0 {
            mult *= f64::from(lv.reservation_multiplier) / 100.;
        }
        for (k, v) in &s.constant_stats {
            if let Some(kind) = registry.gem_selector(k) {
                bonus.add(kind, *v as i32, set, false);
            }
        }
    }
    let base = bonus.record(pack, id, 0, *level)?.spirit_reservation;
    if base <= 0 && added_spirit <= 0. {
        return None;
    }
    let spirit = added_spirit + if waived { 0. } else { f64::from(base) };
    let stat = |key| packet_sum(&build.packets, key);
    let mut eff =
        stat("base_reservation_efficiency_+%") + stat("base_life_reservation_efficiency_+%");
    eff += set
        .quality(i64::from(bonus.quality(quality)))
        .filter(|(k, _)| *k == "base_reservation_efficiency_+%")
        .map(|(_, v)| v)
        .sum::<f64>();
    for (ty, _, id) in SCOPES {
        if has_ci(&set.skill_types, ty) {
            eff += stat(id);
        }
    }
    if !has_ci(&set.skill_types, "Minion") {
        eff += stat(NON_MINION);
        if stat(LORD_OF_THE_WILDS) > 0. {
            mult /= 1. + WILDS_PENALTY / 100.;
        }
    }
    if persistent_buff(&set.skill_types) {
        mult *= (1. + stat(BUFF_RESERVATION) / 100.).max(0.);
    }
    if spirit >= 0. && convert > 0. && eff > -100. {
        Some(spirit * convert * mult / (1. + eff / 100.))
    } else {
        None
    }
}
