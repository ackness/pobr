//! Compositional orthogonal stat-pattern resolver for PoE2's systematic stat grammar.
//!
//! Invoked ONLY when exact `BindingRegistry::single` lookup misses.
//! Every modifier must consume its full scope before it can affect a calculation.

use std::collections::BTreeMap;

use crate::rules::dsl::{FLAT, INC, MORE, OVERRIDE_PCT, PERCENT, m, modifier, per};
use crate::rules::{
    AggMode, ConditionKey, EffectOp, ModKey, ModTag, StatRef, TagMask, TargetSel, UnitKind,
};

/// Classify only unresolved effects. A known probability or a fixed grant can
/// still have a normal binding, regardless of the item that supplied it.
pub(crate) fn unbound_reason(id: &str, fallback: &'static str) -> &'static str {
    if id.starts_with("local_unique_jewel_alternate_tree_")
        || id.starts_with("local_historic_abyss_jewel_")
        || id.starts_with("local_historic_jewel_override_")
    {
        "unmodeled_alternate_tree"
    } else if id == "head_hunt_without_a_corpse"
        || id == "decimating_strike"
        || id.contains("monster_mods_on_kill")
        || id.contains("_gain_abyssal_modifier_")
        || id.rsplit_once("_chance_%_for_").is_some_and(|(_, tail)| {
            matches!(tail.split_once('_'), Some((n, "mod" | "mods")) if n.parse::<u16>().is_ok())
        })
        || id.contains("gain_shrine_buff_")
        || id.contains("randomly_possessed_")
        || id
            .split('_')
            .any(|word| matches!(word, "random" | "randomise"))
    {
        "in_game_random_effect"
    } else if matches!(
        id,
        // Data boundary: locked game-pack.json carries only primary quality stats, not alternate Thaumaturgy quality rows.
        "ascendancy_gemling_enable_thaumaturgy_quality_stats"
        // Requires character-wide gem attribute-requirement weighting and unextracted Thaumaturgical Dynamism buff parameters.
        | "ascendancy_gemling_charge_generator_buff_display"
        // Reflected self-curses feed enemy-style debuff formulas back onto player stats with live uptime and self-curse effect.
        | "curses_reflected_to_self"
        // Sequential crossbow barrage volley cadence, recoil debuff stacks, and per-projectile cooldown expenditure.
        | "projectiles_crossbow_barrage"
        // Incoming multi-ailment concurrency cap on player (PoBR does not simulate live enemy ailment stacks on self).
        | "cannot_have_more_than_1_damaging_ailment"
        // Dual-hand Parry infliction/retention/duration state machine (Greentusk & parry duration mods).
        | "local_unique_greentusk"
        | "additional_parry_duration_seconds"
        // Multi-stack Impale pool depth / multi-extraction / Electrified Impale explosion + chain beam.
        | "surpassing_chance_%_to_extract_up_to_an_additional_impale_stack"
        | "number_of_additional_maximum_impale_stacks"
        | "extract_up_to_X_additional_impale_stacks_on_hit"
        | "local_impales_are_electrified"
        // Crossbow Heat cross-skill accumulation and consumption resource.
        | "non_skill_all_damage_%_as_fire_if_heat_is_consumed"
        | "active_skill_all_damage_%_as_fire_if_heat_is_consumed"
        | "ignite_effect_+%_final_if_heat_is_consumed"
        | "consume_X_heat_on_skill_use"
        // Multi-projectile single-target shotgun overlap count depends on target hitbox geometry.
        | "projectiles_can_shotgun"
        | "ignite_duration_+%_per_shotgun_pellet_hit"
        | "incendiary_shot_ignite_duration_+%_final_per_shotgun_pellet_hit"
        // Cross-weapon grenade eligibility + 10 Mana Flask charge cost per grenade.
        | "keystone_trarthan_rebellion_technique"
        // Glory generated from life spent across other skills in rotation.
        | "active_skill_generates_%_of_life_spent_as_glory"
        // Self-hit fire damage triggered on every enemy ignite event.
        | "fire_damage_taken_when_enemy_ignited"
        // Dodge-roll missing-ES guard and ES-scaled maximum guard cap.
        | "gain_guard_equal_to_%_of_your_missing_energy_shield_for_4_seconds_on_dodge_roll"
        | "maximum_guard_is_based_on_energy_shield"
        // Satiated / Blood Ground moving ground-effect ramp.
        | "bat_idol_drop_blood_ground_while_moving"
        | "gain_stack_of_satiated_every_X_ms_while_on_blood_ground"
        | "gain_onslaught_while_at_maximum_stacks_of_satiated"
        // Multi-target on-kill Decay propagation.
        | "inflict_%_of_killed_targets_decay_to_another_target"
    ) || id.starts_with("crossbow_barrage_")
        || requires_history(id)
        || needs_recipient_state(id)
    {
        "complex_mechanic"
    } else {
        fallback
    }
}

// A minion's own event or life state cannot be inferred from its owner.
// Explicit owner conditions and effects against a target still use the shared scenario.
fn needs_recipient_state(id: &str) -> bool {
    if matches!(
        id,
        "keystone_emergency_aid"
            | "totems_cannot_die_if_summoned_recently"
            | "damage_removed_from_your_nearest_totem_before_life_or_es_%"
            | "allies_in_your_presence_share_charges_with_you"
            | "remnants_affect_allies_in_presence_instead"
            | "tame_beast_can_target_unique_beasts"
    ) || id.starts_with("tame_beasts_unique_")
    {
        return true;
    }
    let Some(("minion" | "companion" | "minions" | "companions", rest)) = id.split_once('_') else {
        return false;
    };
    rest.rsplit_once("_if_")
        .and_then(|(_, event)| event.trim_prefix("have_").strip_suffix("_recently"))
        .is_some_and(|verb| !verb.contains('_'))
        || matches!(rest.rsplit_once("_on_"), Some((stem, "full_life" | "low_life" | "low_mana"))
            if !stem.ends_with("_enemies") && !stem.ends_with("_you"))
}

fn requires_history(id: &str) -> bool {
    // Neither a snapshot interval nor a Seal limit tells us what was stored at cast time.
    // Agility (`BD[3450]`, `templates=[]`) grants Sprinting benefits for a travel-distance budget after an airborne leap landing.
    let stored = id.contains("_until_moved_")
        || id == "grant_agility_for_X_units_travelled_on_landing"
        || id.ends_with("_snapshot_interval")
        || id.ends_with("_maximum_snapshots")
        || id.starts_with("seal_gain_")
        // Unleash's damage penalty applies only to repeats from broken seals.
        || id == "support_spell_rapid_fire_repeat_use_damage_+%_final"
        || id.contains("_blood_tithe_")
        || id.split('_').any(|w| matches!(w, "skill" | "spell"))
            && id
                .split('_')
                .any(|w| matches!(w, "seal" | "seals" | "sealed"));
    // Killstreak (`BD[327]`, `stats=[]`) unlocks 11 C++-hardcoded zone kill milestones across an 8s reset timer.
    // Reaper's Touch (`BD[3325]`/`T[706]`, `stats=[]`) spends stacks from prior Rare/Unique kills to instant-kill Normal/Magic targets.
    // Gruelling Madness (`BD[3090]`, `templates=[]`) ramps enemy slow potency at 1/s in presence and decays at 1/2s.
    let repeated = id.contains("_every_") && id.contains("_seconds_while_")
        || id == "gain_X_killstreak_per_monster_power_on_kill"
        || id == "gain_X_reapers_touch_per_monster_power_of_slain_rare_or_unique_enemies"
        || id == "enemies_in_your_presence_gain_a_stack_of_gruelling_madness_every_second"
        || id == "support_demolisher_physical_damage_taken_+%_on_fully_armour_breaking_up_to_20%"
        || id.contains("_per_second_ever_")
        || id.ends_with("_while_undying");
    let previous_hits = id == "crushing_blow"
        || id.ends_with("_youve_been_hit_with_recently")
        || id.ends_with("_seconds_after_being_hit")
        || id.ends_with("_recently") && id.contains("_per_") && id.contains("_damage_taken")
        || id.ends_with("_damage_blocked_on_block")
        || id
            .split('_')
            .any(|w| matches!(w, "adaptation" | "adaptations"));
    let spent_resources = id.ends_with("_when_flask_effect_ends")
        || id.ends_with("_to_activate_expended_charms")
        || id.contains("_after_spending_") && id.contains("_every_")
        || id.contains("_if_you_have_") && id.ends_with("_infusion")
        || id.contains("_per_active_") && id.ends_with("_consumed");
    // Guiding Palm Fire/Cold/Lightning Shrines (`T[473]`/`T[474]`/`T[475]`) have 0 gain-as-element and cast periodic spells.
    // The Bodach (`Mod[4427]`) manifests every `X`s +- 500ms delay to cast random `GSHauntedWendigo*` monster spells.
    let triggered = id.contains("_triggers_")
        || matches!(
            id,
            "has_unique_fire_shrine_effect"
                | "has_unique_cold_shrine_effect"
                | "has_unique_lightning_shrine_effect"
                | "the_wendigo_manifests_every_x_seconds"
                | "the_wendigo_manifests_+%_faster_per_enemy_power_in_your_presence"
                | "the_wendigo_manifestation_delay_randomisation_ms"
        )
        || id.contains("_per_supported_skill_trigger_or_use_recently")
        || id == "support_armour_explosion"
        || id.contains("_create_orb_on_")
        || id.strip_circumfix("dummy_display_", "_trigger").is_some()
        || id.contains("_triggered_on_")
        || id.contains("_hits_trigger_")
        || id.starts_with("consume_") && id.contains("_to_trigger_")
        || (id.starts_with("trigger_") || id.starts_with("triggers_") || id.contains("_trigger_"))
            && ["_on_", "_when_", "_after_", "_once_every_"]
                .iter()
                .any(|p| id.contains(p));
    stored || repeated || previous_hits || spent_resources || triggered
}

fn weapon_tag(word: &str) -> Option<TagMask> {
    use TagMask as TM;
    Some(match word {
        "bow" | "bows" => TM::BOW,
        "crossbow" | "crossbows" => TM::CROSSBOW,
        "sword" | "swords" => TM::SWORD,
        "mace" | "maces" => TM::MACE,
        "dagger" | "daggers" => TM::DAGGER,
        "staff" | "staves" => TM::STAFF,
        "axe" | "axes" => TM::AXE,
        "quarterstaff" | "quarterstaves" => TM::QUARTERSTAFF,
        "spear" | "spears" => TM::SPEAR,
        "flail" | "flails" => TM::FLAIL,
        "claw" | "claws" => TM::CLAW,
        "wand" | "wands" => TM::WAND,
        "martial_weapon" | "martial_weapons" => TM::MARTIAL_WEAPON,
        "melee_weapon" | "melee_weapons" => TM::MELEE_WEAPON,
        "weapon" | "weapons" => TM::WEAPON,
        _ => return None,
    })
}

/// Strictly parses a qualifier prefix (everything before an orthogonal stat tail like
/// `_damage_+%`, `_attack_speed_+%`, `_area_of_effect_+%`).
/// Fails closed (`None`) whenever ANY token is unrecognized or unrepresented in `TagMask`,
/// refusing unknown scopes before they can become global bonuses.
fn strict_prefix_tags(prefix: &str, req: TagMask) -> Option<TagMask> {
    use TagMask as TM;
    let mut t = TM::NONE;
    let mut with_weapon = false;
    let mut typed = false;
    let mut tokens = prefix.split('_').peekable();
    while let Some(word) = tokens.next() {
        let pair = match (word, tokens.peek().copied()) {
            ("two", Some("handed")) => Some(TM::TWO_HAND),
            ("one", Some("handed")) => Some(TM::ONE_HAND),
            ("martial", Some("weapon" | "weapons")) => Some(TM::MARTIAL_WEAPON),
            ("shield", Some("skill" | "skills")) => Some(TM::SHIELD_SKILL),
            ("fragment", Some("skill" | "skills")) => Some(TM::FRAGMENT),
            ("rain", Some("skill" | "skills")) => Some(TM::RAIN),
            _ => None,
        };
        if let Some(tag) = pair {
            t |= tag;
            tokens.next();
            if matches!(tag, TM::ONE_HAND | TM::TWO_HAND) && tokens.next_if_eq(&"melee").is_some() {
                t |= TM::MELEE_WEAPON | TM::ATTACK;
            }
            continue;
        }
        if let Some(weapon) = weapon_tag(word) {
            // A second weapon token can be part of a named skill, e.g. Lightning Spear.
            if with_weapon {
                return None;
            }
            t |= weapon;
            with_weapon = true;
            continue;
        }
        match word {
            "base" | "global" | "skill" | "skills" | "active" => {}
            "attack" | "attacks" => t |= TM::ATTACK,
            // An element before "Strike" may name a skill rather than restrict a hit.
            "strike" | "strikes" if t == TM::NONE || t == TM::MELEE || t == TM::ATTACK => {
                t |= TM::STRIKE
            }
            "spell" | "spells" | "cast" => t |= TM::SPELL,
            "melee" => t |= TM::MELEE,
            "projectile" | "projectiles" => t |= TM::PROJECTILE,
            "area" => t |= TM::AREA,
            "totem" | "totems" => t |= TM::TOTEM,
            "ballista" | "ballistas" => t |= TM::BALLISTA,
            "merging" => t |= TM::MERGING,
            "grenade" | "grenades" => t |= TM::GRENADE,
            // Element + Trap is a skill name, not a damage qualifier.
            "trap" | "traps" if t == TM::NONE => t |= TM::TRAP,
            "channelled" | "channelling" => t |= TM::CHANNEL,
            "warcry" | "warcries" => t |= TM::WARCRY,
            "banner" | "banners" => t |= TM::BANNER,
            "curse" | "curses" => t |= TM::CURSE,
            "mark" | "marks" => t |= TM::MARK,
            "slam" | "slams" => t |= TM::SLAM,
            "shapeshift" => t |= TM::SHAPESHIFT,
            "triggered" | "trigger" => t |= TM::TRIGGERED,
            "aura" | "auras" => t |= TM::AURA,
            "elemental" => t |= TM::ELEM,
            _ if !typed => {
                t |= TM::element_req(crate::DamageType::from_name(word)?);
                typed = true;
            }
            _ => return None,
        }
    }
    // A weapon qualifier restricts attacks. "spell_bow" instead means while wielding.
    if with_weapon && !t.matches(TM::SPELL, TM::NONE) {
        t |= TM::ATTACK;
    }
    // A requirement is an intersection. Alternatives need separate effects.
    let t = t | req;
    (!t.matches(TM::ATTACK | TM::SPELL, TM::NONE)
        && !t.matches(TM::ONE_HAND | TM::TWO_HAND, TM::NONE))
    .then_some(t)
}

// A step belongs to the source state. The receiving actor is chosen by the base stat.
pub(crate) fn step_suffix(id: &str) -> Option<(&str, ModTag)> {
    use crate::rules::ScenarioVar as V;
    let (stem, tail) = id.rsplit_once("_per_")?;
    let (div, unit) = match tail.split_once('_') {
        Some(("five", unit)) => (5., unit),
        Some((n, _)) if n.ends_with('%') || n.starts_with(|c: char| c.is_ascii_digit()) => {
            let digits = n.trim_suffix('%');
            let step = digits.parse::<std::num::NonZeroU16>().ok()?;
            (f64::from(step.get()), tail[digits.len()..].trim_prefix("_"))
        }
        _ => (1., tail),
    };
    let tag = match unit {
        "level" | "levels" => {
            let base = match stem {
                "life" => "base_maximum_life",
                "mana" => "base_maximum_mana",
                "energy_shield" => "base_maximum_energy_shield",
                "spirit_+" => "base_spirit",
                "local_hand_wraps_evasion_rating" => "local_base_evasion_rating",
                "local_hand_wraps_energy_shield" => "local_energy_shield",
                "local_hand_wraps_ward" => "local_ward",
                _ => stem,
            };
            return Some((base, per(StatRef::Level, div)));
        }
        "strength" | "str" => per(StatRef::Strength, div),
        "dexterity" | "dex" => per(StatRef::Dexterity, div),
        "intelligence" | "int" => per(StatRef::Intelligence, div),
        "of_your_lowest_attribute" => per(StatRef::LowestAttribute, div),
        "max_life" => per(StatRef::MaxLife, div),
        "%_chance_to_deflect_each_hit" => per(StatRef::DeflectChance, div),
        "elemental_resistance_below_50%" => per(StatRef::LowElementalResists, div),
        "shield_armour" => per(StatRef::ShieldArmour, div),
        "shield_evasion" | "shield_evasion_rating" => per(StatRef::ShieldEvasion, div),
        "shield_armour_and_evasion_rating" => per(StatRef::ShieldArmourOrEvasion, div),
        "rage" => ModTag::per_var(V::Rage, div),
        "power_charge" => ModTag::per_var(V::PowerCharges, div),
        "endurance_charge" => ModTag::per_var(V::EnduranceCharges, div),
        "frenzy_charge" => ModTag::per_var(V::FrenzyCharges, div),
        "sacrificial_flame" => ModTag::per_var(V::SacrificialFlames, div),
        "equipped_corrupted_item" => ModTag::per_var(V::CorruptedItems, div),
        _ => return None,
    };
    Some((stem, tag))
}

/// Only events with an observed clock can supply arbitrary window lengths.
fn event_window(id: &str) -> Option<(&str, ModTag)> {
    use {crate::rules::ScenarioVar as V, ConditionKey as C};
    let (body, time) = id.strip_suffix("_seconds")?.rsplit_once('_')?;
    let (stem, event) = body.rsplit_once("_if_")?;
    let (event, period) = event.rsplit_once("_in_")?;
    if !matches!(period, "past" | "last") || time.starts_with(['0', '+']) {
        return None;
    }
    let seconds = time.parse().ok()?;
    let clock = match event {
        "crit" | "have_crit" => V::SecondsSinceCrit,
        "used_life_flask" => V::SecondsSinceLifeFlaskUse,
        "used_mana_flask" | "you_have_used_a_mana_flask" => V::SecondsSinceManaFlaskUse,
        "used_flask" => return Some((stem, C::UsedFlaskWithin(seconds).into())),
        "consumed_power_charge" => V::SecondsSincePowerChargeConsumed,
        "consumed_endurance_charge" => V::SecondsSinceEnduranceChargeConsumed,
        "consumed_frenzy_charge" => V::SecondsSinceFrenzyChargeConsumed,
        "energy_shield_recharge_started" => V::SecondsSinceEsRechargeStart,
        "glory_skill_used" => V::SecondsSinceGlorySkill,
        "lost_archon" => V::SecondsSinceArchonLost,
        "melee_hit" => V::SecondsSinceMeleeHit,
        _ => return None,
    };
    Some((stem, C::Within(clock, seconds).into()))
}

/// Apply a condition or per-stack scaling to the whole underlying effect.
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
        (&["_while_there_no_enemies_surrounding_you"], Cond(C::NoNearbyEnemies, false)),
        (&["_against_full_life_enemies", "_vs_enemies_on_full_life"], Cond(C::EnemyFullLife, false)),
        (&["_if_not_dodge_rolled_recently"], Cond(C::NotDodgeRolledRecently, false)),
        (&["_if_cast_spell_recently"], Cond(C::CastSpellRecently, false)),
        (&["_if_not_cast_spell_recently"], Cond(C::NotCastSpellRecently, false)),
        (&["_if_sprinted_recently"], Cond(C::SprintedRecently, false)),
        (&["_while_you_have_arcane_surge"], Cond(C::ArcaneSurge, false)),
        (&["_while_archon", "_while_affected_by_archon"], Cond(C::ArchonActive, false)),
        (&["_while_dual_wielding"], Cond(C::DualWielding, false)),
        (&["_while_bleeding"], Cond(C::WhileBleeding, false)),
        (&["_while_ignited"], Cond(C::WhileIgnited, false)),
        (&["_while_chilled"], Cond(C::WhileChilled, false)),
        (&["_while_frozen"], Cond(C::WhileFrozen, false)),
        (&["_while_shocked"], Cond(C::WhileShocked, false)),
        (&["_while_poisoned"], Cond(C::WhilePoisoned, false)),
        (&["_while_es_full"], Cond(C::OnFullEs, false)),
        (&["_while_in_stealth"], Cond(C::InStealth, false)),
        (&["_while_not_on_low_mana"], Cond(C::OnLowMana, true)),
        (&["_if_helmet_grants_higher_armour_than_evasion"], Cond(C::HelmetArmourGtEvasion, false)),
        (&["_if_helmet_grants_higher_evasion_than_armour"], Cond(C::HelmetEvasionGtArmour, false)),
        (&["_if_majority_red_supports_socketed"], Cond(C::MajorityRedSupports, false)),
        (&["_if_majority_green_supports_socketed"], Cond(C::MajorityGreenSupports, false)),
        (&["_if_majority_blue_supports_socketed"], Cond(C::MajorityBlueSupports, false)),
        (&["_while_leeching"], Cond(C::WhileLeeching, false)),
        (&["_while_life_leeching"], Cond(C::WhileLifeLeeching, false)),
        (&["_while_energy_shield_leeching"], Cond(C::WhileEsLeeching, false)),
        (&["_while_mana_leeching"], Cond(C::WhileManaLeeching, false)),
        (&["_when_on_low_life", "_while_on_low_life", "_on_low_life"], Cond(C::OnLowLife, false)),
        (&["_when_not_on_full_life", "_while_not_on_full_life"], Cond(C::OnFullLife, true)),
        (&["_when_on_full_life", "_while_on_full_life", "_on_full_life"], Cond(C::OnFullLife, false)),
        (&["_when_on_low_mana", "_while_on_low_mana", "_on_low_mana"], Cond(C::OnLowMana, false)),
        (&["_during_flask_effect", "_while_using_flask"], Cond(C::DuringFlask, false)),
        (&["_during_mana_flask_effect"], Cond(C::DuringManaFlask, false)),
        (&["_if_have_crit_recently", "_if_crit_recently", "_if_you_have_dealt_a_critical_strike_recently"], Cond(C::CritRecently, false)),
        (&["_if_have_not_dealt_critical_strike_recently"], Cond(C::NotCritRecently, false)),
        (&["_if_you_have_deflected_a_hit_recently"], Cond(C::DeflectedHitRecently, false)),
        (&["_if_blocked_recently", "_if_have_blocked_recently"], Cond(C::BlockedRecently, false)),
        (&["_if_hit_recently", "_if_have_been_hit_recently"], Cond(C::BeenHitRecently, false)),
        (&["_if_stunned_recently", "_if_you_have_been_stunned_recently"], Cond(C::StunnedRecently, false)),
        (&["_if_not_been_hit_recently", "_if_have_not_been_hit_recently", "_if_you_havent_been_hit_recently"], Cond(C::NotHitRecently, false)),
        (&["_while_shapeshifted"], Cond(C::Shapeshifted, false)),
        (&["_if_youve_shapeshifted_to_animal_recently"], Cond(C::ChangedToAnimalRecently, false)),
        (&["_while_missing_ward"], Cond(C::WhileMissingWard, false)),
        (&["_when_not_sprinting"], Cond(C::Sprinting, true)),
        (&["_while_sprinting", "_if_sprinting"], Cond(C::Sprinting, false)),
        (&["_while_on_consecrated_ground", "_on_consecrated_ground"], Cond(C::OnConsecratedGround, false)),
        (&["_if_taken_a_savage_hit_recently", "_if_you_have_taken_a_savage_hit_recently"], Cond(C::TakenSavageHitRecently, false)),
        (&["_while_active_blocking"], Cond(C::RaisingShield, false)),
        (&["_while_dodge_rolling", "_during_dodge_roll"], Cond(C::DodgeRolling, false)),
        (&["_if_been_heavy_stunned_recently"], Cond(C::HeavyStunnedRecently, false)),
        (&["_vs_shocked_enemies"], Cond(C::EnemyShocked, false)),
        (&["_vs_electrocuted_enemies"], Cond(C::EnemyElectrocuted, false)),
        (&["_vs_maimed_enemies"], Cond(C::EnemyMaimed, false)),
        (&["_vs_enemies_affected_by_ailments"], Cond(C::EnemyAffectedByAilment, false)),
        (
            &["_vs_marked_enemies", "_against_enemies_marked_by_you"],
            Cond(C::EnemyMarked, false),
        ),
        (&["_against_pinned_enemies"], Cond(C::EnemyPinned, false)),
        (&["_if_you_dodge_rolled_recently"], Cond(C::DodgeRolledRecently, false)),
        (&["_while_affected_by_damaging_ailment"], Cond(C::AffectedByDamagingAilment, false)),
        (&["_while_using_charm"], Cond(C::CharmActive, false)),
        (&["_while_channelling"], Cond(C::Channelling, false)),
        (&["_while_attacking"], Cond(C::Attacking, false)),
        (&["_while_totem_active"], Cond(C::TotemActive, false)),
        (&["_while_ally_in_presence"], Cond(C::HasAllyInPresence, false)),
        (&["_while_blade_pillar_in_presence"], Cond(C::BladePillarInPresence, false)),
        (&["_vs_chilled_enemies"], Cond(C::EnemyChilled, false)),
        (&["_vs_dazed_enemies"], Cond(C::EnemyDazed, false)),
        (&["_vs_poisoned_enemies"], Cond(C::EnemyPoisoned, false)),
        (&["_if_used_from_readied"], Cond(C::UsedFromReadied, false)),
        (&["_with_skills_that_have_consumed_frenzy_charges"], ModTag::at_least(V::FrenzyChargesOnUse, 1.)),
        (&["_vs_ignited_enemies"], Cond(C::EnemyIgnited, false)),
        (&["_against_enemies_on_high_alert"], Cond(C::EnemyHighAlert, false)),
        (&["_if_used_warcry_recently"], Cond(C::UsedWarcryRecently, false)),
        (&["_if_used_travel_skill_recently"], Cond(C::UsedTravelSkillRecently, false)),
        (&["_if_used_a_mark_recently"], Cond(C::UsedMarkRecently, false)),
        (&["_if_mark_activated_recently"], Cond(C::Within(V::SecondsSinceMarkActivation, 4), false)),
        (&["_if_triggered_skill_recently"], Cond(C::TriggeredSkillRecently, false)),
        (&["_if_you_have_used_a_skill_from_readied_stance_recently"], Cond(C::UsedFromReadiedRecently, false)),
        (&["_if_enemy_stunned_with_two_handed_melee_weapon_recently"], Cond(C::StunnedWithTwoHandedMeleeRecently, false)),
        // Unlike a recent melee attack, both projectile grants specify eight seconds.
        (&["_if_youve_dealt_melee_hit_recently"], Cond(C::Within(V::SecondsSinceMeleeHit, 8), false)),
        (&["_if_have_stunned_an_enemy_recently"], Cond(C::StunnedEnemyRecently, false)),
        (&["_if_enemy_shocked_recently"], Cond(C::ShockedEnemyRecently, false)),
        (&["_if_enemy_chilled_recently"], Cond(C::ChilledEnemyRecently, false)),
        (&["_if_enemy_ignited_recently"], Cond(C::IgnitedEnemyRecently, false)),
        (&["_vs_stunned_enemies"], Cond(C::EnemyStunned, false)),
        (&["_if_you_have_hit_an_enemy_recently", "_if_enemy_hit_recently"], Cond(C::HitEnemyRecently, false)),
        (&["_if_enemy_killed_recently", "_for_4_seconds_on_kill"], Cond(C::KilledRecently, false)),
        (&["_if_consumed_power_charge_recently"], Cond(C::ConsumedPowerChargeRecently, false)),
        (&["_if_consumed_endurance_charge_recently"], Cond(C::ConsumedEnduranceChargeRecently, false)),
        (&["_if_consumed_frenzy_charge_recently"], Cond(C::ConsumedFrenzyChargeRecently, false)),
        (&["_if_minion_died_recently"], Cond(C::Within(V::SecondsSinceMinionDeath, 4), false)),
        (&["_when_recently_broken_stealth"], Cond(C::Within(V::SecondsSinceStealthBroken, 4), false)),
        (&["_against_low_life_monsters"], Cond(C::EnemyLowLife, false)),
        (&["_vs_blinded_enemies"], Cond(C::EnemyBlinded, false)),
        (&["_vs_hindered_enemies"], Cond(C::EnemyHindered, false)),
        (&["_vs_heavy_stunned_enemies"], Cond(C::EnemyHeavyStunned, false)),
        (&["_vs_immobilised_enemies"], Cond(C::EnemyImmobilised, false)),
        (&["_vs_cursed_enemies"], Cond(C::EnemyCursed, false)),
        (&["_vs_frozen_enemies"], Cond(C::EnemyFrozen, false)),
        (&["_vs_bleeding_enemies"], Cond(C::EnemyBleeding, false)),
        (&["_vs_rare_or_unique_enemy", "_vs_rare_or_unique_enemies", "_vs_rare_or_unique_monsters"], Cond(C::EnemyRareOrUnique, false)),
        (&["_vs_unique_enemies", "_vs_unique_monsters"], Cond(C::EnemyUnique, false)),
        (&["_while_you_have_energy_shield"], ModTag::StatThresh {stat: StatRef::CurrentEsPct, op: CmpOp::Gt, val: 0.}),
        (&["_if_10_red_supports_socketed"], ModTag::at_least(V::RedSupportsSocketed, 10.)),
        (&["_if_10_green_supports_socketed"], ModTag::at_least(V::GreenSupportsSocketed, 10.)),
        (&["_if_10_blue_supports_socketed"], ModTag::at_least(V::BlueSupportsSocketed, 10.)),
    ];
    if needs_recipient_state(stat_id) {
        return None;
    }
    let (stem, tag) = step_suffix(stat_id)
        .or_else(|| event_window(stat_id))
        .or_else(|| {
            SUFFIXES.iter().find_map(|(aliases, tag)| {
                aliases
                    .iter()
                    .find_map(|s| stat_id.strip_suffix(s))
                    .map(|stem| (stem, tag.clone()))
            })
        })?;

    // These unqualified and single-type increases say "with Hits" in the client.
    // Melee damage against Frozen enemies and damage against Dazed enemies do not.
    let hit_scope = match (stem, &tag) {
        (
            "damage_+%",
            Cond(C::EnemyBlinded | C::EnemyFrozen | C::EnemyHindered | C::EnemyFullLife, false),
        ) => Some(TagMask::NONE),
        _ if stat_id
            .strip_prefix(stem)
            .is_some_and(|s| s.starts_with("_vs_")) =>
        {
            stem.strip_suffix("_damage_+%")
                .and_then(crate::DamageType::from_name)
                .map(TagMask::element_req)
        }
        _ => None,
    };
    if let Some(req) = hit_scope {
        return qualified(
            vec![m(TargetSel::Player, ModKey::HitDamage, INC, req)],
            &tag,
        );
    }
    qualified(base_ops(stem, single)?, &tag)
}

fn base_ops(stem: &str, single: &BTreeMap<String, Vec<EffectOp>>) -> Option<Vec<EffectOp>> {
    let lookup = |k: &str| {
        single
            .get(k)
            .cloned()
            .or_else(|| scoped_damage(k))
            .or_else(|| numeric(k))
    };
    lookup(stem)
        .or_else(|| lookup(&format!("base_{stem}")))
        .or_else(|| stem.strip_prefix("base_").and_then(lookup))
        .or_else(|| {
            lookup(match stem {
                "immune_to_freeze_chill" => "base_immune_to_cold_ailments",
                "cannot_be_shocked_or_ignited" => "immune_to_ignite_and_shock",
                "penetrate_elemental_resistance_%" => "base_penetrate_elemental_resistances_%",
                "movement_speed_+%" => "base_movement_velocity_+%",
                "life_regeneration_per_minute_%" => "life_regeneration_rate_per_minute_%",
                "area_of_effect_+%" => "base_skill_area_of_effect_+%",
                "critical_hit_damage_bonus_+%" | "critical_damage_bonus_+" => {
                    "base_critical_strike_multiplier_+"
                }
                "max_rage_+" | "maximum_rage_+" => "maximum_rage",
                "projectiles_fork_chance_%" => "projectile_chance_to_fork_%",
                "armour_+%" => "physical_damage_reduction_rating_+%",
                "evasion_+%" => "evasion_rating_+%",
                "evasion_rating_+" => "base_evasion_rating",
                "maximum_es_+%" | "energy_shield_+%" => "maximum_energy_shield_+%",
                "armour_evasion_energy_shield_+%" => "global_armour_evasion_energy_shield_+%",
                _ => return None,
            })
        })
}

fn qualified(mut ops: Vec<EffectOp>, tag: &ModTag) -> Option<Vec<EffectOp>> {
    for op in &mut ops {
        // A step may only feed values that are settled after its source.
        if let ModTag::PerStat { stat, .. } = tag
            && let EffectOp::Mod { key, .. } = op
            && (matches!(
                key,
                ModKey::Strength | ModKey::Dexterity | ModKey::Intelligence | ModKey::AllAttributes
            ) || *stat == StatRef::MaxLife
                && !matches!(key, ModKey::Damage | ModKey::CritChance | ModKey::Decay)
                || matches!(stat, StatRef::DeflectChance | StatRef::LowElementalResists)
                    && *key != ModKey::ArmourAppliesToElem)
        {
            return None;
        }
        match op {
            EffectOp::Mod {
                key: ModKey::Unmodeled,
                ..
            } => return None,
            EffectOp::Mod { tags, .. } | EffectOp::ConvertOrGain { tags, .. } => {
                // Per-stack duration scales the window before checking its clock.
                if matches!(tag, ModTag::PerVar { .. } | ModTag::PerStat { .. }) {
                    tags.insert(0, tag.clone());
                } else {
                    tags.push(tag.clone());
                }
            }
            _ => return None,
        }
    }
    Some(ops)
}

// "display" alone can still describe a hit sequence or a trigger.
fn is_visual_stat(id: &str) -> bool {
    id.ends_with("_art_variation")
        || id
            .strip_circumfix("active_skill_display_", "_variation")
            .is_some()
        || matches!(
            id,
            "hide_minion_frame" | "damage_hit_effect_index" | "mana_globe_is_lava"
        )
}

/// Resolves systematic PoE2 stat patterns not explicitly listed in `BindingRegistry::single`.
pub(crate) fn resolve_pattern_stat(
    stat_id: &str,
    single: &BTreeMap<String, Vec<EffectOp>>,
) -> Option<Vec<EffectOp>> {
    if let Some(grant) = stat_id.strip_prefix("body_armour_grants_") {
        let ops = base_ops(grant.trim_prefix("x_"), single)?;
        return qualified(ops, &ModTag::Equipped(TagMask::BODY_ARMOUR));
    }

    // Structural inputs and presentation markers have no direct stat contribution.
    if is_visual_stat(stat_id)
        || stat_id.starts_with("dummy_display_weaponmaster_")
        // The imported equipment already has its transformed rolls and socket contents.
        || stat_id.starts_with("dummy_display_stat_rune_")
        || stat_id.starts_with("display_item_quantity_increases_rewards_")
        || stat_id.starts_with("local_can_only_socket_")
        || stat_id.starts_with("ascendancy_disconnected_passives_")
        || stat_id.starts_with("ascendancy_oracle_can_allocate_")
    {
        return Some(vec![EffectOp::NoCombatEffect]);
    }

    // Wielding checks either equipped hand, independently of the delivering skill.
    if let Some((stem, weapon)) = stat_id.split_once("_while_wielding_") {
        let tag = match weapon {
            name if name != "weapon" && !name.ends_with('s') => weapon_tag(name)?,
            _ => return None,
        };
        let ops = base_ops(stem, single)?;
        // Player equipment cannot establish what a proxy wields.
        for op in &ops {
            match op {
                EffectOp::Mod {
                    target: TargetSel::Player,
                    req: TagMask::NONE | TagMask::ATTACK | TagMask::SPELL,
                    mode: AggMode::Base | AggMode::Inc,
                    expr: crate::rules::ValueExpr::Slot(0),
                    tags,
                    ..
                } if tags.is_empty() => {}
                _ => return None,
            }
        }
        return qualified(ops, &ModTag::Equipped(tag));
    }

    if stat_id.ends_with(['%', '+'])
        || stat_id.ends_with("_final")
        || stat_id.ends_with("_additional_projectiles")
    {
        numeric(stat_id)
    } else {
        scoped_damage(stat_id)
    }
    .or_else(|| try_condition_suffix(stat_id, single))
}

// A weapon after "with" restricts the delivering hand. A skill family only
// restricts the skill. Keep both qualifiers when there is also a condition.
fn scoped_damage(id: &str) -> Option<Vec<EffectOp>> {
    use TagMask as T;
    let Some((damage, scope)) = id.split_once("_with_") else {
        return crate::rules_damage::damage_transfer(id, T::NONE)
            .or_else(|| crate::rules_damage::contribution(id))
            .or_else(|| crate::rules_damage::damage_taken_as(id));
    };
    if damage == "melee_range_+" {
        let tag = match scope {
            "one_handed" => T::ONE_HAND,
            "two_handed" => T::TWO_HAND,
            name if !name.ends_with('s') => match weapon_tag(name)? {
                T::BOW | T::CROSSBOW | T::WAND | T::WEAPON | T::MARTIAL_WEAPON => return None,
                tag => tag,
            },
            _ => return None,
        };
        return Some(vec![m(TargetSel::Player, ModKey::MeleeRange, FLAT, tag)]);
    }
    let req = match scope {
        "attacks" | "empowered_attacks" => T::ATTACK,
        "spells" => T::SPELL,
        "strike_skills" => T::STRIKE,
        "bear_skills" => T::BEAR,
        "shield_skills" => T::SHIELD_SKILL,
        "herald_skills" => T::HERALD,
        "channelling_skills" => T::CHANNEL,
        "invocated_spells" => T::INVOCATION | T::SPELL,
        _ if let Some(kind) = scope.strip_suffix("_weapons")
            && matches!(kind.trim_suffix("_melee"), "one_handed" | "two_handed") =>
        {
            strict_prefix_tags(kind, T::ATTACK)?
        }
        _ => {
            // Native forms are plural weapons ("spears") or singular skills ("bow_skills").
            let weapon = match scope.strip_suffix("_skills") {
                Some(noun) if !noun.ends_with('s') => noun,
                None if scope.ends_with('s') => scope,
                _ => return None,
            };
            weapon_tag(weapon)? | T::ATTACK
        }
    };
    let ops = match damage {
        "damage_+%" => vec![m(TargetSel::Player, ModKey::Damage, INC, req)],
        _ if let Some(prefix) = damage.strip_suffix("_damage_+%") => {
            let tags = strict_prefix_tags(prefix, req)?;
            vec![m(TargetSel::Player, ModKey::Damage, INC, tags)]
        }
        _ => crate::rules_damage::damage_transfer(damage, req)?,
    };
    if scope == "empowered_attacks" {
        qualified(ops, &ConditionKey::EmpoweredAttack.into())
    } else {
        Some(ops)
    }
}

fn ailment_stat(id: &str) -> Option<EffectOp> {
    use {ModKey as K, TagMask as T, TargetSel as Target};
    let (stat, target, mode) = if let Some(s) = id.strip_circumfix("active_skill_", "_+%_final") {
        (s, Target::SupportedSkill, MORE)
    } else {
        let s = id.trim_prefix("base_").strip_suffix("_+%")?;
        (s, Target::Player, INC)
    };
    let (name, field) = stat.rsplit_once('_')?;
    let tag = match name {
        "bleeding" => T::BLEED,
        "damaging_ailment" => T::DAMAGING_AILMENT,
        "non_damaging_ailment" => T::NON_DAMAGING_AILMENT,
        _ => T::ailment_or_pin(name)?,
    };
    let key = match field {
        "duration" => K::AilmentDuration,
        "effect" if !matches!(tag, T::FREEZE | T::PIN | T::ELECTROCUTE) => K::AilmentEffect,
        "chance" if matches!(tag, T::SHOCK | T::IGNITE | T::BLEED | T::POISON) => K::AilmentChance,
        _ => return None,
    };
    Some(m(target, key, mode, tag))
}

fn numeric(stat_id: &str) -> Option<Vec<EffectOp>> {
    use {ModKey as K, TagMask as TM, TargetSel as T};
    // The slot enables a fixed maximum. The percentage is part of the native ID.
    if let Some((stat, pct)) = stat_id
        .strip_circumfix("maximum_", "%")
        .and_then(|s| s.split_once("_is_"))
    {
        let key = match stat {
            "chance_to_evade" => K::MaxEvade,
            "physical_damage_reduction" => K::MaxPhysDamageReduction,
            _ => return None,
        };
        let pct = pct
            .parse::<u8>()
            .ok()
            .filter(|&n| n <= 100 && pct == n.to_string())?;
        let value = crate::rules::ValueExpr::Const(f64::from(pct));
        let op = modifier(
            T::Player,
            key,
            OVERRIDE_PCT,
            TM::NONE,
            TM::NONE,
            value,
            vec![],
        );
        return Some(vec![op]);
    }
    if let Some(req) = crate::rules_damage::flat_taken(stat_id) {
        return Some(vec![m(T::Player, K::DamageTaken, FLAT, req)]);
    }
    if let Some(op) = ailment_stat(stat_id) {
        return Some(vec![op]);
    }
    // List the accepted suffixes explicitly: only some families have a More variant.
    #[rustfmt::skip]
    const TAILS: &[(&str, K, (AggMode, UnitKind), TM)] = &[
        ("_skill_limit_+", K::ExtraLimit, FLAT, TM::NONE),
        ("_fire_X_additional_projectiles", K::ExtraProjectiles, FLAT, TM::NONE),
        ("_number_of_additional_projectiles", K::ExtraProjectiles, FLAT, TM::NONE),
        ("_projectile_speed_+%", K::ProjectileSpeed, INC, TM::NONE),
        ("_cost_efficiency_+%", K::CostEfficiency, INC, TM::NONE),
        ("_reservation_efficiency_+%", K::ReservationEfficiency, INC, TM::NONE),
        ("_cooldown_speed_+%", K::CooldownRecovery, INC, TM::NONE),
        ("_cooldown_recovery_+%", K::CooldownRecovery, INC, TM::NONE),
        ("_area_of_effect_+%", K::AreaOfEffect, INC, TM::NONE),
        ("_area_of_effect_+%_final", K::AreaOfEffect, MORE, TM::NONE),
        ("_duration_+%", K::SkillDuration, INC, TM::NONE),
        ("_duration_+%_final", K::SkillDuration, MORE, TM::NONE),
        ("_detonation_time_+%", K::DetonationTime, INC, TM::NONE),
        ("_detonation_time_+%_final", K::DetonationTime, MORE, TM::NONE),
        ("_stun_multiplier_+%", K::Buildup, INC, TM::STUN),
        ("_stun_buildup_+%", K::Buildup, INC, TM::STUN),
        ("_freeze_multiplier_+%", K::Buildup, INC, TM::FREEZE),
        ("_freeze_buildup_+%", K::Buildup, INC, TM::FREEZE),
        ("_armour_break_+%", K::ArmourBreakAmount, INC, TM::NONE),
        ("_armour_break_amount_+%", K::ArmourBreakAmount, INC, TM::NONE),
        ("_attack_speed_+%", K::Speed, INC, TM::ATTACK),
        ("_attack_speed_+%_final", K::Speed, MORE, TM::ATTACK),
        ("_cast_speed_+%", K::Speed, INC, TM::SPELL),
        ("_cast_speed_+%_final", K::Speed, MORE, TM::SPELL),
        ("_skill_speed_+%", K::Speed, INC, TM::NONE),
        ("_skill_speed_+%_final", K::Speed, MORE, TM::NONE),
        ("_critical_strike_chance_+%", K::CritChance, INC, TM::NONE),
        ("_critical_strike_chance_+%_final", K::CritChance, MORE, TM::NONE),
        ("_critical_strike_multiplier_+", K::CritMult, PERCENT, TM::NONE),
        ("_critical_hit_damage_+%", K::CritMult, INC, TM::NONE),
        ("_critical_hit_damage_bonus_+%", K::CritMult, INC, TM::NONE),
        ("_accuracy_rating_+%", K::Accuracy, INC, TM::NONE),
        ("_hit_damage_+%", K::HitDamage, INC, TM::NONE),
        ("_damage_+%", K::Damage, INC, TM::NONE),
        ("_damage_+%_final", K::Damage, MORE, TM::NONE),
    ];
    TAILS.iter().find_map(|&(suffix, key, kind, req)| {
        let mut prefix = stat_id.strip_suffix(suffix)?;
        if key == K::Buildup {
            prefix = prefix.trim_suffix("_hit_damage");
        }
        // "Fire Storm" can name a single skill. Only a skill-limit suffix
        // makes Storm and Orb unambiguous categories here.
        let support = key == K::ExtraLimit && prefix.starts_with("support_");
        let tags = match (key, prefix.trim_prefix("support_")) {
            (K::ExtraLimit, "orb") => TM::ORB,
            (K::ExtraLimit, "storm") => TM::STORM,
            (K::ExtraLimit, scope) => strict_prefix_tags(scope, req)?,
            (K::Damage | K::CritChance, "thorns") if !prefix.starts_with("support_") => TM::THORNS,
            (K::CritMult, "fragment") if prefix == "fragment" => TM::FRAGMENT,
            _ => strict_prefix_tags(prefix, req)?,
        };
        // Aura damage grants have recipients. A skill tag alone cannot express them.
        if matches!(key, K::ExtraProjectiles | K::ExtraLimit) && tags == TM::NONE
            || key == K::SkillDuration && tags == TM::TRAP
            || key == K::Damage && tags.matches(TM::AURA, TM::NONE)
        {
            return None;
        }
        let owner = if support || stat_id.starts_with("active_skill_") {
            T::SupportedSkill
        } else {
            T::Player
        };
        // These scopes say "increased" despite the legacy "+" suffix. Traps use the
        // passive description (their only current source). Greatsword still says "+% to".
        let kind = match (key, prefix) {
            (
                K::CritMult,
                "base" | "base_spell" | "attack" | "one_handed_melee" | "bow" | "crossbow"
                | "quarterstaff" | "spear" | "flail" | "fragment" | "trap",
            ) => INC,
            _ => kind,
        };
        Some(vec![m(owner, key, kind, tags)])
    })
}
