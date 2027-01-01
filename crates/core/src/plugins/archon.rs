//! A native template grants one set of spell bonuses regardless of how many events qualify.
use crate::calc::{ModStore, StatSnapshot};
use crate::{
    BuildSpec, ConditionKey, FlagId as F, GamePack, ModKey as K, ScenarioVar as V, TagMask as T,
    TargetSel,
};

pub(crate) type Grants = (f64, [(K, T, f64); 4]);

#[rustfmt::skip]
pub(crate) fn grants(pack: &GamePack) -> Option<Grants> {
    let buff = pack.buff_templates.get("ArchonElemental")?;
    let stats = &buff.stats;
    let more = |id: &str| stats.get(id).copied().filter(|v| *v > 0).map(f64::from);
    if buff.duration <= 0. || stats.len() != 7
        || ["have_archon_elemental", "deal_no_non_elemental_spell_damage", "base_is_floating"]
            .iter().any(|&k| stats.get(k) != Some(&1))
    {
        return None;
    }
    Some((
        buff.duration,
        [
            (K::Damage, T::SPELL | T::ELEM, more("elemental_damage_with_spell_skills_+%_final_from_archon_buff")?),
            (K::Buildup, T::SPELL | T::FREEZE, more("archon_spells_hit_damage_freeze_multiplier_+%_final")?),
            (K::AilmentChance, T::SPELL | T::IGNITE, more("archon_spells_ignite_chance_+%_final")?),
            (K::AilmentChance, T::SPELL | T::SHOCK, more("archon_spells_shock_chance_+%_final")?),
        ],
    ))
}

pub(crate) struct Archon {
    pub duration: f64,
    pub recovery: f64,
    pub effect: f64,
    pub active: bool,
}

pub(crate) fn resolve(
    build: &BuildSpec,
    mods: &ModStore,
    snap: &StatSnapshot,
    elemental_duration: Option<f64>,
) -> Option<Archon> {
    let has_grant = elemental_duration.is_some();
    let known = snap.has_cond(ConditionKey::ArchonActive);
    let p = mods.view(TargetSel::Player, snap);
    if !known
        && !has_grant
        && ![K::BuffDuration, K::BuffRecovery, K::Flag(F::NoBuffRecovery)]
            .iter()
            .any(|&key| p.entries(key, T::ARCHON).next().is_some())
    {
        return None;
    }
    let duration = p
        .eval(
            K::BuffDuration,
            T::ARCHON,
            elemental_duration.unwrap_or(10.),
        )
        .max(0.);
    let recovery = if p.flag(F::NoBuffRecovery, T::ARCHON) {
        0.
    } else {
        20. / p.mult(K::BuffRecovery, T::ARCHON).max(0.01)
    };
    let lost = snap.vars.get(&V::SecondsSinceArchonLost);
    let ages = [
        (T::MANA, V::SecondsSinceSpendingMaxMana, snap.max_mana),
        (T::ES, V::SecondsSinceEsRechargeStart, snap.max_es),
    ]
    .map(|(tag, clock, pool)| {
        let age = *snap.vars.get(&clock)?;
        (pool > 0.
            && p.flag(F::GrantElementalArchon, tag)
            && age >= 0.
            && lost.is_none_or(|t| t - age >= recovery))
        .then_some(age)
    });
    // The later event cannot refresh an active buff or bypass recovery.
    let age = match ages {
        [Some(a), Some(b)] if (a - b).abs() < duration + recovery => Some(a.max(b)),
        [Some(a), Some(b)] => Some(a.min(b)),
        [a, b] => a.or(b),
    };
    let ctx = crate::calc::build_skill_ctx(build, None);
    let active =
        (known || age.is_some_and(|t| t < duration)) && !ctx.matches(T::ATTACK, T::INSTANT);
    let effect = p.mult(K::BuffEffect, T::ARCHON);
    Some(Archon {
        duration,
        recovery,
        effect,
        active,
    })
}
