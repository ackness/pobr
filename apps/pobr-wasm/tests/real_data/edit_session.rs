use serde_json::{Value, json};

use super::*;
use crate::build_api::{calculate_build_json, request::ITEM_PARSE_CALLS};

const RING: &str = "Rarity: RARE\nTest Ring\nSapphire Ring\nImplicits: 0\n+50 to maximum Life";
const BOW: &str = "Rarity: RARE\nTest Bow\nCrude Bow\nImplicits: 0\nAdds 10 to 20 Physical Damage";
const LOCALIZED_RING: &str = "Rarity: MAGIC\n奇异戒指\n蓝玉戒指\n+50 生命上限\n生命上限提高 10%";
const JEWEL: &str = "Rarity: MAGIC\nTest Jewel\nRuby\nImplicits: 0\n+10 to maximum Life";

fn init() {
    state::init_data_from_dir(pobr_gamedata::current_data_dir().to_str().unwrap()).unwrap();
}

fn full(request: &Value) -> Value {
    serde_json::from_str::<Value>(&calculate_build_json(&request.to_string()).unwrap()).unwrap()
}

fn parsed(response: &str) -> Value {
    serde_json::from_str(response).unwrap()
}

/// `skill` ids of the first `count` nodes of a kind, then more normal nodes.
fn tree_nodes() -> (Vec<u32>, Vec<u32>) {
    let text =
        std::fs::read_to_string(pobr_gamedata::current_data_dir().join("base/passive_tree.json"))
            .unwrap();
    let nodes: Vec<Value> = serde_json::from_str(&text).unwrap();
    let sockets: Vec<u32> = nodes
        .iter()
        .filter(|node| node["kind"] == "jewel_socket")
        .filter_map(|node| node["skill"].as_u64().map(|id| id as u32))
        .take(2)
        .collect();
    let normal: Vec<u32> = nodes
        .iter()
        .filter(|node| node["kind"] == "normal")
        .filter_map(|node| node["skill"].as_u64().map(|id| id as u32))
        .take(4)
        .collect();
    assert_eq!(sockets.len(), 2);
    assert_eq!(normal.len(), 4);
    (normal, sockets)
}

pub fn equipment_edits_parse_only_the_changed_slot_and_preserve_issue_order() {
    init();
    let mut request = json!({
        "character": {"level": 70, "class_name": "Witch"},
        "items": [
            {"slot":"weapon1","text":""}, {"slot":"ring1","text": RING},
            {"slot":"ring2","text":""}, {"slot":"amulet","text":""}
        ],
        "weapon_swap": {"active":1, "alternate_items":[{"slot":"weapon1","text":""}], "exclusive_nodes":[[],[]]},
        "flasks": [{"slot":"Flask 1","text":""}],
        "breakdowns": []
    });
    let (mut revision, initial) = start(&request.to_string()).unwrap();
    assert_eq!(parsed(&initial), full(&request));
    for (target, slot, text, index) in [
        ("active", "ring1", Some(""), Some(3)),
        ("active", "ring1", Some(LOCALIZED_RING), Some(1)),
        ("active", "weapon1", None, None),
        ("alternate", "weapon1", Some(BOW), Some(0)),
        ("alternate", "weapon1", None, None),
    ] {
        let mut input = json!({"op":"equipment_slot", "target":target, "slot":slot, "text":text});
        let items = if target == "alternate" {
            &mut request["weapon_swap"]["alternate_items"]
        } else {
            &mut request["items"]
        }
        .as_array_mut()
        .unwrap();
        items.retain(|entry| entry["slot"] != slot);
        if let Some(index) = index {
            input["index"] = json!(index);
            items.insert(index, json!({"slot":slot, "text":text}));
        }
        let before = ITEM_PARSE_CALLS.get();
        let (next, response) = patch(revision, &input.to_string()).unwrap();
        assert_ne!(next, revision);
        revision = next;
        assert_eq!(ITEM_PARSE_CALLS.get() - before, usize::from(text.is_some()));
        assert_eq!(parsed(&response), full(&request));
    }
    // Restoring an unchanged text reuses the retained parse outcome.
    let before = ITEM_PARSE_CALLS.get();
    let mut input = json!({"op":"equipment_slot", "target":"alternate", "slot":"weapon1", "text":BOW, "index":0});
    let items = request["weapon_swap"]["alternate_items"]
        .as_array_mut()
        .unwrap();
    items.insert(0, json!({"slot":"weapon1","text":BOW}));
    input["index"] = json!(0);
    let (next, response) = patch(revision, &input.to_string()).unwrap();
    revision = next;
    // BOW was never retained for this position (the row was removed): it parses once.
    assert_eq!(ITEM_PARSE_CALLS.get() - before, 1);
    assert_eq!(parsed(&response), full(&request));
    // The identical patch again is free: the text now matches retention.
    let before = ITEM_PARSE_CALLS.get();
    let (next, response) = patch(revision, &input.to_string()).unwrap();
    revision = next;
    assert_eq!(ITEM_PARSE_CALLS.get() - before, 0);
    assert_eq!(parsed(&response), full(&request));

    let before = ITEM_PARSE_CALLS.get();
    for input in [
        json!({"op":"equipment_slot", "target":"alternate", "slot":"ring1", "text":null}),
        json!({"op":"equipment_slot", "target":"active", "slot":"not-a-slot", "text":null}),
        json!({"op":"equipment_slot", "target":"active", "slot":"ring1", "text":RING, "index":99}),
        json!({"op":"equipment_slot", "target":"active", "slot":"ring1", "index":0}),
    ] {
        assert!(patch(revision, &input.to_string()).is_err());
    }
    assert_eq!(ITEM_PARSE_CALLS.get(), before);
    let (_, after) = patch(
        revision,
        r#"{"op":"config_input","key":"conditionMoving","value":null}"#,
    )
    .unwrap();
    assert_eq!(parsed(&after), full(&request));
}

pub fn failed_equipment_render_restores_the_item_diagnostics_and_revision() {
    init();
    let request = json!({
        "character": {"level": 70, "class_name": "Witch"},
        "items": [{"slot":"ring1","text":"Rarity: RARE\nMinion Ring\nSapphire Ring\nImplicits: 0\nGrants Skill: Level 10 Raise Zombie"}],
        "breakdowns": ["Life"], "breakdown_actor": {"kind":"minion","index":0}
    });
    let (revision, initial) = start(&request.to_string()).unwrap();
    let before = ITEM_PARSE_CALLS.get();
    let invalid =
        json!({"op":"equipment_slot", "target":"active", "slot":"ring1", "text":"", "index":0});
    let error = apply_build_patch_json(revision, &invalid.to_string()).unwrap_err();
    assert!(
        error.contains("unknown breakdown actor: minion 0"),
        "{error}"
    );
    assert_eq!(ITEM_PARSE_CALLS.get() - before, 1);
    // Same revision and no new item parse; the prior minion and diagnostics survived.
    let (_, after) = patch(
        revision,
        r#"{"op":"config_input","key":"conditionMoving","value":null}"#,
    )
    .unwrap();
    assert_eq!(ITEM_PARSE_CALLS.get() - before, 1);
    assert_eq!(parsed(&after), parsed(&initial));
}

pub fn config_edits_retain_parsed_items_and_imported_defaults() {
    init();
    let key = "questAct 1Ogham ManorCandlemass";
    let code = pobr_build::encode_pob_code(&format!(
        r#"<PathOfBuilding2><Build level="70" className="Witch"/><Config><Input name="{key}" boolean="false"/></Config></PathOfBuilding2>"#
    ))
    .unwrap();
    let mut request = json!({
        "pob_code": code,
        "items": [
            {"slot":"ring1","text":"Rarity: RARE\nTest Ring\nSapphire Ring\nImplicits: 0\n+50 to maximum Life"},
            {"slot":"ring2","text":""}
        ],
        "config_inputs": { (key): true },
        "config_context": true,
        "breakdowns": []
    });
    let start = ITEM_PARSE_CALLS.get();
    let (mut revision, initial) = super::start(&request.to_string()).unwrap();
    let after_start = ITEM_PARSE_CALLS.get();
    assert_eq!(after_start - start, 2);
    let initial: Value = serde_json::from_str(&initial).unwrap();
    assert_eq!(initial["item_errors"].as_array().unwrap().len(), 1);
    let mut compared = Vec::new();
    for value in [Value::Null, json!(true), json!(false), Value::Null] {
        let patch = json!({ "op": "config_input", "key": key, "value": value });
        let (next, response) = super::patch(revision, &patch.to_string()).unwrap();
        assert_ne!(next, revision);
        revision = next;
        if value.is_null() {
            request["config_inputs"]
                .as_object_mut()
                .unwrap()
                .remove(key);
        } else {
            request["config_inputs"][key] = value;
        }
        compared.push((
            request.to_string(),
            serde_json::from_str::<Value>(&response).unwrap(),
        ));
    }
    assert_eq!(
        ITEM_PARSE_CALLS.get(),
        after_start,
        "no item text is parsed during edits"
    );
    let life = |response: &Value| {
        response["stats"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == "Life")
            .unwrap()["value"]
            .as_f64()
            .unwrap()
    };
    assert!(life(&initial) > life(&compared[0].1));
    assert_eq!(compared[0].1, compared[3].1);
    for (request, response) in compared {
        assert_eq!(
            response,
            serde_json::from_str::<Value>(&calculate_build_json(&request).unwrap()).unwrap()
        );
        assert_eq!(response["item_errors"], initial["item_errors"]);
    }
}

pub fn tree_edits_repartition_jewels_and_weapon_set_nodes_without_reparsing() {
    init();
    let (normal, sockets) = tree_nodes();
    let (n1, n2) = (normal[0], normal[1]);
    let (s1, s2) = (sockets[0], sockets[1]);
    let jewel = |node: u32| json!({"socket_node": node, "text": JEWEL});
    let mut request = json!({
        "character": {"level": 70, "class_name": "Witch"},
        "allocated_nodes": [n1, n2, s1],
        "attribute_choices": { (n1.to_string()): "str" },
        "items": [{"slot":"ring1","text": RING}],
        "jewels": [jewel(s1), jewel(s2)],
        "weapon_swap": {"active":1, "alternate_items":[], "exclusive_nodes":[[n1],[]]},
        "socket_groups": [],
        "breakdowns": []
    });
    let after_start = {
        let (revision, initial) = start(&request.to_string()).unwrap();
        assert_eq!(parsed(&initial), full(&request));
        revision
    };
    let mut revision = after_start;
    let _after_start = ITEM_PARSE_CALLS.get();

    // Drop the active socket s1 (its jewel deactivates), pick up s2 (its
    // jewel activates), in the same patch as the allocation change.
    let nodes = [n2, s2];
    let input = json!({"op":"tree", "allocated_nodes": nodes});
    let before = ITEM_PARSE_CALLS.get();
    let (next, response) = patch(revision, &input.to_string()).unwrap();
    assert_ne!(next, revision);
    revision = next;
    assert_eq!(
        ITEM_PARSE_CALLS.get() - before,
        0,
        "tree edits parse no items"
    );
    request["allocated_nodes"] = json!(nodes);
    assert_eq!(parsed(&response), full(&request));

    // Attribute choices alone.
    let input = json!({"op":"tree", "attribute_choices": { (n2.to_string()): "dex" }});
    let before = ITEM_PARSE_CALLS.get();
    let (next, response) = patch(revision, &input.to_string()).unwrap();
    revision = next;
    assert_eq!(ITEM_PARSE_CALLS.get() - before, 0);
    request["attribute_choices"] = json!({ (n2.to_string()): "dex" });
    assert_eq!(parsed(&response), full(&request));

    // Both together.
    let nodes = [n1, n2, s1, s2];
    let input = json!({"op":"tree", "allocated_nodes": nodes, "attribute_choices": {}});
    let before = ITEM_PARSE_CALLS.get();
    let (_, response) = patch(revision, &input.to_string()).unwrap();
    assert_eq!(ITEM_PARSE_CALLS.get() - before, 0);
    request["allocated_nodes"] = json!(nodes);
    request["attribute_choices"] = json!({});
    assert_eq!(parsed(&response), full(&request));
}

pub fn skill_edits_update_groups_main_selection_and_full_dps_atomically() {
    init();
    let source = r#"<PathOfBuilding2><Build level="70" className="Witch" mainSocketGroup="2"/><Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" quality="0" enabled="true"/></Skill><Skill enabled="true"><Gem skillId="IceShotPlayer" level="20" quality="0" enabled="true"/></Skill></Skills><Items activeItemSet="1"><ItemSet id="1"/></Items></PathOfBuilding2>"#;
    let code = pobr_build::encode_pob_code(source).unwrap();
    let fireball =
        json!({"enabled": true, "skill_id": "FireballPlayer", "level": 20, "quality": 0});
    let ice_shot = json!({"enabled": true, "skill_id": "IceShotPlayer", "level": 20, "quality": 0});
    let mut request = json!({
        "pob_code": code,
        "full_dps": true,
        "breakdowns": []
    });
    let after_start = {
        let (revision, initial) = start(&request.to_string()).unwrap();
        assert_eq!(parsed(&initial), full(&request));
        revision
    };
    let mut revision = after_start;
    let _after_start = ITEM_PARSE_CALLS.get();

    // Wholesale skill replacement with a main-group selection.
    let groups = json!([
        {"enabled": true, "gems": [ice_shot.clone()]},
        {"enabled": true, "include_in_full_dps": true, "gems": [fireball.clone()]},
    ]);
    let input = json!({"op":"skills", "socket_groups": groups, "main_socket_group": 1});
    let before = ITEM_PARSE_CALLS.get();
    let (next, response) = patch(revision, &input.to_string()).unwrap();
    revision = next;
    assert_eq!(ITEM_PARSE_CALLS.get() - before, 0);
    request["socket_groups"] = groups;
    request["main_socket_group"] = json!(1);
    let enabled_resp = parsed(&response);
    assert_eq!(enabled_resp, full(&request));
    assert!(
        enabled_resp["full_dps"]["dps"].as_f64().unwrap() > 0.0,
        "enabled group must contribute to full_dps: {enabled_resp}"
    );

    // Toggling `enabled` in `apply_patch` while `full_dps: true` must immediately
    // update `full_dps` during Phase 2 instead of zipping stale `request.socket_groups`.
    let disabled_groups = json!([
        {"enabled": true, "gems": [ice_shot.clone()]},
        {"enabled": false, "include_in_full_dps": true, "gems": [fireball.clone()]},
    ]);
    let input = json!({"op":"skills", "socket_groups": disabled_groups});
    let (next, response) = patch(revision, &input.to_string()).unwrap();
    revision = next;
    request["socket_groups"] = disabled_groups;
    let disabled_resp = parsed(&response);
    assert_eq!(disabled_resp, full(&request));
    assert_eq!(
        disabled_resp["full_dps"]["dps"].as_f64().unwrap(),
        0.0,
        "disabling the only Full DPS group must drop full_dps immediately"
    );

    // Re-enabling restores Full DPS immediately too.
    let reenabled_groups = json!([
        {"enabled": true, "gems": [ice_shot]},
        {"enabled": true, "include_in_full_dps": true, "gems": [fireball]},
    ]);
    let input = json!({"op":"skills", "socket_groups": reenabled_groups});
    let (next, response) = patch(revision, &input.to_string()).unwrap();
    revision = next;
    request["socket_groups"] = reenabled_groups;
    assert_eq!(parsed(&response), full(&request));

    // Overflowing `main_socket_group` returns `bad_request` without mutating session state.
    let overflow_input = json!({"op":"skills", "main_socket_group": usize::MAX});
    let err = apply_build_patch_json(revision, &overflow_input.to_string()).unwrap_err();
    let err_json: Value = serde_json::from_str(&err).unwrap();
    assert_eq!(err_json["code"], "bad_request");

    // Null restores the imported build's selection (mainSocketGroup="2").
    let input = json!({"op":"skills", "main_socket_group": null});
    let before = ITEM_PARSE_CALLS.get();
    let (next, response) = patch(revision, &input.to_string()).unwrap();
    revision = next;
    assert_eq!(ITEM_PARSE_CALLS.get() - before, 0);
    request.as_object_mut().unwrap().remove("main_socket_group");
    assert_eq!(parsed(&response), full(&request));

    // Dropping the Full DPS roll-up through the same patch lane.
    let input = json!({"op":"skills", "full_dps": false});
    let before = ITEM_PARSE_CALLS.get();
    let (_, response) = patch(revision, &input.to_string()).unwrap();
    assert_eq!(ITEM_PARSE_CALLS.get() - before, 0);
    request["full_dps"] = json!(false);
    assert_eq!(parsed(&response), full(&request));
}

pub fn multi_slot_equipment_and_weapon_swap_parse_only_changed_rows() {
    init();
    let bow_a = "Rarity: RARE\nBow A\nCrude Bow\nImplicits: 0\nAdds 10 to 20 Physical Damage";
    let bow_b = "Rarity: RARE\nBow B\nCrude Bow\nImplicits: 0\nAdds 30 to 60 Physical Damage";
    let ring = |text: &str| json!({"slot":"ring1","text": text});
    let weapon = |text: &str| json!({"slot":"weapon1","text": text});
    let mut request = json!({
        "character": {"level": 70, "class_name": "Ranger"},
        "items": [weapon(bow_a), ring(RING), {"slot":"ring2","text":""}],
        "weapon_swap": {"active":1, "alternate_items":[weapon(bow_b)], "exclusive_nodes":[[],[]]},
        "breakdowns": []
    });
    let after_start = {
        let (revision, initial) = start(&request.to_string()).unwrap();
        assert_eq!(parsed(&initial), full(&request));
        revision
    };
    let mut revision = after_start;
    let _after_start = ITEM_PARSE_CALLS.get();

    // Switch weapon sets: the two bows cross positions (each text changed in
    // place), the ring rows carry over unchanged and parse zero times.
    let swap_items = json!([weapon(bow_b), ring(RING), {"slot":"ring2","text":""}]);
    let swap_alternate = json!([weapon(bow_a)]);
    let input = json!({
        "op":"equipment", "active": 2,
        "items": swap_items,
        "alternate_items": swap_alternate,
        "exclusive_nodes": [[],[]]
    });
    let before = ITEM_PARSE_CALLS.get();
    let (next, response) = patch(revision, &input.to_string()).unwrap();
    revision = next;
    assert_eq!(
        ITEM_PARSE_CALLS.get() - before,
        2,
        "only the two crossed weapon rows parse again"
    );
    request["items"] = swap_items;
    request["weapon_swap"]["active"] = json!(2);
    request["weapon_swap"]["alternate_items"] = swap_alternate;
    assert_eq!(parsed(&response), full(&request));

    // Editing one ring among several rows parses exactly one item.
    let heavier = "Rarity: RARE\nHeavier Ring\nSapphire Ring\nImplicits: 0\n+90 to maximum Life";
    let edited_items = json!([weapon(bow_b), ring(heavier), {"slot":"ring2","text":""}]);
    let input = json!({"op":"equipment", "items": edited_items});
    let before = ITEM_PARSE_CALLS.get();
    let (next, response) = patch(revision, &input.to_string()).unwrap();
    revision = next;
    assert_eq!(ITEM_PARSE_CALLS.get() - before, 1);
    request["items"] = edited_items;
    assert_eq!(parsed(&response), full(&request));

    // Rows with omitted text reuse retention; a pure reorder parses nothing.
    let reordered = json!([
        {"slot":"ring2"}, {"slot":"ring1"}, {"slot":"weapon1"}
    ]);
    let input = json!({"op":"equipment", "items": reordered});
    let before = ITEM_PARSE_CALLS.get();
    let (next, response) = patch(revision, &input.to_string()).unwrap();
    revision = next;
    assert_eq!(ITEM_PARSE_CALLS.get() - before, 0);
    request["items"] = json!([
        {"slot":"ring2","text":""}, ring(heavier), weapon(bow_b)
    ]);
    assert_eq!(parsed(&response), full(&request));

    // A row without text and without retention is a client bug.
    let bad = json!({"op":"equipment", "items": [{"slot":"amulet"}]});
    assert!(patch(revision, &bad.to_string()).is_err());
    // An out-of-range weapon swap active is rejected before any mutation.
    let bad = json!({"op":"equipment", "active": 4});
    assert!(patch(revision, &bad.to_string()).is_err());
}

pub fn character_custom_mods_and_calc_options_restore_defaults() {
    init();
    let source = r#"<PathOfBuilding2><Build level="70" className="Witch" ascendClassName="Infernalist"/><Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" quality="0" enabled="true"/></Skill></Skills><Items activeItemSet="1"><ItemSet id="1"/></Items></PathOfBuilding2>"#;
    let code = pobr_build::encode_pob_code(source).unwrap();
    let mut request = json!({
        "pob_code": code,
        "breakdowns": []
    });
    let (mut revision, initial) = start(&request.to_string()).unwrap();
    assert_eq!(parsed(&initial), full(&request));
    let _after_start = ITEM_PARSE_CALLS.get();
    let zero_parse = |revision: &mut u32, input: Value, request: &mut Value| -> Value {
        let before = ITEM_PARSE_CALLS.get();
        let (next, response) = patch(*revision, &input.to_string()).unwrap();
        *revision = next;
        assert_eq!(ITEM_PARSE_CALLS.get() - before, 0);
        assert_eq!(parsed(&response), full(request));
        parsed(&response)
    };

    // Partial single-field Character patches preserve earlier fields across
    // edits, an empty patch is a no-op, and explicit nulls restore the baseline.
    let mut leveled = request.clone();
    leveled["character"] = json!({"level": 90});
    zero_parse(
        &mut revision,
        json!({"op":"character", "level": 90}),
        &mut leveled,
    );
    let mut reascended = leveled.clone();
    reascended["character"] = json!({"level": 90, "ascendancy_name": "Blood Mage"});
    zero_parse(
        &mut revision,
        json!({"op":"character", "ascendancy_name": "Blood Mage"}),
        &mut reascended,
    );
    // An omitted-fields Character patch leaves both level and ascendancy intact.
    zero_parse(&mut revision, json!({"op":"character"}), &mut reascended);
    // Explicit null restores the imported identity entirely.
    zero_parse(
        &mut revision,
        json!({"op":"character", "level": null, "class_name": null, "ascendancy_name": null}),
        &mut request,
    );

    // Custom modifier blocks replace, then null restores the imported inputs.
    let blocks = json!([{"title": "test", "enabled": true, "text": "+200 to maximum Life"}]);
    let mut with_blocks = request.clone();
    with_blocks["custom_modifier_blocks"] = blocks.clone();
    zero_parse(
        &mut revision,
        json!({"op":"custom_modifier_blocks", "blocks": blocks}),
        &mut with_blocks,
    );
    zero_parse(
        &mut revision,
        json!({"op":"custom_modifier_blocks", "blocks": null}),
        &mut request,
    );

    // Calculation options reset to defaults on explicit null.
    let mut effective = request.clone();
    effective["mode_effective"] = json!(false);
    zero_parse(
        &mut revision,
        json!({"op":"calc_options", "mode_effective": false}),
        &mut effective,
    );
    zero_parse(
        &mut revision,
        json!({"op":"calc_options", "mode_effective": null}),
        &mut request,
    );
    let mut tiered = request.clone();
    tiered["enemy_tier"] = json!("pinnacle");
    zero_parse(
        &mut revision,
        json!({"op":"calc_options", "enemy_tier": "pinnacle"}),
        &mut tiered,
    );
    zero_parse(
        &mut revision,
        json!({"op":"calc_options", "enemy_tier": null}),
        &mut request,
    );
}

pub fn flask_active_toggles_repartition_in_input_order_without_reparsing() {
    init();
    let life_flask =
        "Rarity: NORMAL\nUltimate Life Flask\nImplicits: 0\n+40% to Fire Resistance during effect";
    let mana_flask = "Rarity: NORMAL\nUltimate Mana Flask\nImplicits: 0";
    let charm = "Rarity: NORMAL\nRuby Charm\nImplicits: 0";
    let flasks = json!([
        {"slot":"Flask 1","text": life_flask, "active": false},
        {"slot":"Flask 2","text": mana_flask, "active": true},
        {"slot":"Charm 1","text": charm, "active": true},
    ]);
    let mut request = json!({
        "character": {"level": 80, "class_name": "Huntress"},
        "items": [],
        "flasks": flasks,
        "breakdowns": []
    });
    let (mut revision, initial) = start(&request.to_string()).unwrap();
    assert_eq!(parsed(&initial), full(&request));
    let initial_parsed = parsed(&initial);

    // Toggle Flask 1 on and Charm 1 off; the input order is the flask list's.
    let input = json!({"op":"flask_active", "slots": [
        {"slot":"Flask 1","active": true},
        {"slot":"Flask 2","active": true},
        {"slot":"Charm 1","active": false},
    ]});
    let before = ITEM_PARSE_CALLS.get();
    let (next, response) = patch(revision, &input.to_string()).unwrap();
    revision = next;
    assert_eq!(ITEM_PARSE_CALLS.get() - before, 0);
    for flask in request["flasks"].as_array_mut().unwrap() {
        let active = flask["slot"] != "Charm 1";
        flask["active"] = json!(active);
    }
    let expected = full(&request);
    assert_eq!(parsed(&response), expected);
    // The toggle actually changes the outcome for at least one stat row.
    assert_ne!(parsed(&response), initial_parsed);

    // An unknown or unparsed slot is rejected before mutating anything.
    let bad = json!({"op":"flask_active", "slots": [{"slot":"Flask 3","active": true}]});
    assert!(patch(revision, &bad.to_string()).is_err());
}

pub fn failed_calc_options_render_rolls_back_request_inputs_and_revision() {
    init();
    let request = json!({
        "character": {"level": 70, "class_name": "Witch"},
        "items": [{"slot":"ring1","text": RING}],
        "full_dps": true,
        "breakdowns": []
    });
    let (revision, initial) = start(&request.to_string()).unwrap();
    let initial = parsed(&initial);
    // An unknown enemy tier fails inside the calculation options: the patch
    // must not commit the request mutation or the revision.
    let bad = json!({"op":"calc_options", "enemy_tier": "demigod"});
    let error = patch(revision, &bad.to_string()).unwrap_err();
    assert!(
        format!("{error:?}").contains("unknown enemy_tier"),
        "{error:?}"
    );
    let (next, after) = patch(
        revision,
        r#"{"op":"config_input","key":"conditionMoving","value":null}"#,
    )
    .unwrap();
    assert_eq!(parsed(&after), initial);
    // A valid calc-options patch still commits on the same revision chain.
    let mut tiered = request.clone();
    tiered["enemy_tier"] = json!("pinnacle");
    let (_, after) = patch(
        next,
        &json!({"op":"calc_options", "enemy_tier": "pinnacle"}).to_string(),
    )
    .unwrap();
    assert_eq!(parsed(&after), full(&tiered));
}

pub fn weapon_swap_compound_issues_retention_and_flask_pruning_stay_consistent() {
    init();
    let zombie_wand = "Rarity: RARE\nGhost Wand\nWithered Wand\nImplicits: 0\nGrants Skill: Level 10 Raise Zombie";
    let plain_wand = "Rarity: RARE\nPlain Wand\nWithered Wand\nImplicits: 0\n+20 to maximum Mana";
    let mut request = json!({
        "character": {"level": 70, "class_name": "Witch"},
        "items": [
            {"slot":"weapon1", "text": plain_wand},
            {"slot":"ring1", "text": RING},
            {"slot":"ring2", "text": RING}
        ],
        "weapon_swap": {
            "active": 1,
            "alternate_items": [{"slot":"weapon1", "text": zombie_wand}],
            "exclusive_nodes": [[], []]
        },
        "flasks": [
            {"slot":"Flask 1", "text":"Rarity: NORMAL\nUltimate Life Flask\nImplicits: 0", "active": true},
            {"slot":"Charm 1", "text":"Rarity: NORMAL\nRuby Charm\nImplicits: 0", "active": true}
        ],
        "breakdowns": []
    });
    let mut active_zombie_request = request.clone();
    active_zombie_request["items"][0]["text"] = json!(zombie_wand);
    active_zombie_request["weapon_swap"]["active"] = json!(2);
    active_zombie_request["weapon_swap"]["alternate_items"] =
        json!([{"slot":"weapon1", "text": plain_wand}]);
    let active_zombie = full(&active_zombie_request);
    assert!(
        !active_zombie["minions"].as_array().unwrap().is_empty(),
        "zombie wand must grant Raise Zombie when equipped in the active set"
    );

    let (mut revision, initial) = start(&request.to_string()).unwrap();
    let initial = parsed(&initial);
    assert_eq!(initial, full(&request));

    // 1a. Switch to Weapon Set 2 without changing alternate_items: the stored
    // alternate weapon must re-key from Second to First so it does not stay
    // active in Set 2 as a ghost granted skill.
    let (next, response) = patch(
        revision,
        &json!({"op": "equipment", "active": 2}).to_string(),
    )
    .unwrap();
    revision = next;
    request["weapon_swap"]["active"] = json!(2);
    let swapped_omitted = parsed(&response);
    assert_eq!(swapped_omitted, full(&request));
    assert!(
        swapped_omitted["minions"].as_array().unwrap().is_empty(),
        "re-keyed alternate wand must not stay active as a ghost minion in Set 2: {:?}",
        swapped_omitted["minions"]
    );

    // 1b. Switch back to Weapon Set 1 and replace the granting wand with a plain wand:
    // inactive_weapons[First] must be removed so no ghost granted skill survives.
    let swap_items = json!([
        {"slot":"weapon1", "text": plain_wand},
        {"slot":"ring1", "text": RING},
        {"slot":"ring2", "text": RING}
    ]);
    let swap_alt = json!([{"slot":"weapon1", "text": plain_wand}]);
    let swap_patch = json!({
        "op": "equipment",
        "active": 1,
        "items": swap_items,
        "alternate_items": swap_alt,
        "exclusive_nodes": [[], []]
    });
    let (next, response) = patch(revision, &swap_patch.to_string()).unwrap();
    revision = next;
    request["items"] = swap_items;
    request["weapon_swap"]["active"] = json!(1);
    request["weapon_swap"]["alternate_items"] = swap_alt;
    let swapped = parsed(&response);
    assert_eq!(swapped, full(&request));
    assert!(
        swapped["minions"].as_array().unwrap().is_empty(),
        "replaced set 1 wand must not keep granting Raise Zombie: {:?}",
        swapped["minions"]
    );

    // 2. Compound patch with two EquipmentSlot errors keeps both SlotIssues in order.
    let compound = json!({
        "op": "compound",
        "patches": [
            {"op":"equipment_slot", "target":"active", "slot":"ring1", "text":"", "index": 1},
            {"op":"equipment_slot", "target":"active", "slot":"ring2", "text":"", "index": 2}
        ]
    });
    let (next, response) = patch(revision, &compound.to_string()).unwrap();
    revision = next;
    request["items"] = json!([
        {"slot":"weapon1", "text": plain_wand},
        {"slot":"ring1", "text": ""},
        {"slot":"ring2", "text": ""}
    ]);
    let compounded = parsed(&response);
    assert_eq!(compounded, full(&request));
    let error_slots: Vec<&str> = compounded["item_errors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["slot"].as_str().unwrap())
        .collect();
    assert_eq!(error_slots, vec!["ring1", "ring2"]);

    // 3. Wholesale Equipment removing ring1 must prune retention so omitting text
    // for ring1 later fails instead of resurrecting the unequipped item.
    let pruned_items = json!([
        {"slot":"weapon1", "text": plain_wand},
        {"slot":"ring2", "text": RING}
    ]);
    let (next, response) = patch(
        revision,
        &json!({"op":"equipment", "items": pruned_items}).to_string(),
    )
    .unwrap();
    revision = next;
    request["items"] = pruned_items;
    assert_eq!(parsed(&response), full(&request));
    assert!(
        patch(
            revision,
            &json!({"op":"equipment", "items": [{"slot":"weapon1"}, {"slot":"ring1"}]}).to_string()
        )
        .is_err(),
        "unequipped ring1 must not be resurrected from stale retention"
    );

    // 4. FlaskActive rejects duplicate slots and prunes omitted flasks so
    // re-referencing an unequipped flask returns an error instead of ignoring it.
    let dup_flask = json!({
        "op": "flask_active",
        "slots": [
            {"slot":"Flask 1", "active": true},
            {"slot":"Flask 1", "active": true}
        ]
    });
    assert!(patch(revision, &dup_flask.to_string()).is_err());

    let drop_charm = json!({
        "op": "flask_active",
        "slots": [{"slot":"Flask 1", "active": false}]
    });
    let (next, response) = patch(revision, &drop_charm.to_string()).unwrap();
    revision = next;
    request["flasks"] = json!([
        {"slot":"Flask 1", "text":"Rarity: NORMAL\nUltimate Life Flask\nImplicits: 0", "active": false}
    ]);
    assert_eq!(parsed(&response), full(&request));

    let revive_charm = json!({
        "op": "flask_active",
        "slots": [
            {"slot":"Flask 1", "active": false},
            {"slot":"Charm 1", "active": true}
        ]
    });
    assert!(
        patch(revision, &revive_charm.to_string()).is_err(),
        "omitted Charm 1 must be pruned from edit.flasks"
    );

    // 5. Full DPS parity on active-only weapon swap: omitting `alternate_items`
    // keeps the positional alternate weapon in `inactive_weapons[First]` so a
    // Set-1-bound Full DPS skill matches one-shot `calculate_build_json`.
    let mega_wand =
        "Rarity: RARE\nMega Wand\nWithered Wand\nImplicits: 0\n500% increased Spell Damage";
    let mut full_dps_req = json!({
        "character": {"level": 70, "class_name": "Witch"},
        "full_dps": true,
        "items": [{"slot": "weapon1", "text": plain_wand}],
        "weapon_swap": {
            "active": 1,
            "alternate_items": [{"slot": "weapon1", "text": mega_wand}],
            "exclusive_nodes": [[], []]
        },
        "socket_groups": [{
            "enabled": true,
            "include_in_full_dps": true,
            "weapon_set": 1,
            "gems": [{"enabled": true, "skill_id": "FireballPlayer", "level": 20, "quality": 0}]
        }],
        "breakdowns": []
    });
    let (fd_rev, fd_initial) = start(&full_dps_req.to_string()).unwrap();
    let fd_initial = parsed(&fd_initial);
    assert_eq!(fd_initial, full(&full_dps_req));
    let (_, fd_swapped) =
        patch(fd_rev, &json!({"op": "equipment", "active": 2}).to_string()).unwrap();
    full_dps_req["weapon_swap"]["active"] = json!(2);
    let fd_swapped = parsed(&fd_swapped);
    assert_eq!(fd_swapped, full(&full_dps_req));
    assert!(
        fd_swapped["full_dps"]["dps"].as_f64().unwrap()
            > fd_initial["full_dps"]["dps"].as_f64().unwrap() * 2.0,
        "Set-1 Full DPS skill must see re-keyed alternate_items (Mega Wand) in inactive_weapons[First]"
    );
}
