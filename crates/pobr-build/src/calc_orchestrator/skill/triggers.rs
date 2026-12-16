//! Build wiring for trigger recognition, source calculations and limitations.

use pobr_calc::Modifier;

use super::super::DataOrchestratorOptions;
use super::super::calculate_prepared_in_scope;
use super::super::context::CalculationContext;
use super::super::selection_memo::SelectionScope;
use crate::build::SocketGroup;
use crate::build_data::{BuildData, ResolvedSkillLevel};

/// The source skill's full sub-calculation statistics (contract 4's transport
/// surface): resolves `source_gem` to its `(group_index, gem_index)` and delegates to
/// the [`OrchestratorSubCalc`] channel (the same sub-calculation
/// `trigger_modifiers` runs for its source rate).
///
/// Guards: source = the triggered skill itself (a cycle) → `None`; a trigger-source
/// context → `None` (one level of depth); sub-calculation failure → `None`.
#[cfg(any(test, feature = "test-real-data"))]
pub(in crate::calc_orchestrator) fn trigger_source_stats(
    context: &mut CalculationContext,
    scope: SelectionScope<'_>,
    options: &DataOrchestratorOptions,
    group: &SocketGroup,
    source_gem: &crate::build::GemSkillRef,
    main_skill_id: &str,
) -> Option<pobr_calc::calc::TriggerSourceStats> {
    if source_gem.skill_id == main_skill_id || context.is_trigger_source {
        return None;
    }
    let group_index = scope
        .build
        .enabled_socket_groups()
        .position(|g| std::ptr::eq(g, group))?;
    let gem_index = group
        .gem_skills
        .iter()
        .position(|g| std::ptr::eq(g, source_gem))?;
    let mut sub = OrchestratorSubCalc {
        context,
        scope,
        options,
    };
    pobr_rules::skill_env::TriggerSubCalc::source_stats(&mut sub, group_index, gem_index)
}

/// Whether `main_skill_id` or another gem in `group` matches a `trigger_configs`
/// entry (the meta-shell `Triggered` backfill in `prepare.rs`; the same four-level
/// recognition `trigger_modifiers` runs).
pub(crate) fn recognize_trigger_config(
    data: &BuildData,
    group: &SocketGroup,
    main_skill_id: &str,
) -> bool {
    let gems = group.gem_inputs();
    let eg = group.enabled_group(&gems);
    pobr_rules::skill_env::recognize_trigger_config(data, &eg, main_skill_id).is_some()
}

/// Whether `main_skill_id` is socketed in and supported by an `Invocation` meta
/// gem in `group`.
pub(crate) fn is_invoked_by_meta(
    data: &BuildData,
    group: &SocketGroup,
    main_skill_id: &str,
) -> bool {
    let gems = group.gem_inputs();
    let eg = group.enabled_group(&gems);
    pobr_rules::skill_env::is_invoked_by_meta(data, &eg, main_skill_id)
}

/// The orchestrator's [`pobr_rules::skill_env::TriggerSubCalc`] implementation: clones
/// the prepared build, points `main_socket_group`/`main_active_skill` at the source gem,
/// and runs a one-level-deep calculation (trigger relations stripped inside
/// via `context.trigger_source()`).
struct OrchestratorSubCalc<'a> {
    context: &'a mut CalculationContext,
    scope: SelectionScope<'a>,
    options: &'a DataOrchestratorOptions,
}

impl pobr_rules::skill_env::TriggerSubCalc for OrchestratorSubCalc<'_> {
    fn source_stats(
        &mut self,
        group_index: usize,
        gem_index: usize,
    ) -> Option<pobr_calc::calc::TriggerSourceStats> {
        // The engine enumerates enabled groups; Build selection stores positions
        // in the complete list, including disabled groups.
        let (build, data) = (self.scope.build, self.scope.data);
        let (group_index, group) = build
            .socket_groups
            .iter()
            .enumerate()
            .filter(|(_, group)| group.enabled)
            .nth(group_index)?;
        // An enabled skill in the other set is not an event source for this
        // equipment context. Never calculate it with the current weapons.
        if !group.active_in_weapon_set(build.weapon_set) {
            return None;
        }
        let source_gem = group.gem_skills.get(gem_index)?;
        // Additional effects from preceding gems occupy ordinals too.
        let active_pos = super::resolve::group_active_effects(data, group)
            .find(|effect| effect.gem_index == gem_index && effect.skill_id == source_gem.skill_id)?
            .active_skill_index;

        let mut sub_build = build.clone();
        sub_build.main_socket_group = Some(group_index + 1);
        sub_build.socket_groups[group_index].main_active_skill = Some(active_pos);
        if let Some(snap) = &self.context.primary_snapshot {
            // Full DPS applies the snapshot to every eligible effect of
            // the primary group, including this source when read by a sibling.
            if snap.group_index == group_index {
                super::super::apply_primary_skill_snapshot(&mut sub_build, snap);
            } else {
                super::super::clear_primary_skill_snapshot_inputs(&mut sub_build);
            }
        } else if build.main_socket_group != Some(group_index + 1)
            || build.socket_groups[group_index].main_active_skill != Some(active_pos)
        {
            super::super::clear_primary_skill_snapshot_inputs(&mut sub_build);
        }

        if let Some(memo) = &self.context.trigger_memo
            && let Some((stats, support_limits)) = memo.borrow_mut().get(&sub_build)
        {
            self.context.support_limits.extend(support_limits);
            return Some(stats);
        }
        let mut child = self.context.trigger_source();
        let result =
            calculate_prepared_in_scope(self.scope.reselect(&sub_build), self.options, &mut child);
        self.context.compare_records.extend(child.compare_records);
        let session = result.ok()?;
        // These limits describe the calculated trigger source, not the main host's
        // damage payload. The child already assigned explicit TriggerSource scope.
        let memo_limits = self
            .context
            .trigger_memo
            .is_some()
            .then(|| child.support_limits.clone());
        self.context
            .support_limits
            .append(&mut child.support_limits);
        let out = session.output();
        let action_rate = if out.effective_action_rate > 0.0 {
            out.effective_action_rate
        } else {
            out.action_rate
        };
        if action_rate <= 0.0 {
            return None;
        }
        let stats = pobr_calc::calc::TriggerSourceStats {
            action_rate,
            hit_chance: out.hit_chance,
            crit_chance: out.crit_chance,
            crit_hit_damage: out.crit_hit_avg,
            ailments: session.energy_source_ailments(),
            hit_rate: out.action_rate,
            use_rate: session.own_skill_use_rate(),
        };
        if let Some(memo) = &self.context.trigger_memo {
            memo.borrow_mut()
                .insert(sub_build, stats, memo_limits.unwrap_or_default());
        }
        Some(stats)
    }
}

/// Delegates recognition and modifiers to [`pobr_rules::skill_env::trigger_modifiers`].
/// Sources run through [`OrchestratorSubCalc`]; unmodelled mechanics join the
/// session's existing limitation channel. `energy_triggers` selects the game or
/// reference basis for both rates and limitations.
pub(in crate::calc_orchestrator) fn trigger_modifiers(
    context: &mut CalculationContext,
    scope: SelectionScope<'_>,
    options: &DataOrchestratorOptions,
    config: &crate::build_config::BuildConfig,
    main_skill: &ResolvedSkillLevel,
    group: &SocketGroup,
    main_skill_id: &str,
) -> Vec<Modifier> {
    let (build, data) = (scope.build, scope.data);
    // `None` (a detached/test group not in the build's socket_groups) = the
    // sub-calculation channel is unavailable; cooldown/flag mods still inject, the
    // source rate falls back to base `1/use_time` semantics.
    let group_index = scope
        .build
        .enabled_socket_groups()
        .position(|g| std::ptr::eq(g, group));
    let gems = group.gem_inputs();
    let eg = scope.group(group, &gems);
    let bonuses = scope.gem_property_bonuses();
    let build_cfg = build.config.to_calc_config();
    let is_trigger_source = context.is_trigger_source;
    let mut limits = Vec::new();
    let mut sub = OrchestratorSubCalc {
        context,
        scope,
        options,
    };
    let mut ctx = pobr_rules::skill_env::TriggerCtx {
        groups: &scope,
        equipment: build,
        sub_calc: &mut sub,
        condition: &|name| build_cfg.condition(name),
        is_trigger_source,
        class_name: &build.character.class_name,
        energy_triggers: options.energy_triggers,
        require_trigger_events: options.require_trigger_events,
        event_input: &|key| {
            config
                .multipliers
                .get(key)
                .copied()
                .filter(|v| v.is_finite() && *v >= 0.0)
        },
        limits: &mut limits,
    };
    let mods = pobr_rules::skill_env::trigger_modifiers(
        &mut ctx,
        data,
        bonuses,
        main_skill,
        &eg,
        group_index,
        main_skill_id,
    );
    context.support_limits.extend(limits);
    mods
}

// End of trigger section

#[cfg(test)]
mod support_judgement_tests {
    //! T3.5 unit tests for group-level support judgement + the addSkillTypes fixed
    //! point (matching PoB2 `Modules/CalcActiveSkill.lua:179-210`).

    use super::super::super::BuildData;
    use super::super::super::test_context;
    use super::super::mods::support_modifiers;
    use crate::build::SocketGroup;
    use crate::support::judge_group_supports;
    use pobr_rules::skill_env::GroupSupportJudgement;
    use std::collections::HashMap;

    /// Constructs a minimal GrantedEffectDef (judgement-relevant fields configurable, rest default).
    fn effect(
        id: &str,
        is_support: bool,
        skill_types: &[&str],
        require: &[&str],
        add: &[&str],
        exclude: &[&str],
        cannot_be_supported: bool,
    ) -> pobr_data::catalog::GrantedEffectDef {
        let v = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        pobr_data::catalog::GrantedEffectDef {
            id: id.into(),
            is_support,
            active_skill: (!is_support).then(|| id.to_string()),
            displayed_name: None,
            cast_time: Some(1000),
            require_skill_types: v(require),
            add_skill_types: v(add),
            exclude_skill_types: v(exclude),
            cannot_be_supported,
            support_gems_only: false,
            stat_set: None,
            additional_stat_set_ids: vec![],
            cost_types: vec![],
            minion_list: vec![],
            add_minion_list: vec![],
            minion_uses: vec![],
            minion_has_item_set: false,
            ignore_minion_types: false,
            weapon_restrictions: vec![],
            support_weapon_restrictions: vec![],
            skill_types: v(skill_types),
        }
    }

    /// Data + assembly: one active plus several supports in a given order.
    fn judge(
        effects: &[pobr_data::catalog::GrantedEffectDef],
        gem_order: &[&str],
    ) -> GroupSupportJudgement {
        let mut granted_effects = HashMap::new();
        for e in effects {
            granted_effects.insert(e.id.clone(), e.clone());
        }
        let data = BuildData {
            granted_effects,
            ..BuildData::empty()
        };
        let mut group = SocketGroup::new();
        for id in gem_order {
            group = group.with_gem_skill(*id, 20);
        }
        judge_group_supports(&group, &data, "MainSpell", group.from_gem())
    }

    /// Converts the compatible list back to effect ids (for assertion readability).
    fn compatible_ids(j: &GroupSupportJudgement, _gem_order: &[&str]) -> Vec<String> {
        j.compatible.iter().map(|c| c.effect_id.clone()).collect()
    }

    /// The fixed point is independent of slot order (CalcActiveSkill.lua:193-208): "A
    /// adds Triggered, B requires Triggered" produces the same judgement result under
    /// both AB and BA slot orders (B is accepted either way).
    #[test]
    fn fixed_point_is_slot_order_independent() {
        let effects = vec![
            effect(
                "MainSpell",
                false,
                &["Spell", "Damage"],
                &[],
                &[],
                &[],
                false,
            ),
            effect("SupAdd", true, &[], &[], &["Triggered"], &[], false),
            effect("SupNeed", true, &[], &["Triggered"], &[], &[], false),
        ];
        let ab = judge(&effects, &["MainSpell", "SupAdd", "SupNeed"]);
        let ba = judge(&effects, &["MainSpell", "SupNeed", "SupAdd"]);

        assert_eq!(
            compatible_ids(&ab, &["MainSpell", "SupAdd", "SupNeed"])
                .iter()
                .collect::<std::collections::BTreeSet<_>>(),
            compatible_ids(&ba, &["MainSpell", "SupNeed", "SupAdd"])
                .iter()
                .collect::<std::collections::BTreeSet<_>>(),
            "AB and BA socket order should produce the same compatibility list"
        );
        assert_eq!(ab.final_skill_types, ba.final_skill_types);
        assert_eq!(ab.compatible.len(), 2, "both supports should be compatible");
        assert!(ab.final_skill_types.contains("Triggered"));
    }

    /// An incompatible support is rejected, and its addSkillTypes are **not merged**
    /// into the set (CalcActiveSkill.lua:182-191 only merges compatible ones).
    #[test]
    fn rejected_support_does_not_merge_add_types() {
        let effects = vec![
            effect(
                "MainSpell",
                false,
                &["Spell", "Damage"],
                &[],
                &[],
                &[],
                false,
            ),
            effect("SupMelee", true, &[], &["Melee"], &["Area"], &[], false),
        ];
        let j = judge(&effects, &["MainSpell", "SupMelee"]);
        assert!(
            j.compatible.is_empty(),
            "require Melee should reject a spell"
        );
        assert!(
            !j.final_skill_types.contains("Area"),
            "a rejected support's addSkillTypes must not be merged in"
        );
    }

    /// Active effect cannotBeSupported → every support is rejected (the first stage of the four-stage judgement, `CalcTools.lua:86-88`).
    #[test]
    fn cannot_be_supported_rejects_everything() {
        let effects = vec![
            effect("MainSpell", false, &["Spell"], &[], &[], &[], true),
            effect("SupAny", true, &[], &[], &[], &[], false),
        ];
        let j = judge(&effects, &["MainSpell", "SupAny"]);
        assert!(j.compatible.is_empty());
    }

    /// pass2's final re-judgement (CalcActiveSkill.lua:210-214): a support pass1
    /// accepted ends up rejected if it's hit by an exclude from a type merged in later;
    /// already-merged add types are kept (matching PoB2's no-rollback behavior). Both
    /// slot orders produce the same result.
    #[test]
    fn pass2_rejudges_against_final_type_set() {
        let effects = vec![
            effect("MainSpell", false, &["Spell"], &[], &[], &[], false),
            effect("SupExcl", true, &[], &[], &[], &["Minion"], false),
            effect("SupAddMinion", true, &[], &[], &["Minion"], &[], false),
        ];
        for order in [
            ["MainSpell", "SupExcl", "SupAddMinion"],
            ["MainSpell", "SupAddMinion", "SupExcl"],
        ] {
            let j = judge(&effects, &order);
            assert_eq!(
                compatible_ids(&j, &order),
                vec!["SupAddMinion"],
                "a support hit by exclude from the final type set should be rejected (order {order:?})"
            );
            assert!(
                j.final_skill_types.contains("Minion"),
                "already-merged types don't roll back"
            );
        }
    }

    /// An all-empty-gated support (no require/exclude) is always compatible (empty require = accept).
    #[test]
    fn empty_gating_always_compatible() {
        let effects = vec![
            effect("MainSpell", false, &["Spell"], &[], &[], &[], false),
            effect("SupPlain", true, &[], &[], &[], &[], false),
        ];
        let j = judge(&effects, &["MainSpell", "SupPlain"]);
        assert_eq!(j.compatible.len(), 1);
    }

    /// T3.6 injection side: a rejected support's stats **produce no modifier at all**
    /// (none of its numeric values apply). Compatibility is judged by
    /// judge_group_supports; this uses empty stat data, only verifying the list-filter
    /// path doesn't panic and produces nothing (see tests/support_gating.rs for the
    /// end-to-end assertion of numeric injection).
    #[test]
    fn support_modifiers_skips_rejected_supports() {
        let effects = vec![
            effect("MainSpell", false, &["Spell"], &[], &[], &[], false),
            effect("SupMelee", true, &[], &["Melee"], &[], &[], false),
        ];
        let mut granted_effects = HashMap::new();
        for e in &effects {
            granted_effects.insert(e.id.clone(), e.clone());
        }
        let data = BuildData {
            granted_effects,
            ..BuildData::empty()
        };
        let group = SocketGroup::new()
            .with_gem_skill("MainSpell", 20)
            .with_gem_skill("SupMelee", 20);
        let mods = support_modifiers(
            &mut test_context(&data),
            &group,
            &data,
            "MainSpell",
            None,
            false,
            None,
        );
        assert!(
            mods.is_empty(),
            "a rejected support must not inject any modifier"
        );
    }
}

#[cfg(test)]
mod trigger_memo_tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use super::super::super::SelectionMemo;
    use super::{CalculationContext, DataOrchestratorOptions, trigger_source_stats};
    use crate::build::{Build, SocketGroup};
    use crate::build_data::BuildData;
    use crate::calc_cache::TriggerMemo;

    #[test]
    fn ready_stance_snapshot_does_not_change_trigger_source_damage() {
        let data = BuildData::load(&pobr_gamedata::GameData::new(
            pobr_gamedata::current_data_dir(),
        ))
        .unwrap();
        let mut build = crate::parse_build(
            r#"<PathOfBuilding2>
<Build level="80" className="Duelist" mainSocketGroup="1"/>
<Skills><Skill mainActiveSkill="1" enabled="true"><Gem skillId="EarthrendPlayer" level="20" enabled="true"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: NORMAL
Shortsword
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet></Items>
<Tree activeSpec="1"><Spec nodes="23227,39564" treeVersion="1_0"/></Tree>
</PathOfBuilding2>"#,
        )
        .unwrap();
        let options = DataOrchestratorOptions::default();
        let source_damage = |build: &Build| {
            let group = &build.socket_groups[0];
            trigger_source_stats(
                &mut CalculationContext::new(&data, &options),
                SelectionMemo::new(&data).scoped_to(build),
                &options,
                group,
                &group.gem_skills[0],
                "CometPlayer",
            )
            .unwrap()
            .crit_hit_damage
        };
        let off = source_damage(&build);
        assert!(off > 0.0);
        build
            .config
            .conditions
            .insert("UsedFromReadyStance".into(), true);
        let main = crate::calculate_with_data_session(&build, &data, &options).unwrap();
        assert!(main.output().crit_hit_avg > off);
        assert_eq!(source_damage(&build), off);

        build
            .config
            .conditions
            .insert("UsedReadyStanceSkillRecently".into(), true);
        assert!(source_damage(&build) > off);
    }

    #[test]
    fn trigger_memo_hit_replays_support_limits() {
        let data = BuildData::empty();
        let options = DataOrchestratorOptions::default();
        let build = Build::new()
            .add_socket_group(
                SocketGroup::new()
                    .with_gem_skill("SourceSkill", 10)
                    .with_gem_skill("TriggeredSkill", 10)
                    .with_main_active_skill(2),
            )
            .with_main_socket_group(1);

        let mut expected_sub = build.clone();
        expected_sub.main_socket_group = Some(1);
        expected_sub.socket_groups[0].main_active_skill = Some(1);
        let cached_stats = pobr_calc::calc::TriggerSourceStats {
            action_rate: 2.5,
            hit_chance: 1.0,
            crit_chance: 0.5,
            ..Default::default()
        };
        let memo = Rc::new(RefCell::new(TriggerMemo::new(4)));
        memo.borrow_mut().insert(
            expected_sub,
            cached_stats,
            vec!["TriggerSource: cached support limit".into()],
        );

        let mut context = CalculationContext::new(&data, &options);
        context.trigger_memo = Some(Rc::clone(&memo));
        let stats = trigger_source_stats(
            &mut context,
            SelectionMemo::new(&data).scoped_to(&build),
            &options,
            &build.socket_groups[0],
            &build.socket_groups[0].gem_skills[0],
            "TriggeredSkill",
        );
        assert_eq!(stats, Some(cached_stats));
        assert_eq!(
            context.support_limits,
            vec!["TriggerSource: cached support limit".to_string()]
        );
        assert_eq!(memo.borrow().hits, 1);
    }
}
