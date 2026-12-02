//! Integration tests for `pobr_wasm`'s single-brain Web catalog, display
//! localization, and passive-tree connectivity endpoints — including the
//! `from_memory_releasing` staged-pack path used in the browser.

use std::fs;
use std::path::Path;

use serde_json::{Value, json};

fn parse_api_error(raw: String) -> Value {
    let value: Value = serde_json::from_str(&raw).expect("ApiError JSON");
    let message = value["message"].as_str().expect("ApiError message string");
    assert!(
        serde_json::from_str::<Value>(message).is_err(),
        "ApiError message must not be nested JSON: {raw}"
    );
    value
}

fn stage_dir_recursive(root: &Path, dir: &Path) {
    for entry in fs::read_dir(dir).expect("read data dir") {
        let entry = entry.expect("dir entry");
        let path = entry.path();
        if path.is_dir() {
            stage_dir_recursive(root, &path);
        } else if path.is_file() {
            let rel = path
                .strip_prefix(root)
                .expect("relative path")
                .to_str()
                .expect("utf-8 path")
                .replace('\\', "/");
            pobr_wasm::stage_data_bytes(&rel, fs::read(&path).expect("read file"));
        }
    }
}

#[test]
fn uninitialized_and_malformed_requests_return_single_wrapped_api_errors() {
    std::thread::spawn(|| {
        for raw in [
            pobr_wasm::trade_catalog_json().unwrap_err(),
            pobr_wasm::jewel_bases_json().unwrap_err(),
            pobr_wasm::passive_tree_json("").unwrap_err(),
            pobr_wasm::passive_tree_meta_json().unwrap_err(),
            pobr_wasm::config_options_json().unwrap_err(),
            pobr_wasm::enemy_presets_json().unwrap_err(),
            pobr_wasm::class_names_json().unwrap_err(),
            pobr_wasm::gem_descriptions_json().unwrap_err(),
            pobr_wasm::localized_gem_catalog_json().unwrap_err(),
            pobr_wasm::localized_item_crafting_catalog_json().unwrap_err(),
            pobr_wasm::localize_lines_detailed_json("zh-CN", "[]").unwrap_err(),
            pobr_wasm::localize_names_detailed_json("zh-CN", "[]").unwrap_err(),
            pobr_wasm::reconcile_jewel_allocation_json(
                r#"{"allocated":[],"remaining":[],"root":1}"#,
            )
            .unwrap_err(),
            pobr_wasm::check_tree_connectivity_json(r#"{"allocated":[],"root":1}"#).unwrap_err(),
        ] {
            assert_eq!(parse_api_error(raw)["code"], "not_initialized");
        }

        for raw in [
            pobr_wasm::localize_lines_detailed_json("zh-CN", "{not array").unwrap_err(),
            pobr_wasm::localize_names_detailed_json("zh-CN", "{not array").unwrap_err(),
            pobr_wasm::reconcile_jewel_allocation_json("bad").unwrap_err(),
            pobr_wasm::check_tree_connectivity_json("bad").unwrap_err(),
        ] {
            assert_eq!(parse_api_error(raw)["code"], "bad_request");
        }
    })
    .join()
    .unwrap();
}

#[test]
fn real_data_releasing_mode_serves_all_web_catalogs_and_localization() {
    std::thread::spawn(|| {
        let dir = pobr_gamedata::current_data_dir();
        stage_dir_recursive(&dir, &dir);
        // `init_staged_data_verified` uses `GameData::from_memory_releasing`,
        // releasing passive_tree/skill_gems/granted_effects after BuildData loads.
        pobr_wasm::init_staged_data_verified().expect("init releasing staged pack");

        let info: Value = serde_json::from_str(&pobr_wasm::data_info_json().unwrap()).unwrap();
        let current_tree = info["tree_version"].as_str().unwrap();

        // Passive tree works from in-memory BuildData after raw files are released.
        let default_tree: Value =
            serde_json::from_str(&pobr_wasm::passive_tree_json("").unwrap()).unwrap();
        let explicit_tree: Value =
            serde_json::from_str(&pobr_wasm::passive_tree_json(current_tree).unwrap()).unwrap();
        let default_nodes = default_tree.as_array().unwrap();
        assert!(default_nodes.len() > 1000);
        assert_eq!(default_nodes.len(), explicit_tree.as_array().unwrap().len());
        assert!(
            default_nodes
                .iter()
                .all(|n| n.get("native_stats").is_none())
        );

        let historical_tree: Value =
            serde_json::from_str(&pobr_wasm::passive_tree_json("0_4").unwrap()).unwrap();
        assert!(historical_tree.as_array().unwrap().len() > 1000);

        let missing_err =
            parse_api_error(pobr_wasm::passive_tree_json("unregistered").unwrap_err());
        assert_eq!(missing_err["code"], "bad_request");
        assert!(
            missing_err["message"]
                .as_str()
                .unwrap()
                .contains("unavailable")
        );

        // Catalog endpoints match raw pack expectations.
        let trade: Value = serde_json::from_str(&pobr_wasm::trade_catalog_json().unwrap()).unwrap();
        assert!(trade["bases"].as_array().unwrap().len() > 50);

        let jewels: Value = serde_json::from_str(&pobr_wasm::jewel_bases_json().unwrap()).unwrap();
        assert!(!jewels.as_array().unwrap().is_empty());

        let meta: Value =
            serde_json::from_str(&pobr_wasm::passive_tree_meta_json().unwrap()).unwrap();
        assert!(!meta["classes"].as_array().unwrap().is_empty());

        let config: Value =
            serde_json::from_str(&pobr_wasm::config_options_json().unwrap()).unwrap();
        let raw_config: Value = serde_json::from_str(
            &fs::read_to_string(dir.join("overlay/config_options.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(config, raw_config["options"]);

        let presets: Value =
            serde_json::from_str(&pobr_wasm::enemy_presets_json().unwrap()).unwrap();
        assert!(presets.is_object() || presets.is_null());

        let classes: Value = serde_json::from_str(&pobr_wasm::class_names_json().unwrap()).unwrap();
        assert!(classes["locales"]["zh-CN"]["classes"].is_object());
        assert!(classes["locales"]["zh-TW"]["classes"].is_object());

        let descs: Value =
            serde_json::from_str(&pobr_wasm::gem_descriptions_json().unwrap()).unwrap();
        assert!(descs["scopes"]["ActiveSkills.Description"].is_object());
        assert!(descs["scopes"]["GemEffects.SupportText"].is_object());
        assert!(!descs["activeSkills"].as_object().unwrap().is_empty());

        // Host raw crafting catalog keeps exact keys; localized version merges `display_names`.
        let raw_crafting: Value =
            serde_json::from_str(&pobr_wasm::item_crafting_catalog_json().unwrap()).unwrap();
        let loc_crafting: Value =
            serde_json::from_str(&pobr_wasm::localized_item_crafting_catalog_json().unwrap())
                .unwrap();
        let raw_ring = raw_crafting["bases"]
            .as_array()
            .unwrap()
            .iter()
            .find(|b| b["name"] == "Iron Ring")
            .unwrap();
        let loc_ring = loc_crafting["bases"]
            .as_array()
            .unwrap()
            .iter()
            .find(|b| b["name"] == "Iron Ring")
            .unwrap();
        assert!(raw_ring.get("display_names").is_none());
        assert!(loc_ring["display_names"]["zh-CN"].is_string());

        let loc_gems: Value =
            serde_json::from_str(&pobr_wasm::localized_gem_catalog_json().unwrap()).unwrap();
        assert!(loc_gems.as_array().unwrap().len() > 500);

        // Unified line + id-scoped name localization.
        let lines_out: Value = serde_json::from_str(
            &pobr_wasm::localize_lines_detailed_json(
                "zh-CN",
                &json!(["+50 to maximum Life"]).to_string(),
            )
            .unwrap(),
        )
        .unwrap();
        assert_ne!(lines_out[0]["text"], "+50 to maximum Life");

        let en_out: Value = serde_json::from_str(
            &pobr_wasm::localize_lines_detailed_json(
                "en-US",
                &json!(["+50 to maximum Life"]).to_string(),
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(en_out[0]["text"], "+50 to maximum Life");

        // Strict itemClass with explicit id vs id: null vs omitted id.
        let names_out: Value = serde_json::from_str(
            &pobr_wasm::localize_names_detailed_json(
                "zh-CN",
                &json!([
                    { "kind": "itemClass", "id": "Ring", "name": "Rings" },
                    { "kind": "itemClass", "id": null, "name": "Rings" },
                    { "kind": "itemClass", "id": "UnknownClass", "name": "Rings" }
                ])
                .to_string(),
            )
            .unwrap(),
        )
        .unwrap();
        assert_ne!(names_out[0]["text"], "Rings");
        assert_eq!(names_out[1]["text"], "Rings");
        assert_eq!(names_out[2]["text"], "Rings");

        let tw_ring_class: Value = serde_json::from_str(
            &pobr_wasm::localize_names_detailed_json(
                "zh-TW",
                &json!([{ "kind": "itemClass", "id": "Ring", "name": "Rings" }]).to_string(),
            )
            .unwrap(),
        )
        .unwrap();
        assert_ne!(tw_ring_class[0]["text"], "Rings");

        // Connectivity check runs cleanly against the real tree.
        let conn: Value = serde_json::from_str(
            &pobr_wasm::check_tree_connectivity_json(
                &json!({ "allocated": [], "root": null }).to_string(),
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(conn["disconnected"], false);
    })
    .join()
    .unwrap();
}

#[test]
fn invalid_display_sidecar_is_rejected_and_not_cached_across_reinit() {
    std::thread::spawn(|| {
        let dir = pobr_gamedata::current_data_dir();
        stage_dir_recursive(&dir, &dir);
        // Overwrite zh-CN display_texts.json with a wrong patch identity.
        pobr_wasm::stage_data_file(
            "i18n/zh-CN/display_texts.json",
            r#"{"schema":"pobr-native-display-texts/v1","game_patch":"other","locale":"zh-CN"}"#,
        );
        pobr_wasm::init_staged_data_verified().expect("init with bad sidecar");

        let err = parse_api_error(
            pobr_wasm::localize_lines_detailed_json("zh-CN", r#"["Life"]"#).unwrap_err(),
        );
        assert_eq!(err["code"], "internal");
        assert!(err["message"].as_str().unwrap().contains("identity"));

        // Re-initializing with valid files clears caches and recovers.
        stage_dir_recursive(&dir, &dir);
        pobr_wasm::init_staged_data_verified().expect("re-init clean pack");
        let ok: Value = serde_json::from_str(
            &pobr_wasm::localize_lines_detailed_json("zh-CN", r#"["+50 to maximum Life"]"#)
                .unwrap(),
        )
        .unwrap();
        assert_ne!(ok[0]["text"], "+50 to maximum Life");
    })
    .join()
    .unwrap();
}
