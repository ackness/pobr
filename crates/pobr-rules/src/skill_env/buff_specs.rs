//! Buff/warcry spec assembly + support-modifier injection (engine-semantics layer).
//!
//! Moved from `pobr-build`'s `skill/buffs.rs` + `skill/mods.rs`: builds `BuffSpec` /
//! `WarcrySpec` lists and the compatible-support modifier payload from plain lookup
//! traits + `SocketGroupView` + `StatMapCtx`, without `Build`/`BuildData`/
//! `CalculationContext`.

use pobr_data::modifier::ModType;
use pobr_data::prelude::DamageType;
use pobr_data::source::{ModifierSource, SourceId, SourceKind};

use crate::Modifier;
use crate::rules::skill_stats::{self, BuffSkill};
use crate::rules::stat_map_engine;
use crate::skill_env::buff_stat_map::map_aura_buff_stat;
use crate::skill_env::buffs::buff_skill_name;
use crate::skill_env::lookup::{
    EffectLookup, MinionLookup, SocketGroupView, StatMapLookup, StatSetLookup,
};
use crate::skill_env::mods::GemPropertyBonus;
use crate::skill_env::resolve::{
    GemPropertyLookup, SkillLevelLookup, resolve_skill_level, support_granted_gem_levels,
    support_stat_set_index,
};
use crate::skill_env::stat_map::{
    StatMapCtx, curse_stat_modifiers, debuff_stat_modifiers, mapped_effect_stat_modifiers_observed,
    mapped_stat_modifiers, player_buff_stat_modifiers, player_buff_stat_modifiers_by_stat,
};
use crate::skill_env::support::{
    GroupSupportJudgement, SupportCandidate, judge_group_supports_with_weapons,
};
use crate::skill_env::{EnabledGroup, GemInput};
use pobr_calc::calc::{BuffKind, BuffSpec, WarcrySpec};
use pobr_calc::model::modifier::mark_resistance_expansions;

mod chaos_dot;
mod flame_wall;
mod minions;
pub use flame_wall::flame_wall_buff_specs;
pub(super) use minions::minion_curse_specs;

/// The lookup surface the buff/warcry spec builders need.
pub trait BuffEnv:
    StatSetLookup + EffectLookup + StatMapLookup + GemPropertyLookup + MinionLookup
{
}
impl<T: StatSetLookup + EffectLookup + StatMapLookup + GemPropertyLookup + MinionLookup> BuffEnv
    for T
{
}

fn effective_active_weapon_restrictions<'a>(
    group: &EnabledGroup<'a>,
    data: &'a (impl EffectLookup + ?Sized),
    active_skill_id: &str,
) -> &'a [String] {
    if let Some(active) = data.effect(active_skill_id)
        && !active.weapon_restrictions.is_empty()
    {
        return active.weapon_restrictions.as_slice();
    }
    group
        .gems
        .iter()
        .find_map(|gem| {
            if gem.skill_id == active_skill_id {
                return None;
            }
            let host = data.effect(&gem.skill_id)?;
            (!host.is_support
                && !host.weapon_restrictions.is_empty()
                && data
                    .additional_effects(&gem.skill_id)
                    .iter()
                    .any(|id| id == active_skill_id))
            .then_some(host.weapon_restrictions.as_slice())
        })
        .unwrap_or(&[])
}

/// Runs the group support judgement for `skill_id` over an [`EnabledGroup`]:
/// assembles candidates from the group's gems + additional granted effects
/// (the engine-semantics counterpart of `pobr-build`'s `judge_group_supports`).
pub fn group_judgement<'a>(
    group: &EnabledGroup<'a>,
    data: &'a (impl EffectLookup + ?Sized),
    skill_id: &str,
) -> GroupSupportJudgement {
    group_judgement_with_weapons(group, data, skill_id, group.equipped_weapon_classes)
}

/// [`group_judgement`] with optional runtime equipped weapon item classes for
/// weapon-restricted supports (`SupportWeaponRestrictions`).
pub fn group_judgement_with_weapons<'a>(
    group: &EnabledGroup<'a>,
    data: &'a (impl EffectLookup + ?Sized),
    skill_id: &str,
    equipped_weapon_classes: Option<&[String]>,
) -> GroupSupportJudgement {
    use std::collections::HashSet;

    let active_effect = data.effect(skill_id);
    let active_skill_types: HashSet<String> = active_effect
        .map(|e| e.skill_types.iter().cloned().collect())
        .unwrap_or_default();
    let cannot_be_supported = active_effect.is_some_and(|e| e.cannot_be_supported);

    let candidates: Vec<SupportCandidate<'a>> = group
        .gems
        .iter()
        .enumerate()
        .flat_map(|(i, g)| {
            let from_active_gem = data.effect(&g.skill_id).is_some_and(|e| !e.is_support);
            std::iter::once(g.skill_id.as_str())
                .chain(
                    data.additional_effects(&g.skill_id)
                        .iter()
                        .map(String::as_str),
                )
                .filter_map(move |id| {
                    data.effect(id)
                        .filter(|e| e.is_support)
                        .map(|effect| SupportCandidate {
                            gem_index: i,
                            effect_id: id,
                            effect,
                            from_active_gem,
                        })
                })
        })
        .collect();

    let active_weapon_restrictions = effective_active_weapon_restrictions(group, data, skill_id);
    judge_group_supports_with_weapons(
        &active_skill_types,
        cannot_be_supported,
        group.from_gem,
        active_weapon_restrictions,
        equipped_weapon_classes.or(group.equipped_weapon_classes),
        &candidates,
    )
}

/// [`group_judgement`] for each effect of the gem whose primary effect is
/// `gem_skill_id`, the primary first: what [`support_granted_gem_levels`] and
/// [`crate::skill_env::support_granted_gem_quality`] take, since a support on
/// any of a gem's effects modifies the gem.
pub fn gem_judgements<'a>(
    group: &EnabledGroup<'a>,
    data: &'a (impl EffectLookup + MinionLookup + ?Sized),
    gem_skill_id: &str,
) -> Vec<GroupSupportJudgement> {
    let secondary = data
        .additional_effects(gem_skill_id)
        .iter()
        .map(String::as_str)
        .filter(|id| data.effect(id).is_some_and(|e| !e.is_support));
    std::iter::once(gem_skill_id)
        .chain(secondary)
        .flat_map(|id| skill_judgements(group, data, id, true))
        .collect()
}

/// [`gem_judgements`] scoped to the originating gem at `gem_index` so
/// duplicate summon gems in a group evaluate only their own chosen monster.
pub fn gem_judgements_for_gem<'a>(
    group: &EnabledGroup<'a>,
    data: &'a (impl EffectLookup + MinionLookup + ?Sized),
    gem_skill_id: &str,
    gem_index: usize,
) -> Vec<GroupSupportJudgement> {
    let secondary = data
        .additional_effects(gem_skill_id)
        .iter()
        .map(String::as_str)
        .filter(|id| data.effect(id).is_some_and(|e| !e.is_support));
    std::iter::once(gem_skill_id)
        .chain(secondary)
        .flat_map(|id| skill_judgements_for_gem(group, data, id, gem_index, true))
        .collect()
}

/// A support can apply to the skill itself or to one of its minion's skills.
fn skill_judgements(
    group: &EnabledGroup<'_>,
    data: &(impl EffectLookup + MinionLookup + ?Sized),
    skill_id: &str,
    include_minions: bool,
) -> impl Iterator<Item = GroupSupportJudgement> {
    std::iter::once(group_judgement(group, data, skill_id)).chain(
        include_minions
            .then(|| super::minions::minion_support_judgements(group, data, skill_id))
            .into_iter()
            .flatten(),
    )
}

/// [`skill_judgements`] scoped to the originating gem at `gem_index` so
/// duplicate summon gems in a group evaluate only their own chosen monster.
pub fn skill_judgements_for_gem(
    group: &EnabledGroup<'_>,
    data: &(impl EffectLookup + MinionLookup + ?Sized),
    skill_id: &str,
    gem_index: usize,
    include_minions: bool,
) -> impl Iterator<Item = GroupSupportJudgement> {
    let chosen = group.gems.get(gem_index).and_then(|g| g.minion.as_deref());
    std::iter::once(group_judgement(group, data, skill_id)).chain(
        include_minions
            .then(|| {
                super::minions::minion_support_judgements_for_chosen(group, data, skill_id, chosen)
            })
            .into_iter()
            .flatten(),
    )
}

/// The first skill gem that accepts this support on any of its active
/// effects. An effect granted by a support inherits this gem's level.
pub fn supported_gem_index(
    group: &EnabledGroup<'_>,
    data: &dyn BuffEnv,
    support_index: usize,
) -> Option<usize> {
    support_host_index(group, data, support_index).ok()
}

fn weapon_rejection(rejection: &super::RejectedSupport, host: &str) -> Option<String> {
    let crate::ingest::skill_source::SkillGatingError::IncompatibleWeapon { support, active } =
        &rejection.reason
    else {
        return None;
    };
    Some(format!(
        "Support:{}:host={host}: incompatible weapon class (requires [{}], available [{}])",
        rejection.effect_id,
        support.join(", "),
        active.join(", ")
    ))
}

/// Find the granting link's actual host. A support's own child is never
/// evidence that the support applies to a skill in this group.
pub fn support_host_index(
    group: &EnabledGroup<'_>,
    data: &dyn BuffEnv,
    support_index: usize,
) -> Result<usize, String> {
    let support_id = &group
        .gems
        .get(support_index)
        .ok_or("Missing support slot")?
        .skill_id;
    let mut rejection = None;
    for (index, gem) in group.gems.iter().enumerate() {
        if !data.effect(&gem.skill_id).is_some_and(|e| !e.is_support) {
            continue;
        }
        for judgement in gem_judgements_for_gem(group, data, &gem.skill_id, index) {
            if judgement
                .compatible
                .iter()
                .any(|s| s.gem_index == support_index && s.effect_id == *support_id)
            {
                return Ok(index);
            }
            if rejection.is_none() {
                rejection = judgement
                    .rejected
                    .iter()
                    .filter(|s| s.gem_index == support_index && s.effect_id == *support_id)
                    .find_map(|s| weapon_rejection(s, &gem.skill_id));
            }
        }
    }
    Err(rejection
        .unwrap_or_else(|| format!("Support:{support_id}: no compatible host for granted skill")))
}

/// Active targets for support compatibility. Keep the original ordinals,
/// and only expose a support's child when that support has a host.
pub fn support_targets<'a>(
    group: &'a EnabledGroup<'a>,
    data: &'a dyn BuffEnv,
) -> impl Iterator<Item = super::ActiveEffect<'a>> + 'a {
    let gems = group.gems.iter().map(|g| {
        (
            g.skill_id.as_str(),
            g.gem_level,
            g.quality,
            g.stat_set_index,
        )
    });
    super::group_active_effects(gems, data).filter(move |effect| {
        let origin = &group.gems[effect.gem_index];
        !data.effect(&origin.skill_id).is_some_and(|e| e.is_support)
            || supported_gem_index(group, data, effect.gem_index).is_some()
    })
}

/// Host active-skill context for support evaluation and weapon gating.
#[derive(Debug, Clone, Copy)]
pub struct SupportHost<'a> {
    pub skill_id: &'a str,
    pub stat_set_index: Option<u32>,
    pub use_alt_quality: bool,
    pub equipped_weapon_classes: Option<&'a [String]>,
}

/// Injects compatible support modifiers for one active skill in this group.
pub fn support_modifiers(
    ctx: &mut StatMapCtx<'_>,
    group: &EnabledGroup<'_>,
    data: &dyn BuffEnv,
    active_skill_id: &str,
) -> Vec<Modifier> {
    support_modifiers_observed(
        ctx,
        group,
        data,
        SupportHost {
            skill_id: active_skill_id,
            stat_set_index: None,
            use_alt_quality: false,
            equipped_weapon_classes: None,
        },
        None,
    )
}

/// Maps the calculated host's complete compatible support payload and records
/// confirmed unmodeled effects in the existing unsupported-text shape.
/// The no-limit entry point remains useful for partial/auxiliary consumers such as
/// warcry spec assembly; those callers must not disclose whole-host coverage.
/// Supports inherit the originating gem's effective quality; `use_alt_quality`
/// enables its additional quality rows alongside the ordinary ones.
pub fn support_modifiers_with_limits(
    ctx: &mut StatMapCtx<'_>,
    group: &EnabledGroup<'_>,
    data: &dyn BuffEnv,
    active_skill_id: &str,
    host_stat_set_index: Option<u32>,
    use_alt_quality: bool,
    limits: &mut Vec<String>,
) -> Vec<Modifier> {
    support_modifiers_observed(
        ctx,
        group,
        data,
        SupportHost {
            skill_id: active_skill_id,
            stat_set_index: host_stat_set_index,
            use_alt_quality,
            equipped_weapon_classes: None,
        },
        Some(limits),
    )
}

/// [`support_modifiers_with_limits`] with explicit [`SupportHost`] (including
/// optional equipped weapon item classes for runtime weapon restriction gating).
pub fn support_modifiers_with_limits_and_weapons(
    ctx: &mut StatMapCtx<'_>,
    group: &EnabledGroup<'_>,
    data: &dyn BuffEnv,
    host: SupportHost<'_>,
    limits: &mut Vec<String>,
) -> Vec<Modifier> {
    support_modifiers_observed(ctx, group, data, host, Some(limits))
}

fn stat_on_skill_and_judged_supports(
    group: &EnabledGroup<'_>,
    data: &dyn BuffEnv,
    skill_id: &str,
    own_params: Option<(u32, u32, Option<u32>)>,
    use_alt_quality: bool,
    judgement: &GroupSupportJudgement,
    stat: &str,
) -> f64 {
    let total_of = |effect_id: &str, level: u32, quality: u32, set_index: Option<u32>| -> f64 {
        data.effect_stats_with_quality(effect_id, level, quality, set_index, use_alt_quality)
            .all()
            .filter(|ds| ds.stat == stat)
            .map(|ds| ds.value)
            .sum()
    };
    let own = own_params.map_or(0.0, |(level, quality, set_index)| {
        total_of(skill_id, level, quality, set_index)
    });
    let supports: f64 = judgement
        .compatible
        .iter()
        .map(|sup| {
            let host = &group.gems[sup.gem_index];
            total_of(
                &sup.effect_id,
                host.gem_level,
                host.quality,
                support_stat_set_index(sup, group.gems),
            )
        })
        .sum();
    own + supports
}

/// Whether a linked support prevents this skill from consuming the given element.
pub fn group_prevents_infusion(
    group: &EnabledGroup<'_>,
    data: &dyn BuffEnv,
    skill_id: &str,
    element: DamageType,
) -> bool {
    let elemental_stat = match element {
        DamageType::Cold => "cannot_consume_cold_infusions",
        DamageType::Fire => "cannot_consume_fire_infusions",
        DamageType::Lightning => "cannot_consume_lightning_infusions",
        _ => return false,
    };
    group_judgement(group, data, skill_id)
        .compatible
        .iter()
        .any(|support| {
            let gem = &group.gems[support.gem_index];
            data.effect_stats_with_quality(
                &support.effect_id,
                gem.gem_level,
                gem.quality,
                support_stat_set_index(support, group.gems),
                false,
            )
            .all()
            .any(|stat| {
                stat.value != 0.0
                    && (stat.stat == "cannot_consume_infusions" || stat.stat == elemental_stat)
            })
        })
}

fn group_consumed_charge_benefit_double_chance_with_judgement(
    group: &EnabledGroup<'_>,
    data: &dyn BuffEnv,
    active_skill_id: &str,
    host_stat_set_index: Option<u32>,
    use_alt_quality: bool,
    judgement: &GroupSupportJudgement,
) -> f64 {
    let own_params = group
        .gems
        .iter()
        .find(|gem| {
            gem.skill_id == active_skill_id
                || data
                    .additional_effects(&gem.skill_id)
                    .iter()
                    .any(|id| id == active_skill_id)
        })
        .map(|gem| {
            (
                gem.gem_level,
                gem.quality,
                host_stat_set_index.or(gem.stat_set_index),
            )
        });
    stat_on_skill_and_judged_supports(
        group,
        data,
        active_skill_id,
        own_params,
        use_alt_quality,
        judgement,
        skill_stats::CONSUMED_CHARGE_BENEFIT_DOUBLE_CHANCE,
    )
}

/// Sums [`skill_stats::CONSUMED_CHARGE_BENEFIT_DOUBLE_CHANCE`] over the active
/// skill (if present in `group`) and every compatible support linked to it.
pub fn group_consumed_charge_benefit_double_chance(
    group: &EnabledGroup<'_>,
    data: &dyn BuffEnv,
    active_skill_id: &str,
    host_stat_set_index: Option<u32>,
    use_alt_quality: bool,
) -> f64 {
    let judgement = group_judgement(group, data, active_skill_id);
    group_consumed_charge_benefit_double_chance_with_judgement(
        group,
        data,
        active_skill_id,
        host_stat_set_index,
        use_alt_quality,
        &judgement,
    )
}

fn support_modifiers_observed(
    ctx: &mut StatMapCtx<'_>,
    group: &EnabledGroup<'_>,
    data: &dyn BuffEnv,
    host: SupportHost<'_>,
    mut limits: Option<&mut Vec<String>>,
) -> Vec<Modifier> {
    let active_skill_id = host.skill_id;
    let host_stat_set_index = host.stat_set_index;
    let use_alt_quality = host.use_alt_quality;
    let equipped_weapon_classes = host.equipped_weapon_classes;
    let judgement =
        group_judgement_with_weapons(group, data, active_skill_id, equipped_weapon_classes);
    if let Some(limits) = limits.as_deref_mut()
        && judgement.rejected.iter().any(|r| {
            matches!(
                r.reason,
                crate::ingest::skill_source::SkillGatingError::IncompatibleWeapon { .. }
            )
        })
    {
        let scoped = EnabledGroup {
            equipped_weapon_classes: equipped_weapon_classes.or(group.equipped_weapon_classes),
            ..*group
        };
        let mut other_judgements = Vec::new();
        for effect in support_targets(&scoped, data) {
            if effect.skill_id != active_skill_id {
                other_judgements.push(group_judgement(&scoped, data, effect.skill_id));
            }
            other_judgements.extend(super::minions::minion_support_judgements_for_chosen(
                &scoped,
                data,
                effect.skill_id,
                scoped
                    .gems
                    .get(effect.gem_index)
                    .and_then(|g| g.minion.as_deref()),
            ));
        }
        for rej in &judgement.rejected {
            if let Some(message) = weapon_rejection(rej, active_skill_id) {
                let accepted_elsewhere = other_judgements.iter().any(|j| {
                    j.compatible
                        .iter()
                        .any(|c| c.gem_index == rej.gem_index && c.effect_id == rej.effect_id)
                });
                if !accepted_elsewhere {
                    limits.push(message);
                }
            }
        }
    }
    let prev_double_chance = ctx.consumed_charge_benefit_double_chance;
    ctx.consumed_charge_benefit_double_chance =
        group_consumed_charge_benefit_double_chance_with_judgement(
            group,
            data,
            active_skill_id,
            host_stat_set_index,
            use_alt_quality,
            &judgement,
        );
    let mut host_set_key = None;
    let mut mods = granting_support_modifiers(group, data, active_skill_id);
    // A support on the minion's attack still changes the cost of summoning
    // that minion. Directly compatible supports are handled below once.
    for sup in super::minions::minion_supports_for_cost(group, data, active_skill_id) {
        if judgement.compatible.contains(&sup) {
            continue;
        }
        let gem = &group.gems[sup.gem_index];
        if let Some(modifier) = crate::skill_env::support_mana_multiplier_modifier(
            &sup.effect_id,
            data.effect_level_row(&sup.effect_id, gem.gem_level)
                .and_then(|row| row.mana_multiplier),
        ) {
            mods.push(modifier);
        }
    }
    let throw = trap_throw_host_effect(
        group.gems.iter().map(|gem| gem.skill_id.as_str()),
        data,
        active_skill_id,
    )
    .map(|id| group_judgement_with_weapons(group, data, id, equipped_weapon_classes));
    let throw_only = throw
        .iter()
        .flat_map(|j| &j.compatible)
        .filter(|sup| !judgement.compatible.contains(sup));
    for (sup, via_throw) in judgement
        .compatible
        .iter()
        .map(|s| (s, false))
        .chain(throw_only.map(|s| (s, true)))
    {
        let gem = &group.gems[sup.gem_index];
        let set_index = support_stat_set_index(sup, group.gems);
        let mut stats = data.effect_stats_with_quality(
            &sup.effect_id,
            gem.gem_level,
            gem.quality,
            set_index,
            use_alt_quality,
        );
        if via_throw && !stats.all().any(|row| shared_trap_stat(&row.stat)) {
            continue;
        }
        ctx.record_quality_issues(
            &sup.effect_id,
            gem.quality,
            data.quality_applicability_issues(&sup.effect_id, gem.quality, use_alt_quality),
        );
        // A support's set_key is taken from its own selected set (per-set overrides are
        // located by the support's effect id). Note: vendor doesn't pass a statSet for
        // support effects (CalcActiveSkill.lua:130 does a full merge across all sets) —
        // the full merge for a multi-set support's additional sets is a current gap.
        let set_key = data.selected_set_key(&sup.effect_id, set_index);
        let catalog = ctx.catalog;
        if let Some(secondary) = secondary_support_stat_owner(data, &sup.effect_id, set_index) {
            // These are the granted skill's intrinsic facts, not changes to the
            // supported host. Retain their source and deferred scope rather than
            // turning them into host modifiers or globally effectless stats.
            for stat in stats.merged().iter().filter(|stat| stat.value != 0.0) {
                let detail = format!(
                    "Support:{}:set={}:stat={}:value={}:host={active_skill_id}: secondary-effect={secondary}; payload belongs to the separately granted skill and is not applied through support ingestion",
                    sup.effect_id,
                    set_key.as_deref().unwrap_or("1"),
                    stat.stat,
                    stat.value,
                );
                ctx.record(
                    &stat.stat,
                    sup.effect_id.clone(),
                    "unsupported",
                    detail.clone(),
                );
                if let Some(limits) = limits.as_deref_mut() {
                    limits.push(detail);
                }
            }
        } else {
            if !via_throw
                && let Some((long_fuse_value, quality_value)) =
                    take_long_fuse_detonation_damage(&mut stats)
                && long_fuse_value != 0.0
            {
                let host_set_key = host_set_key.get_or_insert_with(|| {
                    data.selected_set_key(active_skill_id, host_stat_set_index)
                });
                const LONG_FUSE_STAT: &str = "support_long_fuse_detonation_damage_+%_final";
                if long_fuse_applies_to_host_set(active_skill_id, host_set_key.as_deref()) {
                    let modifier = long_fuse_modifier(
                        &sup.effect_id,
                        gem.quality,
                        LONG_FUSE_STAT,
                        long_fuse_value,
                        quality_value,
                    );
                    let detail = format!(
                        "data={:?}",
                        vec![("Damage".to_string(), "MORE", long_fuse_value)]
                    );
                    ctx.record(LONG_FUSE_STAT, sup.effect_id.clone(), "mapped", detail);
                    mods.push(modifier);
                } else {
                    ctx.record(
                        LONG_FUSE_STAT,
                        sup.effect_id.clone(),
                        "mapped",
                        "data=[]".to_string(),
                    );
                }
            }
            mods.extend(mapped_effect_stat_modifiers_observed(
            ctx,
            &stats,
            SourceId::new(SourceKind::SupportGem, &sup.effect_id),
            &sup.effect_id,
            set_key.as_deref(),
            gem.quality,
            |stat, outcome| {
                if let Some(limits) = limits.as_deref_mut()
                    && let Some(reason) = crate::skill_env::stat_map::support_stat_limit(
                        catalog,
                        &sup.effect_id,
                        set_key.as_deref(),
                        stat,
                        outcome,
                    )
                {
                    let host_set_key = host_set_key.get_or_insert_with(|| {
                        data.selected_set_key(active_skill_id, host_stat_set_index)
                    });
                    let limit = format!(
                        "Support:{}:set={}:stat={}:value={}:host={active_skill_id}:host_set={}: {reason}",
                        sup.effect_id,
                        set_key.as_deref().unwrap_or("1"),
                        stat.stat,
                        stat.value,
                        host_set_key.as_deref().unwrap_or("1"),
                    );
                    limits.push(limit);
                }
                // Report downsides of the full support, but only apply shared stats.
                !via_throw || shared_trap_stat(&stat.stat)
            },
            ));
        }
        if via_throw {
            continue;
        }
        // A compatible support's per-level cost multiplier → `SupportManaMultiplier`
        // MORE (matching PoB2's `CalcActiveSkill.lua:689-691`:
        // `NewMod("SupportManaMultiplier","MORE", level.manaMultiplier, modSource)`).
        // Only injected for the **compatible list** — a rejected support's multiplier
        // doesn't apply, matching PoB2's rejection. Consumed by
        // `skill_mechanics::calc_skill_cost` (the multipliers are chained and truncated
        // to 4 decimal places, then applied to base cost before the inc/more chain).
        if let Some(m) = crate::skill_env::support_mana_multiplier_modifier(
            &sup.effect_id,
            data.effect_level_row(&sup.effect_id, gem.gem_level)
                .and_then(|row| row.mana_multiplier),
        ) {
            mods.push(m);
        }
    }
    ctx.consumed_charge_benefit_double_chance = prev_double_chance;
    mods
}

fn shared_trap_stat(stat: &str) -> bool {
    matches!(
        stat,
        "support_clustertrap_damage_+%_final"
            | "support_multithrow_damage_+%_final"
            | "support_cooldown_reduction_cooldown_recovery_+%"
            | "base_cooldown_speed_+%"
            | "base_cooldown_speed_+%_final"
    )
}

/// The throw that grants this trap payload, excluding unrelated triggered effects.
pub fn trap_throw_host_effect<'a>(
    gem_ids: impl IntoIterator<Item = &'a str>,
    data: &(impl EffectLookup + ?Sized),
    active_skill_id: &str,
) -> Option<&'a str> {
    let active_effect = data.effect(active_skill_id)?;
    if !active_effect
        .skill_types
        .iter()
        .any(|t| t == "TriggeredByTrap")
    {
        return None;
    }
    gem_ids.into_iter().find(|&id| {
        id != active_skill_id
            && data.effect(id).is_some_and(|host| {
                !host.is_support && host.skill_types.iter().any(|t| t == "ThrowsTrap")
            })
            && data
                .additional_effects(id)
                .iter()
                .any(|effect| effect == active_skill_id)
    })
}

fn take_long_fuse_detonation_damage(
    stats: &mut crate::skill_env::EffectStats,
) -> Option<(f64, f64)> {
    const STAT: &str = "support_long_fuse_detonation_damage_+%_final";
    let mut found = false;
    let mut base_sum = 0.0;
    let mut quality_sum = 0.0;
    stats.base.retain(|row| {
        if row.stat == STAT {
            found = true;
            base_sum += row.value;
            false
        } else {
            true
        }
    });
    stats.quality.retain(|row| {
        if row.stat == STAT {
            found = true;
            quality_sum += row.value;
            false
        } else {
            true
        }
    });
    found.then_some((base_sum + quality_sum, quality_sum))
}

fn long_fuse_applies_to_host_set(active_skill_id: &str, host_set_key: Option<&str>) -> bool {
    let key = host_set_key.unwrap_or("1");
    match active_skill_id {
        "EarthquakePlayer"
        | "GravenStakesPlayer"
        | "ToxicGrowthPlayer"
        | "ToxicGrowthRogueExileRanger2"
        | "ClusterTrapPlayer"
        | "PestilentVolleyPlayer" => key == "2",
        "ExplosiveSpearPlayer" | "ExplosiveSpearRogueExileHuntress2" => matches!(key, "2" | "3"),
        "ClusterGrenadePlayer" => matches!(key, "1" | "2"),
        "OilGrenadePlayer" | "OilGrenadeRogueExileMercenary1" | "ToxicGrenadePlayer" => key == "1",
        _ => true,
    }
}

fn long_fuse_modifier(
    effect_id: &str,
    quality: u32,
    stat: &str,
    total_value: f64,
    quality_value: f64,
) -> Modifier {
    let origin = if quality_value != 0.0 {
        let quality_label = format!("gem.{effect_id}.q{quality}");
        ModifierSource::new(SourceId::new(
            SourceKind::GemQuality,
            format!("{quality_label}.{stat}"),
        ))
        .with_parent(SourceId::new(
            SourceKind::SupportGem,
            format!("{effect_id}.{stat}"),
        ))
        .with_raw_text(format!(
            "{quality_label} {stat} (base {} + quality {quality_value} = {total_value})",
            total_value - quality_value,
        ))
    } else {
        ModifierSource::new(SourceId::new(
            SourceKind::SupportGem,
            format!("{effect_id}.{stat}"),
        ))
        .with_raw_text(format!("{effect_id} {stat} ({total_value})"))
    };
    Modifier::number("Damage", ModType::More, total_value).with_origin(origin)
}

/// A shared set can describe a support-granted active effect. Classify only
/// when stable set/effect identity, the explicit granted-skill type, and a
/// primary/additional set relation agree. This does not simulate its trigger.
fn secondary_support_stat_owner(
    data: &dyn BuffEnv,
    support_id: &str,
    set_index: Option<u32>,
) -> Option<String> {
    let support = data.effect(support_id)?;
    let set_id = data.selected_set_id(support_id, set_index)?;
    let secondary = data.effect(&set_id)?;
    let linked_set = support
        .stat_set
        .zip(secondary.stat_set)
        .is_some_and(|(left, right)| left == right)
        || support
            .additional_stat_set_ids
            .iter()
            .any(|id| id == &set_id);
    (support.is_support
        && !secondary.is_support
        && secondary.active_skill.is_some()
        && linked_set
        && secondary
            .skill_types
            .iter()
            .any(|kind| kind == "SkillGrantedBySupport"))
    .then(|| secondary.id.clone())
}

/// What the support that grants `active_skill_id` says about it.
///
/// A support gem can grant an active skill beside its support effect. That
/// support applies to the skills it is socketed with, not to the skill it
/// grants, yet some of its stats describe the granted skill: the Witchtoads of
/// Doedre's Undoing are what use Dark Consequences.
pub(super) fn granting_support_modifiers(
    group: &EnabledGroup<'_>,
    data: &dyn BuffEnv,
    active_skill_id: &str,
) -> Vec<Modifier> {
    let mut mods = Vec::new();
    for (index, gem) in group.gems.iter().enumerate() {
        let grants_it = gem.skill_id != active_skill_id
            && data.effect(&gem.skill_id).is_some_and(|e| e.is_support)
            && data
                .additional_effects(&gem.skill_id)
                .iter()
                .any(|id| id == active_skill_id);
        // Duplicate links describe the same event stream (e.g. Witchtoad spawns).
        if !grants_it
            || group.gems[..index]
                .iter()
                .any(|other| other.skill_id == gem.skill_id)
        {
            continue;
        }
        let stats = data
            .effect_stats(&gem.skill_id, gem.gem_level, 0, gem.stat_set_index)
            .base;
        for ds in &stats {
            let origin = ModifierSource::new(SourceId::new(
                SourceKind::SupportGem,
                format!("{}.{}", gem.skill_id, ds.stat),
            ))
            .with_raw_text(format!("{} {} ({})", gem.skill_id, ds.stat, ds.value));
            mods.extend(
                skill_stats::granted_skill_modifiers(&ds.stat, ds.value, &stats)
                    .into_iter()
                    .map(|modifier| modifier.with_origin(origin.clone())),
            );
        }
    }
    mods
}

/// Builds every enabled active skill's buff spec (aura defensive / player-side buff /
/// enemy-side debuff / curse), matching vendor's buffList assembly
/// (`CalcActiveSkill.lua:976-1046` → `CalcPerform.lua:1949-2316`).
///
/// `gem_level_bonuses` = the build's GemProperty Level bonuses (assembled once by the
/// caller via [`crate::skill_env::gem_property_bonuses`]); `ctx` carries the statmap
/// catalog + Compare-mode sink.
const ENDURING_LEGACY_SUPPORT_ID: &str = "SupportEnduringLegacyReservationPlayer";

enum EnduringLegacyAura {
    NotSupported,
    Inactive,
    Active(f64),
}

/// Evaluates whether `skill_id` is a Banner aura supported by Enduring Legacy's
/// support half (`SupportEnduringLegacyReservationPlayer`) in `group`.
/// Returns `Inactive` when the group is bound to an inactive weapon set and
/// Enduring Legacy does not reserve across weapon sets, matching
/// `spirit_reservation_modifiers`.
fn enduring_legacy_aura(
    group: &EnabledGroup<'_>,
    data: &dyn BuffEnv,
    gem_level_bonuses: &[GemPropertyBonus],
    skill_id: &str,
    use_alt_quality: bool,
) -> EnduringLegacyAura {
    let judgement = group_judgement(group, data, skill_id);
    let Some(sup) = judgement
        .compatible
        .iter()
        .find(|s| s.effect_id == ENDURING_LEGACY_SUPPORT_ID)
    else {
        return EnduringLegacyAura::NotSupported;
    };
    let host = &group.gems[sup.gem_index];
    let mut host_judgements = gem_judgements_for_gem(group, data, &host.skill_id, sup.gem_index);
    for other in group.gems {
        if other.skill_id == host.skill_id {
            continue;
        }
        for other_id in std::iter::once(other.skill_id.as_str()).chain(
            data.additional_effects(&other.skill_id)
                .iter()
                .map(String::as_str),
        ) {
            if data.effect(other_id).is_some_and(|e| !e.is_support) {
                let j = group_judgement(group, data, other_id);
                if j.compatible
                    .iter()
                    .any(|s| s.effect_id == ENDURING_LEGACY_SUPPORT_ID)
                {
                    host_judgements.push(j);
                }
            }
        }
    }
    let host_level = host.gem_level
        + host.global_levels(gem_level_bonuses, data)
        + support_granted_gem_levels(&host_judgements, group.gems, data);
    if !group.active_in_weapon_set {
        let host_es = data.effect_stats_with_quality(
            &host.skill_id,
            host_level,
            host.quality,
            host.stat_set_index,
            use_alt_quality,
        );
        if !host_es
            .all()
            .any(|s| s.stat == "display_skill_reserves_in_all_weapon_sets" && s.value != 0.0)
        {
            return EnduringLegacyAura::Inactive;
        }
    }
    let es = data.effect_stats_with_quality(
        ENDURING_LEGACY_SUPPORT_ID,
        host_level,
        host.quality,
        None,
        use_alt_quality,
    );
    let delta: f64 = es
        .merged()
        .into_iter()
        .filter(|s| s.stat == "enduring_legacy_aura_effect_+%_final")
        .map(|s| s.value)
        .sum();
    EnduringLegacyAura::Active((1.0 + delta / 100.0).max(0.0))
}

pub fn buff_skill_specs(
    ctx: &mut StatMapCtx<'_>,
    groups: &dyn SocketGroupView,
    data: &dyn BuffEnv,
    gem_level_bonuses: &[GemPropertyBonus],
    use_alt_quality: bool,
) -> Vec<BuffSpec> {
    use std::collections::HashSet;
    let mut specs = Vec::new();
    let mut seen: HashSet<(String, bool)> = HashSet::new();
    // GemlingQuality builds also apply each gem's altQualityStats
    // (CalcTools.lua:169-174 `includeAltQualityStats`).
    let effect_stats = |skill_id: &str, level: u32, quality: u32, set_index: Option<u32>| {
        data.effect_stats_with_quality(skill_id, level, quality, set_index, use_alt_quality)
    };
    let mut group_index = 0;
    groups.for_each_enabled_group(&mut |group| {
        let group_idx = group_index;
        group_index += 1;
        for (idx, gem) in group.gems.iter().enumerate() {
            let (level_gem_index, level_gem) = if data
                .effect(&gem.skill_id)
                .is_some_and(|effect| effect.is_support)
            {
                if data.additional_effects(&gem.skill_id).is_empty() {
                    continue;
                }
                let Some(host) = supported_gem_index(&group, data, idx) else {
                    continue;
                };
                (host, &group.gems[host])
            } else {
                (idx, gem)
            };
            // Primary granted effect + additional granted effects (the
            // overlay/gem_effects.json foreign key; vendor builds an independent
            // activeSkill for each gem's additionalGrantedEffectId1..N — e.g. a
            // banner's buff-side DefianceBannerPlayer (Aura) is in the additional slot,
            // while the primary slot is the reservation-side ReservationPlayer). Level/
            // quality follow the host gem instance. Each additional effect uses its
            // own primary stat set; a host's display index is not a child identity.
            let effect_ids: Vec<&str> = std::iter::once(gem.skill_id.as_str())
                .chain(
                    data.additional_effects(&gem.skill_id)
                        .iter()
                        .map(String::as_str),
                )
                .collect();
            for skill_id in effect_ids {
                let Some(effect) = data.effect(skill_id) else {
                    continue;
                };
                if effect.is_support {
                    continue;
                }
                let set_index = gem.stat_set_index_for_exact(skill_id);
                ctx.record_quality_issues(
                    skill_id,
                    gem.quality,
                    data.quality_applicability_issues(skill_id, gem.quality, use_alt_quality),
                );
                // The level the effect runs at: the gem's, with every
                // applicable "+N to Level of all <X> Skills" and the levels
                // the group's supports grant it ("+3 to level of Supported
                // Skills if no other Supports are modifying them").
                let level = level_gem.gem_level
                    + level_gem.global_levels(gem_level_bonuses, data)
                    + support_granted_gem_levels(
                        &gem_judgements_for_gem(&group, data, &level_gem.skill_id, level_gem_index),
                        group.gems,
                        data,
                    );
                let has_type = |t: &str| effect.skill_types.iter().any(|x| x == t);
                let is_aura = has_type("Aura");
                let is_mark = has_type("Mark");
                let is_curse = is_mark || has_type("AppliesCurse");
                // Keep the selected curse/mark snapshot across weapon contexts.
                // Castability is not its lifetime (Pounce's additional mark, for
                // example, still affects another weapon's attacks). Chaos DoT
                // markers apply their own source-availability checks below.
                let socket_index = (idx + 1) as u32;
                if !is_aura && !is_curse {
                    // Debuff branch + player-side Buff branch (see the orchestrator's
                    // doc for the vendor mapping; both payloads are empty for most skills).
                    let es_buff = effect_stats(skill_id, level, gem.quality, set_index);
                    let set_key = data.selected_set_key(skill_id, set_index);
                    // Active-skill debuffs (e.g. Oil Grenade / Oil Barrage / Frost Bomb)
                    // require the skill to be usable in the active weapon set, matching
                    // Chaos DoT markers and Flame Wall rather than persisting unconditionally
                    // from an inactive swap set.
                    let mut debuff_mods = if group.active_in_weapon_set {
                        debuff_stat_modifiers(ctx, &es_buff, skill_id, set_key.as_deref())
                    } else {
                        Vec::new()
                    };
                    let chaos_dot = chaos_dot::skill(&group, data, gem, skill_id, level);
                    let has_chaos_dot = chaos_dot.is_some();
                    debuff_mods.extend(chaos_dot);
                    let judgement = group_judgement(&group, data, skill_id);
                    let buff_skill = BuffSkill {
                        consumed_charge_benefit_double_chance: stat_on_skill_and_judged_supports(
                            &group,
                            data,
                            skill_id,
                            Some((level, gem.quality, gem.stat_set_index)),
                            use_alt_quality,
                            &judgement,
                            skill_stats::CONSUMED_CHARGE_BENEFIT_DOUBLE_CHANCE,
                        ),
                        cannot_consume_charges: judgement
                            .final_skill_types
                            .contains("CannotConsumeCharges"),
                        remnants_affect_allies_instead: has_type("GeneratesRemnants")
                            && stat_on_skill_and_judged_supports(
                                &group,
                                data,
                                skill_id,
                                Some((level, gem.quality, set_index)),
                                use_alt_quality,
                                &judgement,
                                skill_stats::REMNANTS_AFFECT_ALLIES_INSTEAD,
                            ) > 0.0,
                    };
                    let buff_mods = player_buff_stat_modifiers(
                        ctx,
                        &es_buff,
                        skill_id,
                        set_key.as_deref(),
                        buff_skill,
                    );
                    if debuff_mods.is_empty() && buff_mods.is_empty() {
                        continue;
                    }
                    let first_copy = seen.insert((skill_id.to_string(), false));
                    // Each Exposure keeps its own raw magnitude until the
                    // resistance pass compares the fully scaled sources.
                    debuff_mods.retain_mut(|modifier| {
                        if pobr_calc::calc::setup_env::is_exposure(modifier.name.as_str()) {
                            modifier
                                .tags
                                .push(pobr_calc::ModTag::ExposureSource(exposure_source(
                                    group_idx, idx, skill_id, 0,
                                )));
                            true
                        } else {
                            first_copy || has_chaos_dot
                        }
                    });
                    if !debuff_mods.is_empty() {
                        specs.push(BuffSpec {
                            name: buff_skill_name(data, skill_id),
                            kind: BuffKind::Debuff,
                            skill_id: skill_id.to_string(),
                            mods: debuff_mods,
                            magnitude: 1.0,
                            slot: group.slot.map(str::to_string),
                            socket_index,
                            is_mark: false,
                            ignore_curse_limit: false,
                            always_active_banner: false,
                            local_effect_inc: 0.0,
                            local_effect_more: 1.0,
                            skill_types: pobr_data::skill::SkillTypes::NONE,
                        });
                    }
                    if !buff_mods.is_empty() {
                        specs.push(BuffSpec {
                            name: buff_skill_name(data, skill_id),
                            kind: if has_type("Link")
                                && data.effect_has_implicit_stat(
                                    skill_id,
                                    "link_skills_can_target_minions",
                                ) {
                                BuffKind::Link
                            } else {
                                BuffKind::Buff
                            },
                            skill_id: skill_id.to_string(),
                            mods: buff_mods,
                            magnitude: 1.0,
                            slot: group.slot.map(str::to_string),
                            socket_index,
                            is_mark: false,
                            ignore_curse_limit: false,
                            always_active_banner: false,
                            local_effect_inc: [
                                skill_stats::OFFERING_BUFF_EFFECT,
                                skill_stats::DANSE_MACABRE_OFFERING_BUFF_EFFECT,
                                skill_stats::REMNANT_EFFECT,
                            ]
                            .into_iter()
                            // Mana Remnants grants its regeneration while active,
                            // independently of the effect of a collected Remnant.
                            .filter(|stat| {
                                *stat != skill_stats::REMNANT_EFFECT
                                    || skill_id != "ManaRemnantsPlayer"
                            })
                            .map(|stat| {
                                stat_on_skill_and_judged_supports(
                                    &group,
                                    data,
                                    skill_id,
                                    Some((level, gem.quality, gem.stat_set_index)),
                                    use_alt_quality,
                                    &judgement,
                                    stat,
                                )
                            })
                            .sum(),
                            local_effect_more: 1.0,
                            skill_types: effect.skill_type_bits(data.skill_type_table()),
                        });
                    }
                    continue;
                }
                let legacy_more = if is_aura {
                    match enduring_legacy_aura(
                        &group,
                        data,
                        gem_level_bonuses,
                        skill_id,
                        use_alt_quality,
                    ) {
                        EnduringLegacyAura::NotSupported => None,
                        EnduringLegacyAura::Inactive => continue,
                        EnduringLegacyAura::Active(more) => Some(more),
                    }
                } else {
                    None
                };
                // A curse is judged among its copies below; an aura is the
                // character's once per delivery mode (Enduring Legacy vs planted).
                if !is_curse && !seen.insert((skill_id.to_string(), legacy_more.is_some())) {
                    continue;
                }
                if is_aura {
                    // Aura defensive buff: the same stat→mod mapping and SkillGem
                    // attribution as aura_buff_modifiers (buff_pass scaling preserves
                    // origin, not dropped in trace).
                    // An aura gem gains levels like any other skill gem.
                    let es = effect_stats(skill_id, level, gem.quality, set_index);
                    // Quality adds to the stat the gem already has. The two
                    // are one value: as separate modifiers of one name the
                    // weaker would be dropped as a duplicate buff.
                    let mut totals: Vec<(&str, f64)> = Vec::new();
                    for ds in es.all() {
                        match totals.iter_mut().find(|(stat, _)| *stat == ds.stat) {
                            Some((_, value)) => *value += ds.value,
                            None => totals.push((ds.stat.as_str(), ds.value)),
                        }
                    }
                    let mut mods = Vec::new();
                    for (stat, value) in totals {
                        let start = mods.len();
                        for mapped in map_aura_buff_stat(stat) {
                            if value == 0.0 {
                                continue;
                            }
                            let origin = ModifierSource::new(SourceId::new(
                                SourceKind::SkillGem,
                                format!("aura.{}.{stat}", gem.skill_id),
                            ))
                            .with_raw_text(format!("aura {} {stat} ({value})", gem.skill_id));
                            mods.push(
                                Modifier::number(mapped.mod_name.as_str(), mapped.mod_type, value)
                                    .with_origin(origin),
                            );
                        }
                        mark_resistance_expansions(mods[start..].iter_mut());
                    }
                    // statmap buff domain's supplementary channel: the player-side
                    // allowlist's (Accuracy) GlobalEffect Buff/Aura payload (e.g. War
                    // Banner's `base_skill_buff_banner_accuracy_+%_to_apply` → Accuracy
                    // INC, with the Condition:BannerPlanted tag preserved as-is).
                    let set_key = data.selected_set_key(skill_id, set_index);
                    mods.extend(player_buff_stat_modifiers(
                        ctx,
                        &es,
                        skill_id,
                        set_key.as_deref(),
                        BuffSkill::default(),
                    ));
                    if legacy_more.is_some() {
                        for modifier in &mut mods {
                            modifier.tags.retain(|tag| {
                                !matches!(
                                    tag,
                                    pobr_calc::ModTag::Condition {
                                        var,
                                        negated: false,
                                        ..
                                    }
                                        if var == "BannerPlanted"
                                )
                            });
                        }
                    }
                    specs.push(BuffSpec {
                        name: buff_skill_name(data, skill_id),
                        kind: BuffKind::Aura,
                        skill_id: skill_id.to_string(),
                        mods,
                        magnitude: 1.0,
                        slot: group.slot.map(str::to_string),
                        socket_index,
                        is_mark: false,
                        ignore_curse_limit: false,
                        always_active_banner: legacy_more.is_some(),
                        local_effect_inc: 0.0,
                        local_effect_more: legacy_more.unwrap_or(1.0),
                        // vendor's per-skill skillCfg (buff_pass's multiplier zone
                        // matches domain-scoped mods — e.g. the SkillTypes(Banner) tag
                        // on "Banner Skills have N% increased Aura Magnitudes" — against
                        // this effect's own type bits).
                        skill_types: effect.skill_type_bits(data.skill_type_table()),
                    });
                } else {
                    // Curse effect mods: statset stats mapped through the statmap curse
                    // domain into enemy-side modifiers, applied by buff_pass's
                    // CurseEffect multiplier zone + Condition:Effective before entering
                    // the enemy db, at the effect's level.
                    let es = effect_stats(skill_id, level, gem.quality, set_index);
                    let set_key = data.selected_set_key(skill_id, set_index);
                    if is_mark {
                        let mods = super::buffs::mark_self_buff_modifiers(skill_id, &es);
                        if !mods.is_empty() {
                            specs.push(BuffSpec {
                                name: buff_skill_name(data, skill_id),
                                kind: BuffKind::CurseBuff,
                                skill_id: skill_id.to_string(),
                                mods,
                                magnitude: 1.0,
                                slot: group.slot.map(str::to_string),
                                socket_index,
                                is_mark: true,
                                ignore_curse_limit: false,
                                always_active_banner: false,
                                local_effect_inc: 0.0,
                                local_effect_more: 1.0,
                                skill_types: effect.skill_type_bits(data.skill_type_table()),
                            });
                        }
                    }
                    // Registration precondition: a skill with no enemy curse/mark
                    // payload (such as Repulsion) does not register as a curse,
                    // occupy a curse slot, or count toward `Multiplier:CurseOnEnemy`.
                    // All active curse/mark payloads are owned natively in
                    // `skill_stats::has_curse_payload`, with catalog lookup kept
                    // as fallback for synthetic test catalogs.
                    let merged_curse = es.merged();
                    if !merged_curse.iter().any(|ds| {
                        skill_stats::has_curse_payload(&ds.stat)
                            || ctx.catalog.is_some_and(|catalog| {
                                stat_map_engine::has_curse_payload(
                                    catalog,
                                    skill_id,
                                    set_key.as_deref(),
                                    &ds.stat,
                                )
                            })
                    }) {
                        continue;
                    }
                    let mut mods = curse_stat_modifiers(ctx, &es, skill_id, set_key.as_deref());
                    mods.extend(chaos_dot::curse(&group, data, skill_id, level));
                    // The skill-local CurseEffect segment (vendor's curse multiplier
                    // zone, reads skillModList): the curse gem's own quality segment +
                    // the **compatible** supports in the group's payload, pre-scaled
                    // via the statmap global segment `curse_local_effect`.
                    let (local_effect_inc, local_effect_more, skill_types) =
                        curse_local_effect_scale(
                            ctx,
                            &group,
                            data,
                            gem,
                            skill_id,
                            level,
                            use_alt_quality,
                        );
                    let spec = BuffSpec {
                        name: buff_skill_name(data, skill_id),
                        kind: BuffKind::Curse,
                        skill_id: skill_id.to_string(),
                        mods,
                        magnitude: 1.0,
                        slot: group.slot.map(str::to_string),
                        socket_index,
                        is_mark,
                        ignore_curse_limit: false,
                        always_active_banner: false,
                        local_effect_inc,
                        local_effect_more,
                        skill_types,
                    };
                    // "Debuffs of the same type do not stack, and only the copy
                    // with the strongest effect applies": of the groups that
                    // use the same curse with the same delivery kind (aura vs
                    // non-aura), keep the strongest; aura vs non-aura copies
                    // both proceed to curse priority resolution.
                    let is_aura = spec
                        .skill_types
                        .contains(pobr_data::skill::SkillTypes::AURA);
                    match specs.iter_mut().find(|other| {
                        other.kind == BuffKind::Curse
                            && other.skill_id == skill_id
                            && other
                                .skill_types
                                .contains(pobr_data::skill::SkillTypes::AURA)
                                == is_aura
                    }) {
                        Some(other) if curse_strength(&spec) > curse_strength(other) => {
                            *other = spec;
                        }
                        Some(_) => {}
                        None => specs.push(spec),
                    }
                }
            }
        }
    });
    specs
}

/// How strong a curse is before the factors every copy of it shares (the
/// character's curse effect, the enemy's): its modifiers' total size, scaled
/// by its own and its supports' effect.
fn curse_strength(spec: &BuffSpec) -> f64 {
    let size: f64 = spec
        .mods
        .iter()
        .filter_map(|m| m.value.as_number())
        .map(f64::abs)
        .sum();
    size * (1.0 + spec.local_effect_inc / 100.0) * spec.local_effect_more
}

/// The first enabled active skill that can inflict Withered. A support
/// applying only to the summoned actor counts only with `include_minions`.
pub fn skill_inflicting_withered(
    groups: &dyn SocketGroupView,
    data: &dyn BuffEnv,
    include_minions: bool,
) -> Option<String> {
    skill_with_stat(
        groups,
        data,
        skill_stats::inflicts_withered,
        include_minions,
    )
}

/// The first enabled active skill that inflicts Incision, on its own or
/// through a compatible support on it or its minion's attacks. Its stacks
/// help every skill cause Bleeding.
pub fn skill_inflicting_incision(
    groups: &dyn SocketGroupView,
    data: &dyn BuffEnv,
) -> Option<String> {
    skill_with_stat(groups, data, skill_stats::inflicts_incision, true)
}

/// The first enabled active skill of the build whose hits Crush their
/// target, by its own stats or by those of a support that applies to it
/// (Styrn's Ferocity, [`skill_stats::crushes_on_hit`]). A target is Crushed
/// for seconds, so the calculated skill then hits a Crushed enemy.
pub fn skill_crushing_on_hit(groups: &dyn SocketGroupView, data: &dyn BuffEnv) -> Option<String> {
    skill_with_stat(groups, data, skill_stats::crushes_on_hit, true)
}

/// The first enabled active skill of the build that has a non-zero stat
/// `wanted` accepts, its own or that of a support that applies to it or a
/// skill of one of its minions.
fn skill_with_stat(
    groups: &dyn SocketGroupView,
    data: &dyn BuffEnv,
    wanted: fn(&str) -> bool,
    include_minions: bool,
) -> Option<String> {
    let inflicts = |effect_id: &str, level: u32, quality: u32, set_index: Option<u32>| {
        data.effect_stats(effect_id, level, quality, set_index)
            .all()
            .any(|ds| ds.value != 0.0 && wanted(&ds.stat))
    };
    let mut found = None;
    groups.for_each_enabled_group(&mut |group| {
        if found.is_some() {
            return;
        }
        for (gem_idx, gem) in group.gems.iter().enumerate() {
            let effect_ids = std::iter::once(gem.skill_id.as_str()).chain(
                data.additional_effects(&gem.skill_id)
                    .iter()
                    .map(String::as_str),
            );
            for skill_id in effect_ids {
                if data.effect(skill_id).is_none_or(|effect| effect.is_support) {
                    continue;
                }
                let by_support = || {
                    skill_judgements_for_gem(&group, data, skill_id, gem_idx, include_minions)
                        .flat_map(|judgement| judgement.compatible)
                        .any(|sup| {
                            let host = &group.gems[sup.gem_index];
                            inflicts(
                                &sup.effect_id,
                                host.gem_level,
                                host.quality,
                                support_stat_set_index(&sup, group.gems),
                            )
                        })
                };
                if inflicts(skill_id, gem.gem_level, gem.quality, gem.stat_set_index)
                    || by_support()
                {
                    found = Some(skill_id.to_string());
                    return;
                }
            }
        }
    });
    found
}

/// The stat behind "N% increased Blind Effect" on a skill or a support gem
/// (Blind II's 20%): the effect of the Blinds that skill inflicts.
const BLIND_EFFECT: &str = "blind_effect_+%";

/// The build's strongest Blind, as `(skill, increased effect)`: the enabled
/// active skill whose own stats and those of the supports that apply to it
/// or one of its summoned minion's skills increase Blind effect the most
/// (`blind_effect_+%`). Blind
/// does not stack, so the enemy carries one skill's Blind, the strongest.
/// `None` when no skill has such a stat.
pub fn strongest_skill_blind(
    groups: &dyn SocketGroupView,
    data: &dyn BuffEnv,
) -> Option<(String, f64)> {
    let increase = |effect_id: &str, level: u32, quality: u32, set_index: Option<u32>| -> f64 {
        data.effect_stats(effect_id, level, quality, set_index)
            .all()
            .filter(|ds| ds.stat == BLIND_EFFECT)
            .map(|ds| ds.value)
            .sum()
    };
    let mut strongest: Option<(String, f64)> = None;
    groups.for_each_enabled_group(&mut |group| {
        for (gem_idx, gem) in group.gems.iter().enumerate() {
            let effect_ids = std::iter::once(gem.skill_id.as_str()).chain(
                data.additional_effects(&gem.skill_id)
                    .iter()
                    .map(String::as_str),
            );
            for skill_id in effect_ids {
                if data.effect(skill_id).is_none_or(|effect| effect.is_support) {
                    continue;
                }
                // Blind II supports attacks made by a summoned Wolf/Wild
                // Protector, not the non-damaging summoning action. Resolve
                // each minion skill separately: incompatible support payloads
                // on different attacks must not be summed into one Blind.
                for judgement in skill_judgements_for_gem(&group, data, skill_id, gem_idx, true) {
                    let by_supports: f64 = judgement
                        .compatible
                        .iter()
                        .map(|sup| {
                            let host = &group.gems[sup.gem_index];
                            increase(
                                &sup.effect_id,
                                host.gem_level,
                                host.quality,
                                support_stat_set_index(sup, group.gems),
                            )
                        })
                        .sum();
                    let total = increase(skill_id, gem.gem_level, gem.quality, gem.stat_set_index)
                        + by_supports;
                    if total != 0.0 && strongest.as_ref().is_none_or(|(_, best)| total > *best) {
                        strongest = Some((skill_id.to_string(), total));
                    }
                }
            }
        }
    });
    strongest
}

/// A curse skill's **skill-local** CurseEffect multiplier-zone segment (matching vendor
/// CalcPerform.lua:2423's `skillModList:Sum("INC", skillCfg, "CurseEffect")` + :2427's
/// `More(...)`): the curse gem's own effect stats (the quality segment carries
/// `curse_effect_+%`) + the effect stats of **compatible** supports in the group.
///
/// stat → (INC, MORE) conversion goes through statmap data
/// ([`stat_map_engine::curse_local_effect`]). Also returns the post-support
/// `SkillTypes` bitset for the curse gem. No catalog → `(0.0, 1.0, skill_types)`.
fn curse_local_effect_scale(
    ctx: &mut StatMapCtx<'_>,
    group: &EnabledGroup<'_>,
    data: &dyn BuffEnv,
    gem: &GemInput,
    skill_id: &str,
    curse_level: u32,
    use_alt_quality: bool,
) -> (f64, f64, pobr_data::skill::SkillTypes) {
    let judgement = group_judgement(group, data, skill_id);
    let skill_types =
        judgement
            .final_skill_types
            .iter()
            .fold(pobr_data::skill::SkillTypes::NONE, |acc, name| {
                match data.skill_type_table().from_name(name) {
                    Some(st) => acc | st,
                    None => {
                        debug_assert!(false, "unknown SkillType name: {name}");
                        acc
                    }
                }
            });
    let (mut inc, mut more) = (0.0, 1.0);
    let mut absorb = |effect_id: &str, level: u32, quality: u32, set_index: Option<u32>| {
        let es =
            data.effect_stats_with_quality(effect_id, level, quality, set_index, use_alt_quality);
        let set_key = data.selected_set_key(effect_id, set_index);
        for ds in es.merged() {
            if ds.value == 0.0 {
                continue;
            }
            let (di, dm) =
                skill_stats::curse_local_effect(&ds.stat, ds.value).unwrap_or_else(|| {
                    ctx.catalog
                        .map(|catalog| {
                            stat_map_engine::curse_local_effect(
                                catalog,
                                effect_id,
                                set_key.as_deref(),
                                &ds.stat,
                                ds.value,
                            )
                        })
                        .unwrap_or((0.0, 1.0))
                });
            inc += di;
            more *= dm;
        }
    };
    let set_index = gem.stat_set_index_for_exact(skill_id);
    absorb(skill_id, curse_level, gem.quality, set_index);
    for sup in &judgement.compatible {
        let host = &group.gems[sup.gem_index];
        absorb(
            &sup.effect_id,
            host.gem_level,
            host.quality,
            support_stat_set_index(sup, group.gems),
        );
    }
    (inc, more, skill_types)
}

/// The **player-side buff** granted by a support → [`BuffSpec`] (kind =
/// [`BuffKind::Buff`], applied by buff_pass's Buff branch, which applies the
/// BuffEffect multiplier zone before merging into the player db).
///
/// A support's buff is a buff of each skill it supports: it is named after
/// that skill, a Companion's or a Spectre's after the monster it chose too,
/// and buffs of one name keep the stronger of each modifier. So Loyalty on
/// seven Companions is seven buffs, and on one skill in two groups is one.
/// Applicability is data-driven: [`judge_group_supports`] is checked against
/// every enabled active skill in the group.
/// `use_alt_quality` includes the support effect's additional quality rows.
pub fn support_buff_specs(
    ctx: &mut StatMapCtx<'_>,
    groups: &dyn SocketGroupView,
    data: &dyn BuffEnv,
    use_alt_quality: bool,
) -> Vec<BuffSpec> {
    support_buff_specs_filtered(ctx, groups, data, use_alt_quality, |_, _| true)
}

/// Like [`support_buff_specs`], filtering candidate host active skills through
/// `host_usable` (e.g. skipping Bow-only skills such as Snipe when no Bow is
/// equipped in the active weapon set).
pub fn support_buff_specs_filtered(
    ctx: &mut StatMapCtx<'_>,
    groups: &dyn SocketGroupView,
    data: &dyn BuffEnv,
    use_alt_quality: bool,
    host_usable: impl Fn(&EnabledGroup<'_>, &str) -> bool,
) -> Vec<BuffSpec> {
    use std::collections::HashSet;
    let mut specs = Vec::new();
    let mut seen: HashSet<(String, String)> = HashSet::new();
    groups.for_each_enabled_group(&mut |group| {
        // The group's enabled active skills (known effect and non-support). Includes
        // additional granted effects (vendor builds an independent activeSkill for
        // each additionalGrantedEffectId1..N, and a support is judged against each
        // individually).
        let active_ids: Vec<&str> = group
            .gems
            .iter()
            .flat_map(|g| {
                std::iter::once(g.skill_id.as_str()).chain(
                    data.additional_effects(&g.skill_id)
                        .iter()
                        .map(String::as_str),
                )
            })
            .filter(|id| {
                data.effect(id).is_some_and(|e| !e.is_support)
                    && host_usable(&group, id)
                    && !super::minions::is_used_by_squire(&group, data, id)
            })
            .collect();
        if active_ids.is_empty() {
            return;
        }
        // A support is judged against each active skill in the group.
        let mut entries: Vec<(usize, String, String)> = Vec::new();
        for active_id in &active_ids {
            let buff_name = supported_skill_buff_name(data, group.gems, active_id);
            for sup in group_judgement(&group, data, active_id).compatible {
                entries.push((sup.gem_index, sup.effect_id, buff_name.clone()));
            }
        }
        entries.sort_unstable();
        entries.dedup();
        for (idx, effect_id, buff_name) in entries {
            let gem = &group.gems[idx];
            if !seen.insert((effect_id.clone(), buff_name.clone())) {
                continue;
            }
            let set_index = gem.stat_set_index_for_exact(&effect_id);
            ctx.record_quality_issues(
                &effect_id,
                gem.quality,
                data.quality_applicability_issues(&effect_id, gem.quality, use_alt_quality),
            );
            let es = data.effect_stats_with_quality(
                &effect_id,
                gem.gem_level,
                gem.quality,
                set_index,
                use_alt_quality,
            );
            let set_key = data.selected_set_key(&effect_id, set_index);
            let mods = player_buff_stat_modifiers_by_stat(
                ctx,
                &es,
                &effect_id,
                set_key.as_deref(),
                BuffSkill::default(),
            );
            // A payload that names its buff is that buff, whatever skill
            // the support is on.
            let mut buffs: Vec<(String, Vec<Modifier>)> = Vec::new();
            for (stat, modifier) in mods {
                let name = skill_stats::player_buff_effect_name(&stat)
                    .map(str::to_owned)
                    .or_else(|| {
                        ctx.catalog.and_then(|catalog| {
                            stat_map_engine::player_buff_effect_name(
                                catalog,
                                &effect_id,
                                set_key.as_deref(),
                                &stat,
                            )
                        })
                    })
                    .unwrap_or_else(|| buff_name.clone());
                match buffs.iter_mut().find(|(known, _)| *known == name) {
                    Some((_, list)) => list.push(modifier),
                    None => buffs.push((name, vec![modifier])),
                }
            }
            for (name, mods) in buffs {
                specs.push(BuffSpec {
                    name,
                    kind: BuffKind::Buff,
                    skill_id: effect_id.clone(),
                    mods,
                    magnitude: 1.0,
                    slot: group.slot.map(str::to_string),
                    socket_index: (idx + 1) as u32,
                    is_mark: false,
                    ignore_curse_limit: false,
                    always_active_banner: false,
                    local_effect_inc: 0.0,
                    local_effect_more: 1.0,
                    skill_types: pobr_data::skill::SkillTypes::NONE,
                });
            }
        }
    });
    specs
}

/// The name of the buff a support grants as a buff of `active_id`: the
/// skill's, and for a skill whose gem chose a monster (a Companion, a
/// Spectre), the monster's too.
fn supported_skill_buff_name(data: &dyn BuffEnv, gems: &[GemInput], active_id: &str) -> String {
    let name = buff_skill_name(data, active_id);
    match gems
        .iter()
        .find(|gem| gem.skill_id == active_id)
        .and_then(|gem| gem.minion.as_deref())
    {
        Some(minion) => format!("{name}: {minion}"),
        None => name,
    }
}

/// Builds every **enabled warcry active skill** into a [`WarcrySpec`], injected via
/// `session.add_warcry_skill` and consumed by `calc::warcry` (before perform's hand
/// pass), scaled by uptime (matching vendor CalcOffence.lua:3203-3256 +
/// CalcPerform.lua:2116-2142).
///
/// Spec assembly (all through existing data channels, zero per-skill hardcoding):
/// - **skill-local mods** = the skill's own statSet stats (including the quality
///   segment) mapped via statmap + the group's **compatible support** payload +
///   `WarcryCastTime BASE` (the effect's `cast_time`);
/// - **Fetch level** = gem level + any applicable `+N to Level of ...` +
///   support-granted levels;
/// - cooldown / storedUses = the granted_effect_levels row (`resolve_skill_level`).
///
/// The same effect appearing in multiple groups is deduplicated by id.
/// The lookup surface [`warcry_skill_specs`] needs (buff env + skill-level rows).
pub trait WarcryEnv: BuffEnv + SkillLevelLookup {}
impl<T: BuffEnv + SkillLevelLookup> WarcryEnv for T {}

pub fn warcry_skill_specs(
    ctx: &mut StatMapCtx<'_>,
    groups: &dyn SocketGroupView,
    data: &dyn WarcryEnv,
    gem_level_bonuses: &[GemPropertyBonus],
    use_alt_quality: bool,
) -> Vec<WarcrySpec> {
    use std::collections::HashSet;
    let mut specs = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    groups.for_each_enabled_group(&mut |group| {
        for gem in group.gems {
            let Some(effect) = data.effect(&gem.skill_id) else {
                continue;
            };
            if effect.is_support || !effect.skill_types.iter().any(|t| t == "Warcry") {
                continue;
            }
            // A Warcry socketed in Summon Squire is used by the Squire, not the player.
            if super::minions::is_used_by_squire(&group, data, &gem.skill_id) {
                continue;
            }
            if !seen.insert(gem.skill_id.clone()) {
                continue;
            }
            // Global +N gem levels (applyGemMods) + the same group's compatible
            // supports' granted levels (smith's Fire Mastery
            // `supported_fire_skill_gem_level_+` → Infernal Cry 21→22 level, gain
            // 51+q11=62, matching oracle exactly).
            let level = gem.gem_level
                + gem.global_levels(gem_level_bonuses, data)
                + support_granted_gem_levels(
                    &gem_judgements(&group, data, &gem.skill_id),
                    group.gems,
                    data,
                );
            let es = data.effect_stats_with_quality(
                &gem.skill_id,
                level,
                gem.quality,
                gem.stat_set_index,
                use_alt_quality,
            );
            ctx.record_quality_issues(
                &gem.skill_id,
                gem.quality,
                data.quality_applicability_issues(&gem.skill_id, gem.quality, use_alt_quality),
            );
            let set_key = data.selected_set_key(&gem.skill_id, gem.stat_set_index);
            let stats = es.merged();
            if pobr_calc::dbg_env!("POBR_DBG_WARCRY").is_some() {
                eprintln!(
                    "[POBR_DBG_WARCRY] specs {} level={level} q={} set_key={set_key:?} stats={:?}",
                    gem.skill_id,
                    gem.quality,
                    stats
                        .iter()
                        .map(|s| (s.stat.as_str(), s.value))
                        .collect::<Vec<_>>()
                );
            }
            let mut mods = crate::skill_env::mapped_effect_stat_modifiers(
                ctx,
                &es,
                SourceId::new(SourceKind::SkillGem, &gem.skill_id),
                &gem.skill_id,
                set_key.as_deref(),
                gem.quality,
            );
            mods.extend(support_modifiers_observed(
                ctx,
                &group,
                data,
                SupportHost {
                    skill_id: &gem.skill_id,
                    stat_set_index: gem.stat_set_index,
                    use_alt_quality,
                    equipped_weapon_classes: None,
                },
                None,
            ));
            if let Some(ms) = effect.cast_time {
                mods.push(
                    Modifier::number("WarcryCastTime", ModType::Base, f64::from(ms) / 1000.0)
                        .with_source("Base"),
                );
            }
            let (cooldown_base_s, stored_uses) =
                resolve_skill_level(data, &gem.skill_id, level, None)
                    .map(|r| {
                        (
                            r.cooldown_s.unwrap_or(0.0),
                            // Matching vendor's `skillData.storedUses or 0` (CalcOffence.lua:3236).
                            r.stored_uses.map_or_default(f64::from),
                        )
                    })
                    .unwrap_or((0.0, 0.0));
            // Warcry key name (matching vendor CalcPerform.lua:2124's gsub chain:
            // strips `" Cry"`/`"'s"`/spaces entirely): "Infernal Cry" → `Infernal`.
            let name = buff_skill_name(data, &gem.skill_id)
                .replace(" Cry", "")
                .replace("'s", "")
                .replace(' ', "");
            specs.push(WarcrySpec {
                name,
                skill_id: gem.skill_id.clone(),
                cooldown_base_s,
                stored_uses,
                skill_types: effect.skill_type_bits(data.skill_type_table()),
                mods,
            });
        }
    });
    specs
}

/// One application source and the compatible supports affecting its Exposure.
pub struct SkillExposure {
    pub source: String,
    /// A timed pulse from a previously used set can still be on the
    /// target. Only an explicit enemy state enables this amount.
    pub prior_pulse: Option<f64>,
    /// Elements that can use the configured magnitude. Direct debuffs supply
    /// their own magnitude through the buff pass.
    pub inflicts: [bool; 3],
    pub modifiers: Vec<Modifier>,
}

fn exposure_source(group: usize, gem: usize, skill: &str, judgement: usize) -> String {
    format!("{group}:{gem}:{skill}:{judgement}")
}

/// Potent Exposure's `exposure_effect_+%` belongs to the supported skill.
/// Keep each active effect (including each minion skill) as a separate source.
pub fn skill_exposures(
    ctx: &mut StatMapCtx<'_>,
    groups: &dyn SocketGroupView,
    data: &dyn BuffEnv,
    main: Option<(usize, &str)>,
) -> Vec<SkillExposure> {
    use std::collections::BTreeMap;

    let mut sources = Vec::new();
    let mut group_index = 0;
    groups.for_each_enabled_group(&mut |group| {
        let group_idx = group_index;
        group_index += 1;
        // A configured Exposure describes a debuff already on the target.
        // A prior hit in the other set can have inflicted it. The swap
        // skill's own direct payload (e.g. oil ground) stays inactive.
        let mut mapped_supports = BTreeMap::new();
        for (gem_idx, gem) in group.gems.iter().enumerate() {
            let effect_ids = std::iter::once(gem.skill_id.as_str()).chain(
                data.additional_effects(&gem.skill_id)
                    .iter()
                    .map(String::as_str),
            );
            for skill_id in effect_ids {
                if data.effect(skill_id).is_none_or(|effect| effect.is_support) {
                    continue;
                }
                let set_index = gem.stat_set_index_for_exact(skill_id);
                let stats = data.effect_stats(skill_id, gem.gem_level, gem.quality, set_index);
                let set_key = data.selected_set_key(skill_id, set_index);
                for (judgement_idx, judgement) in
                    skill_judgements_for_gem(&group, data, skill_id, gem_idx, true).enumerate()
                {
                    // Frost Bomb's pulse leaves an elemental debuff on the enemy.
                    // Unlike ground, that debuff can follow a weapon swap. Do not
                    // infer a pulse count or automatically apply an inactive skill.
                    let prior_pulse = (!group.active_in_weapon_set && judgement_idx == 0)
                        .then(|| {
                            stats
                                .all()
                                .find(|s| {
                                    s.stat == "active_skill_all_elemental_exposure_magnitude"
                                        && s.value > 0.0
                                })
                                .map(|s| s.value)
                        })
                        .flatten();
                    let direct = (group.active_in_weapon_set || prior_pulse.is_some())
                        && judgement_idx == 0
                        && crate::skill_env::stat_map::has_debuff_payload(
                            ctx.catalog,
                            &stats,
                            skill_id,
                            set_key.as_deref(),
                        );
                    let inflict_stats = judgement
                        .compatible
                        .iter()
                        .map(|sup| {
                            let gem = &group.gems[sup.gem_index];
                            let set_index = support_stat_set_index(sup, group.gems);
                            (
                                sup.effect_id.as_str(),
                                data.effect_stats(&sup.effect_id, gem.gem_level, 0, set_index),
                                data.selected_set_key(&sup.effect_id, set_index),
                            )
                        })
                        .collect::<Vec<_>>();
                    let has_inflict = |element| {
                        std::iter::once((skill_id, &stats, set_key.as_deref()))
                            .chain(
                                inflict_stats
                                    .iter()
                                    .map(|(id, stats, key)| (*id, stats, key.as_deref())),
                            )
                            .any(|(id, stats, key)| {
                                crate::skill_env::stat_map::has_exposure_inflict_stats(
                                    ctx.catalog,
                                    stats,
                                    id,
                                    key,
                                    element,
                                )
                            })
                    };
                    let inflicts =
                        pobr_calc::calc::setup_env::EXPOSURE_ELEMENTS.map(|(element, _)| {
                            (direct && prior_pulse.is_some()) || has_inflict(Some(element))
                        });
                    if !direct && !inflicts.contains(&true) {
                        continue;
                    }
                    // Secondary hosts still require a recognized mapping before
                    // sharing support payloads. Native trigger IDs can enable
                    // the configured base Exposure with an empty catalog.
                    let is_main = judgement_idx == 0 && main == Some((group_idx, skill_id));
                    let source = exposure_source(group_idx, gem_idx, skill_id, judgement_idx);
                    let modifiers = if direct || has_inflict(None) || is_main {
                        judgement
                            .compatible
                            .iter()
                            .flat_map(|sup| {
                                // The main skill support path already records the
                                // mapping. Reuse each link's observed result within
                                // the group when it supports several active skills.
                                let cache_key = (sup.gem_index, sup.effect_id.clone(), is_main);
                                mapped_supports
                                    .entry(cache_key)
                                    .or_insert_with(|| {
                                        let gem = &group.gems[sup.gem_index];
                                        let set_index = support_stat_set_index(sup, group.gems);
                                        let stats = data.effect_stats(
                                            &sup.effect_id,
                                            gem.gem_level,
                                            0,
                                            set_index,
                                        );
                                        let key = data.selected_set_key(&sup.effect_id, set_index);
                                        let mut silent = StatMapCtx::data(ctx.catalog);
                                        mapped_stat_modifiers(
                                            if is_main { &mut silent } else { ctx },
                                            &stats.base,
                                            SourceKind::SupportGem,
                                            &sup.effect_id,
                                            &sup.effect_id,
                                            key.as_deref(),
                                        )
                                        .into_iter()
                                        .filter(|m| {
                                            pobr_calc::calc::setup_env::is_exposure_effect(
                                                m.name.as_str(),
                                            )
                                        })
                                        .collect::<Vec<_>>()
                                    })
                                    .clone()
                            })
                            .map(|m| m.with_tag(pobr_calc::ModTag::ExposureSource(source.clone())))
                            .collect()
                    } else {
                        Vec::new()
                    };
                    sources.push(SkillExposure {
                        source,
                        prior_pulse,
                        inflicts,
                        modifiers,
                    });
                }
            }
        }
    });
    sources
}
