//! Tests for PoBR-owned PoE2 trigger rules (`owned_trigger_configs`) and
//! optional `overlay/trigger_configs.json` compatibility/patch loading.

use std::collections::HashSet;
use std::fs;

use pobr_gamedata::domains::trigger_configs::owned_trigger_configs;
use pobr_gamedata::{GameData, repo_data_root};

fn version() -> String {
    pobr_gamedata::data_version()
}

/// Owned trigger rules are sorted, unique, non-empty, and every mapped
/// `match_effect_ids` entry exists in the active `base/granted_effects.json`.
#[test]
fn owned_trigger_configs_match_real_granted_effects() {
    let def = owned_trigger_configs();
    assert_eq!(def.configs.len(), 5, "five active PoE2 meta trigger rules");
    assert!(
        def.configs
            .array_windows()
            .all(|[a, b]| a.key.name < b.key.name),
        "key.name should be strictly ascending (unique)"
    );

    let effects: HashSet<String> = GameData::new(repo_data_root().join(version()))
        .granted_effects()
        .expect("granted_effects.json should load")
        .into_iter()
        .map(|effect| effect.id)
        .collect();

    for c in &def.configs {
        assert!(c.verified, "{}: owned entries are verified", c.key.name);
        assert!(
            c.vendor_ref.is_empty(),
            "{}: owned entries carry no vendor line reference",
            c.key.name
        );
        std::assert_matches!(
            c.key.kind.as_str(),
            "skill" | "triggered_by" | "unique_item",
            "{}: invalid kind {}",
            c.key.name,
            c.key.kind
        );
        assert!(
            !c.match_effect_ids.is_empty(),
            "{}: owned entry must bind at least one PoE2 granted effect id",
            c.key.name
        );
        for id in &c.match_effect_ids {
            assert!(
                effects.contains(id),
                "{}: match_effect_id {id} missing from base/granted_effects.json",
                c.key.name
            );
        }
        if let Some(handler) = c.handler_id.as_deref() {
            assert!(
                handler.starts_with("trigger:"),
                "handler id {handler} is missing the trigger: prefix"
            );
        }
        for cond in [&c.source_skill_cond, &c.triggered_skill_cond]
            .into_iter()
            .flatten()
        {
            assert!(
                !cond.is_empty(),
                "{}: an empty predicate should omit the field",
                c.key.name
            );
        }
    }
}

/// Spot-check the five owned PoE2 meta trigger rules so reference-basis and
/// non-Energy recognition keep exact behavioral parity.
#[test]
fn owned_meta_trigger_rules_keep_expected_semantics() {
    let def = owned_trigger_configs();
    let find = |effect_id: &str| {
        def.configs
            .iter()
            .find(|c| c.match_effect_ids.iter().any(|id| id == effect_id))
            .unwrap_or_else(|| panic!("missing owned trigger rule for {effect_id}"))
    };

    let coc = find("MetaCastOnCritPlayer");
    assert!(coc.trigger_on_crit);
    assert_eq!(
        coc.source_skill_cond.as_ref().unwrap().any_skill_types,
        vec!["Attack"]
    );

    let comk = find("MetaCastOnMeleeKillPlayer");
    assert!(comk.assuming_every_hit_kills);
    assert_eq!(comk.requires_condition.as_deref(), Some("KilledRecently"));
    assert_eq!(
        comk.source_skill_cond.as_ref().unwrap().any_skill_types,
        vec!["Melee"]
    );

    let cwdt = find("MetaCastWhenDamageTakenPlayer");
    assert!(cwdt.global_trigger && cwdt.source_is_self);

    let cws = find("MetaCastWhenStunnedPlayer");
    assert!(cws.global_trigger && cws.source_is_self);
    assert_eq!(
        cws.trigger_chance_stat.as_deref(),
        Some("chanceToTriggerOnStun")
    );

    let cwc = find("MetaCastWhileChannellingPlayer");
    assert_eq!(cwc.handler_id.as_deref(), Some("trigger:cwc_handler"));
}

/// Current snapshots no longer ship frozen `overlay/trigger_configs.json`,
/// while optional custom/legacy overlays remain readable when present.
#[test]
fn snapshot_omits_frozen_overlay_and_optional_override_still_loads() {
    let current = GameData::new(repo_data_root().join(version()))
        .trigger_configs()
        .unwrap();
    assert!(
        current.is_none(),
        "overlay/trigger_configs.json should be retired from the compiled snapshot"
    );

    let missing = GameData::new(repo_data_root().join("0.0.0.0-nonexistent"))
        .trigger_configs()
        .unwrap();
    assert!(missing.is_none());

    let dir = std::env::temp_dir().join(format!(
        "pobr-gamedata-trigger-configs-override-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("overlay")).unwrap();
    fs::write(
        dir.join("overlay/trigger_configs.json"),
        r#"{
            "configs": [
                {
                    "key": { "kind": "skill", "name": "custom trigger" },
                    "match_effect_ids": ["CustomTriggeredSkill"],
                    "global_trigger": true
                }
            ]
        }"#,
    )
    .unwrap();
    let loaded = GameData::new(&dir)
        .trigger_configs()
        .unwrap()
        .expect("optional overlay should load");
    assert_eq!(loaded.configs.len(), 1);
    assert_eq!(
        loaded.configs[0].match_effect_ids,
        vec!["CustomTriggeredSkill"]
    );
    assert!(loaded.configs[0].vendor_ref.is_empty());
    let _ = fs::remove_dir_all(&dir);
}
