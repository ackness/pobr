//! Evergreen `rules/` verifier (`pobr-pack verify-rules`).
//!
//! Enforces the invariants in `rules/README.md`:
//! 1. No patch stamps (`game_patch`, `facts_manifest_sha256`, `source_audit`) inside
//!    `rules/policies/*.json`, and no local machine paths (`/Users/`, `/home/`, `C:\`) inside
//!    any `rules/` JSON file.
//! 2. `passive-tree.json` retains a valid 64-hex `qualification.context_sha256`.
//! 3. All required policy, engine, and common rule files exist and parse as strict JSON.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use serde::Deserialize;
use serde_json::Value;

use crate::facts::trust::{read_regular, require, strict_json};
use crate::{ordinary_facts, projections};

pub(crate) const EXPECTED_POLICIES: [&str; 20] = [
    "actors-minion-links.json",
    "actors-minions.json",
    "actors-spectres.json",
    "base-items-inherited-tags.json",
    "boss-poise.json",
    "catalysts.json",
    "gem-effects.json",
    "gem-quality.json",
    "item-granted-skills.json",
    "jewel-radii.json",
    "passive-jewels.json",
    "passive-tree.json",
    "runtime-constants.json",
    "skill-overrides.json",
    "socketables.json",
    "stat-descriptions.json",
    "stat-set-codec.json",
    "unarmed-data.json",
    "uniques.json",
    "weapon-types.json",
];

pub(crate) const EXPECTED_ENGINE_BASE: [&str; 1] = ["enemy_presets.json"];

pub(crate) const EXPECTED_ENGINE_OVERLAY: [&str; 4] = [
    "config_options.json",
    "curse_priority.json",
    "mod_parser_rules.json",
    "skill_stat_map.json",
];

pub(crate) const EXPECTED_COMMON: [&str; 4] = [
    "buff_definitions.json",
    "high_precision_mods.json",
    "local_mods.json",
    "special_mods.json",
];

const FORBIDDEN_POLICY_KEYS: [&str; 3] = ["game_patch", "facts_manifest_sha256", "source_audit"];

pub(crate) fn verify_rules_dir(rules_dir: &Path) -> Result<String, String> {
    let policies_dir = rules_dir.join("policies");
    let actual_policies = list_json_files(&policies_dir)?;
    let expected_policies: BTreeSet<String> =
        EXPECTED_POLICIES.iter().map(|s| (*s).to_owned()).collect();
    require(
        actual_policies == expected_policies,
        &format!(
            "rules/policies/ inventory mismatch: expected {:?}, got {:?}",
            expected_policies, actual_policies
        ),
    )?;

    for name in EXPECTED_POLICIES {
        let path = policies_dir.join(name);
        let raw = read_regular(&path)?;
        let text = std::str::from_utf8(&raw).map_err(|e| format!("{name}: {e}"))?;
        require(
            !contains_local_machine_path(text),
            &format!("rules/policies/{name} contains a local machine path"),
        )?;
        let doc = strict_json(&raw).map_err(|e| format!("rules/policies/{name}: {e}"))?;
        check_no_forbidden_keys(&doc, name)?;
        validate_policy_schema(name, doc).map_err(|e| format!("rules/policies/{name}: {e}"))?;
    }

    verify_exact_json_dir(&rules_dir.join("engine/base"), &EXPECTED_ENGINE_BASE)?;
    verify_exact_json_dir(&rules_dir.join("engine/overlay"), &EXPECTED_ENGINE_OVERLAY)?;
    verify_exact_json_dir(&rules_dir.join("common"), &EXPECTED_COMMON)?;

    Ok(format!(
        "verified rules/: {} policies, {} engine files, {} common overlays",
        EXPECTED_POLICIES.len(),
        EXPECTED_ENGINE_BASE.len() + EXPECTED_ENGINE_OVERLAY.len(),
        EXPECTED_COMMON.len()
    ))
}

fn verify_exact_json_dir(dir: &Path, expected: &[&str]) -> Result<(), String> {
    let actual = list_json_files(dir)?;
    let expected_set: BTreeSet<String> = expected.iter().map(|s| (*s).to_owned()).collect();
    require(
        actual == expected_set,
        &format!(
            "{} inventory mismatch: expected {:?}, got {:?}",
            dir.display(),
            expected_set,
            actual
        ),
    )?;
    for name in expected {
        let raw = read_regular(&dir.join(name))?;
        let text =
            std::str::from_utf8(&raw).map_err(|e| format!("{}/{name}: {e}", dir.display()))?;
        require(
            !contains_local_machine_path(text),
            &format!("{}/{name} contains a local machine path", dir.display()),
        )?;
        strict_json(&raw).map_err(|e| format!("{}/{name}: {e}", dir.display()))?;
    }
    Ok(())
}

fn contains_local_machine_path(text: &str) -> bool {
    if text.contains("/Users/") || text.contains("/home/") {
        return true;
    }
    let bytes = text.as_bytes();
    for i in 0..bytes.len().saturating_sub(2) {
        if bytes[i].is_ascii_alphabetic()
            && bytes[i + 1] == b':'
            && matches!(bytes[i + 2], b'/' | b'\\')
        {
            let preceded_by_scheme_char = i > 0
                && (bytes[i - 1].is_ascii_alphanumeric()
                    || matches!(bytes[i - 1], b'_' | b'+' | b'-' | b'.'));
            if !preceded_by_scheme_char {
                return true;
            }
        }
    }
    false
}

fn validate_policy_schema(name: &str, doc: Value) -> Result<(), String> {
    if ordinary_facts::validate_policy_doc(name, doc.clone())? {
        return Ok(());
    }
    match name {
        "catalysts.json" => projections::catalysts::validate_policy_doc(doc),
        "item-granted-skills.json" => projections::item_granted_skills::validate_policy_doc(doc),
        "jewel-radii.json" => projections::jewel_radii::validate_policy_doc(doc),
        "passive-jewels.json" => projections::passive_jewels::validate_policy_doc(doc),
        "unarmed-data.json" => projections::unarmed_data::validate_policy_doc(doc),
        "uniques.json" => validate_uniques_policy_doc(doc),
        "weapon-types.json" => projections::weapon_types::validate_policy_doc(doc),
        other => Err(format!("no schema validator registered for policy {other}")),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UniquesPolicySchema {
    schema: String,
    statement: String,
    #[serde(default)]
    #[expect(
        dead_code,
        reason = "field validated structurally via serde deny_unknown_fields"
    )]
    implicit_display_skills: BTreeMap<String, String>,
    #[serde(default)]
    #[expect(
        dead_code,
        reason = "field validated structurally via serde deny_unknown_fields"
    )]
    unrendered_stats: BTreeSet<String>,
    #[expect(
        dead_code,
        reason = "field validated structurally via serde deny_unknown_fields"
    )]
    item_class_to_type: BTreeMap<String, String>,
    entries: Vec<CuratedUniqueSchema>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CuratedUniqueSchema {
    name: String,
    base_item_id: String,
    #[serde(default)]
    #[expect(
        dead_code,
        reason = "field validated structurally via serde deny_unknown_fields"
    )]
    extra_implicit_mod_ids: Vec<String>,
    #[serde(default)]
    #[expect(
        dead_code,
        reason = "field validated structurally via serde deny_unknown_fields"
    )]
    granted_skill_mod_ids: Vec<String>,
    #[serde(default)]
    explicit_mod_ids: Vec<String>,
    #[serde(default)]
    #[expect(
        dead_code,
        reason = "field validated structurally via serde deny_unknown_fields"
    )]
    limited_to_from_table: bool,
    #[serde(default)]
    mod_pools: Vec<ModPoolSchema>,
    #[serde(default)]
    #[expect(
        dead_code,
        reason = "field validated structurally via serde deny_unknown_fields"
    )]
    provenance: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ModPoolSchema {
    selector: ModPoolSelectorSchema,
    groups: Vec<u32>,
    #[serde(default)]
    #[expect(
        dead_code,
        reason = "field validated structurally via serde deny_unknown_fields"
    )]
    desecrated: bool,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum ModPoolSelectorSchema {
    SpawnWeightTag {
        tag: String,
    },
    IdPrefixes {
        prefixes: Vec<String>,
        #[expect(
            dead_code,
            reason = "field validated structurally via serde deny_unknown_fields"
        )]
        domain: i32,
        #[expect(
            dead_code,
            reason = "field validated structurally via serde deny_unknown_fields"
        )]
        generation_type: i32,
    },
}

fn validate_uniques_policy_doc(doc: Value) -> Result<(), String> {
    let policy: UniquesPolicySchema =
        serde_json::from_value(doc).map_err(|e| format!("uniques policy: {e}"))?;
    require(
        policy.schema == "pobr-uniques-policy/v1" && !policy.statement.trim().is_empty(),
        "uniques: policy schema or statement mismatch",
    )?;
    let mut seen_names = BTreeSet::new();
    for entry in &policy.entries {
        require(
            !entry.name.trim().is_empty() && !entry.base_item_id.trim().is_empty(),
            "uniques: policy entry has empty name or base_item_id",
        )?;
        require(
            seen_names.insert(entry.name.as_str()),
            &format!("uniques: duplicate policy entry {:?}", entry.name),
        )?;
        require(
            !entry.explicit_mod_ids.is_empty() || !entry.mod_pools.is_empty(),
            &format!(
                "uniques: policy entry {:?} must declare explicit_mod_ids or mod_pools",
                entry.name
            ),
        )?;
        let mut seen_groups = BTreeSet::new();
        for pool in &entry.mod_pools {
            require(
                !pool.groups.is_empty(),
                &format!(
                    "uniques: policy entry {:?} has pool with empty groups",
                    entry.name
                ),
            )?;
            for &group in &pool.groups {
                require(
                    group > 0,
                    &format!(
                        "uniques: policy entry {:?} has non-positive pool group {group}",
                        entry.name
                    ),
                )?;
                require(
                    seen_groups.insert(group),
                    &format!(
                        "uniques: policy entry {:?} has duplicate pool group {group}",
                        entry.name
                    ),
                )?;
            }
            match &pool.selector {
                ModPoolSelectorSchema::SpawnWeightTag { tag } => {
                    require(
                        !tag.trim().is_empty(),
                        &format!(
                            "uniques: policy entry {:?} has empty spawn_weight_tag",
                            entry.name
                        ),
                    )?;
                }
                ModPoolSelectorSchema::IdPrefixes { prefixes, .. } => {
                    require(
                        !prefixes.is_empty() && prefixes.iter().all(|p| !p.trim().is_empty()),
                        &format!(
                            "uniques: policy entry {:?} has empty id_prefixes",
                            entry.name
                        ),
                    )?;
                }
            }
        }
    }
    Ok(())
}

fn list_json_files(dir: &Path) -> Result<BTreeSet<String>, String> {
    let dir_meta = fs::symlink_metadata(dir).map_err(|e| format!("stat {}: {e}", dir.display()))?;
    require(
        !dir_meta.file_type().is_symlink() && dir_meta.is_dir(),
        &format!("{}: regular non-symlink directory required", dir.display()),
    )?;
    let mut names = BTreeSet::new();
    for entry in fs::read_dir(dir).map_err(|e| format!("read {}: {e}", dir.display()))? {
        let entry = entry.map_err(|e| format!("dir entry in {}: {e}", dir.display()))?;
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| format!("non-UTF8 file in {}", dir.display()))?;
        let file_type = entry
            .file_type()
            .map_err(|e| format!("file type for {}/{name}: {e}", dir.display()))?;
        require(
            !file_type.is_symlink() && file_type.is_file(),
            &format!(
                "{}/{name}: unexpected non-regular entry (symlink or subdirectory forbidden)",
                dir.display()
            ),
        )?;
        require(
            name.ends_with(".json"),
            &format!("{}/{name}: unexpected non-.json file", dir.display()),
        )?;
        names.insert(name);
    }
    Ok(names)
}

fn check_no_forbidden_keys(value: &Value, policy_name: &str) -> Result<(), String> {
    match value {
        Value::Object(map) => {
            for (k, v) in map {
                require(
                    !FORBIDDEN_POLICY_KEYS.contains(&k.as_str()),
                    &format!("rules/policies/{policy_name} contains forbidden per-patch key {k:?}"),
                )?;
                check_no_forbidden_keys(v, policy_name)?;
            }
        }
        Value::Array(items) => {
            for item in items {
                check_no_forbidden_keys(item, policy_name)?;
            }
        }
        _ => {}
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn repo_rules_directory_satisfies_all_evergreen_invariants() {
        let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let rules_dir = repo_root.join("rules");
        let summary = verify_rules_dir(&rules_dir).expect("rules/ must pass verify-rules");
        assert!(summary.contains("20 policies"));
        assert!(summary.contains("5 engine files"));
        assert!(summary.contains("4 common overlays"));
        for shared in ["local_mods.json", "special_mods.json"] {
            let a = fs::read(rules_dir.join("common").join(shared)).expect(shared);
            let b = fs::read(repo_root.join("data/overlay-common").join(shared)).expect(shared);
            assert_eq!(
                a, b,
                "rules/common/{shared} and data/overlay-common/{shared} must remain byte-identical"
            );
        }
    }

    #[test]
    fn local_machine_path_check_catches_case_insensitive_drives_without_flagging_urls() {
        assert!(contains_local_machine_path("/Users/alice/pobr"));
        assert!(contains_local_machine_path("/home/bob/pobr"));
        assert!(contains_local_machine_path(r#""C:\\Users\\alice""#));
        assert!(contains_local_machine_path(r#""c:/Users/alice""#));
        assert!(contains_local_machine_path(r#""D:\\repo\\pobr""#));
        assert!(contains_local_machine_path(r#""d:/work/file.json""#));
        assert!(!contains_local_machine_path(
            "https://github.com/ackness/pobr"
        ));
        assert!(!contains_local_machine_path("http://example.com/path"));
        assert!(!contains_local_machine_path("plain stat text: +10%"));
    }

    #[test]
    fn verify_rules_rejects_bad_policy_schemas_empty_objects_and_stray_entries() {
        use std::sync::atomic::{AtomicU64, Ordering};

        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
        let tmp =
            std::env::temp_dir().join(format!("pobr-verify-rules-{}-{seq}", std::process::id()));
        let repo_rules = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../rules");

        fn copy_rules(src: &Path, dst: &Path) {
            for rel_dir in ["policies", "engine/base", "engine/overlay", "common"] {
                let s = src.join(rel_dir);
                let d = dst.join(rel_dir);
                fs::create_dir_all(&d).unwrap();
                for entry in fs::read_dir(&s).unwrap() {
                    let entry = entry.unwrap();
                    fs::copy(entry.path(), d.join(entry.file_name())).unwrap();
                }
            }
        }

        // Baseline copy must pass.
        copy_rules(&repo_rules, &tmp);
        verify_rules_dir(&tmp).expect("copied rules/ must pass");

        // Typo field in a policy without a prior dedicated unit test (e.g. boss-poise.json).
        {
            let p = tmp.join("policies/boss-poise.json");
            let orig = fs::read(&p).unwrap();
            let mut doc: Value = serde_json::from_slice(&orig).unwrap();
            doc["typo_field"] = serde_json::json!(123);
            fs::write(&p, serde_json::to_vec(&doc).unwrap()).unwrap();
            let err = verify_rules_dir(&tmp).expect_err("typo field in boss-poise.json must fail");
            assert!(err.contains("boss-poise.json"), "unexpected: {err}");
            fs::write(&p, orig).unwrap();
        }

        // Typo field in uniques.json.
        {
            let p = tmp.join("policies/uniques.json");
            let orig = fs::read(&p).unwrap();
            let mut doc: Value = serde_json::from_slice(&orig).unwrap();
            doc["entries"][0]["bad_key"] = serde_json::json!(true);
            fs::write(&p, serde_json::to_vec(&doc).unwrap()).unwrap();
            let err = verify_rules_dir(&tmp).expect_err("typo field in uniques.json must fail");
            assert!(err.contains("uniques.json"), "unexpected: {err}");
            fs::write(&p, orig).unwrap();
        }

        // Empty object in runtime-constants.json defaults.
        {
            let p = tmp.join("policies/runtime-constants.json");
            let orig = fs::read(&p).unwrap();
            let mut doc: Value = serde_json::from_slice(&orig).unwrap();
            doc["defaults"]["game_constants.json"]["typo"] = serde_json::json!({});
            fs::write(&p, serde_json::to_vec(&doc).unwrap()).unwrap();
            let err = verify_rules_dir(&tmp)
                .expect_err("empty object in runtime-constants.json must fail");
            assert!(err.contains("empty object"), "unexpected: {err}");
            fs::write(&p, orig).unwrap();
        }

        // Non-.json file inside rules/policies/ must be rejected.
        {
            let stray = tmp.join("policies/notes.txt");
            fs::write(&stray, b"stray").unwrap();
            let err = verify_rules_dir(&tmp).expect_err("non-.json file must fail");
            assert!(err.contains("non-.json"), "unexpected: {err}");
            fs::remove_file(&stray).unwrap();
        }

        // Subdirectory inside rules/policies/ must be rejected.
        {
            let subdir = tmp.join("policies/extra-dir");
            fs::create_dir(&subdir).unwrap();
            let err = verify_rules_dir(&tmp).expect_err("subdirectory must fail");
            assert!(err.contains("non-regular"), "unexpected: {err}");
            fs::remove_dir(&subdir).unwrap();
        }

        // Dangling symlink inside rules/policies/ must be rejected.
        #[cfg(unix)]
        {
            let link = tmp.join("policies/dangling.json");
            std::os::unix::fs::symlink(tmp.join("does-not-exist.json"), &link).unwrap();
            let err = verify_rules_dir(&tmp).expect_err("dangling symlink must fail");
            assert!(err.contains("non-regular"), "unexpected: {err}");
            fs::remove_file(&link).unwrap();
        }

        let _ = fs::remove_dir_all(&tmp);
    }
}
