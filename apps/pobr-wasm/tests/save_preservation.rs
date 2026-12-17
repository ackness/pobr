//! Ordinary edit-state export must not turn absent catalog defaults into false.

#[path = "support/current_builds.rs"]
mod current_builds;

use serde_json::{Value, json};

fn init() {
    pobr_wasm::init_data_from_dir(&pobr_gamedata::current_data_dir().to_string_lossy()).unwrap();
}

fn decode(code: &str) -> Value {
    serde_json::from_str(&pobr_wasm::decode_build_json(code).unwrap()).unwrap()
}

fn calculate(request: &Value) -> Value {
    serde_json::from_str(&pobr_wasm::calculate_build_json(&request.to_string()).unwrap()).unwrap()
}

// Host contract projection. The companion TS/WASM regression uses the actual
// materialize/paramsFromDecoded/toRequest functions, including weaponSetRequest.
fn materialized(decoded: &Value) -> Value {
    let groups: Vec<Value> = decoded["socket_groups"]
        .as_array()
        .unwrap()
        .iter()
        .map(|group| {
            let mut group = group.clone();
            group.as_object_mut().unwrap().remove("active_skill_id");
            group
        })
        .collect();
    let mut request = json!({
        "character": decoded["character"],
        "tree_version": decoded["tree"]["tree_version"],
        "allocated_nodes": decoded["tree"]["allocated_nodes"],
        "attribute_choices": decoded["tree"]["attribute_choices"],
        "socket_groups": groups,
        "full_dps": groups.iter().any(|group| group["include_in_full_dps"] == true),
        "items": decoded["items"]["equipped"],
        "flasks": decoded["items"]["flasks"],
        "limbs": decoded["items"]["limbs"],
        "squire_items": decoded["items"]
            .get("squire_items")
            .cloned()
            .unwrap_or_else(|| json!([])),
        "jewels": decoded["items"]["socket_jewels"],
        "equipment_jewels": decoded["items"]["equipment_jewels"],
        "tattoo_runes": decoded["items"]
            .get("tattoo_runes")
            .cloned()
            .unwrap_or_else(|| json!({})),
        "weapon_swap": decoded["weapon_swap"],
        "main_socket_group": decoded["main_socket_group"],
        "config_inputs": decoded["config_inputs"],
        "custom_modifier_blocks": decoded["custom_modifier_blocks"],
        "party": decoded["party"],
        "breakdowns": [],
    });
    if let Some(beast) = decoded.get("beast_companion") {
        request["beast_companion"] = beast.clone();
    }
    request
}

fn assert_roundtrip(request: &Value) -> Value {
    let before = calculate(request);
    let saved = pobr_wasm::encode_build_json(&request.to_string()).unwrap();
    let reopened = decode(&saved);
    assert_eq!(
        calculate(&materialized(&reopened)),
        before,
        "save/reopen changed the complete calculation response"
    );
    assert_eq!(
        calculate(&json!({"pob_code": saved, "full_dps": request["full_dps"], "breakdowns": []})),
        before,
        "the saved code itself must have the same calculation semantics"
    );
    assert_eq!(
        reopened["config_inputs"], request["config_inputs"],
        "preserve absent keys and explicit scalar types/values"
    );
    reopened
}

fn utility_code() -> String {
    pobr_build::encode_pob_code(include_str!("fixtures/utility-selection.xml")).unwrap()
}

fn stat(response: &Value, id: &str) -> f64 {
    response["stats"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == id)
        .unwrap()["value"]
        .as_f64()
        .unwrap()
}

#[test]
fn equipped_utility_selection_survives_materialization_and_export() {
    init();
    let code = utility_code();
    let decoded = decode(&code);
    let utilities = decoded["items"]["flasks"].as_array().unwrap();
    assert_eq!(utilities.len(), 3);
    for (slot, active) in [("Flask 1", false), ("Flask 2", true), ("Charm 1", false)] {
        assert_eq!(
            utilities.iter().find(|item| item["slot"] == slot).unwrap()["active"],
            active
        );
    }
    let original = materialized(&decoded);
    let calculated = calculate(&original);
    assert_eq!(
        calculated,
        calculate(&json!({"pob_code":code, "full_dps":false, "breakdowns":[]}))
    );
    for id in ["Flask1Recovery", "Flask1ManaRecovery"] {
        assert!((stat(&calculated, id) - 506.0).abs() < 1e-8, "{id}");
    }
    assert_eq!(stat(&calculated, "FireResist"), -10.0);
    let usage: Value =
        serde_json::from_str(&pobr_wasm::line_usage_json(&original.to_string()).unwrap()).unwrap();
    assert!(
        usage["usage"]["lines"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|line| line["modifiers"].as_array().unwrap())
            .any(|modifier| modifier["name"] == "LifeFlaskAppliesToMana"
                && modifier["status"] == "applied")
    );
    for with_base in [false, true] {
        let mut request = original.clone();
        if with_base {
            request["base_code"] = json!(code);
        }
        let reopened = assert_roundtrip(&request);
        let restored = reopened["items"]["flasks"].as_array().unwrap();
        assert_eq!(restored.len(), utilities.len());
        for item in utilities {
            let after = restored
                .iter()
                .find(|entry| entry["slot"] == item["slot"])
                .unwrap();
            assert_eq!(after["active"], item["active"]);
            assert_eq!(
                after["text"].as_str().unwrap().trim(),
                item["text"].as_str().unwrap().trim()
            );
        }
    }
}

#[test]
fn utility_omission_clear_and_replacement_cover_both_baseline_collections() {
    init();
    let code = utility_code();
    let original = materialized(&decode(&code));
    for with_base in [false, true] {
        let mut request = original.clone();
        request["pob_code"] = json!(code);
        if with_base {
            request["base_code"] = json!(code);
        }
        request.as_object_mut().unwrap().remove("flasks");
        assert_eq!(calculate(&request), calculate(&original));
        let inherited = decode(&pobr_wasm::encode_build_json(&request.to_string()).unwrap());
        assert_eq!(inherited["items"]["flasks"].as_array().unwrap().len(), 3);
        assert_eq!(calculate(&materialized(&inherited)), calculate(&original));
        // Exercise an export whose only baseline is base_code as well.
        if with_base {
            let mut base_only = request.clone();
            base_only.as_object_mut().unwrap().remove("pob_code");
            assert_eq!(
                decode(&pobr_wasm::encode_build_json(&base_only.to_string()).unwrap())["items"]["flasks"],
                inherited["items"]["flasks"]
            );
        }
        for replacement in [
            json!([]),
            json!([{
                "slot":"Flask 1", "text":"Rarity: NORMAL\nUltimate Life Flask\nImplicits: 0\n+12% to Fire Resistance during effect", "active":false
            }]),
            json!([{"slot":"Charm 1", "text":"Rarity: NORMAL\nRuby Charm", "active":true}]),
            json!([
                {"slot":"Charm 4", "text":"Rarity: NORMAL\nRuby Charm", "active":true},
                {"slot":"Charm 6", "text":"Rarity: NORMAL\nSapphire Charm", "active":false}
            ]),
        ] {
            request["flasks"] = replacement.clone();
            let mut fresh = request.clone();
            fresh.as_object_mut().unwrap().remove("pob_code");
            assert_eq!(
                calculate(&request),
                calculate(&fresh),
                "baseline must not retain stale utilities"
            );
            let variant: Value = serde_json::from_str(
                &pobr_wasm::optimize_variants_json(
                    &json!({
                        "request": {"pob_code":code}, "stats":["FireResist"],
                        "variants":[{"flasks":replacement}]
                    })
                    .to_string(),
                )
                .unwrap(),
            )
            .unwrap();
            assert!(variant["variants"][0]["error"].is_null(), "{variant}");
            assert_eq!(
                variant["variants"][0]["stats"]["FireResist"],
                stat(&calculate(&fresh), "FireResist")
            );
            let exported = pobr_wasm::encode_build_json(&request.to_string()).unwrap();
            let parsed =
                pobr_build::parse_build(&pobr_build::decode_pob_code(&exported).unwrap()).unwrap();
            let entries = replacement.as_array().unwrap();
            assert_eq!(
                parsed.utility_slots.len(),
                entries.iter().filter(|item| item["active"] == true).count()
            );
            assert_eq!(
                parsed.inactive_utility_slots.len(),
                entries
                    .iter()
                    .filter(|item| item["active"] == false)
                    .count()
            );
            let reopened = assert_roundtrip(&request);
            let restored = reopened["items"]["flasks"].as_array().unwrap();
            assert_eq!(restored.len(), entries.len());
            for entry in entries {
                let item = restored
                    .iter()
                    .find(|item| item["slot"] == entry["slot"])
                    .unwrap();
                assert_eq!(item["active"], entry["active"]);
                assert_eq!(
                    item["text"].as_str().unwrap().trim(),
                    entry["text"].as_str().unwrap().trim()
                );
            }
        }
    }
}

#[test]
fn utility_selection_keeps_engine_gates_and_validates_legacy_inputs() {
    init();
    let mut request = materialized(&decode(&utility_code()));
    let fire = |request: &Value| stat(&calculate(request), "FireResist");
    let life = request["flasks"]
        .as_array()
        .unwrap()
        .iter()
        .position(|item| item["slot"] == "Flask 1")
        .unwrap();
    let charm = request["flasks"]
        .as_array()
        .unwrap()
        .iter()
        .position(|item| item["slot"] == "Charm 1")
        .unwrap();
    let mut unique = request.clone();
    unique["flasks"][life]["text"] = json!(
        request["flasks"][life]["text"]
            .as_str()
            .unwrap()
            .replace("Rarity: NORMAL", "Rarity: UNIQUE\nFixture Unique")
    );
    assert_eq!(fire(&unique), -50.0, "Reverie excludes unique flasks");
    assert_roundtrip(&unique);
    request["items"]
        .as_array_mut()
        .unwrap()
        .retain(|item| item["slot"] != "bodyarmour");
    assert_eq!(
        fire(&request),
        -50.0,
        "without Reverie, the unselected flask stays off"
    );
    assert_eq!(stat(&calculate(&request), "Flask1Recovery"), 920.0);
    assert_roundtrip(&request);
    request["flasks"][life]["active"] = json!(true);
    assert_eq!(fire(&request), -10.0);
    request["flasks"][life]
        .as_object_mut()
        .unwrap()
        .remove("active");
    assert_eq!(fire(&request), -10.0, "legacy omission means selected");
    request["flasks"][charm]["active"] = json!(true);
    assert_eq!(
        fire(&request),
        15.0,
        "the equipped Ruby Charm has budget but needs selection"
    );
    assert_roundtrip(&request);
    for invalid in [json!(null), json!("false"), json!(0), json!({})] {
        request["flasks"][life]["active"] = invalid;
        assert!(pobr_wasm::calculate_build_json(&request.to_string()).is_err());
        assert!(pobr_wasm::encode_build_json(&request.to_string()).is_err());
    }
    request["flasks"][life]["active"] = json!(false);
    for slot in ["Flask 3", "Charm 7", "Charm 06", "Flask 2"] {
        request["flasks"][life]["slot"] = json!(slot);
        assert!(
            pobr_wasm::calculate_build_json(&request.to_string()).is_err(),
            "invalid/duplicate {slot}"
        );
        assert!(pobr_wasm::encode_build_json(&request.to_string()).is_err());
    }
}

#[test]
fn equipment_jewels_survive_materialization_tree_edits_and_save() {
    init();
    let code = current_builds::code(current_builds::ICE_NOVA);
    let decoded = decode(&code);
    let jewels = &decoded["items"]["equipment_jewels"];
    assert_eq!(jewels.as_array().unwrap().len(), 1);
    assert_eq!(jewels[0]["slot"], "Gloves Jewel Socket 1");
    assert!(
        jewels[0]["text"]
            .as_str()
            .unwrap()
            .contains("Phoenix Solace")
    );
    let original = materialized(&decoded);
    assert_eq!(
        calculate(&original),
        calculate(&json!({
            "pob_code": code, "full_dps": original["full_dps"], "breakdowns": []
        }))
    );
    for with_base in [false, true] {
        let mut request = original.clone();
        if with_base {
            request["base_code"] = json!(code);
        }
        let reopened = assert_roundtrip(&request);
        let restored = &reopened["items"]["equipment_jewels"];
        assert_eq!(restored.as_array().unwrap().len(), 1);
        assert_eq!(restored[0]["slot"], jewels[0]["slot"]);
        // XML pretty-printing adds outer whitespace; the item's text is unchanged.
        assert_eq!(
            restored[0]["text"].as_str().unwrap().trim(),
            jewels[0]["text"].as_str().unwrap().trim()
        );
        request["equipment_jewels"] = json!([]);
        assert_eq!(
            assert_roundtrip(&request)["items"]["equipment_jewels"],
            json!([])
        );
        assert_ne!(calculate(&request)["stats"], calculate(&original)["stats"]);
    }
    // Reapplying a tree-jewel override to a parsed build must retain the
    // equipment channel, including when all tree jewels are removed.
    let mut no_tree = original;
    no_tree["jewels"] = json!([]);
    assert_eq!(
        calculate(&no_tree),
        calculate(&json!({
            "pob_code": code, "jewels": [],
            "full_dps": no_tree["full_dps"], "breakdowns": []
        }))
    );
    for slot in ["Jewel 1", "Gloves", "Flask 1"] {
        no_tree["equipment_jewels"] = json!([{ "slot": slot, "text": jewels[0]["text"] }]);
        assert!(pobr_wasm::calculate_build_json(&no_tree.to_string()).is_err());
        assert!(pobr_wasm::encode_build_json(&no_tree.to_string()).is_err());
    }
}

fn energy_trigger_code() -> String {
    pobr_build::encode_pob_code(r#"<PathOfBuilding2>
<Build level="80" className="Witch" ascendClassName="Infernalist" mainSocketGroup="1"/>
<Skills activeSkillSet="1"><SkillSet id="1"><Skill enabled="true" mainActiveSkill="2">
<Gem skillId="MetaCastOnCritPlayer" level="20" enabled="true"/>
<Gem skillId="FireballPlayer" level="20" enabled="true"/>
</Skill><Skill enabled="true"><Gem skillId="SparkPlayer" level="20" enabled="true"/></Skill><Skill enabled="true"><Gem skillId="DemonFormPlayer" level="20" enabled="true"/></Skill></SkillSet></Skills>
</PathOfBuilding2>"#).unwrap()
}

#[test]
fn energy_trigger_save_and_level_edit_preserve_complete_results() {
    init();
    let code = energy_trigger_code();
    let decoded = decode(&code);
    let original = materialized(&decoded);
    assert!(original["config_inputs"].get("inDemonForm").is_none());
    let direct = calculate(&original);
    assert!(
        direct["energy_trigger"]["events_per_second"]
            .as_f64()
            .unwrap()
            > 0.0
    );
    assert_eq!(
        direct,
        calculate(&json!({"pob_code": code, "full_dps": original["full_dps"], "breakdowns": []})),
        "the edit-state projection must agree with the imported source"
    );
    let level = decoded["character"]["level"].as_u64().unwrap();
    for current_level in [level, level - 1] {
        for with_base in [true, false] {
            let mut request = original.clone();
            request["character"]["level"] = json!(current_level);
            if with_base {
                request["base_code"] = json!(code);
            }
            let reopened = assert_roundtrip(&request);
            assert_eq!(reopened["character"]["level"], current_level);
        }
    }
}

#[test]
fn explicit_condition_edits_and_reset_preserve_the_current_calculation() {
    init();
    let code = energy_trigger_code();
    let original = materialized(&decode(&code));
    let mut rates = Vec::new();
    for enabled in [false, true] {
        let mut request = original.clone();
        request["config_inputs"]["inDemonForm"] = json!(enabled);
        rates.push(calculate(&request)["energy_trigger"]["events_per_second"].clone());
        for with_base in [true, false] {
            if with_base {
                request["base_code"] = json!(code);
            } else {
                request.as_object_mut().unwrap().remove("base_code");
            }
            assert_roundtrip(&request);
        }
        // Reopen a source with an explicit setting, edit it in the opposite
        // direction, then reset to absence. The old base must not revive it.
        let saved = pobr_wasm::encode_build_json(&request.to_string()).unwrap();
        request = materialized(&decode(&saved));
        request["base_code"] = json!(saved);
        request["config_inputs"]["inDemonForm"] = json!(!enabled);
        assert_roundtrip(&request);
        request["config_inputs"]
            .as_object_mut()
            .unwrap()
            .remove("inDemonForm");
        assert_roundtrip(&request);
    }
    assert_ne!(
        rates[0], rates[1],
        "the fixture must exercise the condition"
    );
}

#[test]
fn catalog_defaults_and_unknown_config_preserve_active_and_inactive_sets() {
    init();
    let inactive = r#"<ConfigSet id="3" title="Inactive"><Input name="inDemonForm" boolean="false"/><Input name="future" string="0042"/><Future keep="verbatim"/></ConfigSet>"#;
    let unknown = [
        r#"<Input name="futureFalse" boolean="false" extension="keep"/>"#,
        r#"<Input name="futureZero" number="0"/>"#,
        r#"<Input name="futureText" string="0042 &amp; raw"/>"#,
        r#"<Input name="opaque" future="body"/>"#,
        r#"<Future><Nested value="keep"/></Future>"#,
    ];
    for source_value in [None, Some(false), Some(true)] {
        let inputs: String = pobr_build::default_true_condition_keys()
            .filter_map(|key| {
                source_value.map(|value| format!(r#"<Input name="{key}" boolean="{value}"/>"#))
            })
            .collect();
        let unknown_xml = unknown.concat();
        let code = pobr_build::encode_pob_code(&format!(
            r#"<PathOfBuilding2><Build level="30" className="Witch"/>
            <Config activeConfigSet="7" extension="keep"><ConfigSet id="7" title="Active" extension="keep">{inputs}{unknown_xml}</ConfigSet>{inactive}</Config>
            </PathOfBuilding2>"#
        )).unwrap();
        let decoded = decode(&code);
        for edited_value in [source_value, Some(false), Some(true), None] {
            let mut config = decoded["config_inputs"].clone();
            for key in pobr_build::default_true_condition_keys() {
                match edited_value {
                    Some(value) => {
                        config[key] = json!(value);
                    }
                    None => {
                        config.as_object_mut().unwrap().remove(key);
                    }
                }
            }
            let saved = pobr_wasm::encode_build_json(
                &json!({
                    "base_code": code, "character": decoded["character"], "tree_version": decoded["tree"]["tree_version"],
                    "config_inputs": config,
                })
                .to_string(),
            )
            .unwrap();
            let reopened = decode(&saved);
            assert_eq!(
                reopened["config_inputs"], config,
                "source {source_value:?}, edit {edited_value:?}"
            );
            assert_eq!(reopened["active_config_set"], 7);
            assert_eq!(reopened["config_sets"], decoded["config_sets"]);
            let xml = pobr_build::decode_pob_code(&saved).unwrap();
            assert!(
                xml.contains(inactive),
                "inactive set must remain byte-for-byte intact"
            );
            for element in unknown {
                assert!(
                    xml.contains(element),
                    "unknown input/payload must survive: {element}"
                );
            }
            assert!(xml.contains(r#"<Config activeConfigSet="7" extension="keep">"#));
        }
    }
}

// Current tree sockets for UniqueJewelAlternateTreeInRadiusAbyssal. The seed
// determines no result here: explicitly choose AlternatePassiveSkills entries.
#[test]
fn timeless_socket_choices_survive_export_reopen_and_clear() {
    init();
    for (socket, node, leader, seed) in [
        (54258, 62439, "Amanamu", 8682),
        (40415, 48014, "Tecrod", 23504),
    ] {
        let text = format!(
            "Rarity: UNIQUE\nUndying Hate\nTimeless Jewel\nImplicits: 0\nGlorifying the defilement of {seed} souls in tribute to {leader}\nPassives in radius are Conquered by the Abyssals\nHistoric"
        );
        let choices = json!({(node.to_string()): "abyss_notable_16"});
        let mut req = json!({
            "character":{"class_name":"Witch","level":90,"ascendancy_name":""},
            "allocated_nodes":[socket, node], "breakdowns":[], "config_inputs":{},
            "jewels":[{"socket_node":socket, "text":text, "timeless_choices":choices}]
        });
        let saved = pobr_wasm::encode_build_json(&req.to_string()).unwrap();
        let reopened = decode(&saved);
        assert_eq!(
            reopened["items"]["socket_jewels"][0]["timeless_choices"],
            choices
        );
        let before = calculate(&req);
        let effects = &before["tree_effects"];
        assert_eq!(effects["nodes"][node.to_string()]["name"], "Cruel Strength");
        assert_eq!(effects["timeless"][0]["socket_node"], socket);
        assert!(
            !effects["unresolved"]
                .as_array()
                .unwrap()
                .contains(&json!(node))
        );
        for restored in [
            materialized(&reopened),
            json!({"pob_code":saved,"breakdowns":[]}),
        ] {
            assert_eq!(calculate(&restored)["tree_effects"], *effects);
        }
        req["base_code"] = json!(saved);
        req["jewels"][0]
            .as_object_mut()
            .unwrap()
            .remove("timeless_choices");
        let cleared = pobr_wasm::encode_build_json(&req.to_string()).unwrap();
        assert!(
            decode(&cleared)["items"]["socket_jewels"][0]
                .get("timeless_choices")
                .is_none()
        );
        let calc = calculate(&json!({"pob_code":cleared,"breakdowns":[]}));
        assert!(
            calc["tree_effects"]["unresolved"]
                .as_array()
                .unwrap()
                .contains(&json!(node))
        );
        req["allocated_nodes"] = json!([node]);
        req["jewels"][0]["timeless_choices"] = choices.clone();
        assert!(calculate(&req)["tree_effects"].get("timeless").is_none());

        // Incremental EditSession tree patches must keep timeless_choices when
        // repartitioning tree jewels across allocation edits.
        req["allocated_nodes"] = json!([socket, node]);
        let started: Value = serde_json::from_str(
            &pobr_wasm::build_api::start_build_session_json(&req.to_string()).unwrap(),
        )
        .unwrap();
        let rev = started["revision"].as_u64().unwrap() as u32;
        assert_eq!(
            started["response"]["tree_effects"]["nodes"][node.to_string()]["name"],
            "Cruel Strength"
        );
        let patched: Value = serde_json::from_str(
            &pobr_wasm::build_api::apply_build_patch_json(
                rev,
                &json!({"op": "tree", "allocated_nodes": [socket, node, 1]}).to_string(),
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(
            patched["response"]["tree_effects"]["nodes"][node.to_string()]["name"],
            "Cruel Strength"
        );
        assert!(
            !patched["response"]["tree_effects"]["unresolved"]
                .as_array()
                .unwrap()
                .contains(&json!(node))
        );
    }
}

#[test]
fn tattoo_runes_and_beast_companion_survive_materialization_and_save() {
    init();
    let code = current_builds::code("pobb-2026-12-16-monk-martial-artist-rend-9640f6bf5a02");
    let decoded = decode(&code);
    let runes = decoded["items"]["tattoo_runes"].as_object().unwrap();
    assert!(!runes.is_empty());
    let original = materialized(&decoded);
    assert_eq!(
        calculate(&original),
        calculate(&json!({
            "pob_code": code,
            "full_dps": original["full_dps"],
            "breakdowns": []
        }))
    );
    for with_base in [false, true] {
        let mut request = original.clone();
        if with_base {
            request["base_code"] = json!(code);
        }
        let reopened = assert_roundtrip(&request);
        assert_eq!(
            reopened["items"]["tattoo_runes"],
            decoded["items"]["tattoo_runes"]
        );
        request["tattoo_runes"] = json!({});
        assert!(
            assert_roundtrip(&request)["items"]
                .get("tattoo_runes")
                .is_none()
        );
        assert_ne!(calculate(&request)["stats"], calculate(&original)["stats"]);
    }

    let beast_code = pobr_build::encode_pob_code(
        r#"<PathOfBuilding2>
<Build level="85" className="Huntress" ascendClassName="Amazon" mainSocketGroup="1">
  <BeastCompanion id="Metadata/Monsters/Quadrilla/QuadrillaBossMinion1"/>
</Build>
<Tree activeSpec="1"><Spec treeVersion="1_0" nodes=""/></Tree>
<Skills activeSkillSet="1"><SkillSet id="1"><Skill enabled="true">
  <Gem skillId="SummonBeastPlayer" level="20" enabled="true"/>
</Skill></SkillSet></Skills>
</PathOfBuilding2>"#,
    )
    .unwrap();
    let beast_decoded = decode(&beast_code);
    assert_eq!(
        beast_decoded["beast_companion"],
        json!("Metadata/Monsters/Quadrilla/QuadrillaBossMinion1")
    );
    let beast_req = materialized(&beast_decoded);
    assert_eq!(
        calculate(&beast_req),
        calculate(&json!({"pob_code": beast_code, "full_dps": false, "breakdowns": []}))
    );
    for with_base in [false, true] {
        let mut request = beast_req.clone();
        if with_base {
            request["base_code"] = json!(beast_code);
        }
        let reopened = assert_roundtrip(&request);
        assert_eq!(
            reopened["beast_companion"],
            beast_decoded["beast_companion"]
        );
        request["beast_companion"] = json!("");
        assert!(assert_roundtrip(&request).get("beast_companion").is_none());
    }

    // Summon Squire dedicated equipment slots round-trip through XML and JSON.
    let squire_code = pobr_build::encode_pob_code(
        r#"<PathOfBuilding2>
<Build level="93" className="Duelist" ascendClassName="Knight" mainSocketGroup="1"/>
<Tree activeSpec="1"><Spec treeVersion="1_0" nodes="52006"/></Tree>
<Items activeItemSet="1">
  <Item id="1">Rarity: RARE
Test Mace
Spiked Club
Implicits: 0
+20 to Strength
</Item>
  <Item id="2">Rarity: RARE
Test Plate
Full Plate
Implicits: 0
+80 to maximum Life
</Item>
  <ItemSet id="1">
    <Slot name="Squire Weapon 1" itemId="1"/>
    <Slot name="Squire Body Armour" itemId="2"/>
  </ItemSet>
</Items>
<Skills activeSkillSet="1"><SkillSet id="1"><Skill enabled="true">
  <Gem skillId="SquireCompanionPlayer" level="20" enabled="true"/>
  <Gem skillId="SunderPlayer" level="20" enabled="true"/>
</Skill></SkillSet></Skills>
</PathOfBuilding2>"#,
    )
    .unwrap();
    let squire_decoded = decode(&squire_code);
    let squire_items = squire_decoded["items"]["squire_items"].as_array().unwrap();
    assert_eq!(squire_items.len(), 2);
    assert!(squire_items.iter().any(|i| i["slot"] == "squire_weapon1"));
    assert!(
        squire_items
            .iter()
            .any(|i| i["slot"] == "squire_bodyarmour")
    );
    let squire_req = materialized(&squire_decoded);
    assert_eq!(
        calculate(&squire_req),
        calculate(&json!({"pob_code": squire_code, "full_dps": false, "breakdowns": []}))
    );
    let squire_pairs = |v: &Value| -> Vec<(String, String)> {
        v["items"]["squire_items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| {
                (
                    i["slot"].as_str().unwrap().to_string(),
                    i["text"].as_str().unwrap().trim().to_string(),
                )
            })
            .collect()
    };
    let expected_squire = squire_pairs(&squire_decoded);
    for with_base in [false, true] {
        let mut request = squire_req.clone();
        if with_base {
            request["base_code"] = json!(squire_code);
        }
        let reopened = assert_roundtrip(&request);
        assert_eq!(squire_pairs(&reopened), expected_squire);
        // Clearing all Squire items via an explicit empty list removes them on export and reopen.
        request["squire_items"] = json!([]);
        let cleared_squire = assert_roundtrip(&request);
        assert!(
            cleared_squire["items"]
                .get("squire_items")
                .and_then(|v| v.as_array())
                .is_none_or(Vec::is_empty),
            "explicit empty squire_items must clear Squire gear (with_base={with_base}): {:?}",
            cleared_squire["items"].get("squire_items")
        );
    }
}
