//! Synthetic WeGame Profile payloads. No account IDs, share tokens or player exports.
use pobr_gamedata::{data_version, repo_data_root};
use serde_json::{Value, json};

fn init() {
    let dir = repo_data_root().join(data_version());
    pobr_wasm::init_data_from_dir(dir.to_str().unwrap()).unwrap();
}

fn groups(build: &Value) -> Vec<Value> {
    build["socket_groups"].as_array().unwrap().iter().map(|g| {
        json!({"enabled":g["enabled"],"slot":g["slot"],"source":g["source"],"gems":g["gems"]})
    }).collect()
}

fn fixture() -> Value {
    json!({
        "format":"wegame", "version":1,
        "role":{"level":59,"class_name":"Deadeye"},
        "equipments":[
            {"baseType":"Linen Belt","name":"Test Belt","frameType":2,"inventoryId":"Belt",
             "implicitMods":[{"description":"+20 生命上限"}],
             "explicitMods":[{"description":"[Resistances|火焰抗性] +33%"}],
             "runeMods":["[ShamanOnlyMods|羁绊]： +20 生命上限"]},
            {"baseType":"Twig Focus","name":"Test Focus","frameType":2,"inventoryId":"Offhand",
             "properties":[{"type":18,"values":[["100",1]]}],
             "explicitMods":["[EnergyShield|能量护盾]提高 50%"]},
            {"baseType":"Lesser Life Flask","frameType":0,"inventoryId":"Flask","x":0},
            {"baseType":"Crude Bow","frameType":0,"inventoryId":"Weapon2"},
            {"baseType":"Combat Arm","frameType":0,"inventoryId":"IncursionArmRight",
             "implicitMods":["6% increased Attack Speed"]},
            {"baseType":"Evasive Leg","frameType":0,"inventoryId":"IncursionLegLeft",
             "implicitMods":["25% increased Evasion Rating"]}
        ],
        "talent_tree":{"hashes":[7960], "skill_overrides":{"7960":{"grantedDexterity":5}},
            "specialisations":{}, "quest_stats":["+20 生命上限", "+100 [Spirit|精魂]"]},
        "jewel_data":json!([{"socket_id":"jewel_slot1969","jewel":{
            "id":"Metadata/Items/Jewels/JewelDex", "name":"Emerald", "display_name":"Test Jewel", "rarity":2,
            "mod_descriptions":[{"values":["[Projectile|投射物]速度提高 4 (4-8)%"]}]
        }}]).to_string().replace('"',"\\\""),
        "skills":[{"baseType":"冰霜射击","support":false,
            "properties":[{"type":5,"values":[["12",0]]},{"type":6,"values":[["+20%",1]]}],
            "socketedItems":[{"baseType":"Unknown Test Support","support":true}]}]
    })
}

#[test]
fn wegame_preserves_calculation_inputs_and_roundtrips() {
    init();
    let decoded: Value =
        serde_json::from_str(&pobr_wasm::decode_build_file_json(&fixture().to_string()).unwrap())
            .unwrap();
    assert_eq!(
        decoded["character"],
        json!({"level":59,"class_name":"Ranger","ascendancy_name":"Deadeye"})
    );
    assert_eq!(decoded["tree"]["attribute_choices"]["7960"], "dex");
    assert_eq!(decoded["items"]["equipped"].as_array().unwrap().len(), 2);
    assert_eq!(decoded["items"]["flasks"][0]["slot"], "Flask 1");
    assert_eq!(decoded["items"]["flasks"][0]["active"], true);
    // The right arm and leg are the build's first.
    let limbs = decoded["items"]["limbs"].as_array().unwrap();
    assert_eq!(limbs.len(), 2);
    assert_eq!(limbs[0]["slot"], "arm1");
    assert!(
        limbs[0]["text"]
            .as_str()
            .unwrap()
            .contains("6% increased Attack Speed")
    );
    assert_eq!(limbs[1]["slot"], "leg2");
    assert_eq!(decoded["items"]["socket_jewels"][0]["socket_node"], 7960);
    let belt = decoded["items"]["equipped"][0]["text"].as_str().unwrap();
    assert!(belt.contains("+20 to maximum Life"));
    assert!(belt.contains("Bonded: +20 to maximum Life"), "{belt}");
    let gem = &decoded["socket_groups"][0]["gems"][0];
    assert_eq!(gem["skill_id"], "IceShotPlayer");
    assert_eq!(gem["level"], 12);
    assert_eq!(gem["quality"], 20);
    let notes = decoded["notes"].as_str().unwrap();
    assert!(notes.contains("Unknown Test Support"));
    assert!(!notes.contains("Equipment slot omitted: Weapon2"));
    assert!(!notes.contains("Equipment slot omitted: Incursion"));
    let import_warnings = decoded["import_warnings"].as_array().unwrap();
    assert!(import_warnings.iter().any(|w| {
        w["kind"] == "unknown_gem"
            && w["target"] == "Unknown Test Support"
            && w["message"] == "Unknown or ambiguous gem: Unknown Test Support"
    }));
    assert!(
        !import_warnings
            .iter()
            .any(|w| w["kind"] == "shaman_bond_omitted")
    );
    assert!(import_warnings.iter().any(|w| w["kind"] == "check_setup"));
    assert!(
        import_warnings
            .iter()
            .any(|w| w["kind"] == "weapon_set_bindings")
    );
    assert_eq!(
        decoded["weapon_swap"]["alternate_items"][0]["slot"],
        "weapon1"
    );
    assert_eq!(
        decoded["config_inputs"]["questAct 1Ogham ManorCandlemass"],
        false
    );
    assert_eq!(
        decoded["config_inputs"]["questWeGame"],
        "+20 to maximum Life\n+100 to Spirit"
    );
    let request = json!({
        "character":decoded["character"], "allocated_nodes":decoded["tree"]["allocated_nodes"],
        "items":decoded["items"]["equipped"], "flasks":decoded["items"]["flasks"],
        "limbs":decoded["items"]["limbs"],
        "jewels":decoded["items"]["socket_jewels"], "socket_groups":groups(&decoded),
        "config_inputs":decoded["config_inputs"], "weapon_swap":decoded["weapon_swap"]
    });
    let calculated: Value =
        serde_json::from_str(&pobr_wasm::calculate_build_json(&request.to_string()).unwrap())
            .unwrap();
    assert!(
        calculated["stats"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["id"] == "Life" && s["value"].as_f64().unwrap() > 0.0)
    );
    let code = pobr_wasm::encode_build_json(&request.to_string()).unwrap();
    let roundtrip: Value =
        serde_json::from_str(&pobr_wasm::decode_build_json(&code).unwrap()).unwrap();
    assert_eq!(roundtrip["socket_groups"][0]["gems"][0], *gem);
    assert_swap(&roundtrip["weapon_swap"], &decoded["weapon_swap"]);
    let limbs = |build: &Value| -> Vec<(String, String)> {
        build["items"]["limbs"]
            .as_array()
            .unwrap()
            .iter()
            .map(|limb| {
                let text = limb["text"].as_str().unwrap().trim();
                (limb["slot"].as_str().unwrap().into(), text.into())
            })
            .collect()
    };
    assert_eq!(limbs(&roundtrip), limbs(&decoded));
}

/// A level can carry a note after the number ("20(最高等级)" is level 20, shown at the gem's maximum), the gem
/// list means the ordinary gem when an item grants a version of it under the same name (Herald of Ice), and a
/// support is looked up among supports (the active skill Unleash has the same name).
#[test]
fn wegame_reads_gem_levels_and_names_as_the_game_lists_them() {
    init();
    let mut share = fixture();
    share["skills"] = json!([
        {"baseType":"冰霜射击","support":false,
         "properties":[{"type":5,"values":[["20(最高等级)",0]]},{"type":6,"values":[["+20%",1]]}],
         "socketedItems":[{"baseType":"释出","support":true}]},
        {"baseType":"寒冰之捷","support":false,"properties":[{"type":5,"values":[["18",0]]}]}
    ]);
    let decoded: Value =
        serde_json::from_str(&pobr_wasm::decode_build_file_json(&share.to_string()).unwrap())
            .unwrap();
    let notes = decoded["notes"].as_str().unwrap();
    let gems = |group: usize| {
        decoded["socket_groups"][group]["gems"]
            .as_array()
            .unwrap()
            .clone()
    };
    assert_eq!(gems(0)[0]["skill_id"], "IceShotPlayer");
    assert_eq!(gems(0)[0]["level"], 20);
    assert_eq!(gems(0)[0]["quality"], 20);
    assert_eq!(gems(0)[1]["skill_id"], "SupportUnleashPlayer");
    assert_eq!(gems(1)[0]["skill_id"], "HeraldOfIcePlayer");
    assert_eq!(gems(1)[0]["level"], 18);
    assert!(!notes.contains("Missing gem level"), "{notes}");
    assert!(!notes.contains("Unknown or ambiguous gem"), "{notes}");
}

#[test]
fn wegame_keeps_unresolved_gems_editable_without_promoting_a_linked_active() {
    init();
    let mut share = fixture();
    share["skills"] = json!([
        {"baseType":"待识别的宿主","support":false,"corrupted":true,
         "properties":[{"type":5,"values":[["17",0]]},{"type":6,"values":[["+18%",1]]}],
         "socketedItems":[{"baseType":"Fireball","support":false},{"baseType":"释出","support":true}]},
        {"typeLine":"冰霜射击","support":false,"properties":[{"type":5,"values":[["12",0]]}],
         "socketedItems":[{"baseType":"待识别的辅助","support":true},{"baseType":"释出","support":true}]}
    ]);
    let decoded: Value =
        serde_json::from_str(&pobr_wasm::decode_build_file_json(&share.to_string()).unwrap())
            .unwrap();
    let sockets = &decoded["socket_groups"];
    assert_eq!(sockets.as_array().unwrap().len(), 2);
    assert_eq!(sockets[0]["enabled"], false);
    assert!(sockets[0]["active_skill_id"].is_null());
    let host = &sockets[0]["gems"][0];
    assert_eq!(host["skill_id"], "");
    assert_eq!(host["name_spec"], "待识别的宿主");
    assert_eq!(host["level"], 17);
    assert_eq!(host["quality"], 18);
    assert_eq!(host["corrupted"], true);
    assert_eq!(sockets[0]["gems"][1]["skill_id"], "FireballPlayer");
    assert_eq!(sockets[0]["gems"][2]["skill_id"], "SupportUnleashPlayer");
    assert_eq!(sockets[1]["enabled"], true);
    assert_eq!(sockets[1]["active_skill_id"], "IceShotPlayer");
    assert_eq!(sockets[1]["gems"][1]["name_spec"], "待识别的辅助");
    assert_eq!(sockets[1]["gems"][1]["skill_id"], "");
    assert_eq!(sockets[1]["gems"][2]["skill_id"], "SupportUnleashPlayer");
    for label in ["待识别的宿主", "待识别的辅助"] {
        assert!(
            decoded["notes"]
                .as_str()
                .unwrap()
                .contains(&format!("Unknown or ambiguous gem: {label}"))
        );
    }
    let req = json!({"character":decoded["character"],"socket_groups":groups(&decoded)});
    let result: Value =
        serde_json::from_str(&pobr_wasm::calculate_build_json(&req.to_string()).unwrap()).unwrap();
    assert_eq!(result["main_skill"]["skill_id"], "IceShotPlayer");
}

#[test]
fn wegame_keeps_a_knights_nested_active_skill_and_its_supports() {
    init();
    let mut share = fixture();
    share["role"]["class_name"] = json!("Knight");
    share["skills"] = json!([
        {"baseType":"Summon Squire","support":false,"properties":[{"type":5,"values":[["12",0]]}],
         "socketedItems":[
             {"baseType":"Earthrend","support":false,"properties":[{"type":5,"values":[["11",0]]}]},
             {"baseType":"Upheaval","support":true},
             {"baseType":"Galvanising Blades II","support":true}
         ]},
        {"baseType":"Rending Dash","support":false,"properties":[{"type":5,"values":[["7",0]]}]}
    ]);
    let decoded: Value =
        serde_json::from_str(&pobr_wasm::decode_build_file_json(&share.to_string()).unwrap())
            .unwrap();
    assert_eq!(decoded["character"]["class_name"], "Duelist");
    assert_eq!(decoded["character"]["ascendancy_name"], "Knight");
    let groups = &decoded["socket_groups"];
    assert_eq!(groups[0]["active_skill_id"], "SquireCompanionPlayer");
    let gems = &groups[0]["gems"];
    assert_eq!(gems[1]["skill_id"], "EarthrendPlayer");
    assert_eq!(gems[1]["level"], 11);
    assert_eq!(gems[2]["skill_id"], "SupportUpheavalPlayer");
    assert_eq!(gems[3]["skill_id"], "SupportGalvanisingBladesPlayerTwo");
    assert_eq!(groups[1]["active_skill_id"], "RendingDashPlayer");
}

/// A share names the socket holding a jewel by its tree node id, or `PassiveJewel_<n>`: row n of the game's
/// jewel slot table. Row 4 is `jewel_slot1960` (node 60735) and row 12 `jewel_slot1970` (node 46882); a row no
/// socket of the tree answers to is reported and its jewel left out.
#[test]
fn wegame_places_a_jewel_by_its_slot_table_row() {
    init();
    let jewel = |name: &str| {
        json!({"id":"Metadata/Items/Jewels/JewelDex","name":"Emerald","display_name":name,"rarity":2,
               "mod_descriptions":[{"values":["[Projectile|投射物]速度提高 4 (4-8)%"]}]})
    };
    let mut share = fixture();
    share["jewel_data"] = json!(
        json!([{"socket_id":"PassiveJewel_4","jewel":jewel("Row Four")},
               {"socket_id":"PassiveJewel_12","jewel":jewel("Row Twelve")},
               {"socket_id":"PassiveJewel_1","jewel":jewel("Row One")},
               {"socket_id":"PassiveJewel_999","jewel":jewel("No Such Row")}])
        .to_string()
        .replace('"', "\\\"")
    );
    let decoded: Value =
        serde_json::from_str(&pobr_wasm::decode_build_file_json(&share.to_string()).unwrap())
            .unwrap();
    let placed: Vec<_> = decoded["items"]["socket_jewels"]
        .as_array()
        .unwrap()
        .iter()
        .map(|jewel| jewel["socket_node"].as_u64().unwrap())
        .collect();
    assert_eq!(placed, [60735, 46882, 36634]);
    let notes = decoded["notes"].as_str().unwrap();
    assert!(!notes.contains("PassiveJewel_1"), "{notes}");
    assert!(
        notes.contains("Unknown jewel socket: PassiveJewel_999"),
        "{notes}"
    );
    assert!(!notes.contains("PassiveJewel_4"), "{notes}");
}

/// A share's quest reward list carries a progress counter, "58 Broken Boss Faces". The line is recognised and
/// reported as not modelled, not as an unsupported modifier.
#[test]
fn wegame_quest_progress_counter_is_not_an_unsupported_modifier() {
    init();
    let mut share = fixture();
    share["talent_tree"]["quest_stats"] = json!(["+20 生命上限", "58 个[BrokenFace|毁面首领]"]);
    let decoded: Value =
        serde_json::from_str(&pobr_wasm::decode_build_file_json(&share.to_string()).unwrap())
            .unwrap();
    let quest = decoded["config_inputs"]["questWeGame"].as_str().unwrap();
    assert!(quest.contains("58 Broken Boss Faces"), "{quest}");
    let request = json!({
        "character": decoded["character"], "allocated_nodes": [], "items": [],
        "socket_groups": [], "config_inputs": decoded["config_inputs"],
    });
    let out: Value =
        serde_json::from_str(&pobr_wasm::calculate_build_json(&request.to_string()).unwrap())
            .unwrap();
    let unsupported = out["unsupported_modifiers"].to_string();
    assert!(!unsupported.contains("Broken Boss Faces"), "{unsupported}");
}

/// A corrupted gem arrives with the flag a corrupted item has; the build keeps
/// it, so modifiers to corrupted gems reach the gem. The level property is
/// already the gem's whole level.
#[test]
fn wegame_carries_a_gems_corrupted_state() {
    init();
    let mut share = fixture();
    share["skills"] = json!([
        {"baseType":"冰霜射击","support":false,"corrupted":true,
         "properties":[{"type":5,"values":[["21",1]]},{"type":6,"values":[["+20%",1]]}]},
        {"baseType":"冰霜射击","support":false,"corrupted":false,
         "properties":[{"type":5,"values":[["20",0]]}]},
        {"baseType":"冰霜射击","support":false,
         "properties":[{"type":5,"values":[["20",0]]}]}
    ]);
    let decoded: Value =
        serde_json::from_str(&pobr_wasm::decode_build_file_json(&share.to_string()).unwrap())
            .unwrap();
    let gem = |group: usize| &decoded["socket_groups"][group]["gems"][0];
    assert_eq!(gem(0)["skill_id"], "IceShotPlayer");
    assert_eq!(gem(0)["corrupted"], true);
    assert_eq!(gem(0)["level"], 21);
    // The field is written only for a corrupted gem.
    for group in [1, 2] {
        assert_eq!(gem(group)["skill_id"], "IceShotPlayer");
        assert!(gem(group).get("corrupted").is_none(), "{}", gem(group));
    }

    // The state reaches the build code the share is exported as.
    let request = json!({
        "character":decoded["character"], "allocated_nodes":decoded["tree"]["allocated_nodes"],
        "items":decoded["items"]["equipped"], "socket_groups":groups(&decoded),
    });
    let code = pobr_wasm::encode_build_json(&request.to_string()).unwrap();
    let roundtrip: Value =
        serde_json::from_str(&pobr_wasm::decode_build_json(&code).unwrap()).unwrap();
    assert_eq!(roundtrip["socket_groups"][0]["gems"][0]["corrupted"], true);
    assert!(
        roundtrip["socket_groups"][1]["gems"][0]
            .get("corrupted")
            .is_none()
    );
}

#[test]
fn wegame_rejects_incomplete_or_unknown_payloads() {
    for input in [
        json!({"format":"wegame"}),
        json!({"format":"other"}),
        json!({"result":{"error_code":1},"format":"wegame"}),
    ] {
        assert!(pobr_wasm::decode_build_file_json(&input.to_string()).is_err());
    }
    init();
    let mut input = fixture();
    input["jewel_data"] = json!("not json");
    assert!(pobr_wasm::decode_build_file_json(&input.to_string()).is_err());
}

fn live_bundle() -> (std::path::PathBuf, Value, Value) {
    init();
    let path = std::path::PathBuf::from(std::env::var("POBR_WEGAME_FILE").unwrap());
    let input = std::fs::read_to_string(&path).unwrap();
    let build: Value =
        serde_json::from_str(&pobr_wasm::decode_build_file_json(&input).unwrap()).unwrap();
    let main = build["socket_groups"]
        .as_array()
        .unwrap()
        .iter()
        .position(|g| g["gems"][0]["skill_id"] == "IceShotPlayer")
        .unwrap_or(0);
    let request = json!({"character":build["character"], "allocated_nodes":build["tree"]["allocated_nodes"],
        "attribute_choices":build["tree"]["attribute_choices"], "items":build["items"]["equipped"],
        "jewels":build["items"]["socket_jewels"], "flasks":build["items"]["flasks"],
        "socket_groups":groups(&build), "main_socket_group":main, "config_inputs":build["config_inputs"]});
    (path, build, request)
}

#[test]
#[ignore = "Local live-share smoke; set POBR_WEGAME_FILE to a fetched private bundle"]
fn wegame_live_bundle_calculates() {
    let (parent, build, request) = live_bundle();
    let output = pobr_wasm::calculate_build_json(&request.to_string()).unwrap();
    std::fs::write(parent.with_file_name("decoded.json"), build.to_string()).unwrap();
    std::fs::write(parent.with_file_name("calculated.json"), output).unwrap();
    assert!(
        !build["notes"]
            .as_str()
            .unwrap()
            .contains("Unknown or ambiguous gem")
    );
    let code = pobr_wasm::encode_build_json(&request.to_string()).unwrap();
    let decoded: Value =
        serde_json::from_str(&pobr_wasm::decode_build_json(&code).unwrap()).unwrap();
    assert_eq!(groups(&decoded), groups(&build));
}

#[test]
#[ignore = "Local quiver comparison; set POBR_WEGAME_FILE to an Ice Shot share with a quiver"]
fn wegame_live_quiver_upgrades() {
    let (parent, build, request) = live_bundle();
    let quiver = build["items"]["equipped"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["slot"] == "weapon2")
        .unwrap()["text"]
        .as_str()
        .unwrap();
    let variants = json!({"request":request,"stats":["TotalDPS","Life"],"variants":[
        {"label":"Current quiver","set_items":[{"slot":"weapon2","text":quiver}]},
        {"label":"Synthetic damage upgrade","set_items":[{"slot":"weapon2","text":format!("{quiver}\nAdds 20 to 40 Physical Damage to Attacks")}]}
    ]});
    let result: Value =
        serde_json::from_str(&pobr_wasm::optimize_variants_json(&variants.to_string()).unwrap())
            .unwrap();
    let base = result["baseline"]["TotalDPS"].as_f64().unwrap();
    assert!(base > 0.0);
    assert_eq!(
        result["variants"][0]["stats"]["TotalDPS"].as_f64().unwrap(),
        base
    );
    assert!(result["variants"][1]["stats"]["TotalDPS"].as_f64().unwrap() > base);
    std::fs::write(
        parent.with_file_name("quiver-comparison.json"),
        result.to_string(),
    )
    .unwrap();
}

#[test]
fn trade_item_objects_preserve_rolls_and_isolate_bad_entries() {
    init();
    let input = json!([
        {"name": "Synthetic Ward", "baseType": "Linen Belt", "frameType": 2, "ilvl": 82,
         "implicitMods": [{"description": "+20 to maximum Life"}],
         "explicitMods": [{"description": "+100 to maximum [Life|Life]"}, {"description": "+30% to Fire Resistance"}],
         "properties": [{"type": 6, "values": [["+20%", 1]]}], "corrupted": true},
        {"frameType": 2}
    ]);
    let result: Value =
        serde_json::from_str(&pobr_wasm::import_trade_items_json(&input.to_string()).unwrap())
            .unwrap();
    let text = result[0]["text"].as_str().unwrap();
    for expected in [
        "Linen Belt",
        "Item Level: 82",
        "Implicits: 1",
        "+100 to maximum Life",
        "+30% to Fire Resistance",
        "Quality: 20",
        "Corrupted",
    ] {
        assert!(text.contains(expected), "missing {expected}: {text}");
    }
    assert!(result[1]["error"].is_string());
}

#[test]
fn trade_import_preserves_catalyst_quality_and_the_displayed_roll() {
    init();
    // The English name and type/value tuple are from poe.ninja's public itemData.
    // The zh-CN name is in the pinned locale's display_texts.json.
    let input: Vec<_> = [
        "Quality (Cold Modifiers)",
        "品质（冰霜词缀）",
        "Unrecognized Quality",
        "品质",
        "Quality",
        "",
    ]
    .into_iter()
    .map(|name| {
        json!({
            "baseType":"Sapphire Ring", "name":"Synthetic Ring", "frameType":2,
            "properties":[{"name":name,"type":6,"values":[["+20%",1]]}],
            "explicitMods":["+24% to Cold Resistance"]
        })
    })
    .collect();
    let imported: Value = serde_json::from_str(
        &pobr_wasm::import_trade_items_json(&json!(input).to_string()).unwrap(),
    )
    .unwrap();
    for (entry, expected) in imported.as_array().unwrap().iter().zip([
        "Quality (Cold Modifiers): +20%",
        "Quality (Cold Modifiers): +20%",
        "Note: Unrecognized Quality: +20%",
        "Quality: 20",
        "Quality: 20",
        "Quality: 20",
    ]) {
        let text = entry["text"].as_str().unwrap();
        assert!(text.lines().any(|line| line == expected), "{text}");
        assert_eq!(text.lines().last(), Some("+24% to Cold Resistance"));
        let draft = pobr_item::ItemDraft::parse(text).unwrap();
        assert_eq!(
            draft.catalyst.quality,
            expected.starts_with("Quality (").then_some(20)
        );
        assert_eq!(draft.lines.len(), 1);
        assert_eq!(draft.lines[0].text, "+24% to Cold Resistance");
        if !expected.starts_with("Quality:") {
            assert!(!text.lines().any(|line| line.starts_with("Quality:")));
        }
    }
}

#[test]
fn structured_import_keeps_affix_sources_and_pairs_duplicate_descriptions() {
    init();
    let item = json!({
        "baseType":"Linen Belt", "name":"Synthetic Belt", "frameType":2, "inventoryId":"Belt",
        "implicitMods":[{"description":"+10 to maximum Mana"}],
        "enchantMods":["+15 to Dexterity"],
        "explicitMods":[
            "+23 to Strength",
            {"description":"+10 to maximum Mana\n+12 to maximum Life","flags":{"fractured":true,"mutated":true}},
            {"description":"+15 to maximum Life","flags":{"desecrated":true}},
            {"description":"+30% to Fire Resistance","flags":{"crafted":false}},
            "+8 to Dexterity",
            "+8 to Dexterity",
            {"description":"+5 to maximum Life","flags":{"crafted":true}}
        ],
        "craftedMods":["+5 to maximum Life", "+17 to Intelligence"],
        "fracturedMods":["+10 to maximum Mana\r\n+12 to maximum Life", "+8 to Dexterity"],
        "desecratedMods":["+15 to maximum Life", {"description":"+10 to maximum Mana\n+40 to maximum Life", "flags":{"mutated":true}}],
        "mutatedMods":["+10 to maximum Mana\n+12 to maximum Life", "+10 to maximum Mana\n+40 to maximum Life", "+16 to maximum Mana"]
    });
    let imported: Value = serde_json::from_str(
        &pobr_wasm::import_trade_items_json(&json!([item.clone()]).to_string()).unwrap(),
    )
    .unwrap();
    let text = imported[0]["text"].as_str().unwrap();
    assert_eq!(
        text.lines().skip(4).collect::<Vec<_>>(),
        [
            "--------",
            "Implicits: 1",
            "+10 to maximum Mana",
            "--------",
            "{enchant}+15 to Dexterity",
            "+23 to Strength",
            "{fractured}{mutated}+10 to maximum Mana",
            "{fractured}{mutated}+12 to maximum Life",
            "{desecrated}+15 to maximum Life",
            "+30% to Fire Resistance",
            "{fractured}+8 to Dexterity",
            "+8 to Dexterity",
            "{crafted}+5 to maximum Life",
            "{crafted}+17 to Intelligence",
            "{desecrated}{mutated}+10 to maximum Mana",
            "{desecrated}{mutated}+40 to maximum Life",
            "{mutated}+16 to maximum Mana",
        ]
    );
    let parsed = pobr_rules::ingest::item_text::parse_pob_xml_item(text).unwrap();
    let applied: Vec<_> = parsed
        .modifier_texts
        .iter()
        .chain(&parsed.enchant_texts)
        .map(String::as_str)
        .collect();
    assert_eq!(
        applied
            .iter()
            .filter(|line| **line == "+8 to Dexterity")
            .count(),
        2
    );
    for line in [
        "+5 to maximum Life",
        "+12 to maximum Life",
        "+15 to maximum Life",
        "+40 to maximum Life",
    ] {
        assert_eq!(
            applied.iter().filter(|seen| **seen == line).count(),
            1,
            "{line}"
        );
    }

    let mut share = fixture();
    share["equipments"] = json!([item]);
    let build: Value =
        serde_json::from_str(&pobr_wasm::decode_build_file_json(&share.to_string()).unwrap())
            .unwrap();
    assert_eq!(build["items"]["equipped"][0]["text"], text);
}

#[test]
fn structured_import_uses_flags_to_disambiguate_same_text_affixes() {
    init();
    let item = json!({
        "baseType":"Linen Belt", "name":"Synthetic Belt", "frameType":2, "inventoryId":"Belt",
        "explicitMods":[
            {"description":"+10 to Strength","flags":{"fractured":false}},
            {"description":"+11 to Dexterity","flags":{"fractured":true}},
            {"description":"+12 to Intelligence","flags":{"crafted":false}}
        ],
        "fracturedMods":["+10 to Strength", "+12 to Intelligence"],
        "mutatedMods":[{"description":"+11 to Dexterity","flags":{"fractured":true}}]
    });
    let imported: Value = serde_json::from_str(
        &pobr_wasm::import_trade_items_json(&json!([item.clone()]).to_string()).unwrap(),
    )
    .unwrap();
    let text = imported[0]["text"].as_str().unwrap();
    assert_eq!(
        text.lines()
            .skip_while(|line| *line != "Implicits: 0")
            .skip(1)
            .collect::<Vec<_>>(),
        [
            "--------",
            "+10 to Strength",
            "{fractured}{mutated}+11 to Dexterity",
            "{fractured}+12 to Intelligence",
            "{fractured}+10 to Strength",
        ]
    );
    let parsed = pobr_rules::ingest::item_text::parse_pob_xml_item(text).unwrap();
    assert_eq!(
        parsed.modifier_texts,
        [
            "+10 to Strength",
            "+11 to Dexterity",
            "+12 to Intelligence",
            "+10 to Strength"
        ]
    );
    let mut share = fixture();
    share["equipments"] = json!([item]);
    let build: Value =
        serde_json::from_str(&pobr_wasm::decode_build_file_json(&share.to_string()).unwrap())
            .unwrap();
    assert_eq!(build["items"]["equipped"][0]["text"], text);
}

#[test]
fn magic_flasks_and_charms_use_one_canonical_name_and_preserve_real_effects() {
    init();
    let bases = [
        ("终极生命药剂", "Ultimate Life Flask"),
        ("终极魔力药剂", "Ultimate Mana Flask"),
        ("磐石咒符", "Stone Charm"),
        ("真银咒符", "Silver Charm"),
        ("融冰咒符", "Thawing Charm"),
    ];
    let mut input = fixture();
    input["equipments"] = json!(bases.iter().enumerate().map(|(index, (cn, _))| json!({
        "baseType":cn, "typeLine":format!("合成前缀 {cn} 合成后缀"), "name":"", "frameType":1,
        "inventoryId":"Flask", "x":index, "ilvl":80,
        "requirements":[{"name":"等级", "type":62, "values":[["30",0]]}],
        "implicitMods": if index >= 2 { vec![json!({"description":"当你被[Stun|晕眩]时使用"})] } else { vec![] },
        "explicitMods":[{"description":"持续时间提高 15%"},{"description":"同时获得 75 [Guard|防卫]"}]
    })).collect::<Vec<_>>());
    input["skills"] = json!([]);
    let build: Value =
        serde_json::from_str(&pobr_wasm::decode_build_file_json(&input.to_string()).unwrap())
            .unwrap();
    let flasks = build["items"]["flasks"].as_array().unwrap();
    assert_eq!(flasks.len(), 5);
    for (index, (entry, (_, base))) in flasks.iter().zip(bases).enumerate() {
        let expected_slot = if index < 2 {
            format!("Flask {}", index + 1)
        } else {
            format!("Charm {}", index - 1)
        };
        assert_eq!(entry["slot"], expected_slot);
        let text = entry["text"].as_str().unwrap();
        assert!(
            text.starts_with(&format!("Rarity: MAGIC\n{base}\n--------\n")),
            "{text}"
        );
        assert!(!text.contains("Imported Item"));
        assert!(text.contains("Note: 合成前缀"));
        let parsed = pobr_rules::ingest::item_text::parse_pob_xml_item(text).unwrap();
        assert_eq!(parsed.base.to_string(), base);
        assert_eq!(
            parsed.modifier_texts,
            ["15% increased Duration", "Also grants 75 Guard"]
        );
        assert_eq!(parsed.implicit_texts.len(), usize::from(index >= 2));
        let classified: Value =
            serde_json::from_str(&pobr_wasm::classify_item_lines_json(text).unwrap()).unwrap();
        let lines = classified.as_array().unwrap();
        assert_eq!(lines[0]["text"], base);
        assert_eq!(lines[0]["kind"], "name");
        assert_eq!(
            lines
                .iter()
                .filter(|line| line["kind"] == "explicit")
                .count(),
            2
        );
        assert!(
            lines
                .iter()
                .filter(|line| line["text"].as_str().unwrap().starts_with("Note:"))
                .all(|line| line["kind"] == "struct")
        );
    }
    let code = pobr_wasm::encode_build_json(
        &json!({
            "character":build["character"], "flasks":flasks
        })
        .to_string(),
    )
    .unwrap();
    let roundtrip: Value =
        serde_json::from_str(&pobr_wasm::decode_build_json(&code).unwrap()).unwrap();
    let after = roundtrip["items"]["flasks"].as_array().unwrap();
    assert_eq!(after.len(), 5);
    for entry in flasks {
        let retained = after
            .iter()
            .find(|item| item["slot"] == entry["slot"])
            .unwrap();
        assert_eq!(
            retained["text"].as_str().unwrap().trim(),
            entry["text"].as_str().unwrap()
        );
    }
}

#[test]
fn utility_tooltip_properties_and_requirements_are_retained_as_metadata() {
    init();
    let input = json!([{
        "baseType":"Ultimate Mana Flask", "typeLine":"Synthetic Ultimate Mana Flask of Testing",
        "name":"", "frameType":1, "ilvl":85,
        "properties":[
            {"name":"[Flask|药剂]", "type":109, "values":[]},
            {"name":"{1} 秒内回复 {0} 魔力", "displayMode":3, "values":[["500",1],["4",0]]},
            {"name":"每次使用会从 {1} 充能次数中消耗 {0} 次", "displayMode":3, "values":[["12",1],["70",0]]},
            {"name":"Quality", "type":6, "values":[["+20%",1]]}
        ],
        "requirements":[
            {"name":"等级", "type":62, "values":[["60",0]]},
            {"name":"[Strength|力量]", "values":[["20",0]]},
            {"name":"[Dexterity|敏捷]", "values":[["30",0]]},
            {"name":"[Intelligence|智慧]", "values":[["40",0]]},
            {"name":"Class:", "values":[["Synthetic Class",0]]},
            {"name":"Level", "values":[["Unknown requirement",0]]}
        ],
        "explicitMods":[{"description":"回复量提高 50%"}]
    }]);
    let imported: Value =
        serde_json::from_str(&pobr_wasm::import_trade_items_json(&input.to_string()).unwrap())
            .unwrap();
    let text = imported[0]["text"].as_str().unwrap();
    for expected in [
        "Note: Synthetic Ultimate Mana Flask of Testing",
        "LevelReq: 60",
        "Str: 20",
        "Dex: 30",
        "Int: 40",
        "Note: 4 秒内回复 500 魔力",
        "Note: 每次使用会从 70 充能次数中消耗 12 次",
        "Note: Requirement - Class:",
        "Note: Requirement - Level: Unknown requirement",
    ] {
        assert!(text.contains(expected), "missing {expected}: {text}");
    }
    assert_eq!(text.matches("Quality:").count(), 1);
    let parsed = pobr_rules::ingest::item_text::parse_pob_xml_item(text).unwrap();
    assert_eq!(parsed.base.to_string(), "Ultimate Mana Flask");
    assert_eq!(parsed.quality, 20);
    assert_eq!(parsed.modifier_texts, ["50% increased Amount Recovered"]);
    let classified: Value =
        serde_json::from_str(&pobr_wasm::classify_item_lines_json(text).unwrap()).unwrap();
    assert_eq!(
        classified
            .as_array()
            .unwrap()
            .iter()
            .filter(|line| line["kind"] == "explicit")
            .count(),
        1
    );
}

#[test]
fn magic_weapons_keep_exact_base_lookup_without_losing_named_rare_headers() {
    init();
    let input = json!([
        {"baseType":"Crude Bow", "typeLine":"Synthetic Crude Bow of Testing", "name":"", "frameType":1, "explicitMods":["Adds 5 to 10 Physical Damage"]},
        {"baseType":"Crude Bow", "name":"Synthetic Rare Bow", "frameType":2},
        {"baseType":"Crude Bow", "name":"", "frameType":2}
    ]);
    let imported: Value =
        serde_json::from_str(&pobr_wasm::import_trade_items_json(&input.to_string()).unwrap())
            .unwrap();
    let magic = imported[0]["text"].as_str().unwrap();
    let parsed = pobr_rules::ingest::item_text::parse_pob_xml_item(magic).unwrap();
    assert_eq!(parsed.base.to_string(), "Crude Bow");
    assert_eq!(parsed.modifier_texts, ["Adds 5 to 10 Physical Damage"]);
    assert!(
        imported[1]["text"]
            .as_str()
            .unwrap()
            .starts_with("Rarity: RARE\nSynthetic Rare Bow\nCrude Bow\n")
    );
    assert!(
        imported[2]["text"]
            .as_str()
            .unwrap()
            .starts_with("Rarity: RARE\nCrude Bow\nCrude Bow\n")
    );
}

#[test]
fn importer_emits_only_occupied_runes_and_keeps_their_modifiers_once() {
    init();
    let input = json!([{
        "baseType":"Grand Regalia", "name":"Synthetic Socket Test", "frameType":2,
        "sockets":[{"type":"rune"},{"type":"rune"},{"type":"rune"}],
        "socketedItems":[{"socket":1,"baseType":"Perfect Body Rune"}],
        "runeMods":["+40 to maximum Life"],
        "explicitMods":["+14 to Spirit per Socket filled"]
    }]);
    let imported: Value =
        serde_json::from_str(&pobr_wasm::import_trade_items_json(&input.to_string()).unwrap())
            .unwrap();
    let text = imported[0]["text"].as_str().unwrap();
    assert!(text.contains("Sockets: S S S"));
    assert_eq!(text.matches("Rune:").count(), 1);
    assert!(text.contains("Rune: Perfect Body Rune"));
    assert!(!text.contains("Rune: None"));
    let parsed = pobr_rules::ingest::item_text::parse_pob_xml_item(text).unwrap();
    assert_eq!(parsed.socketed.len(), 1);
    assert_eq!(
        parsed
            .modifier_texts
            .iter()
            .chain(&parsed.implicit_texts)
            .chain(&parsed.enchant_texts)
            .filter(|line| *line == "+40 to maximum Life")
            .count(),
        1
    );
    let classified: Value =
        serde_json::from_str(&pobr_wasm::classify_item_lines_json(text).unwrap()).unwrap();
    assert!(
        classified
            .as_array()
            .unwrap()
            .iter()
            .any(|line| { line["text"] == "+40 to maximum Life" && line["kind"] == "rune" })
    );
}

#[test]
fn weapon_sets_roundtrip_both_pairs_passives_and_skill_bindings() {
    init();
    let request = json!({
        "character": {"level":80,"class_name":"Witch"},
        "allocated_nodes": [100, 222],
        "items": [{"slot":"weapon1","text":"Rarity: NORMAL\nAshen Staff"}, {"slot":"ring1","text":"Rarity: NORMAL\nSapphire Ring"}],
        "weapon_swap": {"active":2, "alternate_items":[
            {"slot":"weapon1","text":"Rarity: NORMAL\nCrude Bow"},
            {"slot":"weapon2","text":"Rarity: NORMAL\nPrimed Quiver"}
        ], "exclusive_nodes":[[111],[222]]},
        "socket_groups":[
            {"weapon_set":1,"enabled":true,"gems":[{"skill_id":"IceShotPlayer","level":12}]},
            {"weapon_set":2,"enabled":true,"gems":[{"skill_id":"FireballPlayer","level":12}]}
        ], "main_socket_group":1
    });
    let code = pobr_wasm::encode_build_json(&request.to_string()).unwrap();
    let decoded: Value =
        serde_json::from_str(&pobr_wasm::decode_build_json(&code).unwrap()).unwrap();
    assert_swap(&decoded["weapon_swap"], &request["weapon_swap"]);
    assert_eq!(decoded["tree"]["allocated_nodes"], json!([100, 222]));
    assert_eq!(decoded["socket_groups"][0]["weapon_set"], 1);
    assert_eq!(decoded["socket_groups"][1]["weapon_set"], 2);
    let equipped = decoded["items"]["equipped"].as_array().unwrap();
    assert_eq!(equipped.len(), 2);
    assert!(!equipped.iter().any(|item| item["slot"] == "weapon2"));
    assert!(
        equipped
            .iter()
            .any(|item| item["text"].as_str().unwrap().contains("Ashen Staff"))
    );
}

#[test]
fn ring_added_damage_respects_attack_and_spell_skill_contexts() {
    init();
    for (skill, applicable, irrelevant) in [
        (
            "FireballPlayer",
            "Adds 20 to 40 Fire Damage to Spells",
            "Adds 20 to 40 Fire Damage to Attacks",
        ),
        (
            "IceShotPlayer",
            "Adds 20 to 40 Fire Damage to Attacks",
            "Adds 20 to 40 Fire Damage to Spells",
        ),
    ] {
        let request = json!({
            "character":{"level":71,"class_name":"Ranger"},
            "items":[{"slot":"weapon1","text":"Rarity: NORMAL\nCrude Bow"}],
            "socket_groups":[{"enabled":true,"gems":[{"skill_id":skill,"level":12}]}],
            "main_socket_group":0
        });
        let input = json!({"request":request, "stats":["TotalDPS"], "variants":[
            {"set_items":[{"slot":"ring1","text":format!("Rarity: RARE\nSynthetic Ring\nSapphire Ring\n{applicable}")}]},
            {"set_items":[{"slot":"ring1","text":format!("Rarity: RARE\nSynthetic Ring\nSapphire Ring\n{irrelevant}")}]}
        ]});
        let result: Value =
            serde_json::from_str(&pobr_wasm::optimize_variants_json(&input.to_string()).unwrap())
                .unwrap();
        let base = result["baseline"]["TotalDPS"].as_f64().unwrap();
        assert!(base > 0.0, "{skill}");
        assert!(
            result["variants"][0]["stats"]["TotalDPS"].as_f64().unwrap() > base,
            "{skill}: relevant damage"
        );
        assert_eq!(
            result["variants"][1]["stats"]["TotalDPS"].as_f64().unwrap(),
            base,
            "{skill}: irrelevant damage"
        );
    }
}

fn assert_swap(actual: &Value, expected: &Value) {
    let normalize = |value: &Value| {
        let mut value = value.clone();
        for item in value["alternate_items"].as_array_mut().unwrap() {
            item["text"] = json!(item["text"].as_str().unwrap().trim());
        }
        value
    };
    assert_eq!(normalize(actual), normalize(expected));
}

#[test]
fn arrow_chance_changes_expected_projectiles_only_for_arrow_skill_sets() {
    init();
    for (skill, set_index, delta) in [
        ("IceShotPlayer", 1, 0.4),
        ("IceShotPlayer", 2, 0.0),
        ("FireballPlayer", 1, 0.0),
    ] {
        let code = pobr_build::encode_pob_code(&format!(
            r#"<PathOfBuilding2><Build level="71" className="Ranger"/><Skills activeSkillSet="1"><SkillSet id="1"><Skill enabled="true"><Gem skillId="{skill}" gemId="SyntheticGem" level="12" statSetIndex="{set_index}" enabled="true"/></Skill></SkillSet></Skills></PathOfBuilding2>"#
        )).unwrap();
        let input = json!({
            "request": {
                "pob_code":code,
                "character":{"level":71,"class_name":"Ranger"},
                "items":[{"slot":"weapon1","text":"Rarity: NORMAL\nCrude Bow"}],
                "main_socket_group":0
            },
            "stats":["TotalDPS","ProjectileCount"],
            "variants":[{"set_items":[{"slot":"weapon2","text":"Rarity: RARE\nSynthetic Quiver\nPrimed Quiver\n+40% Surpassing chance to fire an additional Arrow"}]}]
        });
        let result: Value =
            serde_json::from_str(&pobr_wasm::optimize_variants_json(&input.to_string()).unwrap())
                .unwrap();
        let base = &result["baseline"];
        let variant = &result["variants"][0];
        assert!(variant["error"].is_null(), "{variant}");
        assert!(
            base["ProjectileCount"].as_f64().unwrap() >= 1.0,
            "{skill}: {base}"
        );
        assert!(
            (variant["stats"]["ProjectileCount"].as_f64().unwrap()
                - base["ProjectileCount"].as_f64().unwrap()
                - delta)
                .abs()
                < 1e-9,
            "{skill}/{set_index}: {result}"
        );
        assert_eq!(
            variant["stats"]["TotalDPS"], base["TotalDPS"],
            "Extra projectiles do not imply same-target shotgun damage"
        );
    }
}

#[test]
fn wegame_skips_malformed_items_and_preserves_remaining_gear_and_diagnostics() {
    init();
    let mut share = fixture();
    share["equipments"] = json!([
        {"baseType":"Linen Belt","name":"Good Belt","frameType":2,"inventoryId":"Belt",
         "implicitMods":[{"description":"+20 生命上限"}]},
        {"frameType":2,"inventoryId":"Helm"},
        {"baseType":"   ","typeLine":"\t","frameType":0,"inventoryId":"Gloves"},
        {"baseType":"--------","frameType":0,"inventoryId":"Boots",
         "runeMods":["[ShamanOnlyMods|羁绊]： +20 生命上限"]},
        {"baseType":"Twig Focus","name":"Good Focus","frameType":2,"inventoryId":"Offhand",
         "properties":[{"type":18,"values":[["100",1]]}]},
        {"frameType":2,"inventoryId":"Weapon2"},
        {"baseType":"Primed Quiver","frameType":0,"inventoryId":"Offhand2"},
        {"frameType":2,"inventoryId":"Weapon3"},
        {"baseType":"Lesser Life Flask","frameType":0,"inventoryId":"Flask","x":0},
        {"frameType":1,"inventoryId":"Flask","x":1}
    ]);
    share["jewel_data"] = json!(
        json!([
            {"socket_id":"jewel_slot1969","jewel":{"rarity":2}},
            {"socket_id":"PassiveJewel_4","jewel":{
                "id":"Metadata/Items/Jewels/JewelDex", "name":"Emerald", "display_name":"Good Jewel", "rarity":2,
                "mod_descriptions":[{"values":["[Projectile|投射物]速度提高 4 (4-8)%"]}]
            }}
        ])
        .to_string()
        .replace('"', "\\\"")
    );
    let decoded: Value =
        serde_json::from_str(&pobr_wasm::decode_build_file_json(&share.to_string()).unwrap())
            .unwrap();
    let equipped = decoded["items"]["equipped"].as_array().unwrap();
    assert_eq!(equipped.len(), 2);
    assert_eq!(equipped[0]["slot"], "belt");
    assert_eq!(equipped[1]["slot"], "weapon2");
    assert_eq!(
        decoded["weapon_swap"]["alternate_items"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        decoded["weapon_swap"]["alternate_items"][0]["slot"],
        "weapon2"
    );
    assert_eq!(decoded["items"]["flasks"].as_array().unwrap().len(), 1);
    assert_eq!(decoded["items"]["flasks"][0]["slot"], "Flask 1");
    assert_eq!(
        decoded["items"]["socket_jewels"].as_array().unwrap().len(),
        1
    );
    assert_eq!(decoded["items"]["socket_jewels"][0]["socket_node"], 60735);

    let warnings = decoded["import_warnings"].as_array().unwrap();
    let skipped_targets: Vec<&str> = warnings
        .iter()
        .filter(|w| w["kind"] == "skipped_item")
        .map(|w| w["target"].as_str().unwrap())
        .collect();
    for expected in [
        "Boots",
        "Flask 2",
        "Gloves",
        "Helmet",
        "Weapon 1 Set 3",
        "Weapon 1 Swap",
        "jewel_slot1969",
    ] {
        assert!(
            skipped_targets.contains(&expected),
            "missing skipped_item target {expected}: {warnings:?}"
        );
    }
    assert!(
        !warnings.iter().any(|w| w["kind"] == "shaman_bond_omitted"),
        "skipped boots must not leak shaman rune warning: {warnings:?}"
    );
    let notes = decoded["notes"].as_str().unwrap();
    for warning in warnings {
        let line = format!("[import] {}", warning["message"].as_str().unwrap());
        assert!(notes.contains(&line), "notes missing {line}: {notes}");
    }

    let request = json!({
        "character":decoded["character"],
        "allocated_nodes":decoded["tree"]["allocated_nodes"],
        "items":decoded["items"]["equipped"],
        "flasks":decoded["items"]["flasks"],
        "jewels":decoded["items"]["socket_jewels"],
        "socket_groups":groups(&decoded),
        "config_inputs":decoded["config_inputs"],
        "weapon_swap":decoded["weapon_swap"]
    });
    let calculated: Value =
        serde_json::from_str(&pobr_wasm::calculate_build_json(&request.to_string()).unwrap())
            .unwrap();
    assert_eq!(calculated["item_errors"], json!([]));
    assert!(
        calculated["stats"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["id"] == "Life" && s["value"].as_f64().unwrap() > 0.0)
    );
}

#[test]
fn wegame_imports_third_weapon_set_passives_and_weapons_and_roundtrips() {
    init();
    let mut share = fixture();
    share["equipments"].as_array_mut().unwrap().extend([
        json!({"baseType":"Crude Bow","frameType":0,"inventoryId":"Weapon"}),
        json!({"baseType":"Ashen Staff","frameType":0,"inventoryId":"Weapon3"}),
        json!({"baseType":"Primed Quiver","frameType":0,"inventoryId":"Offhand3"}),
    ]);
    share["talent_tree"]["specialisations"] = json!({
        "set1": [60735],
        "set2": [46882],
        "set3": [36634, 999998],
        "set4": [999999]
    });
    let decoded: Value =
        serde_json::from_str(&pobr_wasm::decode_build_file_json(&share.to_string()).unwrap())
            .unwrap();
    let swap = &decoded["weapon_swap"];
    assert_eq!(swap["active"], 1);
    assert_eq!(swap["exclusive_nodes"], json!([[60735], [46882]]));
    assert_eq!(swap["third_exclusive_nodes"], json!([36634, 999998]));
    let third_items = swap["third_items"].as_array().unwrap();
    assert_eq!(third_items.len(), 2);
    assert_eq!(third_items[0]["slot"], "weapon1");
    assert!(
        third_items[0]["text"]
            .as_str()
            .unwrap()
            .contains("Ashen Staff")
    );
    assert_eq!(third_items[1]["slot"], "weapon2");
    assert!(
        third_items[1]["text"]
            .as_str()
            .unwrap()
            .contains("Primed Quiver")
    );

    let warnings = decoded["import_warnings"].as_array().unwrap();
    assert!(
        !warnings
            .iter()
            .any(|w| w["kind"] == "inactive_specialisation_omitted" && w["target"] == "set3"),
        "set3 must be imported natively: {warnings:?}"
    );
    assert!(
        warnings
            .iter()
            .any(|w| w["kind"] == "inactive_specialisation_omitted" && w["target"] == "set4"),
        "unexpected set4 should still warn: {warnings:?}"
    );
    assert!(
        warnings
            .iter()
            .any(|w| w["kind"] == "unknown_passive_node" && w["target"] == "999998"),
        "unknown node in set3 should be diagnosed: {warnings:?}"
    );
    assert!(
        !warnings
            .iter()
            .any(|w| w["kind"] == "equipment_slot_omitted"
                && (w["target"] == "Weapon3" || w["target"] == "Offhand3")),
        "Weapon3/Offhand3 must not be omitted: {warnings:?}"
    );

    let request = json!({
        "character":decoded["character"],
        "allocated_nodes":decoded["tree"]["allocated_nodes"],
        "items":decoded["items"]["equipped"],
        "flasks":decoded["items"]["flasks"],
        "limbs":decoded["items"]["limbs"],
        "jewels":decoded["items"]["socket_jewels"],
        "socket_groups":groups(&decoded),
        "config_inputs":decoded["config_inputs"],
        "weapon_swap":decoded["weapon_swap"]
    });
    let code = pobr_wasm::encode_build_json(&request.to_string()).unwrap();
    let roundtrip: Value =
        serde_json::from_str(&pobr_wasm::decode_build_json(&code).unwrap()).unwrap();
    assert!(
        roundtrip.get("import_warnings").is_none(),
        "PoB XML decode must omit empty import_warnings: {roundtrip}"
    );
    assert_eq!(
        roundtrip["weapon_swap"]["third_exclusive_nodes"],
        json!([36634, 999998])
    );
    let rt_third = roundtrip["weapon_swap"]["third_items"].as_array().unwrap();
    assert_eq!(rt_third.len(), 2);
    assert_eq!(
        rt_third[0]["text"].as_str().unwrap().trim(),
        third_items[0]["text"].as_str().unwrap().trim()
    );
    assert_eq!(
        rt_third[1]["text"].as_str().unwrap().trim(),
        third_items[1]["text"].as_str().unwrap().trim()
    );
}

#[test]
fn wegame_imports_active_equipment_jewels_and_calculates_their_modifiers() {
    init();
    let mut share = fixture();
    share["equipments"] = json!([
        {
            "baseType": "Linen Belt",
            "name": "Empty Jewel Socket Belt",
            "frameType": 2,
            "inventoryId": "Belt",
            "sockets": [{"type": "jewel"}],
            "socketedItems": []
        },
        {
            "baseType": "Suede Bracers",
            "name": "Jewelled Gloves",
            "frameType": 2,
            "inventoryId": "Gloves",
            "sockets": [{"type": "rune"}, {"type": "jewel"}, {"type": "jewel"}],
            "socketedItems": [
                {"socket": 0, "baseType": "Perfect Body Rune"},
                {
                    "socket": 1,
                    "baseType": "翡翠",
                    "name": "Synthetic Equipment Jewel",
                    "frameType": 2,
                    "explicitMods": ["+25 生命上限"]
                },
                {"socket": 2, "frameType": 2}
            ]
        }
    ]);
    share["jewel_data"] = json!("[]");
    let decoded: Value =
        serde_json::from_str(&pobr_wasm::decode_build_file_json(&share.to_string()).unwrap())
            .unwrap();
    let eq_jewels = decoded["items"]["equipment_jewels"].as_array().unwrap();
    assert_eq!(eq_jewels.len(), 1);
    assert_eq!(eq_jewels[0]["slot"], "Gloves Jewel Socket 1");
    let jewel_text = eq_jewels[0]["text"].as_str().unwrap();
    assert!(jewel_text.contains("\nEmerald\n"), "{jewel_text}");
    assert!(jewel_text.contains("+25 to maximum Life"), "{jewel_text}");

    let warnings = decoded["import_warnings"].as_array().unwrap();
    assert!(
        !warnings
            .iter()
            .any(|w| w["kind"] == "equipment_jewels_review"),
        "active equipment jewels should be imported rather than deferred: {warnings:?}"
    );
    assert!(
        warnings
            .iter()
            .any(|w| w["kind"] == "skipped_item" && w["target"] == "Gloves Jewel Socket 2"),
        "malformed socketed jewel should be skipped with diagnostic: {warnings:?}"
    );

    let life = |req: &Value| -> f64 {
        let out: Value =
            serde_json::from_str(&pobr_wasm::calculate_build_json(&req.to_string()).unwrap())
                .unwrap();
        assert_eq!(out["item_errors"], json!([]));
        out["stats"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["id"] == "Life")
            .unwrap()["value"]
            .as_f64()
            .unwrap()
    };
    let with_jewel = json!({
        "character": decoded["character"],
        "allocated_nodes": decoded["tree"]["allocated_nodes"],
        "items": decoded["items"]["equipped"],
        "equipment_jewels": decoded["items"]["equipment_jewels"],
        "socket_groups": groups(&decoded),
        "config_inputs": decoded["config_inputs"]
    });
    let mut without_jewel = with_jewel.clone();
    without_jewel["equipment_jewels"] = json!([]);
    assert!(
        (life(&with_jewel) - life(&without_jewel) - 25.0).abs() < 1e-6,
        "imported equipment jewel should apply its +25 maximum Life"
    );

    let code = pobr_wasm::encode_build_json(&with_jewel.to_string()).unwrap();
    let roundtrip: Value =
        serde_json::from_str(&pobr_wasm::decode_build_json(&code).unwrap()).unwrap();
    assert_eq!(
        roundtrip["items"]["equipment_jewels"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        roundtrip["items"]["equipment_jewels"][0]["slot"],
        "Gloves Jewel Socket 1"
    );
    assert_eq!(
        roundtrip["items"]["equipment_jewels"][0]["text"]
            .as_str()
            .unwrap()
            .trim(),
        jewel_text.trim()
    );

    // An equipment jewel on an inactive weapon swap cannot be weapon-set-scoped in
    // equipment_jewels, so it stays out of Set 1 and triggers a structured review warning.
    share["equipments"].as_array_mut().unwrap().extend([
        json!({
            "baseType": "Crude Bow",
            "frameType": 0,
            "inventoryId": "Weapon"
        }),
        json!({
            "baseType": "Crude Bow",
            "frameType": 2,
            "inventoryId": "Weapon2",
            "sockets": [{"type": "jewel"}],
            "socketedItems": [{"socket": 0, "baseType": "Emerald", "frameType": 2, "explicitMods": ["+30 to maximum Life"]}]
        }),
    ]);
    let with_swap_jewel: Value =
        serde_json::from_str(&pobr_wasm::decode_build_file_json(&share.to_string()).unwrap())
            .unwrap();
    assert_eq!(
        with_swap_jewel["items"]["equipment_jewels"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert!(
        with_swap_jewel["import_warnings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|w| w["kind"] == "equipment_jewels_review")
    );
}

#[test]
fn wegame_1_0_imports_quests_boons_slots_overrides_gem_levels_and_multiline_jewels() {
    init();
    let share = json!({
        "format": "wegame", "version": 1,
        "role": {"level": 93, "class_name": "Knight"},
        "equipments": [
            {"baseType": "华饰手套", "frameType": 2, "inventoryId": "Gloves",
             "requirements": [{"name": "等级", "values": [["61", 0]]}, {"name": "[Intelligence|智慧]", "values": [["76", 0]]}],
             "properties": [{"type": 18, "values": [["52", 1]]}, {"type": 54, "values": [["130", 0]]}],
             "doubleCorrupted": true, "sanctified": true, "duplicated": true},
            {"baseType": "Ruby Ring", "frameType": 14, "inventoryId": "Ring3",
             "name": "Runemastered Test Ring",
             "explicitMods": [{"description": "+10 力量"}]},
            {"baseType": "Sceptre", "frameType": 2, "inventoryId": "Weapon",
             "properties": [{"type": 25, "values": [["140", 1]]}]},
            {"baseType": "Crude Bow", "frameType": 2, "inventoryId": "Weapon2",
             "socketedItems": [{"baseType": "冰霜射击", "frameType": 4, "properties": [{"type": 5, "values": [["18", 0]]}]}]},
            {"baseType": "Corpsewade", "name": "Corpsewade", "frameType": 3, "inventoryId": "Boots",
             "socketedItems": [{"baseType": "降解", "frameType": 4, "properties": [{"type": 5, "values": [["19", 0]]}]}]},
            {"baseType": "Ruby Charm", "frameType": 0, "inventoryId": "Flask", "x": 5},
            {"baseType": "Thawing Charm", "frameType": 0, "inventoryId": "Flask", "x": 2},
            {"baseType": "Lesser Life Flask", "frameType": 0, "inventoryId": "Flask", "x": 0},
            {"baseType": "Saqawal's Rune of Memory", "frameType": 0, "inventoryId": "Chakra", "x": 0},
            {"baseType": "Farrul's Rune of the Chase", "frameType": 0, "inventoryId": "Chakra", "x": 4}
        ],
        "talent_tree": {
            "hashes": [34570, 46213, 17386, 49308, 14354, 49123, 9654, 48343, 55625, 22820, 44745, 7753, 57906, 52121],
            "skill_overrides": {
                "22820": null,
                "52121": {"id": "AscendancyDuelist2Notable9b"}
            },
            "specialisations": {},
            "jewel_data": {"4": {"radius": 840, "type": "JewelDiamond"}},
            "quest_stats": ["58 个[BrokenFace|毁面首领]"]
        },
        "jewel_data": json!([
            {"socket_id": "PassiveJewel_4", "jewel": {
                "id": "deadbeef", "name": "宝钻", "display_name": "无根之源", "rarity": 9,
                "mod_descriptions": [
                    {"type": 0, "values": ["获得 [AffinityGreater::1|Greater Molten Affinity]"]},
                    {"type": 1, "values": ["[Spell|法术]伤害提高 11%"]},
                    {"type": 2, "values": ["移动速度提高 1%"]},
                    {"type": 3, "values": ["生命再生率提高 6%"]}
                ]
            }},
            {"socket_id": "PassiveJewel_5", "jewel": {
                "id": "cafe0001", "name": "宝钻", "display_name": "妄想症", "rarity": 3,
                "mod_descriptions": []
            }},
            {"socket_id": "PassiveJewel_6", "jewel": {
                "id": "cafe0002", "name": "永恒珠宝", "display_name": "不朽之恨", "rarity": 3,
                "mod_descriptions": [
                    {"type": 0, "values": ["[Historic|史实]"]}
                ]
            }}
        ]).to_string().replace('"', "\\\""),
        "skills": [
            {"baseType": "Summon Squire", "support": false, "inventoryId": "Skill1",
             "properties": [
                 {"type": 5, "values": [["21", 1]]},
                 {"name": "", "values": [["技能石等级 19", 0]]},
                 {"name": "", "values": [["由辅助宝石增加 2 等级", 1]]}
             ]},
            {"baseType": "冰霜射击", "support": false, "corrupted": true, "inventoryId": "Skill2",
             "properties": [
                 {"type": 5, "values": [["21", 1]]},
                 {"name": "", "values": [["技能石等级（最大） 20", 0]]},
                 {"name": "", "values": [["由腐化 +1 等级", 1]]}
             ]},
            {"baseType": "冰霜射击", "support": false,
             "properties": [{"type": 5, "values": [["18", 0]]}]},
            {"baseType": "降解", "support": false,
             "properties": [{"type": 5, "values": [["19", 0]]}]},
            {"baseType": "降解", "support": false, "inventoryId": "Skill3",
             "properties": [{"type": 5, "values": [["19", 0]]}]},
            {"baseType": "伙伴：灾疫收割者", "support": false, "inventoryId": "Skill4",
             "properties": [{"type": 5, "values": [["18", 0]]}]},
            {"baseType": "灵体：血匪毒蜂", "support": false, "inventoryId": "Skill5",
             "properties": [{"type": 5, "values": [["20", 0]]}]}
        ]
    });
    let decoded: Value =
        serde_json::from_str(&pobr_wasm::decode_build_file_json(&share.to_string()).unwrap())
            .unwrap();
    let warnings = decoded["import_warnings"].as_array().unwrap();
    assert!(
        !warnings.iter().any(|w| w["kind"] == "unknown_passive_node"),
        "quest/boon passives must not emit unknown_passive_node: {warnings:?}"
    );
    assert!(
        warnings
            .iter()
            .any(|w| w["kind"] == "choice_quests_omitted")
    );
    assert!(
        warnings
            .iter()
            .any(|w| w["kind"] == "megalomaniac_mods_omitted"),
        "Megalomaniac with empty mod_descriptions must warn: {warnings:?}"
    );
    assert!(
        warnings
            .iter()
            .any(|w| w["kind"] == "timeless_jewel_review"),
        "Timeless Jewel must emit timeless_jewel_review warning: {warnings:?}"
    );
    assert!(
        warnings
            .iter()
            .any(|w| w["kind"] == "squire_equipment_omitted")
    );
    assert_eq!(decoded["config_inputs"]["questAct 1ClearfellBeira"], true);
    assert_eq!(
        decoded["config_inputs"]["questInterlude 3Kriar VillageLythara"],
        true
    );
    let qwg = decoded["config_inputs"]["questWeGame"].as_str().unwrap();
    assert!(qwg.contains("+5% to all Elemental Resistances"), "{qwg}");
    assert!(qwg.contains("+10 to Spirit"), "{qwg}");
    assert!(qwg.contains("5% increased maximum Life"), "{qwg}");
    assert!(decoded["tree"]["variant_overrides"]["52121"].is_u64());

    let equipped = decoded["items"]["equipped"].as_array().unwrap();
    let gloves = equipped.iter().find(|i| i["slot"] == "gloves").unwrap()["text"]
        .as_str()
        .unwrap();
    assert!(gloves.contains("\nAdorned Gloves\n"), "{gloves}");
    assert!(gloves.contains("Runic Ward: 130"), "{gloves}");
    assert!(gloves.contains("Twice Corrupted"), "{gloves}");
    assert!(gloves.contains("Mirrored"), "{gloves}");
    assert!(gloves.contains("Sanctified"), "{gloves}");
    let ring3 = equipped.iter().find(|i| i["slot"] == "ring3").unwrap()["text"]
        .as_str()
        .unwrap();
    assert!(ring3.starts_with("Rarity: UNIQUE\n"), "{ring3}");
    let weapon1 = equipped.iter().find(|i| i["slot"] == "weapon1").unwrap()["text"]
        .as_str()
        .unwrap();
    assert!(weapon1.contains("Spirit: 140"), "{weapon1}");

    let flasks = decoded["items"]["flasks"].as_array().unwrap();
    assert_eq!(flasks[0]["slot"], "Flask 1");
    assert_eq!(flasks[0]["active"], true);
    assert_eq!(flasks[1]["slot"], "Charm 1");
    assert_eq!(flasks[1]["active"], false);
    assert_eq!(flasks[2]["slot"], "Charm 4");
    assert_eq!(flasks[2]["active"], false);
    assert_eq!(
        decoded["items"]["tattoo_runes"]["Helmet Rune 1"],
        "Saqawal's Rune of Memory"
    );
    assert_eq!(
        decoded["items"]["tattoo_runes"]["Boots Rune 1"],
        "Farrul's Rune of the Chase"
    );

    let jewel_text = decoded["items"]["socket_jewels"][0]["text"]
        .as_str()
        .unwrap();
    assert!(jewel_text.starts_with("Rarity: UNIQUE\n"), "{jewel_text}");
    assert!(jewel_text.contains("Radius: Small"), "{jewel_text}");
    assert!(
        jewel_text.contains("Grants Greater Molten Affinity"),
        "{jewel_text}"
    );
    assert!(jewel_text.contains("{fractured}"), "{jewel_text}");
    assert!(jewel_text.contains("{desecrated}"), "{jewel_text}");
    assert!(jewel_text.contains("{crafted}"), "{jewel_text}");

    let sg = decoded["socket_groups"].as_array().unwrap();
    // Support-granted +2 subtracted (21 -> 19); corrupted +1 preserved (21 -> 21).
    assert_eq!(sg[0]["gems"][0]["skill_id"], "SquireCompanionPlayer");
    assert_eq!(sg[0]["gems"][0]["level"], 19);
    assert_eq!(sg[1]["gems"][0]["level"], 21);
    // Swap-weapon item-granted Ice Shot bound to Weapon Set 2, not Set 1.
    assert_eq!(sg[2]["weapon_set"], 2);
    assert_eq!(sg[2]["slot"], "Weapon 1 Swap");
    // Corpsewade Boots grant vs socketed Decompose gem disambiguated.
    assert_eq!(sg[3]["gems"][0]["skill_id"], "CorpsewadeCorpseCloudPlayer");
    assert_eq!(sg[3]["slot"], "Boots");
    assert_eq!(sg[4]["gems"][0]["skill_id"], "CorpseCloudPlayer");
    // Captured Companion / Spectre prefixes resolve to summoning skills + unambiguous monster ids.
    assert_eq!(sg[5]["gems"][0]["skill_id"], "SummonBeastPlayer");
    assert_eq!(
        sg[5]["gems"][0]["minion"],
        "Metadata/Monsters/PlagueBringer/PlagueBringer"
    );
    assert_eq!(sg[6]["gems"][0]["skill_id"], "SummonSpectrePlayer");
    assert_eq!(
        sg[6]["gems"][0]["minion"],
        "Metadata/Monsters/PlagueSwarm/BloodDrone"
    );
}
