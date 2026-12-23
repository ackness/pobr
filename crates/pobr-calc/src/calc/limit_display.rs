//! Calcs views of limits, speed and recovery multipliers, attribute
//! requirement multipliers and non-damaging ailment maximums. Each value is
//! read from the helper the calculation itself uses (or, for a value only
//! computed inside another stage, retained by that stage); nothing here
//! evaluates a mechanic a second time.
use pobr_data::prelude::{ModType, SkillTypes};

use super::{Env, ailment_apply::AppliedAilments, survivability::RecoupResource};

/// Values that the calculation resolves for other purposes and the sidebar
/// only displays. Multipliers are neutral at 1; the default (all zero) is the
/// table before any calculation.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LimitViews {
    /// Usable Charm slots (`charm_slots`).
    pub charm_limit: f64,
    pub charm_slot_cap: f64,
    /// The player's own curse and mark limits. `OutputTable::enemy_curse_limit`
    /// is the largest limit among all curse casters, so it can be higher.
    pub enemy_curse_limit: f64,
    pub enemy_mark_limit: f64,
    /// How many runes the selected Hazard skill can have placed at once
    /// (`rune_hazard_base_number_of_runes_allowed`, Conductive Runes: 20); 0
    /// for any other skill.
    pub hazard_rune_limit: f64,
    /// Player-wide cap shared by placed traps. Shown for trap skills or with a limit modifier.
    pub trap_limit: Option<f64>,
    /// Concurrent orbs for the selected skill, when its stat set supplies a base limit.
    pub orb_limit: Option<f64>,
    /// Extra concurrent orbs for an Orb skill whose base limit is unavailable.
    pub additional_orb_limit: Option<f64>,
    /// Player-wide cap shared by Shades, shown on skills that create Shades.
    pub shade_limit: Option<f64>,
    /// Lifetime of a Shade in seconds.
    pub shade_duration: Option<f64>,
    /// Explicit allowance granted by the two-different-Companions modifier.
    pub different_companion_allowance: Option<f64>,
    /// Explicit allowance for Unique Tamed Beasts (`The Natural Order`).
    pub unique_tamed_beast_limit: Option<f64>,
    pub action_speed_mod: f64,
    /// Movement speed before action speed is applied.
    pub movement_speed_mod: f64,
    pub light_radius_mod: f64,
    /// Flat Freeze Threshold additions (`FreezeThreshold` BASE, including the share of maximum Energy
    /// Shield). The multiplier and modeled total are displayed separately.
    pub freeze_threshold_added: f64,
    pub freeze_threshold_mod: f64,
    /// The total: the Ailment Threshold plus what the build adds, times the Freeze Threshold modifiers. The game
    /// computes the chance to Freeze against the target's Ailment Threshold, which is the base taken here; the
    /// order of the flat additions and the increases is the Ailment Threshold's own. No in-game measurement.
    pub freeze_threshold: f64,
    pub life_recovery_rate_mod: f64,
    pub mana_recovery_rate_mod: f64,
    pub energy_shield_recovery_rate_mod: f64,
    /// `LowPoolThreshold` as a percentage, or its `LowLifePercentage` override.
    pub low_life_percentage: f64,
    pub low_life_override: Option<f64>,
    /// The share of maximum Life and Mana that is not permanently reserved
    /// (`survivability::cancellable_reservation_percent`), and the permanent
    /// percentage it is derived from.
    pub life_cancellable_reservation: f64,
    pub mana_cancellable_reservation: f64,
    pub life_permanent_reserved: f64,
    pub mana_permanent_reserved: f64,
    /// `FullLifePercentage`: the share of maximum Life at or above which the
    /// character counts as on Full Life, and the override that set it.
    pub full_life_percentage: f64,
    pub full_life_override: Option<f64>,
    /// `FullManaPercentage`: the same threshold for Full Mana (Idle Hands).
    pub full_mana_percentage: f64,
    pub full_mana_override: Option<f64>,
    /// The generic skill duration modifier, from the same terms the skill
    /// duration uses (`skill_mechanics::duration_modifier_terms`).
    pub duration_mod: f64,
    pub duration_increased: f64,
    pub duration_more: f64,
    /// How many enemies the selected Strike skill targets (0 for any other
    /// skill) and the additional targets it was granted.
    pub strike_targets: f64,
    pub strike_skill: bool,
    pub additional_strike_targets: f64,
    pub lowest_attribute: f64,
    pub global_gem_attribute_requirements: f64,
    pub global_item_attribute_requirements: f64,
    pub global_weapon_attribute_requirements: f64,
    /// Chill and Shock as resolved by the enemy-ailment stage.
    pub applied: AppliedAilments,
}

/// Stores the values that are not computed by the sidebar itself.
pub(super) fn fill(env: &mut Env) {
    let db = &env.player.mod_db;
    let cfg = &env.cfg;
    let [gem, item, weapon] = super::skill_mechanics::global_requirement_modifiers(db, cfg);
    let views = &mut env.player.output.limit_views;
    views.charm_slot_cap = cfg.constants.game().charm_limit_cap;
    views.charm_limit = super::env_finalize::charm_slots(db, cfg);
    views.enemy_curse_limit = super::buff_pass::player_curse_limit(db, cfg);
    views.enemy_mark_limit = super::buff_pass::player_mark_limit(db, cfg);
    let can_capture_unique = db.flag(cfg, "CanCaptureUniqueBeasts");
    let unique_beast_limit = db
        .sum_by_name(ModType::Base, cfg, &["UniqueTamedBeastLimit"])
        .max(0.0);
    views.unique_tamed_beast_limit =
        (can_capture_unique || unique_beast_limit > 0.0).then_some(unique_beast_limit);
    views.hazard_rune_limit = db
        .sum_by_name(ModType::Base, cfg, &["HazardRuneLimit"])
        .max(0.0);
    views.life_recovery_rate_mod =
        super::survivability::recoup_recovery_rate(db, cfg, RecoupResource::Life);
    views.mana_recovery_rate_mod =
        super::survivability::recoup_recovery_rate(db, cfg, RecoupResource::Mana);
    views.energy_shield_recovery_rate_mod =
        super::survivability::recoup_recovery_rate(db, cfg, RecoupResource::EnergyShield);
    views.low_life_override = db
        .override_(cfg, "LowLifePercentage")
        .map(|v| v.clamp(0.0, 100.0));
    views.low_life_percentage = low_life_percentage(db, cfg);
    views.life_permanent_reserved =
        super::survivability::permanent_reserved_percent(db, cfg, "Life");
    views.mana_permanent_reserved =
        super::survivability::permanent_reserved_percent(db, cfg, "Mana");
    views.life_cancellable_reservation =
        super::survivability::cancellable_reservation_percent(views.life_permanent_reserved);
    views.mana_cancellable_reservation =
        super::survivability::cancellable_reservation_percent(views.mana_permanent_reserved);
    views.full_life_override = db.override_(cfg, "FullLifePercentage");
    views.full_life_percentage = views
        .full_life_override
        .unwrap_or(DEFAULT_FULL_LIFE_PERCENTAGE);
    views.full_mana_override = db.override_(cfg, "FullManaPercentage");
    views.full_mana_percentage = views
        .full_mana_override
        .unwrap_or(DEFAULT_FULL_LIFE_PERCENTAGE);
    let duration =
        super::skill_mechanics::duration_modifier_terms(db, cfg, Some("PrimaryDuration"));
    views.duration_increased = duration.increased;
    views.duration_more = duration.more;
    views.duration_mod = duration.value();
    views.strike_skill = cfg.skill_types_intersect(SkillTypes::MELEE_SINGLE_TARGET);
    views.additional_strike_targets =
        db.sum_by_name(ModType::Base, cfg, &["AdditionalStrikeTarget"]);
    views.strike_targets = if views.strike_skill {
        1.0 + views.additional_strike_targets
    } else {
        0.0
    };
    views.lowest_attribute = cfg.stat("LowestAttribute");
    views.global_gem_attribute_requirements = gem;
    views.global_item_attribute_requirements = item;
    views.global_weapon_attribute_requirements = weapon;
    views.applied = env.applied_ailments;
}

/// Full Life means no Life is missing: the character is at 100% of maximum
/// Life unless a `full_life_threshold_%_override` lowers the bar. The game
/// exports no constant for it and there is no in-game measurement. Full Mana
/// uses the same default (`full_mana_threshold_%_override` lowers it).
pub const DEFAULT_FULL_LIFE_PERCENTAGE: f64 = 100.0;

/// The game's `LowPoolThreshold` as a percentage, the same constant that
/// decides the automatic Low Life condition.
pub fn low_pool_percentage(cfg: &crate::CalcConfig) -> f64 {
    cfg.constants.game().low_pool_threshold * 100.0
}

/// Effective Low Life threshold (percentage, 0-100), honoring any
/// `LowLifePercentage` override (e.g. Coward's Legacy: 75%).
pub fn low_life_percentage(db: &crate::ModDb, cfg: &crate::CalcConfig) -> f64 {
    db.override_(cfg, "LowLifePercentage")
        .unwrap_or_else(|| low_pool_percentage(cfg))
        .clamp(0.0, 100.0)
}

/// Effective Low Mana threshold (percentage, 0-100), honoring any
/// `LowManaPercentage` override.
pub fn low_mana_percentage(db: &crate::ModDb, cfg: &crate::CalcConfig) -> f64 {
    db.override_(cfg, "LowManaPercentage")
        .unwrap_or_else(|| low_pool_percentage(cfg))
        .clamp(0.0, 100.0)
}
