//! Shared support-group fixed point for calculation and candidate validation.

use std::collections::HashSet;

use crate::{Build, BuildData, SocketGroup};
use pobr_rules::skill_env::{CompatibleSupport, GroupSupportJudgement, SupportCandidate};

fn effective_active_weapon_restrictions<'a>(
    group: &SocketGroup,
    data: &'a BuildData,
    active_skill_id: &str,
) -> &'a [String] {
    if let Some(active) = data.granted_effects.get(active_skill_id)
        && !active.weapon_restrictions.is_empty()
    {
        return active.weapon_restrictions.as_slice();
    }
    group
        .gem_skills
        .iter()
        .filter(|gem| gem.enabled && gem.skill_id != active_skill_id)
        .find_map(|gem| {
            let host = data.granted_effects.get(&gem.skill_id)?;
            (!host.is_support
                && !host.weapon_restrictions.is_empty()
                && data.gem_effects.get(&gem.skill_id).is_some_and(|l| {
                    l.additional_granted_effect_ids
                        .iter()
                        .any(|id| id == active_skill_id)
                }))
            .then_some(host.weapon_restrictions.as_slice())
        })
        .unwrap_or(&[])
}

/// Equipment classes with ordinary grip. The calculation resolves Giant's
/// Blood from character sources before including a conditional off hand.
pub fn equipped_weapon_classes(build: &Build, data: &BuildData) -> Vec<String> {
    weapon_classes_with_grip(build, data, false)
}

pub(crate) fn weapon_classes_with_grip(
    build: &Build,
    data: &BuildData,
    giants_blood: bool,
) -> Vec<String> {
    use pobr_data::item::EquipmentSlot::{Weapon1, Weapon2};
    let mut classes = Vec::new();
    let main_class = build
        .items
        .get(&Weapon1)
        .and_then(|item| data.base_item(&item.base.to_string()))
        .map_or("Unarmed", |base| base.item_class.as_str());
    classes.push(main_class.to_owned());
    if let Some(off) = build.items.get(&Weapon2)
        && let Some(base2) = data.base_item(&off.base.to_string())
        && (pobr_rules::skill_env::can_dual_wield(build, data, giants_blood)
            || pobr_data::item::is_shield_item_class(&base2.item_class)
            || (main_class == "Bow"
                && base2.item_class == "Wand"
                && crate::calc_orchestrator::arcane_archery_unlocked(build, data)))
        && !classes.iter().any(|c| c == &base2.item_class)
    {
        classes.push(base2.item_class.clone());
    }
    classes
}

/// Runs **support-applicability judgement + the addSkillTypes fixed point** on a socket
/// group without runtime equipped-weapon context (candidate discovery).
pub fn judge_group_supports(
    group: &SocketGroup,
    data: &BuildData,
    active_skill_id: &str,
    from_gem: bool,
) -> GroupSupportJudgement {
    judge_group_supports_with_weapons(group, data, active_skill_id, from_gem, None)
}

/// Runs **support-applicability judgement + the addSkillTypes fixed point** on a socket
/// group, optionally validating weapon-restricted supports against the resolved set's
/// equipped weapon item classes.
pub fn judge_group_supports_with_weapons(
    group: &SocketGroup,
    data: &BuildData,
    active_skill_id: &str,
    from_gem: bool,
    equipped_weapon_classes: Option<&[String]>,
) -> GroupSupportJudgement {
    let active_effect = data.granted_effects.get(active_skill_id);
    let active_skill_types: HashSet<String> = active_effect
        .map(|e| e.skill_types.iter().cloned().collect())
        .unwrap_or_default();
    let cannot_be_supported = active_effect.is_some_and(|e| e.cannot_be_supported);

    // In-group support candidates (slot order preserved): among each gem's primary
    // granted effect + additional granted effects (the `gem_effects` foreign key),
    // whichever are `is_support` — vendor routes each effect in grantedEffectList by its
    // support flag, and a meta gem's (Blasphemy) support half lives in the additional
    // slot (SupportBlasphemyPlayer, carrying skill-local segments like `CurseEffect MORE`).
    // Active / unknown effects don't participate in the judgement.
    let candidates: Vec<SupportCandidate<'_>> = group
        .gem_skills
        .iter()
        .enumerate()
        .filter(|(_, gem)| gem.enabled)
        .flat_map(|(i, g)| {
            let from_active_gem = data
                .granted_effects
                .get(&g.skill_id)
                .is_some_and(|e| !e.is_support);
            std::iter::once(g.skill_id.as_str())
                .chain(
                    data.gem_effects
                        .get(&g.skill_id)
                        .into_iter()
                        .flat_map(|l| l.additional_granted_effect_ids.iter().map(String::as_str)),
                )
                .filter_map(move |id| {
                    data.granted_effects
                        .get(id)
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

    let active_weapon_restrictions =
        effective_active_weapon_restrictions(group, data, active_skill_id);
    pobr_rules::skill_env::judge_group_supports_with_weapons(
        &active_skill_types,
        cannot_be_supported,
        from_gem,
        active_weapon_restrictions,
        equipped_weapon_classes,
        &candidates,
    )
}

/// This support effect's statSet selection: the gem instance's `statSetIndex` is
/// only meaningful for the **primary effect**; an additionally-granted support half
/// uses the default set (vendor's additional effects share the gemInstance but the
/// set selection doesn't carry across effects).
pub fn support_stat_set_index(sup: &CompatibleSupport, group: &SocketGroup) -> Option<u32> {
    let gem = &group.gem_skills[sup.gem_index];
    gem.stat_set_index_for_exact(&sup.effect_id)
}

/// Tests each explicit support against all active skills (and their summoned
/// minions' skills) in the group. A support must be accepted by at least one
/// target skill. Search budgets, family conflicts, lineage copy limits and
/// level requirements belong to the caller.
/// Unknown effects are rejected rather than guessed compatible.
pub fn support_group_compatible(group: &SocketGroup, data: &BuildData) -> bool {
    if group
        .gem_skills
        .iter()
        .any(|gem| gem.enabled && !data.granted_effects.contains_key(&gem.skill_id))
    {
        return false;
    }
    let gems: Vec<_> = group
        .gem_inputs()
        .into_iter()
        .zip(&group.gem_skills)
        .filter_map(|(gem, slot)| slot.enabled.then_some(gem))
        .collect();
    if !gems
        .iter()
        .any(|gem| !data.granted_effects[&gem.skill_id].is_support)
    {
        return false;
    }
    let enabled = group.enabled_group(&gems);
    let accepted: HashSet<_> = pobr_rules::skill_env::support_targets(&enabled, data)
        .flat_map(|effect| {
            pobr_rules::skill_env::skill_judgements_for_gem(
                &enabled,
                data,
                effect.skill_id,
                effect.gem_index,
                true,
            )
        })
        .flat_map(|judgement| judgement.compatible)
        .map(|support| support.gem_index)
        .collect();
    gems.iter().enumerate().all(|(index, gem)| {
        !data.granted_effects[&gem.skill_id].is_support || accepted.contains(&index)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn data() -> BuildData {
        let mut data = BuildData::empty();
        for value in [
            json!({"id":"Spell", "is_support":false, "skill_types":["Spell"]}),
            json!({"id":"Attack", "is_support":false, "skill_types":["Attack"]}),
            json!({"id":"Enabler", "is_support":true, "require_skill_types":["Spell"], "add_skill_types":["Minion"]}),
            json!({"id":"NeedsMinion", "is_support":true, "require_skill_types":["Minion"]}),
            json!({"id":"NoMinion", "is_support":true, "exclude_skill_types":["Minion"]}),
            json!({"id":"GemOnly", "is_support":true, "support_gems_only":true}),
            json!({"id":"AttackOnly", "is_support":true, "require_skill_types":["Attack"]}),
        ] {
            let effect: pobr_data::catalog::GrantedEffectDef =
                serde_json::from_value(value).unwrap();
            data.granted_effects.insert(effect.id.clone(), effect);
        }
        data
    }

    #[test]
    fn group_gate_uses_fixed_point_and_final_exclusions() {
        let data = data();
        for supports in [["NeedsMinion", "Enabler"], ["Enabler", "NeedsMinion"]] {
            let group = SocketGroup::new()
                .with_gem_skill("Spell", 1)
                .with_gem_skill(supports[0], 1)
                .with_gem_skill(supports[1], 1);
            assert!(support_group_compatible(&group, &data));
            let rejected = group.with_gem_skill("NoMinion", 1);
            assert!(!support_group_compatible(&rejected, &data));
        }
        assert!(!support_group_compatible(
            &SocketGroup::new()
                .with_gem_skill("Spell", 1)
                .with_gem_skill("NeedsMinion", 1),
            &data
        ));
    }

    #[test]
    fn item_provenance_reaches_calculation_and_group_gate() {
        let data = data();
        let mut group = SocketGroup::new()
            .with_gem_skill("Spell", 1)
            .with_gem_skill("GemOnly", 1);
        assert!(support_group_compatible(&group, &data));
        assert_eq!(
            judge_group_supports(&group, &data, "Spell", true)
                .compatible
                .len(),
            1
        );
        group.source = Some("Item:weapon1".into());
        assert!(!group.from_gem());
        assert!(!support_group_compatible(&group, &data));
        assert!(
            judge_group_supports(&group, &data, "Spell", group.from_gem())
                .compatible
                .is_empty()
        );
    }

    #[test]
    fn supports_may_target_different_active_skills_but_unknowns_never_pass() {
        let data = data();
        let spell = SocketGroup::new()
            .with_gem_skill("Spell", 1)
            .with_gem_skill("AttackOnly", 1);
        assert!(!support_group_compatible(&spell, &data));
        assert!(support_group_compatible(
            &spell.with_gem_skill("Attack", 1),
            &data
        ));
        assert!(!support_group_compatible(&SocketGroup::new(), &data));
        assert!(!support_group_compatible(
            &SocketGroup::new()
                .with_gem_skill("Spell", 1)
                .with_gem_skill("Unknown", 1),
            &data
        ));
    }

    #[test]
    fn minion_sub_skills_expand_compatibility_while_preserving_minion_restrictions() {
        let mut data = data();
        for value in [
            json!({"id":"Summon", "is_support":false, "skill_types":["CreatesMinion", "Minion"], "minion_list":["Archer"]}),
            json!({"id":"SummonBeast", "is_support":false, "active_skill":"summon_beast", "skill_types":["CreatesMinion", "Minion"]}),
            json!({"id":"MinionShot", "is_support":false, "skill_types":["Attack", "Projectile"]}),
            json!({"id":"BeastMaul", "is_support":false, "skill_types":["Attack", "Melee"]}),
            json!({"id":"MinionOnly", "is_support":true, "require_skill_types":["Minion"]}),
            json!({"id":"IgnoreMinion", "is_support":true, "require_skill_types":["Attack"], "ignore_minion_types":true}),
            json!({"id":"ExcludeMinion", "is_support":true, "require_skill_types":["Attack"], "exclude_skill_types":["Minion"]}),
            json!({"id":"GemOnlyAttack", "is_support":true, "require_skill_types":["Attack"], "support_gems_only":true}),
            json!({"id":"AddFire", "is_support":true, "require_skill_types":["Attack"], "add_skill_types":["Fire"]}),
            json!({"id":"NoFire", "is_support":true, "require_skill_types":["Attack"], "exclude_skill_types":["Fire"]}),
        ] {
            let effect: pobr_data::catalog::GrantedEffectDef =
                serde_json::from_value(value).unwrap();
            data.granted_effects.insert(effect.id.clone(), effect);
        }
        data.minions.insert(
            "Archer".into(),
            serde_json::from_value(
                json!({"id":"Archer", "name":"Archer", "skill_list":["MinionShot"]}),
            )
            .unwrap(),
        );
        data.minions.insert(
            "Bear".into(),
            serde_json::from_value(json!({"id":"Bear", "name":"Bear", "skill_list":["BeastMaul"]}))
                .unwrap(),
        );

        // Support targeting the summoned minion's attack sub-skill is accepted alongside a parent support.
        let valid = SocketGroup::new()
            .with_gem_skill("Summon", 1)
            .with_gem_skill("MinionOnly", 1)
            .with_gem_skill("AttackOnly", 1);
        assert!(support_group_compatible(&valid, &data));

        // Restrictions on borrowing minion types still reject invalid supports.
        for bad in ["IgnoreMinion", "ExcludeMinion", "GemOnlyAttack"] {
            let group = SocketGroup::new()
                .with_gem_skill("Summon", 1)
                .with_gem_skill(bad, 1);
            assert!(
                !support_group_compatible(&group, &data),
                "{bad} must not match minion sub-skill"
            );
        }

        // Mutual exclusions on the minion sub-skill itself are still enforced.
        let conflicting = SocketGroup::new()
            .with_gem_skill("Summon", 1)
            .with_gem_skill("AddFire", 1)
            .with_gem_skill("NoFire", 1);
        assert!(!support_group_compatible(&conflicting, &data));

        // Chosen monster (Tamed Beast / Spectre) expands via `gem.minion`,
        // regardless of gem order when multiple summon gems share a skill ID.
        let mut beast = SocketGroup::new()
            .with_gem_skill("SummonBeast", 1)
            .with_gem_skill("AttackOnly", 1);
        assert!(!support_group_compatible(&beast, &data));
        beast.gem_skills[0].minion = Some("Bear".into());
        assert!(support_group_compatible(&beast, &data));

        let mut dup_none_first = SocketGroup::new()
            .with_gem_skill("SummonBeast", 1)
            .with_gem_skill("SummonBeast", 1)
            .with_gem_skill("AttackOnly", 1);
        dup_none_first.gem_skills[1].minion = Some("Bear".into());
        assert!(support_group_compatible(&dup_none_first, &data));
    }
}
