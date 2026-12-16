//! PoB2 XML bytes and errors at the JSON export boundary.

use serde_json::{Value, json};

fn init() {
    pobr_wasm::init_data_from_dir(&pobr_gamedata::current_data_dir().to_string_lossy()).unwrap();
}

#[test]
fn edit_export_keeps_single_set_xml_bytes() {
    init();
    let game = pobr_gamedata::GameData::new(pobr_gamedata::current_data_dir());
    let tree_version = game.tree_version().unwrap();
    // The golden's synthetic label is a parameter. Compare all output bytes
    // with the active tree version substituted into both sides.
    let request =
        include_str!("fixtures/xml-export-request.json").replace("test_tree", tree_version);
    let expected =
        include_str!("fixtures/xml-export-expected.xml").replace("test_tree", tree_version);
    let code = pobr_wasm::encode_build_json(&request).unwrap();
    let xml = pobr_build::decode_pob_code(&code).unwrap();
    assert_eq!(xml, expected);

    // Managing a named set makes each export the next export's base.
    let mut edit: Value = serde_json::from_str(&request).unwrap();
    edit["base_code"] = json!(code);
    let saved = pobr_wasm::encode_build_json(&edit.to_string()).unwrap();
    edit["base_code"] = json!(saved);
    assert_eq!(
        pobr_wasm::encode_build_json(&edit.to_string()).unwrap(),
        saved
    );
}

#[test]
fn invalid_export_requests_keep_structured_errors() {
    init();
    let error = |request: &str| -> Value {
        serde_json::from_str(&pobr_wasm::encode_build_json(request).unwrap_err()).unwrap()
    };
    let malformed = error("{");
    assert_eq!(malformed["code"], "bad_request");
    let corrupt =
        error(r#"{"character":{"class_name":"Witch"},"flasks":[],"base_code":"broken!"}"#);
    assert_eq!(corrupt["code"], "decode_error");
    assert!(corrupt["message"].as_str().unwrap().contains("base_code"));
    assert!(
        malformed["message"]
            .as_str()
            .unwrap()
            .starts_with("invalid request json:")
    );
    assert_eq!(
        error(r#"{"character":{"class_name":"Witch"},"socket_groups":[{"weapon_set":4}]}"#),
        json!({ "code": "bad_request", "message": "weapon set must be 1, 2, or 3" })
    );
    assert_eq!(
        error(r#"{"character":{"class_name":"Witch"},"flasks":[{"slot":"Charm 7","text":"raw"}]}"#),
        json!({ "code": "bad_request", "message": "unknown flask/charm slot: Charm 7", "slot": "Charm 7" })
    );
    assert_eq!(
        error(r#"{"character":{"class_name":"Witch"},"config_inputs":{"array":[1]}}"#)["code"],
        "bad_request"
    );
    assert_eq!(
        error(r#"{"character":{"class_name":"Witch"},"config_inputs":{"empty":null}}"#)["code"],
        "bad_request"
    );
}
