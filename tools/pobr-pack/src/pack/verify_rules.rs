//! Evergreen `rules/` verifier (`pobr-pack verify-rules`).
//!
//! Enforces the invariants in `rules/README.md`:
//! 1. No patch stamps (`game_patch`, `facts_manifest_sha256`, `source_audit`) inside
//!    `rules/policies/*.json`, and no local machine paths (`/Users/`, `/home/`, `C:\`) inside
//!    any `rules/` JSON file.
//! 2. `passive-tree.json` retains a valid 64-hex `base_policy.qualification.context_sha256`.
//! 3. All required policy, engine, and common rule files exist and parse as strict JSON.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use serde_json::Value;

use crate::facts::trust::{read_regular, require, strict_json};
use crate::projections::historical_trees;

pub(crate) const EXPECTED_POLICIES: [&str; 15] = [
    "actors-minion-links.json",
    "actors-minions.json",
    "actors-spectres.json",
    "base-items-inherited-tags.json",
    "boss-poise.json",
    "gem-effects.json",
    "gem-quality.json",
    "historical-trees.json",
    "passive-tree.json",
    "runtime-constants.json",
    "skill-overrides.json",
    "skill-stat-map.json",
    "socketables.json",
    "stat-descriptions.json",
    "stat-set-codec.json",
];

pub(crate) const EXPECTED_ENGINE_BASE: [&str; 4] = [
    "base_player_mods.json",
    "enemy_presets.json",
    "unarmed_data.json",
    "weapon_types.json",
];

pub(crate) const EXPECTED_ENGINE_OVERLAY: [&str; 10] = [
    "catalysts.json",
    "config_options.json",
    "curse_priority.json",
    "item_granted_skills.json",
    "mirage_configs.json",
    "mod_parser_rules.json",
    "passive_jewel_slots.json",
    "passive_jewels.json",
    "special_mods.json",
    "trade_stat_map.json",
];

pub(crate) const EXPECTED_COMMON: [&str; 9] = [
    "boss_poise_thresholds.json",
    "buff_definitions.json",
    "high_precision_mods.json",
    "item_granted_skills.json",
    "local_mods.json",
    "passive_jewel_slots.json",
    "special_mods.json",
    "totem_varieties.json",
    "vendor_name_aliases.json",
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
            !text.contains("/Users/") && !text.contains("/home/") && !text.contains("C:\\\\"),
            &format!("rules/policies/{name} contains a local machine path"),
        )?;
        let doc = strict_json(&raw).map_err(|e| format!("rules/policies/{name}: {e}"))?;
        check_no_forbidden_keys(&doc, name)?;
        if name == "passive-tree.json" {
            let ctx_sha = doc["base_policy"]["qualification"]["context_sha256"]
                .as_str()
                .ok_or("rules/policies/passive-tree.json missing base_policy.qualification.context_sha256")?;
            require(
                ctx_sha.len() == 64
                    && ctx_sha
                        .bytes()
                        .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')),
                "rules/policies/passive-tree.json has invalid qualification.context_sha256",
            )?;
        }
        if name == "historical-trees.json" {
            historical_trees::Policy::load(&path)?;
        }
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
            !text.contains("/Users/") && !text.contains("/home/") && !text.contains("C:\\\\"),
            &format!("{}/{name} contains a local machine path", dir.display()),
        )?;
        strict_json(&raw).map_err(|e| format!("{}/{name}: {e}", dir.display()))?;
    }
    Ok(())
}

fn list_json_files(dir: &Path) -> Result<BTreeSet<String>, String> {
    let mut names = BTreeSet::new();
    for entry in fs::read_dir(dir).map_err(|e| format!("read {}: {e}", dir.display()))? {
        let entry = entry.map_err(|e| format!("dir entry in {}: {e}", dir.display()))?;
        let path = entry.path();
        if path.is_file() {
            let name = entry
                .file_name()
                .into_string()
                .map_err(|_| format!("non-UTF8 file in {}", dir.display()))?;
            if name.ends_with(".json") {
                names.insert(name);
            }
        }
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
        assert!(summary.contains("15 policies"));
        assert!(summary.contains("14 engine files"));
        assert!(summary.contains("9 common overlays"));
        for shared in ["local_mods.json", "special_mods.json"] {
            let a = fs::read(rules_dir.join("common").join(shared)).expect(shared);
            let b = fs::read(repo_root.join("data/overlay-common").join(shared)).expect(shared);
            assert_eq!(
                a, b,
                "rules/common/{shared} and data/overlay-common/{shared} must remain byte-identical"
            );
        }
    }
}
