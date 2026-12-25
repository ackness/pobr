//! What a skill's stats grant, written from the game's own data.
//!
//! Each rule is keyed by the game's stat id and states, in the engine's own
//! terms, what that stat does. Its provenance is the stat's description text
//! in the game and the skill's data under `data/<version>/base/`. A stat with
//! a rule here is not looked up in the stat map extracted from PoB2: this is
//! where that map is replaced, one stat at a time.

use pobr_calc::calc::PassCondition;
use pobr_calc::calc::constants::{SORCERY_WARD_AEGIS, SORCERY_WARD_ELEMENTAL_AEGIS};
use pobr_data::catalog::SkillDamageStat;
use pobr_data::prelude::*;

use crate::{ModTag, ModValue, Modifier};

/// The ailment each element builds up on its own.
const ELEMENTAL_AILMENTS: [(&str, &str); 3] = [
    ("Fire", "Ignite"),
    ("Cold", "Freeze"),
    ("Lightning", "Shock"),
];

/// The stat behind "Benefits from consuming Charges for Supported Skill have
/// {0}% chance to be doubled", on a skill or on a support that applies to it.
pub const CONSUMED_CHARGE_BENEFIT_DOUBLE_CHANCE: &str =
    "chance_%_to_double_effect_of_removing_charges";

pub const CONSUME_HEAT_STAT: &str = "consume_X_heat_on_skill_use";
pub const BURIED_BLADE_LIMIT_STAT: &str = "base_maximum_number_of_blade_pillars_allowed";
pub const SHADE_BASE_LIFE_STAT: &str = "skill_shade_base_maximum_life";
pub const SUPPORT_SHADE_LIFE_MORE_STAT: &str = "support_shade_maximum_life_+%_final";

pub const CHAOS_DAMAGE_PER_DECAY_CONSUMED: &str = "skill_deal_X_chaos_damage_per_decay_consumed";
pub const HERALD_DECAY_CONSUMED: &str = "HeraldOfChayulaDecayConsumed";

/// Average benefit multiplier from consuming a charge given the chance (%) to
/// double its effect (`1.0` when `0%`, `1.2` when `20%`, capped at `2.0`).
pub fn consumed_charge_benefit_multiplier(double_chance: f64) -> f64 {
    1.0 + double_chance.clamp(0.0, 100.0) / 100.0
}

/// What the rules for a buff skill's stats need to know about that skill.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct BuffSkill {
    /// The chance (%) that the benefits of the charges the skill consumes are
    /// doubled: [`CONSUMED_CHARGE_BENEFIT_DOUBLE_CHANCE`] summed over the
    /// skill and its supports.
    pub consumed_charge_benefit_double_chance: f64,
    /// Whether this skill (or a support linked to it) carries `CannotConsumeCharges`.
    pub cannot_consume_charges: bool,
    /// Whether this skill's Remnant pickup effects go to allies instead of the player.
    pub remnants_affect_allies_instead: bool,
}

impl BuffSkill {
    /// The average benefit of a consumed charge, relative to a charge whose
    /// benefit is never doubled.
    fn consumed_charge_benefit(self) -> f64 {
        consumed_charge_benefit_multiplier(self.consumed_charge_benefit_double_chance)
    }
}

/// The stat behind "Each Cursed Ground area from Supported Skills spawns a
/// Witchtoad every {0} seconds" (Doedre's Undoing).
const WITCHTOAD_SPAWN_INTERVAL_MS: &str = "doedre_cursed_ground_toad_spawn_interval_ms";

/// The stats that say a skill inflicts Withered: on the skill itself, or on a
/// support for the skills it supports. "Minions have {0}% chance to inflict
/// Withered on Hit" is not among them: it is about the minions.
const INFLICTS_WITHERED: [&str; 9] = [
    // "{0}% chance to inflict Withered on Hit" and its fixed-duration forms.
    "withered_on_hit_chance_%",
    "withered_on_hit_for_2_seconds_%_chance",
    "withered_on_chaos_damage_hit_chance_%",
    "wither_on_hit_chance_rollovercapped",
    // Withering Touch: a chance per 100% of the target's Ailment Threshold
    // dealt as Chaos damage.
    "withered_on_hit_chance_%_for_every_100%_target_ailment_threshold_dealt_as_chaos_damage",
    // "Inflicts {0} Withered on Hit" (Chaos Bolt granted by a weapon).
    "apply_x_wither_on_hit",
    "archon_of_chayula_withered_on_hit_for_4_seconds_%_chance",
    // Withering Presence: "Every {0} seconds, inflicts Withered on enemies
    // in your Presence".
    "skill_withering_presence_frequency_ms",
    // Wither, His Foul Emergence: the duration of the Withered they inflict.
    "active_skill_withered_base_duration_ms",
];

/// Whether the stat `stat`, on a skill or on a support that applies to it,
/// says the skill inflicts Withered. A character that uses such a skill can
/// have Withered on the enemy, whichever skill is being calculated: the
/// build is searched for one (`skill_env::skill_inflicting_withered`), and
/// the stat grants nothing to the skill itself.
pub fn inflicts_withered(stat: &str) -> bool {
    INFLICTS_WITHERED.contains(&stat)
}

/// Incision and Bleed IV let the supported skill put Incision on the enemy,
/// whichever skill is calculated (`skill_env::skill_inflicting_incision`).
pub fn inflicts_incision(stat: &str) -> bool {
    stat == "apply_X_incision_on_hit"
}

/// Whether the corpse's Life the stat names is damage the skill only poisons
/// with, without hitting: Decompose's cloud "Poisons enemies as though dealing
/// Chaos damage equal to {0}% of Corpse's maximum Life". Without a hit there
/// is no critical hit.
pub fn corpse_damage_without_hit(stat: &str) -> bool {
    stat == "corpse_explosion_monster_life_permillage_chaos"
}

/// What a corpse explosion deals, by the stat of the skill that says so: the
/// type of its damage and the share of the corpse's maximum Life it is.
///
/// - `corpse_explosion_monster_life_permillage_<type>`, in thousandths:
///   Detonate Dead's "Deals Physical damage equal to {0}% of Corpse's maximum
///   Life", Decompose's "Poisons enemies as though dealing Chaos damage equal
///   to {0}% of Corpse's maximum Life";
/// - `corpse_explosion_monster_life_%`, in hundredths: Fiery Death's
///   "Explosion deals base Fire Damage equal to {0}% of the Corpse's Maximum
///   Life";
/// - `corpse_explosion_monster_life_%_<type>`, in hundredths: "Explosion
///   deals base Lightning Damage equal to {0}% of corpse's Maximum Life".
pub fn corpse_explosion_damage(stat: &str, value: f64) -> Option<(DamageType, f64)> {
    let damage_type = |name: &str| match name {
        "physical" => Some(DamageType::Physical),
        "fire" => Some(DamageType::Fire),
        "cold" => Some(DamageType::Cold),
        "lightning" => Some(DamageType::Lightning),
        "chaos" => Some(DamageType::Chaos),
        _ => None,
    };
    let rest = stat.strip_prefix("corpse_explosion_monster_life_")?;
    if let Some(name) = rest.strip_prefix("permillage_") {
        return Some((damage_type(name)?, value / 1000.0));
    }
    match rest.strip_prefix('%')? {
        "" => Some((DamageType::Fire, value / 100.0)),
        typed => Some((damage_type(typed.strip_prefix('_')?)?, value / 100.0)),
    }
}

/// Blood Nova (https://poe2db.tw/us/Blood_Nova) deals the consumed Life as
/// base Physical Attack damage. Use the same full unreserved Life snapshot
/// as other current-Life effects. AddedDamage scales the base once.
pub(crate) fn blood_nova_damage(percent: f64) -> Vec<Modifier> {
    ["PhysicalDamageMin", "PhysicalDamageMax"]
        .into_iter()
        .map(|name| {
            Modifier::number(name, ModType::Base, 1.0).with_tag(ModTag::PercentStat {
                stat: "LifeUnreserved".into(),
                percent: Some(percent),
            })
        })
        .collect()
}

/// The stats that set the count or limit used for a summoning skill's
/// minion snapshot, for each kind of minion it summons.
const SUMMONED_MINION_COUNTS: [&str; 10] = [
    // Cackling Companions: "Summons {0} Hyenas".
    "skill_hyena_cackle_size",
    // Wolf Pack: pack size grows from 3 at gem level 1 to 6 at level 20.
    "skill_wolf_pack_size",
    // Werewolf Pack: the grant has its own size and quality progression.
    "skill_werewolf_pack_size",
    // Raise Zombie: the skill's base limit, before temporary-minion bonuses.
    "base_number_of_zombies_allowed",
    // Living Lightning (SupportLivingLightningPlayer[Two]): base limit (5 / 8).
    "base_number_of_living_lightning_allowed",
    // Beetle Swarm: limit grows from 6 at gem level 1 to 10 at level 20.
    "maximum_beetle_swarm_beetles_allowed",
    // Verisium Manifestation (Manifest Rune): base limit (10).
    "base_number_of_verisium_runes_allowed",
    // Skyfall (Verisium Comet-Spawn): base limit (12).
    "base_number_of_verisium_octopus_minions_allowed",
    // Skittering Stone I / II / On Slam: base limit (8 / 12).
    "maximum_hatching_elementals_allowed",
    // Lightless Stalker (Foul Eye): base limit (12).
    "base_maximum_phantasmal_eye_allowed",
];

/// Whether the stat `stat` supplies the count or limit of a summoning
/// skill's minion snapshot. It is read where the skill creates them
/// (`skill_env::spawn_minions`); the stat grants the skill nothing.
pub fn is_summoned_minion_count(stat: &str) -> bool {
    SUMMONED_MINION_COUNTS.contains(&stat)
}

/// What a summoning skill's minions are when its minion stats are judged:
/// the facts about the character's minions those stats depend on.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct SummonedMinions {
    /// How many different kinds of Reviving Minion the character summons:
    /// the distinct skills of the `Minion` and `Persistent` types it uses.
    pub reviving_kinds: u32,
    /// The summoner's final attributes, before any sharing with minions.
    pub player_strength: f64,
    pub player_dexterity: f64,
}

/// The modifiers the stat `stat` of a summoning skill, or of a support that
/// applies to it, grants that skill's minions at `value`, when this table
/// defines the stat. The skill itself gets nothing from it.
pub fn minion_modifiers(stat: &str, value: f64, minions: SummonedMinions) -> Option<Vec<Modifier>> {
    minion_modifiers_impl(stat, value, minions)
}

/// Native inherent damage bonus used by Raise Spectre and Tame Beast in 1.0.
pub const HIDDEN_MINION_DAMAGE: &str = "active_skill_hidden_minion_damage_+%_final";

fn minion_modifiers_impl(
    stat: &str,
    value: f64,
    minions: SummonedMinions,
) -> Option<Vec<Modifier>> {
    let modifier = match stat {
        // "Minions deal {0}% more damage", of the summoning skill itself.
        "active_skill_minion_damage_+%_final"
        // The game gives Tame Beast and Raise Spectre a native minion bonus.
        | HIDDEN_MINION_DAMAGE
        // Feeding Frenzy: "Minions from Supported Skills deal {0}% more
        // Damage".
        | "feeding_frenzy_minion_damage_+%_final"
        // Meat Shield I / II: "Minions from Supported Skills deal {0}% less Damage".
        | "support_meat_shield_minion_damage_+%_final" => {
            Modifier::number("Damage", ModType::More, value)
        }
        // "Minions have {0}% more Maximum Life", of the summoning skill itself,
        // and Loyalty / Romira's Requital companion life penalty.
        "active_skill_minion_life_+%_final"
        | "support_trusty_companion_minion_life_+%_final" => {
            Modifier::number("MaximumLife", ModType::More, value)
        }
        // Feeding Frenzy: "Minions from Supported Skills take {0}% more
        // Damage".
        "feeding_frenzy_minion_damage_taken_+%_final"
        // Meat Shield I / II: "Minions from Supported Skills take {0}% less Damage".
        | "support_minion_defensive_stance_minion_damage_taken_+%_final"
        // Summon Squire: "Squire takes 80% less Damage" (-80).
        | "active_skill_minion_damage_taken_+%_final" => {
            Modifier::number("DamageTaken", ModType::More, value)
        }
        // Summon Squire: "Squire deals 20% more Damage for each different Skill
        // they have used in the past 8 seconds".
        "dynamic_minion_skills_used_in_8_seconds_damage_+%_final" => {
            Modifier::number("Damage", ModType::More, value).with_tag(ModTag::multiplier(
                "SquireDistinctSkillsPast8Seconds",
                1.0,
                None,
            ))
        }
        // Summon Squire: "Increases and Reductions to Squire's Maximum Life
        // instead apply to Toughness".
        "combined_life_+%_instead_applies_%_to_monster_difficulty_tankiness_+%" => {
            Modifier::number("LifeIncToToughnessPercent", ModType::Base, value)
        }
        // Summon Squire: "Minions have +30% to all Elemental Resistances"
        // (valueless implicit stat on SquireCompanionPlayer).
        "minion_elemental_resistance_30%" => {
            Modifier::number("ElementalResist", ModType::Base, 30.0)
        }
        // Storm Mage quality: "Minions gain {0}% of their maximum Life as
        // Extra maximum Energy Shield". The retained handler is flat ES
        // with PercentStat(Life), using the minion's completed Life pool;
        // it is not the base-resource LifeGainAsEnergyShield matrix channel.
        "minion_maximum_life_%_to_gain_as_maximum_energy_shield" => {
            Modifier::number("EnergyShield", ModType::Base, value)
                .with_tag(ModTag::PercentStat {
                    stat: "Life".into(),
                    percent: Some(1.0),
                })
        }
        // "Supported Skills have {0}% increased Minion Attack Speed".
        "minion_attack_speed_+%" => Modifier::number("AttackSpeed", ModType::Inc, value),
        // Elemental Army and resistance stats on summoning skills affect
        // the summoned ally, not the summoner.
        "minion_elemental_resistance_%" => Modifier::number("ElementalResist", ModType::Base, value),
        "minion_fire_damage_resistance_%" => Modifier::number("FireResist", ModType::Base, value),
        "minion_cold_damage_resistance_%" => Modifier::number("ColdResist", ModType::Base, value),
        "minion_lightning_damage_resistance_%" => Modifier::number("LightningResist", ModType::Base, value),
        "minion_chaos_resistance_%" => Modifier::number("ChaosResist", ModType::Base, value),
        "minion_base_maximum_fire_damage_resistance_%" => Modifier::number("FireResistMax", ModType::Base, value),
        "minion_base_maximum_cold_damage_resistance_%" => Modifier::number("ColdResistMax", ModType::Base, value),
        "minion_base_maximum_lightning_damage_resistance_%" => Modifier::number("LightningResistMax", ModType::Base, value),
        "minion_maximum_all_elemental_resistances_%" => Modifier::number("ElementalResistMax", ModType::Base, value),
        // "Minions from this skill have 1% increased Damage per {0} of your Strength".
        "minion_1%_damage_+%_per_X_player_strength" => Modifier::number(
            "Damage", ModType::Inc,
            if value > 0.0 { (minions.player_strength / value).floor() } else { 0.0 },
        ),
        // "Minions from this skill have 1% increased Attack Speed per {0} of your Dexterity".
        "active_skill_minion_1%_attack_speed_+%_per_X_player_dexterity" => Modifier::number(
            "AttackSpeed", ModType::Inc,
            if value > 0.0 { (minions.player_dexterity / value).floor() } else { 0.0 },
        ),
        "minion_1%_area_of_effect_+%_per_X_player_dexterity" => Modifier::number(
            "AreaOfEffect", ModType::Inc,
            if value > 0.0 { (minions.player_dexterity / value).floor() } else { 0.0 },
        ),
        // Raging Spirits: "Minions convert {0}% of Physical Damage to Fire Damage".
        "minion_skill_physical_damage_%_to_convert_to_fire" => {
            Modifier::number("SkillPhysicalDamageConvertToFire", ModType::Base, value)
        }
        // Tangmazu's Thurible: "Companions from Supported Skills are
        // Gigantic"; a summoning skill's "Minions are Gigantic".
        "companions_are_gigantic" | "minions_are_gigantic" => {
            Modifier::flag(pobr_calc::calc::minion::GIGANTIC)
        }
        // Bidding: "Supported Minions deal {0}% more Damage with Command
        // Skills".
        "support_command_skill_damage_+%_final" => Modifier::number("Damage", ModType::More, value)
            .with_tag(ModTag::condition(COMMAND_SKILL, false)),
        // "Minions have {0}% increased Cooldown Recovery Rate for Command
        // Skills".
        "minion_command_skill_cooldown_speed_+%" => {
            Modifier::number("CooldownRecovery", ModType::Inc, value)
                .with_tag(ModTag::condition(COMMAND_SKILL, false))
        }
        // Muster: "Supported Minions deal {0}% more damage for each different
        // type of Reviving Minion you have summoned".
        "support_varied_troops_damage_+%_final_per_different_persistent_ominion" => {
            Modifier::number(
                "Damage",
                ModType::More,
                value * f64::from(minions.reviving_kinds),
            )
        }
        _ => return None,
    };
    Some(vec![modifier])
}

/// Sacrificial Offering: "Supported Offering Skills have {0}% increased Buff
/// effect", of the buff the Offering grants.
pub const OFFERING_BUFF_EFFECT: &str = "offering_spells_effect_+%";

/// Danse Macabre: "Supported Offering Skills have {0}% increased Buff Effect if
/// they consumed an additional Skeleton", of the buff the Offering grants.
pub const DANSE_MACABRE_OFFERING_BUFF_EFFECT: &str =
    "offering_spells_effect_+%_if_consumed_additional_skeleton";

/// "Flames of Chayula have {0}% increased effect" on Into the Breach,
/// "Remnants from Supported Skills have {0}% increased effect" on a support:
/// the effect of the Remnants the skill creates, and of the buff they grant.
pub const REMNANT_EFFECT: &str = "remnant_effect_+%";

/// Selfless Remnants changes who receives the supported skill's pickups.
pub const REMNANTS_AFFECT_ALLIES_INSTEAD: &str = "remnants_affect_allies_in_presence_instead";

/// The Purple Flames of Chayula the character has collected.
pub const PURPLE_FLAMES: &str = "PurpleFlamesCount";

/// The Purple Flames' buff "stacks up to 10 times".
pub const MAXIMUM_PURPLE_FLAMES: f64 = 10.0;

/// An aura of the character's that only its allies have, the minions among
/// them (`calc::perform`'s `ExtraAura`): `modifiers` are what each has.
fn allies_aura(modifiers: Vec<Modifier>) -> Modifier {
    Modifier::new("ExtraAura", ModType::List, ModValue::NestedMods(modifiers))
}

/// The valueless stat of a Command skill, a skill a minion uses when the
/// character commands it (Navira's Fracturing, the Water Djinn's). What is
/// said of Command skills ("Minions deal 20% increased Damage with Command
/// Skills", Bidding's "Supported Minions deal 30% more Damage with Command
/// Skills") holds while a minion uses one: the condition [`COMMAND_SKILL`].
/// Embitter (`all_damage_gained_as_cold_instead`): "all sources of Damage
/// Gained [are] instead … treated as Damage Gained as extra Cold for
/// Supported Skills" (`calc::damage`'s gain table).
pub const GAINS_ONLY_COLD: &str = "DamageGainIsOnlyCold";

pub const COMMAND_SKILL_STAT: &str = "is_commandable_skill";

/// The condition a minion's Command skill sets (`CommandableSkill`).
pub const COMMAND_SKILL: &str = "CommandableSkill";

/// Whether the stat `stat` is about the minions of the skill it is on (see
/// [`minion_modifiers`]).
pub fn is_minion_stat(stat: &str) -> bool {
    minion_modifiers(stat, 0.0, SummonedMinions::default()).is_some()
}

/// Whether a skill with the stat `stat` Crushes the targets it hits: Styrn's
/// Ferocity, "Supported Skills Crush targets they Hit for 8 seconds". Crushed
/// lowers the target's Physical Damage Reduction (`calc::setup_env`).
pub fn crushes_on_hit(stat: &str) -> bool {
    stat == "support_knights_ferocity_crush_on_hit_ms"
}

/// Whether a skill or support stat can inflict Exposure of `element` (or any
/// element when `None`), used to detect whether a skill group hosts
/// Exposure-effect supports (`skill_env::stat_map::has_exposure_inflict_stats`).
pub fn inflicts_exposure(stat: &str, element: Option<&str>) -> bool {
    match stat {
        "all_exposure_on_hit_for_duration_ms"
        | "inflict_all_exposure_on_hit"
        | "inflict_exposure_on_hit_%_chance" => {
            element.is_none_or(|e| matches!(e, "Fire" | "Cold" | "Lightning"))
        }
        "inflict_exposure_for_x_ms_on_ignite" => element.is_none_or(|e| e == "Fire"),
        "inflict_exposure_for_x_ms_on_cold_crit" | "support_apply_exposure_for_X_ms_on_freeze" => {
            element.is_none_or(|e| e == "Cold")
        }
        "inflict_exposure_for_x_ms_on_shock" => element.is_none_or(|e| e == "Lightning"),
        _ => false,
    }
}

/// Skill-local curse effect scaling `(inc, more_factor)` from a stat on a
/// curse gem or its compatible supports (`curse_effect_+%`, Blasphemy).
pub fn curse_local_effect(stat: &str, value: f64) -> Option<(f64, f64)> {
    match stat {
        "curse_effect_+%" => Some((value, 1.0)),
        "support_blasphemy_curse_effect_+%_final" => Some((0.0, 1.0 + value / 100.0)),
        _ => None,
    }
}

/// Unmodeled enemy-side curse/mark payload name for a known curse/mark stat
/// that occupies a curse/mark slot but has no enemy calculation consumer yet.
/// Kept explicit so Compare-mode visibility (`unsupported:unknown_mod_name`)
/// and slot registration (`has_curse_payload`) do not depend on
/// `overlay/skill_stat_map.json`.
pub fn unmodeled_curse_payload_name(stat: &str) -> Option<&'static str> {
    Some(match stat {
        "hunters_mark_%_of_max_threshold_to_trigger_explosion_on_death" => "ExplosionThreshold",
        "active_skill_show_freeze_range_from_freezing_mark" => "Dummy",
        "base_skill_debuff_action_speed_+%_final_to_inflict" => "TemporalChainsActionSpeed",
        "thaumaturgist_mark_hit_damage_electrocute_multiplier_+%" => "ElectrocuteBuildup",
        "base_skill_buff_total_armour_-_to_grant" => "IgnoreArmour",
        _ => return None,
    })
}

/// Whether a curse or mark stat carries an enemy curse/mark payload so the
/// skill registers as a curse and occupies a curse/mark slot (even when its
/// specific enemy-side effect is not yet numerically modeled).
pub fn has_curse_payload(stat: &str) -> bool {
    curse_modifiers(stat, 0.0, &[]).is_some_and(|mods| !mods.is_empty())
        || unmodeled_curse_payload_name(stat).is_some()
}

/// Whether `stat` is a client tooltip/display switch or non-calculating
/// static-model control stat that cannot affect any calculated output when
/// neither native rules nor a skill-specific stat-map override consume it.
///
/// Checked only after both native rules and the stat-map catalog return
/// `Unknown`, so skill-specific overrides that reuse a display stat ID (such
/// as `ScavengedPlatingPlayer`'s `scavenged_plating_maximum_stacks_display`)
/// still take full effect.
pub fn is_ignored_display_or_control_stat(stat: &str) -> bool {
    stat.starts_with("quality_display_")
        || stat.starts_with("quality_hide_display_")
        || (stat.starts_with("quality_stat_") && stat.ends_with("_is_gem"))
        || stat.starts_with("dummy_stat_display_")
        || stat.starts_with("dummy_display_")
        || stat.starts_with("display_statset_")
        || stat.ends_with("_display_stat")
        || stat.ends_with("_display")
        || matches!(
            stat,
            // Client tooltip / presentation switches.
            "skill_specific_stat_description_mode"
                | "support_hourglass_display_cooldown_time_ms"
                | "display_skill_deals_thorns_damage"
                | "dps_display_statset_index"
                | "display_generic_ongoing_trigger_hide_energy_stats"
                | "display_no_sockets"
                // Pure targeting/upkeep/cap controls with no static-model modifier:
                // channelled over-time cost scaling is built into the cast-rate cost
                // model, targeting location cannot alter outputs, and dynamic charge /
                // resonance generation lockouts are superseded by user-configured state.
                | "cast_speed_modifiers_apply_to_over_time_cost"
                | "nova_skills_cast_at_target_location"
                | "cannot_gain_power_charges_during_skill"
                | "trinity_loss_per_hit"
                | "max_toads_per_doedre_cursed_ground"
                | "sandstorm_swipe_max_stages"
        )
}

/// The modifiers the stat `stat` of a skill, or of a support that applies to
/// it, grants that skill at `value`, when this table defines the stat. `None`
/// leaves the stat to the extracted stat map.
pub fn skill_modifiers(stat: &str, value: f64) -> Option<Vec<Modifier>> {
    skill_modifiers_with_charge_benefit(stat, value, 0.0)
}

fn inhibition_damage(value: f64, held: &str, damage: [&str; 2]) -> Vec<Modifier> {
    damage
        .into_iter()
        .map(|name| {
            Modifier::number(name, ModType::More, value).with_tag(ModTag::condition(held, false))
        })
        .collect()
}

/// Like [`skill_modifiers`], also scaling consumed-charge effect stats by
/// [`consumed_charge_benefit_multiplier`] when `double_chance > 0`.
pub fn skill_modifiers_with_charge_benefit(
    stat: &str,
    value: f64,
    double_chance: f64,
) -> Option<Vec<Modifier>> {
    let scaled = value * consumed_charge_benefit_multiplier(double_chance);
    let can_consume = || ModTag::condition("CannotConsumeCharges", true);
    let has_frenzy = || ModTag::MultiplierThreshold {
        var: "RemovableFrenzyCharge".into(),
        threshold: 1.0,
        upper: false,
    };
    match stat {
        // Rakiata's Flow grants inversion only to empowered elemental hits.
        "empowered_skills_treat_enemy_resistances_as_negated_on_elemental_damage_hit_%_chance" => {
            Some(vec![
                Modifier::number("HitsInvertEleResChance", ModType::Base, value / 100.0)
                    .with_tag(ModTag::condition(PassCondition::Empowered.as_str(), false)),
            ])
        }
        // GrantedEffectStatSets gives these supports a MORE modifier for the
        // other two elements while the matching Elemental Infusion is held.
        "support_cold_inhibitor_fire_and_lightning_damage_+%_final_if_you_have_a_cold_infusion" => {
            Some(inhibition_damage(
                value,
                "HasColdInfusion",
                ["FireDamage", "LightningDamage"],
            ))
        }
        "support_fire_inhibitor_cold_and_lightning_damage_+%_final_if_you_have_a_fire_infusion" => {
            Some(inhibition_damage(
                value,
                "HasFireInfusion",
                ["ColdDamage", "LightningDamage"],
            ))
        }
        "support_lightning_inhibitor_fire_and_cold_damage_+%_final_if_you_have_a_lightning_infusion" => {
            Some(inhibition_damage(
                value,
                "HasLightningInfusion",
                ["FireDamage", "ColdDamage"],
            ))
        }
        "support_infusion_inhibitor_damage_+%_final_if_you_have_infusion" => Some(vec![
            Modifier::number("Damage", ModType::More, value).with_tag(ModTag::ConditionAnyOf {
                vars: ["HasFireInfusion", "HasColdInfusion", "HasLightningInfusion"]
                    .map(str::to_owned)
                    .into(),
                negated: false,
            }),
        ]),
        // The selected form and the affected skill's consumed snapshot are
        // resolved before mapping, using the same linked-support judgement.
        "cannot_consume_infusions"
        | "cannot_consume_cold_infusions"
        | "cannot_consume_fire_infusions"
        | "cannot_consume_lightning_infusions" => Some(Vec::new()),
        "arc_chains_gained_from_infusion_consumption" => Some(vec![
            Modifier::number("ChainCountMax", ModType::Base, value)
                .with_tag(ModTag::condition("ArcLightningInfused", false)),
        ]),
        "arc_damage_+%_final_from_infusion_consumption" => Some(vec![
            Modifier::number("Damage", ModType::More, value)
                .with_tag(ModTag::condition("ArcLightningInfused", false)),
        ]),
        // Quench spends one Frenzy Charge on the skill that triggers Buried
        // Blade. The Blade's own bonus depends on the triggering use.
        "support_buried_blade_%_damage_to_gain_as_cold_when_consuming_frenzy_charges_for_chilled_ground" => {
            Some(vec![
                Modifier::number("DamageGainAsCold", ModType::Base, value)
                    .with_tag(ModTag::condition("CreatesBuriedBlades", false))
                    .with_tag(has_frenzy())
                    .with_tag(can_consume()),
            ])
        }
        "lightning_spear_additional_number_to_split_when_charged" => Some(vec![
            Modifier::number("SplitCount", ModType::Base, scaled)
                .with_tag(has_frenzy())
                .with_tag(can_consume()),
        ]),
        "rain_of_arrows_projectile_count_multiplier_per_frenzy_charge" => Some(vec![
            Modifier::number("ProjectileCount", ModType::More, scaled)
                .with_tag(has_frenzy())
                .with_tag(can_consume()),
        ]),
        "spiral_volley_X_chains_per_frenzy_charge_consumed" => Some(vec![
            Modifier::number("ChainCountMax", ModType::Base, scaled)
                .with_tag(ModTag::multiplier("RemovableFrenzyCharge", 1.0, None))
                .with_tag(can_consume()),
        ]),
        "spiral_volley_damage_+%_final_per_frenzy_charge_consumed" => Some(vec![
            Modifier::number("Damage", ModType::More, scaled)
                .with_tag(ModTag::multiplier("RemovableFrenzyCharge", 1.0, None))
                .with_tag(can_consume()),
        ]),
        "spiral_volley_damage_+%_final_when_frenzy_charges_consumed" => Some(vec![
            Modifier::number("Damage", ModType::More, scaled)
                .with_tag(has_frenzy())
                .with_tag(can_consume()),
        ]),
        "skill_consume_frenzy_charge_to_gain_skill_speed_+%_final" => Some(vec![
            Modifier::number("SkillSpeed", ModType::More, scaled)
                .with_tag(has_frenzy())
                .with_tag(can_consume()),
            Modifier::number("WarcrySpeed", ModType::More, scaled)
                .with_keyword_flags(KeywordFlags::WARCRY)
                .with_tag(has_frenzy())
                .with_tag(can_consume()),
            Modifier::number("TotemPlacementSpeed", ModType::More, scaled)
                .with_tag(has_frenzy())
                .with_tag(can_consume()),
        ]),
        "lightning_strike_damage_+%_final_per_power_charge" => Some(vec![
            Modifier::number("Damage", ModType::More, scaled)
                .with_flags(ModFlags::PROJECTILE)
                .with_tag(ModTag::multiplier("RemovablePowerCharge", 1.0, None))
                .with_tag(can_consume()),
        ]),
        _ => skill_modifiers_impl(stat, value)
            .or_else(|| global_skill_modifiers(stat, value))
            .or_else(|| global_skill_flag_or_compound_modifiers(stat, value)),
    }
}

pub(super) fn simultaneous_dual_wield_modifiers() -> [Modifier; 2] {
    use pobr_calc::calc::{PassCondition, hand_pass::SIMULTANEOUS_DUAL_WIELD_ATTACK};

    [
        Modifier::flag(SIMULTANEOUS_DUAL_WIELD_ATTACK),
        // Legacy hand passes average their theoretical DPS; this counts both
        // hits until the hand pass itself accounts for the two contributions.
        Modifier::number("DPS", ModType::More, 100.0)
            .with_tag(ModTag::condition("DualWielding", false))
            .with_tag(ModTag::condition(
                PassCondition::ScheduledDualWieldHits.as_str(),
                true,
            )),
    ]
}

fn skill_modifiers_impl(stat: &str, value: f64) -> Option<Vec<Modifier>> {
    if let Some(mods) = pobr_calc::calc::combo::skill_modifiers(stat, value) {
        return Some(mods);
    }
    match stat {
        // GrantedEffectQualityStats (Lightning Arrow / Gathering Storm):
        // "Lightning Damage with Hits has {0}% chance to be Lucky".
        "chance_for_extra_damage_roll_with_lightning_damage_%" => Some(vec![Modifier::number(
            "LightningLuckyHitsChance",
            ModType::Base,
            value,
        )]),
        // A skill's poison prohibition takes precedence over a weapon's guarantee.
        "cannot_poison" | "virtual_cannot_poison" => Some(if value != 0.0 {
            vec![Modifier::flag("CannotPoison")]
        } else {
            Vec::new()
        }),
        // GrantedEffectStatSetsPerLevel associates these damage IDs with the
        // pre-resolved player-level amounts, not the effectiveness coefficients.
        // The generic stat descriptions pair the Fire/Cold minimum and maximum
        // IDs directly as damage amounts, without a numeric transform.
        "spell_minimum_base_fire_damage" => Some(vec![Modifier::number(
            "FireDamageMin",
            ModType::Base,
            value,
        )]),
        "spell_maximum_base_fire_damage" => Some(vec![Modifier::number(
            "FireDamageMax",
            ModType::Base,
            value,
        )]),
        "spell_minimum_base_cold_damage" => Some(vec![Modifier::number(
            "ColdDamageMin",
            ModType::Base,
            value,
        )]),
        "spell_maximum_base_cold_damage" => Some(vec![Modifier::number(
            "ColdDamageMax",
            ModType::Base,
            value,
        )]),
        "spell_minimum_base_lightning_damage" => Some(vec![Modifier::number(
            "LightningDamageMin",
            ModType::Base,
            value,
        )]),
        "spell_maximum_base_lightning_damage" => Some(vec![Modifier::number(
            "LightningDamageMax",
            ModType::Base,
            value,
        )]),
        // "Fires {0} Projectiles": the stat is the total base count, not extras.
        "base_number_of_projectiles" => Some(vec![Modifier::number(
            "ProjectileCount",
            ModType::Base,
            value,
        )]),
        // The skill's CSD duration handler converts milliseconds to seconds.
        "base_skill_effect_duration" => Some(vec![Modifier::number(
            "SkillDurationBase",
            ModType::Base,
            value / 1000.0,
        )]),
        "base_skill_detonation_time" => Some(vec![Modifier::number(
            "DetonationTime",
            ModType::Base,
            value / 1000.0,
        )]),
        "skill_detonation_time_+%" => Some(vec![Modifier::number(
            "DetonationTime",
            ModType::Inc,
            value,
        )]),
        "melee_range_+" => Some(vec![
            Modifier::number("MeleeWeaponRange", ModType::Base, value),
            Modifier::number("UnarmedRange", ModType::Base, value),
        ]),
        "melee_weapon_range_+" => Some(vec![Modifier::number(
            "MeleeWeaponRange",
            ModType::Base,
            value,
        )]),
        // "{0}% increased amount of Life/Mana Leeched" and "Leech ...
        // {0}% faster" are distinct: speed changes duration, not amount.
        "base_life_leech_amount_+%" => Some(vec![Modifier::number(
            "LifeLeechAmount",
            ModType::Inc,
            value,
        )]),
        "base_mana_leech_amount_+%" => Some(vec![Modifier::number(
            "ManaLeechAmount",
            ModType::Inc,
            value,
        )]),
        "base_life_leech_rate_+%" => {
            Some(vec![Modifier::number("LifeLeechRate", ModType::Inc, value)])
        }
        "base_mana_leech_rate_+%" => {
            Some(vec![Modifier::number("ManaLeechRate", ModType::Inc, value)])
        }
        "base_energy_shield_leech_rate_+%" => Some(vec![Modifier::number(
            "EnergyShieldLeechRate",
            ModType::Inc,
            value,
        )]),
        // Life Thief / Soul Thief: "Leech {0}% of Physical Attack Damage
        // as Life/Mana". The game stores the percentage in hundredths.
        "base_life_leech_from_physical_attack_damage_permyriad"
        | "base_mana_leech_from_physical_attack_damage_permyriad" => {
            let name = if stat == "base_life_leech_from_physical_attack_damage_permyriad" {
                "PhysicalDamageLifeLeech"
            } else {
                "PhysicalDamageManaLeech"
            };
            Some(vec![
                Modifier::number(name, ModType::Base, value / 100.0).with_flags(ModFlags::ATTACK),
            ])
        }
        // Derange adds a cost equal to the character's Intelligence. Like
        // Archmage's added cost, support cost multipliers scale the skill's
        // own cost, not this additional resource cost.
        "gain_energy_shield_cost_equal_to_intelligence" => Some(vec![
            Modifier::number("ESCostNoMult", ModType::Base, value).with_tag(ModTag::PercentStat {
                stat: "Intelligence".into(),
                percent: Some(100.0),
            }),
        ]),
        "support_derange_damage_over_time_+%_final" => Some(vec![
            Modifier::number("Damage", ModType::More, value).with_flags(ModFlags::DOT),
        ]),
        // GrantedEffectStatSets gives these skills a separate rate for the
        // non-damaging Decay debuff. The SupportDecayPlayer damage penalty
        // below belongs to the skill's damage channel.
        "base_decay_to_inflict_per_minute" => Some(vec![Modifier::number(
            "DecayInflicted",
            ModType::Base,
            value / 60.0,
        )]),
        "support_decay_decay_inflicted_+%_final" => Some(vec![Modifier::number(
            "DecayInflicted",
            ModType::More,
            value,
        )]),
        // GrantedEffectStatSets gives this damage only to Herald of Chayula's
        // Explosion. Killing Blows and Dreamer's Wrath can consume Decay, but
        // neither the amount consumed nor how often that happens follows from
        // the Herald's own speed or its Decay inflicted per hit.
        CHAOS_DAMAGE_PER_DECAY_CONSUMED => {
            let per_decay = ModTag::multiplier(HERALD_DECAY_CONSUMED, 1.0, None);
            Some(vec![
                Modifier::number("ChaosDamageMin", ModType::Base, value)
                    .with_tag(per_decay.clone()),
                Modifier::number("ChaosDamageMax", ModType::Base, value).with_tag(per_decay),
                Modifier::flag("DealNoDamage").with_tag(ModTag::MultiplierThreshold {
                    var: HERALD_DECAY_CONSUMED.into(),
                    threshold: 0.0,
                    upper: true,
                }),
                Modifier::flag(pobr_calc::calc::trigger::EVENT_RATE_UNMODELLED),
            ])
        }
        // 1.0 support gem MORE multipliers missing from the legacy stat map.
        "support_echoing_cry_damage_+%_final"
        | "support_decay_damage_+%_final"
        | "support_meginord_damage_+%_final"
        | "support_clustertrap_damage_+%_final"
        | "support_multithrow_damage_+%_final"
        | "support_chain_reaction_damage_+%_final" => {
            Some(vec![Modifier::number("Damage", ModType::More, value)])
        }
        "support_scattershot_skill_speed_+%_final" => Some(vec![
            Modifier::number("SkillSpeed", ModType::More, value),
            Modifier::number("WarcrySpeed", ModType::More, value)
                .with_keyword_flags(KeywordFlags::WARCRY),
            Modifier::number("TotemPlacementSpeed", ModType::More, value),
        ]),
        "support_multiple_arrows_projectile_speed_+%_final" => Some(vec![Modifier::number(
            "ProjectileSpeed",
            ModType::More,
            value,
        )]),
        "support_impending_doom_curse_duration_+%_final" => Some(vec![
            Modifier::number("Duration", ModType::More, value)
                .with_keyword_flags(KeywordFlags::CURSE),
        ]),
        "support_surprise_attack_ambushing_critical_strike_multiplier_+%_final" => Some(vec![
            Modifier::number("CriticalStrikeMultiplier", ModType::More, value)
                .with_tag(ModTag::condition("AmbushingSkill", false)),
        ]),
        "support_surprise_attack_ambushing_critical_strike_chance_+%_final" => Some(vec![
            Modifier::number("CriticalStrikeChance", ModType::More, value)
                .with_tag(ModTag::condition("AmbushingSkill", false)),
        ]),
        "support_echoing_cry_area_of_effect_+%_final" => {
            Some(vec![Modifier::number("AreaOfEffect", ModType::More, value)])
        }
        "support_stronger_ignites_hit_damage_+%_final" => Some(vec![
            Modifier::number("Damage", ModType::More, value).with_flags(ModFlags::HIT),
        ]),
        "support_stronger_ignites_ignite_effect_+%_final" => Some(vec![
            Modifier::number("AilmentMagnitude", ModType::More, value)
                .with_keyword_flags(KeywordFlags::IGNITE),
        ]),
        "active_skill_electrocute_duration_+%_final" => Some(vec![Modifier::number(
            "ElectrocuteDuration",
            ModType::More,
            value,
        )]),
        "support_charge_inhibitor_damage_+%_final_if_you_have_charge" => Some(vec![
            Modifier::number("Damage", ModType::More, value)
                .with_tag(while_holding("TotalCharges")),
        ]),
        "skill_disabled_unless_cloned" => Some(vec![Modifier::flag("MirageSkill")]),
        // Native Ballista hosts and the support half that makes a socketed
        // attack Ballista-used. This is skill identity, not a combat toggle.
        "base_skill_is_ballistified" | "is_ranged_attack_totem" => Some(if value != 0.0 {
            vec![Modifier::flag("Condition:BallistaSkill")]
        } else {
            Vec::new()
        }),
        // Infliction is recognised across the build, not just this skill.
        stat if inflicts_incision(stat) => Some(Vec::new()),
        "pin_almost_pinned_enemies" => Some(vec![Modifier::flag("PinOnPrimed")]),
        "pin_duration_+%" => Some(vec![Modifier::number(
            "EnemyPinDuration",
            ModType::Inc,
            value,
        )]),
        "support_pin_pin_duration_+%_final" | "support_pinned_pin_duration_+%_final" => {
            Some(vec![Modifier::number(
                "EnemyPinDuration",
                ModType::More,
                value,
            )])
        }
        // Armour Break per hit (`calc::effect_views`): "Break Armour equal to
        // {0}% of Physical / Fire / Hit Damage dealt", "Supported Skills Break
        // {0}% more Armour".
        "armour_break_physical_damage_%_dealt_as_armour_break"
        | "armour_break_fire_damage_%_dealt_as_armour_break"
        | "chaos_damage_%_dealt_as_armour_break"
        | "armour_break_damage_%_dealt_as_armour_break" => {
            let name = match stat {
                "armour_break_physical_damage_%_dealt_as_armour_break" => {
                    "PhysicalDamageAsArmourBreak"
                }
                "armour_break_fire_damage_%_dealt_as_armour_break" => "FireDamageAsArmourBreak",
                "chaos_damage_%_dealt_as_armour_break" => "ChaosDamageAsArmourBreak",
                _ => "HitDamageAsArmourBreak",
            };
            Some(vec![Modifier::number(name, ModType::Base, value)])
        }
        "support_increased_armour_break_armour_break_amount_+%_final" => {
            Some(vec![Modifier::number(
                "ArmourBreakPerHit",
                ModType::More,
                value,
            )])
        }
        // On-hit debuff chances for the uptime views: "{0}% chance to Daze on
        // Hit", "Attacks have {0}% chance to Maim on Hit", "Maim on Hit",
        // "{0}% chance to Blind Enemies on Hit with Attacks".
        "base_chance_to_daze_%" => Some(vec![Modifier::number("DazeChance", ModType::Base, value)]),
        "maim_on_hit_%" => Some(vec![
            Modifier::number("MaimChance", ModType::Base, value).with_flags(ModFlags::ATTACK),
        ]),
        "global_maim_on_hit" => Some(vec![Modifier::number("MaimChance", ModType::Base, 100.0)]),
        "attacks_chance_to_blind_on_hit_%" => Some(vec![
            Modifier::number("BlindChance", ModType::Base, value).with_flags(ModFlags::ATTACK),
        ]),
        "cannot_daze" => Some(vec![Modifier::flag("CannotDaze")]),
        "cannot_inflict_maim" => Some(vec![Modifier::flag("CannotMaim")]),
        "cannot_inflict_blind" => Some(vec![Modifier::flag("CannotBlind")]),
        // The curse's own activation delay, in milliseconds.
        "curse_delay_duration_ms" => Some(vec![Modifier::number(
            "CurseDelayBase",
            ModType::Base,
            value / 1000.0,
        )]),
        "chance_%_to_create_additional_remnant" => Some(vec![Modifier::number(
            "AdditionalRemnantChance",
            ModType::Base,
            value,
        )]),

        // Conductive Runes: "Rune limit" of the placed Hazard runes (game
        // constant 20); read by the ActiveHazardLimit view only.
        "rune_hazard_base_number_of_runes_allowed" => Some(vec![Modifier::number(
            "HazardRuneLimit",
            ModType::Base,
            value,
        )]),
        // These stat sets give the maximum number of concurrent orbs.
        "orb_of_storms_base_maximum_number_of_orbs" | "solar_orb_base_maximum_number_of_orbs" => {
            Some(vec![Modifier::number("OrbLimitBase", ModType::Base, value)])
        }
        "apply_modifiers_to_damage_with_shades" => {
            Some(vec![Modifier::flag("Condition:DamageWithShades")])
        }
        SHADE_BASE_LIFE_STAT => Some(vec![Modifier::number(
            "ShadeLifeBase",
            ModType::Base,
            value,
        )]),
        SUPPORT_SHADE_LIFE_MORE_STAT => {
            Some(vec![Modifier::number("ShadeLife", ModType::More, value)])
        }
        // The action's own movement penalty, with Mobility/Deliberation
        // modifying the penalty rather than the character's movement speed.
        "movement_speed_+%_final_while_performing_action" => Some(vec![Modifier::number(
            "SkillMovementSpeed",
            ModType::More,
            value,
        )]),
        "movement_speed_penalty_+%_while_performing_action" => Some(vec![Modifier::number(
            "MovementSpeedPenalty",
            ModType::Inc,
            value,
        )]),
        "support_mobility_movement_speed_penalty_+%_final_while_performing_action"
        | "support_deliberation_movement_speed_penalty_+%_final_while_performing_action" => {
            Some(vec![Modifier::number(
                "MovementSpeedPenalty",
                ModType::More,
                value,
            )])
        }
        "can_perform_skill_while_moving" => Some(vec![Modifier::flag("UsableWhileMoving")]),
        "aura_effect_+%" => Some(vec![Modifier::number(
            "SelectedMagnitude",
            ModType::Inc,
            value,
        )]),
        "curse_effect_+%" => Some(vec![Modifier::number(
            "SelectedCurseEffect",
            ModType::Inc,
            value,
        )]),

        "display_fake_attack_hit_poison" => Some(vec![
            Modifier::number("PoisonChance", ModType::Base, 100.0).with_flags(ModFlags::ATTACK),
        ]),
        // The selected effect deals no damage; secondary explosions have
        // their own stat sets without this stat.
        "base_deal_no_damage" => Some(vec![Modifier::flag("DealNoDamage")]),
        // Shattering Spite: "50% less Magnitude of Damaging Ailments
        // inflicted". This scales damaging ailments, not hits or Shock/Chill.
        "active_skill_damaging_ailment_effect_+%_final" => Some(vec![Modifier::number(
            "AilmentEffect",
            ModType::More,
            value,
        )]),
        // Explosive Demise detonates an allied minion below this life
        // threshold. With no minion present there is nothing to detonate.
        "command_minion_target_ally_below_x_life" => {
            Some(vec![Modifier::flag("DealNoDamage").with_tag(
                ModTag::MultiplierThreshold {
                    var: "MinionPresenceCount".into(),
                    threshold: 0.0,
                    upper: true,
                },
            )])
        }
        "base_minimum_channel_time_ms" => Some(vec![Modifier::number(
            "ChannelMinimumTime",
            ModType::Base,
            value / 1000.0,
        )]),
        // Spectral Helix: "can Bounce up to +{0} times".
        "spectral_spiral_weapon_base_number_of_bounces" => {
            Some(vec![Modifier::number("BounceCount", ModType::Base, value)])
        }
        // Aftershock I/II and Stampede/Volcanic Fissure quality grant the
        // same Surpassing chance as Rhythm of Fire. Fissures and Tectonic
        // Slams can override the default equal-damage rule.
        "slam_aftershock_chance_%" => Some(vec![Modifier::number(
            "AftershockChance",
            ModType::Base,
            value,
        )]),
        "active_skill_aftershock_damage_+%_final"
        | "aftershock_damage_+%_final_from_support_dual_cascade_aftershocks" => {
            Some(vec![Modifier::number(
                "AftershockDamage",
                ModType::More,
                value,
            )])
        }
        // Tectonic Slams (SupportSlamAftershocksPlayer): displaced cascade
        // Aftershock(s) and separate Aftershock area multiplier.
        "number_of_dual_cascade_aftershocks" => Some(vec![Modifier::number(
            "CascadeAftershocks",
            ModType::Base,
            value,
        )]),
        "aftershock_area_of_effect_+%_final_from_support_dual_cascade_aftershocks" => {
            Some(vec![Modifier::number(
                "AftershockAreaOfEffect",
                ModType::More,
                value,
            )])
        }
        "channel_start_lock_cancelling_of_attack_time_%" => Some(vec![Modifier::number(
            "ChannelStartLock",
            ModType::Base,
            value,
        )]),
        "channel_end_duration_as_%_of_attack_time" | "channel_end_duration_as_%_of_use_time" => {
            Some(vec![Modifier::number(
                "ChannelReleaseFraction",
                ModType::Base,
                value,
            )])
        }
        "channel_skill_end_animation_duration_override_ms" => Some(vec![Modifier::number(
            "ChannelReleaseTime",
            ModType::Base,
            value / 1000.0,
        )]),
        "channelled_slam_max_stages" | "detonating_arrow_max_number_of_stages" => {
            Some(vec![Modifier::number(
                "ChannelMaxStages",
                ModType::Base,
                value,
            )])
        }
        // "40% more Damage with Hits for each stage"; not ailment damage.
        "channelled_slam_damage_+%_final_per_stage" => Some(vec![
            Modifier::number("Damage", ModType::More, value)
                .with_keyword_flags(KeywordFlags::HIT)
                .with_tag(ModTag::multiplier(
                    pobr_calc::calc::channel::STAGES,
                    1.0,
                    None,
                )),
        ]),
        "spike_slam_max_spikes" => Some(vec![Modifier::number(
            "EarthshatterPillarLimit",
            ModType::Base,
            value,
        )]),
        // DAT Earthshatter quality: more damage with hits per existing Earthen Pillar.
        "earthshatter_damage_+%_final_per_spike" => Some(vec![
            Modifier::number("EarthshatterPillarHitDamage", ModType::More, value).with_tag(
                ModTag::multiplier(
                    pobr_calc::calc::PassMultiplier::EarthshatterPillars.as_str(),
                    1.0,
                    None,
                ),
            ),
        ]),
        // Graven Stakes' explosion uses the stack count on the attached target.
        "graven_stakes_explosion_hit_damage_+%_final_per_impale_on_attached_target" => Some(vec![
            Modifier::number("Damage", ModType::More, value)
                .with_keyword_flags(KeywordFlags::HIT)
                .with_tag(ModTag::multiplier(
                    pobr_calc::calc::PassMultiplier::ImpalesOnTarget.as_str(),
                    1.0,
                    None,
                )),
        ]),
        "detonating_arrow_all_damage_%_to_gain_as_fire_per_stage" => Some(vec![
            Modifier::number("DamageGainAsFire", ModType::Base, value).with_tag(
                ModTag::multiplier(pobr_calc::calc::channel::STAGES, 1.0, None),
            ),
        ]),
        // Build preparation reads the cost to qualify the configured use.
        CONSUME_HEAT_STAT => Some(Vec::new()),
        // The build reads the generating effect's base limit for the shared Presence snapshot.
        BURIED_BLADE_LIMIT_STAT => Some(Vec::new()),
        // Explosive Grenade and Cluster Grenade gain extra fire damage when the use consumes Heat.
        "active_skill_all_damage_%_as_fire_if_heat_is_consumed" => Some(vec![
            Modifier::number("SkillDamageGainAsFire", ModType::Base, value)
                .with_tag(ModTag::condition("ConsumedHeat", false)),
        ]),
        // Incendiary Shot's Heat bonus scales Ignite magnitude.
        "ignite_effect_+%_final_if_heat_is_consumed" => Some(vec![
            Modifier::number("AilmentMagnitude", ModType::More, value)
                .with_keyword_flags(KeywordFlags::IGNITE)
                .with_tag(ModTag::condition("ConsumedHeat", false)),
        ]),
        // Supporting Fire: "{0} Volleys" per command, each dealing
        // the attack's damage. Volley count changes DPS, not each hit.
        "death_from_above_number_of_volleys" => Some(vec![Modifier::number(
            "DPS",
            ModType::More,
            (value.max(1.0) - 1.0) * 100.0,
        )]),
        // Dark Pact adds a percentage of the target skeleton's maximum Life.
        "skeletal_chains_aoe_%_health_dealt_as_chaos_damage" => Some(vec![Modifier::number(
            "DarkPactLifeAsChaos",
            ModType::Base,
            value,
        )]),
        // The burning stat is a percentage per minute, not per second.
        "herald_of_ash_burning_%_overkill_damage_per_minute" => Some(vec![Modifier::number(
            "HeraldOfAshBurningPerMinute",
            ModType::Base,
            value,
        )]),
        "support_inevitable_criticals_critical_strike_chance_+%_per_second" => {
            Some(vec![Modifier::number(
                "InexorableCritChancePerSecond",
                ModType::Base,
                value,
            )])
        }
        "support_inevitable_criticals_critical_strike_chance_+%_cap" => {
            Some(vec![Modifier::number(
                "InexorableCritChanceCap",
                ModType::Base,
                value,
            )])
        }
        "support_inevitable_criticals_critical_strike_multiplier_+%_final_per_second" => {
            Some(vec![Modifier::number(
                "InexorableCritBonusPerSecond",
                ModType::Base,
                value,
            )])
        }
        "support_inevitable_criticals_critical_strike_multiplier_+%_final_cap" => {
            Some(vec![Modifier::number(
                "InexorableCritBonusCap",
                ModType::Base,
                value,
            )])
        }
        // Armour Implosion's damage multiplier depends on the selected target's rarity.
        "active_skill_damage_+%_final_vs_unique_enemies" => Some(vec![
            Modifier::number("Damage", ModType::More, value)
                .with_tag(ModTag::condition("Effective", false))
                .with_tag(ModTag::condition("Unique", false)),
        ]),
        // "{0}% more damage with Hits for blasts originating from a Unique enemy".
        "snap_damage_+%_final_if_created_from_unique" => Some(vec![
            Modifier::number("Damage", ModType::More, value)
                .with_flags(ModFlags::HIT)
                .with_tag(ModTag::Condition {
                    var: "Unique".into(),
                    negated: false,
                    actor: None,
                }),
        ]),
        stat if inflicts_withered(stat) => Some(Vec::new()),
        stat if is_summoned_minion_count(stat) => Some(Vec::new()),
        // Granted to the skill's minions where they are created
        // (`skill_env::spawn_minions`).
        stat if is_minion_stat(stat) => Some(Vec::new()),
        // Read where a minion's skill is chosen (`calc::MinionSkill`).
        COMMAND_SKILL_STAT => Some(Vec::new()),
        // Read by the weapon source resolver: a shield's defence replaces
        // the character's unarmed damage for Raise Shield and Parry, and
        // per-shield-defence scaling stats are added directly there rather than
        // through `skill_stat_map`'s unpopulated `ArmourOnWeapon 2` tag.
        "replace_off_hand_unarmed_attack_stats_with_shield_type"
        | "replace_off_hand_unarmed_attack_stats_with_shield_wieldable_type" => Some(Vec::new()),
        stat if crate::skill_env::parse_per_shield_defence_stat(stat).is_some() => Some(Vec::new()),
        // "Your Hits can't be Evaded" (including the implicit stat on palms).
        "global_always_hit" => Some(vec![Modifier::flag("CannotBeEvaded")]),
        // These flags identify a boost source. Preparation resolves the
        // selected attack's state separately from the support's availability.
        "support_ancestral_call_strike_is_ancestral_boosted"
        | "strikes_are_ancestrally_boosted" => {
            Some(vec![Modifier::flag("Condition:AncestrallyBoosted")])
        }
        "ancestral_call_spirit_strike_interval_ms" | "ancestral_slam_interval_duration" => {
            let name = if stat == "ancestral_call_spirit_strike_interval_ms" {
                "AncestralCallCooldown"
            } else {
                "FistOfWarCooldown"
            };
            // Both native values are milliseconds, despite the Slam name.
            Some(vec![
                Modifier::number(name, ModType::Base, value / 1000.0),
                Modifier::flag("Condition:AncestrallyBoosted"),
            ])
        }
        "double_ancestral_boost_effect" => Some(vec![Modifier::number(
            "Multiplier:AncestralBoostEffect",
            ModType::Base,
            1.0,
        )]),
        // Call III's damage penalty applies to every supported attack, not
        // just the uses that receive its boost.
        "support_ancestral_call_damage_+%_final" => {
            Some(vec![Modifier::number("Damage", ModType::More, value)])
        }
        // The Cry grants these to the character through its buff, once.
        "ancestral_cry_empowered_attacks_strike_X_additional_enemies"
        | "ancestral_cry_non_skill_physical_to_fire_convert_%"
        | "gem_quality_ancestral_cry_global_fire_damage_granted_+%_final" => Some(Vec::new()),
        // Mace Strike hits once with each weapon.
        "skill_double_hits_when_dual_wielding" => Some(simultaneous_dual_wield_modifiers().into()),
        // Reap: "Culling Strike" (`calc::skill_dot::cull_multiplier`).
        "kill_enemy_on_hit_if_under_10%_life" => Some(vec![Modifier::flag("CanCull")]),
        // Culling Strike I/II: "Supported Skills have Culling Strike
        // against Rare or Unique Enemies". Boss presets use the bare rarity
        // condition; explicit enemy configuration uses the prefixed one.
        // No previous cull is required for this grant.
        "support_culling_strike_vs_rare_or_unique_enemy"
        | "culling_strike_vs_rare_or_unique_enemy" => Some(vec![
            Modifier::flag("CanCull")
                .with_tag(ModTag::condition("Effective", false))
                .with_tag(ModTag::ConditionAnyOf {
                    vars: vec!["RareOrUnique".into(), "EnemyRareOrUnique".into()],
                    negated: false,
                }),
        ]),
        // Detonate Living: "Your Spells have Culling Strike".
        "spells_have_culling_strike" => {
            Some(vec![Modifier::flag("CanCull").with_flags(ModFlags::SPELL)])
        }
        // Put on the enemy whichever skill crushes it
        // (`skill_env::skill_crushing_on_hit`).
        stat if crushes_on_hit(stat) => Some(Vec::new()),
        // Decompose: "Poisons enemies as though dealing Chaos damage equal
        // to {0}% of Corpse's maximum Life": what it deals poisons.
        "corpse_explosion_monster_life_permillage_chaos" => {
            Some(vec![Modifier::number("PoisonChance", ModType::Base, 100.0)])
        }
        // The corpse's Life the skill deals, where the corpse is known
        // (`calc_orchestrator::skill::mods::corpse_explosion_modifiers`).
        stat if corpse_explosion_damage(stat, 0.0).is_some() => Some(Vec::new()),
        // Put on the enemy as the skill's debuff (`debuff_modifiers`).
        stat if debuff_modifiers(stat, 0.0).is_some() => Some(Vec::new()),
        // Ice Bite grants a player buff, not an additional skill-local gain.
        // Frostfire (1.0) models Freeze consumption explicitly via
        // `frostfireFreezesConsumed` / `FrostfireIgniteBonusUnits`.
        ICE_BITE_GAIN_AS_COLD
        | "companion_takes_%_damage_before_you_from_support"
        | "support_loyalty_parent_damage_takes_%_from_companion_life"
        | "gain_x_rage_on_attack_hit"
        | "gain_x_rage_on_melee_hit"
        | "warcry_grant_X_rage_per_5_power"
        | "skill_can_fire_arrows"
        | "consume_all_freeze_on_ignite" => Some(Vec::new()),
        // Raise the buff of the Offering, or the effect of the Remnants, of
        // the skill they are on, where that buff is made
        // (`skill_env::buff_specs`).
        OFFERING_BUFF_EFFECT | DANSE_MACABRE_OFFERING_BUFF_EFFECT | REMNANT_EFFECT => {
            Some(Vec::new())
        }
        // The buff collector reads this recipient override for the supported skill.
        REMNANTS_AFFECT_ALLIES_INSTEAD => Some(Vec::new()),
        "all_damage_gained_as_cold_instead" => Some(vec![Modifier::flag(GAINS_ONLY_COLD)]),
        // Rapid Casting grants increased cast speed to the supported spell.
        // The stat value is already a percentage, not a time or a MORE factor.
        "base_cast_speed_+%" => Some(vec![Modifier::number("CastSpeed", ModType::Inc, value)]),
        // "{0}% increased Projectile Speed" (Spark's quality), Twister's
        // additional quality, and the speed multipliers of projectile supports.
        "base_projectile_speed_+%" => Some(vec![Modifier::number(
            "ProjectileSpeed",
            ModType::Inc,
            value,
        )]),
        "active_skill_projectile_speed_+%_final"
        | "support_faster_projectiles_projectile_speed_+%_final"
        | "support_slower_projectiles_projectile_speed_+%_final" => Some(vec![Modifier::number(
            "ProjectileSpeed",
            ModType::More,
            value,
        )]),
        // Heavy Projectiles: the supported skill's projectiles deal more damage.
        // A mixed skill can also have non-projectile hits (e.g. Charged Slash).
        "support_deceleration_projectile_damage_+%_final" => Some(vec![
            Modifier::number("Damage", ModType::More, value).with_flags(ModFlags::PROJECTILE),
        ]),
        // A meta gem's triggered skills cost nothing (Fire Spell on Hit's
        // `no_cost`). It is their cost, not the meta gem's reservation of
        // Spirit, which `HasNoCost` would also waive.
        "no_cost" => Some(vec![Modifier::number("Cost", ModType::More, -100.0)]),
        // Efficiency: "Supported Skills have {0}% more Cost" / "less Cost",
        // of whatever the skill costs.
        "support_inspiration_cost_+%_final" => {
            Some(vec![Modifier::number("Cost", ModType::More, value)])
        }
        // "{0}% increased Mana Cost Efficiency of Spells".
        "base_spell_mana_cost_efficiency_+%" => Some(vec![
            Modifier::number("ManaCostEfficiency", ModType::Inc, value)
                .with_tag(ModTag::SkillTypes(SkillTypes::SPELL)),
        ]),
        // "Supported Skills have {0}% increased Mana Cost Efficiency".
        "base_mana_cost_efficiency_+%" => Some(vec![Modifier::number(
            "ManaCostEfficiency",
            ModType::Inc,
            value,
        )]),
        // "Supported Skills have {0}% of Mana Costs Converted to Life Costs".
        "base_skill_cost_life_instead_of_mana_%" => Some(vec![Modifier::number(
            "HybridManaAndLifeCost_Life",
            ModType::Base,
            value,
        )]),
        // Says nothing about the curse the support applies to: the Witchtoads
        // use the skill the support grants (see `granted_skill_modifiers`).
        WITCHTOAD_SPAWN_INTERVAL_MS => Some(Vec::new()),
        // "Spells Cast by Totems have {0}% increased Cast Speed" and "Attacks
        // used by Totems have {0}% increased Attack Speed" (Urgent Totems):
        // for the skills a totem uses, as the same line on a passive is.
        "totem_skill_cast_speed_+%" => Some(vec![
            Modifier::number("CastSpeed", ModType::Inc, value)
                .with_flags(ModFlags::SPELL)
                .with_keyword_flags(KeywordFlags::TOTEM),
        ]),
        "totem_skill_attack_speed_+%" => Some(vec![
            Modifier::number("AttackSpeed", ModType::Inc, value)
                .with_keyword_flags(KeywordFlags::TOTEM),
        ]),
        // Chayula's Will attacks every 200 ms while its tornado exists;
        // the character's attack speed does not change that interval.
        "archon_of_chayula_tornado_attack_interval_ms" if value > 0.0 => {
            Some(vec![Modifier::number(
                "SkillUseRate",
                ModType::Base,
                1000.0 / value,
            )])
        }
        // Rain of Arrows: "One arrow lands every {0} seconds", with
        // "Modifiers to Projectile speed apply to arrow landing frequency"
        // (`calc::rain`).
        "rain_of_arrows_delay_per_arrow" => Some(vec![Modifier::number(
            pobr_calc::calc::rain::LANDING_INTERVAL,
            ModType::Base,
            value,
        )]),
        // "Can Hit each enemy only once every {0} seconds", of what a rain or
        // a storm drops. Only a rain whose landings the engine knows reads it.
        "rain_hit_delay_ms" => Some(vec![Modifier::number(
            pobr_calc::calc::rain::HIT_INTERVAL,
            ModType::Base,
            value,
        )]),
        // Flicker Strike performs additional strikes per Power Charge consumed.
        "flicker_strike_additional_flickers_from_power_charges" => Some(vec![Modifier::number(
            "AdditionalFlickersPerPowerCharge",
            ModType::Base,
            value,
        )]),
        CONSUMED_CHARGE_BENEFIT_DOUBLE_CHANCE => Some(vec![Modifier::number(
            "ConsumedChargeBenefitDoubleChance",
            ModType::Base,
            value,
        )]),
        // Spell Echo: "Supported Spells Echo {0} times". Each echo repeats
        // the spell, so a use under a cooldown is that many more casts
        // (`calc::offence::apply_cooldown_cap`).
        "support_spell_echo_number_of_echo_cascades" => {
            Some(vec![Modifier::number("RepeatCount", ModType::Base, value)])
        }
        "echoed_spell_area_of_effect_+%" => Some(vec![Modifier::number(
            "RepeatAreaOfEffect",
            ModType::Inc,
            value,
        )]),
        // Rigwald's Ferocity: increased Attack Speed and more Damage for
        // Supported Skills, each only while using one of the two weapon sets.
        "support_rigwald_attack_speed_+%_in_weapon_set_one" => Some(vec![
            Modifier::number("AttackSpeed", ModType::Inc, value)
                .with_tag(while_using_weapon_set(1)),
        ]),
        "support_rigwald_attack_speed_+%_in_weapon_set_two" => Some(vec![
            Modifier::number("AttackSpeed", ModType::Inc, value)
                .with_tag(while_using_weapon_set(2)),
        ]),
        "support_rigwald_damage_+%_final_in_weapon_set_one" => Some(vec![
            Modifier::number("Damage", ModType::More, value).with_tag(while_using_weapon_set(1)),
        ]),
        "support_rigwald_damage_+%_final_in_weapon_set_two" => Some(vec![
            Modifier::number("Damage", ModType::More, value).with_tag(while_using_weapon_set(2)),
        ]),
        "skill_rapid_fire_repeats_per_broken_seal" => Some(if value > 0.0 {
            vec![Modifier::flag("DamageSeal")]
        } else {
            Vec::new()
        }),
        _ => None,
    }
}

/// Unconditional global skill/support stats verified directly against game stat
/// definitions and consumer ModNames (no per-stat-set override, no GlobalEffect).
fn global_skill_modifiers(stat: &str, value: f64) -> Option<Vec<Modifier>> {
    let single = match stat {
        // Spell, secondary, weapon, and added attack base damage bounds
        "spell_minimum_base_physical_damage"
        | "secondary_minimum_base_physical_damage"
        | "attack_minimum_added_physical_damage"
        | "main_hand_weapon_minimum_physical_damage" => ("PhysicalDamageMin", ModType::Base, value),
        "spell_maximum_base_physical_damage"
        | "secondary_maximum_base_physical_damage"
        | "attack_maximum_added_physical_damage"
        | "main_hand_weapon_maximum_physical_damage" => ("PhysicalDamageMax", ModType::Base, value),
        "secondary_minimum_base_fire_damage"
        | "attack_minimum_added_fire_damage"
        | "main_hand_weapon_minimum_fire_damage" => ("FireDamageMin", ModType::Base, value),
        "secondary_maximum_base_fire_damage"
        | "attack_maximum_added_fire_damage"
        | "main_hand_weapon_maximum_fire_damage" => ("FireDamageMax", ModType::Base, value),
        "secondary_minimum_base_cold_damage"
        | "spell_minimum_added_cold_damage"
        | "attack_minimum_added_cold_damage"
        | "main_hand_weapon_minimum_cold_damage" => ("ColdDamageMin", ModType::Base, value),
        "secondary_maximum_base_cold_damage"
        | "spell_maximum_added_cold_damage"
        | "attack_maximum_added_cold_damage"
        | "main_hand_weapon_maximum_cold_damage" => ("ColdDamageMax", ModType::Base, value),
        "secondary_minimum_base_lightning_damage"
        | "attack_minimum_added_lightning_damage"
        | "main_hand_weapon_minimum_lightning_damage" => {
            ("LightningDamageMin", ModType::Base, value)
        }
        "secondary_maximum_base_lightning_damage"
        | "attack_maximum_added_lightning_damage"
        | "main_hand_weapon_maximum_lightning_damage" => {
            ("LightningDamageMax", ModType::Base, value)
        }
        "spell_minimum_base_chaos_damage"
        | "secondary_minimum_base_chaos_damage"
        | "attack_minimum_added_chaos_damage" => ("ChaosDamageMin", ModType::Base, value),
        "spell_maximum_base_chaos_damage"
        | "secondary_maximum_base_chaos_damage"
        | "attack_maximum_added_chaos_damage" => ("ChaosDamageMax", ModType::Base, value),

        // Base damage over time per minute -> per second
        "base_physical_damage_to_deal_per_minute" => ("PhysicalDot", ModType::Base, value / 60.0),
        "base_fire_damage_to_deal_per_minute" => ("FireDot", ModType::Base, value / 60.0),
        "base_cold_damage_to_deal_per_minute" => ("ColdDot", ModType::Base, value / 60.0),
        "base_chaos_damage_to_deal_per_minute" => ("ChaosDot", ModType::Base, value / 60.0),
        // Skill conversions and damage gained as extra
        "active_skill_base_physical_damage_%_to_convert_to_fire" => {
            ("SkillPhysicalDamageConvertToFire", ModType::Base, value)
        }
        "active_skill_base_physical_damage_%_to_convert_to_cold" => {
            ("SkillPhysicalDamageConvertToCold", ModType::Base, value)
        }
        "active_skill_base_physical_damage_%_to_convert_to_lightning" => (
            "SkillPhysicalDamageConvertToLightning",
            ModType::Base,
            value,
        ),
        "active_skill_base_physical_damage_%_to_convert_to_chaos" => {
            ("SkillPhysicalDamageConvertToChaos", ModType::Base, value)
        }
        "active_skill_base_cold_damage_%_to_convert_to_fire" => {
            ("SkillColdDamageConvertToFire", ModType::Base, value)
        }
        "active_skill_base_cold_damage_%_to_convert_to_chaos" => {
            ("SkillColdDamageConvertToChaos", ModType::Base, value)
        }
        "active_skill_base_fire_damage_%_to_convert_to_chaos" => {
            ("SkillFireDamageConvertToChaos", ModType::Base, value)
        }
        "active_skill_base_lightning_damage_%_to_convert_to_chaos" => {
            ("SkillLightningDamageConvertToChaos", ModType::Base, value)
        }
        "non_skill_base_all_damage_%_to_gain_as_fire"
        | "active_skill_base_all_damage_%_to_gain_as_fire" => {
            ("DamageGainAsFire", ModType::Base, value)
        }
        "non_skill_base_all_damage_%_to_gain_as_cold"
        | "active_skill_base_all_damage_%_to_gain_as_cold" => {
            ("DamageGainAsCold", ModType::Base, value)
        }
        "non_skill_base_all_damage_%_to_gain_as_lightning"
        | "active_skill_base_all_damage_%_to_gain_as_lightning" => {
            ("DamageGainAsLightning", ModType::Base, value)
        }
        "non_skill_base_all_damage_%_to_gain_as_chaos"
        | "active_skill_base_all_damage_%_to_gain_as_chaos" => {
            ("DamageGainAsChaos", ModType::Base, value)
        }
        "active_skill_base_physical_damage_%_to_gain_as_fire" => {
            ("PhysicalDamageGainAsFire", ModType::Base, value)
        }
        "active_skill_base_physical_damage_%_to_gain_as_cold" => {
            ("PhysicalDamageGainAsCold", ModType::Base, value)
        }
        "non_skill_base_physical_damage_%_to_gain_as_chaos" => {
            ("PhysicalDamageGainAsChaos", ModType::Base, value)
        }
        "non_skill_base_fire_damage_%_to_gain_as_chaos" => {
            ("FireDamageGainAsChaos", ModType::Base, value)
        }
        "non_skill_base_cold_damage_%_to_gain_as_chaos" => {
            ("ColdDamageGainAsChaos", ModType::Base, value)
        }
        "non_skill_base_lightning_damage_%_to_gain_as_chaos" => {
            ("LightningDamageGainAsChaos", ModType::Base, value)
        }

        // Duration, action time, speed, cooldown, area, crit, penetration, general damage
        "base_secondary_skill_effect_duration" => {
            ("SkillDurationSecondaryBase", ModType::Base, value / 1000.0)
        }
        "skill_effect_duration_+%" => ("Duration", ModType::Inc, value),
        "active_skill_quality_duration_+%_final" => ("Duration", ModType::More, value),
        "additional_weapon_base_attack_time_ms" => ("AttackSpeed", ModType::Base, value / 1000.0),
        "base_spell_cast_time_ms" => ("CastSpeed", ModType::Base, value / 1000.0),
        "total_attack_time_+_ms" => ("TotalAttackTime", ModType::Base, value / 1000.0),
        "total_cast_time_+_ms" => ("TotalCastTime", ModType::Base, value / 1000.0),
        "attack_speed_+%" => ("AttackSpeed", ModType::Inc, value),
        "active_skill_attack_speed_+%_final"
        | "supplementary_stat_container_attack_speed_+%_final"
        | "support_dual_cascade_aftershocks_attack_speed_+%_final" => {
            ("AttackSpeed", ModType::More, value)
        }
        "active_skill_cast_speed_+%_final" => ("CastSpeed", ModType::More, value),
        "base_cooldown_modifiable_repeat_interval_ms" => {
            ("CooldownRecovery", ModType::Base, value / 1000.0)
        }
        "base_cooldown_speed_+%"
        | "support_cooldown_reduction_cooldown_recovery_+%"
        | "grenade_skill_cooldown_speed_+%" => ("CooldownRecovery", ModType::Inc, value),
        "base_cooldown_speed_+%_final" => ("CooldownRecovery", ModType::More, value),
        "base_mana_cost_-%" => ("ManaCost", ModType::Inc, -value),
        "no_mana_cost" => ("ManaCost", ModType::More, -100.0),
        "active_skill_base_area_of_effect_radius" => ("SkillAreaRadiusBase", ModType::Base, value),
        "base_skill_area_of_effect_+%" => ("AreaOfEffect", ModType::Inc, value),
        "active_skill_area_of_effect_+%_final" | "sand_disk_final_area_of_effect_+%_final" => {
            ("AreaOfEffect", ModType::More, value)
        }
        "active_skill_area_of_effect_radius_+%_final" => {
            ("AreaOfEffectRadius", ModType::More, value)
        }
        "damage_+%" => ("Damage", ModType::Inc, value),
        "active_skill_damage_+%_final" => ("Damage", ModType::More, value),
        "active_skill_physical_damage_+%_final" => ("PhysicalDamage", ModType::More, value),
        "active_skill_fire_damage_+%_final" => ("FireDamage", ModType::More, value),
        "active_skill_cold_damage_+%_final" => ("ColdDamage", ModType::More, value),
        "active_skill_lightning_damage_+%_final" => ("LightningDamage", ModType::More, value),
        "base_critical_strike_multiplier_+" => ("CriticalStrikeMultiplier", ModType::Inc, value),
        "additional_base_critical_strike_chance" => {
            ("CriticalStrikeChance", ModType::Base, value / 100.0)
        }
        "active_skill_critical_strike_chance_+%_final" => {
            ("CriticalStrikeChance", ModType::More, value)
        }
        "base_penetrate_elemental_resistances_%" => ("ElementalPenetration", ModType::Base, value),
        "base_reduce_enemy_fire_resistance_%" => ("FirePenetration", ModType::Base, value),
        "base_reduce_enemy_cold_resistance_%" => ("ColdPenetration", ModType::Base, value),
        "base_reduce_enemy_lightning_resistance_%" => {
            ("LightningPenetration", ModType::Base, value)
        }
        "treat_enemy_resistances_as_negated_on_elemental_damage_hit_%_chance" => {
            ("HitsInvertEleResChance", ModType::Base, value / 100.0)
        }

        // Projectiles, chaining, piercing, splitting, seals
        "number_of_additional_projectiles" => ("ProjectileCount", ModType::Base, value),
        "spell_skills_fire_2_additional_projectiles_final_chance_%" => {
            ("TwoAdditionalProjectilesChance", ModType::Base, value)
        }
        "number_of_chains" => ("ChainCountMax", ModType::Base, value),
        "projectile_chance_to_chain_1_extra_time_from_terrain_%" => {
            ("TerrainChainChance", ModType::Base, value)
        }
        "projectile_base_number_of_targets_to_pierce" => ("PierceCount", ModType::Base, value),
        "base_chance_to_pierce_%" => ("PierceCount", ModType::Base, value / 100.0),
        "projectile_number_to_split" => ("SplitCount", ModType::Base, value),
        "base_maximum_seals_for_skill" => ("SealCount", ModType::Base, value),
        "support_%_of_total_cast_time_as_base_skill_seal_gain_interval" => {
            ("SealGainFrequency", ModType::Base, value)
        }
        "support_spell_rapid_fire_repeat_use_damage_+%_final" => {
            ("SealRepeatPenalty", ModType::More, value)
        }

        // Ailment chances, buildup, magnitudes, durations
        "base_chance_to_poison_on_hit_%" => ("PoisonChance", ModType::Base, value),
        "global_poison_on_hit" => ("PoisonChance", ModType::Base, 100.0),
        "base_poison_duration_+%" => ("PoisonDuration", ModType::Inc, value),
        "base_chance_to_inflict_bleeding_%" => ("BleedChance", ModType::Base, value),
        "global_bleed_on_hit" => ("BleedChance", ModType::Base, 100.0),
        "always_ignite" => ("EnemyIgniteChance", ModType::Base, 100.0),
        "base_chance_to_ignite_%" => ("EnemyIgniteChance", ModType::Base, value),
        "faster_burn_%" => ("IgniteFaster", ModType::Inc, value),
        "always_shock" => ("EnemyShockChance", ModType::Base, 100.0),
        "base_chance_to_shock_%" => ("EnemyShockChance", ModType::Base, value),
        "ignite_chance_+%" => ("EnemyIgniteChance", ModType::Inc, value),
        "shock_chance_+%" => ("EnemyShockChance", ModType::Inc, value),
        "active_skill_ignite_chance_+%_final" => ("EnemyIgniteChance", ModType::More, value),
        "active_skill_shock_chance_+%_final" => ("EnemyShockChance", ModType::More, value),
        "active_skill_hit_damage_freeze_multiplier_+%_final"
        | "support_hypothermia_hit_damage_freeze_multiplier_+%_final" => {
            ("EnemyFreezeBuildup", ModType::More, value)
        }
        "hit_damage_freeze_multiplier_+%" => ("EnemyFreezeBuildup", ModType::Inc, value),
        "active_skill_chill_effect_+%_final" => ("EnemyChillMagnitude", ModType::More, value),
        "shock_effect_+%" => ("EnemyShockMagnitude", ModType::Inc, value),
        "active_skill_shock_effect_+%_final" => ("EnemyShockMagnitude", ModType::More, value),
        "ignite_duration_+%" => ("IgniteDuration", ModType::Inc, value),
        "active_skill_ignite_duration_+%_final" => ("IgniteDuration", ModType::More, value),
        "base_bleed_duration_+%" => ("BleedDuration", ModType::Inc, value),
        "shock_duration_+%" => ("EnemyShockDuration", ModType::Inc, value),
        "freeze_duration_+%" => ("EnemyFreezeDuration", ModType::Inc, value),
        "active_skill_freeze_duration_+%_final" => ("EnemyFreezeDuration", ModType::More, value),

        // Totems, warcry power, grenades
        "totem_elemental_resistance_%" => ("TotemElementalResist", ModType::Base, value),
        "totem_chaos_resistance_%" => ("TotemChaosResist", ModType::Base, value),
        "totem_maximum_all_elemental_resistances_%" => {
            ("TotemElementalResistMax", ModType::Base, value)
        }
        "base_totem_duration" => ("TotemDuration", ModType::Base, value / 1000.0),
        "totem_duration_+%" => ("TotemDuration", ModType::Inc, value),
        "summon_totem_cast_speed_+%" => ("TotemPlacementSpeed", ModType::Inc, value),
        "warcry_empowers_per_X_monster_power" => ("WarcryPowerPer", ModType::Base, value),
        "warcry_empowers_per_X_monster_power_mp_cap" => ("WarcryPowerCap", ModType::Base, value),
        "grenade_skill_%_chance_to_explode_twice" => ("GrenadeActivateTwice", ModType::Base, value),
        "inflict_impale_X_times_on_hit" => ("ImpalesOnHit", ModType::Base, value),
        "active_skill_impale_magnitude_+%_final" => ("ImpaleEffect", ModType::More, value),
        "impale_magnitude_+%" => ("ImpaleEffect", ModType::Inc, value),
        "extract_up_to_X_additional_impale_stacks_on_hit" => {
            ("AdditionalImpalesExtracted", ModType::Base, value)
        }
        // Blasphemy's curse effect penalty is already folded into the
        // supported curse's `BuffSpec.local_effect_more` via `curse_local_effect`.
        // The primary channel must emit `SelectedCurseEffect` (for sidebar/detail
        // display only), never global `CurseEffect` (which would double-scale
        // the Blasphemy curse and leak onto other curses/marks).
        "support_blasphemy_curse_effect_+%_final" => ("SelectedCurseEffect", ModType::More, value),
        "incinerate_gain_stage_every_x_ms" => (
            "SkillChannelStageTimeOverride",
            ModType::Base,
            value / 1000.0,
        ),
        _ => return None,
    };
    Some(vec![Modifier::number(single.0, single.1, single.2)])
}

fn global_skill_flag_or_compound_modifiers(stat: &str, value: f64) -> Option<Vec<Modifier>> {
    let flags: &[&str] = match stat {
        "spell_damage_modifiers_apply_to_skill_dot" => &["DotIsSpell"],
        "base_skill_show_average_damage_instead_of_dps" => &["ShowAverageDamage"],
        "is_sand_disk_stat_set" => &["Condition:SandDiskStatSet"],
        "base_skill_exerted_itself" => &["Condition:Empowered"],
        "projectile_damage_modifiers_apply_to_skill_dot" => &["DotIsProjectile"],
        "poison_duration_is_skill_duration" => &["PoisonDurationIsSkillDuration"],
        "hits_ignore_enemy_fire_resistance" => &["IgnoreFireResistance"],
        "always_pierce" => &["PierceAllTargets"],
        "cannot_pierce" => &["CannotPierce"],
        "projectiles_cannot_fork" => &["CannotFork"],
        "base_projectiles_cannot_chain" => &["CannotChain"],
        "projectiles_cannot_split" | "projectile_behaviour_only_explode" => &["CannotSplit"],
        "number_of_projectiles_cannot_be_modified"
        | "base_modifiers_to_projectile_count_do_not_apply" => &["NoAdditionalProjectiles"],
        "modifiers_to_number_of_projectiles_instead_apply_to_splitting" => &[
            "NoAdditionalProjectiles",
            "AdditionalProjectilesAddSplitsInstead",
        ],
        "projectile_speed_additive_modifiers_also_apply_to_projectile_damage" => {
            &["ProjectileSpeedAppliesToProjectileDamage"]
        }
        "base_skill_is_sealed_skill" => &["HasSeals"],
        "global_cannot_crit" => &["NeverCrit"],
        "never_shock" => &["CannotShock"],
        "never_freeze" => &["CannotFreeze"],
        "never_ignite" => &["CannotIgnite"],
        "never_chill" => &["CannotChill"],
        "cannot_cause_bleeding" => &["CannotBleed"],
        "cannot_impale" => &["CannotImpale"],
        "inflict_X_impales_on_hit_per_monster_power" => &["ImpalesOnHitPerMonsterPower"],
        "cannot_extract_impale" => &["CannotExtractImpale"],
        "spells_can_extract_impale" => &["SpellsCanExtractImpale"],
        "impales_are_spectral" => &["SpectralImpales"],
        "base_cold_damage_can_impale" => &["ColdCanImpale"],
        "never_freeze_or_chill" => &["CannotFreeze", "CannotChill"],
        "active_skill_never_freeze_shock_ignite" => {
            &["CannotFreeze", "CannotShock", "CannotIgnite"]
        }
        "cannot_inflict_status_ailments" => {
            &["CannotShock", "CannotChill", "CannotFreeze", "CannotIgnite"]
        }
        "cannot_inflict_elemental_ailments" => &[
            "CannotShock",
            "CannotChill",
            "CannotFreeze",
            "CannotIgnite",
            "CannotElectrocute",
        ],
        "base_deal_no_chaos_damage" => &["DealNoChaos"],
        "elemental_discharge_no_physical_chaos_damage" => &["DealNoPhysical", "DealNoChaos"],
        "deal_no_elemental_damage" => &["DealNoFire", "DealNoCold", "DealNoLightning"],
        "mana_leech_from_elemental_instead" => &[
            "ManaLeechBasedOnElementalDamage",
            "Condition:NoManaLeechFromPhysicalDamage",
        ],
        "base_chaos_damage_can_ignite" => &["ChaosCanIgnite"],
        "chaos_damage_can_freeze" => &["ChaosCanFreeze"],
        "chaos_damage_can_shock" => &["ChaosCanShock"],
        "physical_damage_can_freeze" => &["PhysicalCanFreeze"],
        "base_lightning_damage_can_electrocute" => &["LightningCanElectrocute"],
        "base_physical_damage_can_electrocute" => &["PhysicalCanElectrocute"],
        "base_fire_damage_can_electrocute" => &["FireCanElectrocute"],
        "base_cold_damage_can_electrocute" => &["ColdCanElectrocute"],
        "base_chaos_damage_can_electrocute" => &["ChaosCanElectrocute"],
        "all_damage_can_electrocute" => &[
            "PhysicalCanElectrocute",
            "FireCanElectrocute",
            "ColdCanElectrocute",
            "LightningCanElectrocute",
            "ChaosCanElectrocute",
        ],
        _ => &[],
    };
    if !flags.is_empty() {
        return Some(flags.iter().copied().map(Modifier::flag).collect());
    }
    match stat {
        "all_attack_damage_can_electrocute" => Some(vec![
            Modifier::flag("PhysicalCanElectrocute").with_flags(ModFlags::ATTACK),
            Modifier::flag("FireCanElectrocute").with_flags(ModFlags::ATTACK),
            Modifier::flag("ColdCanElectrocute").with_flags(ModFlags::ATTACK),
            Modifier::flag("LightningCanElectrocute").with_flags(ModFlags::ATTACK),
            Modifier::flag("ChaosCanElectrocute").with_flags(ModFlags::ATTACK),
        ]),
        "curse_area_of_effect_+%" => Some(vec![
            Modifier::number("AreaOfEffect", ModType::Inc, value)
                .with_keyword_flags(KeywordFlags::CURSE),
        ]),
        "base_curse_duration_+%" => Some(vec![
            Modifier::number("Duration", ModType::Inc, value)
                .with_keyword_flags(KeywordFlags::CURSE),
        ]),
        "bleed_on_hit_with_attacks_%" => Some(vec![
            Modifier::number("BleedChance", ModType::Base, value).with_flags(ModFlags::ATTACK),
        ]),
        "attacks_inflict_bleeding_on_hit" => Some(vec![
            Modifier::number("BleedChance", ModType::Base, 100.0).with_flags(ModFlags::ATTACK),
        ]),
        "base_ignite_effect_+%" => Some(vec![
            Modifier::number("AilmentMagnitude", ModType::Inc, value)
                .with_keyword_flags(KeywordFlags::IGNITE),
        ]),
        "active_skill_ignite_effect_+%_final" => Some(vec![
            Modifier::number("AilmentMagnitude", ModType::More, value)
                .with_keyword_flags(KeywordFlags::IGNITE),
        ]),
        "ignite_effect_+%_final_against_frozen_enemies" => Some(vec![
            Modifier::number("AilmentMagnitude", ModType::More, value)
                .with_keyword_flags(KeywordFlags::IGNITE)
                .with_tag(ModTag::condition("Effective", false))
                .with_tag(ModTag::condition("EnemyFrozen", false)),
        ]),
        // Frostfire (1.0): consumes all Freeze consumptions on an ignited
        // Frozen enemy for 25% more Ignite Magnitude plus 25% per Freeze
        // consumed. `prepare.rs` maps an explicit whole count N >= 1 to
        // `FrostfireIgniteBonusUnits = N + 1` (0 when blank/invalid), so a
        // single MORE modifier scales linearly as `value * (N + 1)` without
        // multiplying the base and per-consumption portions separately;
        // `stat_map.rs` suppresses the paired equal base row in 1.0.
        "support_frostfire_ignite_effect_+%_final_per_freeze_consumption" => Some(vec![
            Modifier::number("AilmentMagnitude", ModType::More, value)
                .with_keyword_flags(KeywordFlags::IGNITE)
                .with_tag(ModTag::condition("Effective", false))
                .with_tag(ModTag::condition("EnemyFrozen", false))
                .with_tag(ModTag::MultiplierThreshold {
                    var: "FrostfireIgniteBonusUnits".into(),
                    threshold: 2.0,
                    upper: false,
                })
                .with_tag(ModTag::multiplier("FrostfireIgniteBonusUnits", 1.0, None)),
        ]),
        "active_skill_bleeding_effect_+%_final" => Some(vec![
            Modifier::number("AilmentMagnitude", ModType::More, value)
                .with_keyword_flags(KeywordFlags::BLEED),
        ]),
        "projectiles_fork" => Some(vec![
            Modifier::flag("ForkOnce"),
            Modifier::number("ForkCountMax", ModType::Base, value),
        ]),
        "number_of_additional_poison_stacks" => Some(vec![
            Modifier::number("PoisonStacks", ModType::Base, value),
            Modifier::flag("PoisonCanStack"),
        ]),
        "bone_spear_power_charged_aoe_+" => Some(vec![
            Modifier::number("SkillAreaRadiusExtra", ModType::Base, value).with_tag(
                ModTag::MultiplierThreshold {
                    var: "RemovablePowerCharge".into(),
                    threshold: 1.0,
                    upper: false,
                },
            ),
        ]),
        "vaal_flameblast_radius_+_per_stage" => Some(vec![
            Modifier::number("SkillAreaRadiusExtra", ModType::Base, value)
                .with_tag(ModTag::multiplier("FlameblastStage", 1.0, None)),
        ]),
        "aftershock_radius_+_per_previous_aftershock" => Some(vec![
            Modifier::number("SkillAreaRadiusExtra", ModType::Base, value).with_tag(
                ModTag::Multiplier {
                    var: "SuperchargedSlamStage".into(),
                    div: 1.0,
                    limit: Some(30.0),
                    actor: None,
                    limit_var: None,
                    limit_actor: None,
                    invert: false,
                    limit_total: true,
                },
            ),
        ]),
        "support_swift_affliction_skill_effect_and_damaging_ailment_duration_+%_final" => {
            Some(vec![
                Modifier::number("Duration", ModType::More, value),
                Modifier::number("DamagingAilmentDuration", ModType::More, value),
            ])
        }
        "exposure_effect_+%" => Some(vec![
            Modifier::number("FireExposureEffect", ModType::Inc, value),
            Modifier::number("ColdExposureEffect", ModType::Inc, value),
            Modifier::number("LightningExposureEffect", ModType::Inc, value),
        ]),
        "base_skill_ward_cost_as_%_of_life_and_mana_cost" => Some(vec![
            Modifier::number("WardCostAsPercentOfManaCost", ModType::Base, value),
            Modifier::number("WardCostAsPercentOfLifeCost", ModType::Base, value),
        ]),
        "active_skill_attack_speed_+%_final_while_dual_wielding" => Some(vec![
            Modifier::number("AttackSpeed", ModType::More, value)
                .with_tag(ModTag::condition("DualWielding", false)),
        ]),
        "active_skill_damage_+%_final_while_dual_wielding" => {
            let [flag, dps] = simultaneous_dual_wield_modifiers();
            Some(vec![
                Modifier::number("Damage", ModType::More, value)
                    .with_tag(ModTag::condition("DualWielding", false)),
                flag,
                dps,
            ])
        }
        "active_skill_damage_+%_final_against_heavy_stunned_enemies" => Some(vec![
            Modifier::number("Damage", ModType::More, value)
                .with_tag(ModTag::condition("EnemyHeavyStunned", false)),
        ]),
        "active_skill_damage_+%_final_vs_burning_enemies" => Some(vec![
            Modifier::number("Damage", ModType::More, value)
                .with_tag(ModTag::condition("EnemyBurning", false)),
        ]),
        "active_skill_damage_+%_final_vs_chilled_enemies" => Some(vec![
            Modifier::number("Damage", ModType::More, value)
                .with_keyword_flags(KeywordFlags::HIT)
                .with_tag(ModTag::condition("EnemyChilled", false)),
        ]),
        "active_skill_damage_+%_final_vs_immobilised_enemies" => Some(vec![
            Modifier::number("Damage", ModType::More, value)
                .with_tag(ModTag::condition("EnemyImmobilised", false)),
        ]),
        "active_skill_poison_effect_+%_final" => Some(vec![
            Modifier::number("AilmentMagnitude", ModType::More, value)
                .with_keyword_flags(KeywordFlags::POISON),
        ]),
        "active_skill_projectile_damage_+%_final" => Some(vec![
            Modifier::number("Damage", ModType::More, value).with_flags(ModFlags::PROJECTILE),
        ]),
        "attack_damage_is_lucky_if_surrounded" => Some(vec![
            Modifier::flag("LuckyHits").with_tag(ModTag::condition("Surrounded", false)),
        ]),
        "attacks_roll_crits_twice" => Some(vec![
            Modifier::flag("BifurcateCrit").with_tag(ModTag::SkillTypes(SkillTypes::ATTACK)),
        ]),
        "base_number_of_arrows" => Some(vec![
            Modifier::number("ProjectileCount", ModType::Base, value - 1.0)
                .with_keyword_flags(KeywordFlags::ARROW),
        ]),
        "bleed_chance_+%_vs_full_life_enemy" => Some(vec![
            Modifier::number("BleedChance", ModType::Inc, value)
                .with_tag(ModTag::condition("EnemyFullLife", false)),
        ]),
        "bleed_on_melee_attack_chance_%" => Some(vec![
            Modifier::number("BleedChance", ModType::Base, value).with_flags(ModFlags::MELEE),
        ]),
        "critical_strike_chance_+%_per_5_rage" => Some(vec![
            Modifier::number("CriticalStrikeChance", ModType::Inc, value)
                .with_tag(ModTag::multiplier("Rage", 5.0, None)),
        ]),
        "critical_strike_chance_+%_vs_immobilised_enemies" => Some(vec![
            Modifier::number("CriticalStrikeChance", ModType::Inc, value)
                .with_tag(ModTag::condition("EnemyImmobilised", false)),
        ]),
        "damage_+%_vs_frozen_enemies" => Some(vec![
            Modifier::number("Damage", ModType::Inc, value)
                .with_keyword_flags(KeywordFlags::HIT)
                .with_tag(ModTag::condition("EnemyFrozen", false)),
        ]),
        "display_fake_attack_hit_ignite" => Some(vec![
            Modifier::number("EnemyIgniteChance", ModType::Base, 100.0)
                .with_flags(ModFlags::ATTACK),
        ]),
        "mark_effect_+%" => Some(vec![
            Modifier::number("SelectedCurseEffect", ModType::Inc, value)
                .with_tag(ModTag::SkillTypes(SkillTypes::MARK)),
        ]),
        "non_skill_base_all_damage_%_to_gain_as_fire_with_attacks_vs_burning_enemies" => {
            Some(vec![
                Modifier::number("DamageGainAsFire", ModType::Base, value)
                    .with_tag(ModTag::condition("EnemyBurning", false)),
            ])
        }
        "number_of_additional_forks_base" => Some(vec![
            Modifier::flag("ForkTwice"),
            Modifier::number("ForkCountMax", ModType::Base, value),
        ]),
        "returning_projectiles_always_pierce" => Some(vec![
            Modifier::flag("PierceAllTargets")
                .with_tag(ModTag::condition("ReturningProjectile", false)),
        ]),
        "shield_charge_damage_+%_maximum" => Some(vec![
            Modifier::number("Damage", ModType::More, value)
                .with_keyword_flags(KeywordFlags::HIT)
                .with_tag(ModTag::DistanceRamp {
                    ramp: vec![(0.0, 0.0), (60.0, 1.0)],
                }),
        ]),
        "warcry_speed_+%" => Some(vec![
            Modifier::number("WarcrySpeed", ModType::Inc, value)
                .with_keyword_flags(KeywordFlags::WARCRY),
        ]),
        "skill_speed_+%" => Some(
            SKILL_SPEED
                .into_iter()
                .map(|speed| {
                    let modifier = Modifier::number(speed, ModType::Inc, value);
                    if speed == "WarcrySpeed" {
                        modifier.with_keyword_flags(KeywordFlags::WARCRY)
                    } else {
                        modifier
                    }
                })
                .collect(),
        ),
        "support_culmination_damage_+%_final_per_combo_stack" => Some(vec![
            Modifier::number("Damage", ModType::More, value).with_tag(ModTag::Multiplier {
                var: "ComboStacks".into(),
                div: 1.0,
                limit: None,
                actor: None,
                limit_var: Some("ComboStacksMax".into()),
                limit_actor: None,
                invert: false,
                limit_total: false,
            }),
        ]),
        "support_no_fear_damage_+%_final_per_second_up_to_30%" => Some(vec![
            Modifier::number("Damage", ModType::More, value)
                .with_tag(ModTag::condition("UsingStoicism", false))
                .with_tag(ModTag::condition("DodgeRolledRecently", true))
                .with_tag(ModTag::condition("UsedTravelSkillRecently", true))
                .with_tag(ModTag::Multiplier {
                    var: "StoicismSeconds".into(),
                    div: 1.0,
                    limit: None,
                    actor: None,
                    limit_var: Some("StoicismCap".into()),
                    limit_actor: None,
                    invert: false,
                    limit_total: true,
                }),
        ]),
        "support_rapid_decay_damage_over_time_+%_final" => Some(vec![
            Modifier::number("Damage", ModType::More, value).with_flags(ModFlags::DOT),
        ]),
        "support_spell_damage_+%_final_while_above_90%_maximum_mana" => Some(vec![
            Modifier::number("Damage", ModType::More, value)
                .with_flags(ModFlags::SPELL)
                .with_tag(ModTag::condition("FullMana", false)),
        ]),
        "support_trap_damage_+%_final" => Some(vec![
            Modifier::number("Damage", ModType::More, value).with_keyword_flags(KeywordFlags::TRAP),
        ]),
        "windstorm_gain_all_damage_%_as_corresponding_element_if_empowered" => Some(vec![
            Modifier::number("DamageGainAsFire", ModType::Base, value)
                .with_tag(ModTag::condition("WhirlwindBuffFire", false)),
            Modifier::number("DamageGainAsCold", ModType::Base, value)
                .with_tag(ModTag::condition("WhirlwindBuffCold", false)),
            Modifier::number("DamageGainAsLightning", ModType::Base, value)
                .with_tag(ModTag::condition("WhirlwindBuffLightning", false)),
        ]),
        _ => None,
    }
}

/// "while using Weapon Set `set`": the condition the build sets for the
/// weapon set in use, `WeaponSet1` or `WeaponSet2`.
fn while_using_weapon_set(set: u8) -> ModTag {
    ModTag::condition(format!("WeaponSet{set}"), false)
}

/// The modifiers the stat `stat` of a support grants, at `value`, to the
/// active skill that the same gem grants. `stats` is every stat of the
/// support. Empty when this table has nothing to say about the stat.
pub fn granted_skill_modifiers(stat: &str, value: f64, stats: &[SkillDamageStat]) -> Vec<Modifier> {
    granted_skill_modifiers_impl(stat, value, stats)
}

fn granted_skill_modifiers_impl(
    stat: &str,
    value: f64,
    stats: &[SkillDamageStat],
) -> Vec<Modifier> {
    let sibling = |id: &str| stats.iter().find(|ds| ds.stat == id).map(|ds| ds.value);
    match stat {
        // Walking Calamity and The Stars Answer repeatedly trigger their
        // granted meteor at this interval while the parent skill is active.
        // This is the arrival rate for the selected meteor damage form,
        // assuming a single target, rather than the character's attack rate.
        "walking_calamity_spawn_meteor_every_ms" if value > 0.0 => vec![Modifier::number(
            "SkillUseRate",
            ModType::Base,
            1000.0 / value,
        )],
        // Doedre's Undoing: "Each Cursed Ground area from Supported Skills
        // spawns a Witchtoad every {0} seconds", with "Limit {0} areas of
        // Cursed Ground". The skill the gem grants, Dark Consequences, "is
        // Triggered when Witchtoads leap at enemies": it is used once per
        // Witchtoad, so at the rate they spawn, whatever the character's
        // cast speed. The enemy is taken to stand in every area the
        // character may have.
        WITCHTOAD_SPAWN_INTERVAL_MS if value > 0.0 => {
            let areas = sibling("maximum_curse_zones_allowed")
                .unwrap_or(1.0)
                .max(1.0);
            vec![Modifier::number(
                "SkillUseRate",
                ModType::Base,
                areas * 1000.0 / value,
            )]
        }
        _ => Vec::new(),
    }
}

/// Predator's Mark, the mark Pounce applies: "Marked target takes {0}%
/// increased damage for each of its enemies within 6 metres of it, up to
/// {1}%". The stat of `{0}`.
/// Oil Barrage: its Oil Ground applies Exposure, lowering each elemental
/// Resistance of the enemies in it by this much.
const OIL_EXPOSURE: &str = "skill_base_oil_exposure_-_to_total_elemental_resistance";

/// The modifiers the stat `stat` of a skill puts on the enemies it affects at
/// `value`, its quality added, when this table defines the stat. They are the
/// skill's debuff (`skill_env::buff_specs::buff_skill_specs`). `None` leaves
/// the stat to the extracted stat map.
pub fn debuff_modifiers(stat: &str, value: f64) -> Option<Vec<Modifier>> {
    debuff_modifiers_impl(stat, value)
}

fn debuff_modifiers_impl(stat: &str, value: f64) -> Option<Vec<Modifier>> {
    match stat {
        // The enemy is taken to stand in the Oil or be hit by all-elemental
        // Exposure. Exposure of each element is reduced with the others
        // (`calc::setup_env::reduce_enemy_exposure`).
        OIL_EXPOSURE
        | "active_skill_all_elemental_exposure_magnitude"
        | "all_exposure_on_hit_magnitude" => Some(
            ["FireExposure", "ColdExposure", "LightningExposure"]
                .into_iter()
                .map(|name| Modifier::number(name, ModType::Base, value))
                .collect(),
        ),
        _ => None,
    }
}

const PREDATORS_MARK_PER_ENEMY: &str = "skill_wolf_mark_damage_taken_+%_per_nearby_enemy";

/// The stat of `{1}` in [`PREDATORS_MARK_PER_ENEMY`]'s text, the maximum.
const PREDATORS_MARK_MAXIMUM: &str = "skill_wolf_mark_damage_taken_+%_cap";

/// Enemy payloads from a monster's own curse stat set. Player curses keep
/// their skill-specific mappings (including their target and value transforms).
pub fn minion_curse_modifiers(
    stat: &str,
    value: f64,
    stats: &[SkillDamageStat],
) -> Option<Vec<Modifier>> {
    minion_curse_modifiers_impl(stat, value, stats)
}

fn minion_curse_modifiers_impl(
    stat: &str,
    value: f64,
    stats: &[SkillDamageStat],
) -> Option<Vec<Modifier>> {
    let sibling = |id: &str| stats.iter().find(|ds| ds.stat == id).map(|ds| ds.value);
    match stat {
        // The curse's own stats describe what its target receives. These
        // also occur on monster curses, without a player-skill stat map.
        "base_chaos_damage_resistance_%" => {
            Some(vec![Modifier::number("ChaosResist", ModType::Base, value)])
        }
        "physical_damage_taken_+%" => Some(vec![Modifier::number(
            "PhysicalDamageTaken",
            ModType::Inc,
            value,
        )]),
        "accuracy_rating_+%" => Some(vec![Modifier::number("Accuracy", ModType::Inc, value)]),
        "base_skill_buff_damage_+%_final_to_apply" => {
            let mut modifier = Modifier::number("Damage", ModType::More, value);
            // Enfeeble has a separate value against Unique enemies;
            // the monster version has only one value for every target.
            if sibling("base_skill_buff_damage_+%_final_vs_unique_to_apply").is_some() {
                modifier.tags.push(ModTag::condition("Unique", true));
            }
            Some(vec![modifier])
        }
        "base_skill_buff_damage_+%_final_vs_unique_to_apply" => Some(vec![
            Modifier::number("Damage", ModType::More, value)
                .with_tag(ModTag::condition("Unique", false)),
        ]),

        _ => curse_modifiers(stat, value, stats),
    }
}

/// The modifiers the stat `stat` of a curse or a mark puts on the enemy at
/// `value`, when this table defines the stat. `stats` is every stat of the
/// skill, each with its quality added. `None` leaves the stat to the
/// extracted stat map.
pub fn curse_modifiers(stat: &str, value: f64, stats: &[SkillDamageStat]) -> Option<Vec<Modifier>> {
    curse_modifiers_impl(stat, value, stats)
}

fn curse_modifiers_impl(
    stat: &str,
    value: f64,
    stats: &[SkillDamageStat],
) -> Option<Vec<Modifier>> {
    let sibling = |id: &str| stats.iter().find(|ds| ds.stat == id).map(|ds| ds.value);
    match stat {
        // Despair: lowers target Chaos Resistance.
        "base_skill_buff_chaos_damage_resistance_%_to_apply" => {
            Some(vec![Modifier::number("ChaosResist", ModType::Base, value)])
        }
        // Elemental Weakness: lowers target Fire, Cold and Lightning Resistance.
        "base_skill_buff_all_elements_resistance_%_to_apply" => Some(
            ["FireResist", "ColdResist", "LightningResist"]
                .into_iter()
                .map(|name| {
                    let mut modifier = Modifier::number(name, ModType::Base, value);
                    modifier.expanded_from =
                        Some(pobr_calc::model::modifier::ModExpansion::AllElementalResistance);
                    modifier
                })
                .collect(),
        ),
        // Enfeeble: cursed non-Unique enemies deal less Damage.
        "base_skill_buff_damage_+%_final_to_apply" => Some(vec![
            Modifier::number("Damage", ModType::More, value)
                .with_tag(ModTag::condition("Unique", true)),
        ]),
        // Freezing Mark: marked enemy suffers more Freeze buildup from hits.
        "freezing_mark_hit_damage_freeze_multiplier_+%_final" => Some(vec![Modifier::number(
            "FreezeBuildup",
            ModType::More,
            value,
        )]),
        // Sniper's Mark: hits against marked enemy gain Critical Damage Bonus,
        // and alt-quality Sniper's Mark reduces marked enemy outgoing damage.
        "enemy_additional_critical_strike_multiplier_against_self" => Some(vec![Modifier::number(
            "SelfCritMultiplier",
            ModType::Base,
            value,
        )]),
        "gem_quality_marked_enemy_damage_dealt_+%_final" => {
            Some(vec![Modifier::number("Damage", ModType::More, value)])
        }
        // Temporal Chains: debuffs on cursed enemies expire slower.
        "base_temporal_chains_other_buff_time_passed_+%_to_apply" => Some(vec![Modifier::number(
            "BuffExpireFaster",
            ModType::More,
            value,
        )]),
        // Predator's Mark: the enemies of the marked target near it are the
        // character's minions in its Presence. The wolves Pounce summons
        // when the marked target dies come after it, so they are not among
        // them.
        PREDATORS_MARK_PER_ENEMY => Some(vec![
            Modifier::number("DamageTaken", ModType::Inc, value)
                .with_tag(per_minion_in_presence(sibling(PREDATORS_MARK_MAXIMUM))),
        ]),
        // The maximum of the line above.
        PREDATORS_MARK_MAXIMUM => Some(Vec::new()),
        _ => None,
    }
}

/// "for each Minion in your Presence", the total up to `maximum`. The count
/// is `MinionPresenceCount`, set by `CalculationSession::bridge_minion_presence`.
fn per_minion_in_presence(maximum: Option<f64>) -> ModTag {
    ModTag::Multiplier {
        var: "MinionPresenceCount".into(),
        div: 1.0,
        limit: maximum,
        actor: None,
        limit_var: None,
        limit_actor: None,
        invert: false,
        limit_total: true,
    }
}

/// Elemental Exposure a planted banner applies per 1000 of the character's
/// Armour (Refraction III).
pub const ELEMENTAL_EXPOSURE_PER_1000_ARMOUR: &str = "BannerElementalExposurePer1000Armour";

/// Ice Bite's current description grants Damage as Cold, not just Attack
/// Damage, despite the historical suffix in the game stat ID.
const ICE_BITE_GAIN_AS_COLD: &str = "support_ice_bite_buff_grant_%_added_cold_attack_damage";

/// A named buff remains the same buff when granted by different supported skills.
pub(crate) fn player_buff_effect_name(stat: &str) -> Option<&'static str> {
    match stat {
        ICE_BITE_GAIN_AS_COLD => Some("Ice Bite"),
        "gain_x_rage_on_attack_hit"
        | "gain_x_rage_on_melee_hit"
        | "warcry_grant_X_rage_per_5_power" => Some("Rage"),
        _ => None,
    }
}

/// The flat damage a projectile gains by passing through the selected Flame Wall.
///
/// The projectile-buff stat set grants Fire, plus Lightning only through an
/// explicitly infused wall. Neither the wall's own damage nor its damage
/// supports scale this outgoing payload. Resolve the snapshot before merging
/// buffs so equivalent party and local walls have the same modifier identity.
pub(crate) fn flame_wall_projectile_modifier(
    stat: &str,
    value: f64,
    infused: bool,
) -> Option<Modifier> {
    let name = match stat {
        "flame_wall_minimum_added_fire_damage" => "FireDamageMin",
        "flame_wall_maximum_added_fire_damage" => "FireDamageMax",
        "flame_wall_minimum_added_lightning_damage_to_add_to_projectile" if infused => {
            "LightningDamageMin"
        }
        "flame_wall_maximum_added_lightning_damage_to_add_to_projectile" if infused => {
            "LightningDamageMax"
        }
        _ => return None,
    };
    Some(Modifier::number(name, ModType::Base, value).with_flags(ModFlags::PROJECTILE))
}

/// The player modifiers the stat of the buff skill `skill` grants at `value`,
/// when this table defines the stat. `None` leaves the stat to the extracted
/// stat map.
pub fn player_buff_modifiers(stat: &str, value: f64, skill: BuffSkill) -> Option<Vec<Modifier>> {
    player_buff_modifiers_impl(stat, value, skill)
}

fn player_buff_modifiers_impl(stat: &str, value: f64, skill: BuffSkill) -> Option<Vec<Modifier>> {
    match stat {
        // Ice Bite II: "Gain 30% of Damage as Cold Damage for 6 seconds on
        // Freezing an enemy with Supported Skills" (30 / 6000 ms in the game
        // stat set). FrozenEnemyRecently selects that buff snapshot; it does
        // not infer that the supported skill froze or calculate its uptime.
        ICE_BITE_GAIN_AS_COLD => Some(vec![
            Modifier::number("DamageGainAsCold", ModType::Base, value)
                .with_tag(ModTag::condition("FrozenEnemyRecently", false)),
        ]),
        // Loyalty / Romira's Requital: "10% of Damage from Hits is taken from
        // your Companion's Life before you" (unscalable buff payload).
        "companion_takes_%_damage_before_you_from_support"
        | "support_loyalty_parent_damage_takes_%_from_companion_life" => Some(vec![
            Modifier::number("TakenFromCompanionBeforeYou", ModType::Base, value)
                .with_unscalable(true),
        ]),
        // Skills and supports that grant Rage on hit or warcry enable the
        // character's Rage condition.
        "gain_x_rage_on_attack_hit"
        | "gain_x_rage_on_melee_hit"
        | "warcry_grant_X_rage_per_5_power" => Some(vec![Modifier::flag("Condition:CanGainRage")]),
        // War Banner's planted aura grants attack speed to you and nearby
        // allies. The aura pass handles magnitude and recipient forwarding,
        // just as for its attack damage and accuracy grants.
        "base_skill_buff_banner_attack_speed_+%_to_apply" => Some(vec![
            Modifier::number("AttackSpeed", ModType::Inc, value)
                .with_tag(ModTag::condition("BannerPlanted", false)),
        ]),
        // Dread Banner's planted aura grants +N% to all Maximum Elemental
        // Resistances to you and nearby allies (gated on BannerPlanted unless
        // continuously applied by Enduring Legacy).
        "base_skill_buff_additional_maximum_all_elemental_resistances_%_to_apply" => Some(vec![
            Modifier::number("MaximumAllElementalResistances", ModType::Base, value)
                .with_tag(ModTag::condition("BannerPlanted", false)),
        ]),
        // An enabled Cry is a source; only an explicitly active Cry grants
        // its buff. The shared boost state handles Strike/Slam eligibility.
        "ancestral_cry_empowered_attacks_strike_X_additional_enemies" => Some(vec![
            Modifier::number("AncestralCryStrikeTargets", ModType::Base, value)
                .with_tag(ModTag::condition("AncestralCryActive", false)),
        ]),
        "ancestral_cry_non_skill_physical_to_fire_convert_%" => Some(vec![
            Modifier::number("PhysicalDamageConvertToFire", ModType::Base, value)
                .with_tag(ModTag::condition("AncestralCryActive", false))
                .with_tag(ModTag::condition("AncestralBoostSnapshot", false)),
        ]),
        "gem_quality_ancestral_cry_global_fire_damage_granted_+%_final" => Some(vec![
            Modifier::number("FireDamage", ModType::More, value)
                .with_tag(ModTag::condition("AncestralCryActive", false)),
        ]),
        // Refraction III: the banner applies Elemental Exposure to the
        // enemies in its area, this much per 1000 of the character's Armour,
        // while it is planted. The exposure is reduced with the others once
        // the Armour is known (`calc::setup_env::reduce_enemy_exposure`).
        "support_tempered_valour_banner_applies_%_elemental_exposure_per_1000_armour" => {
            Some(vec![
                Modifier::number(ELEMENTAL_EXPOSURE_PER_1000_ARMOUR, ModType::Base, value)
                    .with_tag(ModTag::condition("BannerPlanted", false)),
            ])
        }
        // Enemy states recognised across the build, not player buffs.
        stat if inflicts_withered(stat) || inflicts_incision(stat) => Some(Vec::new()),
        // Read where the buff is made (see `skill_modifiers`).
        REMNANT_EFFECT => Some(Vec::new()),
        // Into the Breach: a Purple Flame of Chayula "grants 7% of Damage as
        // extra Chaos Damage", a buff that stacks up to 10 times. How many
        // the character has is the configured number of Purple Flames
        // collected (`PurpleFlamesCount`). The stat is per Flame; the Flame
        // is a Remnant, so what raises the effect of Remnants raises it.
        "breach_flame_chaos_addition_%" if skill.remnants_affect_allies_instead => Some(Vec::new()),
        "breach_flame_chaos_addition_%" => Some(vec![
            Modifier::number("DamageGainAsChaos", ModType::Base, value).with_tag(
                ModTag::multiplier(PURPLE_FLAMES, 1.0, Some(MAXIMUM_PURPLE_FLAMES)),
            ),
        ]),
        // Pain Offering: "Aura grants Minions {0}% increased damage" and
        // "Aura grants Minions {0}% increased Attack and Cast Speed". The
        // bone spike's aura affects minions, not the character: an aura of
        // the character's that only its allies have (`ExtraAura`).
        "pain_offering_damage_+%" => Some(vec![allies_aura(vec![Modifier::number(
            "Damage",
            ModType::Inc,
            value,
        )])]),
        "pain_offering_attack_and_cast_speed_+%" => Some(vec![allies_aura(vec![
            Modifier::number("AttackSpeed", ModType::Inc, value),
            Modifier::number("CastSpeed", ModType::Inc, value),
        ])]),
        // Bone Offering: "Aura grants Minions {0}% less Damage taken from Hits"
        // (stored as a negative final percent in game data). The bone spike's
        // shield affects minions, not the character (`ExtraAura`).
        "bone_offering_damage_taken_+%_final" => Some(vec![allies_aura(vec![Modifier::number(
            "DamageTakenWhenHit",
            ModType::More,
            value,
        )])]),
        // Holyflame Link: links to a damageable minion, granting flat Attack Fire
        // damage, Attack Fire damage equal to % of the caster's maximum Life, and
        // less Damage taken. Kept under dedicated player-side buff names so the
        // player's own attacks are unaffected and perform_minions resolves the
        // caster's finalized Life onto damageable minions.
        "flame_link_minimum_fire_attack_damage" => Some(vec![Modifier::number(
            "HolyflameLinkFireDamageMin",
            ModType::Base,
            value,
        )]),
        "flame_link_maximum_fire_attack_damage" => Some(vec![Modifier::number(
            "HolyflameLinkFireDamageMax",
            ModType::Base,
            value,
        )]),
        "flame_link_added_fire_attack_damage_from_life_%" => Some(vec![Modifier::number(
            "HolyflameLinkFireFromPlayerLifePercent",
            ModType::Base,
            value,
        )]),
        "flame_link_minions_take_damage_+%_final" => Some(vec![Modifier::number(
            "HolyflameLinkMinionDamageTakenMore",
            ModType::Base,
            value,
        )]),
        // Cast on Critical, from its quality on a character whose gem quality
        // grants the additional effect: "Buff grants {0}% increased Critical
        // Hit chance".
        "cast_on_crit_global_critical_hit_chance_granted_+%" => Some(vec![Modifier::number(
            "CriticalStrikeChance",
            ModType::Inc,
            value,
        )]),
        // Cast on Dodge, from its quality on a character whose gem quality
        // grants the additional effect: "Buff grants +(0-1) metre to Dodge
        // Roll distance" (stored in decimetres, matching
        // `dodge_roll_base_travel_distance`).
        "cast_on_dodge_dodge_roll_distance_granted_+" => Some(vec![Modifier::number(
            pobr_calc::calc::energy::DODGE_ROLL_DISTANCE,
            ModType::Base,
            value / 10.0,
        )]),
        // Archmage: "Non-Channelling Spells cost an additional {0}% of your
        // maximum Mana". The stat is in hundredths of a percent. The cost is
        // added to the spell's own after its supports' cost multipliers,
        // which are multipliers of the gem's cost.
        "archmage_max_mana_permyriad_to_add_to_non_channelled_spell_mana_cost" => {
            let spell = SkillTypes::SPELL;
            let channel = SkillTypes::CHANNEL;
            Some(vec![
                Modifier::number("ManaCostNoMult", ModType::Base, value / 100.0)
                    .with_tag(ModTag::SkillTypes(spell))
                    .with_tag(ModTag::SkillTypesNeg(channel))
                    .with_tag(ModTag::PercentStat {
                        stat: "Mana".into(),
                        percent: Some(1.0),
                    }),
            ])
        }
        // Sorcery Ward (see `sorcery_ward_barrier`).
        SORCERY_WARD_BARRIER => Some(sorcery_ward_barrier(value)),
        // Magma Barrier, "While active, increases your Block Chance
        // passively": "Grants {0}% increased Block chance".
        MAGMA_BARRIER_BLOCK => Some(vec![Modifier::number("BlockChance", ModType::Inc, value)]),
        // Not a buff on the character (see `granted_skill_modifiers`).
        WITCHTOAD_SPAWN_INTERVAL_MS => Some(Vec::new()),
        // Charge Regulation: "{0}% more Armour, Evasion and Energy Shield
        // while you have an Endurance Charge".
        "charge_mastery_armour_evasion_energy_shield_+%_final_with_endurance_charges" => Some(
            ["Armour", "Evasion", "EnergyShield"]
                .into_iter()
                .map(|defence| {
                    Modifier::number(defence, ModType::More, value)
                        .with_tag(while_holding("EnduranceCharge"))
                })
                .collect(),
        ),
        // Fork: "Projectiles that have Forked deal {0}% less Damage"; Pierce: a Damage change for projectiles that
        // have Pierced an enemy (Pierce I and II give a negative number: less damage). The stat holds the signed
        // number. The counts are the configured "# of times Skill has Forked/Pierced", at most what the skill can
        // do (`snapshot_remaining_chains`).
        "support_fork_forked_projectile_damage_+%_final" => Some(vec![
            Modifier::number("Damage", ModType::More, value).with_tag(
                ModTag::MultiplierThreshold {
                    var: "ForkedCount".into(),
                    threshold: 1.0,
                    upper: false,
                },
            ),
        ]),
        "projectile_damage_+%_final_if_pierced_enemy"
        | "support_pierce_projectile_damage_+%_final_if_pierced_enemy" => Some(vec![
            Modifier::number("Damage", ModType::More, value)
                .with_flags(ModFlags::PROJECTILE)
                .with_tag(ModTag::MultiplierThreshold {
                    var: "PiercedCount".into(),
                    threshold: 1.0,
                    upper: false,
                }),
        ]),
        "projectile_damage_+%_if_pierced_enemy" => Some(vec![
            Modifier::number("Damage", ModType::Inc, value)
                .with_flags(ModFlags::PROJECTILE)
                .with_tag(ModTag::MultiplierThreshold {
                    var: "PiercedCount".into(),
                    threshold: 1.0,
                    upper: false,
                }),
        ]),
        // "{0}% more Critical Hit Chance while you have a Power Charge".
        "charge_mastery_crit_chance_+%_final_with_power_charges" => Some(vec![
            Modifier::number("CriticalStrikeChance", ModType::More, value)
                .with_tag(while_holding("PowerCharge")),
        ]),
        "charge_mastery_crit_chance_+%_with_power_charges" => Some(vec![
            Modifier::number("CriticalStrikeChance", ModType::Inc, value)
                .with_tag(while_holding("PowerCharge")),
        ]),
        // "{0}% increased Skill Speed while you have a Frenzy Charge".
        "charge_mastery_skill_speed_+%_with_frenzy_charges" => Some(
            SKILL_SPEED
                .into_iter()
                .map(|speed| {
                    Modifier::number(speed, ModType::Inc, value)
                        .with_tag(while_holding("FrenzyCharge"))
                })
                .collect(),
        ),
        // From quality: "Buff grants {0}% increased damage per Charge", of
        // any kind.
        "charge_regulation_damage_per_charge_granted_+%" => Some(
            ["PowerCharge", "FrenzyCharge", "EnduranceCharge"]
                .into_iter()
                .map(|charge| {
                    Modifier::number("Damage", ModType::Inc, value)
                        .with_tag(ModTag::multiplier(charge, 1.0, None))
                })
                .collect(),
        ),
        // "Consumes one of each Charge every {0} seconds": upkeep, with no
        // effect on what the character has while the buff is up.
        "consume_frenzy_power_and_endurance_charge_every_x_ms" => Some(Vec::new()),
        // Pinnacle of Power: "{0}% more Elemental Damage per Power Charge
        // Consumed" and "Buff causes all Elemental Damage to Contribute to
        // Flammability and Ignite Magnitudes, Shock chance, and Freeze
        // buildup". The skill consumes every Power Charge the character can
        // lose, so the count is the charges above the minimum. The damage is
        // by damage type: Fire, Cold and Lightning, whatever the skill.
        "elemental_power_elemental_damage_+%_final_per_power_charge" => {
            if skill.cannot_consume_charges {
                Some(Vec::new())
            } else {
                Some(
                    std::iter::once(
                        Modifier::number(
                            "ElementalDamage",
                            ModType::More,
                            value * skill.consumed_charge_benefit(),
                        )
                        .with_tag(ModTag::multiplier(
                            "RemovablePowerCharge",
                            1.0,
                            None,
                        )),
                    )
                    .chain(every_element_contributes_to_every_elemental_ailment())
                    .collect(),
                )
            }
        }
        // Charged Staff: "Buff grants {0} to {1} Added Quarterstaff Attack
        // Lightning damage per Power Charge Consumed, up to your maximum
        // Power Charges".
        "charged_staff_attack_minimum_added_lightning_damage_per_stack" => {
            if skill.cannot_consume_charges {
                Some(Vec::new())
            } else {
                Some(vec![charged_staff_added_lightning(
                    "LightningDamageMin",
                    value,
                    skill,
                )])
            }
        }
        "charged_staff_attack_maximum_added_lightning_damage_per_stack" => {
            if skill.cannot_consume_charges {
                Some(Vec::new())
            } else {
                Some(vec![charged_staff_added_lightning(
                    "LightningDamageMax",
                    value,
                    skill,
                )])
            }
        }
        // "Buff duration is {0} seconds per Power Charge Consumed": how long
        // the buff lasts, with no effect on what it grants while it is up.
        "charged_staff_buff_duration_per_stack_ms" => Some(Vec::new()),
        // Barrage: "Empowered Attacks Repeat {0:+d} times, and a further
        // {1:+d} times per Frenzy Charge consumed" (this is {1}). The skill
        // consumes every Frenzy Charge the character can lose, so the count is
        // the charges above the minimum; a consumed charge whose benefit is
        // doubled adds twice the repeats.
        "empower_barrage_number_of_barrage_repeats_per_frenzy_charge" => {
            if skill.cannot_consume_charges {
                Some(Vec::new())
            } else {
                Some(vec![
                    Modifier::number(
                        "BarrageRepeats",
                        ModType::Base,
                        value * skill.consumed_charge_benefit(),
                    )
                    .with_tag(ModTag::multiplier(
                        "RemovableFrenzyCharge",
                        1.0,
                        None,
                    )),
                ])
            }
        }
        _ => None,
    }
}

/// One end of the Lightning damage Charged Staff adds to Quarterstaff
/// attacks, `value` per Power Charge consumed: `LightningDamageMin` or
/// `LightningDamageMax`, shaped as the line "Adds # to # Lightning Damage to
/// Quarterstaff Attacks" parses. The skill consumes every Power Charge the
/// character can lose, so the count is the charges above the minimum. The
/// text caps it at the maximum Power Charges, so a charge that only counts
/// as consumed ("Quarterstaff Skills that consume Power Charges count as
/// consuming an additional Power Charge") adds nothing at the maximum;
/// below it, that charge is not modelled.
fn charged_staff_added_lightning(name: &str, value: f64, skill: BuffSkill) -> Modifier {
    let per_charge = value * skill.consumed_charge_benefit();
    Modifier::number(name, ModType::Base, per_charge)
        .with_flags(ModFlags::STAFF)
        .with_tag(ModTag::DamageType(DamageType::Lightning))
        .with_tag(ModTag::condition("UsingQuarterstaff", false))
        .with_tag(ModTag::multiplier("RemovablePowerCharge", 1.0, None))
}

/// The stat behind Magma Barrier's "Grants {0}% increased Block chance" (25,
/// plus 0.25 per quality).
const MAGMA_BARRIER_BLOCK: &str = "skill_igneous_shield_grants_block_chance_+%";

/// The stat behind Sorcery Ward's "Barrier can take Elemental Damage equal to
/// {0}% of your Armour and Evasion Rating".
const SORCERY_WARD_BARRIER: &str = "aegis_unique_shield_max_value_from_%_armour_evasion";

/// The condition "Grants Skill: Sorcery Ward" sets (`Condition:SorceryWard`,
/// bridged by `CalculationSession::bridge_player_conditions`). Sorcery Ward is
/// an Ascendancy skill: the character has it only while something grants it
/// (the Witchhunter's Obsessive Rituals), so a skill group that lists the gem
/// without the grant gives no Barrier.
pub const SORCERY_WARD: &str = "SorceryWard";

/// The condition "Sorcery Ward's Barrier can also take Physical and Chaos
/// Damage from Hits" sets (`Condition:CeremonialAblution`, bridged by
/// `CalculationSession::bridge_player_conditions`).
pub const CEREMONIAL_ABLUTION: &str = "CeremonialAblution";

/// The skill stat supplies the percentage of total Armour and Evasion,
/// including quality. Ceremonial Ablution lets the same Barrier also take
/// Physical and Chaos Damage from Hits. Pool setup applies the versioned cap
/// before comparing the Barrier with other Aegis sources.
fn sorcery_ward_barrier(percent: f64) -> Vec<Modifier> {
    let of_armour_and_evasion = || ModTag::PercentStat {
        stat: "Armour|Evasion".into(),
        percent: Some(1.0),
    };
    vec![
        Modifier::number(SORCERY_WARD_ELEMENTAL_AEGIS, ModType::Base, percent)
            .with_tag(ModTag::condition(SORCERY_WARD, false))
            .with_tag(ModTag::condition(CEREMONIAL_ABLUTION, true))
            .with_tag(of_armour_and_evasion()),
        Modifier::number(SORCERY_WARD_AEGIS, ModType::Base, percent)
            .with_tag(ModTag::condition(SORCERY_WARD, false))
            .with_tag(ModTag::condition(CEREMONIAL_ABLUTION, false))
            .with_tag(of_armour_and_evasion()),
    ]
}

/// What "Skill Speed" is: the speed of attacks and casts, of Warcries and of
/// placing Totems.
pub(crate) const SKILL_SPEED: [&str; 3] = ["SkillSpeed", "WarcrySpeed", "TotemPlacementSpeed"];

/// "while you have a `charge`": at least one charge of that kind
/// (`PowerCharge`, `FrenzyCharge` or `EnduranceCharge`).
fn while_holding(charge: &str) -> ModTag {
    ModTag::MultiplierThreshold {
        var: charge.into(),
        threshold: 1.0,
        upper: false,
    }
}

/// The flags that let each element contribute to the ailments of the other
/// two, e.g. `ColdCanIgnite`.
fn every_element_contributes_to_every_elemental_ailment() -> impl Iterator<Item = Modifier> {
    ELEMENTAL_AILMENTS.iter().flat_map(|(_, ailment)| {
        ELEMENTAL_AILMENTS
            .iter()
            .filter(move |(_, own)| own != ailment)
            .map(move |(element, _)| Modifier::flag(format!("{element}Can{ailment}").as_str()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CalcConfig, ModDb};

    const PER_POWER_CHARGE: &str = "elemental_power_elemental_damage_+%_final_per_power_charge";

    /// The more Elemental Damage Pinnacle of Power grants `skill` after
    /// consuming four Power Charges.
    fn more_elemental_damage(skill: BuffSkill) -> ModDb {
        let mut db = ModDb::new();
        db.add_list(player_buff_modifiers(PER_POWER_CHARGE, 15.0, skill).expect("a rule"));
        db
    }

    fn four_consumed() -> CalcConfig {
        CalcConfig::new().with_multiplier("RemovablePowerCharge", 4.0)
    }

    /// A meta gem's triggered skills cost nothing, while the meta gem still
    /// reserves its Spirit.
    #[test]
    fn a_skill_with_no_cost_waives_its_cost_not_a_reservation() {
        let mods = skill_modifiers("no_cost", 1.0).expect("defined");
        assert_eq!(mods.len(), 1);
        assert_eq!(mods[0].name.as_str(), "Cost");
        assert_eq!(mods[0].mod_type, ModType::More);
        assert_eq!(mods[0].value.as_number(), Some(-100.0));
    }

    #[test]
    fn native_skill_base_stats_map_to_existing_readers() {
        for (stat, value, name, expected) in [
            ("spell_minimum_base_fire_damage", 8.0, "FireDamageMin", 8.0),
            (
                "spell_maximum_base_fire_damage",
                12.0,
                "FireDamageMax",
                12.0,
            ),
            ("spell_minimum_base_cold_damage", 5.0, "ColdDamageMin", 5.0),
            ("spell_maximum_base_cold_damage", 8.0, "ColdDamageMax", 8.0),
            (
                "spell_minimum_base_lightning_damage",
                7.0,
                "LightningDamageMin",
                7.0,
            ),
            (
                "spell_maximum_base_lightning_damage",
                21.0,
                "LightningDamageMax",
                21.0,
            ),
            ("base_number_of_projectiles", 6.0, "ProjectileCount", 6.0),
            (
                "base_skill_effect_duration",
                1500.0,
                "SkillDurationBase",
                1.5,
            ),
        ] {
            let modifiers = skill_modifiers(stat, value).expect("native skill stat");
            assert_eq!(modifiers.len(), 1, "{stat}");
            let modifier = &modifiers[0];
            assert_eq!(modifier.mod_type, ModType::Base, "{stat}");
            assert_eq!(modifier.name.as_str(), name, "{stat}");
            assert_eq!(modifier.value.as_number(), Some(expected), "{stat}");
            assert!(modifier.flags.is_empty(), "{stat}");
            assert!(modifier.tags.is_empty(), "{stat}");
        }
    }

    // Fixed client0.5.5.5 INTERNATIONAL: Stats1464..1467 pair the Fire/Cold
    // minimum/maximum IDs with GESSPL BaseResolvedValues (Fireball33289,
    // Frostbolt33409). Generic stat_descriptions.csd records2612/2614 use no
    // numeric transform. The facts manifest is56e71e00a72c8079d100b64861fc0302
    // 06b12aaeb5ad655ccb4ab4e6726332d0; source/actor admission stays separate.
    #[test]
    fn native_elemental_spell_pairs_use_shared_hit_readers_without_scope_leakage() {
        use crate::rules::stat_map_engine::StatMapCatalog;
        use crate::skill_env::{StatMapCtx, mapped_stat_modifiers};
        use pobr_calc::calc::damage::calculate_components;

        for (element, damage_type, effect, minimum, maximum) in [
            ("fire", DamageType::Fire, "FireballPlayer", 8.0, 12.0),
            ("cold", DamageType::Cold, "FrostboltPlayer", 5.0, 8.0),
            ("fire", DamageType::Fire, "FireballPlayer", 0.0, 37.0),
            ("cold", DamageType::Cold, "FrostboltPlayer", 2.0, 29.0),
        ] {
            let stats = [
                SkillDamageStat {
                    stat: format!("spell_minimum_base_{element}_damage"),
                    value: minimum,
                },
                SkillDamageStat {
                    stat: format!("spell_maximum_base_{element}_damage"),
                    value: maximum,
                },
            ];
            let global: serde_json::Map<_, _> = stats
                .iter()
                .map(|stat| {
                    (
                        stat.stat.clone(),
                        serde_json::json!({"_unextractable":true}),
                    )
                })
                .collect();
            let catalog = StatMapCatalog::new(
                serde_json::from_value(serde_json::json!({"global":global})).unwrap(),
            );
            let mapped = |catalog| {
                mapped_stat_modifiers(
                    &mut StatMapCtx::data(catalog),
                    &stats,
                    SourceKind::SkillGem,
                    "native.skill",
                    effect,
                    None,
                )
            };
            let modifiers = mapped(None);
            assert_eq!(mapped(Some(&catalog)), modifiers);
            assert_eq!(modifiers.len(), if minimum == 0.0 { 1 } else { 2 });
            for modifier in &modifiers {
                let origin = modifier.origin.as_ref().unwrap();
                assert_eq!(origin.source_id.kind, SourceKind::SkillGem);
                assert!(origin.source_id.id.starts_with("native.skill.spell_"));
                assert!(modifier.flags.is_empty());
                assert!(modifier.tags.is_empty());
            }
            let mut db = ModDb::new();
            db.add_list(modifiers);
            let cfg = CalcConfig::spell()
                .with_flags(ModFlags::SPELL | ModFlags::HIT | ModFlags::PROJECTILE);
            let components = calculate_components(&db, &cfg, 0.0, 0.0);
            let selected = components
                .iter()
                .find(|c| c.damage_type == damage_type)
                .unwrap();
            assert_eq!((selected.min, selected.max), (minimum, maximum));
            assert!(
                components
                    .iter()
                    .filter(|c| c.damage_type != damage_type)
                    .all(|c| c.min == 0.0 && c.max == 0.0)
            );
            for stat in &stats {
                assert!(
                    player_buff_modifiers(&stat.stat, stat.value, BuffSkill::default()).is_none()
                );
                assert!(granted_skill_modifiers(&stat.stat, stat.value, &[]).is_empty());
                assert!(curse_modifiers(&stat.stat, stat.value, &[]).is_none());
            }
        }
    }

    // Fixed client 0.5.5.5 INTERNATIONAL, GE 36 / GESS 38 / GESSPL 1467:
    // Stats 1468/1469 use BaseResolvedValues [1, 10]; AdditionalStats 18042
    // contains 4 total projectiles; ConstantStats 347 contains 2000 ms.
    // BC archive manifest SHA-256:
    // 56e71e00a72c8079d100b64861fc030206b12aaeb5ad655ccb4ab4e6726332d0.
    // Damage/projectile CSD has no numeric transform. Spark's local duration
    // CSD uses milliseconds_to_seconds_2dp_if_required; raw file SHA-256:
    // 759eff823281d8ebf935a300bb8bb12f8a84c2ced9a44380e25c73408510e240.
    // These are pre-resolved stat inputs, not a native runtime data pack or
    // actor/default-constant certification. No archive or vendor is read here.
    #[test]
    fn native_skill_stats_feed_noncritical_components_without_a_catalog() {
        use crate::skill_env::{StatMapCtx, StatMapMode, mapped_stat_modifiers};
        use pobr_calc::calc::damage::{calculate_components, sum_avg};
        use pobr_calc::calc::skill_mechanics::calc_projectile_count;

        for (minimum, maximum, projectiles, duration_ms) in
            [(1.0, 10.0, 4.0, 2000.0), (7.0, 21.0, 6.0, 1500.0)]
        {
            let stats = [
                ("spell_minimum_base_lightning_damage", minimum),
                ("spell_maximum_base_lightning_damage", maximum),
                ("base_number_of_projectiles", projectiles),
                ("base_skill_effect_duration", duration_ms),
            ]
            .map(|(stat, value)| SkillDamageStat {
                stat: stat.into(),
                value,
            });
            let mut records = Vec::new();
            let modifiers = mapped_stat_modifiers(
                &mut StatMapCtx {
                    poe_1_0_enemy_rules: false,
                    consumed_charge_benefit_double_chance: 0.0,
                    catalog: None,
                    mode: StatMapMode::Compare,
                    records: Some(&mut records),
                },
                &stats,
                SourceKind::SkillGem,
                "skill",
                "SparkPlayer",
                None,
            );
            assert_eq!(modifiers.len(), 4);
            assert_eq!(records.len(), 4);
            assert!(
                records
                    .iter()
                    .all(|record| record.classification == "mapped")
            );
            for (modifier, stat) in modifiers.iter().zip(&stats) {
                let origin = modifier.origin.as_ref().expect("mapped skill source");
                assert_eq!(origin.source_id.kind, SourceKind::SkillGem);
                assert_eq!(origin.source_id.id, format!("skill.{}", stat.stat));
                assert_eq!(
                    origin.raw_text,
                    Some(format!("skill {} ({})", stat.stat, stat.value))
                );
            }

            let mut db = ModDb::new();
            db.add_list(modifiers);
            let cfg = CalcConfig::spell()
                .with_flags(ModFlags::SPELL | ModFlags::HIT | ModFlags::PROJECTILE);
            // Evaluate only the existing noncritical component reader: no
            // crit blend, pools, action rate, mitigation or full calculation.
            let components = calculate_components(&db, &cfg, 0.0, 0.0);
            let lightning = components
                .iter()
                .find(|component| component.damage_type == DamageType::Lightning)
                .expect("lightning component");
            assert_eq!((lightning.min, lightning.max), (minimum, maximum));
            assert_eq!(sum_avg(&components), (minimum + maximum) / 2.0);
            let count = calc_projectile_count(&db, &cfg);
            assert_eq!(count.projectile_count, projectiles);
            assert_eq!(count.additional_count, projectiles - 1.0);
            // Read the exact base seconds before any server-tick rounding.
            assert_eq!(
                db.sum(ModType::Base, &cfg, &[ModName::from("SkillDurationBase")]),
                duration_ms / 1000.0
            );
            assert!(!pobr_calc::calc::periodic::is_periodic(&db, &cfg));
        }
    }

    #[test]
    fn native_skill_duration_keeps_periodic_rule_priority_without_duplication() {
        use crate::skill_env::{StatMapCtx, mapped_stat_modifiers};
        use pobr_calc::calc::periodic;

        let modifiers = mapped_stat_modifiers(
            &mut StatMapCtx::data(None),
            &[SkillDamageStat {
                stat: "base_skill_effect_duration".into(),
                value: 3000.0,
            }],
            SourceKind::SkillGem,
            "skill",
            "FirestormPlayer",
            None,
        );
        assert_eq!(modifiers.len(), 2);
        let mut db = ModDb::new();
        db.add_list(modifiers);
        let cfg = CalcConfig::spell();
        assert_eq!(
            db.sum(ModType::Base, &cfg, &[ModName::from(periodic::DURATION)]),
            3000.0
        );
        assert_eq!(
            db.sum(ModType::Base, &cfg, &[ModName::from("SkillDurationBase")]),
            3.0
        );
        let skill = BuffSkill::default();
        assert!(player_buff_modifiers("base_skill_effect_duration", 3000.0, skill).is_none());
        assert!(granted_skill_modifiers("base_skill_effect_duration", 3000.0, &[]).is_empty());
        assert!(curse_modifiers("base_skill_effect_duration", 3000.0, &[]).is_none());
    }

    #[test]
    fn native_skill_stats_take_priority_over_catalog_entries() {
        use crate::rules::stat_map_engine::StatMapCatalog;
        use crate::skill_env::{StatMapCtx, mapped_stat_modifiers};

        let stats = [
            ("spell_minimum_base_lightning_damage", 1.0),
            ("spell_maximum_base_lightning_damage", 10.0),
            ("base_number_of_projectiles", 4.0),
            ("base_skill_effect_duration", 2000.0),
        ]
        .map(|(stat, value)| SkillDamageStat {
            stat: stat.into(),
            value,
        });
        // Synthetic rejected entries must not suppress the owned definitions.
        let global: serde_json::Map<_, _> = stats
            .iter()
            .map(|stat| {
                (
                    stat.stat.clone(),
                    serde_json::json!({"_unextractable": true}),
                )
            })
            .collect();
        let catalog = StatMapCatalog::new(
            serde_json::from_value(serde_json::json!({"global": global}))
                .expect("synthetic catalog"),
        );
        let mapped = |catalog| {
            mapped_stat_modifiers(
                &mut StatMapCtx::data(catalog),
                &stats,
                SourceKind::SkillGem,
                "skill",
                "SparkPlayer",
                None,
            )
        };
        assert_eq!(mapped(Some(&catalog)), mapped(None));
    }

    #[test]
    fn ice_bite_is_a_native_conditional_player_buff_for_attacks_and_spells() {
        use crate::rules::stat_map_engine::StatMapCatalog;
        use crate::skill_env::{EffectStats, StatMapCtx, StatMapMode, player_buff_stat_modifiers};

        let stat = "support_ice_bite_buff_grant_%_added_cold_attack_damage";
        let duration = "support_ice_bite_base_buff_duration";
        let stats = EffectStats {
            base: [(stat, 30.0), (duration, 6000.0)]
                .map(|(stat, value)| SkillDamageStat {
                    stat: stat.into(),
                    value,
                })
                .into(),
            quality: Vec::new(),
        };
        // Owned semantics must work without the translated catalog and take
        // priority over a rejected entry. Duration remains diagnostic: this
        // snapshot does not calculate a freezing rate or six-second uptime.
        let catalog = StatMapCatalog::new(
            serde_json::from_value(serde_json::json!({
                "global": {
                    (stat): {"_unextractable": true},
                    (duration): {"_unextractable": true}
                }
            }))
            .expect("synthetic catalog"),
        );
        let mut records = Vec::new();
        let mapped = player_buff_stat_modifiers(
            &mut StatMapCtx {
                poe_1_0_enemy_rules: false,
                consumed_charge_benefit_double_chance: 0.0,
                catalog: Some(&catalog),
                mode: StatMapMode::Compare,
                records: Some(&mut records),
            },
            &stats,
            "SupportIceBitePlayerTwo",
            None,
            BuffSkill::default(),
        );
        assert_eq!(
            mapped,
            player_buff_stat_modifiers(
                &mut StatMapCtx::data(None),
                &stats,
                "SupportIceBitePlayerTwo",
                None,
                BuffSkill::default(),
            )
        );
        assert_eq!(mapped.len(), 1);
        assert!(
            mapped[0].flags.is_empty(),
            "the historical stat ID is not attack scope"
        );
        assert!(mapped[0].keyword_flags.is_empty());
        let origin = mapped[0].origin.as_ref().expect("buff stat provenance");
        assert_eq!(
            origin.source_id.id,
            format!("buff.SupportIceBitePlayerTwo.{stat}")
        );
        assert_eq!(records.len(), 2);
        assert_eq!(records[0].stat, stat);
        assert_eq!(records[0].classification, "mapped");
        assert_eq!(records[1].stat, duration);
        assert_eq!(records[1].classification, "unsupported");
        assert!(
            skill_modifiers(stat, 30.0)
                .expect("buff-only rule")
                .is_empty(),
            "do not also apply the support's buff as skill-local damage"
        );

        let mut db = ModDb::new();
        db.add_list(mapped);
        for cfg in [CalcConfig::spell(), CalcConfig::attack()] {
            let names = [ModName::from("DamageGainAsCold")];
            assert_eq!(db.sum(ModType::Base, &cfg, &names), 0.0);
            assert_eq!(
                db.sum(
                    ModType::Base,
                    &cfg.with_condition("FrozenEnemyRecently", true),
                    &names,
                ),
                30.0
            );
        }
    }

    #[test]
    fn native_poison_prohibition_overrides_guaranteed_application() {
        use pobr_calc::calc::ailment::{AilmentSource, poison_traced};

        let source = AilmentSource {
            hit_avg: 100.0,
            crit_avg: 100.0,
            crit_chance: 0.0,
        };
        for stat in ["cannot_poison", "virtual_cannot_poison"] {
            for prohibited in [0.0, 1.0] {
                let mut player = ModDb::new();
                player.add_mod(Modifier::number("PoisonChance", ModType::Override, 100.0));
                player.add_list(skill_modifiers(stat, prohibited).unwrap());
                let (poison, _) = poison_traced(
                    &source,
                    &player,
                    &ModDb::new(),
                    &CalcConfig::attack(),
                    &mut pobr_calc::TraceGraph::default(),
                );
                assert_eq!(poison.magnitude_dps > 0.0, prohibited == 0.0, "{stat}");
            }
        }
    }

    #[test]
    fn native_skill_context_constraints_remain_diagnostic() {
        use crate::skill_env::{StatMapCtx, StatMapMode, mapped_stat_modifiers};

        // GESS 38's movement mappings retain their existing dedicated fields;
        // the remaining constraints stay unknown, not globally effectless.
        let stats = [
            ("spark_pathing_width_bounds", 20.0),
            ("damage_hit_effect_index", 1009.0),
            ("movement_speed_+%_final_while_performing_action", -70.0),
            (
                "movement_speed_acceleration_+%_per_second_while_performing_action",
                160.0,
            ),
            (
                "movement_speed_while_performing_action_locked_duration_%",
                50.0,
            ),
            ("spark_min_time_between_target_clearing_ms", 660.0),
            ("projectiles_should_collide_with_flying_monsters", 1.0),
            ("projectile_uses_contact_position", 1.0),
            ("projectile_uses_contact_direction", 1.0),
            (
                "check_for_targets_between_initiator_and_projectile_source",
                1.0,
            ),
            ("can_perform_skill_while_moving", 1.0),
        ]
        .map(|(stat, value)| SkillDamageStat {
            stat: stat.into(),
            value,
        });
        let mut records = Vec::new();
        let modifiers = mapped_stat_modifiers(
            &mut StatMapCtx {
                poe_1_0_enemy_rules: false,
                consumed_charge_benefit_double_chance: 0.0,
                catalog: None,
                mode: StatMapMode::Compare,
                records: Some(&mut records),
            },
            &stats,
            SourceKind::SkillGem,
            "skill",
            "SparkPlayer",
            None,
        );
        assert_eq!(modifiers.len(), 2);
        assert_eq!(modifiers[0].name.as_str(), "SkillMovementSpeed");
        assert_eq!(modifiers[0].mod_type, ModType::More);
        assert_eq!(modifiers[0].value.as_number(), Some(-70.0));
        assert_eq!(modifiers[1].name.as_str(), "UsableWhileMoving");
        assert_eq!(modifiers[1].mod_type, ModType::Flag);
        assert_eq!(records.len(), stats.len());
        for (record, stat) in records.iter().zip(&stats) {
            assert_eq!(record.stat, stat.stat);
            let classification = match stat.stat.as_str() {
                "movement_speed_+%_final_while_performing_action"
                | "can_perform_skill_while_moving" => "mapped",
                _ => "unknown",
            };
            assert_eq!(record.classification, classification, "{}", stat.stat);
        }
    }

    /// Effect-view stats: Armour Break Player III's 15% of Physical damage
    /// as Armour Break, Maim / Blind chances that only attacks carry, a
    /// curse's 1000 ms activation delay, and Lingering Illusion's 156%
    /// additional Remnant chance.
    #[test]
    fn effect_view_stats_map_to_their_readers() {
        let one = |stat: &str, value: f64| {
            let mods = skill_modifiers(stat, value).expect("defined");
            assert_eq!(mods.len(), 1, "{stat}");
            mods.into_iter().next().unwrap()
        };
        let physical = one("armour_break_physical_damage_%_dealt_as_armour_break", 15.0);
        assert_eq!(physical.name.as_str(), "PhysicalDamageAsArmourBreak");
        assert_eq!(physical.value.as_number(), Some(15.0));
        assert_eq!(
            one("curse_delay_duration_ms", 1000.0).value.as_number(),
            Some(1.0)
        );
        assert_eq!(
            one("chance_%_to_create_additional_remnant", 156.0)
                .name
                .as_str(),
            "AdditionalRemnantChance"
        );
        let mut db = ModDb::new();
        db.add_list(vec![
            one("maim_on_hit_%", 25.0),
            one("attacks_chance_to_blind_on_hit_%", 10.0),
        ]);
        let attack = CalcConfig::new().with_flags(ModFlags::ATTACK);
        let spell = CalcConfig::new().with_flags(ModFlags::SPELL);
        assert_eq!(db.sum(ModType::Base, &attack, &["MaimChance".into()]), 25.0);
        assert_eq!(db.sum(ModType::Base, &spell, &["MaimChance".into()]), 0.0);
        assert_eq!(
            db.sum(ModType::Base, &attack, &["BlindChance".into()]),
            10.0
        );
        assert_eq!(db.sum(ModType::Base, &spell, &["BlindChance".into()]), 0.0);
    }

    #[test]
    fn spells_have_culling_strike_only_grants_culling_to_spells() {
        let mut db = ModDb::new();
        db.add_list(skill_modifiers("spells_have_culling_strike", 1.0).expect("defined"));
        assert!(db.flag(&CalcConfig::new().with_flags(ModFlags::SPELL), "CanCull"));
        assert!(!db.flag(&CalcConfig::new().with_flags(ModFlags::ATTACK), "CanCull"));
    }

    /// The damage type is in the stat id, or, for Fiery Death's
    /// `corpse_explosion_monster_life_%`, in its text: "base Fire Damage".
    #[test]
    fn a_corpse_explosion_deals_the_type_its_stat_names() {
        let cases = [
            (
                "corpse_explosion_monster_life_permillage_physical",
                60.0,
                DamageType::Physical,
                0.06,
            ),
            (
                "corpse_explosion_monster_life_permillage_chaos",
                100.0,
                DamageType::Chaos,
                0.1,
            ),
            (
                "corpse_explosion_monster_life_%",
                8.0,
                DamageType::Fire,
                0.08,
            ),
            (
                "corpse_explosion_monster_life_%_lightning",
                5.0,
                DamageType::Lightning,
                0.05,
            ),
        ];
        for (stat, value, damage_type, share) in cases {
            assert_eq!(
                corpse_explosion_damage(stat, value),
                Some((damage_type, share)),
                "{stat}"
            );
        }
        assert_eq!(
            corpse_explosion_damage("corpse_explosion_monster_life_%_x", 5.0),
            None
        );
        // Decompose poisons with what it deals.
        let mut db = ModDb::new();
        db.add_list(
            skill_modifiers("corpse_explosion_monster_life_permillage_chaos", 100.0)
                .expect("a rule"),
        );
        assert_eq!(
            db.sum(
                ModType::Base,
                &CalcConfig::new(),
                &[ModName::from("PoisonChance")]
            ),
            100.0
        );
    }

    #[test]
    fn pinnacle_of_power_is_more_elemental_damage_per_consumed_power_charge() {
        let db = more_elemental_damage(BuffSkill::default());
        let elemental = [ModName::from("ElementalDamage")];
        assert!((db.more(&four_consumed(), &elemental) - 1.6).abs() < 1e-12);
        // No charge to consume, no damage. The buff is by damage type, so
        // nothing lands on damage in general.
        assert_eq!(db.more(&CalcConfig::new(), &elemental), 1.0);
        assert_eq!(db.more(&four_consumed(), &[ModName::from("Damage")]), 1.0);
    }

    /// Charge Regulation grants each of its three effects only while the
    /// character holds a charge of the matching kind.
    #[test]
    fn charge_regulation_needs_a_charge_of_the_matching_kind() {
        let buff = |stat: &str, value: f64| {
            let mut db = ModDb::new();
            db.add_list(player_buff_modifiers(stat, value, BuffSkill::default()).expect("a rule"));
            db
        };
        let holding = |charge: &str| CalcConfig::new().with_multiplier(charge, 1.0);
        let none = CalcConfig::new();

        let defences = buff(
            "charge_mastery_armour_evasion_energy_shield_+%_final_with_endurance_charges",
            19.0,
        );
        for name in ["Armour", "Evasion", "EnergyShield"] {
            let names = [ModName::from(name)];
            assert!((defences.more(&holding("EnduranceCharge"), &names) - 1.19).abs() < 1e-12);
            assert_eq!(
                defences.more(&holding("PowerCharge"), &names),
                1.0,
                "{name}"
            );
            assert_eq!(defences.more(&none, &names), 1.0, "{name}");
        }

        let crit = buff(
            "charge_mastery_crit_chance_+%_final_with_power_charges",
            25.0,
        );
        let names = [ModName::from("CriticalStrikeChance")];
        assert!((crit.more(&holding("PowerCharge"), &names) - 1.25).abs() < 1e-12);
        assert_eq!(crit.more(&holding("FrenzyCharge"), &names), 1.0);

        let speed = buff("charge_mastery_skill_speed_+%_with_frenzy_charges", 25.0);
        for name in SKILL_SPEED {
            let names = [ModName::from(name)];
            assert_eq!(
                speed.sum(ModType::Inc, &holding("FrenzyCharge"), &names),
                25.0
            );
            assert_eq!(speed.sum(ModType::Inc, &none, &names), 0.0, "{name}");
        }
    }

    /// Its quality counts every charge the character holds, of any kind.
    #[test]
    fn charge_regulation_quality_is_damage_per_charge_of_any_kind() {
        let mut db = ModDb::new();
        db.add_list(
            player_buff_modifiers(
                "charge_regulation_damage_per_charge_granted_+%",
                2.0,
                BuffSkill::default(),
            )
            .expect("a rule"),
        );
        let cfg = CalcConfig::new()
            .with_multiplier("PowerCharge", 3.0)
            .with_multiplier("EnduranceCharge", 4.0);
        assert_eq!(db.sum(ModType::Inc, &cfg, &[ModName::from("Damage")]), 14.0);
    }

    /// Heightened Charges: a 20% chance to double the benefit is, on
    /// average, 20% more of it. Past 100% there is nothing left to double.
    #[test]
    fn a_chance_to_double_the_benefit_of_consumed_charges_raises_it_on_average() {
        let more = |chance: f64| {
            more_elemental_damage(BuffSkill {
                consumed_charge_benefit_double_chance: chance,
                ..Default::default()
            })
            .more(&four_consumed(), &[ModName::from("ElementalDamage")])
        };
        assert!((more(20.0) - 1.72).abs() < 1e-12);
        assert!((more(100.0) - 2.2).abs() < 1e-12);
        assert!((more(250.0) - 2.2).abs() < 1e-12);
    }

    /// Charged Staff at level 23, 2 to 30 per stack, after consuming six
    /// Power Charges: 12 to 180 Lightning damage for Quarterstaff attacks.
    #[test]
    fn charged_staff_adds_lightning_to_quarterstaff_attacks_per_consumed_power_charge() {
        let mut db = ModDb::new();
        for (stat, value) in [
            (
                "charged_staff_attack_minimum_added_lightning_damage_per_stack",
                2.0,
            ),
            (
                "charged_staff_attack_maximum_added_lightning_damage_per_stack",
                30.0,
            ),
        ] {
            db.add_list(player_buff_modifiers(stat, value, BuffSkill::default()).expect("a rule"));
        }
        let added = |cfg: &CalcConfig| {
            (
                db.sum(ModType::Base, cfg, &[ModName::from("LightningDamageMin")]),
                db.sum(ModType::Base, cfg, &[ModName::from("LightningDamageMax")]),
            )
        };
        let quarterstaff_attack = |consumed: f64| {
            CalcConfig::new()
                .with_flags(ModFlags::ATTACK | ModFlags::HIT | ModFlags::STAFF)
                .with_damage_type(DamageType::Lightning)
                .with_condition("UsingQuarterstaff", true)
                .with_multiplier("RemovablePowerCharge", consumed)
        };
        assert_eq!(added(&quarterstaff_attack(6.0)), (12.0, 180.0));
        // No charge consumed, nothing added.
        assert_eq!(added(&quarterstaff_attack(0.0)), (0.0, 0.0));
        // Only Quarterstaff attacks gain it.
        let other_weapon = quarterstaff_attack(6.0).with_condition("UsingQuarterstaff", false);
        assert_eq!(added(&other_weapon), (0.0, 0.0));
        // The buff's duration grants nothing while the buff is up.
        let duration = player_buff_modifiers(
            "charged_staff_buff_duration_per_stack_ms",
            6000.0,
            BuffSkill::default(),
        );
        assert_eq!(duration, Some(Vec::new()));
    }

    #[test]
    fn pinnacle_of_power_lets_each_element_contribute_to_the_other_ailments() {
        let mods =
            player_buff_modifiers(PER_POWER_CHARGE, 15.0, BuffSkill::default()).expect("a rule");
        let mut flags: Vec<&str> = mods
            .iter()
            .filter(|modifier| modifier.mod_type == ModType::Flag)
            .map(|modifier| modifier.name.as_str())
            .collect();
        flags.sort_unstable();
        assert_eq!(
            flags,
            [
                "ColdCanIgnite",
                "ColdCanShock",
                "FireCanFreeze",
                "FireCanShock",
                "LightningCanFreeze",
                "LightningCanIgnite",
            ]
        );
    }

    #[test]
    fn a_stat_without_a_rule_is_left_to_the_stat_map() {
        let skill = BuffSkill::default();
        let stat = "pobr_unknown_skill_stat";
        assert!(player_buff_modifiers(stat, 5000.0, skill).is_none());
        assert!(skill_modifiers(stat, 5000.0).is_none());
        assert!(granted_skill_modifiers(stat, 5000.0, &[]).is_empty());
        assert!(curse_modifiers(stat, 5000.0, &[]).is_none());
    }

    #[test]
    fn enfeeble_uses_the_unique_value_only_when_its_skill_has_one() {
        let common = "base_skill_buff_damage_+%_final_to_apply";
        let unique = "base_skill_buff_damage_+%_final_vs_unique_to_apply";
        let factor = |stats: &[SkillDamageStat], is_unique| {
            let mut db = ModDb::new();
            for ds in stats {
                db.add_list(minion_curse_modifiers(&ds.stat, ds.value, stats).unwrap());
            }
            db.more(
                &CalcConfig::new().with_condition("Unique", is_unique),
                &[ModName::from("Damage")],
            )
        };
        let player = [stat(common, -40.0), stat(unique, -15.0)];
        assert_eq!(factor(&player, false), 0.6);
        assert_eq!(factor(&player, true), 0.85);
        let monster = [stat(common, -60.0)];
        assert_eq!(factor(&monster, false), 0.4);
        assert_eq!(factor(&monster, true), 0.4);
    }

    /// Predator's Mark at 20 quality: 4% increased damage taken for each of
    /// the character's minions in its Presence, up to 60%.
    #[test]
    fn predators_mark_counts_the_minions_in_presence_up_to_its_maximum() {
        let stats = [
            stat(PREDATORS_MARK_PER_ENEMY, 4.0),
            stat(PREDATORS_MARK_MAXIMUM, 60.0),
        ];
        let mut db = ModDb::new();
        for ds in &stats {
            db.add_list(curse_modifiers(&ds.stat, ds.value, &stats).expect("a rule"));
        }
        let taken = |cfg: &CalcConfig| db.sum(ModType::Inc, cfg, &[ModName::from("DamageTaken")]);
        let minions = |count: f64| CalcConfig::new().with_multiplier("MinionPresenceCount", count);
        assert_eq!(taken(&minions(7.0)), 28.0);
        // Twenty minions reach the maximum.
        assert_eq!(taken(&minions(20.0)), 60.0);
        // The mark adds nothing when the character has no minions.
        assert_eq!(taken(&minions(0.0)), 0.0);
        assert_eq!(taken(&CalcConfig::new()), 0.0);
    }

    /// "Summons {0} Hyenas" is how many Hyenas Cackling Companions creates,
    /// counted where they are created. It grants the skill nothing.
    #[test]
    fn the_number_of_hyenas_is_read_where_they_are_created() {
        assert!(is_summoned_minion_count("skill_hyena_cackle_size"));
        assert_eq!(
            skill_modifiers("skill_hyena_cackle_size", 7.0),
            Some(Vec::new())
        );
    }

    /// The stats of supports that change what the skill they apply to costs.
    #[test]
    fn support_cost_stats_become_the_modifiers_the_cost_reads() {
        let only = |stat: &str, value: f64| {
            let mut mods = skill_modifiers(stat, value).expect("a rule");
            assert_eq!(mods.len(), 1, "{stat}");
            let modifier = mods.remove(0);
            (
                modifier.name.to_string(),
                modifier.mod_type,
                modifier.value.as_number(),
            )
        };
        assert_eq!(
            only("support_inspiration_cost_+%_final", -40.0),
            ("Cost".to_string(), ModType::More, Some(-40.0))
        );
        assert_eq!(
            only("base_mana_cost_efficiency_+%", 25.0),
            ("ManaCostEfficiency".to_string(), ModType::Inc, Some(25.0))
        );
        assert_eq!(
            only("base_skill_cost_life_instead_of_mana_%", 100.0),
            (
                "HybridManaAndLifeCost_Life".to_string(),
                ModType::Base,
                Some(100.0)
            )
        );
    }

    #[test]
    fn cast_on_critical_can_grant_increased_critical_hit_chance() {
        let stat = "cast_on_crit_global_critical_hit_chance_granted_+%";
        let mut db = ModDb::new();
        db.add_list(player_buff_modifiers(stat, 23.0, BuffSkill::default()).expect("a rule"));
        let names = [ModName::from("CriticalStrikeChance")];
        assert_eq!(db.sum(ModType::Inc, &CalcConfig::new(), &names), 23.0);
    }

    /// Archmage at 4.10% of 4000 maximum Mana: 164 more Mana for a spell,
    /// nothing for an attack or a channelled spell.
    #[test]
    fn archmage_adds_a_share_of_maximum_mana_to_the_cost_of_non_channelling_spells() {
        let stat = "archmage_max_mana_permyriad_to_add_to_non_channelled_spell_mana_cost";
        let mut db = ModDb::new();
        db.add_list(player_buff_modifiers(stat, 410.0, BuffSkill::default()).expect("a rule"));
        let added = |types: &[&str]| {
            let mut cfg = CalcConfig::new();
            cfg.stats.insert("Mana".into(), 4000.0);
            for name in types {
                cfg.skill_types |= cfg.skill_type_table.from_name(name).unwrap();
            }
            db.sum(ModType::Base, &cfg, &[ModName::from("ManaCostNoMult")])
        };
        assert_eq!(added(&["Spell"]), 164.0);
        assert_eq!(added(&["Attack"]), 0.0);
        assert_eq!(added(&["Spell", "Channel"]), 0.0);
    }

    #[test]
    fn sorcery_ward_barrier_is_a_share_of_armour_and_evasion() {
        use pobr_calc::calc::{PoolBaseStats, build_pool_state};

        let mut db = ModDb::new();
        // 30% from the stat set plus 1 percentage point at 4 quality.
        db.add_list(
            player_buff_modifiers(SORCERY_WARD_BARRIER, 31.0, BuffSkill::default())
                .expect("a rule"),
        );
        let barrier = |db: &ModDb, cfg: &CalcConfig| {
            let pools = build_pool_state(db, cfg, &PoolBaseStats::default(), 0.0);
            (pools.aegis_shared_elemental, pools.aegis_shared)
        };
        let granted = || CalcConfig::new().with_condition(SORCERY_WARD, true);
        let modern = |mut cfg: CalcConfig| {
            std::sync::Arc::make_mut(&mut cfg.constants).poe_1_0_enemy_rules = true;
            cfg
        };
        let armour = granted().with_stat("Armour", 18_000.0);
        assert_eq!(barrier(&db, &armour), (5_580.0, 0.0));
        let split = granted()
            .with_stat("Armour", 9_000.0)
            .with_stat("Evasion", 9_000.0);
        assert_eq!(barrier(&db, &split), (5_580.0, 0.0));
        assert_eq!(barrier(&db, &modern(split)), (5_000.0, 0.0));
        let ablution = armour.with_condition(CEREMONIAL_ABLUTION, true);
        assert_eq!(barrier(&db, &ablution), (0.0, 5_580.0));
        assert_eq!(barrier(&db, &modern(ablution)), (0.0, 5_000.0));
        // Below the cap, quality still contributes.
        let below_cap = modern(granted().with_stat("Armour", 10_000.0));
        assert_eq!(barrier(&db, &below_cap), (3_100.0, 0.0));
        // No defences, no Barrier.
        assert_eq!(barrier(&db, &granted()), (0.0, 0.0));
        assert_eq!(barrier(&db, &modern(granted())), (0.0, 0.0));
        // A skill group that lists the gem without the grant: no Barrier.
        let listed_only = CalcConfig::new().with_stat("Armour", 18_000.0);
        assert_eq!(barrier(&db, &listed_only), (0.0, 0.0));
        assert_eq!(barrier(&db, &modern(listed_only)), (0.0, 0.0));

        db.add_list([
            Modifier::number("ElementalAegisValue", ModType::Base, 7_000.0),
            Modifier::number("AegisValue", ModType::Base, 8_000.0),
        ]);
        let independent = modern(granted().with_stat("Armour", 30_000.0));
        assert_eq!(barrier(&db, &independent), (7_000.0, 8_000.0));
        let independent = independent.with_condition(CEREMONIAL_ABLUTION, true);
        assert_eq!(barrier(&db, &independent), (7_000.0, 8_000.0));
    }

    /// Magma Barrier's buff is increased Block chance, which multiplies a
    /// shield's own.
    #[test]
    fn magma_barrier_grants_increased_block_chance() {
        let mut db = ModDb::new();
        db.add_list(
            player_buff_modifiers(MAGMA_BARRIER_BLOCK, 30.0, BuffSkill::default()).expect("a rule"),
        );
        let increased = db.sum(
            ModType::Inc,
            &CalcConfig::new(),
            &[ModName::from("BlockChance")],
        );
        assert_eq!(increased, 30.0);
    }

    fn stat(id: &str, value: f64) -> SkillDamageStat {
        SkillDamageStat {
            stat: id.into(),
            value,
        }
    }

    /// The use rate `stats` of Doedre's Undoing give the skill its gem grants.
    fn witchtoad_use_rate(stats: &[SkillDamageStat]) -> f64 {
        let mut db = ModDb::new();
        for ds in stats {
            db.add_list(granted_skill_modifiers(&ds.stat, ds.value, stats));
        }
        db.sum(
            ModType::Base,
            &CalcConfig::new(),
            &[ModName::from("SkillUseRate")],
        )
    }

    /// One Witchtoad every 0.25 seconds in each of two areas: eight a second.
    #[test]
    fn witchtoads_use_the_skill_their_gem_grants_at_the_rate_they_spawn() {
        let two_areas = [
            stat("maximum_curse_zones_allowed", 2.0),
            stat("max_toads_per_doedre_cursed_ground", 4.0),
            stat(WITCHTOAD_SPAWN_INTERVAL_MS, 250.0),
        ];
        assert_eq!(witchtoad_use_rate(&two_areas), 8.0);
        assert_eq!(
            witchtoad_use_rate(&[stat(WITCHTOAD_SPAWN_INTERVAL_MS, 500.0)]),
            2.0
        );
    }

    /// The interval says nothing about the curse the support applies to, and
    /// the Witchtoads are not a buff on the character.
    #[test]
    fn the_witchtoad_interval_grants_the_supported_curse_and_the_character_nothing() {
        assert_eq!(
            skill_modifiers(WITCHTOAD_SPAWN_INTERVAL_MS, 250.0),
            Some(Vec::new())
        );
        let buff = player_buff_modifiers(WITCHTOAD_SPAWN_INTERVAL_MS, 250.0, BuffSkill::default());
        assert_eq!(buff, Some(Vec::new()));
    }

    /// Muster's more damage is per different kind of Reviving Minion; the
    /// summoning skill's minion stats reach the minions, and the skill itself
    /// is left nothing to report.
    #[test]
    fn minion_stats_are_for_the_minions() {
        const MUSTER: &str =
            "support_varied_troops_damage_+%_final_per_different_persistent_ominion";
        let three = SummonedMinions {
            reviving_kinds: 3,
            ..Default::default()
        };
        let mut db = ModDb::new();
        db.add_list(minion_modifiers(MUSTER, 7.0, three).expect("a rule"));
        let damage = [ModName::from("Damage")];
        assert!((db.more(&CalcConfig::new(), &damage) - 1.21).abs() < 1e-12);
        let none = minion_modifiers(MUSTER, 7.0, SummonedMinions::default()).expect("a rule");
        assert_eq!(none[0].value.as_number(), Some(0.0));

        assert!(is_minion_stat("active_skill_minion_damage_+%_final"));
        assert_eq!(
            skill_modifiers("active_skill_minion_damage_+%_final", 50.0),
            Some(Vec::new())
        );
        assert!(!is_minion_stat("active_skill_damage_+%_final"));
    }

    #[test]
    fn minion_attribute_bonuses_count_complete_player_attribute_groups() {
        let facts = SummonedMinions {
            player_strength: 127.0,
            player_dexterity: 19.0,
            ..Default::default()
        };
        for (stat, divisor, name, expected) in [
            (
                "minion_1%_damage_+%_per_X_player_strength",
                10.0,
                "Damage",
                12.0,
            ),
            (
                "active_skill_minion_1%_attack_speed_+%_per_X_player_dexterity",
                3.0,
                "AttackSpeed",
                6.0,
            ),
            (
                "minion_1%_area_of_effect_+%_per_X_player_dexterity",
                3.0,
                "AreaOfEffect",
                6.0,
            ),
        ] {
            let mods = minion_modifiers(stat, divisor, facts).expect("minion stat");
            assert_eq!(mods[0].name.as_str(), name);
            assert_eq!(mods[0].value.as_number(), Some(expected));
            assert_eq!(
                skill_modifiers(stat, divisor),
                Some(Vec::new()),
                "the summoner gains nothing"
            );
        }
    }

    #[test]
    fn meat_shield_stats_reduce_minion_damage_dealt_and_taken() {
        let dmg_stat = "support_meat_shield_minion_damage_+%_final";
        let taken_stat = "support_minion_defensive_stance_minion_damage_taken_+%_final";
        assert!(is_minion_stat(dmg_stat));
        assert!(is_minion_stat(taken_stat));
        assert_eq!(skill_modifiers(dmg_stat, -40.0), Some(Vec::new()));
        assert_eq!(skill_modifiers(taken_stat, -40.0), Some(Vec::new()));

        let dmg = minion_modifiers(dmg_stat, -40.0, SummonedMinions::default()).unwrap();
        assert_eq!(dmg[0].name.as_str(), "Damage");
        assert_eq!(dmg[0].mod_type, ModType::More);
        assert_eq!(dmg[0].value.as_number(), Some(-40.0));

        let taken = minion_modifiers(taken_stat, -40.0, SummonedMinions::default()).unwrap();
        assert_eq!(taken[0].name.as_str(), "DamageTaken");
        assert_eq!(taken[0].mod_type, ModType::More);
        assert_eq!(taken[0].value.as_number(), Some(-40.0));
    }

    #[test]
    fn active_skill_minion_life_final_maps_to_minion_more_life() {
        let stat = "active_skill_minion_life_+%_final";
        assert!(is_minion_stat(stat));
        assert_eq!(skill_modifiers(stat, 20.0), Some(Vec::new()));
        let life = minion_modifiers(stat, 20.0, SummonedMinions::default()).unwrap();
        assert_eq!(life.len(), 1);
        assert_eq!(life[0].name.as_str(), "MaximumLife");
        assert_eq!(life[0].mod_type, ModType::More);
        assert_eq!(life[0].value.as_number(), Some(20.0));
    }

    #[test]
    fn danse_macabre_offering_buff_effect_is_consumed_by_buff_specs() {
        assert_eq!(
            skill_modifiers(DANSE_MACABRE_OFFERING_BUFF_EFFECT, 30.0),
            Some(Vec::new())
        );
    }

    #[test]
    fn cannot_consume_charges_suppresses_charge_consumption_buff_stats() {
        let suppressed = BuffSkill {
            cannot_consume_charges: true,
            ..Default::default()
        };
        for stat in [
            "elemental_power_elemental_damage_+%_final_per_power_charge",
            "charged_staff_attack_minimum_added_lightning_damage_per_stack",
            "charged_staff_attack_maximum_added_lightning_damage_per_stack",
            "empower_barrage_number_of_barrage_repeats_per_frenzy_charge",
        ] {
            assert_eq!(
                player_buff_modifiers(stat, 10.0, suppressed),
                Some(Vec::new()),
                "{stat} must not grant bonuses when CannotConsumeCharges applies"
            );
        }
    }

    #[test]
    fn consumed_charge_skill_stats_scale_with_double_chance_and_respect_cannot_consume() {
        let frenzy_cfg = |charges: f64| {
            CalcConfig::new()
                .with_flags(ModFlags::ATTACK | ModFlags::PROJECTILE)
                .with_multiplier("RemovableFrenzyCharge", charges)
        };
        let blocked_cfg = || {
            frenzy_cfg(3.0).with_skill_types(pobr_data::skill::SkillTypes::CANNOT_CONSUME_CHARGES)
        };

        let mut db = ModDb::new();
        for (stat, val) in [
            (
                "lightning_spear_additional_number_to_split_when_charged",
                3.0,
            ),
            (
                "rain_of_arrows_projectile_count_multiplier_per_frenzy_charge",
                150.0,
            ),
            ("spiral_volley_X_chains_per_frenzy_charge_consumed", 1.0),
            (
                "spiral_volley_damage_+%_final_per_frenzy_charge_consumed",
                30.0,
            ),
            (
                "spiral_volley_damage_+%_final_when_frenzy_charges_consumed",
                100.0,
            ),
            (
                "skill_consume_frenzy_charge_to_gain_skill_speed_+%_final",
                40.0,
            ),
        ] {
            db.add_list(skill_modifiers_with_charge_benefit(stat, val, 20.0).unwrap());
        }
        assert!(
            (db.sum(
                ModType::Base,
                &frenzy_cfg(3.0),
                &[ModName::from("SplitCount")]
            ) - 3.6)
                .abs()
                < 1e-12
        );
        assert!(
            (db.sum(
                ModType::Base,
                &frenzy_cfg(3.0),
                &[ModName::from("ChainCountMax")]
            ) - 3.6)
                .abs()
                < 1e-12
        );
        assert!(
            (db.more(&frenzy_cfg(3.0), &[ModName::from("ProjectileCount")]) - 2.8).abs() < 1e-12
        );
        assert!((db.more(&frenzy_cfg(3.0), &[ModName::from("SkillSpeed")]) - 1.48).abs() < 1e-12);
        assert!((db.more(&frenzy_cfg(3.0), &[ModName::from("Damage")]) - 4.58).abs() < 1e-12);

        assert_eq!(
            db.sum(
                ModType::Base,
                &frenzy_cfg(0.0),
                &[ModName::from("SplitCount")]
            ),
            0.0
        );
        assert_eq!(
            db.sum(
                ModType::Base,
                &blocked_cfg(),
                &[ModName::from("ChainCountMax")]
            ),
            0.0
        );
        assert_eq!(db.more(&blocked_cfg(), &[ModName::from("Damage")]), 1.0);
        assert_eq!(db.more(&blocked_cfg(), &[ModName::from("SkillSpeed")]), 1.0);

        let mut power_db = ModDb::new();
        power_db.add_list(
            skill_modifiers_with_charge_benefit(
                "lightning_strike_damage_+%_final_per_power_charge",
                50.0,
                20.0,
            )
            .unwrap(),
        );
        let power_cfg = CalcConfig::new()
            .with_flags(ModFlags::ATTACK | ModFlags::PROJECTILE)
            .with_multiplier("RemovablePowerCharge", 3.0);
        assert!((power_db.more(&power_cfg, &[ModName::from("Damage")]) - 2.8).abs() < 1e-12);
        assert_eq!(
            power_db.more(
                &power_cfg.with_skill_types(pobr_data::skill::SkillTypes::CANNOT_CONSUME_CHARGES),
                &[ModName::from("Damage")],
            ),
            1.0
        );
    }

    #[test]
    fn per_shield_defence_damage_stats_are_claimed_by_native_table() {
        for stat in [
            "off_hand_minimum_added_physical_damage_per_15_shield_armour",
            "off_hand_maximum_added_physical_damage_per_15_shield_armour",
            "off_hand_minimum_added_physical_damage_per_15_shield_armour_and_evasion_rating",
            "off_hand_maximum_added_fire_damage_per_15_shield_evasion",
            "off_hand_minimum_added_cold_damage_per_15_shield_evasion",
        ] {
            assert_eq!(
                skill_modifiers(stat, 5.0),
                Some(Vec::new()),
                "{stat} should be claimed so stat_map does not emit ArmourOnWeapon 2"
            );
        }
        assert_eq!(
            skill_modifiers(
                "off_hand_minimum_added_physical_damage_per_15_not_a_defence",
                5.0
            ),
            None
        );
    }

    #[test]
    fn season_1_0_support_stats_map_more_multipliers() {
        for (stat, value) in [
            ("support_echoing_cry_damage_+%_final", -40.0),
            ("support_decay_damage_+%_final", -25.0),
            ("support_meginord_damage_+%_final", 20.0),
            ("support_clustertrap_damage_+%_final", -30.0),
            ("support_multithrow_damage_+%_final", -20.0),
            ("support_chain_reaction_damage_+%_final", -25.0),
        ] {
            let mods = skill_modifiers(stat, value).unwrap();
            assert_eq!(
                mods,
                vec![Modifier::number("Damage", ModType::More, value)],
                "{stat}"
            );
        }
        assert_eq!(
            skill_modifiers("support_long_fuse_detonation_damage_+%_final", 35.0),
            None
        );

        assert_eq!(
            skill_modifiers("support_scattershot_skill_speed_+%_final", -20.0),
            Some(vec![
                Modifier::number("SkillSpeed", ModType::More, -20.0),
                Modifier::number("WarcrySpeed", ModType::More, -20.0)
                    .with_keyword_flags(KeywordFlags::WARCRY),
                Modifier::number("TotemPlacementSpeed", ModType::More, -20.0),
            ])
        );
        assert_eq!(
            skill_modifiers("support_multiple_arrows_projectile_speed_+%_final", -20.0),
            Some(vec![Modifier::number(
                "ProjectileSpeed",
                ModType::More,
                -20.0
            )])
        );
        assert_eq!(
            skill_modifiers("support_pinned_pin_duration_+%_final", 50.0),
            Some(vec![Modifier::number(
                "EnemyPinDuration",
                ModType::More,
                50.0
            )])
        );
        assert_eq!(
            skill_modifiers("support_impending_doom_curse_duration_+%_final", -60.0),
            Some(vec![
                Modifier::number("Duration", ModType::More, -60.0)
                    .with_keyword_flags(KeywordFlags::CURSE)
            ])
        );
        assert_eq!(
            skill_modifiers(
                "support_surprise_attack_ambushing_critical_strike_multiplier_+%_final",
                50.0
            ),
            Some(vec![
                Modifier::number("CriticalStrikeMultiplier", ModType::More, 50.0)
                    .with_tag(ModTag::condition("AmbushingSkill", false))
            ])
        );
        assert_eq!(
            skill_modifiers(
                "support_surprise_attack_ambushing_critical_strike_chance_+%_final",
                20.0
            ),
            Some(vec![
                Modifier::number("CriticalStrikeChance", ModType::More, 20.0)
                    .with_tag(ModTag::condition("AmbushingSkill", false))
            ])
        );

        assert_eq!(
            skill_modifiers("support_echoing_cry_area_of_effect_+%_final", -50.0),
            Some(vec![Modifier::number("AreaOfEffect", ModType::More, -50.0)])
        );
        assert_eq!(
            skill_modifiers("support_stronger_ignites_hit_damage_+%_final", -40.0),
            Some(vec![
                Modifier::number("Damage", ModType::More, -40.0).with_flags(ModFlags::HIT)
            ])
        );
        assert_eq!(
            skill_modifiers("support_stronger_ignites_ignite_effect_+%_final", 150.0),
            Some(vec![
                Modifier::number("AilmentMagnitude", ModType::More, 150.0)
                    .with_keyword_flags(KeywordFlags::IGNITE)
            ])
        );
        assert_eq!(
            skill_modifiers("active_skill_electrocute_duration_+%_final", 25.0),
            Some(vec![Modifier::number(
                "ElectrocuteDuration",
                ModType::More,
                25.0
            )])
        );
        for (stat, expected_flag) in [
            (
                "base_lightning_damage_can_electrocute",
                "LightningCanElectrocute",
            ),
            (
                "base_physical_damage_can_electrocute",
                "PhysicalCanElectrocute",
            ),
            ("base_fire_damage_can_electrocute", "FireCanElectrocute"),
            ("base_cold_damage_can_electrocute", "ColdCanElectrocute"),
            ("base_chaos_damage_can_electrocute", "ChaosCanElectrocute"),
        ] {
            assert_eq!(
                skill_modifiers(stat, 1.0),
                Some(vec![Modifier::flag(expected_flag)]),
                "{stat}"
            );
        }
        assert_eq!(
            skill_modifiers("all_damage_can_electrocute", 1.0),
            Some(vec![
                Modifier::flag("PhysicalCanElectrocute"),
                Modifier::flag("FireCanElectrocute"),
                Modifier::flag("ColdCanElectrocute"),
                Modifier::flag("LightningCanElectrocute"),
                Modifier::flag("ChaosCanElectrocute"),
            ])
        );
        assert_eq!(
            skill_modifiers("all_attack_damage_can_electrocute", 1.0),
            Some(vec![
                Modifier::flag("PhysicalCanElectrocute").with_flags(ModFlags::ATTACK),
                Modifier::flag("FireCanElectrocute").with_flags(ModFlags::ATTACK),
                Modifier::flag("ColdCanElectrocute").with_flags(ModFlags::ATTACK),
                Modifier::flag("LightningCanElectrocute").with_flags(ModFlags::ATTACK),
                Modifier::flag("ChaosCanElectrocute").with_flags(ModFlags::ATTACK),
            ])
        );
    }

    #[test]
    fn adopted_global_probes_buffs_and_debuffs_work_without_catalog() {
        assert_eq!(
            curse_local_effect("curse_effect_+%", 25.0),
            Some((25.0, 1.0))
        );
        assert_eq!(curse_local_effect("mark_effect_+%", 25.0), None);

        assert!(inflicts_exposure("inflict_all_exposure_on_hit", None));
        assert!(inflicts_exposure(
            "inflict_all_exposure_on_hit",
            Some("Fire")
        ));
        assert!(!inflicts_exposure(
            "inflict_exposure_on_hit_%_chance",
            Some("Chaos")
        ));
        assert!(inflicts_exposure(
            "inflict_exposure_for_x_ms_on_ignite",
            Some("Fire")
        ));
        assert!(!inflicts_exposure(
            "inflict_exposure_for_x_ms_on_ignite",
            Some("Cold")
        ));
        assert!(inflicts_exposure(
            "support_apply_exposure_for_X_ms_on_freeze",
            Some("Cold")
        ));
        assert!(inflicts_exposure(
            "support_apply_exposure_for_X_ms_on_freeze",
            None
        ));

        for loyalty in [
            "companion_takes_%_damage_before_you_from_support",
            "support_loyalty_parent_damage_takes_%_from_companion_life",
        ] {
            assert_eq!(
                player_buff_modifiers(loyalty, 10.0, BuffSkill::default()),
                Some(vec![
                    Modifier::number("TakenFromCompanionBeforeYou", ModType::Base, 10.0)
                        .with_unscalable(true)
                ])
            );
            assert_eq!(skill_modifiers(loyalty, 10.0), Some(Vec::new()));
        }

        for rage in [
            "gain_x_rage_on_attack_hit",
            "gain_x_rage_on_melee_hit",
            "warcry_grant_X_rage_per_5_power",
        ] {
            assert_eq!(
                player_buff_modifiers(rage, 2.0, BuffSkill::default()),
                Some(vec![Modifier::flag("Condition:CanGainRage")])
            );
            assert_eq!(player_buff_effect_name(rage), Some("Rage"));
            assert_eq!(skill_modifiers(rage, 2.0), Some(Vec::new()));
        }

        for exposure in [
            "active_skill_all_elemental_exposure_magnitude",
            "all_exposure_on_hit_magnitude",
        ] {
            assert_eq!(
                debuff_modifiers(exposure, 20.0),
                Some(vec![
                    Modifier::number("FireExposure", ModType::Base, 20.0),
                    Modifier::number("ColdExposure", ModType::Base, 20.0),
                    Modifier::number("LightningExposure", ModType::Base, 20.0),
                ])
            );
            assert_eq!(skill_modifiers(exposure, 20.0), Some(Vec::new()));
        }

        assert_eq!(
            skill_modifiers("mark_effect_+%", 15.0),
            Some(vec![
                Modifier::number("SelectedCurseEffect", ModType::Inc, 15.0)
                    .with_tag(ModTag::SkillTypes(SkillTypes::MARK))
            ])
        );
    }

    #[test]
    fn adopted_w9_3a_curses_minions_skill_data_and_flags_work_without_catalog() {
        // Player curses & marks (including AllElementalResistance expansion).
        assert_eq!(
            curse_modifiers(
                "base_skill_buff_chaos_damage_resistance_%_to_apply",
                -35.0,
                &[]
            ),
            Some(vec![Modifier::number("ChaosResist", ModType::Base, -35.0)])
        );
        let ew = curse_modifiers(
            "base_skill_buff_all_elements_resistance_%_to_apply",
            -40.0,
            &[],
        )
        .expect("Elemental Weakness");
        assert_eq!(ew.len(), 3);
        for (modifier, expected) in ew
            .iter()
            .zip(["FireResist", "ColdResist", "LightningResist"])
        {
            assert_eq!(modifier.name.as_str(), expected);
            assert_eq!(modifier.mod_type, ModType::Base);
            assert_eq!(modifier.value.as_number(), Some(-40.0));
            assert_eq!(
                modifier.expanded_from,
                Some(pobr_calc::model::modifier::ModExpansion::AllElementalResistance)
            );
        }
        assert_eq!(
            curse_modifiers("base_skill_buff_damage_+%_final_to_apply", -20.0, &[]),
            Some(vec![
                Modifier::number("Damage", ModType::More, -20.0)
                    .with_tag(ModTag::condition("Unique", true))
            ])
        );
        assert_eq!(
            curse_modifiers(
                "freezing_mark_hit_damage_freeze_multiplier_+%_final",
                25.0,
                &[],
            ),
            Some(vec![Modifier::number("FreezeBuildup", ModType::More, 25.0)])
        );
        assert_eq!(
            curse_modifiers(
                "enemy_additional_critical_strike_multiplier_against_self",
                20.0,
                &[],
            ),
            Some(vec![Modifier::number(
                "SelfCritMultiplier",
                ModType::Base,
                20.0,
            )])
        );
        assert_eq!(
            curse_modifiers("gem_quality_marked_enemy_damage_dealt_+%_final", -10.0, &[]),
            Some(vec![Modifier::number("Damage", ModType::More, -10.0)])
        );
        assert_eq!(
            curse_modifiers(
                "base_temporal_chains_other_buff_time_passed_+%_to_apply",
                -25.0,
                &[],
            ),
            Some(vec![Modifier::number(
                "BuffExpireFaster",
                ModType::More,
                -25.0,
            )])
        );
        assert_eq!(
            minion_curse_modifiers(
                "base_temporal_chains_other_buff_time_passed_+%_to_apply",
                -25.0,
                &[],
            ),
            Some(vec![Modifier::number(
                "BuffExpireFaster",
                ModType::More,
                -25.0,
            )])
        );

        // Native curse-slot registration preserves both modeled and unmodeled curse/mark payloads.
        for stat in [
            "base_skill_buff_chaos_damage_resistance_%_to_apply",
            "base_skill_buff_all_elements_resistance_%_to_apply",
            "base_skill_buff_damage_+%_final_to_apply",
            "freezing_mark_hit_damage_freeze_multiplier_+%_final",
            "enemy_additional_critical_strike_multiplier_against_self",
            "gem_quality_marked_enemy_damage_dealt_+%_final",
            "base_temporal_chains_other_buff_time_passed_+%_to_apply",
            "skill_wolf_mark_damage_taken_+%_per_nearby_enemy",
            "hunters_mark_%_of_max_threshold_to_trigger_explosion_on_death",
            "active_skill_show_freeze_range_from_freezing_mark",
            "base_skill_debuff_action_speed_+%_final_to_inflict",
            "thaumaturgist_mark_hit_damage_electrocute_multiplier_+%",
            "base_skill_buff_total_armour_-_to_grant",
        ] {
            assert!(
                has_curse_payload(stat),
                "{stat} must register curse payload"
            );
        }
        assert!(!has_curse_payload("curse_repulsion_applies_X_fragility"));
        assert!(!has_curse_payload(PREDATORS_MARK_MAXIMUM));

        // Blasphemy local curse effect scaling and display-only SelectedCurseEffect MORE.
        let (inc, more) = curse_local_effect("support_blasphemy_curse_effect_+%_final", -41.0)
            .expect("Blasphemy curse local effect");
        assert_eq!(inc, 0.0);
        assert!((more - 0.59).abs() < 1e-12, "more={more}");
        assert_eq!(
            skill_modifiers("support_blasphemy_curse_effect_+%_final", -41.0),
            Some(vec![Modifier::number(
                "SelectedCurseEffect",
                ModType::More,
                -41.0,
            )])
        );

        // Loyalty / Romira companion life penalty.
        assert!(is_minion_stat(
            "support_trusty_companion_minion_life_+%_final"
        ));
        assert_eq!(
            minion_modifiers(
                "support_trusty_companion_minion_life_+%_final",
                -30.0,
                SummonedMinions::default(),
            ),
            Some(vec![Modifier::number("MaximumLife", ModType::More, -30.0)])
        );
        assert_eq!(
            skill_modifiers("support_trusty_companion_minion_life_+%_final", -30.0),
            Some(Vec::new())
        );

        // Flat skill_data and consumable flags.
        assert_eq!(
            skill_modifiers("incinerate_gain_stage_every_x_ms", 250.0),
            Some(vec![Modifier::number(
                "SkillChannelStageTimeOverride",
                ModType::Base,
                0.25,
            )])
        );
        assert_eq!(
            skill_modifiers("bone_spear_power_charged_aoe_+", 7.0),
            Some(vec![
                Modifier::number("SkillAreaRadiusExtra", ModType::Base, 7.0).with_tag(
                    ModTag::MultiplierThreshold {
                        var: "RemovablePowerCharge".into(),
                        threshold: 1.0,
                        upper: false,
                    }
                )
            ])
        );
        assert_eq!(
            skill_modifiers("vaal_flameblast_radius_+_per_stage", 6.0),
            Some(vec![
                Modifier::number("SkillAreaRadiusExtra", ModType::Base, 6.0)
                    .with_tag(ModTag::multiplier("FlameblastStage", 1.0, None))
            ])
        );
        assert_eq!(
            skill_modifiers("aftershock_radius_+_per_previous_aftershock", 4.0),
            Some(vec![
                Modifier::number("SkillAreaRadiusExtra", ModType::Base, 4.0).with_tag(
                    ModTag::Multiplier {
                        var: "SuperchargedSlamStage".into(),
                        div: 1.0,
                        limit: Some(30.0),
                        actor: None,
                        limit_var: None,
                        limit_actor: None,
                        invert: false,
                        limit_total: true,
                    }
                )
            ])
        );
        assert_eq!(
            skill_modifiers("number_of_additional_poison_stacks", 1.0),
            Some(vec![
                Modifier::number("PoisonStacks", ModType::Base, 1.0),
                Modifier::flag("PoisonCanStack"),
            ])
        );
        assert_eq!(
            skill_modifiers("mana_leech_from_elemental_instead", 1.0),
            Some(vec![
                Modifier::flag("ManaLeechBasedOnElementalDamage"),
                Modifier::flag("Condition:NoManaLeechFromPhysicalDamage"),
            ])
        );
        assert_eq!(
            skill_modifiers("elemental_discharge_no_physical_chaos_damage", 1.0),
            Some(vec![
                Modifier::flag("DealNoPhysical"),
                Modifier::flag("DealNoChaos"),
            ])
        );
    }

    #[test]
    fn frostfire_1_0_stats_map_natively_without_catalog() {
        assert_eq!(
            skill_modifiers("consume_all_freeze_on_ignite", 1.0),
            Some(Vec::new())
        );
        assert_eq!(
            skill_modifiers("ignite_effect_+%_final_against_frozen_enemies", 25.0),
            Some(vec![
                Modifier::number("AilmentMagnitude", ModType::More, 25.0)
                    .with_keyword_flags(KeywordFlags::IGNITE)
                    .with_tag(ModTag::condition("Effective", false))
                    .with_tag(ModTag::condition("EnemyFrozen", false)),
            ])
        );
        assert_eq!(
            skill_modifiers(
                "support_frostfire_ignite_effect_+%_final_per_freeze_consumption",
                25.0,
            ),
            Some(vec![
                Modifier::number("AilmentMagnitude", ModType::More, 25.0)
                    .with_keyword_flags(KeywordFlags::IGNITE)
                    .with_tag(ModTag::condition("Effective", false))
                    .with_tag(ModTag::condition("EnemyFrozen", false))
                    .with_tag(ModTag::MultiplierThreshold {
                        var: "FrostfireIgniteBonusUnits".into(),
                        threshold: 2.0,
                        upper: false,
                    })
                    .with_tag(ModTag::multiplier("FrostfireIgniteBonusUnits", 1.0, None)),
            ])
        );
    }
}
