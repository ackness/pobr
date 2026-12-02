use super::*;

/// `pobr calculate` injects the imported runtime constants: the
/// monster-level ailment and poise tables have no Rust copy, so without
/// them the enemy's thresholds are 0. Its enemy is level 1, whose
/// `base/monster_scaling.json` ailment threshold is 15.
pub fn calculate_reads_the_imported_monster_tables() {
    let req = CalculateRequest {
        input: MinimalInput {
            base_hit_min: 100.0,
            base_hit_max: 200.0,
            base_action_rate: 1.0,
            ..MinimalInput::default()
        },
        modifier_texts: vec![
            "Adds 100 to 200 Cold Damage".into(),
            "Adds 100 to 200 Fire Damage".into(),
            "100% chance to Ignite".into(),
        ],
    };
    let mut session = minimal_session(&req).expect("session");
    session.perform_minimal().expect("perform");
    let out = session.output();
    assert_eq!(out.enemy_ailment_threshold, 15.0);
    assert!(out.ignite_dps > 0.0, "ignite_dps={}", out.ignite_dps);
    assert!(out.freeze_buildup_pct > 0.0);
}
