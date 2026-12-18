//! L2 native PoBR output snapshot capture, diffing, verification, and recording.
//!
//! Single authoritative implementation shared by `pobr-parity snapshot <report|record>`
//! and the L2 `output_snapshot` integration test suite.
//!
//! Keeps full compatibility with the historical environment variables:
//! `POBR_OUTPUT_SNAPSHOT`, `POBR_SNAPSHOT_LOCK`, `POBR_SNAPSHOT_REPORT`,
//! `POBR_SNAPSHOT_BASELINE_DATA`, and `POBR_MIGRATION_SNAPSHOT`.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::{Path, PathBuf};

use pobr_build::extract_display_values;
use pobr_build::{
    Build, BuildData, DataOrchestratorOptions, calculate_with_data,
    import_build_from_code_with_classes, main_skill_minion,
};
use pobr_gamedata::GameData;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::accuracy::builds_in;
use crate::corpus::CURRENT_BUILDS;
use crate::diagnose::repo_root;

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

const CORPORA: &[&str] = &[CURRENT_BUILDS];

const SCHEMA: &str = "pobr-output-snapshot/v1";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SnapshotMode {
    Report,
    Record,
}

#[derive(Debug, Clone, Default)]
pub struct SnapshotOptions {
    pub snapshot_path: Option<PathBuf>,
    pub lock_path: Option<PathBuf>,
    pub report_path: Option<PathBuf>,
    pub baseline_data_dir: Option<PathBuf>,
    pub migration_snapshot_path: Option<PathBuf>,
}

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

fn env_path(key: &str) -> Option<PathBuf> {
    std::env::var_os(key)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

fn read_snapshot(path: &Path) -> Result<Snapshot, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("read {}: {e}", path.display()))?;
    let snapshot: Snapshot =
        serde_json::from_slice(&bytes).map_err(|e| format!("parse {}: {e}", path.display()))?;
    if snapshot.schema != SCHEMA {
        return Err(format!(
            "unsupported output snapshot schema: {} (expected {SCHEMA})",
            snapshot.schema
        ));
    }
    Ok(snapshot)
}

fn write_new_json<T: Serialize>(path: &Path, value: &T) -> std::io::Result<()> {
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?;
    let body = serde_json::to_string_pretty(value)
        .map_err(|err| std::io::Error::new(std::io::ErrorKind::InvalidData, err))?;
    file.write_all(body.as_bytes())?;
    file.write_all(b"\n")
}

fn write_migration_snapshot(
    mode: SnapshotMode,
    path: &Path,
    snapshot: &Snapshot,
) -> std::io::Result<()> {
    if mode != SnapshotMode::Report {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "POBR_MIGRATION_SNAPSHOT is only allowed in report mode",
        ));
    }
    write_new_json(path, snapshot)
}

fn lock_identity(lock_path: &Path, data_dir: &Path, repo_root: &Path) -> Result<String, String> {
    pobr_gamedata::lock_receipt::resolve_lock_identity(lock_path, data_dir, repo_root)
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

/// Verifies that the loaded `GameData` package matches the expected lock identity.
pub fn verify_loaded_identity(game: &GameData, expected: &str) -> Result<(), String> {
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

type RootCauseKey = (String, String, Vec<String>);
type RootCauseTargets = (BTreeSet<String>, BTreeSet<String>);

fn group_root_causes(
    changes: &[Change],
    build_refs: &BTreeMap<String, BuildRefs>,
    fact_changes: &[FactChange],
) -> RootCauseSummary {
    let mut grouped: BTreeMap<RootCauseKey, RootCauseTargets> = BTreeMap::new();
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

fn capture_with_refs(
    repo: &Path,
    identity: String,
) -> Result<(Snapshot, BTreeMap<String, BuildRefs>), String> {
    let game = GameData::new(pobr_gamedata::current_data_dir());
    verify_loaded_identity(&game, &identity)?;
    let data = BuildData::load(&game).map_err(|e| format!("load BuildData: {e}"))?;
    let passive_slugs: BTreeMap<u32, String> = game
        .passive_nodes()
        .map(|nodes| nodes.into_iter().map(|n| (n.skill, n.id)).collect())
        .unwrap_or_default();
    let options = DataOrchestratorOptions::against_reference_enemy();
    let mut builds = BTreeMap::new();
    let mut build_refs = BTreeMap::new();
    for corpus in CORPORA {
        for dir in builds_in(&repo.join(corpus))? {
            let name = format!("{corpus}/{}", dir.file_name().unwrap().to_str().unwrap());
            let code = std::fs::read_to_string(dir.join("code.txt"))
                .map_err(|e| format!("read {name}/code.txt: {e}"))?;
            let build = import_build_from_code_with_classes(code.trim(), &data.passive_classes)
                .map_err(|e| format!("{name}: import failed: {e}"))?
                .build;
            let output = calculate_with_data(&build, &data, &options)
                .map_err(|e| format!("{name}: calculation failed: {e}"))?;
            let values: BTreeMap<_, _> = extract_display_values(&output)
                .into_iter()
                .map(|value| (value.id.as_str().to_owned(), value.value))
                .collect();
            let mut stats: BTreeMap<_, _> = BTreeMap::new();
            for &id in STATS {
                let value = *values
                    .get(id)
                    .ok_or_else(|| format!("missing display stat {id}"))?;
                stats.insert(id.to_owned(), number(value));
            }
            let minion = main_skill_minion(&build, &data, &output);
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
    let engine_version = env!("CARGO_PKG_VERSION").to_owned();
    Ok((
        Snapshot {
            schema: SCHEMA.into(),
            runtime_identity: identity,
            engine_version,
            builds,
        },
        build_refs,
    ))
}

fn changes(before: &Snapshot, after: &Snapshot) -> Result<Vec<Change>, String> {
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
            if [old.get(stat), new.get(stat)]
                .into_iter()
                .flatten()
                .any(|value| value == "NaN")
            {
                return Err(format!(
                    "L2 {build} / {stat}: NaN is an invalid calculation result; fix it before recording"
                ));
            }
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
    Ok(changed)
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

fn resolve_snapshot_paths(
    repo: &Path,
    options: &SnapshotOptions,
) -> (PathBuf, PathBuf, Option<PathBuf>) {
    let snapshot_path = options
        .snapshot_path
        .clone()
        .or_else(|| env_path("POBR_OUTPUT_SNAPSHOT"))
        .unwrap_or_else(|| repo.join("examples/output-snapshot.json"));
    let lock_path = options
        .lock_path
        .clone()
        .or_else(|| env_path("POBR_SNAPSHOT_LOCK"))
        .unwrap_or_else(|| repo.join("pipeline/data.lock.json"));
    let baseline_data = options
        .baseline_data_dir
        .clone()
        .or_else(|| env_path("POBR_SNAPSHOT_BASELINE_DATA"));
    (snapshot_path, lock_path, baseline_data)
}

fn format_unchanged_error(
    expected: &Snapshot,
    actual: &Snapshot,
    changed: &[Change],
    root_causes: Option<&RootCauseSummary>,
) -> String {
    let grouped = root_causes.map(format_root_causes).unwrap_or_default();
    format!(
        "L2 lock: {} → {}\n{}{grouped}\nReview intentional changes, then run `mise run snapshot:record`.",
        expected.runtime_identity,
        actual.runtime_identity,
        table(changed),
    )
}

/// The stored runtime identity records provenance, not output equality.
/// `capture_with_refs` still proves the loaded data matches the active lock before calculating.
#[cfg(test)]
fn require_unchanged(
    expected: &Snapshot,
    actual: &Snapshot,
    root_causes: Option<&RootCauseSummary>,
) -> Result<(), String> {
    let changed = changes(expected, actual)?;
    if changed.is_empty() {
        return Ok(());
    }
    Err(format_unchanged_error(
        expected,
        actual,
        &changed,
        root_causes,
    ))
}

/// Verifies the active corpus against the committed L2 output snapshot.
///
/// Honors both explicit `SnapshotOptions` and the historical
/// `POBR_OUTPUT_SNAPSHOT`, `POBR_SNAPSHOT_LOCK`, and
/// `POBR_SNAPSHOT_BASELINE_DATA` environment variables.
pub fn verify_output_snapshot(options: &SnapshotOptions) -> Result<(), String> {
    let repo = repo_root();
    let (snapshot_path, lock_path, baseline_data) = resolve_snapshot_paths(&repo, options);
    let expected = read_snapshot(&snapshot_path)?;
    let data_dir = pobr_gamedata::current_data_dir();
    let identity = lock_identity(&lock_path, &data_dir, &repo)?;
    let (actual, build_refs) = capture_with_refs(&repo, identity)?;
    let changed = changes(&expected, &actual)?;
    if changed.is_empty() {
        return Ok(());
    }
    let facts = baseline_data
        .map(|old| diff_fact_domains(&old, &data_dir))
        .unwrap_or_default();
    let summary = group_root_causes(&changed, &build_refs, &facts);
    Err(format_unchanged_error(
        &expected,
        &actual,
        &changed,
        Some(&summary),
    ))
}

/// Runs `snapshot report` or `snapshot record`, honoring both explicit CLI
/// options and the historical `POBR_SNAPSHOT_*` / `POBR_OUTPUT_SNAPSHOT` /
/// `POBR_MIGRATION_SNAPSHOT` environment variables.
pub fn run_snapshot(
    mode: SnapshotMode,
    options: &SnapshotOptions,
) -> Result<(), Box<dyn std::error::Error>> {
    let repo = repo_root();
    let (snapshot_path, lock_path, baseline_data) = resolve_snapshot_paths(&repo, options);
    let report_path = options
        .report_path
        .clone()
        .or_else(|| env_path("POBR_SNAPSHOT_REPORT"));
    let migration_snapshot = options
        .migration_snapshot_path
        .clone()
        .or_else(|| env_path("POBR_MIGRATION_SNAPSHOT"));

    if migration_snapshot.is_some() && mode != SnapshotMode::Report {
        return Err("POBR_MIGRATION_SNAPSHOT is only allowed in report mode".into());
    }
    if let Some(candidate) = &migration_snapshot
        && candidate.exists()
    {
        return Err("POBR_MIGRATION_SNAPSHOT must be a fresh file".into());
    }

    let before = if snapshot_path.exists() {
        Some(read_snapshot(&snapshot_path)?)
    } else {
        None
    };
    if before.is_none() && mode != SnapshotMode::Record {
        return Err("missing snapshot; record the old lock before bumping".into());
    }

    let identity = lock_identity(&lock_path, &pobr_gamedata::current_data_dir(), &repo)?;
    let (after, build_refs) = capture_with_refs(&repo, identity)?;
    let empty = Snapshot {
        builds: BTreeMap::new(),
        ..after.clone()
    };
    let before = before.as_ref().unwrap_or(&empty);
    let changed = changes(before, &after)?;
    let root_causes = if changed.is_empty() {
        RootCauseSummary::default()
    } else {
        let facts = baseline_data
            .map(|old| diff_fact_domains(&old, &pobr_gamedata::current_data_dir()))
            .unwrap_or_default();
        group_root_causes(&changed, &build_refs, &facts)
    };

    println!(
        "L2 lock: {} → {}\nEngine: {} → {}\n{}{}",
        before.runtime_identity,
        after.runtime_identity,
        before.engine_version,
        after.engine_version,
        table(&changed),
        format_root_causes(&root_causes)
    );
    println!(
        "Attribution: game changed / new content unsupported / unexplained; add evidence or an issue in reason."
    );

    if let Some(path) = report_path {
        let mut report = serde_json::json!({
            "schema": "pobr-output-diff/v1",
            "before": {"runtime_identity": before.runtime_identity, "engine_version": before.engine_version},
            "after": {"runtime_identity": after.runtime_identity, "engine_version": after.engine_version},
            "differences": changed,
        });
        if !root_causes.groups.is_empty() || !root_causes.unattributed.is_empty() {
            report["root_causes"] = serde_json::to_value(&root_causes)?;
        }
        std::fs::write(path, serde_json::to_string_pretty(&report)? + "\n")?;
    }
    if let Some(candidate) = migration_snapshot {
        write_migration_snapshot(mode, &candidate, &after)?;
    }
    if mode == SnapshotMode::Record {
        std::fs::write(&snapshot_path, serde_json::to_string_pretty(&after)? + "\n")?;
        println!(
            "Recorded {} builds in {}",
            after.builds.len(),
            snapshot_path.display()
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lock_identity_verifies_input_only_v3_receipt_and_rejects_drift() {
        use pobr_gamedata::lock_receipt::{PREPARED_RECEIPT_SCHEMA, compiler_inputs_sha256};

        let dir =
            std::env::temp_dir().join(format!("pobr-parity-snapshot-lock-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let write = |rel: &str, body: &str| {
            let path = dir.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, body).unwrap();
            path
        };
        for (rel, body) in [
            ("Cargo.toml", "[workspace]\n"),
            ("Cargo.lock", "version = 4\n"),
            ("rust-toolchain.toml", "[toolchain]\nchannel = \"1.93.0\"\n"),
            ("tools/pobr-pack/Cargo.toml", "[package]\n"),
            ("tools/pobr-pack/src/lib.rs", "pub fn pack() {}\n"),
            ("crates/pobr-data/Cargo.toml", "[package]\n"),
            (
                "crates/pobr-data/src/lib.rs",
                "pub const CONTRACT_VERSION: u32 = 1;\n",
            ),
            ("data/overlay-common/local_mods.json", "{}\n"),
            ("data/overlay-common/special_mods.json", "{}\n"),
            ("rules/common/local_mods.json", "{}\n"),
            ("rules/common/special_mods.json", "{}\n"),
        ] {
            write(rel, body);
        }
        let lock_body = r#"{"schema":"pobr-data-lock/v3","target":{"game":"poe2","game_patch":"1.0.0.4.3","realm":"international"}}"#;
        let lock_path = write("pipeline/data.lock.json", lock_body);
        let manifest_body = r#"{"schema_version":3,"poe_version":"1.0.0.4.3","files":{}}"#;
        write("data/1.0.0.4.3/manifest.json", manifest_body);
        let data_dir = dir.join("data/1.0.0.4.3");
        let expected_identity = "d".repeat(64);
        let receipt = serde_json::json!({
            "schema": PREPARED_RECEIPT_SCHEMA,
            "data_version": "1.0.0.4.3",
            "lock_sha256": pobr_gamedata::sha256_hex(lock_body.as_bytes()),
            "compiler_inputs_sha256": compiler_inputs_sha256(&dir).unwrap(),
            "snapshot_manifest": {
                "bytes": manifest_body.len(),
                "sha256": pobr_gamedata::sha256_hex(manifest_body.as_bytes()),
            },
            "runtime_identity": expected_identity,
            "release_id": "e".repeat(64),
        });
        write(
            "data/1.0.0.4.3/generated/prepared-receipt.json",
            &serde_json::to_string(&receipt).unwrap(),
        );

        assert_eq!(
            lock_identity(&lock_path, &data_dir, &dir).unwrap(),
            expected_identity
        );
        // Temporary POBR_SNAPSHOT_LOCK override file still works.
        let temp_lock = write(
            "temp-lock.json",
            &format!(r#"{{"runtime_identity":"{}"}}"#, "f".repeat(64)),
        );
        assert_eq!(
            lock_identity(&temp_lock, &data_dir, &dir).unwrap(),
            "f".repeat(64)
        );
        // Stale rules fail closed.
        write("rules/common/special_mods.json", "{\"changed\":true}\n");
        let err = lock_identity(&lock_path, &data_dir, &dir).unwrap_err();
        assert!(
            err.contains("stale relative to rules/ or pobr-pack"),
            "{err}"
        );
        write("rules/common/special_mods.json", "{}\n");

        // Mutating the lock invalidates the receipt.
        write("pipeline/data.lock.json", &format!("{lock_body}\n"));
        let err = lock_identity(&lock_path, &data_dir, &dir).unwrap_err();
        assert!(
            err.contains("stale relative to pipeline/data.lock.json"),
            "{err}"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn migration_snapshot_export_preserves_existing_files_and_requires_report_mode() {
        let directory = std::env::temp_dir().join(format!(
            "pobr-migration-snapshot-export-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&directory);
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
            write_migration_snapshot(SnapshotMode::Record, &candidate, &snapshot)
                .unwrap_err()
                .kind(),
            std::io::ErrorKind::InvalidInput
        );
        assert!(!candidate.exists());
        write_migration_snapshot(SnapshotMode::Report, &candidate, &snapshot).unwrap();
        let bytes = std::fs::read(&candidate).unwrap();
        let actual = read_snapshot(&candidate).unwrap();
        assert_eq!(actual.runtime_identity, snapshot.runtime_identity);
        assert_eq!(actual.engine_version, snapshot.engine_version);
        assert_eq!(actual.builds, snapshot.builds);
        let mut changed = snapshot;
        changed.runtime_identity = "different-lock".into();
        assert_eq!(
            write_migration_snapshot(SnapshotMode::Report, &candidate, &changed)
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
        let changed = changes(&before, &after).unwrap();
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
            let err = changes(old, new).unwrap_err();
            assert!(
                err.contains("NaN is an invalid calculation result"),
                "{err}"
            );
            assert!(require_unchanged(old, new, None).is_err());
        }
        let huge_dps = 1_000_000_000_000.0;
        assert_ne!(number(huge_dps), number(huge_dps + 0.001));
        assert_ne!(number(f64::INFINITY), number(f64::NEG_INFINITY));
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

        let changed = changes(&before, &after).unwrap();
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
}
