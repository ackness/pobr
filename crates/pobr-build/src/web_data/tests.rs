//! Synthetic-pack unit tests for `web_data` (no dependency on real game data).

use std::collections::BTreeMap;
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
        variant_effects: vec![],
        icon: None,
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
    let game = memory_game("1.0.0.2.5", &[], &[]);
    let mut build = BuildData::empty();
    build.passive_nodes.insert(20, node(20, &[], None));
    build.passive_nodes.insert(10, node(10, &[20], None));
    let default = passive_tree(&game, &build, Some("Default")).unwrap();
    assert_eq!(
        default.iter().map(|n| n.skill).collect::<Vec<_>>(),
        [10, 20]
    );
    assert!(passive_tree(&game, &build, Some("0_4")).is_err());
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
            "ActiveSkills.Description": { "active": ["Cast a [Spell].", "施放一个[Spell|法术]。"] },
            "PoBR.GemEffects.SupportText": {"variant": ["Support", "辅助说明"]},
            "PoBR.Command.ShortDescription": {"command": ["Command", "命令侍从"]},
            "PoBR.BaseItemTypes.Name": {"Gem": ["Support", "补译名称"]}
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
            weapon_restrictions: vec![],
            support_weapon_restrictions: vec![],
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

    let tw = valid_display_texts(
        "test",
        "zh-TW",
        json!({}),
        json!({
            "ActiveSkills.DisplayedName": {"active": ["Cast", "施放"]},
            "BaseItemTypes.Name": {"Gem": ["Support", "輔助"]}
        }),
    );
    let tw = validate_native_display_texts(&tw, "test", "zh-TW").unwrap();
    let mut entries = vec![
        json!({"skill_id":"Effect","name":"Cast","name_zh_cn":"Cast"}),
        json!({"skill_id":"Effect","name":"Renamed"}),
        json!({"skill_id":"Support","name":"Support","name_zh_cn":"辅助",
            "effect_forms":[{"skill_id":"Effect"},{"skill_id":"Unknown"},{"skill_id":"Support"}]}),
        json!({"skill_id":"Source","name":"Cast","name_zh_cn":"施法",
            "effect_forms":[{"skill_id":"Effect"}]}),
    ];
    apply_native_gem_names(&mut entries, &build, &[tw]);
    assert_eq!(entries[0]["name_zh_tw"], "施放");
    assert!(entries[0]["name_zh_cn"].is_null());
    assert!(entries[1].get("name_zh_tw").is_none());
    assert_eq!(entries[2]["name_zh_tw"], "輔助");
    assert_eq!(entries[2]["name_zh_cn"], "辅助");
    let forms = &entries[2]["effect_forms"];
    assert_eq!(forms[0]["name_zh_tw"], "施放");
    assert_eq!(forms[0]["effect_name"], "Cast");
    assert!(forms[1].get("name_zh_tw").is_none());
    assert!(forms[2].get("name_zh_tw").is_none());
    assert!(entries[3]["effect_forms"][0].get("name_zh_tw").is_none());
    for template in ["號令：{0}", "飛速生長(<<support_context_attack>>)"] {
        let localized = valid_display_texts(
            "test",
            "zh-TW",
            json!({}),
            json!({"ActiveSkills.DisplayedName":{"active":["Command",template]}}),
        );
        let names = validate_native_display_texts(&localized, "test", "zh-TW").unwrap();
        let mut rows = vec![
            json!({"skill_id":"Source","name":"Skill","effect_forms":[{"skill_id":"Effect"}]}),
        ];
        apply_native_gem_names(&mut rows, &build, &[names]);
        assert!(rows[0]["effect_forms"][0].get("name_zh_tw").is_none());
    }

    let mut missing = vec![
        json!({"skill_id":"Support","name":"Support"}),
        json!({"skill_id":"Support","name":"Renamed"}),
        json!({"skill_id":"Support","name":"Support","name_zh_tw":"輔助"}),
    ];
    apply_native_gem_names(&mut missing, &build, &catalogs);
    assert_eq!(missing[0]["name_zh_cn"], "补译名称");
    assert_eq!(missing[0]["supplemented_name"], true);
    for row in &missing[1..] {
        assert!(row.get("name_zh_cn").is_none());
        assert!(row.get("supplemented_name").is_none());
    }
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
    let scopes = &index.catalogs[0].scopes;
    assert!(scopes.contains_key("PoBR.GemEffects.SupportText"));
    assert!(scopes.contains_key("PoBR.Command.ShortDescription"));
    assert!(!scopes.contains_key("PoBR.BaseItemTypes.Name"));
}

#[test]
fn specific_skill_levels_prefer_the_verified_gem_over_a_generic_word() {
    let gem = "Metadata/Items/Gems/SkillGemPerforate";
    let pobr_gem = "Metadata/Items/Gems/SkillGemCloakOfDarkness";
    let blocked_gem = "Metadata/Items/Gems/SkillGemBlocked";
    let twin_a = "Metadata/Items/Gems/SkillGemTwinA";
    let twin_b = "Metadata/Items/Gems/SkillGemTwinB";
    let lines = [
        "+1 to Level of all Perforate Skills",
        "+(1-3) to Level of all Perforate Skills",
        "+2 to Level of all Perforate Skills",
        "+3 to Level of all Perforate Skills",
        "+1 to Level of all Attack Skills",
        "Perforate",
        "+(1-2) to Level of all Perforate Skills",
        "+1 to Level of all Cloak of Darkness Skills",
        "+1 to Level of all BlockedGem Skills",
        "+1 to Level of all TwinGem Skills",
        "+x to Level of all Perforate Skills",
        "+1 to Level of all Perforate Skills",
    ];
    let mut cn = valid_display_texts(
        "test",
        "zh-CN",
        json!({
            (lines[0]): "所有连环突刺技能等级 +1",
            (lines[1]): "所有连环突刺技能等级 +(1-3)",
            (lines[2]): "所有其他技能等级 +2",
            (lines[3]): "所有连环突刺技能等级 +1",
            (lines[4]): "所有攻击技能等级 +1",
            (lines[5]): "连环突刺",
            (lines[6]): "所有连环突刺技能等级 +(1-2)",
            (lines[7]): "所有黑暗斗篷技能等级 +1",
            (lines[8]): "所有已阻断宝石技能等级 +1",
            (lines[9]): "所有同名宝石甲技能等级 +1",
            (lines[10]): "所有连环突刺技能等级 +x"
        }),
        json!({
            "BaseItemTypes.Name": {
                (gem): ["Perforate", "连环突刺"],
                (blocked_gem): ["BlockedGem", null],
                (twin_a): ["TwinGem", "同名宝石甲"],
                (twin_b): ["TwinGem", "同名宝石乙"]
            },
            "PoBR.BaseItemTypes.Name": {
                (pobr_gem): ["Cloak of Darkness", "黑暗斗篷"],
                (blocked_gem): ["BlockedGem", "已阻断宝石"]
            }
        }),
    );
    cn["origins"] =
        json!({"entries":lines.iter().map(|line| (*line, "agent")).collect::<BTreeMap<_,_>>()});
    let localizer = DisplayLocalizer::from_parts(
        vec![validate_native_display_texts(&cn, "test", "zh-CN").unwrap()],
        vec![
            (gem.into(), "Perforate".into()),
            (pobr_gem.into(), "Cloak of Darkness".into()),
            (blocked_gem.into(), "BlockedGem".into()),
            (twin_a.into(), "TwinGem".into()),
            (twin_b.into(), "TwinGem".into()),
            ("Metadata/Items/Rings/A".into(), "Attack".into()),
        ],
        None,
        vec![],
    )
    .unwrap();
    let rendered = [
        "所有凿击技能等级 +1",
        "所有凿击技能等级 +(1-3)",
        "所有凿击技能等级 +2",
        "所有凿击技能等级 +3",
        "已有攻击等级译文",
        "凿击",
        "连环突刺技能等级 +(1-2)",
        "所有旧暗篷技能等级 +1",
        "所有旧阻断技能等级 +1",
        "所有旧同名技能等级 +1",
        "所有凿击技能等级 +x",
        "所有凿击技能等级 ++1",
    ];
    let result = localizer.localize_prerendered_lines(
        &lines.map(str::to_owned),
        rendered.map(|text| (text.to_owned(), None)).to_vec(),
        "zh-CN",
        &["zh-CN".into()],
    );
    assert_eq!(result[0].text, "所有连环突刺技能等级 +1");
    assert_eq!(result[1].text, "所有连环突刺技能等级 +(1-3)");
    assert_eq!(result[0].origin, Some(TextOrigin::Agent));
    for (row, old) in result[2..7].iter().zip(&rendered[2..7]) {
        assert_eq!(&row.text, old);
    }
    // Unowned BaseItemTypes.Name falls back to PoBR.BaseItemTypes.Name.
    assert_eq!(result[7].text, "所有黑暗斗篷技能等级 +1");
    assert_eq!(result[7].origin, Some(TextOrigin::Agent));
    // Explicit null block, conflicting gem IDs, invalid rolls, and double signs stay rejected.
    for (row, old) in result[8..].iter().zip(&rendered[8..]) {
        assert_eq!(&row.text, old);
    }
}

#[test]
fn specific_skill_level_lines_end_to_end_resolve_stale_words_for_gems() {
    let viper = "Metadata/Items/Gems/SkillGemViperStrike";
    let perforate = "Metadata/Items/Gems/SkillGemPerforate";
    let eclipse = "Metadata/Items/Gems/SkillGemEclipse";
    let cyclone = "Metadata/Items/Gems/SkillGemCyclone";
    let rending_a = "Metadata/Items/Gems/SkillGemRendingDash";
    let rending_b = "Metadata/Items/Gems/UniqueSkillGemRendingDash";
    let base_item = |id: &str, name: &str| {
        json!({
            "id": id,
            "name": name,
            "item_class": "Active Skill Gem",
            "drop_level": 1,
            "width": 1,
            "height": 1,
            "tags": ["gem"],
            "implicits": [],
            "mod_domain": 1
        })
    };
    let cn_entries = json!({
        "+1 to Level of all Viper Strike Skills": "所有蝮蛇打击技能等级 +1",
        "+(1-3) to Level of all Viper Strike Skills": "所有蝮蛇打击技能等级 +(1-3)",
        "+1 to Level of all Perforate Skills": "所有连环突刺技能等级 +1",
        "+(1-3) to Level of all Perforate Skills": "所有连环突刺技能等级 +(1-3)",
        "+1 to Level of all Eclipse Skills": "所有黑暗之蚀技能等级 +1",
        "+(1-3) to Level of all Eclipse Skills": "所有黑暗之蚀技能等级 +(1-3)",
        "+1 to Level of all Cyclone Skills": "所有旋风斩技能等级 +1",
        "+2 to Level of all Rending Dash Skills": "所有撕裂冲刺技能等级 +2",
        "+1 to Level of all Attack Skills": "所有补译攻击技能等级 +1"
    });
    let mut cn = valid_display_texts(
        "test",
        "zh-CN",
        cn_entries.clone(),
        json!({
            "BaseItemTypes.Name": {
                (viper): ["Viper Strike", "蝮蛇打击"],
                (perforate): ["Perforate", "连环突刺"],
                (eclipse): ["Eclipse", "黑暗之蚀"],
                (cyclone): ["Cyclone", "旋风斩"],
                (rending_a): ["Rending Dash", "撕裂冲刺"],
                (rending_b): ["Rending Dash", "撕裂冲刺"]
            }
        }),
    );
    cn["origins"] = json!({
        "entries": cn_entries
            .as_object()
            .unwrap()
            .keys()
            .map(|k| (k.as_str(), "agent"))
            .collect::<BTreeMap<_, _>>(),
        "scopes": {
            "BaseItemTypes.Name": {
                (viper): "agent",
                (perforate): "agent",
                (eclipse): "agent"
            }
        }
    });
    let tw_entries = json!({
        "+1 to Level of all Viper Strike Skills": "所有毒蛇打擊技能等級 +1",
        "+(1-3) to Level of all Viper Strike Skills": "所有毒蛇打擊技能等級 +(1-3)",
        "+1 to Level of all Perforate Skills": "所有裂地刺穿技能等級 +1",
        "+(1-3) to Level of all Perforate Skills": "所有裂地刺穿技能等級 +(1-3)",
        "+1 to Level of all Eclipse Skills": "所有日蝕技能等級 +1",
        "+(1-3) to Level of all Eclipse Skills": "所有日蝕技能等級 +(1-3)",
        "+1 to Level of all Cyclone Skills": "所有旋風斬技能等級 +1",
        "+2 to Level of all Rending Dash Skills": "所有風切突刺技能等級 +2"
    });
    let mut tw = valid_display_texts(
        "test",
        "zh-TW",
        tw_entries.clone(),
        json!({
            "BaseItemTypes.Name": {
                (viper): ["Viper Strike", "毒蛇打擊"],
                (perforate): ["Perforate", "裂地刺穿"],
                (eclipse): ["Eclipse", "日蝕"],
                (cyclone): ["Cyclone", "旋風斬"],
                (rending_a): ["Rending Dash", "風切突刺"],
                (rending_b): ["Rending Dash", "風切突刺"]
            }
        }),
    );
    tw["origins"] = json!({
        "entries": tw_entries
            .as_object()
            .unwrap()
            .keys()
            .map(|k| (k.as_str(), "agent"))
            .collect::<BTreeMap<_, _>>()
    });
    let game = memory_game(
        "test",
        &["zh-CN", "zh-TW"],
        &[
            (
                "base/base_items.json",
                json!([
                    base_item(viper, "Viper Strike"),
                    base_item(perforate, "Perforate"),
                    base_item(eclipse, "Eclipse"),
                    base_item(cyclone, "Cyclone"),
                    base_item(rending_a, "Rending Dash"),
                    base_item(rending_b, "Rending Dash")
                ]),
            ),
            ("i18n/zh-CN/_meta.json", json!({ "fallback": [] })),
            (
                "i18n/zh-CN/stat_lines.json",
                json!([
                    { "src": "所有{1}技能等级 +{0}", "en": "+{0} to Level of all {1} Skills" }
                ]),
            ),
            (
                "i18n/zh-CN/words.json",
                json!({
                    "Viper Strike": "毒蛇打击",
                    "Perforate": "凿击",
                    "Eclipse": "日蚀",
                    "Cyclone": "旋风斩",
                    "Rending Dash": "旧突刺",
                    "Attack": "攻击"
                }),
            ),
            ("i18n/zh-CN/display_texts.json", cn),
            ("i18n/zh-TW/_meta.json", json!({ "fallback": ["zh-CN"] })),
            ("i18n/zh-TW/display_texts.json", tw),
        ],
    );
    let mut session = LocaleSession::new(game.clone(), Rc::new(BuildData::empty()));
    let localizer = DisplayLocalizer::load(&game, vec![]).unwrap();
    let lines = [
        "+1 to Level of all Viper Strike Skills",
        "+(1-3) to Level of all Viper Strike Skills",
        "+1 to Level of all Perforate Skills",
        "+(1-3) to Level of all Perforate Skills",
        "+1 to Level of all Eclipse Skills",
        "+(1-3) to Level of all Eclipse Skills",
        "+1 to Level of all Cyclone Skills",
        "+2 to Level of all Rending Dash Skills",
        "+1 to Level of all Attack Skills",
    ]
    .map(str::to_owned);

    let cn_out = localizer.localize_lines_detailed(&mut session, &lines, "zh-CN");
    assert_eq!(
        cn_out.iter().map(|r| r.text.as_str()).collect::<Vec<_>>(),
        [
            "所有蝮蛇打击技能等级 +1",
            "所有蝮蛇打击技能等级 +(1-3)",
            "所有连环突刺技能等级 +1",
            "所有连环突刺技能等级 +(1-3)",
            "所有黑暗之蚀技能等级 +1",
            "所有黑暗之蚀技能等级 +(1-3)",
            "所有旋风斩技能等级 +1",
            "所有撕裂冲刺技能等级 +2",
            "所有攻击技能等级 +1",
        ]
    );
    assert_eq!(
        cn_out.iter().map(|r| r.origin).collect::<Vec<_>>(),
        [
            Some(TextOrigin::Agent),
            Some(TextOrigin::Agent),
            Some(TextOrigin::Agent),
            Some(TextOrigin::Agent),
            Some(TextOrigin::Agent),
            Some(TextOrigin::Agent),
            None,
            Some(TextOrigin::Agent),
            None,
        ]
    );
    for i in [0, 1, 2, 3, 4, 5, 7] {
        assert!(!cn_out[i].script_convert, "line {}", lines[i]);
    }

    let tw_out = localizer.localize_lines_detailed(&mut session, &lines[..8], "zh-TW");
    assert_eq!(
        tw_out.iter().map(|r| r.text.as_str()).collect::<Vec<_>>(),
        [
            "所有毒蛇打擊技能等級 +1",
            "所有毒蛇打擊技能等級 +(1-3)",
            "所有裂地刺穿技能等級 +1",
            "所有裂地刺穿技能等級 +(1-3)",
            "所有日蝕技能等級 +1",
            "所有日蝕技能等級 +(1-3)",
            "所有旋風斬技能等級 +1",
            "所有風切突刺技能等級 +2",
        ]
    );
    assert!(tw_out.iter().all(|r| !r.script_convert));
}

#[test]
fn grant_lines_preserve_the_level_and_use_only_verified_gem_names() {
    let mut cn = valid_display_texts(
        "test",
        "zh-CN",
        json!({
            "Grants Skill:": "获得技能：", "Grants Skill: Level": "获得技能：等级",
            "DNT Coating": "开发占位（DNT Coating）",
            "Blood Nova": "鲜血新星", "Unknown": "其他词条", "Twin": "同名词条"
        }),
        json!({"BaseItemTypes.Name":{
            "Metadata/Items/Gem/A":["Link","羁绊"],
            "Metadata/Items/Gem/C":["Twin","同名甲"],
            "Metadata/Items/Gem/D":["Twin","同名乙"]
        }}),
    );
    let tw = valid_display_texts(
        "test",
        "zh-TW",
        json!({}),
        json!({
            "BaseItemTypes.Name":{"Metadata/Items/Gems/B":["Ward","結界"]}
        }),
    );
    cn["origins"] =
        json!({"entries": {"Blood Nova":"agent","Unknown":"agent","Twin":"agent"}, "scopes":{}});
    let localizer = DisplayLocalizer::from_parts(
        vec![
            validate_native_display_texts(&cn, "test", "zh-CN").unwrap(),
            validate_native_display_texts(&tw, "test", "zh-TW").unwrap(),
        ],
        vec![
            ("Metadata/Items/Gem/A".into(), "Link".into()),
            (
                "Metadata/Items/Gems/TriggeredNova".into(),
                "Blood Nova".into(),
            ),
            ("Metadata/Items/Gems/B".into(), "Ward".into()),
            ("Metadata/Items/Gem/C".into(), "Twin".into()),
            ("Metadata/Items/Gem/D".into(), "Twin".into()),
            ("Metadata/Items/Armours/Ward".into(), "Ward".into()),
        ],
        None,
        vec![],
    )
    .unwrap();
    let lines = [
        "Grants Skill: Level 17 Link",
        "Grants Skill: <underline>{Ward}",
        "Grants Skill: Level x Link",
        "Grants Skill: Twin",
        "Grants Skill: Link",
        "Grants Skill: Unknown",
        "Grants Skill: Level 9 DNT Coating",
        "Grants Skill: Level 17 Blood Nova",
        "Grants Skill: Level 2 Blood Nova",
    ]
    .map(str::to_owned);
    let mut rendered: Vec<_> = lines.iter().map(|line| (line.clone(), None)).collect();
    rendered[4].0 = "已有整行译文".into();
    let out = localizer.localize_prerendered_lines(
        &lines,
        rendered,
        "zh-CN",
        &["zh-CN".into(), "zh-TW".into()],
    );
    assert_eq!(out[0].text, "获得技能：等级 17 羁绊");
    assert_eq!(out[1].text, "获得技能：結界");
    assert!(out[1].script_convert);
    for i in [2, 3, 5] {
        assert_eq!(out[i].text, lines[i]);
    }
    assert_eq!(out[4].text, "已有整行译文");
    assert_eq!(out[6].text, "获得技能：等级 9 开发占位（DNT Coating）");
    assert_eq!(out[7].text, "获得技能：等级 17 鲜血新星");
    assert_eq!(out[7].origin, Some(TextOrigin::Agent));
    assert_eq!(out[8].text, "获得技能：等级 2 鲜血新星");
}

#[test]
fn base_id_resolves_same_name_variants_without_lending_their_translation() {
    let tw = valid_display_texts(
        "test",
        "zh-TW",
        json!({}),
        json!({
            "BaseItemTypes.Name":{"A":["Sword","甲劍"],"B":["Sword","乙劍"],"C":["Old","舊劍"]}
        }),
    );
    let localizer = DisplayLocalizer::from_parts(
        vec![validate_native_display_texts(&tw, "test", "zh-TW").unwrap()],
        ["A", "B", "C"]
            .into_iter()
            .map(|id| (id.into(), "Sword".into()))
            .collect(),
        None,
        vec![],
    )
    .unwrap();
    let requests: Vec<GameNameRequest> = serde_json::from_value(json!([
        {"kind":"base","name":"Sword","id":"A"},
        {"kind":"base","name":"Sword","id":"B"},
        {"kind":"base","name":"Sword"},
        {"kind":"base","name":"Sword","id":"C"},
        {"kind":"base","name":"Sword","id":"Unknown"},
        {"kind":"base","name":"Sword","id":null}
    ]))
    .unwrap();
    let labels = localizer.localize_names_with(&requests, "zh-TW", &["zh-TW".into()], |pending| {
        assert!(pending.is_empty());
        vec![]
    });
    assert_eq!(
        labels.iter().map(|s| s.text.as_str()).collect::<Vec<_>>(),
        ["甲劍", "乙劍", "Sword", "Sword", "Sword", "Sword"]
    );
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
    let partial = localizer.localize_prerendered_lines(
        &["OfficialYield".into()],
        vec![("零散 OfficialYield".into(), None)],
        "zh-CN",
        &["zh-CN".into()],
    );
    assert_eq!(partial[0].text, "补充让位");
    assert_eq!(partial[0].origin, Some(TextOrigin::Agent));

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
fn simplified_names_use_verified_international_scopes_before_english() {
    let cn = valid_display_texts(
        "test",
        "zh-CN",
        json!({"Blocked": null}),
        json!({
            "PassiveSkills.Name": {"cn": ["Life", "生命"], "tw": ["Knight", null], "stale": ["Old", null]},
            "MonsterVarieties.Name": {"wolf": ["Wolf", null]}
        }),
    );
    let tw = valid_display_texts(
        "test",
        "zh-TW",
        json!({"Blocked": "範圍"}),
        json!({
            "PassiveSkills.Name": {"cn": ["Life", "血量"], "tw": ["Knight", "騎士"], "stale": ["Old", "舊名"]},
            "MonsterVarieties.Name": {"wolf": ["Wolf", "野狼"]},
            "ItemClasses.Name": {"Ring": ["Rings", "戒指"]},
            "BaseItemTypes.Name": {"gem": ["Gem", "寶石"], "amulet": ["Amulet", "項鍊"]}
        }),
    );
    let localizer = DisplayLocalizer::from_parts(
        vec![
            validate_native_display_texts(&cn, "test", "zh-CN").unwrap(),
            validate_native_display_texts(&tw, "test", "zh-TW").unwrap(),
        ],
        vec![
            ("gem".into(), "Gem".into()),
            ("amulet".into(), "Amulet".into()),
        ],
        Some(BTreeMap::from([("Ring".into(), "Rings".into())])),
        vec![GameDisplayName {
            name: "Amulet".into(),
            name_zh_cn: Some("护身符".into()),
            name_zh_tw: None,
        }],
    )
    .unwrap();
    let requests = serde_json::from_value::<Vec<GameNameRequest>>(json!([
        {"kind":"passive","id":"cn","name":"Life"},
        {"kind":"passive","id":"tw","name":"Knight"},
        {"kind":"monster","id":"wolf","name":"Wolf"},
        {"kind":"itemClass","id":"Ring","name":"Rings"},
        {"kind":"base","name":"Gem"},
        {"kind":"passive","id":"stale","name":"New"},
        {"kind":"itemClass","id":"unknown","name":"Rings"},
        {"kind":"base","name":"Amulet"}
    ]))
    .unwrap();
    let chain = ["zh-CN".to_owned(), "zh-TW".to_owned()];
    let names = localizer.localize_names_with(&requests, "zh-CN", &chain, |pending| {
        assert_eq!(pending, ["New", "Amulet"]);
        let rendered = pending.iter().map(|text| (text.clone(), None)).collect();
        localizer.localize_prerendered_lines(pending, rendered, "zh-CN", &chain)
    });
    assert_eq!(
        names.iter().map(|n| n.text.as_str()).collect::<Vec<_>>(),
        [
            "生命",
            "騎士",
            "野狼",
            "戒指",
            "寶石",
            "New",
            "Rings",
            "护身符"
        ]
    );
    assert!(!names[0].script_convert);
    assert!(names[1..5].iter().all(|n| n.script_convert));
    let lines = localizer.localize_prerendered_lines(
        &["Blocked".into()],
        vec![("Blocked".into(), None)],
        "zh-CN",
        &chain,
    );
    assert_eq!(lines[0].text, "範圍");
    assert!(lines[0].script_convert);
}

#[test]
fn international_display_names_do_not_change_item_import_or_override_passive_dictionary() {
    let tw = valid_display_texts(
        "test",
        "zh-TW",
        json!({}),
        json!({
            "BaseItemTypes.Name": {"a": ["First Ring", "金戒"], "b": ["Second Ring", "金戒"]},
            "PassiveSkills.Name": {"p": ["Cold Damage", "冰冷傷害"], "q": ["Mana Regeneration", "魔力回復"]}
        }),
    );
    let game = memory_game(
        "test",
        &["zh-CN", "zh-TW"],
        &[
            (
                "i18n/zh-CN/passive_names.json",
                json!({"Cold Damage": "冰霜伤害", "Mana Regeneration": "魔力再生"}),
            ),
            (
                "i18n/zh-CN/display_texts.json",
                valid_display_texts(
                    "test",
                    "zh-CN",
                    json!({"Mana Regeneration":null}),
                    json!({}),
                ),
            ),
            (
                "i18n/zh-CN/stat_lines.json",
                json!([{"src":"生命 +{0}","en":"+{0} to Life"}]),
            ),
            ("i18n/zh-TW/display_texts.json", tw),
            ("i18n/zh-TW/base_items.json", json!({"a":"第一戒指"})),
        ],
    );
    let mut build = BuildData::empty();
    for (id, name) in [("a", "First Ring"), ("b", "Second Ring")] {
        build.base_items.insert(
            id.into(),
            serde_json::from_value(json!({
                "id":id, "name":name, "item_class":"Ring", "drop_level":1, "width":1, "height":1,
                "tags":[], "implicits":[], "mod_domain":1
            }))
            .unwrap(),
        );
    }
    let input = crate::item_input::InputNameIndex::build(&game, &build, &["zh-TW".into()]);
    assert_eq!(input.resolve_base("金戒", false), None);
    assert_eq!(
        input.resolve_base("第一戒指", false).as_deref(),
        Some("First Ring")
    );
    let mut session = LocaleSession::new(game.clone(), Rc::new(build));
    let localizer = DisplayLocalizer::load(&game, vec![]).unwrap();
    let requests = [
        GameNameRequest::Passive {
            id: "p".into(),
            name: "Cold Damage".into(),
        },
        GameNameRequest::Passive {
            id: "q".into(),
            name: "Mana Regeneration".into(),
        },
    ];
    let names = localizer.localize_names_detailed(&mut session, &requests, "zh-CN");
    assert_eq!(names[0].text, "冰霜伤害");
    assert_eq!(names[1].text, "魔力回復");
    assert!(names[1].script_convert);
}

#[test]
fn display_localizer_runs_with_locale_session_templates() {
    let mut tw = valid_display_texts("test", "zh-TW", json!({"Conduit":"能量連結"}), json!({}));
    tw["origins"] = json!({"entries":{"Conduit":"agent"}});
    let game = memory_game(
        "test",
        &["zh-CN", "zh-TW"],
        &[
            ("i18n/zh-CN/_meta.json", json!({ "fallback": [] })),
            (
                "i18n/zh-CN/stat_lines.json",
                json!([{ "src": "生命上限 +{0}", "en": "+{0} to maximum Life" },
                    {"src":"能量连接", "en":"Conduit"}]),
            ),
            ("i18n/zh-TW/_meta.json", json!({ "fallback": [] })),
            ("i18n/zh-TW/display_texts.json", tw),
        ],
    );
    let build = Rc::new(BuildData::empty());
    let mut session = LocaleSession::new(game.clone(), build);
    let localizer = DisplayLocalizer::load(&game, vec![]).unwrap();
    let res = localizer.localize_lines_detailed(
        &mut session,
        &["+50 to maximum Life".to_string(), "Conduit".to_string()],
        "zh-TW",
    );
    assert_eq!(res[0].text, "生命上限 +50");
    assert!(res[0].script_convert);
    assert_eq!(res[1].text, "能量連結");
    assert_eq!(res[1].origin, Some(TextOrigin::Agent));
    assert!(!res[1].script_convert);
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
            third_exclusive_nodes: None,
            root: Some(1),
            grants: vec![],
        },
    )
    .unwrap();
    assert!(conn.disconnected);
}

#[test]
fn check_tree_connectivity_checks_third_weapon_set_independently() {
    let mut build = BuildData::empty();
    for n in [
        node(1, &[2, 3], None),
        node(2, &[5], None),
        node(3, &[4], None),
        node(4, &[], None),
        node(5, &[], None),
    ] {
        build.passive_nodes.insert(n.skill, n);
    }

    // Active Set 3 holds [1, 3, 4] where 3 and 4 are Set 3 exclusive and 2 is Set 1 exclusive.
    // All three weapon sets are independently connected from root 1.
    let valid = check_tree_connectivity(
        &build,
        &TreeConnectivityRequest {
            tree_version: None,
            allocated: vec![1, 3, 4],
            exclusive_nodes: Some([vec![2], vec![]]),
            third_exclusive_nodes: Some(vec![3, 4]),
            root: Some(1),
            grants: vec![],
        },
    )
    .unwrap();
    assert!(!valid.disconnected);

    // Active Set 3 holds [1, 3] (3 is Set 3 exclusive), while Set 1 holds [4] (only adjacent to 3).
    // Node 3 must not leak into shared nodes and falsely bridge Set 1's node 4.
    let leaked_bridge = check_tree_connectivity(
        &build,
        &TreeConnectivityRequest {
            tree_version: None,
            allocated: vec![1, 3],
            exclusive_nodes: Some([vec![4], vec![]]),
            third_exclusive_nodes: Some(vec![3]),
            root: Some(1),
            grants: vec![],
        },
    )
    .unwrap();
    assert!(leaked_bridge.disconnected);

    // Active Set 1 holds [1, 2], while inactive Set 3 holds disconnected node 4 (node 3 unallocated).
    let disconnected_third = check_tree_connectivity(
        &build,
        &TreeConnectivityRequest {
            tree_version: None,
            allocated: vec![1, 2],
            exclusive_nodes: Some([vec![2], vec![]]),
            third_exclusive_nodes: Some(vec![4]),
            root: Some(1),
            grants: vec![],
        },
    )
    .unwrap();
    assert!(disconnected_third.disconnected);

    // Legacy JSON callers omitting `third_exclusive_nodes` remain accepted.
    let legacy: TreeConnectivityRequest = serde_json::from_str(
        r#"{"allocated":[1,2],"exclusive_nodes":[[2],[]],"root":1,"grants":[]}"#,
    )
    .unwrap();
    assert!(legacy.third_exclusive_nodes.is_none());
    assert!(
        !check_tree_connectivity(&build, &legacy)
            .unwrap()
            .disconnected
    );
}

#[test]
fn locale_session_normalizes_and_imports_localized_affinity_lines() {
    let cn_dt = valid_display_texts(
        "test",
        "zh-CN",
        json!({
            "Pale Sovereign's Demand": "苍白王谕",
            "Grants Greater Molten Affinity": "获得 高阶熔火亲和",
            "Grants Greater Aegis Affinity": "获得 高阶护盾亲和",
            "Conduit": "能量连接"
        }),
        json!({
            "BaseItemTypes.Name": {
                "Metadata/Items/Jewels/JewelPrismatic": ["Diamond", "宝钻"]
            }
        }),
    );
    let tw_dt = valid_display_texts(
        "test",
        "zh-TW",
        json!({
            "Grants Greater Aegis Affinity": "獲得高階守護親和"
        }),
        json!({}),
    );
    let game = memory_game(
        "test",
        &["zh-CN", "zh-TW"],
        &[
            (
                "base/base_items.json",
                json!([{
                    "id": "Metadata/Items/Jewels/JewelPrismatic",
                    "name": "Diamond",
                    "item_class": "Jewel",
                    "drop_level": 1,
                    "width": 1,
                    "height": 1,
                    "tags": [],
                    "implicits": [],
                    "mod_domain": 21
                }]),
            ),
            ("i18n/zh-CN/_meta.json", json!({ "fallback": [] })),
            (
                "i18n/zh-CN/base_items.json",
                json!({ "Metadata/Items/Jewels/JewelPrismatic": "宝钻" }),
            ),
            (
                "i18n/zh-CN/stat_lines.json",
                json!([{ "src": "火焰伤害提高 {0}%", "en": "{0}% increased Fire Damage" }]),
            ),
            ("i18n/zh-CN/display_texts.json", cn_dt),
            ("i18n/zh-TW/_meta.json", json!({ "fallback": [] })),
            ("i18n/zh-TW/display_texts.json", tw_dt),
        ],
    );

    let mut build = BuildData::empty();
    build.base_item_names.insert(
        "Metadata/Items/Jewels/JewelPrismatic".into(),
        "Diamond".into(),
    );
    build.base_items.insert(
        "Metadata/Items/Jewels/JewelPrismatic".into(),
        serde_json::from_value(json!({
            "id": "Metadata/Items/Jewels/JewelPrismatic",
            "name": "Diamond",
            "item_class": "Jewel",
            "drop_level": 1,
            "width": 1,
            "height": 1,
            "tags": [],
            "implicits": [],
            "mod_domain": 21
        }))
        .unwrap(),
    );
    for (id, key, tag) in [
        ("Greater Molten Affinity", 1u32, "fire"),
        ("Greater Aegis Affinity", 11u32, "defences"),
    ] {
        build.affinities.insert(
            id.into(),
            pobr_data::catalog::AffinityEntryDef {
                id: id.into(),
                tier: "Greater".into(),
                key,
                tag: tag.into(),
                bonuses: vec![],
            },
        );
    }

    let mut session = LocaleSession::new(game.clone(), Rc::new(build));

    // Clipboard paste with official CN space, collapsed CN, TW wording, and non-affinity guard.
    let clipboard = "物品类别: 珠宝\n稀有度：传奇\n苍白王谕\n宝钻\n--------\n获得 高阶熔火亲和\n获得高阶护盾亲和\n獲得高階守護親和\n能量连接";
    let normalized = session.normalize_input(clipboard);
    assert_eq!(
        normalized.text,
        "Rarity: UNIQUE\n苍白王谕\nDiamond\n--------\nGrants Greater Molten Affinity\nGrants Greater Aegis Affinity\nGrants Greater Aegis Affinity\n能量连接"
    );

    // Direct WeGame / CN Trade2 single-line translation resolves Affinities without touching non-affinities.
    assert_eq!(
        session
            .translate_line("zh-CN", "获得 高阶熔火亲和")
            .as_deref(),
        Some("Grants Greater Molten Affinity")
    );
    assert_eq!(
        session
            .translate_line("zh-CN", "获得高阶熔火亲和")
            .as_deref(),
        Some("Grants Greater Molten Affinity")
    );
    assert_eq!(
        session.translate_line("zh-CN", "能量连接"),
        None,
        "non-affinity display_texts entries must not reverse-import"
    );

    // Trade2 JSON import converts CN explicitMods through `session.translate_line`.
    let session = std::cell::RefCell::new(session);
    let trade_item = json!({
        "frameType": 3,
        "name": "苍白王谕",
        "baseType": "宝钻",
        "typeLine": "宝钻",
        "explicitMods": ["获得 高阶熔火亲和", "火焰伤害提高 10%"]
    });
    let imported = crate::wegame::import_trade_items(
        &[trade_item],
        || Some(game.clone()),
        |line| session.borrow_mut().translate_line("zh-CN", line),
    )
    .unwrap();
    let crate::wegame::TradeItemImportResult::Ok { text, .. } = &imported[0] else {
        panic!("expected Ok import result: {:?}", imported[0]);
    };
    assert!(
        text.contains("Rarity: UNIQUE"),
        "expected UNIQUE rarity:\n{text}"
    );
    assert!(text.contains("Diamond"), "expected base Diamond:\n{text}");
    assert!(
        text.contains("Grants Greater Molten Affinity"),
        "expected canonical Affinity line:\n{text}"
    );
    assert!(
        text.contains("10% increased Fire Damage"),
        "expected translated stat line:\n{text}"
    );
}
