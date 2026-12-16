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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Modifier;

    fn slam_cfg() -> CalcConfig {
        let mut cfg = CalcConfig::attack();
        cfg.skill_types |= SkillTypes::ATTACK | SkillTypes::SLAM;
        cfg
    }

    #[test]
    fn prepare_sets_self_used_slam_only_for_untriggered_non_proxy_slams() {
        let db = ModDb::new();
        let mut own = slam_cfg();
        prepare(&db, &mut own);
        assert!(own.condition(PassCondition::SelfUsedSlam.as_str()));

        // Non-slam attack is excluded.
        let mut non_slam = CalcConfig::attack();
        non_slam.skill_types |= SkillTypes::ATTACK;
        prepare(&db, &mut non_slam);
        assert!(!non_slam.condition(PassCondition::SelfUsedSlam.as_str()));

        // skip_slam_aftershocks excludes SelfUsedSlam.
        let mut skipped = slam_cfg();
        skipped.skip_slam_aftershocks = true;
        prepare(&db, &mut skipped);
        assert!(!skipped.condition(PassCondition::SelfUsedSlam.as_str()));

        // Each proxy/triggered/persistent/minion skill type excludes SelfUsedSlam.
        for excluded in [
            SkillTypes::TRIGGERED,
            SkillTypes::USED_BY_PROXY,
            SkillTypes::USED_BY_TOTEM,
            SkillTypes::SUMMONS_TOTEM,
            SkillTypes::TRAPPED,
            SkillTypes::REMOTE_MINED,
            SkillTypes::PERSISTENT,
            SkillTypes::MINION,
        ] {
            let mut cfg = slam_cfg();
            cfg.skill_types |= excluded.clone();
            prepare(&db, &mut cfg);
            assert!(
                !cfg.condition(PassCondition::SelfUsedSlam.as_str()),
                "excluded type {excluded:?} must clear SelfUsedSlam"
            );
        }

        // ModDb `SkillIsTriggered` also excludes SelfUsedSlam.
        let mut triggered_db = ModDb::new();
        triggered_db.add_mod(Modifier::flag("SkillIsTriggered"));
        let mut cfg = slam_cfg();
        prepare(&triggered_db, &mut cfg);
        assert!(!cfg.condition(PassCondition::SelfUsedSlam.as_str()));
    }

    #[test]
    fn resolve_computes_surpassing_cascade_third_slam_overlap_and_damage_scaling() {
        let mut db = ModDb::new();
        db.add_list([
            Modifier::number("AftershockChance", ModType::Base, 150.0),
            Modifier::number("CascadeAftershocks", ModType::Base, 2.0),
            Modifier::number("ThirdSlamAftershocks", ModType::Base, 3.0),
            Modifier::number("AftershockDamage", ModType::More, 20.0),
        ]);
        let mut cfg = slam_cfg();
        // Default overlap 100%, full cascade (2), full third slam (3 / 3 = 1):
        // hits = 1.5 + 2.0 + 1.0 = 4.5, damage = 1.2, damage_factor = 1 + 4.5 * 1.2 = 6.4.
        let full = resolve(&db, &cfg);
        assert_eq!(full.chance, 150.0);
        assert_eq!(full.impact, 1.0);
        assert!((full.hits - 4.5).abs() < 1e-9);
        assert!((full.damage - 1.2).abs() < 1e-9);
        assert!((full.damage_factor() - 6.4).abs() < 1e-9);

        // Explicit clamped multipliers: cascade=5 -> 2, third=1.5 -> 0.5/use, overlap=50% -> half hits.
        cfg.multipliers.insert("CascadeAftershockHits".into(), 5.0);
        cfg.multipliers
            .insert("ThirdSlamAftershockHits".into(), 1.5);
        cfg.multipliers.insert("AftershockOverlap".into(), 50.0);
        let partial = resolve(&db, &cfg);
        assert!((partial.hits - (1.5 + 2.0 + 0.5) * 0.5).abs() < 1e-9);

        // Non-finite overlap falls back to 100%.
        cfg.multipliers.insert("AftershockOverlap".into(), f64::NAN);
        let fallback = resolve(&db, &cfg);
        assert!((fallback.hits - 4.0).abs() < 1e-9);
    }

    #[test]
    fn resolve_handles_channel_stages_earthquake_and_skip_flag() {
        // Channel stage aftershocks survive `skip_slam_aftershocks = true`, ignoring generic chance.
        let mut db = ModDb::new();
        db.add_list([
            Modifier::flag("ChannelStageAftershocks"),
            Modifier::flag("ChannelAftershocksOnly"),
            Modifier::number("AftershockChance", ModType::Base, 100.0),
        ]);
        let mut cfg = slam_cfg();
        cfg.skip_slam_aftershocks = true;
        cfg.multipliers
            .insert(super::super::channel::STAGES.into(), 3.0);
        let staged = resolve(&db, &cfg);
        assert_eq!(staged.impact, 0.0);
        assert_eq!(staged.hits, 3.0);
        assert_eq!(staged.chance, 0.0);

        // EarthquakeAftershock replaces impact with 1 aftershock hit.
        let mut eq_db = ModDb::new();
        eq_db.add_mod(Modifier::flag("EarthquakeAftershock"));
        let eq = resolve(&eq_db, &slam_cfg());
        assert_eq!(eq.impact, 0.0);
        assert_eq!(eq.hits, 1.0);
    }
}
