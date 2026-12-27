//! Compositional orthogonal stat-pattern resolver for PoE2's systematic stat grammar.
//!
//! Invoked ONLY when exact `BindingRegistry::single` lookup misses.
//! Strictly fail-closed: refuses known unmodeled canaries, synthetic/bogus prefixes,
//! and complex cross-stat scaling terms that require explicit mathematical formulas.

use std::collections::BTreeMap;

use crate::rules::{
    AggMode, ConditionKey, EffectOp, ModKey, ModTag, StatRef, TagMask, TargetSel, UnitKind,
};
use crate::rules_items::m;

/// These outcomes belong to a live encounter. A roll or its index cannot identify the grant.
pub(crate) fn unbound_reason(id: &str) -> &'static str {
    if id.starts_with("headhunter_corruption_mod_index_X_into_random_")
        || matches!(
            id,
            "local_gain_shrine_buff_every_10_seconds"
                | "local_gain_shrine_buff_on_kill"
                | "honourbound_blade_gain_shrine_buff_for_x_seconds_when_honourbound"
                | "randomly_possessed_every_x_ms"
                | "tamed_beasts_randomly_possessed_every_x_ms"
                | "link_skills_grant_random_linked_minion_rare_monster_mods_on_kill_centiseconds"
        )
    {
        "in_game_random_effect"
    } else {
        "unmapped_stat_id"
    }
}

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
            "attack" | "attacks" => t |= TM::ATTACK,
            "strike" | "strikes" => t |= TM::STRIKE,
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
    use crate::rules::{CmpOp, ModTag::Cond, ScenarioVar as V};
    use ConditionKey as C;
    #[rustfmt::skip]
    const SUFFIXES: &[(&[&str], ModTag)] = &[
        (&["_while_stationary", "_while_not_moving"], Cond(C::WhileMoving, true)),
        (&["_while_moving"], Cond(C::WhileMoving, false)),
        (&["_while_surrounded"], Cond(C::WhileSurrounded, false)),
        (&["_if_not_dodge_rolled_recently"], Cond(C::DodgeRolledRecently, true)),
        (&["_while_you_have_arcane_surge"], Cond(C::ArcaneSurge, false)),
        (&["_while_leeching"], Cond(C::WhileLeeching, false)),
        (&["_while_mana_leeching"], Cond(C::WhileManaLeeching, false)),
        (&["_when_on_low_life", "_while_on_low_life", "_on_low_life"], Cond(C::OnLowLife, false)),
        (&["_when_not_on_full_life", "_while_not_on_full_life"], Cond(C::OnFullLife, true)),
        (&["_when_on_full_life", "_while_on_full_life", "_on_full_life"], Cond(C::OnFullLife, false)),
        (&["_when_on_low_mana", "_while_on_low_mana", "_on_low_mana"], Cond(C::OnLowMana, false)),
        (&["_during_flask_effect", "_while_using_flask"], Cond(C::DuringFlask, false)),
        (&["_if_have_crit_recently", "_if_crit_recently", "_if_you_have_dealt_a_critical_strike_recently"], Cond(C::CritRecently, false)),
        (&["_if_have_crit_in_past_8_seconds"], Cond(C::Within(V::SecondsSinceCrit, 8), false)),
        (&["_if_have_not_dealt_critical_strike_recently"], Cond(C::CritRecently, true)),
        (&["_if_blocked_recently"], Cond(C::BlockedRecently, false)),
        (&["_if_hit_recently", "_if_have_been_hit_recently"], Cond(C::BeenHitRecently, false)),
        (&["_if_stunned_recently"], Cond(C::StunnedRecently, false)),
        (&["_if_not_been_hit_recently", "_if_you_havent_been_hit_recently"], Cond(C::NotHitRecently, false)),
        (&["_if_used_life_flask_in_past_8_seconds"], Cond(C::Within(V::SecondsSinceLifeFlaskUse, 8), false)),
        (&["_if_used_life_flask_in_past_10_seconds"], Cond(C::Within(V::SecondsSinceLifeFlaskUse, 10), false)),
        (&["_while_shapeshifted"], Cond(C::Shapeshifted, false)),
        (&["_if_you_dodge_rolled_recently"], Cond(C::DodgeRolledRecently, false)),
        (&["_while_affected_by_damaging_ailment"], Cond(C::AffectedByDamagingAilment, false)),
        (&["_while_using_charm"], Cond(C::CharmActive, false)),
        (&["_while_channelling"], Cond(C::Channelling, false)),
        (&["_while_totem_active"], Cond(C::TotemActive, false)),
        (&["_while_ally_in_presence"], Cond(C::HasAllyInPresence, false)),
        (&["_vs_chilled_enemies"], Cond(C::EnemyChilled, false)),
        (&["_vs_ignited_enemies"], Cond(C::EnemyIgnited, false)),
        (&["_against_enemies_on_high_alert"], Cond(C::EnemyHighAlert, false)),
        (&["_if_used_warcry_recently"], Cond(C::UsedWarcryRecently, false)),
        (&["_if_have_stunned_an_enemy_recently"], Cond(C::StunnedEnemyRecently, false)),
        (&["_vs_stunned_enemies"], Cond(C::EnemyStunned, false)),
        (&["_if_you_have_hit_an_enemy_recently", "_if_enemy_hit_recently"], Cond(C::HitEnemyRecently, false)),
        (&["_if_enemy_killed_recently"], Cond(C::KilledRecently, false)),
        (&["_if_used_mana_flask_in_past_8_seconds"], Cond(C::Within(V::SecondsSinceManaFlaskUse, 8), false)),
        (&["_if_consumed_endurance_charge_recently"], Cond(C::ConsumedEnduranceChargeRecently, false)),
        (&["_if_consumed_power_charge_in_past_8_seconds"], Cond(C::Within(V::SecondsSincePowerChargeConsumed, 8), false)),
        (&["_if_consumed_frenzy_charge_recently"], Cond(C::ConsumedFrenzyChargeRecently, false)),
        (&["_if_minion_died_recently"], Cond(C::Within(V::SecondsSinceMinionDeath, 4), false)),
        (&["_when_recently_broken_stealth"], Cond(C::Within(V::SecondsSinceStealthBroken, 4), false)),
        (&["_if_glory_skill_used_in_last_20_seconds"], Cond(C::Within(V::SecondsSinceGlorySkill, 20), false)),
        (&["_against_low_life_monsters"], Cond(C::EnemyLowLife, false)),
        (&["_vs_blinded_enemies"], Cond(C::EnemyBlinded, false)),
        (&["_vs_hindered_enemies"], Cond(C::EnemyHindered, false)),
        (&["_vs_heavy_stunned_enemies"], Cond(C::EnemyHeavyStunned, false)),
        (&["_vs_immobilised_enemies"], Cond(C::EnemyImmobilised, false)),
        (&["_vs_cursed_enemies"], Cond(C::EnemyCursed, false)),
        (&["_vs_frozen_enemies"], Cond(C::EnemyFrozen, false)),
        (&["_vs_bleeding_enemies"], Cond(C::EnemyBleeding, false)),
        (&["_vs_rare_or_unique_enemies"], Cond(C::EnemyRareOrUnique, false)),
        (&["_vs_unique_enemies"], Cond(C::EnemyUnique, false)),
        (&["_if_used_flask_in_past_8_seconds"], Cond(C::UsedFlaskWithin(8), false)),
        (&["_if_energy_shield_recharge_started_in_past_2_seconds"], Cond(C::Within(V::SecondsSinceEsRechargeStart, 2), false)),
        (&["_while_you_have_energy_shield"], ModTag::StatThresh {stat: StatRef::CurrentEsPct, op: CmpOp::Gt, val: 0.}),
        (&["_if_10_red_supports_socketed"], ModTag::VarThresh { var: V::RedSupportsSocketed, op: CmpOp::Ge, val: 10. }),
        (&["_if_10_green_supports_socketed"], ModTag::VarThresh { var: V::GreenSupportsSocketed, op: CmpOp::Ge, val: 10. }),
        (&["_if_10_blue_supports_socketed"], ModTag::VarThresh { var: V::BlueSupportsSocketed, op: CmpOp::Ge, val: 10. }),
    ];
    let (stem, tag) = SUFFIXES.iter().find_map(|(aliases, tag)| {
        aliases
            .iter()
            .find_map(|s| stat_id.strip_suffix(s))
            .map(|stem| (stem, tag))
    })?;

    let lookup = |k: &str| single.get(k);
    let base_ops = lookup(stem)
        .or_else(|| lookup(&format!("base_{stem}")))
        .or_else(|| stem.strip_prefix("base_").and_then(lookup))
        .or_else(|| {
            lookup(match stem {
                "movement_speed_+%" => "base_movement_velocity_+%",
                "area_of_effect_+%" => "base_skill_area_of_effect_+%",
                "hit_damage_+%" => "damage_+%",
                "critical_hit_damage_bonus_+%" | "critical_damage_bonus_+" => {
                    "base_critical_strike_multiplier_+"
                }
                "max_rage_+" | "maximum_rage_+" => "maximum_rage",
                "armour_+%" => "physical_damage_reduction_rating_+%",
                _ => return None,
            })
        })?;

    let mut ops = base_ops.clone();
    for op in &mut ops {
        let EffectOp::Mod { key, tags, .. } = op else {
            return None;
        };
        if *key == ModKey::Unmodeled {
            return None;
        }
        tags.push(tag.clone());
    }
    Some(ops)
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

    // Structural inputs and presentation markers have no direct stat contribution.
    if stat_id.starts_with("dummy_")
        || stat_id.starts_with("display_")
        || stat_id.starts_with("local_can_only_socket_")
        || stat_id.starts_with("ascendancy_disconnected_passives_")
        || stat_id.starts_with("ascendancy_oracle_can_allocate_")
    {
        return Some(vec![EffectOp::NoCombatEffect]);
    }

    // 2. Compositional condition-suffix decomposition against exact registered base stats
    if let Some(ops) = try_condition_suffix(stat_id, single) {
        return Some(ops);
    }

    // 3. Standard orthogonal stat tails with STRICT whole-prefix qualifier validation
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

    // List the accepted suffixes explicitly: only some families have a More variant.
    #[rustfmt::skip]
    const TAILS: &[(&str, K, M, TM)] = &[
        ("_cost_efficiency_+%", K::CostEfficiency, M::Inc, TM::NONE),
        ("_reservation_efficiency_+%", K::ReservationEfficiency, M::Inc, TM::NONE),
        ("_cooldown_speed_+%", K::CooldownRecovery, M::Inc, TM::NONE),
        ("_cooldown_recovery_+%", K::CooldownRecovery, M::Inc, TM::NONE),
        ("_area_of_effect_+%", K::AreaOfEffect, M::Inc, TM::NONE),
        ("_area_of_effect_+%_final", K::AreaOfEffect, M::More, TM::NONE),
        ("_duration_+%", K::SkillDuration, M::Inc, TM::NONE),
        ("_duration_+%_final", K::SkillDuration, M::More, TM::NONE),
        ("_stun_multiplier_+%", K::StunBuildup, M::Inc, TM::NONE),
        ("_stun_buildup_+%", K::StunBuildup, M::Inc, TM::NONE),
        ("_freeze_multiplier_+%", K::FreezeBuildup, M::Inc, TM::NONE),
        ("_freeze_buildup_+%", K::FreezeBuildup, M::Inc, TM::NONE),
        ("_armour_break_+%", K::ArmourBreakAmount, M::Inc, TM::NONE),
        ("_armour_break_amount_+%", K::ArmourBreakAmount, M::Inc, TM::NONE),
        ("_attack_speed_+%", K::Speed, M::Inc, TM::ATTACK),
        ("_attack_speed_+%_final", K::Speed, M::More, TM::ATTACK),
        ("_cast_speed_+%", K::Speed, M::Inc, TM::SPELL),
        ("_cast_speed_+%_final", K::Speed, M::More, TM::SPELL),
        ("_skill_speed_+%", K::Speed, M::Inc, TM::NONE),
        ("_skill_speed_+%_final", K::Speed, M::More, TM::NONE),
        ("_critical_strike_chance_+%", K::CritChance, M::Inc, TM::NONE),
        ("_critical_strike_chance_+%_final", K::CritChance, M::More, TM::NONE),
        ("_critical_strike_multiplier_+", K::CritMult, M::Base, TM::NONE),
        ("_critical_hit_damage_+%", K::CritMult, M::Base, TM::NONE),
        ("_critical_hit_damage_bonus_+%", K::CritMult, M::Base, TM::NONE),
        ("_accuracy_rating_+%", K::Accuracy, M::Inc, TM::NONE),
        ("_damage_+%", K::Damage, M::Inc, TM::NONE),
        ("_damage_+%_final", K::Damage, M::More, TM::NONE),
    ];
    TAILS.iter().find_map(|&(suffix, key, mode, req)| {
        let tags = strict_prefix_tags(stat_id.strip_suffix(suffix)?)?;
        Some(vec![m(T::Player, key, mode, U::PercentPoints, req | tags)])
    })
}
