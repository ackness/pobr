//! Reachability pruning for the emitted runtime snapshot.
//!
//! Runs at the end of `pobr-pack` after all domain projections have consumed the
//! full upstream facts, trimming non-player mod domains, unreachable monster/NPC
//! skills, and unreferenced stat-registry / stat-description entries while
//! keeping every player, item, jewel, flask, charm, minion, spectre, totem,
//! rule, and transitive reference intact.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::Path;

use serde_json::Value;

use crate::facts::trust::read_regular;
use crate::ordinary_facts::compact_bytes;

/// Mod domains that can appear on player-equippable items, flasks, charms,
/// jewels, crafted/desecrated/conqueror/reforged/incursion-limb/assassin gear.
const PLAYER_MOD_DOMAINS: &[u32] = &[1, 2, 10, 11, 22, 27, 28, 29, 30, 39, 40];

/// Known non-player mod domains (monster, chest, strongbox, area/map, sanctum,
/// atlas, leaguestone, scarab, dummy, delve, synthesis, heist, expedition,
/// memory, tower, ultimatum, vault key). Any domain outside the union of
/// `PLAYER_MOD_DOMAINS` and `NON_PLAYER_MOD_DOMAINS` fails closed so future
/// PoE2 patches cannot silently drop new player gear domains.
const NON_PLAYER_MOD_DOMAINS: &[u32] = &[
    3, 4, 5, 6, 8, 12, 13, 15, 16, 18, 19, 20, 21, 23, 24, 25, 31, 33, 34, 36, 37, 38,
];

/// Fallback/default engine effect IDs kept unconditionally even if absent from
/// `skill_gems.json` or `rules/`.
const BUILTIN_EFFECT_IDS: &[&str] = &[
    "Melee",
    "PlayerMelee",
    "DefaultAttack",
    "WeaponAttack",
    "UnarmedAttack",
];

const DERIVED_SKILL_FILES: &[&str] = &[
    "base/granted_effects.json",
    "base/granted_effect_stat_sets.json",
    "base/granted_effect_levels.json",
    "overlay/skill_overrides.json",
    "overlay/stat_set_labels.json",
];

/// Prunes unreachable monster/NPC skills, non-player mod domains, and
/// unreferenced stat/description records from `snapshot` in place.
pub(crate) fn prune_snapshot(
    snapshot: &mut BTreeMap<String, Vec<u8>>,
    common_files: &BTreeMap<String, Vec<u8>>,
    rules_dir: &Path,
) -> Result<(), String> {
    // 1. Collect all string tokens from non-i18n, non-pruned snapshot tables,
    //    `overlay-common/*`, and evergreen `rules/**/*.json`.
    let mut base_strings = HashSet::new();
    for (rel, bytes) in snapshot.iter() {
        if rel.starts_with("i18n/")
            || rel == "base/mods.json"
            || rel == "base/stats.json"
            || rel == "overlay/stat_descriptions.json"
            || DERIVED_SKILL_FILES.contains(&rel.as_str())
        {
            continue;
        }
        collect_json_bytes(bytes, rel, &mut base_strings)?;
    }
    for (rel, bytes) in common_files {
        collect_json_bytes(bytes, rel, &mut base_strings)?;
    }
    collect_rules_json(rules_dir, &mut base_strings)?;

    // 2. Prune `base/mods.json` to player mod domains + explicitly referenced mod IDs,
    //    failing closed on any unclassified mod domain from a future game patch.
    if let Some(mods_bytes) = snapshot.get("base/mods.json") {
        let mut mods_val = parse_json(mods_bytes, "base/mods.json")?;
        let arr = mods_val
            .as_array_mut()
            .ok_or("prune base/mods.json: expected root JSON array")?;
        let mut unknown_domains: BTreeSet<u32> = BTreeSet::new();
        for entry in arr.iter() {
            let id = entry
                .get("id")
                .and_then(Value::as_str)
                .ok_or("prune base/mods.json: mod entry missing string `id`")?;
            let Some(domain) = entry
                .get("domain")
                .and_then(Value::as_u64)
                .and_then(|d| u32::try_from(d).ok())
            else {
                return Err(format!(
                    "prune base/mods.json: mod {id:?} missing valid integer domain"
                ));
            };
            if !PLAYER_MOD_DOMAINS.contains(&domain) && !NON_PLAYER_MOD_DOMAINS.contains(&domain) {
                unknown_domains.insert(domain);
            }
        }
        if !unknown_domains.is_empty() {
            return Err(format!(
                "prune base/mods.json: unclassified mod domain(s) {unknown_domains:?}; \
                 classify in PLAYER_MOD_DOMAINS or NON_PLAYER_MOD_DOMAINS in prune.rs"
            ));
        }
        arr.retain(|entry| {
            let domain_ok = entry
                .get("domain")
                .and_then(Value::as_u64)
                .and_then(|d| u32::try_from(d).ok())
                .is_some_and(|d| PLAYER_MOD_DOMAINS.contains(&d));
            let id_ok = entry
                .get("id")
                .and_then(Value::as_str)
                .is_some_and(|id| id.ends_with("Player") || base_strings.contains(id));
            domain_ok || id_ok
        });
        collect_value_strings(&mods_val, &mut base_strings);
        snapshot.insert("base/mods.json".into(), compact_bytes(&mods_val)?);
    }

    // 3. Prune the 5 derived skill files via transitive reachability closure.
    let mut stat_universe = base_strings;
    prune_skill_family(snapshot, &mut stat_universe)?;

    // 4. Prune `overlay/stat_descriptions.json` to stats present in `stat_universe`,
    //    then extend `stat_universe` with every retained descriptor/stat key.
    prune_stat_descriptions(snapshot, &mut stat_universe)?;

    // 5. Prune `base/stats.json` to `stat_universe`.
    if let Some(stats_bytes) = snapshot.get("base/stats.json") {
        let mut stats_val = parse_json(stats_bytes, "base/stats.json")?;
        let arr = stats_val
            .as_array_mut()
            .ok_or("prune base/stats.json: expected root JSON array")?;
        for entry in arr.iter() {
            if entry.get("id").and_then(Value::as_str).is_none() {
                return Err("prune base/stats.json: stat entry missing string `id`".into());
            }
        }
        arr.retain(|entry| {
            entry
                .get("id")
                .and_then(Value::as_str)
                .is_some_and(|id| stat_universe.contains(id))
        });
        snapshot.insert("base/stats.json".into(), compact_bytes(&stats_val)?);
    }

    Ok(())
}

fn prune_skill_family(
    snapshot: &mut BTreeMap<String, Vec<u8>>,
    roots: &mut HashSet<String>,
) -> Result<(), String> {
    let mut ge_val = snapshot
        .get("base/granted_effects.json")
        .map(|b| parse_json(b, "base/granted_effects.json"))
        .transpose()?;
    let mut gess_val = snapshot
        .get("base/granted_effect_stat_sets.json")
        .map(|b| parse_json(b, "base/granted_effect_stat_sets.json"))
        .transpose()?;
    let mut gel_val = snapshot
        .get("base/granted_effect_levels.json")
        .map(|b| parse_json(b, "base/granted_effect_levels.json"))
        .transpose()?;

    // Build indices of known granted effect IDs -> positions for transitive traversal.
    let mut ge_index: HashMap<String, usize> = HashMap::new();
    let mut always_keep_ids: Vec<String> = Vec::new();
    if let Some(arr) = ge_val.as_ref().and_then(Value::as_array) {
        for (idx, item) in arr.iter().enumerate() {
            if let Some(id) = item.get("id").and_then(Value::as_str) {
                ge_index.insert(id.to_owned(), idx);
                // Keep all support gems and `*Player` effects (covers engine-referenced
                // player skills like `DodgeRollPlayer`, weapon default melee attacks,
                // and player-skill fixtures not linked from `skill_gems.json`).
                if item.get("is_support").and_then(Value::as_bool) == Some(true)
                    || id.ends_with("Player")
                {
                    always_keep_ids.push(id.to_owned());
                }
            }
        }
    }
    let mut gess_index: HashMap<String, usize> = HashMap::new();
    if let Some(arr) = gess_val.as_ref().and_then(Value::as_array) {
        for (idx, item) in arr.iter().enumerate() {
            if let Some(id) = item.get("effect_id").and_then(Value::as_str) {
                gess_index.insert(id.to_owned(), idx);
            }
        }
    }

    let mut reachable: HashSet<String> = HashSet::new();
    let mut queue: Vec<String> = Vec::new();
    let mut enqueue = |id: &str| {
        if (ge_index.contains_key(id) || gess_index.contains_key(id))
            && reachable.insert(id.to_owned())
        {
            queue.push(id.to_owned());
        }
    };

    for &builtin in BUILTIN_EFFECT_IDS {
        enqueue(builtin);
    }
    for id in &always_keep_ids {
        enqueue(id);
    }
    for id in ge_index.keys() {
        if roots.contains(id) {
            enqueue(id);
        }
    }
    for id in gess_index.keys() {
        if roots.contains(id) {
            enqueue(id);
        }
    }

    // Transitive closure across granted_effects, granted_effect_stat_sets, and levels.
    let mut scratch = HashSet::new();
    while let Some(effect_id) = queue.pop() {
        scratch.clear();
        if let Some(&idx) = ge_index.get(&effect_id)
            && let Some(item) = ge_val
                .as_ref()
                .and_then(Value::as_array)
                .and_then(|a| a.get(idx))
        {
            collect_value_strings(item, &mut scratch);
        }
        if let Some(&idx) = gess_index.get(&effect_id)
            && let Some(item) = gess_val
                .as_ref()
                .and_then(Value::as_array)
                .and_then(|a| a.get(idx))
        {
            collect_value_strings(item, &mut scratch);
        }
        if let Some(item) = gel_val
            .as_ref()
            .and_then(Value::as_object)
            .and_then(|m| m.get(&effect_id))
        {
            collect_value_strings(item, &mut scratch);
        }
        for token in scratch.drain() {
            if (ge_index.contains_key(&token) || gess_index.contains_key(&token))
                && reachable.insert(token.clone())
            {
                queue.push(token.clone());
            }
            roots.insert(token);
        }
    }

    if let Some(mut val) = ge_val.take() {
        let arr = val
            .as_array_mut()
            .ok_or("prune base/granted_effects.json: expected root JSON array")?;
        for item in arr.iter() {
            if item.get("id").and_then(Value::as_str).is_none() {
                return Err(
                    "prune base/granted_effects.json: effect entry missing string `id`".into(),
                );
            }
        }
        arr.retain(|item| {
            item.get("id")
                .and_then(Value::as_str)
                .is_some_and(|id| reachable.contains(id))
        });
        snapshot.insert("base/granted_effects.json".into(), compact_bytes(&val)?);
    }

    if let Some(mut val) = gess_val.take() {
        let arr = val
            .as_array_mut()
            .ok_or("prune base/granted_effect_stat_sets.json: expected root JSON array")?;
        for item in arr.iter() {
            if item.get("effect_id").and_then(Value::as_str).is_none() {
                return Err(
                    "prune base/granted_effect_stat_sets.json: entry missing string `effect_id`"
                        .into(),
                );
            }
        }
        arr.retain(|item| {
            item.get("effect_id")
                .and_then(Value::as_str)
                .is_some_and(|id| reachable.contains(id))
        });
        snapshot.insert(
            "base/granted_effect_stat_sets.json".into(),
            compact_bytes(&val)?,
        );
    }

    if let Some(mut val) = gel_val.take() {
        let map = val
            .as_object_mut()
            .ok_or("prune base/granted_effect_levels.json: expected root JSON object")?;
        map.retain(|k, _| reachable.contains(k));
        snapshot.insert(
            "base/granted_effect_levels.json".into(),
            compact_bytes(&val)?,
        );
    }

    if let Some(so_bytes) = snapshot.get("overlay/skill_overrides.json") {
        let mut val = parse_json(so_bytes, "overlay/skill_overrides.json")?;
        let arr = val
            .get_mut("overrides")
            .and_then(Value::as_array_mut)
            .ok_or("prune overlay/skill_overrides.json: missing `overrides` array")?;
        for entry in arr.iter() {
            if entry.get("skill").and_then(Value::as_str).is_none() {
                return Err(
                    "prune overlay/skill_overrides.json: override entry missing string `skill`"
                        .into(),
                );
            }
        }
        // Keep reachable skills as well as explicitly policy-declared virtual skills
        // (such as `EnemyExplode` in `rules/policies/skill-overrides.json`) present in `roots`.
        arr.retain(|entry| {
            entry
                .get("skill")
                .and_then(Value::as_str)
                .is_some_and(|id| reachable.contains(id) || roots.contains(id))
        });
        collect_value_strings(&val, roots);
        snapshot.insert("overlay/skill_overrides.json".into(), compact_bytes(&val)?);
    }

    if let Some(ssl_bytes) = snapshot.get("overlay/stat_set_labels.json") {
        let mut val = parse_json(ssl_bytes, "overlay/stat_set_labels.json")?;
        let arr = val
            .get_mut("labels")
            .and_then(Value::as_array_mut)
            .ok_or("prune overlay/stat_set_labels.json: missing `labels` array")?;
        for entry in arr.iter() {
            if entry.get("skill").and_then(Value::as_str).is_none() {
                return Err(
                    "prune overlay/stat_set_labels.json: label entry missing string `skill`".into(),
                );
            }
        }
        arr.retain(|entry| {
            entry
                .get("skill")
                .and_then(Value::as_str)
                .is_some_and(|id| reachable.contains(id))
        });
        collect_value_strings(&val, roots);
        snapshot.insert("overlay/stat_set_labels.json".into(), compact_bytes(&val)?);
    }

    Ok(())
}

fn prune_stat_descriptions(
    snapshot: &mut BTreeMap<String, Vec<u8>>,
    stat_universe: &mut HashSet<String>,
) -> Result<(), String> {
    let Some(bytes) = snapshot.get("overlay/stat_descriptions.json") else {
        return Ok(());
    };
    let mut doc = parse_json(bytes, "overlay/stat_descriptions.json")?;
    let scopes = doc
        .get_mut("scopes")
        .and_then(Value::as_object_mut)
        .ok_or("prune overlay/stat_descriptions.json: missing `scopes` object")?;

    // Pass 1: fixed-point expansion across all scopes so any sibling stat pulled in by
    // a retained compound/descriptor entry is visible to `single`, `unrendered`, and all
    // other scopes before pruning.
    loop {
        let mut added = false;
        for scope in scopes.values() {
            let Some(scope_obj) = scope.as_object() else {
                continue;
            };
            for section in ["descriptors", "compound"] {
                let Some(map) = scope_obj.get(section).and_then(Value::as_object) else {
                    continue;
                };
                for (key, entry) in map {
                    let members = entry.get("member_stats").and_then(Value::as_array);
                    let matched = stat_universe.contains(key)
                        || members.is_some_and(|arr| {
                            arr.iter()
                                .filter_map(Value::as_str)
                                .any(|m| stat_universe.contains(m))
                        });
                    if matched {
                        if stat_universe.insert(key.clone()) {
                            added = true;
                        }
                        if let Some(arr) = members {
                            for m in arr.iter().filter_map(Value::as_str) {
                                if stat_universe.insert(m.to_owned()) {
                                    added = true;
                                }
                            }
                        }
                    }
                }
            }
        }
        if !added {
            break;
        }
    }

    // Pass 2: uniformly prune every section in every scope against the closed universe.
    for scope in scopes.values_mut() {
        let Some(scope_obj) = scope.as_object_mut() else {
            continue;
        };

        let mut used_lookups: HashSet<String> = HashSet::new();
        if let Some(descriptors) = scope_obj
            .get_mut("descriptors")
            .and_then(Value::as_object_mut)
        {
            // Pass 1 already inserted every matched descriptor's key into `stat_universe`.
            descriptors.retain(|key, desc| {
                let keep = stat_universe.contains(key);
                if keep && let Some(branches) = desc.get("branches").and_then(Value::as_array) {
                    for branch in branches {
                        if let Some(lookups) = branch.get("lookups").and_then(Value::as_array) {
                            for handler in lookups.iter().filter_map(Value::as_str) {
                                used_lookups.insert(handler.to_owned());
                            }
                        }
                    }
                }
                keep
            });
        }

        if let Some(single) = scope_obj.get_mut("single").and_then(Value::as_object_mut) {
            single.retain(|key, _| stat_universe.contains(key));
        }

        if let Some(compound) = scope_obj.get_mut("compound").and_then(Value::as_object_mut) {
            compound.retain(|key, _| stat_universe.contains(key));
        }

        if let Some(unrendered) = scope_obj
            .get_mut("unrendered")
            .and_then(Value::as_array_mut)
        {
            unrendered.retain(|item| item.as_str().is_some_and(|s| stat_universe.contains(s)));
        }

        if let Some(lookup_values) = scope_obj
            .get_mut("lookup_values")
            .and_then(Value::as_object_mut)
        {
            lookup_values.retain(|k, _| used_lookups.contains(k));
        }
    }

    snapshot.insert(
        "overlay/stat_descriptions.json".into(),
        compact_bytes(&doc)?,
    );
    Ok(())
}

fn parse_json(bytes: &[u8], label: &str) -> Result<Value, String> {
    serde_json::from_slice(bytes).map_err(|e| format!("prune {label}: {e}"))
}

fn collect_json_bytes(bytes: &[u8], label: &str, out: &mut HashSet<String>) -> Result<(), String> {
    let val = parse_json(bytes, label)?;
    collect_value_strings(&val, out);
    Ok(())
}

fn collect_value_strings(val: &Value, out: &mut HashSet<String>) {
    match val {
        Value::String(s) => {
            if !s.is_empty() {
                out.insert(s.clone());
            }
        }
        Value::Array(items) => {
            for item in items {
                collect_value_strings(item, out);
            }
        }
        Value::Object(map) => {
            for (k, v) in map {
                if k == "_meta" {
                    continue;
                }
                if !k.is_empty() {
                    out.insert(k.clone());
                }
                collect_value_strings(v, out);
            }
        }
        _ => {}
    }
}

fn collect_rules_json(dir: &Path, out: &mut HashSet<String>) -> Result<(), String> {
    let dir_meta = fs::symlink_metadata(dir).map_err(|e| {
        format!(
            "prune missing or unreadable rules dir {}: {e}",
            dir.display()
        )
    })?;
    if dir_meta.file_type().is_symlink() || !dir_meta.is_dir() {
        return Err(format!(
            "prune rules dir must be a real directory (not symlink): {}",
            dir.display()
        ));
    }
    let mut entries: Vec<_> = fs::read_dir(dir)
        .map_err(|e| format!("prune read rules dir {}: {e}", dir.display()))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("prune read rules entry {}: {e}", dir.display()))?;
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let path = entry.path();
        let meta = fs::symlink_metadata(&path)
            .map_err(|e| format!("prune stat {}: {e}", path.display()))?;
        if meta.file_type().is_symlink() {
            return Err(format!(
                "prune symlink not allowed in rules dir: {}",
                path.display()
            ));
        }
        if meta.is_dir() {
            collect_rules_json(&path, out)?;
        } else if path.extension().and_then(|s| s.to_str()) == Some("json") {
            let bytes = read_regular(&path)?;
            collect_json_bytes(&bytes, &path.display().to_string(), out)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

    struct TempRulesDir(PathBuf);

    impl TempRulesDir {
        fn new(label: &str) -> Self {
            let id = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!(
                "pobr-pack-prune-{label}-{}-{id}",
                std::process::id()
            ));
            fs::create_dir_all(&dir).expect("create temp rules dir");
            Self(dir)
        }
    }

    impl Drop for TempRulesDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn prunes_non_player_mods_unreachable_monster_skills_and_dead_stats() {
        let mut snap = BTreeMap::new();
        snap.insert(
            "base/skill_gems.json".into(),
            compact_bytes(&json!([
                {"id": "GemFireball", "granted_effect_id": "FireballPlayer"}
            ]))
            .unwrap(),
        );
        snap.insert(
            "base/base_items.json".into(),
            compact_bytes(&json!([
                {"id": "Ring1", "implicits": ["MapImplicitReferenced"]}
            ]))
            .unwrap(),
        );
        snap.insert(
            "base/mods.json".into(),
            compact_bytes(&json!([
                {"id": "PlayerItemMod", "domain": 1, "level": 1, "stats": [{"stat_id": "base_maximum_life", "min": 10, "max": 20}]},
                {"id": "SpiritPossessedPlayer", "domain": 3, "level": 1, "stats": [{"stat_id": "spirit_buff_stat", "min": 1, "max": 1}]},
                {"id": "MonsterOnlyMod", "domain": 3, "level": 1, "stats": [{"stat_id": "monster_only_stat", "min": 1, "max": 1}]},
                {"id": "MapImplicitReferenced", "domain": 6, "level": 1, "stats": [{"stat_id": "referenced_map_stat", "min": 1, "max": 1}]}
            ]))
            .unwrap(),
        );
        snap.insert(
            "base/granted_effects.json".into(),
            compact_bytes(&json!([
                {"id": "FireballPlayer", "is_support": false, "stat_set": "FireballSecondary"},
                {"id": "FireballSecondary", "is_support": false},
                {"id": "DodgeRollPlayer", "is_support": false},
                {"id": "SupportAny", "is_support": true},
                {"id": "BossSkyBeam", "is_support": false}
            ]))
            .unwrap(),
        );
        snap.insert(
            "base/granted_effect_stat_sets.json".into(),
            compact_bytes(&json!([
                {"effect_id": "FireballPlayer", "sets": [{"stats": ["fireball_stat"]}]},
                {"effect_id": "FireballSecondary", "sets": [{"stats": ["secondary_stat"]}]},
                {"effect_id": "BossSkyBeam", "sets": [{"stats": ["boss_only_stat"]}]}
            ]))
            .unwrap(),
        );
        snap.insert(
            "base/granted_effect_levels.json".into(),
            compact_bytes(&json!({
                "FireballPlayer": [{"level": 1}],
                "BossSkyBeam": [{"level": 1}]
            }))
            .unwrap(),
        );
        snap.insert(
            "overlay/skill_overrides.json".into(),
            compact_bytes(&json!({
                "overrides": [
                    {"skill": "FireballPlayer", "stat": "base_multiplier"},
                    {"skill": "BossSkyBeam", "stat": "base_multiplier"}
                ]
            }))
            .unwrap(),
        );
        snap.insert(
            "overlay/stat_set_labels.json".into(),
            compact_bytes(&json!({
                "labels": [
                    {"skill": "FireballPlayer", "label": "Fireball"},
                    {"skill": "BossSkyBeam", "label": "Beam"}
                ]
            }))
            .unwrap(),
        );
        snap.insert(
            "overlay/stat_descriptions.json".into(),
            compact_bytes(&json!({
                "scopes": {
                    "stat_descriptions": {
                        "descriptors": {
                            "base_maximum_life": {
                                "member_stats": ["base_maximum_life"],
                                "branches": [{"template": "+{0} Life", "conditions": [{}], "formats": [{}], "lookups": ["used_lu"]}]
                            },
                            "boss_only_stat": {
                                "member_stats": ["boss_only_stat"],
                                "branches": [{"template": "Boss", "conditions": [{}], "formats": [{}], "lookups": ["dead_lu"]}]
                            }
                        },
                        "single": {
                            "base_maximum_life": ["+1 Life"],
                            "boss_only_stat": ["Boss"]
                        },
                        "compound": {},
                        "unrendered": ["secondary_stat", "monster_only_stat"],
                        "lookup_values": {
                            "used_lu": {"1": "A"},
                            "dead_lu": {"1": "B"}
                        }
                    }
                }
            }))
            .unwrap(),
        );
        snap.insert(
            "base/stats.json".into(),
            compact_bytes(&json!([
                {"id": "base_maximum_life"},
                {"id": "spirit_buff_stat"},
                {"id": "referenced_map_stat"},
                {"id": "fireball_stat"},
                {"id": "secondary_stat"},
                {"id": "monster_only_stat"},
                {"id": "boss_only_stat"}
            ]))
            .unwrap(),
        );

        let rules = TempRulesDir::new("basic");
        prune_snapshot(&mut snap, &BTreeMap::new(), &rules.0).unwrap();

        let mods: Value = serde_json::from_slice(&snap["base/mods.json"]).unwrap();
        let mod_ids: Vec<&str> = mods
            .as_array()
            .unwrap()
            .iter()
            .map(|m| m["id"].as_str().unwrap())
            .collect();
        assert_eq!(
            mod_ids,
            vec![
                "PlayerItemMod",
                "SpiritPossessedPlayer",
                "MapImplicitReferenced"
            ]
        );

        let ge: Value = serde_json::from_slice(&snap["base/granted_effects.json"]).unwrap();
        let ge_ids: Vec<&str> = ge
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["id"].as_str().unwrap())
            .collect();
        assert_eq!(
            ge_ids,
            vec![
                "FireballPlayer",
                "FireballSecondary",
                "DodgeRollPlayer",
                "SupportAny"
            ]
        );

        let gel: Value = serde_json::from_slice(&snap["base/granted_effect_levels.json"]).unwrap();
        assert!(gel.get("FireballPlayer").is_some());
        assert!(gel.get("BossSkyBeam").is_none());

        let so: Value = serde_json::from_slice(&snap["overlay/skill_overrides.json"]).unwrap();
        assert_eq!(so["overrides"].as_array().unwrap().len(), 1);
        let ssl: Value = serde_json::from_slice(&snap["overlay/stat_set_labels.json"]).unwrap();
        assert_eq!(ssl["labels"].as_array().unwrap().len(), 1);

        let sd: Value = serde_json::from_slice(&snap["overlay/stat_descriptions.json"]).unwrap();
        let scope = &sd["scopes"]["stat_descriptions"];
        assert!(scope["descriptors"].get("base_maximum_life").is_some());
        assert!(scope["descriptors"].get("boss_only_stat").is_none());
        assert!(scope["lookup_values"].get("used_lu").is_some());
        assert!(scope["lookup_values"].get("dead_lu").is_none());
        assert_eq!(scope["unrendered"], json!(["secondary_stat"]));

        let stats: Value = serde_json::from_slice(&snap["base/stats.json"]).unwrap();
        let stat_ids: Vec<&str> = stats
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["id"].as_str().unwrap())
            .collect();
        assert_eq!(
            stat_ids,
            vec![
                "base_maximum_life",
                "spirit_buff_stat",
                "referenced_map_stat",
                "fireball_stat",
                "secondary_stat"
            ]
        );
    }

    #[test]
    fn fails_closed_on_unknown_mod_domain_and_missing_rules_dir() {
        let rules = TempRulesDir::new("unknown-domain");
        let mut snap = BTreeMap::new();
        snap.insert(
            "base/mods.json".into(),
            compact_bytes(&json!([
                {"id": "FutureSeasonMod", "domain": 999, "level": 1}
            ]))
            .unwrap(),
        );
        let err = prune_snapshot(&mut snap, &BTreeMap::new(), &rules.0).unwrap_err();
        assert!(err.contains("unclassified mod domain"), "got: {err}");

        let missing_err = prune_snapshot(
            &mut BTreeMap::new(),
            &BTreeMap::new(),
            &rules.0.join("missing"),
        )
        .unwrap_err();
        assert!(
            missing_err.contains("missing or unreadable rules dir"),
            "got: {missing_err}"
        );
    }

    #[test]
    fn stat_descriptions_two_pass_retains_compound_sibling_across_sections_and_scopes() {
        let rules = TempRulesDir::new("two-pass");
        let mut snap = BTreeMap::new();
        snap.insert(
            "base/mods.json".into(),
            compact_bytes(&json!([
                {"id": "PlayerMod", "domain": 1, "level": 1, "stats": [{"stat_id": "stat_b", "min": 1, "max": 2}]}
            ]))
            .unwrap(),
        );
        snap.insert(
            "overlay/stat_descriptions.json".into(),
            compact_bytes(&json!({
                "scopes": {
                    "scope_a": {
                        "descriptors": {
                            "stat_a": {
                                "member_stats": ["stat_a", "stat_b"],
                                "branches": [{"template": "{0}-{1}", "conditions": [{}, {}], "formats": [{}, {}]}]
                            }
                        },
                        "single": {
                            "stat_a": ["A"],
                            "stat_b": ["B"],
                            "dead_stat": ["Dead"]
                        },
                        "compound": {},
                        "unrendered": ["stat_a", "dead_stat"],
                        "lookup_values": {}
                    },
                    "scope_b": {
                        "descriptors": {
                            "stat_a": {
                                "member_stats": ["stat_a"],
                                "branches": [{"template": "{0}", "conditions": [{}], "formats": [{}]}]
                            }
                        },
                        "single": {
                            "stat_a": ["A in B"]
                        },
                        "compound": {},
                        "unrendered": [],
                        "lookup_values": {}
                    }
                }
            }))
            .unwrap(),
        );
        snap.insert(
            "base/stats.json".into(),
            compact_bytes(&json!([
                {"id": "stat_a"},
                {"id": "stat_b"},
                {"id": "dead_stat"}
            ]))
            .unwrap(),
        );

        prune_snapshot(&mut snap, &BTreeMap::new(), &rules.0).unwrap();

        let sd: Value = serde_json::from_slice(&snap["overlay/stat_descriptions.json"]).unwrap();
        assert!(sd["scopes"]["scope_a"]["single"].get("stat_a").is_some());
        assert!(sd["scopes"]["scope_a"]["single"].get("dead_stat").is_none());
        assert_eq!(sd["scopes"]["scope_a"]["unrendered"], json!(["stat_a"]));
        assert!(
            sd["scopes"]["scope_b"]["descriptors"]
                .get("stat_a")
                .is_some()
        );
        assert!(sd["scopes"]["scope_b"]["single"].get("stat_a").is_some());
    }

    #[test]
    fn retains_policy_declared_virtual_skill_overrides_and_rejects_malformed_tables() {
        let rules = TempRulesDir::new("virtual-override");
        fs::write(
            rules.0.join("skill-overrides.json"),
            r#"{"retained_entries":[{"skill":"EnemyExplode","virtual_skill":true}]}"#,
        )
        .unwrap();
        let mut snap = BTreeMap::new();
        snap.insert(
            "base/granted_effects.json".into(),
            compact_bytes(&json!([{"id": "FireballPlayer", "is_support": false}])).unwrap(),
        );
        snap.insert(
            "overlay/skill_overrides.json".into(),
            compact_bytes(&json!({
                "overrides": [
                    {"skill": "FireballPlayer", "stat": "base_multiplier"},
                    {"skill": "EnemyExplode", "stat": "explode_corpse"},
                    {"skill": "BossSkyBeam", "stat": "base_multiplier"}
                ]
            }))
            .unwrap(),
        );

        prune_snapshot(&mut snap, &BTreeMap::new(), &rules.0).unwrap();

        let so: Value = serde_json::from_slice(&snap["overlay/skill_overrides.json"]).unwrap();
        let kept: Vec<&str> = so["overrides"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["skill"].as_str().unwrap())
            .collect();
        assert_eq!(kept, vec!["FireballPlayer", "EnemyExplode"]);

        // Malformed container / missing primary key must fail closed rather than silently dropping rows.
        let mut bad = BTreeMap::new();
        bad.insert(
            "base/stats.json".into(),
            compact_bytes(&json!([{"not_id": "x"}])).unwrap(),
        );
        let err = prune_snapshot(&mut bad, &BTreeMap::new(), &rules.0).unwrap_err();
        assert!(err.contains("missing string `id`"), "got: {err}");
    }
}
