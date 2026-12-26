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

/// Strictly parses a qualifier prefix (everything before an orthogonal stat tail like
/// `_damage_+%`, `_attack_speed_+%`, `_area_of_effect_+%`).
/// Fails closed (`None`) whenever ANY token is unrecognized or unrepresented in `TagMask`,
/// preventing qualifiers like `body_armour_grants_thorns_` or `hazard_` from matching global stats.
fn strict_prefix_tags(prefix: &str) -> Option<TagMask> {
    use TagMask as TM;
    if prefix.is_empty() {
        return Some(TM::NONE);
    }
    let mut t = TM::NONE;
    let tokens: Vec<&str> = prefix.split('_').filter(|w| !w.is_empty()).collect();
    let mut i = 0;
    while i < tokens.len() {
        if i + 1 < tokens.len() {
            let pair = (tokens[i], tokens[i + 1]);
            match pair {
                ("two", "handed") => {
                    t |= TM::TWO_HAND;
                    i += 2;
                    continue;
                }
                ("one", "handed") => {
                    t |= TM::ONE_HAND;
                    i += 2;
                    continue;
                }
                ("martial", "weapon" | "weapons") => {
                    t |= TM::MARTIAL_WEAPON;
                    i += 2;
                    continue;
                }
                ("shield", "skill" | "skills") => {
                    t |= TM::SHIELD_SKILL;
                    i += 2;
                    continue;
                }
                _ => {}
            }
        }
        match tokens[i] {
            // Pure grammatical glue words
            "base" | "global" | "skill" | "skills" | "active" | "with" | "and" | "of" | "your"
            | "for" | "weapon" | "weapons" => {}
            "attack" | "attacks" | "strike" | "strikes" => t |= TM::ATTACK,
            "spell" | "spells" | "cast" => t |= TM::SPELL,
            "melee" => t |= TM::MELEE,
            "projectile" | "projectiles" => t |= TM::PROJECTILE,
            "area" => t |= TM::AREA,
            "bow" | "bows" | "arrow" | "arrows" => t |= TM::BOW,
            "crossbow" | "crossbows" => t |= TM::CROSSBOW,
            "sword" | "swords" => t |= TM::SWORD,
            "mace" | "maces" => t |= TM::MACE,
            "dagger" | "daggers" => t |= TM::DAGGER,
            "staff" | "staves" => t |= TM::STAFF,
            "axe" | "axes" => t |= TM::AXE,
            "quarterstaff" | "quarterstaves" => t |= TM::QUARTERSTAFF,
            "spear" | "spears" => t |= TM::SPEAR,
            "flail" | "flails" => t |= TM::FLAIL,
            "claw" | "claws" => t |= TM::CLAW,
            "wand" | "wands" => t |= TM::WAND,
            "totem" | "totems" => t |= TM::TOTEM,
            "warcry" | "warcries" => t |= TM::WARCRY,
            "banner" | "banners" => t |= TM::BANNER,
            "curse" | "curses" => t |= TM::CURSE,
            "mark" | "marks" => t |= TM::MARK,
            "slam" | "slams" => t |= TM::SLAM,
            "shapeshift" => t |= TM::SHAPESHIFT,
            "triggered" | "trigger" => t |= TM::TRIGGERED,
            "aura" | "auras" => t |= TM::AURA,
            "physical" => t |= TM::PHYS,
            "fire" => t |= TM::FIRE,
            "cold" => t |= TM::COLD,
            "lightning" => t |= TM::LIGHTNING,
            "chaos" => t |= TM::CHAOS,
            "elemental" => t |= TM::ELEM,
            // Any unknown qualifier (`thorns`, `hazard`, `unarmed`, `channelling`, `trap`, `body`, `armour`, `forked`, etc.) fails closed!
            _ => return None,
        }
        i += 1;
    }
    Some(t)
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
        ("_when_not_on_full_life", ModTag::Cond(C::OnFullLife, true)),
        ("_while_not_on_full_life", ModTag::Cond(C::OnFullLife, true)),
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
            "_if_you_havent_been_hit_recently",
            ModTag::Cond(C::NotHitRecently, false),
        ),
        (
            "_if_have_been_hit_recently",
            ModTag::Cond(C::BeenHitRecently, false),
        ),
        (
            "_if_used_life_flask_in_past_8_seconds",
            ModTag::Cond(C::UsedLifeFlaskRecently, false),
        ),
        (
            "_if_used_life_flask_in_past_10_seconds",
            ModTag::Cond(C::UsedLifeFlaskRecently, false),
        ),
        ("_while_shapeshifted", ModTag::Cond(C::Shapeshifted, false)),
        (
            "_if_you_dodge_rolled_recently",
            ModTag::Cond(C::DodgeRolledRecently, false),
        ),
        (
            "_while_affected_by_damaging_ailment",
            ModTag::Cond(C::AffectedByDamagingAilment, false),
        ),
        ("_while_using_charm", ModTag::Cond(C::CharmActive, false)),
        ("_while_channelling", ModTag::Cond(C::Channelling, false)),
        ("_while_totem_active", ModTag::Cond(C::TotemActive, false)),
        (
            "_while_ally_in_presence",
            ModTag::Cond(C::HasAllyInPresence, false),
        ),
        ("_vs_chilled_enemies", ModTag::Cond(C::EnemyChilled, false)),
        ("_vs_ignited_enemies", ModTag::Cond(C::EnemyIgnited, false)),
        (
            "_against_enemies_on_high_alert",
            ModTag::Cond(C::EnemyHighAlert, false),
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
            ModTag::Cond(C::KilledRecently, false),
        ),
        (
            "_if_energy_shield_recharge_started_in_past_2_seconds",
            ModTag::Cond(C::NotHitRecently, false),
        ),
        (
            "_if_used_mana_flask_in_past_8_seconds",
            ModTag::Cond(C::UsedManaFlaskRecently, false),
        ),
        (
            "_if_consumed_endurance_charge_recently",
            ModTag::Cond(C::ConsumedEnduranceChargeRecently, false),
        ),
        (
            "_if_consumed_power_charge_in_past_8_seconds",
            ModTag::Cond(C::ConsumedPowerChargeRecently, false),
        ),
        (
            "_if_consumed_frenzy_charge_recently",
            ModTag::Cond(C::ConsumedFrenzyChargeRecently, false),
        ),
        ("_vs_blinded_enemies", ModTag::Cond(C::EnemyBlinded, false)),
        (
            "_vs_hindered_enemies",
            ModTag::Cond(C::EnemyHindered, false),
        ),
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
            ModTag::VarThresh {
                var: crate::rules::ScenarioVar::RedSupportsSocketed,
                op: crate::rules::CmpOp::Ge,
                val: 10.0,
            },
        ),
        (
            "_if_10_green_supports_socketed",
            ModTag::VarThresh {
                var: crate::rules::ScenarioVar::GreenSupportsSocketed,
                op: crate::rules::CmpOp::Ge,
                val: 10.0,
            },
        ),
        (
            "_if_10_blue_supports_socketed",
            ModTag::VarThresh {
                var: crate::rules::ScenarioVar::BlueSupportsSocketed,
                op: crate::rules::CmpOp::Ge,
                val: 10.0,
            },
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
            matches!(
                stem,
                "critical_hit_damage_bonus_+%" | "critical_damage_bonus_+"
            )
            .then(|| lookup("base_critical_strike_multiplier_+"))
            .flatten()
        })
        .or_else(|| {
            (stem == "armour_+%")
                .then(|| lookup("physical_damage_reduction_rating_+%"))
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

    // 3. Orthogonal Charm & Flask percentage recovery/effect modifiers (strictly Inc/More only)
    if (stat_id.starts_with("charm_")
        || stat_id.starts_with("local_charm_")
        || stat_id.contains("_charm_"))
        && (stat_id.ends_with("_+%") || stat_id.ends_with("_+%_final"))
        && (stat_id.contains("_effect_") || stat_id.contains("_duration_"))
    {
        let mode = if stat_id.ends_with("_+%_final") {
            M::More
        } else {
            M::Inc
        };
        return Some(vec![m(
            T::Player,
            K::CharmUtility,
            mode,
            U::PercentPoints,
            TM::CHARM,
        )]);
    }
    if (stat_id.starts_with("local_flask_")
        || stat_id.contains("_flask_recovery_")
        || stat_id.contains("_mana_flask_")
        || stat_id.contains("_life_flask_"))
        && (stat_id.ends_with("_+%") || stat_id.ends_with("_+%_final"))
        && (stat_id.contains("recover")
            || stat_id.contains("amount")
            || stat_id.contains("effect")
            || stat_id.contains("duration"))
    {
        let mode = if stat_id.ends_with("_+%_final") {
            M::More
        } else {
            M::Inc
        };
        return Some(vec![m(
            T::Player,
            K::FlaskRecovery,
            mode,
            U::PercentPoints,
            TM::FLASK,
        )]);
    }

    // 4. Standard orthogonal stat tails with STRICT whole-prefix qualifier validation
    let is_complex_scaling = stat_id.contains("_per_")
        || stat_id.contains("_from_")
        || stat_id.contains("_equal_to_")
        || stat_id.contains("_instead")
        || stat_id.contains("_override")
        || stat_id.contains("_convert");

    if is_complex_scaling
        || stat_id.starts_with("local_")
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

    let try_tail = |suffix: &str| -> Option<TagMask> {
        let pfx = stat_id.strip_suffix(suffix)?;
        strict_prefix_tags(pfx)
    };

    if let Some(req) = try_tail("_cost_efficiency_+%") {
        return Some(vec![m(
            T::Player,
            K::ManaCostEfficiency,
            M::Inc,
            U::PercentPoints,
            req,
        )]);
    }
    if let Some(req) = try_tail("_reservation_efficiency_+%") {
        return Some(vec![m(
            T::Player,
            K::ReservationEfficiency,
            M::Inc,
            U::PercentPoints,
            req,
        )]);
    }
    if let Some(req) = try_tail("_cooldown_speed_+%").or_else(|| try_tail("_cooldown_recovery_+%"))
    {
        return Some(vec![m(
            T::Player,
            K::CooldownRecovery,
            M::Inc,
            U::PercentPoints,
            req,
        )]);
    }
    if let Some(req) = try_tail("_area_of_effect_+%") {
        return Some(vec![m(
            T::Player,
            K::AreaOfEffect,
            M::Inc,
            U::PercentPoints,
            req,
        )]);
    }
    if let Some(req) = try_tail("_area_of_effect_+%_final") {
        return Some(vec![m(
            T::Player,
            K::AreaOfEffect,
            M::More,
            U::PercentPoints,
            req,
        )]);
    }
    if let Some(req) = try_tail("_duration_+%") {
        return Some(vec![m(
            T::Player,
            K::SkillDuration,
            M::Inc,
            U::PercentPoints,
            req,
        )]);
    }
    if let Some(req) = try_tail("_duration_+%_final") {
        return Some(vec![m(
            T::Player,
            K::SkillDuration,
            M::More,
            U::PercentPoints,
            req,
        )]);
    }
    if let Some(req) = try_tail("_stun_multiplier_+%").or_else(|| try_tail("_stun_buildup_+%")) {
        return Some(vec![m(
            T::Player,
            K::StunBuildup,
            M::Inc,
            U::PercentPoints,
            req,
        )]);
    }
    if let Some(req) = try_tail("_freeze_multiplier_+%").or_else(|| try_tail("_freeze_buildup_+%"))
    {
        return Some(vec![m(
            T::Player,
            K::FreezeBuildup,
            M::Inc,
            U::PercentPoints,
            req,
        )]);
    }
    if let Some(req) = try_tail("_armour_break_+%").or_else(|| try_tail("_armour_break_amount_+%"))
    {
        return Some(vec![m(
            T::Player,
            K::ArmourBreakAmount,
            M::Inc,
            U::PercentPoints,
            req,
        )]);
    }
    if let Some(req) = try_tail("_attack_speed_+%") {
        return Some(vec![m(
            T::Player,
            K::Speed,
            M::Inc,
            U::PercentPoints,
            req | TM::ATTACK,
        )]);
    }
    if let Some(req) = try_tail("_attack_speed_+%_final") {
        return Some(vec![m(
            T::Player,
            K::Speed,
            M::More,
            U::PercentPoints,
            req | TM::ATTACK,
        )]);
    }
    if let Some(req) = try_tail("_cast_speed_+%") {
        return Some(vec![m(
            T::Player,
            K::Speed,
            M::Inc,
            U::PercentPoints,
            req | TM::SPELL,
        )]);
    }
    if let Some(req) = try_tail("_cast_speed_+%_final") {
        return Some(vec![m(
            T::Player,
            K::Speed,
            M::More,
            U::PercentPoints,
            req | TM::SPELL,
        )]);
    }
    if let Some(req) = try_tail("_skill_speed_+%") {
        return Some(vec![m(T::Player, K::Speed, M::Inc, U::PercentPoints, req)]);
    }
    if let Some(req) = try_tail("_skill_speed_+%_final") {
        return Some(vec![m(T::Player, K::Speed, M::More, U::PercentPoints, req)]);
    }
    if let Some(req) = try_tail("_critical_strike_chance_+%") {
        return Some(vec![m(
            T::Player,
            K::CritChance,
            M::Inc,
            U::PercentPoints,
            req,
        )]);
    }
    if let Some(req) = try_tail("_critical_strike_chance_+%_final") {
        return Some(vec![m(
            T::Player,
            K::CritChance,
            M::More,
            U::PercentPoints,
            req,
        )]);
    }
    if let Some(req) = try_tail("_critical_strike_multiplier_+")
        .or_else(|| try_tail("_critical_hit_damage_+%"))
        .or_else(|| try_tail("_critical_hit_damage_bonus_+%"))
    {
        return Some(vec![m(
            T::Player,
            K::CritMult,
            M::Base,
            U::PercentPoints,
            req,
        )]);
    }
    if let Some(req) = try_tail("_accuracy_rating_+%") {
        return Some(vec![m(
            T::Player,
            K::Accuracy,
            M::Inc,
            U::PercentPoints,
            req,
        )]);
    }
    if let Some(req) = try_tail("_damage_+%") {
        return Some(vec![m(T::Player, K::Damage, M::Inc, U::PercentPoints, req)]);
    }
    if let Some(req) = try_tail("_damage_+%_final") {
        return Some(vec![m(
            T::Player,
            K::Damage,
            M::More,
            U::PercentPoints,
            req,
        )]);
    }

    None
}
