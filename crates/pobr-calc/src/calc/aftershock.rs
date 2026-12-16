//! Game keywords Aftershocks and Surpassing Chance. Unless the skill says
//! otherwise, an Aftershock repeats the impact's damage in the same area.
//! The overlap is a single-target assumption, not a second accuracy roll.
//! https://www.poe2wiki.net/wiki/Aftershocks
//! https://www.poe2wiki.net/wiki/Surpassing_chance

use super::PassCondition;
use crate::{CalcConfig, ModDb};
use pobr_data::prelude::*;

pub(super) fn prepare(db: &ModDb, cfg: &mut CalcConfig) {
    // SupportAftershockChancePlayer excludes Triggered, UsedByProxy and
    // Persistent. A supported totem or trap can also carry its own type.
    let own = !cfg.skip_slam_aftershocks
        && cfg.skill_types_contain(SkillTypes::SLAM | SkillTypes::ATTACK)
        && !cfg.skill_types_intersect(
            SkillTypes::TRIGGERED
                | SkillTypes::USED_BY_PROXY
                | SkillTypes::USED_BY_TOTEM
                | SkillTypes::SUMMONS_TOTEM
                | SkillTypes::TRAPPED
                | SkillTypes::REMOTE_MINED
                | SkillTypes::PERSISTENT
                | SkillTypes::MINION,
        )
        && !db.flag(cfg, "SkillIsTriggered");
    cfg.set_pass_condition(PassCondition::SelfUsedSlam, own);
}

/// Expected hits per use in one weapon pass. The impact is absent in an
/// Aftershock-only stat set. Keep damage per Aftershock separate from count.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Aftershocks {
    pub chance: f64,
    pub hits: f64,
    pub impact: f64,
    pub damage: f64,
}

impl Default for Aftershocks {
    fn default() -> Self {
        Self {
            chance: 0.0,
            hits: 0.0,
            impact: 1.0,
            damage: 1.0,
        }
    }
}

impl Aftershocks {
    pub fn damage_factor(self) -> f64 {
        self.impact + self.hits * self.damage
    }
}

pub(super) fn resolve(db: &ModDb, cfg: &CalcConfig) -> Aftershocks {
    let mut result = Aftershocks::default();
    if !cfg.skill_types_contain(SkillTypes::ATTACK | SkillTypes::SLAM) {
        return result;
    }
    // Supercharged Slam releases one Aftershock per stage. Add extra ones
    // once per use, never once per stage or recursively on an Aftershock.
    if db.flag(cfg, "ChannelStageAftershocks") {
        result.hits = cfg.multiplier(super::channel::STAGES);
        if db.flag(cfg, "ChannelAftershocksOnly") {
            result.impact = 0.0;
        }
    }
    if cfg.skip_slam_aftershocks {
        return result;
    }
    if db.flag(cfg, "EarthquakeAftershock") {
        result.impact = 0.0;
        result.hits = 1.0;
    } else {
        // virtual_{main,off}_hand_slam_surpassing_aftershock_chance_%:
        // each full 100% is guaranteed and the remainder rolls once.
        result.chance = db
            .sum_by_name(ModType::Base, cfg, &["AftershockChance"])
            .max(0.0);
        result.hits += result.chance / 100.0;
        let cascade = db
            .sum_by_name(ModType::Base, cfg, &["CascadeAftershocks"])
            .max(0.0);
        if cascade > 0.0 {
            // number_of_dual_cascade_aftershocks (Tectonic Slams): displaced
            // cascade Aftershock(s) on each eligible use.
            result.hits += cfg
                .multiplier_if_set("CascadeAftershockHits")
                .filter(|v| v.is_finite())
                .unwrap_or(cascade)
                .clamp(0.0, cascade);
        }
        let third = db.sum_by_name(ModType::Base, cfg, &["ThirdSlamAftershocks"]);
        if third > 0.0 {
            // num_cascade_aftershocks_every_third_slam: three displaced
            // areas on every third eligible use, averaged over that cycle.
            result.hits += cfg
                .multiplier_if_set("ThirdSlamAftershockHits")
                .filter(|v| v.is_finite())
                .unwrap_or(third)
                .clamp(0.0, third)
                / 3.0;
        }
    }
    if result.hits > 0.0 {
        result.hits *= cfg
            .multiplier_if_set("AftershockOverlap")
            .filter(|v| v.is_finite())
            .unwrap_or(100.0)
            .clamp(0.0, 100.0)
            / 100.0;
        result.damage = db.more_by_name(cfg, &["AftershockDamage"]).max(0.0);
    }
    result
}
