//! skill_mods — modifier injection for skill base mods / DoT / corpse explosion / crossbow reload / quality / unselected sets.

use super::super::DataOrchestratorOptions;
use super::super::context::CalculationContext;
use super::super::skill::resolve::config_enemy_level;

use pobr_calc::{ModTag, Modifier};
use pobr_data::modifier::ModType;
use pobr_data::monster::EnemyTier;
use pobr_data::source::{ModifierSource, SourceId, SourceKind};
use pobr_rules::rules::config_interpreter::ConfigInputValue;
use pobr_rules::rules::stat_map_engine::{self, MappedItem, MappedOutcome};
use pobr_rules::skill_env::StatSetLookup;

use crate::build::{Build, SocketGroup};
use crate::build_data::{BuildData, ResolvedSkillLevel};

/// Builds the main skill's per-level parameters (cost / cooldown / **stat set**) into
/// attributed modifiers: cost/cooldown are read by `fill_skill_mechanics` via
/// `SkillManaCostBase` / `SkillCooldownBase`; the stat set is mapped via
/// [`map_skill_stat`] (base damage BASE, `damage_+%` INC, `_final` MORE), feeding into
/// offence's damage component pipeline. Quality is added before stat mapping and
/// retains its source together with the base stat's parent source.
///
/// Use time isn't handled here (it goes through `base_input.base_action_rate`, see
/// [`calculate_with_data`]). `set_key` = the selected statSet's per-set override key
/// (wired through to [`pobr_rules::skill_env::mapped_effect_stat_modifiers`]).
pub(crate) fn skill_base_modifiers(
    context: &mut CalculationContext,
    skill: &ResolvedSkillLevel,
    skill_id: &str,
    set_key: Option<&str>,
    quality: u32,
    quality_stats: Vec<pobr_data::catalog::SkillDamageStat>,
    consumed_charge_benefit_double_chance: f64,
) -> Vec<Modifier> {
    let mut mods = pobr_rules::skill_env::skill_base_modifiers(
        skill_id,
        skill.cooldown_s,
        skill.stored_uses,
        skill.mana_cost,
        skill.crit_chance,
        skill.skill_attack_speed_more,
    );
    mods.extend(pobr_rules::skill_env::additional_resource_cost_modifiers(
        &skill.costs,
    ));
    mods.extend(pobr_calc::calc::channel::skill_modifiers(
        skill_id,
        skill.use_time_s,
        skill
            .base_damage
            .iter()
            .any(|stat| stat.stat == "aftershock_delay_ms"),
    ));
    // The skill's stats (base damage + its own damage% scaling) are injected via
    // SkillStatMap mapping. Exception: `off_hand_weapon_*physical_damage` (base hit
    // damage for a non-weapon attack) is already counted into `base_hit_min/max` as a
    // **weapon source** by `non_weapon_attack_contribution` (× baseMultiplier), and must
    // not also be injected as `PhysicalDamageMin/Max` BASE via stat-map (or it would be double-counted).
    let base_damage: Vec<_> = skill
        .base_damage
        .iter()
        .filter(|ds| !is_off_hand_weapon_base_stat(&ds.stat))
        .cloned()
        .collect();
    let stats = pobr_rules::skill_env::EffectStats {
        base: base_damage,
        quality: quality_stats
            .into_iter()
            .filter(|stat| !is_off_hand_weapon_base_stat(&stat.stat))
            .collect(),
    };
    let mut ctx = context.stat_map_ctx();
    ctx.consumed_charge_benefit_double_chance = consumed_charge_benefit_double_chance;
    mods.extend(pobr_rules::skill_env::mapped_effect_stat_modifiers(
        &mut ctx,
        &stats,
        SourceId::new(SourceKind::SkillGem, "skill"),
        skill_id,
        set_key,
        quality,
    ));
    // The skill's ordinary stat map handles guaranteed ground. Otherwise
    // weight its gain by the chance to count as boosted by that element.
    if skill_id == "TwisterPlayer"
        && let Some(gain) = stats
            .base
            .iter()
            .find(|stat| stat.stat == "twister_gain_%_elemental_damage_of_corresponding_type")
    {
        for element in ["Fire", "Lightning", "Cold"] {
            let chance = format!("Wind{element}GroundChance");
            let origin = ModifierSource::new(SourceId::new(
                SourceKind::SkillGem,
                format!("skill.{skill_id}.{}", gain.stat),
            ))
            .with_raw_text(gain.stat.clone());
            mods.push(
                Modifier::number(
                    format!("SkillDamageGainAs{element}"),
                    ModType::Base,
                    gain.value / 100.0,
                )
                .with_origin(origin)
                .with_tag(ModTag::condition(format!("Twister{element}"), true))
                .with_tag(ModTag::multiplier(chance, 1.0, Some(100.0))),
            );
        }
    }
    mods
}

/// The main skill's selected statSet's dotIs* flags → `DotIs<X>` FLAG modifiers.
///
/// Vendor semantics: entries like statSet `baseMods`'s `skill("dotIsArea", true)` hang
/// directly on skillData (in the full 4.5.0.3.4 data, only TornadoShot's "Tornado" set
/// has one). PoBR fetches them via catalog [`pobr_data::catalog::DotFlags`] (merged in
/// through the skill_overrides overlay), and injects a FLAG under the same name as the
/// stat-driven channel (the dotIs* skill_data keys from
/// `stat_map_engine::collect_skill_data`) — `calc::skill_dot::DotIsFlags::from_db` is
/// the unified consumption point for both paths. Returns empty (zero injection) when
/// all flags are false (unverified/no flags).
pub(crate) fn dot_flag_modifiers(
    data: &BuildData,
    skill_id: &str,
    set_index: Option<u32>,
) -> Vec<Modifier> {
    let flags = data.selected_set_dot_flags(skill_id, set_index);
    let mut mods = pobr_rules::skill_env::dot_flag_modifiers(flags, skill_id);
    if skill_id == "TriggeredDecayingHexPlayer" {
        mods.push(Modifier::flag("ProfaneDecay"));
    }
    if let Some(set) = data.select_stat_set(skill_id, set_index) {
        // Poisonburst uses a virtual attack for Poison. The arrow still hits,
        // and gas clouds have a separate stat for Necrotic Poison.
        let has = |stat: &str| set.implicit_stats.iter().any(|s| s == stat);
        if has("display_fake_attack_hit_poison") && has("display_skill_poisons_without_hit") {
            mods.push(Modifier::flag("PoisonWithoutHit"));
        }
        // The game gives Ignited Ground its own fire-damage stat set. The
        // resulting ailment is already calculated; this only identifies its view.
        if matches!(
            set.set_id.as_str(),
            "BallLightningIgnitedGround"
                | "IncinerateGroundPlayer"
                | "OilGrenadeOilGroundPlayer"
                | "SpearOfSolarisGroundPlayer"
        ) {
            mods.push(Modifier::flag("IgnitedGround"));
        }
        if set.set_id == "CGEMonsterModAbyssVolatileRockBurningGroundPlayer" {
            mods.push(Modifier::flag("BurningGround"));
        }
    }
    mods
}

/// Corpse explosion base damage: the skill deals a share of the corpse's
/// maximum Life as base damage of a type, both given by its stat
/// ([`skill_stats::corpse_explosion_damage`]).
///
/// - Gate = the selected statSet's `explodeCorpse` (catalog
///   `StatSetDef::explode_corpse`, from the skill_overrides overlay; e.g.
///   DetonateDeadPlayer);
/// - Corpse life = the explicit corpse-Life assumption, otherwise
///   `monster_scaling.life_at(enemy_level)`;
/// - Injection = `<Type>DamageMin/Max` BASE, added to the skill's base.
///
/// Returns empty (zero injection) for a non-corpse skill or a skill without
/// such a stat.
pub(crate) fn corpse_explosion_modifiers(
    build: &Build,
    data: &BuildData,
    enemy_level: u32,
    group: &SocketGroup,
    skill: &ResolvedSkillLevel,
    skill_id: &str,
) -> Vec<Modifier> {
    let set_index = super::resolve::selected_group_effect(data, group)
        .filter(|effect| effect.skill_id == skill_id)
        .and_then(|effect| effect.stat_set_index);
    if !data.selected_set_explode_corpse(skill_id, set_index) {
        return Vec::new();
    }
    let configured_life = match build.config.raw_inputs.values.get("detonateDeadCorpseLife") {
        Some(ConfigInputValue::Number(value)) if value.is_finite() && *value >= 0.0 => Some(*value),
        _ => None,
    };
    let corpse_life = configured_life
        .unwrap_or_else(|| f64::from(data.constants.monster_scaling.life_at(enemy_level)));
    let mut mods = Vec::new();
    // A stat set that only poisons with the corpse's Life (Decompose's
    // cloud) and deals no damage of its own does not hit, so it cannot
    // critically hit; its explosion, with base Fire damage, does.
    let without_hit = skill.base_damage.iter().any(|ds| {
        ds.value != 0.0 && pobr_rules::rules::skill_stats::corpse_damage_without_hit(&ds.stat)
    }) && !skill.base_damage.iter().any(|ds| {
        ds.value != 0.0 && ds.stat.contains("minimum_base_") && ds.stat.ends_with("_damage")
    });
    if without_hit {
        mods.push(
            Modifier::flag("NeverCrit").with_origin(
                ModifierSource::new(SourceId::new(
                    SourceKind::SkillGem,
                    format!("skill.{skill_id}.corpseExplosion"),
                ))
                .with_raw_text("poisons as though dealing damage: no hit"),
            ),
        );
    }
    for ds in &skill.base_damage {
        if ds.value == 0.0 {
            continue;
        }
        let Some((damage_type, share)) =
            pobr_rules::rules::skill_stats::corpse_explosion_damage(&ds.stat, ds.value)
        else {
            continue;
        };
        let bonus = corpse_life * share;
        let origin = ModifierSource::new(SourceId::new(
            SourceKind::SkillGem,
            format!("skill.{skill_id}.corpseExplosion"),
        ))
        .with_raw_text(format!(
            "corpse explosion {bonus:.1} (corpse life {corpse_life} x {share}; {})",
            if configured_life.is_some() {
                "detonateDeadCorpseLife"
            } else {
                "monster life at enemy level"
            }
        ));
        for bound in ["Min", "Max"] {
            mods.push(
                Modifier::number(
                    format!("{damage_type:?}Damage{bound}"),
                    ModType::Base,
                    bonus,
                )
                .with_origin(origin.clone()),
            );
        }
    }
    mods
}

/// One level for corpse Life and enemy mitigation. Explicit options override
/// the build's input/placeholder. Otherwise ordinary monsters follow the
/// character, while Pinnacle/Uber use their preset's default/minimum level.
/// Every path respects the preset's level floor and the maximum enemy level.
pub(crate) fn resolved_enemy_level(
    build: &Build,
    data: &BuildData,
    options: &DataOrchestratorOptions,
    tier: EnemyTier,
) -> u32 {
    let presets = &data.constants.enemy_presets;
    let min_level = presets
        .tier_for(tier)
        .map_or_else(|| tier.min_level(), |preset| preset.min_level);
    let default_level = match tier {
        EnemyTier::Pinnacle | EnemyTier::Uber => min_level,
        EnemyTier::None | EnemyTier::Boss => build.character.level,
    };
    let level = if options.enemy_level != 0 {
        options.enemy_level
    } else {
        config_enemy_level(build).unwrap_or(default_level)
    };
    level.clamp(min_level, presets.max_enemy_level)
}

/// Crossbow reload data channel (matching vendor `CalcOffence.lua:1118-1122`'s
/// skillData assembly + `:283-320`'s calcCrossbowAmmoStats/calcCrossbowReloadTime data
/// fetching):
///
/// - Gate = main skill's `skill_types` includes `CrossbowSkill` and excludes `Grenade` /
///   `CrossbowAmmoSkill` (matching vendor `:1118`'s same three predicates; grenades
///   don't consume ammo);
/// - `CrossbowReloadTimeBase` BASE (seconds) ← the main-hand weapon's
///   `weapon.reload_time_ms` (WeaponTypes' ReloadTime; falls back to the overlay's
///   base_item_overrides, 33 crossbows already cataloged), divided by
///   `1 + (local reload speed + local attack speed) / 100` of that weapon. When the
///   weapon has no reload data (not holding a crossbow) → returns empty entirely
///   (matching vendor's baseReloadTime nil semantics);
/// - `CrossbowBoltCount` BASE ← the stat `base_number_of_crossbow_bolts` from the
///   sibling ammo skill in the same group (either directly in the group, or linked via
///   gem_effects' additional effects) (matching vendor's ammo skill modList transfer
///   `:303-307`). Not injected when there's no ammo data (the calc side falls back to a
///   minimum magazine of 1).
///
/// `ReloadSpeed`/`ChanceToNotConsumeAmmo`/`InstantReloadChance` mods go through the
/// generic modifier bus, aggregated on the calc side (`fill_crossbow_reload`).
pub(in crate::calc_orchestrator) fn crossbow_reload_modifiers(
    scope: super::super::SelectionScope<'_>,
    group: &SocketGroup,
    skill: &ResolvedSkillLevel,
    skill_id: &str,
) -> Vec<Modifier> {
    let (build, data) = (scope.build, scope.data);
    let mut gems = group.gem_inputs();
    if let (Some(selected), Some((gem_level, bonus_levels))) = (
        super::resolve::selected_group_effect(data, group),
        super::resolve::selected_effect_levels(scope, group),
    ) && let Some(gem) = gems.get_mut(selected.gem_index)
    {
        gem.gem_level = gem_level.saturating_add(bonus_levels);
    }
    let mut mods = pobr_rules::skill_env::crossbow_reload_modifiers(
        data,
        data,
        build,
        data,
        &gems,
        skill_id,
        super::resolve::gemling_quality_flag(build, data),
    );
    mods.extend(pobr_rules::skill_env::crossbow_ammo_cost_modifiers(
        data,
        &gems,
        skill_id,
        skill.mana_cost,
    ));
    mods
}

#[derive(Default)]
pub(crate) struct SkillModifierOptions {
    pub use_alt_quality: bool,
    pub passive_charge_double_chance: f64,
}

/// Map the resolved selected skill's stats with ordinary and enabled additional
/// quality added before mapping. Use the resolved base values: effective gem
/// levels can differ from the originating gem's level, including granted effects.
pub(crate) fn main_skill_modifiers(
    context: &mut CalculationContext,
    skill: &ResolvedSkillLevel,
    group: &SocketGroup,
    data: &BuildData,
    skill_id: &str,
    set_index: Option<u32>,
    options: SkillModifierOptions,
) -> Vec<Modifier> {
    let SkillModifierOptions {
        use_alt_quality,
        passive_charge_double_chance,
    } = options;
    let selected = super::resolve::selected_group_effect(data, group)
        .filter(|effect| effect.skill_id == skill_id);
    let quality = selected.as_ref().map_or_default(|gem| gem.quality);
    if let Some(requested) = selected.as_ref().and_then(|gem| gem.stat_set_index)
        && Some(requested) != set_index
        && let Some(form) = data.select_stat_set(skill_id, Some(requested))
    {
        context.support_limits.push(format!(
            "{skill_id}: active supports prevent the Infusion required by {}",
            form.set_id
        ));
    }
    let quality_stats = selected.map_or_else(Vec::new, |gem| {
        data.effect_stats_with_quality(skill_id, gem.gem_level, quality, set_index, use_alt_quality)
            .quality
    });
    context.stat_map_ctx().record_quality_issues(
        skill_id,
        quality,
        data.quality_applicability_issues(skill_id, quality, use_alt_quality),
    );
    let set_key = data.selected_set_key(skill_id, set_index);
    let gems = group.gem_inputs();
    let eg = group.enabled_group(&gems);
    let double_chance = pobr_rules::skill_env::group_consumed_charge_benefit_double_chance(
        &eg,
        data,
        skill_id,
        set_index,
        use_alt_quality,
    ) + passive_charge_double_chance;
    let mut mods = skill_base_modifiers(
        context,
        skill,
        skill_id,
        set_key.as_deref(),
        quality,
        quality_stats,
        double_chance,
    );
    // Supercharged Slam has a distinct first Aftershock radius. Secondary
    // sets append their own constants to the impact's, so the last one wins.
    if skill_id == "SuperchargedSlamPlayer"
        && let Some(radius) = data
            .skill_stat_sets
            .get(skill_id)
            .and_then(|sets| {
                sets.sets
                    .iter()
                    .find(|set| set.set_id == "SuperchargedSlamAftershockPlayer")
            })
            .and_then(|set| {
                set.constant_stats
                    .iter()
                    .rfind(|s| s.stat == "active_skill_base_area_of_effect_radius")
            })
    {
        mods.push(
            Modifier::number("AftershockRadiusBase", ModType::Base, radius.value).with_source(
                "skill.SuperchargedSlamAftershockPlayer.active_skill_base_area_of_effect_radius",
            ),
        );
    }
    if skill_id == "EarthquakePlayer"
        && data
            .select_stat_set(skill_id, set_index)
            .is_some_and(|set| set.set_id == "EarthquakeAftershockPlayer")
    {
        // The delayed ground eruption is already an Aftershock. Only the
        // initial impact can roll additional copies of itself.
        mods.push(
            Modifier::flag("EarthquakeAftershock").with_source("skill.EarthquakeAftershockPlayer"),
        );
    }
    if skill_id == "MountedChargePlayer" {
        // The DAT attack time and startup lock are both 500 ms. Movement
        // speed changes travel, whose distance and collision time are unknown.
        // Use the startup as the nominal interval for the DPS panel.
        if let Some(time) = skill.use_time_s.filter(|time| *time > 0.0) {
            mods.push(
                Modifier::number("SkillUseRate", ModType::Base, 1.0 / time)
                    .with_source("skill.MountedChargePlayer.attackTime"),
            );
        }
        if data
            .select_stat_set(skill_id, set_index)
            .is_some_and(|set| set.set_id == "MountedChargeBannerAuraPlayer")
        {
            // The Banners stat set describes the aura placed after the charge.
            // It inherits the parent's attack tags and multiplier without a hit.
            mods.push(
                Modifier::flag("DealNoDamage").with_source("skill.MountedChargeBannerAuraPlayer"),
            );
        }
    }
    // These old stat sets describe Corrupted Blood in damage/minute, not stored Life.
    if data.constants.poe_1_0_enemy_rules
        && matches!(
            skill_id,
            "TriggeredCorruptingCryPlayer"
                | "TriggeredCorruptingCryTwoPlayer"
                | "TriggeredCorruptingCryThreePlayer"
        )
        && skill.base_damage.iter().any(|s| {
            s.stat == "add_buff_to_target_skill_number_of_corrupted_blood_debuffs_to_inflict"
        })
    {
        mods.retain(|m| {
            !(m.name.as_str() == "PhysicalDot"
                && m.origin.as_ref().is_some_and(|origin| {
                    origin
                        .source_id
                        .id
                        .ends_with(".base_physical_damage_to_deal_per_minute")
                }))
        });
        context.support_limits.push(format!("{skill_id}: legacy Corrupted Blood stacks and physical damage per minute cannot supply the 1.0 stored amount"));
    }
    mods
}

/// The main skill's **unselected statSet** global-only merge (matching PoB2's
/// `calcs.mergeSkillInstanceMods`, `Modules/CalcActiveSkill.lua:124-140`): for every
/// vendor-exported set other than the selected one, only its stats' statmap entries
/// carrying a `GlobalEffect` tag (`isGlobalEffect`, `:68-80`) get injected as a
/// modOrGroup; a stat that's already accounted for globally by the selected set is
/// skipped entirely (`selectedGlobalStats`, `:104-107`).
///
/// Data source = [`BuildData::unselected_set_stats`] (matching buildSkillInstanceStats
/// table semantics, quality stacked per set, same stats merged); mapping =
/// `stat_map_engine::map_stat_global_only` (the per-set override chain is looked up by
/// **this unselected set's** set_key).
///
/// **First-batch boundary**: the `GlobalEffect` tag itself is still outside the tag
/// translation boundary (the buff domain gets wired up with buff_pass) —
/// currently a global entry is entirely Unsupported and injects nothing; this
/// wiring is the structural groundwork. Once it's connected, injections will
/// automatically be produced (FlameWall's projectile buff etc.). Zero values
/// are skipped (matching every other fetch point's semantics).
pub(crate) fn unselected_set_global_modifiers(
    context: &mut CalculationContext,
    group: &SocketGroup,
    data: &BuildData,
    skill_id: &str,
    set_index: Option<u32>,
    use_alt_quality: bool,
) -> Vec<Modifier> {
    let Some(gem) = super::resolve::selected_group_effect(data, group)
        .filter(|effect| effect.skill_id == skill_id)
    else {
        return Vec::new();
    };
    let unselected = data.unselected_set_stats_with_quality(
        gem.skill_id,
        gem.gem_level,
        gem.quality,
        set_index,
        use_alt_quality,
    );
    if unselected.is_empty() {
        return Vec::new();
    }
    let Some(catalog) = context.catalog.clone() else {
        return Vec::new(); // No catalog: the data channel misses entirely, matching mapped_stat_modifiers's semantics.
    };
    // selectedGlobalStats accounting (:104-106): a stat in the selected set's stats
    // table that's already accounted for globally isn't re-injected from the
    // unselected sets (the onlyGlobals stage's accounting is unchanged, the stat-level
    // skip is equivalent to :107).
    let selected_key = data.selected_set_key(gem.skill_id, set_index);
    let selected_stats = data.effect_stats_with_quality(
        gem.skill_id,
        gem.gem_level,
        gem.quality,
        set_index,
        use_alt_quality,
    );
    let selected_globals: std::collections::HashSet<&str> = selected_stats
        .all()
        .filter(|ds| {
            stat_map_engine::stat_has_global_mods(
                &catalog,
                skill_id,
                selected_key.as_deref(),
                &ds.stat,
            )
        })
        .map(|ds| ds.stat.as_str())
        .collect();
    let mut mods = Vec::new();
    for set in &unselected {
        for ds in &set.stats {
            if ds.value == 0.0 || selected_globals.contains(ds.stat.as_str()) {
                continue;
            }
            let outcome = stat_map_engine::map_stat_global_only(
                &catalog,
                skill_id,
                Some(&set.set_key),
                &ds.stat,
                ds.value,
            );
            let items = match outcome {
                MappedOutcome::Mapped(items) => items,
                MappedOutcome::Unsupported(reason) => {
                    if context.mode == super::super::StatMapMode::Compare {
                        context
                            .compare_records
                            .push(super::super::StatMapCompareRecord {
                                stat: ds.stat.clone(),
                                label: format!(
                                    "skill.{skill_id}.set{}.unselected-global",
                                    set.set_key
                                ),
                                classification: "unsupported",
                                detail: format!("unsupported:{}: {reason:?}", reason.category()),
                            });
                    }
                    continue;
                }
                MappedOutcome::Unknown => continue,
            };
            for item in items {
                let MappedItem::Modifier(modifier) = item else {
                    continue; // SkillData: no consumer.
                };
                let origin = ModifierSource::new(SourceId::new(
                    SourceKind::SkillGem,
                    format!("skill.{skill_id}.set{}.{}", set.set_key, ds.stat),
                ))
                .with_raw_text(format!(
                    "unselected statSet {} global {} ({})",
                    set.set_id, ds.stat, ds.value
                ));
                mods.push(modifier.with_origin(origin));
            }
        }
    }
    mods
}

/// Whether this is a non-weapon-attack off-hand weapon base damage stat (consumed as a
/// weapon source by `non_weapon_attack_contribution`, so excluded from the stat-map
/// injection path to avoid double-counting).
pub(crate) fn is_off_hand_weapon_base_stat(stat: &str) -> bool {
    pobr_rules::skill_env::is_off_hand_weapon_base_stat(stat)
}

/// Maps the **compatible support gems'** per-level stats in the main skill's group
/// through [`map_skill_stat`] into SupportGem-attributed modifiers, injected into the
/// supported skill (e.g. "added lightning damage" → `LightningDamageMin/Max` BASE,
/// "more damage" → `Damage` MORE).
///
/// Before injection, [`judge_group_supports`] produces the compatible list: **a rejected
/// support doesn't participate at all** (neither its numeric values nor its
/// manaMultiplier applies, matching PoB2's `CalcActiveSkill.lua:210-214` semantics of
/// only putting compatible supports into effectList).
///
/// The current scope is **global** (correct semantics under a single-main-skill build:
/// every support's multiplier applies to the one skill being calculated); per-skill tag
/// isolation for multiple main skills (applying only to the supported skill) is deferred
/// until the flag system is wired up. The active main skill's own damage is already
/// injected by [`skill_base_modifiers`]; this only handles supports.
pub(crate) fn support_modifiers(
    context: &mut CalculationContext,
    group: &SocketGroup,
    data: &BuildData,
    active_skill_id: &str,
    host_stat_set_index: Option<u32>,
    use_alt_quality: bool,
    equipped_weapon_classes: Option<&[String]>,
) -> Vec<Modifier> {
    let gems = group.gem_inputs();
    let eg = group.enabled_group(&gems);
    let mut limits = Vec::new();
    let mut ctx = context.stat_map_ctx();
    let mods = pobr_rules::skill_env::support_modifiers_with_limits_and_weapons(
        &mut ctx,
        &eg,
        data,
        pobr_rules::skill_env::SupportHost {
            skill_id: active_skill_id,
            stat_set_index: host_stat_set_index,
            use_alt_quality,
            equipped_weapon_classes,
        },
        &mut limits,
    );
    if context.is_trigger_source {
        for limit in &mut limits {
            limit.insert_str(0, "TriggerSource:");
        }
    }
    context.support_limits.extend(limits);
    mods
}

/// The base Life and resistances of the totem the selected skill uses: the
/// group's totem-summoning gem (or the main skill itself) places the
/// monster of [`BuildData::totems`]. Life is
/// `floor(DefaultMonsterStats.AllyLife[level] × MonsterVarieties.LifeMultiplier)`,
/// with the level from the game's `MinionGemLevelScaling` (2 × gem level)
/// for that gem's effective level. The totem uses no other minion table:
/// this is the same scaling minions use, without an in-game measurement.
pub(in crate::calc_orchestrator) fn totem_base_modifiers(
    scope: super::super::SelectionScope<'_>,
    group: &SocketGroup,
    skill_id: &str,
    final_types: &[String],
) -> Vec<Modifier> {
    if !final_types
        .iter()
        .any(|t| t == "SummonsTotem" || t == "UsedByTotem")
    {
        return Vec::new();
    }
    let (build, data) = (scope.build, scope.data);
    let gem = group
        .gem_skills
        .iter()
        .filter(|gem| gem.enabled && data.totems.contains_key(&gem.skill_id))
        .find(|gem| gem.skill_id == skill_id)
        .or_else(|| {
            group
                .gem_skills
                .iter()
                .find(|gem| gem.enabled && data.totems.contains_key(&gem.skill_id))
        });
    let Some(gem) = gem else {
        return Vec::new();
    };
    let totem = data.totems[&gem.skill_id];
    let level = gem
        .gem_level
        .saturating_add(gem.global_level_bonus.unwrap_or_else(|| {
            super::resolve::additional_gem_levels(scope, &gem.skill_id, gem.corrupted)
        }))
        .saturating_add(super::resolve::support_granted_gem_levels(
            group,
            scope,
            &gem.skill_id,
        ));
    let monster_level = pobr_calc::calc::minion_level_from_gem_level(level);
    let ally_life = data.constants.monster_scaling.ally_life_at(monster_level);
    let life = (f64::from(ally_life) * totem.life_multiplier).floor();
    let origin = |name: &str, text: String| {
        ModifierSource::new(SourceId::new(
            SourceKind::SkillGem,
            format!("skill.{}.{name}", gem.skill_id),
        ))
        .with_raw_text(text)
    };
    let mut modifiers = vec![
        Modifier::number("TotemLifeBase", ModType::Base, life).with_origin(origin(
            "TotemLifeBase",
            format!(
                "level {monster_level} totem: AllyLife {ally_life} x LifeMultiplier {}",
                totem.life_multiplier
            ),
        )),
    ];
    // Armour and Evasion: the level's `DefaultMonsterStats` value
    // (`base/monster_scaling.json`) times the
    // monster type's `MonsterTypes.Armour` / `Evasion` percentage.
    for (name, table, factor) in [
        (
            "TotemArmourBase",
            data.constants.monster_scaling.armour_at(monster_level),
            totem.armour,
        ),
        (
            "TotemEvasionBase",
            data.constants.monster_scaling.evasion_at(monster_level),
            totem.evasion,
        ),
    ] {
        let value = (f64::from(table) * factor).floor();
        if value > 0.0 {
            modifiers.push(
                Modifier::number(name, ModType::Base, value).with_origin(origin(
                    name,
                    format!("level {monster_level} totem: DefaultMonsterStats {table} x MonsterTypes {factor}"),
                )),
            );
        }
    }
    if totem.energy_shield_from_life > 0.0 {
        modifiers.push(
            Modifier::number(
                "TotemEnergyShieldFromLife",
                ModType::Base,
                totem.energy_shield_from_life,
            )
            .with_origin(origin(
                "TotemEnergyShieldFromLife",
                "totem monster MonsterTypes.EnergyShieldFromLife".into(),
            )),
        );
    }
    // The totem gem's `base_number_of_totems_allowed` (a constant or a level
    // stat: 1 for Shockwave Totem, 2 for a level-20 Spell Totem) is the base
    // of the totem limit, whichever skill the totem uses.
    let stats = data.effect_stats_with_quality(
        &gem.skill_id,
        level,
        gem.quality,
        gem.stat_set_index,
        super::resolve::gemling_quality_flag(build, data),
    );
    let limit: f64 = stats
        .all()
        .filter(|stat| stat.stat == "base_number_of_totems_allowed")
        .map(|stat| stat.value)
        .sum();
    if limit != 0.0 {
        modifiers.push(
            Modifier::number("TotemLimitBase", ModType::Base, limit).with_origin(origin(
                "base_number_of_totems_allowed",
                format!("{} base_number_of_totems_allowed ({limit})", gem.skill_id),
            )),
        );
    }
    // A skill a meta totem uses (Spell Totem / Ancestral Warrior Totem) reads the
    // totem gem's own level stats; the main skill's stats are already mapped.
    if gem.skill_id != skill_id {
        for stat in stats.all() {
            let (name, mod_type) = match stat.stat.as_str() {
                "totem_elemental_resistance_%" => ("TotemElementalResist", ModType::Base),
                "totem_chaos_resistance_%" => ("TotemChaosResist", ModType::Base),
                "totem_maximum_all_elemental_resistances_%" => {
                    ("TotemElementalResistMax", ModType::Base)
                }
                "non_modifiable_totem_limit" => ("ActiveTotemLimit", ModType::Override),
                _ => continue,
            };
            if stat.value != 0.0 {
                modifiers.push(
                    Modifier::number(name, mod_type, stat.value).with_origin(origin(
                        &stat.stat,
                        format!("{} {} ({})", gem.skill_id, stat.stat, stat.value),
                    )),
                );
            }
        }
    }
    for (element, value) in ["Fire", "Cold", "Lightning", "Chaos"]
        .into_iter()
        .zip(totem.resistances)
    {
        if value != 0.0 {
            let name = format!("Totem{element}Resist");
            modifiers.push(
                Modifier::number(name.as_str(), ModType::Base, value).with_origin(origin(
                    &name,
                    format!("totem monster base {element} resistance"),
                )),
            );
        }
    }
    modifiers
}

/// The action that places a proxy comes from its summoning skill, not from
/// the attack or spell the proxy performs. CastTime is in milliseconds.
pub(crate) fn skill_timing_modifiers(
    data: &BuildData,
    group: &SocketGroup,
    skill_id: &str,
    final_types: &[String],
) -> Vec<Modifier> {
    let has = |kind: &str| final_types.iter().any(|t| t == kind);
    let main = data.granted_effects.get(skill_id);
    let totem = has("SummonsTotem") || has("UsedByTotem");
    let placement = if totem {
        group
            .gem_skills
            .iter()
            .filter_map(|gem| data.granted_effects.get(&gem.skill_id))
            .find(|effect| effect.skill_types.iter().any(|t| t == "SummonsTotem"))
            .or(main)
            .and_then(|effect| effect.cast_time)
    } else {
        None
    };
    let mut modifiers: Vec<_> = [
        ("SkillTotemPlacementTimeBase", placement),
        (
            "SkillWarcryCastTimeBase",
            main.filter(|_| has("Warcry"))
                .and_then(|effect| effect.cast_time),
        ),
        (
            "SkillTrapThrowingTimeBase",
            main.filter(|_| has("Trap"))
                .and_then(|effect| effect.cast_time),
        ),
        (
            "SkillMineLayingTimeBase",
            main.filter(|_| has("Mine"))
                .and_then(|effect| effect.cast_time),
        ),
    ]
    .into_iter()
    .filter_map(|(name, time)| {
        time.filter(|time| *time > 0).map(|time| {
            Modifier::number(name, ModType::Base, time as f64 / 1000.0).with_origin(
                ModifierSource::new(SourceId::new(SourceKind::SkillGem, format!("skill.{name}"))),
            )
        })
    })
    .collect();
    // A granted meteor's cadence belongs to its originating gem. Retain
    // the parent's level and quality when its active effect is selected.
    if let Some(selected) = super::resolve::selected_group_effect(data, group)
        && selected.skill_id == skill_id
    {
        let gems = group.gem_inputs();
        if let Some(parent) = gems.get(selected.gem_index)
            && parent.skill_id != skill_id
        {
            let stats = data.effect_stats(&parent.skill_id, parent.gem_level, parent.quality, None);
            let all: Vec<_> = stats.all().cloned().collect();
            for stat in all
                .iter()
                .filter(|s| s.stat == "walking_calamity_spawn_meteor_every_ms")
            {
                let origin = ModifierSource::new(SourceId::new(
                    SourceKind::SkillGem,
                    format!("skill.{}.{}", parent.skill_id, stat.stat),
                ))
                .with_raw_text(stat.stat.clone());
                modifiers.extend(
                    pobr_rules::rules::skill_stats::granted_skill_modifiers(
                        &stat.stat, stat.value, &all,
                    )
                    .into_iter()
                    .map(|modifier| modifier.with_origin(origin.clone())),
                );
            }
        }
    }
    modifiers
}
