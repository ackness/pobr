//! Resolve build inputs before constructing the calculation session.

use pobr_calc::CalcConfig;
use pobr_calc::calc::MinimalInput;
use pobr_data::item::EquipmentSlot;
use pobr_data::modifier::{ModFlags, ModType};
use pobr_data::monster::EnemyTier;
use pobr_data::skill::SkillTypes;
use pobr_rules::rules::skill_stats::CONSUME_HEAT_STAT;

use super::DataOrchestratorOptions;
use super::conditions::{apply_condition_implications, build_has_companion_skill};
use super::conditions::{
    attacks_with_weapon, combat_conditions, damage_keywords, main_hand_offhand_is_shield,
    skill_type_flags, weapon_cfg_flags, weapon_type_conditions, weapon_type_info,
};
use crate::build::{Build, SocketGroup};
use crate::build_data::{BuildData, ResolvedSkillLevel};
use crate::support::judge_group_supports_with_weapons;
use pobr_data::catalog::GrantedEffectDef;

use super::item::weapon::{
    WeaponContribution, dual_wield_off_hand_contribution, weapon_contribution,
};
use super::selection_memo::SelectionScope;
use super::skill::resolve::{MainSelection, resolve_main_selection};
use super::skill::triggers::recognize_trigger_config;

pub(super) struct ResolvedMainSkill<'a> {
    pub main_skill: Option<(ResolvedSkillLevel, &'a SocketGroup, &'a str)>,
    pub is_event: bool,
    pub main_stat_set_index: Option<u32>,
    pub main_effect: Option<&'a GrantedEffectDef>,
    pub main_skill_types: Vec<String>,
    pub skill_flags: ModFlags,
    pub skill_type_bits: SkillTypes,
    /// The support gems connected to the main skill, counted by colour: red,
    /// green, blue.
    pub connected_supports: [u32; 3],
    /// Whether the selected main skill is socketed into and used by Summon
    /// Squire (`SquireCompanionSupport`), not by the player character.
    pub used_by_squire: bool,
}

impl ResolvedMainSkill<'_> {
    pub(super) fn can_consume_heat(&self, cfg: &CalcConfig) -> bool {
        cfg.flags.intersects(ModFlags::CROSSBOW)
            && self.main_skill.as_ref().is_some_and(|(skill, group, id)| {
                group.enabled
                    && matches!(
                        *id,
                        "ExplosiveGrenadePlayer" | "ClusterGrenadePlayer" | "IncendiaryShotPlayer"
                    )
                    // The active skill descriptions identify the mini grenades and the
                    // cone as damage from the same use. Their stat sets inherit the
                    // primary set's consume stat, with no separate cost of their own.
                    && skill
                        .base_damage
                        .iter()
                        .any(|stat| stat.stat == CONSUME_HEAT_STAT && stat.value > 0.0)
            })
            && !self.main_skill_types.iter().any(|kind| {
                matches!(
                    kind.as_str(),
                    "Triggered" | "Invocation" | "UsedByTotem" | "UsedByProxy"
                )
            })
    }
}

pub(super) struct ResolvedWeapons {
    pub base_input: MinimalInput,
    pub dmg_mult: f64,
    pub hand_weapon: Option<pobr_calc::calc::WeaponBase>,
    pub off_hand_weapon: Option<pobr_calc::calc::WeaponBase>,
    pub requires_giants_blood: bool,
    pub bypasses_cooldown: bool,
}

/// Stage 1: main skill resolution — per-level parameters, the final skillTypes fixed
/// point (matching vendor CalcActiveSkill.lua:179-214), damage flags / classification
/// bits. Must run first: the action rate needs to go into base_input
/// (stage_weapon_bases), and the type flags / combat conditions need to go into cfg
/// (stage_build_cfg) — both consume this stage's output.
pub(super) fn stage_resolve_main_skill(scope: SelectionScope<'_>) -> ResolvedMainSkill<'_> {
    let data = scope.data;
    // The main skill's per-level parameters (cast/attack time → action rate; cost /
    // cooldown injected via BASE mods). Resolved before building the session, so the
    // action rate can be written into base_input + the cfg damage flags can be set based on its type.
    let (main_skill, main_stat_set_index, is_event) = match resolve_main_selection(scope) {
        Some(MainSelection::Skill(skill, group, id, set)) => (Some((skill, group, id)), set, false),
        Some(MainSelection::Event { .. }) => (None, None, true),
        None => (None, None, false),
    };

    // Main skill type → cfg damage flags (Attack/Spell/Projectile/Area/Melee), making
    // `increased <Projectile|Area|Spell|Melee> Damage` apply to this skill (damage
    // aggregation picks these up by flag name). Main skill's effect definition: uses the
    // **exact selected effect** resolved by resolve_main_skill, not the first gem's
    // active_skill_id (which can name a different effect in a multi-effect group).
    let main_effect = main_skill
        .as_ref()
        .and_then(|(_, _, skill_id)| data.granted_effects.get(*skill_id));
    // The main skill's **final** type set = its own skill_types + the addSkillTypes
    // fixed point over compatible supports (matching vendor CalcActiveSkill.lua:179-214,
    // which merges addSkillTypes into activeSkill.skillTypes, with every downstream
    // flag/condition derivation using the final set — e.g. Cast on Critical adds
    // `Triggered` to the triggered spell, making the "Triggered Spells deal …" mod
    // family hit + the combat-condition trigger exemption apply per vendor :248).
    // Sorted for determinism.
    let main_supports = main_skill.as_ref().map(|(_, group, skill_id)| {
        judge_group_supports_with_weapons(
            group,
            data,
            skill_id,
            group.from_gem(),
            Some(scope.weapons()),
        )
    });
    let connected_supports = match (&main_skill, &main_supports) {
        (Some((_, group, _)), Some(supports)) => {
            connected_support_colours(group, data, &supports.compatible)
        }
        _ => [0; 3],
    };
    let mut main_skill_types = main_skill
        .as_ref()
        .zip(main_supports)
        .map(|((_, group, skill_id), supports)| {
            let mut types: Vec<String> = supports.final_skill_types.into_iter().collect();
            // A meta trigger shell's `Triggered`: vendor injects this from the gem's
            // **support half** (e.g. Cast on Critical → SupportMetaCastOnCritPlayer's
            // addSkillTypes=[Triggered]); PoBR's cataloged data doesn't model a gem's
            // second granted-effect half (skill_gems only has the primary
            // grantedEffect half), so this backfills equivalently using the existing
            // trigger recognition (trigger_configs's four-level key, the same
            // determination as trigger_modifiers).
            if !types.iter().any(|t| t == "Triggered")
                && recognize_trigger_config(data, group, skill_id)
            {
                types.push("Triggered".to_string());
            }
            if !types.iter().any(|t| t == "Invocation")
                && super::skill::triggers::is_invoked_by_meta(data, group, skill_id)
            {
                types.push("Invocation".to_string());
            }
            types.sort_unstable();
            types
        })
        .unwrap_or_default();
    // Include shield bashes that use an off-hand source without declaring
    // the NonWeaponAttack type.
    if main_effect
        .zip(main_skill.as_ref())
        .is_some_and(|(effect, (skill, _, _))| {
            pobr_rules::skill_env::uses_shield_attack_source(effect, skill)
        })
        && !main_skill_types
            .iter()
            .any(|kind| kind == "NonWeaponAttack")
    {
        main_skill_types.push("NonWeaponAttack".into());
    }
    let skill_flags = main_effect
        .map(|_| skill_type_flags(&main_skill_types))
        .unwrap_or(ModFlags::NONE);
    // Whether the hits are a projectile's and whether they are area damage is
    // for the stat set in use to say, where the data has the game's marks.
    let main_stat_set = main_skill
        .as_ref()
        .filter(|_| data.stat_sets_mark_hits)
        .and_then(|(_, _, skill_id)| data.select_stat_set(skill_id, main_stat_set_index));
    let skill_flags = match main_stat_set {
        Some(set) => pobr_rules::skill_env::stat_set_hit_flags(skill_flags, &set.implicit_stats),
        None => skill_flags,
    };
    // Main skill type → `cfg.skill_types` classification bits: `is_attack()` drives the
    // hit-chance check (only attacks do an accuracy/evasion check, vendor
    // CalcOffence.lua:2611); the type mapping comes from this snapshot.
    let skill_type_bits = main_effect
        .map(|_| pobr_rules::skill_env::skill_type_bits(&main_skill_types, &data.skill_type_table))
        .unwrap_or(SkillTypes::NONE);
    let used_by_squire = main_skill
        .as_ref()
        .is_some_and(|(_, group, skill_id)| group.is_used_by_squire(data, skill_id));
    ResolvedMainSkill {
        main_skill,
        is_event,
        main_stat_set_index,
        main_effect,
        main_skill_types,
        skill_flags,
        skill_type_bits,
        connected_supports,
        used_by_squire,
    }
}

/// The supports `compatible` with a skill of `group`, counted by the colour
/// of their gems: red, green, blue.
fn connected_support_colours(
    group: &SocketGroup,
    data: &BuildData,
    compatible: &[pobr_rules::skill_env::CompatibleSupport],
) -> [u32; 3] {
    use pobr_rules::skill_env::GemDefLookup;
    let mut counts = [0; 3];
    for support in compatible {
        let colour = group
            .gem_skills
            .get(support.gem_index)
            .and_then(|gem| data.gem_def_for_effect(&gem.skill_id))
            .and_then(|gem| gem.gem_colour);
        if let Some(colour @ 1..=3) = colour {
            counts[colour as usize - 1] += 1;
        }
    }
    counts
}

/// Stage 2: interprets raw inputs using PoBR's bundled calculation options
/// and any compatibility catalog entries, retaining imported fallback fields.
/// Produces the base cfg (including backfilling the config multiplier bridge
/// for the Effective gate); stage_build_cfg layers skill-derived pieces on top of it.
pub(super) fn stage_resolve_config(
    build: &Build,
    data: &BuildData,
    options: &DataOrchestratorOptions,
) -> (crate::config_resolve::ResolvedConfig, CalcConfig) {
    let resolved_config = crate::config_resolve::resolve_config_with_rules(
        build,
        data.config_catalog.as_deref(),
        data.constants.poe_1_0_enemy_rules,
    );
    let mut base_cfg = resolved_config
        .config
        .to_calc_config()
        .with_skill_type_table(data.skill_type_table.clone());
    // The config multiplier bridge for the Effective gate: the interpreter's bare-effect
    // Condition bridge only accepts "tagless" entries, so a count-type placeholder for
    // `Multiplier:<X>` carrying a `Condition:Effective` tag (e.g. vendor
    // ConfigOptions.lua:1642's `multiplierDifferentGrenadeFired`'s
    // defaultPlaceholderState=1) doesn't land in cfg.multipliers. Vendor's semantics =
    // `GetMultiplier` queries modDB directly (the tag is evaluated against cfg; under
    // EFFECTIVE mode, Effective is always true, CalcSetup.lua:583-588); PoBR's
    // multiplier goes through a cfg snapshot → backfilled here after evaluating against
    // mode_effective (only for the single-tag Effective shape; other tag shapes stay on
    // the mod channel).
    if options.mode_effective {
        for m in resolved_config
            .player_mods
            .iter()
            .chain(&resolved_config.enemy_mods)
        {
            // Only accepts the shape "has tags and they're all Effective" — **an empty-tag
            // entry must be excluded**: a bare `Multiplier:` effect is already backfilled
            // into cfg.multipliers by the interpreter's bare-effect path
            // (config_interpreter.rs:362-377); adding it again here would double-count
            // (confirmed: sigilOfPowerStages's placeholder 1 got boosted to 2 under
            // effective semantics, making Sigil of Power's per-stage MORE falsely go
            // from 17→34). `Combat` and `Effective` share the same gate (vendor's main
            // output env has both always true, CalcSetup.lua:583-588 + mode_combat;
            // e.g. `multiplierNearbyAlly`'s `Multiplier:NearbyAlly BASE +
            // Condition{Combat}` — the denominator for the NearbyAlly≥1 threshold row,
            // ConfigOptions.lua:1018).
            // The XML input of a `multiplier<X>` option has already put its number in the multiplier
            // table (`BuildConfig::multipliers`). Backfilling the option's tagged effect as well would
            // count the input twice: this bridge is for a placeholder default, which no input covers.
            let counted_by_input = |var: &str| {
                m.origin
                    .as_ref()
                    .and_then(|origin| origin.source_id.id.strip_prefix("config."))
                    .is_some_and(|option| {
                        option.strip_prefix("multiplier") == Some(var)
                            && build.config.raw_inputs.values.contains_key(option)
                    })
            };
            if m.mod_type == ModType::Base
                && let Some(var) = m.name.as_str().strip_prefix("Multiplier:")
                && !counted_by_input(var)
                && let pobr_calc::ModValue::Number(n) = m.value
                && !m.tags.is_empty()
                && m.tags.iter().all(|t| {
                    matches!(t, pobr_calc::ModTag::Condition { var, negated: false, actor: None } if var == "Effective" || var == "Combat")
                })
            {
                *base_cfg.multipliers.entry(var.to_string()).or_insert(0.0) += n;
            }
        }
    }
    (resolved_config, base_cfg)
}

/// Stage 3: cfg assembly — layers the main skill's damage flags / classification bits /
/// display name / keywords / mode toggles onto the base cfg (matching vendor
/// CalcSetup.lua:583-597's buffMode "EFFECTIVE" semantics), then adds combat
/// conditions, enemy tier conditions, PoB2's condition implication chain, and
/// build-state equipment/weapon conditions. Depends on stage 1/2's output
/// (skill_flags / base cfg), must run before session creation (with_config replaces cfg wholesale).
pub(super) fn stage_build_cfg(
    scope: SelectionScope<'_>,
    options: &DataOrchestratorOptions,
    main: &ResolvedMainSkill<'_>,
    resolved_config: &crate::config_resolve::ResolvedConfig,
    base_cfg: CalcConfig,
) -> (CalcConfig, EnemyTier) {
    let (build, data) = (scope.build, scope.data);
    let base_flags = base_cfg.flags;
    let mut cfg = base_cfg
        .with_flags(base_flags | main.skill_flags)
        .with_skill_types(main.skill_type_bits.clone())
        // Main skill's display name (matching vendor's `skillCfg.skillName`): the
        // matching semantics for the special channel's `SkillName` tag. Same source as
        // gem_level_category_matches (skill_name_from_id, lowercase).
        .with_skill_name(
            main.main_skill
                .as_ref()
                .map(|(_, _, skill_id)| super::skill::resolve::skill_name_from_id(skill_id)),
        )
        .with_damage_keywords(damage_keywords(
            build,
            data,
            main.main_effect
                .map(|_| main.main_skill_types.as_slice())
                .unwrap_or(&[]),
        ))
        .with_mode_effective(options.mode_effective)
        .with_rain_hits_whenever_allowed(!options.rain_landings)
        // Vendor's buffMode is always "EFFECTIVE" outside CALCS mode
        // (CalcSetup.lua:583-597 → env.mode_buffs = true), so mode_buffs is always set
        // here — enabling buff_pass (the aura multiplier zone / curse priority+limit).
        // mode_effective still follows the caller's option.
        .with_mode_buffs(true)
        // Same as above (CalcSetup.lua:583-597's buffMode "EFFECTIVE" →
        // env.mode_combat = true). Activation surface: automatic combat condition
        // setting (combat_conditions below) + env_finalize stage 3's flask/charm merge +
        // stage 6's buff_expander.
        .with_mode_combat(true);
    // A disabled group may remain selected for the ordinary skill preview,
    // but cannot receive Combo or consume Freezes.
    let disabled = main
        .main_skill
        .as_ref()
        .is_some_and(|(_, group, _)| !group.enabled);
    if disabled {
        cfg = cfg.with_condition("ComboReceiverDisabled", true);
    }
    cfg.skip_slam_aftershocks = !options.slam_aftershocks;
    if let Some((_, _, id)) = &main.main_skill
        && let Some(set) = data.select_stat_set(id, main.main_stat_set_index)
    {
        // GrantedEffectStatSets: the skill carries Slam across all forms,
        // including separate projectiles, secondary explosions and shockwaves.
        cfg.skip_slam_aftershocks |= pobr_rules::skill_env::set_skips_slam_aftershocks(&set.set_id);
        // Game descriptions for the gas clouds and Rapid Assault name a
        // Detonator as the cause of these explosions. A fuse, a projectile
        // impact or an explosion with multiple possible causes is insufficient.
        if matches!(
            set.set_id.as_str(),
            "GasArrowGasExplosionPlayer"
                | "AcidicConcoctionCloudExplosionPlayer"
                | "CorpseCloudExplosionPlayer"
                | "CorpsewadeCorpseCloudExplosionPlayer"
                | "PestilentVolleyGasExplosionPlayer"
                | "PoisonTrapGasExplosionPlayer"
                | "ReleaseToxinsGasExplosionPlayer"
                | "ToxicGrenadeCloudExplosionPlayer"
                | "RapidAssaultDetonation"
        ) {
            cfg = cfg.with_condition("DetonatedByDetonator", true);
        }
        // Coagulation (9290). CreatesGroundEffect also covers the parent hit
        // and gas clouds. Only the surface's own form supplies its area.
        let surface = set.set_id.as_str();
        let blood = matches!(
            surface,
            "BladePlungeBloodGroundPlayer"
                | "CulturalBannerVaalBloodPoolPlayer"
                | "TriggeredBloodNovaGroundFromLifeFlaskPlayer"
                | "TriggeredBloodNovaGroundPlayer"
                | "TriggeredSandDiskBloodGroundPlayer"
        );
        if blood || surface == "WorldcutterBloodPlayer" {
            // Worldcutter's Blood-enhanced form also contains the Strike.
            cfg = cfg.with_condition("BloodGroundDamage", true);
        }
        if blood
            || matches!(
                surface,
                "BallLightningIgnitedGround"
                    | "IncinerateGroundPlayer"
                    | "OilBarrageOilPlayer"
                    | "OilGrenadeOilGroundPlayer"
                    | "SpearOfSolarisGroundPlayer"
            )
        {
            cfg = cfg.with_condition("GroundSurface", true);
        }
    }
    // The DAT marks skills that can be used from Ready Stance as ReadiedSkill.
    // A triggered or delegated action is not the player's configured use.
    if cfg.condition("UsedFromReadyStance")
        && (disabled
            || !main
                .main_skill_types
                .iter()
                .any(|kind| kind == "ReadiedSkill")
            || main.main_skill_types.iter().any(|kind| {
                matches!(
                    kind.as_str(),
                    "Triggered" | "Invocation" | "UsedByTotem" | "UsedByProxy"
                )
            }))
    {
        cfg = cfg.with_condition("UsedFromReadyStance", false);
    }
    // XML calls the count KilledRecently, while the tag reads
    // EnemyKilledRecently. Use a single explicit count in either view,
    // including zero when clearing a previously imported value.
    for (input, var) in [
        ("multiplierKilledRecently", "EnemyKilledRecently"),
        ("multiplierBuriedBladesInPresence", "BuriedBladesInPresence"),
        ("multiplierTailwind", "Tailwind"),
        ("multiplierFearIncarnate", "FearIncarnate"),
        ("multiplierDarkWhispers", "DarkWhispers"),
        ("multiplierPackleaderMeleeAttacks", "PackleaderMeleeAttacks"),
        (
            "multiplierEnemyIgnitedByYouSeconds",
            "EnemyIgnitedByYouSeconds",
        ),
        (
            "multiplierEnemyChilledByYouSeconds",
            "EnemyChilledByYouSeconds",
        ),
        ("multiplierRageSpentRecently", "RageSpentRecently"),
        (
            "multiplierBlindedEnemiesInPresence",
            "BlindedEnemiesInPresence",
        ),
        (
            "multiplierGloryConsumedPast6Seconds",
            "GloryConsumedPast6Seconds",
        ),
        ("multiplierAttacksUsedRecently", "AttacksUsedRecently"),
        (
            "multiplierUniqueSpellsCastPast8Seconds",
            "UniqueSpellsCastPast8Seconds",
        ),
        (
            "multiplierUniqueAttacksUsedPast8Seconds",
            "UniqueAttacksUsedPast8Seconds",
        ),
        ("multiplierHazardsTriggeredPast8s", "HazardsTriggeredPast8s"),
        (
            "multiplierCooldownSkillsUsedRecently",
            "CooldownSkillsUsedRecently",
        ),
        ("multiplierSkillsOnCooldown", "SkillsOnCooldown"),
        (
            "multiplierLightningDamageTakenFromHitsRecently",
            "LightningDamageTakenFromHitsRecently",
        ),
    ] {
        if let Some(raw) = build.config.raw_inputs.values.get(input) {
            let count = match raw {
                pobr_rules::rules::config_interpreter::ConfigInputValue::Number(n) => *n,
                _ => 0.0,
            };
            cfg.multipliers.insert(var.to_string(), count);
        }
        if let Some(count) = cfg.multipliers.get_mut(var)
            && (!count.is_finite() || *count < 0.0 || count.fract() != 0.0)
        {
            *count = 0.0;
        }
    }
    for (input, var) in [
        ("multiplierMissingLifePercent", "MissingLifePercent"),
        ("multiplierMissingManaPercent", "MissingManaPercent"),
        (
            "multiplierMissingEnergyShieldPercent",
            "MissingEnergyShieldPercent",
        ),
    ] {
        if let Some(raw) = build.config.raw_inputs.values.get(input) {
            let pct = match raw {
                pobr_rules::rules::config_interpreter::ConfigInputValue::Number(n)
                    if n.is_finite() =>
                {
                    n.clamp(0.0, 100.0)
                }
                _ => 0.0,
            };
            cfg.multipliers.insert(var.to_string(), pct);
        }
        if let Some(pct) = cfg.multipliers.get_mut(var) {
            *pct = if pct.is_finite() {
                pct.clamp(0.0, 100.0)
            } else {
                0.0
            };
        }
    }
    if data.constants.poe_1_0_enemy_rules {
        // Only a player-entered, positive whole number describes an actual consumption;
        // never infer remaining Freezes from a placeholder, rarity, or a stale multiplier.
        let units = match build
            .config
            .raw_inputs
            .values
            .get("frostfireFreezesConsumed")
        {
            Some(pobr_rules::rules::config_interpreter::ConfigInputValue::Number(n))
                if !disabled && *n > 0.0 && n.fract() == 0.0 && ((n + 1.0) * 25.0).is_finite() =>
            {
                n + 1.0
            }
            _ => 0.0,
        };
        cfg.multipliers
            .insert("FrostfireIgniteBonusUnits".into(), units);
    }
    cfg.periodic_hits_assume_sustained = !options.periodic_uptime;
    if data.constants.poe_1_0_enemy_rules {
        // A stated amount, even zero, supersedes the fresh-use assumption.
        // An equipped but inactive flask still has a per-use display value.
        if let Some(value) = build.config.raw_inputs.values.get("guardAmount") {
            let amount = match value {
                pobr_rules::rules::config_interpreter::ConfigInputValue::Number(n)
                    if n.is_finite() && *n > 0.0 =>
                {
                    *n
                }
                _ => 0.0,
            };
            cfg.multipliers.insert("GuardAmount".into(), amount);
        } else if options.fresh_flask_guard {
            for (slot, _) in &build.utility_slots {
                match slot.as_str() {
                    "Flask 1" => cfg = cfg.with_condition("FreshFlask1Guard", true),
                    "Flask 2" => cfg = cfg.with_condition("FreshFlask2Guard", true),
                    _ => {}
                }
            }
        }
        let sustained = matches!(
            build
                .config
                .raw_inputs
                .values
                .get("conditionSustainedFlammability"),
            Some(pobr_rules::rules::config_interpreter::ConfigInputValue::Bool(true))
        );
        cfg = cfg.with_condition(
            "SustainedFlammability",
            !disabled && (sustained || options.sustained_flammability),
        );
    }
    cfg.ancestral_boost_assume_supported = !options.ancestral_boost_snapshots;
    cfg.assume_low_life = matches!(
        build.config.raw_inputs.values.get("conditionLowLife"),
        Some(pobr_rules::rules::config_interpreter::ConfigInputValue::Bool(true))
    );
    // DistanceRamp's skillDist (matching vendor CalcActiveSkill.lua:671+684, 0.22.0):
    // `effectiveRange = env.configInput.enemyDistance or env.configPlaceholder.enemyDistance`,
    // `skillDist = env.mode_effective and effectiveRange`. From 0.22.0 on, **a
    // placeholder feeds skillDist as a fallback** (old vendor only read the explicit
    // `<Input>` — back then, the demo suite was all placeholders → None → the Close
    // Combat distance MORE was skipped entirely). The fallback chain matches vendor
    // ConfigTab: explicit `<Input>` → XML `<Placeholder>` → the catalog's
    // `defaultPlaceholderState` (ConfigTab.lua:559 pre-fills a placeholder default for
    // an entry with no value, enemyDistance = 20).
    let skill_distance = options
        .mode_effective
        .then(|| {
            let raw = &build.config.raw_inputs;
            raw.values
                .get("enemyDistance")
                .or_else(|| raw.placeholders.get("enemyDistance"))
                .and_then(|v| v.as_number())
                .or_else(|| {
                    data.config_catalog
                        .as_deref()
                        .and_then(|c| c.get("enemyDistance"))
                        .and_then(|def| def.default.as_ref())
                        .and_then(|d| d.placeholder_number)
                })
        })
        .flatten();
    cfg = cfg.with_skill_distance(skill_distance);
    if cfg.condition("ArcLightningInfused") {
        let consumed = main
            .main_skill
            .as_ref()
            .is_some_and(|(_, group, skill_id)| {
                *skill_id == "ArcPlayer"
                    && !super::skill::resolve::group_prevents_infusion(
                        scope,
                        group,
                        skill_id,
                        pobr_data::prelude::DamageType::Lightning,
                    )
            });
        cfg = cfg.with_condition("ArcLightningInfused", consumed);
    }
    // The game marks only Cadigan's stolen effects, not their ordinary gems.
    cfg = cfg.with_condition(
        "StolenKalguuranSkill",
        main.main_skill.as_ref().is_some_and(|(skill, _, _)| {
            skill.base_damage.iter().any(|stat| {
                stat.stat == "skill_is_infilitrator_stolen_kalguuran_skill" && stat.value != 0.0
            })
        }),
    );
    cfg = cfg.with_condition(
        "CreatesBuriedBlades",
        main.main_skill_types
            .iter()
            .any(|kind| kind == "CreatesBuriedBlades"),
    );
    // What the main skill is a skill of: "Damage with Warcries", "with Fire
    // Skills" and "Curse Skills" ask its types.
    cfg.keyword_flags = cfg.keyword_flags
        | pobr_rules::skill_env::skill_keyword_flags(&main.skill_type_bits, &cfg.skill_type_table);
    // SkillStatMap's skill_can_fire_arrows -> skillFlags.arrow ->
    // CalcActiveSkill's KeywordFlag.Arrow. Use the selected stat set, since
    // secondary projectiles need not be arrows even when fired from a bow.
    if main.main_skill.as_ref().is_some_and(|(skill, _, _)| {
        skill
            .base_damage
            .iter()
            .any(|stat| stat.stat == "skill_can_fire_arrows" && stat.value != 0.0)
    }) {
        cfg.keyword_flags = cfg.keyword_flags | pobr_data::modifier::KeywordFlags::ARROW;
    }
    // A skill a totem uses. What is said of totems ("Totem Damage", "Spells
    // Cast by Totems have …") is said of it, and of the skill that places the
    // totem.
    let uses_totem = super::conditions::used_by_totem(&main.main_skill_types);
    if uses_totem {
        cfg.keyword_flags = cfg.keyword_flags | pobr_data::modifier::KeywordFlags::TOTEM;
    }
    // How many totems are summoned is the player's to say ("# of Summoned
    // Totems"). Unsaid, the totem using the main skill is: the limit of a
    // totem gem is not modelled, so nothing here assumes it is reached.
    let configured_totems = resolved_config.player_mods.iter().find_map(|m| {
        match (m.name.as_str(), m.mod_type, &m.value) {
            ("TotemsSummoned", ModType::Override, pobr_calc::ModValue::Number(n)) => Some(*n),
            _ => None,
        }
    });
    if let Some(totems) = configured_totems.or(uses_totem.then_some(1.0)) {
        cfg = cfg.with_multiplier("TotemsSummoned", totems);
    }
    // Combat conditions from using the main skill (attack/spell/Movement/Minion/Vaal →
    // "...Recently", Channel → Channelling, Shapeshift → Shapeshifted and its form),
    // read from the **final** type set: a meta support's added `Triggered` exempts
    // the skill like any triggered skill.
    if main.main_effect.is_some() {
        for cond in combat_conditions(&main.main_skill_types, main.skill_flags) {
            cfg = cfg.with_condition(cond, true);
        }
        if main.main_skill_types.iter().any(|t| t == "Invocation") {
            cfg = cfg.with_condition("InvocationSkill", true);
        }
    }
    // "Skills from Corrupted Gems have 50% of Mana Costs Converted to Life Costs".
    if let Some((_, group, _)) = &main.main_skill
        && super::skill::resolve::from_corrupted_gem(scope, group)
    {
        cfg = cfg.with_condition("GemCorrupted", true);
    }
    // Enemy tier (19-G3 wiring): the build XML Config's explicitly saved `enemyIsBoss`
    // takes priority; falls back to the caller's orchestrator option when omitted
    // (PoB2's defaultIndex=3 = Pinnacle, matching existing callers).
    let enemy_tier = resolved_config
        .config
        .enemy_tier
        .unwrap_or(options.enemy_tier);
    // Match setup_enemy's Effective gate when bridging the selected boss tier
    // into player-side conditions. Panel mode must not gain rarity bonuses.
    if cfg.mode_effective && enemy_tier.is_boss() {
        cfg = cfg
            .with_condition("Unique", true)
            .with_condition("RareOrUnique", true);
    }

    // PoB2's condition implication chain (ConfigOptions.lua's `implyCond`/
    // `implyCondList`): a parent condition checked in build config automatically sets
    // several child conditions true. PoBR only reads build config's parent condition
    // names, so implications must be filled in here, or child-condition-type mods
    // (already parsed by PoBR as condition tags) wouldn't apply. Generic, independent of build/skill.
    cfg = apply_condition_implications(cfg);
    // Skills tagged DoesNotBreakStealth (e.g. Ethereal Knives, Blink) cannot be
    // Ambushing Skills even if the primary-skill Ambushing checkbox is active.
    if main
        .main_skill_types
        .iter()
        .any(|t| t == "DoesNotBreakStealth")
    {
        cfg = cfg.with_condition("AmbushingSkill", false);
    }

    // The five distinct PoE2 elemental ailment types, not stacks
    // or infliction capability: another skill/ally may supply each condition.
    // Frozen does not imply Chilled in the pinned ConfigOptions. Target-state
    // bonuses are Effective-only, even when imported panel conditions are true.
    let elemental_ailment_count = if cfg.mode_effective {
        crate::config_resolve::ENEMY_ELEMENTAL_AILMENT_CONDITIONS
            .into_iter()
            .filter(|condition| cfg.condition(condition))
            .count() as f64
    } else {
        0.0
    };
    if elemental_ailment_count > 0.0 {
        cfg = cfg.with_multiplier("EnemyElementalAilmentCount", elemental_ailment_count);
    } else {
        // Missing multipliers evaluate to zero; discard imported counts without
        // allocating a key for the common neutral / panel calculation.
        cfg.multipliers.remove("EnemyElementalAilmentCount");
    }

    // Dance with Death's "One-Handed Martial Weapon ... in your Main Hand" is an
    // equipment requirement, independent of the selected skill's weapon flags.
    // A real weapon base and its original grip exclude unarmed, caster weapons
    // and two-handed weapons held in one hand through Giant's Blood.
    let weapon_info_in = |slot: EquipmentSlot| {
        build
            .items
            .get(&slot)
            .and_then(|item| data.base_item(&item.base.to_string()))
            .filter(|base| base.weapon.is_some())
            .and_then(|base| weapon_type_info(data, &base.item_class))
    };
    let weapon1_info = weapon_info_in(EquipmentSlot::Weapon1);
    let weapon2_info = weapon_info_in(EquipmentSlot::Weapon2);
    let one_handed_martial = weapon1_info.is_some_and(|weapon| weapon.one_hand && weapon.melee);
    let two_handed_weapon = weapon1_info.is_some_and(|weapon| !weapon.one_hand)
        || weapon2_info.is_some_and(|weapon| !weapon.one_hand);
    cfg = cfg
        .with_condition("UsingOneHandedWeapon", one_handed_martial)
        .with_condition("UsingTwoHandedWeapon", two_handed_weapon)
        .with_condition(
            "OffHandIsEmpty",
            !build.items.contains_key(&EquipmentSlot::Weapon2),
        );

    // The helmet's local final ratings, before character-wide defence scaling.
    // Strict comparisons leave both immunities off for ties or no helmet.
    let helmet = build
        .items
        .get(&EquipmentSlot::Helmet)
        .and_then(|item| {
            pobr_rules::skill_env::item_local_defences(item, data, build.character.level)
        })
        .unwrap_or_default();
    cfg = cfg
        .with_condition("HelmetArmourHigherThanEvasion", helmet[0] > helmet[1])
        .with_condition("HelmetEvasionHigherThanArmour", helmet[1] > helmet[0]);

    let mut equipped_armour_count = 0usize;
    let mut all_armour_grant_es = true;
    let mut all_armour_grant_evasion = true;
    for slot in [
        EquipmentSlot::Helmet,
        EquipmentSlot::BodyArmour,
        EquipmentSlot::Gloves,
        EquipmentSlot::Boots,
        EquipmentSlot::Weapon2,
    ] {
        let Some(item) = build.items.get(&slot) else {
            continue;
        };
        let defences = match data.base_item_with_defence_hint(item) {
            Some(base) => {
                if base.armour.is_none() {
                    continue;
                }
                pobr_rules::skill_env::item_local_defences(item, data, build.character.level)
                    .unwrap_or_default()
            }
            None => {
                // Unknown Weapon2 can be an off-hand weapon/quiver; only treat it as
                // armour if rolled defences are present. Armour slots without a known
                // base fall back to rolled defences (or 0, conservatively false).
                let rolled = &item.rolled_defence;
                let has_rolled_defence = rolled.armour.is_some()
                    || rolled.evasion.is_some()
                    || rolled.energy_shield.is_some();
                if slot == EquipmentSlot::Weapon2 && !has_rolled_defence {
                    continue;
                }
                [
                    rolled.armour.unwrap_or(0.0),
                    rolled.evasion.unwrap_or(0.0),
                    rolled.energy_shield.unwrap_or(0.0),
                ]
            }
        };
        equipped_armour_count += 1;
        if defences[2] <= 0.0 {
            all_armour_grant_es = false;
        }
        if defences[1] <= 0.0 {
            all_armour_grant_evasion = false;
        }
    }
    cfg = cfg
        .with_condition(
            "AllEquippedArmourGrantEnergyShield",
            equipped_armour_count > 0 && all_armour_grant_es,
        )
        .with_condition(
            "AllEquippedArmourGrantEvasion",
            equipped_armour_count > 0 && all_armour_grant_evasion,
        );

    // PoB2's `Condition:UsingShield` (CalcSetup: set true when the off-hand is a
    // shield or buckler). Determined from whether the current active equipment
    // group's off-hand slot has a Shield/Buckler base — a build-state default,
    // consistent across the whole build, not specialized.
    if main_hand_offhand_is_shield(build, data) {
        cfg = cfg.with_condition("UsingShield", true);
    }
    if build
        .items
        .get(&EquipmentSlot::Weapon2)
        .and_then(|item| data.base_item(&item.base.to_string()))
        .is_some_and(|base| base.item_class.as_str() == "Focus")
    {
        cfg = cfg.with_condition("UsingFocus", true);
    }
    // In panel mode there is no target distance. Otherwise wait for the
    // character's actual Presence radius, including equipment and buffs.
    if cfg.skill_distance.is_none() && !cfg.conditions.contains_key("EnemyInPresence") {
        cfg = cfg.with_condition("EnemyInPresence", true);
    }
    // Companion-in-presence condition (matching vendor ConfigOptions.lua:1012-1014's
    // `companionInPresence`, defaultState=true, gated by ifSkillType=CreatesCompanion):
    // set true by default when an enabled skill includes `CreatesCompanion`, making the
    // "while your Companion is in your Presence" mod family apply (twister's tree node
    // Tree:37769's +10 INC). An explicit config input (the XML's `companionInPresence`)
    // takes priority; falls back to the default only when absent.
    if !cfg.conditions.contains_key("CompanionInPresence") && build_has_companion_skill(build, data)
    {
        cfg = cfg.with_condition("CompanionInPresence", true);
    }
    // The equipment condition for the "Body Armour grants <mod>" prefix family
    // (matching PoB2 ModParser.lua:1418 / :3255-3268's
    // `ItemCondition{itemSlot="Body Armour", rarityCond="NORMAL"}`): set true when the
    // body armour slot has an item equipped with Normal rarity. A build-state default,
    // consistent across the whole build, not specialized.
    if build
        .items
        .get(&EquipmentSlot::BodyArmour)
        .is_some_and(|item| item.rarity == pobr_data::item::ItemRarity::Normal)
    {
        cfg = cfg.with_condition("NormalBodyArmourEquipped", true);
    }
    // Main-hand weapon category → grip conditions (makes tree/mods like "... with
    // Quarterstaves" or "while Dual Wielding" apply). Cooldown-limited main skills
    // (grenades) are no longer a special case — the old "attack-speed compensates
    // throughput" approximation has been removed; the end of the speed chain uniformly
    // uses `min(rate, repeats/effective_cooldown)` (matching vendor's ordering), so
    // weapon-category attack-speed mods no longer incorrectly amplify grenade rate;
    // weapon-category conditions / weapon bit flags are enabled fully, matching vendor.
    for var in weapon_type_conditions(build, data) {
        cfg = cfg.with_condition(var, true);
    }
    // The weapon set in use: "Supported Skills deal 30% more Damage while
    // using Weapon Set 2" (`support_rigwald_damage_+%_final_in_weapon_set_two`)
    // and the other modifiers of one set.
    cfg = cfg.with_condition(format!("WeaponSet{}", build.weapon_set.number()), true);
    // Main-hand weapon bits → cfg.flags: derived from the **same source**
    // (weapon_type_info table) as the Using* conditions above. The conditions
    // describe what the character wields; the bits describe the hits, so only
    // a skill attacking with the weapon carries them.
    let weapon_bits = weapon_cfg_flags(build, data);
    if !weapon_bits.is_empty()
        && (main.main_effect.is_none() || attacks_with_weapon(&main.main_skill_types))
    {
        cfg.flags |= weapon_bits;
    }
    // 1.0 crossbow-fired Grenade skills spend one cooldown use per projectile fired.
    if data.constants.poe_1_0_enemy_rules
        && cfg.flags.intersects(ModFlags::CROSSBOW)
        && main.main_skill_types.iter().any(|kind| kind == "Grenade")
        && main.main_skill_types.iter().any(|kind| kind == "Cooldown")
        && !main
            .main_skill_types
            .iter()
            .any(|kind| matches!(kind.as_str(), "UsedByTotem" | "UsedByProxy" | "Triggered"))
    {
        cfg = cfg.with_condition("CrossbowGrenadeSpendsCooldownPerProjectile", true);
    }
    (cfg, enemy_tier)
}

/// Stage 4: weapon base assembly — main skill's use_time → action rate, skill damage
/// multiplier, main-/off-hand weapon base contribution converted into
/// [`pobr_calc::calc::WeaponBase`] for HandSource, cooldown-bypass determination.
/// Depends on stage 1's main skill output; must run before session creation (base_input goes into `CalculationSession::new`).
pub(super) fn stage_weapon_bases(
    build: &Build,
    data: &BuildData,
    main: &ResolvedMainSkill<'_>,
    mut base_input: MinimalInput,
) -> ResolvedWeapons {
    // A skill socketed into Summon Squire is executed by the Squire minion
    // using the Squire's own weapons, not by the player character.
    if main.used_by_squire {
        base_input.base_action_rate = 0.0;
        return ResolvedWeapons {
            base_input,
            dmg_mult: 1.0,
            hand_weapon: None,
            off_hand_weapon: None,
            requires_giants_blood: false,
            bypasses_cooldown: false,
        };
    }
    if let Some((skill, _, skill_id)) = &main.main_skill
        && let Some(use_time) = skill.use_time_s
        && use_time > 0.0
    {
        if pobr_calc::dbg_env!("POBR_DBG_SPEED").is_some() {
            eprintln!("[POBR_DBG_SPEED] main skill_id={skill_id} use_time={use_time}");
        }
        base_input.base_action_rate = 1.0 / use_time;
    }

    // Skill damage multiplier (PoB's baseMultiplier, e.g. a grenade's 7.57): scales weapon hit + added damage.
    let dmg_mult = main
        .main_skill
        .as_ref()
        .map(|(s, _, _)| s.damage_multiplier)
        .filter(|m| *m > 0.0)
        .unwrap_or(1.0);

    // Weapon base contribution (attack skills only): hit physical damage (× skill
    // multiplier) + attack rate override. Uses the exact selected effect id,
    // ensuring correct attack/spell determination and weighting.
    //
    // Weapon base no longer folds directly into `base_input`; it's now assembled into a
    // `HandSource` and injected via `set_hand_sources`, and `perform`'s internal
    // `run_hand_passes` injects the same set of values into a per-hand `MinimalInput`
    // copy — a single HandSource is value-for-value equal to the old conversion (a
    // direct pass-through, pinned by an equivalence test). The conversion semantics are
    // unchanged: phys × dmg_mult, attack_rate × attackSpeedMultiplier (matching
    // CalcOffence L2721-2723).
    let weapon = main
        .main_skill
        .as_ref()
        .and_then(|(skill, _, skill_id)| weapon_contribution(build, data, skill_id, skill));
    // Prepare a candidate for weapons permitted in one hand. Giant's Blood
    // is read after source injection; without it the candidate is retired.
    let off_weapon = weapon
        .as_ref()
        .filter(|_| attacks_with_weapon(&main.main_skill_types))
        .and_then(|_| dual_wield_off_hand_contribution(build, data, main.main_effect));
    let asm = main
        .main_skill
        .as_ref()
        .and_then(|(s, _, _)| s.attack_speed_multiplier)
        .map_or(1.0, |m| 1.0 + m / 100.0);
    let to_hand_base = |w: &WeaponContribution| pobr_calc::calc::WeaponBase {
        hit_min: w.phys_min * dmg_mult,
        hit_max: w.phys_max * dmg_mult,
        attack_rate: (w.attack_rate > 0.0).then_some(w.attack_rate * asm),
        crit_chance: w.crit_chance,
        flags: w.flags,
        range: w.range,
    };
    let hand_weapon = weapon.as_ref().map(to_hand_base);
    let off_hand_weapon = off_weapon.as_ref().map(to_hand_base);
    let requires_giants_blood = pobr_rules::skill_env::can_dual_wield(build, data, true)
        && !pobr_rules::skill_env::can_dual_wield(build, data, false);

    // Cooldown-limited rate: PoB's order — first fully compute every speed inc/more,
    // then apply `min(rate, 1/effective_cooldown)` (effective_cooldown shortened via
    // `CooldownRecovery`). This min is pushed down into offence.rs's
    // `apply_cooldown_cap`, which reads `SkillCooldownBase` BASE (injected by
    // `skill_base_modifiers`) + `CooldownRecovery` (aggregated across the whole
    // statmap/quality/tree/quest chain) + `SkillStoredUsesBase` (no rounding to a
    // frame when stored uses >1). Spells and cooldown-limited attacks (grenades)
    // uniformly go through this semantics (the old "attack speed compensates
    // throughput" pre-truncation approximation has been removed — the throughput
    // multiplier is now handled by GrenadeActivateTwice → dps_end_factors, matching
    // vendor CalcOffence.lua:2852-2856's ordering).
    //
    // Exception (bypasses cooldown): a skill whose cooldown resets by consuming charges
    // (e.g. Flicker Strike's `SkillConsumesPowerChargesOnUse`) → PoB2's Cooldown=nil,
    // fires at attack speed unrestricted → `CooldownBypass`.
    //
    // Whether the main skill bypasses cooldown (used the instant a charge is consumed,
    // e.g. Flicker) → injects `CooldownBypass` (single source).
    // Consuming a player's Charges does not supply an ongoing cooldown reset.
    let bypasses_cooldown = !(data.constants.poe_1_0_enemy_rules
        && super::conditions::used_by_totem(&main.main_skill_types))
        && main.main_effect.is_some_and(|e| {
            e.skill_types
                .iter()
                .any(|t| t == "SkillConsumesPowerChargesOnUse")
        });
    ResolvedWeapons {
        base_input,
        dmg_mult,
        hand_weapon,
        off_hand_weapon,
        requires_giants_blood,
        bypasses_cooldown,
    }
}
