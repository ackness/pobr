//! Trigger-chain semantics (engine-semantics layer): data-driven trigger recognition
//! + the built-in trigger path + source-rate injection.
//!
//! Moved from `pobr-build`'s `skill/triggers.rs`. The source skill's post-calculation
//! statistics are fetched through the [`TriggerSubCalc`] callback (the orchestrator
//! implements it by running a one-level-deep `calculate_with_context` sub-calculation),
//! so the recognition/injection semantics don't depend on the orchestrator.

use pobr_data::item::EquipmentSlot;
use pobr_data::modifier::ModType;

use crate::skill_env::lookup::{
    BaseItemLookup, EquipmentView, SocketGroupView, TriggerConfigLookup, WeaponTypeLookup,
};
use crate::skill_env::mods::{is_damage_skill, mk_trigger_flag, mk_trigger_mod};
use crate::skill_env::resolve::{ResolvedSkillLevel, SkillLevelLookup, resolve_skill_level};
use crate::skill_env::weapon::{WeaponContributionLookup, weapon_contribution};
use crate::skill_env::{EnabledGroup, GemInput};
use crate::{ModValue, Modifier};
use pobr_calc::calc::TriggerSourceStats;

/// The lookup surface the trigger path needs.
pub trait TriggerEnv:
    TriggerConfigLookup
    + crate::skill_env::BuffEnv
    + SkillLevelLookup
    + WeaponContributionLookup
    + SourceCondLookup
{
    /// Upcast to the buff-env view (trait objects can't be re-sliced).
    fn as_buff_env(&self) -> &dyn crate::skill_env::BuffEnv;
    /// Upcast to the source-cond view.
    fn as_source_cond(&self) -> &dyn SourceCondLookup;
    /// Upcast to the gem-property view.
    fn as_gem_property(&self) -> &dyn crate::skill_env::GemPropertyLookup;
    /// Upcast to the skill-level view.
    fn as_skill_level(&self) -> &dyn SkillLevelLookup;
    /// Upcast to the weapon-contribution view.
    fn as_weapon(&self) -> &dyn WeaponContributionLookup;
}
impl<T> TriggerEnv for T
where
    T: TriggerConfigLookup
        + crate::skill_env::BuffEnv
        + SkillLevelLookup
        + WeaponContributionLookup
        + SourceCondLookup,
{
    fn as_buff_env(&self) -> &dyn crate::skill_env::BuffEnv {
        self
    }
    fn as_source_cond(&self) -> &dyn SourceCondLookup {
        self
    }
    fn as_gem_property(&self) -> &dyn crate::skill_env::GemPropertyLookup {
        self
    }
    fn as_skill_level(&self) -> &dyn SkillLevelLookup {
        self
    }
    fn as_weapon(&self) -> &dyn WeaponContributionLookup {
        self
    }
}

/// The sub-calculation surface for fetching a source skill's post-calculation
/// statistics (a minimal equivalent of PoB2's GlobalCache,
/// `CalcTriggers.lua:74-86`'s `cachedData[uuid].HitSpeed or Speed`).
///
/// The orchestrator implements this by cloning the build, pointing
/// `main_socket_group`/`main_active_skill` at the source gem, and running a
/// one-level-deep `calculate_with_context` (trigger relations stripped inside).
pub trait TriggerSubCalc {
    /// Runs the source skill's sub-calculation, returning its effective action rate +
    /// hit/crit chances. `group_index` = the source group's index in the enabled-group
    /// enumeration; `gem_index` = the source gem's index in the group's gem list (the
    /// implementor maps it back to the concrete group and the complete active-effect
    /// ordinal, including preceding additional effects). Returns `None` when the
    /// sub-calculation is unavailable (cycle / recursion guard / data gap) — the
    /// caller falls back to the base `1/use_time`.
    fn source_stats(&mut self, group_index: usize, gem_index: usize) -> Option<TriggerSourceStats>;
}

/// The trigger-chain injection surface: groups + equipment + the sub-calculation
/// callback + the condition gate (vendor's `modDB:Flag(nil, "Condition:X")` for
/// `requires_condition` entries).
pub struct TriggerCtx<'a, S: TriggerSubCalc> {
    /// Enabled socket groups.
    pub groups: &'a dyn SocketGroupView,
    /// Equipped items (the main-hand weapon's type bits feed `source_skill_cond`'s
    /// ModFlag predicate).
    pub equipment: &'a dyn EquipmentView,
    /// The source-skill sub-calculation callback.
    pub sub_calc: &'a mut S,
    /// Whether a `requires_condition` gate is satisfied (the build config's condition
    /// flags; evaluated by the caller, which owns `Build.config`).
    pub condition: &'a dyn Fn(&str) -> bool,
    /// Whether we're already inside a trigger-source sub-calculation (the recursion
    /// guard: no trigger relation is recognized/injected one level deep).
    pub is_trigger_source: bool,
    /// The build's class name (the unarmed contribution's lookup key when an attack
    /// skill has no weapon equipped — `data.unarmedWeaponData[classId]`).
    pub class_name: &'a str,
    /// Whether a spell in an Energy meta gem is used at the rate the gem
    /// triggers it. Off, it keeps its own rate of use.
    pub energy_triggers: bool,
    /// Externally triggered grants have no rate without an event source.
    pub require_trigger_events: bool,
    /// Optional per-skill frequencies from the resolved configuration catalog.
    pub event_input: &'a dyn Fn(&str) -> Option<f64>,
    /// Recognized trigger mechanics that cannot supply a rate for this skill.
    pub limits: &'a mut Vec<String>,
}

/// The result of data-driven recognition: the matched trigger config + the trigger
/// gem's index in the group (`None` when the main skill itself matched a skill-kind key).
pub struct RecognizedTrigger<'a> {
    /// The matched trigger config entry.
    pub config: &'a pobr_data::catalog::TriggerConfigDef,
    /// The trigger gem's index into the group's gem list (a meta/support gem; `None`
    /// when the main skill itself matched).
    pub trigger_gem_index: Option<usize>,
}

/// The modifiers that say how the main skill is triggered.
///
/// Support-granted events use their own rate model. For other skills,
/// the first matching trigger path supplies the rate:
///
/// 1. **A spell in an Energy meta gem**: its own stats determine capacity,
///    consumption and gain. Sources are calculated skills or configured
///    external events ([`pobr_calc::calc::energy`]). With
///    [`TriggerCtx::energy_triggers`] off it retains the reference path.
/// 2. **A trigger listed in PoBR's trigger rules (`trigger_configs`)**: an entry's
///    `match_effect_ids` match either a gem in the group (the gem triggers the
///    skill) or the main skill itself. The entry states the trigger cooldown
///    (its override, else the trigger gem's own cooldown, else the triggered
///    skill's), a rate cap override, whether the trigger is global, and which
///    skills can be its source; the source is calculated for its rate.
/// 3. **A skill triggered by its own definition**: keep its cooldown and
///    use a source in its group.
///
/// **Deferred**: ① fetching the `trigger_chance_stat`/`source_rate_stat` stat values;
/// ② handler entries' real logic; ③ per-skill cooldown rotation for multiple
/// triggered skills; ④ cross-call sub-calculation caching.
pub fn trigger_modifiers<S: TriggerSubCalc>(
    ctx: &mut TriggerCtx<'_, S>,
    data: &dyn TriggerEnv,
    gem_level_bonuses: &[crate::skill_env::GemPropertyBonus],
    main_skill: &ResolvedSkillLevel,
    group: &EnabledGroup<'_>,
    group_index: Option<usize>,
    main_skill_id: &str,
) -> Vec<Modifier> {
    // GrantedEffectStatSets and the granting mods require a specific event.
    // Even an attack in the same socket group cannot supply that history.
    // Keep the cooldown ceiling and the individual hit (or Shade).
    if ctx.require_trigger_events {
        let event = match main_skill_id {
            "TriggeredMoltenShowerPlayer" => Some((
                "MoltenShowerRate",
                "successful triggers from hits with the granting weapon",
            )),
            "TriggeredMoonbeamFromPowerChargePlayer" => {
                Some(("MoonbeamsRate", "Power Charges spent on hit"))
            }
            "TriggeredBloodNovaFromLifeFlaskPlayer" => Some(("BloodNovaRate", "Life Flask uses")),
            "CurtainCallPlayer" => Some(("CurtainCallRate", "Mark activations")),
            "TriggeredMountainsWakePlayer" => {
                Some(("MountainsWakeRate", "Crushing Pressure spent while moving"))
            }
            "ReleaseDartsPlayer" => Some(("DartTrapsRate", "Hazard detonations")),
            _ => None,
        };
        if let Some((input, event)) = event {
            let mut mods = trigger_cooldown_modifiers(main_skill);
            mods.push(mk_trigger_flag(
                pobr_calc::calc::trigger::EXTERNAL_EVENT,
                event,
            ));
            if let Some(rate) = (ctx.event_input)(input) {
                mods.push(mk_trigger_mod("TriggerSourceRate", rate, event));
            } else if main_skill_id == "TriggeredMountainsWakePlayer"
                && let Some(percent) = (ctx.event_input)("MountainsWakeMovingPercent")
            {
                mods.push(mk_trigger_mod(
                    "PressureMovingFraction",
                    percent.min(100.0) / 100.0,
                    event,
                ));
            } else {
                let hint = if main_skill_id == "TriggeredMountainsWakePlayer" {
                    "set moving time (%) or triggers per second in Configuration"
                } else {
                    "set triggers per second in Configuration"
                };
                ctx.limits.push(format!(
                    "{main_skill_id}: missing frequency of {event}, {hint}"
                ));
            }
            return mods;
        }
    }
    // ActiveSkills.Description: Repulsion needs a hit on the cursed enemy,
    // Shield Wave/Combust need empowered shield/weapon hits, and Caltrops
    // need an enemy to trigger a hazard laid during a dodge. No build input
    // models those event frequencies or the supply of empowered attacks.
    // Preserve each hit, without substituting weapon speed or container use
    // time. This also applies when considered as another trigger's source.
    if matches!(
        main_skill_id,
        "CurseOfRepulsionShockwavePlayer"
            | "FortifyingCryShockwavePlayer"
            | "TemperWeaponCombustionPlayer"
            | "TriggeredTrailOfCaltropsPlayer"
    ) {
        return vec![mk_trigger_flag(
            pobr_calc::calc::trigger::EVENT_RATE_UNMODELLED,
            "trigger event frequency is not modelled",
        )];
    }
    let mut mods = trigger_rate_modifiers(
        ctx,
        data,
        gem_level_bonuses,
        main_skill,
        group,
        group_index,
        main_skill_id,
    );
    if !ctx.is_trigger_source {
        mods.extend(channel_energy_modifiers(
            data,
            gem_level_bonuses,
            group,
            main_skill_id,
        ));
    }
    mods
}

fn trigger_rate_modifiers<S: TriggerSubCalc>(
    ctx: &mut TriggerCtx<'_, S>,
    data: &dyn TriggerEnv,
    gem_level_bonuses: &[crate::skill_env::GemPropertyBonus],
    main_skill: &ResolvedSkillLevel,
    group: &EnabledGroup<'_>,
    group_index: Option<usize>,
    main_skill_id: &str,
) -> Vec<Modifier> {
    let effect = data.effect(main_skill_id);
    // A meta gem triggers the socketed skill, not the event its support grants.
    // SkillGrantedBySupport can require e.g. trigger_on_armour_break_%_chance
    // or triggered_by_soulbreaker_support_% even without the Triggered type.
    // Neither the host's hit rate nor the player's speed counts those events.
    if let Some(effect) = effect
        && effect
            .skill_types
            .iter()
            .any(|t| t == "SkillGrantedBySupport")
        && effect.minion_list.is_empty()
        && !effect.skill_types.iter().any(|t| t == "UsedByProxy")
    {
        let mut mods = trigger_cooldown_modifiers(main_skill);
        let has_rate =
            super::buff_specs::granting_support_modifiers(group, data.as_buff_env(), main_skill_id)
                .iter()
                .any(|m| {
                    m.name.as_str() == "SkillUseRate"
                        && m.mod_type == ModType::Base
                        && m.value
                            .as_number()
                            .is_some_and(|rate| rate.is_finite() && rate > 0.0)
                });
        if !has_rate {
            mods.push(mk_trigger_flag(
                pobr_calc::calc::trigger::EVENT_RATE_UNMODELLED,
                "trigger event frequency is not modelled",
            ));
        }
        return mods;
    }

    // Source sub-calculations skip trigger chains.
    if ctx.is_trigger_source {
        return Vec::new();
    }

    // TriggeredByTrap payloads use the throw's cadence. Its cooldown and hit
    // chance are not a second trigger, even in a group with a meta gem.
    if effect.is_some_and(|e| e.skill_types.iter().any(|t| t == "TriggeredByTrap")) {
        return Vec::new();
    }

    // — Path 1: a spell in a meta gem that fills with Energy is triggered when
    // the gem is full; the game's own data says how much it holds and gains.
    if let Some(mods) = energy_trigger_modifiers(ctx, data, gem_level_bonuses, group, main_skill_id)
    {
        return mods;
    }

    // — Path 2: data-driven recognition (returns as soon as it matches, including
    // "recognized but the gate isn't satisfied → empty").
    if let Some(mods) = config_trigger_modifiers(
        ctx,
        data,
        gem_level_bonuses,
        main_skill,
        group,
        group_index,
        main_skill_id,
    ) {
        return mods;
    }

    // — Path 3: a skill triggered by its own definition.
    if !effect.is_some_and(|effect| {
        effect
            .skill_types
            .iter()
            .any(|t| t == "Triggered" || t == "InbuiltTrigger")
    }) {
        return Vec::new();
    }

    let mut mods = trigger_cooldown_modifiers(main_skill);

    // The in-group trigger source skill → sub-calculation statistics →
    // TriggerSourceRate + source hit folded in.
    if let Some(stats) = in_group_trigger_source_stats(
        ctx,
        data,
        gem_level_bonuses,
        group,
        group_index,
        main_skill_id,
    ) {
        push_source_stat_mods(&mut mods, &stats, true, false);
    }

    mods
}

/// An inbuilt trigger and its skill share one base cooldown.
fn trigger_cooldown_modifiers(skill: &ResolvedSkillLevel) -> Vec<Modifier> {
    let Some(cd) = skill.cooldown_s.filter(|&seconds| seconds > 0.0) else {
        return Vec::new();
    };
    vec![
        mk_trigger_mod(
            "TriggeredSkillCooldown",
            cd,
            "triggered skill base cooldown",
        ),
        mk_trigger_mod("TriggerCooldownBase", cd, "trigger base cooldown"),
    ]
}

/// The game's stat for the Energy a meta gem gains from a critical hit, in
/// hundredths of Energy per Power of the enemy.
const CENTIENERGY_PER_POWER_ON_CRIT: &str =
    "cast_on_crit_gain_X_centienergy_per_monster_power_on_crit";
/// The stat of a meta gem's support half that sets how much Energy it holds:
/// one per this many milliseconds of its spells' cast time.
const MS_OF_CAST_TIME_PER_ENERGY: &str =
    "generic_ongoing_trigger_1_maximum_energy_per_Xms_total_cast_time";
/// What a spell adds to its own total cast time.
const ADDED_TOTAL_CAST_TIME_MS: &str = "total_cast_time_+_ms";
/// The meta gem's own increase to the Energy it gains, by gem level.
const ENERGY_GENERATED_PCT: &str = "energy_generated_+%";
/// Channelling has a separate continuous-gain model, rather than an event rate.
const CHANNEL_ENERGY_PER_SECOND: &str =
    "cast_while_channelling_gain_X_energy_per_second_while_channelling";
/// How many of the character's skills are calculated as possible sources.
/// Each costs a calculation; they are taken fastest first.
const MAX_ENERGY_SOURCES: usize = 6;

/// The modifiers `calc::energy` reads for a main skill that sits in a meta gem
/// filled by skill or external events: capacity, consumption, gain, and the
/// character's source skills. Disabled on the reference basis.
///
/// `None` when the main skill is not such a spell. Unmodelled meta gems keep
/// their hit damage, with no event rate and an explicit limit.
fn energy_trigger_modifiers<S: TriggerSubCalc>(
    ctx: &mut TriggerCtx<'_, S>,
    data: &dyn TriggerEnv,
    gem_level_bonuses: &[crate::skill_env::GemPropertyBonus],
    group: &EnabledGroup<'_>,
    main_skill_id: &str,
) -> Option<Vec<Modifier>> {
    use pobr_calc::calc::energy;

    let stat_of = |gem: &GemInput, effect_id: &str, stat: &str| {
        energy_stat(data, gem_level_bonuses, gem, effect_id, stat)
    };

    // The spells a meta gem triggers are the ones its support half supports.
    let (meta, ms_per_energy) = group.gems.iter().find_map(|gem| {
        let support_half = triggering_half(data, gem_level_bonuses, group, gem, main_skill_id)?;
        let ms_per_energy = stat_of(gem, support_half, MS_OF_CAST_TIME_PER_ENERGY);
        // Reference calculations retain the original meta-gem eligibility.
        if !ctx.energy_triggers {
            let effect = data.effect(&gem.skill_id)?;
            if ms_per_energy.is_none()
                || !effect
                    .skill_types
                    .iter()
                    .any(|kind| kind == "GeneratesEnergy")
                || !effect
                    .skill_types
                    .iter()
                    .any(|kind| kind == "Triggers" || kind == "TriggersOtherSkill")
            {
                return None;
            }
        }
        Some((gem, ms_per_energy))
    })?;
    let crit = stat_of(meta, &meta.skill_id, CENTIENERGY_PER_POWER_ON_CRIT);
    if !ctx.energy_triggers {
        // Preserve the pre-energy path on the reference basis, including its
        // existing trigger-config recognition for Spellslinger.
        return crit.map(|_| Vec::new());
    }
    let mut gains = Vec::new();
    for (stat, name, divisor) in [
        (
            CENTIENERGY_PER_POWER_ON_CRIT,
            energy::ENERGY_PER_POWER_ON_CRIT,
            100.0,
        ),
        (
            "cast_on_block_gain_X_centienergy_on_block",
            energy::ENERGY_PER_BLOCK,
            100.0,
        ),
        (
            "cast_on_dodge_roll_gain_X_centienergy_per_unit_travelled_while_dodge_rolling",
            energy::ENERGY_PER_DODGE_METRE,
            100.0,
        ),
        (
            "spellslinger_invocation_gain_X_centienergy_per_10ms_base_cast_time",
            energy::ENERGY_PER_CAST_MS,
            1000.0,
        ),
        (
            "cast_on_ignite_gain_X_centienergy_per_monster_power_on_ignite",
            energy::ENERGY_PER_IGNITE_POWER,
            100.0,
        ),
        (
            "cast_on_shock_gain_X_centienergy_per_monster_power_on_shock",
            energy::ENERGY_PER_SHOCK_POWER,
            100.0,
        ),
        (
            "cast_on_freeze_gain_X_centienergy_per_monster_power_on_freeze",
            energy::ENERGY_PER_FREEZE_POWER,
            100.0,
        ),
        (
            "elemental_invocation_gain_X_centienergy_per_monster_power_on_ignite",
            energy::ENERGY_PER_IGNITE_POWER,
            100.0,
        ),
        (
            "elemental_invocation_gain_X_centienergy_per_monster_power_on_shock",
            energy::ENERGY_PER_SHOCK_POWER,
            100.0,
        ),
        (
            "elemental_invocation_gain_X_centienergy_per_monster_power_on_freeze",
            energy::ENERGY_PER_FREEZE_POWER,
            100.0,
        ),
    ] {
        if let Some(value) = stat_of(meta, &meta.skill_id, stat) {
            gains.push(mk_trigger_mod(name, value / divisor, stat));
        }
    }
    if let Some(value) = stat_of(
        meta,
        &meta.skill_id,
        "cast_on_minion_death_gain_1_energy_per_X_minion_relative_defensiveness_%",
    ) && value > 0.0
    {
        gains.push(mk_trigger_mod(
            energy::ENERGY_PER_MINION_POWER,
            100.0 / value,
            "Energy from the killed minion's Power",
        ));
    }
    let Some(ms_per_energy) = ms_per_energy.filter(|_| !gains.is_empty()) else {
        let stats = energy_stats(data, gem_level_bonuses, meta, &meta.skill_id);
        let mut gain_stats: Vec<_> = stats
            .all()
            .filter(|stat| is_energy_gain_stat(&stat.stat))
            .map(|stat| stat.stat.as_str())
            .collect();
        gain_stats.sort_unstable();
        gain_stats.dedup();
        let gain_stats = if gain_stats.is_empty() {
            "unknown Energy gain stat".to_string()
        } else {
            gain_stats.join(", ")
        };
        ctx.limits.push(format!(
            "MetaTrigger:{}:stat={gain_stats}:host={main_skill_id}: Energy trigger event rate is not modelled",
            meta.skill_id,
        ));
        return Some(vec![mk_trigger_flag(
            pobr_calc::calc::trigger::EVENT_RATE_UNMODELLED,
            "meta gem Energy trigger event rate is not modelled",
        )]);
    };
    let spellslinger = gains
        .iter()
        .any(|m| m.name.as_str() == energy::ENERGY_PER_CAST_MS);
    let dodge_roll = gains
        .iter()
        .any(|m| m.name.as_str() == energy::ENERGY_PER_DODGE_METRE);
    let external = gains.iter().any(|m| {
        matches!(
            m.name.as_str(),
            energy::ENERGY_PER_BLOCK
                | energy::ENERGY_PER_MINION_POWER
                | energy::ENERGY_PER_DODGE_METRE
        )
    });
    let triggered =
        |skill_id: &str| triggering_half(data, gem_level_bonuses, group, meta, skill_id).is_some();
    let spells: Vec<energy::SocketedSpell> = group
        .gems
        .iter()
        .filter(|gem| {
            data.effect(&gem.skill_id)
                .is_some_and(|effect| !effect.is_support)
                && triggered(&gem.skill_id)
        })
        .map(|gem| energy::SocketedSpell {
            cast_time_ms: data
                .effect(&gem.skill_id)
                .and_then(|effect| effect.cast_time)
                .map_or_default(f64::from),
            added_total_cast_time_ms: stat_of(gem, &gem.skill_id, ADDED_TOTAL_CAST_TIME_MS)
                .unwrap_or(0.0),
        })
        .collect();

    let cost = energy::maximum_energy(&spells, ms_per_energy);
    let capacity = stat_of(
        meta,
        &meta.skill_id,
        "generic_ongoing_trigger_maximum_energy",
    );
    let mut mods = gains;
    if dodge_roll {
        let base_decimetres: f64 = data
            .effect_stats("DodgeRollPlayer", 1, 0, None)
            .all()
            .filter(|stat| stat.stat == "dodge_roll_base_travel_distance")
            .map(|stat| stat.value)
            .sum();
        if base_decimetres > 0.0 {
            mods.push(mk_trigger_mod(
                energy::DODGE_ROLL_DISTANCE,
                base_decimetres / 10.0,
                "dodge_roll_base_travel_distance",
            ));
        }
    }
    mods.push(mk_trigger_mod(
        energy::MAXIMUM_ENERGY,
        capacity.unwrap_or(cost),
        "maximum Energy of the meta gem",
    ));
    mods.push(mk_trigger_mod(
        energy::ENERGY_COST,
        cost,
        "Energy consumed by the socketed spells",
    ));
    if capacity.is_some()
        && let Some(effect) = data.effect(&meta.skill_id)
        && effect.skill_types.iter().any(|ty| ty == "Invocation")
    {
        // These ActiveSkills.Description rows say the socketed spells can
        // trigger multiple times in one activation if enough Energy is stored.
        if matches!(
            effect.active_skill.as_deref(),
            Some(
                "barrier_invocation"
                    | "elemental_invocation"
                    | "reapers_invocation"
                    | "spellslinger_invocation"
            )
        ) {
            mods.push(mk_trigger_flag(
                energy::INVOCATION_CAN_REPEAT,
                "Invocation can trigger multiple times per activation",
            ));
        }
        let level = resolve_skill_level(
            data.as_skill_level(),
            &meta.skill_id,
            meta.gem_level,
            meta.stat_set_index,
        );
        if let Some(cooldown) = level.and_then(|level| level.cooldown_s) {
            mods.push(mk_trigger_mod(
                energy::INVOCATION_COOLDOWN,
                cooldown,
                "Invocation cooldown",
            ));
        }
    }
    if let Some(increase) = stat_of(meta, &meta.skill_id, ENERGY_GENERATED_PCT)
        && increase != 0.0
    {
        let mut increased = mk_trigger_mod(
            energy::ENERGY_GENERATED,
            increase,
            "increased Energy gained, by the meta gem's level",
        );
        increased.mod_type = ModType::Inc;
        mods.push(increased);
    }

    // Energy supports apply to the meta gem, not to its socketed payload.
    for support in
        crate::skill_env::buff_specs::group_judgement(group, data.as_buff_env(), &meta.skill_id)
            .compatible
    {
        let gem = &group.gems[support.gem_index];
        for (stat, name, kind) in [
            (ENERGY_GENERATED_PCT, energy::ENERGY_GENERATED, ModType::Inc),
            (
                "trigger_skills_refund_half_energy_spent_chance_%",
                energy::REFUND_HALF_CHANCE,
                ModType::Base,
            ),
        ] {
            if let Some(value) = stat_of(gem, &support.effect_id, stat) {
                let mut modifier =
                    mk_trigger_mod(name, value, stat).with_source(&support.effect_id);
                modifier.mod_type = kind;
                mods.push(modifier);
            }
        }
    }

    if external {
        return Some(mods);
    }
    // The character's other skills, as sources of Energy events. A spell
    // a meta gem triggers is not one: what a gem triggers gives no Energy.
    let groups = ctx.groups;
    let mut candidates: Vec<(usize, usize, String, f64, f64)> = Vec::new();
    let mut index = 0;
    groups.for_each_enabled_group(&mut |other| {
        let other_index = index;
        index += 1;
        // Filter before ranking/truncation, preserving the enabled-group index
        // used by sub-calculation. Other-set skills are not event sources here.
        if !other.active_in_weapon_set {
            return;
        }
        for (gem_index, gem) in other.gems.iter().enumerate() {
            let by_hand = data.effect(&gem.skill_id).is_some_and(|effect| {
                if spellslinger {
                    can_be_trigger_source(effect)
                        && effect.skill_types.iter().any(|kind| kind == "Spell")
                        && !effect.skill_types.iter().any(|kind| {
                            matches!(kind.as_str(), "Meta" | "Persistent" | "SummonsTotem")
                        })
                } else {
                    hits_by_hand(effect)
                }
            }) && !other.gems.iter().any(|meta| {
                triggering_half(data, gem_level_bonuses, &other, meta, &gem.skill_id).is_some()
            });
            if !by_hand {
                continue;
            }
            let rate = base_rate_of(ctx, data, gem_level_bonuses, &other, gem).unwrap_or(0.0);
            let cast_time = data
                .effect(&gem.skill_id)
                .and_then(|effect| effect.cast_time)
                .map_or_default(f64::from)
                + 2.0 * stat_of(gem, &gem.skill_id, ADDED_TOTAL_CAST_TIME_MS).unwrap_or(0.0);
            candidates.push((
                other_index,
                gem_index,
                gem.skill_id.clone(),
                rate,
                cast_time,
            ));
        }
    });
    candidates.sort_by(|a, b| b.3.total_cmp(&a.3));
    candidates.truncate(MAX_ENERGY_SOURCES);
    for (source_group, gem_index, skill_id, _, cast_time) in candidates {
        let Some(stats) = ctx.sub_calc.source_stats(source_group, gem_index) else {
            continue;
        };
        let value = |name: &str, value: f64| Modifier::number(name, ModType::Base, value);
        let mut source =
            mk_trigger_mod(energy::ENERGY_SOURCE, 0.0, "a skill that can fill the gem");
        source.mod_type = ModType::List;
        source.value = ModValue::NestedMods(vec![
            value(
                energy::SOURCE_RATE,
                if spellslinger {
                    stats.use_rate
                } else if crit.is_some() {
                    stats.action_rate
                } else {
                    stats.hit_rate
                },
            ),
            value(energy::SOURCE_HIT_CHANCE, stats.hit_chance),
            value(energy::SOURCE_CRIT_CHANCE, stats.crit_chance),
            value(energy::SOURCE_CRIT_DAMAGE, stats.crit_hit_damage),
            value(energy::SOURCE_CAST_TIME, cast_time),
            value(energy::SOURCE_IGNITE_CHANCE, stats.ailments.ignite_chance),
            value(energy::SOURCE_IGNITE_DAMAGE, stats.ailments.ignite_damage),
            value(energy::SOURCE_SHOCK_CHANCE, stats.ailments.shock_chance),
            value(energy::SOURCE_FREEZE_CHANCE, stats.ailments.freeze_chance),
        ]);
        mods.push(source.with_source(skill_id));
    }
    Some(mods)
}

fn energy_stat(
    data: &dyn TriggerEnv,
    gem_level_bonuses: &[crate::skill_env::GemPropertyBonus],
    gem: &GemInput,
    effect_id: &str,
    stat: &str,
) -> Option<f64> {
    energy_stats(data, gem_level_bonuses, gem, effect_id)
        .all()
        .filter(|entry| entry.stat == stat)
        .map(|entry| entry.value)
        .reduce(|sum, value| sum + value)
}

fn energy_stats(
    data: &dyn TriggerEnv,
    gem_level_bonuses: &[crate::skill_env::GemPropertyBonus],
    gem: &GemInput,
    effect_id: &str,
) -> crate::skill_env::EffectStats {
    let level = gem
        .gem_level
        .saturating_add(gem.global_levels(gem_level_bonuses, data.as_gem_property()));
    let set_index = gem.stat_set_index_for_exact(effect_id);
    data.effect_stats(effect_id, level, gem.quality, set_index)
}

/// Time from an empty Energy bar to the first CWC trigger. This display
/// does not change the selected spell's existing throughput model.
fn channel_energy_modifiers(
    data: &dyn TriggerEnv,
    bonuses: &[crate::skill_env::GemPropertyBonus],
    group: &EnabledGroup<'_>,
    main_skill_id: &str,
) -> Vec<Modifier> {
    use pobr_calc::calc::energy;
    let stat = |gem: &GemInput, effect: &str, id: &str| energy_stat(data, bonuses, gem, effect, id);
    // Game stat: CWC gains 60 Energy per second while channelling.
    let Some((meta, gain, ms)) = group.gems.iter().find_map(|gem| {
        let half = supporting_half(data, group, &gem.skill_id, main_skill_id)?;
        Some((
            gem,
            stat(gem, &gem.skill_id, CHANNEL_ENERGY_PER_SECOND)?,
            stat(gem, half, MS_OF_CAST_TIME_PER_ENERGY)?,
        ))
    }) else {
        return Vec::new();
    };
    let spells: Vec<_> = group
        .gems
        .iter()
        .filter(|gem| {
            data.effect(&gem.skill_id)
                .is_some_and(|effect| !effect.is_support)
                && supporting_half(data, group, &meta.skill_id, &gem.skill_id).is_some()
        })
        .map(|gem| energy::SocketedSpell {
            cast_time_ms: data
                .effect(&gem.skill_id)
                .and_then(|effect| effect.cast_time)
                .map_or_default(f64::from),
            added_total_cast_time_ms: stat(gem, &gem.skill_id, ADDED_TOTAL_CAST_TIME_MS)
                .unwrap_or(0.0),
        })
        .collect();
    let mut mods = vec![
        mk_trigger_mod(
            "ChannelTriggerMaximumEnergy",
            energy::maximum_energy(&spells, ms),
            "maximum Energy of the channelling meta gem",
        ),
        mk_trigger_mod(
            "ChannelTriggerEnergyPerSecond",
            gain,
            "Energy gained per second while channelling",
        ),
    ];
    if let Some(increase) = stat(meta, &meta.skill_id, ENERGY_GENERATED_PCT) {
        let mut modifier = mk_trigger_mod(
            "ChannelTriggerEnergyGenerated",
            increase,
            "channelling meta gem Energy gain",
        );
        modifier.mod_type = ModType::Inc;
        mods.push(modifier);
    }
    mods
}

/// The compatible support half through which `meta` triggers `skill_id` using
/// Energy from events. Continuous channelling gain keeps its separate model.
fn triggering_half<'a>(
    data: &'a dyn TriggerEnv,
    bonuses: &[crate::skill_env::GemPropertyBonus],
    group: &EnabledGroup<'_>,
    meta: &GemInput,
    skill_id: &str,
) -> Option<&'a str> {
    let effect = data.effect(&meta.skill_id)?;
    let has = |kind| effect.skill_types.iter().any(|ty| ty == kind);
    if !has("Meta") || meta.skill_id == skill_id {
        return None;
    }
    let half = supporting_half(data, group, &meta.skill_id, skill_id)?;
    if !has("Triggers")
        && !has("TriggersOtherSkill")
        && !energy_stats(data, bonuses, meta, half)
            .all()
            .any(|stat| stat.stat.starts_with("triggered_by_"))
    {
        return None;
    }
    let stats = energy_stats(data, bonuses, meta, &meta.skill_id);
    // Meta + Triggers also describes non-Energy gems such as Called Shots.
    // CWC's continuous gain is handled by channel_energy_modifiers.
    if stats
        .all()
        .any(|stat| stat.stat == CHANNEL_ENERGY_PER_SECOND)
        || !has("GeneratesEnergy") && !stats.all().any(|stat| is_energy_gain_stat(&stat.stat))
    {
        return None;
    }
    Some(half)
}

fn is_energy_gain_stat(stat: &str) -> bool {
    stat.contains("_gain_") && stat.contains("energy")
}

fn supporting_half<'a>(
    data: &'a dyn TriggerEnv,
    group: &EnabledGroup<'_>,
    meta_id: &str,
    skill_id: &str,
) -> Option<&'a str> {
    if meta_id == skill_id {
        return None;
    }
    let supports =
        crate::skill_env::buff_specs::group_judgement(group, data.as_buff_env(), skill_id);
    data.additional_effects(meta_id)
        .iter()
        .map(String::as_str)
        .find(|half| {
            supports
                .compatible
                .iter()
                .any(|support| support.effect_id == *half)
        })
}

/// A granted event cannot supply another trigger's rate, even when it
/// lacks the Triggered type and has a base use time.
fn can_be_trigger_source(effect: &pobr_data::catalog::GrantedEffectDef) -> bool {
    !effect.is_support
        && !effect.skill_types.iter().any(|kind| {
            matches!(
                kind.as_str(),
                "Triggered" | "InbuiltTrigger" | "SkillGrantedBySupport"
            )
        })
}

/// A skill the character uses itself and hits with: not a support, not
/// something another skill triggers, not a persistent effect, minion or totem.
fn hits_by_hand(effect: &pobr_data::catalog::GrantedEffectDef) -> bool {
    let has = |wanted: &str| effect.skill_types.iter().any(|kind| kind == wanted);
    can_be_trigger_source(effect)
        && (has("Attack") || has("Damage") || has("Hit"))
        && ![
            "Meta",
            "Persistent",
            "Minion",
            "CreatesMinion",
            "SummonsTotem",
        ]
        .iter()
        .any(|kind| has(kind))
}

/// Source statistics injection (contract 4's transport surface): rate is always
/// injected; hit/crit are injected as percentages per the chain's semantics.
pub fn push_source_stat_mods(
    mods: &mut Vec<Modifier>,
    stats: &TriggerSourceStats,
    fold_hit: bool,
    fold_crit: bool,
) {
    mods.push(mk_trigger_mod(
        "TriggerSourceRate",
        stats.action_rate,
        "trigger source effective rate (sub-calculated)",
    ));
    if fold_hit && stats.hit_chance > 0.0 {
        mods.push(mk_trigger_mod(
            "TriggerSourceHitChance",
            stats.hit_chance * 100.0,
            "trigger source hit chance",
        ));
    }
    if fold_crit && stats.crit_chance > 0.0 {
        mods.push(mk_trigger_mod(
            "TriggerSourceCritChance",
            stats.crit_chance * 100.0,
            "trigger source crit chance",
        ));
    }
}

/// Data-driven trigger wiring: on a recognition match, returns the injected mods
/// (`Some(vec![])` = recognized but the `requires_condition` gate isn't satisfied,
/// matching vendor's disable); returns `None` on no match (falls through to path 2).
fn config_trigger_modifiers<S: TriggerSubCalc>(
    ctx: &mut TriggerCtx<'_, S>,
    data: &dyn TriggerEnv,
    gem_level_bonuses: &[crate::skill_env::GemPropertyBonus],
    main_skill: &ResolvedSkillLevel,
    group: &EnabledGroup<'_>,
    group_index: Option<usize>,
    main_skill_id: &str,
) -> Option<Vec<Modifier>> {
    let recognized = recognize_trigger_config(data, group, main_skill_id)?;
    let config = recognized.config;

    // The requires_condition gate (matching vendor's `modDB:Flag(nil, "Condition:X")`,
    // e.g. The Hidden Blade needs Phasing, Cast on Melee Kill needs KilledRecently;
    // when unsatisfied, vendor sets disable / degrades to self-cast).
    if let Some(cond_name) = &config.requires_condition
        && !(ctx.condition)(cond_name)
    {
        return Some(Vec::new());
    }

    let mut mods = vec![mk_trigger_flag(
        "SkillIsTriggered",
        "trigger relation recognized (trigger_configs)",
    )];

    // Triggered skill's cooldown.
    if let Some(cd) = main_skill.cooldown_s
        && cd > 0.0
    {
        mods.push(mk_trigger_mod(
            "TriggeredSkillCooldown",
            cd,
            "triggered skill base cooldown",
        ));
    }
    // Trigger cooldown: entry override value > the trigger gem's own cooldown > the
    // triggered skill's cooldown.
    let trigger_gem_cd = recognized.trigger_gem_index.and_then(|idx| {
        let gem = &group.gems[idx];
        resolve_source_level(ctx, data, gem_level_bonuses, group, gem)
            .and_then(|resolved| resolved.cooldown_s)
    });
    if let Some(cd) = config
        .cooldown_override_s
        .or(trigger_gem_cd)
        .or(main_skill.cooldown_s)
        && cd > 0.0
    {
        mods.push(mk_trigger_mod(
            "TriggerCooldownBase",
            cd,
            "trigger base cooldown",
        ));
    }
    // Rate cap override (matching vendor's `skillData.triggerRateCapOverride`, e.g.
    // Hidden Blade's 2/s).
    if let Some(cap) = config.trigger_rate_cap_override
        && cap > 0.0
    {
        mods.push(mk_trigger_mod(
            "TriggerRateCapOverride",
            cap,
            "trigger rate cap override",
        ));
    }

    // global / source = self: doesn't depend on a source skill's rate (matching
    // vendor's `EffectiveSourceRate = TriggerRateCap`).
    if config.global_trigger || config.source_is_self {
        mods.push(mk_trigger_flag(
            "TriggerSourceGlobal",
            "global trigger (source rate = rate cap)",
        ));
        return Some(mods);
    }

    if config.trigger_on_crit {
        mods.push(mk_trigger_flag(
            "TriggerOnCrit",
            "trigger chance folds source crit chance",
        ));
    }

    // Source skill: the group's non-triggered damaging skill matching the restricted
    // predicate (the one with the highest base rate, matching PoB2's findTriggerSkill
    // highest-APS) → sub-calculation fetches post-calculation statistics; falls back
    // to the base `1/use_time` when the sub-calculation is unavailable.
    if let Some((source_idx, base_rate)) = find_trigger_source_gem(
        ctx,
        data,
        gem_level_bonuses,
        group,
        main_skill_id,
        &recognized,
    ) {
        let stats =
            source_stats_for(ctx, group_index, group, source_idx, main_skill_id).or_else(|| {
                Some(TriggerSourceStats {
                    action_rate: base_rate,
                    ..Default::default()
                })
            });
        if let Some(stats) = stats {
            // The triggerOnUse chain doesn't fold hit/crit (matching vendor :721's
            // `not config.triggerOnUse`).
            let fold_hit = !config.trigger_on_use;
            let fold_crit = config.trigger_on_crit;
            push_source_stat_mods(&mut mods, &stats, fold_hit, fold_crit);
        }
    }

    Some(mods)
}

/// Recognizes a trigger relation (PoBR's projection of the four-level key, keyed by
/// `match_effect_ids`): checks the main skill itself first (a skill-kind key), then
/// scans the rest of the group's gems (a triggeredBy / unique trigger).
pub fn recognize_trigger_config<'a>(
    data: &'a dyn TriggerEnv,
    group: &'a EnabledGroup<'a>,
    main_skill_id: &str,
) -> Option<RecognizedTrigger<'a>> {
    // A meta gem can trigger the host, never its support's additional effects.
    // This also keeps the host's Triggered type off proxies and minions.
    if data.effect(main_skill_id).is_some_and(|effect| {
        effect
            .skill_types
            .iter()
            .any(|kind| kind == "SkillGrantedBySupport")
    }) {
        return None;
    }
    if let Some(config) = data.trigger_config(main_skill_id) {
        return Some(RecognizedTrigger {
            config,
            trigger_gem_index: None,
        });
    }
    for (idx, gem) in group.gems.iter().enumerate() {
        if gem.skill_id == main_skill_id {
            continue;
        }
        if let Some(config) = data.trigger_config(&gem.skill_id) {
            return Some(RecognizedTrigger {
                config,
                trigger_gem_index: Some(idx),
            });
        }
    }
    None
}

/// Whether `main_skill_id` is socketed in and supported by an `Invocation` meta
/// gem in `group`.
pub fn is_invoked_by_meta(
    data: &dyn TriggerEnv,
    group: &EnabledGroup<'_>,
    main_skill_id: &str,
) -> bool {
    group.gems.iter().any(|meta| {
        data.effect(&meta.skill_id)
            .is_some_and(|effect| effect.skill_types.iter().any(|ty| ty == "Invocation"))
            && supporting_half(data, group, &meta.skill_id, main_skill_id).is_some()
    })
}

/// Selects the trigger source gem within the group (matching vendor's
/// `findTriggerSkill` same-socket semantics + the restricted predicate filter):
/// non-support, non-triggered, a damaging skill, ≠ the main skill, ≠ the trigger gem,
/// and passes `source_skill_cond`; among multiple candidates, takes the one with the
/// highest base rate (`1/use_time`). Returns `(gem_index, base_rate)`.
fn find_trigger_source_gem<S: TriggerSubCalc>(
    ctx: &mut TriggerCtx<'_, S>,
    data: &dyn TriggerEnv,
    gem_level_bonuses: &[crate::skill_env::GemPropertyBonus],
    group: &EnabledGroup<'_>,
    main_skill_id: &str,
    recognized: &RecognizedTrigger<'_>,
) -> Option<(usize, f64)> {
    let mut best: Option<(usize, f64)> = None;
    for (idx, gem) in group.gems.iter().enumerate() {
        if gem.skill_id == main_skill_id {
            continue;
        }
        if let Some(trigger_idx) = recognized.trigger_gem_index
            && idx == trigger_idx
        {
            continue;
        }
        let Some(effect) = data.effect(&gem.skill_id) else {
            continue;
        };
        if !can_be_trigger_source(effect) || !is_damage_skill(effect) {
            continue;
        }
        if let Some(cond) = &recognized.config.source_skill_cond
            && !source_cond_matches(
                ctx.equipment,
                data.as_source_cond(),
                &effect.skill_types,
                cond,
            )
        {
            continue;
        }
        let Some(rate) = base_rate_of(ctx, data, gem_level_bonuses, group, gem) else {
            continue;
        };
        if best.is_none_or(|(_, b)| rate > b) {
            best = Some((idx, rate));
        }
    }
    best
}

/// Evaluates the restricted predicate (three fields: any_skill_types / all_mod_flags /
/// not_skill_types). Mod flags are approximated by the main-hand weapon's type bits
/// (`weapon_types` table's flag + one_hand) — the skill cfg flags' weapon bits are
/// themselves derived from the main-hand weapon (matching vendor's skillCfg.flags source).
/// The lookup surface [`source_cond_matches`] needs.
pub trait SourceCondLookup: BaseItemLookup + WeaponTypeLookup {}
impl<T: BaseItemLookup + WeaponTypeLookup> SourceCondLookup for T {}

pub fn source_cond_matches(
    equipment: &dyn EquipmentView,
    data: &dyn SourceCondLookup,
    skill_types: &[String],
    cond: &pobr_data::catalog::TriggerSkillCondDef,
) -> bool {
    if !cond.any_skill_types.is_empty()
        && !cond.any_skill_types.iter().any(|t| skill_types.contains(t))
    {
        return false;
    }
    if cond.not_skill_types.iter().any(|t| skill_types.contains(t)) {
        return false;
    }
    if !cond.all_mod_flags.is_empty() {
        let Some(weapon) = equipment
            .item(EquipmentSlot::Weapon1)
            .and_then(|item| data.base_item(&item.base.to_string()))
            .and_then(|def| data.weapon_type_info(&def.item_class))
        else {
            return false;
        };
        for flag in &cond.all_mod_flags {
            let matched = match flag.as_str() {
                "Weapon1H" => weapon.one_hand,
                "Weapon2H" => !weapon.one_hand,
                other => weapon.flag == other,
            };
            if !matched {
                return false;
            }
        }
    }
    true
}

/// Resolves a gem's effective level + parameters (gem level + global `+N to Level`
/// bonuses + support-granted levels → `resolve_skill_level`).
fn resolve_source_level<S: TriggerSubCalc>(
    ctx: &mut TriggerCtx<'_, S>,
    data: &dyn TriggerEnv,
    gem_level_bonuses: &[crate::skill_env::GemPropertyBonus],
    group: &EnabledGroup<'_>,
    gem: &GemInput,
) -> Option<ResolvedSkillLevel> {
    let judgements =
        crate::skill_env::buff_specs::gem_judgements(group, data.as_buff_env(), &gem.skill_id);
    let bonus = gem
        .global_levels(gem_level_bonuses, data.as_gem_property())
        .saturating_add(crate::skill_env::support_granted_gem_levels(
            &judgements,
            group.gems,
            data.as_buff_env(),
        ));
    let _ = ctx;
    resolve_skill_level(
        data.as_skill_level(),
        &gem.skill_id,
        gem.gem_level.saturating_add(bonus),
        gem.stat_set_index,
    )
}

/// The source gem's base rate (used both as the sub-calculation fallback and the
/// candidate sort key): `1/use_time`; when an attack skill has no use_time of its own,
/// takes the weapon base attack speed (including attackSpeedMultiplier, sourced the
/// same way as the main assembly path `weapon_contribution` — vendor's attack source
/// rate is determined by the weapon in the first place).
fn base_rate_of<S: TriggerSubCalc>(
    ctx: &mut TriggerCtx<'_, S>,
    data: &dyn TriggerEnv,
    gem_level_bonuses: &[crate::skill_env::GemPropertyBonus],
    group: &EnabledGroup<'_>,
    gem: &GemInput,
) -> Option<f64> {
    let resolved = resolve_source_level(ctx, data, gem_level_bonuses, group, gem)?;
    if let Some(use_time) = resolved.use_time_s
        && use_time > 0.0
    {
        return Some(1.0 / use_time);
    }
    let weapon = weapon_contribution(
        ctx.equipment,
        data.as_weapon(),
        ctx.class_name,
        &gem.skill_id,
        &resolved,
    )?;
    if weapon.attack_rate <= 0.0 {
        return None;
    }
    let asm = resolved
        .attack_speed_multiplier
        .map_or(1.0, |m| 1.0 + m / 100.0);
    Some(weapon.attack_rate * asm)
}

/// The source skill's full sub-calculation statistics: delegates to the
/// [`TriggerSubCalc`] callback (the orchestrator clones the build + points the
/// selection at the source gem + runs a one-level-deep `calculate_with_context`).
/// `source_idx` = the source gem's index in `group.gems`.
fn source_stats_for<S: TriggerSubCalc>(
    ctx: &mut TriggerCtx<'_, S>,
    group_index: Option<usize>,
    group: &EnabledGroup<'_>,
    source_idx: usize,
    main_skill_id: &str,
) -> Option<TriggerSourceStats> {
    let source_gem = &group.gems[source_idx];
    if source_gem.skill_id == main_skill_id {
        // Trigger cycle (the source skill is also the triggered skill): falls back to
        // base use_time semantics.
        return None;
    }
    if ctx.is_trigger_source {
        return None;
    }
    // `group_index` = the group's index in the build's enabled-group enumeration;
    // `None` (a detached/test group not in the build) = no sub-calculation (the caller
    // falls back to the base `1/use_time`).
    let group_index = group_index?;
    // The implementor maps `source_idx` back to the concrete group's gem and derives
    // its complete active-effect ordinal, including preceding additional effects.
    ctx.sub_calc.source_stats(group_index, source_idx)
}

/// Built-in trigger's in-group source skill statistics: selects the highest-base-rate
/// candidate per the existing candidate rule (non-support, non-triggered, damaging
/// skill, ≠ main skill), then fetches **post-calculation** statistics via
/// sub-calculation; falls back to the base `1/use_time` when the sub-calculation is
/// unavailable.
fn in_group_trigger_source_stats<S: TriggerSubCalc>(
    ctx: &mut TriggerCtx<'_, S>,
    data: &dyn TriggerEnv,
    gem_level_bonuses: &[crate::skill_env::GemPropertyBonus],
    group: &EnabledGroup<'_>,
    group_index: Option<usize>,
    main_skill_id: &str,
) -> Option<TriggerSourceStats> {
    let mut best: Option<(usize, f64)> = None;
    for (idx, gem) in group.gems.iter().enumerate() {
        if gem.skill_id == main_skill_id {
            continue;
        }
        let Some(effect) = data.effect(&gem.skill_id) else {
            continue;
        };
        if !can_be_trigger_source(effect) || !is_damage_skill(effect) {
            continue;
        }
        let Some(rate) = base_rate_of(ctx, data, gem_level_bonuses, group, gem) else {
            continue;
        };
        if best.is_none_or(|(_, b)| rate > b) {
            best = Some((idx, rate));
        }
    }
    let (source_idx, base_rate) = best?;
    Some(
        source_stats_for(ctx, group_index, group, source_idx, main_skill_id).unwrap_or(
            TriggerSourceStats {
                action_rate: base_rate,
                ..Default::default()
            },
        ),
    )
}
