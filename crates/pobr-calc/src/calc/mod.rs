pub mod action_effects;
pub mod actor;
pub mod aftershock;
pub mod ailment;
pub mod ailment_apply;
pub mod archon;
mod armour_break;
pub mod bear_form;
pub mod blind;
pub mod breakdown;
pub mod buff_expander;
pub mod buff_pass;
pub mod cadiro_arrows;
pub mod channel;
pub mod character;
pub mod charge_generation;
pub mod charm_spirits;
pub mod combat_effects;
pub mod combo;
pub mod conditional_hit;
mod configured_damage;
pub mod constants;
pub mod crit;
pub mod crit_pass;
pub mod damage;
pub mod dark_effigy;
pub mod defence;
pub mod defence_panels;
pub mod effect_views;
pub mod ehp;
pub mod energy;
pub mod env;
pub mod env_finalize;
pub mod error;
pub mod flameblast;
pub mod formula;
pub mod hand_pass;
#[cfg(test)]
pub(crate) mod hit_read_probe;
pub mod keystone_merge;
pub mod keystones;
pub mod limit_display;
pub mod mageblood;
pub mod minion;
pub mod offence;
pub mod output;
pub mod pass_vars;
pub mod perform;
pub mod periodic;
pub mod player_debuffs;
pub mod pool_damage;
pub mod pool_setup;
pub mod rage;
pub mod rain;
pub mod recovery;
pub mod remnant_pickup;
pub mod resource_generation;
pub mod scaled_damage;
pub mod session;
pub mod setup_env;
pub mod shared_modifiers;
pub mod skill_dot;
pub mod skill_flags;
pub mod skill_mechanics;
pub mod skill_use_time;
pub mod stat_boundary;
pub mod stun;
pub mod survivability;
pub mod taken;
pub mod totem;
pub mod trigger;
pub mod volatility_events;
pub mod warcry;
pub mod withered;

pub use actor::{Actor, ActorBaseStats, MinionIdentity};
pub use ailment::{
    AilmentSourcePart, AilmentStageTerms, AilmentTerms, HandAilmentMerge, bleed_instance,
    corrupted_blood_instance, ignite_instance, poison_instance, shock_effect,
};
pub use breakdown::{BreakdownStep, BreakdownTable};
pub use buff_expander::{MiscBuffExpander, MiscBuffExpansion};
pub use buff_pass::{
    CursePassOutput, CurseSourceWeight, DEFAULT_ENEMY_CURSE_LIMIT, DEFAULT_ENEMY_MARK_LIMIT,
    determine_curse_priority, scale_value,
};
pub use crit::{CritOutcome, resolve_crit, resolve_crit_traced};
pub use crit_pass::{CritPassOutput, run_crit_passes};
pub use damage::{
    ConversionRules, DAMAGE_TYPES, DamageComponent, apply_can_deal, convert_damage, gain_as_extra,
    lucky_hit_chance, normalize_conversion, sum_avg,
};
pub use defence::{
    ANY_TAKEN_REFLECT_ENABLED, AVOID_AILMENT_CAP, AVOID_HIT_CAP, AvoidanceResult,
    CritExtraReduction, DefenceOutput, DefenceSlotPart, EsRecharge, EvadeSuite, HitSource,
    TakenMultiSuite, armour_reduction, calc_avoidance, calc_crit_extra_reduction, calc_defence,
    calc_es_recharge, calc_evade_suite, calc_taken_multi_suite, enemy_crit_effect,
    es_recharge_per_second, fill_evade_stun, hit_chance, monster_hit_chance, taken_mult_for_type,
    taken_mult_for_type_default, taken_mult_for_type_with_source, taken_mult_over_time,
};
pub use defence_panels::{
    BlockResult, DeflectionResult, calc_block, calc_deflection, calc_spirit_pool, calc_ward,
    fill_defence_panels,
};
pub use ehp::{
    EhpLoopParams, EhpOptions, EhpResult, EhpTerms, EnemyDamageIn, GainWhenHit, MaxHitInputs,
    NotHitSuite, ResistanceSuite, assemble_enemy_damage, calc_ehp, calc_ehp_with_opts,
    enemy_crit_effect_ehp, enemy_damage_placeholder, fill_ehp_pob2, max_hit_for_type, max_hit_pob2,
    not_hit_suite, number_of_hits_to_die, physical_max_hit, physical_taken_fraction,
    taken_hit_per_type, total_hit_pools,
};
pub use env::Env;
pub use error::CalcError;
pub use formula::{DerivedDetail, FormulaOp, FormulaStep, StatFormula};
pub use hand_pass::{
    COMBINE_TABLE, HandCfg, HandPassOutput, HandSource, WeaponBase, combine_mode_for,
    run_hand_passes,
};
pub use minion::{
    AttributeInfusion, MinionBaseStats, MinionCategory, MinionContext, MinionData, MinionDef,
    MinionInput, MinionLimitId, MinionModifierEntry, MinionOrigin, MinionSkill, MinionWeaponData,
    build_minion_context, build_minion_context_from_def, derive_minion_base_stats,
    extract_minion_modifier_entries, minion_level_from_gem_level, minion_modifier_applies,
    resolve_minion_level, write_summoned_minion_multipliers,
};
pub use offence::{
    EnemyMitigationLines, HitDamagePart, HitDamageTerms, HitMitigationPart, MinimalInput,
    MinimalOutput, TracedMinimalOutput, calculate_minimal, calculate_minimal_traced,
    calculate_minimal_traced_vs_enemy, calculate_minimal_vs_enemy,
};
pub use output::{HandOutput, MinionOutput, OutputTable, StoredDamageRange};
pub use pass_vars::{PassCondition, PassMultiplier};
pub use perform::perform;
pub use pool_damage::{
    AllyLayer, POB2_DAMAGE_ORDER, PoolCtx, PoolState, PoolsAfter, TypedDamage,
    apply_protected_layer, extend_total_hit_pool, life_hit_pool_with_loss_prevention,
    pool_protected, reduce_pools, total_hit_pool_base,
};
pub use pool_setup::{
    MomHitPools, PoolBaseStats, build_pool_ctx, build_pool_state, minimum_es_bypass, mom_hit_pools,
    with_hit_only_mom,
};
pub use scaled_damage::{
    AllMultExtras, DpsEndFactors, ScaledDamage, all_mult, dps_end_factors, scaled_damage_effect,
};
pub use session::{
    BuffKind, BuffSpec, CalculationSession, CompletedCalculationSession, HitDamageMods,
    SkillDotMods,
};
pub use setup_env::{
    apply_enemy_incision, env_with_enemy, reduce_enemy_exposure, scale_enemy_daze, setup_enemy,
};
pub use skill_dot::{
    DotIsFlags, SkillDotInputs, SkillDotOutput, SkillDotPart, SkillDotTerms, calc_skill_dot,
    dot_config, fill_skill_dot, skill_dot_terms,
};
pub use skill_use_time::{
    CrossbowReload, SkillUseTime, apply_crossbow_reload, calc_skill_use_time, crossbow_reload_time,
};
pub use stat_boundary::{StatBoundary, stat_boundary};
pub use stun::{StunInputs, StunResult, calc_stun, calc_stun_threshold};
pub use survivability::{
    AllChargeStates, ChargeKind, ChargeState, DEFAULT_CHARGE_DURATION_SECONDS, DEFAULT_MAX_CHARGES,
    EsRecoupTerms, LEECH_DURATION_SECONDS, LEECH_EFFECTIVE_MAX_HIT_DAMAGE, LEECH_MAX_ES_RATE_PCT,
    LEECH_MAX_LIFE_RATE_PCT, LEECH_MAX_MANA_RATE_PCT, LeechResource, LeechResult,
    RECOUP_DURATION_4S, RECOUP_DURATION_DEFAULT, RecoupResource, RecoupResult, Reservation,
    block_chance, calc_es_recoup_rate_by_type, calc_leech, calc_leech_from_db, calc_recoup,
    calc_recoup_from_db, calc_regen, capped_chance, charge_maximum, charge_minimum,
    es_recoup_terms, regen, regen_with_rate, reservation, reservation_with_efficiency,
    resolve_all_charges, resolve_charge_state,
};
pub use taken::{
    MitigationCtx, MitigationInputs, armour_applies_pct, build_mitigation_ctx, damage_shift_table,
    effective_applied_armour, taken_hit_from_damage,
};
pub use warcry::WarcrySpec;

pub use trigger::{
    CwcTriggerRate, RotationResult, RotationSkill, TriggerRate, TriggerSourceStats,
    action_cooldown, calc_cwc_trigger_rate, calc_cwc_trigger_rate_traced,
    calc_multi_spell_rotation, resolve_trigger_rate, resolve_trigger_rate_traced,
    round_cooldown_to_tick, server_tick_rate, spell_cast_time_added_to_cooldown, trigger_rate_cap,
};

pub fn round(value: f64) -> f64 {
    (value * 1_000_000_000.0).round() / 1_000_000_000.0
}

/// Vendor's `round(val)` (`Modules/Common.lua`: `m_floor(val + 0.5)`, rounds to the nearest integer).
pub fn vendor_round(value: f64) -> f64 {
    (value + 0.5).floor()
}

/// `DamageType` modifier name prefix (`"Physical"`, `"Fire"`, `"Cold"`, `"Lightning"`, `"Chaos"`).
pub fn damage_type_prefix(damage_type: pobr_data::prelude::DamageType) -> &'static str {
    use pobr_data::prelude::DamageType;
    match damage_type {
        DamageType::Physical => "Physical",
        DamageType::Fire => "Fire",
        DamageType::Cold => "Cold",
        DamageType::Lightning => "Lightning",
        DamageType::Chaos => "Chaos",
    }
}

/// Forwards active `BASE` modifiers stored under `from` in `source` as tagless
/// `BASE` modifiers under `to` in `recipient`, preserving their evaluated
/// numeric value and attribution metadata.
pub(crate) fn forward_base_grants(
    source: &crate::ModDb,
    cfg: &crate::CalcConfig,
    from: &str,
    to: &str,
    recipient: &mut crate::ModDb,
) {
    let grants = source
        .evaluate_by_name(cfg, from)
        .into_iter()
        .filter(|row| row.active && row.modifier.mod_type == pobr_data::prelude::ModType::Base)
        .filter_map(|row| {
            let mut grant = row.modifier.clone();
            grant.name = to.into();
            grant.value = crate::ModValue::Number(row.value?);
            grant.tags.clear();
            Some(grant)
        });
    recipient.add_list(grants);
}

#[cfg(test)]
pub(crate) fn synthetic_monster_scaling() -> pobr_data::catalog::monster_scaling::MonsterScalingTable
{
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/synthetic-pack/base/monster_scaling.json");
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

pub mod sidebar;

pub mod beira_ground;
mod consecrated_ground;
pub mod utility;
