//! L2: native PoBR outputs, independent of PoB2 references. See the maintainer guide.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use pobr_build::extract_display_values;
use pobr_build::{
    Build, BuildData, DataOrchestratorOptions, calculate_with_data,
    import_build_from_code_with_classes,
};
use pobr_gamedata::GameData;
use serde::{Deserialize, Serialize};
use serde_json::Value;

// Stable display IDs; values use the same units as Calcs (including percent chances).
const STATS: &[&str] = &[
    "TotalDPS",
    "CombinedDPS",
    "WithDotDPS",
    "AverageDamage",
    "ActionRate",
    "CritChance",
    "CritMultiplier",
    "TotalDotDPS",
    "IgniteDPS",
    "PoisonDPS",
    "BleedDPS",
    "Life",
    "EnergyShield",
    "Mana",
    "Spirit",
    "LifeUnreserved",
    "ManaUnreserved",
    "SpiritUnreserved",
    "Armour",
    "Evasion",
    "FireResist",
    "ColdResist",
    "LightningResist",
    "ChaosResist",
    "FireResistMax",
    "ColdResistMax",
    "LightningResistMax",
    "ChaosResistMax",
    "BlockChance",
    "SpellBlockChance",
    "EvadeChance",
    "DeflectChance",
    "TotalEHP",
    "PhysicalMaxHit",
    "FireMaxHit",
    "ColdMaxHit",
    "LightningMaxHit",
    "ChaosMaxHit",
    "LifeRegenRecovery",
    "ManaRegenRecovery",
    "EnergyShieldRegenRecovery",
    "NetLifeRegen",
    "NetManaRegen",
    "NetEnergyShieldRegen",
    "LifeLeechGainRate",
    "ManaLeechGainRate",
    "Str",
    "Dex",
    "Int",
];
const CORPORA: &[&str] = &["examples/reference-builds/current/builds"];
const SCHEMA: &str = "pobr-output-snapshot/v1";

#[derive(Clone, Debug, Deserialize, Serialize)]
struct Snapshot {
    schema: String,
    runtime_identity: String,
    engine_version: String,
    builds: BTreeMap<String, BTreeMap<String, String>>,
}

#[derive(Debug, Serialize)]
struct Change {
    build: String,
    // Keep build/stats/reason compatible with known-differences.json entries.
    stats: [String; 1],
    before: Option<String>,
    after: Option<String>,
    attribution: String,
    reason: String,
}

#[derive(Clone, Debug, Default)]
struct BuildRefs {
    skill_ids: BTreeSet<String>,
    passive_ids: BTreeSet<String>,
    base_items: BTreeSet<String>,
    minion_ids: BTreeSet<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct FactChange {
    domain: String,
    stable_id: String,
    match_keys: BTreeSet<String>,
    changed_fields: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
struct RootCauseGroup {
    domain: String,
    stable_id: String,
    changed_fields: Vec<String>,
    builds: Vec<String>,
    stats: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
struct UnattributedChange {
    build: String,
    stat: String,
    before: Option<String>,
    after: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
struct RootCauseSummary {
    groups: Vec<RootCauseGroup>,
    unattributed: Vec<UnattributedChange>,
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn snapshot_path() -> PathBuf {
    std::env::var_os("POBR_OUTPUT_SNAPSHOT").map_or_else(
        || root().join("examples/output-snapshot.json"),
        PathBuf::from,
    )
}

fn baseline_data_dir() -> Option<PathBuf> {
    std::env::var_os("POBR_SNAPSHOT_BASELINE_DATA")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

fn read_snapshot(path: &Path) -> Snapshot {
    let snapshot: Snapshot = serde_json::from_slice(
        &std::fs::read(path).unwrap_or_else(|e| panic!("read {}: {e}", path.display())),
    )
    .expect("parse output snapshot");
    assert_eq!(
        snapshot.schema, SCHEMA,
        "unsupported output snapshot schema"
    );
    snapshot
}

fn write_migration_snapshot(mode: &str, path: &Path, snapshot: &Snapshot) -> std::io::Result<()> {
    if mode != "report" {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "POBR_MIGRATION_SNAPSHOT is only allowed in report mode",
        ));
    }
    pobr_gamedata::test_pins::write_new_json(path, snapshot)
}

const PREPARED_RECEIPT_SCHEMA: &str = "pobr-prepared-data/v1";
const PREPARED_RECEIPT_REL: &str = "generated/prepared-receipt.json";
const COMPILER_INPUTS_TAG: &str = "pobr-v3-inputs-v1";

fn walk_matching_files(
    root: &Path,
    dir: &Path,
    suffix: &str,
    hashes: &mut BTreeMap<String, String>,
) -> Result<usize, String> {
    let entries = std::fs::read_dir(dir).map_err(|e| format!("read {}: {e}", dir.display()))?;
    let mut children: Vec<PathBuf> = entries
        .map(|entry| entry.map(|item| item.path()))
        .collect::<Result<_, _>>()
        .map_err(|e| format!("read {}: {e}", dir.display()))?;
    children.sort();
    let mut count = 0usize;
    for path in children {
        let meta = std::fs::symlink_metadata(&path)
            .map_err(|e| format!("stat {}: {e}", path.display()))?;
        if meta.file_type().is_symlink() {
            return Err(format!("symlink in v3 compiler inputs: {}", path.display()));
        }
        if meta.is_dir() {
            count += walk_matching_files(root, &path, suffix, hashes)?;
        } else if meta.is_file()
            && path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.ends_with(suffix))
        {
            let rel = path
                .strip_prefix(root)
                .map_err(|e| format!("strip prefix {}: {e}", path.display()))?
                .to_str()
                .ok_or_else(|| format!("non-UTF-8 path: {}", path.display()))?
                .replace(std::path::MAIN_SEPARATOR, "/");
            let bytes =
                std::fs::read(&path).map_err(|e| format!("read {}: {e}", path.display()))?;
            hashes.insert(rel, pobr_gamedata::sha256_hex(&bytes));
            count += 1;
        }
    }
    Ok(count)
}

fn compiler_inputs_sha256(repo_root: &Path) -> Result<String, String> {
    let mut hashes = BTreeMap::new();
    for rel in [
        "Cargo.toml",
        "Cargo.lock",
        "tools/pobr-pack/Cargo.toml",
        "crates/pobr-data/Cargo.toml",
        "data/overlay-common/local_mods.json",
        "data/overlay-common/special_mods.json",
    ] {
        let path = repo_root.join(rel);
        let meta = std::fs::symlink_metadata(&path)
            .map_err(|e| format!("missing v3 compiler input {rel}: {e}"))?;
        if meta.file_type().is_symlink() || !meta.is_file() {
            return Err(format!("invalid v3 compiler input {rel}"));
        }
        let bytes = std::fs::read(&path).map_err(|e| format!("read {rel}: {e}"))?;
        hashes.insert(rel.to_owned(), pobr_gamedata::sha256_hex(&bytes));
    }
    for (rel_dir, suffix) in [
        ("rules", ".json"),
        ("tools/pobr-pack/src", ".rs"),
        ("crates/pobr-data/src", ".rs"),
    ] {
        let dir = repo_root.join(rel_dir);
        let count = walk_matching_files(repo_root, &dir, suffix, &mut hashes)?;
        if count == 0 {
            return Err(format!("empty v3 compiler input directory: {rel_dir}"));
        }
    }
    let encoded = serde_json::to_vec(&(COMPILER_INPUTS_TAG, hashes))
        .map_err(|e| format!("encode v3 compiler inputs: {e}"))?;
    Ok(pobr_gamedata::sha256_hex(&encoded))
}

fn resolve_lock_identity(
    lock_path: &Path,
    data_dir: &Path,
    repo_root: &Path,
) -> Result<String, String> {
    let lock_bytes =
        std::fs::read(lock_path).map_err(|e| format!("read {}: {e}", lock_path.display()))?;
    let lock: Value = serde_json::from_slice(&lock_bytes)
        .map_err(|e| format!("parse {}: {e}", lock_path.display()))?;
    if let Some(identity) = lock["runtime_identity"].as_str() {
        return Ok(identity.to_owned());
    }
    if lock["schema"].as_str() != Some("pobr-data-lock/v3") {
        return Err(format!(
            "missing runtime_identity in {}",
            lock_path.display()
        ));
    }
    let version = lock["target"]["game_patch"]
        .as_str()
        .ok_or_else(|| format!("missing target.game_patch in {}", lock_path.display()))?;
    let receipt_path = data_dir.join(PREPARED_RECEIPT_REL);
    let receipt_bytes = std::fs::read(&receipt_path).map_err(|e| {
        format!(
            "missing v3 prepared data receipt ({}): {e}; run `mise run data:prepare`",
            receipt_path.display()
        )
    })?;
    let receipt: Value = serde_json::from_slice(&receipt_bytes)
        .map_err(|e| format!("parse {}: {e}", receipt_path.display()))?;
    if receipt["schema"].as_str() != Some(PREPARED_RECEIPT_SCHEMA) {
        return Err("invalid v3 prepared data receipt schema; run `mise run data:prepare`".into());
    }
    if receipt["data_version"].as_str() != Some(version) {
        return Err(
            "prepared data receipt version differs from active lock; run `mise run data:prepare`"
                .into(),
        );
    }
    let expected_lock_sha = pobr_gamedata::sha256_hex(&lock_bytes);
    if receipt["lock_sha256"].as_str() != Some(expected_lock_sha.as_str()) {
        return Err(
            "prepared data is stale relative to pipeline/data.lock.json; run `mise run data:prepare`"
                .into(),
        );
    }
    let expected_inputs = compiler_inputs_sha256(repo_root)?;
    if receipt["compiler_inputs_sha256"].as_str() != Some(expected_inputs.as_str()) {
        return Err(
            "prepared data is stale relative to rules/ or pobr-pack; run `mise run data:prepare`"
                .into(),
        );
    }
    receipt["runtime_identity"]
        .as_str()
        .map(ToOwned::to_owned)
        .ok_or_else(|| {
            format!(
                "missing runtime_identity in {}; run `mise run data:prepare`",
                receipt_path.display()
            )
        })
}

fn lock_identity() -> String {
    let path = std::env::var_os("POBR_SNAPSHOT_LOCK")
        .map_or_else(|| root().join("pipeline/data.lock.json"), PathBuf::from);
    resolve_lock_identity(&path, &pobr_gamedata::current_data_dir(), &root())
        .unwrap_or_else(|error| panic!("{error}"))
}

fn number(value: f64) -> String {
    if value.is_nan() {
        "NaN".into()
    } else if value == f64::INFINITY {
        "Infinity".into()
    } else if value == f64::NEG_INFINITY {
        "-Infinity".into()
    } else {
        let text = format!("{value:.6}");
        if text == "-0.000000" {
            "0.000000".into()
        } else {
            text
        }
    }
}

fn verify_loaded_identity(game: &GameData, expected: &str) -> Result<(), String> {
    let actual = game
        .identity()
        .map_err(|e| format!("loaded data identity: {e}"))?
        .sha256
        .as_str();
    if actual != expected {
        return Err(format!(
            "prepared data does not match the lock ({actual} != {expected}); run `mise run data:prepare` and clear data overrides/patches"
        ));
    }
    Ok(())
}

fn collect_build_refs(
    build: &Build,
    data: &BuildData,
    passive_slugs: &BTreeMap<u32, String>,
) -> BuildRefs {
    let mut refs = BuildRefs::default();
    for group in build.socket_groups.iter().filter(|group| group.enabled) {
        if let Some(active) = &group.active_skill_id
            && !active.is_empty()
        {
            refs.skill_ids.insert(active.clone());
            for minion in data.effect_minion_list(active) {
                refs.minion_ids.insert(minion.clone());
            }
        }
        for gem in group.gem_skills.iter().filter(|gem| gem.enabled) {
            if !gem.skill_id.is_empty() {
                refs.skill_ids.insert(gem.skill_id.clone());
                for minion in data.effect_minion_list(&gem.skill_id) {
                    refs.minion_ids.insert(minion.clone());
                }
            }
            if let Some(minion) = &gem.minion
                && !minion.is_empty()
            {
                refs.minion_ids.insert(minion.clone());
            }
        }
    }
    for node in build
        .tree
        .allocated_nodes
        .iter()
        .chain(build.inactive_weapon_set_nodes.values().flatten())
    {
        if let Some(slug) = passive_slugs.get(&node.0) {
            refs.passive_ids.insert(slug.clone());
        }
        refs.passive_ids.insert(node.0.to_string());
    }
    for item in build
        .items
        .values()
        .chain(build.inactive_weapons.values().flat_map(|w| w.values()))
        .chain(build.limbs.values())
        .chain(build.utility_slots.iter().map(|(_, item)| item))
        .chain(build.jewels.iter().map(|(_, item)| item))
    {
        let base = item.base.to_string();
        if !base.is_empty() {
            refs.base_items.insert(base);
        }
    }
    refs
}

fn read_json_optional(path: &Path) -> Option<Value> {
    let bytes = std::fs::read(path).ok()?;
    serde_json::from_slice(&bytes).ok()
}

fn object_changed_fields(old: &Value, new: &Value, fields: &[&str]) -> Vec<String> {
    let (Some(old_obj), Some(new_obj)) = (old.as_object(), new.as_object()) else {
        return if old != new {
            vec!["value".into()]
        } else {
            Vec::new()
        };
    };
    fields
        .iter()
        .filter(|&&field| old_obj.get(field) != new_obj.get(field))
        .map(|&field| field.to_owned())
        .collect()
}

fn level_rows_changed_fields(old: &Value, new: &Value) -> Vec<String> {
    let (Some(old_rows), Some(new_rows)) = (old.as_array(), new.as_array()) else {
        return vec!["levels".into()];
    };
    let mut fields = BTreeSet::new();
    if old_rows.len() != new_rows.len() {
        fields.insert("level_count".to_owned());
    }
    for (old_row, new_row) in old_rows.iter().zip(new_rows.iter()) {
        if old_row == new_row {
            continue;
        }
        if let (Some(o), Some(n)) = (old_row.as_object(), new_row.as_object()) {
            for key in o.keys().chain(n.keys()) {
                if o.get(key) != n.get(key) {
                    fields.insert(key.clone());
                }
            }
        } else {
            fields.insert("levels".to_owned());
        }
    }
    if fields.is_empty() {
        fields.insert("levels".to_owned());
    }
    fields.into_iter().collect()
}

fn diff_indexed_records(
    domain: &str,
    old_map: &BTreeMap<String, &Value>,
    new_map: &BTreeMap<String, &Value>,
    compare_fields: &[&str],
    extra_keys: impl Fn(&Value) -> Vec<String>,
    out: &mut Vec<FactChange>,
) {
    let all_ids: BTreeSet<&String> = old_map.keys().chain(new_map.keys()).collect();
    for id in all_ids {
        match (old_map.get(id), new_map.get(id)) {
            (Some(old_val), Some(new_val)) => {
                let changed_fields = object_changed_fields(old_val, new_val, compare_fields);
                if !changed_fields.is_empty() {
                    let mut match_keys = BTreeSet::from([id.clone()]);
                    match_keys.extend(extra_keys(old_val));
                    match_keys.extend(extra_keys(new_val));
                    out.push(FactChange {
                        domain: domain.to_owned(),
                        stable_id: id.clone(),
                        match_keys,
                        changed_fields,
                    });
                }
            }
            (None, Some(val)) => {
                let mut match_keys = BTreeSet::from([id.clone()]);
                match_keys.extend(extra_keys(val));
                out.push(FactChange {
                    domain: domain.to_owned(),
                    stable_id: id.clone(),
                    match_keys,
                    changed_fields: vec!["added".into()],
                });
            }
            (Some(val), None) => {
                let mut match_keys = BTreeSet::from([id.clone()]);
                match_keys.extend(extra_keys(val));
                out.push(FactChange {
                    domain: domain.to_owned(),
                    stable_id: id.clone(),
                    match_keys,
                    changed_fields: vec!["removed".into()],
                });
            }
            (None, None) => {}
        }
    }
}

fn index_array<'a>(value: &'a Value, key_field: &str) -> BTreeMap<String, &'a Value> {
    let mut map = BTreeMap::new();
    if let Some(items) = value.as_array() {
        for item in items {
            if let Some(id) = item.get(key_field).and_then(Value::as_str) {
                map.insert(id.to_owned(), item);
            }
        }
    }
    map
}

fn diff_fact_domains(old_dir: &Path, new_dir: &Path) -> Vec<FactChange> {
    let mut out = Vec::new();

    if let (Some(old), Some(new)) = (
        read_json_optional(&old_dir.join("base/granted_effect_levels.json")),
        read_json_optional(&new_dir.join("base/granted_effect_levels.json")),
    ) && let (Some(old_obj), Some(new_obj)) = (old.as_object(), new.as_object())
    {
        let keys: BTreeSet<&String> = old_obj
            .keys()
            .chain(new_obj.keys())
            .filter(|k| k.as_str() != "_meta")
            .collect();
        for key in keys {
            match (old_obj.get(key), new_obj.get(key)) {
                (Some(o), Some(n)) if o != n => out.push(FactChange {
                    domain: "skill_levels".into(),
                    stable_id: key.clone(),
                    match_keys: BTreeSet::from([key.clone()]),
                    changed_fields: level_rows_changed_fields(o, n),
                }),
                (None, Some(_)) => out.push(FactChange {
                    domain: "skill_levels".into(),
                    stable_id: key.clone(),
                    match_keys: BTreeSet::from([key.clone()]),
                    changed_fields: vec!["added".into()],
                }),
                (Some(_), None) => out.push(FactChange {
                    domain: "skill_levels".into(),
                    stable_id: key.clone(),
                    match_keys: BTreeSet::from([key.clone()]),
                    changed_fields: vec!["removed".into()],
                }),
                _ => {}
            }
        }
    }

    if let (Some(old), Some(new)) = (
        read_json_optional(&old_dir.join("base/granted_effect_stat_sets.json")),
        read_json_optional(&new_dir.join("base/granted_effect_stat_sets.json")),
    ) {
        diff_indexed_records(
            "skill_stat_sets",
            &index_array(&old, "effect_id"),
            &index_array(&new, "effect_id"),
            &["sets"],
            |_| Vec::new(),
            &mut out,
        );
    }

    if let (Some(old), Some(new)) = (
        read_json_optional(&old_dir.join("base/passive_tree.json")),
        read_json_optional(&new_dir.join("base/passive_tree.json")),
    ) {
        diff_indexed_records(
            "passive_tree",
            &index_array(&old, "id"),
            &index_array(&new, "id"),
            &["name", "kind", "stats", "native_stats", "variants"],
            |node| {
                node.get("skill")
                    .and_then(Value::as_u64)
                    .map(|skill| vec![skill.to_string()])
                    .unwrap_or_default()
            },
            &mut out,
        );
    }

    if let (Some(old), Some(new)) = (
        read_json_optional(&old_dir.join("base/base_items.json")),
        read_json_optional(&new_dir.join("base/base_items.json")),
    ) {
        diff_indexed_records(
            "base_items",
            &index_array(&old, "id"),
            &index_array(&new, "id"),
            &[
                "name",
                "item_class",
                "tags",
                "implicits",
                "weapon",
                "armour",
                "spirit",
            ],
            |item| {
                item.get("name")
                    .and_then(Value::as_str)
                    .map(|name| vec![name.to_owned()])
                    .unwrap_or_default()
            },
            &mut out,
        );
    }

    for (domain, rel) in [
        ("minions", "overlay/minions.json"),
        ("spectres", "overlay/spectres.json"),
    ] {
        if let (Some(old), Some(new)) = (
            read_json_optional(&old_dir.join(rel)),
            read_json_optional(&new_dir.join(rel)),
        ) && let (Some(old_list), Some(new_list)) = (old.get("minions"), new.get("minions"))
        {
            diff_indexed_records(
                domain,
                &index_array(old_list, "id"),
                &index_array(new_list, "id"),
                &[
                    "life",
                    "damage",
                    "armour",
                    "evasion",
                    "energy_shield",
                    "attack_time",
                    "skill_list",
                    "mod_list",
                ],
                |_| Vec::new(),
                &mut out,
            );
        }
    }

    out
}

fn fact_matches_build(fact: &FactChange, refs: &BuildRefs) -> bool {
    let target = match fact.domain.as_str() {
        "skill_levels" | "skill_stat_sets" => &refs.skill_ids,
        "passive_tree" => &refs.passive_ids,
        "base_items" => &refs.base_items,
        "minions" | "spectres" => &refs.minion_ids,
        _ => return false,
    };
    fact.match_keys.iter().any(|key| target.contains(key))
}

fn group_root_causes(
    changes: &[Change],
    build_refs: &BTreeMap<String, BuildRefs>,
    fact_changes: &[FactChange],
) -> RootCauseSummary {
    let mut grouped: BTreeMap<(String, String, Vec<String>), (BTreeSet<String>, BTreeSet<String>)> =
        BTreeMap::new();
    let mut unattributed = Vec::new();

    for row in changes {
        let matched: Vec<&FactChange> = build_refs
            .get(&row.build)
            .map(|refs| {
                fact_changes
                    .iter()
                    .filter(|fact| fact_matches_build(fact, refs))
                    .collect()
            })
            .unwrap_or_default();
        if matched.is_empty() {
            unattributed.push(UnattributedChange {
                build: row.build.clone(),
                stat: row.stats[0].clone(),
                before: row.before.clone(),
                after: row.after.clone(),
            });
            continue;
        }
        for fact in matched {
            let entry = grouped
                .entry((
                    fact.domain.clone(),
                    fact.stable_id.clone(),
                    fact.changed_fields.clone(),
                ))
                .or_default();
            entry.0.insert(row.build.clone());
            entry.1.insert(row.stats[0].clone());
        }
    }

    let mut groups: Vec<RootCauseGroup> = grouped
        .into_iter()
        .map(
            |((domain, stable_id, changed_fields), (builds, stats))| RootCauseGroup {
                domain,
                stable_id,
                changed_fields,
                builds: builds.into_iter().collect(),
                stats: stats.into_iter().collect(),
            },
        )
        .collect();
    groups.sort_by(|a, b| {
        (Reverse(a.builds.len()), &a.domain, &a.stable_id).cmp(&(
            Reverse(b.builds.len()),
            &b.domain,
            &b.stable_id,
        ))
    });

    RootCauseSummary {
        groups,
        unattributed,
    }
}

fn format_root_causes(summary: &RootCauseSummary) -> String {
    if summary.groups.is_empty() && summary.unattributed.is_empty() {
        return String::new();
    }
    let mut text = String::from("\nGrouped fact-diff root-cause candidates:\n");
    for group in &summary.groups {
        let fields = if group.changed_fields.is_empty() {
            "(value)".to_owned()
        } else {
            group.changed_fields.join(", ")
        };
        text.push_str(&format!(
            "- `{}` `{}` (changed: {}) → {} build(s) [{}]; stats: [{}]\n",
            group.domain,
            group.stable_id,
            fields,
            group.builds.len(),
            group.builds.join(", "),
            group.stats.join(", "),
        ));
    }
    if !summary.unattributed.is_empty() {
        text.push_str(&format!(
            "- Unattributed ({} row(s), insufficient fact evidence; review manually):\n",
            summary.unattributed.len()
        ));
        for row in &summary.unattributed {
            text.push_str(&format!(
                "  - {} / {}: {} → {}\n",
                row.build,
                row.stat,
                row.before.as_deref().unwrap_or("(absent)"),
                row.after.as_deref().unwrap_or("(absent)"),
            ));
        }
    }
    text
}

fn capture_with_refs(identity: String) -> (Snapshot, BTreeMap<String, BuildRefs>) {
    let game = GameData::new(pobr_gamedata::current_data_dir());
    verify_loaded_identity(&game, &identity).unwrap_or_else(|error| panic!("{error}"));
    let data = BuildData::load(&game).expect("load BuildData");
    let passive_slugs: BTreeMap<u32, String> = game
        .passive_nodes()
        .map(|nodes| nodes.into_iter().map(|n| (n.skill, n.id)).collect())
        .unwrap_or_default();
    let options = DataOrchestratorOptions::against_reference_enemy();
    let mut builds = BTreeMap::new();
    let mut build_refs = BTreeMap::new();
    for corpus in CORPORA {
        let mut dirs: Vec<_> = std::fs::read_dir(root().join(corpus))
            .unwrap_or_else(|e| panic!("read {corpus}: {e}"))
            .map(|entry| entry.expect("read corpus entry").path())
            .filter(|path| path.join("code.txt").is_file())
            .collect();
        dirs.sort();
        assert!(!dirs.is_empty(), "empty snapshot corpus {corpus}");
        for dir in dirs {
            let name = format!("{corpus}/{}", dir.file_name().unwrap().to_str().unwrap());
            let code = std::fs::read_to_string(dir.join("code.txt")).expect("read code.txt");
            let build = import_build_from_code_with_classes(code.trim(), &data.passive_classes)
                .unwrap_or_else(|e| panic!("{name}: import failed: {e}"))
                .build;
            let output = calculate_with_data(&build, &data, &options)
                .unwrap_or_else(|e| panic!("{name}: calculation failed: {e}"));
            let values: BTreeMap<_, _> = extract_display_values(&output)
                .into_iter()
                .map(|value| (value.id.as_str().to_owned(), value.value))
                .collect();
            let mut stats: BTreeMap<_, _> = STATS
                .iter()
                .map(|&id| {
                    (
                        id.to_owned(),
                        number(
                            *values
                                .get(id)
                                .unwrap_or_else(|| panic!("missing display stat {id}")),
                        ),
                    )
                })
                .collect();
            let minion = pobr_build::main_skill_minion(&build, &data, &output);
            stats.insert(
                "MinionTotalDPS".into(),
                number(minion.map_or_default(|m| m.dps)),
            );
            stats.insert(
                "MinionLife".into(),
                number(minion.map_or_default(|m| m.life)),
            );
            build_refs.insert(
                name.clone(),
                collect_build_refs(&build, &data, &passive_slugs),
            );
            builds.insert(name, stats);
        }
    }
    // Libraries version independently; provenance uses the application's release version.
    let engine_version = include_str!("../../../../Cargo.toml")
        .split_once("[workspace.package]")
        .expect("workspace package")
        .1
        .split('[')
        .next()
        .unwrap()
        .lines()
        .find_map(|line| line.trim().strip_prefix("version = "))
        .expect("workspace version")
        .trim_matches('"')
        .to_owned();
    (
        Snapshot {
            schema: SCHEMA.into(),
            runtime_identity: identity,
            engine_version,
            builds,
        },
        build_refs,
    )
}

fn changes(before: &Snapshot, after: &Snapshot) -> Vec<Change> {
    let mut changed = Vec::new();
    let empty = BTreeMap::new();
    for build in before
        .builds
        .keys()
        .chain(after.builds.keys())
        .collect::<BTreeSet<_>>()
    {
        let old = before.builds.get(build).unwrap_or(&empty);
        let new = after.builds.get(build).unwrap_or(&empty);
        for stat in old.keys().chain(new.keys()).collect::<BTreeSet<_>>() {
            assert!(
                [old.get(stat), new.get(stat)]
                    .into_iter()
                    .flatten()
                    .all(|value| value != "NaN"),
                "L2 {build} / {stat}: NaN is an invalid calculation result; fix it before recording"
            );
            if old.get(stat) != new.get(stat) {
                changed.push(Change {
                    build: build.clone(),
                    stats: [stat.clone()],
                    before: old.get(stat).cloned(),
                    after: new.get(stat).cloned(),
                    attribution: String::new(),
                    reason: String::new(),
                });
            }
        }
    }
    changed
}

fn table(changes: &[Change]) -> String {
    let builds = changes
        .iter()
        .map(|row| &row.build)
        .collect::<BTreeSet<_>>()
        .len();
    let mut text = format!(
        "L2 output changes: {builds} builds, {} stats\n\n| Build | Stat | Old → new | Attribution |\n| --- | --- | --- | --- |\n",
        changes.len()
    );
    for row in changes {
        text.push_str(&format!(
            "| {} | {} | {} → {} | |\n",
            row.build,
            row.stats[0],
            row.before.as_deref().unwrap_or("(absent)"),
            row.after.as_deref().unwrap_or("(absent)")
        ));
    }
    text
}

/// The stored runtime identity records provenance, not output equality.
/// `capture_with_refs` still proves the loaded data matches the active lock before calculating.
fn require_unchanged(
    expected: &Snapshot,
    actual: &Snapshot,
    root_causes: Option<&RootCauseSummary>,
) -> Result<(), String> {
    let changed = changes(expected, actual);
    if changed.is_empty() {
        return Ok(());
    }
    let grouped = root_causes.map(format_root_causes).unwrap_or_default();
    Err(format!(
        "L2 lock: {} → {}\n{}{grouped}\nReview intentional changes, then run `mise run snapshot:record`.",
        expected.runtime_identity,
        actual.runtime_identity,
        table(&changed),
    ))
}

#[test]
fn output_snapshot_matches() {
    let expected = read_snapshot(&snapshot_path());
    let (actual, build_refs) = capture_with_refs(lock_identity());
    let changed = changes(&expected, &actual);
    let summary = if changed.is_empty() {
        None
    } else {
        let facts = baseline_data_dir()
            .map(|old| diff_fact_domains(&old, &pobr_gamedata::current_data_dir()))
            .unwrap_or_default();
        Some(group_root_causes(&changed, &build_refs, &facts))
    };
    require_unchanged(&expected, &actual, summary.as_ref())
        .unwrap_or_else(|error| panic!("{error}"));
}

#[test]
fn migration_snapshot_export_preserves_existing_files_and_requires_report_mode() {
    let directory = std::env::temp_dir().join(format!(
        "pobr-migration-snapshot-export-{}",
        std::process::id()
    ));
    std::fs::create_dir(&directory).expect("fresh test directory");
    let candidate = directory.join("candidate.json");
    let snapshot = Snapshot {
        schema: SCHEMA.into(),
        runtime_identity: "new-lock".into(),
        engine_version: "test".into(),
        builds: BTreeMap::from([(
            "build".into(),
            BTreeMap::from([("Life".into(), number(123.0))]),
        )]),
    };
    assert_eq!(
        write_migration_snapshot("record", &candidate, &snapshot)
            .unwrap_err()
            .kind(),
        std::io::ErrorKind::InvalidInput
    );
    assert!(!candidate.exists());
    write_migration_snapshot("report", &candidate, &snapshot).unwrap();
    let bytes = std::fs::read(&candidate).unwrap();
    let actual = read_snapshot(&candidate);
    assert_eq!(actual.runtime_identity, snapshot.runtime_identity);
    assert_eq!(actual.engine_version, snapshot.engine_version);
    assert_eq!(actual.builds, snapshot.builds);
    let mut changed = snapshot;
    changed.runtime_identity = "different-lock".into();
    assert_eq!(
        write_migration_snapshot("report", &candidate, &changed)
            .unwrap_err()
            .kind(),
        std::io::ErrorKind::AlreadyExists
    );
    assert_eq!(std::fs::read(&candidate).unwrap(), bytes);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn comparison_reports_changed_added_and_removed_stats_across_locks() {
    let before = Snapshot {
        schema: SCHEMA.into(),
        runtime_identity: "old".into(),
        engine_version: "test".into(),
        builds: BTreeMap::from([(
            "build".into(),
            BTreeMap::from([
                ("Life".into(), number(100.0)),
                ("Mana".into(), number(50.0)),
            ]),
        )]),
    };
    let mut after = before.clone();
    after
        .builds
        .get_mut("build")
        .unwrap()
        .insert("Life".into(), number(101.0));
    after.builds.get_mut("build").unwrap().remove("Mana");
    after
        .builds
        .insert("new".into(), BTreeMap::from([("Life".into(), number(1.0))]));
    let changed = changes(&before, &after);
    assert_eq!(changed.len(), 3);
    assert!(table(&changed).contains("| build | Life | 100.000000 → 101.000000 | |"));
    assert!(table(&changed).contains("50.000000 → (absent)"));
    assert!(table(&changed).contains("(absent) → 1.000000"));
    assert!(
        require_unchanged(&before, &after, None)
            .unwrap_err()
            .contains("3 stats")
    );

    let mut same_outputs = before.clone();
    same_outputs.runtime_identity = "new".into();
    assert!(require_unchanged(&before, &same_outputs, None).is_ok());
    assert_eq!(number(-0.0000001), "0.000000");
    assert_eq!(number(1.1234567), "1.123457");
    assert_eq!(number(f64::INFINITY), "Infinity");

    let mut invalid = before.clone();
    invalid
        .builds
        .get_mut("build")
        .unwrap()
        .insert("Life".into(), number(f64::NAN));
    for (old, new) in [
        (&invalid, &before),
        (&before, &invalid),
        (&invalid, &invalid),
    ] {
        assert!(std::panic::catch_unwind(|| changes(old, new)).is_err());
    }
    let huge_dps = 1_000_000_000_000.0;
    assert_ne!(number(huge_dps), number(huge_dps + 0.001));
    assert_ne!(number(f64::INFINITY), number(f64::NEG_INFINITY));
}

#[test]
fn loaded_identity_mismatch_is_rejected_before_calculation() {
    let game = GameData::new(pobr_gamedata::current_data_dir());
    let actual = game
        .identity()
        .expect("prepared data identity")
        .sha256
        .clone();
    assert!(verify_loaded_identity(&game, &actual).is_ok());
    let wrong = "0".repeat(64);
    let err = verify_loaded_identity(&game, &wrong).unwrap_err();
    assert!(
        err.contains("prepared data does not match the lock"),
        "{err}"
    );
    assert!(err.contains(&wrong), "{err}");
}

#[test]
fn root_cause_grouping_links_fact_changes_and_preserves_unattributed_rows() {
    let dir =
        std::env::temp_dir().join(format!("pobr-l2-fact-diff-grouping-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let old_dir = dir.join("old");
    let new_dir = dir.join("new");
    std::fs::create_dir_all(old_dir.join("base")).unwrap();
    std::fs::create_dir_all(new_dir.join("base")).unwrap();

    std::fs::write(
        old_dir.join("base/granted_effect_levels.json"),
        serde_json::to_vec(&serde_json::json!({
            "SparkPlayer": [{"level": 20, "crit_chance": 7.0}],
            "ArcPlayer": [{"level": 20, "crit_chance": 9.0}]
        }))
        .unwrap(),
    )
    .unwrap();
    std::fs::write(
        new_dir.join("base/granted_effect_levels.json"),
        serde_json::to_vec(&serde_json::json!({
            "SparkPlayer": [{"level": 20, "crit_chance": 8.0}],
            "ArcPlayer": [{"level": 20, "crit_chance": 9.0}]
        }))
        .unwrap(),
    )
    .unwrap();

    std::fs::write(
        old_dir.join("base/passive_tree.json"),
        serde_json::to_vec(&serde_json::json!([
            {"skill": 101, "id": "notable_alpha", "name": "Alpha", "kind": "notable", "stats": ["+10 to maximum Life"]}
        ]))
        .unwrap(),
    )
    .unwrap();
    std::fs::write(
        new_dir.join("base/passive_tree.json"),
        serde_json::to_vec(&serde_json::json!([
            {"skill": 101, "id": "notable_alpha", "name": "Alpha", "kind": "notable", "stats": ["+20 to maximum Life"]}
        ]))
        .unwrap(),
    )
    .unwrap();

    let fact_changes = diff_fact_domains(&old_dir, &new_dir);
    assert_eq!(fact_changes.len(), 2);

    let before = Snapshot {
        schema: SCHEMA.into(),
        runtime_identity: "old-lock".into(),
        engine_version: "test".into(),
        builds: BTreeMap::from([
            (
                "spark-a".into(),
                BTreeMap::from([("TotalDPS".into(), number(100.0))]),
            ),
            (
                "spark-b".into(),
                BTreeMap::from([("TotalDPS".into(), number(200.0))]),
            ),
            (
                "life-c".into(),
                BTreeMap::from([("Life".into(), number(1000.0))]),
            ),
            (
                "mystery-d".into(),
                BTreeMap::from([("Armour".into(), number(500.0))]),
            ),
        ]),
    };
    let after = Snapshot {
        schema: SCHEMA.into(),
        runtime_identity: "new-lock".into(),
        engine_version: "test".into(),
        builds: BTreeMap::from([
            (
                "spark-a".into(),
                BTreeMap::from([("TotalDPS".into(), number(110.0))]),
            ),
            (
                "spark-b".into(),
                BTreeMap::from([("TotalDPS".into(), number(220.0))]),
            ),
            (
                "life-c".into(),
                BTreeMap::from([("Life".into(), number(1010.0))]),
            ),
            (
                "mystery-d".into(),
                BTreeMap::from([("Armour".into(), number(520.0))]),
            ),
        ]),
    };

    let build_refs = BTreeMap::from([
        (
            "spark-a".into(),
            BuildRefs {
                skill_ids: BTreeSet::from(["SparkPlayer".into()]),
                ..Default::default()
            },
        ),
        (
            "spark-b".into(),
            BuildRefs {
                skill_ids: BTreeSet::from(["SparkPlayer".into()]),
                ..Default::default()
            },
        ),
        (
            "life-c".into(),
            BuildRefs {
                passive_ids: BTreeSet::from(["notable_alpha".into()]),
                ..Default::default()
            },
        ),
        (
            "mystery-d".into(),
            BuildRefs {
                skill_ids: BTreeSet::from(["ArcPlayer".into()]),
                ..Default::default()
            },
        ),
    ]);

    let changed = changes(&before, &after);
    let summary = group_root_causes(&changed, &build_refs, &fact_changes);
    assert_eq!(summary.groups.len(), 2);
    assert_eq!(summary.groups[0].domain, "skill_levels");
    assert_eq!(summary.groups[0].stable_id, "SparkPlayer");
    assert_eq!(summary.groups[0].changed_fields, vec!["crit_chance"]);
    assert_eq!(summary.groups[0].builds, vec!["spark-a", "spark-b"]);
    assert_eq!(summary.groups[1].domain, "passive_tree");
    assert_eq!(summary.groups[1].stable_id, "notable_alpha");
    assert_eq!(summary.groups[1].changed_fields, vec!["stats"]);
    assert_eq!(summary.groups[1].builds, vec!["life-c"]);
    assert_eq!(summary.unattributed.len(), 1);
    assert_eq!(summary.unattributed[0].build, "mystery-d");
    assert_eq!(summary.unattributed[0].stat, "Armour");

    let err = require_unchanged(&before, &after, Some(&summary)).unwrap_err();
    assert!(
        err.contains("`skill_levels` `SparkPlayer` (changed: crit_chance)"),
        "{err}"
    );
    assert!(
        err.contains("`passive_tree` `notable_alpha` (changed: stats)"),
        "{err}"
    );
    assert!(err.contains("Unattributed (1 row(s)"), "{err}");
    assert!(err.contains("mystery-d / Armour"), "{err}");

    // Without fact-diff evidence, every changed row remains unattributed rather than guessed.
    let no_facts = group_root_causes(&changed, &build_refs, &[]);
    assert!(no_facts.groups.is_empty());
    assert_eq!(no_facts.unattributed.len(), 4);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn v3_input_only_lock_verifies_prepared_receipt_and_rejects_staleness() {
    let dir = std::env::temp_dir().join(format!("pobr-v3-prepared-receipt-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let write = |rel: &str, body: &str| {
        let path = dir.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, body).unwrap();
        path
    };
    write("Cargo.toml", "[workspace]\n");
    write("Cargo.lock", "version = 4\n");
    write(
        "tools/pobr-pack/Cargo.toml",
        "[package]\nname = 'pobr-pack'\n",
    );
    write("tools/pobr-pack/src/lib.rs", "pub fn pack() {}\n");
    write(
        "crates/pobr-data/Cargo.toml",
        "[package]\nname = 'pobr-data'\n",
    );
    write(
        "crates/pobr-data/src/lib.rs",
        "pub const CONTRACT_VERSION: u32 = 1;\n",
    );
    write("data/overlay-common/local_mods.json", "{}\n");
    write("data/overlay-common/special_mods.json", "{}\n");
    write("rules/common/local_mods.json", "{}\n");
    write("rules/common/special_mods.json", "{}\n");

    let lock_body = r#"{"schema":"pobr-data-lock/v3","target":{"game":"poe2","game_patch":"1.0.0.4.3","realm":"international"}}"#;
    let lock_path = write("pipeline/data.lock.json", lock_body);
    let data_dir = dir.join("data/1.0.0.4.3");
    let inputs_sha = compiler_inputs_sha256(&dir).expect("compiler inputs sha");
    let lock_sha = pobr_gamedata::sha256_hex(lock_body.as_bytes());
    let expected_identity = "a".repeat(64);
    let receipt = serde_json::json!({
        "schema": PREPARED_RECEIPT_SCHEMA,
        "data_version": "1.0.0.4.3",
        "lock_sha256": lock_sha,
        "compiler_inputs_sha256": inputs_sha,
        "snapshot_manifest": {"bytes": 10, "sha256": "b".repeat(64)},
        "runtime_identity": expected_identity,
        "release_id": "c".repeat(64),
    });
    write(
        "data/1.0.0.4.3/generated/prepared-receipt.json",
        &serde_json::to_string(&receipt).unwrap(),
    );

    assert_eq!(
        resolve_lock_identity(&lock_path, &data_dir, &dir).unwrap(),
        expected_identity
    );

    // Mutating rules/ invalidates the receipt.
    write("rules/common/special_mods.json", "{\"changed\":true}\n");
    let err = resolve_lock_identity(&lock_path, &data_dir, &dir).unwrap_err();
    assert!(
        err.contains("stale relative to rules/ or pobr-pack"),
        "{err}"
    );
    write("rules/common/special_mods.json", "{}\n");

    // Mutating the lock invalidates the receipt.
    write("pipeline/data.lock.json", &format!("{lock_body}\n"));
    let err = resolve_lock_identity(&lock_path, &data_dir, &dir).unwrap_err();
    assert!(
        err.contains("stale relative to pipeline/data.lock.json"),
        "{err}"
    );

    let _ = std::fs::remove_dir_all(&dir);
}
