//! Host-side tests for `pobr_wasm::plan_json` and `SCHEMA_VERSION == 30`.

#[path = "support/current_builds.rs"]
mod current_builds;

use serde_json::{Value, json};

fn ensure_data() {
    if !pobr_wasm::is_data_ready() {
        let dir = pobr_gamedata::current_data_dir();
        pobr_wasm::init_data_from_dir(dir.to_str().unwrap()).expect("init data");
    }
}

#[test]
fn schema_version_is_30_and_plan_json_validates_errors() {
    assert_eq!(pobr_wasm::SCHEMA_VERSION, 30);
    let err = pobr_wasm::plan_json("{not json").unwrap_err();
    let parsed: Value = serde_json::from_str(&err).expect("ApiError JSON");
    assert_eq!(parsed["code"], "bad_request");
}

#[test]
fn plan_json_executes_planner_operations_via_wasm_host_api() {
    ensure_data();

    // 1. Trade URL builder
    let url_res: Value = serde_json::from_str(
        &pobr_wasm::plan_json(
            &json!({
                "kind": "build_trade_url",
                "league": "Standard",
                "weighted": [{
                    "id": "explicit.stat_3299347043",
                    "line": "+80 to maximum Life",
                    "value": 80.0,
                    "weight": 1.25
                }],
                "options": { "category": "accessory.ring" }
            })
            .to_string(),
        )
        .expect("build_trade_url"),
    )
    .expect("json");
    assert_eq!(url_res["kind"], "build_trade_url");
    assert!(
        url_res["url"]
            .as_str()
            .unwrap()
            .starts_with("https://www.pathofexile.com/trade2/search/poe2/Standard?q=")
    );

    // 2. Craft base text & line editing
    let crafted: Value = serde_json::from_str(
        &pobr_wasm::plan_json(
            &json!({
                "kind": "craft_base_text",
                "base_name": "Ruby Ring",
                "rarity": "RARE",
                "item_level": 80,
                "quality": 0
            })
            .to_string(),
        )
        .expect("craft_base_text"),
    )
    .expect("json");
    assert_eq!(crafted["kind"], "craft_base_text");
    assert!(crafted["text"].as_str().unwrap().contains("Ruby Ring"));

    // 3. Build comparison + config resolution on real reference build
    let code = current_builds::code(current_builds::ICE_SHOT);
    let cmp: Value = serde_json::from_str(
        &pobr_wasm::plan_json(
            &json!({
                "kind": "compare_builds",
                "a": { "pob_code": code, "enemy_tier": "boss" },
                "b": { "pob_code": code, "enemy_tier": "boss", "extra_modifiers": ["+100 to maximum Life"] },
                "basis": "own"
            })
            .to_string(),
        )
        .expect("compare_builds"),
    )
    .expect("json");
    assert_eq!(cmp["kind"], "compare_builds");
    let life_row = cmp["stats"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == "Life")
        .unwrap();
    assert!(life_row["delta"].as_f64().unwrap() >= 100.0);

    let cfg: Value = serde_json::from_str(
        &pobr_wasm::plan_json(
            &json!({
                "kind": "resolve_config",
                "request": { "pob_code": code }
            })
            .to_string(),
        )
        .expect("resolve_config"),
    )
    .expect("json");
    assert_eq!(cfg["kind"], "resolve_config");
    assert_eq!(cfg["enemy_tier"], "pinnacle");
    assert!(!cfg["options"].as_array().unwrap().is_empty());

    // 4. Planner validation errors stay single-layer bad_request (never double-wrapped internal).
    let bad_slot_err = pobr_wasm::plan_json(
        &json!({
            "kind": "trade_weights",
            "request": { "pob_code": code },
            "slot": "Charm 99",
            "max_evaluations": 16
        })
        .to_string(),
    )
    .expect_err("invalid slot should fail");
    let parsed_err: Value = serde_json::from_str(&bad_slot_err).expect("single ApiError JSON");
    assert_eq!(parsed_err["code"], "bad_request");
    assert!(
        !parsed_err["message"]
            .as_str()
            .unwrap_or("")
            .starts_with('{'),
        "error message must not contain double-encoded ApiError JSON: {parsed_err}"
    );
}

#[test]
fn affinity_catalog_build_tags_and_max_stack_variants_work_end_to_end() {
    ensure_data();

    // 1. Static affinity catalog serves all 3 tiers, 19 tags, and 97 affinities.
    let catalog: Value =
        serde_json::from_str(&pobr_wasm::affinity_catalog_json().expect("affinity catalog"))
            .expect("json");
    assert_eq!(catalog["tiers"].as_array().unwrap().len(), 3);
    assert_eq!(catalog["types"].as_array().unwrap().len(), 19);
    assert_eq!(catalog["entries"].as_array().unwrap().len(), 97);

    // 2. Build tag summary counts equipped gear tags and detects socketed Pale Sovereign's Demand.
    let psd_jewel = "Rarity: UNIQUE\nPale Sovereign's Demand\nDiamond\nLimited to: 1\nImplicits: 0\nGrants Lesser Molten Affinity";
    let tagged_req = json!({
        "character": { "level": 90, "class_name": "Warrior" },
        "allocated_nodes": [15438],
        "items": [
            {
                "slot": "ring1",
                "text": "Rarity: RARE\nFire Band\nRuby Ring\nImplicits: 1\n+20% to Fire Resistance\n+15% to Fire Resistance"
            },
            {
                "slot": "ring2",
                "text": "Rarity: RARE\nFlame Loop\nRuby Ring\nImplicits: 1\n+20% to Fire Resistance\n+18% to Fire Resistance"
            }
        ],
        "jewels": [{ "socket_node": 15438, "text": psd_jewel }]
    });
    let tags: Value = serde_json::from_str(
        &pobr_wasm::build_affinity_tags_json(&tagged_req.to_string()).expect("affinity tags"),
    )
    .expect("json");
    assert_eq!(tags["tags"].as_array().unwrap().len(), 19);
    let fire_tag = tags["tags"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["tag"] == "fire")
        .expect("fire tag");
    assert_eq!(
        fire_tag["certain_count"].as_u64().unwrap(),
        2,
        "two fire rings should register 2 fire-tagged items: {fire_tag}"
    );
    assert_eq!(tags["equipped_affinity_sockets"], json!([15438]));

    // 3. VariantInput `affinity_stacks: "max"` unlocks all sequential bonuses even with 0 matching gear.
    let naked_req = json!({
        "character": { "level": 90, "class_name": "Warrior" },
        "allocated_nodes": [15438],
        "jewels": []
    });
    let opt: Value = serde_json::from_str(
        &pobr_wasm::optimize_variants_json(
            &json!({
                "request": naked_req,
                "stats": ["FireResist", "FireResistMax"],
                "variants": [
                    {
                        "label": "equipped_0_items",
                        "jewels": [{ "socket_node": 15438, "text": psd_jewel }]
                    },
                    {
                        "label": "max_stacks",
                        "jewels": [{ "socket_node": 15438, "text": psd_jewel }],
                        "affinity_stacks": "max"
                    }
                ]
            })
            .to_string(),
        )
        .expect("optimize variants"),
    )
    .expect("json");
    let v_eq = &opt["variants"][0];
    let v_max = &opt["variants"][1];
    assert!(v_eq["error"].is_null(), "equipped variant error: {v_eq}");
    assert!(v_max["error"].is_null(), "max variant error: {v_max}");
    assert!(
        v_max["stats"]["FireResist"].as_f64().unwrap()
            > v_eq["stats"]["FireResist"].as_f64().unwrap(),
        "max affinity stacks should unlock Lesser Molten Affinity Fire Resistance: eq={v_eq} max={v_max}"
    );
    assert!(
        v_max["stats"]["FireResistMax"].as_f64().unwrap()
            > v_eq["stats"]["FireResistMax"].as_f64().unwrap(),
        "max affinity stacks should unlock 3rd bonus +1% Max Fire Res: eq={v_eq} max={v_max}"
    );
}
