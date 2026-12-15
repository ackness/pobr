//! Import, calculation and diagnostic checks for the current build corpus.

use pobr_build::{DataOrchestratorOptions, calculate_with_data, parse_build_from_code};
use pobr_calc::calc::MinimalInput;
use pobr_data::monster::EnemyTier;
use pobr_data::passive_tree::PassiveTreeSpec;

use super::test_data as load_game_data;
use crate::current_builds::{ICE_NOVA_CODE, ICE_SHOT_CODE, code_paths};

/// Ice Shot build: the full end-to-end pipeline (gear / passive tree / gems / CharacterBase / enemy).
#[test]
fn ice_shot_e2e_full_pipeline_succeeds() {
    let build_data = load_game_data();
    let build = parse_build_from_code(ICE_SHOT_CODE).expect("parse Ice Shot build");

    // Assert: the production parser correctly reconstructs gear / passive tree / socket groups.
    assert!(
        !build.items.is_empty(),
        "expected items from the Ice Shot build, got none"
    );
    assert!(
        !build.tree.allocated_nodes.is_empty(),
        "expected passive nodes from the Ice Shot build, got none"
    );
    assert!(
        !build.socket_groups.is_empty(),
        "expected socket groups from the Ice Shot build, got none"
    );
    // Character identity parses correctly.
    assert_eq!(build.character.level, 98);
    assert_eq!(build.character.class_name, "Monk");
    assert!(
        build
            .character
            .ascendancy_name
            .contains("Acolyte of Chayula")
    );

    let opts = DataOrchestratorOptions {
        base_input: MinimalInput::default(),
        inject_character_base: true,
        enemy_level: 80,
        enemy_tier: EnemyTier::Pinnacle,
        mode_effective: true,
        extra_modifier_texts: vec![],
        ..Default::default()
    };

    let out = calculate_with_data(&build, build_data, &opts)
        .expect("calculate_with_data should succeed for the Ice Shot build");

    // Sanity assertions
    let base = pobr_build::Build::new().with_character(build.character.clone());
    let base = calculate_with_data(&base, build_data, &opts).expect("character base only");
    assert!(
        out.life > base.life,
        "items and passives should add to base life"
    );
    assert!(out.life.is_finite(), "life must be finite");

    // Finiteness assertions: defence fields.
    assert!(out.mana.is_finite(), "mana must be finite");
    assert!(out.armour.is_finite(), "armour must be finite");
    assert!(out.evasion.is_finite(), "evasion must be finite");
    assert!(
        out.energy_shield.is_finite(),
        "energy_shield must be finite"
    );

    // Under the effective convention, hit chance should be within (0, 1].
    assert!(
        out.hit_chance >= 0.0 && out.hit_chance <= 1.0,
        "hit_chance out of range: {}",
        out.hit_chance
    );

    // Resistances should be within a sane range (percent convention: no lower bound, hard cap at 90 on the top).
    for (label, res) in [
        ("fire", out.fire_resistance),
        ("cold", out.cold_resistance),
        ("lightning", out.lightning_resistance),
    ] {
        assert!(
            res.is_finite() && (-200.0..=90.0).contains(&res),
            "{label}_resistance out of range: {res}"
        );
    }
}

/// Ice Shot build: verifies each source's contribution step by step (base vs passives vs gear).
#[test]
fn ice_shot_e2e_contributions_are_additive() {
    let build_data = load_game_data();
    let full = parse_build_from_code(ICE_SHOT_CODE).expect("parse Ice Shot");

    let base_opts = DataOrchestratorOptions {
        base_input: MinimalInput::default(),
        inject_character_base: true,
        mode_effective: false,
        ..Default::default()
    };

    // Step 1: CharacterBase only (no gear / no passives).
    let build_base = pobr_build::Build::new().with_character(full.character.clone());
    let out_base =
        calculate_with_data(&build_base, build_data, &base_opts).expect("base only calc");

    // Step 2: CharacterBase + passive tree.
    let build_with_tree = build_base.clone().with_tree(PassiveTreeSpec {
        allocated_nodes: full.tree.allocated_nodes.clone(),
        ..Default::default()
    });
    let out_with_tree =
        calculate_with_data(&build_with_tree, build_data, &base_opts).expect("with tree calc");

    // Step 3: the full build (CharacterBase + passive tree + gear + gems).
    let out_full = calculate_with_data(&full, build_data, &base_opts).expect("full calc");

    // Assert that the tree and full build each preserve or increase base life.
    assert!(
        out_with_tree.life >= out_base.life,
        "adding passive tree should not decrease life: base={} tree={}",
        out_base.life,
        out_with_tree.life
    );
    assert!(
        out_full.life >= out_base.life,
        "full build life ({}) should be >= base only ({})",
        out_full.life,
        out_base.life
    );
}

/// Ice Nova build: end-to-end pipeline for a spell build.
#[test]
fn ice_nova_e2e_full_pipeline_succeeds() {
    let build_data = load_game_data();
    let build = parse_build_from_code(ICE_NOVA_CODE).expect("parse Ice Nova build");

    assert_eq!(build.character.class_name, "Sorceress");
    assert!(!build.items.is_empty(), "expected items");
    assert!(!build.tree.allocated_nodes.is_empty(), "expected nodes");

    let opts = DataOrchestratorOptions {
        base_input: MinimalInput::default(),
        inject_character_base: true,
        enemy_level: 80,
        enemy_tier: EnemyTier::Pinnacle,
        mode_effective: true,
        ..Default::default()
    };

    let out = calculate_with_data(&build, build_data, &opts)
        .expect("calculate_with_data should succeed for Ice Nova build");

    assert!(out.life.is_finite(), "life must be finite");
    assert!(out.mana.is_finite(), "mana must be finite");
    assert!(
        out.life > 0.0,
        "Ice Nova life should be > 0 (CharacterBase injected)"
    );
}

/// Determinism: two calls with identical input produce identical results.
#[test]
fn ice_shot_e2e_is_deterministic() {
    let build_data = load_game_data();
    let build = parse_build_from_code(ICE_SHOT_CODE).expect("parse");

    let opts = DataOrchestratorOptions {
        base_input: MinimalInput::default(),
        inject_character_base: true,
        enemy_level: 80,
        enemy_tier: EnemyTier::Pinnacle,
        mode_effective: true,
        ..Default::default()
    };

    let out1 = calculate_with_data(&build, build_data, &opts).expect("first calc");
    let out2 = calculate_with_data(&build, build_data, &opts).expect("second calc");

    assert_eq!(out1.life, out2.life, "life is not deterministic");
    assert_eq!(out1.mana, out2.mana, "mana is not deterministic");
    assert_eq!(
        out1.fire_resistance, out2.fire_resistance,
        "fire_resistance is not deterministic"
    );
    assert_eq!(out1.dps, out2.dps, "dps is not deterministic");
}

/// Parse determinism: parsing the same build code twice yields equivalent Builds (item-slot->base mapping / nodes / socket groups).
#[test]
fn parse_build_is_deterministic() {
    let a = parse_build_from_code(ICE_SHOT_CODE).expect("parse a");
    let b = parse_build_from_code(ICE_SHOT_CODE).expect("parse b");

    assert_eq!(
        a.tree.allocated_nodes, b.tree.allocated_nodes,
        "allocated nodes differ"
    );
    assert_eq!(
        a.socket_groups, b.socket_groups,
        "socket groups differ (slot / enabled / gem ids)"
    );

    // Slot -> (base, mods) mapping matches item-by-item: proves HashMap iteration order doesn't affect item-slot binding.
    let mapping = |build: &pobr_build::Build| -> Vec<(String, String, Vec<String>)> {
        build
            .equipped_items()
            .into_iter()
            .map(|(slot, item)| {
                (
                    slot.id().to_string(),
                    item.base.to_string(),
                    item.modifier_texts.clone(),
                )
            })
            .collect()
    };
    assert_eq!(mapping(&a), mapping(&b), "slot→item mapping differs");
}

/// Effective vs panel convention: with mode_effective=true, hit chance should be <= mode_effective=false (panel = 100%).
#[test]
fn ice_shot_e2e_effective_dps_lower_hit_chance() {
    let build_data = load_game_data();
    let build = parse_build_from_code(ICE_SHOT_CODE).expect("parse");

    let panel_opts = DataOrchestratorOptions {
        base_input: MinimalInput::default(),
        inject_character_base: true,
        mode_effective: false,
        ..Default::default()
    };
    let effective_opts = DataOrchestratorOptions {
        enemy_level: 80,
        enemy_tier: EnemyTier::Pinnacle,
        mode_effective: true,
        ..panel_opts.clone()
    };

    let panel = calculate_with_data(&build, build_data, &panel_opts).expect("panel calc");
    let effective =
        calculate_with_data(&build, build_data, &effective_opts).expect("effective calc");

    // Panel-convention hit chance should be >= effective (panel doesn't account for enemy evasion).
    assert!(
        panel.hit_chance >= effective.hit_chance,
        "panel hit_chance ({}) should be >= effective ({})",
        panel.hit_chance,
        effective.hit_chance
    );
    assert!(
        effective.hit_chance >= 0.0 && effective.hit_chance <= 1.0,
        "effective hit_chance out of range: {}",
        effective.hit_chance
    );
}

/// Season 1.0 (Conquerors of Wraeclast) batch: every build imports, calculates
/// finite defences/offences, and preserves diagnosis observer invariance.
#[test]
fn season_1_0_batch_imports_calculates_and_diagnoses_cleanly() {
    let data = load_game_data();
    let options = DataOrchestratorOptions::against_reference_enemy();
    let paths = code_paths();
    assert_eq!(paths.len(), 21, "expected 21 current season builds");
    let game = pobr_gamedata::GameData::new(pobr_gamedata::current_data_dir());
    let tree_version = game.tree_version().expect("current tree version");
    for (name, path) in paths {
        let code = std::fs::read_to_string(path).expect("read code.txt");
        let imported = pobr_build::import_build_from_code(&code)
            .unwrap_or_else(|err| panic!("{name}: import failed: {err}"));
        let build = imported.build;
        assert_eq!(build.tree_version.as_deref(), Some(tree_version), "{name}");
        assert!(
            !build.items.is_empty(),
            "{name}: expected equipped items, got none"
        );
        assert!(
            !build.tree.allocated_nodes.is_empty(),
            "{name}: expected passive nodes, got none"
        );
        assert!(
            !build.socket_groups.is_empty(),
            "{name}: expected socket groups, got none"
        );

        let plain = calculate_with_data(&build, data, &options)
            .unwrap_or_else(|err| panic!("{name}: calculate_with_data failed: {err}"));
        for (metric, value) in [
            ("life", plain.life),
            ("mana", plain.mana),
            ("energy_shield", plain.energy_shield),
            ("armour", plain.armour),
            ("evasion", plain.evasion),
            ("dps", plain.dps),
            ("total_hit_avg", plain.total_hit_avg),
            ("action_rate", plain.action_rate),
        ] {
            assert!(
                value.is_finite(),
                "{name}: {metric} is not finite ({value})"
            );
        }
        assert!(
            plain.life > 0.0 || plain.energy_shield > 0.0,
            "{name}: expected positive life or ES (life={}, es={})",
            plain.life,
            plain.energy_shield
        );

        let diag = pobr_build::diagnose(&build, data, &options)
            .unwrap_or_else(|err| panic!("{name}: diagnose failed: {err}"));
        assert_eq!(
            format!("{:?}", diag.session.output()),
            format!("{plain:?}"),
            "{name}: diagnose changed calculation output"
        );
        assert_eq!(
            diag.unparsed_lines,
            diag.session.unsupported_modifier_texts(),
            "{name}: diagnose unparsed lines disagree with session"
        );
        assert!(
            !diag.read_names.is_empty(),
            "{name}: empty diagnostic read set"
        );
    }
}
