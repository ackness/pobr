//! Domain-level verification of the game-planner `.build` interpretation:
//! export goldens, export→parse round trips and the error precedence the
//! WASM contract relies on. The WASM byte goldens in
//! `apps/pobr-wasm/tests/planner_golden.rs` pin the same behavior across the
//! adapter boundary.

use std::path::PathBuf;
use std::rc::Rc;

use pobr_build::planner_file::{
    PlannerError, apply_planner_import, encode_planner_files, parse_planner_file,
};
use pobr_build::{BuildData, encode_pob_code};
use pobr_gamedata::{GameData, current_data_dir};
use serde_json::{Value, json};

fn setup() -> (Rc<BuildData>, Rc<GameData>) {
    let game = Rc::new(GameData::new(current_data_dir()));
    let data = Rc::new(BuildData::load(&game).unwrap());
    (data, game)
}

const EXPORT_XML: &str = r#"<PathOfBuilding2><Build level="50" className="Ranger" ascendClassName="Deadeye"/>
<Tree activeSpec="1"><Spec title="A" nodes="3936,46325" treeVersion="1_0"><WeaponSet1 nodes=""/><WeaponSet2 nodes="46325"/><AttributeOverride strNodes="3936" dexNodes="" intNodes=""/></Spec></Tree>
<Skills activeSkillSet="1"><SkillSet id="1"><Skill enabled="true" set1="true" set2="true"><Gem skillId="IceShotPlayer" level="17" quality="12" enabled="true"/></Skill></SkillSet></Skills>
<Items activeItemSet="1"><ItemSet id="1" useSecondWeaponSet="false"/></Items>
</PathOfBuilding2>"#;

fn export(code: &str, extra: Value) -> Value {
    let (data, game) = setup();
    let mut request = json!({"code": code, "name": "Domain export"});
    request
        .as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    let response = encode_planner_files(
        &request.to_string(),
        || -> Result<Rc<BuildData>, String> { Ok(Rc::clone(&data)) },
        || -> Result<Rc<GameData>, String> { Ok(Rc::clone(&game)) },
    )
    .unwrap();
    serde_json::from_str(&response).unwrap()
}

#[test]
fn export_roundtrips_through_planner_parse_and_projection() {
    let code = encode_pob_code(EXPORT_XML).unwrap();
    let out = export(&code, json!({}));
    assert_eq!(out["warnings"], json!([]));
    let file: Value = serde_json::from_str(out["files"][0]["content"].as_str().unwrap()).unwrap();

    parse_planner_file::<String>(&file).unwrap();

    // Planner facts survive in the export: weapon sets, gem hints, attribute choice.
    let active = file["passives"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["weapon_set"] == json!(0))
        .unwrap();
    assert_eq!(active["additional_text"], json!("Attribute: str"));
    assert!(
        file["passives"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["weapon_set"] == json!(2))
    );
    assert_eq!(
        file["skills"][0]["additional_text"],
        json!("Level 17, 12% Quality")
    );
    assert_eq!(file["skills"][0]["weapon_set"], json!(0));
}

#[test]
fn active_spec_identity_and_variant_loss_reported_on_planner_export() {
    let xml = r#"<PathOfBuilding2><Build level="95" className="Mercenary" ascendClassName="Witchhunter"/>
<Tree activeSpec="2">
  <Spec title="First" treeVersion="1_0" nodes="" classInternalId="9" ascendancyInternalId="Mercenary2"/>
  <Spec title="Second" treeVersion="1_0" nodes="60287" classId="9" ascendClassId="3" classInternalId="9" ascendancyInternalId="Mercenary3">
    <Overrides><VariantOverride nodeId="60287" effectId="37397"/></Overrides>
  </Spec>
</Tree></PathOfBuilding2>"#;
    let code = encode_pob_code(xml).unwrap();
    let out = export(&code, json!({}));
    let file: Value = serde_json::from_str(out["files"][0]["content"].as_str().unwrap()).unwrap();
    assert_eq!(file["ascendancy"], "Mercenary3");
    assert_eq!(file["passives"][0]["id"], "AscendancyMercenary3Notable2");
    assert!(file["passives"][0].get("additional_text").is_none());
    assert_eq!(
        out["warnings"],
        json!([
            "Domain export: passive 60287 variant 37397 was omitted because planner .build cannot encode it."
        ])
    );
    let all = export(&code, json!({"all_loadouts": true}));
    let files = all["files"].as_array().unwrap();
    assert_eq!(files.len(), 2);
    for (file, ascendancy) in files.iter().zip(["Mercenary2", "Mercenary3"]) {
        let file: Value = serde_json::from_str(file["content"].as_str().unwrap()).unwrap();
        assert_eq!(file["ascendancy"], ascendancy);
    }
    assert_eq!(
        all["warnings"],
        json!([
            "Domain export - Second: passive 60287 variant 37397 was omitted because planner .build cannot encode it."
        ])
    );
}

#[test]
fn export_response_matches_recorded_bytes() {
    let code = encode_pob_code(EXPORT_XML).unwrap();
    let (data, game) = setup();
    let actual = encode_planner_files(
        &json!({"code": code, "name": "Domain export"}).to_string(),
        || -> Result<Rc<BuildData>, String> { Ok(Rc::clone(&data)) },
        || -> Result<Rc<GameData>, String> { Ok(Rc::clone(&game)) },
    )
    .unwrap();
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/planner-export-golden.json");
    if std::env::var_os("POBR_PLANNER_GOLDEN_RECORD").is_some() {
        std::fs::write(&path, &actual).unwrap();
        return;
    }
    let expected = std::fs::read_to_string(&path)
        .expect("missing planner-export-golden.json; record with POBR_PLANNER_GOLDEN_RECORD=1");
    assert_eq!(actual, expected);
}

/// The import overlay applied onto a legacy decode-shaped document: weapon
/// sets, attribute choices, gem hints and notes land exactly where the WASM
/// contract expects them.
#[test]
fn apply_overlays_planner_facts_onto_planner_output() {
    let (data, _) = setup();
    let file = json!({
        "name": "Overlay",
        "author": "Someone",
        "passives": [
            {"id": "melee17", "additional_text": "Attribute: dex"},
            {"id": "melee18", "weapon_set": 2}
        ],
        "skills": [{
            "id": "Metadata/Items/Gem/SkillGemIceShot",
            "weapon_set": 2,
            "additional_text": "Level 17, 12% Quality",
            "support_skills": [{"id": "Metadata/Items/Gem/SupportGemFastForward"}]
        }],
        "inventory_slots": [{"inventory_id": "Weapon1", "slot_x": 1, "unique_name": "Hint bow"}]
    });
    let parsed = parse_planner_file::<String>(&file).unwrap();
    // A planner output as the WASM pipeline emits it for
    // the projected input (items empty, gems at the 20/0 default).
    let mut out = json!({
        "character": {"level": 1},
        "tree": {"allocated_nodes": [3936, 46325], "attribute_choices": {}},
        "socket_groups": [{
            "weapon_set": null,
            "gems": [
                {"skill_id": "IceShotPlayer", "level": 20, "quality": 0},
                {"skill_id": "FastForwardPlayer", "level": 20, "quality": 0}
            ]
        }],
        "notes": "Overlay"
    });
    apply_planner_import::<String>(&mut out, &parsed, &file, &data).unwrap();

    // The exclusive weapon-set-2 node is pulled out of the shared allocation.
    assert_eq!(out["tree"]["allocated_nodes"], json!([3936]));
    assert_eq!(out["weapon_swap"]["exclusive_nodes"], json!([[], [46325]]));
    assert_eq!(out["tree"]["attribute_choices"], json!({"3936": "dex"}));
    // Gem hints land on main and support gems; the group keeps its weapon set.
    assert_eq!(out["socket_groups"][0]["weapon_set"], json!(2));
    assert_eq!(out["socket_groups"][0]["gems"][0]["level"], json!(17));
    assert_eq!(out["socket_groups"][0]["gems"][0]["quality"], json!(12));
    // Supports without a recognized hint keep the import default.
    assert_eq!(out["socket_groups"][0]["gems"][1]["level"], json!(1));
    let notes = out["notes"].as_str().unwrap();
    assert!(notes.starts_with("Overlay\nSomeone\n[import]"));
    assert!(notes.contains("[Weapon1 (1,0)] Hint bow"));
    assert_eq!(
        serde_json::from_str::<Value>(out["planner_source"].as_str().unwrap()).unwrap(),
        file
    );
}

/// A malformed host output (missing the positions the overlay rewrites) is an
/// internal error, never a panic in the domain.
#[test]
fn malformed_planner_output_is_an_internal_error_not_a_panic() {
    let (data, _) = setup();
    let file = json!({"name": "Overlay"});
    let parsed = parse_planner_file::<String>(&file).unwrap();
    for mut out in [
        json!({}),
        json!({"tree": {"allocated_nodes": "not-an-array", "attribute_choices": {}}, "socket_groups": []}),
        json!({"tree": {"allocated_nodes": ["abc"], "attribute_choices": {}}, "socket_groups": []}),
        json!({"tree": {"allocated_nodes": [], "attribute_choices": {}}, "socket_groups": [{"gems": {}}]}),
    ] {
        let error = apply_planner_import::<String>(&mut out, &parsed, &file, &data).unwrap_err();
        assert!(
            matches!(&error, PlannerError::Internal(message) if message.starts_with("planner decode output")),
            "{error}"
        );
    }
}

#[test]
fn conflicting_exclusive_weapon_sets_are_rejected() {
    let (data, _) = setup();
    let file = json!({
        "name": "Conflict",
        "passives": [
            {"id": "melee17", "weapon_set": 1},
            {"id": "melee17", "weapon_set": 2}
        ]
    });
    let parsed = parse_planner_file::<String>(&file).unwrap();
    let mut out = json!({
        "character": {"level": 1},
        "tree": {"allocated_nodes": [3936], "attribute_choices": {}},
        "socket_groups": [],
        "notes": "Conflict"
    });
    let error = apply_planner_import::<String>(&mut out, &parsed, &file, &data).unwrap_err();
    assert!(
        matches!(&error, PlannerError::Decode(message) if message == "passive appears in multiple exclusive weapon sets"),
        "{error}"
    );
}

/// The contract's error precedence: validation precedes build-code decoding,
/// which precedes the data requirement. Accessors that panic prove they are
/// never consulted before their turn.
#[test]
fn error_precedence_keeps_accessors_lazy() {
    let panicking = || -> Result<Rc<BuildData>, String> {
        panic!("data accessor consulted before the build code was decoded")
    };
    let panicking_game = || -> Result<Rc<GameData>, String> {
        panic!("game accessor consulted before the build code was decoded")
    };

    // Malformed request JSON: a bad request, no data access.
    let error = encode_planner_files("{not json", panicking, panicking_game).unwrap_err();
    assert!(matches!(error, PlannerError::BadRequest(_)));

    // An invalid planner source fails validation before the code is decoded.
    let request = json!({
        "code": "not-a-build-code", "name": "x",
        "source": json!({"name":"s","passives":[{"id":"melee17","weapon_set":4}]}).to_string()
    });
    let error = encode_planner_files(&request.to_string(), panicking, panicking_game).unwrap_err();
    assert!(
        matches!(&error, PlannerError::Decode(message) if message == "invalid planner weapon set or level interval"),
        "{error}"
    );

    // A corrupt build code decodes before any data access.
    let request = json!({"code": "not-a-build-code", "name": "x"});
    let error = encode_planner_files(&request.to_string(), panicking, panicking_game).unwrap_err();
    assert!(
        matches!(&error, PlannerError::Decode(message) if message.starts_with("decode build code:")),
        "{error}"
    );
}

/// Host errors pass through the domain unchanged: the adapter's own error
/// values keep their identity across the boundary.
#[test]
fn host_errors_pass_through() {
    let code = encode_pob_code(EXPORT_XML).unwrap();
    let request = json!({"code": code, "name": "x"});
    let error = encode_planner_files(
        &request.to_string(),
        || Err("host-failure".to_string()),
        || Err("host-failure".to_string()),
    )
    .unwrap_err();
    assert!(
        matches!(&error, PlannerError::Host(message) if message == "host-failure"),
        "{error}"
    );
}

#[test]
fn historical_trees_are_rejected_as_bad_requests() {
    let xml = r#"<PathOfBuilding2><Build level="1" className="Ranger"/><Tree activeSpec="1"><Spec treeVersion="0_1" nodes="3936"/></Tree><Skills/><Items/></PathOfBuilding2>"#;
    let code = encode_pob_code(xml).unwrap();
    let (data, game) = setup();
    let error = encode_planner_files(
        &json!({"code": code, "name": "Old"}).to_string(),
        || -> Result<Rc<BuildData>, String> { Ok(Rc::clone(&data)) },
        || -> Result<Rc<GameData>, String> { Ok(Rc::clone(&game)) },
    )
    .unwrap_err();
    assert!(
        matches!(&error, PlannerError::BadRequest(message) if message.contains("Unsupported passive tree")),
        "{error}"
    );
}

#[test]
fn planner_export_clears_stale_attribute_hint_while_keeping_custom_notes_and_blank_name_keeps_warnings()
 {
    use pobr_build::build_file::decode_build_file;

    let (data, game) = setup();

    // 1. Round-trip planner export with source carrying a stale "Attribute: dex"
    // hint on node 3936 (melee17) and a custom note on node 46325 (melee18):
    // clearing the attribute override removes the stale Attribute hint only.
    let xml = r#"<PathOfBuilding2><Build level="50" className="Ranger" ascendClassName="Deadeye"/>
<Tree activeSpec="1"><Spec title="A" nodes="3936,46325" treeVersion="1_0"/></Tree>
<Skills activeSkillSet="1"><SkillSet id="1"><Skill enabled="true" set1="true" set2="true" set3="false"><Gem skillId="IceShotPlayer" level="17" quality="12" enabled="true"/></Skill></SkillSet></Skills>
<Items activeItemSet="1"><ItemSet id="1" useSecondWeaponSet="false"/></Items>
</PathOfBuilding2>"#;
    let code = encode_pob_code(xml).unwrap();
    let source = json!({
        "name": "Original",
        "passives": [
            {"id": "melee17", "additional_text": "Attribute: dex"},
            {"id": "melee18", "additional_text": "Keep my note"}
        ]
    });
    let out = export(&code, json!({"source": source.to_string()}));
    let file: Value = serde_json::from_str(out["files"][0]["content"].as_str().unwrap()).unwrap();
    let passives = file["passives"].as_array().unwrap();
    let melee17 = passives.iter().find(|p| p["id"] == "melee17").unwrap();
    let melee18 = passives.iter().find(|p| p["id"] == "melee18").unwrap();
    assert!(
        melee17.get("additional_text").is_none(),
        "stale Attribute hint must be cleared when attribute_overrides is empty: {melee17}"
    );
    assert_eq!(
        melee18["additional_text"],
        json!("Keep my note"),
        "custom passive note must survive round-trip export"
    );
    assert!(
        out["warnings"].as_array().unwrap().iter().any(|w| w
            .as_str()
            .is_some_and(|s| s.contains("multi-set weapon mask"))),
        "2-of-3 weapon_set_mask widening should emit a warning: {:?}",
        out["warnings"]
    );

    // 2. Importing a .build with a blank/whitespace name must still emit import
    // warnings for unknown passives/gems and jewel_slot notes.
    let blank_name_doc = json!({
        "name": "   ",
        "ascendancy": "Ranger1",
        "passives": ["totally_unknown_node", "jewel_slot_1"],
        "skills": [{"id": "Metadata/Items/Gem/NoSuchGem"}]
    });
    let decoded_raw = decode_build_file(
        &blank_name_doc.to_string(),
        || -> Result<Rc<BuildData>, String> { Ok(Rc::clone(&data)) },
        || -> Result<Rc<GameData>, String> { Ok(Rc::clone(&game)) },
        |_| None,
    )
    .unwrap();
    let decoded: Value = serde_json::from_str(&decoded_raw).unwrap();
    let notes = decoded["notes"]
        .as_str()
        .expect("import warnings must not be swallowed when build name is blank");
    assert!(notes.contains("unknown passives"), "{notes}");
    assert!(notes.contains("unknown gems"), "{notes}");
    assert!(notes.contains("jewel body"), "{notes}");
}

#[test]
fn planner_export_emits_variant_override_warnings_in_deterministic_node_id_order() {
    // Multiple VariantOverride entries given in reversed XML order must produce
    // identically ordered warnings (ascending NodeId via BTreeMap).
    let xml_rev = r#"<PathOfBuilding2><Build level="50" className="Ranger" ascendClassName="Deadeye"/>
<Tree activeSpec="1"><Spec title="A" nodes="3936" treeVersion="1_0">
<Overrides>
<VariantOverride nodeId="60287" effectId="37397"/>
<VariantOverride nodeId="200" effectId="7"/>
<VariantOverride nodeId="1500" effectId="42"/>
</Overrides>
</Spec></Tree>
<Skills activeSkillSet="1"><SkillSet id="1"><Skill enabled="true" set1="true" set2="true" set3="false"><Gem skillId="IceShotPlayer" level="17" quality="12" enabled="true"/></Skill></SkillSet></Skills>
<Items activeItemSet="1"><ItemSet id="1" useSecondWeaponSet="false"/></Items>
</PathOfBuilding2>"#;
    let xml_fwd = r#"<PathOfBuilding2><Build level="50" className="Ranger" ascendClassName="Deadeye"/>
<Tree activeSpec="1"><Spec title="A" nodes="3936" treeVersion="1_0">
<Overrides>
<VariantOverride nodeId="200" effectId="7"/>
<VariantOverride nodeId="1500" effectId="42"/>
<VariantOverride nodeId="60287" effectId="37397"/>
</Overrides>
</Spec></Tree>
<Skills activeSkillSet="1"><SkillSet id="1"><Skill enabled="true" set1="true" set2="true" set3="false"><Gem skillId="IceShotPlayer" level="17" quality="12" enabled="true"/></Skill></SkillSet></Skills>
<Items activeItemSet="1"><ItemSet id="1" useSecondWeaponSet="false"/></Items>
</PathOfBuilding2>"#;

    let out_rev = export(&encode_pob_code(xml_rev).unwrap(), json!({}));
    let out_fwd = export(&encode_pob_code(xml_fwd).unwrap(), json!({}));
    let variant_warnings = |out: &Value| -> Vec<String> {
        out["warnings"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|v| v.as_str())
            .filter(|w| w.contains("variant"))
            .map(str::to_owned)
            .collect()
    };
    let rev_warnings = variant_warnings(&out_rev);
    let fwd_warnings = variant_warnings(&out_fwd);
    assert_eq!(rev_warnings, fwd_warnings);
    assert_eq!(
        rev_warnings,
        vec![
            "Domain export: passive 1500 variant 42 was omitted because planner .build cannot encode it.",
            "Domain export: passive 200 variant 7 was omitted because planner .build cannot encode it.",
            "Domain export: passive 60287 variant 37397 was omitted because planner .build cannot encode it.",
        ]
    );

    // Direct parsed PassiveTreeSpec preserves deterministic ascending NodeId order via BTreeMap.
    let parsed_rev = pobr_build::xml_build::parse_build(xml_rev).unwrap();
    let parsed_fwd = pobr_build::xml_build::parse_build(xml_fwd).unwrap();
    assert_eq!(
        parsed_rev
            .tree
            .variant_overrides
            .keys()
            .map(|n| n.0)
            .collect::<Vec<_>>(),
        vec![200, 1500, 60287]
    );
    assert_eq!(
        serde_json::to_string(&parsed_rev.tree).unwrap(),
        serde_json::to_string(&parsed_fwd.tree).unwrap()
    );
}
