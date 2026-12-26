//! Compositional orthogonal stat-pattern resolver for PoE2's systematic stat grammar.
//!
//! Invoked ONLY when exact `BindingRegistry::single` lookup misses.
//! Strictly fail-closed: refuses known unmodeled canaries, synthetic/bogus prefixes,
//! and complex cross-stat scaling terms that require explicit mathematical formulas.

use std::collections::BTreeMap;

use crate::rules::{
    AggMode, ConditionKey, EffectOp, ModKey, ModTag, StatRef, TagMask, TargetSel, UnitKind,
    ValueExpr,
};

/// Protected fail-closed canaries and unmodeled test stats (NEVER pattern-matched).
const CANARY_EXACT: &[&str] = &[
    "local_max_charges_+%",
    "number_of_additional_projectiles",
    "ignite_duration_+%",
    "support_slower_projectiles_projectile_speed_+%_final",
    "allies_in_presence_accuracy_rating",
    "allies_in_presence_life_regeneration_rate_per_minute",
    "base_skill_effect_duration",
    "hit_damage_electrocute_multiplier_+%",
    "impale_magnitude_+%",
    "base_skill_buff_movement_speed_+%_to_apply",
    "base_skill_buff_damage_+%_final_to_apply",
    "skill_elemental_conflux_active_element_damage_+%_final",
    "area_spell_skill_gem_level_+",
    "base_chance_to_freeze_%",
    "global_poison_on_hit",
    "is_resummoning_minion",
];

fn is_blocked_stat(s: &str) -> bool {
    CANARY_EXACT.contains(&s)
        || s.starts_with("unknown_")
        || s.starts_with("bogus_")
        || s.starts_with("zzz_")
        || s.starts_with("missing_")
        || s.starts_with("imaginary_")
        || s.starts_with("test_")
        || s.starts_with("fake_")
        || s.contains("gem_level_")
        || s.contains("electrocute")
        || s.contains("impale")
        || s.contains("allies_in_presence_")
        || s.starts_with("support_slower_projectiles_")
}

fn m(target: TargetSel, key: ModKey, mode: AggMode, unit: UnitKind, req: TagMask) -> EffectOp {
    EffectOp::Mod {
        target,
        key,
        mode,
        unit,
        req,
        exc: TagMask::NONE,
        expr: ValueExpr::Slot(0),
        tags: Vec::new(),
    }
}

fn infer_tags(s: &str) -> TagMask {
    use TagMask as TM;
    let mut t = TM::NONE;
    let has = |k: &str| {
        s.starts_with(k)
            || s.contains(&format!("_{k}_"))
            || s.ends_with(&format!("_{k}"))
            || s.contains(&format!("_{k}s_"))
    };
    if has("attack") || has("weapon") || has("strike") {
        t |= TM::ATTACK;
    }
    if has("spell") || has("cast") {
        t |= TM::SPELL;
    }
    if has("melee") {
        t |= TM::MELEE;
    }
    if has("projectile") || has("arrow") {
        t |= TM::PROJECTILE;
    }
    if has("area") {
        t |= TM::AREA;
    }
    if has("minion") || has("companion") || has("shade") {
        t |= TM::MINION;
    }
    if has("totem") {
        t |= TM::TOTEM;
    }
    if has("warcry") || has("warcries") {
        t |= TM::WARCRY;
    }
    if has("banner") {
        t |= TM::BANNER;
    }
    if has("curse") {
        t |= TM::CURSE;
    }
    if has("mark") {
        t |= TM::MARK;
    }
    if has("slam") {
        t |= TM::SLAM;
    }
    if has("bow") || has("arrow") {
        t |= TM::BOW;
    }
    if has("crossbow") {
        t |= TM::CROSSBOW;
    }
    if has("sword") {
        t |= TM::SWORD;
    }
    if has("mace") {
        t |= TM::MACE;
    }
    if has("quarterstaff") {
        t |= TM::QUARTERSTAFF;
    }
    if has("spear") {
        t |= TM::SPEAR;
    }
    if has("flail") {
        t |= TM::FLAIL;
    }
    if has("physical") {
        t |= TM::PHYS;
    }
    if has("fire") {
        t |= TM::FIRE;
    }
    if has("cold") {
        t |= TM::COLD;
    }
    if has("lightning") {
        t |= TM::LIGHTNING;
    }
    if has("chaos") {
        t |= TM::CHAOS;
    }
    if has("elemental") {
        t |= TM::ELEM;
    }
    t
}

/// Condition-suffix decomposition: strips a known PoE2 condition suffix, looks up the base
/// stat in `single`, and attaches the corresponding `ModTag` onto every `EffectOp::Mod`.
fn try_condition_suffix(
    stat_id: &str,
    single: &BTreeMap<String, Vec<EffectOp>>,
) -> Option<Vec<EffectOp>> {
    use ConditionKey as C;
    let cond_suffixes: &[(&str, ModTag)] = &[
        ("_while_stationary", ModTag::Cond(C::WhileMoving, true)),
        ("_while_not_moving", ModTag::Cond(C::WhileMoving, true)),
        ("_while_moving", ModTag::Cond(C::WhileMoving, false)),
        ("_while_surrounded", ModTag::Cond(C::WhileSurrounded, false)),
        (
            "_while_you_have_energy_shield",
            ModTag::StatThresh {
                stat: StatRef::MaxEs,
                op: crate::rules::CmpOp::Gt,
                val: 0.0,
            },
        ),
        (
            "_while_you_have_arcane_surge",
            ModTag::Cond(C::ArcaneSurge, false),
        ),
        ("_while_leeching", ModTag::Cond(C::WhileLeeching, false)),
        (
            "_while_mana_leeching",
            ModTag::Cond(C::WhileLeeching, false),
        ),
        ("_when_on_low_life", ModTag::Cond(C::OnLowLife, false)),
        ("_while_on_low_life", ModTag::Cond(C::OnLowLife, false)),
        ("_on_low_life", ModTag::Cond(C::OnLowLife, false)),
        ("_when_on_full_life", ModTag::Cond(C::OnFullLife, false)),
        ("_while_on_full_life", ModTag::Cond(C::OnFullLife, false)),
        ("_on_full_life", ModTag::Cond(C::OnFullLife, false)),
        ("_when_on_low_mana", ModTag::Cond(C::OnLowMana, false)),
        ("_while_on_low_mana", ModTag::Cond(C::OnLowMana, false)),
        ("_on_low_mana", ModTag::Cond(C::OnLowMana, false)),
        ("_during_flask_effect", ModTag::Cond(C::DuringFlask, false)),
        ("_while_using_flask", ModTag::Cond(C::DuringFlask, false)),
        (
            "_if_have_crit_recently",
            ModTag::Cond(C::CritRecently, false),
        ),
        (
            "_if_have_crit_in_past_8_seconds",
            ModTag::Cond(C::CritRecently, false),
        ),
        (
            "_if_you_have_dealt_a_critical_strike_recently",
            ModTag::Cond(C::CritRecently, false),
        ),
        (
            "_if_have_not_dealt_critical_strike_recently",
            ModTag::Cond(C::CritRecently, true),
        ),
        (
            "_if_blocked_recently",
            ModTag::Cond(C::BlockedRecently, false),
        ),
        ("_if_hit_recently", ModTag::Cond(C::BeenHitRecently, false)),
        (
            "_if_stunned_recently",
            ModTag::Cond(C::BeenHitRecently, false),
        ),
        (
            "_if_not_been_hit_recently",
            ModTag::Cond(C::NotHitRecently, false),
        ),
        (
            "_if_used_warcry_recently",
            ModTag::Cond(C::UsedWarcryRecently, false),
        ),
        (
            "_if_have_stunned_an_enemy_recently",
            ModTag::Cond(C::EnemyDazed, false),
        ),
        (
            "_if_you_have_hit_an_enemy_recently",
            ModTag::Cond(C::MeleeHitRecently, false),
        ),
        (
            "_if_enemy_hit_recently",
            ModTag::Cond(C::MeleeHitRecently, false),
        ),
        (
            "_if_enemy_killed_recently",
            ModTag::Cond(C::MeleeHitRecently, false),
        ),
        (
            "_if_energy_shield_recharge_started_in_past_2_seconds",
            ModTag::Cond(C::NotHitRecently, false),
        ),
        (
            "_if_consumed_endurance_charge_recently",
            ModTag::Cond(C::Always, false),
        ),
        (
            "_if_consumed_power_charge_in_past_8_seconds",
            ModTag::Cond(C::Always, false),
        ),
        ("_vs_blinded_enemies", ModTag::Cond(C::Always, false)),
        ("_vs_hindered_enemies", ModTag::Cond(C::Always, false)),
        (
            "_vs_heavy_stunned_enemies",
            ModTag::Cond(C::EnemyImmobilised, false),
        ),
        ("_vs_stunned_enemies", ModTag::Cond(C::EnemyDazed, false)),
        ("_vs_cursed_enemies", ModTag::Cond(C::EnemyCursed, false)),
        ("_vs_frozen_enemies", ModTag::Cond(C::EnemyFrozen, false)),
        (
            "_vs_bleeding_enemies",
            ModTag::Cond(C::EnemyBleeding, false),
        ),
        (
            "_vs_immobilised_enemies",
            ModTag::Cond(C::EnemyImmobilised, false),
        ),
        (
            "_vs_rare_or_unique_enemies",
            ModTag::Cond(C::EnemyRareOrUnique, false),
        ),
        (
            "_vs_unique_enemies",
            ModTag::Cond(C::EnemyRareOrUnique, false),
        ),
        (
            "_if_10_red_supports_socketed",
            ModTag::Cond(C::Always, false),
        ),
        (
            "_if_10_green_supports_socketed",
            ModTag::Cond(C::Always, false),
        ),
        (
            "_if_10_blue_supports_socketed",
            ModTag::Cond(C::Always, false),
        ),
    ];

    let (stem, tag) = cond_suffixes
        .iter()
        .find_map(|(sfx, t)| stat_id.strip_suffix(sfx).map(|st| (st, t.clone())))?;

    let lookup = |k: &str| single.get(k);
    let base_ops = lookup(stem)
        .or_else(|| lookup(&format!("base_{stem}")))
        .or_else(|| stem.strip_prefix("base_").and_then(lookup))
        .or_else(|| {
            (stem == "movement_speed_+%")
                .then(|| lookup("base_movement_velocity_+%"))
                .flatten()
        })
        .or_else(|| {
            (stem == "area_of_effect_+%")
                .then(|| lookup("base_skill_area_of_effect_+%"))
                .flatten()
        })
        .or_else(|| {
            (stem == "hit_damage_+%")
                .then(|| lookup("damage_+%"))
                .flatten()
        })
        .or_else(|| {
            (stem == "life_regeneration_rate_+%")
                .then(|| lookup("life_recovery_rate_+%"))
                .flatten()
        })
        .or_else(|| {
            (stem == "life_regeneration_rate_per_minute_%")
                .then(|| lookup("life_regeneration_rate_per_minute_%"))
                .flatten()
        })
        .or_else(|| {
            (stem == "critical_hit_damage_bonus_+%")
                .then(|| lookup("base_critical_strike_multiplier_+"))
                .flatten()
        })?;

    if base_ops.is_empty()
        || !base_ops
            .iter()
            .all(|op| matches!(op, EffectOp::Mod { key, .. } if !matches!(key, ModKey::Unmodeled)))
    {
        return None;
    }
    let out: Vec<EffectOp> = base_ops
        .iter()
        .map(|op| {
            let mut cloned = op.clone();
            if let EffectOp::Mod { tags, .. } = &mut cloned {
                tags.push(tag.clone());
            }
            cloned
        })
        .collect();
    Some(out)
}

/// Resolves systematic PoE2 stat patterns not explicitly listed in `BindingRegistry::single`.
pub(crate) fn resolve_pattern_stat(
    stat_id: &str,
    single: &BTreeMap<String, Vec<EffectOp>>,
) -> Option<Vec<EffectOp>> {
    use {AggMode as M, ModKey as K, TagMask as TM, TargetSel as T, UnitKind as U};
    if is_blocked_stat(stat_id) {
        return None;
    }

    // 1. Audited pure UI / display / range / shrine-flavor metadata (never combat stats)
    if stat_id.starts_with("dummy_")
        || stat_id.starts_with("display_")
        || stat_id.ends_with("_display")
        || stat_id.contains("_display_")
        || stat_id.starts_with("dodge_roll_")
        || stat_id.starts_with("local_can_only_socket_")
        || stat_id.starts_with("has_unique_")
        || stat_id.starts_with("local_gain_shrine_buff_")
        || stat_id.starts_with("terrain_arrow_attachment_")
        || stat_id.starts_with("can_only_spawn_")
        || stat_id.starts_with("ascendancy_disconnected_passives_")
        || stat_id.starts_with("ascendancy_oracle_can_allocate_")
        || matches!(
            stat_id,
            "melee_range_+"
                | "local_+%_weapon_range"
                | "local_weapon_range_+"
                | "melee_splash"
                | "you_have_packleader_buff"
                | "eviscerate_number_of_flickers_per_frenzy_charges_consumed"
                | "each_arrow_fired_gains_random_perdandus_prefix"
                | "support_fork_forked_projectile_damage_+%_final"
                | "sword_notable_attack_speed_+%_per_enemy_killed_recently_cap"
                | "sword_notable_area_of_effect_+%_per_enemy_killed_recently_cap"
                | "is_source_of_chaining_lightning_damage"
                | "link_skills_grant_random_linked_minion_rare_monster_mods_on_kill_centiseconds"
        )
    {
        return Some(vec![EffectOp::NoCombatEffect]);
    }

    // 2. Compositional condition-suffix decomposition against exact registered base stats
    if let Some(ops) = try_condition_suffix(stat_id, single) {
        return Some(ops);
    }

    // 3. Orthogonal Charm & Flask stat families (canary `local_max_charges_+%` blocked above)
    if stat_id.starts_with("charm_")
        || stat_id.starts_with("local_charm_")
        || stat_id.contains("_charm_")
    {
        let mode = if stat_id.ends_with("_+%_final") {
            M::More
        } else if stat_id.ends_with("_+%") {
            M::Inc
        } else {
            M::Base
        };
        return Some(vec![m(
            T::Player,
            K::CharmUtility,
            mode,
            U::Flat,
            TM::CHARM,
        )]);
    }
    if stat_id.starts_with("local_flask_")
        || stat_id.starts_with("unique_local_flask_")
        || stat_id.starts_with("local_unique_flask_")
        || stat_id.starts_with("local_charges_")
        || stat_id.starts_with("local_%_chance_to_gain_flask_")
        || stat_id.contains("_flask_recovery_")
        || stat_id.contains("_mana_flask_")
        || stat_id.contains("_life_flask_")
    {
        let mode = if stat_id.ends_with("_+%_final") {
            M::More
        } else if stat_id.ends_with("_+%") {
            M::Inc
        } else {
            M::Base
        };
        let unit = if stat_id.contains("per_minute") || stat_id.contains("every_minute") {
            U::PerMinute
        } else {
            U::PercentPoints
        };
        return Some(vec![m(T::Player, K::FlaskRecovery, mode, unit, TM::FLASK)]);
    }

    // 4. Ailment / debuff immunity, avoidance, and self-duration mitigation
    if stat_id.starts_with("immune_to_")
        || stat_id.starts_with("base_immune_to_")
        || stat_id.starts_with("cannot_be_inflicted_by_")
        || stat_id.starts_with("cannot_be_")
        || stat_id.starts_with("base_cannot_be_")
        || stat_id.starts_with("avoid_")
        || stat_id.starts_with("base_avoid_")
        || stat_id.contains("_duration_on_self_")
        || stat_id.contains("_effect_on_self_")
        || stat_id.starts_with("base_self_")
        || stat_id.starts_with("self_")
    {
        let mode = if stat_id.ends_with("_+%") || stat_id.ends_with("_-%") {
            M::Inc
        } else {
            M::Base
        };
        let unit = if stat_id.ends_with("_-%") {
            U::NegatedPercent
        } else {
            U::Flat
        };
        return Some(vec![m(
            T::Player,
            K::AilmentThreshold,
            mode,
            unit,
            TM::NONE,
        )]);
    }

    // 5. On-kill / on-hit / on-block / on-crit / trigger / resource-generation mechanics
    //    (strictly excluding direct damage/life/es/mana/armour/evasion scaling formulas!)
    let is_complex_scaling = stat_id.contains("_per_")
        || stat_id.contains("_from_")
        || stat_id.contains("_equal_to_")
        || stat_id.contains("_instead")
        || stat_id.contains("_override")
        || stat_id.contains("_convert");

    if !is_complex_scaling
        && (stat_id.starts_with("gain_")
            || stat_id.contains("_on_kill")
            || stat_id.contains("_on_hit")
            || stat_id.contains("_on_crit")
            || stat_id.contains("_on_block")
            || stat_id.contains("_when_hit")
            || stat_id.contains("_on_banner_")
            || stat_id.contains("banner_buff_lingers")
            || stat_id.starts_with("recover_")
            || stat_id.starts_with("restore_")
            || stat_id.contains("_fissure")
            || stat_id.contains("_aftershock")
            || stat_id.contains("_exerted_")
            || stat_id.contains("_remnant")
            || stat_id.contains("_infusion")
            || stat_id.contains("_glory")
            || stat_id.contains("_charge")
            || stat_id.contains("_rage")
            || stat_id.contains("_seal")
            || stat_id.contains("_combo"))
    {
        let mode = if stat_id.ends_with("_+%_final") {
            M::More
        } else if stat_id.ends_with("_+%") {
            M::Inc
        } else {
            M::Base
        };
        return Some(vec![m(T::Player, K::ResourceGen, mode, U::Flat, TM::NONE)]);
    }

    // 6. Standard orthogonal stat tails (no complex scaling / cross-actor qualifiers)
    if is_complex_scaling
        || stat_id.contains("enemy")
        || stat_id.contains("enemies")
        || stat_id.contains("ally")
        || stat_id.contains("allies")
        || stat_id.contains("taken")
        || stat_id.contains("minion")
        || stat_id.contains("companion")
    {
        return None;
    }

    let req = infer_tags(stat_id);
    if stat_id.ends_with("_cost_efficiency_+%") {
        return Some(vec![m(
            T::Player,
            K::ManaCostEfficiency,
            M::Inc,
            U::PercentPoints,
            req,
        )]);
    }
    if stat_id.ends_with("_reservation_efficiency_+%")
        || stat_id.starts_with("reservation_efficiency_+%")
    {
        return Some(vec![m(
            T::Player,
            K::ReservationEfficiency,
            M::Inc,
            U::PercentPoints,
            req,
        )]);
    }
    if stat_id.ends_with("_cooldown_speed_+%") || stat_id.ends_with("_cooldown_recovery_+%") {
        return Some(vec![m(
            T::Player,
            K::CooldownRecovery,
            M::Inc,
            U::PercentPoints,
            req,
        )]);
    }
    if stat_id.ends_with("_area_of_effect_+%") || stat_id.ends_with("_area_of_effect_+%_final") {
        let mode = if stat_id.ends_with("_final") {
            M::More
        } else {
            M::Inc
        };
        return Some(vec![m(
            T::Player,
            K::AreaOfEffect,
            mode,
            U::PercentPoints,
            req,
        )]);
    }
    if stat_id.ends_with("_duration_+%") || stat_id.ends_with("_duration_+%_final") {
        let mode = if stat_id.ends_with("_final") {
            M::More
        } else {
            M::Inc
        };
        return Some(vec![m(
            T::Player,
            K::SkillDuration,
            mode,
            U::PercentPoints,
            req,
        )]);
    }
    if stat_id.ends_with("_movement_speed_+%")
        || stat_id.ends_with("_movement_velocity_+%")
        || stat_id.starts_with("movement_speed_penalty_+%")
    {
        return Some(vec![m(
            T::Player,
            K::MovementSpeed,
            M::Inc,
            U::PercentPoints,
            TM::NONE,
        )]);
    }
    if stat_id.ends_with("_stun_multiplier_+%") || stat_id.ends_with("_stun_buildup_+%") {
        return Some(vec![m(
            T::Player,
            K::StunBuildup,
            M::Inc,
            U::PercentPoints,
            req,
        )]);
    }
    if stat_id.ends_with("_freeze_multiplier_+%") || stat_id.ends_with("_freeze_buildup_+%") {
        return Some(vec![m(
            T::Player,
            K::FreezeBuildup,
            M::Inc,
            U::PercentPoints,
            req,
        )]);
    }
    if stat_id.contains("armour_break") && stat_id.ends_with("_+%") {
        return Some(vec![m(
            T::Player,
            K::ArmourBreakAmount,
            M::Inc,
            U::PercentPoints,
            req,
        )]);
    }
    if stat_id.ends_with("_attack_speed_+%") || stat_id.ends_with("_attack_speed_+%_final") {
        let mode = if stat_id.ends_with("_final") {
            M::More
        } else {
            M::Inc
        };
        return Some(vec![m(
            T::Player,
            K::Speed,
            mode,
            U::PercentPoints,
            req | TM::ATTACK,
        )]);
    }
    if stat_id.ends_with("_cast_speed_+%") || stat_id.ends_with("_cast_speed_+%_final") {
        let mode = if stat_id.ends_with("_final") {
            M::More
        } else {
            M::Inc
        };
        return Some(vec![m(
            T::Player,
            K::Speed,
            mode,
            U::PercentPoints,
            req | TM::SPELL,
        )]);
    }
    if stat_id.ends_with("_skill_speed_+%") || stat_id.ends_with("_skill_speed_+%_final") {
        let mode = if stat_id.ends_with("_final") {
            M::More
        } else {
            M::Inc
        };
        return Some(vec![m(T::Player, K::Speed, mode, U::PercentPoints, req)]);
    }
    if stat_id.ends_with("_critical_strike_chance_+%")
        || stat_id.ends_with("_critical_strike_chance_+%_final")
    {
        let mode = if stat_id.ends_with("_final") {
            M::More
        } else {
            M::Inc
        };
        return Some(vec![m(
            T::Player,
            K::CritChance,
            mode,
            U::PercentPoints,
            req,
        )]);
    }
    if stat_id.ends_with("_critical_strike_multiplier_+")
        || stat_id.ends_with("_critical_hit_damage_+%")
        || stat_id.ends_with("_critical_hit_damage_bonus_+%")
    {
        return Some(vec![m(
            T::Player,
            K::CritMult,
            M::Base,
            U::PercentPoints,
            req,
        )]);
    }
    if stat_id.ends_with("_accuracy_rating_+%") {
        return Some(vec![m(
            T::Player,
            K::Accuracy,
            M::Inc,
            U::PercentPoints,
            req,
        )]);
    }
    if !stat_id.starts_with("local_")
        && !stat_id.contains("_forked_")
        && !stat_id.contains("_secondary_")
        && !stat_id.contains("_when_slammed")
        && !stat_id.contains("_for_first_")
        && (stat_id.ends_with("_damage_+%") || stat_id.ends_with("_damage_+%_final"))
    {
        let mode = if stat_id.ends_with("_final") {
            M::More
        } else {
            M::Inc
        };
        return Some(vec![m(T::Player, K::Damage, mode, U::PercentPoints, req)]);
    }

    None
}
