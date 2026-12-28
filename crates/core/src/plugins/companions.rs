//! A pack is one persistent skill. Its member count comes from the summoning grant.
use std::collections::BTreeMap;

use crate::{
    ConditionKey, GamePack, MinionSpec, ScenarioInput, ScenarioVar as V, SkillStatSetRecord,
    TagMask,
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
    pub const ATTACK: TagMask = TagMask(
        TagMask::MINION.0
            | TagMask::COMPANION.0
            | TagMask::MELEE.0
            | TagMask::ATTACK.0
            | TagMask::PHYS.0,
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
