//! Byte-level goldens for the game-planner import/export boundary.
//!
//! The field-level round-trip assertions live in `planner_file.rs`; this
//! suite pins the exact response bytes (notes text, key order, filename,
//! `files[].content` pretty-printing and error payloads) so a domain
//! migration can prove nothing shifted. Set `POBR_PLANNER_GOLDEN_RECORD=1`
//! to recapture the fixtures after an intentional change.

use std::path::PathBuf;

use serde_json::{Value, json};

fn init() {
    pobr_wasm::init_data_from_dir(pobr_gamedata::current_data_dir().to_str().unwrap()).unwrap();
}

fn fixture_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/planner-golden")
}

fn golden(name: &str, actual: &str) {
    let path = fixture_dir().join(name);
    if std::env::var_os("POBR_PLANNER_GOLDEN_RECORD").is_some() {
        std::fs::create_dir_all(fixture_dir()).unwrap();
        std::fs::write(&path, actual).unwrap();
        return;
    }
    let expected = std::fs::read_to_string(&path).unwrap_or_else(|_| {
        panic!("missing golden {name}; record with POBR_PLANNER_GOLDEN_RECORD=1")
    });
    assert_eq!(actual, expected, "golden {name} mismatch");
}

fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/pob2-planner.build")).unwrap()
}

fn decoded() -> Value {
    serde_json::from_str(&pobr_wasm::decode_build_file_json(&fixture().to_string()).unwrap())
        .unwrap()
}

fn encode_request(build: &Value) -> String {
    json!({
        "character":build["character"], "allocated_nodes":build["tree"]["allocated_nodes"],
        "attribute_choices":build["tree"]["attribute_choices"], "weapon_swap":build["weapon_swap"],
        "items":build["items"]["equipped"], "socket_groups":build["socket_groups"].as_array().unwrap().iter().map(|group| {
            let mut group = group.clone(); group.as_object_mut().unwrap().remove("active_skill_id"); group
        }).collect::<Vec<_>>()
    })
    .to_string()
}

#[test]
fn planner_import_response_matches_recorded_bytes() {
    init();
    golden(
        "import-response.json",
        &pobr_wasm::decode_build_file_json(&fixture().to_string()).unwrap(),
    );
}

#[test]
fn planner_export_response_matches_recorded_bytes() {
    init();
    let build = decoded();
    let code = pobr_wasm::encode_build_json(&encode_request(&build)).unwrap();
    let response = pobr_wasm::encode_build_file_json(
        &json!({"code":code,"name":"Golden export","source":fixture().to_string()}).to_string(),
    )
    .unwrap();
    golden("export-response.json", &response);
}

#[test]
fn planner_export_with_loadouts_matches_recorded_bytes() {
    init();
    let xml = r#"<PathOfBuilding2><Build level="50" className="Ranger" ascendClassName="Deadeye"/>
<Tree activeSpec="1"><Spec title="A" nodes="3936" treeVersion="1_0"/><Spec title="B" nodes="46325" treeVersion="1_0"/></Tree><Skills/><Items/></PathOfBuilding2>"#;
    let code = pobr_build::encode_pob_code(xml).unwrap();
    let response = pobr_wasm::encode_build_file_json(
        &json!({"code":code,"name":"Golden loadout","all_loadouts":true}).to_string(),
    )
    .unwrap();
    golden("export-loadouts-response.json", &response);
}

/// Error precedence is part of the contract: planner validation precedes
/// build-code decoding, which precedes the data requirement. Run on fresh
/// threads so the data check can actually fire before initialization.
#[test]
fn planner_errors_match_recorded_bytes_and_precedence() {
    init();
    let build = decoded();
    let good_code = pobr_wasm::encode_build_json(&encode_request(&build)).unwrap();

    let error =
        |request: Value| pobr_wasm::encode_build_file_json(&request.to_string()).unwrap_err();
    golden(
        "error-bad-source.json",
        &error(json!({"code":good_code,"name":"x","source":"{not json"})),
    );
    golden(
        "error-invalid-planner-source.json",
        &error(
            json!({"code":good_code,"name":"x","source":json!({"name":"s","passives":[{"id":"melee17","weapon_set":3}]}).to_string()}),
        ),
    );
    golden(
        "error-invalid-code.json",
        &error(json!({"code":"not-a-build-code","name":"x"})),
    );
    golden(
        "error-invalid-code-and-source.json",
        &error(
            json!({"code":"not-a-build-code","name":"x","source":json!({"name":"s","passives":[{"id":"melee17","weapon_set":3}]}).to_string()}),
        ),
    );

    // Uninitialized: a bad code must still surface as a decode error, never
    // as not_initialized (the code is decoded before any data lookup).
    let (bad_code_err, good_code_err) = std::thread::spawn(move || {
        (
            pobr_wasm::encode_build_file_json(
                &json!({"code":"not-a-build-code","name":"x"}).to_string(),
            )
            .unwrap_err(),
            pobr_wasm::encode_build_file_json(
                &json!({"code":pobr_build::encode_pob_code(r#"<PathOfBuilding2><Build level="1" className="Ranger"/><Tree activeSpec="1"><Spec treeVersion="0_5" nodes=""/></Tree><Skills/><Items/></PathOfBuilding2>"#).unwrap(),"name":"x"}).to_string(),
            )
            .unwrap_err(),
        )
    })
    .join()
    .unwrap();
    golden("error-uninitialized-bad-code.json", &bad_code_err);
    golden("error-uninitialized-good-code.json", &good_code_err);
}
