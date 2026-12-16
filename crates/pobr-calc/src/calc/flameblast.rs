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
    let cap = db.sum_by_name(ModType::Base, &*cfg, &[BURGEON_CAP]);
    if cap <= 0.0 || db.flag(cfg, "SkillIsTriggered") {
        clear_burgeon(cfg);
        return;
    }
    let Some(time) = channel_duration_for_burgeon(db, cfg, input) else {
        clear_burgeon(cfg);
        return;
    };
    set_burgeon_multipliers(cfg, time, cap);
}

/// Applies an already-resolved channel duration (for example, a shared
/// simultaneous dual-wield cycle) to Burgeon's pass multipliers.
pub(crate) fn set_burgeon_channel_time(db: &ModDb, cfg: &mut CalcConfig, channel_time: f64) {
    let cap = db.sum_by_name(ModType::Base, &*cfg, &[BURGEON_CAP]);
    if cap <= 0.0 || db.flag(cfg, "SkillIsTriggered") {
        clear_burgeon(cfg);
        return;
    }
    if channel_time.is_finite() && channel_time > 0.0 {
        set_burgeon_multipliers(cfg, channel_time, cap);
    } else {
        clear_burgeon(cfg);
    }
}

/// True when an active, non-triggered skill carries Burgeon's damage cap but
/// no offence pass resolved a channel duration (neither modelled nor configured
/// via `multiplierChannelling` -> `ChannellingTime`).
pub(crate) fn burgeon_missing_channel_duration(env: &super::Env) -> bool {
    let cap = env
        .player
        .mod_db
        .sum_by_name(ModType::Base, &env.cfg, &[BURGEON_CAP]);
    if cap <= 0.0 || env.player.mod_db.flag(&env.cfg, "SkillIsTriggered") {
        return false;
    }
    let key = PassMultiplier::ChannelMilliseconds.as_str();
    let scopes = super::perform::pass_scopes(env);
    !scopes
        .iter()
        .any(|(_, cfg, _)| cfg.multipliers.contains_key(key))
}

fn channel_duration_for_burgeon(db: &ModDb, cfg: &CalcConfig, input: &MinimalInput) -> Option<f64> {
    if let Some(time) = effective_channel_time(db, cfg, input) {
        return time.is_finite().then_some(time.max(0.0));
    }
    if db.flag(cfg, "ChannelCycle") {
        return offence::action_rate_terms(db, cfg, input)
            .channel
            .map(|cycle| cycle.channel_time)
            .filter(|time| time.is_finite() && *time >= 0.0);
    }
    // Continuous or unmodeled-cycle channelled skills have no fixed release
    // cycle: read the user's explicit channel duration (`multiplierChannelling`
    // -> `Multiplier:ChannellingTime`). Reading it here also records the read
    // so `config_context` surfaces `multiplierChannelling` in the UI.
    cfg.multiplier_if_set("ChannellingTime")
        .filter(|seconds| seconds.is_finite() && *seconds > 0.0)
}

fn set_burgeon_multipliers(cfg: &mut CalcConfig, time: f64, cap: f64) {
    // Burgeon scales with time spent channelling. Use elapsed milliseconds so
    // the integer multiplier tag can represent a fraction of a second.
    cfg.multipliers.insert(
        PassMultiplier::ChannelMilliseconds.as_str().into(),
        time * 1000.0,
    );
    cfg.multipliers
        .insert(PassMultiplier::BurgeonDamageCap.as_str().into(), cap);
}

fn clear_burgeon(cfg: &mut CalcConfig) {
    cfg.multipliers
        .remove(PassMultiplier::ChannelMilliseconds.as_str());
    cfg.multipliers
        .remove(PassMultiplier::BurgeonDamageCap.as_str());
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

    #[test]
    fn burgeon_scales_channel_cycle_and_configured_duration_without_silent_zero() {
        let burgeon = [
            Modifier::number("Damage", ModType::More, 0.02).with_tag(ModTag::Multiplier {
                var: PassMultiplier::ChannelMilliseconds.as_str().into(),
                div: 1.0,
                limit: None,
                actor: None,
                limit_var: Some(PassMultiplier::BurgeonDamageCap.as_str().into()),
                limit_actor: None,
                invert: false,
                limit_total: true,
            }),
            Modifier::number(BURGEON_CAP, ModType::Base, 40.0),
        ];

        // ChannelCycle skill (e.g. Shield Charge with 1.3 s minimum channel).
        let mut cycle_db = ModDb::new();
        cycle_db.add_list(burgeon.clone());
        cycle_db.add_list([
            Modifier::flag("ChannelCycle"),
            Modifier::number("ChannelMinimumTime", ModType::Base, 1.3),
        ]);
        let mut cycle_cfg = CalcConfig::attack();
        cycle_cfg.track_reads();
        let input = MinimalInput {
            base_action_rate: 1.0,
            ..Default::default()
        };
        configure_burgeon(&cycle_db, &mut cycle_cfg, &input);
        assert_eq!(
            cycle_cfg
                .multipliers
                .get(PassMultiplier::ChannelMilliseconds.as_str()),
            Some(&1300.0)
        );
        assert!(
            !cycle_cfg
                .read_variables()
                .multipliers
                .contains("ChannellingTime"),
            "modelled ChannelCycle skills must not expose redundant ChannellingTime"
        );
        assert!((cycle_db.more_by_name(&cycle_cfg, &["Damage"]) - 1.26).abs() < 1e-9);

        // Continuous channel without a cycle: unset records ChannellingTime read and
        // clears ChannelMilliseconds; setting ChannellingTime scales and caps cleanly.
        let mut cont_db = ModDb::new();
        cont_db.add_list(burgeon);
        let mut cont_cfg = CalcConfig::spell();
        cont_cfg.track_reads();
        configure_burgeon(&cont_db, &mut cont_cfg, &input);
        assert!(
            !cont_cfg
                .multipliers
                .contains_key(PassMultiplier::ChannelMilliseconds.as_str())
        );
        assert!(
            cont_cfg
                .read_variables()
                .multipliers
                .contains("ChannellingTime")
        );

        cont_cfg.multipliers.insert("ChannellingTime".into(), 1.5);
        configure_burgeon(&cont_db, &mut cont_cfg, &input);
        assert!((cont_db.more_by_name(&cont_cfg, &["Damage"]) - 1.30).abs() < 1e-9);

        cont_cfg.multipliers.insert("ChannellingTime".into(), 3.0);
        configure_burgeon(&cont_db, &mut cont_cfg, &input);
        assert!((cont_db.more_by_name(&cont_cfg, &["Damage"]) - 1.40).abs() < 1e-9);

        // Triggered skills never receive Burgeon.
        cont_db.add_list([Modifier::flag("SkillIsTriggered")]);
        configure_burgeon(&cont_db, &mut cont_cfg, &input);
        assert!(
            !cont_cfg
                .multipliers
                .contains_key(PassMultiplier::ChannelMilliseconds.as_str())
        );
        assert!((cont_db.more_by_name(&cont_cfg, &["Damage"]) - 1.0).abs() < 1e-9);
    }
}
