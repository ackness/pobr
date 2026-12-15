//! Flameblast releases once after channelling its chosen stages. Its game
//! stats give the per-stage bonus, maximum stages, minimum channel time and
//! release animation. The default is the first stage, not zero stages.

use super::{MinimalInput, PassMultiplier, offence, skill_use_time};
use crate::{CalcConfig, ModDb};
use pobr_data::prelude::*;

pub const STAGE: &str = "FlameblastStage";
pub const MAX_STAGES: &str = "FlameblastMaxStages";
pub const MIN_CHANNEL: &str = "FlameblastMinimumChannelTime";
pub const RELEASE: &str = "FlameblastReleaseTime";
pub const BURGEON_CAP: &str = "BurgeonDamageCap";

pub(crate) fn configure(db: &ModDb, cfg: &mut CalcConfig) {
    if let Some(stage) = stages(db, cfg) {
        cfg.multipliers.insert(STAGE.into(), stage);
    }
}

fn stages(db: &ModDb, cfg: &CalcConfig) -> Option<f64> {
    let maximum = db.sum_by_name(ModType::Base, cfg, &[MAX_STAGES]);
    (maximum >= 1.0).then(|| {
        cfg.multiplier_if_set(STAGE)
            .unwrap_or(1.0)
            .floor()
            .clamp(1.0, maximum)
    })
}

fn channel_time(db: &ModDb, cfg: &CalcConfig, stages: f64, stage_time: f64) -> f64 {
    let minimum = db.sum_by_name(ModType::Base, cfg, &[MIN_CHANNEL]) / 1000.0;
    (stage_time * stages).max(minimum)
}

/// Time for the chosen stages, then the release. Cast speed shortens the
/// stages. The action speed factor applies to the whole use in the rate pass.
pub(crate) fn release_time(db: &ModDb, cfg: &CalcConfig, stage_time: f64) -> f64 {
    stages(db, cfg).map_or(stage_time, |count| {
        let release = db.sum_by_name(ModType::Base, cfg, &[RELEASE]) / 1000.0;
        channel_time(db, cfg, count, stage_time) + release
    })
}

/// Time spent channelling before release, using the same speed and minimum as
/// the use rate. Neither the release animation nor cooldown adds channel time.
pub(crate) fn effective_channel_time(
    db: &ModDb,
    cfg: &CalcConfig,
    input: &MinimalInput,
) -> Option<f64> {
    let stages = stages(db, cfg)?;
    let stage_rate = offence::scaled_skill_rate(db, cfg, input);
    let action_speed = skill_use_time::action_speed_factor(db, cfg);
    if stage_rate <= 0.0 || action_speed <= 0.0 {
        return Some(0.0);
    }
    Some(channel_time(db, cfg, stages, 1.0 / stage_rate) / action_speed)
}

pub(crate) fn configure_burgeon(db: &ModDb, cfg: &mut CalcConfig, input: &MinimalInput) {
    let Some(time) = effective_channel_time(db, cfg, input) else {
        return;
    };
    let cap = db.sum_by_name(ModType::Base, &*cfg, &[BURGEON_CAP]);
    if cap <= 0.0 || db.flag(cfg, "SkillIsTriggered") {
        return;
    }
    // Burgeon scales with time spent channelling. Use elapsed milliseconds so
    // the integer multiplier tag can represent a fraction of a second.
    cfg.multipliers.insert(
        PassMultiplier::FlameblastChannelMilliseconds
            .as_str()
            .into(),
        time * 1000.0,
    );
    cfg.multipliers
        .insert(PassMultiplier::BurgeonDamageCap.as_str().into(), cap);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calc::offence::{calculate_minimal, calculate_minimal_traced};
    use crate::{ModTag, Modifier};

    fn skill() -> ModDb {
        let mut db = ModDb::new();
        db.add_list([
            Modifier::number("Damage", ModType::More, 75.0)
                .with_flags(ModFlags::SPELL)
                .with_tag(ModTag::multiplier(STAGE, 1.0, None)),
            Modifier::number(MAX_STAGES, ModType::Base, 10.0),
            Modifier::number(MIN_CHANNEL, ModType::Base, 490.0),
            Modifier::number(RELEASE, ModType::Base, 600.0),
        ]);
        db
    }

    #[test]
    fn stages_scale_damage_and_channel_time_with_a_minimum_and_maximum() {
        let db = skill();
        for (chosen, stages, time) in [
            (None, 1.0, 1.09),
            (Some(4.0), 4.0, 1.6),
            (Some(100.0), 10.0, 3.1),
            (Some(0.0), 1.0, 1.09),
        ] {
            let mut cfg = CalcConfig::spell();
            if let Some(chosen) = chosen {
                cfg = cfg.with_multiplier(STAGE, chosen);
            }
            configure(&db, &mut cfg);
            assert_eq!(cfg.multiplier(STAGE), stages);
            assert!((db.more_by_name(&cfg, &["Damage"]) - (1.0 + 0.75 * stages)).abs() < 1e-9);
            assert!((release_time(&db, &cfg, 0.25) - time).abs() < 1e-9);
            let input = MinimalInput {
                base_action_rate: 4.0,
                base_hit_min: 100.0,
                base_hit_max: 100.0,
                ..Default::default()
            };
            let output = calculate_minimal(&db, &cfg, &input);
            assert!((output.action_rate - 1.0 / time).abs() < 1e-6);
            let traced = calculate_minimal_traced(&db, &cfg, &input);
            assert_eq!(traced.output.dps, output.dps);
        }
    }

    #[test]
    fn cooldown_still_limits_releases_and_other_channels_are_unchanged() {
        let mut db = skill();
        db.add_list([Modifier::number("SkillCooldownBase", ModType::Base, 10.0)]);
        let mut cfg = CalcConfig::spell();
        configure(&db, &mut cfg);
        let input = MinimalInput {
            base_action_rate: 4.0,
            ..Default::default()
        };
        assert!(calculate_minimal(&db, &cfg, &input).action_rate <= 0.1);
        assert_eq!(release_time(&ModDb::new(), &cfg, 0.125), 0.125);
    }
}
