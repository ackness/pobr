//! End-to-end verification of the support-gem cost multiplier (SupportManaMultiplier).
//!
//! PoB2 primary source: injection at `CalcActiveSkill.lua:689-691` (a
//! compatible support's `level.manaMultiplier` -> `SupportManaMultiplier`
//! MORE); consumed by `CalcOffence.lua:2052`
//! `mult = floor(More("SupportManaMultiplier"), 4)` and `:2076-2077`
//! `finalBaseCost = floor(baseCost × mult)` (applied before the inc/more chain).
//! Only injects for the T3.6 compatible list — a rejected support's
//! multiplier doesn't count (matches PoB2's rejection behaviour).

use pobr_build::{
    Build, CharacterIdentity, DataOrchestratorOptions, SocketGroup, calculate_with_data,
};
use pobr_data::catalog::{GrantedEffectDef, SkillLevelDef};
use serde_json::json;

use crate::test_data as repo_data;

#[test]
fn current_comet_mana_cost_stacks_compatible_support_multipliers() {
    let data = repo_data();
    let comet = SocketGroup::new().with_gem_skill("CometPlayer", 29);
    let build = |group| {
        Build::new()
            .add_socket_group(group)
            .with_main_socket_group(1)
    };
    let options = DataOrchestratorOptions::default();
    let bare = calculate_with_data(&build(comet.clone()), data, &options).unwrap();
    let supported = comet
        .with_gem_skill("SupportBlindPlayer", 1)
        .with_gem_skill("SupportMagnifiedAreaPlayerTwo", 1)
        .with_gem_skill("SupportBoundlessEnergyPlayerTwo", 1);
    let out = calculate_with_data(&build(supported), data, &options).unwrap();
    // Level 29 costs 404 Mana. Blind and Magnified Effect II
    // multiply it by 1.10 and 1.30. Boundless Energy II is inapplicable here.
    assert_eq!(bare.mana_cost, 404.0);
    assert_eq!(out.mana_cost, (404.0_f64 * 1.43).floor());
}

/// Synthetic end-to-end: a compatible support's multiplier reaches cost;
/// an incompatible support's (require-type mismatch, rejected by the T3.6
/// gating) multiplier does **not**.
#[test]
fn incompatible_support_multiplier_is_not_applied() {
    let mut data = crate::empty_data_with_monster_scaling();
    let active: GrantedEffectDef = serde_json::from_value(json!({
        "id": "TestSpell",
        "is_support": false,
        "active_skill": "test_spell",
        "cast_time": 1000,
        "cost_types": [0],
        "skill_types": ["Spell", "Damage"],
    }))
    .unwrap();
    // Compatible: requires Spell; cost multiplier +30%.
    let sup_ok: GrantedEffectDef = serde_json::from_value(json!({
        "id": "TestSupportOk",
        "is_support": true,
        "active_skill": null,
        "cast_time": null,
        "require_skill_types": ["Spell"],
    }))
    .unwrap();
    // Incompatible: requires Attack (TestSpell doesn't have that type, rejected at stage ④ of the four-stage gating); multiplier +100%.
    let sup_rejected: GrantedEffectDef = serde_json::from_value(json!({
        "id": "TestSupportRejected",
        "is_support": true,
        "active_skill": null,
        "cast_time": null,
        "require_skill_types": ["Attack"],
    }))
    .unwrap();
    let active_row: SkillLevelDef = serde_json::from_value(json!({
        "level": 1,
        "cost_amounts": [100],
    }))
    .unwrap();
    let ok_row: SkillLevelDef = serde_json::from_value(json!({
        "level": 1,
        "mana_multiplier": 30.0,
    }))
    .unwrap();
    let rejected_row: SkillLevelDef = serde_json::from_value(json!({
        "level": 1,
        "mana_multiplier": 100.0,
    }))
    .unwrap();
    data.granted_effects.insert("TestSpell".into(), active);
    data.granted_effects.insert("TestSupportOk".into(), sup_ok);
    data.granted_effects
        .insert("TestSupportRejected".into(), sup_rejected);
    data.granted_effect_levels
        .insert("TestSpell".into(), vec![active_row]);
    data.granted_effect_levels
        .insert("TestSupportOk".into(), vec![ok_row]);
    data.granted_effect_levels
        .insert("TestSupportRejected".into(), vec![rejected_row]);

    let build = Build::new()
        .with_character(CharacterIdentity {
            level: 80,
            class_name: "Witch".into(),
            ascendancy_name: String::new(),
        })
        .add_socket_group(
            SocketGroup::new()
                .with_gem_skill("TestSpell", 1)
                .with_gem_skill("TestSupportOk", 1)
                .with_gem_skill("TestSupportRejected", 1),
        )
        .with_main_socket_group(1);

    let opts = DataOrchestratorOptions::default();
    let out = calculate_with_data(&build, &data, &opts).expect("calc");
    // Only the compatible +30% applies: floor(100 × 1.3) = 130. Wrongly including the rejected +100% would give 260.
    assert_eq!(
        out.mana_cost, 130.0,
        "only the compatible support's cost multiplier applies"
    );
}

/// Synthetic end-to-end: a negative multiplier (Impurity-style -100% doesn't
/// go through the support path — using -50% here) correctly reduces cost:
/// floor(100 × 0.5) = 50.
#[test]
fn negative_support_multiplier_reduces_cost() {
    let mut data = crate::empty_data_with_monster_scaling();
    let active: GrantedEffectDef = serde_json::from_value(json!({
        "id": "TestSpell",
        "is_support": false,
        "active_skill": "test_spell",
        "cast_time": 1000,
        "cost_types": [0],
        "skill_types": ["Spell", "Damage"],
    }))
    .unwrap();
    let sup: GrantedEffectDef = serde_json::from_value(json!({
        "id": "TestSupportCheap",
        "is_support": true,
        "active_skill": null,
        "cast_time": null,
        "require_skill_types": ["Spell"],
    }))
    .unwrap();
    let active_row: SkillLevelDef = serde_json::from_value(json!({
        "level": 1,
        "cost_amounts": [100],
    }))
    .unwrap();
    let sup_row: SkillLevelDef = serde_json::from_value(json!({
        "level": 1,
        "mana_multiplier": -50.0,
    }))
    .unwrap();
    data.granted_effects.insert("TestSpell".into(), active);
    data.granted_effects.insert("TestSupportCheap".into(), sup);
    data.granted_effect_levels
        .insert("TestSpell".into(), vec![active_row]);
    data.granted_effect_levels
        .insert("TestSupportCheap".into(), vec![sup_row]);

    let build = Build::new()
        .with_character(CharacterIdentity {
            level: 80,
            class_name: "Witch".into(),
            ascendancy_name: String::new(),
        })
        .add_socket_group(
            SocketGroup::new()
                .with_gem_skill("TestSpell", 1)
                .with_gem_skill("TestSupportCheap", 1),
        )
        .with_main_socket_group(1);

    let opts = DataOrchestratorOptions::default();
    let out = calculate_with_data(&build, &data, &opts).expect("calc");
    assert_eq!(
        out.mana_cost, 50.0,
        "a negative multiplier reduces cost: floor(100 × 0.5) = 50"
    );
}
