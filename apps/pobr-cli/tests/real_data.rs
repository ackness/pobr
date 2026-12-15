//! Full-package regressions. Run `mise run data:prepare` first.

use pobr_cli::{MarginalRequest, marginal_contribution};
use pobr_data::monster::EnemyTier;

const ICE_SHOT_CODE: &str = include_str!(
    "../../../examples/reference-builds/current/builds/user-2026-12-14-shadow-assassin-ice-shot-0ddd08bf0789/code.txt"
);

fn ice_shot_request(mod_texts: Vec<String>) -> MarginalRequest {
    MarginalRequest {
        build_code: ICE_SHOT_CODE.to_string(),
        data_dir: pobr_gamedata::current_data_dir(),
        enemy_level: 0,
        enemy_tier: EnemyTier::Pinnacle,
        mode_effective: true,
        mod_texts,
    }
}

/// Adding a maximum Life mod line: Life rises, and thanks to the
/// build's increased Life% multiplier, the delta is >= the base value.
#[test]
fn adding_life_raises_life_through_increase_multipliers() {
    let report =
        marginal_contribution(&ice_shot_request(vec!["+500 to maximum Life".to_string()])).unwrap();
    let life = report
        .deltas
        .iter()
        .find(|d| d.key == "Life")
        .expect("Life should have changed");
    assert!(life.after > life.before, "Life should rise");
    // The base +500 gets amplified by the increased Life% multiplier ->
    // the actual delta is >= 500 (proving it went through the real aggregation pipeline).
    assert!(
        life.delta >= 500.0,
        "Life delta should be amplified by the increased% multiplier, actual {}",
        life.delta
    );
}

/// Adding an increased Damage mod line: DPS and Avg Hit rise (a positive marginal contribution).
#[test]
fn adding_increased_damage_raises_dps() {
    let report =
        marginal_contribution(&ice_shot_request(vec!["40% increased Damage".to_string()])).unwrap();
    let dps = report
        .deltas
        .iter()
        .find(|d| d.key == "DPS (hit)")
        .expect("DPS should have changed");
    assert!(dps.delta > 0.0, "a damage-increasing mod should raise DPS");
    assert!(dps.pct.unwrap() > 0.0);
}

#[test]
fn calculate_reads_the_imported_monster_tables() {
    pobr_cli::test_real_data::calculate_reads_the_imported_monster_tables();
}
