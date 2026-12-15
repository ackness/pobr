//! Source identity at the public JSON decoder for Planner and WeGame documents.
use serde_json::{Value, json};

fn init() {
    let dir = pobr_gamedata::current_data_dir();
    pobr_wasm::init_data_from_dir(dir.to_str().unwrap()).expect("init data");
}

fn assert_decode_error(content: &str) {
    let error = pobr_wasm::decode_build_file_json(content).expect_err("reject unsupported source");
    let error: Value = serde_json::from_str(&error).expect("structured API error");
    assert_eq!(error["code"], "decode_error", "input: {content}");
}

#[test]
fn unsupported_roots_and_saved_envelopes_are_decode_errors() {
    init();
    for input in [
        Value::Null,
        json!(false),
        json!(42),
        json!("not a build"),
        json!([]),
        // Derived structs can deserialize positional sequences; this is not
        // the named-collection identity of a legacy .build object.
        json!(["Character Lv.98", null, [], [], []]),
        json!({}),
        json!({"version": 1}),
        json!({
            "version": 1,
            "state": {
                "character": {"level": 98, "class_name": "Monk", "ascendancy_name": "Invoker"},
                "allocated_nodes": [3251],
                "socket_groups": [],
                "items": []
            },
            "notes": "Saved session, not a legacy export"
        }),
        json!({"version": 1, "workspace": {"builds": [], "activeBuildId": null}}),
        json!({"format": "pobr-build", "version": 1, "build": {"state": {}}}),
    ] {
        assert_decode_error(&input.to_string());
    }
}

#[test]
fn malformed_json_is_a_decode_error() {
    for content in [
        "",
        "{",
        "{\"passives\":[],\"items\":[],\"skills\":[]",
        "{} trailing",
    ] {
        assert_decode_error(content);
    }
}

#[test]
fn format_marker_cannot_be_interpreted_as_a_planner_document() {
    init();
    let complete = json!({
        "format": "wegame", "version": 1,
        "role": {"level": 59, "class_name": "Deadeye"},
        "equipments": [],
        "talent_tree": {"hashes": [], "quest_stats": []},
        "jewel_data": "[]", "skills": [],
        "name": "Planner-shaped source", "passives": []
    });
    for invalid_format in [json!("other"), json!("pobr-build"), Value::Null, json!(1)] {
        let mut input = complete.clone();
        input["format"] = invalid_format;
        assert_decode_error(&input.to_string());
    }
    let mut unsupported_version = complete.clone();
    unsupported_version["version"] = json!(2);
    assert_decode_error(&unsupported_version.to_string());
    let mut missing_role = complete;
    missing_role.as_object_mut().unwrap().remove("role");
    assert_decode_error(&missing_role.to_string());
}

#[test]
fn legacy_equipment_documents_are_rejected() {
    init();
    for input in [
        json!({"passives": [], "items": [], "skills": []}),
        json!({"name": "Old export", "passives": [], "items": [], "skills": []}),
    ] {
        assert_decode_error(&input.to_string());
    }
}
