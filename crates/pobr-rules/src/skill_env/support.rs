//! Support-group fixed point — the four-stage judgement + addSkillTypes convergence
//! (matching PoB2 `Modules/CalcActiveSkill.lua:179-210`, contract C2).
//!
//! This is the **engine-semantics** half of `pobr-build`'s `judge_group_supports`:
//! it takes pure data (gem candidates + effect lookups) and produces the compatible
//! list + final skill type set. The orchestrator's `judge_group_supports` is a thin
//! wrapper that assembles the inputs from `SocketGroup`/`BuildData`.

use std::collections::HashSet;

use pobr_data::catalog::GrantedEffectDef;

use crate::ingest::skill_source::{
    ActiveSkillJudgeInput, SkillGatingError, SupportJudgeInput, judge_support,
};

/// A support gem candidate for the group-level judgement.
#[derive(Debug, Clone)]
pub struct SupportCandidate<'a> {
    /// This support's index into the host gem list (for tracing back to the gem).
    pub gem_index: usize,
    /// The support's granted effect id.
    pub effect_id: &'a str,
    /// The effect definition (pre-fetched by the caller).
    pub effect: &'a GrantedEffectDef,
    /// Whether this support effect is granted by a non-support active gem (meta shell,
    /// totem, mirage, etc.) rather than a regular support gem.
    pub from_active_gem: bool,
}

/// The result of a group-level support-applicability judgement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupSupportJudgement {
    /// Compatible supports (slot order preserved).
    pub compatible: Vec<CompatibleSupport>,
    /// Rejected supports with their pass2 failure reason (slot order preserved).
    pub rejected: Vec<RejectedSupport>,
    /// The skill type set after the fixed point converges.
    pub final_skill_types: HashSet<String>,
}

/// A reference to one compatible support's effect.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompatibleSupport {
    /// This support's index into the host gem list.
    pub gem_index: usize,
    /// The support's granted effect id.
    pub effect_id: String,
}

/// A support effect rejected during final pass2 support judgement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RejectedSupport {
    /// This support's index into the host gem list.
    pub gem_index: usize,
    /// The support's granted effect id.
    pub effect_id: String,
    /// Rejection reason reported by [`judge_support`].
    pub reason: SkillGatingError,
}

/// Runs **support-applicability judgement + the addSkillTypes fixed point** on a
/// candidate list without runtime equipped-weapon context (structural discovery).
pub fn judge_group_supports(
    active_skill_types: &HashSet<String>,
    active_cannot_be_supported: bool,
    active_from_gem: bool,
    active_weapon_restrictions: &[String],
    candidates: &[SupportCandidate<'_>],
) -> GroupSupportJudgement {
    judge_group_supports_with_weapons(
        active_skill_types,
        active_cannot_be_supported,
        active_from_gem,
        active_weapon_restrictions,
        None,
        candidates,
    )
}

/// Runs **support-applicability judgement + the addSkillTypes fixed point** on a
/// candidate list, optionally validating weapon-restricted supports against the
/// resolved set's equipped weapon item classes.
pub fn judge_group_supports_with_weapons(
    active_skill_types: &HashSet<String>,
    active_cannot_be_supported: bool,
    active_from_gem: bool,
    active_weapon_restrictions: &[String],
    equipped_weapon_classes: Option<&[String]>,
    candidates: &[SupportCandidate<'_>],
) -> GroupSupportJudgement {
    let evaluate = |classes: &[String]| {
        judge_candidates(
            active_skill_types,
            active_cannot_be_supported,
            active_from_gem,
            classes,
            equipped_weapon_classes,
            candidates,
        )
    };
    let result = evaluate(active_weapon_restrictions);
    // A proxy uses its own weapon. For example, Ancestral Warrior Totem
    // restricts a multi-weapon attack to Two Hand Mace. Re-evaluate from
    // the original types so a now-ineligible support cannot add types.
    let proxy = candidates.iter().find(|candidate| {
        !candidate.effect.support_weapon_restrictions.is_empty()
            && grants_proxy(candidate.effect)
            && result.compatible.iter().any(|accepted| {
                accepted.gem_index == candidate.gem_index
                    && accepted.effect_id == candidate.effect_id
            })
    });
    let Some(proxy) = proxy else { return result };
    let weapons = &proxy.effect.support_weapon_restrictions;
    if active_weapon_restrictions.is_empty() {
        return evaluate(weapons);
    }
    let shared: Vec<_> = active_weapon_restrictions
        .iter()
        .filter(|class| weapons.contains(class))
        .cloned()
        .collect();
    if shared.len() == active_weapon_restrictions.len() {
        result
    } else {
        evaluate(&shared)
    }
}

fn grants_proxy(effect: &GrantedEffectDef) -> bool {
    effect
        .add_skill_types
        .iter()
        .any(|t| matches!(t.as_str(), "UsedByProxy" | "UsedByTotem" | "UsedByClone"))
}

fn judge_candidates(
    active_skill_types: &HashSet<String>,
    active_cannot_be_supported: bool,
    active_from_gem: bool,
    active_weapon_restrictions: &[String],
    equipped_weapon_classes: Option<&[String]>,
    candidates: &[SupportCandidate<'_>],
) -> GroupSupportJudgement {
    let mut skill_types = active_skill_types.clone();

    let judge =
        |cand: &SupportCandidate<'_>, types: &HashSet<String>| -> Result<(), SkillGatingError> {
            let proxy_or_host_support = cand.from_active_gem || grants_proxy(cand.effect);
            judge_support(
                &SupportJudgeInput {
                    support_gems_only: cand.effect.support_gems_only,
                    exclude_skill_types: &cand.effect.exclude_skill_types,
                    require_skill_types: &cand.effect.require_skill_types,
                    support_weapon_restrictions: &cand.effect.support_weapon_restrictions,
                    proxy_or_host_support,
                },
                &ActiveSkillJudgeInput {
                    cannot_be_supported: active_cannot_be_supported,
                    from_gem: active_from_gem,
                    skill_types: types,
                    weapon_restrictions: active_weapon_restrictions,
                    equipped_weapon_classes,
                },
            )
        };
    let merge_add = |effect: &GrantedEffectDef, types: &mut HashSet<String>| {
        for t in &effect.add_skill_types {
            types.insert(t.clone());
        }
    };

    // pass1: a compatible support merges addSkillTypes; an incompatible one goes into the rejected list.
    let mut rejected: Vec<&SupportCandidate<'_>> = Vec::new();
    for cand in candidates {
        if judge(cand, &skill_types).is_ok() {
            merge_add(cand.effect, &mut skill_types);
        } else {
            rejected.push(cand);
        }
    }
    // repeat-until fixed point: rescans the rejected list until a pass adds nothing new.
    loop {
        let mut newly_accepted = false;
        let mut still_rejected = Vec::with_capacity(rejected.len());
        for cand in rejected {
            if judge(cand, &skill_types).is_ok() {
                newly_accepted = true;
                merge_add(cand.effect, &mut skill_types);
            } else {
                still_rejected.push(cand);
            }
        }
        rejected = still_rejected;
        if !newly_accepted {
            break;
        }
    }
    // pass2: fully re-judge against the final type set.
    let mut compatible = Vec::new();
    let mut rejected_final = Vec::new();
    for c in candidates {
        match judge(c, &skill_types) {
            Ok(()) => compatible.push(CompatibleSupport {
                gem_index: c.gem_index,
                effect_id: c.effect_id.to_string(),
            }),
            Err(reason) => rejected_final.push(RejectedSupport {
                gem_index: c.gem_index,
                effect_id: c.effect_id.to_string(),
                reason,
            }),
        }
    }
    GroupSupportJudgement {
        compatible,
        rejected: rejected_final,
        final_skill_types: skill_types,
    }
}
