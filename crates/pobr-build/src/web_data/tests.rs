//! Synthetic-pack unit tests for `web_data` (no dependency on real game data).

use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

use pobr_data::catalog::{
    GrantedEffectDef, PassiveNodeDef, PassiveNodeKind, SkillGemDef, TextOrigin,
};
use pobr_gamedata::GameData;
use serde_json::{Value, json};

use super::*;
use crate::BuildData;
use crate::locale::LocaleSession;

fn memory_game(version: &str, languages: &[&str], files: &[(&str, Value)]) -> Rc<GameData> {
    let mut map: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    let manifest = json!({
        "schema_version": 2,
        "poe_version": version,
        "domains": { "base": [], "overlay": [], "generated": [] },
        "languages": languages,
    });
    map.insert(
        "manifest.json".to_string(),
        serde_json::to_vec(&manifest).unwrap(),
    );
    for (path, value) in files {
        map.insert((*path).to_string(), serde_json::to_vec(value).unwrap());
    }
    Rc::new(GameData::from_memory(map))
}

fn sha() -> String {
    "a".repeat(64)
}

fn valid_display_texts(version: &str, locale: &str, entries: Value, scopes: Value) -> Value {
    json!({
        "schema": "pobr-native-display-texts/v1",
        "game_patch": version,
        "realm": "international",
        "locale": locale,
        "catalog_sha256": sha(),
        "entries": entries,
        "scopes": scopes,
    })
}

fn node(skill: u32, connections: &[u32], ascendancy_id: Option<&str>) -> PassiveNodeDef {
    PassiveNodeDef {
        skill,
        id: format!("n{skill}"),
        name: Some(format!("Node {skill}")),
        kind: PassiveNodeKind::Normal,
        stats: vec![],
        native_stats: None,
        group: None,
        orbit: None,
        orbit_index: None,
        x: None,
        y: None,
        connections: connections.to_vec(),
        ascendancy_id: ascendancy_id.map(str::to_string),
        unlock_constraint: None,
        variants: vec![],
        apply_to_armour: false,
    }
}

#[test]
fn validates_display_texts_identity_origins_and_rejects_null() {
    let raw = json!({
        "schema": "pobr-native-display-texts/v1",
        "game_patch": "test",
        "realm": "international",
        "locale": "zh-TW",
        "catalog_sha256": sha(),
        "entries": { "Ours": "自訂", "Blocked": null },
        "scopes": { "PassiveSkills.Name": { "p1": ["Node", "節點"] } },
        "origins": {
            "entries": { "Ours": "mine", "Official": "official", "Null": null },
            "scopes": { "PassiveSkills.Name": { "p1": "human" } }
        }
    });
    let parsed = validate_native_display_texts(&raw, "test", "zh-TW").unwrap();
    assert_eq!(parsed.entry_origins["Ours"], Some(TextOrigin::Agent));
    assert_eq!(parsed.entry_origins["Official"], None);
    assert_eq!(parsed.entry_origins["Null"], None);
    assert_eq!(
        parsed.scope_origins["PassiveSkills.Name"]["p1"],
        Some(TextOrigin::Human)
    );
    assert!(validate_native_display_texts(&Value::Null, "test", "zh-TW").is_err());
    assert!(validate_native_display_texts(&raw, "other", "zh-TW").is_err());
    assert!(validate_native_display_texts(&raw, "test", "zh-CN").is_err());
}

#[test]
fn validates_item_class_names_shape_and_meta() {
    let valid = json!({
        "_meta": {
            "schema": "repoe-item-class-names/v1",
            "game": "poe2",
            "game_patch": "test",
            "realm": "international"
        },
        "scopes": { "ItemClasses.Name": { "Ring": "Rings" } }
    });
    assert_eq!(
        validate_item_class_names(&valid, "test").unwrap()["Ring"],
        "Rings"
    );
    assert!(validate_item_class_names(&valid, "other").is_err());
    assert!(validate_item_class_names(&Value::Null, "test").is_err());
    assert!(validate_item_class_names(&json!({"scopes": {}}), "test").is_err());
    assert!(
        validate_item_class_names(
            &json!({"scopes": {"ItemClasses.Name": {"Ring": ""}}}),
            "test"
        )
        .is_err()
    );
}

#[test]
fn passive_tree_uses_in_memory_build_data_and_reports_unavailable_versions() {
    let game = memory_game("0.5.5.8", &[], &[]);
    let mut build = BuildData::empty();
    build.passive_nodes.insert(20, node(20, &[], None));
    build.passive_nodes.insert(10, node(10, &[20], None));
    build
        .versioned_passive_nodes
        .insert("0_4".to_string(), HashMap::from([(2, node(2, &[], None))]));

    let default = passive_tree(&game, &build, Some("Default")).unwrap();
    assert_eq!(
        default.iter().map(|n| n.skill).collect::<Vec<_>>(),
        [10, 20]
    );
    let historical = passive_tree(&game, &build, Some("0_4")).unwrap();
    assert_eq!(historical.iter().map(|n| n.skill).collect::<Vec<_>>(), [2]);
    let err = passive_tree(&game, &build, Some("unregistered")).unwrap_err();
    assert!(err.to_string().contains("unavailable"), "{err}");
}

#[test]
fn class_names_and_gem_descriptions_match_web_contracts() {
    let display_cn = valid_display_texts(
        "test",
        "zh-CN",
        json!({ "Warrior": null, "Titan": "泰坦" }),
        json!({
            "Characters.Name": { "Warrior": ["Warrior", null] },
            "Ascendancy.Name": { "Warrior1": ["Titan", "泰坦"] },
            "ActiveSkills.Description": { "active": ["Cast a [Spell].", "施放一个[Spell|法术]。"] }
        }),
    );
    let game = memory_game(
        "test",
        &["zh-CN"],
        &[
            (
                "base/passive_tree_meta.json",
                json!({
                    "tree": "default",
                    "classes": [{
                        "name": "Warrior", "base_str": 10, "base_dex": 5, "base_int": 5,
                        "ascendancies": [{ "id": "Warrior1", "name": "Titan" }]
                    }]
                }),
            ),
            (
                "i18n/zh-CN/classes.json",
                json!({ "classes": { "Warrior": "旧战士" }, "ascendancies": { "Titan": "旧泰坦" } }),
            ),
            ("i18n/zh-CN/display_texts.json", display_cn),
            (
                "overlay/gem_descriptions.json",
                json!({
                    "scopes": {
                        "GemEffects.SupportText": { "variant": "Supports [Spell] Skills." },
                        "ActiveSkills.Description": { "active": "Cast a [Spell]." }
                    }
                }),
            ),
            (
                "overlay/gem_effects.json",
                json!({
                    "gems": [{
                        "gem_id": "Gem",
                        "granted_effect_id": "Support",
                        "variant_id": "variant"
                    }]
                }),
            ),
        ],
    );

    let catalogs = load_native_display_catalogs(&game).unwrap();
    let names = class_names(&game, &catalogs).unwrap();
    let cn = &names.locales.as_ref().unwrap()["zh-CN"];
    assert_eq!(cn.classes["Warrior"], None);
    assert_eq!(cn.ascendancies["Titan"].as_deref(), Some("泰坦"));

    let mut build = BuildData::empty();
    build.granted_effects.insert(
        "Effect".to_string(),
        GrantedEffectDef {
            id: "Effect".to_string(),
            is_support: false,
            active_skill: Some("active".to_string()),
            displayed_name: None,
            cast_time: None,
            stat_set: None,
            additional_stat_set_ids: vec![],
            cost_types: vec![],
            skill_types: vec![],
            require_skill_types: vec![],
            add_skill_types: vec![],
            exclude_skill_types: vec![],
            cannot_be_supported: false,
            support_gems_only: false,
            minion_list: vec![],
            add_minion_list: vec![],
            minion_uses: vec![],
            minion_has_item_set: false,
            ignore_minion_types: false,
        },
    );
    build.skill_gems.insert(
        "Gem".to_string(),
        SkillGemDef {
            id: "Gem".to_string(),
            gem_type: Some(1),
            gem_colour: Some(3),
            min_level_req: 1,
            str_pct: 0,
            dex_pct: 0,
            int_pct: 100,
            is_support: true,
            gem_effect_id: None,
            granted_effect_id: Some("Support".to_string()),
            additional_granted_effect_ids: vec![],
            gem_tags: vec![],
            level_requirements: vec![],
        },
    );

    let index = gem_descriptions(&game, &build, || Ok(catalogs.clone()))
        .unwrap()
        .expect("gem_descriptions present");
    assert_eq!(index.active_skills["Effect"], "active");
    assert_eq!(index.variants["Support"], vec!["variant"]);
    assert_eq!(index.requirements["Support"], Some(vec!["int"]));
    assert_eq!(index.catalogs.len(), 1);
    assert!(
        index.catalogs[0]
            .scopes
            .contains_key("ActiveSkills.Description")
    );
    assert!(!index.catalogs[0].scopes.contains_key("Characters.Name"));
}

#[test]
fn localizer_enforces_strict_item_class_ids_mentions_and_supplement_priority() {
    let wolf_id = "Metadata/Monsters/Wolves/WolfCompanion";
    let display_cn = validate_native_display_texts(
        &json!({
            "schema": "pobr-native-display-texts/v1",
            "game_patch": "test",
            "realm": "international",
            "locale": "zh-CN",
            "catalog_sha256": sha(),
            "entries": { "Blocked": null, "SuppEntry": "补充行", "OfficialYield": "补充让位" },
            "scopes": {
                "PassiveSkills.Name": {
                    "mana10": ["Mana Regeneration", "魔力再生"],
                    "supp1": ["SuppPassive", "补充天赋"]
                },
                "ItemClasses.Name": { "Body Armour": ["Body Armours", "护甲"] },
                "MonsterVarieties.Name": { wolf_id: ["Wolf Companion", "狼伙伴"] }
            },
            "origins": {
                "entries": { "SuppEntry": "agent", "OfficialYield": "agent" },
                "scopes": {
                    "PassiveSkills.Name": { "supp1": "agent" },
                    "MonsterVarieties.Name": { wolf_id: "human" }
                }
            }
        }),
        "test",
        "zh-CN",
    )
    .unwrap();

    let item_classes = BTreeMap::from([
        ("Body Armour".to_string(), "Body Armours".to_string()),
        ("Ring".to_string(), "Rings".to_string()),
    ]);
    let names = vec![GameDisplayName {
        name: "Mist Dancer".to_string(),
        name_zh_cn: Some("雾舞者".to_string()),
        name_zh_tw: Some("霧影舞者".to_string()),
    }];
    let localizer =
        DisplayLocalizer::from_parts(vec![display_cn], vec![], Some(item_classes), names).unwrap();

    // 1. Mentions match ASCII word boundaries only, never plural suffixes.
    let lines = vec![
        "Grants Level 20 Mist Dancer Skill".to_string(),
        "Mist Dancers unknown plural".to_string(),
        "Blocked".to_string(),
        "OfficialYield".to_string(),
    ];
    let rendered = vec![
        ("获得 20 级雾舞者技能".to_string(), None),
        ("雾舞者测试".to_string(), None),
        ("不应回退".to_string(), None),
        ("官方译文".to_string(), None),
    ];
    let tw_out = localizer.localize_prerendered_lines(
        &lines,
        rendered.clone(),
        "zh-TW",
        &["zh-TW".to_string(), "zh-CN".to_string()],
    );
    assert!(tw_out[0].script_convert);
    assert_eq!(tw_out[0].mentions.len(), 1);
    assert_eq!(tw_out[0].mentions[0].target, "霧影舞者");
    assert!(!tw_out[0].mentions[0].target_script_convert);
    assert!(tw_out[1].mentions.is_empty());

    // Blocked null entry blocks fallback in zh-CN; supplement yields to official rendering.
    let cn_out = localizer.localize_prerendered_lines(
        &lines,
        rendered,
        "zh-CN",
        &["zh-CN".to_string(), "zh-TW".to_string()],
    );
    assert_eq!(cn_out[2].text, "Blocked");
    assert_eq!(cn_out[3].text, "官方译文");
    assert_eq!(cn_out[3].origin, None);

    // 2. Strict vs legacy itemClass + monster chain script_convert + supplement yielding.
    let requests: Vec<GameNameRequest> = serde_json::from_value(json!([
        { "kind": "itemClass", "id": "Ring", "name": "Rings" },
        { "kind": "itemClass", "id": null, "name": "Rings" },
        { "kind": "itemClass", "name": "Ring" },
        { "kind": "monster", "id": wolf_id, "name": "Wolf Companion" },
        { "kind": "passive", "id": "supp1", "name": "SuppPassive" }
    ]))
    .unwrap();

    let tw_names = localizer.localize_names_with(
        &requests,
        "zh-TW",
        &["zh-TW".to_string(), "zh-CN".to_string()],
        |pending| {
            pending
                .iter()
                .map(|line| LocalizedText {
                    text: format!("rendered:{line}"),
                    origin: None,
                    script_convert: true,
                    mentions: vec![],
                })
                .collect()
        },
    );
    // Strict itemClass with missing/null id stays English without calling text path.
    assert_eq!(tw_names[0].text, "Rings");
    assert_eq!(tw_names[1].text, "Rings");
    // Legacy itemClass (omitted id) falls back to text path.
    assert_eq!(tw_names[2].text, "rendered:Ring");
    // Monster falls back along chain zh-TW -> zh-CN and marks script_convert = true.
    assert_eq!(tw_names[3].text, "狼伙伴");
    assert_eq!(tw_names[3].origin, Some(TextOrigin::Human));
    assert!(tw_names[3].script_convert);

    // Supplement passive yields to official text path in zh-CN.
    let cn_names =
        localizer.localize_names_with(&requests[4..5], "zh-CN", &["zh-CN".to_string()], |_| {
            vec![LocalizedText {
                text: "官方天赋".to_string(),
                origin: None,
                script_convert: false,
                mentions: vec![],
            }]
        });
    assert_eq!(cn_names[0].text, "官方天赋");
    assert_eq!(cn_names[0].origin, None);
}

#[test]
fn display_localizer_runs_with_locale_session_templates() {
    let game = memory_game(
        "test",
        &["zh-CN", "zh-TW"],
        &[
            ("i18n/zh-CN/_meta.json", json!({ "fallback": [] })),
            (
                "i18n/zh-CN/stat_lines.json",
                json!([{ "src": "生命上限 +{0}", "en": "+{0} to maximum Life" }]),
            ),
            ("i18n/zh-TW/_meta.json", json!({ "fallback": [] })),
        ],
    );
    let build = Rc::new(BuildData::empty());
    let mut session = LocaleSession::new(game.clone(), build);
    let localizer = DisplayLocalizer::load(&game, vec![]).unwrap();
    let res = localizer.localize_lines_detailed(
        &mut session,
        &["+50 to maximum Life".to_string()],
        "zh-TW",
    );
    assert_eq!(res[0].text, "生命上限 +50");
    assert!(res[0].script_convert);
}

#[test]
fn reconcile_jewel_allocation_and_connectivity_match_tree_rules() {
    let mut build = BuildData::empty();
    for n in [
        node(1, &[2, 3], None),
        node(2, &[], None),
        node(3, &[4], None),
        node(4, &[], None),
        node(10, &[11], None),
        node(11, &[], None),
        node(12, &[], None),
        node(99, &[], None),
    ] {
        build.passive_nodes.insert(n.skill, n);
    }

    let req = ReconcileJewelAllocationRequest {
        tree_version: None,
        allocated: vec![2, 3, 11, 12, 99],
        remaining: vec![2, 3, 11, 12, 99],
        root: 1,
        before_grants: vec![
            JewelAllocationGrant {
                source: 2,
                nodes: vec![12],
                roots: vec![10],
            },
            JewelAllocationGrant {
                source: 3,
                nodes: vec![12],
                roots: vec![],
            },
        ],
        after_grants: vec![JewelAllocationGrant {
            source: 3,
            nodes: vec![12],
            roots: vec![],
        }],
    };
    let res = reconcile_jewel_allocation(&build, &req).unwrap();
    // Node 11 lost its root grant from socket 2; 12 is still covered by socket 3; 99 is an unexplained island.
    assert_eq!(res.retained, vec![2, 3, 12, 99]);

    let conn = check_tree_connectivity(
        &build,
        &TreeConnectivityRequest {
            tree_version: None,
            allocated: vec![1, 2, 4],
            exclusive_nodes: None,
            root: Some(1),
            grants: vec![],
        },
    )
    .unwrap();
    assert!(conn.disconnected);
}
