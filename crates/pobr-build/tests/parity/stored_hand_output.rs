//! Comparison of the `Stored<Type>*` family (HandOutput) against real builds.
//!
//! Crit averages scale the hit averages by the hit's crit multiplier when
//! there is no crit-only modifier. Combined averages weight both legs by
//! crit chance. Ailment calculations consume these per-hand values.

use pobr_build::{BuildData, DataOrchestratorOptions, calculate_with_data, parse_build_from_code};
use pobr_calc::calc::{MinimalInput, OutputTable};
use pobr_data::monster::EnemyTier;
use std::path::{Path, PathBuf};

const BUILDS: &[&str] = &[
    "user-2026-12-14-monk-acolyte-of-chayula-ice-shot-72cced22ce69",
    "user-2026-12-14-shadow-assassin-ice-shot-0ddd08bf0789",
    "user-2026-12-14-duelist-master-at-arms-sunder-5176f46f8275",
];

fn builds_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/reference-builds/current/builds")
        .canonicalize()
        .expect("builds dir exists")
}

fn run_build(dir: &Path, data: &BuildData) -> OutputTable {
    let code = std::fs::read_to_string(dir.join("code.txt")).expect("read code.txt");
    let build = parse_build_from_code(code.trim()).expect("parse build");
    let opts = DataOrchestratorOptions {
        base_input: MinimalInput::default(),
        inject_character_base: true,
        enemy_level: 0,
        enemy_tier: EnemyTier::Pinnacle,
        mode_effective: true,
        extra_modifier_texts: vec![],
        ..Default::default()
    };
    calculate_with_data(&build, data, &opts).expect("calculate")
}

#[test]
fn stored_family_holds_crit_identities_on_three_real_builds() {
    let data = super::test_data();

    for name in BUILDS {
        let out = run_build(&builds_dir().join(name), &data);
        let hand = out
            .main_hand
            .as_ref()
            .unwrap_or_else(|| panic!("{name}: an attack build must have a main_hand sub-table"));

        assert!(
            !hand.stored_combined_avg.is_empty(),
            "{name}: the Stored family must land in HandOutput (ailment-chain input)"
        );
        assert_eq!(hand.stored_crit_avg.len(), hand.stored_hit_avg.len());
        assert_eq!(hand.stored_crit_avg.len(), hand.stored_combined_avg.len());

        let c = hand.crit_chance;
        let m = hand.crit_multiplier;
        let mut any_nonzero = false;
        for (((ty, crit_avg), (_, hit_avg)), (_, combined)) in hand
            .stored_crit_avg
            .iter()
            .zip(hand.stored_hit_avg.iter())
            .zip(hand.stored_combined_avg.iter())
        {
            if *hit_avg > 0.0 {
                any_nonzero = true;
                // Identity 1 (no CriticalStrike condition mod -> both legs share the same input, the crit leg is ×m).
                let ratio = crit_avg / hit_avg;
                assert!(
                    (ratio - m).abs() < 1e-6,
                    "{name} {ty:?}: CritAvg/HitAvg={ratio} should == CritMultiplier={m}"
                );
            }
            // Identity 2 (the weighted accumulation from vendor :4048/:4053).
            let blend = crit_avg * c + hit_avg * (1.0 - c);
            assert!(
                (combined - blend).abs() < 1e-6 * blend.abs().max(1.0),
                "{name} {ty:?}: CombinedAvg={combined} should == blend={blend}"
            );
        }
        assert!(
            any_nonzero,
            "{name}: at least one damage type should be non-zero"
        );
    }
}
