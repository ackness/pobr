//! Selected loadout codes preserve legacy XML and keep their JSON errors.

use serde_json::{Value, json};

const FLAT_SKILLS: &str = r#"<PathOfBuilding2><Build level="1" className="Witch"/><Skills><Skill><Gem skillId="FireballPlayer" level="1"/></Skill></Skills></PathOfBuilding2>"#;

fn decode(request: Value) -> Result<Value, Value> {
    pobr_wasm::decode_build_loadout_json(&request.to_string())
        .map(|body| serde_json::from_str(&body).unwrap())
        .map_err(|body| serde_json::from_str(&body).unwrap())
}

#[test]
fn legacy_flat_skills_can_be_selected_without_rewriting_xml() {
    let code = pobr_build::encode_pob_code(FLAT_SKILLS).unwrap();
    let selected = decode(json!({ "code": code, "skill": 1 })).unwrap();
    assert_eq!(
        selected["socket_groups"][0]["gems"][0]["skill_id"],
        "FireballPlayer"
    );
    assert_eq!(
        pobr_build::decode_pob_code(selected["code"].as_str().unwrap()).unwrap(),
        FLAT_SKILLS
    );
}

#[test]
fn invalid_input_and_missing_sets_keep_their_error_classification() {
    let code = pobr_build::encode_pob_code(FLAT_SKILLS).unwrap();
    assert_eq!(
        decode(json!({ "code": code, "config": 2, "skill": 2 })).unwrap_err(),
        json!({ "code": "bad_request", "message": "config set does not exist" })
    );
    assert_eq!(
        decode(json!({ "code": code, "skill": 2 })).unwrap_err(),
        json!({ "code": "bad_request", "message": "skill set does not exist" })
    );
    let invalid_code = decode(json!({ "code": "!" })).unwrap_err();
    assert_eq!(invalid_code["code"], "decode_error");
    assert!(
        invalid_code["message"]
            .as_str()
            .unwrap()
            .starts_with("decode build code:")
    );
    let non_pob = pobr_build::encode_pob_code("<NotAPoBBuild/>").unwrap();
    let invalid_xml = decode(json!({ "code": non_pob })).unwrap_err();
    assert_eq!(invalid_xml["code"], "decode_error");
    assert!(
        invalid_xml["message"]
            .as_str()
            .unwrap()
            .starts_with("parse build xml:")
    );
}
