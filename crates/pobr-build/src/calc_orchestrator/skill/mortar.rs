//! Mortar Cannon placement uses its socketed grenade's final cooldown in 1.0.

use super::super::{
    BuildError, CalculationContext, SourceWriter, StageCtx, calculate_prepared_in_scope,
};
use super::resolve::group_active_effects;
use crate::SocketGroup;
use crate::support::judge_group_supports;
use pobr_calc::Modifier;
use pobr_data::modifier::ModType;
use pobr_data::source::{ModifierSource, SourceId, SourceKind};

pub(in crate::calc_orchestrator) fn inherit_grenade_cooldown(
    context: &mut CalculationContext,
    writer: &mut SourceWriter,
    ctx: &StageCtx<'_>,
    group: &SocketGroup,
) -> Result<(), BuildError> {
    let (build, data) = (ctx.scope.build, ctx.scope.data);
    let mut grenades = group_active_effects(data, group).filter(|effect| {
        group
            .gem_skills
            .get(effect.gem_index)
            .is_some_and(|gem| gem.enabled && gem.skill_id == effect.skill_id)
            && effect.skill_id != "MetaMortarCannonPlayer"
            && judge_group_supports(group, data, effect.skill_id, group.from_gem())
                .compatible
                .iter()
                .any(|support| support.effect_id == "SupportMortarCannonPlayer")
    });
    let (Some(grenade), None) = (grenades.next(), grenades.next()) else {
        context.support_limits.push("Mortar Cannon placement needs exactly one supported Grenade in its socket group to determine its cooldown".into());
        return Ok(());
    };
    if data
        .granted_effect_levels
        .get(grenade.skill_id)
        .is_none_or(Vec::is_empty)
    {
        context.support_limits.push(format!(
            "Mortar Cannon placement: missing level data for {}'s cooldown",
            grenade.skill_id
        ));
        return Ok(());
    }
    let index = build
        .socket_groups
        .iter()
        .position(|g| std::ptr::eq(g, group))
        .expect("resolved group belongs to the prepared build");
    let mut selected = build.clone();
    selected.main_socket_group = Some(index + 1);
    selected.socket_groups[index].main_active_skill = Some(grenade.active_skill_index);
    // Evaluate the linked skill in its own support/weapon scope. It cannot itself be a Mortar
    // Cannon; no trigger-source calculation is needed to obtain a cooldown.
    let mut scoped = context.trigger_source();
    let child =
        calculate_prepared_in_scope(ctx.scope.reselect(&selected), ctx.options, &mut scoped)?;
    context.compare_records.extend(scoped.compare_records);
    context
        .support_limits
        .extend(scoped.support_limits.into_iter().map(|limit| {
            format!(
                "Socketed Grenade ({}): {}",
                grenade.skill_id,
                limit.strip_prefix("TriggerSource:").unwrap_or(&limit)
            )
        }));
    let origin = ModifierSource::new(SourceId::new(
        SourceKind::SkillGem,
        format!("skill.{}.cooldown", grenade.skill_id),
    ))
    .with_raw_text("Mortar Cannon uses the cooldown of the socketed Grenade");
    writer.add_modifiers([Modifier::number(
        "SocketedGrenadeCooldown",
        ModType::Override,
        child.output().cooldown,
    )
    .with_origin(origin)]);
    Ok(())
}
