//! Domain invariants on the active release. Prepare it with `mise run data:prepare`.

use pobr_data::catalog::stat_map::StatMapValue;

use pobr_gamedata::{GameData, current_data_dir};

fn real_data() -> GameData {
    GameData::new(current_data_dir())
}

/// The precision exceptions are looked up by the engine's modifier
/// names: Critical Hit Chance is `CriticalStrikeChance` (PoB2's
/// `CritChance` matches nothing the engine stores).
#[test]
fn repo_high_precision_mods_use_engine_names() {
    let ruleset = GameData::new(current_data_dir()).load_ruleset().unwrap();
    let mods = ruleset
        .high_precision_mods
        .expect("high_precision_mods")
        .mods;
    assert_eq!(
        mods.get("CriticalStrikeChance")
            .and_then(|types| types.get("BASE")),
        Some(&2)
    );
    assert!(!mods.contains_key("CritChance"));
}

/// The repo data directory: the special_mods domain is wired up (the
/// overlay's curated entries plus generated's keystone-derived ones
/// concatenated; once the consumer activates, downgraded shadow
/// entries get filtered out). Only asserts non-empty and count ≥ the
/// overlay's base count — the exact count grows with the curation
/// batches, so it's not pinned.
#[test]
fn repo_data_ruleset_loads_special_mods() {
    let data = GameData::new(current_data_dir());
    let ruleset = data.load_ruleset().unwrap();
    let entries = ruleset
        .special_mods
        .expect("special_mods domain should be wired up");
    assert!(
        entries.len() >= 60,
        "special entry count {} should be ≥ the overlay's first-batch baseline",
        entries.len()
    );
}

/// The repo data directory: the high_precision_mods domain is wired up
/// (`overlay/high_precision_mods.json` ← vendor Data.lua:413-530).
#[test]
fn repo_data_ruleset_loads_high_precision_mods() {
    let data = GameData::new(current_data_dir());
    let ruleset = data.load_ruleset().unwrap();
    let loaded = ruleset
        .high_precision_mods
        .expect("high_precision_mods domain should be wired up");
    assert_eq!(loaded.default_high_precision, 1);
    assert_eq!(
        loaded.mods.len(),
        38,
        "vendor highPrecisionMods has 38 entries"
    );
}

/// Aggregation must preserve the values returned by each domain loader.
/// Balance values belong to the package, independently of fallback defaults.
#[test]
fn ruleset_preserves_loaded_constant_domains() {
    let data = GameData::new(current_data_dir());
    let ruleset = data.load_ruleset().unwrap();
    assert!(ruleset.degraded.is_empty(), "{:?}", ruleset.degraded);
    assert_eq!(ruleset.game_constants, Some(data.game_constants().unwrap()));
    assert_eq!(
        ruleset.character_constants,
        Some(data.character_constants().unwrap())
    );
    assert_eq!(ruleset.jewel_radii, Some(data.jewel_radii().unwrap()));
    assert_eq!(ruleset.enemy_presets, Some(data.enemy_presets().unwrap()));
    assert_eq!(
        ruleset.weapon_types,
        Some(pobr_data::catalog::weapon_types::WeaponTypeTable(
            data.weapon_types().unwrap()
        ))
    );
    // Current package values can equal defaults; a changed value must survive too.
    let mut changed = data.game_constants().unwrap();
    changed.game.armour_ratio += 1.0;
    let changed_data = GameData::from_memory(std::collections::BTreeMap::from([
        (
            "base/active_skill_types.json".into(),
            serde_json::to_vec(&data.active_skill_types().unwrap()).unwrap(),
        ),
        (
            "base/game_constants.json".into(),
            serde_json::to_vec(&changed).unwrap(),
        ),
    ]));
    assert_eq!(
        changed_data.load_ruleset().unwrap().game_constants,
        Some(changed)
    );
}

/// The repo data directory: the monster_scaling domain is wired up
/// (Some) with all nine 100-level tables; it is the only copy (the
/// `Default` is empty, so production loading must find this file).
#[test]
fn repo_data_ruleset_loads_monster_scaling() {
    let data = GameData::new(current_data_dir());
    let ruleset = data.load_ruleset().unwrap();
    let loaded = ruleset
        .monster_scaling
        .expect("monster_scaling domain should be wired up");
    let len = pobr_data::catalog::monster_scaling::MONSTER_SCALING_TABLE_LEN;
    for (name, n) in [
        ("accuracy", loaded.accuracy.len()),
        ("evasion", loaded.evasion.len()),
        ("armour", loaded.armour.len()),
        ("life", loaded.life.len()),
        ("ally_life", loaded.ally_life.len()),
        ("damage", loaded.damage.len()),
        ("ally_damage", loaded.ally_damage.len()),
        ("ailment_threshold", loaded.ailment_threshold.len()),
        ("poise_threshold", loaded.poise_threshold.len()),
    ] {
        assert_eq!(n, len, "{name} length");
    }
    assert_ne!(
        loaded,
        pobr_data::catalog::monster_scaling::MonsterScalingTable::default()
    );
}

#[test]
fn ruleset_preserves_loaded_unarmed_rows() {
    let data = GameData::new(current_data_dir());
    let loaded = data.load_ruleset().unwrap().unarmed_data.unwrap();
    assert_eq!(loaded.0, data.unarmed_data().unwrap());
    assert!(
        loaded.for_class("Scion").is_some(),
        "legacy compatibility row"
    );
    assert!(loaded.for_class("Druid").is_some(), "current source row");
}

/// The repo data directory: the config_catalog domain is wired up —
/// the entry count covers vendor's 542+, `by_var` indices correspond
/// 1:1 with entries, a typical entry is look-up-able; and prints the
/// count of `verified:false` entries
#[test]
fn repo_data_ruleset_loads_config_catalog() {
    let data = GameData::new(current_data_dir());
    let ruleset = data.load_ruleset().unwrap();
    let catalog = ruleset
        .config_catalog
        .expect("config_catalog domain should be wired up");
    assert!(
        catalog.options.len() >= 542,
        "config entry count {} is below vendor's static entry count of 542",
        catalog.options.len()
    );
    // Vendor's ConfigOptions.lua has one place with a shared var
    // (conditionEnemyExitedPresenceRecently's var carries both the
    // Exited and Entered entries — vendor itself reuses the same input
    // key) — by_var converges to a unique index by taking the later write.
    let unique_vars: std::collections::BTreeSet<&str> =
        catalog.options.iter().map(|o| o.var.as_str()).collect();
    assert_eq!(
        catalog.by_var.len(),
        unique_vars.len(),
        "by_var indices must correspond 1:1 with the deduplicated var set"
    );
    for (var, &index) in &catalog.by_var {
        assert_eq!(
            &catalog.options[index].var, var,
            "by_var index points at the wrong entry"
        );
    }
    let stationary = catalog
        .get("conditionStationary")
        .expect("conditionStationary entry exists");
    assert_eq!(
        stationary.input_type,
        pobr_data::catalog::config_def::ConfigInputType::Count
    );
    assert!(catalog.get("nonexistent_var").is_none());

    // A6 monitoring: the count of verified:false entries (used as-is at
    // runtime, listed separately in the parity report).
    let unverified = catalog.unverified_count();
    println!(
        "config_catalog verified:false entry count = {unverified} / {}",
        catalog.options.len()
    );
    assert!(
        unverified <= 54,
        "verified:false entry count {unverified} exceeds the handler budget of 54 (a DSL-splitting failure signal)"
    );
}

/// Repo real data: every parser section is populated and preserves core
/// form IDs, unsupported sentinels, and damage-type vocabulary without
/// pinning exact vendor row counts.
#[test]
fn real_data_section_counts() {
    let doc = real_data()
        .mod_parser_rules()
        .expect("loading mod_parser_rules.json should not fail")
        .expect("the repo data pack should have a mod_parser_rules domain");
    let forms: std::collections::BTreeSet<&str> =
        doc.forms.iter().map(|f| f.form.as_str()).collect();
    for (section, len) in [
        ("forms", doc.forms.len()),
        ("name_map", doc.name_map.len()),
        ("flag_phrases", doc.flag_phrases.len()),
        ("pre_flags", doc.pre_flags.len()),
        ("tag_phrases", doc.tag_phrases.len()),
        ("suffix_types", doc.suffix_types.len()),
        ("damage_types", doc.damage_types.len()),
        ("pen_types", doc.pen_types.len()),
        ("regen_types", doc.regen_types.len()),
        ("degen_types", doc.degen_types.len()),
        ("cost_types_map", doc.cost_types_map.len()),
        ("base_cost_types", doc.base_cost_types.len()),
        ("flag_types", doc.flag_types.len()),
        ("distinct_forms", forms.len()),
    ] {
        assert!(len > 0, "parser section `{section}` must be non-empty");
    }
    assert!(
        doc.forms.len() > forms.len(),
        "multiple patterns map to core forms"
    );
    assert!(
        doc.damage_types.len() >= 5,
        "all five damage types must be mapped"
    );
    assert!(doc.unsupported.iter().any(|s| s == "mirrored"));
    assert!(doc.unsupported_pobr_extra.iter().any(|s| s == "split"));
    // Structural guard: a missing core form id means the extraction
    // channel is broken — it shouldn't drift with the data.
    for id in [
        "INC", "RED", "MORE", "LESS", "BASE", "PEN", "DMG", "DOUBLED",
    ] {
        assert!(forms.contains(id), "form id set should contain {id}");
    }
}

/// Spot-check pins: field-by-field comparison against vendor
/// ModParser.lua's original text (a migration-invariant sample check).
#[test]
fn real_data_sample_pins() {
    let doc = real_data().mod_parser_rules().unwrap().unwrap();

    // formList: `["^(%d+)%% increased"] = "INC"` (ModParser.lua:63)
    let inc = doc
        .forms
        .iter()
        .find(|f| f.pattern == "^(%d+)%% increased")
        .expect("INC form should exist");
    assert_eq!(inc.form, "INC");
    assert_eq!(inc.literal.as_deref(), Some("% increased"));
    assert!(inc.anchored);

    // modNameList: `["attributes"]` is vendor's `{ "Str", "Dex", "Int", "All" }`
    // (:161), already expanded at extraction time via route B into
    // PoBR sub-names (an aggregate-phrase expansion, dropping vendor's `All`).
    let attributes = doc
        .name_map
        .iter()
        .find(|e| e.phrase == "attributes")
        .expect("attributes should exist");
    assert_eq!(
        attributes.names,
        vec!["Strength", "Dexterity", "Intelligence"]
    );

    // modNameList with a tag: `["mana cost of attacks"]` (SkillType.Attack
    // reverse-looked-up name)
    let mana_cost = doc
        .name_map
        .iter()
        .find(|e| e.phrase == "mana cost of attacks")
        .expect("mana cost of attacks should exist");
    assert_eq!(mana_cost.names, vec!["ManaCost"]);
    assert_eq!(mana_cost.effects.tags.len(), 1);
    assert_eq!(mana_cost.effects.tags[0].tag_type, "SkillType");
    assert_eq!(
        mana_cost.effects.tags[0].fields.get("skill_type"),
        Some(&StatMapValue::Text("Attack".into()))
    );

    // modFlagList: `["with maces"] = { flags = bor(ModFlag.Mace, ModFlag.Hit) }`
    // (the mask decomposed into a bit-ascending name array)
    let with_maces = doc
        .flag_phrases
        .iter()
        .find(|e| e.phrase == "with maces")
        .expect("with maces should exist");
    assert_eq!(with_maces.effects.flags, vec!["Hit", "Mace"]);

    // preFlagList: `["^minions [cthd][ae][ukva][sel]e? "] = { addToMinion = true }`
    let minions = doc
        .pre_flags
        .iter()
        .find(|e| e.pattern == "^minions [cthd][ae][ukva][sel]e? ")
        .expect("minions pre-flag should exist");
    assert!(minions.effects.add_to_minion);
    assert_eq!(minions.literal.as_deref(), Some("minions "));
    assert!(minions.anchored);

    // modTagList plain-table entry: `["per power charge"]`
    let per_power = doc
        .tag_phrases
        .iter()
        .find(|e| e.pattern == "per power charge")
        .expect("per power charge should exist");
    assert_eq!(per_power.effects.tags[0].tag_type, "Multiplier");
    assert_eq!(
        per_power.effects.tags[0].fields.get("var"),
        Some(&StatMapValue::Text("PowerCharge".into()))
    );
    assert!(!per_power.inferred);

    // modTagList closure entry (a probe-inferred template):
    // `["per (%d+) rage"] = function(num)
    // return { tag = { type = "Multiplier", var = "Rage", div = num } } end`
    let per_rage = doc
        .tag_phrases
        .iter()
        .find(|e| e.pattern == "per (%d+) rage")
        .expect("per (%d+) rage should exist");
    assert!(per_rage.inferred);
    assert_eq!(
        per_rage.effects.tags[0].fields.get("div"),
        Some(&StatMapValue::Text("$1".into()))
    );
    assert_eq!(
        per_rage.effects.tags[0].fields.get("var"),
        Some(&StatMapValue::Text("Rage".into()))
    );

    // A string-concatenation template: `per (%d+)%% (%a+) effect on enemy`'s
    // var = firstToUpper(effectName) .. "Effect" → "$2:cap+Effect"
    let effect = doc
        .tag_phrases
        .iter()
        .find(|e| e.pattern == "per (%d+)%% (%a+) effect on enemy")
        .expect("effect on enemy should exist");
    assert_eq!(
        effect.effects.tags[0].fields.get("var"),
        Some(&StatMapValue::Text("$2:cap+Effect".into()))
    );

    // A failed-inference fallback: `per (%d+) rampage kills`
    // (limit = 1000/num is beyond the DSL)
    let rampage = doc
        .tag_phrases
        .iter()
        .find(|e| e.pattern == "per (%d+) rampage kills")
        .expect("rampage kills should exist");
    assert!(
        rampage
            .handler_id
            .as_deref()
            .is_some_and(|id| id.starts_with("tag_phrase:"))
    );
    assert!(rampage.effects.tags.is_empty());

    // flagTypes' hexproof special case (the embedded-mod shape)
    let hexproof = doc
        .flag_types
        .iter()
        .find(|e| e.phrase == "hexproof")
        .expect("hexproof should exist");
    let mod_def = hexproof
        .mod_def
        .as_ref()
        .expect("hexproof should be in mod form");
    assert_eq!(mod_def.name, "CurseEffectOnSelf");
    assert_eq!(mod_def.mod_type, "MORE");
    assert_eq!(mod_def.value, -100.0);

    // The regen derived table (expanded at vendor load time via
    // appendMod): a multi-resource-name set
    let life_mana = doc
        .regen_types
        .iter()
        .find(|e| e.phrase == "life and mana")
        .expect("life and mana should exist");
    assert_eq!(life_mana.names, vec!["LifeRegen", "ManaRegen"]);
    // The "maximum" variant is added in by vendor at load time
    assert!(
        doc.regen_types.iter().any(|e| e.phrase == "maximum life"),
        "regen_types should contain the maximum variant"
    );
}

/// The number of handler fallbacks from probe-inferred entries stays
/// within budget (≤15, a structural guard).
#[test]
fn handler_fallback_within_budget() {
    let doc = real_data().mod_parser_rules().unwrap().unwrap();
    let handlers = doc
        .pre_flags
        .iter()
        .filter(|entry| entry.handler_id.is_some())
        .count()
        + doc
            .tag_phrases
            .iter()
            .filter(|entry| entry.handler_id.is_some())
            .count();
    assert!(
        handlers <= 15,
        "handler fallbacks {handlers} must stay within the blueprint budget of ≤15"
    );
}

#[test]
fn real_data_stored_use_invariants() {
    let version_dir = current_data_dir();
    let levels = GameData::new(&version_dir)
        .granted_effect_levels()
        .expect("load + merge granted_effect_levels");
    let stored_uses = levels
        .values()
        .flatten()
        .filter(|row| row.stored_uses.is_some())
        .count();
    assert!(
        stored_uses > 0,
        "granted_effect_levels must carry positive stored_uses coverage"
    );
    assert!(
        levels
            .values()
            .flatten()
            .filter_map(|row| row.stored_uses)
            .all(|uses| uses > 0),
        "trivial zero stored_uses must be normalized to None"
    );
}

/// The prepared active package includes this overlay; legacy optional-domain
/// behavior is covered by `missing_overlay_file_yields_none` above.
#[test]
fn loads_repo_overlay_smoke() {
    let root = current_data_dir();
    let def = GameData::new(&root)
        .skill_stat_map()
        .expect("load the prepared repository skill stat map")
        .expect("the active data package must include overlay/skill_stat_map.json");
    assert!(def.global.len() >= 950, "global={}", def.global.len());
    assert!(
        def.per_stat_set.len() >= 300,
        "per_set effects={}",
        def.per_stat_set.len()
    );
}

#[test]
fn the_package_table_is_valid_and_covers_the_vendor_enum() {
    let data = GameData::new(current_data_dir());
    let rows = data.active_skill_types().unwrap();
    let table = data.skill_type_table().unwrap();
    assert!(rows.len() >= 290);
    assert!(table.diagnostics().is_empty());
    assert_eq!(
        table.from_name("SupportedByCreepingChill"),
        Some(table.from_index(290))
    );
}

#[test]
fn vendor_names_the_engine_skips_are_absent_from_the_package_table() {
    let rows = GameData::new(current_data_dir())
        .active_skill_types()
        .unwrap();
    for name in ["NeverExertable", "OtherThingUsesSkill"] {
        assert!(rows.iter().all(|row| row.id != name), "{name}");
    }
}
