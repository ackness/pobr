//! Integration test for generic variant evaluation (a current reference build):
//! the gem/mod-text/equipment/node channels, plus single-variant error
//! isolation, plus the include_baseline toggle.

#[path = "support/current_builds.rs"]
mod current_builds;

use pobr_gamedata::repo_data_root;
use serde_json::{Value, json};

fn setup() -> String {
    let dir = repo_data_root().join(pobr_gamedata::data_version());
    pobr_wasm::init_data_from_dir(dir.to_str().unwrap()).expect("init data");
    current_builds::code(current_builds::FROST_BOMB)
}

#[test]
fn evaluates_all_mutation_channels_and_isolates_errors() {
    let code = setup();
    let build: Value =
        serde_json::from_str(&pobr_wasm::decode_build_json(&code).expect("decode")).unwrap();
    let group_index = build["main_socket_group"].as_u64().unwrap_or(0) as usize;

    // Candidate support gem: pick one from the catalog that's not already in the main group.
    let in_group: Vec<String> = build["socket_groups"][group_index]["gems"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| g["skill_id"].as_str().unwrap().to_string())
        .collect();
    let catalog: Value =
        serde_json::from_str(&pobr_wasm::gem_catalog_json().expect("catalog")).unwrap();
    let support_id = catalog
        .as_array()
        .unwrap()
        .iter()
        .find(|e| {
            e["is_support"] == true && !in_group.contains(&e["skill_id"].as_str().unwrap().into())
        })
        .expect("a support outside the group")["skill_id"]
        .clone();

    let request = json!({
        "request": { "pob_code": code },
        "stats": ["TotalDPS", "Life", "ManaCost", "ActionRate"],
        "variants": [
            // 0: the gem channel.
            { "label": "gem", "add_gems": { "group_index": group_index,
                "gems": [{ "skill_id": support_id, "level": 1, "quality": 0 }] } },
            // 1: the mod-text catch-all channel.
            { "label": "mod", "extra_modifiers": ["+100 to maximum Life"] },
            // 2: the equipment channel (unequip the helmet).
            { "label": "unequip", "set_items": [{ "slot": "helmet", "text": "" }] },
            // 3: invalid equipment text -> a single-variant error, without taking down the whole batch.
            { "label": "bad", "set_items": [{ "slot": "helmet", "text": "???" }] },
        ],
    });
    let out = pobr_wasm::optimize_variants_json(&request.to_string()).expect("optimize");
    let resp: Value = serde_json::from_str(&out).unwrap();

    let baseline = resp["baseline"].as_object().expect("baseline present");
    let base_life = baseline["Life"].as_f64().unwrap();
    assert!(base_life > 0.0);
    assert!(baseline["TotalDPS"].as_f64().unwrap() > 0.0);

    let variants = resp["variants"].as_array().unwrap();
    assert_eq!(variants.len(), 4);
    // index/label echoed back.
    assert_eq!(variants[0]["index"], 0);
    assert_eq!(variants[1]["label"], "mod");
    // The mod-text channel: +100 base life must raise final Life (>100 when there's an inc multiplier).
    let mod_life = variants[1]["stats"]["Life"].as_f64().unwrap();
    assert!(
        mod_life >= base_life + 100.0,
        "expected Life to rise by >= 100: {base_life} -> {mod_life}"
    );
    // The gem and unequip channels produce normal numbers.
    assert!(variants[0]["stats"]["TotalDPS"].as_f64().unwrap() > 0.0);
    assert!(variants[2]["error"].is_null());
    // Error isolation: only variant 3 carries an error and empty stats.
    assert!(variants[3]["error"].as_str().unwrap().contains("helmet"));
    assert!(variants[3]["stats"].as_object().unwrap().is_empty());

    // include_baseline=false: skips one baseline calculation.
    let no_base = json!({
        "request": { "pob_code": code },
        "stats": ["Life"],
        "variants": [{ "label": "noop" }],
        "include_baseline": false,
    });
    let out = pobr_wasm::optimize_variants_json(&no_base.to_string()).expect("optimize");
    let resp: Value = serde_json::from_str(&out).unwrap();
    assert!(resp["baseline"].is_null());
    // An empty variant = recomputing the baseline, so Life should match the baseline.
    let noop_life = resp["variants"][0]["stats"]["Life"].as_f64().unwrap();
    assert!((noop_life - base_life).abs() < 0.01);
}

#[test]
fn trade_replacements_match_normal_edits_and_keep_socket_gating() {
    setup();
    let request = json!({
        "character": {"class_name": "Witch", "level": 90},
        "allocated_nodes": [7960],
        "config_inputs": {"questInterlude 2Khari CrossingMolten Shrine": false},
        "jewels": [{"socket_node": 7960, "text": "Rarity: RARE\nOld Jewel\nEmerald\n+20 to maximum Life"}],
    });
    let replacements = json!({
        "jewels": [{"socket_node": 7960, "text": "Rarity: RARE\nNew Jewel\nEmerald\n+80 to maximum Life"}],
        "flasks": [{"slot": "Charm 1", "text": "Rarity: MAGIC\nRuby Charm\nRuby Charm"}],
        "socket_groups": [{"enabled": true, "gems": [{"skill_id": "FireballPlayer", "level": 10, "quality": 20}]}],
    });
    let mut edited = request.clone();
    edited
        .as_object_mut()
        .unwrap()
        .extend(replacements.as_object().unwrap().clone());
    let normal: Value =
        serde_json::from_str(&pobr_wasm::calculate_build_json(&edited.to_string()).unwrap())
            .unwrap();
    let output: Value = serde_json::from_str(&pobr_wasm::optimize_variants_json(&json!({
        "request": request, "stats": ["Life", "TotalDPS", "FireResist"],
        "variants": [replacements, {"jewels": [{"socket_node": 7960, "text": "???"}]},
            {"jewels": [{"socket_node": 999999, "text": "Rarity: RARE\nUnused\nEmerald\n+900 to maximum Life"}]}],
    }).to_string()).unwrap()).unwrap();
    assert!(output["variants"][0]["error"].is_null(), "{output}");
    for stat in ["Life", "TotalDPS", "FireResist"] {
        let expected = normal["stats"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == stat)
            .unwrap();
        assert_eq!(
            output["variants"][0]["stats"][stat], expected["value"],
            "{stat}"
        );
    }
    assert!(
        output["variants"][0]["stats"]["Life"].as_f64().unwrap()
            > output["baseline"]["Life"].as_f64().unwrap()
    );
    assert!(output["variants"][1]["error"].is_string());
    assert!(
        output["variants"][2]["stats"]["Life"].as_f64().unwrap()
            < output["baseline"]["Life"].as_f64().unwrap()
    );
}

fn assert_variant_matches_final(base: &Value, variant: Value, final_request: &Value) -> Value {
    let output: Value = serde_json::from_str(
        &pobr_wasm::optimize_variants_json(
            &json!({
                "request": base,
                "stats": ["Life", "Mana"],
                "variants": [variant],
            })
            .to_string(),
        )
        .unwrap(),
    )
    .unwrap();
    let row = &output["variants"][0];
    assert!(row["error"].is_null(), "{output}");
    let final_calc: Value =
        serde_json::from_str(&pobr_wasm::calculate_build_json(&final_request.to_string()).unwrap())
            .unwrap();
    for stat in ["Life", "Mana"] {
        let expected = final_calc["stats"]
            .as_array()
            .unwrap()
            .iter()
            .find(|value| value["id"] == stat)
            .unwrap();
        assert_eq!(row["stats"][stat], expected["value"], "{stat}: {output}");
    }
    assert_eq!(row["unsupported"], final_calc["unsupported_modifiers"]);
    row.clone()
}

#[test]
fn socket_jewel_variants_use_the_final_allocation() {
    setup();
    let radius = "Rarity: RARE\nRadius Test\nTime-Lost Ruby\nRadius: Small\nImplicits: 0\n+50 to maximum Life\nSmall Passive Skills in Radius also grant +10 to maximum Mana";
    let upgraded = radius.replace("+50 to maximum Life", "+80 to maximum Life");
    let inactive = json!({
        "character": {"class_name": "Witch", "level": 80},
        "allocated_nodes": [15855],
        "jewels": [{"socket_node": 2491, "text": radius}],
    });
    let mut activated = inactive.clone();
    activated["allocated_nodes"] = json!([15855, 2491]);
    let gained =
        assert_variant_matches_final(&inactive, json!({"allocate_nodes": [2491]}), &activated);
    assert!(gained["stats"]["Life"].as_f64().unwrap() > 0.0);

    let mut replaced = activated.clone();
    replaced["jewels"] = json!([{"socket_node": 2491, "text": upgraded}]);
    let replacement = assert_variant_matches_final(
        &inactive,
        json!({
            "allocate_nodes": [2491], "jewels": replaced["jewels"],
        }),
        &replaced,
    );
    assert!(
        replacement["stats"]["Life"].as_f64().unwrap() > gained["stats"]["Life"].as_f64().unwrap()
    );

    let mut refunded = activated.clone();
    refunded["allocated_nodes"] = json!([15855]);
    let lost =
        assert_variant_matches_final(&activated, json!({"deallocate_nodes": [2491]}), &refunded);
    assert!(lost["stats"]["Life"].as_f64().unwrap() < gained["stats"]["Life"].as_f64().unwrap());
    assert!(lost["stats"]["Mana"].as_f64().unwrap() < gained["stats"]["Mana"].as_f64().unwrap());

    let mut removed = activated.clone();
    removed["jewels"] = json!([]);
    let taken_out = assert_variant_matches_final(&activated, json!({"jewels": []}), &removed);
    assert_eq!(taken_out["stats"], lost["stats"]);

    let plain = json!({
        "character": {"class_name": "Witch", "level": 80},
        "allocated_nodes": [7960],
        "jewels": [{"socket_node": 7960,
            "text": "Rarity: RARE\nPlain Jewel\nEmerald\nImplicits: 0\n+70 to maximum Life"}],
    });
    let mut plain_refunded = plain.clone();
    plain_refunded["allocated_nodes"] = json!([]);
    let plain_lost =
        assert_variant_matches_final(&plain, json!({"deallocate_nodes": [7960]}), &plain_refunded);
    let plain_base: Value =
        serde_json::from_str(&pobr_wasm::calculate_build_json(&plain.to_string()).unwrap())
            .unwrap();
    let plain_base_life = plain_base["stats"]
        .as_array()
        .unwrap()
        .iter()
        .find(|value| value["id"] == "Life")
        .unwrap()["value"]
        .as_f64()
        .unwrap();
    assert!(plain_lost["stats"]["Life"].as_f64().unwrap() < plain_base_life);
}

#[test]
fn repeated_node_in_one_variant_is_allocated_once() {
    setup();
    let base = json!({
        "character": {"class_name": "Witch", "level": 80},
        "allocated_nodes": [],
    });
    let mut final_request = base.clone();
    final_request["allocated_nodes"] = json!([57110]);
    assert_variant_matches_final(
        &base,
        json!({"allocate_nodes": [57110, 57110]}),
        &final_request,
    );
}

#[test]
fn imported_socket_edits_preserve_itemset_jewels_and_shared_item_ids() {
    setup();
    for shared in [false, true] {
        for initially_allocated in [false, true] {
            let nodes = if initially_allocated {
                "2491,15855"
            } else {
                "15855"
            };
            let shared_slot = if shared {
                "<Slot name=\"Jewel 1\" itemId=\"1\"/>"
            } else {
                ""
            };
            let xml = format!(
                r#"<PathOfBuilding2><Build level="80" className="Witch"/>
                <Tree activeSpec="1"><Spec nodes="{nodes}"><Sockets>
                <Socket nodeId="2491" itemId="1"/></Sockets></Spec></Tree>
                <Items activeItemSet="1">
                <Item id="1">Rarity: RARE
Radius Test
Time-Lost Ruby
Radius: Small
Implicits: 0
+50 to maximum Life
Small Passive Skills in Radius also grant +10 to maximum Mana</Item>
                <Item id="2">Rarity: MAGIC
Ruby
Implicits: 0
+40 to maximum Life</Item>
                <ItemSet id="1">{shared_slot}<Slot name="Jewel 2" itemId="2"/></ItemSet>
                </Items></PathOfBuilding2>"#
            );
            let code = pobr_build::encode_pob_code(&xml).unwrap();
            let base = json!({"pob_code": code});
            let mut final_request = base.clone();
            let variant = if initially_allocated {
                final_request["allocated_nodes"] = json!([15855]);
                json!({"deallocate_nodes": [2491]})
            } else {
                final_request["allocated_nodes"] = json!([15855, 2491]);
                json!({"allocate_nodes": [2491]})
            };
            let row = assert_variant_matches_final(&base, variant, &final_request);
            let base_calc: Value =
                serde_json::from_str(&pobr_wasm::calculate_build_json(&base.to_string()).unwrap())
                    .unwrap();
            let base_mana = base_calc["stats"]
                .as_array()
                .unwrap()
                .iter()
                .find(|value| value["id"] == "Mana")
                .unwrap()["value"]
                .as_f64()
                .unwrap();
            let final_mana = row["stats"]["Mana"].as_f64().unwrap();
            assert_eq!(
                final_mana > base_mana,
                !initially_allocated,
                "shared={shared}"
            );
            let base_life = base_calc["stats"]
                .as_array()
                .unwrap()
                .iter()
                .find(|value| value["id"] == "Life")
                .unwrap()["value"]
                .as_f64()
                .unwrap();
            let final_life = row["stats"]["Life"].as_f64().unwrap();
            if shared {
                assert_eq!(final_life, base_life, "shared item ID must remain active");
            } else {
                assert_eq!(final_life > base_life, !initially_allocated);
            }
        }
    }
}

#[test]
fn what_if_endpoints_evaluate_full_dps_and_legacy_full_dps_enabled() {
    setup();
    let request = json!({
        "character": { "class_name": "Witch", "level": 90 },
        "allocated_nodes": [54447],
        "full_dps": true,
        "socket_groups": [
            {
                "enabled": true,
                "include_in_full_dps": true,
                "gems": [{ "skill_id": "SummonSkeletalSnipersPlayer", "level": 20, "count": 5.0 }]
            },
            {
                "enabled": true,
                "include_in_full_dps": true,
                "gems": [{ "skill_id": "FireballPlayer", "level": 20 }]
            }
        ],
        "main_socket_group": 0,
    });
    let calc: Value =
        serde_json::from_str(&pobr_wasm::calculate_build_json(&request.to_string()).unwrap())
            .unwrap();
    let expected_full_dps = calc["stats"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == "FullDPS")
        .unwrap()["value"]
        .as_f64()
        .unwrap();
    assert!(expected_full_dps > 0.0);

    // 1. optimizeVariantsJson evaluates FullDPS / FullDotDPS matching calculateBuildJson.
    let variants_resp: Value = serde_json::from_str(
        &pobr_wasm::optimize_variants_json(
            &json!({
                "request": request,
                "stats": ["FullDPS", "FullDotDPS", "MainMinionDPS"],
                "variants": [
                    { "label": "boost_minions", "extra_modifiers": ["Minions deal 100% increased Damage"] }
                ],
            })
            .to_string(),
        )
        .unwrap(),
    )
    .unwrap();
    let base_full = variants_resp["baseline"]["FullDPS"].as_f64().unwrap();
    let boost_full = variants_resp["variants"][0]["stats"]["FullDPS"]
        .as_f64()
        .unwrap();
    assert!((base_full - expected_full_dps).abs() < 1e-6);
    assert!(boost_full > base_full);

    // 2. nodePowerJson measures FullDPS delta on unallocated nodes.
    let node_power: Value = serde_json::from_str(
        &pobr_wasm::node_power_json(
            &json!({
                "request": request,
                "power_stat": "FullDPS",
                "max_depth": 2,
            })
            .to_string(),
        )
        .unwrap(),
    )
    .unwrap();
    assert!((node_power["base"].as_f64().unwrap() - expected_full_dps).abs() < 1e-6);
    assert!(
        node_power["entries"]
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["delta"].as_f64().unwrap() > 0.0),
        "expected at least one positive FullDPS node delta: {node_power}"
    );

    // 3. attributionJson populates baseline.FullDPS and positive socket_group deltas.
    let attribution: Value = serde_json::from_str(
        &pobr_wasm::attribution_json(
            &json!({
                "request": request,
                "fields": ["FullDPS", "MainMinionDPS"],
            })
            .to_string(),
        )
        .unwrap(),
    )
    .unwrap();
    assert!(
        (attribution["baseline"]["FullDPS"].as_f64().unwrap() - expected_full_dps).abs() < 1e-6
    );
    let group_deltas: Vec<f64> = attribution["entries"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["kind"] == "socket_group")
        .map(|e| e["deltas"]["FullDPS"].as_f64().unwrap())
        .collect();
    assert_eq!(group_deltas.len(), 2);
    assert!(
        group_deltas.iter().all(|&d| d > 0.0),
        "both included groups should contribute positive FullDPS delta: {group_deltas:?}"
    );

    // 4. Legacy `full_dps_enabled: true` on a masked inactive weapon-set group matches calculateBuildJson.
    let legacy_request = json!({
        "character": { "class_name": "Witch", "level": 90 },
        "full_dps": true,
        "weapon_swap": { "active": 1, "alternate_items": [], "exclusive_nodes": [[], []] },
        "socket_groups": [
            {
                "enabled": true,
                "weapon_set": 1,
                "include_in_full_dps": true,
                "gems": [{ "skill_id": "FireballPlayer", "level": 20 }]
            },
            {
                "enabled": false,
                "full_dps_enabled": true,
                "weapon_set": 2,
                "include_in_full_dps": true,
                "gems": [{ "skill_id": "SparkPlayer", "level": 20 }]
            }
        ],
    });
    let legacy_calc: Value = serde_json::from_str(
        &pobr_wasm::calculate_build_json(&legacy_request.to_string()).unwrap(),
    )
    .unwrap();
    let legacy_expected = legacy_calc["stats"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == "FullDPS")
        .unwrap()["value"]
        .as_f64()
        .unwrap();
    let legacy_variants: Value = serde_json::from_str(
        &pobr_wasm::optimize_variants_json(
            &json!({
                "request": legacy_request,
                "stats": ["FullDPS"],
                "variants": [{ "label": "noop" }],
            })
            .to_string(),
        )
        .unwrap(),
    )
    .unwrap();
    assert!(
        (legacy_variants["baseline"]["FullDPS"].as_f64().unwrap() - legacy_expected).abs() < 1e-6
    );
    let legacy_attr: Value = serde_json::from_str(
        &pobr_wasm::attribution_json(
            &json!({
                "request": legacy_request,
                "fields": ["FullDPS"],
            })
            .to_string(),
        )
        .unwrap(),
    )
    .unwrap();
    let legacy_group1_delta = legacy_attr["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["kind"] == "socket_group" && e["id"] == "1")
        .expect("legacy full_dps_enabled group should be attributed")["deltas"]["FullDPS"]
        .as_f64()
        .unwrap();
    assert!(legacy_group1_delta > 0.0);
}

#[test]
fn what_if_endpoints_sync_inactive_weapon_set_passives_and_full_dot_dps() {
    setup();
    // 1. Passive allocation on an active weapon set must propagate to shared nodes
    // on inactive weapon sets evaluated by FullDPS in optimizeVariantsJson and nodePowerJson.
    let swap_request = json!({
        "character": { "class_name": "Witch", "level": 90 },
        "allocated_nodes": [54447],
        "full_dps": false,
        "weapon_swap": { "active": 1, "alternate_items": [], "exclusive_nodes": [[], []] },
        "socket_groups": [
            {
                "enabled": true,
                "weapon_set": 2,
                "include_in_full_dps": true,
                "gems": [{ "skill_id": "FireballPlayer", "level": 20 }]
            }
        ],
    });
    let mut calc_base_req = swap_request.clone();
    calc_base_req["full_dps"] = json!(true);
    let calc_base: Value =
        serde_json::from_str(&pobr_wasm::calculate_build_json(&calc_base_req.to_string()).unwrap())
            .unwrap();
    let expected_base = calc_base["stats"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == "FullDPS")
        .unwrap()["value"]
        .as_f64()
        .unwrap();
    let mut calc_with_node_req = calc_base_req;
    calc_with_node_req["allocated_nodes"] = json!([54447, 64379]);
    let calc_with_node: Value = serde_json::from_str(
        &pobr_wasm::calculate_build_json(&calc_with_node_req.to_string()).unwrap(),
    )
    .unwrap();
    let expected_with_node = calc_with_node["stats"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == "FullDPS")
        .unwrap()["value"]
        .as_f64()
        .unwrap();
    assert!(expected_with_node > expected_base);

    let swap_variants: Value = serde_json::from_str(
        &pobr_wasm::optimize_variants_json(
            &json!({
                "request": swap_request,
                "stats": ["FullDPS"],
                "variants": [{ "label": "alloc_64379", "allocate_nodes": [64379] }],
            })
            .to_string(),
        )
        .unwrap(),
    )
    .unwrap();
    assert!((swap_variants["baseline"]["FullDPS"].as_f64().unwrap() - expected_base).abs() < 1e-6);
    assert!(
        (swap_variants["variants"][0]["stats"]["FullDPS"]
            .as_f64()
            .unwrap()
            - expected_with_node)
            .abs()
            < 1e-6
    );

    let swap_power: Value = serde_json::from_str(
        &pobr_wasm::node_power_json(
            &json!({
                "request": swap_request,
                "power_stat": "FullDPS",
                "nodes": [64379],
            })
            .to_string(),
        )
        .unwrap(),
    )
    .unwrap();
    let power_delta = swap_power["entries"][0]["delta"].as_f64().unwrap();
    assert!((power_delta - (expected_with_node - expected_base)).abs() < 1e-6);

    // 2. FullDotDPS is evaluated and responds to DoT modifiers even when request.full_dps is false.
    let dot_request = json!({
        "character": { "class_name": "Witch", "level": 90 },
        "full_dps": false,
        "socket_groups": [
            {
                "enabled": true,
                "include_in_full_dps": true,
                "gems": [{ "skill_id": "EssenceDrainPlayer", "level": 20, "stat_set_index": 2 }]
            }
        ],
    });
    let mut dot_calc_req = dot_request.clone();
    dot_calc_req["full_dps"] = json!(true);
    let dot_calc: Value =
        serde_json::from_str(&pobr_wasm::calculate_build_json(&dot_calc_req.to_string()).unwrap())
            .unwrap();
    let expected_dot = dot_calc["stats"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == "FullDotDPS")
        .unwrap()["value"]
        .as_f64()
        .unwrap();
    assert!(expected_dot > 0.0);

    let dot_variants: Value = serde_json::from_str(
        &pobr_wasm::optimize_variants_json(
            &json!({
                "request": dot_request,
                "stats": ["FullDotDPS"],
                "variants": [
                    { "label": "chaos", "extra_modifiers": ["100% increased Chaos Damage"] }
                ],
            })
            .to_string(),
        )
        .unwrap(),
    )
    .unwrap();
    let base_dot = dot_variants["baseline"]["FullDotDPS"].as_f64().unwrap();
    let boosted_dot = dot_variants["variants"][0]["stats"]["FullDotDPS"]
        .as_f64()
        .unwrap();
    assert!((base_dot - expected_dot).abs() < 1e-6);
    assert!(boosted_dot > base_dot);

    // 3. Imported XML weapon sets without an explicit `weapon_swap` override keep
    // inactive-set exclusive nodes across jewel-socket XML rebuilds and do not leak
    // already-allocated active-set exclusive nodes when re-requested.
    let xml = r#"<PathOfBuilding2>
        <Build level="90" className="Witch"/>
        <Tree activeSpec="1">
            <Spec nodes="54447,4739,64379" treeVersion="1_0">
                <WeaponSet1 nodes="4739"/>
                <WeaponSet2 nodes="64379"/>
            </Spec>
        </Tree>
    </PathOfBuilding2>"#;
    let code = pobr_build::encode_pob_code(xml).unwrap();
    let xml_request = json!({
        "pob_code": code,
        "full_dps": false,
        "socket_groups": [
            {
                "enabled": true,
                "weapon_set": 2,
                "include_in_full_dps": true,
                "gems": [{ "skill_id": "FireballPlayer", "level": 20 }]
            }
        ],
    });
    let xml_variants: Value = serde_json::from_str(
        &pobr_wasm::optimize_variants_json(
            &json!({
                "request": xml_request,
                "stats": ["FullDPS"],
                "variants": [
                    { "label": "alloc_empty_socket", "allocate_nodes": [2491] },
                    { "label": "realloc_set1_exclusive", "allocate_nodes": [4739] },
                ],
            })
            .to_string(),
        )
        .unwrap(),
    )
    .unwrap();
    let xml_base = xml_variants["baseline"]["FullDPS"].as_f64().unwrap();
    let after_socket = xml_variants["variants"][0]["stats"]["FullDPS"]
        .as_f64()
        .unwrap();
    let after_realloc = xml_variants["variants"][1]["stats"]["FullDPS"]
        .as_f64()
        .unwrap();
    assert!(
        xml_base > expected_base,
        "Set 2 exclusive node 64379 should raise XML baseline FullDPS ({xml_base} vs {expected_base})"
    );
    assert!(
        (after_socket - xml_base).abs() < 1e-6,
        "allocating empty socket 2491 must preserve Set 2 exclusive node 64379 ({after_socket} vs {xml_base})"
    );
    assert!(
        (after_realloc - xml_base).abs() < 1e-6,
        "re-allocating already-active Set 1 exclusive node 4739 must not leak onto Set 2 ({after_realloc} vs {xml_base})"
    );
}

#[test]
fn full_dps_variants_isolate_secondary_skill_errors() {
    setup();
    let main =
        json!({"include_in_full_dps": true, "gems":[{"skill_id":"FireballPlayer","level":20}]});
    let broken =
        json!({"include_in_full_dps": true, "gems":[{"skill_id":"UnknownPlayer","level":1}]});
    let result: Value = serde_json::from_str(&pobr_wasm::optimize_variants_json(&json!({
        "request": {"character":{"class_name":"Witch","level":90}, "socket_groups":[main], "main_socket_group":0},
        "stats":["FullDPS"],
        "variants":[{"socket_groups":[main, broken]}, {}]
    }).to_string()).unwrap()).unwrap();
    let rows = &result["variants"];
    assert!(rows[0]["error"].as_str().unwrap().contains("UnknownPlayer"));
    assert_eq!(rows[0]["stats"], json!({}));
    assert!(rows[1]["error"].is_null());
    assert_eq!(rows[1]["stats"], result["baseline"]);
}

fn partial_full_dps_request() -> Value {
    json!({
        "character": {"class_name":"Witch","level":90},
        "allocated_nodes":[54447], "main_socket_group":0, "full_dps":true,
        "socket_groups":[
            {"include_in_full_dps":true,"gems":[{"skill_id":"FireballPlayer","level":20}]},
            {"include_in_full_dps":true,"gems":[{"skill_id":"SparkPlayer","level":20}]},
            {"include_in_full_dps":true,"gems":[{"skill_id":"UnknownPlayer","level":1}]}
        ]
    })
}

#[test]
fn partial_full_dps_variants_reject_only_new_row_errors() {
    setup();
    let request = partial_full_dps_request();
    let mut groups = request["socket_groups"].as_array().unwrap().clone();
    let mut changed = groups.clone();
    changed[2]["gems"][0]["skill_id"] = json!("AnotherUnknownPlayer");
    groups.push(groups[2].clone());
    for include in [true, false] {
        let input = json!({
            "request":request, "stats":["FullDPS"], "include_baseline":include,
            "variants":[{}, {"socket_groups":groups}, {"socket_groups":changed}]
        });
        let result: Value =
            serde_json::from_str(&pobr_wasm::optimize_variants_json(&input.to_string()).unwrap())
                .unwrap();
        let rows = &result["variants"];
        assert!(rows[0]["error"].is_null(), "{rows}");
        assert!(rows[0]["stats"]["FullDPS"].as_f64().unwrap() > 0.0);
        if include {
            assert_eq!(rows[0]["stats"], result["baseline"]);
        } else {
            assert!(result["baseline"].is_null());
        }
        for (index, skill) in [(1, "UnknownPlayer"), (2, "AnotherUnknownPlayer")] {
            assert_eq!(rows[index]["stats"], json!({}));
            assert_eq!(
                rows[index]["error"],
                format!("calculation error: Cannot resolve included effect {skill}")
            );
        }
    }
}

#[test]
fn partial_full_dps_keeps_healthy_groups_available_to_planners() {
    setup();
    let request = partial_full_dps_request();
    let plan = |input: Value| -> Value {
        serde_json::from_str(&pobr_wasm::plan_json(&input.to_string()).unwrap()).unwrap()
    };
    let opt = plan(json!({
        "kind":"optimize_supports", "request":request, "group_index":1,
        "capacity":1, "objective":{"stat":"FullDPS"}
    }));
    let full = opt["baseline"]["FullDPS"].as_f64().unwrap();
    assert!(full > 0.0);
    assert!(opt["plans"][0]["stats"]["FullDPS"].as_f64().unwrap() > full);

    let cmp = plan(json!({
        "kind":"compare_supports", "request":request, "group_index":1,
        "skill_ids":["SupportRapidCastingPlayer"], "damage_stat":"FullDPS"
    }));
    assert_eq!(cmp["baseline"]["stats"]["FullDPS"], full);
    assert!(
        cmp["results"]["SupportRapidCastingPlayer"]["delta"]
            .as_f64()
            .unwrap()
            > 0.0
    );

    let passives = plan(json!({
        "kind":"plan_passives", "request":request, "points":1, "objective":{"stat":"TotalDPS"}
    }));
    assert!(passives["baseline"]["TotalDPS"].as_f64().unwrap() > 0.0);
    assert!(!passives["plans"].as_array().unwrap().is_empty());

    let mut healthy = request.clone();
    healthy["socket_groups"].as_array_mut().unwrap().pop();
    let builds = plan(json!({"kind":"compare_builds", "a":request, "b":healthy, "basis":"own"}));
    let row = builds["stats"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == "FullDPS")
        .unwrap();
    assert_eq!(row["before"], full);
    assert_eq!(row["delta"], 0.0);
}

#[test]
fn full_dps_planners_respect_explicit_allocations_across_xml_weapon_sets() {
    setup();
    for (set, nodes) in [(1, vec![54447, 4739]), (2, vec![54447])] {
        let xml = format!(
            r#"<PathOfBuilding2>
            <Build level="90" className="Witch"/>
            <Tree activeSpec="1"><Spec nodes="54447,4739" treeVersion="1_0">
                <WeaponSet{set} nodes="4739"/>
            </Spec></Tree>
        </PathOfBuilding2>"#
        );
        let request = json!({
            "pob_code": pobr_build::encode_pob_code(&xml).unwrap(),
            "allocated_nodes": nodes,
            "full_dps": true,
            "socket_groups": [{"weapon_set":2, "include_in_full_dps":true, "gems":[{"skill_id":"FireballPlayer","level":20}]}]
        });
        let calc: Value =
            serde_json::from_str(&pobr_wasm::calculate_build_json(&request.to_string()).unwrap())
                .unwrap();
        let full = calc["stats"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == "FullDPS")
            .unwrap()["value"]
            .as_f64()
            .unwrap();
        assert!(full > 0.0);
        let variants: Value = serde_json::from_str(
            &pobr_wasm::optimize_variants_json(
                &json!({
                    "request":request,"stats":["FullDPS"],"variants":[{}]
                })
                .to_string(),
            )
            .unwrap(),
        )
        .unwrap();
        let passives: Value = serde_json::from_str(&pobr_wasm::plan_json(&json!({
            "kind":"plan_passives","request":request,"points":1,"objective":{"stat":"FullDPS"}
        }).to_string()).unwrap()).unwrap();
        for response in [variants, passives] {
            assert_eq!(response["baseline"]["FullDPS"], full, "Set {set}");
        }
    }
}
