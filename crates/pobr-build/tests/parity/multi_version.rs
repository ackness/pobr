//! The data acceptance task uses this suite to check the active game snapshot
//! and its compatibility with a current build.

use pobr_build::{BuildData, DataOrchestratorOptions, calculate_with_data, parse_build_from_code};
use pobr_gamedata::GameData;

use crate::current_builds::ICE_SHOT_CODE;

#[test]
fn current_build_matches_current_data_and_tree_metadata() {
    let game = GameData::new(pobr_gamedata::current_data_dir());
    let manifest = game.manifest().expect("load active data manifest");
    assert_eq!(manifest.poe_version, pobr_gamedata::data_version());
    let tree_version = game.tree_version().expect("resolve active tree label");
    let meta = game.passive_tree_meta().expect("load active tree metadata");
    let build = parse_build_from_code(ICE_SHOT_CODE).expect("import current build");
    assert_eq!(build.tree_version.as_deref(), Some(tree_version));
    let class = meta
        .classes
        .iter()
        .find(|class| class.name == build.character.class_name)
        .expect("current tree describes the build's class");
    assert!(
        class
            .ascendancies
            .iter()
            .any(|a| a.name == build.character.ascendancy_name),
        "{} is missing from tree metadata for {}",
        build.character.ascendancy_name,
        class.name
    );
    let data = BuildData::load(&game).expect("load active BuildData");
    let options = DataOrchestratorOptions::against_reference_enemy();
    let out = calculate_with_data(&build, &data, &options).expect("calculate current build");
    assert!(out.life.is_finite() && out.life > 0.0, "life: {}", out.life);
    for (label, value) in [
        ("mana", out.mana),
        ("armour", out.armour),
        ("evasion", out.evasion),
        ("energy_shield", out.energy_shield),
        ("combined_dps", out.combined_dps),
    ] {
        assert!(value.is_finite() && value >= 0.0, "{label}: {value}");
    }
    assert!(out.combined_dps > 0.0, "the Ice Shot build deals damage");
    assert!(
        (0.0..=1.0).contains(&out.hit_chance),
        "hit chance: {}",
        out.hit_chance
    );
}

#[test]
fn calc_is_deterministic_on_reloaded_current_data() {
    let build = parse_build_from_code(ICE_SHOT_CODE).expect("import current build");
    let options = DataOrchestratorOptions {
        inject_character_base: true,
        mode_effective: false,
        ..Default::default()
    };
    let calculate = || {
        let game = GameData::new(pobr_gamedata::current_data_dir());
        let data = BuildData::load(&game).expect("reload active BuildData");
        calculate_with_data(&build, &data, &options).expect("calculate current build")
    };
    let (a, b) = (calculate(), calculate());
    assert_eq!(a.life, b.life);
    assert_eq!(a.combined_dps, b.combined_dps);
}
