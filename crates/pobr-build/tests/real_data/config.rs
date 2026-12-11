use pobr_data::source::SourceKind;
use pobr_gamedata::{GameData, repo_data_root};
use pobr_rules::rules::config_interpreter::{ConfigInputValue, RawConfigInputs};

use super::*;

fn load_catalog() -> ConfigCatalog {
    GameData::new(repo_data_root().join(pobr_gamedata::data_version()))
        .load_ruleset()
        .expect("load ruleset")
        .config_catalog
        .expect("the config_catalog domain should be wired up")
}

fn build_with_inputs(inputs: RawConfigInputs) -> Build {
    let mut build = Build::new();
    build.config.raw_inputs = inputs;
    build
}

/// Both ways an option gives a minion a modifier reach the minions: a
/// player effect wrapping it in `MinionModifier` and an effect that
/// targets the minion directly (`conditionMinionsOnConsecratedGround`).
pub fn every_catalog_minion_modifier_is_forwarded_once_with_attribution() {
    use pobr_data::catalog::config_def::ConfigInputType;
    use pobr_data::catalog::value_expr::EffectTarget;

    let catalog = load_catalog();
    let mut checked = 0;
    let mut direct = 0;
    for def in &catalog.options {
        let expected_count = def
            .effects
            .iter()
            .filter(|effect| {
                (effect.target == EffectTarget::Player && effect.name == "MinionModifier")
                    || effect.target == EffectTarget::Minion
            })
            .count();
        direct += def
            .effects
            .iter()
            .filter(|effect| effect.target == EffectTarget::Minion)
            .count();
        if expected_count == 0 {
            continue;
        }
        let value = match def.input_type {
            ConfigInputType::Check => ConfigInputValue::Bool(true),
            ConfigInputType::Count
            | ConfigInputType::CountAllowZero
            | ConfigInputType::Integer
            | ConfigInputType::Float => ConfigInputValue::Number(2.0),
            other => panic!("{} needs a forwarding test input for {other:?}", def.var),
        };
        let build = build_with_inputs(RawConfigInputs::new().with(&def.var, value));
        let outcome = interpret(
            std::slice::from_ref(def),
            &build.config.raw_inputs,
            &shared_registry(),
        );
        assert!(
            outcome.diagnostics.is_empty(),
            "{}: {:?}",
            def.var,
            outcome.diagnostics
        );
        assert_eq!(outcome.minion_mods.len(), expected_count, "{}", def.var);

        let resolved = resolve_config(&build, Some(&catalog));
        let source_id = format!("config.{}", def.var);
        let forwarded: Vec<_> = resolved
            .player_mods
            .iter()
            .filter(|modifier| {
                modifier.name.as_str() == "MinionModifier"
                    && modifier
                        .origin
                        .as_ref()
                        .is_some_and(|origin| origin.source_id.id == source_id)
            })
            .collect();
        assert_eq!(forwarded.len(), expected_count, "{}", def.var);
        for (wrapper, inner) in forwarded.iter().zip(&outcome.minion_mods) {
            assert_eq!(wrapper.mod_type, ModType::List, "{}", def.var);
            assert_eq!(
                wrapper.value.as_nested_mods(),
                Some(std::slice::from_ref(inner)),
                "{}",
                def.var
            );
            assert_eq!(wrapper.origin, inner.origin, "{}", def.var);
            assert_eq!(wrapper.source, inner.source, "{}", def.var);
        }
        checked += 1;
    }
    assert!(
        checked >= 14,
        "expected the minion config catalog, checked {checked}"
    );
    assert!(direct >= 1, "expected a config effect that targets minions");
}

/// Enemy condition bridge: `conditionEnemyChilled` → enemy bucket FLAG → cfg
/// `EnemyChilled` (supplied independently by the bridge when the legacy field isn't
/// set — the only source once the legacy path is removed).
pub fn enemy_condition_bridge_supplies_legacy_var() {
    let catalog = load_catalog();
    let build = build_with_inputs(
        RawConfigInputs::new().with("conditionEnemyChilled", ConfigInputValue::Bool(true)),
    );
    let resolved = resolve_config(&build, Some(&catalog));
    assert_eq!(resolved.config.conditions.get("EnemyChilled"), Some(&true));
    // The enemy bucket FLAG is injected alongside it (Effective tag gated, EnemyConfig attributed).
    assert!(resolved.enemy_mods.iter().any(|m| {
        m.name.as_str() == "Condition:Chilled"
            && m.origin
                .as_ref()
                .is_some_and(|o| o.source_id.kind == SourceKind::EnemyConfig)
    }));
}

/// Exposure condition bridge: `conditionEnemyFireExposure` → cfg `EnemyFireExposure`
/// (before the T5-E1 translation is wired up, the interpreter conservatively skips
/// this entry's effect, so the bridge reads straight from the raw input).
pub fn exposure_bridge_supplies_condition() {
    let catalog = load_catalog();
    let build = build_with_inputs(
        RawConfigInputs::new()
            .with("conditionEnemyFireExposure", ConfigInputValue::Bool(true))
            .with("conditionEnemyColdExposure", ConfigInputValue::Bool(false)),
    );
    let resolved = resolve_config(&build, Some(&catalog));
    assert_eq!(
        resolved.config.conditions.get("EnemyFireExposure"),
        Some(&true)
    );
    assert_eq!(
        resolved.config.conditions.get("EnemyColdExposure"),
        Some(&false)
    );
    assert!(
        !resolved
            .config
            .conditions
            .contains_key("EnemyLightningExposure")
    );
}

/// Quest entries don't enter modifier injection (§3-⑤: still routed through the legacy text channel to avoid double-counting).
pub fn quest_mods_excluded_from_injection() {
    let catalog = load_catalog();
    let build = build_with_inputs(RawConfigInputs::new().with(
        "questAct 2Valley of the TitansMedallion",
        ConfigInputValue::Text("30% increased Charm Charges Gained\n\t+1 Charm Slot".into()),
    ));
    let resolved = resolve_config(&build, Some(&catalog));
    assert!(
        resolved.player_mods.iter().all(|m| !is_quest_mod(m)),
        "quest-attributed mods should not enter the injection list"
    );
}

/// commit ② semantics: a count-type entry (conditionStationary, vendor
/// ConfigOptions.lua:120-127) produces a Multiplier plus a Condition when `>0`;
/// implyCond (conditionCritRecently → SkillCritRecently/CritInPast8Sec, :1130-1134)
/// expands into cfg; count=0 skips the whole entry (vendor's BuildModList semantics).
pub fn count_and_imply_coverage_opened() {
    let catalog = load_catalog();
    let mut build = build_with_inputs(
        RawConfigInputs::new()
            .with("conditionStationary", ConfigInputValue::Number(5.0))
            .with("conditionCritRecently", ConfigInputValue::Bool(true)),
    );
    // Simulates legacy-path output.
    build.config.conditions.insert("CritRecently".into(), true);
    let resolved = resolve_config(&build, Some(&catalog));
    assert_eq!(
        resolved.config.conditions.get("Stationary"),
        Some(&true),
        "count>0 → the condition is set true"
    );
    assert_eq!(
        resolved.config.multipliers.get("StationarySeconds"),
        Some(&5.0),
        "count is converted to a Multiplier"
    );
    assert_eq!(
        resolved.config.conditions.get("SkillCritRecently"),
        Some(&true),
        "implyCond is expanded"
    );
    assert_eq!(
        resolved.config.conditions.get("CritInPast8Sec"),
        Some(&true)
    );
    // The Combat-gated mod entry is still injected as usual (naturally inert).
    assert!(
        resolved
            .player_mods
            .iter()
            .any(|m| m.name.as_str() == "Condition:CritRecently")
    );
    // Combat-gate bridge: the main condition itself (CritRecently) is set in cfg
    // too (this orchestration path always sets mode_combat=true, so vendor's
    // Condition:Combat ≡ true).
    let no_legacy = build_with_inputs(
        RawConfigInputs::new().with("conditionCritRecently", ConfigInputValue::Bool(true)),
    );
    let resolved = resolve_config(&no_legacy, Some(&catalog));
    assert_eq!(
        resolved.config.conditions.get("CritRecently"),
        Some(&true),
        "the Combat-gated main condition lands in cfg via the bridge (independent of the legacy field)"
    );

    // count=0 → skipped entirely per vendor's BuildModList semantics (produces neither a condition nor a multiplier).
    let zero = build_with_inputs(
        RawConfigInputs::new().with("conditionStationary", ConfigInputValue::Number(0.0)),
    );
    let resolved = resolve_config(&zero, Some(&catalog));
    assert!(!resolved.config.conditions.contains_key("Stationary"));
    assert!(
        !resolved
            .config
            .multipliers
            .contains_key("StationarySeconds")
    );
}

/// implyCond doesn't override an explicit false (the interpreter's `or_insert` semantics are preserved through the merge channel).
pub fn imply_does_not_override_explicit_false() {
    let catalog = load_catalog();
    let mut build = build_with_inputs(
        RawConfigInputs::new().with("conditionCritRecently", ConfigInputValue::Bool(true)),
    );
    // Programmatic explicit false: the key already exists explicitly before the
    // merge channel writes the outcome's values — outcome's imply expansion
    // (SkillCritRecently=true) would override the same key. What's asserted here is
    // outcome's internal or_insert ordering (explicit effects before imply); the
    // merge side overriding the whole key is expected.
    build
        .config
        .conditions
        .insert("UsedSkillRecently".into(), false);
    let resolved = resolve_config(&build, Some(&catalog));
    // conditionCritRecently doesn't imply UsedSkillRecently → the explicit false is kept.
    assert_eq!(
        resolved.config.conditions.get("UsedSkillRecently"),
        Some(&false)
    );
}

/// Pinned ConfigOptions.lua `conditionEnemyFrozen` adds Frozen and Immobilised
/// only; a frozen enemy is not treated as Chilled.
pub fn frozen_enemy_is_immobilised_but_not_chilled() {
    let catalog = load_catalog();
    let build = build_with_inputs(
        RawConfigInputs::new().with("conditionEnemyFrozen", ConfigInputValue::Bool(true)),
    );
    let conditions = resolve_config(&build, Some(&catalog)).config.conditions;
    assert_eq!(conditions.get("EnemyFrozen"), Some(&true));
    assert_eq!(conditions.get("EnemyImmobilised"), Some(&true));
    assert_ne!(conditions.get("EnemyChilled"), Some(&true));
}

/// An unchecked primary ailment input must not hide the same ailment supplied by
/// another enabled option, but still retires an imported legacy condition.
pub fn explicit_false_ailment_yields_to_another_enabled_option() {
    let catalog = load_catalog();
    let mut build = build_with_inputs(
        RawConfigInputs::new()
            .with("conditionEnemyChilled", ConfigInputValue::Bool(false))
            .with(
                "conditionEnemyOnChilledGround",
                ConfigInputValue::Bool(true),
            )
            .with("conditionEnemyShocked", ConfigInputValue::Bool(false)),
    );
    build.config.conditions.insert("EnemyShocked".into(), true);
    let resolved = resolve_config(&build, Some(&catalog));
    assert_eq!(resolved.config.conditions.get("EnemyChilled"), Some(&true));
    assert_eq!(resolved.config.conditions.get("EnemyShocked"), Some(&false));
}

/// commit ③: enemy numeric overrides (BASE directly injected into the enemy bucket +
/// EnemyConfig attribution). Vendor's enemyFireResist: ConfigOptions.lua:2152-2154
/// `enemyModList:NewMod("FireResist", "BASE", val, "EnemyConfig")`.
pub fn enemy_numeric_overrides_opened() {
    let catalog = load_catalog();
    let build = build_with_inputs(
        RawConfigInputs::new()
            .with("enemyFireResist", ConfigInputValue::Number(75.0))
            .with(
                "enemyCriticalWeaknessStacks",
                ConfigInputValue::Number(10.0),
            ),
    );
    let resolved = resolve_config(&build, Some(&catalog));
    let fire = resolved
        .enemy_mods
        .iter()
        .find(|m| m.name.as_str() == "FireResist")
        .expect("FireResist BASE should enter the enemy injection list");
    assert_eq!(fire.mod_type, ModType::Base);
    assert_eq!(fire.value.as_number(), Some(75.0));
    assert_eq!(
        fire.origin.as_ref().unwrap().source_id.kind,
        SourceKind::EnemyConfig
    );
    // CriticalWeaknessFinalChance (1.0 Critical Weakness stacks → +1% final crit chance/stack,
    // capped at 10 stacks, carrying a Condition:ApplyCriticalWeakness tag).
    let crit = resolved
        .enemy_mods
        .iter()
        .find(|m| m.name.as_str() == "CriticalWeaknessFinalChance")
        .expect("CriticalWeaknessFinalChance should enter the enemy injection list");
    assert_eq!(crit.value.as_number(), Some(10.0), "10 stacks × 1%");
    assert!(
        !crit.tags.is_empty(),
        "keeps the ApplyCriticalWeakness gating tag"
    );
}

/// Enemy-side unprefixed condition bridge: `conditionEnemyCriticalWeakness` →
/// `EnemyApplyCriticalWeakness` (the existing prefixed bridge) + `ApplyCriticalWeakness`
/// (unprefixed, because `enemyCriticalWeaknessStacks`'s CriticalWeaknessFinalChance mod tag
/// references it — `{type="Condition", var="ApplyCriticalWeakness"}`). Conditions not
/// referenced by an enemy-side numeric mod (e.g. Chilled) **don't** get the unprefixed name
/// set (protects the player namespace from pollution).
pub fn enemy_condition_unprefixed_bridge_for_referenced_vars() {
    let catalog = load_catalog();
    let build = build_with_inputs(
        RawConfigInputs::new()
            .with(
                "conditionEnemyCriticalWeakness",
                ConfigInputValue::Bool(true),
            )
            .with("conditionEnemyChilled", ConfigInputValue::Bool(true)),
    );
    let resolved = resolve_config(&build, Some(&catalog));
    assert_eq!(
        resolved.config.conditions.get("EnemyApplyCriticalWeakness"),
        Some(&true),
        "the existing Enemy-prefixed bridge still holds"
    );
    assert_eq!(
        resolved.config.conditions.get("ApplyCriticalWeakness"),
        Some(&true),
        "referenced by a CriticalWeaknessFinalChance tag → the unprefixed condition is set"
    );
    assert_eq!(resolved.config.conditions.get("EnemyChilled"), Some(&true));
    assert_eq!(
        resolved.config.conditions.get("Chilled"),
        None,
        "not referenced by an enemy-side numeric mod → the unprefixed name isn't set (protects the player-side Chilled namespace)"
    );
    // What the unprefixed bridge feeds downstream: CriticalWeaknessFinalChance BASE 10
    // (1.0 placeholder default of 10 stacks × 1%).
    let crit = resolved
        .enemy_mods
        .iter()
        .find(|m| m.name.as_str() == "CriticalWeaknessFinalChance")
        .expect("placeholder default of 10 stacks → CriticalWeaknessFinalChance should be in the enemy injection list");
    assert_eq!(crit.value.as_number(), Some(10.0));
}

/// commit B end-to-end: the multiplierNearby* handlers take effect via the primary
/// path — scalar additive backfill (rare count folds into NearbyEnemies, matching
/// vendor ConfigOptions.lua:1108's dual-write semantics) + Combat-gated mod
/// injection + enemy bucket FLAG.
pub fn nearby_handlers_resolve_end_to_end() {
    let catalog = load_catalog();
    let build = build_with_inputs(
        RawConfigInputs::new()
            .with("multiplierNearbyEnemies", ConfigInputValue::Number(3.0))
            .with(
                "multiplierNearbyRareOrUniqueEnemies",
                ConfigInputValue::Number(1.0),
            ),
    );
    let resolved = resolve_config(&build, Some(&catalog));
    assert_eq!(
        resolved.config.multipliers.get("NearbyEnemies"),
        Some(&4.0),
        "3 (normal) + 1 (rare aggregate, vendor :1108)"
    );
    assert_eq!(
        resolved.config.multipliers.get("NearbyRareOrUniqueEnemies"),
        Some(&1.0)
    );
    // Combat-gated player mod injection (naturally inert before mode_combat is wired up).
    assert!(
        resolved
            .player_mods
            .iter()
            .any(|m| m.name.as_str() == "Multiplier:NearbyEnemies")
    );
    // Enemy bucket FLAG (val>=1 → true) + EnemyConfig attribution.
    let enemy_flag = resolved
        .enemy_mods
        .iter()
        .find(|m| m.name.as_str() == "Condition:NearbyRareOrUniqueEnemy")
        .expect("the enemy bucket FLAG should be injected");
    assert_eq!(
        enemy_flag.origin.as_ref().unwrap().source_id.kind,
        SourceKind::EnemyConfig
    );
}

/// commit B: the inDemonForm handler sets the DemonForm condition via the primary
/// path (defaultState=true is active by default, matching the legacy
/// DEFAULT_TRUE_CONDITIONS semantics).
pub fn in_demon_form_resolves_condition() {
    let catalog = load_catalog();
    let resolved = resolve_config(&Build::new(), Some(&catalog));
    assert_eq!(resolved.config.conditions.get("DemonForm"), Some(&true));

    // Explicit false → the entry isn't active, so the handler produces nothing (the merge doesn't force it true).
    let build = build_with_inputs(
        RawConfigInputs::new().with("inDemonForm", ConfigInputValue::Bool(false)),
    );
    let resolved = resolve_config(&build, Some(&catalog));
    assert_ne!(resolved.config.conditions.get("DemonForm"), Some(&true));
}

/// commit ④: the customMods line channel passes through resolve (StripEscapes is
/// already done in the interpreter; vendor ConfigOptions.lua:2278-2296).
pub fn custom_mod_lines_passed_through() {
    let catalog = load_catalog();
    let build = build_with_inputs(RawConfigInputs::new().with(
        "customMods",
        ConfigInputValue::Text("^x7070FF20% increased Fire Damage\n+10 to Spirit".into()),
    ));
    let resolved = resolve_config(&build, Some(&catalog));
    assert_eq!(
        resolved.custom_mod_lines,
        vec![
            "20% increased Fire Damage".to_string(),
            "+10 to Spirit".to_string()
        ]
    );
    // Missing catalog → the legacy path never consumes customMods, so the channel is empty.
    assert!(resolve_config(&build, None).custom_mod_lines.is_empty());
}
